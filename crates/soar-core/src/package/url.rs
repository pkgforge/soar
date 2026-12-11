//! URL package parsing for installing packages from arbitrary URLs.

use std::sync::OnceLock;

use regex::Regex;
use soar_utils::path::is_safe_component;

use crate::{SoarResult, database::models::Package, error::SoarError};

/// Represents a package parsed from a URL or GHCR reference.
#[derive(Debug, Clone)]
pub struct UrlPackage {
    /// The original URL or GHCR reference
    pub url: String,
    /// Extracted or overridden package name
    pub pkg_name: String,
    /// Package id, only when the caller supplied one. Nothing derives an id:
    /// repositories on the declarative format publish none, so inventing one
    /// here would be the only place they came from.
    pub pkg_id: Option<String>,
    /// Where the package came from, used to tell apart two sources that
    /// produce the same name. This is what an id used to stand in for.
    pub pkg_family: Option<String>,
    /// Extracted or overridden version
    pub version: String,
    /// Detected package type from extension (e.g., "appimage")
    pub pkg_type: Option<String>,
    /// Whether this is a GHCR package reference
    pub is_ghcr: bool,
    /// Optional size in bytes
    pub size: Option<u64>,
}

impl UrlPackage {
    /// Check if a string is a valid HTTP(S) URL.
    pub fn is_url(input: &str) -> bool {
        let input = input.trim();
        let lower = input.to_lowercase();
        if !lower.starts_with("http://") && !lower.starts_with("https://") {
            return false;
        }
        url::Url::parse(input).is_ok()
    }

    /// Check if a string is a GHCR (GitHub Container Registry) package reference.
    ///
    /// Recognizes formats like:
    /// - `ghcr.io/org/repo:tag`
    /// - `ghcr.io/org/repo@sha256:digest`
    /// - `ghcr.io/org/repo` (implies :latest)
    pub fn is_ghcr(input: &str) -> bool {
        strip_ghcr_prefix(input.trim()).is_some()
    }

    /// Check if input is either a URL or GHCR reference.
    pub fn is_remote(input: &str) -> bool {
        Self::is_url(input) || Self::is_ghcr(input)
    }

    /// Parse a remote reference (URL or GHCR) and extract package metadata.
    pub fn from_remote(
        input: &str,
        name_override: Option<&str>,
        version_override: Option<&str>,
        pkg_type_override: Option<&str>,
        pkg_id_override: Option<&str>,
    ) -> SoarResult<Self> {
        if Self::is_ghcr(input) {
            Self::from_ghcr(
                input,
                name_override,
                version_override,
                pkg_type_override,
                pkg_id_override,
            )
        } else if Self::is_url(input) {
            Self::from_url(
                input,
                name_override,
                version_override,
                pkg_type_override,
                pkg_id_override,
            )
        } else {
            Err(SoarError::Custom(format!(
                "Invalid remote reference: {}. Expected HTTP(S) URL or ghcr.io/... reference",
                input
            )))
        }
    }

    /// Rejects a name or id that is not usable as a single path component.
    ///
    /// Both are joined into the install dir and interpolated into resource
    /// paths, so a caller-supplied override containing `/` or `..` would escape
    /// it. The derived defaults are always dot-separated and unaffected.
    fn validate_names(
        pkg_name: &str,
        pkg_id: Option<&str>,
        pkg_family: Option<&str>,
    ) -> SoarResult<()> {
        if !is_safe_component(pkg_name) {
            return Err(SoarError::Custom(format!(
                "Invalid package name '{}': must be a single path component",
                pkg_name
            )));
        }
        for (label, value) in [("id", pkg_id), ("family", pkg_family)] {
            if let Some(value) = value
                && !is_safe_component(value)
            {
                return Err(SoarError::Custom(format!(
                    "Invalid package {label} '{value}': must be a single path component"
                )));
            }
        }
        Ok(())
    }

