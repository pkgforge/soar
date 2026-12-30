use std::fs;

use tempfile::TempDir;

use super::*;

fn write(dir: &TempDir, name: &str, text: &str) -> PathBuf {
    let path = dir.path().join(name);
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).unwrap();
    }
    fs::write(&path, text).unwrap();
    path
}

fn detailed<'a>(config: &'a PackagesConfig, name: &str) -> &'a PackageOptions {
    match config.packages.get(name) {
        Some(PackageSpec::Detailed(opts)) => opts,
        other => panic!("expected options for {name}, got {other:?}"),
    }
}

fn simple<'a>(config: &'a PackagesConfig, name: &str) -> &'a str {
    match config.packages.get(name) {
        Some(PackageSpec::Simple(version)) => version,
        other => panic!("expected a plain entry for {name}, got {other:?}"),
    }
}

#[test]
fn listed_packages_need_no_block() {
    let dir = TempDir::new().unwrap();
    let entry = write(
        &dir,
        "soar.stav",
        r#"packages = [bat, yt-dlp, ripgrep@14.1.0, "7z"]"#,
    );

    let config = load(&entry).unwrap();

    assert_eq!(simple(&config, "bat"), "*");
    assert_eq!(simple(&config, "yt-dlp"), "*");
    assert_eq!(simple(&config, "ripgrep"), "14.1.0");
    assert_eq!(simple(&config, "7z"), "*");
}

#[test]
fn included_files_add_to_the_same_declaration() {
    let dir = TempDir::new().unwrap();
    write(
        &dir,
        "dev/tools.stav",
        "packages = [fd, bat]\n\npackage gh { github = \"cli/cli\" }\n",
    );
    let entry = write(
        &dir,
        "soar.stav",
        "packages = [bat]\n\ninclude \"./dev/tools.stav\"\n",
    );

    let config = load(&entry).unwrap();

    let mut names: Vec<_> = config.packages.keys().map(String::as_str).collect();
    names.sort();
    assert_eq!(names, ["bat", "fd", "gh"]);
    assert_eq!(detailed(&config, "gh").github.as_deref(), Some("cli/cli"));
}

#[test]
fn a_listed_version_reaches_the_block_of_the_same_package() {
    let dir = TempDir::new().unwrap();
    let entry = write(
        &dir,
        "soar.stav",
        "packages = [obsidian@1.5.0]\n\npackage obsidian { portable { path = \"~/.obsidian\" } }\n",
    );

    let config = load(&entry).unwrap();

    let opts = detailed(&config, "obsidian");
    assert_eq!(opts.version.as_deref(), Some("1.5.0"));
    assert_eq!(
        opts.portable.as_ref().and_then(|p| p.path.as_deref()),
        Some("~/.obsidian")
    );
}

#[test]
fn two_different_versions_for_one_package_are_refused() {
    let dir = TempDir::new().unwrap();
    let entry = write(
        &dir,
        "soar.stav",
        "packages = [jq@1.7]\n\npackage jq { version = \"1.6\" }\n",
    );

    assert!(load(&entry).is_err());
}

#[test]
fn two_listed_versions_of_one_package_are_refused() {
    let dir = TempDir::new().unwrap();
    write(&dir, "more.stav", "packages = [jq@1.7]\n");
    let entry = write(
        &dir,
        "soar.stav",
        "packages = [jq@1.6]\n\ninclude \"./more.stav\"\n",
    );

    assert!(load(&entry).is_err());
}

#[test]
fn a_listed_version_wins_over_a_bare_listing() {
    let dir = TempDir::new().unwrap();
    let entry = write(&dir, "soar.stav", "packages = [jq, jq@1.7]\n");

    assert_eq!(simple(&load(&entry).unwrap(), "jq"), "1.7");
}

#[test]
fn a_declaration_can_use_the_running_architecture() {
    let dir = TempDir::new().unwrap();
    let entry = write(
        &dir,
        "soar.stav",
        "package gh {\n  github = \"cli/cli\"\n  asset_pattern = \"gh_*_linux_#{goarch(self.arch)}.tar.gz\"\n}\n",
    );

    let config = load(&entry).unwrap();

    let goarch = match std::env::consts::ARCH {
        "x86_64" => "amd64",
        "aarch64" => "arm64",
        other => other,
    };
    assert_eq!(
        detailed(&config, "gh").asset_pattern.as_deref(),
        Some(format!("gh_*_linux_{goarch}.tar.gz").as_str())
    );
}

#[test]
fn defaults_apply_through_the_existing_resolution() {
    let dir = TempDir::new().unwrap();
    let entry = write(
        &dir,
        "soar.stav",
        "defaults { profile = \"work\" }\n\npackages = [bat]\n",
    );

    let resolved = load(&entry).unwrap().resolved_packages();

    assert_eq!(resolved[0].profile.as_deref(), Some("work"));
}

#[test]
fn an_unset_option_stays_unset() {
    let dir = TempDir::new().unwrap();
    let entry = write(
        &dir,
        "soar.stav",
        "package tool { url = \"https://example.com/tool\" }\n",
    );

    let opts = load(&entry).unwrap();
    let opts = detailed(&opts, "tool");

    assert!(opts.binaries.is_none());
    assert!(opts.sandbox.is_none());
    assert!(!opts.pinned);
}

