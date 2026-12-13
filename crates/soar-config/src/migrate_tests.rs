use std::{fs, os::unix::fs::PermissionsExt};

use super::*;
use crate::{
    config::Config,
    entry::FILE_NAME,
    test_utils::{EnvVar, in_config_dir},
};

fn read(path: &Path) -> String {
    fs::read_to_string(path).unwrap()
}

fn nothing_installed(_: &Config, _: &[ResolvedPackage]) -> Result<Installed> {
    Ok(Installed::new())
}

fn installed_at(version: &str, url: &str) -> Locked {
    Locked {
        version: version.to_owned(),
        repo: None,
        pkg_id: None,
        family: None,
        url: Some(url.to_owned()),
        bsum: None,
        layout: None,
    }
}

#[test]
fn a_config_toml_that_soar_wrote_moves_into_nothing_but_the_header() {
    in_config_dir(|dir| {
        let written = Config::default_config::<&str>(&[])
            .to_annotated_document()
            .unwrap();
        fs::write(dir.join("config.toml"), written.to_string()).unwrap();

        let migration = migrate(nothing_installed).unwrap();

        assert_eq!(read(&migration.entry), HEADER);
        assert!(dir.join("config.toml.bak").exists());
        assert!(!dir.join("config.toml").exists());
        assert!(migration.notes.is_empty(), "{:?}", migration.notes);
    });
}

const CONFIG: &str = r#"
default_profile = "work"
parallel = false
parallel_limit = 2
search_limit = 50
sync_interval = "1h"
signature_verification = false
completions = ["zsh"]
bin_path = "~/bin"

[display]
progress_style = "minimal"
spinners = false

[forge_tokens]
"git.example.com" = "GITEA_TOKEN"

[profile.default]
root_path = "/srv/default"

[profile.work]
root_path = "/srv/work"
packages_path = "/srv/work-packages"

[[repositories]]
name = "extra"
url = "https://example.com/metadata.sdb.zstd"
pubkey = "RWQkey"
signature_verification = true
sync_interval = "never"
desktop_integration = false
"#;

#[test]
fn settings_move_into_stav_that_means_the_same() {
    in_config_dir(|dir| {
        fs::write(dir.join("config.toml"), CONFIG).unwrap();

        let migration = migrate(nothing_installed).unwrap();

        let text = read(&migration.entry);
        for line in [
            "profile           = \"work\"",
            "parallel          = 2",
            "sync_interval     = \"1h\"",
            "verify_signatures = false",
            "bin = \"~/bin\"",
            "progress = minimal",
            "repository soarpkgs {\n  enabled = false\n}",
            "profile work {",
        ] {
            assert!(text.contains(line), "missing {line:?} in:\n{text}");
        }
        assert!(
            !text.contains("never"),
            "the global interval overrode the repository's:\n{text}"
        );
        assert!(
            migration
                .notes
                .iter()
                .any(|note| note.contains("`parallel = false`"))
        );
    });
}

const PACKAGES: &str = r#"
[defaults]
profile = "default"

[packages]
jq = "*"
yq = "4.44.1"

[packages.tool]
url = "https://example.com/tool-{version}-{arch}.tar.gz"
arch_map = { x86_64 = "amd64", aarch64 = "arm64" }
binaries = [{ source = "tool-{arch}", link_as = "tool" }]
hooks = { post_install = "echo #done" }
sandbox = { fs_read = ["/etc"], network = true }

[packages.dated]
url = "https://example.com/dated"
version_command = "echo 2"
version = "1"
"#;

