use std::{
    ffi::{OsStr, OsString},
    fs::{self, File},
    io::{BufReader, Read},
    os::{
        self,
        fd::{AsFd, OwnedFd},
        unix::ffi::OsStrExt,
    },
    path::{Component, Path, PathBuf},
    time::{Duration, SystemTime},
};

use nix::{
    dir::Dir,
    errno::Errno,
    fcntl::{Flock, FlockArg, OFlag, openat},
    sys::stat::{Mode, SFlag, fchmod, fstat},
    unistd::{UnlinkatFlags, unlinkat},
};

use crate::error::{FileSystemError, FileSystemResult, IoOperation, IoResultExt};

/// Removes the specified file or directory safely.
///
/// If the path does not exist, this function returns `Ok(())` without error. If the path
/// points to a directory, it and all of its contents are removed recursively, equivalent to
/// [`std::fs::remove_dir_all`]. If the path points to a file, it is removed with
/// [`std::fs::remove_file`].
///
/// # Errors
///
/// Returns a [`FileSystemError::RemoveFile`] if the removal fails for any reason other than
/// the path not existing (e.g., permission denied, path is in use, etc.).
///
/// # Example
///
/// ```no_run
/// use soar_utils::error::FileSystemResult;
/// use soar_utils::fs::safe_remove;
///
/// fn main() -> FileSystemResult<()> {
///     safe_remove("/tmp/some_path")?;
///     Ok(())
/// }
/// ```
pub fn safe_remove<P: AsRef<Path>>(path: P) -> FileSystemResult<()> {
    let path = path.as_ref();

    let metadata = match fs::symlink_metadata(path) {
        Ok(m) => m,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(e) => {
            return Err(FileSystemError::RemoveFile {
                path: path.to_path_buf(),
                source: e,
            });
        }
    };

    let result = if metadata.is_dir() {
        fs::remove_dir_all(path)
    } else {
        fs::remove_file(path)
    };

    result.with_path(path, IoOperation::RemoveFile)?;

    Ok(())
}

/// Creates a directory structure if it doesn't exist.
///
/// If the directory already exists, this function does nothing. If the directory structure
/// exists but is not a directory, this function returns an error.
///
/// # Arguments
///
/// * `path` - The path to create.
///
/// # Errors
///
/// * [`FileSystemError::CreateDirectory`] if the directory could not be created.
/// * [`FileSystemError::NotADirectory`] if the path exists but is not a directory.
///
/// # Example
///
/// ```no_run
/// use soar_utils::error::FileSystemResult;
/// use soar_utils::fs::ensure_dir_exists;
///
/// fn main() -> FileSystemResult<()> {
///     let dir = "/tmp/soar-doc/internal/dir";
///     ensure_dir_exists(dir)?;
///     Ok(())
/// }
/// ```
pub fn ensure_dir_exists<P: AsRef<Path>>(path: P) -> FileSystemResult<()> {
    let path = path.as_ref();
    if !path.exists() {
        std::fs::create_dir_all(path).with_path(path, IoOperation::CreateDirectory)?;
    } else if !path.is_dir() {
        return Err(FileSystemError::NotADirectory {
            path: path.to_path_buf(),
        });
    }

    Ok(())
}

/// Creates symlink from `source` to `target`
/// If `target` is already a symlink, it is replaced. Anything else occupying
/// the path, a regular file or a directory, is never removed: the creation
/// fails and the caller decides whether skipping is acceptable.
///
/// # Arguments
///
/// * `source` - The path to the file or directory to symlink
/// * `target` - The path to the symlink
///
/// # Errors
///
/// Returns a [`FileSystemError::CreateSymlink`] if the symlink could not be created.
/// Returns a [`FileSystemError::RemoveFile`] if the symlink could not be removed.
///
/// # Example
///
/// ```no_run
/// use soar_utils::error::FileSystemResult;
/// use soar_utils::fs::create_symlink;
///
/// fn main() -> FileSystemResult<()> {
///     create_symlink("/tmp/source", "/tmp/target")?;
///     Ok(())
/// }
/// ```
pub fn create_symlink<P: AsRef<Path>, Q: AsRef<Path>>(
    source: P,
    target: Q,
) -> FileSystemResult<()> {
    let source = source.as_ref();
    let target = target.as_ref();

    // A parentless target lives in the current directory: nothing to
    // create.
    if let Some(parent) = target.parent().filter(|p| !p.as_os_str().is_empty()) {
        ensure_dir_exists(parent)?;
    }

    // Only a link is ever cleared; anything else is refused by symlink()
    // with EEXIST for the caller to decide on.
    if fs::symlink_metadata(target).is_ok_and(|m| m.file_type().is_symlink()) {
        fs::remove_file(target).with_path(target, IoOperation::RemoveFile)?;
    }

    os::unix::fs::symlink(source, target).with_path(
        source,
        IoOperation::CreateSymlink {
            target: target.into(),
        },
    )
}

