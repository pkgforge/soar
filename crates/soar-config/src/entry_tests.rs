use std::fs;

use tempfile::TempDir;

use super::*;
use crate::{
    config::Config,
    packages_stav,
    test_utils::{EnvVar, in_config_dir, with_env},
};

#[test]
fn without_files_every_setting_has_its_default() {
    in_config_dir(|dir| {
        assert_eq!(
            settings_file().unwrap(),
            SettingsFile::Default(dir.join(FILE_NAME))
        );
        assert_eq!(packages_file().unwrap(), dir.join(FILE_NAME));
    });
}

#[test]
fn a_config_toml_is_read_while_the_entry_declares_no_settings() {
    in_config_dir(|dir| {
        fs::write(dir.join(FILE_NAME), "packages = [jq]\n").unwrap();
        fs::write(dir.join("config.toml"), "").unwrap();

        assert_eq!(
            settings_file().unwrap(),
            SettingsFile::Toml(dir.join("config.toml"))
        );
        assert_eq!(packages_file().unwrap(), dir.join(FILE_NAME));
    });
}

#[test]
fn settings_in_both_files_are_an_error() {
    in_config_dir(|dir| {
        fs::write(
            dir.join(FILE_NAME),
            "repository soarpkgs { enabled = false }\n",
        )
        .unwrap();
        fs::write(dir.join("config.toml"), "").unwrap();

        let err = settings_file().unwrap_err();

        assert!(matches!(
            err,
            ConfigError::BothConfigs {
                what: "settings",
                ..
            }
        ));
    });
}

#[test]
fn a_packages_toml_is_read_while_the_entry_declares_no_packages() {
    in_config_dir(|dir| {
        fs::write(dir.join(FILE_NAME), "settings { parallel = 2 }\n").unwrap();
        fs::write(dir.join("packages.toml"), "").unwrap();

        assert_eq!(packages_file().unwrap(), dir.join("packages.toml"));
        assert_eq!(
            settings_file().unwrap(),
            SettingsFile::Stav(dir.join(FILE_NAME))
        );
    });
}

#[test]
fn packages_in_both_files_are_an_error() {
    in_config_dir(|dir| {
        fs::write(dir.join(FILE_NAME), "packages = []\n").unwrap();
        fs::write(dir.join("packages.toml"), "").unwrap();

        let err = packages_file().unwrap_err();

        assert!(matches!(
            err,
            ConfigError::BothConfigs {
                what: "packages",
                ..
            }
        ));
    });
}

#[test]
fn a_configured_toml_file_is_read_as_toml() {
    in_config_dir(|dir| {
        let toml = dir.join("custom.toml");
        fs::write(&toml, "").unwrap();
        *CONFIG_PATH.write().unwrap() = toml.clone();

        assert_eq!(settings_file().unwrap(), SettingsFile::Toml(toml));
        assert_eq!(path(), dir.join(FILE_NAME));
    });
}

#[test]
fn a_toml_file_elsewhere_does_not_move_the_packages() {
    in_config_dir(|dir| {
        let elsewhere = dir.parent().unwrap().join("custom.toml");
        *CONFIG_PATH.write().unwrap() = elsewhere.clone();

        assert_eq!(settings_file().unwrap(), SettingsFile::Default(elsewhere));
        assert_eq!(packages_file().unwrap(), dir.join(FILE_NAME));
    });
}

#[test]
fn file_selection_expands_overrides_once_and_honours_precedence() {
    in_config_dir(|dir| {
        let base = dir.join("$literal");
        let _base = EnvVar::set("SOAR_TEST_ENTRY", &base);
        let _settings = EnvVar::set("SOAR_CONFIG", "$SOAR_TEST_ENTRY/user.stav");
        select_settings_file(None).unwrap();
        assert_eq!(path(), base.join("user.stav"));
        assert_eq!(packages_file().unwrap(), base.join("user.stav"));
        select_settings_file(Some("${SOAR_TEST_ENTRY}/explicit.stav")).unwrap();
        assert_eq!(
            settings_file().unwrap(),
            SettingsFile::Default(base.join("explicit.stav"))
        );

        let _packages = EnvVar::set("SOAR_PACKAGES_CONFIG", "${SOAR_TEST_ENTRY}/pkgs.stav");
        assert_eq!(packages_file().unwrap(), base.join("pkgs.stav"));
        crate::packages::generate_default_packages_config().unwrap();
        assert!(base.join("pkgs.stav").is_file());
    });
}