#[test]
fn packages_move_into_stav_that_means_the_same() {
    in_config_dir(|dir| {
        fs::write(dir.join("packages.toml"), PACKAGES).unwrap();

        let migration = migrate(|_, declared| {
            let names: Vec<&str> = declared.iter().map(|d| d.name.as_str()).collect();
            assert_eq!(names, ["dated"]);
            Ok(Installed::from([(
                "dated".to_owned(),
                installed_at("1", "https://example.com/dated"),
            )]))
        })
        .unwrap();

        let packages = PackagesConfig::load(None).unwrap().resolved_packages();
        let tool = packages.iter().find(|p| p.name == "tool").unwrap();
        let arch = match std::env::consts::ARCH {
            "x86_64" => "amd64",
            "aarch64" => "arm64",
            other => other,
        };
        assert_eq!(
            tool.url.as_deref(),
            Some(format!("https://example.com/tool-{{version}}-{arch}.tar.gz").as_str())
        );
        assert_eq!(
            tool.binaries.as_ref().unwrap()[0].source,
            format!("tool-{arch}")
        );
        assert!(tool.arch_map.is_none());
        let dated = packages.iter().find(|p| p.name == "dated").unwrap();
        assert!(dated.version.is_none());
        assert_eq!(dated.locked.as_ref().unwrap().version, "1");
        assert!(dir.join("packages.toml.bak").exists());
        assert!(migration.notes.is_empty(), "{:?}", migration.notes);
    });
}

#[test]
fn settings_are_added_to_an_entry_that_declares_packages() {
    in_config_dir(|dir| {
        let entry = dir.join(FILE_NAME);
        fs::write(&entry, "# mine\npackages = [jq]\n").unwrap();
        fs::write(dir.join("config.toml"), CONFIG).unwrap();

        migrate(nothing_installed).unwrap();

        let text = read(&entry);
        assert!(
            text.starts_with("# mine\npackages = [jq]\n\nsettings {"),
            "{text}"
        );
        let config = Config::new().unwrap();
        assert_eq!(config.default_profile, "work");
    });
}

#[test]
fn an_entry_that_declares_settings_is_not_migrated_into() {
    in_config_dir(|dir| {
        fs::write(dir.join(FILE_NAME), "settings { parallel = 3 }\n").unwrap();
        fs::write(dir.join("config.toml"), CONFIG).unwrap();

        assert!(migrate(nothing_installed).is_err());
        assert!(dir.join("config.toml").exists());
    });
}

#[test]
fn a_backup_is_never_overwritten() {
    in_config_dir(|dir| {
        fs::write(dir.join("config.toml"), CONFIG).unwrap();
        fs::write(dir.join("config.toml.bak"), "kept").unwrap();

        let err = migrate(nothing_installed).unwrap_err();

        assert!(err.to_string().contains("config.toml.bak"), "{err}");
        assert_eq!(read(&dir.join("config.toml.bak")), "kept");
        assert!(!dir.join(FILE_NAME).exists());
    });
}

#[test]
fn without_toml_files_there_is_nothing_to_migrate() {
    in_config_dir(|_| {
        assert!(
            migrate(nothing_installed)
                .unwrap_err()
                .to_string()
                .contains("no config.toml")
        );
    });
}

#[test]
fn stav_that_means_something_else_is_caught() {
    in_config_dir(|dir| {
        let candidate = dir.join("candidate.stav");
        fs::write(&candidate, "settings { parallel = 3 }\n").unwrap();
        let mut settings: Config = toml::from_str(CONFIG).unwrap();
        settings.resolve().unwrap();
        let before = Snapshot {
            settings,
            packages: PackagesConfig::default(),
            packages_from_toml: false,
        };

        let err = check(
            &candidate,
            &dir.join(FILE_NAME),
            &before,
            &HashSet::new(),
            false,
        )
        .unwrap_err();

        assert!(err.to_string().contains("nothing was moved"), "{err}");
        assert!(err.to_string().contains("parallel"), "{err}");
        assert!(!err.to_string().contains("before:"), "{err}");
    });
}

/// What a `config.toml` needs at least, with the default root.
const BASE: &str = "default_profile = \"default\"\nrepositories = []\n\n[profile.default]\nroot_path = \
                    \"/srv/main\"\n";

