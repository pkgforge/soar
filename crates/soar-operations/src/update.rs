use std::{
    collections::HashMap,
    path::{Path, PathBuf},
};

use soar_config::{
    config::{Config, is_system_mode},
    error::ConfigError,
    packages::{PackagesConfig, ResolvedPackage, is_stav},
    recipe::Recipe,
};
use soar_core::{
    SoarResult,
    database::{
        connection::DieselDatabase,
        models::{InstalledPackage, Package},
    },
    package::{
        install::{InstallTarget, ZsyncSeed},
        local::LocalPackage,
        query::PackageQuery,
        release_source::{ReleaseSource, run_version_command, version_from_release_url},
        remove::owning_profile,
        update_info::{self, UpdateInfo as ArtifactUpdateInfo},
        url::UrlPackage,
    },
    utils::substitute_placeholders,
};
use soar_db::repository::{
    core::{CoreRepository, SortDirection},
    metadata::{MetadataRepository, UpdateLookup},
};
use soar_dl::zsync;
use soar_events::{SoarEvent, UpdateCheckStatus};
use tracing::{debug, warn};

use crate::{
    InstallOptions, SoarContext, UpdateInfo, UpdatePlan, UpdateReport, UrlUpdateInfo,
    apply::{
        compute_diff_for_file, declared_pkg_id, declared_release, installed_locks, is_same_build,
        tracks_own_version,
    },
    install::{InstallMode, install_targets, installs_into},
    utils::{installed_from_source, installed_identity},
};

/// Check for available updates.
///
/// If `packages` is `Some`, only checks the specified packages. A family
/// qualifier selects the first matching installed package, or a fresh update
/// of that family if a declaration allows it. When versions coexist, prefer
/// the active version of that package unless the query selects a version.
/// If `None`, checks all updatable packages.
pub async fn check_updates(
    ctx: &SoarContext,
    packages: Option<&[String]>,
) -> SoarResult<UpdatePlan> {
    debug!("checking for updates");
    let metadata_mgr = ctx.metadata_manager().await?;
    let diesel_db = ctx.diesel_core_db()?.clone();

    let declarations = declared_here()?;

    let mut updates = Vec::new();
    let mut not_installed = Vec::new();

    if let Some(packages) = packages {
        for package in packages {
            // A package installed from a URL is named by that URL as readily
            // as by the name derived from it.
            if UrlPackage::is_remote(package) || LocalPackage::is_local(package) {
                let sources = update_sources(installed_from_source(&diesel_db, package)?);
                if sources.is_empty() {
                    not_installed.push(package.clone());
                }
                for pkg in sources {
                    if let Some(update_info) = check_local_update(&pkg, &declarations, None, ctx)? {
                        updates.push(update_info);
                    }
                }
                continue;
            }

            let query = PackageQuery::try_from(package.as_str())?;

            let candidates = diesel_db
                .with_conn(|conn| {
                    CoreRepository::list_filtered(
                        conn,
                        query.repo_name.as_deref(),
                        query.name.as_deref(),
                        query.pkg_id.as_deref(),
                        query.version.as_deref(),
                        Some(true),
                        None,
                        None,
                        Some(SortDirection::Asc),
                    )
                })?
                .into_iter()
                .filter(|pkg| matches_family(query.family.as_deref(), pkg.pkg_family.as_deref()))
                .map(Into::into)
                .collect();

            let Some(pkg) = update_sources(candidates).into_iter().next() else {
                let declared = newest_declared(ctx, &declarations, &query).await?;
                if declared.is_empty() {
                    not_installed.push(package.clone());
                }
                updates.extend(declared);
                continue;
            };
            let update = if pkg.repo_name == "local" {
                check_local_update(&pkg, &declarations, query.family.as_deref(), ctx)?
            } else if pkg.pinned {
                skip_pinned(&pkg, &declarations, ctx);
                None
            } else {
                check_repo_update(&pkg, metadata_mgr, &diesel_db, ctx)?
            };
            updates.extend(update);
        }
    } else {
        let installed = diesel_db
            .with_conn(|conn| {
                CoreRepository::list_filtered(
                    conn,
                    None,
                    None,
                    None,
                    None,
                    Some(true),
                    None,
                    None,
                    None,
                )
            })?
            .into_iter()
            .map(Into::into)
            .collect();
        let sources = update_sources(installed);
        for pkg in sources.iter().filter(|p| p.repo_name == "local") {
            if let Some(update_info) = check_local_update(pkg, &declarations, None, ctx)? {
                updates.push(update_info);
            }
        }

        for pkg in sources {
            if pkg.repo_name == "local" || pkg.pinned {
                continue;
            }

            if let Some(update_info) = check_repo_update(&pkg, metadata_mgr, &diesel_db, ctx)? {
                updates.push(update_info);
            }
        }
    }

    Ok(UpdatePlan {
        updates,
        not_installed,
        read: declarations.packages,
    })
}

