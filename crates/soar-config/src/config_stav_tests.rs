use std::fs;

use tempfile::TempDir;

use super::*;
use crate::repository::SOARPKGS_PUBKEY;

fn settings(source: &str) -> Result<Config> {
    let dir = TempDir::new().unwrap();
    let entry = dir.path().join("soar.stav");
    fs::write(&entry, source).unwrap();
    let mut config = load(&entry, false)?;
    config.resolve()?;
    Ok(config)
}

fn repo<'a>(config: &'a Config, name: &str) -> &'a Repository {
    config
        .repositories
        .iter()
        .find(|repo| repo.name == name)
        .unwrap_or_else(|| panic!("no repository {name}"))
}

#[test]
fn an_entry_without_settings_has_the_defaults() {
    let config = settings("packages = [jq]\n").unwrap();

    assert_eq!(config.default_profile, "default");
    assert_eq!(
        config.profile["default"].root_path,
        resolve_soar_root(false)
    );
    assert_eq!(config.parallel_limit, Some(4));
    assert_eq!(config.download_concurrency, Some(8));
    assert_eq!(config.search_limit, Some(20));
    let soarpkgs = repo(&config, "soarpkgs");
    assert!(soarpkgs.url.contains(&platform()));
    assert_eq!(soarpkgs.pubkey.as_deref(), Some(SOARPKGS_PUBKEY));
    assert_eq!(soarpkgs.desktop_integration, Some(true));
    assert_eq!(soarpkgs.sync_interval.as_deref(), Some("3h"));
}

#[test]
fn settings_map_onto_the_configuration() {
    let config = settings(
        r#"
settings {
  parallel         = 2
  connections      = 3
  ghcr_connections = 5
  search_limit     = 7
  completions      = [zsh]
  paths {
    bin = "~/bin"
    db  = "/var/db"
  }
  display {
    progress = minimal
    icons    = false
  }
  forge_tokens = { "git.example.com" = "GITEA_TOKEN" }
}
"#,
    )
    .unwrap();

    assert_eq!(config.parallel_limit, Some(2));
    assert_eq!(config.download_concurrency, Some(3));
    assert_eq!(config.ghcr_concurrency, Some(5));
    assert_eq!(config.search_limit, Some(7));
    assert_eq!(config.completions, Some(vec!["zsh".to_owned()]));
    assert_eq!(config.bin_path.as_deref(), Some("~/bin"));
    assert_eq!(config.db_path.as_deref(), Some("/var/db"));
    assert!(config.cache_path.is_none());
    let display = config.display();
    assert_eq!(display.progress_style(), ProgressStyle::Minimal);
    assert_eq!(display.icons, Some(false));
    assert_eq!(display.spinners, Some(true));
    assert_eq!(
        config.forge_tokens.unwrap()["git.example.com"],
        "GITEA_TOKEN"
    );
}

#[test]
fn stav_paths_stay_literal_until_resolved_in_their_own_mode() {
    const PROBE: &str = "SOAR_TEST_STAV_PATHS";
    if std::env::var_os(PROBE).is_none() {
        let status = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "config_stav::tests::stav_paths_stay_literal_until_resolved_in_their_own_mode",
            ])
            .env(PROBE, "1")
            .env_remove("SOAR_PORTABLE_DIRS")
            .env_remove("SOAR_SYSTEM_PORTABLE_DIRS")
            .env("SOAR_STAV_DIR", "/user/$literal")
            .env("SOAR_SYSTEM_STAV_DIR", "/system/$literal")
            .status()
            .unwrap();
        assert!(status.success());
        return;
    }

    let dir = TempDir::new().unwrap();
    let entry = dir.path().join("soar.stav");
    fs::write(
        &entry,
        r#"
settings {
  paths {
    portable = "$SOAR_STAV_DIR/data"
  }
}
profile work {
  packages = "${SOAR_STAV_DIR}/pkgs"
}
"#,
    )
    .unwrap();
    for (mode, base) in [(false, "/user/$literal"), (true, "/system/$literal")] {
        let config = Config::new_for_mode(&entry, mode).unwrap();
        let profile = config.get_profile("work").unwrap();
        assert_eq!(config.portable_dirs.as_deref(), Some("$SOAR_STAV_DIR/data"));
        assert_eq!(
            profile.packages_path.as_deref(),
            Some("${SOAR_STAV_DIR}/pkgs")
        );
        assert_eq!(
            config.get_portable_dirs().unwrap(),
            Path::new(base).join("data")
        );
        assert_eq!(
            profile.get_packages_path(mode).unwrap(),
            Path::new(base).join("pkgs")
        );
    }
}