#[test]
fn file_overrides_do_not_select_a_neighbour_with_a_trimmed_name() {
    in_config_dir(|dir| {
        let user = dir.join("user$literal");
        let machine = dir.join("system$literal");
        for base in [&user, &machine] {
            fs::create_dir(base).unwrap();
            fs::write(base.join("chosen.toml "), "[packages]\njq = \"*\"\n").unwrap();
            fs::write(base.join("chosen.toml"), "[packages]\n").unwrap();
        }

        let _user = EnvVar::set("SOAR_TEST_ENTRY", &user);
        let _system = EnvVar::set("SOAR_SYSTEM_TEST_ENTRY", &machine);
        let _config = EnvVar::set("SOAR_CONFIG", "$SOAR_TEST_ENTRY/chosen.toml ");
        let _packages = EnvVar::set("SOAR_PACKAGES_CONFIG", "${SOAR_TEST_ENTRY}/chosen.toml ");
        let _system_config = EnvVar::set("SOAR_SYSTEM_CONFIG", "${SOAR_TEST_ENTRY}/chosen.toml ");
        let _system_packages = EnvVar::set(
            "SOAR_SYSTEM_PACKAGES_CONFIG",
            "$SOAR_TEST_ENTRY/chosen.toml ",
        );

        select_settings_file(None).unwrap();
        assert_eq!(
            settings_file().unwrap(),
            SettingsFile::Toml(user.join("chosen.toml "))
        );
        assert!(
            crate::packages::PackagesConfig::load(None)
                .unwrap()
                .packages
                .contains_key("jq")
        );
        assert_eq!(
            file_override("CONFIG", true).unwrap(),
            Some(machine.join("chosen.toml "))
        );
        assert_eq!(
            machine_packages_file().unwrap(),
            Some(machine.join("chosen.toml "))
        );

        select_settings_file(Some(" $SOAR_TEST_ENTRY/chosen.toml ")).unwrap();
        assert_eq!(
            settings_file().unwrap(),
            SettingsFile::Toml(user.join("chosen.toml"))
        );
    });
}

#[test]
fn an_invalid_file_override_does_not_select_a_default() {
    in_config_dir(|dir| {
        let _settings = EnvVar::set("SOAR_CONFIG", "${SOAR_TEST_UNCLOSED");
        assert!(select_settings_file(None).is_err());
        let _base = EnvVar::set("SOAR_TEST_ENTRY", dir);
        select_settings_file(Some("$SOAR_TEST_ENTRY/other.stav")).unwrap();
        assert_eq!(path(), dir.join("other.stav"));

        let _packages = EnvVar::set("SOAR_PACKAGES_CONFIG", "$SOAR_TEST_ENTRY_UNSET/p.stav");
        assert!(packages_file().is_err());
        assert!(crate::packages::generate_default_packages_config().is_err());
        assert!(!path().exists());
    });
}

#[test]
fn machine_entry_and_packages_overrides_expand_only_system_references() {
    in_config_dir(|dir| {
        let machine = dir.join("machine");
        fs::create_dir(&machine).unwrap();
        let settings = machine.join(FILE_NAME);
        let packages = machine.join("packages.stav");
        fs::write(&settings, "packages = [jq]\n").unwrap();
        fs::write(&packages, "packages = [bat]\n").unwrap();
        let _user = EnvVar::set("SOAR_TEST_ENTRY", dir);
        let _system = EnvVar::set("SOAR_SYSTEM_TEST_ENTRY", &machine);
        let _config = EnvVar::set("SOAR_SYSTEM_CONFIG", "$SOAR_TEST_ENTRY/soar.stav");
        assert_eq!(machine_packages_file().unwrap(), Some(settings));
        let _packages = EnvVar::set(
            "SOAR_SYSTEM_PACKAGES_CONFIG",
            "${SOAR_TEST_ENTRY}/packages.stav",
        );
        assert_eq!(machine_packages_file().unwrap(), Some(packages));
    });
}

#[test]
fn the_machine_file_does_not_follow_the_configured_path() {
    in_config_dir(|dir| {
        let machine = TempDir::new().unwrap();
        let file = machine.path().join(FILE_NAME);
        fs::write(&file, "packages = [jq]\n").unwrap();
        let _system = EnvVar::set("SOAR_SYSTEM_CONFIG", &file);
        *CONFIG_PATH.write().unwrap() = dir.join(FILE_NAME);

        assert_eq!(machine_packages_file().unwrap(), Some(file));
    });
}

