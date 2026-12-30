use std::{
    collections::{HashMap, HashSet},
    path::Path,
};

use soar_config::{
    config::Config,
    packages::{Locked, PackagesConfig, ResolvedPackage, is_stav},
    recipe::Recipe,
};
use soar_core::{
    SoarResult,
    database::{
        connection::{DieselDatabase, MetadataManager},
        models::{InstalledPackage, Package},
    },
    error::SoarError,
    package::{
        install::InstallTarget,
        release_source::{ReleaseSource, ResolvedRelease, run_version_command},
        remove::PackageRemover,
        url::UrlPackage,
    },
    utils::substitute_placeholders,
};
use soar_db::{
    models::metadata::Package as MetadataPackage,
    repository::{
        core::{CoreRepository, SortDirection},
        metadata::MetadataRepository,
    },
};
use soar_events::{RemoveStage, SoarEvent};
use soar_package::app_entries;
use tracing::{debug, warn};

use crate::{
    ApplyDiff, ApplyReport, FailedInfo, InstallOptions, InstalledInfo, SoarContext,
    install::{InstallMode, install_targets, installs_into, newest_per_identity},
    progress::next_op_id,
    recipe,
    update::MODIFIED_HINT,
    utils::{declared_hooks, installed_identity},
};

/// Whether a declaration carries its own version rather than a registry's.
///
/// A registry is asked for the version every time, so recording one in the file
/// only freezes it: a bare `version = "*"` would come back as a number, which
/// the format reads as a pin. These sources have nothing to ask, so what was
/// installed is written down instead.
pub(crate) fn tracks_own_version(pkg: &ResolvedPackage) -> bool {
    pkg.url.is_some() || pkg.has_forge_source() || pkg.version_command.is_some()
}

/// Status of a URL package compared against installed packages.
enum UrlPackageStatus {
    ToInstall(InstallTarget),
    ToUpdate(InstallTarget),
    InSync(Box<InstalledPackage>),
}

/// Compute the difference between declared and installed packages. Without
/// a file path, an explicit version is authoritative, as in `soar.stav`.
/// TOML callers should use [`compute_diff_for_file`] to retain version tracking.
///
/// With `prune`, a missing replacement keeps its predecessors out of the
/// removal plan. Planned replacements must also succeed at execution time.
pub async fn compute_diff(
    ctx: &SoarContext,
    resolved: &[ResolvedPackage],
    prune: bool,
) -> SoarResult<ApplyDiff> {
    plan(ctx, resolved, prune, true).await
}

/// Compute the difference for a selected file. Pass the same path used with
/// [`PackagesConfig::load_from`]. A `.stav` file uses [`compute_diff`]'s rules.
/// Other paths select legacy TOML behavior: soar itself records the last
/// installed version alongside a command, which may return a newer version.
pub async fn compute_diff_for_file(
    ctx: &SoarContext,
    resolved: &[ResolvedPackage],
    prune: bool,
    path: &Path,
) -> SoarResult<ApplyDiff> {
    plan(ctx, resolved, prune, is_stav(path)).await
}

