//! Local package parsing for installing packages from a file on disk.
//!
//! Mirrors [`crate::package::url::UrlPackage`] but for a path that already
//! exists locally (e.g. `soar add ~/Downloads/foo.AppImage`). The file is
//! copied into the install directory instead of being downloaded.

use std::path::{Path, PathBuf};

use soar_utils::path::resolve_path;

use crate::{
    SoarResult,
    database::models::Package,
    error::SoarError,
    package::url::{detect_pkg_type, parse_filename},
};

/// URL scheme used to carry a local source path through the installer's
/// `download_url` field, so the download stage can branch to a local copy.
pub const LOCAL_SCHEME: &str = "file://";

/// Represents a package parsed from a local file path.
#[derive(Debug, Clone)]
pub struct LocalPackage {
    /// Absolute, expanded path to the source file
    pub path: PathBuf,
    /// Extracted or overridden package name
    pub pkg_name: String,
    /// Package id, set only by an explicit override
    pub pkg_id: Option<String>,
    /// Where the file came from, used to tell apart two local files that
    /// produce the same package name.
    pub pkg_family: Option<String>,
    /// Extracted or overridden version
    pub version: String,
    /// Detected package type from extension (e.g., "appimage")
    pub pkg_type: Option<String>,
    /// Size of the source file in bytes
    pub size: Option<u64>,
}

impl LocalPackage {
    /// Check if an input refers to an existing local path.
    ///
    /// Only path-like inputs are considered so that bare registry queries
    /// (e.g. `jq`, `repo/pkg`, `pkg#id`) are never accidentally treated as
    /// local files. To install a file in the current directory, reference it
    /// explicitly (e.g. `./foo.AppImage`).
    ///
    /// Existing directories match too (so [`Self::from_path`] can report a
    /// clear "not a file" error) rather than falling through to a confusing
    /// "package not found".
    pub fn is_local(input: &str) -> bool {
        let trimmed = input.trim();
        let candidate = trimmed.strip_prefix(LOCAL_SCHEME).unwrap_or(trimmed);

        let looks_path_like =
            candidate.starts_with('~') || candidate.starts_with('.') || candidate.contains('/');
        if !looks_path_like {
            return false;
        }

        resolve_path(candidate).map(|p| p.exists()).unwrap_or(false)
    }

    /// Parse a local file path and extract package metadata.
    pub fn from_path(
        input: &str,
        name_override: Option<&str>,
        version_override: Option<&str>,
        pkg_type_override: Option<&str>,
        pkg_id_override: Option<&str>,
    ) -> SoarResult<Self> {
        let trimmed = input.trim();
        let candidate = trimmed.strip_prefix(LOCAL_SCHEME).unwrap_or(trimmed);

        // Collecting the components drops the `.` a relative input leaves
        // behind, which would otherwise end up in every recorded path.
        let path: PathBuf = resolve_path(candidate)
            .map_err(|err| SoarError::Custom(format!("Invalid local path '{input}': {err}")))?
            .components()
            .collect();

        if !path.is_file() {
            return Err(SoarError::Custom(format!(
                "Local source is not a file: {}",
                path.display()
            )));
        }

        let filename = path
            .file_name()
            .map(|s| s.to_string_lossy().into_owned())
            .ok_or_else(|| {
                SoarError::Custom(format!(
                    "Could not extract filename from {}",
                    path.display()
                ))
            })?;

        let size = path.metadata().ok().map(|m| m.len());

        let mut pkg_type = pkg_type_override
            .map(|s| s.to_lowercase())
            .or_else(|| detect_pkg_type(&filename));

        // The filename extension is the primary signal, but local files may be
        // renamed or extensionless. When the extension tells us nothing, sniff
        // the contents so archives still get extracted. compak only matches
        // genuine archive signatures, so ELF binaries/AppImages stay as-is.
        if pkg_type.is_none() && compak::detect_from_file(&path).is_ok() {
            pkg_type = Some("archive".to_string());
        }

        let (extracted_name, extracted_version) = parse_filename(&filename);

        let pkg_name = name_override
            .map(|s| s.to_lowercase())
            .unwrap_or(extracted_name);

        // Normalize version by stripping a leading "v" for consistency.
        let version = version_override
            .map(|v| v.strip_prefix('v').unwrap_or(v).to_string())
            .unwrap_or(extracted_version);

        let pkg_id = pkg_id_override.map(String::from);
        // Nothing derives an id. The family carries where the file came from,
        // which is what the derived id was standing in for.
        let pkg_family = Some(match pkg_type {
            Some(ref ptype) => format!("local.{pkg_name}-{ptype}"),
            None => format!("local.{pkg_name}"),
        });

        Ok(Self {
            path,
            pkg_id,
            pkg_family,
            pkg_name,
            version,
            pkg_type,
            size,
        })
    }

    /// Convert to a [`Package`] for installation.
    ///
    /// The source path is carried in `download_url` using the `file://`
    /// scheme so the installer can recognize and copy it locally.
    pub fn to_package(&self) -> Package {
        Package {
            id: 0,
            repo_name: "local".to_string(),
            pkg_id: self.pkg_id.clone(),
            pkg_family: self.pkg_family.clone(),
            pkg_name: self.pkg_name.clone(),
            pkg_type: self.pkg_type.clone(),
            version: self.version.clone(),
            download_url: format!("{LOCAL_SCHEME}{}", self.path.display()),
            size: self.size,
            description: format!("Installed from {}", self.path.display()),
            ..Default::default()
        }
    }
}

/// Strip the `file://` scheme from a download URL, returning the local path
/// if the URL refers to a local source.
pub fn local_path_from_url(download_url: &str) -> Option<&Path> {
    download_url.strip_prefix(LOCAL_SCHEME).map(Path::new)
}

#[cfg(test)]
#[path = "local_tests.rs"]
mod tests;
