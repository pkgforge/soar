use std::{collections::HashMap, fs, path::PathBuf};

use documented::{Documented, DocumentedFields};
use serde::{Deserialize, Serialize};
use toml_edit::DocumentMut;
use tracing::info;

pub use crate::entry::is_stav;
use crate::{
    config::{is_system_mode, path_env_var},
    entry,
    error::{ConfigError, Result},
    packages_stav,
    recipe::Recipe,
    utils::write_atomic,
};

/// Declarative package configuration.
/// Defines the desired set of packages to be installed.
#[derive(Clone, Debug, Default, Deserialize, Serialize, Documented, DocumentedFields)]
pub struct PackagesConfig {
    /// Default settings applied to all packages unless overridden.
    pub defaults: Option<PackageDefaults>,

    /// Map of package names to their specifications.
    /// Supports both simple string form (version) and detailed table form.
    #[serde(default)]
    pub packages: HashMap<String, PackageSpec>,

    /// What the lock file records for packages whose declarations name no
    /// version, on this architecture. Only a stav packages file has a lock.
    #[serde(skip)]
    pub locked: HashMap<String, Locked>,
}

/// What a lock file records about a declared package on one architecture.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct Locked {
    /// The version installed.
    pub version: String,
    /// The repository it was installed from, for a repository package.
    pub repo: Option<String>,
    /// The id of the repository package, so another package of the same
    /// name is not taken for it.
    pub pkg_id: Option<String>,
    /// The family of the repository package, for the same reason.
    pub family: Option<String>,
    /// Where it was downloaded from, for a `url` or forge package.
    pub url: Option<String>,
    /// The BLAKE3 checksum of what was downloaded.
    pub bsum: Option<String>,
    /// For a repository package, a digest of how its entry lays the install
    /// out. A version the repository has dropped is only installed from its
    /// URL while the newest entry still has the same layout. A version the
    /// repository still lists takes its layout from that entry.
    pub layout: Option<String>,
}

/// Default settings for all packages.
#[derive(Clone, Debug, Default, Deserialize, Serialize, Documented, DocumentedFields)]
pub struct PackageDefaults {
    /// Default profile to use for installations.
    pub profile: Option<String>,

    /// Whether to install binary only (exclude logs, desktop files, etc).
    pub binary_only: Option<bool>,

    /// Whether packages are installed into the system tree by default.
    /// See the per-package `system` option.
    pub system: Option<bool>,

    /// Glob patterns filtering which files an install keeps.
    #[deprecated(
        since = "0.13.0",
        note = "only the OCI download path applies these; the declarative format does not use it"
    )]
    pub install_patterns: Option<Vec<String>>,

    /// Default sandbox configuration applied to all packages.
    /// Per-package `sandbox` blocks override individual fields, and
    /// `fs_read` / `fs_write` lists are concatenated with these defaults.
    pub sandbox: Option<SandboxConfig>,
}

/// Flexible package specification.
/// Can be either a simple string (version) or a detailed options table.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(untagged)]
pub enum PackageSpec {
    /// Simple form: just a version string (e.g., "1.8.1" or "*" for latest)
    Simple(String),
    /// Detailed form: full options table
    Detailed(Box<PackageOptions>),
    /// A `recipe` block, which only a stav packages file declares.
    #[serde(skip)]
    Recipe(Box<Recipe>),
}

impl Default for PackageSpec {
    fn default() -> Self {
        Self::Simple("*".to_string())
    }
}

/// Binary mapping for custom symlink creation.
/// Maps a source executable path to a custom symlink name.
#[derive(Clone, Debug, PartialEq, Deserialize, Serialize, Documented, DocumentedFields)]
pub struct BinaryMapping {
    /// Path to the executable within the package (relative to install dir).
    pub source: String,

    /// Name for the symlink in the bin directory.
    /// If not specified, uses the filename from source.
    pub link_as: Option<String>,
}