    /// Parse a GHCR reference and extract package metadata.
    pub fn from_ghcr(
        reference: &str,
        name_override: Option<&str>,
        version_override: Option<&str>,
        pkg_type_override: Option<&str>,
        pkg_id_override: Option<&str>,
    ) -> SoarResult<Self> {
        let reference = reference.trim();

        let Some(path) = strip_ghcr_prefix(reference) else {
            return Err(SoarError::Custom(format!(
                "Invalid GHCR reference: {}",
                reference
            )));
        };

        let (package, tag) = if let Some((pkg, digest)) = path.split_once('@') {
            (pkg, digest.to_string())
        } else if let Some((pkg, tag)) = path.split_once(':') {
            (pkg, tag.to_string())
        } else {
            (path, "latest".to_string())
        };

        let pkg_name = name_override
            .map(|s| s.to_lowercase())
            .unwrap_or_else(|| package.rsplit('/').next().unwrap_or(package).to_lowercase());

        // Normalize version by stripping "v" prefix for consistency
        let version = version_override
            .map(|v| v.strip_prefix('v').unwrap_or(v).to_string())
            .unwrap_or_else(|| tag.strip_prefix('v').unwrap_or(&tag).to_string());

        let pkg_id = pkg_id_override.map(String::from);
        let pkg_family = Some(package.replace('/', "."));

        let pkg_type = pkg_type_override.map(|s| s.to_lowercase());

        Self::validate_names(&pkg_name, pkg_id.as_deref(), pkg_family.as_deref())?;

        Ok(Self {
            url: format!("ghcr.io/{path}"),
            pkg_id,
            pkg_family,
            pkg_name,
            version,
            pkg_type,
            is_ghcr: true,
            size: None,
        })
    }

    /// Parse a URL and extract package metadata from filename.
    ///
    /// # Example
    /// ```
    /// use soar_core::package::url::UrlPackage;
    ///
    /// let url = "https://github.com/pkgforge/soar/releases/download/v0.8.1/soar-0.8.1-x86_64-linux";
    /// let pkg = UrlPackage::from_url(url, None, None, None, None).unwrap();
    /// assert_eq!(pkg.pkg_name, "soar");
    /// assert_eq!(pkg.version, "0.8.1");
    /// ```
    pub fn from_url(
        url: &str,
        name_override: Option<&str>,
        version_override: Option<&str>,
        pkg_type_override: Option<&str>,
        pkg_id_override: Option<&str>,
    ) -> SoarResult<Self> {
        let url = url.trim();

        if !Self::is_url(url) {
            return Err(SoarError::Custom(format!("Invalid URL: {}", url)));
        }

        // Extract filename from URL path
        let filename = url
            .rsplit('/')
            .next()
            .and_then(|s| s.split('?').next()) // Remove query params
            .ok_or_else(|| SoarError::Custom("Could not extract filename from URL".into()))?;

        if filename.is_empty() {
            return Err(SoarError::Custom(
                "Could not extract filename from URL".into(),
            ));
        }

        // Detect package type from extension or use override
        let pkg_type = pkg_type_override
            .map(|s| s.to_lowercase())
            .or_else(|| detect_pkg_type(filename));

        // Extract name and version from filename
        let (extracted_name, extracted_version) = parse_filename(filename);

        // Apply overrides or use extracted values
        let pkg_name = name_override
            .map(|s| s.to_lowercase())
            .unwrap_or(extracted_name);

        // A release is tagged with its version, while the asset in it is named
        // however the project chose, so the tag is preferred over the filename
        // where the URL has one. An explicit override still wins over both.
        let version = version_override
            .map(|v| v.strip_prefix('v').unwrap_or(v).to_string())
            .or_else(|| crate::package::release_source::version_from_release_url(url))
            .unwrap_or(extracted_version);

        let pkg_id = pkg_id_override.map(String::from);
        // The host and project the URL points at, falling back to the name so
        // two unrelated downloads sharing a filename stay distinct.
        let pkg_family = extract_family_from_url(url).or_else(|| {
            if let Some(ref ptype) = pkg_type {
                Some(format!("{}-{}", pkg_name, ptype))
            } else {
                Some(pkg_name.clone())
            }
        });

        Self::validate_names(&pkg_name, pkg_id.as_deref(), pkg_family.as_deref())?;

        Ok(Self {
            url: url.to_string(),
            pkg_id,
            pkg_family,
            pkg_name,
            version,
            pkg_type,
            is_ghcr: false,
            size: None,
        })
    }