fn locked(version: &str) -> Locked {
    Locked {
        version: version.to_owned(),
        repo: None,
        pkg_id: None,
        family: None,
        url: None,
        bsum: None,
        layout: None,
    }
}

fn records(items: &[(&str, Locked)]) -> Vec<(String, Locked)> {
    items
        .iter()
        .map(|(name, locked)| (name.to_string(), locked.clone()))
        .collect()
}

/// Records `records` against the declarations as they are now, as a run
/// that read them just before does.
fn record_read(entry: &Path, records: &[(String, Locked)]) -> Result<()> {
    record(entry, records, &load(entry)?.resolved_packages())
}

#[test]
fn a_recorded_package_is_locked_without_changing_its_declaration() {
    let dir = TempDir::new().unwrap();
    let text = "packages = [bat]\n\npackage tool { url = \"https://example.com/tool\" }\n";
    let entry = write(&dir, "soar.stav", text);
    let bat = Locked {
        repo: Some("soarpkgs".to_owned()),
        bsum: Some("ab12".to_owned()),
        ..locked("0.24.0")
    };
    let tool = Locked {
        url: Some("https://example.com/tool".to_owned()),
        ..locked("1.2.0")
    };

    record_read(
        &entry,
        &records(&[("bat", bat.clone()), ("tool", tool.clone())]),
    )
    .unwrap();
    let config = load(&entry).unwrap();

    assert_eq!(config.locked.get("bat"), Some(&bat));
    assert_eq!(config.locked.get("tool"), Some(&tool));
    assert_eq!(simple(&config, "bat"), "*");
    assert_eq!(detailed(&config, "tool").version, None);
    assert_eq!(fs::read_to_string(&entry).unwrap(), text);

    let resolved = config.resolved_packages();
    let bat_resolved = resolved.iter().find(|p| p.name == "bat").unwrap();
    assert_eq!(bat_resolved.locked, Some(bat));
    assert!(!bat_resolved.pinned);
}

#[test]
fn a_changed_declaration_outdates_what_was_recorded() {
    let dir = TempDir::new().unwrap();
    let entry = write(
        &dir,
        "soar.stav",
        "package tool { url = \"https://old.example.com/tool\" }\n",
    );
    record_read(&entry, &records(&[("tool", locked("1.0"))])).unwrap();

    write(
        &dir,
        "soar.stav",
        "package tool { url = \"https://new.example.com/tool\" }\n",
    );

    assert!(load(&entry).unwrap().locked.is_empty());
}

#[test]
fn a_changed_checksum_outdates_what_was_recorded() {
    let dir = TempDir::new().unwrap();
    let declare = |bsum: &str| {
        format!("package tool {{\n  url  = \"https://example.com/tool\"\n  bsum = \"{bsum}\"\n}}\n")
    };
    let entry = write(&dir, "soar.stav", &declare("aa"));
    record_read(&entry, &records(&[("tool", locked("1.0"))])).unwrap();

    write(&dir, "soar.stav", &declare("AA"));
    assert!(!load(&entry).unwrap().locked.is_empty());

    write(&dir, "soar.stav", &declare("bb"));
    assert!(load(&entry).unwrap().locked.is_empty());
}

#[test]
fn a_version_the_user_wrote_is_never_recorded() {
    let dir = TempDir::new().unwrap();
    let entry = write(
        &dir,
        "soar.stav",
        "packages = [bat@0.23.0]\n\npackage tool {\n  url = \"https://example.com/tool\"\n  version = \"1.0\"\n}\n",
    );

    record_read(
        &entry,
        &records(&[("tool", locked("2.0")), ("bat", locked("0.24.0"))]),
    )
    .unwrap();

    assert!(!lock_path(&entry).exists());
    assert!(load(&entry).unwrap().locked.is_empty());
}

#[test]
fn packages_no_longer_declared_leave_the_lock() {
    let dir = TempDir::new().unwrap();
    let entry = write(&dir, "soar.stav", "packages = [bat, fd]\n");
    record_read(
        &entry,
        &records(&[("bat", locked("0.24.0")), ("fd", locked("10.2.0"))]),
    )
    .unwrap();

    write(&dir, "soar.stav", "packages = [fd]\n");
    record_read(&entry, &[]).unwrap();

    let recorded = read_lock(&lock_path(&entry)).unwrap();
    assert_eq!(recorded.keys().collect::<Vec<_>>(), ["fd"]);
}