async fn plan(
    ctx: &SoarContext,
    resolved: &[ResolvedPackage],
    prune: bool,
    stav: bool,
) -> SoarResult<ApplyDiff> {
    debug!(
        count = resolved.len(),
        prune = prune,
        "computing apply diff"
    );
    let metadata_mgr = ctx.metadata_manager().await?;
    let diesel_db = ctx.diesel_core_db()?.clone();

    let mut diff = ApplyDiff {
        read: resolved.to_vec(),
        ..Default::default()
    };
    let mut unresolved = HashSet::new();
    let mut diagnostics = Vec::new();

    for pkg in resolved {
        // Keep the declaration key separate from the human-readable error.
        let mut not_found = |message| {
            unresolved.insert(pkg.name.to_ascii_lowercase());
            diagnostics.push(message);
        };

        if let Some(recipe) = &pkg.recipe {
            handle_recipe(
                pkg,
                recipe,
                &diesel_db,
                ctx.config(),
                &mut diff,
                &mut not_found,
            )?;
            continue;
        }

        if tracks_own_version(pkg) {
            handle_local_package(pkg, stav, &diesel_db, &mut diff, &mut not_found)?;
            continue;
        }

        // A declaration that names no version takes what the lock records,
        // and is looked up as the package the lock records.
        let locked = pkg.locked.as_ref().filter(|_| pkg.version.is_none());
        let identified;
        let pkg = match locked {
            Some(l) => {
                identified = with_identity(pkg, l);
                &identified
            }
            None => pkg,
        };
        let version = pkg
            .version
            .as_deref()
            .or(locked.map(|l| l.version.as_str()));
        let repo = pkg
            .repo
            .as_deref()
            .or(locked.and_then(|l| l.repo.as_deref()));

        // An install of the locked version is kept, even once the repository
        // no longer lists it.
        if let Some(l) = locked
            && installed_at_lock(&diesel_db, pkg, l)?.is_some()
        {
            diff.in_sync.push(format!("{}@{}", pkg.name, l.version));
            diff.to_lock.push((pkg.name.clone(), l.clone()));
            continue;
        }

        let mut found_packages = find_in_metadata(metadata_mgr, pkg, repo, version)?;
        // Repositories drop old versions, but the locked download may still
        // be there. The newest entry of the package describes the rest, which
        // is only trusted while it lays the install out as the locked one did.
        if found_packages.is_empty()
            && let Some(l) = locked
            && let Some(url) = &l.url
            && let Some(mut package) =
                newest_per_identity(find_in_metadata(metadata_mgr, pkg, repo, None)?)
                    .into_iter()
                    .next()
            && l.layout.as_deref() == Some(package.layout_digest().as_str())
        {
            package.version = l.version.clone();
            package.download_url = url.clone();
            package.bsum = l.bsum.clone();
            package.size = None;
            package.ghcr_pkg = None;
            package.ghcr_size = None;
            package.ghcr_blob = None;
            package.ghcr_url = None;
            found_packages.push(package);
        }

        if found_packages.is_empty() {
            match locked {
                Some(l) => {
                    not_found(format!(
                        "{} (locked at {}, which is no longer available; `soar update {}` \
                         takes the newest)",
                        pkg.name, l.version, pkg.name
                    ));
                }
                None => not_found(pkg.name.clone()),
            }
            continue;
        }

        // Sorted by name, which orders nothing when the name is fixed, so the
        // rows arrive oldest-first. A declaration without a version asks for
        // the newest, and the first repository to carry it still wins.
        let metadata_pkg = newest_per_identity(found_packages)
            .into_iter()
            .next()
            .unwrap();

        if !pkg.skips_verify()
            && let Some(locked_sum) = locked.and_then(|l| l.bsum.as_deref())
            && let Some(sum) = metadata_pkg.bsum.as_deref()
            && !sum.eq_ignore_ascii_case(locked_sum)
        {
            not_found(format!(
                "{} ({} in {} is not the build the lock file records; remove the \
                 entry of {} from the lock file to accept it)",
                pkg.name, metadata_pkg.version, metadata_pkg.repo_name, pkg.name
            ));
            continue;
        }

        let installed_packages: Vec<InstalledPackage> = diesel_db
            .with_conn(|conn| {
                CoreRepository::list_filtered(
                    conn,
                    Some(&metadata_pkg.repo_name),
                    Some(&metadata_pkg.pkg_name),
                    metadata_pkg.pkg_id.as_deref(),
                    None,
                    None,
                    None,
                    None,
                    Some(SortDirection::Asc),
                )
            })?
            .into_iter()
            .map(Into::into)
            .collect();

        // The query cannot narrow by family, so it is compared here.
        let existing_install = preferred_install(
            installed_packages
                .iter()
                .filter(|ip| ip.pkg_family == metadata_pkg.pkg_family),
            Some(&metadata_pkg.version),
        )
        .cloned();

        if let Some(ref existing) = existing_install {
            let version_matches = version.is_none_or(|v| existing.version == v);
            // Another build of the locked version is installed again, so the
            // lock keeps the build it records.
            let other_build = locked.is_some_and(|l| !keeps_locked_build(pkg, existing, l));

            if version_matches && existing.version == metadata_pkg.version && !other_build {
                diff.in_sync
                    .push(format!("{}@{}", existing.pkg_name, existing.version));
                diff.to_lock.push((
                    pkg.name.clone(),
                    installed_lock(existing, Some(&metadata_pkg)),
                ));
            } else if !existing.pinned || version.is_some() || other_build {
                let mut resolved_pkg = metadata_pkg.resolve(version);
                expect_locked_sum(&mut resolved_pkg, locked);
                let target = create_install_target(pkg, resolved_pkg, Some(existing.clone()));
                diff.to_update.push((pkg.clone(), target));
            } else {
                diff.in_sync.push(format!(
                    "{}@{} (pinned)",
                    existing.pkg_name, existing.version
                ));
                diff.to_lock
                    .push((pkg.name.clone(), installed_lock(existing, None)));
            }
        } else {
            let mut resolved_pkg = metadata_pkg.resolve(version);
            expect_locked_sum(&mut resolved_pkg, locked);
            let target = create_install_target(pkg, resolved_pkg, None);
            diff.to_install.push((pkg.clone(), target));
        }
    }

    diff.not_found = diagnostics;
    let all_installed: Vec<InstalledPackage> = diesel_db
        .with_conn(|conn| {
            CoreRepository::list_filtered(
                conn,
                None,
                None,
                None,
                None,
                None,
                None,
                None,
                Some(SortDirection::Asc),
            )
        })?
        .into_iter()
        .filter(|p| p.is_installed)
        .map(Into::into)
        .collect();

    for pkg in kept_modified(resolved, &all_installed, &diff) {
        warn!(
            "{}@{}: modified outside soar, leaving it as it is. {MODIFIED_HINT}",
            pkg.pkg_name, pkg.version
        );
    }

    if prune {
        for installed in all_installed {
            if resolved.iter().any(|decl| declares(decl, &installed)) {
                continue;
            }
            if unresolved.contains(&installed.pkg_name.to_ascii_lowercase()) {
                warn_kept(&installed, "could not be resolved");
            } else {
                diff.to_remove.push(installed);
            }
        }
    }

    Ok(diff)
}