#[test]
fn the_order_of_repositories_becomes_priorities() {
    in_config_dir(|dir| {
        let toml = "default_profile = \"default\"\n\n[profile.default]\nroot_path = \"/srv/main\"\n\n\
                    [[repositories]]\nname = \"trusted\"\nurl = \"https://t\"\n\n\
                    [[repositories]]\nname = \"community\"\nurl = \"https://c\"\n";
        fs::write(dir.join("config.toml"), toml).unwrap();

        migrate(nothing_installed).unwrap();

        let config = Config::new().unwrap();
        let names: Vec<&str> = config
            .repositories
            .iter()
            .map(|r| r.name.as_str())
            .collect();
        assert_eq!(names[..2], ["trusted", "community"]);
    });
}

#[test]
fn parallel_false_without_a_limit_migrates() {
    in_config_dir(|dir| {
        fs::write(dir.join("config.toml"), format!("parallel = false\n{BASE}")).unwrap();

        let migration = migrate(nothing_installed).unwrap();

        assert!(migration.notes[0].contains("parallel = false"));
    });
}

#[test]
fn empty_defaults_with_simple_packages_migrate() {
    in_config_dir(|dir| {
        fs::write(
            dir.join("packages.toml"),
            "[defaults]\n\n[packages]\njq = \"*\"\n",
        )
        .unwrap();

        migrate(nothing_installed).unwrap();

        let text = read(&dir.join(FILE_NAME));
        assert!(text.contains("packages = [jq]"), "{text}");
    });
}

#[test]
fn a_written_version_that_pinned_the_package_still_migrates() {
    in_config_dir(|dir| {
        fs::write(
            dir.join("packages.toml"),
            "[packages.tool]\nversion_command = \"echo 1 https://example.com/tool\"\nversion = \
             \"1\"\n",
        )
        .unwrap();

        migrate(nothing_installed).unwrap();
    });
}

#[test]
fn names_that_are_not_bare_words_are_quoted() {
    in_config_dir(|dir| {
        fs::write(
            dir.join("packages.toml"),
            "[packages]\njq = \"v1.0.0+build.42\"\ntrue = \"*\"\n",
        )
        .unwrap();

        migrate(nothing_installed).unwrap();

        let text = read(&dir.join(FILE_NAME));
        assert!(text.contains("\"jq@v1.0.0+build.42\""), "{text}");
        assert!(text.contains("\"true\""), "{text}");
    });
}

#[test]
fn a_config_without_a_default_profile_migrates() {
    in_config_dir(|dir| {
        fs::write(
            dir.join("config.toml"),
            "default_profile = \"work\"\nrepositories = []\n\n[profile.work]\nroot_path = \
             \"/srv/work\"\n",
        )
        .unwrap();

        migrate(nothing_installed).unwrap();

        assert_eq!(Config::new().unwrap().default_profile, "work");
    });
}

#[test]
fn a_cache_path_shared_by_profiles_is_kept() {
    in_config_dir(|dir| {
        let root = crate::config::resolve_soar_root(false);
        fs::write(
            dir.join("config.toml"),
            format!(
                "cache_path = \"{root}/cache\"\n{BASE}\n[profile.work]\nroot_path = \
                 \"/srv/work\"\n"
            ),
        )
        .unwrap();

        migrate(nothing_installed).unwrap();

        assert!(read(&dir.join(FILE_NAME)).contains("cache = "));
    });
}

#[test]
fn a_lock_that_would_change_the_packages_stops_the_migration() {
    in_config_dir(|dir| {
        fs::write(dir.join("packages.toml"), "[packages]\njq = \"*\"\n").unwrap();
        fs::write(dir.join("soar.lock.stav"), "this is not stav {").unwrap();

        assert!(migrate(nothing_installed).is_err());
        assert!(dir.join("packages.toml").exists());
        assert!(!dir.join(FILE_NAME).exists());
    });
}

