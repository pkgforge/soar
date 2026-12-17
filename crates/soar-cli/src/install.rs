use nu_ansi_term::Color::{Blue, Cyan, Green, Magenta, Red, Yellow};
use soar_core::{SoarResult, package::install::InstallTarget};
use soar_operations::{InstallOptions, InstallReport, ResolveResult, SoarContext, install, search};
use tabled::{
    builder::Builder,
    settings::{Panel, Style, themes::BorderCorrection},
};
use tracing::{debug, error, info, warn};

use crate::{
    progress::create_wait_job,
    utils::{
        Colored, Icons, ask_target_action, check_requested, display_settings, icon_or,
        select_package_interactively, select_package_interactively_with_installed,
    },
};

const INSTALL_SUMMARY: &str = "some packages were not installed";

#[allow(clippy::too_many_arguments)]
pub async fn install_packages(
    ctx: &SoarContext,
    packages: &[String],
    force: bool,
    keep: bool,
    yes: bool,
    portable: Option<String>,
    portable_home: Option<String>,
    portable_config: Option<String>,
    portable_share: Option<String>,
    portable_cache: Option<String>,
    no_notes: bool,
    binary_only: bool,
    no_desktop: bool,
    integrate: bool,
    ask: bool,
    no_verify: bool,
    no_arch_check: bool,
    name_override: Option<String>,
    version_override: Option<String>,
    pkg_type_override: Option<String>,
    show: bool,
) -> SoarResult<()> {
    debug!(
        count = packages.len(),
        force = force,
        "starting package installation"
    );

    let options = InstallOptions {
        force,
        keep,
        portable: portable.clone(),
        portable_home: portable_home.clone(),
        portable_config: portable_config.clone(),
        portable_share: portable_share.clone(),
        portable_cache: portable_cache.clone(),
        binary_only,
        no_desktop,
        integrate,
        no_verify,
        no_arch_check,
        name_override,
        version_override,
        pkg_type_override,
    };

    if show {
        return install_with_show(ctx, packages, &options, yes, force, ask, no_notes).await;
    }

    // A URL or OCI reference is resolved against its remote here.
    let spinner = create_wait_job("resolving packages");
    let resolution = install::resolve_packages(ctx, packages, &options).await;
    spinner.finish_and_clear();
    let results = resolution?;

    let mut install_targets = Vec::new();
    let mut not_found = 0;
    for result in results {
        match result {
            ResolveResult::Resolved(targets) => {
                install_targets.extend(targets);
            }
            ResolveResult::Ambiguous(amb) => {
                let pkg = if yes {
                    amb.candidates.into_iter().next()
                } else {
                    select_package_interactively(amb.candidates, &amb.query)?
                };

                if let Some(pkg) = pkg {
                    // Install the package that was chosen. Re-resolving it by
                    // name would ask the same ambiguous question again and
                    // answer it with nothing.
                    let version = amb.version.as_deref();
                    chosen_target(ctx, pkg, version, &options, false, &mut install_targets)?;
                }
            }
            ResolveResult::NotFound(name) => {
                not_found += 1;
                error!("Package {} not found", name);
                if let Ok(suggestions) = search::suggest_similar(ctx, &name, 3).await
                    && !suggestions.is_empty()
                {
                    info!("Did you mean: {}?", suggestions.join(", "));
                }
            }
            ResolveResult::AlreadyInstalled {
                pkg_name,
                repo_name,
                version,
                requested,
            } => warn_already_installed(&pkg_name, &repo_name, &version, requested, true),
        }
    }

    if install_targets.is_empty() {
        info!("No packages to install");
        return check_requested(INSTALL_SUMMARY, 0, not_found);
    }

    debug!(targets = install_targets.len(), "resolved install targets");

    if ask && !ask_target_action(&install_targets, "install")? {
        return check_requested(INSTALL_SUMMARY, 0, not_found);
    }

    let report = install::perform_installation(ctx, install_targets, &options).await?;
    display_install_report(&report, no_notes);

    check_requested(INSTALL_SUMMARY, report.failed.len(), not_found)
}

