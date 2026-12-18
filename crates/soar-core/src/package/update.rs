use std::path::{Path, PathBuf};

use soar_config::config::Config;
use soar_db::repository::core::CoreRepository;
use soar_package::app_entries;
use soar_utils::{fs::remove_contained_dir, path::is_same_path};
use tracing::warn;

use super::remove::{owning_profile, path_inside_packages};
use crate::{
    SoarResult,
    database::{connection::DieselDatabase, models::Package},
    error::SoarError,
};

/// What `partition_old_versions` decides: `(clear, keep)`.
///
/// Cleared rows carry their profile so the deletion can resolve the same
/// root the row was measured against.
type PartitionedRows = (Vec<(i32, PathBuf, String)>, Vec<String>);

/// Splits old-version rows into records to clear and paths to keep.
///
/// Pure so the policy is testable without a database. A missing directory
/// needs no filesystem work but its record still goes; a row outside its
/// own tree is kept with its record.
fn partition_old_versions(
    rows: &[(i32, String, String)],
    packages_root: &dyn Fn(&str) -> SoarResult<PathBuf>,
) -> SoarResult<PartitionedRows> {
    let mut clear = Vec::new();
    let mut keep = Vec::new();
    for (id, installed_path, profile) in rows {
        let path = Path::new(installed_path);
        if !path.exists() {
            clear.push((*id, PathBuf::from(installed_path), profile.clone()));
            continue;
        }
        let root = packages_root(profile)?;
        if path_inside_packages(path, &root) {
            clear.push((*id, PathBuf::from(installed_path), profile.clone()));
        } else {
            keep.push(installed_path.clone());
        }
    }
    Ok((clear, keep))
}

/// Removes old versions of a package after a successful update.
///
/// This function finds all installed versions of the package (by pkg_id, pkg_name, repo_name)
/// that are older than the current version and removes them from disk and database.
/// If `force` is true, removes pinned packages too. Otherwise only unpinned packages.
///
/// A row pointing outside its own tree keeps its record and is skipped
/// with a warning.
pub fn remove_old_versions(
    package: &Package,
    db: &DieselDatabase,
    force: bool,
    config: &Config,
) -> SoarResult<()> {
    remove_old_versions_with(package, db, force, config, |_| {})
}

/// Like [`remove_old_versions`], notifying the caller only when a distinct
/// old directory has been removed. A missing directory or a deleted row
/// pointing to the newest install is not a command retirement.
pub fn remove_old_versions_with(
    package: &Package,
    db: &DieselDatabase,
    force: bool,
    config: &Config,
    removed: impl FnMut(&Path),
) -> SoarResult<()> {
    remove_versions(package, db, force, config, None, removed)
}

/// Removes only the superseded build identified by `old_id`. This keeps
/// distinct older versions when a new layout or download replaces a build
/// of the same version. As in [`remove_old_versions_with`], only removal
/// of a distinct directory notifies the caller. A pinned build is kept
/// unless `force` is set.
pub fn remove_replaced_build(
    package: &Package,
    old_id: u64,
    db: &DieselDatabase,
    force: bool,
    config: &Config,
    removed: impl FnMut(&Path),
) -> SoarResult<()> {
    remove_versions(package, db, force, config, Some(old_id), removed)
}

fn remove_versions(
    package: &Package,
    db: &DieselDatabase,
    force: bool,
    config: &Config,
    only: Option<u64>,
    mut removed: impl FnMut(&Path),
) -> SoarResult<()> {
    let Package {
        pkg_id,
        pkg_family,
        pkg_name,
        repo_name,
        ..
    } = package;

    let (latest, mut old_packages) = db.with_conn(|conn| {
        CoreRepository::get_old_package_paths(
            conn,
            pkg_id.as_deref(),
            pkg_family.as_deref(),
            pkg_name,
            repo_name,
            force,
        )
    })?;

    if let Some(id) = only {
        old_packages.retain(|(old, ..)| u64::try_from(*old) == Ok(id));
    }
    for (_, installed_path, profile) in &mut old_packages {
        *profile = owning_profile(config, profile, Path::new(installed_path));
    }
    let packages_root = |profile: &str| -> SoarResult<PathBuf> {
        Ok(config.get_packages_path(Some(profile.to_string()))?)
    };
    let (clear, keep) = partition_old_versions(&old_packages, &packages_root)?;
    for installed_path in &keep {
        warn!(
            installed_path = installed_path,
            "refusing to remove package directory outside the packages tree; record kept"
        );
    }

    // A filesystem failure aborts before any record is deleted.
    let mut cleared = Vec::new();
    for (id, installed_path, profile) in &clear {
        // The newest install may name the same directory another way, through
        // a symlink, and that directory is its own.
        let is_latest = latest
            .as_deref()
            .is_some_and(|latest| is_same_path(Path::new(latest), installed_path));
        if !is_latest {
            // An entry that the app wrote for itself and that still runs
            // this version was not taken over when the newer one was linked,
            // for example because this version was not linked. It follows
            // the newer one, or goes with this version, also when its
            // directory is already gone.
            let leftover = match config.get_desktop_path() {
                Ok(desktop_dir) => {
                    app_entries::find(&desktop_dir, installed_path).map_err(|err| {
                        SoarError::Custom(format!(
                            "reading desktop entries in {}: {err}",
                            desktop_dir.display()
                        ))
                    })?
                }
                Err(_) => Vec::new(),
            };
            if installed_path.exists() {
                // The deletion stays bound to open descriptors, so a link
                // swapped in along the path fails it instead of redirecting
                // it.
                let root = packages_root(profile)?;
                remove_contained_dir(&root, installed_path).map_err(|err| {
                    SoarError::Custom(format!(
                        "removing old package directory {}: {err}",
                        installed_path.display()
                    ))
                })?;
                removed(installed_path);
            }
            if let Some(latest) = &latest {
                app_entries::move_to(&leftover, Path::new(latest));
            }
            app_entries::remove(&leftover);
        }
        cleared.push(*id);
    }

    db.transaction(|conn| {
        for id in &cleared {
            CoreRepository::delete(conn, *id)?;
        }
        CoreRepository::delete_replaced(
            conn,
            pkg_id.as_deref(),
            pkg_family.as_deref(),
            pkg_name,
            repo_name,
        )?;
        Ok::<_, diesel::result::Error>(())
    })?;

    Ok(())
}

#[cfg(test)]
#[path = "update_tests.rs"]
mod tests;