/// Opens a caller-supplied root directory.
///
/// The root itself is trusted configuration and may be a symlink, for
/// example a packages tree on another disk or a dotfiles-managed
/// applications directory. Containment comes from opening every entry
/// below this descriptor with `O_NOFOLLOW`, which is unchanged.
fn open_dir(dir: &Path) -> FileSystemResult<Dir> {
    Dir::open(dir, OFlag::O_DIRECTORY | OFlag::O_CLOEXEC, Mode::empty()).map_err(|err| {
        let source = std::io::Error::from(err);
        if dir.is_dir() {
            FileSystemError::ReadDirectory {
                path: dir.to_path_buf(),
                source,
            }
        } else {
            FileSystemError::NotADirectory {
                path: dir.to_path_buf(),
            }
        }
    })
}

/// Walks a directory recursively and calls the provided function on each file or directory.
///
/// Traversal is bound to open descriptors, not pathnames: entries are
/// classified and descended through `O_NOFOLLOW` opens, so a swap for a
/// link fails the open instead of redirecting the walk.
///
/// Links are reported, never descended into. Vanished entries skip; an
/// unreadable subdirectory fails, keeping the old contract.
///
/// # Arguments
///
/// * `dir` - The directory to walk
/// * `action` - The function to call on each file or directory
///
/// # Errors
///
/// Returns a [`FileSystemError::ReadDirectory`] if the directory could not be read.
/// Returns a [`FileSystemError::NotADirectory`] if the path is not a directory.
///
/// # Example
///
/// ```no_run
/// use std::path::Path;
///
/// use soar_utils::error::FileSystemResult;
/// use soar_utils::fs::walk_dir;
///
/// fn main() -> FileSystemResult<()> {
///     let _ = walk_dir("/tmp/dir", &mut |path: &Path| -> FileSystemResult<()> {
///         println!("Found file or directory: {}", path.display());
///         Ok(())
///     })?;
///     Ok(())
/// }
/// ```
pub fn walk_dir<P, F, E>(dir: P, action: &mut F) -> Result<(), E>
where
    P: AsRef<Path>,
    F: FnMut(&Path) -> Result<(), E>,
    FileSystemError: Into<E>,
{
    let dir = dir.as_ref();

    // The root is trusted configuration: it may itself be a symlink.
    // Everything below it is still opened without following.
    let mut root = open_dir(dir).map_err(Into::into)?;

    walk_dir_fd(&mut root, dir, action)
}

/// Traverses an already-opened directory against its descriptor.
fn walk_dir_fd<F, E>(dir: &mut Dir, prefix: &Path, action: &mut F) -> Result<(), E>
where
    F: FnMut(&Path) -> Result<(), E>,
    FileSystemError: Into<E>,
{
    // Names snapshot first: entries borrow the directory buffer.
    let names: Vec<OsString> = dir
        .iter()
        .filter_map(|entry| {
            entry
                .ok()
                .map(|entry| OsStr::from_bytes(entry.file_name().to_bytes()).to_owned())
        })
        .collect();
    for name in &names {
        let name = name.as_os_str();
        if name == "." || name == ".." {
            continue;
        }
        let path = prefix.join(name);
        // Classify through a descriptor that follows nothing.
        let fd: OwnedFd = match openat(
            dir.as_fd(),
            name,
            OFlag::O_PATH | OFlag::O_NOFOLLOW | OFlag::O_CLOEXEC,
            Mode::empty(),
        ) {
            Ok(fd) => fd,
            Err(_) => continue,
        };
        let kind = match fstat(&fd) {
            Ok(stat) => SFlag::from_bits_truncate(stat.st_mode),
            Err(_) => continue,
        };
        if kind.contains(SFlag::S_IFDIR) {
            let child = match openat(
                dir.as_fd(),
                name,
                OFlag::O_RDONLY | OFlag::O_DIRECTORY | OFlag::O_NOFOLLOW | OFlag::O_CLOEXEC,
                Mode::empty(),
            ) {
                Ok(fd) => fd,
                // Changed kind mid-walk (gone, link, or non-directory):
                // none can be descended into, so skip. Anything else keeps
                // the old contract and fails the walk.
                Err(Errno::ENOENT | Errno::ELOOP | Errno::ENOTDIR) => continue,
                Err(err) => {
                    return Err(FileSystemError::ReadDirectory {
                        path: path.clone(),
                        source: std::io::Error::from(err),
                    }
                    .into());
                }
            };
            // An opened directory that will not stream fails the walk:
            // silently skipping it would report a partial tree as whole.
            let mut child = match Dir::from_fd(child) {
                Ok(child) => child,
                Err(err) => {
                    return Err(FileSystemError::ReadDirectory {
                        path: path.clone(),
                        source: std::io::Error::from(err),
                    }
                    .into());
                }
            };
            walk_dir_fd(&mut child, &path, action)?;
        } else {
            // Reported, never descended into.
            action(&path)?;
        }
    }

    Ok(())
}

