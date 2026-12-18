use std::{
    ffi::OsString,
    fs,
    os::unix::fs::PermissionsExt,
    path::{Component, Path, PathBuf},
};

use soar_config::{
    config::Config,
    packages::{PackageHooks, SandboxConfig},
};
use soar_db::{models::types::PackageProvide, repository::core::CoreRepository};
use soar_package::app_entries::{self, AppEntry};
use soar_utils::{
    error::FileSystemResult,
    fs::{refresh_icon_theme, remove_contained_dir, walk_dir},
};
use tracing::{debug, trace, warn};

use super::hooks::{HookEnv, run_hook_with_config};

/// Remove every symlink under `dir` that points into `installed_path`.
///
/// Ownership is decided by where the link goes, not by its name: a completion
/// has to be named after its command, so soar cannot mark its own with a
/// suffix the way it does for desktop files. Anything pointing elsewhere
/// belongs to someone else and is left alone.
fn remove_links_into(dir: &Path, installed_path: &Path, removed: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_symlink() {
            if let Ok(target) = fs::read_link(&path)
                && target.starts_with(installed_path)
            {
                trace!("removing link: {}", path.display());
                if fs::remove_file(&path).is_ok() {
                    removed.push(path);
                }
            }
        } else if path.is_dir() {
            remove_links_into(&path, installed_path, removed);
        }
    }
}

/// Removes the package's command links from `bin_path`: the names `provides`
/// declares, and every other link that points into `installed_path`.
fn remove_command_links(
    bin_path: &Path,
    installed_path: &Path,
    provides: Option<&[PackageProvide]>,
    removed: &mut Vec<PathBuf>,
) -> SoarResult<()> {
    if let Some(provides) = provides.filter(|p| !p.is_empty()) {
        removed.extend(remove_provide_symlinks(bin_path, provides, installed_path)?);
    }
    // Links are also found by where they point, which catches aliases and
    // commands a layout published beyond what provides declares.
    remove_links_into(bin_path, installed_path, removed);
    Ok(())
}

/// The directories a package's files are linked into, beyond `bin`.
///
/// Every destination, not only the ones the configured shells ask for: a
/// completion linked while a shell was enabled still has to be unlinked once
/// that shell is turned off.
fn shared_link_dirs(bin_path: &Path) -> Vec<PathBuf> {
    crate::utils::shared_link_targets(bin_path, &[])
        .into_iter()
        .map(|(_, destination, _)| destination)
        .collect()
}

/// Removes the bin-directory symlinks a package's `provides` created, keeping
/// only those that live directly in `bin_path` and resolve into
/// `installed_path`.
///
/// Untrusted provide names could otherwise escape `bin_path` via path traversal
/// or collide with another package's identically named symlink; both cases are
/// skipped here. Returns the links that were actually removed.
pub(crate) fn remove_provide_symlinks(
    bin_path: &Path,
    provides: &[PackageProvide],
    installed_path: &Path,
) -> SoarResult<Vec<PathBuf>> {
    let mut removed = Vec::new();
    for provide in provides {
        for name in provide.bin_symlink_names() {
            let link = bin_path.join(name);
            if link.parent() != Some(bin_path) {
                continue;
            }
            match fs::read_link(&link) {
                Ok(target) if target.starts_with(installed_path) => {
                    trace!("removing provide symlink: {}", link.display());
                    fs::remove_file(&link)
                        .with_context(|| format!("removing provide {}", link.display()))?;
                    removed.push(link);
                }
                _ => {}
            }
        }
    }
    Ok(removed)
}

/// Removes the links soar made into `installed_path`: commands, shared files
/// such as manual pages, desktop entries and icons.
///
/// Links pointing anywhere else belong to another install and are kept.
/// Returns the links that were removed.
pub fn remove_install_links(
    config: &Config,
    installed_path: &Path,
    provides: Option<&[PackageProvide]>,
) -> SoarResult<Vec<PathBuf>> {
    let mut removed_symlinks = Vec::new();
    let bin_path = config.get_bin_path()?;

    // An empty list is stored rather than null once nothing declares
    // provides, and it must not stand in for "this package has links".
    remove_command_links(&bin_path, installed_path, provides, &mut removed_symlinks)?;

    for dir in shared_link_dirs(&bin_path) {
        remove_links_into(&dir, installed_path, &mut removed_symlinks);
    }

    remove_desktop_links_into(config, installed_path, false)?;
    Ok(removed_symlinks)
}