/// Hook commands to run at various stages of package installation.
/// Commands are run with environment variables for paths.
#[derive(
    Clone, Debug, PartialEq, Default, Deserialize, Serialize, Documented, DocumentedFields,
)]
pub struct PackageHooks {
    /// Command to run after the package is downloaded (before extraction).
    pub post_download: Option<String>,

    /// Command to run after the package is extracted.
    pub post_extract: Option<String>,

    /// Command to run after the package is fully installed (symlinks created).
    pub post_install: Option<String>,

    /// Command to run before the package is removed.
    pub pre_remove: Option<String>,
}

/// Build configuration for compiling packages from source.
#[derive(
    Clone, Debug, PartialEq, Default, Deserialize, Serialize, Documented, DocumentedFields,
)]
pub struct BuildConfig {
    /// Shell commands to run for building the package.
    /// Commands are executed in sequence. If any command fails, the build stops.
    /// Available environment variables: $INSTALL_DIR, $PKG_NAME, $PKG_VERSION, $NPROC
    pub commands: Vec<String>,

    /// Optional list of dependencies required for building.
    /// Soar will warn if these are not found in PATH.
    #[serde(default)]
    pub dependencies: Vec<String>,
}

/// Sandbox configuration for restricting hook and build command execution.
/// Uses Landlock (Linux 5.13+) to restrict filesystem access.
#[derive(
    Clone, Debug, PartialEq, Default, Deserialize, Serialize, Documented, DocumentedFields,
)]
pub struct SandboxConfig {
    /// Whether sandboxing is enabled. Defaults to `true` when Landlock is
    /// available. Set to `false` to skip sandboxing entirely (overrides
    /// `require`).
    pub enabled: Option<bool>,

    /// Require sandbox - fail if Landlock is not available instead of falling back
    /// to unsandboxed execution. Use this for builds you don't trust to run unsandboxed.
    pub require: Option<bool>,

    /// Additional paths that can be read (beyond defaults like /usr, /lib, etc).
    #[serde(default)]
    pub fs_read: Vec<String>,

    /// Additional paths that can be written (beyond install_dir and /tmp).
    #[serde(default)]
    pub fs_write: Vec<String>,

    /// Whether to allow network access (requires Landlock V4+, kernel 6.7+).
    pub network: Option<bool>,
}

impl SandboxConfig {
    /// Whether the sandbox should be active. `None` means "yes, when Landlock
    /// is available". Only an explicit `Some(false)` disables it.
    pub fn is_enabled(&self) -> bool {
        self.enabled.unwrap_or(true)
    }

    /// Whether the sandbox is required (i.e. fail if Landlock is unavailable).
    pub fn is_required(&self) -> bool {
        self.require.unwrap_or(false)
    }

    /// Whether outbound network access is permitted.
    pub fn allows_network(&self) -> bool {
        self.network.unwrap_or(false)
    }

    /// Field-level merge: per-package fields override globals; path lists are
    /// concatenated (globals first, then per-package).
    pub fn merge(
        global: Option<&SandboxConfig>,
        package: Option<&SandboxConfig>,
    ) -> Option<SandboxConfig> {
        match (global, package) {
            (None, None) => None,
            (Some(g), None) => Some(g.clone()),
            (None, Some(p)) => Some(p.clone()),
            (Some(g), Some(p)) => {
                let mut fs_read = g.fs_read.clone();
                fs_read.extend(p.fs_read.iter().cloned());
                let mut fs_write = g.fs_write.clone();
                fs_write.extend(p.fs_write.iter().cloned());
                Some(SandboxConfig {
                    enabled: p.enabled.or(g.enabled),
                    require: p.require.or(g.require),
                    fs_read,
                    fs_write,
                    network: p.network.or(g.network),
                })
            }
        }
    }
}

