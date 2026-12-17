use super::*;
use crate::{error::ConfigError, test_utils::with_env};

#[test]
fn test_default_config_creation() {
    let config = Config::default_config::<&str>(&[]);

    assert_eq!(config.default_profile, "default");
    assert!(config.profile.contains_key("default"));
    assert!(config.parallel.unwrap_or(false));
    assert_eq!(config.parallel_limit, Some(4));
    assert_eq!(config.search_limit, Some(20));
    assert_eq!(config.ghcr_concurrency, Some(8));
    assert_eq!(config.download_concurrency, Some(8));
    assert_eq!(config.cross_repo_updates, Some(false));
}

#[test]
fn test_default_config_with_selected_repos() {
    let config = Config::default_config(&["soarpkgs"]);

    assert!(!config.repositories.is_empty());
    assert!(config.repositories.iter().any(|r| r.name == "soarpkgs"));
}

#[test]
fn test_config_resolve_missing_default_profile() {
    let mut config = Config::default_config::<&str>(&[]);
    config.default_profile = "nonexistent".to_string();

    let result = config.resolve();
    assert!(matches!(result, Err(ConfigError::MissingDefaultProfile(_))));
}

fn repo_named(name: &str) -> Repository {
    Repository {
        name: name.to_string(),
        url: "https://example.com".to_string(),
        desktop_integration: None,
        pubkey: None,
        enabled: Some(true),
        signature_verification: None,
        sync_interval: None,
    }
}

#[test]
fn test_config_resolve_rejects_traversal_repo_name() {
    for name in ["..", "a/b", "/home/user/Documents", "", "."] {
        let mut config = Config::default_config::<&str>(&[]);
        config.repositories.push(repo_named(name));

        let result = config.resolve();
        assert!(
            matches!(result, Err(ConfigError::InvalidRepositoryName(_))),
            "name {name:?} should be rejected"
        );
    }
}

#[test]
fn test_config_resolve_accepts_normal_repo_name() {
    let mut config = Config::default_config::<&str>(&[]);
    config.repositories.push(repo_named("my-repo"));

    assert!(config.resolve().is_ok());
}

#[test]
fn test_config_resolve_reserved_repo_name() {
    let mut config = Config::default_config::<&str>(&[]);
    config.repositories.push(Repository {
        name: "local".to_string(),
        url: "https://example.com".to_string(),
        desktop_integration: None,
        pubkey: None,
        enabled: Some(true),
        signature_verification: None,
        sync_interval: None,
    });

    let result = config.resolve();
    assert!(matches!(result, Err(ConfigError::ReservedRepositoryName)));
}

#[test]
fn test_config_resolve_repo_opt_out_beats_global_verification() {
    let mut config = Config::default_config::<&str>(&[]);
    config.signature_verification = Some(true);
    let mut repo = repo_named("opted-out");
    repo.signature_verification = Some(false);
    config.repositories.push(repo);
    assert!(config.resolve().is_ok());

    let mut config = Config::default_config::<&str>(&[]);
    config.signature_verification = Some(true);
    config.repositories.push(repo_named("unsaid"));
    assert!(matches!(
        config.resolve(),
        Err(ConfigError::MissingPubkey(_))
    ));
}

#[test]
fn test_config_resolve_rejects_bad_sync_interval() {
    let mut config = Config::default_config::<&str>(&[]);
    config.sync_interval = Some("soon".into());
    assert!(matches!(
        config.resolve(),
        Err(ConfigError::InvalidSyncInterval(_))
    ));

    let mut config = Config::default_config::<&str>(&[]);
    let mut repo = repo_named("r");
    repo.sync_interval = Some("3 hours".into());
    config.repositories.push(repo);
    assert!(matches!(
        config.resolve(),
        Err(ConfigError::InvalidSyncInterval(_))
    ));

    for good in ["always", "never", "auto", "30m", "1d"] {
        let mut config = Config::default_config::<&str>(&[]);
        config.sync_interval = Some(good.into());
        assert!(config.resolve().is_ok(), "{good}");
    }
}

#[test]
fn test_config_resolve_rejects_zero_limits() {
    for field in [
        "parallel_limit",
        "ghcr_concurrency",
        "download_concurrency",
        "search_limit",
    ] {
        let mut config = Config::default_config::<&str>(&[]);
        match field {
            "parallel_limit" => config.parallel_limit = Some(0),
            "ghcr_concurrency" => config.ghcr_concurrency = Some(0),
            "download_concurrency" => config.download_concurrency = Some(0),
            _ => config.search_limit = Some(0),
        }
        assert!(
            matches!(config.resolve(), Err(ConfigError::ZeroLimit(f)) if f == field),
            "{field}"
        );
    }
}