/// Removes the desktop entries and icons that soar linked to the files at
/// the top of `installed_path`. Links that point anywhere else, or that soar
/// did not name, are kept.
pub fn remove_desktop_links(config: &Config, installed_path: &Path) -> SoarResult<()> {
    remove_desktop_links_into(config, installed_path, true)
}

/// Removes the desktop entry and icon links into `installed_path`. With
/// `managed_only`, only those under a name soar gives its links: the others
/// can be the user's or the app's own, and their files stay.
fn remove_desktop_links_into(
    config: &Config,
    installed_path: &Path,
    managed_only: bool,
) -> SoarResult<()> {
    let ours = |path: &Path| {
        (!managed_only || has_managed_name(path))
            && fs::read_link(path).is_ok_and(|target| target.parent() == Some(installed_path))
    };
    let mut remove_action = |path: &Path| -> FileSystemResult<()> {
        if path.extension() == Some(&OsString::from("desktop")) && ours(path) {
            trace!("removing desktop file: {}", path.display());
            unlink(path);
        }
        Ok(())
    };
    // A missing desktop or icon directory means there is nothing of
    // ours in it, not a reason to abandon the removal half-done.
    let desktop_path = config.get_desktop_path()?;
    if desktop_path.is_dir() {
        walk_dir(&desktop_path, &mut remove_action)?;
    }

    let mut removed_icon = false;
    let mut remove_action = |path: &Path| -> FileSystemResult<()> {
        if ours(path) {
            trace!("removing icon symlink: {}", path.display());
            removed_icon |= unlink(path);
        }
        Ok(())
    };
    let icons_path = config.get_icons_path();
    let walked = if icons_path.is_dir() {
        walk_dir(&icons_path, &mut remove_action)
    } else {
        Ok(())
    };
    // Icons removed before a failure are gone all the same.
    if removed_icon {
        refresh_icon_theme(&icons_path, None);
    }
    walked?;
    Ok(())
}

/// Removes the link at `path`, and tells whether it did. A failure leaves
/// only a stale entry or icon, so it is reported and the removal goes on.
fn unlink(path: &Path) -> bool {
    match fs::remove_file(path) {
        Ok(()) => true,
        Err(err) => {
            if err.kind() != std::io::ErrorKind::NotFound {
                warn!("could not remove {}: {err}", path.display());
            }
            false
        }
    }
}

/// Whether `path` has a name soar gives the desktop entries and icons it
/// links: `<name>-soar.<ext>`.
fn has_managed_name(path: &Path) -> bool {
    path.extension().is_some_and(|ext| !ext.is_empty())
        && path
            .file_stem()
            .is_some_and(|stem| stem.to_string_lossy().ends_with("-soar"))
}

/// Formats bytes into human-readable string (e.g., "1.5 MiB")
fn format_size(bytes: u64) -> String {
    const KIB: u64 = 1024;
    const MIB: u64 = KIB * 1024;
    const GIB: u64 = MIB * 1024;

    if bytes >= GIB {
        format!("{:.2} GiB", bytes as f64 / GIB as f64)
    } else if bytes >= MIB {
        format!("{:.2} MiB", bytes as f64 / MIB as f64)
    } else if bytes >= KIB {
        format!("{:.2} KiB", bytes as f64 / KIB as f64)
    } else {
        format!("{} B", bytes)
    }
}

/// Whether `installed_path` names something strictly inside `packages_path`.
///
/// The installed path is read back from the database: `..` is rejected,
/// the prefix comparison is component-wise, and equality is refused so a
/// tampered row can never name the whole tree.
pub(crate) fn path_inside_packages(installed_path: &Path, packages_path: &Path) -> bool {
    installed_path.is_absolute()
        && installed_path
            .components()
            .all(|c| !matches!(c, Component::ParentDir))
        && installed_path
            .strip_prefix(packages_path)
            .is_ok_and(|rest| rest.components().next().is_some())
}