#[test]
fn the_lock_reads_back_what_it_wrote() {
    let entry = |version: &str, url: Option<&str>| {
        Entry::new(
            Locked {
                url: url.map(str::to_owned),
                bsum: Some("0590037ce2ba".to_owned()),
                layout: Some("5be1d2a07c3e9f10".to_owned()),
                ..locked(version)
            },
            "3f9a0c1d".to_owned(),
        )
    };
    let mut lock = Recorded::new();
    lock.entry("yt-dlp".to_owned()).or_default().extend([
        (
            "x86_64".to_owned(),
            entry(
                "2026.12.01",
                Some("https://example.com/a \"quoted\" #{path}"),
            ),
        ),
        ("aarch64".to_owned(), entry("2026.11.20", None)),
    ]);
    let dir = TempDir::new().unwrap();
    let path = write(&dir, "soar.lock.stav", &render_lock(&lock));

    assert_eq!(read_lock(&path).unwrap(), lock);
}

#[test]
fn each_architecture_keeps_its_own_record() {
    let other = if ARCH == "aarch64" {
        "x86_64"
    } else {
        "aarch64"
    };
    let dir = TempDir::new().unwrap();
    let entry = write(
        &dir,
        "soar.stav",
        "package tool { url = \"https://example.com/tool-#{self.arch}\" }\n",
    );
    let mut lock = Recorded::new();
    lock.entry("tool".to_owned()).or_default().insert(
        other.to_owned(),
        Entry::new(locked("0.9"), "elsewhere".to_owned()),
    );
    write(&dir, "soar.lock.stav", &render_lock(&lock));

    assert!(load(&entry).unwrap().locked.is_empty());

    record_read(&entry, &records(&[("tool", locked("1.0"))])).unwrap();

    let recorded = &read_lock(&lock_path(&entry)).unwrap()["tool"];
    assert_eq!(recorded[other].version, "0.9");
    assert_eq!(recorded[ARCH].version, "1.0");
    assert_eq!(load(&entry).unwrap().locked["tool"], locked("1.0"));
}

#[test]
fn concurrent_records_keep_each_other() {
    let dir = TempDir::new().unwrap();
    let names: Vec<String> = (0..8).map(|i| format!("tool{i}")).collect();
    let entry = write(
        &dir,
        "soar.stav",
        &format!("packages = [{}]\n", names.join(", ")),
    );

    std::thread::scope(|scope| {
        for name in &names {
            let entry = &entry;
            scope.spawn(move || record_read(entry, &records(&[(name, locked("1.0"))])).unwrap());
        }
    });

    let recorded = read_lock(&lock_path(&entry)).unwrap();
    assert_eq!(recorded.len(), names.len());
}

#[test]
fn a_declaration_changed_since_it_was_read_is_not_recorded() {
    let dir = TempDir::new().unwrap();
    let entry = write(
        &dir,
        "soar.stav",
        "package tool { url = \"https://old.example.com/tool\" }\n",
    );
    let read = load(&entry).unwrap().resolved_packages();

    write(
        &dir,
        "soar.stav",
        "package tool { url = \"https://new.example.com/tool\" }\n",
    );
    record(&entry, &records(&[("tool", locked("1.0"))]), &read).unwrap();

    assert!(load(&entry).unwrap().locked.is_empty());
}

#[test]
fn a_record_does_not_undo_a_newer_entry() {
    let dir = TempDir::new().unwrap();
    let entry = write(&dir, "soar.stav", "packages = [tool]\n");
    record_read(&entry, &records(&[("tool", locked("1.0"))])).unwrap();
    let read = load(&entry).unwrap().resolved_packages();

    record_read(&entry, &records(&[("tool", locked("2.0"))])).unwrap();
    record(&entry, &records(&[("tool", locked("1.0"))]), &read).unwrap();

    assert_eq!(load(&entry).unwrap().locked["tool"], locked("2.0"));
}

#[test]
fn a_package_block_can_turn_off_desktop_integration() {
    let dir = TempDir::new().unwrap();
    let entry = write(
        &dir,
        "soar.stav",
        "package beeper {\n  url = \"https://example.com/beeper.AppImage\"\n  \
         desktop_integration = false\n}\n",
    );

    let config = load(&entry).unwrap();

    assert_eq!(detailed(&config, "beeper").desktop_integration, Some(false));
    let resolved = config.packages["beeper"].resolve("beeper", None);
    assert_eq!(resolved.desktop_integration, Some(false));
}

#[test]
fn a_package_block_can_turn_off_the_arch_check() {
    let dir = TempDir::new().unwrap();
    let entry = write(
        &dir,
        "soar.stav",
        "package dostoevsky {\n  url = \"https://example.com/dostoevsky-aarch64.AppImage\"\n  \
         arch_check = false\n}\n",
    );

    let config = load(&entry).unwrap();

    assert_eq!(detailed(&config, "dostoevsky").arch_check, Some(false));
    let resolved = config.packages["dostoevsky"].resolve("dostoevsky", None);
    assert_eq!(resolved.arch_check, Some(false));
}

#[test]
fn a_package_block_can_turn_off_verification() {
    let dir = TempDir::new().unwrap();
    let entry = write(
        &dir,
        "soar.stav",
        "package vita3k {\n  verify = false\n}\n\npackage bat {}\n",
    );

    let config = load(&entry).unwrap();

    assert!(
        config.packages["vita3k"]
            .resolve("vita3k", None)
            .skips_verify()
    );
    assert!(!config.packages["bat"].resolve("bat", None).skips_verify());
}