/// Splits `target` into its leaf and ancestor components strictly below `root`, refusing anything else.
///
/// The shared lexical gate for contained operations: absolute paths only,
/// no `..` in either side (a `..` in the root would desynchronize the
/// display path from the opened directory), and at least one component
/// below the root.
fn strict_descendant<'a>(
    root: &Path,
    target: &'a Path,
) -> Result<(&'a OsStr, Vec<&'a OsStr>), String> {
    if !target.is_absolute() {
        return Err("path is not absolute".to_string());
    }
    if target
        .components()
        .any(|c| matches!(c, Component::ParentDir))
    {
        return Err("path contains `..`".to_string());
    }
    if root.components().any(|c| matches!(c, Component::ParentDir)) {
        return Err("root contains `..`".to_string());
    }
    let rest = target
        .strip_prefix(root)
        .map_err(|_| "path is outside the root".to_string())?;
    let mut normals: Vec<&OsStr> = Vec::new();
    for comp in rest.components() {
        match comp {
            Component::Normal(name) => normals.push(name),
            Component::CurDir => {}
            _ => return Err("path is outside the root".to_string()),
        }
    }
    match normals.split_last() {
        Some((leaf, ancestors)) => Ok((*leaf, ancestors.to_vec())),
        None => Err("path names the root itself".to_string()),
    }
}

/// Deletes `target`, which must lie strictly inside `root`, without trusting pathnames while doing it.
///
/// Opens `root` and descends to `target` one component at a time with
/// `O_NOFOLLOW`, then removes the tree through the open descriptors: every
/// entry is unlinked relative to its parent directory, so a symlink swapped
/// in along the way fails the deletion instead of redirecting it.
///
/// Missing targets succeed: removal is idempotent. A link at the leaf is
/// unlinked as a link, never followed; anything else unsuitable on the way
/// down fails closed.
///
/// Directories that archives shipped read-only get the owner write bit
/// first, or their entries could not be unlinked.
///
/// # Arguments
///
/// * `root` - The directory the deletion is confined to. It may itself be
///   a symlink, for example a packages tree on another disk; confinement
///   applies to everything below the opened root.
/// * `target` - The directory or file to remove. Must be strictly inside `root`.
///
/// # Errors
///
/// Returns [`FileSystemError::RemoveDirectory`] if the target is not strictly
/// inside `root`, if a link or non-directory blocks the descent, or if an
/// entry cannot be unlinked. Returns [`FileSystemError::ReadDirectory`] if a
/// directory cannot be opened or listed.
///
/// # Example
///
/// ```no_run
/// use std::path::Path;
/// use soar_utils::{error::FileSystemResult, fs::remove_contained_dir};
///
/// fn main() -> FileSystemResult<()> {
///     remove_contained_dir(
///         Path::new("/data/packages"),
///         Path::new("/data/packages/foo-1.0"),
///     )?;
///     Ok(())
/// }
/// ```
pub fn remove_contained_dir(root: &Path, target: &Path) -> FileSystemResult<()> {
    // Lexical gate first. The descriptor walk below carries the traversal
    // safety; this only picks clear errors for plainly wrong inputs.
    let (leaf, ancestors) = strict_descendant(root, target).map_err(|why| refuse(target, &why))?;

    let mut display = root.to_path_buf();
    let mut dir = open_dir(root)?;
    for &comp in &ancestors {
        display.push(comp);
        let child = match openat(
            dir.as_fd(),
            comp,
            OFlag::O_RDONLY | OFlag::O_DIRECTORY | OFlag::O_NOFOLLOW | OFlag::O_CLOEXEC,
            Mode::empty(),
        ) {
            Ok(child) => child,
            // Gone above the target: nothing left to remove.
            Err(Errno::ENOENT) => return Ok(()),
            Err(err) => {
                return Err(FileSystemError::ReadDirectory {
                    path: display.clone(),
                    source: std::io::Error::from(err),
                });
            }
        };
        dir = match Dir::from_fd(child) {
            Ok(dir) => dir,
            Err(err) => {
                return Err(FileSystemError::ReadDirectory {
                    path: display.clone(),
                    source: std::io::Error::from(err),
                });
            }
        };
    }
    display.push(leaf);
    remove_leaf(&dir, leaf, &display)
}