/// The profile whose packages tree holds `installed_path`.
///
/// Earlier releases recorded the default profile for every install, even one
/// made with `--profile`, so the recorded profile alone is not trusted. The
/// most specific configured tree that holds the path wins, and the recorded
/// profile wins among equal trees. A path that no tree holds, or that is or
/// holds a configured tree, keeps `recorded`.
pub fn owning_profile(config: &Config, recorded: &str, installed_path: &Path) -> String {
    let roots: Vec<(&String, PathBuf)> = config
        .profile
        .keys()
        .filter_map(|name| Some((name, config.get_packages_path(Some(name.clone())).ok()?)))
        .collect();
    let canonical = fs::canonicalize(installed_path).ok();
    let holds_tree = |root: &Path| {
        root.starts_with(installed_path)
            || canonical
                .as_ref()
                .is_some_and(|path| fs::canonicalize(root).is_ok_and(|root| root.starts_with(path)))
    };
    if roots.iter().any(|(_, root)| holds_tree(root)) {
        return recorded.to_string();
    }
    roots
        .into_iter()
        .filter(|(_, root)| path_inside_packages(installed_path, root))
        .map(|(name, root)| (root.components().count(), name == recorded, name))
        .max()
        .map_or_else(|| recorded.to_string(), |(.., name)| name.clone())
}

use crate::{
    SoarResult,
    database::{connection::DieselDatabase, models::InstalledPackage},
    error::{ErrorContext, SoarError},
};

pub struct PackageRemover {
    package: InstalledPackage,
    db: DieselDatabase,
    config: Config,
    hooks: Option<PackageHooks>,
    sandbox: Option<SandboxConfig>,
}

/// Give every directory under `path` the owner write bit.
///
/// Without it `remove_dir_all` cannot unlink the entries inside, so a package
/// that installed cleanly could not be removed.
pub fn make_tree_writable(path: &Path) {
    // The walk below never descends through links; the top path gets the
    // same treatment.
    if !fs::symlink_metadata(path).is_ok_and(|m| m.is_dir()) {
        return;
    }
    let Ok(entries) = fs::read_dir(path) else {
        return;
    };
    for entry in entries.flatten() {
        let child = entry.path();
        if child.is_dir() && !child.is_symlink() {
            make_tree_writable(&child);
        }
    }
    if let Ok(meta) = fs::metadata(path) {
        let mode = meta.permissions().mode();
        if mode & 0o200 == 0 {
            fs::set_permissions(path, fs::Permissions::from_mode(mode | 0o200)).ok();
        }
    }
}

impl PackageRemover {
    pub async fn new(package: InstalledPackage, db: DieselDatabase, config: Config) -> Self {
        trace!(
            pkg_name = package.pkg_name,
            pkg_id = package.pkg_id,
            "creating package remover"
        );
        Self {
            package,
            db,
            config,
            hooks: None,
            sandbox: None,
        }
    }

    /// Set hooks configuration for the package removal.
    pub fn with_hooks(mut self, hooks: Option<PackageHooks>) -> Self {
        self.hooks = hooks;
        self
    }

    /// Set sandbox configuration for hook execution.
    pub fn with_sandbox(mut self, sandbox: Option<SandboxConfig>) -> Self {
        self.sandbox = sandbox;
        self
    }

    /// Run a hook command with environment variables set.
    fn run_hook(&self, hook_name: &str, command: &str) -> SoarResult<()> {
        let install_dir = PathBuf::from(&self.package.installed_path);
        let env = HookEnv {
            pkg_id: self.package.pkg_id.as_deref().unwrap_or_default(),
            install_dir: &install_dir,
            pkg_name: &self.package.pkg_name,
            pkg_version: &self.package.version,
        };

        run_hook_with_config(
            &self.config,
            hook_name,
            command,
            &env,
            self.sandbox.as_ref(),
        )
    }

    /// Run pre_remove hook if configured.
    /// This should be called before any file deletions during package removal.
    pub fn run_pre_remove_hook(&self) -> SoarResult<()> {
        if let Some(ref hooks) = self.hooks
            && let Some(ref cmd) = hooks.pre_remove
        {
            self.run_hook("pre_remove", cmd)?;
        }
        Ok(())
    }