/// A retained version can precede the linked one in row order. Keep the
/// first matching identity in its place, but update it from its active row,
/// once. Filter by explicit version before this and by update pins after it.
fn update_sources(rows: Vec<InstalledPackage>) -> Vec<InstalledPackage> {
    if rows.len() <= 1 || rows.iter().all(|p| !p.unlinked) {
        return rows;
    }
    // Preserve the existing candidates where no matching version is linked.
    let mut positions = HashMap::new();
    for row in rows.iter().filter(|row| !row.unlinked) {
        positions.insert(installed_identity(row), None);
    }
    let mut selected: Vec<InstalledPackage> = Vec::new();
    for row in rows {
        let Some(slot) = positions.get_mut(&installed_identity(&row)) else {
            selected.push(row);
            continue;
        };
        let index = *slot.get_or_insert(selected.len());
        match selected.get_mut(index) {
            Some(first) if first.unlinked && !row.unlinked => *first = row,
            Some(_) => {}
            None => selected.push(row),
        }
    }
    selected
}

// Match the installed database's NOCASE collation.
fn matches_family(requested: Option<&str>, family: Option<&str>) -> bool {
    requested
        .is_none_or(|requested| family.is_some_and(|actual| actual.eq_ignore_ascii_case(requested)))
}

/// Returns `declared` narrowed to what `query` selects, or `None` when the
/// query selects something the declaration does not: another name,
/// repository, family, package id or version.
// The deprecated package id still selects, as long as queries carry one.
#[allow(deprecated)]
fn narrowed(declared: &ResolvedPackage, query: &PackageQuery) -> Option<ResolvedPackage> {
    fn agree(declared: &mut Option<String>, queried: &Option<String>) -> bool {
        match (declared.as_ref(), queried) {
            (Some(d), Some(q)) => d == q,
            (None, Some(q)) => {
                *declared = Some(q.clone());
                true
            }
            (_, None) => true,
        }
    }
    if Some(&declared.name) != query.name.as_ref() {
        return None;
    }
    // A URL, forge or recipe provides a local package even when the
    // declaration names no repository.
    if (tracks_own_version(declared) || declared.recipe.is_some())
        && query
            .repo_name
            .as_deref()
            .is_some_and(|repo| repo != "local")
    {
        return None;
    }
    let mut declared = declared.clone();
    (agree(&mut declared.repo, &query.repo_name)
        && agree(&mut declared.family, &query.family)
        && agree(&mut declared.pkg_id, &query.pkg_id)
        && query
            .version
            .as_ref()
            .is_none_or(|v| declared.version.as_ref() == Some(v)))
    .then_some(declared)
}

struct Declarations {
    path: PathBuf,
    packages: Vec<ResolvedPackage>,
}

/// The declared packages that belong to the tree soar runs on. A package
/// marked `system` is the system-wide pass's, as it is for `soar apply`.
///
/// A missing file declares none. Any other error is returned, so a broken
/// declaration never sends a package back to its recorded download source.
fn declared_here() -> SoarResult<Declarations> {
    let path = PackagesConfig::resolve_path(None)?;
    let mut declared = match PackagesConfig::load_from(&path) {
        Ok(config) => config.resolved_packages(),
        Err(ConfigError::PackagesConfigNotFound(_)) => Vec::new(),
        Err(err) => return Err(err.into()),
    };
    declared.retain(|pkg| is_system_mode() || !pkg.system);
    Ok(Declarations {
        path,
        packages: declared,
    })
}

/// Plans the newest version of a declared package that is not installed,
/// in place of what its lock records.
///
/// This is how a lock entry that can no longer be installed, because its
/// repository dropped the version or its build changed, is moved forward. The
/// package stays in the repository its lock names.
async fn newest_declared(
    ctx: &SoarContext,
    declarations: &Declarations,
    query: &PackageQuery,
) -> SoarResult<Vec<UpdateInfo>> {
    let Some(mut declared) = declarations
        .packages
        .iter()
        .find_map(|r| narrowed(r, query))
    else {
        return Ok(Vec::new());
    };
    let family = query.family.as_deref();
    if declared.version.is_none() {
        declared.repo = declared
            .repo
            .or_else(|| declared.locked.as_ref().and_then(|l| l.repo.clone()));
    }
    // A recipe finds its newest release itself, and keeps the lock for the
    // checksum of a release it finds again.
    let targets = if let Some(recipe) = declared.recipe.as_deref() {
        match crate::recipe::plan(&declared, recipe, true) {
            Ok((package, at)) => vec![crate::recipe::target(&declared, package, &at, None)],
            Err(e) => {
                warn!("Cannot update {} ({e})", declared.name);
                Vec::new()
            }
        }
    } else {
        declared.locked = None;
        let diff = compute_diff_for_file(
            ctx,
            std::slice::from_ref(&declared),
            false,
            &declarations.path,
        )
        .await?;
        for missing in &diff.not_found {
            warn!("Cannot update {missing}");
        }
        diff.to_install
            .into_iter()
            .chain(diff.to_update)
            .map(|(_, target)| target)
            .collect()
    };
    Ok(targets
        .into_iter()
        // A URL determines its own family and apply may attach a same-name
        // install as a fallback. Neither may override a qualified update.
        .filter(|target| matches_family(family, target.package.pkg_family.as_deref()))
        .map(|mut target| {
            target.existing_install = target
                .existing_install
                .filter(|pkg| matches_family(family, pkg.pkg_family.as_deref()));
            ctx.events().emit(SoarEvent::UpdateCheck {
                pkg_name: target.package.pkg_name.clone(),
                status: UpdateCheckStatus::Available {
                    current_version: "-".into(),
                    new_version: target.package.version.clone(),
                },
            });
            UpdateInfo {
                pkg_name: target.package.pkg_name.clone(),
                repo_name: target.package.repo_name.clone(),
                current_version: "-".into(),
                new_version: target.package.version.clone(),
                target,
                update_toml_url: None,
                declared: true,
            }
        })
        .collect())
}

