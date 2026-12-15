//! Stage replacements beside their destination. Downloads and OCI layers
//! share publication mechanics, but decide independently when to replace.

use std::{
    collections::HashSet,
    fs::{self, File, Metadata, Permissions},
    io::{self, ErrorKind},
    os::unix::fs::{MetadataExt as _, OpenOptionsExt as _, PermissionsExt as _},
    path::{Path, PathBuf},
    sync::Mutex,
};

use crate::error::DownloadError;

#[derive(Clone, Copy, Eq, PartialEq)]
pub(crate) struct FileIdentity {
    device: u64,
    inode: u64,
    changed: (i64, i64),
    mode: Option<u32>,
}

impl FileIdentity {
    pub(crate) fn of(meta: &Metadata) -> Self {
        Self {
            device: meta.dev(),
            inode: meta.ino(),
            changed: (meta.ctime(), meta.ctime_nsec()),
            mode: meta.is_file().then(|| meta.mode() & 0o777),
        }
    }
}

/// Use a private sibling directory to keep the original basename for
/// format detection and single-file extraction.
pub(crate) struct StagedOutput {
    path: tempfile::TempPath,
    _dir: tempfile::TempDir,
    destination: PathBuf,
    previous: Option<FileIdentity>,
}

impl StagedOutput {
    pub(crate) fn new(path: &Path, previous: Option<FileIdentity>) -> Result<Self, DownloadError> {
        let parent = path
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or(Path::new("."));
        let dir = tempfile::Builder::new()
            .permissions(Permissions::from_mode(0o700))
            .tempdir_in(parent)?;
        let staged = tempfile::TempPath::try_from_path(
            dir.path()
                .join(path.file_name().ok_or(DownloadError::NoFilename)?),
        )?;
        Ok(Self {
            path: staged,
            _dir: dir,
            destination: path.to_owned(),
            previous,
        })
    }

    pub(crate) fn path(&self) -> &Path {
        &self.path
    }

    /// The destination as an extraction resolves it: a canonical parent,
    /// without following a link at the final component.
    pub(crate) fn canonical_destination(&self) -> io::Result<PathBuf> {
        let parent = self
            .destination
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or(Path::new("."));
        let name = self
            .destination
            .file_name()
            .ok_or_else(|| io::Error::other("destination has no file name"))?;
        Ok(parent.canonicalize()?.join(name))
    }

    /// Only inherit ordinary permission bits from a regular file, never a symlink.
    pub(crate) fn previous_permissions(&self) -> Option<Permissions> {
        self.previous?.mode.map(Permissions::from_mode)
    }

    /// Reject a known change before publishing extracted members. The
    /// download still needs its own final check after extraction.
    pub(crate) fn check_destination(&self) -> io::Result<()> {
        let current = match self.destination.symlink_metadata() {
            Ok(meta) => Some(FileIdentity::of(&meta)),
            Err(err) if err.kind() == ErrorKind::NotFound => None,
            Err(err) => return Err(err),
        };
        if current != self.previous {
            return Err(io::Error::other(format!(
                "{} changed during download",
                self.destination.display()
            )));
        }
        Ok(())
    }

    pub(crate) fn publish(self) -> Result<(), DownloadError> {
        if self.previous.is_some() {
            self.check_destination()?;
            self.path.persist(self.destination).map_err(|e| e.error)?;
        } else {
            self.path
                .persist_noclobber(self.destination)
                .map_err(|e| e.error)?;
        }
        Ok(())
    }
}

/// An extracted member must not overwrite the previous download before
/// its replacement is published, or claim another planned output.
pub(crate) struct GuardedExtraction {
    dir: PathBuf,
    reserved: HashSet<PathBuf>,
    replace: bool,
    publish: Mutex<()>,
}

fn collision(path: &Path) -> io::Error {
    io::Error::new(
        ErrorKind::AlreadyExists,
        format!("cannot extract over {}", path.display()),
    )
}

