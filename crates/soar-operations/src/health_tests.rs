use std::{
    fs,
    os::unix::fs::{PermissionsExt, symlink},
};

use super::*;

#[test]
fn only_links_to_missing_targets_are_dangling() {
    let dir = tempfile::tempdir().unwrap();
    let p = |name: &str| dir.path().join(name);
    fs::write(p("file"), "").unwrap();
    symlink(p("file"), p("good")).unwrap();
    symlink(p("gone"), p("missing")).unwrap();
    symlink(p("file/below"), p("through-file")).unwrap();

    assert!(!is_dangling(&p("file")));
    assert!(!is_dangling(&p("good")));
    assert!(is_dangling(&p("missing")));
    assert!(is_dangling(&p("through-file")));

    fs::create_dir(p("locked")).unwrap();
    fs::write(p("locked/target"), "").unwrap();
    symlink(p("locked/target"), p("unreadable")).unwrap();
    fs::set_permissions(p("locked"), fs::Permissions::from_mode(0o000)).unwrap();
    // Root reads through any permission, so the case cannot arise there.
    if fs::metadata(p("unreadable")).is_err() {
        assert!(!is_dangling(&p("unreadable")));
    }
    fs::set_permissions(p("locked"), fs::Permissions::from_mode(0o755)).unwrap();
}
