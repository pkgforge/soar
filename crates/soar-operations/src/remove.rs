use std::path::Path;

use soar_core::{
    SoarResult,
    database::models::InstalledPackage,
    package::{local::LocalPackage, query::PackageQuery, remove::PackageRemover, url::UrlPackage},
};
use soar_db::repository::core::{CoreRepository, SortDirection};
use soar_events::{RemoveStage, SoarEvent};
use soar_package::app_entries;
use soar_utils::version::compare_versions;
use tracing::{debug, trace, warn};

use crate::{
    FailedInfo, RemoveReport, RemoveResolveResult, RemovedInfo, SoarContext,
    progress::next_op_id,
    switch::switch_variant,
    utils::{declared_hooks, installed_from_source},
};

/// Resolve package queries into packages to remove.
///
/// For each query, returns a [`RemoveResolveResult`] indicating whether the
/// package was found, is ambiguous, or not installed. With `all`, return
/// every matching variant without broadening a qualified query.
pub fn resolve_removals(
    ctx: &SoarContext,
    packages: &[String],
    all: bool,
) -> SoarResult<Vec<RemoveResolveResult>> {
    debug!(
        count = packages.len(),
        all = all,
        "resolving packages for removal"
    );
    let diesel_db = ctx.diesel_core_db()?;

    let mut results = Vec::with_capacity(packages.len());

    for package in packages {
        // A package installed from a URL is named by that URL as readily as by
        // the name derived from it, and the URL is what the caller has.
        if UrlPackage::is_remote(package) || LocalPackage::is_local(package) {
            let installed = installed_from_source(diesel_db, package)?;
            if installed.is_empty() {
                results.push(RemoveResolveResult::NotInstalled(package.clone()));
            } else if !all && installed.len() > 1 {
                // Releases of one URL share a family, so a URL that no
                // install recorded can name every release still kept.
                results.push(RemoveResolveResult::Ambiguous {
                    query: package.clone(),
                    candidates: installed,
                });
            } else {
                results.push(RemoveResolveResult::Resolved(installed));
            }
            continue;
        }

        let query = PackageQuery::try_from(package.as_str())?;

        let installed_pkgs: Vec<InstalledPackage> = diesel_db
            .with_conn(|conn| {
                CoreRepository::list_filtered(
                    conn,
                    query.repo_name.as_deref(),
                    query.name.as_deref(),
                    query.pkg_id.as_deref(),
                    query.version.as_deref(),
                    None,
                    None,
                    None,
                    Some(SortDirection::Asc),
                )
            })?
            .into_iter()
            // Match the core database's NOCASE collation before selecting variants.
            .filter(|pkg| {
                match &query.family {
                    Some(family) => {
                        pkg.pkg_family
                            .as_deref()
                            .is_some_and(|f| f.eq_ignore_ascii_case(family))
                    }
                    None => true,
                }
            })
            .map(Into::into)
            .collect();

        if installed_pkgs.is_empty() {
            results.push(RemoveResolveResult::NotInstalled(package.clone()));
        } else if !all && installed_pkgs.len() > 1 && query.pkg_id.is_none() {
            results.push(RemoveResolveResult::Ambiguous {
                query: package.clone(),
                candidates: installed_pkgs,
            });
        } else {
            results.push(RemoveResolveResult::Resolved(installed_pkgs));
        }
    }

    Ok(results)
}

