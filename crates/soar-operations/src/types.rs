use std::path::PathBuf;

use soar_core::{
    database::models::{InstalledPackage, Package},
    package::install::InstallTarget,
};

/// Options for an install operation.
#[derive(Debug, Default)]
pub struct InstallOptions {
    pub force: bool,
    /// Keep the other installed versions of a package. Another release of a
    /// package installed from a URL is then installed beside it.
    pub keep: bool,
    pub portable: Option<String>,
    pub portable_home: Option<String>,
    pub portable_config: Option<String>,
    pub portable_share: Option<String>,
    pub portable_cache: Option<String>,
    pub binary_only: bool,
    /// Give the installed packages no desktop entries or icons. Their updates
    /// keep this.
    pub no_desktop: bool,
    /// Link local files where they lie instead of copying them.
    pub integrate: bool,
    pub no_verify: bool,
    /// Install a package built for a machine this system does not run.
    pub no_arch_check: bool,
    pub name_override: Option<String>,
    pub version_override: Option<String>,
    pub pkg_type_override: Option<String>,
}

/// Result of resolving a single package query.
pub enum ResolveResult {
    /// Resolved to install targets.
    Resolved(Vec<InstallTarget>),
    /// Multiple candidates found; caller must pick one.
    Ambiguous(AmbiguousPackage),
    /// Package not found.
    NotFound(String),
    /// Already installed (and not --force).
    AlreadyInstalled {
        pkg_name: String,
        repo_name: String,
        version: String,
        /// The version the request names, when it is another release of the
        /// installed package. `--force` replaces the install with it.
        requested: Option<String>,
    },
}

/// Multiple matching packages for a query.
pub struct AmbiguousPackage {
    pub query: String,
    pub candidates: Vec<Package>,
    /// The version the query names. The chosen candidate is installed at it
    /// and pinned.
    pub version: Option<String>,
}

/// Report returned after installation completes.
pub struct InstallReport {
    pub installed: Vec<InstalledInfo>,
    pub failed: Vec<FailedInfo>,
    pub warnings: Vec<String>,
}

/// Info about a successfully installed package.
#[derive(Debug)]
pub struct InstalledInfo {
    pub pkg_name: String,
    pub pkg_family: Option<String>,
    pub repo_name: String,
    pub version: String,
    pub install_dir: PathBuf,
    pub symlinks: Vec<(PathBuf, PathBuf)>,
    /// Man pages and completions linked out of the package. Counted rather
    /// than listed: a package like gh ships over a hundred manual pages.
    pub shared: Vec<(PathBuf, PathBuf)>,
    pub notes: Option<Vec<String>>,
}

/// Info about a failed operation.
#[derive(Debug)]
pub struct FailedInfo {
    pub pkg_name: String,
    pub error: String,
}

/// Result of resolving packages for removal.
pub enum RemoveResolveResult {
    Resolved(Vec<InstalledPackage>),
    Ambiguous {
        query: String,
        candidates: Vec<InstalledPackage>,
    },
    NotInstalled(String),
}

#[derive(Default)]
pub struct RemoveReport {
    pub removed: Vec<RemovedInfo>,
    pub failed: Vec<FailedInfo>,
    /// Installs linked in place of a removed one that was linked.
    pub relinked: Vec<RemovedInfo>,
}

pub struct RemovedInfo {
    pub pkg_name: String,
    pub repo_name: String,
    pub version: String,
}

/// The updates that a check found, with the declarations it read.
pub struct UpdatePlan {
    pub updates: Vec<UpdateInfo>,
    /// The named packages that match no installed package and no declaration
    /// that could install them.
    pub not_installed: Vec<String>,
    /// The declarations as the check read them. The lock file is only
    /// updated for those that have not changed when the updates finish, so a
    /// declaration changed while the user confirms is not given the download
    /// planned for the old one.
    pub read: Vec<soar_config::packages::ResolvedPackage>,
}

pub struct UpdateInfo {
    pub pkg_name: String,
    pub repo_name: String,
    pub current_version: String,
    pub new_version: String,
    pub target: InstallTarget,
    pub update_toml_url: Option<String>,
    /// Whether a declaration or a repository chose the source of the
    /// update. Only such an update moves the lock entry of a declaration,
    /// not one from the source an install recorded.
    pub declared: bool,
}