/// Execute an apply operation from a computed diff.
///
/// Installs new packages, updates existing ones, removes pruned ones,
/// and updates packages.toml version entries.
pub async fn execute_apply(
    ctx: &SoarContext,
    diff: ApplyDiff,
    no_verify: bool,
    packages_path: &str,
) -> SoarResult<ApplyReport> {
    debug!("executing apply");
    let diesel_db = ctx.diesel_core_db()?.clone();

    let mut installed_count = 0;
    let mut updated_count = 0;
    let mut removed_count = 0;
    let mut failed = Vec::new();
    let mut to_lock = diff.to_lock;

    for (pkg_name, version) in &diff.pending_version_updates {
        if let Err(e) =
            PackagesConfig::update_package(pkg_name, None, Some(version), Some(packages_path))
        {
            warn!(
                "Failed to update version for '{}' in packages.toml: {}",
                pkg_name, e
            );
        }
    }

    let mut to_remove = diff.to_remove;
    for (batch, count) in [
        (diff.to_install, &mut installed_count),
        (diff.to_update, &mut updated_count),
    ] {
        if batch.is_empty() {
            continue;
        }
        let mut version_updates: Vec<(String, String)> = Vec::new();
        for (pkg, target) in &batch {
            if !tracks_own_version(pkg) || pkg.floats_on_forge() {
                continue;
            }
            let declared_version = pkg
                .version
                .as_ref()
                .map(|v| v.strip_prefix('v').unwrap_or(v));
            if declared_version != Some(target.package.version.as_str()) {
                version_updates.push((pkg.name.clone(), target.package.version.clone()));
            }
        }

        let lockable: Vec<(String, Package)> = batch
            .iter()
            .map(|(pkg, target)| (pkg.name.clone(), target.package.clone()))
            .collect();
        let targets: Vec<InstallTarget> = batch.into_iter().map(|(_, target)| target).collect();

        let options = InstallOptions {
            no_verify,
            ..Default::default()
        };

        // A skipped or failed replacement may already have emptied the
        // removal list. Later mappings must still preserve the old command.
        let report = install_targets(ctx, targets, &options, InstallMode::Apply).await?;
        *count = report.installed.len();
        keep_unfinished(&mut to_remove, &lockable, &report.installed);
        failed.extend(report.failed);

        let succeeded: HashSet<&str> = report
            .installed
            .iter()
            .map(|i| i.pkg_name.as_str())
            .collect();
        to_lock.extend(installed_locks(&diesel_db, &lockable, &report.installed));
        for (pkg_name, version) in &version_updates {
            if succeeded.contains(pkg_name.as_str())
                && let Err(e) = PackagesConfig::update_package(
                    pkg_name,
                    None,
                    Some(version),
                    Some(packages_path),
                )
            {
                warn!(
                    "Failed to update version for '{}' in packages.toml: {}",
                    pkg_name, e
                );
            }
        }
    }

    if !to_remove.is_empty() {
        let hooks = declared_hooks(Some(packages_path))?;
        for pkg in to_remove {
            let op_id = next_op_id();
            ctx.events().emit(SoarEvent::Removing {
                op_id,
                pkg_name: pkg.pkg_name.clone(),
                stage: RemoveStage::RunningHook("pre_remove".into()),
            });

            let removal = match hooks.of(&pkg.pkg_name, &pkg.repo_name, &pkg.version) {
                Ok((hooks, sandbox)) => {
                    PackageRemover::new(pkg.clone(), diesel_db.clone(), ctx.config().clone())
                        .await
                        .with_hooks(hooks)
                        .with_sandbox(sandbox)
                        .remove()
                        .await
                }
                Err(err) => Err(err),
            };
            match removal {
                Ok(app_entries) => {
                    app_entries::remove(&app_entries);
                    ctx.events().emit(SoarEvent::Removing {
                        op_id,
                        pkg_name: pkg.pkg_name.clone(),
                        stage: RemoveStage::Complete {
                            size_freed: None,
                        },
                    });
                    removed_count += 1;
                }
                Err(e) => {
                    ctx.events().emit(SoarEvent::OperationFailed {
                        op_id,
                        pkg_name: pkg.pkg_name.clone(),
                        error: e.to_string(),
                    });
                    failed.push(FailedInfo {
                        pkg_name: pkg.pkg_name.clone(),
                        error: e.to_string(),
                    });
                }
            }
        }
    }

    record_lock(&to_lock, &diff.read, packages_path);

    ctx.events().emit(SoarEvent::ApplyComplete {
        installed: installed_count,
        updated: updated_count,
        removed: removed_count,
        failed: failed.len(),
    });

    Ok(ApplyReport {
        installed_count,
        updated_count,
        removed_count,
        failed,
    })
}

/// Records in the lock file beside `packages_path` what is installed for
/// declared packages. A lock that cannot be written is reported, not fatal:
/// the packages are installed either way.
pub fn record_lock(records: &[(String, Locked)], read: &[ResolvedPackage], packages_path: &str) {
    if let Err(e) = PackagesConfig::record_locked(records, read, Some(packages_path)) {
        warn!("Failed to update the lock file: {e}");
    }
}

/// What the lock records for an installed package: its version, the checksum
/// of what was downloaded, and where it was downloaded from. A repository
/// package also records its repository, and takes its download URL from
/// `package`, the repository's entry for the installed version.
fn installed_lock(installed: &InstalledPackage, package: Option<&Package>) -> Locked {
    let local = installed.repo_name == "local";
    let url = if local {
        installed.download_url.clone()
    } else {
        package
            .filter(|p| p.ghcr_pkg.is_none())
            .map(|p| p.download_url.clone())
    };
    Locked {
        version: installed.version.clone(),
        repo: (!local).then(|| installed.repo_name.clone()),
        pkg_id: package.filter(|_| !local).and_then(|p| p.pkg_id.clone()),
        family: package
            .filter(|_| !local)
            .and_then(|p| p.pkg_family.clone()),
        url: url.filter(|url| is_web_url(url)),
        bsum: installed.checksum.clone(),
        layout: package.filter(|_| !local).map(Package::layout_digest),
    }
}

/// Whether `url` is an HTTP(S) URL, with its scheme in any letter case.
fn is_web_url(url: &str) -> bool {
    let scheme = url.split_once("://").map(|(scheme, _)| scheme);
    scheme.is_some_and(|s| s.eq_ignore_ascii_case("https") || s.eq_ignore_ascii_case("http"))
}

/// What the lock would record for each of `declared` that soar has
/// installed in the tree of `config` from the source it declares.
///
/// A forge declaration accepts a download from its own repository and asset
/// pattern, and a `url` the download that the URL names at the installed
/// version. A `version_command` without a `url` names no source to compare,
/// so its install is not taken.
pub fn installed_local_locks(
    config: &Config,
    declared: &[ResolvedPackage],
) -> SoarResult<HashMap<String, Locked>> {
    installed_local_locks_in(&config.get_db_path()?.join("soar.db"), declared)
}

