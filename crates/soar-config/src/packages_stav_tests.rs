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
        "packages.stav",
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
        "packages.stav",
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
        "packages.stav",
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
        "packages.stav",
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
        "packages.stav",
        "packages = [jq@1.6]\n\ninclude \"./more.stav\"\n",
    );

    assert!(load(&entry).is_err());
}

#[test]
fn a_listed_version_wins_over_a_bare_listing() {
    let dir = TempDir::new().unwrap();
    let entry = write(&dir, "packages.stav", "packages = [jq, jq@1.7]\n");

    assert_eq!(simple(&load(&entry).unwrap(), "jq"), "1.7");
}

#[test]
fn a_bare_at_sign_is_not_a_version() {
    assert!(package_word("jq@").is_err());
    assert!(package_word("jq@*").is_err());
    assert!(package_word("Not A Name").is_err());
    assert_eq!(package_word("jq@1.7").unwrap(), "jq@1.7");
}

#[test]
fn a_declaration_can_use_the_running_architecture() {
    let dir = TempDir::new().unwrap();
    let entry = write(
        &dir,
        "packages.stav",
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
        "packages.stav",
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
        "packages.stav",
        "package tool { url = \"https://example.com/tool\" }\n",
    );

    let opts = load(&entry).unwrap();
    let opts = detailed(&opts, "tool");

    assert!(opts.binaries.is_none());
    assert!(opts.sandbox.is_none());
    assert!(!opts.pinned);
}

#[test]
fn a_recorded_version_fills_in_an_unversioned_declaration() {
    let dir = TempDir::new().unwrap();
    let entry = write(
        &dir,
        "packages.stav",
        "package tool { url = \"https://example.com/tool-{version}\" }\n",
    );

    record(&entry, "tool", None, Some("1.2.0")).unwrap();
    let config = load(&entry).unwrap();

    let opts = detailed(&config, "tool");
    assert_eq!(opts.version.as_deref(), Some("1.2.0"));
    assert_eq!(
        opts.url.as_deref(),
        Some("https://example.com/tool-{version}")
    );
    assert_eq!(
        fs::read_to_string(&entry).unwrap(),
        "package tool { url = \"https://example.com/tool-{version}\" }\n"
    );
}

#[test]
fn a_recorded_url_replaces_the_declared_one() {
    let dir = TempDir::new().unwrap();
    let entry = write(
        &dir,
        "packages.stav",
        "package tool {\n  url = \"https://example.com/latest\"\n  version_command = \"echo 2.0\"\n}\n",
    );

    record(&entry, "tool", Some("https://example.com/2.0"), Some("2.0")).unwrap();
    let config = load(&entry).unwrap();

    assert_eq!(
        detailed(&config, "tool").url.as_deref(),
        Some("https://example.com/2.0")
    );
}

#[test]
fn a_changed_declaration_outdates_what_was_recorded() {
    let dir = TempDir::new().unwrap();
    let entry = write(
        &dir,
        "packages.stav",
        "package tool { url = \"https://old.example.com/tool\" }\n",
    );
    record(&entry, "tool", None, Some("1.0")).unwrap();

    write(
        &dir,
        "packages.stav",
        "package tool { url = \"https://new.example.com/tool\" }\n",
    );
    let config = load(&entry).unwrap();

    let opts = detailed(&config, "tool");
    assert_eq!(opts.version, None);
    assert_eq!(opts.url.as_deref(), Some("https://new.example.com/tool"));
}

#[test]
fn a_version_the_user_wrote_is_never_recorded() {
    let dir = TempDir::new().unwrap();
    let entry = write(
        &dir,
        "packages.stav",
        "packages = [bat]\n\npackage tool {\n  url = \"https://example.com/tool\"\n  version = \"1.0\"\n}\n",
    );

    record(&entry, "tool", None, Some("2.0")).unwrap();
    record(&entry, "bat", None, Some("0.24.0")).unwrap();

    assert!(!lock_path(&entry).exists());
    assert_eq!(
        detailed(&load(&entry).unwrap(), "tool").version.as_deref(),
        Some("1.0")
    );
}

#[test]
fn the_lock_reads_back_what_it_wrote() {
    let locked = |version: &str, url: Option<&str>| {
        Locked {
            version: version.to_owned(),
            url: url.map(str::to_owned),
            declared_url: None,
        }
    };
    let mut lock = Recorded::new();
    lock.entry("yt-dlp".to_owned()).or_default().extend([
        (
            "x86_64".to_owned(),
            locked(
                "2026.12.01",
                Some("https://example.com/a \"quoted\" #{path}"),
            ),
        ),
        ("aarch64".to_owned(), locked("2026.11.20", None)),
    ]);
    let dir = TempDir::new().unwrap();
    let path = write(&dir, "packages.lock.stav", &render_lock(&lock));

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
        "packages.stav",
        "package tool { url = \"https://example.com/tool-#{self.arch}\" }\n",
    );
    let declared_there = format!("https://example.com/tool-{other}");
    let mut lock = Recorded::new();
    lock.entry("tool".to_owned()).or_default().insert(
        other.to_owned(),
        Locked {
            version: "0.9".to_owned(),
            url: None,
            declared_url: Some(declared_there.clone()),
        },
    );
    write(&dir, "packages.lock.stav", &render_lock(&lock));

    assert_eq!(detailed(&load(&entry).unwrap(), "tool").version, None);

    record(&entry, "tool", None, Some("1.0")).unwrap();

    let recorded = read_lock(&lock_path(&entry)).unwrap();
    assert_eq!(recorded["tool"][other].version, "0.9");
    assert_eq!(
        recorded["tool"][other].declared_url.as_deref(),
        Some(declared_there.as_str())
    );
    assert_eq!(recorded["tool"][ARCH].version, "1.0");
}

#[test]
fn concurrent_records_keep_each_other() {
    let dir = TempDir::new().unwrap();
    let names: Vec<String> = (0..8).map(|i| format!("tool{i}")).collect();
    let declarations: String = names
        .iter()
        .map(|n| format!("package {n} {{ url = \"https://example.com/{n}\" }}\n"))
        .collect();
    let entry = write(&dir, "packages.stav", &declarations);

    std::thread::scope(|scope| {
        for name in &names {
            let entry = &entry;
            scope.spawn(move || record(entry, name, None, Some("1.0")).unwrap());
        }
    });

    let recorded = read_lock(&lock_path(&entry)).unwrap();
    assert_eq!(recorded.len(), names.len());
}