async fn install_with_show(
    ctx: &SoarContext,
    packages: &[String],
    options: &InstallOptions,
    yes: bool,
    force: bool,
    ask: bool,
    no_notes: bool,
) -> SoarResult<()> {
    use soar_core::{database::models::Package, package::query::PackageQuery};
    use soar_db::repository::{
        core::{CoreRepository, SortDirection},
        metadata::MetadataRepository,
    };

    let metadata_mgr = ctx.metadata_manager().await?;
    let diesel_db = ctx.diesel_core_db()?;
    let mut install_targets = Vec::new();
    let mut not_found = 0;

    for package in packages {
        // Local files and remote URLs/GHCR refs aren't registry queries and
        // have nothing to select; resolve them directly.
        if soar_core::package::local::LocalPackage::is_local(package)
            || soar_core::package::url::UrlPackage::is_remote(package)
        {
            let spinner = create_wait_job("resolving packages");
            let resolution =
                install::resolve_packages(ctx, std::slice::from_ref(package), options).await;
            spinner.finish_and_clear();
            for result in resolution? {
                match result {
                    ResolveResult::Resolved(targets) => install_targets.extend(targets),
                    ResolveResult::AlreadyInstalled {
                        pkg_name,
                        repo_name,
                        version,
                        requested,
                    } => warn_already_installed(&pkg_name, &repo_name, &version, requested, false),
                    ResolveResult::NotFound(name) => {
                        not_found += 1;
                        error!("Package {} not found", name);
                    }
                    ResolveResult::Ambiguous(_) => {}
                }
            }
            continue;
        }

        let query = PackageQuery::try_from(package.as_str())?;

        // --show requires a name and no pkg_id
        if query.pkg_id.is_some() || query.name.is_none() {
            let results =
                install::resolve_packages(ctx, std::slice::from_ref(package), options).await?;
            for result in results {
                match result {
                    ResolveResult::Resolved(targets) => {
                        install_targets.extend(targets);
                    }
                    ResolveResult::Ambiguous(amb) => {
                        let pkg = if yes {
                            amb.candidates.into_iter().next()
                        } else {
                            select_package_interactively(amb.candidates, &amb.query)?
                        };

                        if let Some(pkg) = pkg {
                            let version = amb.version.as_deref();
                            chosen_target(ctx, pkg, version, options, true, &mut install_targets)?;
                        }
                    }
                    ResolveResult::NotFound(name) => {
                        not_found += 1;
                        error!("Package {} not found", name);
                        if let Ok(suggestions) = search::suggest_similar(ctx, &name, 3).await
                            && !suggestions.is_empty()
                        {
                            info!("Did you mean: {}?", suggestions.join(", "));
                        }
                    }
                    ResolveResult::AlreadyInstalled {
                        pkg_name,
                        repo_name,
                        version,
                        requested,
                    } => warn_already_installed(&pkg_name, &repo_name, &version, requested, true),
                }
            }
            continue;
        }

        let repo_pkgs: Vec<Package> = if let Some(ref repo_name) = query.repo_name {
            metadata_mgr
                .query_repo(repo_name, |conn| {
                    MetadataRepository::find_filtered(
                        conn,
                        query.name.as_deref(),
                        None,
                        query.family.as_deref(),
                        None,
                        None,
                        Some(SortDirection::Asc),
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
                    query.name.as_deref(),
                    None,
                    query.family.as_deref(),
                    None,
                    None,
                    Some(SortDirection::Asc),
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
            repo_pkgs
        };

        if repo_pkgs.is_empty() {
            not_found += 1;
            let name = query.name.as_ref().unwrap();
            error!("Package {} not found", name);
            if let Ok(suggestions) = search::suggest_similar(ctx, name, 3).await
                && !suggestions.is_empty()
            {
                info!("Did you mean: {}?", suggestions.join(", "));
            }
            continue;
        }

        let installed_packages: Vec<(String, Option<String>, String)> = diesel_db
            .with_conn(|conn| {
                CoreRepository::list_filtered(
                    conn,
                    query.repo_name.as_deref(),
                    query.name.as_deref(),
                    None,
                    None,
                    Some(true),
                    None,
                    None,
                    None,
                )
            })?
            .into_iter()
            .map(|p| (p.pkg_name, p.pkg_family, p.repo_name))
            .collect();

        let pkg = select_package_interactively_with_installed(
            repo_pkgs,
            &query.name.clone().unwrap_or(package.clone()),
            &installed_packages,
        )?;

        let Some(pkg) = pkg else {
            continue;
        };

        let existing_install: Option<soar_core::database::models::InstalledPackage> = diesel_db
            .with_conn(|conn| {
                CoreRepository::list_filtered(
                    conn,
                    Some(&pkg.repo_name),
                    Some(&pkg.pkg_name),
                    pkg.pkg_id.as_deref(),
                    None,
                    None,
                    None,
                    None,
                    Some(SortDirection::Asc),
                )
            })?
            .into_iter()
            // The query cannot narrow by family, and an uninstalled row of the
            // same name would otherwise stand in for the installed one.
            .filter(|ip| ip.pkg_family.as_deref() == pkg.pkg_family.as_deref())
            // Naming a version asks for that one, which another version
            // already installed does not satisfy. So does `--keep`, for the
            // version that the selection installs.
            .find(|ip| {
                ip.is_installed
                    && query
                        .version
                        .as_deref()
                        .or(options.keep.then_some(pkg.version.as_str()))
                        .is_none_or(|v| ip.version == v)
            })
            .map(Into::into);

        if let Some(ref existing) = existing_install
            && existing.is_installed
        {
            warn!(
                "{}:{} ({}) is already installed - {}",
                existing.pkg_name,
                existing.repo_name,
                existing.version,
                if force { "reinstalling" } else { "skipping" }
            );
            if !force {
                info!("Hint: Use --force to reinstall, or --show to see other variants");
                continue;
            }
        }

        let pkg = pkg.resolve(query.version.as_deref());

        install_targets.push(InstallTarget {
            package: pkg,
            existing_install,
            pinned: query.version.is_some(),
            keep_others: query.version.is_some() || options.keep,
            profile: None,
            ..Default::default()
        });
    }

    if install_targets.is_empty() {
        info!("No packages to install");
        return check_requested(INSTALL_SUMMARY, 0, not_found);
    }

    if ask && !ask_target_action(&install_targets, "install")? {
        return check_requested(INSTALL_SUMMARY, 0, not_found);
    }

    let report = install::perform_installation(ctx, install_targets, options).await?;
    display_install_report(&report, no_notes);

    check_requested(INSTALL_SUMMARY, report.failed.len(), not_found)
}

fn display_install_report(report: &InstallReport, no_notes: bool) {
    let settings = display_settings();
    let use_icons = settings.icons();

    for warn_msg in &report.warnings {
        warn!("{warn_msg}");
    }

    for info in &report.installed {
        info!(
            "\n{} {}:{} [{}]",
            icon_or(Icons::CHECK, "*"),
            Colored(Blue, &info.pkg_name),
            Colored(Green, &info.repo_name),
            Colored(Magenta, info.install_dir.display())
        );

        if !info.shared.is_empty() {
            // Listing these would bury the binaries: gh alone ships over a
            // hundred manual pages.
            let mut man = 0;
            let mut completions = 0;
            for (_, link) in &info.shared {
                let path = link.to_string_lossy();
                if path.contains("/man/") {
                    man += 1;
                } else {
                    completions += 1;
                }
            }
            let mut parts = Vec::new();
            if man > 0 {
                parts.push(format!("{man} man page{}", if man == 1 { "" } else { "s" }));
            }
            if completions > 0 {
                parts.push(format!(
                    "{completions} completion{}",
                    if completions == 1 { "" } else { "s" }
                ));
            }
            info!("  {} Linked {}", icon_or("📖", "-"), parts.join(", "));
        }

        if !info.symlinks.is_empty() {
            info!("  {} Binaries:", icon_or("📂", "-"));
            for (target, link) in &info.symlinks {
                info!(
                    "    {} {} {} {}",
                    icon_or(Icons::ARROW, "->"),
                    Colored(Green, link.display()),
                    icon_or("←", "<-"),
                    Colored(Blue, target.display())
                );
            }
        }

        if !no_notes {
            // Most packages have nothing to say, and an empty list would
            // otherwise print a heading with no content under it.
            if let Some(notes) = info.notes.as_ref().filter(|n| !n.is_empty()) {
                info!(
                    "  {} Notes:\n    {}",
                    icon_or("📝", "-"),
                    Colored(Yellow, notes.join("\n    "))
                );
            }
        }
    }

    for err_info in &report.failed {
        error!(
            "Failed to install {}: {}",
            err_info.pkg_name, err_info.error
        );
    }

    let installed_count = report.installed.len();
    let failed_count = report.failed.len();
    let total_packages = installed_count + failed_count;

    if use_icons {
        let mut builder = Builder::new();

        if installed_count > 0 {
            builder.push_record([
                format!("{} Installed", icon_or(Icons::CHECK, "+")),
                format!(
                    "{}/{}",
                    Colored(Green, installed_count),
                    Colored(Cyan, total_packages)
                ),
            ]);
        }
        if failed_count > 0 {
            builder.push_record([
                format!("{} Failed", icon_or(Icons::CROSS, "!")),
                format!("{}", Colored(Red, failed_count)),
            ]);
        }
        if installed_count == 0 && failed_count == 0 {
            builder.push_record([
                format!("{} Status", icon_or(Icons::WARNING, "!")),
                "No packages installed".to_string(),
            ]);
        }

        let table = builder
            .build()
            .with(Panel::header("Installation Summary"))
            .with(Style::rounded())
            .with(BorderCorrection {})
            .to_string();

        info!("\n{table}");
    } else if installed_count > 0 {
        info!(
            "Installed {}/{} packages{}",
            installed_count,
            total_packages,
            if failed_count > 0 {
                format!(", {} failed", failed_count)
            } else {
                String::new()
            }
        );
    } else {
        info!("No packages installed.");
    }
}

/// Says that a package is installed and is skipped, and what `--force` does
/// about it. `show` mentions `--show` for a query that has other variants.
/// Adds the install of a package chosen from several to `targets` at the
/// `version` its query names, or warns that it is installed already.
fn chosen_target(
    ctx: &SoarContext,
    pkg: soar_core::database::models::Package,
    version: Option<&str>,
    options: &InstallOptions,
    show: bool,
    targets: &mut Vec<InstallTarget>,
) -> SoarResult<()> {
    match install::target_for(ctx, pkg, version, options)? {
        ResolveResult::Resolved(resolved) => targets.extend(resolved),
        ResolveResult::AlreadyInstalled {
            pkg_name,
            repo_name,
            version,
            requested,
        } => warn_already_installed(&pkg_name, &repo_name, &version, requested, show),
        ResolveResult::Ambiguous(_) | ResolveResult::NotFound(_) => {}
    }
    Ok(())
}

fn warn_already_installed(
    pkg_name: &str,
    repo_name: &str,
    version: &str,
    requested: Option<String>,
    show: bool,
) {
    warn!("{pkg_name}:{repo_name} ({version}) is already installed - skipping");
    match requested {
        Some(requested) => info!("Hint: Use --force to replace it with {requested}"),
        None if show => info!("Hint: Use --force to reinstall, or --show to see other variants"),
        None => info!("Hint: Use --force to reinstall"),
    }
}
