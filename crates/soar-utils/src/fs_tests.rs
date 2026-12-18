use std::{fs::Permissions, os::unix::fs::PermissionsExt};

use tempfile::tempdir;

use super::*;

#[test]
fn test_safe_remove_file() {
    let dir = tempdir().unwrap();
    let file_path = dir.path().join("test_file.txt");
    fs::write(&file_path, "hello").unwrap();
    safe_remove(&file_path).unwrap();
    assert!(!file_path.exists());
}

#[test]
fn test_safe_remove_dir() {
    let dir = tempdir().unwrap();
    let sub_dir = dir.path().join("sub");
    fs::create_dir(&sub_dir).unwrap();
    safe_remove(&sub_dir).unwrap();
    assert!(!sub_dir.exists());
}

#[test]
fn test_safe_remove_non_existent() {
    let dir = tempdir().unwrap();
    let file_path = dir.path().join("non_existent.txt");
    safe_remove(&file_path).unwrap();
}

#[test]
fn test_ensure_dir_exists() {
    let dir = tempdir().unwrap();
    let new_dir = dir.path().join("new_dir");
    ensure_dir_exists(&new_dir).unwrap();
    assert!(new_dir.is_dir());
}

#[test]
fn test_ensure_dir_exists_already_exists() {
    let dir = tempdir().unwrap();
    ensure_dir_exists(dir.path()).unwrap();
    assert!(dir.path().is_dir());
}

#[test]
fn test_ensure_dir_exists_file_collision() {
    let dir = tempdir().unwrap();
    let file_path = dir.path().join("file.txt");
    fs::write(&file_path, "hello").unwrap();
    assert!(ensure_dir_exists(&file_path).is_err());
}

#[test]
fn test_ensure_dir_exists_permission_denied() {
    let dir = tempdir().unwrap();
    let read_only_dir = dir.path().join("read_only");
    fs::create_dir(&read_only_dir).unwrap();

    let mut perms = fs::metadata(&read_only_dir).unwrap().permissions();
    perms.set_readonly(true);
    fs::set_permissions(&read_only_dir, perms).unwrap();

    let new_dir = read_only_dir.join("new_dir");
    let result = ensure_dir_exists(&new_dir);
    assert!(result.is_err());

    // Cleanup: Set back to writable to allow tempdir to be removed.
    let mut perms = fs::metadata(&read_only_dir).unwrap().permissions();
    perms.set_mode(0o755);
    fs::set_permissions(&read_only_dir, perms).unwrap();
}

#[test]
fn test_standard_safe_remove_permission_denied() {
    let dir = tempdir().unwrap();
    let sub_dir = dir.path().join("read_only_dir");
    fs::create_dir(&sub_dir).unwrap();
    let file_path = sub_dir.join("file.txt");
    fs::write(&file_path, "content").unwrap();

    let mut perms = fs::metadata(&sub_dir).unwrap().permissions();
    perms.set_readonly(true);
    fs::set_permissions(&sub_dir, perms).unwrap();

    let result = safe_remove(&file_path);
    assert!(result.is_err());

    // Cleanup: Set back to writable to allow tempdir to be removed.
    let mut perms = fs::metadata(&sub_dir).unwrap().permissions();
    perms.set_mode(0o755);
    fs::set_permissions(&sub_dir, perms).unwrap();
}

#[test]
fn test_safe_remove_dir_permission_denied() {
    let dir = tempdir().unwrap();
    let sub_dir = dir.path().join("read_only_dir");
    fs::create_dir(&sub_dir).unwrap();
    let file_path = sub_dir.join("file.txt");
    fs::write(&file_path, "content").unwrap();

    let mut perms = fs::metadata(&sub_dir).unwrap().permissions();
    perms.set_readonly(true);
    fs::set_permissions(&sub_dir, perms).unwrap();

    let result = safe_remove(&sub_dir);
    assert!(result.is_err());

    // Cleanup: Set back to writable to allow tempdir to be removed.
    let mut perms = fs::metadata(&sub_dir).unwrap().permissions();
    perms.set_mode(0o755);
    fs::set_permissions(&sub_dir, perms).unwrap();
}

