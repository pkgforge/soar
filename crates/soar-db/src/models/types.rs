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
mod tests {
    use super::*;

    #[test]
    fn env_accepts_a_list_or_nothing() {
        let many: PackageFile =
            serde_json::from_str(r#"{"source": "xyz", "to": "bin/xyz", "env": ["A=1", "B=two"]}"#)
                .unwrap();
        assert_eq!(many.env, vec!["A=1", "B=two"]);

        let none: PackageFile =
            serde_json::from_str(r#"{"source": "xyz", "to": "bin/xyz"}"#).unwrap();
        assert!(none.env.is_empty());
    }

    #[test]
    fn test_bin_symlink_names_plain() {
        let p = PackageProvide::from_string("clipcatd");
        assert_eq!(p.bin_symlink_names(), vec!["clipcatd"]);
    }

    #[test]
    fn test_bin_symlink_names_at_prefix() {
        let p = PackageProvide::from_string("@clipcat-menu");
        assert!(p.symlink_to_bin);
        assert_eq!(p.bin_symlink_names(), vec!["clipcat-menu"]);
    }

    #[test]
    fn test_bin_symlink_names_keep_both() {
        let p = PackageProvide::from_string("clipcatd==clipcat");
        assert_eq!(p.bin_symlink_names(), vec!["clipcatd", "clipcat"]);
    }

    #[test]
    fn test_bin_symlink_names_keep_target_only() {
        let p = PackageProvide::from_string("clipcatd=>clipcat");
        assert_eq!(p.bin_symlink_names(), vec!["clipcat"]);
    }

    #[test]
    fn test_bin_symlink_names_alias() {
        let p = PackageProvide::from_string("clipcatd:clipcat");
        assert_eq!(p.bin_symlink_names(), vec!["clipcat"]);
    }

    #[test]
    fn test_provide_is_safe() {
        assert!(PackageProvide::from_string("clipcatd").is_safe());
        assert!(PackageProvide::from_string("clipcatd==clipcat").is_safe());
        assert!(PackageProvide::from_string("@clipcat-menu").is_safe());

        assert!(!PackageProvide::from_string("clipcatd=>../../../../home/user/.bashrc").is_safe());
        assert!(!PackageProvide::from_string("../evil").is_safe());
        assert!(!PackageProvide::from_string("ok==../evil").is_safe());
        assert!(!PackageProvide::from_string("@../evil").is_safe());
    }

    #[test]
    fn stamp_goes_stale_when_the_file_changes() {
        let dir = tempfile::tempdir().unwrap();
        let bin = dir.path().join("app");
        fs::write(&bin, b"v1").unwrap();

        let stamp = FileStamp::of(&bin).unwrap();
        assert!(!stamp.is_stale());

        // The change time is only as fine as the kernel's clock tick.
        let tick = std::time::Duration::from_millis(20);

        std::thread::sleep(tick);
        fs::write(&bin, b"v2").unwrap();
        assert!(stamp.is_stale(), "written in place");

        let stamp = FileStamp::of(&bin).unwrap();
        let next = dir.path().join("app.new");
        fs::write(&next, b"v3").unwrap();
        fs::rename(&next, &bin).unwrap();
        assert!(stamp.is_stale(), "replaced by rename");

        let stamp = FileStamp::of(&bin).unwrap();
        fs::remove_file(&bin).unwrap();
        assert!(stamp.is_stale(), "removed");
    }

    #[test]
    fn a_link_stamp_goes_stale_when_the_link_is_pointed_elsewhere() {
        let dir = tempfile::tempdir().unwrap();
        let link = dir.path().join("alias");
        fs::write(dir.path().join("v1"), b"v1").unwrap();
        fs::write(dir.path().join("v2"), b"v2").unwrap();
        std::os::unix::fs::symlink("v1", &link).unwrap();

        let stamp = FileStamp::of(&link).unwrap();
        assert_ne!(stamp, FileStamp::of(&dir.path().join("v1")).unwrap());
        assert!(!stamp.is_stale());

        let next = dir.path().join("alias.new");
        std::os::unix::fs::symlink("v2", &next).unwrap();
        fs::rename(&next, &link).unwrap();
        assert!(stamp.is_stale());
    }
}
