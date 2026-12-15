use super::*;

#[test]
fn test_is_url() {
    assert!(UrlPackage::is_url("https://example.com/file.AppImage"));
    assert!(UrlPackage::is_url("http://example.com/file.AppImage"));
    assert!(UrlPackage::is_url("  HTTPS://example.com/file  "));
    assert!(!UrlPackage::is_url("example.com/file.AppImage"));
    assert!(!UrlPackage::is_url("curl"));
    assert!(!UrlPackage::is_url("jq#all"));
}

#[test]
fn test_parse_with_pkg_type_override() {
    let url = "https://example.com/downloads/app";
    let pkg =
        UrlPackage::from_url(url, Some("myapp"), Some("1.0.0"), Some("appimage"), None).unwrap();

    assert_eq!(pkg.pkg_name, "myapp");
    assert_eq!(pkg.version, "1.0.0");
    assert_eq!(pkg.pkg_type, Some("appimage".to_string()));
    assert_eq!(pkg.pkg_family.as_deref(), Some("example.com.downloads"));
}

#[test]
fn test_to_package() {
    let url = "https://github.com/user/testrepo/releases/Test-1.0.AppImage";
    let url_pkg = UrlPackage::from_url(url, None, None, None, None).unwrap();
    let pkg = url_pkg.to_package();

    assert_eq!(pkg.repo_name, "local");
    assert_eq!(pkg.pkg_name, "test");
    assert_eq!(pkg.version, "1.0");
    assert_eq!(pkg.pkg_family.as_deref(), Some("github.com.user.testrepo"));
    assert_eq!(pkg.download_url, url);
}

#[test]
fn test_detect_pkg_type() {
    assert_eq!(
        detect_pkg_type("app.AppImage"),
        Some("appimage".to_string())
    );
    assert_eq!(
        detect_pkg_type("app.FlatImage"),
        Some("flatimage".to_string())
    );
    assert_eq!(detect_pkg_type("app.tar.gz"), Some("archive".to_string()));
    assert_eq!(detect_pkg_type("app"), None);
}

#[test]
fn a_package_may_be_named_after_a_platform() {
    // The name runs until the version or the architecture, so a platform
    // word inside it is part of the name.
    let (name, ver) = parse_filename("windows-1.0-x86_64.AppImage");
    assert_eq!(name, "windows");
    assert_eq!(ver, "1.0");

    let (name, ver) = parse_filename("something_linux-1.0-x86_64.tar.gz");
    assert_eq!(name, "something_linux");
    assert_eq!(ver, "1.0");

    let (name, _) = parse_filename("linuxdeploy-x86_64.AppImage");
    assert_eq!(name, "linuxdeploy");

    // Past the version, the same words are decoration.
    let (name, ver) = parse_filename("tool-1.0-windows-x86_64.zip");
    assert_eq!(name, "tool");
    assert_eq!(ver, "1.0");
}

#[test]
fn test_parse_various_filenames() {
    let (name, ver) = parse_filename("myapp-2.0.1-linux-arm64.AppImage");
    assert_eq!(name, "myapp");
    assert_eq!(ver, "2.0.1");

    let (name, ver) = parse_filename("app-v2.0.0.AppImage");
    assert_eq!(name, "app");
    assert_eq!(ver, "2.0.0");

    let (name, ver) = parse_filename("myapp_1.2.3.AppImage");
    assert_eq!(name, "myapp");
    assert_eq!(ver, "1.2.3");

    // The platform words in an asset name are not a version, however much
    // the trailing digits of one look like it.
    let (name, ver) = parse_filename("eza_x86_64-unknown-linux-musl.tar.gz");
    assert_eq!(name, "eza");
    assert_eq!(ver, "unknown");

    let (name, ver) = parse_filename("ripgrep-15.2.0-x86_64-unknown-linux-musl.tar.gz");
    assert_eq!(name, "ripgrep");
    assert_eq!(ver, "15.2.0");

    let (name, ver) = parse_filename("simple.AppImage");
    assert_eq!(name, "simple");
    assert_eq!(ver, "unknown");
}

