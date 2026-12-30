use std::{
    collections::HashSet,
    fs::{self, File},
    io::{BufReader, Read},
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicU32, Ordering},
    },
    time::Duration,
};

use minisign_verify::{PublicKey, Signature};
use soar_config::{
    config::{Config, resolve_mode_path},
    packages::PortableConfig,
    utils::default_install_patterns,
};
use soar_core::{
    SoarResult,
    constants::INSTALL_MARKER_FILE,
    database::{
        connection::{DieselDatabase, MetadataManager},
        models::{InstalledPackage, Package},
    },
    error::{ErrorContext, SoarError},
    package::{
        install::{
            InstallMarker, InstallTarget, PackageInstaller, checksummed_binary,
            holds_resumable_download, main_binary,
        },
        local::LocalPackage,
        onelf_sets,
        query::PackageQuery,
        remove::{make_tree_writable, remove_desktop_links, remove_install_links},
        update::{remove_old_versions_with, remove_replaced_build},
        url::UrlPackage,
    },
};
use soar_db::{
    models::types::FileStamp,
    repository::{
        core::{CoreRepository, SortDirection},
        metadata::{MetadataRepository, narrow_by_pkg_id},
    },
};
use soar_dl::error::DownloadError;
use soar_events::{InstallStage, SoarEvent, UpdateCleanupStage, VerifyStage};
use soar_package::{
    app_entries,
    formats::common::{PendingPortableLinks, integrate_pending_package},
};
use soar_utils::{
    elf,
    hash::{calculate_checksum, hash_string},
    lock::FileLock,
    path::{is_safe_component, is_same_path},
    pattern::apply_sig_variants,
    version::compare_releases,
};
use tokio::sync::Semaphore;
use tracing::{debug, trace, warn};

use crate::{
    FailedInfo, InstallOptions, InstallReport, InstalledInfo, ResolveResult, SoarContext,
    progress::{create_progress_bridge, next_op_id},
    utils::{
        PendingCommands, has_desktop_integration, installed_identity, link_commands,
        link_shared_files, remove_stale_links, retire_commands, with_command_slots,
    },
};

/// Build an install target for a package the caller has already chosen, at
/// the `version` its query names.
///
/// Resolving it again by name would pose the same ambiguous question that the
/// choice just answered.
pub fn target_for(
    ctx: &SoarContext,
    package: Package,
    version: Option<&str>,
    options: &InstallOptions,
) -> SoarResult<ResolveResult> {
    if let Some(version) = version
        && !package.has_version(version)
    {
        return Ok(ResolveResult::NotFound(format!(
            "{}@{version}",
            package.pkg_name
        )));
    }
    let diesel_db = ctx.diesel_core_db()?.clone();
    let pinned = version.is_some();
    // A named version is installed beside the others, as it is without a
    // choice to make.
    let keep_others = pinned || options.keep;
    let package = package.resolve(version);
    let existing_install: Option<InstalledPackage> = diesel_db
        .with_conn(|conn| {
            CoreRepository::list_filtered(
                conn,
                Some(&package.repo_name),
                Some(&package.pkg_name),
                package.pkg_id.as_deref(),
                None,
                None,
                None,
                None,
                None,
            )
        })?
        .into_iter()
        // The query cannot narrow by family, and an uninstalled row of the
        // same name would otherwise stand in for the installed one.
        .filter(|ip| ip.pkg_family.as_deref() == package.pkg_family.as_deref())
        // A kept version is not the install this one replaces.
        .find(|ip| ip.is_installed && (!keep_others || ip.version == package.version))
        .map(Into::into);
    if let Some(installed) = existing_install
        .as_ref()
        .filter(|ip| ip.version == package.version && !options.force)
    {
        return Ok(ResolveResult::AlreadyInstalled {
            pkg_name: installed.pkg_name.clone(),
            repo_name: installed.repo_name.clone(),
            version: installed.version.clone(),
            requested: None,
        });
    }
    Ok(ResolveResult::Resolved(vec![InstallTarget {
        package,
        existing_install,
        pinned,
        keep_others,
        profile: None,
        ..Default::default()
    }]))
}

/// Resolve package queries into install targets or ambiguity results.
///
/// For each query string, returns a [`ResolveResult`] indicating whether the
/// package was resolved, is ambiguous (multiple candidates), not found, or
/// already installed.
pub async fn resolve_packages(
    ctx: &SoarContext,
    packages: &[String],
    options: &InstallOptions,
) -> SoarResult<Vec<ResolveResult>> {
    debug!(count = packages.len(), "resolving packages for install");
    let metadata_mgr = ctx.metadata_manager().await?;
    let diesel_db = ctx.diesel_core_db()?;

    let mut results = Vec::with_capacity(packages.len());

    for package in packages {
        if LocalPackage::is_local(package) {
            results.push(resolve_local_package(diesel_db, package, options)?);
            continue;
        }

        if options.integrate {
            return Err(SoarError::Custom(format!(
                "--integrate only works with local files, not '{package}'"
            )));
        }

        if UrlPackage::is_remote(package) {
            results.push(resolve_url_package(diesel_db, package, options)?);
            continue;
        }

        let query = PackageQuery::try_from(package.as_str())?;

        if query.name.is_none() && query.pkg_id.is_some() {
            results.push(resolve_by_pkg_id(metadata_mgr, diesel_db, &query, options)?);
            continue;
        }

        results.push(resolve_normal(
            metadata_mgr,
            diesel_db,
            package,
            &query,
            options,
        )?);
    }

    Ok(results)
}

fn resolve_url_package(
    diesel_db: &DieselDatabase,
    package: &str,
    options: &InstallOptions,
) -> SoarResult<ResolveResult> {
    let url_pkg = UrlPackage::from_remote(
        package,
        options.name_override.as_deref(),
        options.version_override.as_deref(),
        options.pkg_type_override.as_deref(),
        None,
    )?;

    resolve_synthetic_target(diesel_db, url_pkg.to_package(), options)
}

fn resolve_local_package(
    diesel_db: &DieselDatabase,
    package: &str,
    options: &InstallOptions,
) -> SoarResult<ResolveResult> {
    let local_pkg = LocalPackage::from_path(
        package,
        options.name_override.as_deref(),
        options.version_override.as_deref(),
        options.pkg_type_override.as_deref(),
        None,
    )?;

    resolve_synthetic_target(diesel_db, local_pkg.to_package(), options)
}