    /// Removes the package, its links and its record.
    ///
    /// Returns the desktop entries that the app wrote for itself and that ran
    /// this install. They are left in place, for the caller to move to the
    /// install that takes over, or to remove.
    pub async fn remove(&self) -> SoarResult<Vec<AppEntry>> {
        debug!(
            pkg_name = self.package.pkg_name,
            pkg_id = self.package.pkg_id,
            version = self.package.version,
            repo = self.package.repo_name,
            installed_path = self.package.installed_path,
            "removing {}:{} ({})",
            self.package.pkg_name,
            self.package.repo_name,
            self.package.version
        );

        self.run_pre_remove_hook()?;

        let mut removed_symlinks: Vec<PathBuf> = Vec::new();

        // to prevent accidentally removing required files by other package,
        // remove only if the installation was successful
        if self.package.is_installed {
            trace!("package was installed, removing binaries and links");
            let installed_path = PathBuf::from(&self.package.installed_path);
            removed_symlinks.extend(remove_install_links(
                &self.config,
                &installed_path,
                self.package.provides.as_deref(),
            )?);
        }

        let dir_size = fs::read_dir(&self.package.installed_path)
            .ok()
            .map(|entries| {
                entries
                    .filter_map(|e| e.ok())
                    .filter_map(|e| e.metadata().ok())
                    .filter(|m| m.is_file())
                    .map(|m| m.len())
                    .sum::<u64>()
            });

        let size_str = dir_size
            .map(format_size)
            .unwrap_or_else(|| "unknown".to_string());
        trace!(
            "removing package directory: {} ({})",
            self.package.installed_path, size_str
        );
        // Archives commonly ship directories read-only, and removing a
        // directory's entries needs the write bit on that directory. soar owns
        // this tree, so it may restore what it needs to delete it.
        // The installed path is read back from the database; a row
        // pointing outside the packages tree never reaches the delete.
        // The deletion stays bound to open descriptors, so a link swapped
        // in along the path fails it instead of redirecting it.
        let installed_path = Path::new(&self.package.installed_path);
        let profile = owning_profile(&self.config, &self.package.profile, installed_path);
        let packages_path = self.config.get_packages_path(Some(profile.clone()))?;
        if !path_inside_packages(installed_path, &packages_path) {
            return Err(SoarError::Custom(format!(
                "Refusing to remove package directory outside the packages tree: {}",
                self.package.installed_path
            )));
        }
        // Found while the directory is there, since an app names the file
        // it runs by its real path.
        let app_entries = match self.config.get_desktop_path() {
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
        let already_gone = !fs::symlink_metadata(&self.package.installed_path).is_ok();
        // A missing root holds nothing to delete: warn and keep going, the
        // way a missing package directory does below.
        if packages_path.exists() {
            remove_contained_dir(&packages_path, installed_path).map_err(|err| {
                SoarError::Custom(format!(
                    "removing package directory {}: {err}",
                    self.package.installed_path
                ))
            })?;
        } else {
            warn!(
                "packages directory already removed: {}",
                packages_path.display()
            );
        }
        if already_gone {
            warn!(
                "package directory already removed: {}",
                self.package.installed_path
            );
        };

        trace!("removing package from database");
        let package_id = self.package.id as i32;
        self.db
            .transaction(|conn| {
                CoreRepository::delete_portable(conn, package_id)?;
                CoreRepository::delete(conn, package_id)
            })
            // The directory is gone, so the entries of the app cannot run.
            .inspect_err(|_| app_entries::remove(&app_entries))?;

        for symlink in &removed_symlinks {
            debug!("removed symlink: {}", symlink.display());
        }

        // The sets this package pinned go once nothing else pins them.
        super::onelf_sets::prune_sets(&self.config);

        debug!(
            "removed {}:{} ({}) - reclaimed {}",
            self.package.pkg_name, self.package.repo_name, self.package.version, size_str
        );
        Ok(app_entries)
    }
}

#[cfg(test)]
#[path = "remove_tests.rs"]
mod tests;
