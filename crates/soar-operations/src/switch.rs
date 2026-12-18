use std::path::{Path, PathBuf};

use soar_core::{
    SoarResult,
    database::models::{InstalledPackage, Package},
    error::SoarError,
    package::remove::{remove_desktop_links, remove_install_links},
};
use soar_db::repository::{
    core::{CoreRepository, SortDirection},
    metadata::MetadataRepository,
};
use soar_package::{app_entries, formats::common::setup_portable_dir, integrate_package};
use tracing::debug;

use crate::{
    SoarContext, VariantInfo,
    utils::{has_desktop_integration, link_shared_files, mangle_package_symlinks},
};

/// List all installed variants (pkg_ids) for a given package name.
///
/// Installs that never finished are left out, since there is nothing to
/// switch to.
pub fn list_variants(ctx: &SoarContext, name: &str) -> SoarResult<Vec<VariantInfo>> {
    debug!(name = name, "listing variants");
    let diesel_db = ctx.diesel_core_db()?;

    let packages = diesel_db.with_conn(|conn| {
        CoreRepository::list_filtered(
            conn,
            None,
            Some(name),
            None,
            None,
            Some(true),
            None,
            None,
            Some(SortDirection::Asc),
        )
    })?;

    Ok(packages
        .into_iter()
        .map(|p| {
            let is_active = !p.unlinked;
            let package = p.into();
            VariantInfo {
                package,
                is_active,
            }
        })
        .collect())
}