#[test]
fn test_config_resolve_checks_forge_tokens() {
    for (host, var) in [
        ("https://git.example.com", "TOKEN"),
        ("git.example.com/org", "TOKEN"),
        ("", "TOKEN"),
        ("git.example.com", "NOT-A-VAR"),
        ("git.example.com", "1TOKEN"),
    ] {
        let mut config = Config::default_config::<&str>(&[]);
        config.forge_tokens = Some([(host.to_string(), var.to_string())].into());
        assert!(
            matches!(config.resolve(), Err(ConfigError::InvalidForgeToken { .. })),
            "{host:?} = {var:?}"
        );
    }

    let mut config = Config::default_config::<&str>(&[]);
    config.forge_tokens = Some(
        [
            ("git.example.com".to_string(), "GIT_TOKEN".to_string()),
            ("git.example.com:3000".to_string(), "_T2".to_string()),
        ]
        .into(),
    );
    assert!(config.resolve().is_ok());
}

#[test]
fn test_config_resolve_signature_verification_without_pubkey() {
    let mut config = Config::default_config::<&str>(&[]);
    config.repositories.push(Repository {
        name: "needs-key".to_string(),
        url: "https://example.com".to_string(),
        desktop_integration: None,
        pubkey: None,
        enabled: Some(true),
        signature_verification: Some(true),
        sync_interval: None,
    });

    let result = config.resolve();
    assert!(matches!(result, Err(ConfigError::MissingPubkey(_))));
}

#[test]
fn test_config_resolve_duplicate_repo() {
    let mut config = Config::default_config::<&str>(&[]);
    config.repositories.push(Repository {
        name: "duplicate".to_string(),
        url: "https://example.com".to_string(),
        desktop_integration: None,
        pubkey: None,
        enabled: Some(true),
        signature_verification: None,
        sync_interval: None,
    });
    config.repositories.push(Repository {
        name: "duplicate".to_string(),
        url: "https://example2.com".to_string(),
        desktop_integration: None,
        pubkey: None,
        enabled: Some(true),
        signature_verification: None,
        sync_interval: None,
    });

    let result = config.resolve();
    assert!(matches!(
        result,
        Err(ConfigError::DuplicateRepositoryName(_))
    ));
}

#[test]
// Still populated while the OCI path exists; see the field's deprecation.
#[allow(deprecated)]
fn test_config_resolve_sets_defaults() {
    let mut config = Config::default_config::<&str>(&[]);
    config.ghcr_concurrency = None;
    config.download_concurrency = None;
    config.search_limit = None;
    config.cross_repo_updates = None;
    config.install_patterns = None;

    config.resolve().unwrap();

    assert_eq!(config.ghcr_concurrency, Some(8));
    assert_eq!(config.download_concurrency, Some(8));
    assert_eq!(config.search_limit, Some(20));
    assert_eq!(config.cross_repo_updates, Some(false));
    assert!(config.install_patterns.is_some());
}

#[test]
fn test_get_profile() {
    let config = Config::default_config::<&str>(&[]);

    let profile = config.get_profile("default");
    assert!(profile.is_ok());

    let missing = config.get_profile("nonexistent");
    assert!(matches!(missing, Err(ConfigError::MissingProfile(_))));
}

#[test]
fn test_has_desktop_integration() {
    let mut config = Config::default_config::<&str>(&[]);

    config.desktop_integration = Some(true);
    assert!(config.has_desktop_integration("any_repo"));

    config.desktop_integration = Some(false);
    assert!(!config.has_desktop_integration("any_repo"));

    config.desktop_integration = None;
    config.repositories.push(Repository {
        name: "test_repo".to_string(),
        url: "https://example.com".to_string(),
        desktop_integration: Some(true),
        pubkey: None,
        enabled: Some(true),
        signature_verification: None,
        sync_interval: None,
    });
    assert!(config.has_desktop_integration("test_repo"));
}

#[test]
fn test_get_desktop_path() {
    let config = Config::default_config::<&str>(&[]);

    let desktop = config.get_desktop_path().unwrap();
    assert!(desktop.ends_with("applications"));

    let mut config = Config::default_config::<&str>(&[]);
    config.desktop_path = Some("/custom/desktop/path".to_string());
    let desktop = config.get_desktop_path().unwrap();
    assert_eq!(desktop, PathBuf::from("/custom/desktop/path"));
}

#[test]
fn test_config_path_env_override() {
    with_env(vec![("SOAR_BIN", "/custom/bin")], || {
        let config = Config::default_config::<&str>(&[]);
        let bin_path = config.get_bin_path().unwrap();
        assert_eq!(bin_path, PathBuf::from("/custom/bin"));
    });
}

#[test]
fn initial_settings_paths_keep_each_modes_override_literal_until_selection() {
    let vars = vec![
        ("SOAR_CONFIG", "$HOME/user.stav"),
        ("SOAR_SYSTEM_CONFIG", "${SOAR_ROOT}/machine.stav"),
    ];
    with_env(vars, || {
        assert_eq!(initial_settings_path(false), Path::new("$HOME/user.stav"));
        assert_eq!(
            initial_settings_path(true),
            Path::new("${SOAR_ROOT}/machine.stav")
        );
    });
}