/// [`installed_local_locks`] for the core database at `path`.
fn installed_local_locks_in(
    path: &std::path::Path,
    declared: &[ResolvedPackage],
) -> SoarResult<HashMap<String, Locked>> {
    if !path.is_file() {
        return Ok(HashMap::new());
    }
    let diesel_db = DieselDatabase::open_core_readonly(path)?;
    let mut locks = HashMap::new();
    for pkg in declared {
        let rows = diesel_db.with_conn(|conn| {
            CoreRepository::list_filtered(
                conn,
                Some("local"),
                Some(&pkg.name),
                None,
                None,
                Some(true),
                None,
                None,
                None,
            )
        })?;
        let from_source = rows
            .into_iter()
            .map(InstalledPackage::from)
            .find(|installed| declares_source(pkg, installed));
        if let Some(installed) = from_source {
            locks.insert(pkg.name.clone(), installed_lock(&installed, None));
        }
    }
    Ok(locks)
}

/// Whether `installed` was downloaded from the source that `pkg` declares.
fn declares_source(pkg: &ResolvedPackage, installed: &InstalledPackage) -> bool {
    let Some(url) = installed.download_url.as_deref() else {
        return false;
    };
    if pkg.has_forge_source() {
        return ReleaseSource::from_resolved(pkg)
            .ok()
            .flatten()
            .is_some_and(|source| source.accepts_download_url(url));
    }
    pkg.url.as_deref().is_some_and(|template| {
        let at = |version: &str| {
            substitute_placeholders(template, Some(version), pkg.arch_map.as_ref()) == url
        };
        at(&installed.version) || pkg.version.as_deref().is_some_and(at)
    })
}

/// The install of `pkg` at the version its lock records, from the locked
/// repository, unless its checksum differs from the locked one.
fn installed_at_lock(
    diesel_db: &DieselDatabase,
    pkg: &ResolvedPackage,
    locked: &Locked,
) -> SoarResult<Option<InstalledPackage>> {
    let Some(repo) = locked.repo.as_deref() else {
        return Ok(None);
    };
    let rows = diesel_db.with_conn(|conn| {
        CoreRepository::list_filtered(
            conn,
            Some(repo),
            Some(&pkg.name),
            declared_pkg_id(pkg),
            Some(&locked.version),
            Some(true),
            None,
            None,
            None,
        )
    })?;
    Ok(rows.into_iter().map(InstalledPackage::from).find(|ip| {
        pkg.family
            .as_deref()
            .is_none_or(|f| ip.pkg_family.as_deref() == Some(f))
            && keeps_locked_build(pkg, ip, locked)
    }))
}

/// Whether `installed` is the build `locked` records: their checksums agree,
/// or the lock records none. An install without a checksum is not known to
/// be the locked build, so it is installed again and checked.
fn has_locked_sum(installed: &InstalledPackage, locked: &Locked) -> bool {
    match (&locked.bsum, &installed.checksum) {
        (Some(want), Some(have)) => want.eq_ignore_ascii_case(have),
        (Some(_), None) => false,
        (None, _) => true,
    }
}

/// Whether `installed` stands for the build `locked` records. Any build of the
/// version does for a package that is declared without verification.
fn keeps_locked_build(
    pkg: &ResolvedPackage,
    installed: &InstalledPackage,
    locked: &Locked,
) -> bool {
    pkg.skips_verify() || has_locked_sum(installed, locked)
}

/// The entries the repositories list for `pkg`, at `version` when given.
fn find_in_metadata(
    metadata_mgr: &MetadataManager,
    pkg: &ResolvedPackage,
    repo: Option<&str>,
    version: Option<&str>,
) -> SoarResult<Vec<Package>> {
    let find = |conn: &mut _| {
        MetadataRepository::find_filtered(
            conn,
            Some(&pkg.name),
            declared_pkg_id(pkg),
            pkg.family.as_deref(),
            version,
            None,
            Some(SortDirection::Asc),
        )
    };
    let named = |repo_name: &str, pkgs: Vec<MetadataPackage>| -> Vec<Package> {
        pkgs.into_iter()
            .map(|p| {
                let mut package: Package = p.into();
                package.repo_name = repo_name.to_string();
                package
            })
            .collect()
    };
    match repo {
        Some(repo_name) => {
            Ok(named(
                repo_name,
                metadata_mgr
                    .query_repo(repo_name, find)?
                    .unwrap_or_default(),
            ))
        }
        None => metadata_mgr.query_all_flat(|repo_name, conn| Ok(named(repo_name, find(conn)?))),
    }
}

/// Holds a repository package to the locked checksum when its metadata
/// names none.
fn expect_locked_sum(package: &mut Package, locked: Option<&Locked>) {
    if package.bsum.is_none() {
        package.bsum = locked.and_then(|l| l.bsum.clone());
    }
}

/// What the lock records for each of `packages` that `installed` reports, by
/// the name it is declared under.
pub(crate) fn installed_locks(
    diesel_db: &DieselDatabase,
    packages: &[(String, Package)],
    installed: &[InstalledInfo],
) -> Vec<(String, Locked)> {
    packages
        .iter()
        .filter(|(_, p)| {
            installed.iter().any(|i| {
                i.pkg_name == p.pkg_name
                    && i.pkg_family == p.pkg_family
                    && i.repo_name == p.repo_name
                    && i.version == p.version
            })
        })
        .filter_map(|(declared, p)| {
            let row = diesel_db.with_conn(|conn| {
                CoreRepository::find_exact(
                    conn,
                    &p.repo_name,
                    &p.pkg_name,
                    p.pkg_id.as_deref(),
                    p.pkg_family.as_deref(),
                    &p.version,
                )
            });
            match row {
                Ok(Some(row)) => Some((declared.clone(), installed_lock(&row.into(), Some(p)))),
                Ok(None) => None,
                Err(e) => {
                    warn!(
                        "Could not read the install of '{}' for the lock file: {e}",
                        p.pkg_name
                    );
                    None
                }
            }
        })
        .collect()
}

/// Notes a local package as in sync, and what the lock records for it.
fn local_in_sync(diff: &mut ApplyDiff, pkg: &ResolvedPackage, installed: &InstalledPackage) {
    diff.in_sync.push(format!("{} (local)", pkg.name));
    diff.to_lock
        .push((pkg.name.clone(), installed_lock(installed, None)));
}