/// A refusal to delete: the input never names a valid target.
fn refuse(path: &Path, why: &str) -> FileSystemError {
    FileSystemError::RemoveDirectory {
        path: path.to_path_buf(),
        source: std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            format!("refusing to remove {}: {why}", path.display()),
        ),
    }
}

/// Unlinks the last component of a contained removal through its open parent.
fn remove_leaf(parent: &Dir, leaf: &OsStr, display: &Path) -> FileSystemResult<()> {
    // Classify without following anything.
    let fd = match openat(
        parent.as_fd(),
        leaf,
        OFlag::O_PATH | OFlag::O_NOFOLLOW | OFlag::O_CLOEXEC,
        Mode::empty(),
    ) {
        Ok(fd) => fd,
        // Gone already: removal is idempotent.
        Err(Errno::ENOENT) => return Ok(()),
        Err(err) => {
            return Err(FileSystemError::ReadDirectory {
                path: display.to_path_buf(),
                source: std::io::Error::from(err),
            });
        }
    };
    let kind = match fstat(&fd) {
        Ok(stat) => SFlag::from_bits_truncate(stat.st_mode),
        // Vanished between open and stat: nothing left to remove.
        Err(Errno::ENOENT) => return Ok(()),
        Err(err) => {
            return Err(FileSystemError::ReadDirectory {
                path: display.to_path_buf(),
                source: std::io::Error::from(err),
            });
        }
    };
    drop(fd);
    if kind.contains(SFlag::S_IFDIR) {
        let child = match openat(
            parent.as_fd(),
            leaf,
            OFlag::O_RDONLY | OFlag::O_DIRECTORY | OFlag::O_NOFOLLOW | OFlag::O_CLOEXEC,
            Mode::empty(),
        ) {
            Ok(child) => child,
            Err(Errno::ENOENT) => return Ok(()),
            Err(err) => {
                return Err(FileSystemError::ReadDirectory {
                    path: display.to_path_buf(),
                    source: std::io::Error::from(err),
                });
            }
        };
        let mut child = match Dir::from_fd(child) {
            Ok(child) => child,
            Err(err) => {
                return Err(FileSystemError::ReadDirectory {
                    path: display.to_path_buf(),
                    source: std::io::Error::from(err),
                });
            }
        };
        remove_tree_contents(&mut child, display)?;
        drop(child);
        unlink_entry(parent, leaf, display, UnlinkatFlags::RemoveDir)
    } else {
        // Files, links, and special nodes unlink as themselves: nothing is
        // ever traversed here.
        unlink_entry(parent, leaf, display, UnlinkatFlags::NoRemoveDir)
    }
}

/// Empties an open directory, unlinking every entry relative to it.
///
/// Entries are handled by what each step finds, never by what an earlier
/// step saw: only directories opened through their own descriptor are
/// descended into, and only after they are emptied the same way.
fn remove_tree_contents(dir: &mut Dir, display: &Path) -> FileSystemResult<()> {
    ensure_owner_writable(dir, display)?;
    // Names snapshot first: entries borrow the directory buffer.
    let names: Vec<OsString> = dir
        .iter()
        .filter_map(|entry| {
            entry
                .ok()
                .map(|entry| OsStr::from_bytes(entry.file_name().to_bytes()).to_owned())
        })
        .collect();
    for name in &names {
        let name = name.as_os_str();
        if name == "." || name == ".." {
            continue;
        }
        let path = display.join(name);
        let child = match openat(
            dir.as_fd(),
            name,
            OFlag::O_RDONLY | OFlag::O_DIRECTORY | OFlag::O_NOFOLLOW | OFlag::O_CLOEXEC,
            Mode::empty(),
        ) {
            Ok(child) => child,
            // Gone, a link, or not a directory: unlink the entry itself,
            // traversing nothing.
            Err(Errno::ENOENT | Errno::ELOOP | Errno::ENOTDIR) => {
                unlink_entry(dir, name, &path, UnlinkatFlags::NoRemoveDir)?;
                continue;
            }
            Err(err) => {
                return Err(FileSystemError::ReadDirectory {
                    path: path.clone(),
                    source: std::io::Error::from(err),
                });
            }
        };
        let mut child = match Dir::from_fd(child) {
            Ok(child) => child,
            Err(err) => {
                return Err(FileSystemError::ReadDirectory {
                    path: path.clone(),
                    source: std::io::Error::from(err),
                });
            }
        };
        remove_tree_contents(&mut child, &path)?;
        drop(child);
        unlink_entry(dir, name, &path, UnlinkatFlags::RemoveDir)?;
    }
    Ok(())
}