#[test]
fn a_package_that_reads_the_settings_is_checked() {
    in_config_dir(|dir| {
        fs::write(
            dir.join(FILE_NAME),
            "package jq {\n  system = self.settings.parallel == 2\n}\n",
        )
        .unwrap();
        fs::write(
            dir.join("config.toml"),
            format!("parallel_limit = 2\n{BASE}"),
        )
        .unwrap();

        let err = migrate(nothing_installed).unwrap_err();

        assert!(err.to_string().contains("declare jq differently"), "{err}");
        assert!(dir.join("config.toml").exists());
    });
}

#[test]
fn the_entry_is_no_more_open_than_the_files_moved_into_it() {
    in_config_dir(|dir| {
        let toml = dir.join("packages.toml");
        fs::write(&toml, "[packages]\njq = \"*\"\n").unwrap();
        fs::set_permissions(&toml, fs::Permissions::from_mode(0o600)).unwrap();

        migrate(nothing_installed).unwrap();

        let mode = fs::metadata(dir.join(FILE_NAME))
            .unwrap()
            .permissions()
            .mode();
        assert_eq!(mode & 0o777, 0o600);
    });
}

#[test]
fn a_file_named_twice_is_moved_once() {
    in_config_dir(|dir| {
        let toml = dir.join("both.toml");
        fs::write(
            &toml,
            format!("search_limit = 5\n{BASE}\n[packages]\njq = \"*\"\n"),
        )
        .unwrap();
        *crate::config::CONFIG_PATH.write().unwrap() = toml.clone();
        let _env = crate::test_utils::EnvVar::set("SOAR_PACKAGES_CONFIG", &toml);

        let migration = migrate(nothing_installed).unwrap();

        assert_eq!(migration.moved.len(), 1);
        assert!(dir.join("both.toml.bak").exists());
        let entry = fs::read_to_string(dir.join(FILE_NAME)).unwrap();
        assert!(
            entry.contains("search_limit") && entry.contains("jq"),
            "{entry}"
        );
    });
}

#[test]
fn migration_compares_expanded_overrides_and_keeps_their_spelling_in_notes() {
    in_config_dir(|dir| {
        let _base = EnvVar::set("SOAR_TEST_ENTRY", dir);
        let _config = EnvVar::set("SOAR_CONFIG", "$SOAR_TEST_ENTRY/config.toml");
        let _packages = EnvVar::set("SOAR_PACKAGES_CONFIG", "${SOAR_TEST_ENTRY}/soar.stav");
        entry::select_settings_file(None).unwrap();
        fs::write(dir.join("config.toml"), format!("search_limit = 5\n{BASE}")).unwrap();

        let migration = migrate(nothing_installed).unwrap();
        assert_eq!(migration.entry, dir.join(FILE_NAME));
        assert!(
            migration
                .notes
                .iter()
                .any(|note| note.contains("$SOAR_TEST_ENTRY/config.toml"))
        );
    });
}

#[test]
fn a_backup_that_cannot_be_written_leaves_everything_in_place() {
    in_config_dir(|dir| {
        let elsewhere = dir.join("ro");
        fs::create_dir(&elsewhere).unwrap();
        let toml = elsewhere.join("packages.toml");
        fs::write(&toml, "[packages]\njq = \"*\"\n").unwrap();
        fs::write(dir.join("config.toml"), format!("search_limit = 5\n{BASE}")).unwrap();
        fs::set_permissions(&elsewhere, fs::Permissions::from_mode(0o500)).unwrap();
        // A user that may write anywhere, such as root, gets the backup.
        if fs::write(elsewhere.join("probe"), "").is_ok() {
            fs::set_permissions(&elsewhere, fs::Permissions::from_mode(0o700)).unwrap();
            return;
        }
        let _env = crate::test_utils::EnvVar::set("SOAR_PACKAGES_CONFIG", &toml);

        let result = migrate(nothing_installed);
        fs::set_permissions(&elsewhere, fs::Permissions::from_mode(0o700)).unwrap();

        assert!(result.is_err());
        assert!(toml.exists() && dir.join("config.toml").exists());
        assert!(!dir.join("config.toml.bak").exists());
        assert!(!dir.join(FILE_NAME).exists());
    });
}