/// Match the installed database's ASCII-insensitive name, id and family
/// columns. A repository name is case-sensitive.
fn declares(pkg: &ResolvedPackage, installed: &InstalledPackage) -> bool {
    pkg.name.eq_ignore_ascii_case(&installed.pkg_name)
        && matches_selector(declared_pkg_id(pkg), installed.pkg_id.as_deref())
        && matches_selector(pkg.family.as_deref(), installed.pkg_family.as_deref())
        && pkg
            .repo
            .as_ref()
            .is_none_or(|repo| *repo == installed.repo_name)
}

/// The declared installs that changed on disk since soar installed them and
/// that `diff` leaves in place. Their records still describe the build soar
/// installed, so the plan cannot see the change.
fn kept_modified<'a>(
    resolved: &[ResolvedPackage],
    installed: &'a [InstalledPackage],
    diff: &ApplyDiff,
) -> Vec<&'a InstalledPackage> {
    // An update replaces its existing install, and its cleanup removes the
    // older unpinned releases of the package it installs.
    let removed = |pkg: &InstalledPackage| {
        diff.to_update.iter().any(|(_, target)| {
            let new = &target.package;
            target
                .existing_install
                .as_ref()
                .is_some_and(|old| old.id == pkg.id)
                || (!pkg.pinned
                    && new.repo_name == pkg.repo_name
                    && new.pkg_name.eq_ignore_ascii_case(&pkg.pkg_name)
                    && eq_ignore_case(&new.pkg_family, &pkg.pkg_family)
                    && eq_ignore_case(&new.pkg_id, &pkg.pkg_id))
        })
    };
    installed
        .iter()
        .filter(|pkg| !removed(pkg))
        .filter(|pkg| resolved.iter().any(|decl| declares(decl, pkg)))
        .filter(|pkg| pkg.is_modified())
        .collect()
}

fn eq_ignore_case(a: &Option<String>, b: &Option<String>) -> bool {
    match (a, b) {
        (Some(a), Some(b)) => a.eq_ignore_ascii_case(b),
        (a, b) => a == b,
    }
}

fn warn_kept(pkg: &InstalledPackage, reason: &str) {
    warn!(
        "Skipping prune of {}@{}:{}: its replacement {reason}. Resolve the problem and retry apply --prune.",
        pkg.pkg_name, pkg.version, pkg.repo_name
    );
}

/// A batch can skip a target without reporting a failure. Require a positive
/// completion for every target of this name, including case variants, before
/// any of its old rows can be removed.
fn keep_unfinished(
    to_remove: &mut Vec<InstalledPackage>,
    planned: &[(String, Package)],
    installed: &[InstalledInfo],
) {
    if to_remove.is_empty() || planned.len() == installed.len() {
        return;
    }
    let mut pending = HashMap::<String, usize>::new();
    for (_, package) in planned {
        *pending
            .entry(package.pkg_name.to_ascii_lowercase())
            .or_default() += 1;
    }
    for package in installed {
        if let Some(count) = pending.get_mut(&package.pkg_name.to_ascii_lowercase()) {
            *count -= 1;
        }
    }
    to_remove.retain(|pkg| {
        if pending
            .get(&pkg.pkg_name.to_ascii_lowercase())
            .is_some_and(|count| *count > 0)
        {
            warn_kept(pkg, "did not finish installing");
            return false;
        }
        true
    });
}

/// The deprecated package id a declaration still carries, if any.
///
/// Reading it is the whole point of keeping the field, so the deprecation is
/// answered once here rather than at every use.
#[allow(deprecated)]
pub(crate) fn declared_pkg_id(pkg: &ResolvedPackage) -> Option<&str> {
    pkg.pkg_id.as_deref()
}

/// `pkg` with the package id and family that `locked` records, where it
/// names none itself.
#[allow(deprecated)]
fn with_identity(pkg: &ResolvedPackage, locked: &Locked) -> ResolvedPackage {
    ResolvedPackage {
        pkg_id: pkg.pkg_id.clone().or_else(|| locked.pkg_id.clone()),
        family: pkg.family.clone().or_else(|| locked.family.clone()),
        ..pkg.clone()
    }
}

/// Adds a package that a recipe declares to the diff. Only an install that
/// its lock entry describes is in sync. Any other is installed again, since
/// nothing else records what the recipe installed.
fn handle_recipe(
    pkg: &ResolvedPackage,
    recipe: &Recipe,
    diesel_db: &DieselDatabase,
    config: &Config,
    diff: &mut ApplyDiff,
    not_found: &mut impl FnMut(String),
) -> SoarResult<()> {
    let planned = recipe::plan(pkg, recipe, false);
    let version = planned
        .as_ref()
        .ok()
        .map(|(package, _)| package.version.as_str());
    let installed = installed_local(diesel_db, &pkg.name, None, version)?;
    if let (Some(existing), Ok((package, at))) = (&installed, &planned)
        && let Ok(packages) = config.get_packages_path(recipe::at_version(pkg, at).profile)
        && installs_into(&existing.installed_path, package, &packages)
    {
        let locked = match &pkg.locked {
            Some(locked) if is_locked_install(existing, locked) => Some(locked.clone()),
            _ => {
                is_same_build(existing, package).then(|| {
                    Locked {
                        version: package.version.clone(),
                        repo: None,
                        pkg_id: None,
                        family: None,
                        url: Some(package.download_url.clone()),
                        bsum: package.bsum.clone(),
                        layout: None,
                    }
                })
            }
        };
        if let Some(locked) = locked {
            diff.in_sync.push(format!("{} (local)", pkg.name));
            diff.to_lock.push((pkg.name.clone(), locked));
            return Ok(());
        }
    }

    let (package, at) = match planned {
        Ok(planned) => planned,
        Err(e) => {
            not_found(format!("{} ({e})", pkg.name));
            return Ok(());
        }
    };
    let target = recipe::target(pkg, package, &at, installed.clone());
    match installed {
        Some(_) => diff.to_update.push((pkg.clone(), target)),
        None => diff.to_install.push((pkg.clone(), target)),
    }
    Ok(())
}