/// Full package options for detailed specification.
#[derive(Clone, Debug, Default, Deserialize, Serialize, Documented, DocumentedFields)]
pub struct PackageOptions {
    /// Package family, which tells apart projects sharing a name.
    ///
    /// The declarative format publishes this rather than a package id, so it
    /// is what disambiguates `bat` the pager from `bat` the batch runner.
    pub family: Option<String>,

    /// Specific package ID (for disambiguation when multiple packages share the same name).
    #[deprecated(
        since = "0.13.0",
        note = "repositories publishing the declarative format have no package id; use `family`"
    )]
    pub pkg_id: Option<String>,

    /// Specific version to install.
    pub version: Option<String>,

    /// Repository to install from.
    pub repo: Option<String>,

    /// Direct URL to download the package from (makes it a "local" package).
    pub url: Option<String>,

    /// Expected BLAKE3 checksum (hex) of the downloaded artifact, for `url` and forge
    /// packages. When set, soar verifies the download against it and refuses to
    /// install on mismatch.
    /// Without it, these user-declared sources install on implicit trust.
    /// Has no effect on registry packages, which already ship their own checksum.
    pub bsum: Option<String>,

    /// GitHub repository in "owner/repo" format for installing from releases.
    /// When set, soar fetches the latest release and downloads the matching asset.
    pub github: Option<String>,

    /// GitLab repository in "owner/repo" format for installing from releases.
    /// When set, soar fetches the latest release and downloads the matching asset.
    pub gitlab: Option<String>,

    /// Codeberg repository in "owner/repo" format for installing from releases.
    /// When set, soar fetches the latest release and downloads the matching asset.
    pub codeberg: Option<String>,

    /// Gitea or Forgejo repository, as the full repository URL
    /// (e.g., "https://git.example.com/owner/repo"), since the instance is not
    /// one soar knows by name. `forgejo` is accepted as the same key: the two
    /// forges speak the same API.
    #[serde(alias = "forgejo")]
    pub gitea: Option<String>,

    /// Glob pattern to match release asset filename (e.g., "*linux*.AppImage").
    /// Required when a forge source is set to select the correct asset.
    pub asset_pattern: Option<String>,

    /// Whether to include pre-release versions when using forge sources.
    #[serde(default)]
    pub include_prerelease: Option<bool>,

    /// Glob pattern to match release tag names (e.g., "v*-stable", "nightly-*").
    /// If not set, the first matching release is used.
    pub tag_pattern: Option<String>,

    /// Custom command to fetch version and download URL.
    /// Output format: line 1 = version, line 2 = download URL, line 3 = size in bytes (optional).
    /// If not set and a forge source is used, version is fetched from releases API.
    pub version_command: Option<String>,

    /// Package type for URL installs (e.g., appimage, flatimage, archive).
    pub pkg_type: Option<String>,

    /// Install this package system-wide, under the system root rather than the
    /// user's. `soar apply` installs these in a separate step that asks for
    /// root; a package declared in `/etc/soar/soar.stav` is system-wide
    /// already and does not need the marker.
    pub system: Option<bool>,

    /// Entrypoint executable name (for URL packages where the binary name differs from package name).
    pub entrypoint: Option<String>,

    /// Multiple binary mappings (source path -> symlink name).
    /// Use this when a package provides multiple executables.
    pub binaries: Option<Vec<BinaryMapping>>,

    /// Path to a nested archive to extract after the main extraction.
    /// Useful for packages that contain archives within archives.
    pub nested_extract: Option<String>,

    /// Subdirectory within the extracted archive to treat as the root.
    /// Useful when archives have a versioned root folder like "app-v1.0/".
    pub extract_root: Option<String>,

    /// Hook commands to run at various stages of installation.
    pub hooks: Option<PackageHooks>,

    /// Build configuration for compiling from source.
    pub build: Option<BuildConfig>,

    /// Sandbox configuration for restricting hook and build command execution.
    /// When set, commands are restricted to read/write only specific paths.
    pub sandbox: Option<SandboxConfig>,

    /// Whether to pin this package (prevents automatic updates).
    #[serde(default)]
    pub pinned: bool,

    /// Profile to install to (overrides default).
    pub profile: Option<String>,

    /// Portable directory configuration.
    pub portable: Option<PortableConfig>,

    /// Glob patterns filtering which files an install keeps, overriding the default.
    #[deprecated(
        since = "0.13.0",
        note = "only the OCI download path applies these; the declarative format does not use it"
    )]
    pub install_patterns: Option<Vec<String>>,

    /// Whether to install binary only.
    pub binary_only: Option<bool>,

    /// Whether the package gets desktop entries and icons. `false` leaves
    /// them out, for an app that registers its own.
    pub desktop_integration: Option<bool>,

    /// Whether soar refuses a download built for a machine this system does
    /// not run. `false` installs it anyway, for a system that runs it through
    /// an emulator.
    pub arch_check: Option<bool>,

    /// Whether soar checks the download against its checksum. `false`
    /// installs whatever is served, for a package whose upstream replaces
    /// its files in place.
    pub verify: Option<bool>,

    /// Custom architecture name mapping.
    /// Maps standard architecture names (e.g., "x86_64", "aarch64") to custom values
    /// used by the package source (e.g., "amd64", "arm64", "x64").
    pub arch_map: Option<HashMap<String, String>>,
}