#[test]
fn test_create_symlink() {
    let dir = tempdir().unwrap();
    let source = dir.path().join("source");
    let target = dir.path().join("target");
    fs::write(&source, "content").unwrap();
    create_symlink(&source, &target).unwrap();
    assert!(target.is_symlink());
    assert_eq!(fs::read_link(&target).unwrap(), source);
}

#[test]
fn test_create_symlink_refuses_a_regular_file() {
    let dir = tempdir().unwrap();
    let source = dir.path().join("source");
    let target = dir.path().join("target");
    fs::write(&source, "content").unwrap();
    fs::write(&target, "mine").unwrap();
    assert!(create_symlink(&source, &target).is_err());
    assert_eq!(fs::read(&target).unwrap(), b"mine");
}

#[test]
fn test_create_symlink_replaces_a_link() {
    let dir = tempdir().unwrap();
    let source = dir.path().join("source");
    let target = dir.path().join("target");
    fs::write(&source, "content").unwrap();
    std::os::unix::fs::symlink("/nonexistent", &target).unwrap();
    create_symlink(&source, &target).unwrap();
    assert!(target.is_symlink());
    assert_eq!(fs::read_link(&target).unwrap(), source);
}

#[test]
fn test_create_symlink_permission_denied() {
    let dir = tempdir().unwrap();
    let source = dir.path().join("source");
    let target = dir.path().join("target");
    fs::write(&source, "content").unwrap();

    let mut perms = fs::metadata(dir.path()).unwrap().permissions();
    perms.set_readonly(true);
    fs::set_permissions(dir.path(), perms).unwrap();

    let result = create_symlink(&source, &target);
    assert!(result.is_err());

    // Cleanup: Set back to writable to allow tempdir to be removed.
    let mut perms = fs::metadata(dir.path()).unwrap().permissions();
    perms.set_mode(0o755);
    fs::set_permissions(dir.path(), perms).unwrap();
}

#[test]
fn test_walk_dir_not_a_dir() {
    let tempdir = tempfile::tempdir().unwrap();
    let file = tempdir.path().join("file");
    fs::File::create(&file).unwrap();

    let result = walk_dir(&file, &mut |_| -> FileSystemResult<()> { Ok(()) });
    assert!(result.is_err());
}

#[test]
fn test_walk_recursive_dir() {
    let tempdir = tempfile::tempdir().unwrap();
    let dir = tempdir.path().join("dir");
    fs::create_dir(&dir).unwrap();
    let file = dir.join("file");
    File::create(&file).unwrap();

    let nested_dir = dir.join("nested");
    fs::create_dir(&nested_dir).unwrap();
    let nested_file = nested_dir.join("file");
    File::create(&nested_file).unwrap();

    let mut results = Vec::new();
    walk_dir(&dir, &mut |path| -> FileSystemResult<()> {
        results.push(path.to_path_buf());
        Ok(())
    })
    .unwrap();

    results.sort();
    let mut expected = vec![file, nested_file];
    expected.sort();
    assert_eq!(results, expected);
}

/// Contended swaps must not redirect the walk: descent is `O_NOFOLLOW`,
/// so a thousand walks under a flipping victim all stay in-tree.
#[test]
fn test_walk_dir_survives_concurrent_dir_to_symlink_swaps() {
    use std::{
        os::unix::fs::symlink,
        sync::{
            Arc,
            atomic::{AtomicBool, Ordering},
        },
        thread,
    };

    let tempdir = tempfile::tempdir().unwrap();
    let root = tempdir.path().join("root");
    let victim = root.join("victim");
    let stash = root.join("stash");
    let outside = tempdir.path().join("outside");
    fs::create_dir_all(&victim).unwrap();
    fs::create_dir_all(&outside).unwrap();
    for i in 0..5 {
        File::create(victim.join(format!("f{i:03}"))).unwrap();
    }
    fs::write(outside.join("ESCAPED"), b"escape").unwrap();

    let stop = Arc::new(AtomicBool::new(false));
    let swapper = {
        let stop = stop.clone();
        let victim = victim.clone();
        let stash = stash.clone();
        let outside = outside.clone();
        thread::spawn(move || {
            // No sleeps: flip as fast as the syscalls go, so swaps land
            // inside walks as often as scheduling allows.
            while !stop.load(Ordering::Relaxed) {
                if fs::rename(&victim, &stash).is_ok() {
                    let _ = symlink(&outside, &victim);
                    let _ = fs::remove_file(&victim);
                    let _ = fs::rename(&stash, &victim);
                }
            }
        })
    };

    for _ in 0..1000 {
        let mut visited = Vec::new();
        walk_dir(&root, &mut |p| -> FileSystemResult<()> {
            visited.push(p.to_path_buf());
            Ok(())
        })
        .expect("a swapped entry must skip or report, never fail the walk");
        for path in &visited {
            assert!(
                path.starts_with(&root),
                "walk escaped the root: {}",
                path.display()
            );
        }
        assert!(
            !visited.iter().any(|p| p.ends_with("ESCAPED")),
            "walk entered the outside tree"
        );
    }

    stop.store(true, Ordering::Relaxed);
    swapper.join().expect("swapper thread panicked");
}