/// Adds the owner write bit to an open directory, so its entries can be unlinked.
///
/// A chmod failure is ignored: the unlink reports the real error either way.
fn ensure_owner_writable(dir: &Dir, display: &Path) -> FileSystemResult<()> {
    let mode = match fstat(dir.as_fd()) {
        Ok(stat) => Mode::from_bits_truncate(stat.st_mode),
        Err(err) => {
            return Err(FileSystemError::ReadDirectory {
                path: display.to_path_buf(),
                source: std::io::Error::from(err),
            });
        }
    };
    if !mode.contains(Mode::S_IWUSR) {
        fchmod(dir.as_fd(), mode | Mode::S_IWUSR).ok();
    }
    Ok(())
}

/// Unlinks one entry relative to its open parent directory.
///
/// A vanished entry is already gone: removal is idempotent.
fn unlink_entry(
    parent: &Dir,
    name: &OsStr,
    display: &Path,
    flag: UnlinkatFlags,
) -> FileSystemResult<()> {
    match unlinkat(parent.as_fd(), name, flag) {
        Ok(()) => Ok(()),
        Err(Errno::ENOENT) => Ok(()),
        Err(err) => {
            Err(FileSystemError::RemoveDirectory {
                path: display.to_path_buf(),
                source: std::io::Error::from(err),
            })
        }
    }
}

/// Adds the executable bits to `path`, which must lie strictly inside `dir`, without trusting pathnames while doing it.
///
/// Every directory on the way down is opened with `O_NOFOLLOW` from the
/// previous descriptor, and the file itself is validated and chmodded
/// through its own descriptor. A link swapped in along the way fails the
/// operation instead of redirecting it.
///
/// A directory that is itself a link is descended through only when it
/// resolves inside `dir`; anything resolving outside fails closed. A link
/// at the leaf is chmodded through its target when that target resolves
/// inside, and reported without touching anything when it resolves
/// outside.
///
/// Returns `true` when the file is executable afterwards, `false` when a
/// leaf alias resolves outside and was left alone.
///
/// Missing paths and non-regular files fail: only a real file is ever chmodded.
///
/// # Arguments
///
/// * `dir` - The package tree the chmod is confined to.
/// * `path` - The file to make executable. Must be strictly inside `dir`.
///
/// # Errors
///
/// Returns [`FileSystemError::SetPermissions`] if the target is unsuitable
/// or cannot be reached without following an outside link.
///
/// # Example
///
/// ```no_run
/// use std::path::Path;
/// use soar_utils::{error::FileSystemResult, fs::make_executable_contained};
///
/// fn main() -> FileSystemResult<()> {
///     make_executable_contained(
///         Path::new("/data/packages/foo-1.0"),
///         Path::new("/data/packages/foo-1.0/bin/foo"),
///     )?;
///     Ok(())
/// }
/// ```
pub fn make_executable_contained(dir: &Path, path: &Path) -> FileSystemResult<bool> {
    // Same lexical gate as deletion: absolute, no `..`, strictly below.
    let (leaf, ancestors) = strict_descendant(dir, path).map_err(|why| deny(path, &why))?;
    let mut display = dir.to_path_buf();
    let start = open_dir(dir)?;
    let parent = descend_dirs(dir, start, &mut display, &ancestors)?;
    display.push(leaf);
    finish_executable(dir, &parent, leaf, &display)
}

/// A refusal to chmod: the input never names a valid target.
fn deny(path: &Path, why: &str) -> FileSystemError {
    FileSystemError::SetPermissions {
        path: path.to_path_buf(),
        source: std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            format!("refusing to chmod {}: {why}", path.display()),
        ),
    }
}

/// A chmod failure carrying the underlying error.
fn deny_src(path: &Path, source: std::io::Error) -> FileSystemError {
    FileSystemError::SetPermissions {
        path: path.to_path_buf(),
        source,
    }
}

