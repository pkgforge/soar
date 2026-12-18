//! Database models for soar-core.

use std::fmt::Display;

use serde::{Deserialize, Serialize};
use soar_db::{
    models::types::{FileStamp, PackageExtra, PackageFile, PackageProvide},
    repository::core::InstalledPackageWithPortable,
};
use soar_package::PackageExt;
use soar_utils::hash::hash_string;

/// Package maintainer information.
#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct Maintainer {
    pub name: String,
    pub contact: String,
}

impl Display for Maintainer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{} ({})", self.name, self.contact)
    }
}

/// Remote package metadata from repository.
#[derive(Debug, Clone, Default)]
pub struct Package {
    pub id: u64,
    pub repo_name: String,
    pub disabled: Option<bool>,
    pub disabled_reason: Option<String>,
    pub pkg_id: Option<String>,
    pub pkg_name: String,
    pub pkg_family: Option<String>,
    pub pkg_type: Option<String>,
    pub app_id: Option<String>,
    pub description: String,
    pub version: String,
    pub licenses: Option<Vec<String>>,
    pub download_url: String,
    pub size: Option<u64>,
    pub ghcr_pkg: Option<String>,
    pub ghcr_size: Option<u64>,
    pub ghcr_files: Option<Vec<String>>,
    pub ghcr_blob: Option<String>,
    pub ghcr_url: Option<String>,
    pub bsum: Option<String>,
    pub homepages: Option<Vec<String>>,
    pub notes: Option<Vec<String>>,
    pub source_urls: Option<Vec<String>>,
    pub categories: Option<Vec<String>>,
    pub icon: Option<String>,
    pub desktop: Option<String>,
    pub appstream: Option<String>,
    pub build_id: Option<String>,
    pub build_date: Option<String>,
    pub build_action: Option<String>,
    pub provides: Option<Vec<PackageProvide>>,
    pub snapshots: Option<Vec<String>>,
    pub repology: Option<Vec<String>>,
    pub maintainers: Option<Vec<Maintainer>>,
    pub replaces: Option<Vec<String>>,
    pub soar_syms: bool,
    pub deprecated: bool,
    pub desktop_integration: Option<bool>,
    pub portable: Option<bool>,
    /// Executables inside the artifact, as source path -> installed name.
    /// Pinned side files installed alongside the artifact.
    pub extra: Option<Vec<PackageExtra>>,
    /// What the package takes out of its artifact. Absent means all of it.
    pub files: Option<Vec<PackageFile>>,
}

impl PackageExt for Package {
    fn pkg_name(&self) -> &str {
        &self.pkg_name
    }

    fn pkg_id(&self) -> Option<&str> {
        self.pkg_id.as_deref()
    }

    fn pkg_family(&self) -> Option<&str> {
        self.pkg_family.as_deref()
    }

    fn version(&self) -> &str {
        &self.version
    }

    fn repo_name(&self) -> &str {
        &self.repo_name
    }
}

/// Replace `{{version}}` placeholder in a string with the actual version.
fn resolve_version_placeholder(s: &str, version: &str) -> String {
    s.replace("{{version}}", version)
}

/// Replace `{{version}}` placeholder in an optional string.
fn resolve_version_placeholder_opt(s: Option<&str>, version: &str) -> Option<String> {
    s.map(|s| resolve_version_placeholder(s, version))
}

impl Package {
    /// A digest of the fields that decide how an install of this package is
    /// laid out: what it links and keeps, what it downloads beside it, and
    /// whether it integrates with the desktop. Two entries with the same
    /// digest install the same download the same way.
    pub fn layout_digest(&self) -> String {
        let layout = serde_json::json!({
            "pkg_type": self.pkg_type,
            "provides": self.provides,
            "files": self.files,
            "extra": self.extra,
            "desktop_integration": self.desktop_integration,
        });
        hash_string(&layout.to_string())[..16].to_owned()
    }

    /// Check if a version is available for this package.
    ///
    /// Returns true if the version matches the package's current version
    /// or is present in the snapshots array.
    pub fn has_version(&self, version: &str) -> bool {
        if self.version == version {
            return true;
        }
        self.snapshots
            .as_ref()
            .is_some_and(|s| s.iter().any(|v| v == version))
    }