/// What to do about a package that changed outside soar. A reinstall from
/// the recorded source can put an older build over one the package updated
/// itself to.
pub(crate) const MODIFIED_HINT: &str = "Reinstalling it restores the build soar installed, which \
                                        can be older. To keep a newer build, remove it and install \
                                        that build.";

/// Leaves a package alone once something other than soar has changed it.
///
/// That is most often the package updating itself, and replacing it could
/// install an older build over a newer one.
fn skip_modified(pkg: &InstalledPackage, ctx: &SoarContext) -> bool {
    if !pkg.is_modified() {
        return false;
    }
    warn!(
        "{}: modified outside soar, not updating it. {MODIFIED_HINT}",
        pkg.pkg_name
    );
    ctx.events().emit(SoarEvent::UpdateCheck {
        pkg_name: pkg.pkg_name.clone(),
        status: UpdateCheckStatus::Skipped {
            reason: "modified outside soar".into(),
        },
    });
    true
}

/// Leaves a pinned repository package alone, as an update of all packages
/// does, and says how to get a newer version.
fn skip_pinned(pkg: &InstalledPackage, declarations: &Declarations, ctx: &SoarContext) {
    warn!(
        "{}: pinned to {}, not updating it. {}",
        pkg.pkg_name,
        pkg.version,
        pinned_hint(pkg, declarations)
    );
    ctx.events().emit(SoarEvent::UpdateCheck {
        pkg_name: pkg.pkg_name.clone(),
        status: UpdateCheckStatus::Skipped {
            reason: "pinned".into(),
        },
    });
}

/// How to get a newer version of a pinned package. A version pinned by a
/// declaration is moved in the declaration, and any other pin is kept beside
/// a new install of the same repository and family.
fn pinned_hint(pkg: &InstalledPackage, declarations: &Declarations) -> String {
    let package = Package {
        repo_name: pkg.repo_name.clone(),
        pkg_name: pkg.pkg_name.clone(),
        pkg_family: pkg.pkg_family.clone(),
        pkg_id: pkg.pkg_id.clone(),
        ..Default::default()
    };
    let system = if is_system_mode() { "--system " } else { "" };
    let version = |r: &ResolvedPackage| {
        r.version
            .clone()
            .or_else(|| r.locked.as_ref().map(|l| l.version.clone()))
    };
    if declarations
        .packages
        .iter()
        .any(|r| r.pinned && version(r).is_none_or(|v| v == pkg.version) && declares(r, &package))
    {
        return format!(
            "To move it, declare the new version in {} and run `soar {system}apply`.",
            declarations.path.display()
        );
    }
    let family = pkg
        .pkg_family
        .as_ref()
        .map(|f| format!("{f}/"))
        .unwrap_or_default();
    format!(
        "Run `soar {system}install {family}{}:{} --keep` to install the newest version beside it.",
        pkg.pkg_name, pkg.repo_name
    )
}

fn check_repo_update(
    pkg: &InstalledPackage,
    metadata_mgr: &soar_core::database::connection::MetadataManager,
    diesel_db: &DieselDatabase,
    ctx: &SoarContext,
) -> SoarResult<Option<UpdateInfo>> {
    if skip_modified(pkg, ctx) {
        return Ok(None);
    }

    let lookup = metadata_mgr.query_repo(&pkg.repo_name, |conn| {
        MetadataRepository::check_for_update(
            conn,
            &pkg.pkg_name,
            pkg.pkg_id.as_deref(),
            pkg.pkg_family.as_deref(),
            &pkg.version,
            pkg.checksum.as_deref(),
        )
    })?;
    let package = match lookup {
        Some(UpdateLookup::Newer(p)) => {
            let package: Package = (*p).into();
            let mut package = package.resolve(None);
            package.repo_name = pkg.repo_name.clone();
            package
        }
        Some(UpdateLookup::IdentityConflict) => {
            let reason = "no unambiguous match for the installed family and package ID";
            warn!(
                "{}:{}: {reason}, skipping update. Check `soar search {}` and select the intended variant with `soar install --show {}`",
                pkg.pkg_name, pkg.repo_name, pkg.pkg_name, pkg.pkg_name
            );
            ctx.events().emit(SoarEvent::UpdateCheck {
                pkg_name: pkg.pkg_name.clone(),
                status: UpdateCheckStatus::Skipped {
                    reason: reason.into(),
                },
            });
            return Ok(None);
        }
        Some(UpdateLookup::NoUpdate) | None => {
            ctx.events().emit(SoarEvent::UpdateCheck {
                pkg_name: pkg.pkg_name.clone(),
                status: UpdateCheckStatus::UpToDate {
                    version: pkg.version.clone(),
                },
            });
            return Ok(None);
        }
    };

    let new_version_installed = get_existing(&package, diesel_db)?;
    if let Some(ref installed) = new_version_installed
        && installed.is_installed
    {
        return Ok(None);
    }

    ctx.events().emit(SoarEvent::UpdateCheck {
        pkg_name: pkg.pkg_name.clone(),
        status: UpdateCheckStatus::Available {
            current_version: pkg.version.clone(),
            new_version: package.version.clone(),
        },
    });

    Ok(Some(UpdateInfo {
        pkg_name: pkg.pkg_name.clone(),
        repo_name: pkg.repo_name.clone(),
        current_version: pkg.version.clone(),
        new_version: package.version.clone(),
        target: InstallTarget {
            package,
            existing_install: Some(pkg.clone()),
            pinned: pkg.pinned,
            profile: Some(owning_profile(
                ctx.config(),
                &pkg.profile,
                Path::new(&pkg.installed_path),
            )),
            portable: pkg.portable_path.clone(),
            portable_home: pkg.portable_home.clone(),
            portable_config: pkg.portable_config.clone(),
            portable_share: pkg.portable_share.clone(),
            portable_cache: pkg.portable_cache.clone(),
            ..Default::default()
        },
        update_toml_url: None,
        declared: true,
    }))
}