/// Build an install target for a synthetic (`local` repo) package, honoring
/// the already-installed / `--force` checks. Shared by URL/GHCR and local-file
/// installs.
fn resolve_synthetic_target(
    diesel_db: &DieselDatabase,
    mut package: Package,
    options: &InstallOptions,
) -> SoarResult<ResolveResult> {
    // An install of this exact URL is this package, whatever soar would name
    // the URL now. Its name and family also name its portable directory. A
    // name given with `--name` still decides. A GHCR package records no URL,
    // so an empty one names nothing.
    if !package.download_url.is_empty() && options.name_override.is_none() {
        let same_source = diesel_db
            .with_conn(|conn| CoreRepository::find_by_download_url(conn, &package.download_url))?
            .into_iter()
            .map(Into::into)
            .filter(|ip: &InstalledPackage| {
                ip.is_installed
                    && ip.repo_name == "local"
                    && package.pkg_id.as_deref().is_none_or(|wanted| {
                        ip.pkg_id
                            .as_deref()
                            .is_some_and(|id| id.eq_ignore_ascii_case(wanted))
                    })
            })
            .min_by_key(|ip| (ip.version != package.version, ip.unlinked));
        if let Some(source) = same_source {
            package.pkg_name = source.pkg_name;
            package.pkg_family = source.pkg_family;
            // An older install can carry a package id, which stays with it.
            package.pkg_id = package.pkg_id.or(source.pkg_id);
        }
    }

    let installed_packages: Vec<InstalledPackage> = diesel_db
        .with_conn(|conn| {
            CoreRepository::list_filtered(
                conn,
                Some("local"),
                Some(&package.pkg_name),
                package.pkg_id.as_deref(),
                None,
                None,
                None,
                None,
                Some(SortDirection::Asc),
            )
        })?
        .into_iter()
        .map(Into::into)
        .filter(|ip: &InstalledPackage| {
            match (&ip.pkg_family, &package.pkg_family) {
                (Some(a), Some(b)) => a.eq_ignore_ascii_case(b),
                (a, b) => a == b,
            }
        })
        .collect();

    // Releases of one URL share a family, and old ones can stay installed.
    // The requested release is the install it means, and the active one is
    // what a new release replaces.
    let installed_pkg = installed_packages
        .iter()
        .filter(|ip| ip.is_installed)
        .min_by_key(|ip| {
            (
                ip.download_url.as_deref() != Some(package.download_url.as_str()),
                ip.version != package.version,
                ip.unlinked,
            )
        });
    if let Some(installed) = installed_pkg {
        package.pkg_family = installed.pkg_family.clone();
    }

    let same_identity = |ip: &InstalledPackage| {
        match (&ip.pkg_id, &package.pkg_id) {
            (Some(a), Some(b)) => a.eq_ignore_ascii_case(b),
            (a, b) => a == b,
        }
    };

    if let Some(installed) = installed_pkg
        && !options.force
    {
        // A URL without a version may serve the installed build again.
        let another_release = same_identity(installed)
            && installed.version != package.version
            && package.version != "unknown";
        // Only a numbered release is offered as the replacement.
        let other_release =
            another_release && package.version.starts_with(|c: char| c.is_ascii_digit());
        if !(options.keep && another_release) {
            return Ok(ResolveResult::AlreadyInstalled {
                pkg_name: installed.pkg_name.clone(),
                repo_name: installed.repo_name.clone(),
                version: installed.version.clone(),
                requested: other_release.then(|| package.version.clone()),
            });
        }
    }

    // A kept release is not replaced, so only an install of this release is.
    let existing_install = if options.keep {
        installed_pkg
            .filter(|ip| same_identity(ip) && ip.version == package.version)
            .cloned()
    } else {
        installed_pkg
            .cloned()
            .or_else(|| installed_packages.into_iter().next())
    };

    Ok(ResolveResult::Resolved(vec![InstallTarget {
        package,
        existing_install,
        pinned: false,
        keep_others: options.keep,
        profile: None,
        integrate: options.integrate,
        ..Default::default()
    }]))
}