#[test]
fn a_user_path_variable_does_not_reach_the_system_tree() {
    let vars = vec![("SOAR_BIN", "/custom/bin"), ("SOAR_ROOT", "/custom/root")];
    with_env(vars, || {
        let config = Config::default_config_for_mode::<&str>(&[], true);
        assert_eq!(config.get_bin_path().unwrap(), system_root().join("bin"));
        assert_eq!(
            config.default_profile().unwrap().root_path,
            system_root().display().to_string()
        );
    });
}

#[test]
fn the_system_variables_override_the_system_tree() {
    let vars = vec![
        ("SOAR_SYSTEM_ROOT", "/srv/soar"),
        ("SOAR_SYSTEM_BIN", "/usr/local/bin"),
    ];
    with_env(vars, || {
        let config = Config::default_config_for_mode::<&str>(&[], true);
        assert_eq!(
            config.get_bin_path().unwrap(),
            PathBuf::from("/usr/local/bin")
        );
        assert_eq!(config.get_db_path().unwrap(), PathBuf::from("/srv/soar/db"));
    });
}

/// Covers the profile fall-through: a config that declares only a root
/// leaves every path to `Profile`, which is where the mode used to come
/// from the global flag rather than the config.
#[test]
fn a_system_config_resolves_its_profile_root_without_the_user_environment() {
    let dir = std::env::temp_dir().join(format!("soar-cfg-{}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    let path = dir.join("config.toml");
    fs::write(
            &path,
            "default_profile = \"default\"\nrepositories = []\n\n[profile.default]\nroot_path = \"/srv/soar\"\n",
        )
        .unwrap();

    with_env(vec![("SOAR_ROOT", "/home/me/leak")], || {
        let config = Config::new_for_mode(&path, true).unwrap();
        assert_eq!(config.get_db_path().unwrap(), PathBuf::from("/srv/soar/db"));
        assert_eq!(
            config.get_bin_path().unwrap(),
            PathBuf::from("/srv/soar/bin")
        );
        assert_eq!(
            config.get_packages_path(None).unwrap(),
            PathBuf::from("/srv/soar/packages")
        );
    });

    with_env(vec![("SOAR_SYSTEM_ROOT", "/srv/other")], || {
        let config = Config::new_for_mode(&path, true).unwrap();
        assert_eq!(
            config.get_db_path().unwrap(),
            PathBuf::from("/srv/other/db")
        );
    });

    with_env(vec![("SOAR_ROOT", "/home/me/mine")], || {
        let config = Config::new_for_mode(&path, false).unwrap();
        assert_eq!(
            config.get_db_path().unwrap(),
            PathBuf::from("/home/me/mine/db")
        );
    });

    fs::remove_dir_all(&dir).ok();
}

#[test]
fn a_soar_reference_inside_a_config_value_follows_the_mode() {
    let vars = vec![
        ("SOAR_ROOT", "/home/me/leak"),
        ("SOAR_SYSTEM_ROOT", "/srv/soar"),
    ];
    with_env(vars, || {
        let mut system = Config::default_config_for_mode::<&str>(&[], true);
        system.db_path = Some("$SOAR_ROOT/db".to_string());
        assert_eq!(system.get_db_path().unwrap(), PathBuf::from("/srv/soar/db"));

        let mut user = Config::default_config_for_mode::<&str>(&[], false);
        user.db_path = Some("$SOAR_ROOT/db".to_string());
        assert_eq!(
            user.get_db_path().unwrap(),
            PathBuf::from("/home/me/leak/db")
        );
    });
}

#[test]
fn sandbox_grants_follow_the_mode_and_do_not_drop_empty_components() {
    let vars = vec![
        ("SOAR_TEST_GRANT", ""),
        ("SOAR_SYSTEM_TEST_GRANT", "/srv/files"),
    ];
    with_env(vars, || {
        for path in ["$SOAR_TEST_GRANT/", "${SOAR_TEST_GRANT}/"] {
            assert_eq!(
                resolve_sandbox_path(path, true).unwrap(),
                Path::new("/srv/files")
            );
            assert!(matches!(
                resolve_sandbox_path(path, false),
                Err(soar_utils::error::PathError::Empty)
            ));
        }
        assert_eq!(
            resolve_sandbox_path("$SOAR_SYSTEM_TEST_GRANT", true).unwrap(),
            Path::new("/srv/files")
        );
    });
}

#[test]
fn the_system_variables_do_not_reach_the_user_tree() {
    with_env(vec![("SOAR_SYSTEM_BIN", "/usr/local/bin")], || {
        let config = Config::default_config_for_mode::<&str>(&[], false);
        assert_ne!(
            config.get_bin_path().unwrap(),
            PathBuf::from("/usr/local/bin")
        );
    });
}

#[test]
fn local_installs_get_desktop_integration_unless_the_global_setting_is_off() {
    let mut config = Config::default_config::<&str>(&[]);
    config.desktop_integration = None;
    assert!(config.has_desktop_integration("local"));

    config.desktop_integration = Some(false);
    assert!(!config.has_desktop_integration("local"));
}