/// Opens each of `comps` below `parent` in turn, returning the last directory.
///
/// Every component is opened with `O_NOFOLLOW` from the previous
/// descriptor. A component that is a link is descended through only when
/// it resolves inside `root`; anything else unsuitable fails closed.
/// `display` tracks the current path for errors.
fn descend_dirs(
    root: &Path,
    mut parent: Dir,
    display: &mut PathBuf,
    comps: &[&OsStr],
) -> FileSystemResult<Dir> {
    for &comp in comps {
        display.push(comp);
        parent = open_next(root, parent, display, comp)?;
    }
    Ok(parent)
}

/// Opens one directory component below an open parent without following untrusted links.
fn open_next(root: &Path, parent: Dir, display: &Path, comp: &OsStr) -> FileSystemResult<Dir> {
    match openat(
        parent.as_fd(),
        comp,
        OFlag::O_RDONLY | OFlag::O_DIRECTORY | OFlag::O_NOFOLLOW | OFlag::O_CLOEXEC,
        Mode::empty(),
    ) {
        Ok(fd) => {
            Dir::from_fd(fd).map_err(|err| {
                FileSystemError::ReadDirectory {
                    path: display.to_path_buf(),
                    source: std::io::Error::from(err),
                }
            })
        }
        // Gone, unreadable, or neither a plain directory: find out which
        // without following anything.
        Err(err) => follow_inside_link(root, &parent, display, comp, err),
    }
}

/// Descends through a component that refused a direct directory open, when it is a link resolving inside the root.
///
/// Anything else unsuitable fails closed: only a link staying inside the
/// root is ever descended through, and then from a fresh descriptor on the
/// root rather than through the link itself.
fn follow_inside_link(
    root: &Path,
    parent: &Dir,
    display: &Path,
    comp: &OsStr,
    cause: Errno,
) -> FileSystemResult<Dir> {
    // Classify without following anything.
    let kind = match openat(
        parent.as_fd(),
        comp,
        OFlag::O_PATH | OFlag::O_NOFOLLOW | OFlag::O_CLOEXEC,
        Mode::empty(),
    ) {
        Ok(fd) => {
            match fstat(&fd) {
                Ok(stat) => SFlag::from_bits_truncate(stat.st_mode),
                Err(err) => {
                    return Err(FileSystemError::ReadDirectory {
                        path: display.to_path_buf(),
                        source: std::io::Error::from(err),
                    });
                }
            }
        }
        Err(err) => {
            return Err(FileSystemError::ReadDirectory {
                path: display.to_path_buf(),
                source: std::io::Error::from(err),
            });
        }
    };
    if !kind.contains(SFlag::S_IFLNK) {
        // A real directory only lands here when it cannot be opened at
        // all: keep the original error instead of misreporting it.
        if kind.contains(SFlag::S_IFDIR) {
            return Err(FileSystemError::ReadDirectory {
                path: display.to_path_buf(),
                source: std::io::Error::from(cause),
            });
        }
        return Err(deny(display, "not a directory"));
    }
    let Some(rel) = resolve_inside(root, display)? else {
        return Err(deny(display, "link resolves outside the root"));
    };
    let start = open_dir(root)?;
    let mut restart = root.to_path_buf();
    let refs: Vec<&OsStr> = rel.iter().map(|s| s.as_os_str()).collect();
    descend_dirs(root, start, &mut restart, &refs)
}

/// Resolves `path` to components below `root`, or `None` when it escapes.
///
/// Both sides are fully resolved first, so a trusted symlinked root and
/// `..` anywhere in the chain compare by where they actually land.
fn resolve_inside(root: &Path, path: &Path) -> FileSystemResult<Option<Vec<OsString>>> {
    let real_root = std::fs::canonicalize(root).map_err(|err| {
        FileSystemError::SetPermissions {
            path: root.to_path_buf(),
            source: err,
        }
    })?;
    let real = std::fs::canonicalize(path).map_err(|err| {
        FileSystemError::SetPermissions {
            path: path.to_path_buf(),
            source: err,
        }
    })?;
    Ok(real.strip_prefix(&real_root).ok().map(|rel| {
        rel.components()
            .filter_map(|c| {
                match c {
                    Component::Normal(name) => Some(name.to_owned()),
                    _ => None,
                }
            })
            .collect()
    }))
}