#[test]
fn a_deprecated_field_that_soar_still_applies_stops_the_migration() {
    for toml in [
        "[packages.bat]\npkg_id = \"org.pager\"\n",
        "[defaults]\ninstall_patterns = [\"tool\"]\n\n[packages]\njq = \"*\"\n",
    ] {
        in_config_dir(|dir| {
            fs::write(dir.join("packages.toml"), toml).unwrap();

            let err = migrate(nothing_installed).unwrap_err();

            assert!(err.to_string().contains("soar.stav does not have"), "{err}");
            assert!(dir.join("packages.toml").exists());
        });
    }
}

#[test]
fn a_pinned_version_command_package_keeps_its_version() {
    in_config_dir(|dir| {
        fs::write(
            dir.join("packages.toml"),
            "[packages.other]\nurl = \"https://example.org/other\"\nversion_command = \"echo \
             2\"\nversion = \"1\"\npinned = true\n",
        )
        .unwrap();

        migrate(nothing_installed).unwrap();

        let packages = PackagesConfig::load(None).unwrap().resolved_packages();
        assert_eq!(packages[0].version.as_deref(), Some("1"));
        assert!(packages[0].pinned);
    });
}

#[test]
fn the_entry_is_no_more_open_than_a_private_file_moved_into_it() {
    in_config_dir(|dir| {
        let entry = dir.join(FILE_NAME);
        fs::write(&entry, "# mine\n").unwrap();
        fs::set_permissions(&entry, fs::Permissions::from_mode(0o644)).unwrap();
        let toml = dir.join("packages.toml");
        fs::write(&toml, "[packages]\njq = \"*\"\n").unwrap();
        fs::set_permissions(&toml, fs::Permissions::from_mode(0o600)).unwrap();

        migrate(nothing_installed).unwrap();

        let mode = fs::metadata(&entry).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
    });
}

#[test]
fn a_symlinked_entry_is_written_at_its_target() {
    in_config_dir(|dir| {
        let target = dir.join("real.stav");
        fs::write(&target, "packages = [jq]\n").unwrap();
        fs::set_permissions(&target, fs::Permissions::from_mode(0o644)).unwrap();
        std::os::unix::fs::symlink(&target, dir.join(FILE_NAME)).unwrap();
        fs::write(dir.join("config.toml"), format!("search_limit = 5\n{BASE}")).unwrap();
        fs::set_permissions(dir.join("config.toml"), fs::Permissions::from_mode(0o600)).unwrap();

        migrate(nothing_installed).unwrap();

        assert_eq!(
            fs::metadata(&target).unwrap().permissions().mode() & 0o777,
            0o600
        );
        assert!(
            fs::symlink_metadata(dir.join(FILE_NAME))
                .unwrap()
                .file_type()
                .is_symlink()
        );
        assert!(read(&target).contains("search_limit"));
    });
}

#[test]
fn a_lock_record_on_another_architecture_stops_the_migration() {
    in_config_dir(|dir| {
        fs::write(dir.join("packages.toml"), "[packages]\njq = \"*\"\n").unwrap();
        let other = if std::env::consts::ARCH == "aarch64" {
            "x86_64"
        } else {
            "aarch64"
        };
        fs::write(
            dir.join("soar.lock.stav"),
            format!(
                "lock jq {{\n  {other} {{\n    version  = \"1.6\"\n    declared = \"x\"\n  }}\n}}\n"
            ),
        )
        .unwrap();

        let err = migrate(nothing_installed).unwrap_err();

        assert!(err.to_string().contains("records versions"), "{err}");
        assert!(dir.join("packages.toml").exists());
    });
}