/// Remove installed packages. Emits events through the context's event sink.
pub async fn perform_removal(
    ctx: &SoarContext,
    packages: Vec<InstalledPackage>,
) -> SoarResult<RemoveReport> {
    debug!(count = packages.len(), "performing removal");
    if packages.is_empty() {
        return Ok(RemoveReport::default());
    }
    let diesel_db = ctx.diesel_core_db()?.clone();
    let hooks = declared_hooks(None)?;

    let mut removed = Vec::new();
    let mut failed = Vec::new();
    let mut vacated = Vec::new();

    for pkg in packages {
        let op_id = next_op_id();

        ctx.events().emit(SoarEvent::Removing {
            op_id,
            pkg_name: pkg.pkg_name.clone(),
            stage: RemoveStage::RunningHook("pre_remove".into()),
        });

        trace!(
            pkg_name = pkg.pkg_name,
            pkg_id = pkg.pkg_id,
            "removing package"
        );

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
                if pkg.is_installed && !pkg.unlinked {
                    vacated.push((pkg.clone(), app_entries));
                } else {
                    app_entries::remove(&app_entries);
                }
                ctx.events().emit(SoarEvent::Removing {
                    op_id,
                    pkg_name: pkg.pkg_name.clone(),
                    stage: RemoveStage::Complete {
                        size_freed: None,
                    },
                });
                ctx.events().emit(SoarEvent::OperationComplete {
                    op_id,
                    pkg_name: pkg.pkg_name.clone(),
                });

                removed.push(RemovedInfo {
                    pkg_name: pkg.pkg_name,
                    repo_name: pkg.repo_name,
                    version: pkg.version,
                });
            }
            Err(err) => {
                ctx.events().emit(SoarEvent::OperationFailed {
                    op_id,
                    pkg_name: pkg.pkg_name.clone(),
                    error: err.to_string(),
                });

                failed.push(FailedInfo {
                    pkg_name: pkg.pkg_name,
                    error: err.to_string(),
                });
            }
        }
    }

    // Removed after the whole batch, so nothing about to go is linked first.
    let mut relinked = Vec::new();
    for (gone, app_entries) in vacated {
        let next = match successor(ctx, &gone) {
            Ok(next) => next,
            Err(err) => {
                // The program of the entries is gone, and nothing else
                // would remove them later.
                app_entries::remove(&app_entries);
                failed.push(FailedInfo {
                    pkg_name: gone.pkg_name.clone(),
                    error: format!(
                        "removed {}, but could not find an install to link in its place: {err}",
                        gone.version
                    ),
                });
                continue;
            }
        };
        // The app's own entries run the install that takes over, before the
        // switch decides whether that install needs an entry from soar. An
        // entry that cannot run it is gone with the removed install.
        if let Some(next) = &next {
            app_entries::move_to(&app_entries, Path::new(&next.installed_path));
        }
        app_entries::remove(&app_entries);
        let Some(next) = next else {
            continue;
        };
        match switch_variant(ctx, next.id).await {
            Ok(()) => {
                relinked.push(RemovedInfo {
                    pkg_name: next.pkg_name,
                    repo_name: next.repo_name,
                    version: next.version,
                })
            }
            Err(err) => {
                warn!(
                    "could not link {} in place of {}: {err}",
                    next.pkg_name, gone.version
                )
            }
        }
    }

    Ok(RemoveReport {
        removed,
        failed,
        relinked,
    })
}

/// The install to link in place of `gone`, which was linked and is removed.
///
/// None while another install of the name is still linked. Otherwise the same
/// package is preferred over a variant from elsewhere, and the newest version
/// over older ones.
fn successor(ctx: &SoarContext, gone: &InstalledPackage) -> SoarResult<Option<InstalledPackage>> {
    let remaining: Vec<InstalledPackage> = ctx
        .diesel_core_db()?
        .with_conn(|conn| {
            CoreRepository::list_filtered(
                conn,
                None,
                Some(&gone.pkg_name),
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

    if remaining.iter().any(|p| !p.unlinked) {
        return Ok(None);
    }
    let same = |p: &InstalledPackage| {
        p.repo_name == gone.repo_name && p.pkg_id == gone.pkg_id && p.pkg_family == gone.pkg_family
    };
    Ok(remaining.into_iter().max_by(|a, b| {
        same(a)
            .cmp(&same(b))
            .then_with(|| compare_versions(&a.version, &b.version))
    }))
}

#[cfg(test)]
#[path = "remove_tests.rs"]
mod tests;