/// Validates the last component and makes it executable through its own descriptor.
///
/// Returns `false` (leaving everything alone) when a leaf alias resolves
/// outside the root; anything else unsuitable fails.
fn finish_executable(
    root: &Path,
    parent: &Dir,
    name: &OsStr,
    display: &Path,
) -> FileSystemResult<bool> {
    // Classify without following anything.
    let kind = match openat(
        parent.as_fd(),
        name,
        OFlag::O_PATH | OFlag::O_NOFOLLOW | OFlag::O_CLOEXEC,
        Mode::empty(),
    ) {
        Ok(fd) => {
            match fstat(&fd) {
                Ok(stat) => SFlag::from_bits_truncate(stat.st_mode),
                Err(err) => {
                    return Err(FileSystemError::ReadDirectory {
                        path: display.to_path_buf(),
                        source: std::io::Error::from(err),
                    });
                }
            }
        }
        Err(err) => {
            return Err(deny_src(display, std::io::Error::from(err)));
        }
    };
    if kind.contains(SFlag::S_IFLNK) {
        // Aliases resolve through the same confinement: an inside target
        // chmods through its own descriptor, an outside one is reported.
        let Some(rel) = resolve_inside(root, display)? else {
            return Ok(false);
        };
        let refs: Vec<&OsStr> = rel.iter().map(|s| s.as_os_str()).collect();
        let Some((last, dirs)) = refs.split_last() else {
            return Err(deny(display, "not a regular file"));
        };
        let start = open_dir(root)?;
        let mut restart = root.to_path_buf();
        let parent = descend_dirs(root, start, &mut restart, dirs)?;
        restart.push(last);
        return finish_regular(&parent, last, &restart);
    }
    if !kind.contains(SFlag::S_IFREG) {
        return Err(deny(display, "not a regular file"));
    }
    finish_regular(parent, name, display)
}

/// Makes an already-classified regular file executable through a fresh descriptor.
///
/// Opens with `O_NONBLOCK` so a node swapped in for the file cannot hang
/// the open, then verifies the kind from the opened descriptor itself:
/// the classify-then-open gap and the alias path both end here, so only a
/// regular file is ever chmodded.
/// The rule matches the old behavior exactly: add every executable bit,
/// but only when none is set.
fn finish_regular(parent: &Dir, name: &OsStr, display: &Path) -> FileSystemResult<bool> {
    let fd = match openat(
        parent.as_fd(),
        name,
        OFlag::O_RDONLY | OFlag::O_NONBLOCK | OFlag::O_NOFOLLOW | OFlag::O_CLOEXEC,
        Mode::empty(),
    ) {
        Ok(fd) => fd,
        Err(err) => {
            return Err(deny_src(display, std::io::Error::from(err)));
        }
    };
    let mode = match fstat(&fd) {
        Ok(stat) => stat.st_mode,
        Err(err) => {
            return Err(FileSystemError::ReadDirectory {
                path: display.to_path_buf(),
                source: std::io::Error::from(err),
            });
        }
    };
    // The descriptor may no longer be what classification saw, and the
    // alias path never classified its target at all: compare the masked
    // type instead of trusting either.
    if SFlag::from_bits_truncate(mode) & SFlag::S_IFMT != SFlag::S_IFREG {
        return Err(deny(display, "not a regular file"));
    }
    if mode & 0o111 == 0 {
        fchmod(&fd, Mode::from_bits_truncate(mode | 0o111)).map_err(|err| {
            FileSystemError::SetPermissions {
                path: display.to_path_buf(),
                source: std::io::Error::from(err),
            }
        })?;
    }
    Ok(true)
}

/// Reads the first `bytes` bytes from a file and returns the signature.
///
/// # Arguments
/// * `path` - The path to the file
/// * `bytes` - The number of bytes to read from the file
///
/// # Returns
/// Returns a byte array of the first `bytes` bytes from the file.
///
/// # Errors
/// Returns a [`FileSystemError::ReadFile`] if the file could not be opened or read.
///
/// # Example
/// ```no_run
/// use soar_utils::fs::read_file_signature;
/// use soar_utils::error::FileSystemResult;
///
/// fn main() -> FileSystemResult<()> {
///     let signature = read_file_signature("/tmp/file", 1024)?;
///     println!("File signature: {:?}", signature);
///     Ok(())
/// }
pub fn read_file_signature<P: AsRef<Path>>(path: P, bytes: usize) -> FileSystemResult<Vec<u8>> {
    let path = path.as_ref();
    let file = File::open(path).with_path(path, IoOperation::ReadFile)?;

    let mut reader = BufReader::new(file);
    // Cap the allocation: the length comes from callers, and a bogus one
    // must not turn into a huge buffer. Short files already fail below in
    // `read_exact` instead of reading as zero-padded.
    const MAX_SIGNATURE: usize = 64 * 1024;
    if bytes > MAX_SIGNATURE {
        return Err(FileSystemError::ReadFile {
            path: path.to_path_buf(),
            source: std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                format!("signature length {bytes} exceeds {MAX_SIGNATURE} bytes"),
            ),
        });
    }
    let mut buffer = vec![0u8; bytes];
    reader
        .read_exact(&mut buffer)
        .with_path(path, IoOperation::ReadFile)?;
    Ok(buffer)
}