/// A read-only tree still deletes: archives commonly ship without the
/// owner write bit the unlinking needs.
#[test]
fn test_remove_contained_dir_deletes_read_only_tree() {
    use std::os::unix::fs::PermissionsExt;
    let tempdir = tempdir().unwrap();
    let root = tempdir.path().join("packages");
    let leaf = root.join("pkg-1.0");
    let sub = leaf.join("sub");
    fs::create_dir_all(&sub).unwrap();
    File::create(leaf.join("bin")).unwrap();
    File::create(sub.join("f")).unwrap();
    for dir in [&leaf, &sub] {
        let mut perms = fs::metadata(dir).unwrap().permissions();
        perms.set_mode(0o555);
        fs::set_permissions(dir, perms).unwrap();
    }
    remove_contained_dir(&root, &leaf).unwrap();
    assert!(!leaf.exists(), "the tree is gone");
    assert!(root.is_dir(), "the root stays");
}

/// The root itself, anything outside it, and anything smuggling `..`
/// are refused before a descriptor is even opened.
#[test]
fn test_remove_contained_dir_refuses_unclear_targets() {
    let tempdir = tempdir().unwrap();
    let root = tempdir.path().join("packages");
    fs::create_dir_all(&root).unwrap();
    let outside = tempdir.path().join("outside");
    fs::create_dir_all(&outside).unwrap();
    fs::write(outside.join("keep"), b"keep").unwrap();
    let bad = vec![
        root.clone(),
        root.join(""),
        outside.clone(),
        outside.join("pkg-1.0"),
        root.join("..").join("outside"),
        Path::new("relative/pkg-1.0").to_path_buf(),
    ];
    for target in &bad {
        assert!(
            remove_contained_dir(&root, target).is_err(),
            "accepted {target:?}"
        );
    }
    assert_eq!(
        fs::read(outside.join("keep")).unwrap(),
        b"keep",
        "nothing outside is touched"
    );
    assert!(root.is_dir(), "the root stays");
}

/// A symlink swapped in below the root fails the deletion; the outside
/// tree it points at survives.
#[test]
fn test_remove_contained_dir_stops_at_planted_symlink() {
    use std::os::unix::fs::symlink;
    let tempdir = tempdir().unwrap();
    let root = tempdir.path().join("packages");
    let mid = root.join("mid");
    let leaf = mid.join("pkg-1.0");
    fs::create_dir_all(&leaf).unwrap();
    File::create(leaf.join("bin")).unwrap();
    let outside = tempdir.path().join("outside");
    fs::create_dir_all(&outside).unwrap();
    fs::write(outside.join("keep"), b"keep").unwrap();
    // Swap the middle component for a link to the outside tree.
    let stash = root.join("stash");
    fs::rename(&mid, &stash).unwrap();
    symlink(&outside, &mid).unwrap();
    assert!(remove_contained_dir(&root, &leaf).is_err());
    assert_eq!(
        fs::read(outside.join("keep")).unwrap(),
        b"keep",
        "the outside tree survives"
    );
    assert!(
        stash.join("pkg-1.0").join("bin").exists(),
        "the real tree is untouched"
    );
}