/// Whether `existing` is the download that `locked` records.
fn is_locked_install(existing: &InstalledPackage, locked: &Locked) -> bool {
    locked.url.is_some()
        && existing.version == locked.version
        && existing.download_url == locked.url
        && has_locked_sum(existing, locked)
}

/// Whether `existing` is the build that `package` downloads, by version and
/// checksum, wherever it was downloaded from. A build moved to another mirror
/// is not installed again.
pub(crate) fn is_same_build(existing: &InstalledPackage, package: &Package) -> bool {
    existing.version == package.version
        && package
            .bsum
            .as_deref()
            .zip(existing.checksum.as_deref())
            .is_some_and(|(want, have)| want.eq_ignore_ascii_case(have))
}

/// Keep the first matching identity, but compare against its requested
/// version when retained. Otherwise a new release replaces the linked row.
fn preferred_install<'a>(
    rows: impl Iterator<Item = &'a InstalledPackage>,
    version: Option<&str>,
) -> Option<&'a InstalledPackage> {
    let mut installed = rows.filter(|row| row.is_installed);
    let first = installed.next()?;
    let key = installed_identity(first);
    std::iter::once(first)
        .chain(installed.filter(|row| installed_identity(*row) == key))
        .min_by_key(|row| (Some(row.version.as_str()) != version, row.unlinked))
}

// Match the installed database's NOCASE columns. Only the declaration
// can narrow the initial search, before a URL or command is resolved.
fn matches_selector(want: Option<&str>, have: Option<&str>) -> bool {
    want.is_none_or(|want| have.is_some_and(|have| want.eq_ignore_ascii_case(have)))
}

fn installed_local(
    diesel_db: &DieselDatabase,
    name: &str,
    selector: Option<&ResolvedPackage>,
    version: Option<&str>,
) -> SoarResult<Option<InstalledPackage>> {
    let family = selector.and_then(|pkg| pkg.family.as_deref());
    let installed: Vec<InstalledPackage> = diesel_db
        .with_conn(|conn| {
            CoreRepository::list_filtered(
                conn,
                Some("local"),
                Some(name),
                selector.and_then(declared_pkg_id),
                None,
                Some(true),
                None,
                None,
                Some(SortDirection::Asc),
            )
        })?
        .into_iter()
        .filter(|ip| matches_selector(family, ip.pkg_family.as_deref()))
        .map(Into::into)
        .collect();
    Ok(preferred_install(installed.iter(), version).cloned())
}

/// A command's URL and size describe the version it reports. Never relabel
/// that download. A mismatch invalidates the plan. An unavailable release
/// is local to this package, just as for a command without a declared version.
pub(crate) fn declared_release(
    pkg: &ResolvedPackage,
    command: &str,
    version: &str,
    unavailable: impl FnOnce(String),
) -> SoarResult<Option<ResolvedRelease>> {
    let result = match run_version_command(command) {
        Ok(result) => result,
        Err(e) => {
            unavailable(format!("{} (version_command failed: {e})", pkg.name));
            return Ok(None);
        }
    };
    let reported = result.version.as_str();
    if version.strip_prefix('v').unwrap_or(version)
        != reported.strip_prefix('v').unwrap_or(reported)
    {
        return Err(SoarError::Custom(format!(
            "{} declares version {version}, but version_command returned {reported}. \
             Make the command return the declared version or omit version to follow the command.",
            pkg.name
        )));
    }
    let download_url = match (result.download_url, &pkg.url) {
        (Some(url), _) => url,
        (None, Some(url)) => substitute_placeholders(url, Some(version), pkg.arch_map.as_ref()),
        (None, None) => {
            unavailable(format!(
                "{} (version_command returned no URL for {version} and no url field is configured)",
                pkg.name
            ));
            return Ok(None);
        }
    };
    Ok(Some(ResolvedRelease {
        version: version.to_owned(),
        download_url,
        size: result.size,
    }))
}

/// A command or lock can supply a download for a different project.
/// That is an unresolved replacement, not permission to prune the old one.
fn local_download(
    pkg: &ResolvedPackage,
    url: &str,
    version: Option<&str>,
    not_found: &mut impl FnMut(String),
) -> SoarResult<Option<UrlPackage>> {
    let package = UrlPackage::from_remote(
        url,
        Some(&pkg.name),
        version,
        pkg.pkg_type.as_deref(),
        declared_pkg_id(pkg),
    )?;
    if !matches_selector(pkg.family.as_deref(), package.pkg_family.as_deref()) {
        not_found(format!(
            "{} (download does not match the declared family)",
            pkg.name
        ));
        return Ok(None);
    }
    Ok(Some(package))
}

