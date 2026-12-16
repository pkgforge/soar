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

#[test]
fn a_binary_taken_out_of_an_archive_is_reused() {
    let dir = tempfile::tempdir().unwrap();
    let binary = dir.path().join("tool");
    fs::write(&binary, "extracted").unwrap();
    let marker = dir.path().join(".tool.extracted");
    let record = extracted_record("archive-checksum", &calculate_checksum(&binary).unwrap());
    fs::write(&marker, record).unwrap();

    assert!(
        cached_binary_is_valid(&binary, Some(&marker), Some("archive-checksum"), false).unwrap()
    );
}

#[test]
fn a_changed_binary_taken_out_of_an_archive_is_not_reused() {
    let dir = tempfile::tempdir().unwrap();
    let binary = dir.path().join("tool");
    fs::write(&binary, "extracted").unwrap();
    let marker = dir.path().join(".tool.extracted");
    let record = extracted_record("archive-checksum", &calculate_checksum(&binary).unwrap());
    fs::write(&marker, record).unwrap();
    fs::write(&binary, "changed").unwrap();

    assert!(
        !cached_binary_is_valid(&binary, Some(&marker), Some("archive-checksum"), false).unwrap()
    );
}

#[test]
fn a_downloaded_binary_must_match_its_checksum() {
    let dir = tempfile::tempdir().unwrap();
    let binary = dir.path().join("tool");
    fs::write(&binary, "downloaded").unwrap();
    let checksum = calculate_checksum(&binary).unwrap();

    assert!(cached_binary_is_valid(&binary, None, Some(&checksum), false).unwrap());
    assert!(!cached_binary_is_valid(&binary, None, Some("other-checksum"), false).unwrap());
    assert!(cached_binary_is_valid(&binary, None, Some("other-checksum"), true).unwrap());
}

#[test]
fn the_extracted_marker_lies_outside_the_cache_directory() {
    let cache_dir = Path::new("/cache/bin/ncdu-2.9.1-8a33bf4ee11e");

    assert_eq!(
        extracted_marker(cache_dir).parent(),
        Some(Path::new("/cache/bin"))
    );
}

#[test]
fn the_extracted_marker_of_a_long_entry_fits_a_file_name() {
    let cache_dir = PathBuf::from("/cache/bin").join("x".repeat(255));
    let marker = extracted_marker(&cache_dir);

    assert!(marker.file_name().unwrap().len() <= 255);
    assert_ne!(marker, extracted_marker(Path::new("/cache/bin/other")));
}

#[test]
fn a_binary_taken_out_of_another_archive_is_not_reused() {
    let dir = tempfile::tempdir().unwrap();
    let binary = dir.path().join("tool");
    fs::write(&binary, "extracted").unwrap();
    let marker = dir.path().join(".tool.extracted");
    let record = extracted_record("other-archive", &calculate_checksum(&binary).unwrap());
    fs::write(&marker, record).unwrap();

    assert!(
        !cached_binary_is_valid(&binary, Some(&marker), Some("archive-checksum"), false).unwrap()
    );
}
