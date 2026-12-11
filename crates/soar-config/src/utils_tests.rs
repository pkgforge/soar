use super::*;

#[test]
fn write_atomic_replaces_and_keeps_links_and_modes() {
    let dir = tempfile::tempdir().unwrap();
    let real = dir.path().join("real.toml");
    let link = dir.path().join("link.toml");
    fs::write(&real, "old").unwrap();
    fs::set_permissions(&real, fs::Permissions::from_mode(0o600)).unwrap();
    std::os::unix::fs::symlink(&real, &link).unwrap();

    write_atomic(&link, "new").unwrap();

    assert!(
        fs::symlink_metadata(&link)
            .unwrap()
            .file_type()
            .is_symlink()
    );
    assert_eq!(fs::read_to_string(&real).unwrap(), "new");
    assert_eq!(
        fs::metadata(&real).unwrap().permissions().mode() & 0o777,
        0o600
    );
    assert_eq!(
        fs::read_dir(dir.path()).unwrap().count(),
        2,
        "temp file left behind"
    );

    let fresh = dir.path().join("fresh.toml");
    write_atomic(&fresh, "x").unwrap();
    assert_eq!(fs::read_to_string(&fresh).unwrap(), "x");
}

#[test]
fn test_default_install_patterns() {
    let patterns = default_install_patterns();

    assert_eq!(patterns.len(), 4);
    assert!(patterns.iter().any(|i| i == "!*.log"));
    assert!(patterns.iter().any(|i| i == "!SBUILD"));
    assert!(patterns.iter().any(|i| i == "!*.json"));
    assert!(patterns.iter().any(|i| i == "!*.version"));
}