fn handle_local_package(
    pkg: &ResolvedPackage,
    stav: bool,
    diesel_db: &DieselDatabase,
    diff: &mut ApplyDiff,
    not_found: &mut impl FnMut(String),
) -> SoarResult<()> {
    let version = pkg
        .version
        .as_deref()
        .map(|v| v.strip_prefix('v').unwrap_or(v))
        .or_else(|| pkg.locked.as_ref().map(|l| l.version.as_str()));
    let installed = installed_local(diesel_db, &pkg.name, Some(pkg), version)?;

    // What the lock records is installed as it was, without asking the
    // source again.
    if pkg.version.is_none()
        && let Some(locked) = &pkg.locked
        && let Some(url) = &locked.url
    {
        if let Some(ref existing) = installed
            && existing.version == locked.version
            && existing.download_url.as_deref() == Some(url.as_str())
            && keeps_locked_build(pkg, existing, locked)
        {
            local_in_sync(diff, pkg, existing);
            return Ok(());
        }
        let mut pkg = pkg.clone();
        pkg.bsum = pkg.bsum.or_else(|| locked.bsum.clone());
        let Some(url_pkg) = local_download(&pkg, url, Some(&locked.version), not_found)? else {
            return Ok(());
        };
        let target = create_url_install_target(&url_pkg, &pkg, installed.clone());
        match installed {
            Some(_) => diff.to_update.push((pkg, target)),
            None => diff.to_install.push((pkg, target)),
        }
        return Ok(());
    }

    if let Some(ref cmd) = pkg.version_command {
        if let Some(ref declared) = pkg.version {
            let normalized = declared.strip_prefix('v').unwrap_or(declared);
            if let Some(ref existing) = installed
                && existing.version == normalized
            {
                diff.in_sync.push(format!("{} (local)", pkg.name));
                return Ok(());
            }
            if stav {
                let Some(release) = declared_release(pkg, cmd, declared, &mut *not_found)? else {
                    return Ok(());
                };
                let Some(mut url_pkg) = local_download(
                    pkg,
                    &release.download_url,
                    Some(&release.version),
                    not_found,
                )?
                else {
                    return Ok(());
                };
                url_pkg.size = release.size;
                return push_url_status(&url_pkg, pkg, diesel_db, diff);
            }
        }

        let result = match run_version_command(cmd) {
            Ok(r) => r,
            Err(e) => {
                warn!("Failed to run version_command for {}: {}", pkg.name, e);
                not_found(format!("{} (version_command failed: {})", pkg.name, e));
                return Ok(());
            }
        };

        let version = result
            .version
            .strip_prefix('v')
            .unwrap_or(&result.version)
            .to_string();

        let download_url = result.download_url.or_else(|| {
            pkg.url
                .as_ref()
                .map(|url| substitute_placeholders(url, Some(&version), pkg.arch_map.as_ref()))
        });

        if let Some(ref existing) = installed
            && existing.version == version
            && download_url
                .as_deref()
                .is_none_or(|url| !is_other_download(existing, url))
        {
            let declared = pkg
                .version
                .as_ref()
                .map(|s| s.strip_prefix('v').unwrap_or(s));
            if declared != Some(version.as_str()) {
                diff.pending_version_updates
                    .push((pkg.name.clone(), version.clone()));
            }
            local_in_sync(diff, pkg, existing);
            return Ok(());
        }

        let Some(download_url) = download_url else {
            not_found(format!(
                "{} (version_command returned no URL and no url field configured)",
                pkg.name
            ));
            return Ok(());
        };

        let Some(mut url_pkg) = local_download(pkg, &download_url, Some(&version), not_found)?
        else {
            return Ok(());
        };
        url_pkg.size = result.size;

        push_url_status(&url_pkg, pkg, diesel_db, diff)?;
        return Ok(());
    }

    if pkg.has_forge_source() {
        if let Some(ref declared) = pkg.version {
            let normalized = declared.strip_prefix('v').unwrap_or(declared);
            if let Some(ref existing) = installed
                && existing.version == normalized
            {
                diff.in_sync.push(format!("{} (local)", pkg.name));
                return Ok(());
            }
        }

        let source = match ReleaseSource::from_resolved(pkg) {
            Ok(Some(source)) => source,
            Ok(None) => return Ok(()),
            Err(e) => {
                not_found(format!("{} ({})", pkg.name, e));
                return Ok(());
            }
        };

        // A floating declaration keeps what is installed from this source, so
        // only `soar update` asks the forge for a newer release. A download
        // does not tell whether it was a prerelease, so it is only locked when
        // the declaration accepts one.
        if pkg.floats_on_forge()
            && let Some(ref existing) = installed
            && existing
                .download_url
                .as_deref()
                .is_some_and(|url| source.accepts_download_url(url))
        {
            if pkg.include_prerelease == Some(true) {
                local_in_sync(diff, pkg, existing);
            } else {
                diff.in_sync.push(format!("{} (local)", pkg.name));
            }
            return Ok(());
        }

        let release = match source.resolve_version(pkg.version.as_deref()) {
            Ok(r) => r,
            Err(e) => {
                warn!("Failed to resolve release for {}: {}", pkg.name, e);
                not_found(format!("{} ({})", pkg.name, e));
                return Ok(());
            }
        };
        let version = release
            .version
            .strip_prefix('v')
            .unwrap_or(&release.version)
            .to_string();

        let Some(url_pkg) = local_download(pkg, &release.download_url, Some(&version), not_found)?
        else {
            return Ok(());
        };

        push_url_status(&url_pkg, pkg, diesel_db, diff)?;
        return Ok(());
    }

    if let Some(ref url) = pkg.url {
        if let Some(ref declared) = pkg.version {
            let normalized = declared.strip_prefix('v').unwrap_or(declared);
            if let Some(ref existing) = installed
                && existing.version == normalized
            {
                diff.in_sync.push(format!("{} (local)", pkg.name));
                return Ok(());
            }
        }

        let url = substitute_placeholders(url, pkg.version.as_deref(), pkg.arch_map.as_ref());
        let Some(url_pkg) = local_download(pkg, &url, pkg.version.as_deref(), not_found)? else {
            return Ok(());
        };

        push_url_status(&url_pkg, pkg, diesel_db, diff)?;
    }

    Ok(())
}

/// Whether `installed` is known to come from another download than `url`.
/// An install that recorded no URL, such as one pulled from GHCR, is not
/// known to.
fn is_other_download(installed: &InstalledPackage, url: &str) -> bool {
    installed
        .download_url
        .as_deref()
        .is_some_and(|from| !from.is_empty() && from != url)
}

/// Whether `installed` is not known to be the build of the declared `bsum`.
/// An install that recorded no checksum is not, so it is installed again and
/// verified. The install records the checksum, so this happens once.
fn is_other_checksum(installed: &InstalledPackage, bsum: Option<&str>) -> bool {
    bsum.is_some_and(|want| {
        installed
            .checksum
            .as_deref()
            .is_none_or(|have| !want.trim().eq_ignore_ascii_case(have))
    })
}