/// Switch the active variant to the installed package with row id `id`.
///
/// `id` is the [`InstalledPackage::id`] of a variant from [`list_variants`].
/// This unlinks all other variants and links the selected one, including
/// re-creating symlinks and desktop integration. An install from a URL or a
/// local file has no repository metadata, and is integrated as it was when
/// it was installed.
pub async fn switch_variant(ctx: &SoarContext, id: u64) -> SoarResult<()> {
    debug!(id, "switching variant");
    let diesel_db = ctx.diesel_core_db()?;

    let row_id =
        i32::try_from(id).map_err(|_| SoarError::Custom(format!("Invalid variant id {id}")))?;
    let selected_package = diesel_db
        .with_conn(|conn| CoreRepository::find_by_id_with_portable(conn, row_id))?
        .filter(|p| p.is_installed)
        .ok_or_else(|| SoarError::Custom("The selected variant is no longer installed".into()))?;

    let pkg_name = &selected_package.pkg_name;

    // Atomically unlink other variants and link the selected one so the DB
    // is never left in a state where all variants are unlinked.
    // A reinstall can replace the row after it was read. Nothing is unlinked
    // then, or no variant would stay linked.
    let (others, was_linked) = diesel_db
        .transaction(|conn| {
            let was_linked = CoreRepository::linked_paths(conn, pkg_name)?;
            if CoreRepository::link_by_row_id(conn, selected_package.id)? == 0 {
                return Ok(None);
            }
            CoreRepository::unlink_all_but(conn, pkg_name, selected_package.id)
                .map(|others| Some((others, was_linked)))
        })?
        .ok_or_else(|| SoarError::Custom("The selected variant is no longer installed".into()))?;

    let config = ctx.config();
    let bin_dir = config.get_bin_path()?;
    let install_dir = PathBuf::from(&selected_package.installed_path);

    // A command only the previous variant had would otherwise keep running
    // it after the switch. An entry that the app wrote for itself runs the
    // selected variant instead of the one that was linked. An entry of a
    // kept variant that was not linked stays.
    // The entries move first, so a failed link removal cannot leave one
    // behind.
    let desktop_dir = config.get_desktop_path().ok();
    let others: Vec<PathBuf> = others
        .into_iter()
        .map(PathBuf::from)
        .filter(|path| *path != install_dir)
        .collect();
    if let Some(desktop_dir) = &desktop_dir {
        for path in others
            .iter()
            .filter(|path| was_linked.iter().any(|linked| Path::new(linked) == *path))
        {
            app_entries::move_between(desktop_dir, path, &install_dir);
        }
    }
    for path in &others {
        remove_install_links(config, path, None)?;
    }

    let symlinks = mangle_package_symlinks(
        &install_dir,
        &bin_dir,
        selected_package.provides.as_deref(),
        &selected_package.pkg_name,
        &selected_package.version,
        None,
        None,
        None,
        None,
    )
    .await?;
    link_shared_files(&install_dir, &bin_dir, &config.completion_shells());

    let actual_bin = symlinks.first().map(|(src, _)| src.as_path());

    // An install from a URL or a local file has no entry in an index. A
    // package the index no longer has is not known to be off.
    let integrate = match selected_package.desktop_integration {
        Some(setting) => Some(setting),
        None if selected_package.repo_name == "local" => {
            Some(config.has_desktop_integration("local"))
        }
        None => {
            let metadata_mgr = ctx.metadata_manager().await?;
            let pkg: Vec<Package> = metadata_mgr
                .query_repo(&selected_package.repo_name, |conn| {
                    MetadataRepository::find_filtered(
                        conn,
                        Some(&selected_package.pkg_name),
                        selected_package.pkg_id.as_deref(),
                        selected_package.pkg_family.as_deref(),
                        None,
                        Some(1),
                        None,
                    )
                })?
                .unwrap_or_default()
                .into_iter()
                .map(|p| {
                    let mut package: Package = p.into();
                    package.repo_name = selected_package.repo_name.clone();
                    package
                })
                .collect();
            (!pkg.is_empty()).then(|| pkg.iter().all(|p| has_desktop_integration(p, None, config)))
        }
    };

    // The selected variant can keep entries from before a setting turned
    // them off. An index entry found by name alone can be another package's,
    // so only the install's own setting or the configuration removes them.
    // A repository that is no longer configured has no setting.
    let repo_name = selected_package.repo_name.as_str();
    let configured = repo_name == "local"
        || config.desktop_integration.is_some()
        || config.get_repository(repo_name).is_some();
    let turned_off = match selected_package.desktop_integration {
        Some(setting) => !setting,
        None => configured && !config.has_desktop_integration(repo_name),
    };
    // An app that wrote an entry for itself shows up once, under its own.
    let app_owned = desktop_dir
        .as_deref()
        .zip(actual_bin)
        .is_some_and(|(desktop_dir, command)| {
            app_entries::shows_program(desktop_dir, &install_dir, command)
        });
    if turned_off || app_owned {
        remove_desktop_links(config, &install_dir)?;
    }
    let integrate = integrate.unwrap_or(false) && !app_owned;

    let installed_pkg: InstalledPackage = selected_package.into();

    let has_portable = installed_pkg.portable_path.is_some()
        || installed_pkg.portable_home.is_some()
        || installed_pkg.portable_config.is_some()
        || installed_pkg.portable_share.is_some()
        || installed_pkg.portable_cache.is_some();

    // As at install, a package with no command has nothing to integrate.
    // Without desktop integration, this still sets up the portable
    // directories the way the format of the package needs them.
    let integrable = actual_bin.is_some() || install_dir.join(&installed_pkg.pkg_name).is_file();
    if integrable && (integrate || has_portable) {
        integrate_package(
            &install_dir,
            &installed_pkg,
            actual_bin,
            installed_pkg.portable_path.as_deref(),
            installed_pkg.portable_home.as_deref(),
            installed_pkg.portable_config.as_deref(),
            installed_pkg.portable_share.as_deref(),
            installed_pkg.portable_cache.as_deref(),
            integrate,
            config,
        )
        .await?;
    } else if has_portable {
        let bin_path = actual_bin
            .map(|p| p.to_path_buf())
            .unwrap_or_else(|| install_dir.join(&installed_pkg.pkg_name));
        setup_portable_dir(
            &bin_path,
            &installed_pkg,
            installed_pkg.portable_path.as_deref(),
            installed_pkg.portable_home.as_deref(),
            installed_pkg.portable_config.as_deref(),
            installed_pkg.portable_share.as_deref(),
            installed_pkg.portable_cache.as_deref(),
        )?;
    }

    Ok(())
}

#[cfg(test)]
#[path = "switch_tests.rs"]
mod tests;