    /// Create a copy of this package with all `{{version}}` placeholders resolved.
    ///
    /// If `version` is provided, uses that version; otherwise uses the package's version.
    /// This is useful when installing a specific snapshot version.
    pub fn resolve(&self, version: Option<&str>) -> Self {
        let ver = version.unwrap_or(&self.version);
        let mut pkg = self.clone();
        pkg.download_url = resolve_version_placeholder(&self.download_url, ver);
        pkg.ghcr_pkg = resolve_version_placeholder_opt(self.ghcr_pkg.as_deref(), ver);
        pkg.ghcr_blob = resolve_version_placeholder_opt(self.ghcr_blob.as_deref(), ver);
        pkg.ghcr_url = resolve_version_placeholder_opt(self.ghcr_url.as_deref(), ver);
        if version.is_some() {
            pkg.version = ver.to_string();
        }
        pkg
    }
}

/// Installed package record.
#[derive(Debug, Clone)]
pub struct InstalledPackage {
    pub id: u64,
    pub repo_name: String,
    pub pkg_id: Option<String>,
    pub pkg_name: String,
    pub pkg_family: Option<String>,
    pub pkg_type: Option<String>,
    pub version: String,
    pub size: u64,
    pub checksum: Option<String>,
    pub installed_path: String,
    pub installed_date: String,
    pub profile: String,
    pub pinned: bool,
    pub is_installed: bool,
    pub detached: bool,
    pub unlinked: bool,
    pub provides: Option<Vec<PackageProvide>>,
    pub portable_path: Option<String>,
    pub portable_home: Option<String>,
    pub portable_config: Option<String>,
    pub portable_share: Option<String>,
    pub portable_cache: Option<String>,
    pub install_patterns: Option<Vec<String>>,
    /// Where a URL or local install came from, so it can be checked again.
    pub download_url: Option<String>,
    /// The AppImage `.upd_info` string, which names a zsync feed.
    pub update_info: Option<String>,
    /// The files the package runs from, as soar left them.
    pub file_stamps: Option<Vec<FileStamp>>,
    /// Whether the install gets desktop entries and icons, when it was set
    /// for this package.
    pub desktop_integration: Option<bool>,
    /// Whether the install skipped the check that it is built for a machine
    /// this system runs: `Some(false)` when it did.
    pub arch_check: Option<bool>,
}

impl InstalledPackage {
    /// Whether something other than soar has changed the files the package
    /// runs from since it was installed, such as the package updating itself.
    pub fn is_modified(&self) -> bool {
        self.file_stamps
            .as_ref()
            .is_some_and(|stamps| stamps.iter().any(FileStamp::is_stale))
    }
}

impl PackageExt for InstalledPackage {
    fn pkg_name(&self) -> &str {
        &self.pkg_name
    }

    fn pkg_id(&self) -> Option<&str> {
        self.pkg_id.as_deref()
    }

    fn pkg_family(&self) -> Option<&str> {
        self.pkg_family.as_deref()
    }

    fn version(&self) -> &str {
        &self.version
    }

    fn repo_name(&self) -> &str {
        &self.repo_name
    }
}

/// Conversion from soar-db InstalledPackageWithPortable to soar-core InstalledPackage.
impl From<InstalledPackageWithPortable> for InstalledPackage {
    fn from(pkg: InstalledPackageWithPortable) -> Self {
        Self {
            id: pkg.id as u64,
            repo_name: pkg.repo_name,
            pkg_id: pkg.pkg_id,
            pkg_name: pkg.pkg_name,
            pkg_family: pkg.pkg_family,
            pkg_type: pkg.pkg_type,
            version: pkg.version,
            size: pkg.size as u64,
            checksum: pkg.checksum,
            installed_path: pkg.installed_path,
            installed_date: pkg.installed_date,
            profile: pkg.profile,
            pinned: pkg.pinned,
            is_installed: pkg.is_installed,
            detached: pkg.detached,
            unlinked: pkg.unlinked,
            provides: pkg.provides,
            portable_path: pkg.portable_path,
            portable_home: pkg.portable_home,
            portable_config: pkg.portable_config,
            portable_share: pkg.portable_share,
            portable_cache: pkg.portable_cache,
            install_patterns: pkg.install_patterns,
            download_url: pkg.download_url,
            update_info: pkg.update_info,
            file_stamps: pkg.file_stamps,
            desktop_integration: pkg.desktop_integration,
            arch_check: pkg.arch_check,
        }
    }
}

