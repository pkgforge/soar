use nu_ansi_term::Color::{Blue, Cyan, Green, LightRed};
use soar_core::SoarResult;
use soar_operations::{RemoveResolveResult, SoarContext, remove};
use tracing::{debug, error, info, warn};

use crate::utils::{Colored, check_requested, confirm_action, select_package_interactively};

const REMOVE_SUMMARY: &str = "some packages were not removed";

pub async fn remove_packages(
    ctx: &SoarContext,
    packages: &[String],
    yes: bool,
    all: bool,
) -> SoarResult<()> {
    debug!(
        count = packages.len(),
        all = all,
        "starting package removal"
    );

    let results = remove::resolve_removals(ctx, packages, all)?;

    let mut to_remove = Vec::new();
    let mut not_installed = 0;
    for result in results {
        match result {
            RemoveResolveResult::Resolved(pkgs) => {
                if pkgs.len() > 1 && !yes {
                    info!(
                        "The following {} packages will be removed:",
                        Colored(Cyan, pkgs.len())
                    );
                    for pkg in &pkgs {
                        info!(
                            "  - {}:{} ({})",
                            Colored(Blue, &pkg.pkg_name),
                            Colored(Green, &pkg.repo_name),
                            Colored(LightRed, &pkg.version)
                        );
                    }
                    if !confirm_action("Proceed with removal?")? {
                        info!("Removal cancelled");
                        continue;
                    }
                }
                to_remove.extend(pkgs);
            }
            RemoveResolveResult::Ambiguous {
                query,
                candidates,
            } => {
                if yes {
                    if let Some(pkg) = candidates.into_iter().next() {
                        to_remove.push(pkg);
                    }
                } else {
                    let pkg = select_package_interactively(candidates, &query)?;
                    if let Some(pkg) = pkg {
                        to_remove.push(pkg);
                    }
                }
            }
            RemoveResolveResult::NotInstalled(name) => {
                not_installed += 1;
                warn!("Package {} is not installed.", name);
            }
        }
    }

    if to_remove.is_empty() {
        return check_requested(REMOVE_SUMMARY, 0, not_installed);
    }

    let report = remove::perform_removal(ctx, to_remove).await?;

    for removed in &report.removed {
        info!(
            "Removed {}:{} ({})",
            removed.pkg_name, removed.repo_name, removed.version
        );
    }

    for linked in &report.relinked {
        info!(
            "Linked {}:{} ({}) in its place",
            linked.pkg_name, linked.repo_name, linked.version
        );
    }

    for failed in &report.failed {
        error!("Failed to remove {}: {}", failed.pkg_name, failed.error);
    }

    debug!("package removal completed");
    check_requested(REMOVE_SUMMARY, report.failed.len(), not_installed)
}