/// A link at the leaf unlinks as a link: its target is never traversed.
#[test]
fn test_remove_contained_dir_unlinks_symlink_leaf() {
    use std::os::unix::fs::symlink;
    let tempdir = tempdir().unwrap();
    let root = tempdir.path().join("packages");
    fs::create_dir_all(&root).unwrap();
    let outside = tempdir.path().join("outside");
    fs::create_dir_all(&outside).unwrap();
    fs::write(outside.join("keep"), b"keep").unwrap();
    let link = root.join("pkg-1.0");
    symlink(&outside, &link).unwrap();
    remove_contained_dir(&root, &link).unwrap();
    assert!(link.symlink_metadata().is_err(), "the link itself is gone");
    assert_eq!(
        fs::read(outside.join("keep")).unwrap(),
        b"keep",
        "the target survives"
    );
}

/// Missing targets succeed: removal is idempotent.
#[test]
fn test_remove_contained_dir_missing_target_is_ok() {
    let tempdir = tempdir().unwrap();
    let root = tempdir.path().join("packages");
    fs::create_dir_all(&root).unwrap();
    remove_contained_dir(&root, &root.join("gone-1.0")).unwrap();
    remove_contained_dir(&root, &root.join("nope").join("gone-1.0")).unwrap();
}

/// A stray file at the leaf unlinks as a file, matching remove_dir_all.
#[test]
fn test_remove_contained_dir_removes_file_leaf() {
    let tempdir = tempdir().unwrap();
    let root = tempdir.path().join("packages");
    fs::create_dir_all(&root).unwrap();
    let file = root.join("pkg-1.0");
    File::create(&file).unwrap();
    remove_contained_dir(&root, &file).unwrap();
    assert!(!file.exists());
    assert!(root.is_dir(), "the root stays");
}

/// Links inside the tree unlink as links; what they point at survives.
#[test]
fn test_remove_contained_dir_never_follows_inner_links() {
    use std::os::unix::fs::symlink;
    let tempdir = tempdir().unwrap();
    let root = tempdir.path().join("packages");
    let leaf = root.join("pkg-1.0");
    let sub = leaf.join("sub");
    fs::create_dir_all(&sub).unwrap();
    File::create(sub.join("f")).unwrap();
    let outside = tempdir.path().join("outside");
    fs::create_dir_all(&outside).unwrap();
    fs::write(outside.join("keep"), b"keep").unwrap();
    symlink(&outside, sub.join("escape")).unwrap();
    symlink(outside.join("keep"), leaf.join("keep-link")).unwrap();
    remove_contained_dir(&root, &leaf).unwrap();
    assert!(!leaf.exists(), "the tree is gone");
    assert_eq!(
        fs::read(outside.join("keep")).unwrap(),
        b"keep",
        "linked targets survive"
    );
}

/// A symlinked root walks fine: the root is trusted configuration,
/// and containment applies below the opened directory.
#[test]
fn test_walk_dir_follows_symlinked_root() {
    use std::os::unix::fs::symlink;
    let tempdir = tempdir().unwrap();
    let real = tempdir.path().join("real");
    let sub = real.join("sub");
    fs::create_dir_all(&sub).unwrap();
    File::create(sub.join("f")).unwrap();
    let link = tempdir.path().join("linked");
    symlink(&real, &link).unwrap();
    let mut visited = Vec::new();
    walk_dir(&link, &mut |p| -> FileSystemResult<()> {
        visited.push(p.to_path_buf());
        Ok(())
    })
    .unwrap();
    assert!(visited.iter().any(|p| p.ends_with("sub/f")));
}

/// A symlinked root deletes fine: the tree goes, the link stays.
#[test]
fn test_remove_contained_dir_follows_symlinked_root() {
    use std::os::unix::fs::symlink;
    let tempdir = tempdir().unwrap();
    let real = tempdir.path().join("real");
    let leaf = real.join("pkg-1.0");
    fs::create_dir_all(&leaf).unwrap();
    File::create(leaf.join("bin")).unwrap();
    let link = tempdir.path().join("linked");
    symlink(&real, &link).unwrap();
    remove_contained_dir(&link, &link.join("pkg-1.0")).unwrap();
    assert!(!leaf.exists(), "the real tree is gone");
    assert!(
        link.symlink_metadata()
            .is_ok_and(|m| m.file_type().is_symlink()),
        "the root link stays"
    );
}