/// Portable directory configuration for a package.
#[derive(
    Clone, Debug, PartialEq, Default, Deserialize, Serialize, Documented, DocumentedFields,
)]
pub struct PortableConfig {
    /// Base portable path (sets portable_home and portable_config).
    pub path: Option<String>,

    /// Portable home directory.
    pub home: Option<String>,

    /// Portable config directory.
    pub config: Option<String>,

    /// Portable share directory.
    pub share: Option<String>,

    /// Portable cache directory.
    pub cache: Option<String>,
}

/// Resolved package specification with name included.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ResolvedPackage {
    pub name: String,
    pub family: Option<String>,
    #[deprecated(
        since = "0.13.0",
        note = "repositories publishing the declarative format have no package id; use `family`"
    )]
    pub pkg_id: Option<String>,
    pub version: Option<String>,
    pub repo: Option<String>,
    pub url: Option<String>,
    pub bsum: Option<String>,
    pub github: Option<String>,
    pub gitlab: Option<String>,
    pub codeberg: Option<String>,
    pub gitea: Option<String>,
    pub asset_pattern: Option<String>,
    pub include_prerelease: Option<bool>,
    pub tag_pattern: Option<String>,
    pub version_command: Option<String>,
    pub pkg_type: Option<String>,
    pub entrypoint: Option<String>,
    pub binaries: Option<Vec<BinaryMapping>>,
    pub nested_extract: Option<String>,
    pub extract_root: Option<String>,
    pub hooks: Option<PackageHooks>,
    pub build: Option<BuildConfig>,
    pub sandbox: Option<SandboxConfig>,
    pub pinned: bool,
    pub profile: Option<String>,
    pub portable: Option<PortableConfig>,
    #[deprecated(
        since = "0.13.0",
        note = "only the OCI download path applies these; the declarative format does not use it"
    )]
    pub install_patterns: Option<Vec<String>>,
    pub binary_only: bool,
    /// Whether the package gets desktop entries and icons. `None` when the
    /// declaration does not say, which leaves the decision to soar.
    pub desktop_integration: Option<bool>,
    pub system: bool,
    pub arch_map: Option<HashMap<String, String>>,
    /// Whether soar refuses a download built for a machine this system does
    /// not run. `None` when the declaration does not say, which keeps the
    /// check.
    pub arch_check: Option<bool>,
    /// Whether soar checks the download against its checksum. `None` when
    /// the declaration does not say, which keeps the check.
    pub verify: Option<bool>,
    /// What the lock file records for this package, when its declaration
    /// names no version.
    pub locked: Option<Locked>,
    /// A digest of the declaration as soar read it. A lock entry is only
    /// written while the declaration still has this digest.
    pub declared: Option<String>,
    /// The recipe that declares the package, when one does.
    pub recipe: Option<Box<Recipe>>,
}