    /// Convert to a Package struct for installation.
    pub fn to_package(&self) -> Package {
        if self.is_ghcr {
            Package {
                id: 0,
                repo_name: "local".to_string(),
                pkg_id: self.pkg_id.clone(),
                pkg_family: self.pkg_family.clone(),
                pkg_name: self.pkg_name.clone(),
                pkg_type: self.pkg_type.clone(),
                version: self.version.clone(),
                download_url: String::new(),
                ghcr_pkg: Some(self.url.clone()),
                ghcr_size: self.size,
                description: format!("Installed from {}", self.url),
                ..Default::default()
            }
        } else {
            Package {
                id: 0,
                repo_name: "local".to_string(),
                pkg_id: self.pkg_id.clone(),
                pkg_family: self.pkg_family.clone(),
                pkg_name: self.pkg_name.clone(),
                pkg_type: self.pkg_type.clone(),
                version: self.version.clone(),
                download_url: self.url.clone(),
                size: self.size,
                description: format!("Installed from {}", self.url),
                ..Default::default()
            }
        }
    }
}

/// The rest of `input` after a `ghcr.io/` prefix in any letter case.
fn strip_ghcr_prefix(input: &str) -> Option<&str> {
    const PREFIX: &str = "ghcr.io/";
    input
        .get(..PREFIX.len())
        .filter(|p| p.eq_ignore_ascii_case(PREFIX))
        .map(|_| &input[PREFIX.len()..])
}

/// Extract the family from a URL: host plus the first two path segments.
///
/// Examples:
/// - `https://github.com/user/repo/...` becomes `github.com.user.repo`
/// - `https://example.com/foo/bar/...` becomes `example.com.foo.bar`
fn extract_family_from_url(url: &str) -> Option<String> {
    let url = url.trim().to_lowercase();

    // Remove protocol
    let without_protocol = url
        .strip_prefix("https://")
        .or_else(|| url.strip_prefix("http://"))?;

    // Split into host and path
    let (host, path) = without_protocol.split_once('/')?;

    // Take first two path segments
    let parts: Vec<&str> = path.split('/').filter(|s| !s.is_empty()).take(2).collect();

    if parts.len() >= 2 {
        Some(format!("{}.{}.{}", host, parts[0], parts[1]))
    } else if parts.len() == 1 {
        Some(format!("{}.{}", host, parts[0]))
    } else {
        None
    }
}

/// Detect package type from filename extension.
pub(crate) fn detect_pkg_type(filename: &str) -> Option<String> {
    let lower = filename.to_lowercase();

    if lower.ends_with(".appimage") {
        Some("appimage".to_string())
    } else if lower.ends_with(".flatimage") {
        Some("flatimage".to_string())
    } else if lower.ends_with(".runimage") {
        Some("runimage".to_string())
    } else if lower.ends_with(".nixappimage") {
        Some("nixappimage".to_string())
    } else if lower.ends_with(".tar.gz")
        || lower.ends_with(".tgz")
        || lower.ends_with(".tar.xz")
        || lower.ends_with(".tar.bz2")
        || lower.ends_with(".zip")
    {
        Some("archive".to_string())
    } else {
        // Assume binary if no recognized extension
        None
    }
}

/// Architecture words, which are never a package name.
///
/// `x86_64` is why this exists: its trailing `64` reads as a version and its
/// leading `x86` as part of the name, so `tool_x86_64-unknown-linux-musl`
/// parses as `tool_x86` at version `64`.
const ARCH_WORDS: &[&str] = &[
    "x86_64", "ppc64le", "riscv64", "loong64", "aarch64", "armv7l", "armhf", "arm64", "amd64",
    "s390x", "i686", "i386",
];

/// Platform words, which a package may legitimately be called.
///
/// These are only dropped once the name is over, which the version or the
/// architecture marks the start of. A package called `windows` keeps its name;
/// the `windows` in `tool-1.0-windows-x86_64` does not survive.
const PLATFORM_WORDS: &[&str] = &[
    "unknown", "anylinux", "linux", "darwin", "apple", "windows", "musl", "gnu", "static",
];

