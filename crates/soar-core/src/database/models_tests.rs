use super::*;

#[test]
fn test_resolve_version_placeholder() {
    assert_eq!(
        resolve_version_placeholder("https://example.com/pkg?tag={{version}}-x86_64", "v1.0.0"),
        "https://example.com/pkg?tag=v1.0.0-x86_64"
    );
}

#[test]
fn test_resolve_version_placeholder_multiple() {
    assert_eq!(
        resolve_version_placeholder("ghcr.io/user/pkg:{{version}}-{{version}}", "v2.0.0"),
        "ghcr.io/user/pkg:v2.0.0-v2.0.0"
    );
}

#[test]
fn test_resolve_version_placeholder_none() {
    assert_eq!(
        resolve_version_placeholder("https://example.com/static-url", "v1.0.0"),
        "https://example.com/static-url"
    );
}

#[test]
fn test_resolve_version_placeholder_opt() {
    assert_eq!(
        resolve_version_placeholder_opt(Some("ghcr.io/pkg:{{version}}"), "v1.0.0"),
        Some("ghcr.io/pkg:v1.0.0".to_string())
    );
    assert_eq!(resolve_version_placeholder_opt(None, "v1.0.0"), None);
}

#[test]
fn test_package_resolve() {
    let pkg = Package {
        version: "v1.0.0".to_string(),
        download_url: "https://example.com/pkg?tag={{version}}".to_string(),
        ghcr_pkg: Some("ghcr.io/pkg:{{version}}".to_string()),
        ..Default::default()
    };

    // Resolve with default version
    let resolved = pkg.resolve(None);
    assert_eq!(resolved.download_url, "https://example.com/pkg?tag=v1.0.0");
    assert_eq!(resolved.ghcr_pkg, Some("ghcr.io/pkg:v1.0.0".to_string()));
    assert_eq!(resolved.version, "v1.0.0");

    // Resolve with specific version (snapshot)
    let resolved = pkg.resolve(Some("v0.5.0"));
    assert_eq!(resolved.download_url, "https://example.com/pkg?tag=v0.5.0");
    assert_eq!(resolved.ghcr_pkg, Some("ghcr.io/pkg:v0.5.0".to_string()));
    assert_eq!(resolved.version, "v0.5.0");
}

#[test]
fn test_package_resolve_no_placeholder() {
    let pkg = Package {
        version: "v2.0.0".to_string(),
        download_url: "https://api.example.com/pkg/static-url".to_string(),
        ..Default::default()
    };

    // No placeholder - URL unchanged
    let resolved = pkg.resolve(None);
    assert_eq!(
        resolved.download_url,
        "https://api.example.com/pkg/static-url"
    );
}

#[test]
fn test_has_version_current() {
    let pkg = Package {
        version: "v1.0.0".to_string(),
        ..Default::default()
    };

    assert!(pkg.has_version("v1.0.0"));
    assert!(!pkg.has_version("v0.9.0"));
}

#[test]
fn test_has_version_snapshot() {
    let pkg = Package {
        version: "v1.0.0".to_string(),
        snapshots: Some(vec![
            "v0.9.0".to_string(),
            "v0.8.0".to_string(),
            "v0.7.0".to_string(),
        ]),
        ..Default::default()
    };

    assert!(pkg.has_version("v1.0.0")); // current version
    assert!(pkg.has_version("v0.9.0")); // in snapshots
    assert!(pkg.has_version("v0.8.0")); // in snapshots
    assert!(!pkg.has_version("v0.6.0")); // not available
}

#[test]
fn test_has_version_no_snapshots() {
    let pkg = Package {
        version: "v1.0.0".to_string(),
        snapshots: None,
        ..Default::default()
    };

    assert!(pkg.has_version("v1.0.0"));
    assert!(!pkg.has_version("v0.9.0"));
}