fn check_local_update(
    pkg: &InstalledPackage,
    declarations: &Declarations,
    family: Option<&str>,
    ctx: &SoarContext,
) -> SoarResult<Option<UpdateInfo>> {
    let Some(update) = resolve_local_update(pkg, declarations, ctx)? else {
        return Ok(None);
    };

    // A declaration or feed can resolve to another project's URL. Check its
    // derived family before advertising the update or replacing either install.
    if !matches_family(family, update.target.package.pkg_family.as_deref()) {
        ctx.events().emit(SoarEvent::UpdateCheck {
            pkg_name: pkg.pkg_name.clone(),
            status: UpdateCheckStatus::Skipped {
                reason: "update does not match the requested family".into(),
            },
        });
        return Ok(None);
    }
    ctx.events().emit(SoarEvent::UpdateCheck {
        pkg_name: pkg.pkg_name.clone(),
        status: UpdateCheckStatus::Available {
            current_version: update.current_version.clone(),
            new_version: update.new_version.clone(),
        },
    });
    Ok(Some(update))
}

fn resolve_local_update(
    pkg: &InstalledPackage,
    declarations: &Declarations,
    ctx: &SoarContext,
) -> SoarResult<Option<UpdateInfo>> {
    if skip_modified(pkg, ctx) {
        return Ok(None);
    }

    // A declaration that names a family only speaks for that family, so a
    // package of the same name from another one is not updated by it.
    let declares = |r: &&ResolvedPackage| {
        r.name == pkg.pkg_name
            && r.family
                .as_deref()
                .is_none_or(|f| Some(f) == pkg.pkg_family.as_deref())
    };
    let resolved_packages = &declarations.packages;
    let resolved = resolved_packages
        .iter()
        .filter(declares)
        .find(|r| has_update_source(r));

    // A declaration that names its download keeps it, so a newer one found
    // elsewhere would only be put back by the next apply.
    if resolved.is_none()
        && resolved_packages
            .iter()
            .filter(declares)
            .any(|r| r.url.is_some())
    {
        ctx.events().emit(SoarEvent::UpdateCheck {
            pkg_name: pkg.pkg_name.clone(),
            status: UpdateCheckStatus::Skipped {
                reason: "its declaration names the download".into(),
            },
        });
        return Ok(None);
    }

    let Some(resolved) = resolved else {
        // Nothing declares this package, but an install from a URL records
        // where it came from, which is a source in its own right.
        if pkg.update_info.is_some() || pkg.download_url.is_some() {
            return check_recorded_source(pkg, ctx);
        }
        ctx.events().emit(SoarEvent::UpdateCheck {
            pkg_name: pkg.pkg_name.clone(),
            status: UpdateCheckStatus::Skipped {
                reason: "no update source configured".into(),
            },
        });
        return Ok(None);
    };

    if resolved.pinned {
        ctx.events().emit(SoarEvent::UpdateCheck {
            pkg_name: pkg.pkg_name.clone(),
            status: UpdateCheckStatus::Skipped {
                reason: "pinned".into(),
            },
        });
        return Ok(None);
    }

    if let Some(recipe) = &resolved.recipe {
        return check_recipe_update(pkg, resolved, recipe, ctx);
    }

    let has_forge_source = resolved.has_forge_source();
    let explicit = resolved
        .version_command
        .as_deref()
        .zip(resolved.version.as_deref())
        .filter(|_| is_stav(&declarations.path));

    let (version, download_url, size, update_toml_url) = if let Some((cmd, version)) = explicit {
        let normalized = version.strip_prefix('v').unwrap_or(version);
        if normalized == pkg.version
            || ctx
                .diesel_core_db()?
                .with_conn(|conn| {
                    CoreRepository::find_exact(
                        conn,
                        &pkg.repo_name,
                        &pkg.pkg_name,
                        pkg.pkg_id.as_deref(),
                        pkg.pkg_family.as_deref(),
                        normalized,
                    )
                })?
                .is_some_and(|row| row.is_installed)
        {
            ctx.events().emit(SoarEvent::UpdateCheck {
                pkg_name: pkg.pkg_name.clone(),
                status: UpdateCheckStatus::UpToDate {
                    version: normalized.to_owned(),
                },
            });
            return Ok(None);
        }
        let Some(release) = declared_release(resolved, cmd, version, |reason| {
            warn!("Cannot update {reason}")
        })?
        else {
            return Ok(None);
        };
        (release.version, release.download_url, release.size, None)
    } else if let Some(ref cmd) = resolved.version_command {
        let result = match run_version_command(cmd) {
            Ok(r) => r,
            Err(e) => {
                warn!("Failed to run version_command for {}: {}", pkg.pkg_name, e);
                return Ok(None);
            }
        };

        let v = result
            .version
            .strip_prefix('v')
            .unwrap_or(&result.version)
            .to_string();

        let installed_version = pkg.version.strip_prefix('v').unwrap_or(&pkg.version);
        if v == installed_version {
            ctx.events().emit(SoarEvent::UpdateCheck {
                pkg_name: pkg.pkg_name.clone(),
                status: UpdateCheckStatus::UpToDate {
                    version: pkg.version.clone(),
                },
            });
            return Ok(None);
        }

        let (url, should_update_toml_url) = match result.download_url {
            Some(url) => (url, true),
            None => {
                match &resolved.url {
                    Some(url) => {
                        (
                            substitute_placeholders(url, Some(&v), resolved.arch_map.as_ref()),
                            false,
                        )
                    }
                    None => {
                        warn!(
                            "version_command returned no URL and no url field configured for {}",
                            pkg.pkg_name
                        );
                        return Ok(None);
                    }
                }
            }
        };

        let toml_url = if has_forge_source || !should_update_toml_url {
            None
        } else {
            Some(url.clone())
        };
        (v, url, result.size, toml_url)
    } else {
        let release_source = match ReleaseSource::from_resolved(resolved) {
            Ok(Some(source)) => source,
            Ok(None) => {
                warn!("No release source configured for {}", pkg.pkg_name);
                return Ok(None);
            }
            Err(e) => {
                warn!("Cannot check for updates for {}: {}", pkg.pkg_name, e);
                return Ok(None);
            }
        };
        let release = match release_source.resolve() {
            Ok(r) => r,
            Err(e) => {
                warn!("Failed to check for updates for {}: {}", pkg.pkg_name, e);
                return Ok(None);
            }
        };

        let v = release
            .version
            .strip_prefix('v')
            .unwrap_or(&release.version)
            .to_string();

        let installed_version = pkg.version.strip_prefix('v').unwrap_or(&pkg.version);
        if v == installed_version {
            ctx.events().emit(SoarEvent::UpdateCheck {
                pkg_name: pkg.pkg_name.clone(),
                status: UpdateCheckStatus::UpToDate {
                    version: pkg.version.clone(),
                },
            });
            return Ok(None);
        }

        let url = if has_forge_source {
            None
        } else {
            Some(release.download_url.clone())
        };
        (v, release.download_url, release.size, url)
    };

    let mut updated_url_pkg = UrlPackage::from_remote(
        &download_url,
        Some(&pkg.pkg_name),
        Some(&version),
        pkg.pkg_type.as_deref(),
        pkg.pkg_id.as_deref(),
    )?;
    updated_url_pkg.size = size;

    let mut package = updated_url_pkg.to_package();
    let new_version = if explicit.is_some() {
        package.bsum = resolved
            .bsum
            .as_ref()
            .map(|sum| sum.trim().to_ascii_lowercase());
        package.version.clone()
    } else {
        version
    };
    let Some(existing) = local_replacement(pkg, &package, ctx, |_| true)? else {
        return Ok(None);
    };
    let target = InstallTarget {
        package,
        existing_install: Some(existing),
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
    };

    Ok(Some(UpdateInfo {
        pkg_name: pkg.pkg_name.clone(),
        repo_name: pkg.repo_name.clone(),
        current_version: pkg.version.clone(),
        new_version,
        target,
        update_toml_url,
        declared: true,
    }))
}

