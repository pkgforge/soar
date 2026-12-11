use super::*;

#[test]
fn test_is_local_rejects_bare_names() {
    assert!(!LocalPackage::is_local("jq"));
    assert!(!LocalPackage::is_local("jq#all"));
    assert!(!LocalPackage::is_local("repo/pkg")); // path-like but doesn't exist
    assert!(!LocalPackage::is_local("https://example.com/file.AppImage"));
}

#[test]
fn test_is_local_detects_existing_file() {
    let tmp = std::env::temp_dir().join("soar_local_test_existing.AppImage");
    std::fs::write(&tmp, b"\x7fELF").unwrap();
    let path = tmp.to_string_lossy().into_owned();

    assert!(LocalPackage::is_local(&path));
    assert!(LocalPackage::is_local(&format!("file://{path}")));

    std::fs::remove_file(&tmp).ok();
}

#[test]
fn test_from_path_parses_metadata() {
    let tmp = std::env::temp_dir().join("MyApp-2.0.1-x86_64.AppImage");
    std::fs::write(&tmp, b"\x7fELF").unwrap();

    let pkg = LocalPackage::from_path(&tmp.to_string_lossy(), None, None, None, None).unwrap();

    assert_eq!(pkg.pkg_name, "myapp");
    assert_eq!(pkg.version, "2.0.1");
    assert_eq!(pkg.pkg_type, Some("appimage".to_string()));
    assert_eq!(pkg.pkg_family.as_deref(), Some("local.myapp-appimage"));

    let package = pkg.to_package();
    assert_eq!(package.repo_name, "local");
    assert!(package.download_url.starts_with("file://"));

    std::fs::remove_file(&tmp).ok();
}

#[test]
fn test_from_path_sniffs_archive_without_extension() {
    // gzip magic bytes, but an extension the parser doesn't recognize.
    let tmp = std::env::temp_dir().join("soar_local_test_blob.bin");
    std::fs::write(&tmp, [0x1f, 0x8b, 0x08, 0x00]).unwrap();

    let pkg = LocalPackage::from_path(&tmp.to_string_lossy(), None, None, None, None).unwrap();
    assert_eq!(pkg.pkg_type, Some("archive".to_string()));

    std::fs::remove_file(&tmp).ok();
}

#[test]
fn test_from_path_elf_is_not_archive() {
    let tmp = std::env::temp_dir().join("soar_local_test_binary");
    std::fs::write(&tmp, b"\x7fELF\x02\x01\x01\x00").unwrap();

    let pkg = LocalPackage::from_path(&tmp.to_string_lossy(), None, None, None, None).unwrap();
    assert_eq!(pkg.pkg_type, None);

    std::fs::remove_file(&tmp).ok();
}

#[test]
fn test_local_path_from_url() {
    assert_eq!(
        local_path_from_url("file:///home/user/foo.AppImage"),
        Some(Path::new("/home/user/foo.AppImage"))
    );
    assert_eq!(local_path_from_url("https://example.com/foo"), None);
}