/// Drop the platform decoration from a filename, leaving what names the
/// package and, where the name carries one, its version.
fn strip_platform_words(base: &str) -> String {
    // Separators are kept as they were: the name pattern joins words with `_`
    // but not with `-`, so rejoining with either would rename the package.
    let mut words: Vec<(String, char)> = Vec::new();
    let mut current = String::new();
    for ch in base.chars() {
        if matches!(ch, '-' | '_') {
            words.push((std::mem::take(&mut current), ch));
        } else {
            current.push(ch);
        }
    }
    words.push((current, '\0'));

    // Rejoin the architecture words a separator split apart, so `x86_64` is one
    // word rather than `x86` followed by something that looks like a version.
    let mut i = 0;
    while i + 1 < words.len() {
        let joined = format!("{}{}{}", words[i].0, words[i].1, words[i + 1].0);
        if ARCH_WORDS.contains(&joined.to_lowercase().as_str()) {
            let sep = words[i + 1].1;
            words[i] = (joined, sep);
            words.remove(i + 1);
            continue;
        }
        i += 1;
    }

    let is_arch = |w: &str| ARCH_WORDS.contains(&w.to_lowercase().as_str());
    let is_platform = |w: &str| PLATFORM_WORDS.contains(&w.to_lowercase().as_str());
    // Everything up to the version or the architecture is the name, however
    // much of it reads like a platform.
    let name_ends = words
        .iter()
        .position(|(w, _)| is_arch(w) || w.starts_with(|c: char| c.is_ascii_digit()))
        .unwrap_or(words.len());

    let mut out = String::new();
    for (index, (word, sep)) in words.iter().enumerate() {
        if word.is_empty() || (index >= name_ends && (is_arch(word) || is_platform(word))) {
            continue;
        }
        if !out.is_empty() {
            out.push(if index == 0 { '-' } else { words[index - 1].1 });
        }
        out.push_str(word);
        let _ = sep;
    }
    out
}

/// Parse filename to extract name and version.
///
/// Handles common patterns like:
///
/// - `Name-Version-platform.ext`
/// - `name_version.ext`
/// - `name-version.ext`
pub fn parse_filename(filename: &str) -> (String, String) {
    static VERSION_RE: OnceLock<Regex> = OnceLock::new();
    let re = VERSION_RE.get_or_init(|| {
        // Match: Name[-_.]v?Version (where version is purely numeric like 1.2.3)
        // The name is words joined by `-` or `_`. A later word starts with a
        // letter and is not `v` and a digit, which would be the version.
        Regex::new(
            r"(?ix)
            ^
            (?P<name>[a-z][a-z0-9]*(?:[-_](?:[a-uw-z][a-z0-9]*|v(?:[a-z][a-z0-9]*)?))*)  # Name
            [-_.]                              # Separator before version
            (?:v)?                             # Optional 'v' prefix
            (?P<version>\d+(?:\.\d+)*)         # Version: only digits and dots (1.2.3)
            (?:[-_.].*)?                       # Rest of filename (platform, arch, etc)
            $
            ",
        )
        .unwrap()
    });

    // Remove extension(s) for parsing
    let base = strip_platform_words(&remove_extensions(filename));

    if let Some(caps) = re.captures(&base) {
        let name = caps
            .name("name")
            .map(|m| m.as_str().to_lowercase())
            .unwrap_or_else(|| base.to_lowercase());

        let version = caps
            .name("version")
            .map(|m| m.as_str().to_string())
            .unwrap_or_else(|| "unknown".to_string());

        (name, version)
    } else {
        // Fallback: use entire base as name, unknown version
        (base.to_lowercase(), "unknown".to_string())
    }
}

/// Remove known extensions from filename.
fn remove_extensions(filename: &str) -> String {
    let lower = filename.to_lowercase();

    let extensions = [
        ".tar.gz",
        ".tar.xz",
        ".tar.bz2",
        ".appimage",
        ".flatimage",
        ".runimage",
        ".nixappimage",
        ".tgz",
        ".zip",
        ".exe",
        ".bin",
    ];

    for ext in extensions {
        if lower.ends_with(ext) {
            return filename[..filename.len() - ext.len()].to_string();
        }
    }

    filename.to_string()
}

#[cfg(test)]
#[path = "url_tests.rs"]
mod tests;