/// A regular file gains every executable bit, but only when none is set.
#[test]
fn test_make_executable_contained_chmods_regular_file() {
    use std::os::unix::fs::PermissionsExt;
    let tempdir = tempdir().unwrap();
    let dir = tempdir.path().join("pkg-1.0");
    let bin = dir.join("bin");
    fs::create_dir_all(&bin).unwrap();
    let file = bin.join("tool");
    File::create(&file).unwrap();
    fs::set_permissions(&file, fs::Permissions::from_mode(0o644)).unwrap();
    assert!(make_executable_contained(&dir, &file).unwrap());
    assert_eq!(mode_of(&file), 0o755);
    // Already executable: still true, bits untouched.
    assert!(make_executable_contained(&dir, &file).unwrap());
    assert_eq!(mode_of(&file), 0o755);
}

/// A shipped `bin` link to an outside tree fails instead of chmodding
/// through it.
#[test]
fn test_make_executable_contained_refuses_outside_symlinked_dir() {
    use std::os::unix::fs::{PermissionsExt, symlink};
    let tempdir = tempdir().unwrap();
    let dir = tempdir.path().join("pkg-1.0");
    fs::create_dir_all(&dir).unwrap();
    let outside = tempdir.path().join("outside");
    fs::create_dir_all(&outside).unwrap();
    let victim = outside.join("tool");
    File::create(&victim).unwrap();
    fs::set_permissions(&victim, fs::Permissions::from_mode(0o644)).unwrap();
    symlink(&outside, dir.join("bin")).unwrap();
    assert!(make_executable_contained(&dir, &dir.join("bin").join("tool")).is_err());
    assert_eq!(mode_of(&victim), 0o644, "the outside file is untouched");
}

/// A `bin` link staying inside the tree keeps working: only escapes fail.
#[test]
fn test_make_executable_contained_follows_inside_symlinked_dir() {
    use std::os::unix::fs::{PermissionsExt, symlink};
    let tempdir = tempdir().unwrap();
    let dir = tempdir.path().join("pkg-1.0");
    let real = dir.join("real");
    fs::create_dir_all(&real).unwrap();
    let file = real.join("tool");
    File::create(&file).unwrap();
    fs::set_permissions(&file, fs::Permissions::from_mode(0o644)).unwrap();
    symlink(&real, dir.join("bin")).unwrap();
    assert!(make_executable_contained(&dir, &dir.join("bin").join("tool")).unwrap());
    assert_eq!(mode_of(&file), 0o755);
}

/// An alias resolving inside chmods through its target's descriptor.
#[test]
fn test_make_executable_contained_chmods_inside_alias() {
    use std::os::unix::fs::{PermissionsExt, symlink};
    let tempdir = tempdir().unwrap();
    let dir = tempdir.path().join("pkg-1.0");
    fs::create_dir_all(&dir).unwrap();
    let target = dir.join("tool");
    File::create(&target).unwrap();
    fs::set_permissions(&target, fs::Permissions::from_mode(0o644)).unwrap();
    let alias = dir.join("alias");
    symlink("tool", &alias).unwrap();
    assert!(make_executable_contained(&dir, &alias).unwrap());
    assert_eq!(mode_of(&target), 0o755);
}

/// An alias resolving outside reports without touching anything.
#[test]
fn test_make_executable_contained_leaves_outside_alias_alone() {
    use std::os::unix::fs::{PermissionsExt, symlink};
    let tempdir = tempdir().unwrap();
    let dir = tempdir.path().join("pkg-1.0");
    fs::create_dir_all(&dir).unwrap();
    let outside = tempdir.path().join("outside");
    fs::create_dir_all(&outside).unwrap();
    let victim = outside.join("tool");
    File::create(&victim).unwrap();
    fs::set_permissions(&victim, fs::Permissions::from_mode(0o644)).unwrap();
    let alias = dir.join("alias");
    symlink(&victim, &alias).unwrap();
    assert!(!make_executable_contained(&dir, &alias).unwrap());
    assert_eq!(mode_of(&victim), 0o644, "the outside file is untouched");
}

/// Directories, missing paths, and outside targets all fail.
#[test]
fn test_make_executable_contained_refuses_unsuitable_targets() {
    let tempdir = tempdir().unwrap();
    let dir = tempdir.path().join("pkg-1.0");
    fs::create_dir_all(&dir).unwrap();
    assert!(make_executable_contained(&dir, &dir).is_err());
    assert!(make_executable_contained(&dir, &dir.join("gone")).is_err());
    assert!(make_executable_contained(&dir, &tempdir.path().join("other")).is_err());
}