impl GuardedExtraction {
    pub(crate) fn new(target: &Path, reserved: HashSet<PathBuf>) -> io::Result<Self> {
        let mut dir = std::env::current_dir()?;
        // Resolve each existing ancestor before creating anything below it:
        // an extraction root may itself occupy a planned layer's path.
        for component in target.components() {
            dir.push(component);
            if reserved.contains(&dir) {
                return Err(collision(&dir));
            }
            match dir.canonicalize() {
                Ok(existing) => dir = existing,
                Err(e) if e.kind() == ErrorKind::NotFound => fs::create_dir(&dir)?,
                Err(e) => return Err(e),
            }
        }
        Ok(Self {
            dir,
            reserved,
            replace: false,
            publish: Mutex::new(()),
        })
    }

    /// An explicit overwrite lets members replace existing files and links.
    /// Reserved paths and file and directory mismatches still collide.
    pub(crate) fn replacing_files(mut self) -> Self {
        self.replace = true;
        self
    }

    pub(crate) fn unpack(&self, archive: &Path) -> Result<(), DownloadError> {
        // compak exposes no member iterator. Unpack privately, then merge
        // disjoint entries into real directories without following links.
        let stage = tempfile::Builder::new()
            .permissions(Permissions::from_mode(0o700))
            .tempdir_in(&self.dir)?;
        let result = self.unpack_staged(archive, stage.path());
        // A collision can leave read-only directories inside the stage.
        // TempDir alone cannot remove their children.
        let path = stage.path().to_owned();
        if stage.close().is_err() {
            let _ = soar_utils::fs::remove_contained_dir(&self.dir, &path);
        }
        result
    }

    fn unpack_staged(&self, archive: &Path, stage: &Path) -> Result<(), DownloadError> {
        compak::extract_archive(archive, stage)?;
        let _guard = self
            .publish
            .lock()
            .map_err(|_| io::Error::other("archive extraction interrupted"))?;
        let mut pending = Vec::new();
        let mut dirs = vec![(stage.to_owned(), self.dir.clone())];
        while let Some((src, dst)) = dirs.pop() {
            for entry in fs::read_dir(src)? {
                let entry = entry?;
                let path = dst.join(entry.file_name());
                if self.reserved.contains(&path) {
                    return Err(collision(&path).into());
                }
                let is_dir = entry.file_type()?.is_dir();
                match path.symlink_metadata() {
                    Ok(meta) if meta.is_dir() && is_dir => dirs.push((entry.path(), path)),
                    Ok(meta) if self.replace && !meta.is_dir() && !is_dir => {
                        pending.push((entry.path(), path, true))
                    }
                    Ok(_) => return Err(collision(&path).into()),
                    Err(e) if e.kind() == ErrorKind::NotFound => {
                        pending.push((entry.path(), path, false))
                    }
                    Err(e) => return Err(e.into()),
                }
            }
        }
        for (src, dst, replace) in pending {
            publish_member(&src, &dst, replace)?;
        }
        Ok(())
    }
}

fn publish_member(src: &Path, dst: &Path, replace: bool) -> io::Result<()> {
    // Moving an entry needs write access to its staged parent. A directory
    // crossing parents also needs it on itself to update its `..` entry.
    let parent = src
        .parent()
        .ok_or_else(|| io::Error::other("missing staging parent"))?;
    with_directory_write(parent, || {
        with_directory_write(src, || {
            let member = tempfile::TempPath::try_from_path(src)?;
            if replace {
                member.persist(dst)
            } else {
                member.persist_noclobber(dst)
            }
            .map_err(|e| e.error)
        })
    })
}

fn with_directory_write(path: &Path, publish: impl FnOnce() -> io::Result<()>) -> io::Result<()> {
    let meta = path.symlink_metadata()?;
    if !meta.is_dir() || meta.permissions().mode() & 0o200 != 0 {
        return publish();
    }
    let dir = File::options()
        .read(true)
        .custom_flags(nix::libc::O_DIRECTORY | nix::libc::O_NOFOLLOW)
        .open(path)?;
    let original = dir.metadata()?.permissions();
    dir.set_permissions(Permissions::from_mode(original.mode() | 0o200))?;
    let result = publish();
    // Restore the same directory on success and failure, never the path
    // where a different writer might already have installed a directory.
    dir.set_permissions(original)?;
    result
}

#[cfg(test)]
#[path = "staging_tests.rs"]
mod tests;
