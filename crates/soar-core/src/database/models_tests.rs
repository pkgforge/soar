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
fn test_package_resolve() {
    let pkg = Package {
        version: "v1.0.0".to_string(),
        download_url: "https://example.com/pkg?tag={{version}}".to_string(),
        ghcr_pkg: Some("ghcr.io/pkg:{{version}}".to_string()),
        ..Default::default()
    };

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
fn the_layout_digest_follows_only_how_an_install_is_laid_out() {
    let provides = |name: &str| {
        Some(vec![soar_db::models::types::PackageProvide {
            name: name.to_owned(),
            symlink_to_bin: true,
            ..Default::default()
        }])
    };
    let old = Package {
        version: "0.10.0".to_owned(),
        download_url: "https://example.com/0.10.0.tar.xz".to_owned(),
        bsum: Some("aa".to_owned()),
        provides: provides("shellcheck"),
        ..Default::default()
    };
    let newer = Package {
        version: "0.12.0".to_owned(),
        download_url: "https://example.com/0.12.0.tar.xz".to_owned(),
        bsum: Some("bb".to_owned()),
        ..old.clone()
    };
    let renamed = Package {
        provides: provides("sc"),
        ..newer.clone()
    };

    assert_eq!(old.layout_digest(), newer.layout_digest());
    assert_ne!(old.layout_digest(), renamed.layout_digest());
}