impl PackageSpec {
    /// Resolve the package specification with defaults applied.
    // Still populated while the OCI path exists; see the field's deprecation.
    #[allow(deprecated)]
    pub fn resolve(&self, name: &str, defaults: Option<&PackageDefaults>) -> ResolvedPackage {
        match self {
            PackageSpec::Simple(version_str) => {
                let version = if version_str == "*" {
                    None
                } else {
                    Some(version_str.clone())
                };
                let pinned = version.is_some();
                ResolvedPackage {
                    name: name.to_string(),
                    family: None,
                    pkg_id: None,
                    version,
                    repo: None,
                    url: None,
                    bsum: None,
                    github: None,
                    gitlab: None,
                    codeberg: None,
                    gitea: None,
                    asset_pattern: None,
                    include_prerelease: None,
                    tag_pattern: None,
                    version_command: None,
                    pkg_type: None,
                    entrypoint: None,
                    binaries: None,
                    nested_extract: None,
                    extract_root: None,
                    hooks: None,
                    build: None,
                    sandbox: defaults.and_then(|d| d.sandbox.clone()),
                    pinned,
                    profile: defaults.and_then(|d| d.profile.clone()),
                    portable: None,
                    install_patterns: defaults.and_then(|d| d.install_patterns.clone()),
                    binary_only: defaults.and_then(|d| d.binary_only).unwrap_or(false),
                    desktop_integration: None,
                    system: defaults.and_then(|d| d.system).unwrap_or(false),
                    arch_map: None,
                    arch_check: None,
                    verify: None,
                    locked: None,
                    declared: None,
                    recipe: None,
                }
            }
            PackageSpec::Detailed(opts) => {
                // Treat "*" as None (latest version)
                let version = opts.version.as_ref().filter(|v| v.as_str() != "*").cloned();
                // URL and forge packages: only pinned if explicitly set
                // Other packages: pinned if explicitly set or if a specific version is requested
                let is_remote = opts.url.is_some()
                    || opts.github.is_some()
                    || opts.gitlab.is_some()
                    || opts.codeberg.is_some()
                    || opts.gitea.is_some();
                let pinned = opts.pinned || (version.is_some() && !is_remote);
                ResolvedPackage {
                    name: name.to_string(),
                    family: opts.family.clone(),
                    pkg_id: opts.pkg_id.clone(),
                    version,
                    repo: opts.repo.clone(),
                    url: opts.url.clone(),
                    bsum: opts.bsum.clone(),
                    github: opts.github.clone(),
                    gitlab: opts.gitlab.clone(),
                    codeberg: opts.codeberg.clone(),
                    gitea: opts.gitea.clone(),
                    asset_pattern: opts.asset_pattern.clone(),
                    include_prerelease: opts.include_prerelease,
                    tag_pattern: opts.tag_pattern.clone(),
                    version_command: opts.version_command.clone(),
                    pkg_type: opts.pkg_type.clone(),
                    entrypoint: opts.entrypoint.clone(),
                    binaries: opts.binaries.clone(),
                    nested_extract: opts.nested_extract.clone(),
                    extract_root: opts.extract_root.clone(),
                    hooks: opts.hooks.clone(),
                    build: opts.build.clone(),
                    sandbox: SandboxConfig::merge(
                        defaults.and_then(|d| d.sandbox.as_ref()),
                        opts.sandbox.as_ref(),
                    ),
                    pinned,
                    profile: opts
                        .profile
                        .clone()
                        .or_else(|| defaults.and_then(|d| d.profile.clone())),
                    portable: opts.portable.clone(),
                    install_patterns: opts
                        .install_patterns
                        .clone()
                        .or_else(|| defaults.and_then(|d| d.install_patterns.clone())),
                    binary_only: opts
                        .binary_only
                        .or_else(|| defaults.and_then(|d| d.binary_only))
                        .unwrap_or(false),
                    desktop_integration: opts.desktop_integration,
                    system: opts
                        .system
                        .or_else(|| defaults.and_then(|d| d.system))
                        .unwrap_or(false),
                    arch_map: opts.arch_map.clone(),
                    arch_check: opts.arch_check,
                    verify: opts.verify,
                    locked: None,
                    declared: None,
                    recipe: None,
                }
            }
            PackageSpec::Recipe(recipe) => {
                ResolvedPackage {
                    name: name.to_string(),
                    version: recipe.version.clone(),
                    // The recipe's own sandbox may name its version, so it is
                    // merged in once the version is known.
                    sandbox: defaults.and_then(|d| d.sandbox.clone()),
                    repo: Some("local".to_owned()),
                    profile: recipe
                        .profile
                        .clone()
                        .or_else(|| defaults.and_then(|d| d.profile.clone())),
                    portable: recipe.portable.clone(),
                    hooks: recipe.hooks.clone(),
                    system: recipe
                        .system
                        .or_else(|| defaults.and_then(|d| d.system))
                        .unwrap_or(false),
                    recipe: Some(recipe.clone()),
                    ..Default::default()
                }
            }
        }
    }
}