#[test]
fn a_hyphenated_name_keeps_its_version() {
    let (name, ver) = parse_filename("my-app-1.0-x86_64.tar.gz");
    assert_eq!(name, "my-app");
    assert_eq!(ver, "1.0");

    let (name, ver) = parse_filename("my-cool-app-v2.3.1.AppImage");
    assert_eq!(name, "my-cool-app");
    assert_eq!(ver, "2.3.1");

    let (name, ver) = parse_filename("tool_v1.2.AppImage");
    assert_eq!(name, "tool");
    assert_eq!(ver, "1.2");

    let (name, ver) = parse_filename("vim-vscode-0.9.AppImage");
    assert_eq!(name, "vim-vscode");
    assert_eq!(ver, "0.9");
}

#[test]
fn test_is_ghcr() {
    assert!(UrlPackage::is_ghcr("ghcr.io/org/repo:tag"));
    assert!(UrlPackage::is_ghcr("ghcr.io/org/repo@sha256:abc123"));
    assert!(UrlPackage::is_ghcr("ghcr.io/org/repo"));
    assert!(UrlPackage::is_ghcr("  GHCR.IO/org/repo:tag  "));
    assert!(!UrlPackage::is_ghcr("docker.io/org/repo:tag"));
    assert!(!UrlPackage::is_ghcr("https://ghcr.io/org/repo"));
    assert!(!UrlPackage::is_ghcr("org/repo:tag"));
}

#[test]
fn test_ghcr_with_tag() {
    let ghcr = "ghcr.io/pkgforge/soar:v0.8.1";
    let pkg = UrlPackage::from_ghcr(ghcr, None, None, None, None).unwrap();

    assert_eq!(pkg.pkg_name, "soar");
    assert_eq!(pkg.version, "0.8.1"); // 'v' prefix stripped
    assert_eq!(pkg.pkg_family.as_deref(), Some("pkgforge.soar"));
    assert!(pkg.is_ghcr);
}

#[test]
fn ghcr_prefix_is_case_insensitive() {
    let pkg =
        UrlPackage::from_ghcr("Ghcr.Io/pkgforge/soar:v0.8.1", None, None, None, None).unwrap();

    assert_eq!(pkg.url, "ghcr.io/pkgforge/soar:v0.8.1");
    assert_eq!(pkg.pkg_name, "soar");
    assert_eq!(pkg.pkg_family.as_deref(), Some("pkgforge.soar"));
    assert!(UrlPackage::is_ghcr("gHcR.iO/org/repo"));
    assert!(!UrlPackage::is_ghcr("ghcr.i"));
}

#[test]
fn test_ghcr_with_digest() {
    let ghcr = "ghcr.io/org/repo@sha256:deadbeef1234567890";
    let pkg = UrlPackage::from_ghcr(ghcr, None, None, None, None).unwrap();

    assert_eq!(pkg.pkg_name, "repo");
    assert_eq!(pkg.version, "sha256:deadbeef1234567890");
    assert_eq!(pkg.pkg_family.as_deref(), Some("org.repo"));
    assert!(pkg.is_ghcr);
}

#[test]
fn test_ghcr_without_tag() {
    let ghcr = "ghcr.io/org/package";
    let pkg = UrlPackage::from_ghcr(ghcr, None, None, None, None).unwrap();

    assert_eq!(pkg.pkg_name, "package");
    assert_eq!(pkg.version, "latest");
    assert_eq!(pkg.pkg_family.as_deref(), Some("org.package"));
    assert!(pkg.is_ghcr);
}

#[test]
fn test_ghcr_nested_package() {
    let ghcr = "ghcr.io/org/team/repo:1.0";
    let pkg = UrlPackage::from_ghcr(ghcr, None, None, None, None).unwrap();

    assert_eq!(pkg.pkg_name, "repo");
    assert_eq!(pkg.version, "1.0");
    assert_eq!(pkg.pkg_family.as_deref(), Some("org.team.repo"));
    assert!(pkg.is_ghcr);
}