/// Adds a URL package to the diff by how it compares with what is installed.
fn push_url_status(
    url_pkg: &UrlPackage,
    pkg: &ResolvedPackage,
    diesel_db: &DieselDatabase,
    diff: &mut ApplyDiff,
) -> SoarResult<()> {
    match check_url_package_status(url_pkg, pkg, diesel_db)? {
        UrlPackageStatus::ToInstall(target) => diff.to_install.push((pkg.clone(), target)),
        UrlPackageStatus::ToUpdate(target) => diff.to_update.push((pkg.clone(), target)),
        UrlPackageStatus::InSync(installed) => local_in_sync(diff, pkg, &installed),
    }
    Ok(())
}

fn check_url_package_status(
    url_pkg: &UrlPackage,
    pkg: &ResolvedPackage,
    diesel_db: &DieselDatabase,
) -> SoarResult<UrlPackageStatus> {
    let installed_packages: Vec<InstalledPackage> = diesel_db
        .with_conn(|conn| {
            CoreRepository::list_filtered(
                conn,
                Some("local"),
                Some(&url_pkg.pkg_name),
                url_pkg.pkg_id.as_deref(),
                None,
                None,
                None,
                None,
                Some(SortDirection::Asc),
            )
        })?
        .into_iter()
        .filter(|ip| matches_selector(pkg.family.as_deref(), ip.pkg_family.as_deref()))
        .map(Into::into)
        .collect();

    // A name alone is not an identity: the family says which source this
    // install came from, and only a matching one is the same package. An
    // install of this exact URL is too, under the family it was installed
    // with, which can name its portable directory.
    let installed = preferred_install(
        installed_packages.iter().filter(|ip| {
            ip.pkg_family == url_pkg.pkg_family
                || (!url_pkg.url.is_empty() && ip.download_url.as_deref() == Some(&url_pkg.url))
        }),
        Some(&url_pkg.version),
    )
    .cloned();

    if let Some(existing) = installed {
        if url_pkg.version != existing.version
            || is_other_download(&existing, &url_pkg.url)
            || (!pkg.skips_verify() && is_other_checksum(&existing, pkg.bsum.as_deref()))
        {
            let target = create_url_install_target(url_pkg, pkg, Some(existing));
            Ok(UrlPackageStatus::ToUpdate(target))
        } else {
            Ok(UrlPackageStatus::InSync(Box::new(existing)))
        }
    } else {
        let existing_install = installed_packages.into_iter().next();
        let target = create_url_install_target(url_pkg, pkg, existing_install);
        Ok(UrlPackageStatus::ToInstall(target))
    }
}

pub(crate) fn create_install_target(
    resolved: &ResolvedPackage,
    package: Package,
    existing: Option<InstalledPackage>,
) -> InstallTarget {
    InstallTarget {
        package,
        existing_install: existing,
        pinned: resolved.pinned,
        keep_others: false,
        profile: resolved.profile.clone(),
        portable: resolved.portable.as_ref().and_then(|p| p.path.clone()),
        portable_home: resolved.portable.as_ref().and_then(|p| p.home.clone()),
        portable_config: resolved.portable.as_ref().and_then(|p| p.config.clone()),
        portable_share: resolved.portable.as_ref().and_then(|p| p.share.clone()),
        portable_cache: resolved.portable.as_ref().and_then(|p| p.cache.clone()),
        entrypoint: resolved.entrypoint.clone(),
        binaries: resolved.binaries.clone(),
        zsync: None,
        integrate: false,
        nested_extract: resolved.nested_extract.clone(),
        extract_root: resolved.extract_root.clone(),
        hooks: resolved.hooks.clone(),
        build: resolved.build.clone(),
        sandbox: resolved.sandbox.clone(),
        arch_map: resolved.arch_map.clone(),
        desktop_integration: resolved.desktop_integration,
        arch_check: resolved.arch_check,
        skip_arch_check: false,
        no_verify: resolved.skips_verify(),
    }
}

fn create_url_install_target(
    url_pkg: &UrlPackage,
    resolved: &ResolvedPackage,
    existing: Option<InstalledPackage>,
) -> InstallTarget {
    let mut package = url_pkg.to_package();
    package.bsum = resolved.bsum.as_ref().map(|s| s.trim().to_lowercase());
    if let Some(existing) = &existing
        && !url_pkg.url.is_empty()
        && existing.download_url.as_deref() == Some(&url_pkg.url)
    {
        package.pkg_family = existing.pkg_family.clone();
    }
    InstallTarget {
        package,
        existing_install: existing,
        pinned: resolved.pinned,
        keep_others: false,
        profile: resolved.profile.clone(),
        portable: resolved.portable.as_ref().and_then(|p| p.path.clone()),
        portable_home: resolved.portable.as_ref().and_then(|p| p.home.clone()),
        portable_config: resolved.portable.as_ref().and_then(|p| p.config.clone()),
        portable_share: resolved.portable.as_ref().and_then(|p| p.share.clone()),
        portable_cache: resolved.portable.as_ref().and_then(|p| p.cache.clone()),
        entrypoint: resolved.entrypoint.clone(),
        binaries: resolved.binaries.clone(),
        zsync: None,
        integrate: false,
        nested_extract: resolved.nested_extract.clone(),
        extract_root: resolved.extract_root.clone(),
        hooks: resolved.hooks.clone(),
        build: resolved.build.clone(),
        sandbox: resolved.sandbox.clone(),
        arch_map: resolved.arch_map.clone(),
        desktop_integration: resolved.desktop_integration,
        arch_check: resolved.arch_check,
        skip_arch_check: false,
        no_verify: resolved.skips_verify(),
    }
}

#[cfg(test)]
#[path = "apply_tests.rs"]
mod tests;