/// An alias to a directory fails instead of chmodding it.
#[test]
fn test_make_executable_contained_refuses_alias_to_dir() {
    use std::os::unix::fs::{PermissionsExt, symlink};
    let tempdir = tempdir().unwrap();
    let dir = tempdir.path().join("pkg-1.0");
    let sub = dir.join("sub");
    fs::create_dir_all(&sub).unwrap();
    fs::set_permissions(&sub, fs::Permissions::from_mode(0o555)).unwrap();
    let alias = dir.join("alias");
    symlink("sub", &alias).unwrap();
    assert!(make_executable_contained(&dir, &alias).is_err());
    assert_eq!(mode_of(&sub), 0o555, "the directory mode is untouched");
}

/// An alias to a fifo fails instead of chmodding (or hanging on) it.
#[test]
fn test_make_executable_contained_refuses_alias_to_fifo() {
    use std::os::unix::fs::symlink;
    let tempdir = tempdir().unwrap();
    let dir = tempdir.path().join("pkg-1.0");
    fs::create_dir_all(&dir).unwrap();
    let fifo = dir.join("pipe");
    nix::unistd::mkfifo(&fifo, Mode::from_bits_truncate(0o644)).unwrap();
    let alias = dir.join("alias");
    symlink("pipe", &alias).unwrap();
    assert!(make_executable_contained(&dir, &alias).is_err());
    assert_eq!(mode_of(&fifo) & 0o111, 0, "no exec bits are added");
}

fn mode_of(path: &Path) -> u32 {
    use std::os::unix::fs::PermissionsExt;
    fs::metadata(path).unwrap().permissions().mode() & 0o777
}

#[test]
fn test_walk_dir_does_not_enter_symlinked_dirs() {
    let tempdir = tempfile::tempdir().unwrap();
    let dir = tempdir.path().join("dir");
    fs::create_dir(&dir).unwrap();
    let outside = tempdir.path().join("outside");
    fs::create_dir(&outside).unwrap();
    let canary = outside.join("canary");
    File::create(&canary).unwrap();
    std::os::unix::fs::symlink(&outside, dir.join("link")).unwrap();
    let path = dir.clone();
    let pid = unsafe { nix::libc::fork() };
    assert!(pid >= 0, "fork failed");
    if pid == 0 {
        let mut visited = Vec::new();
        let walked = walk_dir(&path, &mut |p| -> FileSystemResult<()> {
            visited.push(p.to_path_buf());
            Ok(())
        });
        let leaked = visited != vec![path.join("link")];
        let code = i32::from(walked.is_err() || leaked);
        unsafe { nix::libc::_exit(code) };
    }
    let mut status = 0;
    assert_eq!(unsafe { nix::libc::waitpid(pid, &mut status, 0) }, pid);
    assert!(
        nix::libc::WIFEXITED(status) && nix::libc::WEXITSTATUS(status) == 0,
        "walk_dir entered a symlinked dir or failed on a symlink loop"
    );
}

#[test]
fn test_dir_size_ignores_symlinks() {
    // DirEntry::metadata does not follow a final symlink, so loops
    // already terminate here. This pins that symlinks contribute
    // nothing: no double counting, no outside bytes.
    let tempdir = tempfile::tempdir().unwrap();
    let dir = tempdir.path().join("dir");
    fs::create_dir(&dir).unwrap();
    fs::write(dir.join("file"), b"12345678").unwrap();
    let outside = tempdir.path().join("outside");
    fs::create_dir(&outside).unwrap();
    fs::write(outside.join("big"), vec![0u8; 65536]).unwrap();
    std::os::unix::fs::symlink(&outside, dir.join("link")).unwrap();
    std::os::unix::fs::symlink(&dir, dir.join("loop")).unwrap();
    assert_eq!(dir_size(&dir).unwrap(), 8);
}

#[test]
fn test_walk_invalid_dir() {
    let result = walk_dir("/this/path/does/not/exist", &mut |_| -> FileSystemResult<
        (),
    > { Ok(()) });
    assert!(result.is_err());
}

#[test]
fn test_walk_dir_permission_denied() {
    let tempdir = tempfile::tempdir().unwrap();
    let dir = tempdir.path();

    fs::set_permissions(dir, Permissions::from_mode(0o000)).unwrap();

    let result = walk_dir(dir, &mut |_| -> FileSystemResult<()> { Ok(()) });

    fs::set_permissions(dir, Permissions::from_mode(0o755)).unwrap();
    assert!(result.is_err());
}

