use super::*;

#[test]
fn test_remote_package_deserialization() {
    let json = r#"{
            "pkg_id": "test-pkg",
            "pkg_name": "test",
            "description": "A test package",
            "version": "1.0.0",
            "download_url": "https://example.com/test.tar.gz"
        }"#;

    let pkg: RemotePackage = serde_json::from_str(json).unwrap();
    assert_eq!(pkg.pkg_id.as_deref(), Some("test-pkg"));
    assert_eq!(pkg.pkg_name, "test");
    assert_eq!(pkg.version, "1.0.0");
}

#[test]
fn test_pkg_id_is_optional() {
    let json = r#"{
            "pkg_name": "test",
            "description": "A test package",
            "version": "1.0.0",
            "download_url": "https://example.com/test.tar.gz"
        }"#;

    let pkg: RemotePackage = serde_json::from_str(json).unwrap();
    assert_eq!(pkg.pkg_id, None);
    assert_eq!(pkg.pkg_name, "test");
}

#[test]
fn test_flexible_bool() {
    let json = r#"{
            "pkg_id": "test",
            "pkg_name": "test",
            "description": "test",
            "version": "1.0.0",
            "download_url": "https://example.com",
            "disabled": "true"
        }"#;

    let pkg: RemotePackage = serde_json::from_str(json).unwrap();
    assert_eq!(pkg.disabled, Some(true));
}
