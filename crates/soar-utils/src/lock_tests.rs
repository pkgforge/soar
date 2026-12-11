use std::{thread, time::Duration};

use serial_test::serial;

use super::*;

#[test]
#[serial]
fn test_lock_path_generation() {
    let path = FileLock::lock_path("test-pkg").unwrap();
    assert!(path.to_string_lossy().ends_with("test-pkg.lock"));
}

#[test]
#[serial]
fn test_lock_sanitization() {
    let path = FileLock::lock_path("test/pkg").unwrap();
    assert!(path.to_string_lossy().contains("test_pkg"));
}

#[test]
#[serial]
fn test_exclusive_lock() {
    let lock1 = FileLock::acquire("test-exclusive").unwrap();

    let lock2 = FileLock::try_acquire("test-exclusive").unwrap();
    assert!(lock2.is_none(), "Should not be able to acquire lock");

    drop(lock1);

    let lock3 = FileLock::try_acquire("test-exclusive").unwrap();
    assert!(
        lock3.is_some(),
        "Should be able to acquire lock after release"
    );
}

#[test]
#[serial]
fn test_concurrent_locks_different_packages() {
    let lock1 = FileLock::acquire("pkg-a").unwrap();
    let lock2 = FileLock::acquire("pkg-b").unwrap();

    assert!(lock1.path() != lock2.path());
}

#[test]
#[serial]
fn test_lock_blocks_until_released() {
    let lock1 = FileLock::acquire("test-block").unwrap();
    let path = lock1.path().to_path_buf();

    let handle = thread::spawn(move || {
        let lock2 = FileLock::acquire("test-block").unwrap();
        assert_eq!(lock2.path(), &path);
    });

    thread::sleep(Duration::from_millis(100));

    drop(lock1);

    handle.join().unwrap();
}

#[test]
fn test_fallback_lock_dir_is_uid_scoped() {
    let dir = FileLock::fallback_lock_dir();
    assert!(
        dir.to_string_lossy()
            .contains(&format!("soar-locks-{}", Uid::current())),
        "{dir:?}"
    );
}

#[test]
fn test_planted_fallback_dir_is_refused() {
    use tempfile::tempdir;
    let root = tempdir().unwrap();
    let plant = root.path().join("locks");
    std::os::unix::fs::symlink("/nonexistent", &plant).unwrap();

    let err = FileLock::ensure_lock_dir(&plant).unwrap_err();
    assert!(err.to_string().contains("is a symlink"), "{err}");
}

#[test]
fn test_fallback_dir_permissions_are_tightened() {
    use std::os::unix::fs::PermissionsExt;

    use tempfile::tempdir;
    let root = tempdir().unwrap();
    let dir = root.path().join("locks");
    fs::create_dir_all(&dir).unwrap();
    fs::set_permissions(&dir, fs::Permissions::from_mode(0o777)).unwrap();

    FileLock::ensure_lock_dir(&dir).unwrap();
    assert_eq!(dir.metadata().unwrap().permissions().mode() & 0o777, 0o700);
}

#[test]
fn test_planted_file_is_revalidated_not_trusted() {
    use tempfile::tempdir;
    let root = tempdir().unwrap();
    let plant = root.path().join("locks");
    fs::write(&plant, b"planted").unwrap();

    let err = FileLock::ensure_lock_dir(&plant).unwrap_err();
    assert!(err.to_string().contains("not a directory"), "{err}");
}

/// Serialized: this test repoints `XDG_RUNTIME_DIR` process-wide.
#[test]
#[serial]
fn test_planted_lock_file_is_not_followed() {
    use tempfile::tempdir;
    let runtime = tempdir().unwrap();
    let saved = std::env::var("XDG_RUNTIME_DIR").ok();
    // SAFETY: test-only, and serialized with the other tests that change the
    // environment by `#[serial]`.
    unsafe { std::env::set_var("XDG_RUNTIME_DIR", runtime.path()) };

    let victim = runtime.path().join("victim");
    fs::write(&victim, b"victim").unwrap();
    // The parent must exist before the link goes in.
    let lock_file = FileLock::lock_path("planted").unwrap();
    std::os::unix::fs::symlink(&victim, &lock_file).unwrap();

    let err = FileLock::try_acquire("planted").unwrap_err();
    assert!(!err.to_string().is_empty(), "acquisition must fail");
    assert_eq!(fs::read(&victim).unwrap(), b"victim");

    if let Some(value) = saved {
        unsafe { std::env::set_var("XDG_RUNTIME_DIR", value) };
    } else {
        unsafe { std::env::remove_var("XDG_RUNTIME_DIR") };
    }
}