/// Check a package against the update feed its artifact carries.
///
/// The feed describes the current artifact block by block, so whether it
/// differs from the installed copy is answered by its checksum alone, without
/// downloading anything but the control file.
fn check_recorded_source(
    pkg: &InstalledPackage,
    ctx: &SoarContext,
) -> SoarResult<Option<UpdateInfo>> {
    // The feed is the publisher's own statement of how this package updates,
    // which may deliberately be something other than the newest release, so it
    // is asked first. Where it cannot answer at all, the releases the download
    // came from are the next best authority.
    match check_update_feed(pkg, ctx)? {
        FeedOutcome::Update(update) => return Ok(Some(*update)),
        FeedOutcome::NoUpdate => return Ok(None),
        FeedOutcome::Unusable => {}
    }

    if let Some(source) = pkg
        .download_url
        .as_deref()
        .and_then(ReleaseSource::from_download_url)
    {
        return check_release(pkg, source, ctx);
    }
    Ok(None)
}

/// What an artifact's own update feed had to say.
enum FeedOutcome {
    Update(Box<UpdateInfo>),
    NoUpdate,
    /// No feed, or one that could not be resolved or read. A publisher who
    /// deletes the tag their feed names leaves nothing to follow, and the
    /// package should not be stuck on whatever build it has.
    Unusable,
}

