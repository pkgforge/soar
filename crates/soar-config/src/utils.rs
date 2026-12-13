use std::{
    fs,
    io::Write,
    os::unix::fs::PermissionsExt as _,
    path::{Path, PathBuf},
};

/// Writes `contents` to `path` through a new file beside it that replaces it
/// in one rename, so a crash or a full disk never leaves it half written.
/// The directory is synced after the rename, so success means it is durable.
///
/// A symlinked file is written at its target, keeping the link, and an
/// existing file keeps its permissions. A symlink to nothing is an error.
pub fn write_atomic(path: &Path, contents: &str) -> std::io::Result<()> {
    stage(path, contents)?.publish(true)?.sync_all()
}

/// A new text for a file, written and synced beside it, that replaces the
/// file when it is published and is removed when it is dropped instead.
pub struct Staged {
    file: tempfile::NamedTempFile,
    target: PathBuf,
    dir: fs::File,
}

/// The file that writing `path` replaces: the target of a symlink, else
/// `path` itself.
pub fn target_of(path: &Path) -> std::io::Result<PathBuf> {
    match fs::symlink_metadata(path) {
        Ok(meta) if meta.file_type().is_symlink() => fs::canonicalize(path),
        _ => Ok(path.to_path_buf()),
    }
}

/// Writes `contents` beside `path`, to replace it with
/// [`Staged::publish`], as [`write_atomic`] does in one step.
pub fn stage(path: &Path, contents: &str) -> std::io::Result<Staged> {
    let target = target_of(path)?;
    let dir_path = target
        .parent()
        .filter(|dir| !dir.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let dir = fs::File::open(dir_path)?;
    // A new file is as open as any file soar creates, less the umask.
    let mut file = tempfile::Builder::new()
        .prefix(".")
        .suffix(".tmp")
        .permissions(fs::Permissions::from_mode(0o666))
        .tempfile_in(dir_path)?;
    if let Ok(meta) = fs::metadata(&target) {
        file.as_file()
            .set_permissions(fs::Permissions::from_mode(meta.permissions().mode()))?;
    }
    file.write_all(contents.as_bytes())?;
    file.as_file().sync_all()?;
    Ok(Staged {
        file,
        target,
        dir,
    })
}

impl Staged {
    /// The file that publishing replaces.
    pub fn target(&self) -> &Path {
        &self.target
    }

    /// Replaces the file with the new text, and returns its directory, to be
    /// synced for the rename to be durable. Unless `replace`, it creates the
    /// file and fails when one is there.
    pub fn publish(self, replace: bool) -> std::io::Result<fs::File> {
        if replace {
            self.file.persist(&self.target).map_err(|err| err.error)?;
        } else {
            self.file
                .persist_noclobber(&self.target)
                .map_err(|err| err.error)?;
        }
        Ok(self.dir)
    }
}

pub fn default_install_patterns() -> Vec<String> {
    ["!*.log", "!SBUILD", "!*.json", "!*.version"]
        .into_iter()
        .map(String::from)
        .collect::<Vec<String>>()
}

#[cfg(test)]
#[path = "utils_tests.rs"]
mod tests;