#[test]
fn a_repository_keeps_soarpkgs_unless_it_is_turned_off() {
    let config = settings("repository extra {\n  url = \"https://example.com/m\"\n}\n").unwrap();
    assert_eq!(repo(&config, "soarpkgs").enabled, Some(true));
    assert_eq!(repo(&config, "extra").url, "https://example.com/m");

    let config = settings("repository soarpkgs {\n  enabled = false\n}\n").unwrap();
    assert_eq!(repo(&config, "soarpkgs").enabled, Some(false));
}

#[test]
fn a_repository_setting_wins_over_the_general_one() {
    let config = settings(
        r#"
settings {
  sync_interval       = "1h"
  desktop_integration = false
  verify_signatures   = false
}
repository extra {
  url                 = "https://example.com/m"
  sync_interval       = "never"
  desktop_integration = true
  verify_signatures   = true
  pubkey              = "RWQkey"
}
"#,
    )
    .unwrap();

    let soarpkgs = repo(&config, "soarpkgs");
    assert_eq!(soarpkgs.sync_interval.as_deref(), Some("1h"));
    assert_eq!(soarpkgs.desktop_integration, Some(false));
    assert_eq!(soarpkgs.signature_verification, Some(false));
    let extra = repo(&config, "extra");
    assert_eq!(extra.sync_interval.as_deref(), Some("never"));
    assert_eq!(extra.desktop_integration, Some(true));
    assert_eq!(extra.signature_verification, Some(true));
    assert!(config.sync_interval.is_none() && config.desktop_integration.is_none());
}

#[test]
fn the_general_desktop_setting_reaches_url_and_local_installs() {
    let config = settings("settings {\n  desktop_integration = false\n}\n").unwrap();
    assert!(!config.has_desktop_integration("local"));

    let config = settings("packages = [jq]\n").unwrap();
    assert!(config.has_desktop_integration("local"));
}

#[test]
fn a_repository_that_is_not_built_in_needs_a_url() {
    let err = settings("repository extra {}\n").err().unwrap();

    assert!(err.to_string().contains("`extra` needs a `url`"));
}

#[test]
fn a_profile_installs_under_the_soar_root_unless_it_names_its_own() {
    let config = settings(
        "settings {\n  profile = \"work\"\n}\nprofile work {\n  packages = \"~/pkgs\"\n}\nprofile \
         other {\n  root = \"/srv/soar\"\n}\n",
    )
    .unwrap();

    assert_eq!(config.default_profile, "work");
    assert_eq!(config.profile["work"].root_path, resolve_soar_root(false));
    assert_eq!(
        config.profile["work"].packages_path.as_deref(),
        Some("~/pkgs")
    );
    assert_eq!(config.profile["other"].root_path, "/srv/soar");
    assert!(config.profile.contains_key("default"));
}

#[test]
fn a_profile_that_is_not_declared_cannot_be_the_default() {
    let err = settings("settings {\n  profile = \"work\"\n}\n")
        .err()
        .unwrap();

    assert!(matches!(err, ConfigError::MissingDefaultProfile(name) if name == "work"));
}

#[test]
fn settings_can_depend_on_the_architecture() {
    let expected = |on_aarch64, otherwise| {
        Some(if std::env::consts::ARCH == "aarch64" {
            on_aarch64
        } else {
            otherwise
        })
    };

    let config = settings(
        "settings {\n  parallel = match self.arch {\n    aarch64 => 1\n    _ => 2\n  }\n}\n",
    )
    .ok()
    .unwrap();
    assert_eq!(config.parallel_limit, expected(1, 2));

    let config = settings(
        "import \"soar/host\" as host\n\nif host.arch == aarch64 {\n  settings { parallel = 3 \
         }\n}\n",
    )
    .ok()
    .unwrap();
    assert_eq!(config.parallel_limit, expected(3, 4));
}

#[test]
fn a_limit_out_of_range_is_reported_where_it_is_written() {
    let err = settings("settings {\n  parallel = 0\n}\n").err().unwrap();

    assert!(matches!(err, ConfigError::Stav(_)), "{err}");
}

#[test]
fn repositories_go_by_priority_and_then_by_name() {
    let config = settings(
        "repository b {\n  url = \"https://b\"\n}\nrepository a {\n  url = \"https://a\"\n}\nrepository \
         z {\n  url      = \"https://z\"\n  priority = 10\n}\n",
    )
    .ok()
    .unwrap();

    let names: Vec<&str> = config
        .repositories
        .iter()
        .map(|r| r.name.as_str())
        .collect();
    assert_eq!(names, ["z", "a", "b", "soarpkgs"]);
}

#[test]
fn the_general_sync_interval_is_checked_even_when_no_repository_uses_it() {
    let err = settings(
        "settings {\n  sync_interval = \"soon\"\n}\nrepository soarpkgs {\n  sync_interval = \"1h\"\n}\n",
    )
    .err()
    .unwrap();

    assert!(matches!(err, ConfigError::InvalidSyncInterval(_)), "{err}");
}
