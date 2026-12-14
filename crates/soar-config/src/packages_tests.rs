use super::*;

#[test]
fn a_path_error_is_not_a_missing_packages_file() {
    let dir = tempfile::tempdir().unwrap();
    for name in ["packages.stav", "packages.toml"] {
        let file = dir.path().join(name);
        let path = Some(file.to_str().unwrap());
        let update = || PackagesConfig::update_package("hello", None, Some("1"), path);
        assert!(matches!(
            PackagesConfig::load(path),
            Err(ConfigError::PackagesConfigNotFound(_))
        ));
        assert!(matches!(
            update(),
            Err(ConfigError::PackagesConfigNotFound(_))
        ));

        // A symlink loop makes the lookup fail even when running as root.
        std::os::unix::fs::symlink(name, &file).unwrap();
        assert!(matches!(
            PackagesConfig::load(path),
            Err(ConfigError::IoError(_))
        ));
        assert!(matches!(update(), Err(ConfigError::IoError(_))));
    }
}

#[test]
fn forgejo_declares_the_same_source_as_gitea() {
    let config: PackagesConfig = toml::from_str(
        r#"
[packages.tool]
forgejo = "https://git.example.com/owner/repo"
asset_pattern = "*.AppImage"

[packages.other]
gitea = "https://git.example.com/owner/other"
asset_pattern = "*.AppImage"

[packages.cb]
codeberg = "owner/repo"
asset_pattern = "*.AppImage"
"#,
    )
    .unwrap();

    let resolved = config.resolved_packages();
    let pkg = |name: &str| {
        resolved
            .iter()
            .find(|pkg| pkg.name == name)
            .unwrap_or_else(|| panic!("{name} missing"))
    };
    assert_eq!(
        pkg("tool").gitea.as_deref(),
        Some("https://git.example.com/owner/repo")
    );
    assert_eq!(
        pkg("other").gitea.as_deref(),
        Some("https://git.example.com/owner/other")
    );
    assert_eq!(pkg("cb").codeberg.as_deref(), Some("owner/repo"));
    // A forge package takes the version its releases report, so it is not
    // pinned by declaring one.
    assert!(!pkg("tool").pinned);
    assert!(resolved.iter().all(|pkg| pkg.has_forge_source()));
}

#[test]
fn a_package_is_system_wide_only_where_it_says_so() {
    let config: PackagesConfig = toml::from_str(
        r#"
[defaults]
profile = "default"

[packages]
fd = "*"

[packages.ripgrep]
version = "*"
system = true
"#,
    )
    .unwrap();

    let resolved = config.resolved_packages();
    let system_wide = |name: &str| {
        resolved
            .iter()
            .find(|pkg| pkg.name == name)
            .unwrap_or_else(|| panic!("{name} missing"))
            .system
    };
    assert!(system_wide("ripgrep"));
    assert!(!system_wide("fd"));
}

#[test]
fn a_default_makes_every_package_system_wide() {
    let config: PackagesConfig = toml::from_str(
        r#"
[defaults]
system = true

[packages]
fd = "*"

[packages.ripgrep]
version = "*"

[packages.bat]
version = "*"
system = false
"#,
    )
    .unwrap();

    let resolved = config.resolved_packages();
    let system_wide = |name: &str| {
        resolved
            .iter()
            .find(|pkg| pkg.name == name)
            .unwrap_or_else(|| panic!("{name} missing"))
            .system
    };
    // The simple form takes the default too.
    assert!(system_wide("fd"));
    assert!(system_wide("ripgrep"));
    // An explicit `false` overrides it.
    assert!(!system_wide("bat"));
}

#[test]
fn test_simple_package_spec() {
    let toml_str = r#"
[packages]
curl = "*"
jq = "1.8.1"
"#;
    let config: PackagesConfig = toml::from_str(toml_str).unwrap();
    assert_eq!(config.packages.len(), 2);

    let resolved = config.resolved_packages();
    let curl = resolved.iter().find(|p| p.name == "curl").unwrap();
    let jq = resolved.iter().find(|p| p.name == "jq").unwrap();

    assert_eq!(curl.version, None);
    assert_eq!(jq.version, Some("1.8.1".to_string()));
}

#[test]
fn test_detailed_package_spec() {
    let toml_str = r#"
[packages]
neovim = { family = "neovim", repo = "soarpkgs", pinned = true }
"#;
    let config: PackagesConfig = toml::from_str(toml_str).unwrap();
    let resolved = config.resolved_packages();

    assert_eq!(resolved[0].name, "neovim");
    assert_eq!(resolved[0].family, Some("neovim".to_string()));
    assert_eq!(resolved[0].repo, Some("soarpkgs".to_string()));
    assert!(resolved[0].pinned);
}

// Still read while the field exists, so it stays covered.
#[allow(deprecated)]
#[test]
fn deprecated_pkg_id_is_still_accepted() {
    let toml_str = r#"
[packages]
neovim = { pkg_id = "neovim-appimage", repo = "soarpkgs" }
"#;
    let config: PackagesConfig = toml::from_str(toml_str).unwrap();
    let resolved = config.resolved_packages();

    assert_eq!(resolved[0].pkg_id, Some("neovim-appimage".to_string()));
    assert_eq!(resolved[0].family, None);
}

#[test]
fn test_defaults_applied() {
    let toml_str = r#"
[defaults]
profile = "work"
binary_only = true

[packages]
curl = "*"
"#;
    let config: PackagesConfig = toml::from_str(toml_str).unwrap();
    let resolved = config.resolved_packages();

    assert_eq!(resolved[0].profile, Some("work".to_string()));
    assert!(resolved[0].binary_only);
}

#[test]
fn test_package_override_defaults() {
    let toml_str = r#"
[defaults]
profile = "default"

[packages]
special = { profile = "isolated" }
"#;
    let config: PackagesConfig = toml::from_str(toml_str).unwrap();
    let resolved = config.resolved_packages();

    assert_eq!(resolved[0].profile, Some("isolated".to_string()));
}

#[test]
fn test_bsum_pin_resolved() {
    let toml_str = r#"
[packages]
myapp = { url = "https://example.com/myapp-1.0.AppImage", bsum = "abc123" }
nopin = { url = "https://example.com/nopin-1.0.AppImage" }
"#;
    let config: PackagesConfig = toml::from_str(toml_str).unwrap();
    let resolved = config.resolved_packages();

    let myapp = resolved.iter().find(|p| p.name == "myapp").unwrap();
    let nopin = resolved.iter().find(|p| p.name == "nopin").unwrap();

    assert_eq!(myapp.bsum, Some("abc123".to_string()));
    assert_eq!(nopin.bsum, None);
}

#[test]
fn test_bsum_none_for_simple_spec() {
    let toml_str = r#"
[packages]
curl = "*"
"#;
    let config: PackagesConfig = toml::from_str(toml_str).unwrap();
    let resolved = config.resolved_packages();
    assert_eq!(resolved[0].bsum, None);
}

#[test]
fn test_portable_config() {
    let toml_str = r#"
[packages]
firefox = { portable = { home = "~/.firefox-home", config = "~/.firefox-config" } }
"#;
    let config: PackagesConfig = toml::from_str(toml_str).unwrap();
    let resolved = config.resolved_packages();

    let portable = resolved[0].portable.as_ref().unwrap();
    assert_eq!(portable.home, Some("~/.firefox-home".to_string()));
    assert_eq!(portable.config, Some("~/.firefox-config".to_string()));
}