/// Check a package against the releases its download URL came from.
fn check_release(
    pkg: &InstalledPackage,
    source: ReleaseSource,
    ctx: &SoarContext,
) -> SoarResult<Option<UpdateInfo>> {
    let release = match source.resolve() {
        Ok(r) => r,
        Err(e) => {
            warn!("{}: could not check its release source: {e}", pkg.pkg_name);
            return Ok(None);
        }
    };

    // Tags carry build metadata after an `@` that the artifact itself does
    // not, and showing it as the version makes every listing unreadable.
    let new_version = release
        .version
        .split('@')
        .next()
        .unwrap_or(&release.version);
    let new_version = new_version
        .strip_prefix('v')
        .unwrap_or(new_version)
        .to_string();
    let installed = pkg.version.strip_prefix('v').unwrap_or(&pkg.version);
    if new_version == installed {
        ctx.events().emit(SoarEvent::UpdateCheck {
            pkg_name: pkg.pkg_name.clone(),
            status: UpdateCheckStatus::UpToDate {
                version: pkg.version.clone(),
            },
        });
        return Ok(None);
    }

    let mut updated = UrlPackage::from_remote(
        &release.download_url,
        Some(&pkg.pkg_name),
        Some(&new_version),
        pkg.pkg_type.as_deref(),
        pkg.pkg_id.as_deref(),
    )?;
    updated.size = release.size;

    let mut package = updated.to_package();
    package.pkg_family = pkg.pkg_family.clone();
    let Some(existing) = local_replacement(pkg, &package, ctx, |_| true)? else {
        return Ok(None);
    };

    // A release that publishes a feed beside the artifact can be fetched as a
    // delta against the copy already installed.
    let artifact = Path::new(&pkg.installed_path).join(&pkg.pkg_name);
    let zsync = zsync::feed_beside(&release.download_url).map(|url| {
        ZsyncSeed {
            url,
            seed: artifact,
        }
    });

    Ok(Some(recorded_update(
        ctx.config(),
        pkg,
        existing,
        package,
        zsync,
    )))
}

/// The selected source supplies the version being updated and the delta
/// seed. Settings belong to the actual installation being replaced.
fn recorded_update(
    config: &Config,
    source: &InstalledPackage,
    existing: InstalledPackage,
    package: Package,
    zsync: Option<ZsyncSeed>,
) -> UpdateInfo {
    UpdateInfo {
        pkg_name: source.pkg_name.clone(),
        repo_name: source.repo_name.clone(),
        current_version: source.version.clone(),
        new_version: package.version.clone(),
        target: InstallTarget {
            package,
            pinned: existing.pinned,
            profile: Some(owning_profile(
                config,
                &existing.profile,
                Path::new(&existing.installed_path),
            )),
            portable: existing.portable_path.clone(),
            portable_home: existing.portable_home.clone(),
            portable_config: existing.portable_config.clone(),
            portable_share: existing.portable_share.clone(),
            portable_cache: existing.portable_cache.clone(),
            existing_install: Some(existing),
            zsync,
            ..Default::default()
        },
        update_toml_url: None,
        declared: false,
    }
}

/// Check a package against the update feed its own artifact carries.
///
/// The feed describes the current artifact block by block, so whether it
/// differs from the installed copy is answered by its checksum alone.
fn check_update_feed(pkg: &InstalledPackage, ctx: &SoarContext) -> SoarResult<FeedOutcome> {
    let raw = pkg.update_info.as_deref().unwrap_or_default();
    let Some(info) = ArtifactUpdateInfo::parse(raw) else {
        return Ok(FeedOutcome::Unusable);
    };
    let zsync_url = match info.zsync_url() {
        Ok(url) => url,
        Err(e) => {
            warn!("{}: could not resolve its update feed: {e}", pkg.pkg_name);
            return Ok(FeedOutcome::Unusable);
        }
    };
    let target = match zsync::fetch_target(&zsync_url) {
        Ok(t) => t,
        Err(e) => {
            warn!("{}: could not read its update feed: {e}", pkg.pkg_name);
            return Ok(FeedOutcome::Unusable);
        }
    };

    plan_feed_update(pkg, ctx, zsync_url, target)
}