impl ResolvedPackage {
    /// Whether the declaration turns off the checksum check.
    pub fn skips_verify(&self) -> bool {
        self.verify == Some(false)
    }

    /// Whether this package installs from a forge release rather than a
    /// registry or a fixed URL.
    pub fn has_forge_source(&self) -> bool {
        self.github.is_some()
            || self.gitlab.is_some()
            || self.codeberg.is_some()
            || self.gitea.is_some()
    }

    /// Whether this forge package follows the newest release rather than naming
    /// a version. Such a declaration is left as written, since the installed
    /// version is already recorded in the database.
    pub fn floats_on_forge(&self) -> bool {
        self.has_forge_source() && self.version.is_none() && self.version_command.is_none()
    }
}

impl PackagesConfig {
    /// The packages file a given `--packages` argument names, or else the
    /// one [`entry::packages_file`] finds.
    pub fn resolve_path(path: Option<&str>) -> Result<PathBuf> {
        match path {
            Some(path) => Ok(PathBuf::from(path)),
            None => entry::packages_file(),
        }
    }

    /// Load packages configuration from file.
    pub fn load(path: Option<&str>) -> Result<Self> {
        Self::load_from(&Self::resolve_path(path)?)
    }

    /// Load the selected packages file without looking up its path again.
    pub fn load_from(config_path: &std::path::Path) -> Result<Self> {
        if !config_path.try_exists()? {
            return Err(ConfigError::PackagesConfigNotFound(
                config_path.display().to_string(),
            ));
        }

        if is_stav(config_path) {
            return packages_stav::load(config_path);
        }

        entry::warn_deprecated(config_path);
        let content = fs::read_to_string(config_path)?;
        let config: PackagesConfig = toml::from_str(&content)?;
        Ok(config)
    }

    /// Get all packages resolved with defaults applied.
    pub fn resolved_packages(&self) -> Vec<ResolvedPackage> {
        self.packages
            .iter()
            .map(|(name, spec): (&String, &PackageSpec)| {
                let mut resolved = spec.resolve(name, self.defaults.as_ref());
                resolved.locked = self.locked.get(name).cloned();
                resolved.declared = Some(packages_stav::digest(spec));
                resolved
            })
            .collect()
    }