/// Calculate the total size in bytes of a directory and all files contained within it.
///
/// Skips entries whose directory entry or metadata cannot be read. Recurses into subdirectories
/// and accumulates file sizes.
///
/// # Returns
///
/// The total size in bytes of the directory and its contents.
///
/// # Errors
///
/// Returns a [`FileSystemError::ReadDirectory`] if the directory itself cannot be read.
///
/// # Examples
///
/// ```
/// use soar_utils::fs::dir_size;
///
/// let size = dir_size("/tmp/dir").unwrap_or(0);
/// println!("Directory size: {}", size);
/// ```
pub fn dir_size<P: AsRef<Path>>(path: P) -> FileSystemResult<u64> {
    let path = path.as_ref();
    let mut total_size = 0;

    for entry in fs::read_dir(path).with_path(path, IoOperation::ReadDirectory)? {
        let Ok(entry) = entry else {
            continue;
        };

        // entry.metadata is lstat, so symlinks are never files
        // or dirs here: linked trees contribute nothing.
        let Ok(metadata) = entry.metadata() else {
            continue;
        };

        if metadata.is_file() {
            total_size += metadata.len();
        } else if metadata.is_dir() {
            total_size += dir_size(entry.path())?;
        }
    }

    Ok(total_size)
}

/// Determine whether the file at the given path is an ELF binary.
///
/// Checks the file's first four bytes for the ELF magic sequence (0x7F, 'E', 'L', 'F') and
/// returns `true` if they match, `false` otherwise.
///
/// Unreadable files read as `false`: this is a probe for discovery filters,
/// not a validation. Callers that must tell "not ELF" apart from "cannot be
/// read" use [`read_file_signature`] directly.
///
/// # Examples
///
/// ```
/// use std::fs::File;
/// use std::io::Write;
/// use tempfile::tempdir;
/// use soar_utils::fs::is_elf;
///
/// let dir = tempdir().unwrap();
/// let path = dir.path().join("example_elf");
/// let mut f = File::create(&path).unwrap();
/// f.write_all(&[0x7f, b'E', b'L', b'F', 0x00]).unwrap();
///
/// assert!(is_elf(&path));
/// ```
pub fn is_elf<P: AsRef<Path>>(path: P) -> bool {
    read_file_signature(path, 4)
        .ok()
        .map(|magic| magic == [0x7f, 0x45, 0x4c, 0x46])
        .unwrap_or(false)
}

/// Tells icon lookups that the icon theme in `theme_dir` has changed, as
/// `xdg-icon-resource` does.
///
/// GNOME Shell and GTK rescan a theme only when the mtime of its directory
/// changes, and they use an `icon-theme.cache` only while it is at least as
/// new as the directory. Both compare whole seconds, so the mtime is set to
/// now or, if later, to the second after the previous mtime and after the
/// cache. That marks the theme changed even twice in one second, and retires
/// a cache that does not list a new icon, so lookups read the directory. No
/// external tool is run. The refresh is best effort, since a missed one costs
/// a stale icon and not an install.
///
/// `before` is the mtime of the directory before the change, when the change
/// can have reset it, such as by creating a size directory.
pub fn refresh_icon_theme(theme_dir: &Path, before: Option<SystemTime>) {
    let Ok(dir) = File::open(theme_dir) else {
        return;
    };
    // Held while the mtime is read and set, so a slower refresh in another
    // thread or process cannot set an older second over a newer one.
    let locked = Flock::lock(dir, FlockArg::LockExclusive);
    let dir: &File = match &locked {
        Ok(lock) => lock,
        Err((dir, _)) => dir,
    };
    let after = |path: &Path| {
        fs::metadata(path)
            .and_then(|m| m.modified())
            .ok()
            .and_then(next_second)
    };
    let mtime = [
        after(theme_dir),
        after(&theme_dir.join("icon-theme.cache")),
        before.and_then(next_second),
    ]
    .into_iter()
    .flatten()
    .fold(SystemTime::now(), SystemTime::max);
    let _ = dir.set_modified(mtime);
}

/// The start of the whole second after `time`, when it can be represented.
fn next_second(time: SystemTime) -> Option<SystemTime> {
    let since = time.duration_since(SystemTime::UNIX_EPOCH).ok()?;
    SystemTime::UNIX_EPOCH.checked_add(Duration::from_secs(since.as_secs().checked_add(1)?))
}

#[cfg(test)]
#[path = "fs_tests.rs"]
mod tests;
