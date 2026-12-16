use std::fs;

use super::*;

#[test]
fn promoting_a_root_moves_its_contents_up() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("bat-v0.27.0-x86_64-unknown-linux-musl");
    fs::create_dir_all(root.join("autocomplete")).unwrap();
    fs::write(root.join("bat"), "binary").unwrap();
    fs::write(root.join("LICENSE-MIT"), "license").unwrap();

    let mut promoted = promote_root(&root, dir.path()).unwrap();
    promoted.sort();

    assert_eq!(
        promoted,
        ["LICENSE-MIT", "autocomplete", "bat"].map(|n| dir.path().join(n))
    );
    assert_eq!(
        fs::read_to_string(dir.path().join("bat")).unwrap(),
        "binary"
    );
    assert!(!root.exists());
}

#[test]
fn promoting_a_root_keeps_a_file_with_the_root_name() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("age");
    fs::create_dir(&root).unwrap();
    fs::write(root.join("age"), "binary").unwrap();
    fs::write(root.join("age-keygen"), "keygen").unwrap();

    promote_root(&root, dir.path()).unwrap();

    assert_eq!(
        fs::read_to_string(dir.path().join("age")).unwrap(),
        "binary"
    );
    assert!(dir.path().join("age-keygen").is_file());
    assert!(!dir.path().join(".soar_extract_root").exists());
}