#[test]
fn a_machine_file_that_an_override_names_must_exist() {
    in_config_dir(|dir| {
        let _system = EnvVar::set("SOAR_SYSTEM_PACKAGES_CONFIG", dir.join("gone.toml"));

        assert!(machine_packages_file().is_err());
    });
}

#[test]
fn the_template_is_not_written_beside_a_toml_file_an_override_hides() {
    in_config_dir(|dir| {
        fs::write(dir.join("packages.toml"), "[packages]\njq = \"*\"\n").unwrap();
        let _packages = EnvVar::set("SOAR_PACKAGES_CONFIG", dir.join("other.stav"));

        let err = generate(&dir.join(FILE_NAME), &[]).unwrap_err();

        assert!(err.to_string().contains("packages.toml"), "{err}");
        assert!(!dir.join(FILE_NAME).exists());
    });
}

#[test]
fn the_template_does_not_overwrite_a_file() {
    in_config_dir(|dir| {
        fs::write(dir.join("packages.toml"), "").unwrap();

        let err = generate(&dir.join(FILE_NAME), &[]).unwrap_err();

        assert!(err.to_string().contains("soar config --migrate"));
        assert!(!dir.join(FILE_NAME).exists());
    });
}

/// The template with its commented `settings` block written out.
fn template_with_settings() -> String {
    let mut inside = false;
    TEMPLATE
        .lines()
        .map(|line| {
            inside |= line == "# settings {";
            let out = if inside {
                line.strip_prefix("# ")
                    .unwrap_or(line.trim_start_matches('#'))
            } else {
                line
            };
            inside &= line != "# }";
            format!("{out}\n")
        })
        .collect()
}

#[test]
fn the_template_documents_the_defaults() {
    let dir = TempDir::new().unwrap();
    let plain = dir.path().join("plain.stav");
    let written = dir.path().join("written.stav");
    fs::write(&plain, TEMPLATE).unwrap();
    fs::write(&written, template_with_settings()).unwrap();
    assert!(template_with_settings().contains("\nsettings {\n"));

    let load = |path: &Path| {
        let mut config = crate::config_stav::load(path, false).unwrap();
        config.resolve().unwrap();
        config
    };
    let (plain_config, written_config) = (load(&plain), load(&written));

    assert_eq!(plain_config.parallel_limit, written_config.parallel_limit);
    assert_eq!(
        plain_config.download_concurrency,
        written_config.download_concurrency
    );
    assert_eq!(
        plain_config.ghcr_concurrency,
        written_config.ghcr_concurrency
    );
    assert_eq!(plain_config.search_limit, written_config.search_limit);
    assert_eq!(
        plain_config.repositories[0].sync_interval,
        written_config.repositories[0].sync_interval
    );
    assert_eq!(
        plain_config.display().progress_style(),
        written_config.display().progress_style()
    );
    let defaults: Config = Config::default_config::<&str>(&[]);
    assert_eq!(plain_config.parallel_limit, defaults.parallel_limit);
    assert_eq!(plain_config.search_limit, defaults.search_limit);

    let packages = packages_stav::load(&plain).unwrap();
    assert!(packages.packages.is_empty());
    assert!(packages.defaults.is_none());
}

#[test]
fn the_template_shows_the_default_bin_directory() {
    let home = TempDir::new().unwrap();
    let data = home.path().join(".local/share");
    let root = data.join("soar");
    with_env(
        vec![
            ("HOME", home.path().to_str().unwrap()),
            ("XDG_DATA_HOME", data.to_str().unwrap()),
            ("SOAR_ROOT", root.to_str().unwrap()),
        ],
        || {
            let written = home.path().join("written.stav");
            fs::write(&written, template_with_settings()).unwrap();
            let mut config = crate::config_stav::load(&written, false).unwrap();
            config.resolve().unwrap();

            let bin_override = std::env::var("SOAR_BIN").ok();
            // SAFETY: test-only, and `with_env` holds `ENV_LOCK`.
            unsafe { std::env::remove_var("SOAR_BIN") };
            let template_bin = config.get_bin_path().unwrap();
            let default_bin = Config::default_config::<&str>(&[]).get_bin_path().unwrap();
            if let Some(value) = bin_override {
                unsafe { std::env::set_var("SOAR_BIN", value) };
            }
            assert_eq!(template_bin, default_bin);
        },
    );
}

#[test]
fn a_bare_at_sign_is_not_a_version() {
    assert!(package_word("jq@").is_err());
    assert!(package_word("jq@*").is_err());
    assert!(package_word("Not A Name").is_err());
    assert_eq!(package_word("jq@1.7").unwrap(), "jq@1.7");
}