    /// Records in the lock file what is installed for declared packages, and
    /// drops entries for packages that are no longer declared.
    ///
    /// `read` holds the declarations the records come from, as soar read
    /// them. A record is left out when its declaration or lock entry changed
    /// since then.
    ///
    /// A TOML packages file has no lock, so nothing is recorded for it.
    pub fn record_locked(
        records: &[(String, Locked)],
        read: &[ResolvedPackage],
        config_path: Option<&str>,
    ) -> Result<()> {
        let path = Self::resolve_path(config_path)?;
        if !is_stav(&path) || !path.try_exists()? {
            return Ok(());
        }
        packages_stav::record(&path, records, read)
    }

    /// Update package fields in packages.toml.
    ///
    /// This preserves comments and formatting in the file. A stav packages
    /// file is never rewritten: what is installed goes to its lock file, by
    /// [`Self::record_locked`].
    /// - If `new_url` is provided, the `url` field is updated and `version` is updated only if it already exists.
    /// - If only `new_version` is provided, the `version` field is added/updated.
    /// - Simple string specs are skipped (user explicitly set a version).
    pub fn update_package(
        package_name: &str,
        new_url: Option<&str>,
        new_version: Option<&str>,
        config_path: Option<&str>,
    ) -> Result<()> {
        let updated = match (new_url, new_version) {
            (Some(_), Some(v)) => format!("URL and version ({})", v),
            (Some(_), None) => "URL".to_string(),
            (None, Some(v)) => format!("version to {}", v),
            (None, None) => return Ok(()),
        };

        let config_path = Self::resolve_path(config_path)?;

        if !config_path.try_exists()? {
            return Err(ConfigError::PackagesConfigNotFound(
                config_path.display().to_string(),
            ));
        }

        if is_stav(&config_path) {
            return Ok(());
        }

        // The same lock as a migration, which moves this file away.
        let _held = crate::entry::lock(&config_path)?;
        let content = fs::read_to_string(&config_path)?;
        let mut doc = content.parse::<DocumentMut>()?;

        let packages = doc
            .get_mut("packages")
            .and_then(|p| p.as_table_mut())
            .ok_or_else(|| ConfigError::Custom("No [packages] section found".into()))?;

        let package = packages.get_mut(package_name).ok_or_else(|| {
            ConfigError::Custom(format!("Package '{}' not found in config", package_name))
        })?;

        if matches!(package, toml_edit::Item::Value(toml_edit::Value::String(_))) {
            info!(
                "Left '{}' as written in {}: its entry is a plain version string, so the {} was not recorded",
                package_name,
                config_path.display(),
                updated
            );
            return Ok(());
        }

        match package {
            toml_edit::Item::Value(toml_edit::Value::InlineTable(table)) => {
                if let Some(url) = new_url {
                    table.insert("url", url.into());
                }
                if let Some(version) = new_version {
                    table.insert("version", version.into());
                }
            }
            toml_edit::Item::Table(table) => {
                if let Some(url) = new_url {
                    table.insert("url", toml_edit::value(url));
                }
                if let Some(version) = new_version {
                    table.insert("version", toml_edit::value(version));
                }
            }
            _ => {
                return Err(ConfigError::Custom(format!(
                    "Unexpected package format for '{}'",
                    package_name
                )));
            }
        }

        write_atomic(&config_path, &doc.to_string())?;

        info!(
            "Updated {} for '{}' in {}",
            updated,
            package_name,
            config_path.display()
        );

        Ok(())
    }
}

/// Writes a documented entry file where soar reads packages from.
pub fn generate_default_packages_config() -> Result<()> {
    let mode = is_system_mode();
    let path = match entry::file_override("PACKAGES_CONFIG", mode)? {
        Some(path) if !is_stav(&path) => {
            return Err(ConfigError::Custom(format!(
                "{} names {}, but `soar defpackages` writes stav; name a .stav file instead",
                path_env_var("PACKAGES_CONFIG", mode),
                path.display(),
            )));
        }
        Some(path) => path,
        None => entry::path(),
    };
    entry::generate(&path, &[])
}

#[cfg(test)]
#[path = "packages_tests.rs"]
mod tests;