/// Conversion from soar-db core Package to soar-core InstalledPackage.
impl From<soar_db::repository::core::InstalledPackage> for InstalledPackage {
    fn from(pkg: soar_db::repository::core::InstalledPackage) -> Self {
        Self {
            id: pkg.id as u64,
            repo_name: pkg.repo_name,
            pkg_id: pkg.pkg_id,
            pkg_name: pkg.pkg_name,
            pkg_family: pkg.pkg_family,
            pkg_type: pkg.pkg_type,
            version: pkg.version,
            size: pkg.size as u64,
            checksum: pkg.checksum,
            installed_path: pkg.installed_path,
            installed_date: pkg.installed_date,
            profile: pkg.profile,
            pinned: pkg.pinned,
            is_installed: pkg.is_installed,
            detached: pkg.detached,
            unlinked: pkg.unlinked,
            provides: pkg.provides,
            portable_path: None,
            portable_home: None,
            portable_config: None,
            portable_share: None,
            portable_cache: None,
            install_patterns: pkg.install_patterns,
            download_url: pkg.download_url,
            update_info: pkg.update_info,
            file_stamps: pkg.file_stamps,
            desktop_integration: pkg.desktop_integration,
            arch_check: pkg.arch_check,
        }
    }
}

/// Conversion from soar-db metadata Package to soar-core Package.
impl From<soar_db::models::metadata::Package> for Package {
    fn from(pkg: soar_db::models::metadata::Package) -> Self {
        Self {
            id: pkg.id as u64,
            repo_name: String::new(), // Set by caller
            disabled: None,
            disabled_reason: None,
            pkg_id: pkg.pkg_id,
            pkg_name: pkg.pkg_name,
            pkg_family: pkg.pkg_family,
            pkg_type: pkg.pkg_type,
            app_id: pkg.app_id,
            description: pkg.description.unwrap_or_default(),
            version: pkg.version,
            licenses: pkg.licenses,
            download_url: pkg.download_url,
            size: pkg.size.map(|s| s as u64),
            ghcr_pkg: pkg.ghcr_pkg,
            ghcr_size: pkg.ghcr_size.map(|s| s as u64),
            ghcr_files: None,
            ghcr_blob: pkg.ghcr_blob,
            ghcr_url: pkg.ghcr_url,
            bsum: pkg.bsum,
            homepages: pkg.homepages,
            notes: pkg.notes,
            source_urls: pkg.source_urls,
            categories: pkg.categories,
            icon: pkg.icon,
            desktop: pkg.desktop,
            appstream: pkg.appstream,
            build_id: pkg.build_id,
            build_date: pkg.build_date,
            build_action: pkg.build_action,
            provides: pkg.provides,
            snapshots: pkg.snapshots,
            repology: None,
            maintainers: None,
            replaces: pkg.replaces,
            soar_syms: pkg.soar_syms,
            deprecated: false,
            desktop_integration: pkg.desktop_integration,
            portable: pkg.portable,
            extra: pkg.extra,
            files: pkg.files,
        }
    }
}

/// Conversion from soar-db PackageWithRepo to soar-core Package.
impl From<soar_db::models::metadata::PackageWithRepo> for Package {
    fn from(pkg_with_repo: soar_db::models::metadata::PackageWithRepo) -> Self {
        let mut pkg: Package = pkg_with_repo.package.into();
        pkg.repo_name = pkg_with_repo.repo_name;
        pkg
    }
}

#[cfg(test)]
#[path = "models_tests.rs"]
mod tests;
