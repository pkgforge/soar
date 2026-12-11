use std::{fs, os::unix::fs::MetadataExt, path::Path};

use serde::{Deserialize, Serialize};
use soar_utils::path::is_safe_component;

#[derive(Debug, Clone, Deserialize, Serialize)]
pub enum ProvideStrategy {
    KeepTargetOnly,
    KeepBoth,
    Alias,
}

impl std::fmt::Display for ProvideStrategy {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let msg = match self {
            ProvideStrategy::KeepTargetOnly => "=>",
            ProvideStrategy::KeepBoth => "==",
            ProvideStrategy::Alias => ":",
        };
        write!(f, "{msg}")
    }
}

#[derive(Debug, Default, Deserialize, Serialize, Clone)]
pub struct PackageProvide {
    pub name: String,
    pub target: Option<String>,
    pub strategy: Option<ProvideStrategy>,
    pub symlink_to_bin: bool,
}

impl PackageProvide {
    /// Returns the symlink names this provide creates in the bin directory,
    /// mirroring the install logic in `setup_provide_symlinks`.
    pub fn bin_symlink_names(&self) -> Vec<&str> {
        if self.symlink_to_bin {
            // @name -> bin/name
            return vec![&self.name];
        }
        match (&self.target, &self.strategy) {
            (Some(target), Some(ProvideStrategy::KeepBoth)) => vec![&self.name, target],
            (Some(target), Some(ProvideStrategy::KeepTargetOnly | ProvideStrategy::Alias)) => {
                vec![target]
            }
            _ => vec![&self.name],
        }
    }

    /// Returns `true` if the provide's name and target are safe single path
    /// components, i.e. they cannot escape the bin directory when used as
    /// symlink paths.
    pub fn is_safe(&self) -> bool {
        is_safe_component(&self.name) && self.target.as_deref().is_none_or(is_safe_component)
    }

    pub fn from_string(provide: &str) -> Self {
        let (symlink_to_bin, provide) = if let Some(stripped) = provide.strip_prefix('@') {
            (true, stripped)
        } else {
            (false, provide)
        };

        if let Some((name, target_name)) = provide.split_once("==") {
            Self {
                name: name.to_string(),
                target: Some(target_name.to_string()),
                strategy: Some(ProvideStrategy::KeepBoth),
                symlink_to_bin,
            }
        } else if let Some((name, target_name)) = provide.split_once("=>") {
            Self {
                name: name.to_string(),
                target: Some(target_name.to_string()),
                strategy: Some(ProvideStrategy::KeepTargetOnly),
                symlink_to_bin,
            }
        } else if let Some((name, target_name)) = provide.split_once(":") {
            Self {
                name: name.to_string(),
                target: Some(target_name.to_string()),
                strategy: Some(ProvideStrategy::Alias),
                symlink_to_bin,
            }
        } else {
            Self {
                name: provide.to_string(),
                target: None,
                strategy: None,
                symlink_to_bin,
            }
        }
    }
}

/// One file the package installs out of its artifact.
///
/// `to` is a path inside the package directory, so where it lands says what it
/// is. An empty `source` means the artifact is itself the file.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct PackageFile {
    #[serde(default)]
    pub source: String,
    pub to: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub alias: Vec<String>,
    /// `KEY=VALUE` pairs exported by a wrapper that runs a `bin/` file.
    ///
    /// `{install_dir}` becomes the package directory; anything else, such as
    /// `$HOME`, is expanded by the shell when the wrapper runs.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub env: Vec<String>,
}

/// A side file installed alongside the artifact, pinned by hash.
///
/// Exists because some artifacts are a bare binary with no room for a licence,
/// and a package manager that redistributes them still owes one.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct PackageExtra {
    pub url: String,
    pub to: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub blake3: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sha256: Option<String>,
}

/// An installed path as soar left it.
///
/// Replacing a file gives it a new inode and writing to it moves its change
/// time, and no program can set either back. A path whose `lstat` no longer
/// agrees was changed by something other than soar.
///
/// A symlink is stamped as the link itself, so pointing it elsewhere shows.
/// The file it resolves to needs a stamp of its own.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct FileStamp {
    pub path: String,
    pub ino: u64,
    pub ctime: i64,
    pub ctime_nsec: i64,
}

impl FileStamp {
    /// Stamps `path` as it is now, without following a symlink.
    pub fn of(path: &Path) -> std::io::Result<Self> {
        let meta = fs::symlink_metadata(path)?;
        Ok(Self {
            path: path.to_string_lossy().into_owned(),
            ino: meta.ino(),
            ctime: meta.ctime(),
            ctime_nsec: meta.ctime_nsec(),
        })
    }

    /// Whether the path is gone or no longer the one this stamp was taken of.
    pub fn is_stale(&self) -> bool {
        fs::symlink_metadata(&self.path).map_or(true, |meta| {
            meta.ino() != self.ino
                || meta.ctime() != self.ctime
                || meta.ctime_nsec() != self.ctime_nsec
        })
    }
}

#[cfg(test)]
#[path = "types_tests.rs"]
mod tests;