#[test]
fn a_toml_file_soar_would_still_read_stops_the_migration() {
    in_config_dir(|dir| {
        fs::write(dir.join("config.toml"), BASE).unwrap();
        let custom = dir.parent().unwrap().join("custom.toml");
        fs::write(&custom, format!("search_limit = 5\n{BASE}")).unwrap();
        *crate::config::CONFIG_PATH.write().unwrap() = custom.clone();

        let err = migrate(nothing_installed).unwrap_err();

        assert!(err.to_string().contains("would still read"), "{err}");
        assert!(custom.exists() && !dir.join(FILE_NAME).exists());
    });
}

#[test]
fn a_written_version_that_is_not_installed_stays() {
    in_config_dir(|dir| {
        fs::write(
            dir.join("packages.toml"),
            "[packages.gh]\ngithub = \"cli/cli\"\nasset_pattern = \"gh_*.tar.gz\"\nversion = \"2.1.0\"\n",
        )
        .unwrap();

        let migration = migrate(|_, _| {
            Ok(Installed::from([(
                "gh".to_owned(),
                installed_at("2.0.0", "https://example.com/gh"),
            )]))
        })
        .unwrap();

        let packages = PackagesConfig::load(None).unwrap().resolved_packages();
        assert_eq!(packages[0].version.as_deref(), Some("2.1.0"));
        assert!(packages[0].locked.is_none());
        let notes = migration.notes.join("\n");
        assert!(notes.contains("`gh` keeps version 2.1.0"), "{notes}");
    });
}

#[test]
fn the_lock_is_no_more_readable_than_what_it_migrates() {
    in_config_dir(|dir| {
        let toml = dir.join("packages.toml");
        fs::write(
            &toml,
            "[packages.gh]\ngithub = \"cli/cli\"\nasset_pattern = \"gh_*.tar.gz\"\nversion = \"v2.1.0\"\n",
        )
        .unwrap();
        fs::set_permissions(&toml, fs::Permissions::from_mode(0o600)).unwrap();
        let lock = crate::packages_stav::lock_path(&dir.join(FILE_NAME));
        fs::write(&lock, "").unwrap();
        fs::set_permissions(&lock, fs::Permissions::from_mode(0o644)).unwrap();

        migrate(|_, _| {
            Ok(Installed::from([(
                "gh".to_owned(),
                installed_at("2.1.0", "https://example.com/gh?token=secret"),
            )]))
        })
        .unwrap();

        let mode = fs::metadata(&lock).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
        assert!(fs::read_to_string(&lock).unwrap().contains("token=secret"));
    });
}

#[test]
fn a_forge_version_that_is_installed_moves_into_the_lock() {
    in_config_dir(|dir| {
        fs::write(
            dir.join("packages.toml"),
            "[packages.gh]\ngithub = \"cli/cli\"\nasset_pattern = \"gh_*.tar.gz\"\nversion = \"v2.1.0\"\n",
        )
        .unwrap();

        migrate(|_, _| {
            Ok(Installed::from([(
                "gh".to_owned(),
                installed_at("2.1.0", "https://example.com/gh"),
            )]))
        })
        .unwrap();

        let packages = PackagesConfig::load(None).unwrap().resolved_packages();
        assert!(packages[0].version.is_none());
        assert_eq!(packages[0].locked.as_ref().unwrap().version, "2.1.0");
    });
}

#[test]
fn a_version_that_an_existing_program_reads_from_the_settings_is_compared() {
    in_config_dir(|dir| {
        fs::write(
            dir.join(FILE_NAME),
            "package tool {\n  url             = \"https://example.org/tool\"\n  version_command \
             = \"echo 3\"\n  version = match self.settings.profile {\n    \"work\" => \"2\"\n    _      \
             => \"1\"\n  }\n}\n",
        )
        .unwrap();
        fs::write(
            dir.join("config.toml"),
            "default_profile = \"work\"\nrepositories = []\n\n[profile.work]\nroot_path = \
             \"/srv/work\"\n",
        )
        .unwrap();

        let err = migrate(nothing_installed).unwrap_err();

        assert!(
            err.to_string().contains("declare tool differently"),
            "{err}"
        );
        assert!(dir.join("config.toml").exists());
    });
}