fn plan_feed_update(
    pkg: &InstalledPackage,
    ctx: &SoarContext,
    zsync_url: String,
    target: zsync::ZsyncTarget,
) -> SoarResult<FeedOutcome> {
    let artifact = Path::new(&pkg.installed_path).join(&pkg.pkg_name);
    if !zsync::differs_from(&target, &artifact) {
        ctx.events().emit(SoarEvent::UpdateCheck {
            pkg_name: pkg.pkg_name.clone(),
            status: UpdateCheckStatus::UpToDate {
                version: pkg.version.clone(),
            },
        });
        return Ok(FeedOutcome::NoUpdate);
    }

    // The feed's own location is what the new artifact is fetched from, so a
    // release that renamed its file is still followed.
    let artifact_url = target
        .artifact_url(&zsync_url)
        .unwrap_or_else(|| pkg.download_url.clone().unwrap_or_default());

    // The checksum already settled that this is a different artifact, so the
    // version is only a label for it. Rolling builds keep one version across
    // every build, and refusing to update those would leave a package pinned
    // to whichever build happened to be installed first.
    let new_version = version_from_release_url(&artifact_url)
        .or_else(|| {
            update_info::version_from_feed(target.filename.as_deref(), target.mtime.as_deref())
        })
        .unwrap_or_else(|| pkg.version.clone());
    let mut updated = UrlPackage::from_remote(
        &artifact_url,
        Some(&pkg.pkg_name),
        Some(&new_version),
        pkg.pkg_type.as_deref(),
        pkg.pkg_id.as_deref(),
    )?;
    updated.size = Some(target.length);
    let mut package = updated.to_package();
    package.pkg_family = pkg.pkg_family.clone();

    let Some(existing) = local_replacement(pkg, &package, ctx, |row| {
        // The selected artifact was already checked above.
        row.id != pkg.id
            && !zsync::differs_from(&target, Path::new(&row.installed_path).join(&row.pkg_name))
    })?
    else {
        return Ok(FeedOutcome::NoUpdate);
    };

    let seed = ZsyncSeed {
        url: zsync_url,
        seed: artifact,
    };
    Ok(FeedOutcome::Update(Box::new(recorded_update(
        ctx.config(),
        pkg,
        existing,
        package,
        Some(seed),
    ))))
}

/// Whether `package` is the one the declaration `resolved` names: from the
/// same kind of source, the same repository, family and id, and in this
/// tree. What the declaration leaves open, its lock decides. A URL install
/// takes its name in lower case.
fn declares(resolved: &ResolvedPackage, package: &Package) -> bool {
    let locked = resolved.locked.as_ref();
    let repo = resolved
        .repo
        .as_ref()
        .or(locked.and_then(|l| l.repo.as_ref()));
    let family = resolved
        .family
        .as_deref()
        .or(locked.and_then(|l| l.family.as_deref()));
    let pkg_id = declared_pkg_id(resolved).or(locked.and_then(|l| l.pkg_id.as_deref()));
    resolved.name.eq_ignore_ascii_case(&package.pkg_name)
        && (tracks_own_version(resolved) || resolved.recipe.is_some())
            == (package.repo_name == "local")
        && repo.is_none_or(|repo| *repo == package.repo_name)
        && family.is_none_or(|f| Some(f) == package.pkg_family.as_deref())
        && pkg_id.is_none_or(|id| Some(id) == package.pkg_id.as_deref())
        && (!resolved.system || is_system_mode())
}

fn has_update_source(resolved: &ResolvedPackage) -> bool {
    resolved.version_command.is_some() || resolved.has_forge_source() || resolved.recipe.is_some()
}

/// Select the row to replace before advertising an update. A retained
/// release is already installed, even if the user switched away. Sources
/// that track only versions accept any build of that release. A recipe or
/// feed can instead identify and replace an obsolete build of it.
fn local_replacement(
    source: &InstalledPackage,
    destination: &Package,
    ctx: &SoarContext,
    same_build: impl FnOnce(&InstalledPackage) -> bool,
) -> SoarResult<Option<InstalledPackage>> {
    let existing = if source.version == destination.version {
        source.clone()
    } else {
        if installed_identity(source) != installed_identity(destination) {
            return Ok(Some(source.clone()));
        }
        let Some(retained) =
            get_existing(destination, ctx.diesel_core_db()?)?.filter(|p| p.is_installed)
        else {
            return Ok(Some(source.clone()));
        };
        if skip_modified(&retained, ctx) {
            return Ok(None);
        }
        retained
    };

    let status = if existing.pinned {
        UpdateCheckStatus::Skipped {
            reason: "pinned".into(),
        }
    } else if !same_build(&existing) {
        return Ok(Some(existing));
    } else if existing.id != source.id {
        UpdateCheckStatus::Skipped {
            reason: "version already installed".into(),
        }
    } else {
        UpdateCheckStatus::UpToDate {
            version: existing.version,
        }
    };
    ctx.events().emit(SoarEvent::UpdateCheck {
        pkg_name: source.pkg_name.clone(),
        status,
    });
    Ok(None)
}

/// Checks the newest release of the recipe that declares `pkg`.
pub(crate) fn check_recipe_update(
    pkg: &InstalledPackage,
    resolved: &ResolvedPackage,
    recipe: &Recipe,
    ctx: &SoarContext,
) -> SoarResult<Option<UpdateInfo>> {
    let (package, at) = match crate::recipe::plan(resolved, recipe, true) {
        Ok(planned) => planned,
        Err(e) => {
            warn!("Failed to check for updates for {}: {e}", pkg.pkg_name);
            return Ok(None);
        }
    };
    let Some(existing) = local_replacement(pkg, &package, ctx, |row| {
        let in_place = ctx
            .config()
            .get_packages_path(crate::recipe::at_version(resolved, &at).profile)
            .is_ok_and(|packages| installs_into(&row.installed_path, &package, &packages));
        // A known checksum decides; the URL only stands in for a missing one.
        in_place
            && match package.bsum {
                Some(_) => is_same_build(row, &package),
                None => row.download_url.as_deref() == Some(package.download_url.as_str()),
            }
    })?
    else {
        return Ok(None);
    };
    Ok(Some(UpdateInfo {
        pkg_name: pkg.pkg_name.clone(),
        repo_name: package.repo_name.clone(),
        current_version: pkg.version.clone(),
        new_version: package.version.clone(),
        target: crate::recipe::target(resolved, package, &at, Some(existing)),
        update_toml_url: None,
        declared: true,
    }))
}