#[test]
fn test_ghcr_with_overrides() {
    let ghcr = "ghcr.io/org/repo:v1.0";
    let pkg =
        UrlPackage::from_ghcr(ghcr, Some("myapp"), Some("2.0.0"), None, Some("custom-id")).unwrap();

    assert_eq!(pkg.pkg_name, "myapp");
    assert_eq!(pkg.version, "2.0.0");
    assert_eq!(pkg.pkg_id.as_deref(), Some("custom-id"));
    assert!(pkg.is_ghcr);
}

#[test]
fn test_ghcr_rejects_traversal_overrides() {
    let ghcr = "ghcr.io/org/repo:v1.0";

    assert!(UrlPackage::from_ghcr(ghcr, Some("../../evil"), None, None, None).is_err());
    assert!(UrlPackage::from_ghcr(ghcr, None, None, None, Some("../../evil")).is_err());
    assert!(UrlPackage::from_ghcr(ghcr, None, None, None, Some("/abs/evil")).is_err());
    assert!(UrlPackage::from_ghcr(ghcr, Some(".."), None, None, None).is_err());
}

#[test]
fn test_url_rejects_traversal_overrides() {
    let url = "https://github.com/user/repo/releases/download/v1.0/app";

    assert!(UrlPackage::from_url(url, Some("../../evil"), None, None, None).is_err());
    assert!(UrlPackage::from_url(url, None, None, None, Some("../../evil")).is_err());
    assert!(UrlPackage::from_url(url, None, None, None, Some("a/b")).is_err());
}

#[test]
fn test_ghcr_to_package() {
    let ghcr = "ghcr.io/pkgforge/soar:v0.8.1";
    let url_pkg = UrlPackage::from_ghcr(ghcr, None, None, None, None).unwrap();
    let pkg = url_pkg.to_package();

    assert_eq!(pkg.repo_name, "local");
    assert_eq!(pkg.pkg_name, "soar");
    assert_eq!(pkg.version, "0.8.1"); // 'v' prefix stripped
    assert_eq!(pkg.pkg_family.as_deref(), Some("pkgforge.soar"));
    assert_eq!(pkg.download_url, "");
    assert_eq!(
        pkg.ghcr_pkg,
        Some("ghcr.io/pkgforge/soar:v0.8.1".to_string())
    );
}

#[test]
fn only_the_path_names_a_package() {
    let package = |url| UrlPackage::from_url(url, None, None, None, None).unwrap();
    let alpha = package("https://cdn.example/download?file=/alpha/foo-1.0.AppImage#x/y");
    let beta = package("https://cdn.example/download?file=/beta/bar-2.0.AppImage");
    assert_eq!(alpha.pkg_name, "download");
    assert_ne!(alpha.pkg_family, beta.pkg_family);

    for url in [
        "https://cdn.example/download?file=/alpha/tool&token=abc/secret#asset",
        "https://example.com/files/tool-1.0.AppImage?token=secret.zip",
    ] {
        let pkg = package(url);
        assert!(!pkg.pkg_name.contains("secret"), "{url}");
        assert!(!pkg.pkg_family.unwrap().contains("secret"), "{url}");
    }
    assert_eq!(
        package("https://example.com/files/tool-1.0.AppImage?token=secret.zip").pkg_name,
        "tool"
    );
}

#[test]
fn an_ampersand_in_the_path_is_part_of_the_filename() {
    let pkg = UrlPackage::from_url(
        "https://example.com/files/&tool-1.0.AppImage",
        None,
        None,
        None,
        None,
    );
    assert!(pkg.is_ok());
}

#[test]
fn an_endpoint_ending_in_a_slash_is_named_after_its_last_directory() {
    let pkg = UrlPackage::from_url(
        "https://cdn.example/download/?file=/alpha/tool-1.0.AppImage",
        None,
        None,
        None,
        None,
    )
    .unwrap();
    assert_eq!(pkg.pkg_name, "download");
    assert!(UrlPackage::from_url("https://example.com/app/", None, None, None, None).is_err());
}