#[test]
fn a_source_that_changed_before_its_backup_is_not_moved() {
    in_config_dir(|dir| {
        let source = dir.join("config.toml");
        fs::write(&source, "new").unwrap();
        let backup = dir.join("config.toml.bak");
        let entry = dir.join(FILE_NAME);
        let candidate = tempfile::NamedTempFile::new_in(dir).unwrap();

        let err = commit(
            candidate,
            "settings {}\n",
            0o600,
            &entry,
            None,
            &[(source.clone(), "old".to_owned())],
            &[(source.clone(), backup.clone())],
        )
        .unwrap_err();

        assert!(
            err.to_string().contains("changed while soar migrated it"),
            "{err}"
        );
        assert_eq!(read(&source), "new");
        assert!(!backup.exists());
        assert!(!entry.exists());
    });
}

#[test]
fn a_symlink_to_a_settings_file_does_not_leave_that_file_behind() {
    in_config_dir(|dir| {
        fs::write(dir.join("config.toml"), format!("search_limit = 5\n{BASE}")).unwrap();
        let other = dir.join("other.toml");
        std::os::unix::fs::symlink(dir.join("config.toml"), &other).unwrap();
        let _config = EnvVar::set("SOAR_CONFIG", &other);
        *CONFIG_PATH.write().unwrap() = other.clone();

        let err = migrate(nothing_installed).unwrap_err();

        assert!(err.to_string().contains("would still read"), "{err}");
        assert!(other.exists());
    });
}

#[test]
fn a_config_toml_beside_a_custom_entry_is_not_its_settings() {
    in_config_dir(|dir| {
        let custom = dir.join("custom.stav");
        fs::write(&custom, "settings { parallel = 3 }\n").unwrap();
        fs::write(dir.join("config.toml"), format!("search_limit = 5\n{BASE}")).unwrap();
        fs::write(dir.join("packages.toml"), "[packages]\njq = \"*\"\n").unwrap();
        *CONFIG_PATH.write().unwrap() = custom.clone();

        migrate(nothing_installed).unwrap();

        assert!(read(&custom).contains("packages"));
        assert!(dir.join("config.toml").exists());
    });
}

#[test]
fn a_system_package_keeps_its_version_in_user_mode() {
    in_config_dir(|dir| {
        let packages = PACKAGES.replace(
            "version_command = \"echo 2\"",
            "version_command = \"echo 2\"\nsystem = true",
        );
        fs::write(dir.join("packages.toml"), packages).unwrap();

        migrate(|_, declared| {
            assert!(declared.is_empty(), "{declared:?}");
            Ok(Installed::new())
        })
        .unwrap();

        let packages = PackagesConfig::load(None).unwrap().resolved_packages();
        let dated = packages.iter().find(|p| p.name == "dated").unwrap();
        assert_eq!(dated.version.as_deref(), Some("1"));
    });
}

#[test]
fn a_lock_file_that_cannot_be_written_moves_nothing() {
    in_config_dir(|dir| {
        fs::write(dir.join("packages.toml"), PACKAGES).unwrap();
        std::os::unix::fs::symlink(
            dir.join("missing/soar.lock.stav"),
            dir.join("soar.lock.stav"),
        )
        .unwrap();

        let err = migrate(|_, _| {
            Ok(Installed::from([(
                "dated".to_owned(),
                installed_at("1", "https://example.com/dated"),
            )]))
        })
        .unwrap_err();

        assert!(err.to_string().contains("nothing was moved"), "{err}");
        assert!(dir.join("packages.toml").exists());
        assert!(!dir.join(FILE_NAME).exists());
    });
}