#[test]
fn test_walk_dir_permission_denied_recursive() {
    let tempdir = tempfile::tempdir().unwrap();
    let dir = tempdir.path();
    let nested_dir = dir.join("nested");
    fs::create_dir(&nested_dir).unwrap();

    fs::set_permissions(&nested_dir, Permissions::from_mode(0o000)).unwrap();

    let result = walk_dir(dir, &mut |_| -> FileSystemResult<()> { Ok(()) });

    fs::set_permissions(nested_dir, Permissions::from_mode(0o755)).unwrap();
    assert!(result.is_err());
}

#[test]
fn test_read_file_signature() {
    let tempdir = tempfile::tempdir().unwrap();
    let file = tempdir.path().join("file");
    File::create(&file).unwrap();
    fs::write(&file, b"sample test content").unwrap();

    let signature = read_file_signature(&file, 8).unwrap();
    assert_eq!(signature.len(), 8);
    assert_eq!(signature, b"sample t");
}

#[test]
fn test_read_file_signature_invalid() {
    let tempdir = tempfile::tempdir().unwrap();
    let file = tempdir.path().join("file");
    File::create(&file).unwrap();

    let result = read_file_signature(&file, 1024);
    assert!(result.is_err());
}

#[test]
fn test_read_file_signature_non_existent() {
    let result = read_file_signature("/this/path/does/not/exist", 1024);
    assert!(result.is_err());
}

#[test]
fn test_calculate_directory_size() {
    let tempdir = tempfile::tempdir().unwrap();
    let dir = tempdir.path().join("dir");
    fs::create_dir(&dir).unwrap();

    let file = dir.join("file");
    File::create(&file).unwrap();
    fs::write(&file, b"sample test content").unwrap(); // 19 bytes

    let nested_dir = dir.join("nested");
    fs::create_dir(&nested_dir).unwrap();

    let nested_file = nested_dir.join("file");
    File::create(&nested_file).unwrap();
    fs::write(&nested_file, b"sample test content").unwrap();

    let size = dir_size(&dir).unwrap();
    assert_eq!(size, 38);
}

#[test]
fn test_calculate_directory_size_empty() {
    let tempdir = tempfile::tempdir().unwrap();
    let dir = tempdir.path().join("dir");
    fs::create_dir(&dir).unwrap();

    let size = dir_size(&dir).unwrap();
    assert_eq!(size, 0);
}

#[test]
fn test_calculate_directory_size_invalid() {
    let result = dir_size("/this/path/does/not/exist");
    assert!(result.is_err());
}

#[test]
fn test_calculate_directory_size_inner_permission_denied() {
    let tempdir = tempfile::tempdir().unwrap();
    let dir = tempdir.path();
    let inner_dir = dir.join("inner");
    ensure_dir_exists(&inner_dir).unwrap();

    fs::set_permissions(&inner_dir, Permissions::from_mode(0o000)).unwrap();

    let result = dir_size(dir);
    assert!(result.is_err());

    // Cleanup: Set back to writable to allow tempdir to be removed.
    fs::set_permissions(inner_dir, Permissions::from_mode(0o755)).unwrap();
}

#[test]
fn test_create_symlink_target_invalid_parent() {
    let tempdir = tempfile::tempdir().unwrap();
    let source = tempdir.path().join("source");

    let file = tempdir.path().join("file");
    File::create(&file).unwrap();
    let target = tempdir.path().join("file").join("target");

    let result = create_symlink(&source, &target);
    assert!(result.is_err());
}

/// An mtime well in the past, to tell a refresh from an unchanged theme.
fn long_ago() -> SystemTime {
    SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(1_000_000)
}

#[test]
fn refreshing_an_icon_theme_marks_it_changed_without_creating_a_cache() {
    let dir = tempdir().unwrap();
    File::open(dir.path())
        .unwrap()
        .set_modified(long_ago())
        .unwrap();

    refresh_icon_theme(dir.path(), None);

    let mtime = fs::metadata(dir.path()).unwrap().modified().unwrap();
    assert!(mtime > long_ago());
    assert!(!dir.path().join("icon-theme.cache").exists());
}