fn get_existing(
    package: &Package,
    diesel_db: &DieselDatabase,
) -> SoarResult<Option<InstalledPackage>> {
    let existing = diesel_db.with_conn(|conn| {
        CoreRepository::find_exact(
            conn,
            &package.repo_name,
            &package.pkg_name,
            package.pkg_id.as_deref(),
            package.pkg_family.as_deref(),
            &package.version,
        )
    })?;

    Ok(existing.map(Into::into))
}

/// Perform updates for the given update targets.
///
/// Each update is essentially an install of the new version followed by
/// cleanup of old versions (unless `keep_old` is true). An updated build
/// of the same version replaces the previous build in either case.
pub async fn perform_update(
    ctx: &SoarContext,
    plan: UpdatePlan,
    keep_old: bool,
    no_verify: bool,
) -> SoarResult<UpdateReport> {
    let UpdatePlan {
        updates,
        read: resolved_packages,
        ..
    } = plan;
    debug!(
        count = updates.len(),
        keep_old = keep_old,
        "performing updates"
    );

    // The file is written as it is now, so only a declaration that has not
    // changed since it was read has its version recorded.
    let current = declared_here()?.packages;
    let unchanged = |r: &ResolvedPackage| {
        current
            .iter()
            .any(|c| c.name == r.name && c.declared == r.declared && c.version == r.version)
    };
    let url_tracking: Vec<(String, String, Option<String>)> = updates
        .iter()
        .filter(|u| u.repo_name == "local")
        .filter_map(|u| {
            resolved_packages
                .iter()
                .find(|r| {
                    r.name == u.pkg_name
                        && has_update_source(r)
                        && !r.floats_on_forge()
                        && unchanged(r)
                })
                .map(|_| {
                    (
                        u.pkg_name.clone(),
                        u.new_version.clone(),
                        u.update_toml_url.clone(),
                    )
                })
        })
        .collect();

    // Only an update of what a declaration names moves its lock entry: a
    // package of the same name from another source is not the declared one.
    let declared: Vec<(String, Package)> = updates
        .iter()
        .filter(|u| u.declared)
        .filter_map(|u| {
            let pkg = &u.target.package;
            let declaration = resolved_packages.iter().find(|r| declares(r, pkg))?;
            Some((declaration.name.clone(), pkg.clone()))
        })
        .collect();

    let targets = updates
        .into_iter()
        .map(|mut u| {
            u.target.keep_others |= keep_old;
            if u.declared {
                let declarations = || {
                    resolved_packages
                        .iter()
                        .filter(|r| declares(r, &u.target.package))
                };
                let arch_check = declarations().find_map(|r| r.arch_check);
                let no_verify = declarations().any(|r| r.skips_verify());
                u.target.arch_check = arch_check.or(u.target.arch_check);
                u.target.no_verify |= no_verify;
            }
            u.target
        })
        .collect();
    let options = InstallOptions {
        no_verify,
        ..Default::default()
    };
    let install_report = install_targets(ctx, targets, &options, InstallMode::Update).await?;

    if !declared.is_empty() {
        let diesel_db = ctx.diesel_core_db()?;
        let records = installed_locks(diesel_db, &declared, &install_report.installed);
        if let Err(e) = PackagesConfig::record_locked(&records, &resolved_packages, None) {
            warn!("Failed to update the lock file: {e}");
        }
    }

    let mut url_updates = Vec::new();
    let diesel_db = ctx.diesel_core_db()?;
    for (pkg_name, new_version, new_url) in url_tracking {
        let is_installed = diesel_db
            .with_conn(|conn| {
                CoreRepository::list_filtered(
                    conn,
                    Some("local"),
                    Some(&pkg_name),
                    None,
                    Some(&new_version),
                    Some(true),
                    None,
                    Some(1),
                    None,
                )
            })
            .map(|pkgs| !pkgs.is_empty())
            .unwrap_or(false);

        if is_installed {
            if let Err(e) = PackagesConfig::update_package(
                &pkg_name,
                new_url.as_deref(),
                Some(&new_version),
                None,
            ) {
                warn!(
                    "Failed to update version for '{}' in packages.toml: {}",
                    pkg_name, e
                );
            }

            url_updates.push(UrlUpdateInfo {
                pkg_name,
                new_version,
                new_url,
            });
        }
    }

    Ok(UpdateReport {
        updated: install_report.installed,
        failed: install_report.failed,
        url_updates,
    })
}

#[cfg(test)]
#[path = "update_tests.rs"]
mod tests;