pub struct UpdateReport {
    pub updated: Vec<InstalledInfo>,
    pub failed: Vec<FailedInfo>,
    pub url_updates: Vec<UrlUpdateInfo>,
}

/// Tracks URL packages that need their packages.toml updated after successful update.
pub struct UrlUpdateInfo {
    pub pkg_name: String,
    pub new_version: String,
    pub new_url: Option<String>,
}

pub struct SearchResult {
    pub packages: Vec<SearchEntry>,
    pub total_count: usize,
}

pub struct SearchEntry {
    pub package: Package,
    pub installed: bool,
    /// The other versions the repository publishes, newest first.
    pub other_versions: Vec<String>,
}

pub struct PackageListResult {
    pub packages: Vec<PackageListEntry>,
    pub total: usize,
}

pub struct PackageListEntry {
    pub package: Package,
    pub installed: bool,
    /// The other versions the repository publishes, newest first. Only the
    /// newest is listed, so these say what is not being shown.
    pub other_versions: Vec<String>,
}

pub struct InstalledListResult {
    pub packages: Vec<InstalledEntry>,
    pub total_count: usize,
    pub total_size: u64,
}

pub struct InstalledEntry {
    pub package: InstalledPackage,
    pub disk_size: u64,
    pub is_healthy: bool,
    /// Changed by something other than soar since it was installed.
    pub is_modified: bool,
}

pub struct HealthReport {
    pub path_configured: bool,
    pub bin_path: PathBuf,
    /// Where soar puts manual pages, and whether `man` will actually look
    /// there. Set only once a package has installed one, since there is
    /// nothing to warn about otherwise.
    pub man_path: Option<PathBuf>,
    pub man_path_configured: bool,
    pub broken_packages: Vec<BrokenPackage>,
    pub broken_symlinks: Vec<PathBuf>,
    /// Packages changed by something other than soar since they were
    /// installed, which `update` leaves alone.
    pub modified_packages: Vec<InstalledPackage>,
}

pub struct BrokenPackage {
    pub pkg_name: String,
    pub installed_path: String,
}

/// Result of comparing declared packages vs installed packages.
#[derive(Default)]
pub struct ApplyDiff {
    /// Packages to install (declared but not installed).
    pub to_install: Vec<(soar_config::packages::ResolvedPackage, InstallTarget)>,
    /// Packages to update (version mismatch).
    pub to_update: Vec<(soar_config::packages::ResolvedPackage, InstallTarget)>,
    /// Packages to remove (installed but not declared, only with --prune).
    pub to_remove: Vec<InstalledPackage>,
    /// Packages already in sync.
    pub in_sync: Vec<String>,
    /// Packages not found in metadata.
    pub not_found: Vec<String>,
    /// Pending version updates for packages.toml (package_name, version).
    pub pending_version_updates: Vec<(String, String)>,
    /// What the lock file records for declared packages already in sync.
    pub to_lock: Vec<(String, soar_config::packages::Locked)>,
    /// The declarations the diff was computed from. The lock file is only
    /// updated for those that have not changed since.
    pub read: Vec<soar_config::packages::ResolvedPackage>,
}

impl ApplyDiff {
    pub fn has_changes(&self) -> bool {
        !self.to_install.is_empty() || !self.to_update.is_empty() || !self.to_remove.is_empty()
    }

    pub fn has_toml_updates(&self) -> bool {
        !self.pending_version_updates.is_empty()
    }
}

pub struct ApplyReport {
    pub installed_count: usize,
    pub updated_count: usize,
    pub removed_count: usize,
    /// Each package that did not install, update or uninstall, with why.
    pub failed: Vec<FailedInfo>,
}

pub enum PrepareRunResult {
    Ready { path: PathBuf, downloaded: bool },
    Ambiguous(AmbiguousPackage),
}

pub struct RunResult {
    pub exit_code: i32,
}

pub struct VariantInfo {
    pub package: InstalledPackage,
    pub is_active: bool,
}