#[test]
fn refreshing_a_missing_icon_theme_does_nothing() {
    let dir = tempdir().unwrap();
    let missing = dir.path().join("hicolor");

    refresh_icon_theme(&missing, None);

    assert!(!missing.exists());
}

#[test]
fn refreshing_an_icon_theme_retires_its_cache() {
    let dir = tempdir().unwrap();
    let cache = dir.path().join("icon-theme.cache");
    fs::write(&cache, b"stale").unwrap();
    let long_ago = long_ago();
    File::open(&cache).unwrap().set_modified(long_ago).unwrap();
    File::open(dir.path())
        .unwrap()
        .set_modified(long_ago)
        .unwrap();

    refresh_icon_theme(dir.path(), None);

    let theme = fs::metadata(dir.path()).unwrap().modified().unwrap();
    assert!(theme > fs::metadata(&cache).unwrap().modified().unwrap());
    assert_eq!(fs::read(&cache).unwrap(), b"stale");
}

#[test]
fn refreshing_an_icon_theme_retires_a_cache_built_this_second() {
    let dir = tempdir().unwrap();
    let cache = dir.path().join("icon-theme.cache");
    fs::write(&cache, b"fresh").unwrap();

    refresh_icon_theme(dir.path(), None);

    let seconds = |path: &Path| {
        fs::metadata(path)
            .unwrap()
            .modified()
            .unwrap()
            .duration_since(SystemTime::UNIX_EPOCH)
            .unwrap()
            .as_secs()
    };
    assert!(seconds(dir.path()) > seconds(&cache));
}

#[test]
fn refreshing_an_icon_theme_twice_marks_it_changed_twice() {
    let dir = tempdir().unwrap();
    let cache = dir.path().join("icon-theme.cache");
    fs::write(&cache, b"future").unwrap();
    let in_an_hour = SystemTime::now() + Duration::from_secs(3600);
    File::open(&cache)
        .unwrap()
        .set_modified(in_an_hour)
        .unwrap();
    let seconds = |path: &Path| {
        fs::metadata(path)
            .unwrap()
            .modified()
            .unwrap()
            .duration_since(SystemTime::UNIX_EPOCH)
            .unwrap()
            .as_secs()
    };

    refresh_icon_theme(dir.path(), None);
    let first = seconds(dir.path());
    refresh_icon_theme(dir.path(), None);

    assert!(first > seconds(&cache));
    assert!(seconds(dir.path()) > first);
}

#[test]
fn the_second_after_the_last_time_there_is_cannot_be_named() {
    let last = SystemTime::UNIX_EPOCH + Duration::new(i64::MAX as u64, 0);

    assert_eq!(next_second(last), None);
}

#[test]
fn a_change_that_reset_the_theme_still_moves_it_on() {
    let dir = tempdir().unwrap();
    let cache = dir.path().join("icon-theme.cache");
    fs::write(&cache, b"future").unwrap();
    let in_an_hour = SystemTime::now() + Duration::from_secs(3600);
    File::open(&cache)
        .unwrap()
        .set_modified(in_an_hour)
        .unwrap();
    refresh_icon_theme(dir.path(), None);
    let seen = fs::metadata(dir.path()).unwrap().modified().unwrap();
    // Creating a size directory sets the theme back to now.
    fs::create_dir(dir.path().join("64x64")).unwrap();

    refresh_icon_theme(dir.path(), Some(seen));

    assert!(fs::metadata(dir.path()).unwrap().modified().unwrap() > seen);
}

#[test]
fn a_refresh_waits_for_another_to_finish() {
    let dir = tempdir().unwrap();
    File::open(dir.path())
        .unwrap()
        .set_modified(long_ago())
        .unwrap();
    let held = Flock::lock(File::open(dir.path()).unwrap(), FlockArg::LockExclusive).unwrap();
    let theme = dir.path().to_path_buf();
    let refresh = std::thread::spawn(move || refresh_icon_theme(&theme, None));
    std::thread::sleep(Duration::from_millis(200));
    let mtime = || fs::metadata(dir.path()).unwrap().modified().unwrap();
    assert_eq!(mtime(), long_ago(), "the refresh did not wait");

    drop(held);
    refresh.join().unwrap();

    assert!(mtime() > long_ago());
}