fn resolve_by_pkg_id(
    metadata_mgr: &MetadataManager,
    diesel_db: &DieselDatabase,
    query: &PackageQuery,
    options: &InstallOptions,
) -> SoarResult<ResolveResult> {
    let installed_packages: Vec<InstalledPackage> = diesel_db
        .with_conn(|conn| {
            CoreRepository::list_filtered(
                conn,
                query.repo_name.as_deref(),
                query.name.as_deref(),
                query.pkg_id.as_deref(),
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

    let repo_pkgs: Vec<Package> = if let Some(ref repo_name) = query.repo_name {
        metadata_mgr
            .query_repo(repo_name, |conn| {
                MetadataRepository::find_filtered(
                    conn,
                    None,
                    query.pkg_id.as_deref(),
                    query.family.as_deref(),
                    None,
                    None,
                    None,
                )
            })?
            .unwrap_or_default()
            .into_iter()
            .map(|p| {
                let mut pkg: Package = p.into();
                pkg.repo_name = repo_name.clone();
                pkg
            })
            .collect()
    } else {
        metadata_mgr.query_all_flat(|repo_name, conn| {
            let pkgs = MetadataRepository::find_filtered(
                conn,
                None,
                query.pkg_id.as_deref(),
                query.family.as_deref(),
                None,
                None,
                None,
            )?;
            Ok(pkgs
                .into_iter()
                .map(|p| {
                    let mut pkg: Package = p.into();
                    pkg.repo_name = repo_name.to_string();
                    pkg
                })
                .collect())
        })?
    };

    let repo_pkgs: Vec<Package> = if let Some(ref version) = query.version {
        repo_pkgs
            .into_iter()
            .filter(|p| p.has_version(version))
            .collect()
    } else {
        newest_per_identity(repo_pkgs)
    };

    let mut targets = Vec::new();
    for pkg in repo_pkgs {
        let pkg = pkg.resolve(query.version.as_deref());

        let existing_install = installed_packages
            .iter()
            .find(|ip| {
                is_same_variant(ip, &pkg) && is_requested_version(&ip.version, query, options, &pkg)
            })
            .cloned();

        if let Some(ref existing) = existing_install
            && existing.is_installed
            && !options.force
        {
            continue;
        }

        targets.push(InstallTarget {
            package: pkg,
            existing_install,
            pinned: query.version.is_some(),
            keep_others: query.version.is_some() || options.keep,
            profile: None,
            ..Default::default()
        });
    }

    Ok(ResolveResult::Resolved(targets))
}

fn resolve_normal(
    metadata_mgr: &MetadataManager,
    diesel_db: &DieselDatabase,
    package_name: &str,
    query: &PackageQuery,
    options: &InstallOptions,
) -> SoarResult<ResolveResult> {
    let installed_packages: Vec<InstalledPackage> = diesel_db
        .with_conn(|conn| {
            CoreRepository::list_filtered(
                conn,
                query.repo_name.as_deref(),
                query.name.as_deref(),
                query.pkg_id.as_deref(),
                None,
                None,
                None,
                None,
                Some(SortDirection::Asc),
            )
        })?
        .into_iter()
        .map(Into::<InstalledPackage>::into)
        // A named family is another package than the installed one of a
        // different family, which must not stand in for it.
        .filter(|ip| {
            query.family.as_deref().is_none_or(|family| {
                ip.pkg_family
                    .as_deref()
                    .is_some_and(|f| f.eq_ignore_ascii_case(family))
            })
        })
        .collect();

    let maybe_existing = installed_packages.first().cloned();

    let packages: Vec<Package> = find_packages(metadata_mgr, query, &maybe_existing)?;

    let packages: Vec<Package> = if let Some(ref version) = query.version {
        packages
            .into_iter()
            .filter(|p| p.has_version(version))
            .collect()
    } else {
        packages
    };

    // Several versions of one package are not competing variants, and asking
    // which to install would be asking the same question the caller already
    // answered by naming it. Anything but the newest is chosen with an
    // explicit @version.
    let candidates = newest_per_identity(packages);

    match candidates.len() {
        0 => Ok(ResolveResult::NotFound(package_name.to_string())),
        1 => {
            let pkg = candidates.into_iter().next().unwrap();
            // Same name from another repository is a different package, so it
            // must not be mistaken for this one already being installed.
            let installed_pkg = installed_packages.iter().find(|ip| {
                ip.is_installed
                    && is_same_variant(ip, &pkg)
                    && is_requested_version(&ip.version, query, options, &pkg)
            });

            if let Some(installed) = installed_pkg
                && !options.force
            {
                return Ok(ResolveResult::AlreadyInstalled {
                    pkg_name: installed.pkg_name.clone(),
                    repo_name: installed.repo_name.clone(),
                    version: installed.version.clone(),
                    requested: None,
                });
            }

            // Resolved first: a snapshot is asked for by a version other than
            // the one the metadata row carries.
            let pkg = pkg.resolve(query.version.as_deref());

            let existing_install = installed_packages
                .iter()
                .find(|ip| {
                    ip.version == pkg.version
                        && ip.repo_name == pkg.repo_name
                        && ip.pkg_family.as_deref() == pkg.pkg_family.as_deref()
                })
                .cloned();

            Ok(ResolveResult::Resolved(vec![InstallTarget {
                package: pkg,
                existing_install,
                pinned: query.version.is_some(),
                keep_others: query.version.is_some() || options.keep,
                profile: None,
                ..Default::default()
            }]))
        }
        _ => {
            Ok(ResolveResult::Ambiguous(crate::AmbiguousPackage {
                query: package_name.to_string(),
                candidates: candidates
                    .iter()
                    .map(|p| p.resolve(query.version.as_deref()))
                    .collect(),
                version: query.version.clone(),
            }))
        }
    }
}

/// Whether `installed` is the variant `pkg` names: the same name from the
/// same repository, with no other family or id. An install from before a
/// repository dropped package ids keeps its id, so a missing one matches.
fn is_same_variant(installed: &InstalledPackage, pkg: &Package) -> bool {
    let agree = |a: &Option<String>, b: &Option<String>| {
        match (a, b) {
            (Some(a), Some(b)) => a.eq_ignore_ascii_case(b),
            _ => true,
        }
    };
    installed.pkg_name == pkg.pkg_name
        && installed.repo_name == pkg.repo_name
        && agree(&installed.pkg_family, &pkg.pkg_family)
        && agree(&installed.pkg_id, &pkg.pkg_id)
}

/// Whether `installed` is what `query` asks for, as far as its version goes.
///
/// Naming a version asks for that version, so another installed version does
/// not satisfy the request. Without one, any installed version does, unless
/// `--keep` asks for the version of `pkg` so that another version stays and
/// this one is installed beside it.
fn is_requested_version(
    installed: &str,
    query: &PackageQuery,
    options: &InstallOptions,
    pkg: &Package,
) -> bool {
    query
        .version
        .as_deref()
        .or(options.keep.then_some(pkg.version.as_str()))
        .is_none_or(|version| installed == version)
}

/// The newest version of each distinct package among `packages`.
///
/// A name can carry several versions within a repository and appear in more
/// than one. Only the repository, family and id make two of them different
/// packages worth choosing between; the versions within one are that package
/// over time, and the newest stands for it. Versions that carry no order,
/// such as commit hashes, are told apart by the date they were published.
pub fn newest_per_identity(packages: Vec<Package>) -> Vec<Package> {
    let mut newest: Vec<Package> = Vec::new();
    for pkg in packages {
        let known = newest.iter_mut().find(|p| {
            p.pkg_name == pkg.pkg_name
                && p.pkg_id == pkg.pkg_id
                && p.pkg_family == pkg.pkg_family
                && p.repo_name == pkg.repo_name
        });
        match known {
            Some(known) if compare_releases(release(&pkg), release(known)).is_gt() => *known = pkg,
            Some(_) => {}
            None => newest.push(pkg),
        }
    }
    newest
}

fn release(pkg: &Package) -> (&str, Option<&str>) {
    (&pkg.version, pkg.build_date.as_deref())
}

fn find_packages(
    metadata_mgr: &MetadataManager,
    query: &PackageQuery,
    existing_install: &Option<InstalledPackage>,
) -> SoarResult<Vec<Package>> {
    // Naming a repository is a choice, so it outranks where an existing install
    // happened to come from.
    // If we have an existing install, try to find it in its original repo first
    if let Some(existing) = existing_install
        .as_ref()
        .filter(|_| query.repo_name.is_none())
    {
        let existing_pkgs: Vec<Package> = narrow_by_pkg_id(
            metadata_mgr
                .query_repo(&existing.repo_name, |conn| {
                    MetadataRepository::find_filtered(
                        conn,
                        Some(&existing.pkg_name),
                        None,
                        existing.pkg_family.as_deref(),
                        None,
                        None,
                        None,
                    )
                })?
                .unwrap_or_default(),
            existing.pkg_id.as_deref(),
        )
        .into_iter()
        .map(|p| {
            let mut pkg: Package = p.into();
            pkg.repo_name = existing.repo_name.clone();
            pkg
        })
        .collect();

        if !existing_pkgs.is_empty() {
            return Ok(existing_pkgs);
        }
    }

    if let Some(ref repo_name) = query.repo_name {
        Ok(metadata_mgr
            .query_repo(repo_name, |conn| {
                MetadataRepository::find_filtered(
                    conn,
                    query.name.as_deref(),
                    query.pkg_id.as_deref(),
                    query.family.as_deref(),
                    None,
                    None,
                    None,
                )
            })?
            .unwrap_or_default()
            .into_iter()
            .map(|p| {
                let mut pkg: Package = p.into();
                pkg.repo_name = repo_name.clone();
                pkg
            })
            .collect())
    } else {
        metadata_mgr.query_all_flat(|repo_name, conn| {
            let pkgs = MetadataRepository::find_filtered(
                conn,
                query.name.as_deref(),
                query.pkg_id.as_deref(),
                query.family.as_deref(),
                None,
                None,
                None,
            )?;
            Ok(pkgs
                .into_iter()
                .map(|p| {
                    let mut pkg: Package = p.into();
                    pkg.repo_name = repo_name.to_string();
                    pkg
                })
                .collect())
        })
    }
}

/// Install resolved targets. Emits events through the context's event sink.
///
/// Handles concurrency control, download, verification, symlink creation,
/// desktop integration, and database recording.
pub async fn perform_installation(
    ctx: &SoarContext,
    targets: Vec<InstallTarget>,
    options: &InstallOptions,
) -> SoarResult<InstallReport> {
    install_targets(ctx, targets, options, InstallMode::Install).await
}

/// Update and apply can replace a retained version. Ordinary installs
/// keep their own activation rules even when installing alongside it.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum InstallMode {
    Install,
    Apply,
    Update,
}

/// Run cleanup for the exact target that finished, before reporting it done.
pub(crate) async fn install_targets(
    ctx: &SoarContext,
    targets: Vec<InstallTarget>,
    options: &InstallOptions,
    mode: InstallMode,
) -> SoarResult<InstallReport> {
    debug!(count = targets.len(), "performing installation");
    let diesel_db = ctx.diesel_core_db()?.clone();
    let parallel_limit = ctx.config().parallel_limit.unwrap_or(4);
    let semaphore = Arc::new(Semaphore::new(parallel_limit as usize));

    let installed = Arc::new(Mutex::new(Vec::new()));
    let failed = Arc::new(Mutex::new(Vec::new()));
    let warnings = Arc::new(Mutex::new(Vec::new()));

    let total = targets.len() as u32;
    let completed = Arc::new(AtomicU32::new(0));
    let failed_count = Arc::new(AtomicU32::new(0));

    // Without this the count only appears once the first package is done.
    if total > 1 {
        ctx.events().emit(SoarEvent::BatchProgress {
            completed: 0,
            total,
            failed: 0,
        });
    }

    // Settled before any install starts, so a failed lookup leaves none
    // running unreported.
    let mut targets = targets;
    for target in &mut targets {
        let pkg = &target.package;
        if options.no_desktop {
            target.desktop_integration = Some(false);
        } else if target.desktop_integration.is_none()
            && target
                .existing_install
                .as_ref()
                .is_none_or(|e| !e.is_installed)
        {
            // Another version of the package replaces no install that it
            // could take the setting from, but it is still the same app.
            target.desktop_integration = diesel_db.with_conn(|conn| {
                CoreRepository::installed_desktop_integration(
                    conn,
                    &pkg.repo_name,
                    &pkg.pkg_name,
                    pkg.pkg_id.as_deref(),
                    pkg.pkg_family.as_deref(),
                )
            })?;
        }
        if options.no_arch_check {
            target.arch_check = Some(false);
        } else if target.arch_check.is_none() && target.replaced_package().is_none() {
            // As above, for the arch check.
            target.arch_check = diesel_db.with_conn(|conn| {
                CoreRepository::installed_arch_check(
                    conn,
                    &pkg.repo_name,
                    &pkg.pkg_name,
                    pkg.pkg_id.as_deref(),
                    pkg.pkg_family.as_deref(),
                )
            })?;
        }
    }

    let mut handles = Vec::new();

    for target in targets {
        let permit = semaphore.clone().acquire_owned().await.unwrap();
        let ctx = ctx.clone();
        let db = diesel_db.clone();
        let installed = installed.clone();
        let failed = failed.clone();
        let warnings = warnings.clone();
        let completed = completed.clone();
        let failed_count = failed_count.clone();
        let binary_only = options.binary_only;
        let no_verify = options.no_verify || target.no_verify;
        let cli_portable = PortableConfig {
            path: options.portable.clone(),
            home: options.portable_home.clone(),
            config: options.portable_config.clone(),
            share: options.portable_share.clone(),
            cache: options.portable_cache.clone(),
        };

        let handle = tokio::spawn(async move {
            let result = install_single_package(
                &ctx,
                &target,
                db.clone(),
                binary_only,
                no_verify,
                cli_portable,
                mode,
            )
            .await;

            match result {
                Ok((install_dir, symlinks, shared)) => {
                    if !install_dir.as_os_str().is_empty() {
                        installed.lock().unwrap().push(InstalledInfo {
                            pkg_name: target.package.pkg_name.clone(),
                            pkg_family: target.package.pkg_family.clone(),
                            repo_name: target.package.repo_name.clone(),
                            version: target.package.version.clone(),
                            install_dir,
                            symlinks,
                            shared,
                            notes: target.package.notes.clone(),
                        });
                        if let Err(err) = cleanup(mode, &target, &db, &ctx) {
                            warn!(error = %err, "could not remove the superseded version");
                        }
                    }
                }
                Err(err) => {
                    match err {
                        SoarError::Warning(msg) => {
                            warnings.lock().unwrap().push(msg);
                            let cleaned = cleanup(mode, &target, &db, &ctx);
                            if let Err(err) = cleaned {
                                warn!(error = %err, "could not remove the superseded version");
                            }
                        }
                        _ => {
                            let op_id = next_op_id();
                            ctx.events().emit(SoarEvent::OperationFailed {
                                op_id,
                                pkg_name: target.package.pkg_name.clone(),
                                error: err.to_string(),
                            });
                            failed.lock().unwrap().push(FailedInfo {
                                pkg_name: target.package.pkg_name.clone(),
                                error: err.to_string(),
                            });
                            failed_count.fetch_add(1, Ordering::Relaxed);
                        }
                    }
                }
            }

            let done = completed.fetch_add(1, Ordering::Relaxed) + 1;
            ctx.events().emit(SoarEvent::BatchProgress {
                completed: done,
                total,
                failed: failed_count.load(Ordering::Relaxed),
            });

            drop(permit);
        });
        handles.push(handle);
    }

    for handle in handles {
        handle
            .await
            .map_err(|err| SoarError::Custom(format!("Join handle error: {err}")))?;
    }

    let installed = Arc::try_unwrap(installed).unwrap().into_inner().unwrap();
    let failed = Arc::try_unwrap(failed).unwrap().into_inner().unwrap();
    let warnings = Arc::try_unwrap(warnings).unwrap().into_inner().unwrap();

    Ok(InstallReport {
        installed,
        failed,
        warnings,
    })
}

/// Whether the registry-style "checksum or signature required" integrity gate is
/// inapplicable to this package's source.
/// Exemption only skips the gate; an explicit `bsum` (e.g. a user-provided pin) is still
/// enforced by checksum verification.
fn source_skips_integrity_gate(pkg: &Package) -> bool {
    pkg.repo_name == "local" || pkg.ghcr_pkg.is_some()
}

/// Clear superseded installs after recording the replacement. Only a
/// pruning update reports a version cleanup to the user.
fn cleanup(
    mode: InstallMode,
    target: &InstallTarget,
    db: &DieselDatabase,
    ctx: &SoarContext,
) -> SoarResult<()> {
    let config = ctx.config();
    let pkg = &target.package;
    if target.keep_others {
        // Keeping versions does not keep two builds of the same version.
        // A recipe can change its layout without changing its version, and a
        // URL install can move to another URL.
        let same_version = target
            .existing_install
            .as_ref()
            .filter(|old| old.version == pkg.version);
        if let Some(old) = same_version {
            let bin = config.get_bin_path()?;
            // An install asks for this build in place of the old one, and its
            // record carries the pin.
            let force = mode == InstallMode::Install;
            remove_replaced_build(pkg, old.id, db, force, config, |dir| {
                retire_commands(&bin, dir)
            })?;
            remove_stale_links(&bin, Path::new(&old.installed_path));
        }
        if mode == InstallMode::Install || same_version.is_none() {
            db.with_conn(|conn| {
                CoreRepository::delete_replaced(
                    conn,
                    pkg.pkg_id.as_deref(),
                    pkg.pkg_family.as_deref(),
                    &pkg.pkg_name,
                    &pkg.repo_name,
                )
            })?;
        }
        return Ok(());
    }
    let clean = || {
        // A new layout of the same version has the same identity.
        // Recording did not unlink its predecessor, but cleanup can still
        // remove that directory while a command is shadowed.
        let bin = config.get_bin_path()?;
        remove_old_versions_with(pkg, db, false, config, |dir| retire_commands(&bin, dir))?;
        if let Some(existing) = &target.existing_install {
            remove_stale_links(&config.get_bin_path()?, Path::new(&existing.installed_path));
        }
        Ok(())
    };
    if mode != InstallMode::Update {
        return clean();
    }
    let op_id = next_op_id();
    let emit = |stage| {
        ctx.events().emit(SoarEvent::UpdateCleanup {
            op_id,
            pkg_name: target.package.pkg_name.clone(),
            old_version: target
                .existing_install
                .as_ref()
                .map(|e| e.version.clone())
                .unwrap_or_default(),
            stage,
        });
    };
    emit(UpdateCleanupStage::Removing);
    let result = clean();
    emit(UpdateCleanupStage::Complete {
        size_freed: None,
    });
    result
}

/// Stamps the files a package runs from: its main binary and whatever its
/// commands link to.
///
/// Self-updaters replace the file that is launched, so these are where an
/// outside change shows. The rest of the tree is left out because packages
/// write caches and logs next to themselves.
///
/// An env wrapper is soar's own, so the `bin/` file it runs is stamped in its
/// place. A symlink is followed one hop at a time and every hop is stamped, so
/// repointing any link in a chain shows, as does changing the file at its end.
fn stamp_run_files(
    install_dir: &Path,
    real_bin: &Path,
    symlinks: &[(PathBuf, PathBuf)],
) -> Vec<FileStamp> {
    let wrappers = install_dir.join(".wrappers");
    let mut stamps: Vec<FileStamp> = Vec::new();
    let mut push = |path: &Path| {
        if let Ok(stamp) = FileStamp::of(path)
            && !stamps.iter().any(|s| s.path == stamp.path)
        {
            stamps.push(stamp);
        }
    };
    for path in std::iter::once(real_bin).chain(symlinks.iter().map(|(src, _)| src.as_path())) {
        let path = match (path.strip_prefix(&wrappers), path.file_name()) {
            (Ok(_), Some(name)) => install_dir.join("bin").join(name),
            _ => path.to_path_buf(),
        };
        // Bounded the way the kernel bounds it, so a loop cannot hang here:
        // 40 links followed, plus the file at the end of them.
        let mut hop = path;
        for _ in 0..=40 {
            push(&hop);
            let Ok(target) = fs::read_link(&hop) else {
                break;
            };
            hop = match hop.parent() {
                Some(dir) => dir.join(target),
                None => target,
            };
        }
    }
    stamps
}

/// Only declarations contain path expressions. A reinstall keeps the paths
/// recorded on disk, and command-line paths have already passed through the shell.
fn portable_paths(
    target: &InstallTarget,
    cli: PortableConfig,
    config: &Config,
) -> SoarResult<PortableConfig> {
    if let Some(existing) = target.existing_install.as_ref().filter(|p| p.is_installed) {
        return Ok(PortableConfig {
            path: existing.portable_path.clone(),
            home: existing.portable_home.clone(),
            config: existing.portable_config.clone(),
            share: existing.portable_share.clone(),
            cache: existing.portable_cache.clone(),
        });
    }
    if cli != PortableConfig::default() {
        return Ok(cli);
    }

    let resolve = |path: Option<&str>| -> SoarResult<Option<String>> {
        let Some(path) = path else {
            return Ok(None);
        };
        // An empty value selects soar's default portable directory.
        if path.is_empty() {
            return Ok(Some(String::new()));
        }
        let path = resolve_mode_path(path, config.is_system())?;
        Ok(Some(path.to_string_lossy().into_owned()))
    };
    Ok(PortableConfig {
        path: resolve(target.portable.as_deref())?,
        home: resolve(target.portable_home.as_deref())?,
        config: resolve(target.portable_config.as_deref())?,
        share: resolve(target.portable_share.as_deref())?,
        cache: resolve(target.portable_cache.as_deref())?,
    })
}

/// A retained version can be selected explicitly or become active while
/// confirmation is pending. Check activation under the package lock.
fn has_linked_version(target: &InstallTarget, db: &DieselDatabase) -> SoarResult<bool> {
    let pkg = &target.package;
    let Some(old) = &target.existing_install else {
        return Ok(false);
    };
    let key = installed_identity(pkg);
    if installed_identity(old) != key {
        return Ok(false);
    }
    let linked = db
        .with_conn(|conn| {
            CoreRepository::list_filtered(
                conn,
                Some(&pkg.repo_name),
                Some(&pkg.pkg_name),
                pkg.pkg_id.as_deref(),
                None,
                Some(true),
                None,
                None,
                None,
            )
        })?
        .into_iter()
        .filter(|p| !p.unlinked)
        .map(InstalledPackage::from)
        .any(|p| installed_identity(&p) == key);
    Ok(linked)
}

/// The refusal of a download that is not the build its package names.
fn checksum_refusal(pkg_name: &str, expected: &str, got: &str) -> SoarError {
    SoarError::Custom(format!(
        "Refusing to install {pkg_name}: checksum mismatch, expected {expected}, got {got}. Upstream may have replaced the file (use --no-verify, or `verify = false` in soar.stav, to install it anyway)"
    ))
}

// Reads install_patterns while the OCI path exists; see the field's deprecation.
#[allow(deprecated)]
async fn install_single_package(
    ctx: &SoarContext,
    target: &InstallTarget,
    core_db: DieselDatabase,
    binary_only: bool,
    no_verify: bool,
    cli_portable: PortableConfig,
    mode: InstallMode,
) -> SoarResult<(PathBuf, Vec<(PathBuf, PathBuf)>, Vec<(PathBuf, PathBuf)>)> {
    let op_id = next_op_id();
    let events = ctx.events().clone();
    let dir_name = install_dir_name(&target.package);
    // Every step checks a checksum that the package names, so an unverified
    // install names none. It then records the checksum of what it downloaded.
    let unverified = no_verify.then(|| {
        let mut target = target.clone();
        target.package.bsum = None;
        target
    });
    let target = unverified.as_ref().unwrap_or(target);
    let pkg = &target.package;

    debug!(
        pkg_name = pkg.pkg_name,
        pkg_id = pkg.pkg_id,
        version = pkg.version,
        "installing package"
    );

    // Refused before the lock is taken, not after work has started.
    if !is_safe_component(&pkg.pkg_name) {
        return Err(SoarError::Custom(format!(
            "Refusing to install {}: package name is not a valid path component",
            pkg.pkg_name
        )));
    }

    // Acquire lock with a bounded retry count to avoid hanging on stale locks
    const MAX_LOCK_ATTEMPTS: u32 = 120; // 60 seconds at 500ms intervals
    let mut lock_attempts = 0u32;
    let _package_lock = loop {
        match FileLock::try_acquire(&pkg.pkg_name) {
            Ok(Some(lock)) => break Ok(lock),
            Ok(None) => {
                lock_attempts += 1;
                if lock_attempts == 1 {
                    debug!("waiting for lock on '{}'", pkg.pkg_name);
                }
                if lock_attempts >= MAX_LOCK_ATTEMPTS {
                    break Err(soar_utils::error::LockError::AcquireFailed(format!(
                        "timed out waiting for lock on '{}' after {}s",
                        pkg.pkg_name,
                        MAX_LOCK_ATTEMPTS / 2
                    )));
                }
                tokio::time::sleep(Duration::from_millis(500)).await;
            }
            Err(err) => break Err(err),
        }
    }
    .map_err(|e| SoarError::Custom(format!("Failed to acquire package lock: {}", e)))?;

    // Re-check if package is already installed after acquiring lock
    let freshly_installed = core_db
        .with_conn(|conn| {
            CoreRepository::list_filtered(
                conn,
                Some(&pkg.repo_name),
                Some(&pkg.pkg_name),
                pkg.pkg_id.as_deref(),
                Some(&pkg.version),
                Some(true),
                None,
                None,
                Some(SortDirection::Asc),
            )
        })?
        .into_iter()
        // The query cannot narrow by family, so it is compared here: two
        // packages sharing a name in one batch are still two packages.
        //
        // The row being replaced is not somebody else's install. A rolling
        // build keeps one version across every build, so without this an
        // update of one would look like an install that already happened.
        .find(|ip| {
            ip.is_installed
                && ip.pkg_family.as_deref() == pkg.pkg_family.as_deref()
                && Some(u64::from(ip.id.unsigned_abs()))
                    != target
                        .existing_install
                        .as_ref()
                        .filter(|e| e.is_installed)
                        .map(|e| e.id)
        });

    if freshly_installed.is_some() {
        return Ok((PathBuf::new(), Vec::new(), Vec::new()));
    }

    let config = ctx.config();
    let bin_dir = config.get_bin_path()?;

    let skip_integrity_gate = source_skips_integrity_gate(pkg);

    if !no_verify && !skip_integrity_gate && pkg.bsum.is_none() {
        let has_signing = config
            .get_repository(&pkg.repo_name)
            .map(|repo| repo.signature_verification() && repo.pubkey.is_some())
            .unwrap_or(false);
        if !has_signing {
            return Err(SoarError::Custom(format!(
                "Refusing to install {}: no checksum or signature available to verify integrity (use --no-verify to override)",
                pkg.pkg_name
            )));
        }
    }

    // A URL, release, or update feed install pins no checksum, so nothing
    // checks what it serves beyond the connection it arrives over.
    if skip_integrity_gate && pkg.ghcr_pkg.is_none() && pkg.bsum.is_none() {
        let url = pkg.download_url.to_ascii_lowercase();
        if url.starts_with("http://") {
            warn!(
                "{} is downloaded over plain http with no checksum; nothing verifies what arrives",
                pkg.pkg_name
            );
        } else if url.starts_with("https://") {
            warn!(
                "{} has no checksum to verify; only https vouches for what is downloaded",
                pkg.pkg_name
            );
        }
    }

    let install_dir = config
        .get_packages_path(target.profile.clone())?
        .join(dir_name);
    let real_bin = main_binary(pkg, &install_dir);

    let existing = target.existing_install.as_ref();
    // An install publishes its commands, so it is the linked one. An update
    // keeps a variant that was switched away from unlinked.
    let unlinked = mode != InstallMode::Install
        && existing.is_some_and(|p| p.unlinked)
        && !has_linked_version(target, &core_db)?;
    let excludes = existing.and_then(|p| p.install_patterns.as_deref());
    let portable = portable_paths(target, cli_portable, config)?;
    target.validate_post_install_sandbox(config)?;

    let owns_dir = !install_dir.exists()
        || InstallMarker::read_from_dir(&install_dir).is_some_and(|m| m.names_package(pkg))
        || existing.is_some_and(|e| is_same_path(Path::new(&e.installed_path), &install_dir));
    if !owns_dir {
        return Err(SoarError::Custom(format!(
            "{} already exists and was not created by soar. Move it away and try again",
            install_dir.display()
        )));
    }

    let should_cleanup = if let Some(ref existing) = target.existing_install {
        if existing.is_installed {
            true
        } else {
            match InstallMarker::read_from_dir(&install_dir) {
                Some(marker) => {
                    !marker.matches_package(pkg) || !holds_resumable_download(&install_dir)
                }
                None => true,
            }
        }
    } else {
        // A partial download of a build that was verified otherwise is not
        // resumed, or the file could mix two builds.
        InstallMarker::read_from_dir(&install_dir).is_some_and(|m| !m.matches_package(pkg))
    };

    let replaced = target.existing_install.as_ref().filter(|e| e.is_installed);
    // Every publisher in an apply or update batch shares the journal.
    // Even a target without a family can retire a hidden command. An install
    // beside kept versions or another family replaces no install that would
    // put back the command it takes.
    let journaled = mode != InstallMode::Install || target.keep_others || replaced.is_none();
    let mut set_aside = None;
    if replaced.is_some() {
        set_aside = SetAside::new(&install_dir, core_db.clone())?;
    } else if should_cleanup && install_dir.exists() {
        debug!(path = %install_dir.display(), "cleaning up existing installation directory");
        // An archive may ship its directories read-only, and removing an
        // entry needs write permission on the directory holding it.
        make_tree_writable(&install_dir);
        fs::remove_dir_all(&install_dir).map_err(|err| {
            SoarError::Custom(format!(
                "Failed to clean up install directory {}: {}",
                install_dir.display(),
                err
            ))
        })?;
    }

    let install_patterns = excludes.map(|e| e.to_vec()).unwrap_or_else(|| {
        if binary_only {
            let mut patterns = default_install_patterns();
            patterns.extend(
                ["!*.png", "!*.svg", "!*.desktop", "!LICENSE", "!CHECKSUM"]
                    .iter()
                    .map(ToString::to_string),
            );
            patterns
        } else {
            config.install_patterns.clone().unwrap_or_default()
        }
    });
    let install_patterns = apply_sig_variants(install_patterns);

    let progress_callback = create_progress_bridge(events.clone(), op_id, pkg.pkg_name.clone());

    trace!(install_dir = %install_dir.display(), "creating package installer");
    let mut installer = PackageInstaller::new(
        target,
        &install_dir,
        Some(progress_callback),
        core_db.clone(),
        install_patterns.to_vec(),
        config.clone(),
        events.clone(),
        op_id,
    )
    .await?;
    let mut pending_install = set_aside
        .is_none()
        .then(|| PendingInstall::new(&install_dir, core_db.clone(), config.clone()));
    let mut kept_links = replaced
        .filter(|_| !journaled)
        .map(|e| KeptLinks::new(&bin_dir, Path::new(&e.installed_path), &install_dir));
    let mut pending_commands = journaled.then(PendingCommands::default);

    let downloaded_checksum = installer.download_package().await.map_err(|err| {
        match err {
            SoarError::DownloadError(DownloadError::ChecksumMismatch {
                expected,
                got,
            }) => checksum_refusal(&pkg.pkg_name, &expected, &got),
            err => err,
        }
    })?;

    let mut verified_sig_count = 0usize;
    if let Some(repository) = config.get_repository(&pkg.repo_name) {
        if repository.signature_verification() {
            events.emit(SoarEvent::Verifying {
                op_id,
                pkg_name: pkg.pkg_name.clone(),
                stage: VerifyStage::Signature,
            });

            if let Some(ref pubkey) = repository.pubkey {
                verified_sig_count = verify_signatures(pubkey, &install_dir)?;
            } else {
                warn!(
                    "{} - Signature verification skipped as no pubkey was found.",
                    pkg.pkg_name
                );
            }
        }
    } else {
        cleanup_sig_files(&install_dir);
    }

    if !no_verify && !skip_integrity_gate && pkg.bsum.is_none() && verified_sig_count == 0 {
        return Err(SoarError::Custom(format!(
            "Refusing to install {}: no checksum and no valid signature found to verify integrity (use --no-verify to override)",
            pkg.pkg_name
        )));
    }

    if !no_verify {
        events.emit(SoarEvent::Verifying {
            op_id,
            pkg_name: pkg.pkg_name.clone(),
            stage: VerifyStage::Checksum,
        });

        // A hook can be what puts the binary of an OCI package in place.
        let final_checksum = match &downloaded_checksum {
            None if pkg.ghcr_pkg.is_some() => {
                checksummed_binary(pkg, &install_dir)
                    .map(calculate_checksum)
                    .transpose()?
            }
            checksum => checksum.clone(),
        };

        match (final_checksum, pkg.bsum.as_ref()) {
            (Some(calculated), Some(expected)) if calculated != *expected => {
                events.emit(SoarEvent::Verifying {
                    op_id,
                    pkg_name: pkg.pkg_name.clone(),
                    stage: VerifyStage::Failed("checksum mismatch".into()),
                });
                return Err(checksum_refusal(&pkg.pkg_name, expected, &calculated));
            }
            (Some(ref calculated), Some(expected)) if calculated == expected => {
                events.emit(SoarEvent::Verifying {
                    op_id,
                    pkg_name: pkg.pkg_name.clone(),
                    stage: VerifyStage::Passed,
                });
            }
            (None, Some(_)) => {
                events.emit(SoarEvent::Verifying {
                    op_id,
                    pkg_name: pkg.pkg_name.clone(),
                    stage: VerifyStage::Failed("checksum unavailable".into()),
                });
                return Err(SoarError::Custom(format!(
                    "Could not verify {}: expected a checksum but none could be computed",
                    pkg.pkg_name
                )));
            }
            _ => {}
        }
    }

    // Checked before any command is published, so a refused install leaves
    // the commands of other packages as they were.
    if !target.skips_arch_check() {
        check_machines(&pkg.pkg_name, &install_dir)?;
    }

    events.emit(SoarEvent::Installing {
        op_id,
        pkg_name: pkg.pkg_name.clone(),
        stage: InstallStage::LinkingBinaries,
    });

    // Only what packages.toml declares: a repository says where its files go
    // through `files`, not through a binary mapping.
    let binaries = target.binaries.clone().filter(|bins| !bins.is_empty());

    let symlinks = link_commands(
        &install_dir,
        &bin_dir,
        pkg.provides.as_deref(),
        &pkg.pkg_name,
        &pkg.version,
        target.entrypoint.as_deref(),
        binaries.as_deref(),
        target.arch_map.as_ref(),
        pkg.files.as_deref(),
        pending_commands.as_mut(),
        true,
    )?;

    let integrable = !symlinks.is_empty() || install_dir.join(&pkg.pkg_name).is_file();
    if !integrable && portable != PortableConfig::default() {
        return Err(SoarError::Custom(format!(
            "{}: portable setup needs a linked command",
            pkg.pkg_name
        )));
    }
    // A variant that is not linked takes the desktop entry of the linked one
    // only when the configuration gives one, as before a package could ask
    // for its own. Turning it off still counts.
    let setting = target.desktop_integration().filter(|&on| !unlinked || !on);
    let desktop = has_desktop_integration(pkg, setting, ctx.config());
    let portable_links = if integrable && (desktop || portable != PortableConfig::default()) {
        events.emit(SoarEvent::Installing {
            op_id,
            pkg_name: pkg.pkg_name.clone(),
            stage: InstallStage::DesktopIntegration,
        });

        let actual_bin = symlinks.first().map(|(src, _)| src.as_path());
        integrate_pending_package(
            &install_dir,
            pkg,
            actual_bin,
            portable.path.as_deref(),
            portable.home.as_deref(),
            portable.config.as_deref(),
            portable.share.as_deref(),
            portable.cache.as_deref(),
            desktop,
            ctx.config(),
        )
        .await?
    } else {
        PendingPortableLinks::default()
    };

    // An onelf package's sets are fetched and kept by soar, so launching it
    // fetches nothing into the onelf cache.
    {
        let binaries: Vec<PathBuf> = symlinks.iter().map(|(src, _)| src.clone()).collect();
        let on_fetch = |label: &str| {
            events.emit(SoarEvent::Installing {
                op_id,
                pkg_name: pkg.pkg_name.clone(),
                stage: InstallStage::FetchingSet(label.to_string()),
            });
        };
        let report = onelf_sets::FetchReport {
            on_fetch: &on_fetch,
            progress: Some(create_progress_bridge(
                events.clone(),
                op_id,
                pkg.pkg_name.clone(),
            )),
        };
        if let Err(err) = onelf_sets::provide_sets(
            ctx.config(),
            target.profile.as_deref(),
            &install_dir,
            &binaries,
            &report,
        ) {
            warn!(
                "could not provide the onelf sets of {}: {err}",
                pkg.pkg_name
            );
        }
    }

    events.emit(SoarEvent::Installing {
        op_id,
        pkg_name: pkg.pkg_name.clone(),
        stage: InstallStage::RecordingDatabase,
    });

    installer.keep_downloaded_checksum(downloaded_checksum);

    // Another target's journal can still hold a command of an install this
    // record deactivates.
    installer.on_command_retirement(retire_commands);
    let recorded = installer
        .record(
            unlinked,
            portable.path.as_deref(),
            portable.home.as_deref(),
            portable.config.as_deref(),
            portable.share.as_deref(),
            portable.cache.as_deref(),
        )
        .await;
    // A record that fails after it marked the new install installed still
    // describes the new files, so they stay.
    let replaced_id = replaced.map(|e| e.id);
    let shared = if recorded.is_ok() || is_recorded(&core_db, pkg, &install_dir, replaced_id) {
        portable_links.keep();
        if let Some(commands) = pending_commands {
            commands.keep();
        }
        if let Some(set_aside) = set_aside.take() {
            set_aside.discard();
        }
        if let Some(pending_install) = pending_install.as_mut() {
            pending_install.done = true;
        }
        if let Some(kept_links) = kept_links.as_mut() {
            kept_links.done = true;
        }
        // An earlier attempt in this directory, or the install this one
        // replaces, can have linked entries that now point at files soar did
        // not adjust, or at nothing. An app that wrote an entry for itself,
        // which the record moved to this install, shows up once, under its
        // own.
        let app_owned = desktop
            && symlinks.first().is_some_and(|(command, _)| {
                ctx.config().get_desktop_path().is_ok_and(|desktop_dir| {
                    app_entries::shows_program(&desktop_dir, &install_dir, command)
                })
            });
        if !desktop || app_owned {
            let replaced_dir = replaced
                .map(|e| Path::new(&e.installed_path))
                .filter(|dir| !is_same_path(dir, &install_dir));
            for dir in [Some(install_dir.as_path()), replaced_dir]
                .into_iter()
                .flatten()
            {
                if let Err(err) = remove_desktop_links(ctx.config(), dir) {
                    warn!(
                        "could not remove the desktop entries of {}: {err}",
                        pkg.pkg_name
                    );
                }
            }
        }
        // Nothing before recording needs man pages or completions. A
        // failed candidate must never displace another package's links.
        link_shared_files(&install_dir, &bin_dir, &ctx.config().completion_shells())
    } else {
        Vec::new()
    };
    let record_id = recorded?;

    installer.run_post_install_hook()?;

    // Taken after the hook, which is the last thing soar does to the files.
    // An integrated file is the user's to replace, so it is not stamped.
    if !target.integrate {
        let stamps = stamp_run_files(&install_dir, &real_bin, &symlinks);
        core_db.with_conn(|conn| CoreRepository::set_file_stamps(conn, record_id, &stamps))?;
    }

    events.emit(SoarEvent::OperationComplete {
        op_id,
        pkg_name: pkg.pkg_name.clone(),
    });

    debug!(
        pkg_name = pkg.pkg_name,
        pkg_id = pkg.pkg_id,
        version = pkg.version,
        "installation complete"
    );
    Ok((install_dir, symlinks, shared))
}

/// Whether an install at `installed_path` lies in the directory that
/// `package` installs into under `packages`, so it has the same identity,
/// layout and profile. Its checksum may not have been known when it was
/// installed, as for a download that only its lock checks.
pub(crate) fn installs_into(installed_path: &str, package: &Package, packages: &Path) -> bool {
    let installed_path = Path::new(installed_path);
    let Some(dir) = installed_path.file_name() else {
        return false;
    };
    if installed_path.parent() != Some(packages) {
        return false;
    }
    let unchecked = Package {
        bsum: None,
        ..package.clone()
    };
    [package, &unchecked]
        .iter()
        .any(|p| dir == install_dir_name(p).as_str())
}

/// The name of the directory that `pkg` installs into.
///
/// It is keyed on the whole identity rather than the artifact's hash. Two
/// repositories shipping byte-identical builds are still two installs, and
/// sharing a directory means removing one deletes the other's files. The
/// layout is part of it too, so laying out the same download another way
/// installs beside the old directory, which stays in use until the new one
/// is complete.
///
/// The version is in the name so a directory can be read at a glance. It is
/// not the identity: the hash still is, since two builds of one version must
/// not collide.
pub(crate) fn install_dir_name(pkg: &Package) -> String {
    let content = pkg
        .bsum
        .as_deref()
        .or(pkg.pkg_id.as_deref())
        .or(pkg.ghcr_pkg.as_deref())
        .unwrap_or(pkg.download_url.as_str());
    let dir_suffix = &hash_string(&format!(
        "{}:{}:{}:{}:{}:{}",
        pkg.repo_name,
        pkg.pkg_family.as_deref().unwrap_or_default(),
        pkg.pkg_name,
        pkg.version,
        content,
        pkg.layout_digest()
    ))[..12];
    if is_safe_component(&pkg.version) {
        format!("{}-{}-{}", pkg.pkg_name, pkg.version, dir_suffix)
    } else {
        format!("{}-{}", pkg.pkg_name, dir_suffix)
    }
}

/// A working install moved aside while its own directory is installed again,
/// so a download or step that fails before the new install is recorded leaves
/// it as it was. Dropped before [`SetAside::discard`], it puts the install
/// back and forgets the pending record of the failed one.
struct SetAside {
    dir: PathBuf,
    aside: PathBuf,
    db: DieselDatabase,
    done: bool,
}

/// The command links of an install that another one replaces. Dropped before
/// the replacement is recorded, it removes the links into the replacement
/// and puts these back where nothing else has taken their place since.
struct KeptLinks {
    bin: PathBuf,
    links: Vec<(PathBuf, PathBuf)>,
    replacement: PathBuf,
    done: bool,
}

impl KeptLinks {
    fn new(bin: &Path, installed: &Path, replacement: &Path) -> Self {
        Self {
            bin: bin.to_path_buf(),
            links: links_into(bin, installed),
            replacement: replacement.to_path_buf(),
            done: false,
        }
    }
}

impl Drop for KeptLinks {
    fn drop(&mut self) {
        if self.done {
            return;
        }
        for (link, _) in links_into(&self.bin, &self.replacement) {
            let _ = fs::remove_file(link);
        }
        for (link, target) in &self.links {
            if link.is_symlink() || link.exists() {
                continue;
            }
            if let Err(err) = std::os::unix::fs::symlink(target, link) {
                warn!("could not put back the link {}: {err}", link.display());
            }
        }
    }
}

impl SetAside {
    /// Moves the install in `dir` aside, if there is one to keep.
    ///
    /// An install left aside by a run that was interrupted is still the one to
    /// keep, unless `dir` holds a complete replacement. Otherwise `dir` holds
    /// what the interrupted run wrote, which is deleted.
    fn new(dir: &Path, db: DieselDatabase) -> SoarResult<Option<Self>> {
        let name = dir.file_name().unwrap_or_default().to_string_lossy();
        let aside = dir.with_file_name(format!(".{name}.replaced"));
        if aside.exists() {
            if is_complete_install(dir) {
                remove_tree(&aside)?;
            } else if dir.exists() {
                remove_tree(dir)?;
            }
        }
        if dir.exists() {
            fs::rename(dir, &aside).with_context(|| format!("moving {} aside", dir.display()))?;
        }
        if !aside.exists() {
            return Ok(None);
        }
        Ok(Some(Self {
            dir: dir.to_path_buf(),
            aside,
            db,
            done: false,
        }))
    }

    /// Deletes the install that was set aside, once its replacement is
    /// complete.
    fn discard(mut self) {
        self.done = true;
        make_tree_writable(&self.aside);
        if let Err(err) = fs::remove_dir_all(&self.aside) {
            warn!("could not remove {}: {err}", self.aside.display());
        }
    }
}

/// Whether `dir` holds an install that was completed: one that soar wrote
/// files into and then recorded, which removes its install marker.
fn is_complete_install(dir: &Path) -> bool {
    !dir.join(INSTALL_MARKER_FILE).exists()
        && fs::read_dir(dir).is_ok_and(|mut entries| entries.next().is_some())
}

fn remove_tree(path: &Path) -> SoarResult<()> {
    make_tree_writable(path);
    fs::remove_dir_all(path).with_context(|| format!("removing {}", path.display()))?;
    Ok(())
}

impl Drop for SetAside {
    fn drop(&mut self) {
        if self.done {
            return;
        }
        if self.dir.exists() {
            make_tree_writable(&self.dir);
            let _ = fs::remove_dir_all(&self.dir);
        }
        if let Err(err) = fs::rename(&self.aside, &self.dir) {
            warn!(
                "could not put {} back from {}: {err}",
                self.dir.display(),
                self.aside.display()
            );
        }
        forget_pending(&self.db, &self.dir);
    }
}

/// The directory and pending record of an install into a directory that held
/// nothing, or only an unfinished install of the same package. Dropped before
/// the install is recorded, it removes both, and the links into the
/// directory, so a failed install leaves nothing behind. A download that a
/// retry can resume is kept with its record.
struct PendingInstall {
    dir: PathBuf,
    db: DieselDatabase,
    config: Config,
    done: bool,
}

impl PendingInstall {
    fn new(dir: &Path, db: DieselDatabase, config: Config) -> Self {
        Self {
            dir: dir.to_path_buf(),
            db,
            config,
            done: false,
        }
    }
}

impl Drop for PendingInstall {
    fn drop(&mut self) {
        if self.done || holds_resumable_download(&self.dir) {
            return;
        }
        let Ok(rows) = self.db.with_conn(CoreRepository::list_all) else {
            return;
        };
        if rows
            .iter()
            .any(|row| row.is_installed && is_same_path(Path::new(&row.installed_path), &self.dir))
        {
            return;
        }
        if let Err(err) = with_command_slots(|| remove_install_links(&self.config, &self.dir, None))
        {
            warn!(
                "could not remove the links into {}: {err}",
                self.dir.display()
            );
        }
        if self.dir.exists() {
            make_tree_writable(&self.dir);
            if let Err(err) = fs::remove_dir_all(&self.dir) {
                warn!("could not remove {}: {err}", self.dir.display());
                return;
            }
        }
        forget_pending(&self.db, &self.dir);
    }
}

/// Deletes the records of unfinished installs into `dir`.
fn forget_pending(db: &DieselDatabase, dir: &Path) {
    let forgotten = db.with_conn(|conn| {
        for pending in CoreRepository::list_broken(conn)? {
            if is_same_path(Path::new(&pending.installed_path), dir) {
                CoreRepository::delete(conn, pending.id)?;
            }
        }
        Ok(())
    });
    if let Err(err) = forgotten {
        warn!(
            "could not forget the failed install at {}: {err}",
            dir.display()
        );
    }
}

/// Whether the database records `pkg` as installed in `dir`, by another
/// record than `replaced`.
fn is_recorded(db: &DieselDatabase, pkg: &Package, dir: &Path, replaced: Option<u64>) -> bool {
    db.with_conn(|conn| {
        CoreRepository::list_filtered(
            conn,
            Some(&pkg.repo_name),
            Some(&pkg.pkg_name),
            pkg.pkg_id.as_deref(),
            None,
            Some(true),
            None,
            None,
            None,
        )
    })
    .is_ok_and(|rows| {
        rows.iter().any(|row| {
            Some(row.id as u64) != replaced && is_same_path(Path::new(&row.installed_path), dir)
        })
    })
}

/// The links in `bin` that lead into `dir`, with what each points at. A link
/// may name `dir` through another path to its parent, and what it points at
/// need not exist.
fn links_into(bin: &Path, dir: &Path) -> Vec<(PathBuf, PathBuf)> {
    let Ok(entries) = fs::read_dir(bin) else {
        return Vec::new();
    };
    let is_dir = |path: &Path| {
        path == dir
            || path.file_name() == dir.file_name()
                && matches!((path.parent(), dir.parent()), (Some(a), Some(b)) if is_same_path(a, b))
    };
    entries
        .flatten()
        .filter_map(|entry| {
            let link = entry.path();
            let target = fs::read_link(&link).ok()?;
            target.ancestors().any(is_dir).then_some((link, target))
        })
        .collect()
}

/// Fails when the ELF programs in `dir` are all built for machines that this
/// system does not run. One that runs here is enough, since an archive can
/// ship programs for several machines. A package without ELF programs is not
/// checked. Without a program that runs here, a directory that cannot be
/// read fails the install, since it can hold the only programs.
fn check_machines(pkg_name: &str, dir: &Path) -> SoarResult<()> {
    let mut foreign = HashSet::new();
    let mut unreadable = None;
    if runs_here(dir, &mut foreign, &mut unreadable) {
        return Ok(());
    }
    if let Some(err) = unreadable {
        return Err(err);
    }
    if foreign.is_empty() {
        return Ok(());
    }
    let mut names: Vec<String> = foreign.into_iter().map(elf::machine_name).collect();
    names.sort();
    Err(SoarError::Custom(format!(
        "Refusing to install {pkg_name}: it is built for {}, which this {} system does not run (use --no-arch-check, or `arch_check = false` in soar.stav, to install it anyway)",
        names.join(", "),
        std::env::consts::ARCH,
    )))
}

/// Whether an ELF program or shared library under `dir`, hidden ones
/// included, runs on this system. The machines of those that do not are
/// collected in `foreign` until one that does is found. Only regular files
/// are read, so a pipe cannot stall the install. A symlink counts for the
/// regular file it names, such as the file an integrated install links, but
/// a linked directory is not entered. The scan goes on past a directory
/// that cannot be read, and the first such error is kept in `unreadable`,
/// so the result does not depend on the order of the entries.
fn runs_here(dir: &Path, foreign: &mut HashSet<u16>, unreadable: &mut Option<SoarError>) -> bool {
    let context = || format!("reading package directory {}", dir.display());
    let entries = match fs::read_dir(dir).with_context(context) {
        Ok(entries) => entries,
        Err(err) => {
            unreadable.get_or_insert(err);
            return false;
        }
    };
    for entry in entries {
        let found = entry
            .and_then(|entry| entry.file_type().map(|kind| (entry.path(), kind)))
            .with_context(context);
        let (path, kind) = match found {
            Ok(found) => found,
            Err(err) => {
                unreadable.get_or_insert(err);
                continue;
            }
        };
        if kind.is_dir() {
            if runs_here(&path, foreign, unreadable) {
                return true;
            }
        } else if (kind.is_file()
            || kind.is_symlink() && fs::metadata(&path).is_ok_and(|m| m.is_file()))
            && let Some(machine) = elf::program_machine(&path)
        {
            if elf::host_runs(machine) {
                return true;
            }
            foreign.insert(machine);
        }
    }
    false
}

fn verify_signatures(pubkey_str: &str, install_dir: &Path) -> SoarResult<usize> {
    let pubkey = PublicKey::from_base64(pubkey_str.trim())
        .map_err(|err| SoarError::Custom(format!("Failed to parse public key: {}", err)))?;

    let entries = fs::read_dir(install_dir)
        .with_context(|| format!("reading package directory {}", install_dir.display()))?;

    let mut verified = 0usize;
    for entry in entries {
        let path = entry
            .with_context(|| format!("reading entry from directory {}", install_dir.display()))?
            .path();
        let is_signature_file = path.extension().is_some_and(|ext| ext == "sig");
        let original_file = path.with_extension("");
        // Lstat: a shipped link is never opened as a signature.
        let is_regular = |p: &Path| fs::symlink_metadata(p).is_ok_and(|m| m.is_file());
        if is_signature_file && is_regular(&path) && is_regular(&original_file) {
            let signature = Signature::from_file(&path).map_err(|err| {
                SoarError::Custom(format!(
                    "Failed to load signature file from {}: {}",
                    path.display(),
                    err
                ))
            })?;
            let mut stream_verifier = pubkey.verify_stream(&signature).map_err(|err| {
                SoarError::Custom(format!("Failed to setup stream verifier: {err}"))
            })?;

            let file = File::open(&original_file).with_context(|| {
                format!(
                    "opening file {} for signature verification",
                    original_file.display()
                )
            })?;
            let mut buf_reader = BufReader::new(file);

            let mut buffer = [0u8; 8192];
            loop {
                match buf_reader.read(&mut buffer).with_context(|| {
                    format!("reading to buffer from {}", original_file.display())
                })? {
                    0 => break,
                    n => {
                        stream_verifier.update(&buffer[..n]);
                    }
                }
            }

            stream_verifier.finalize().map_err(|_| {
                SoarError::Custom(format!(
                    "Signature verification failed for {}",
                    original_file.display()
                ))
            })?;

            fs::remove_file(&path)
                .with_context(|| format!("removing minisign file {}", path.display()))?;
            verified += 1;
        }
    }

    Ok(verified)
}

fn cleanup_sig_files(install_dir: &Path) {
    if let Ok(entries) = fs::read_dir(install_dir) {
        for entry in entries.filter_map(|e| e.ok()) {
            let path = entry.path();
            if path.extension().is_some_and(|ext| ext == "sig") && path.is_file() {
                fs::remove_file(&path).ok();
            }
        }
    }
}

#[cfg(test)]
#[path = "install_tests.rs"]
mod tests;
