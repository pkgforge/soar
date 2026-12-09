use soar_core::{
    SoarResult,
    database::models::InstalledPackage,
    error::SoarError,
    package::{local::LocalPackage, query::PackageQuery, remove::PackageRemover, url::UrlPackage},
};
use soar_db::repository::core::{CoreRepository, SortDirection};
use soar_events::{RemoveStage, SoarEvent};
use soar_utils::version::compare_versions;
use tracing::{debug, trace, warn};

use crate::{
    FailedInfo, RemoveReport, RemoveResolveResult, RemovedInfo, SoarContext,
    progress::next_op_id,
    switch::switch_variant,
    utils::{get_package_hooks, installed_from_source},
};

/// Resolve package queries into packages to remove.
///
/// For each query, returns a [`RemoveResolveResult`] indicating whether the
/// package was found, is ambiguous, or not installed.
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
            } else {
                results.push(RemoveResolveResult::Resolved(installed));
            }
            continue;
        }

        let query = PackageQuery::try_from(package.as_str())?;

        // --all flag: remove all installed variants matching the name
        if let (true, None, Some(name)) = (all, query.pkg_id.as_deref(), &query.name) {
            let installed: Vec<InstalledPackage> = diesel_db
                .with_conn(|conn| {
                    CoreRepository::list_filtered(
                        conn,
                        query.repo_name.as_deref(),
                        query.name.as_deref(),
                        None,
                        query.version.as_deref(),
                        None,
                        None,
                        None,
                        Some(SortDirection::Asc),
                    )
                })?
                .into_iter()
                .map(Into::into)
                .collect();

            if installed.is_empty() {
                results.push(RemoveResolveResult::NotInstalled(name.clone()));
            } else {
                results.push(RemoveResolveResult::Resolved(installed));
            }
            continue;
        }

        // `#all` selected every variant, then removed only the one chosen, so
        // it did nothing a bare name did not. `--all` is what removes them all.
        if query.pkg_id.as_deref() == Some("all") {
            return Err(SoarError::InvalidPackageQuery(
                "'#all' is not supported when removing; use --all".into(),
            ));
        }

        // Normal case: find matching installed packages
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
            .map(Into::into)
            .collect();

        if installed_pkgs.is_empty() {
            results.push(RemoveResolveResult::NotInstalled(package.clone()));
        } else if installed_pkgs.len() > 1 && query.pkg_id.is_none() {
            results.push(RemoveResolveResult::Ambiguous {
                query: query.name.clone().unwrap_or(package.clone()),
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
    let diesel_db = ctx.diesel_core_db()?.clone();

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

        let (hooks, sandbox) = get_package_hooks(&pkg.pkg_name);
        let remover = PackageRemover::new(pkg.clone(), diesel_db.clone(), ctx.config().clone())
            .await
            .with_hooks(hooks)
            .with_sandbox(sandbox);

        match remover.remove().await {
            Ok(()) => {
                if pkg.is_installed && !pkg.unlinked {
                    vacated.push(pkg.clone());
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
    for gone in vacated {
        let Some(next) = successor(ctx, &gone)? else {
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
mod tests {
    use std::{path::Path, sync::Arc};

    use soar_config::config::Config;
    use soar_db::models::core::NewPackage;
    use soar_events::NullSink;

    use super::*;

    fn context(root: &Path) -> SoarContext {
        let mut config = Config::default_config::<&str>(&[]);
        config.db_path = Some(root.join("db").display().to_string());
        SoarContext::new(config, Arc::new(NullSink))
    }

    fn add(ctx: &SoarContext, repo: &str, version: &str, unlinked: bool) -> InstalledPackage {
        let db = ctx.diesel_core_db().unwrap();
        let id = db
            .with_conn(|conn| {
                CoreRepository::insert(
                    conn,
                    &NewPackage {
                        repo_name: repo,
                        pkg_name: "foo",
                        version,
                        installed_path: &format!("/packages/{repo}-{version}"),
                        installed_date: "2026-12-09 00:00:00",
                        profile: "default",
                        is_installed: true,
                        unlinked,
                        ..Default::default()
                    },
                )
            })
            .unwrap();
        db.with_conn(|conn| CoreRepository::find_by_id(conn, id))
            .unwrap()
            .unwrap()
            .into()
    }

    #[test]
    fn the_newest_version_of_the_same_package_takes_over() {
        let root = tempfile::tempdir().unwrap();
        let ctx = context(root.path());
        let gone = add(&ctx, "a", "3", false);
        add(&ctx, "a", "1", true);
        let newest = add(&ctx, "a", "2", true);
        add(&ctx, "b", "9", true);
        ctx.diesel_core_db()
            .unwrap()
            .with_conn(|conn| CoreRepository::delete(conn, gone.id as i32))
            .unwrap();

        let next = successor(&ctx, &gone).unwrap().unwrap();

        assert_eq!(next.id, newest.id);
    }

    #[test]
    fn nothing_takes_over_while_another_install_is_linked() {
        let root = tempfile::tempdir().unwrap();
        let ctx = context(root.path());
        let gone = add(&ctx, "a", "2", false);
        add(&ctx, "a", "1", true);
        add(&ctx, "b", "1", false);

        assert!(successor(&ctx, &gone).unwrap().is_none());
    }
}
