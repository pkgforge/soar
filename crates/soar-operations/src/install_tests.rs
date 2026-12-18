use super::*;

#[test]
fn run_files_are_stamped_once_with_wrappers_and_links_resolved() {
    let dir = tempfile::tempdir().unwrap();
    let install = fs::canonicalize(dir.path()).unwrap();
    let wrappers = install.join(".wrappers");
    fs::create_dir_all(&wrappers).unwrap();
    fs::create_dir_all(install.join("bin")).unwrap();
    fs::write(install.join("app"), b"bin").unwrap();
    fs::write(install.join("bin/tool"), b"bin").unwrap();
    fs::write(wrappers.join("tool"), b"#!/bin/sh\n").unwrap();
    std::os::unix::fs::symlink("app", install.join("alias")).unwrap();

    let bin = PathBuf::from("bin");
    let symlinks = [
        (install.join("app"), bin.join("app")),
        (install.join("alias"), bin.join("alias")),
        (wrappers.join("tool"), bin.join("tool")),
    ];
    let stamps = stamp_run_files(&install, &install.join("app"), &symlinks);

    let paths: Vec<PathBuf> = stamps.iter().map(|s| PathBuf::from(&s.path)).collect();
    assert_eq!(
        paths,
        [
            install.join("app"),
            install.join("alias"),
            install.join("bin/tool")
        ]
    );
}

#[test]
fn every_link_in_a_chain_is_stamped() {
    let dir = tempfile::tempdir().unwrap();
    let install = fs::canonicalize(dir.path()).unwrap();
    fs::write(install.join("v1"), b"v1").unwrap();
    fs::write(install.join("v2"), b"v2").unwrap();
    std::os::unix::fs::symlink("v1", install.join("current")).unwrap();
    std::os::unix::fs::symlink("current", install.join("app")).unwrap();

    let stamps = stamp_run_files(&install, &install.join("app"), &[]);

    let paths: Vec<PathBuf> = stamps.iter().map(|s| PathBuf::from(&s.path)).collect();
    assert_eq!(
        paths,
        [
            install.join("app"),
            install.join("current"),
            install.join("v1")
        ]
    );

    // An updater that repoints only the middle link keeps `v1` around.
    let next = install.join("current.new");
    std::os::unix::fs::symlink("v2", &next).unwrap();
    fs::rename(&next, install.join("current")).unwrap();
    assert!(stamps.iter().any(FileStamp::is_stale));
}

#[test]
fn a_chain_of_forty_links_still_stamps_its_file() {
    let dir = tempfile::tempdir().unwrap();
    let install = fs::canonicalize(dir.path()).unwrap();
    fs::write(install.join("file"), b"bin").unwrap();
    let mut next = "file".to_string();
    for i in 0..40 {
        let link = format!("link{i}");
        std::os::unix::fs::symlink(&next, install.join(&link)).unwrap();
        next = link;
    }

    let stamps = stamp_run_files(&install, &install.join(&next), &[]);

    assert_eq!(stamps.len(), 41);
    assert!(
        stamps
            .iter()
            .any(|s| Path::new(&s.path) == install.join("file"))
    );
}

fn pkg(repo_name: &str, ghcr: Option<&str>, bsum: Option<&str>) -> Package {
    Package {
        repo_name: repo_name.to_string(),
        ghcr_pkg: ghcr.map(String::from),
        bsum: bsum.map(String::from),
        ..Default::default()
    }
}

#[test]
fn local_source_skips_integrity_gate() {
    assert!(source_skips_integrity_gate(&pkg("local", None, None)));
}

#[test]
fn ghcr_source_skips_integrity_gate() {
    assert!(source_skips_integrity_gate(&pkg(
        "local",
        Some("ghcr.io/org/repo:tag"),
        None
    )));
    assert!(source_skips_integrity_gate(&pkg(
        "some-repo",
        Some("ghcr.io/org/repo:tag"),
        None
    )));
}

#[test]
fn registry_source_is_subject_to_integrity_gate() {
    assert!(!source_skips_integrity_gate(&pkg("soarpkgs", None, None)));
}

#[test]
fn integrity_gate_exemption_is_independent_of_pinned_bsum() {
    assert!(source_skips_integrity_gate(&pkg(
        "local",
        None,
        Some("deadbeef")
    )));
    assert!(!source_skips_integrity_gate(&pkg(
        "soarpkgs",
        None,
        Some("deadbeef")
    )));
}

#[test]
fn another_layout_of_a_download_installs_beside_it() {
    let one = Package {
        pkg_name: "foo".to_owned(),
        version: "1.0".to_owned(),
        ..pkg("local", None, Some("ab12"))
    };
    let other = Package {
        desktop_integration: Some(true),
        ..one.clone()
    };

    assert_eq!(install_dir_name(&one), install_dir_name(&one.clone()));
    assert!(install_dir_name(&one).starts_with("foo-1.0-"));
    assert_ne!(install_dir_name(&one), install_dir_name(&other));
}

/// A core database at `root` holding a pending install into `dir`.
fn pending_at(root: &Path, dir: &Path) -> DieselDatabase {
    let db = DieselDatabase::open_core(root.join("soar.db")).unwrap();
    db.with_conn(|conn| {
        CoreRepository::insert(
            conn,
            &soar_db::models::core::NewPackage {
                repo_name: "local",
                pkg_name: "foo",
                version: "1.0",
                installed_path: &dir.to_string_lossy(),
                installed_date: "2026-12-12 00:00:00",
                profile: "default",
                is_installed: false,
                ..Default::default()
            },
        )
    })
    .unwrap();
    db
}

#[test]
fn a_portable_recipe_uses_the_selected_version_and_expands_all_paths_at_install() {
    let root = tempfile::tempdir().unwrap();
    let entry = root.path().join("soar.stav");
    fs::write(
        &entry,
        r#"
import "soar/host" as host

recipe hello {
  update = github(repo = "example/hello")
  artifact main {
    arch = host.arch
    url = "https://example.com/hello"
  }
  portable {
    path = "$HOME/base/#{self.version}"
    home = "${HOME}/home"
    config = "$HOME/config"
    share = "${HOME}/share"
    cache = "$HOME/cache"
  }
}
"#,
    )
    .unwrap();
    let packages = soar_config::packages::PackagesConfig::load(entry.to_str()).unwrap();
    let declared = packages.resolved_packages().remove(0);
    let at = declared.recipe.as_ref().unwrap().at("2.0").unwrap();
    let target = crate::recipe::target(&declared, Package::default(), &at, None);
    assert_eq!(target.portable.as_deref(), Some("$HOME/base/2.0"));

    let config = Config::default_config_for_mode(&["none"], false);
    let paths = portable_paths(&target, PortableConfig::default(), &config).unwrap();
    let home = soar_utils::path::home_dir();
    let under_home = |suffix: &str| Some(home.join(suffix).display().to_string());
    assert_eq!(paths.path, under_home("base/2.0"));
    assert_eq!(paths.home, under_home("home"));
    assert_eq!(paths.config, under_home("config"));
    assert_eq!(paths.share, under_home("share"));
    assert_eq!(paths.cache, under_home("cache"));
}

#[test]
fn a_missing_portable_variable_reports_the_name_for_the_install_pass() {
    let target = InstallTarget {
        portable_home: Some("${SOAR_UNSET_PORTABLE_TEST}/home".to_owned()),
        ..Default::default()
    };
    for (system, expected) in [
        (false, "SOAR_UNSET_PORTABLE_TEST"),
        (true, "SOAR_SYSTEM_UNSET_PORTABLE_TEST"),
    ] {
        let config = Config::default_config_for_mode(&["none"], system);
        let error = portable_paths(&target, PortableConfig::default(), &config).unwrap_err();
        assert!(matches!(
            error,
            SoarError::PathError(soar_utils::error::PathError::MissingEnvVar { var, .. })
                if var == expected
        ));
    }
}

#[test]
fn portable_paths_keep_empty_defaults_and_never_expand_cli_or_installed_data() {
    let root = tempfile::tempdir().unwrap();
    let db = pending_at(root.path(), &root.path().join("foo"));
    let id = db.with_conn(CoreRepository::list_broken).unwrap()[0].id;
    let saved = "/saved/$HOME";
    db.with_conn(|conn| {
        CoreRepository::upsert_portable(conn, id, None, None, None, Some(saved), None)
    })
    .unwrap();
    let pending = db.with_conn(CoreRepository::list_broken).unwrap().remove(0);
    let mut target = InstallTarget {
        existing_install: Some(pending.into()),
        portable: Some(String::new()),
        ..Default::default()
    };
    let config = Config::default_config_for_mode(&["none"], false);
    let paths = portable_paths(&target, PortableConfig::default(), &config).unwrap();
    assert_eq!(paths.path.as_deref(), Some(""));
    assert_eq!(paths.home, None);
    assert_eq!(paths.share, None);

    target.portable = Some("${unclosed".to_owned());
    let cli = PortableConfig {
        home: Some("/cli/$HOME".to_owned()),
        cache: Some(String::new()),
        ..Default::default()
    };
    assert_eq!(portable_paths(&target, cli.clone(), &config).unwrap(), cli);

    target.existing_install.as_mut().unwrap().is_installed = true;
    let stored = portable_paths(&target, cli.clone(), &config).unwrap();
    assert_eq!(stored.share.as_deref(), Some(saved));
    assert_eq!(stored.path, None);

    target.existing_install.as_mut().unwrap().portable_share = None;
    assert_eq!(
        portable_paths(&target, cli, &config).unwrap(),
        PortableConfig::default()
    );
}

fn pending_count(db: &DieselDatabase) -> usize {
    db.with_conn(CoreRepository::list_broken).unwrap().len()
}

#[test]
fn a_failed_reinstall_into_the_same_directory_puts_the_install_back() {
    let root = tempfile::tempdir().unwrap();
    let dir = root.path().join("foo-1.0-abc");
    fs::create_dir(&dir).unwrap();
    fs::write(dir.join("foo"), "old").unwrap();
    let db = pending_at(root.path(), &dir);

    let set_aside = SetAside::new(&dir, db.clone()).unwrap().unwrap();
    fs::create_dir(&dir).unwrap();
    fs::write(dir.join("partial"), "").unwrap();
    drop(set_aside);

    assert_eq!(fs::read_to_string(dir.join("foo")).unwrap(), "old");
    assert!(!dir.join("partial").exists());
    assert_eq!(pending_count(&db), 0);
    assert!(!root.path().join(".foo-1.0-abc.replaced").exists());
}

#[test]
fn a_completed_reinstall_discards_the_install_it_replaced() {
    let root = tempfile::tempdir().unwrap();
    let dir = root.path().join("foo-1.0-abc");
    fs::create_dir(&dir).unwrap();
    fs::write(dir.join("foo"), "old").unwrap();
    let db = pending_at(root.path(), &dir);

    let set_aside = SetAside::new(&dir, db.clone()).unwrap().unwrap();
    fs::create_dir(&dir).unwrap();
    fs::write(dir.join("foo"), "new").unwrap();
    set_aside.discard();

    assert_eq!(fs::read_to_string(dir.join("foo")).unwrap(), "new");
    assert_eq!(pending_count(&db), 1);
    assert!(!root.path().join(".foo-1.0-abc.replaced").exists());
}

#[test]
fn a_retry_after_an_interrupted_reinstall_keeps_the_install_set_aside() {
    let root = tempfile::tempdir().unwrap();
    let dir = root.path().join("foo-1.0-abc");
    let aside = root.path().join(".foo-1.0-abc.replaced");
    fs::create_dir(&aside).unwrap();
    fs::write(aside.join("foo"), "old").unwrap();
    fs::create_dir(&dir).unwrap();
    fs::write(dir.join(INSTALL_MARKER_FILE), "").unwrap();
    fs::write(dir.join("foo"), "partial").unwrap();
    let db = pending_at(root.path(), &dir);

    let set_aside = SetAside::new(&dir, db.clone()).unwrap().unwrap();
    assert!(!dir.exists());
    fs::create_dir(&dir).unwrap();
    fs::write(dir.join("foo"), "partial again").unwrap();
    drop(set_aside);

    assert_eq!(fs::read_to_string(dir.join("foo")).unwrap(), "old");
    assert!(!aside.exists());
}

#[test]
fn a_retry_after_an_interrupted_discard_keeps_the_complete_install() {
    let root = tempfile::tempdir().unwrap();
    let dir = root.path().join("foo-1.0-abc");
    let aside = root.path().join(".foo-1.0-abc.replaced");
    fs::create_dir(&aside).unwrap();
    fs::write(aside.join("foo"), "old").unwrap();
    fs::create_dir(&dir).unwrap();
    fs::write(dir.join("foo"), "new").unwrap();
    let db = pending_at(root.path(), &dir);

    let set_aside = SetAside::new(&dir, db.clone()).unwrap().unwrap();
    fs::create_dir(&dir).unwrap();
    drop(set_aside);

    assert_eq!(fs::read_to_string(dir.join("foo")).unwrap(), "new");
    assert!(!aside.exists());
}

#[test]
fn nothing_is_set_aside_without_an_install() {
    let root = tempfile::tempdir().unwrap();
    let dir = root.path().join("foo-1.0-abc");
    let db = pending_at(root.path(), &dir);

    assert!(SetAside::new(&dir, db).unwrap().is_none());
}

#[test]
fn a_failed_reinstall_puts_back_the_command_links() {
    let root = tempfile::tempdir().unwrap();
    let dir = root.path().join("foo-1.0-abc");
    let bin = root.path().join("bin");
    fs::create_dir_all(dir.join("bin")).unwrap();
    fs::create_dir(&bin).unwrap();
    fs::write(dir.join("bin/foo"), "old").unwrap();
    std::os::unix::fs::symlink(dir.join("bin/foo"), bin.join("foo")).unwrap();
    let db = pending_at(root.path(), &dir);

    let kept = KeptLinks::new(&bin, &dir, &dir);
    let set_aside = SetAside::new(&dir, db).unwrap().unwrap();
    fs::create_dir(&dir).unwrap();
    fs::remove_file(bin.join("foo")).unwrap();
    std::os::unix::fs::symlink(dir.join("new/foo"), bin.join("foo")).unwrap();
    std::os::unix::fs::symlink(dir.join("new/bar"), bin.join("bar")).unwrap();
    drop(set_aside);
    drop(kept);

    assert_eq!(fs::read_link(bin.join("foo")).unwrap(), dir.join("bin/foo"));
    assert_eq!(fs::read_to_string(bin.join("foo")).unwrap(), "old");
    assert!(!bin.join("bar").is_symlink());
}

#[test]
fn links_into_a_store_reached_another_way_are_kept_while_their_files_are_gone() {
    let root = tempfile::tempdir().unwrap();
    let store = root.path().join("store");
    let bin = root.path().join("bin");
    fs::create_dir_all(&store).unwrap();
    fs::create_dir(&bin).unwrap();
    std::os::unix::fs::symlink(&store, root.path().join("alias")).unwrap();
    let link = bin.join("foo");
    std::os::unix::fs::symlink(store.join("foo-1.0-abc/bin/foo"), &link).unwrap();
    let dir = root.path().join("alias/foo-1.0-abc");

    let kept = KeptLinks::new(&bin, &dir, &dir);
    fs::remove_file(&link).unwrap();
    drop(kept);

    assert_eq!(
        fs::read_link(&link).unwrap(),
        store.join("foo-1.0-abc/bin/foo")
    );
}

#[test]
fn a_failed_install_into_another_directory_puts_back_the_command_links() {
    let root = tempfile::tempdir().unwrap();
    let old = root.path().join("foo-1.0-abc");
    let new = root.path().join("foo-1.0-def");
    let bin = root.path().join("bin");
    fs::create_dir_all(old.join("bin")).unwrap();
    fs::create_dir(&bin).unwrap();
    fs::write(old.join("bin/foo"), "old").unwrap();
    std::os::unix::fs::symlink(old.join("bin/foo"), bin.join("foo")).unwrap();

    let kept = KeptLinks::new(&bin, &old, &new);
    fs::remove_file(bin.join("foo")).unwrap();
    std::os::unix::fs::symlink(new.join("bin/foo"), bin.join("foo")).unwrap();
    std::os::unix::fs::symlink(new.join("bin/bar"), bin.join("bar")).unwrap();
    drop(kept);

    assert_eq!(fs::read_to_string(bin.join("foo")).unwrap(), "old");
    assert!(!bin.join("bar").is_symlink());
}

#[test]
fn a_failed_reinstall_forgets_a_pending_record_under_another_name() {
    let root = tempfile::tempdir().unwrap();
    let store = root.path().join("store");
    let alias = root.path().join("alias");
    fs::create_dir_all(store.join("foo-1.0-abc")).unwrap();
    std::os::unix::fs::symlink(&store, &alias).unwrap();
    fs::write(store.join("foo-1.0-abc/foo"), "old").unwrap();
    let db = pending_at(root.path(), &store.join("foo-1.0-abc"));

    let dir = alias.join("foo-1.0-abc");
    let set_aside = SetAside::new(&dir, db.clone()).unwrap().unwrap();
    fs::create_dir(&dir).unwrap();
    drop(set_aside);

    assert_eq!(fs::read_to_string(dir.join("foo")).unwrap(), "old");
    assert_eq!(pending_count(&db), 0);
}

#[test]
fn a_rollback_leaves_a_command_that_another_install_took() {
    let root = tempfile::tempdir().unwrap();
    let old = root.path().join("foo-1.0-abc");
    let new = root.path().join("foo-1.0-def");
    let other = root.path().join("bar-1.0-abc/bin/foo");
    let bin = root.path().join("bin");
    fs::create_dir_all(old.join("bin")).unwrap();
    fs::create_dir(&bin).unwrap();
    std::os::unix::fs::symlink(old.join("bin/foo"), bin.join("foo")).unwrap();

    let kept = KeptLinks::new(&bin, &old, &new);
    fs::remove_file(bin.join("foo")).unwrap();
    std::os::unix::fs::symlink(&other, bin.join("foo")).unwrap();
    drop(kept);

    assert_eq!(fs::read_link(bin.join("foo")).unwrap(), other);
}

#[test]
fn only_a_new_record_keeps_a_replacement() {
    let root = tempfile::tempdir().unwrap();
    let dir = root.path().join("foo-1.0-abc");
    fs::create_dir(&dir).unwrap();
    let db = DieselDatabase::open_core(root.path().join("soar.db")).unwrap();
    let insert = || {
        db.with_conn(|conn| {
            CoreRepository::insert(
                conn,
                &soar_db::models::core::NewPackage {
                    repo_name: "local",
                    pkg_name: "foo",
                    version: "1.0",
                    installed_path: &dir.to_string_lossy(),
                    installed_date: "2026-12-13 00:00:00",
                    profile: "default",
                    is_installed: true,
                    ..Default::default()
                },
            )
        })
        .unwrap();
    };
    let package = Package {
        pkg_name: "foo".to_owned(),
        repo_name: "local".to_owned(),
        ..Default::default()
    };

    insert();
    assert!(!is_recorded(&db, &package, &dir, Some(1)));
    insert();
    assert!(is_recorded(&db, &package, &dir, Some(1)));
}

#[tokio::test]
async fn invalid_post_install_grants_leave_no_files_or_database_record_on_retry() {
    use soar_config::packages::{PackageHooks, SandboxConfig};

    if !soar_core::sandbox::is_landlock_supported() {
        eprintln!("skipping: Landlock unavailable");
        return;
    }
    let root = tempfile::tempdir().unwrap();
    let bin = root.path().join("bin");
    let packages = root.path().join("packages");
    let source = root.path().join("tool");
    fs::create_dir(&bin).unwrap();
    fs::write(&source, b"\x7fELF\0\0\0\0").unwrap();
    let db = DieselDatabase::open_core(root.path().join("soar.db")).unwrap();
    let mut config = Config::default_config_for_mode(&["none"], true);
    config.bin_path = Some(bin.display().to_string());
    config.profile.get_mut("default").unwrap().packages_path = Some(packages.display().to_string());
    let target = InstallTarget {
        package: Package {
            pkg_name: "post-install-sandbox-test".into(),
            version: "1".into(),
            repo_name: "local".into(),
            download_url: format!("file://{}", source.display()),
            desktop_integration: Some(false),
            ..Default::default()
        },
        profile: Some("default".into()),
        hooks: Some(PackageHooks {
            post_install: Some(":".into()),
            ..Default::default()
        }),
        sandbox: Some(SandboxConfig {
            fs_write: vec!["$SOAR_ABSENT_SANDBOX_TEST/out".into()],
            ..Default::default()
        }),
        ..Default::default()
    };
    assert_eq!(config.get_bin_path().unwrap(), bin);
    assert_eq!(
        config.get_packages_path(target.profile.clone()).unwrap(),
        packages
    );
    let ctx = SoarContext::new(config, Arc::new(soar_events::NullSink));
    for _ in 0..2 {
        let err = install_single_package(
            &ctx,
            &target,
            db.clone(),
            false,
            false,
            PortableConfig::default(),
            InstallMode::Install,
        )
        .await
        .unwrap_err();
        assert!(
            matches!(err, SoarError::SandboxPathRule { ref reason, .. }
            if reason.contains("SOAR_SYSTEM_ABSENT_SANDBOX_TEST")),
            "{err}"
        );
        assert_eq!(db.with_conn(CoreRepository::count).unwrap(), 0);
        assert!(!packages.exists());
        assert_eq!(fs::read_dir(&bin).unwrap().count(), 0);
    }
}

/// Records `url` as installed, under the family it is installed as now.
fn installed_from(db: &DieselDatabase, url: &str) {
    retained_from(db, url, false);
}

fn retained_from(db: &DieselDatabase, url: &str, unlinked: bool) {
    let pkg = UrlPackage::from_url(url, None, None, None, None).unwrap();
    db.with_conn(|conn| {
        CoreRepository::insert(
            conn,
            &soar_db::models::core::NewPackage {
                repo_name: "local",
                pkg_name: &pkg.pkg_name,
                pkg_family: pkg.pkg_family.as_deref(),
                version: &pkg.version,
                download_url: Some(url),
                installed_path: "/packages/beeper",
                installed_date: "2026-06-05 00:00:00",
                profile: "default",
                is_installed: true,
                unlinked,
                ..Default::default()
            },
        )
    })
    .unwrap();
}

fn requested_by(db: &DieselDatabase, url: &str) -> Option<String> {
    let package = UrlPackage::from_url(url, None, None, None, None)
        .unwrap()
        .to_package();
    match resolve_synthetic_target(db, package, &InstallOptions::default()).unwrap() {
        ResolveResult::AlreadyInstalled {
            requested, ..
        } => requested,
        _ => panic!("{url} was not reported as installed"),
    }
}

#[test]
fn a_new_release_url_is_offered_as_a_replacement() {
    let root = tempfile::tempdir().unwrap();
    let db = DieselDatabase::open_core(root.path().join("soar.db")).unwrap();
    installed_from(
        &db,
        "https://dl.example.com/builds/beeper-4.2.892-x86_64.AppImage",
    );

    assert_eq!(
        requested_by(
            &db,
            "https://dl.example.com/builds/beeper-4.3.340-x86_64.AppImage"
        )
        .as_deref(),
        Some("4.3.340")
    );
    assert_eq!(
        requested_by(
            &db,
            "https://dl.example.com/builds/beeper-4.2.892-x86_64.AppImage"
        ),
        None
    );
}

#[test]
fn a_url_of_another_family_installs_as_its_own_package() {
    let root = tempfile::tempdir().unwrap();
    let db = DieselDatabase::open_core(root.path().join("soar.db")).unwrap();
    installed_from(&db, "https://dl.example.com/dl/download?file=a");
    installed_from(
        &db,
        "https://dl.example.com/owner/hello/releases/download/v1.0.0/hello",
    );

    for url in [
        "https://dl.example.com/dl/download?file=b",
        "https://dl.example.com/other/proj/9.9.9/hello",
        "https://other.example.com/hello",
    ] {
        let package = UrlPackage::from_url(url, None, None, None, None)
            .unwrap()
            .to_package();
        for keep in [false, true] {
            let options = InstallOptions {
                keep,
                ..Default::default()
            };
            let ResolveResult::Resolved(targets) =
                resolve_synthetic_target(&db, package.clone(), &options).unwrap()
            else {
                panic!("{url} was taken for an installed package");
            };
            assert!(targets[0].existing_install.is_none(), "{url}");
        }
    }
}

#[test]
fn a_forced_new_release_url_replaces_the_install() {
    let root = tempfile::tempdir().unwrap();
    let db = DieselDatabase::open_core(root.path().join("soar.db")).unwrap();
    installed_from(
        &db,
        "https://dl.example.com/builds/beeper-4.2.892-x86_64.AppImage",
    );
    let package = UrlPackage::from_url(
        "https://dl.example.com/builds/beeper-4.3.340-x86_64.AppImage",
        None,
        None,
        None,
        None,
    )
    .unwrap()
    .to_package();
    let options = InstallOptions {
        force: true,
        ..Default::default()
    };

    let ResolveResult::Resolved(targets) =
        resolve_synthetic_target(&db, package, &options).unwrap()
    else {
        panic!("a forced install was not resolved");
    };
    let existing = targets[0].existing_install.as_ref().unwrap();
    assert_eq!(existing.version, "4.2.892");
    assert_eq!(existing.pkg_family, targets[0].package.pkg_family);
}

#[test]
fn a_kept_older_release_does_not_hide_the_requested_one() {
    let root = tempfile::tempdir().unwrap();
    let db = DieselDatabase::open_core(root.path().join("soar.db")).unwrap();
    retained_from(
        &db,
        "https://dl.example.com/builds/beeper-4.2.892-x86_64.AppImage",
        true,
    );
    installed_from(
        &db,
        "https://dl.example.com/builds/beeper-4.3.340-x86_64.AppImage",
    );

    assert_eq!(
        requested_by(
            &db,
            "https://dl.example.com/builds/beeper-4.3.340-x86_64.AppImage"
        ),
        None
    );
    assert_eq!(
        requested_by(
            &db,
            "https://dl.example.com/builds/beeper-4.2.892-x86_64.AppImage"
        ),
        None
    );

    let package = UrlPackage::from_url(
        "https://dl.example.com/builds/beeper-4.4.0-x86_64.AppImage",
        None,
        None,
        None,
        None,
    )
    .unwrap()
    .to_package();
    let options = InstallOptions {
        force: true,
        ..Default::default()
    };
    let ResolveResult::Resolved(targets) =
        resolve_synthetic_target(&db, package, &options).unwrap()
    else {
        panic!("a forced install was not resolved");
    };
    assert_eq!(
        targets[0].existing_install.as_ref().unwrap().version,
        "4.3.340"
    );
}

#[test]
fn a_url_without_a_version_is_not_offered_as_a_release() {
    let root = tempfile::tempdir().unwrap();
    let db = DieselDatabase::open_core(root.path().join("soar.db")).unwrap();
    installed_from(
        &db,
        "https://dl.example.com/builds/beeper-4.2.892-x86_64.AppImage",
    );

    assert_eq!(
        requested_by(&db, "https://dl.example.com/builds/beeper-x86_64.AppImage"),
        None
    );
}

#[test]
fn a_release_under_another_package_id_is_not_offered_as_a_replacement() {
    let root = tempfile::tempdir().unwrap();
    let db = DieselDatabase::open_core(root.path().join("soar.db")).unwrap();
    let url = "https://dl.example.com/builds/beeper-4.2.892-x86_64.AppImage";
    let pkg = UrlPackage::from_url(url, None, None, None, Some("custom")).unwrap();
    db.with_conn(|conn| {
        CoreRepository::insert(
            conn,
            &soar_db::models::core::NewPackage {
                repo_name: "local",
                pkg_name: &pkg.pkg_name,
                pkg_id: Some("custom"),
                pkg_family: pkg.pkg_family.as_deref(),
                version: &pkg.version,
                download_url: Some(url),
                installed_path: "/packages/beeper",
                installed_date: "2026-06-05 00:00:00",
                profile: "default",
                is_installed: true,
                ..Default::default()
            },
        )
    })
    .unwrap();

    assert_eq!(
        requested_by(
            &db,
            "https://dl.example.com/builds/beeper-4.3.340-x86_64.AppImage"
        ),
        None
    );

    let package = UrlPackage::from_url(
        "https://dl.example.com/builds/beeper-4.3.340-x86_64.AppImage",
        None,
        None,
        None,
        Some("CUSTOM"),
    )
    .unwrap()
    .to_package();
    let ResolveResult::AlreadyInstalled {
        requested, ..
    } = resolve_synthetic_target(&db, package, &InstallOptions::default()).unwrap()
    else {
        panic!("the install under the same package id was not found");
    };
    assert_eq!(requested.as_deref(), Some("4.3.340"));
}

#[test]
fn a_family_differing_only_in_case_is_the_same_package() {
    let root = tempfile::tempdir().unwrap();
    let db = DieselDatabase::open_core(root.path().join("soar.db")).unwrap();
    for (family, version, unlinked) in [("Owner.Tool", "0.9", true), ("OWNER.TOOL", "1.0", false)] {
        db.with_conn(|conn| {
            CoreRepository::insert(
                conn,
                &soar_db::models::core::NewPackage {
                    repo_name: "local",
                    pkg_name: "tool",
                    pkg_family: Some(family),
                    version,
                    installed_path: "/packages/tool",
                    installed_date: "2026-06-05 00:00:00",
                    profile: "default",
                    is_installed: true,
                    unlinked,
                    ..Default::default()
                },
            )
        })
        .unwrap();
    }
    let package = Package {
        pkg_name: "tool".to_owned(),
        pkg_family: Some("owner.tool".to_owned()),
        repo_name: "local".to_owned(),
        version: "1.0".to_owned(),
        ..Default::default()
    };

    assert!(matches!(
        resolve_synthetic_target(&db, package.clone(), &InstallOptions::default()).unwrap(),
        ResolveResult::AlreadyInstalled { .. }
    ));
    let options = InstallOptions {
        force: true,
        keep: true,
        ..Default::default()
    };
    let ResolveResult::Resolved(targets) =
        resolve_synthetic_target(&db, package, &options).unwrap()
    else {
        panic!("a forced install was not resolved");
    };
    assert_eq!(targets[0].package.pkg_family.as_deref(), Some("OWNER.TOOL"));
    assert_eq!(targets[0].existing_install.as_ref().unwrap().version, "1.0");
}

#[test]
fn reinstalling_a_url_keeps_the_family_it_was_installed_under() {
    let root = tempfile::tempdir().unwrap();
    let db = DieselDatabase::open_core(root.path().join("soar.db")).unwrap();
    let url = "https://dl.example.com/builds/beeper-4.2.892-x86_64.AppImage";
    let legacy = "dl.example.com.builds.beeper-4.2.892-x86_64.appimage";
    db.with_conn(|conn| {
        CoreRepository::insert(
            conn,
            &soar_db::models::core::NewPackage {
                repo_name: "local",
                pkg_name: "beeper",
                pkg_family: Some(legacy),
                version: "4.2.892",
                download_url: Some(url),
                installed_path: "/packages/beeper",
                installed_date: "2026-06-05 00:00:00",
                profile: "default",
                is_installed: true,
                ..Default::default()
            },
        )
    })
    .unwrap();
    let package = UrlPackage::from_url(url, None, None, None, None)
        .unwrap()
        .to_package();
    let options = InstallOptions {
        force: true,
        ..Default::default()
    };

    let ResolveResult::Resolved(targets) =
        resolve_synthetic_target(&db, package, &options).unwrap()
    else {
        panic!("a forced install was not resolved");
    };
    assert_eq!(targets[0].package.pkg_family.as_deref(), Some(legacy));
}

#[test]
fn reinstalling_a_url_keeps_the_name_it_was_installed_under() {
    let root = tempfile::tempdir().unwrap();
    let db = DieselDatabase::open_core(root.path().join("soar.db")).unwrap();
    let url = "https://cdn.example/download?file=/alpha/tool";
    db.with_conn(|conn| {
        CoreRepository::insert(
            conn,
            &soar_db::models::core::NewPackage {
                repo_name: "local",
                pkg_name: "tool",
                pkg_family: Some("cdn.example.download?file=.alpha"),
                version: "unknown",
                download_url: Some(url),
                installed_path: "/packages/tool",
                installed_date: "2026-06-05 00:00:00",
                profile: "default",
                is_installed: true,
                ..Default::default()
            },
        )
    })
    .unwrap();
    let package = UrlPackage::from_url(url, None, None, None, None)
        .unwrap()
        .to_package();
    assert_eq!(package.pkg_name, "download");

    let ResolveResult::AlreadyInstalled {
        pkg_name, ..
    } = resolve_synthetic_target(&db, package, &InstallOptions::default()).unwrap()
    else {
        panic!("the install of the same URL was not found");
    };
    assert_eq!(pkg_name, "tool");

    let named = UrlPackage::from_url(url, Some("other"), None, None, None)
        .unwrap()
        .to_package();
    let options = InstallOptions {
        name_override: Some("other".to_owned()),
        ..Default::default()
    };
    let ResolveResult::Resolved(targets) = resolve_synthetic_target(&db, named, &options).unwrap()
    else {
        panic!("a URL installed under another name was not resolved");
    };
    assert_eq!(targets[0].package.pkg_name, "other");
}

#[test]
fn an_empty_download_url_names_no_install() {
    let root = tempfile::tempdir().unwrap();
    let db = DieselDatabase::open_core(root.path().join("soar.db")).unwrap();
    db.with_conn(|conn| {
        CoreRepository::insert(
            conn,
            &soar_db::models::core::NewPackage {
                repo_name: "local",
                pkg_name: "alpha",
                pkg_family: Some("org.alpha"),
                version: "1.0",
                download_url: Some(""),
                installed_path: "/packages/alpha",
                installed_date: "2026-06-05 00:00:00",
                profile: "default",
                is_installed: true,
                ..Default::default()
            },
        )
    })
    .unwrap();
    let package = Package {
        pkg_name: "beta".to_owned(),
        pkg_family: Some("org.beta".to_owned()),
        repo_name: "local".to_owned(),
        version: "1.0".to_owned(),
        ..Default::default()
    };

    let result = resolve_synthetic_target(&db, package, &InstallOptions::default()).unwrap();

    let ResolveResult::Resolved(targets) = result else {
        panic!("another GHCR package was taken for the installed one");
    };
    assert_eq!(targets[0].package.pkg_name, "beta");
}

#[test]
fn an_install_of_the_url_under_another_package_id_is_not_adopted() {
    let root = tempfile::tempdir().unwrap();
    let db = DieselDatabase::open_core(root.path().join("soar.db")).unwrap();
    let url = "https://cdn.example/download?file=/alpha/tool";
    db.with_conn(|conn| {
        CoreRepository::insert(
            conn,
            &soar_db::models::core::NewPackage {
                repo_name: "local",
                pkg_name: "tool",
                pkg_id: Some("custom"),
                version: "unknown",
                download_url: Some(url),
                installed_path: "/packages/tool",
                installed_date: "2026-06-05 00:00:00",
                profile: "default",
                is_installed: true,
                ..Default::default()
            },
        )
    })
    .unwrap();
    let package = UrlPackage::from_url(url, None, None, None, Some("other"))
        .unwrap()
        .to_package();
    let ResolveResult::Resolved(targets) =
        resolve_synthetic_target(&db, package, &InstallOptions::default()).unwrap()
    else {
        panic!("an install under another package id was adopted");
    };
    assert_eq!(targets[0].package.pkg_name, "download");
}

fn kept(db: &DieselDatabase, url: &str) -> ResolveResult {
    let package = UrlPackage::from_url(url, None, None, None, None)
        .unwrap()
        .to_package();
    let options = InstallOptions {
        keep: true,
        ..Default::default()
    };
    resolve_synthetic_target(db, package, &options).unwrap()
}

#[test]
fn a_kept_new_release_url_installs_beside_the_old_one() {
    let root = tempfile::tempdir().unwrap();
    let db = DieselDatabase::open_core(root.path().join("soar.db")).unwrap();
    installed_from(
        &db,
        "https://dl.example.com/builds/beeper-4.2.892-x86_64.AppImage",
    );

    let ResolveResult::Resolved(targets) = kept(
        &db,
        "https://dl.example.com/builds/beeper-4.3.340-x86_64.AppImage",
    ) else {
        panic!("the new release was not installed beside the old one");
    };
    assert_eq!(targets[0].package.version, "4.3.340");
    assert!(targets[0].keep_others);
    assert!(targets[0].existing_install.is_none());
}

#[test]
fn keeping_an_installed_release_url_installs_nothing() {
    let root = tempfile::tempdir().unwrap();
    let db = DieselDatabase::open_core(root.path().join("soar.db")).unwrap();
    let url = "https://dl.example.com/builds/beeper-4.2.892-x86_64.AppImage";
    installed_from(&db, url);

    assert!(matches!(
        kept(&db, url),
        ResolveResult::AlreadyInstalled { .. }
    ));
}

#[test]
fn keeping_asks_for_the_version_being_installed() {
    let package = |version: &str| {
        Package {
            version: version.to_owned(),
            ..Default::default()
        }
    };
    let any = PackageQuery::try_from("foo").unwrap();
    let at_one = PackageQuery::try_from("foo@1.0").unwrap();
    let keep = InstallOptions {
        keep: true,
        ..Default::default()
    };
    let plain = InstallOptions::default();

    assert!(is_requested_version("1.0", &any, &plain, &package("2.0")));
    assert!(!is_requested_version("1.0", &any, &keep, &package("2.0")));
    assert!(is_requested_version("1.0", &any, &keep, &package("1.0")));
    assert!(is_requested_version("1.0", &at_one, &keep, &package("2.0")));
}

#[tokio::test]
async fn a_failed_kept_install_leaves_the_working_command() {
    a_failed_install_leaves_the_working_command(true, None).await;
}

#[tokio::test]
async fn a_failed_install_of_another_family_leaves_the_working_command() {
    a_failed_install_leaves_the_working_command(false, Some("other")).await;
}

async fn a_failed_install_leaves_the_working_command(keep_others: bool, pkg_family: Option<&str>) {
    let root = tempfile::tempdir().unwrap();
    let bin = root.path().join("bin");
    let packages = root.path().join("packages");
    let old = packages.join("tool-1.0-abc");
    let source = root.path().join("tool.AppImage");
    let not_a_dir = root.path().join("home");
    fs::create_dir_all(&old).unwrap();
    fs::create_dir(&bin).unwrap();
    fs::write(old.join("tool"), "old").unwrap();
    std::os::unix::fs::symlink(old.join("tool"), bin.join("tool")).unwrap();
    let mut appimage = [0u8; 809];
    appimage[..4].copy_from_slice(b"\x7fELF");
    appimage[8..11].copy_from_slice(b"AI\x02");
    fs::write(&source, appimage).unwrap();
    fs::write(&not_a_dir, "a file").unwrap();
    let db = DieselDatabase::open_core(root.path().join("soar.db")).unwrap();
    let mut config = Config::default_config_for_mode(&["none"], false);
    config.bin_path = Some(bin.display().to_string());
    config.profile.get_mut("default").unwrap().packages_path = Some(packages.display().to_string());
    let target = InstallTarget {
        package: Package {
            pkg_name: "tool".into(),
            version: "2.0".into(),
            repo_name: "local".into(),
            pkg_family: pkg_family.map(Into::into),
            download_url: format!("file://{}", source.display()),
            desktop_integration: Some(false),
            ..Default::default()
        },
        profile: Some("default".into()),
        keep_others,
        portable_home: Some(not_a_dir.display().to_string()),
        ..Default::default()
    };
    let ctx = SoarContext::new(config, Arc::new(soar_events::NullSink));

    let result = install_single_package(
        &ctx,
        &target,
        db.clone(),
        false,
        false,
        PortableConfig::default(),
        InstallMode::Install,
    )
    .await;

    assert!(result.is_err(), "the install was expected to fail");
    assert_eq!(fs::read_link(bin.join("tool")).unwrap(), old.join("tool"));
}

#[tokio::test]
async fn a_reinstall_retires_the_commands_another_install_shadows() {
    a_shadowed_command_is_retired_by_a_reinstall_beside("2.0").await;
}

#[tokio::test]
async fn a_new_layout_of_a_version_retires_the_commands_another_install_shadows() {
    a_shadowed_command_is_retired_by_a_reinstall_beside("1.0").await;
}

async fn a_shadowed_command_is_retired_by_a_reinstall_beside(active_version: &str) {
    let elf = || {
        let mut bytes = [0u8; 809];
        bytes[..4].copy_from_slice(b"\x7fELF");
        bytes
    };
    let root = tempfile::tempdir().unwrap();
    let bin = root.path().join("bin");
    let packages = root.path().join("packages");
    let source = root.path().join("tool");
    let package = Package {
        pkg_name: "tool".into(),
        version: "1.0".into(),
        repo_name: "local".into(),
        download_url: format!("file://{}", source.display()),
        desktop_integration: Some(false),
        ..Default::default()
    };
    let old = packages.join(install_dir_name(&package));
    let active = packages.join(format!("tool-{active_version}-abc"));
    let shadow = packages.join("legacy-1.0-abc");
    let mut rows = vec![(active_version, &active, false)];
    if active_version != "1.0" {
        rows.push(("1.0", &old, true));
    }
    for (dir, name) in [(&old, "tool"), (&active, "legacy"), (&shadow, "legacy")] {
        if rows.iter().any(|(_, row, _)| *row == dir) || *dir == shadow {
            fs::create_dir_all(dir).unwrap();
            fs::write(dir.join(name), elf()).unwrap();
        }
    }
    fs::create_dir(&bin).unwrap();
    std::os::unix::fs::symlink(active.join("legacy"), bin.join("legacy")).unwrap();
    fs::write(&source, elf()).unwrap();
    let db = DieselDatabase::open_core(root.path().join("soar.db")).unwrap();
    for (version, dir, unlinked) in rows {
        let path = dir.display().to_string();
        db.with_conn(|conn| {
            CoreRepository::insert(
                conn,
                &soar_db::models::core::NewPackage {
                    repo_name: "local",
                    pkg_name: "tool",
                    version,
                    installed_path: &path,
                    installed_date: "2026-06-05 00:00:00",
                    profile: "default",
                    is_installed: true,
                    unlinked,
                    ..Default::default()
                },
            )
        })
        .unwrap();
    }
    let existing_install: Option<InstalledPackage> = db
        .with_conn(|conn| {
            CoreRepository::list_filtered(
                conn,
                None,
                Some("tool"),
                None,
                Some("1.0"),
                None,
                None,
                None,
                None,
            )
        })
        .unwrap()
        .into_iter()
        .map(Into::into)
        .next();
    let mut config = Config::default_config_for_mode(&["none"], false);
    config.bin_path = Some(bin.display().to_string());
    config.profile.get_mut("default").unwrap().packages_path = Some(packages.display().to_string());
    let target = InstallTarget {
        package,
        existing_install,
        profile: Some("default".into()),
        ..Default::default()
    };
    let ctx = SoarContext::new(config, Arc::new(soar_events::NullSink));
    let mut shadowing = PendingCommands::default();
    link_commands(
        &shadow,
        &bin,
        None,
        "legacy",
        "1.0",
        None,
        None,
        None,
        None,
        Some(&mut shadowing),
        false,
    )
    .unwrap();

    install_single_package(
        &ctx,
        &target,
        db.clone(),
        false,
        false,
        PortableConfig::default(),
        InstallMode::Install,
    )
    .await
    .unwrap();
    cleanup(InstallMode::Install, &target, &db, &ctx).unwrap();
    drop(shadowing);

    assert!(!bin.join("legacy").is_symlink());
}

#[test]
fn a_chosen_package_kept_beside_another_version_replaces_nothing() {
    let root = tempfile::tempdir().unwrap();
    let mut config = Config::default_config_for_mode(&["none"], false);
    config.db_path = Some(root.path().join("db").display().to_string());
    let ctx = SoarContext::new(config, Arc::new(soar_events::NullSink));
    ctx.diesel_core_db()
        .unwrap()
        .with_conn(|conn| {
            CoreRepository::insert(
                conn,
                &soar_db::models::core::NewPackage {
                    repo_name: "soarpkgs",
                    pkg_name: "bat",
                    version: "1.0",
                    installed_path: "/packages/bat-1.0",
                    installed_date: "2026-06-05 00:00:00",
                    profile: "default",
                    is_installed: true,
                    ..Default::default()
                },
            )
        })
        .unwrap();
    let chosen = |version: &str| {
        Package {
            pkg_name: "bat".into(),
            repo_name: "soarpkgs".into(),
            version: version.into(),
            ..Default::default()
        }
    };
    let keep = InstallOptions {
        keep: true,
        ..Default::default()
    };

    let target = |result: ResolveResult| {
        match result {
            ResolveResult::Resolved(mut targets) => targets.remove(0),
            _ => panic!("the chosen package did not resolve to an install"),
        }
    };

    let kept = target(target_for(&ctx, chosen("2.0"), None, &keep).unwrap());
    assert!(kept.keep_others);
    assert!(kept.existing_install.is_none());

    assert!(matches!(
        target_for(&ctx, chosen("1.0"), None, &keep).unwrap(),
        ResolveResult::AlreadyInstalled { .. }
    ));
    let forced = InstallOptions {
        keep: true,
        force: true,
        ..Default::default()
    };
    let again = target(target_for(&ctx, chosen("1.0"), None, &forced).unwrap());
    assert_eq!(again.existing_install.unwrap().version, "1.0");

    let replacing =
        target(target_for(&ctx, chosen("2.0"), None, &InstallOptions::default()).unwrap());
    assert!(!replacing.keep_others);
    assert_eq!(replacing.existing_install.unwrap().version, "1.0");

    let mut newer = chosen("3.0");
    newer.snapshots = Some(vec!["1.0".into()]);
    assert!(matches!(
        target_for(&ctx, newer.clone(), Some("1.0"), &keep).unwrap(),
        ResolveResult::AlreadyInstalled { .. }
    ));
    newer.snapshots = Some(vec!["2.0".into()]);
    let snapshot = target(target_for(&ctx, newer.clone(), Some("2.0"), &keep).unwrap());
    assert_eq!(snapshot.package.version, "2.0");
    assert!(snapshot.pinned);

    let named =
        target(target_for(&ctx, newer.clone(), Some("2.0"), &InstallOptions::default()).unwrap());
    assert!(named.keep_others);
    assert!(named.existing_install.is_none());

    assert!(matches!(
        target_for(&ctx, newer, Some("2.5"), &keep).unwrap(),
        ResolveResult::NotFound(_)
    ));
}

#[test]
fn a_kept_reinstall_into_another_directory_replaces_the_old_build() {
    reinstall_into_another_directory(false);
}

#[test]
fn a_kept_reinstall_replaces_a_pinned_build_of_its_version() {
    reinstall_into_another_directory(true);
}

fn reinstall_into_another_directory(pinned: bool) {
    let root = tempfile::tempdir().unwrap();
    let packages = root.path().join("packages");
    let bin = root.path().join("bin");
    let old_dir = packages.join("tool-1.0-abc");
    let new_dir = packages.join("tool-1.0-def");
    for dir in [&old_dir, &new_dir] {
        fs::create_dir_all(dir).unwrap();
        fs::write(dir.join("tool"), "tool").unwrap();
    }
    fs::create_dir(&bin).unwrap();
    let mut config = Config::default_config_for_mode(&["none"], false);
    config.db_path = Some(root.path().join("db").display().to_string());
    config.bin_path = Some(bin.display().to_string());
    config.profile.get_mut("default").unwrap().packages_path = Some(packages.display().to_string());
    let ctx = SoarContext::new(config, Arc::new(soar_events::NullSink));
    let db = ctx.diesel_core_db().unwrap().clone();
    let record = |dir: &Path| {
        let path = dir.display().to_string();
        db.with_conn(|conn| {
            CoreRepository::insert(
                conn,
                &soar_db::models::core::NewPackage {
                    repo_name: "local",
                    pkg_name: "tool",
                    pkg_family: Some("example.com.builds"),
                    version: "1.0",
                    installed_path: &path,
                    installed_date: "2026-06-05 00:00:00",
                    profile: "default",
                    is_installed: true,
                    pinned,
                    ..Default::default()
                },
            )
        })
        .unwrap()
    };
    record(&old_dir);
    record(&new_dir);
    let installed: Vec<InstalledPackage> = db
        .with_conn(|conn| {
            CoreRepository::list_filtered(
                conn,
                None,
                Some("tool"),
                None,
                None,
                None,
                None,
                None,
                Some(SortDirection::Asc),
            )
        })
        .unwrap()
        .into_iter()
        .map(Into::into)
        .collect();
    let target = InstallTarget {
        package: Package {
            pkg_name: "tool".into(),
            pkg_family: Some("example.com.builds".into()),
            version: "1.0".into(),
            repo_name: "local".into(),
            ..Default::default()
        },
        existing_install: Some(installed[0].clone()),
        pinned,
        keep_others: true,
        ..Default::default()
    };

    cleanup(InstallMode::Install, &target, &db, &ctx).unwrap();

    let left: Vec<String> = db
        .with_conn(|conn| {
            CoreRepository::list_filtered(
                conn,
                None,
                Some("tool"),
                None,
                None,
                None,
                None,
                None,
                None,
            )
        })
        .unwrap()
        .into_iter()
        .map(|p| p.installed_path)
        .collect();
    assert_eq!(left, [new_dir.display().to_string()]);
    assert!(!old_dir.exists());
    assert!(new_dir.join("tool").exists());
}

#[tokio::test]
async fn reinstalling_an_inactive_version_makes_it_the_linked_one() {
    let elf = || {
        let mut bytes = [0u8; 809];
        bytes[..4].copy_from_slice(b"\x7fELF");
        bytes
    };
    let root = tempfile::tempdir().unwrap();
    let bin = root.path().join("bin");
    let packages = root.path().join("packages");
    let source = root.path().join("tool");
    let package = Package {
        pkg_name: "tool".into(),
        version: "1.0".into(),
        repo_name: "local".into(),
        download_url: format!("file://{}", source.display()),
        desktop_integration: Some(false),
        ..Default::default()
    };
    // A reinstall of the same download uses the directory it had.
    let old = packages.join(install_dir_name(&package));
    let active = packages.join("tool-2.0-abc");
    for dir in [&old, &active] {
        fs::create_dir_all(dir).unwrap();
        fs::write(dir.join("tool"), elf()).unwrap();
    }
    fs::create_dir(&bin).unwrap();
    std::os::unix::fs::symlink(active.join("tool"), bin.join("tool")).unwrap();
    fs::write(&source, elf()).unwrap();
    let db = DieselDatabase::open_core(root.path().join("soar.db")).unwrap();
    for (version, dir, unlinked) in [("1.0", &old, true), ("2.0", &active, false)] {
        let path = dir.display().to_string();
        db.with_conn(|conn| {
            CoreRepository::insert(
                conn,
                &soar_db::models::core::NewPackage {
                    repo_name: "local",
                    pkg_name: "tool",
                    version,
                    installed_path: &path,
                    installed_date: "2026-06-05 00:00:00",
                    profile: "default",
                    is_installed: true,
                    unlinked,
                    ..Default::default()
                },
            )
        })
        .unwrap();
    }
    let rows = || -> Vec<InstalledPackage> {
        db.with_conn(|conn| {
            CoreRepository::list_filtered(
                conn,
                None,
                Some("tool"),
                None,
                None,
                Some(true),
                None,
                None,
                Some(SortDirection::Asc),
            )
        })
        .unwrap()
        .into_iter()
        .map(Into::into)
        .collect()
    };
    let mut config = Config::default_config_for_mode(&["none"], false);
    config.bin_path = Some(bin.display().to_string());
    config.profile.get_mut("default").unwrap().packages_path = Some(packages.display().to_string());
    let target = InstallTarget {
        package,
        existing_install: rows().into_iter().find(|ip| ip.version == "1.0"),
        profile: Some("default".into()),
        keep_others: true,
        ..Default::default()
    };
    let ctx = SoarContext::new(config, Arc::new(soar_events::NullSink));

    install_single_package(
        &ctx,
        &target,
        db.clone(),
        false,
        false,
        PortableConfig::default(),
        InstallMode::Install,
    )
    .await
    .unwrap();

    let linked: Vec<(String, bool)> = rows()
        .into_iter()
        .map(|ip| (ip.version, ip.unlinked))
        .collect();
    assert!(linked.contains(&("1.0".to_owned(), false)), "{linked:?}");
    assert!(linked.contains(&("2.0".to_owned(), true)), "{linked:?}");
    assert!(
        fs::read_link(bin.join("tool"))
            .unwrap()
            .starts_with(&packages)
    );
    assert!(
        !fs::read_link(bin.join("tool"))
            .unwrap()
            .starts_with(&active)
    );
}

#[tokio::test]
async fn a_reinstall_of_a_pinned_build_keeps_the_pin() {
    let elf = || {
        let mut bytes = [0u8; 809];
        bytes[..4].copy_from_slice(b"\x7fELF");
        bytes
    };
    let root = tempfile::tempdir().unwrap();
    let bin = root.path().join("bin");
    let packages = root.path().join("packages");
    let source = root.path().join("tool");
    fs::create_dir(&bin).unwrap();
    fs::write(&source, elf()).unwrap();
    let old = packages.join("tool-2.0-old");
    fs::create_dir_all(&old).unwrap();
    fs::write(old.join("tool"), elf()).unwrap();
    let db = DieselDatabase::open_core(root.path().join("soar.db")).unwrap();
    let path = old.display().to_string();
    db.with_conn(|conn| {
        CoreRepository::insert(
            conn,
            &soar_db::models::core::NewPackage {
                repo_name: "local",
                pkg_name: "tool",
                version: "2.0",
                installed_path: &path,
                installed_date: "2026-06-05 00:00:00",
                profile: "default",
                is_installed: true,
                pinned: true,
                ..Default::default()
            },
        )
    })
    .unwrap();
    let rows = || -> Vec<InstalledPackage> {
        db.with_conn(|conn| {
            CoreRepository::list_filtered(
                conn,
                None,
                Some("tool"),
                None,
                None,
                Some(true),
                None,
                None,
                None,
            )
        })
        .unwrap()
        .into_iter()
        .map(Into::into)
        .collect()
    };
    let mut config = Config::default_config_for_mode(&["none"], false);
    config.bin_path = Some(bin.display().to_string());
    config.profile.get_mut("default").unwrap().packages_path = Some(packages.display().to_string());
    let target = InstallTarget {
        package: Package {
            pkg_name: "tool".into(),
            version: "2.0".into(),
            repo_name: "local".into(),
            download_url: format!("file://{}", source.display()),
            desktop_integration: Some(false),
            ..Default::default()
        },
        existing_install: rows().pop(),
        profile: Some("default".into()),
        keep_others: true,
        ..Default::default()
    };
    let ctx = SoarContext::new(config, Arc::new(soar_events::NullSink));

    install_single_package(
        &ctx,
        &target,
        db.clone(),
        false,
        false,
        PortableConfig::default(),
        InstallMode::Install,
    )
    .await
    .unwrap();

    let new = rows()
        .into_iter()
        .find(|ip| ip.installed_path != path)
        .unwrap();
    assert!(new.pinned);
}

#[test]
fn a_kept_install_from_another_host_replaces_nothing() {
    let root = tempfile::tempdir().unwrap();
    let db = DieselDatabase::open_core(root.path().join("soar.db")).unwrap();
    installed_from(&db, "https://a.example.com/tool-1.0-x86_64.AppImage");
    let package = UrlPackage::from_url(
        "https://b.example.com/tool-1.0-x86_64.AppImage",
        None,
        None,
        None,
        None,
    )
    .unwrap()
    .to_package();
    let options = InstallOptions {
        keep: true,
        force: true,
        ..Default::default()
    };

    let ResolveResult::Resolved(targets) =
        resolve_synthetic_target(&db, package, &options).unwrap()
    else {
        panic!("the install from the other host did not resolve");
    };
    assert!(targets[0].existing_install.is_none());
}

#[test]
fn a_kept_release_need_not_be_numbered() {
    let root = tempfile::tempdir().unwrap();
    let db = DieselDatabase::open_core(root.path().join("soar.db")).unwrap();
    let release = |tag: &str| {
        UrlPackage::from_remote(&format!("ghcr.io/owner/tool:{tag}"), None, None, None, None)
            .unwrap()
            .to_package()
    };
    let installed = release("1.0");
    db.with_conn(|conn| {
        CoreRepository::insert(
            conn,
            &soar_db::models::core::NewPackage {
                repo_name: "local",
                pkg_name: &installed.pkg_name,
                pkg_family: installed.pkg_family.as_deref(),
                version: &installed.version,
                installed_path: "/packages/tool",
                installed_date: "2026-06-05 00:00:00",
                profile: "default",
                is_installed: true,
                ..Default::default()
            },
        )
    })
    .unwrap();
    let keep = InstallOptions {
        keep: true,
        ..Default::default()
    };

    let ResolveResult::Resolved(targets) =
        resolve_synthetic_target(&db, release("nightly"), &keep).unwrap()
    else {
        panic!("the nightly release was not installed beside 1.0");
    };
    assert_eq!(targets[0].package.version, "nightly");
    assert!(targets[0].existing_install.is_none());
    assert!(matches!(
        resolve_synthetic_target(&db, release("nightly"), &InstallOptions::default()).unwrap(),
        ResolveResult::AlreadyInstalled {
            requested: None,
            ..
        }
    ));
    let mut unversioned = release("nightly");
    unversioned.version = "unknown".into();
    assert!(matches!(
        resolve_synthetic_target(&db, unversioned, &keep).unwrap(),
        ResolveResult::AlreadyInstalled { .. }
    ));
}

#[test]
fn a_reinstall_from_the_same_url_keeps_the_package_id() {
    let root = tempfile::tempdir().unwrap();
    let db = DieselDatabase::open_core(root.path().join("soar.db")).unwrap();
    let url = "https://dl.example.com/builds/tool-1.0-x86_64.AppImage";
    let pkg = UrlPackage::from_url(url, None, None, None, None).unwrap();
    db.with_conn(|conn| {
        CoreRepository::insert(
            conn,
            &soar_db::models::core::NewPackage {
                repo_name: "local",
                pkg_id: Some("custom"),
                pkg_name: &pkg.pkg_name,
                pkg_family: pkg.pkg_family.as_deref(),
                version: &pkg.version,
                download_url: Some(url),
                installed_path: "/packages/tool",
                installed_date: "2026-06-05 00:00:00",
                profile: "default",
                is_installed: true,
                ..Default::default()
            },
        )
    })
    .unwrap();
    let options = InstallOptions {
        force: true,
        ..Default::default()
    };

    let ResolveResult::Resolved(targets) =
        resolve_synthetic_target(&db, pkg.to_package(), &options).unwrap()
    else {
        panic!("the forced reinstall did not resolve");
    };
    assert_eq!(targets[0].package.pkg_id.as_deref(), Some("custom"));
    assert_eq!(
        targets[0]
            .existing_install
            .as_ref()
            .unwrap()
            .pkg_id
            .as_deref(),
        Some("custom")
    );
}

#[test]
fn a_reinstall_from_a_url_installed_twice_keeps_the_active_install() {
    let root = tempfile::tempdir().unwrap();
    let db = DieselDatabase::open_core(root.path().join("soar.db")).unwrap();
    let url = "https://dl.example.com/builds/tool-1.0-x86_64.AppImage";
    let pkg = UrlPackage::from_url(url, None, None, None, None).unwrap();
    for (id, version, unlinked) in [
        ("inactive", pkg.version.as_str(), true),
        ("active", pkg.version.as_str(), false),
        ("retained", "0.9", true),
    ] {
        db.with_conn(|conn| {
            CoreRepository::insert(
                conn,
                &soar_db::models::core::NewPackage {
                    repo_name: "local",
                    pkg_id: Some(id),
                    pkg_name: &pkg.pkg_name,
                    pkg_family: pkg.pkg_family.as_deref(),
                    version,
                    download_url: Some(url),
                    installed_path: "/packages/tool",
                    installed_date: "2026-06-05 00:00:00",
                    profile: "default",
                    is_installed: true,
                    unlinked,
                    ..Default::default()
                },
            )
        })
        .unwrap();
    }
    let options = InstallOptions {
        force: true,
        ..Default::default()
    };

    let ResolveResult::Resolved(targets) =
        resolve_synthetic_target(&db, pkg.to_package(), &options).unwrap()
    else {
        panic!("the forced reinstall did not resolve");
    };
    assert_eq!(targets[0].package.pkg_id.as_deref(), Some("active"));

    let mut older = pkg.to_package();
    older.version = "0.9".into();
    let ResolveResult::Resolved(targets) = resolve_synthetic_target(&db, older, &options).unwrap()
    else {
        panic!("the forced reinstall of 0.9 did not resolve");
    };
    assert_eq!(targets[0].package.pkg_id.as_deref(), Some("retained"));
}

fn build(version: &str, date: Option<&str>) -> Package {
    Package {
        pkg_name: "basiliskii".into(),
        repo_name: "soarpkgs".into(),
        version: version.into(),
        build_date: date.map(String::from),
        ..Default::default()
    }
}

fn newest_version(packages: Vec<Package>) -> Vec<String> {
    newest_per_identity(packages)
        .into_iter()
        .map(|p| p.version)
        .collect()
}

#[test]
fn the_latest_dated_commit_hash_stands_for_the_package() {
    let builds = vec![
        build("0407cbd51", Some("2026-11-22T18:51:17Z")),
        build("639a8dfb4", Some("2026-12-02T07:45:22Z")),
        build("f532be3d3", Some("2026-10-22T17:17:34Z")),
    ];
    assert_eq!(newest_version(builds), ["639a8dfb4"]);
}

#[test]
fn undated_commit_hashes_keep_the_first_row() {
    let builds = vec![build("0407cbd51", None), build("639a8dfb4", None)];
    assert_eq!(newest_version(builds), ["0407cbd51"]);
}

#[test]
fn an_undated_commit_hash_ranks_below_dated_ones() {
    let builds = vec![
        build("0407cbd51", None),
        build("f532be3d3", Some("2026-10-22T17:17:34Z")),
        build("639a8dfb4", Some("2026-12-02T07:45:22Z")),
    ];
    assert_eq!(newest_version(builds), ["639a8dfb4"]);
}

/// A local install of `tool` at `version`, from a file whose checksum is not
/// `bsum` unless `bsum` is `None`.
fn local_tool(root: &Path, version: &str, bsum: Option<&str>) -> (SoarContext, InstallTarget) {
    let bin = root.join("bin");
    let packages = root.join("packages");
    let source = root.join("tool");
    fs::create_dir_all(&bin).unwrap();
    let mut elf = [0u8; 809];
    elf[..4].copy_from_slice(b"\x7fELF");
    fs::write(&source, elf).unwrap();
    let mut config = Config::default_config_for_mode(&["none"], false);
    config.bin_path = Some(bin.display().to_string());
    config.profile.get_mut("default").unwrap().packages_path = Some(packages.display().to_string());
    let target = InstallTarget {
        package: Package {
            pkg_name: "tool".into(),
            version: version.into(),
            repo_name: "local".into(),
            download_url: format!("file://{}", source.display()),
            bsum: bsum.map(Into::into),
            desktop_integration: Some(false),
            ..Default::default()
        },
        profile: Some("default".into()),
        ..Default::default()
    };
    let ctx = SoarContext::new(config, Arc::new(soar_events::NullSink));
    (ctx, target)
}

fn entries(dir: &Path) -> Vec<PathBuf> {
    fs::read_dir(dir)
        .map(|d| d.flatten().map(|e| e.path()).collect())
        .unwrap_or_default()
}

const WRONG_BSUM: &str = "0000000000000000000000000000000000000000000000000000000000000000";

#[tokio::test]
async fn a_failed_install_leaves_no_record_or_directory() {
    let root = tempfile::tempdir().unwrap();
    let db = DieselDatabase::open_core(root.path().join("soar.db")).unwrap();
    let (ctx, target) = local_tool(root.path(), "1.0", Some(WRONG_BSUM));

    let result = install_single_package(
        &ctx,
        &target,
        db.clone(),
        false,
        false,
        PortableConfig::default(),
        InstallMode::Install,
    )
    .await;

    assert!(result.is_err(), "the install was expected to fail");
    assert_eq!(db.with_conn(CoreRepository::count).unwrap(), 0);
    assert_eq!(
        entries(&root.path().join("packages")),
        Vec::<PathBuf>::new()
    );
}

#[tokio::test]
async fn a_failed_update_leaves_only_the_working_install() {
    let root = tempfile::tempdir().unwrap();
    let old = root.path().join("packages/tool-1.0-old");
    fs::create_dir_all(&old).unwrap();
    fs::write(old.join("tool"), "old").unwrap();
    let db = DieselDatabase::open_core(root.path().join("soar.db")).unwrap();
    let path = old.display().to_string();
    db.with_conn(|conn| {
        CoreRepository::insert(
            conn,
            &soar_db::models::core::NewPackage {
                repo_name: "local",
                pkg_name: "tool",
                version: "1.0",
                installed_path: &path,
                installed_date: "2026-12-16 00:00:00",
                profile: "default",
                is_installed: true,
                ..Default::default()
            },
        )
    })
    .unwrap();
    let existing: InstalledPackage = db
        .with_conn(|conn| {
            CoreRepository::list_filtered(conn, None, None, None, None, None, None, None, None)
        })
        .unwrap()
        .pop()
        .unwrap()
        .into();
    let (ctx, mut target) = local_tool(root.path(), "2.0", Some(WRONG_BSUM));
    target.existing_install = Some(existing);

    let result = install_single_package(
        &ctx,
        &target,
        db.clone(),
        false,
        false,
        PortableConfig::default(),
        InstallMode::Update,
    )
    .await;

    assert!(result.is_err(), "the update was expected to fail");
    assert_eq!(db.with_conn(CoreRepository::count).unwrap(), 1);
    assert_eq!(pending_count(&db), 0);
    assert_eq!(entries(&root.path().join("packages")), vec![old.clone()]);
    assert_eq!(fs::read_to_string(old.join("tool")).unwrap(), "old");
}

/// A failed install with a partial download and the given checkpoint ETag.
/// Returns `None` where the filesystem cannot store a checkpoint.
fn fail_with_checkpoint(
    etag: Option<&str>,
) -> Option<(tempfile::TempDir, PathBuf, DieselDatabase)> {
    let root = tempfile::tempdir().unwrap();
    let dir = root.path().join("foo-1.0-abc");
    fs::create_dir(&dir).unwrap();
    let partial = dir.join("foo");
    fs::write(&partial, "part").unwrap();
    let resume = soar_dl::types::ResumeInfo {
        downloaded: 4,
        total: 8,
        etag: etag.map(String::from),
        last_modified: None,
        segments: None,
    };
    if let Err(err) = soar_dl::xattr::write_resume(&partial, &resume) {
        eprintln!("skipping: no extended attributes here: {err}");
        return None;
    }
    let db = pending_at(root.path(), &dir);

    let config = Config::default_config_for_mode(&["none"], false);
    drop(PendingInstall::new(&dir, db.clone(), config));
    Some((root, dir, db))
}

#[test]
fn a_failed_install_keeps_a_download_it_can_resume() {
    let Some((_root, dir, db)) = fail_with_checkpoint(Some("\"v1\"")) else {
        return;
    };
    assert_eq!(fs::read_to_string(dir.join("foo")).unwrap(), "part");
    assert_eq!(pending_count(&db), 1);
}

#[test]
fn a_failed_install_drops_a_checkpoint_without_a_strong_etag() {
    for etag in [None, Some("W/\"v1\"")] {
        let Some((_root, dir, db)) = fail_with_checkpoint(etag) else {
            return;
        };
        assert!(!dir.exists(), "{etag:?}");
        assert_eq!(pending_count(&db), 0, "{etag:?}");
    }
}

#[tokio::test]
async fn a_retry_with_nothing_to_resume_starts_over() {
    let root = tempfile::tempdir().unwrap();
    let db = DieselDatabase::open_core(root.path().join("soar.db")).unwrap();
    let (ctx, mut target) = local_tool(root.path(), "1.0", None);
    let dir = root
        .path()
        .join("packages")
        .join(install_dir_name(&target.package));
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("leftover"), "from the failed attempt").unwrap();
    let marker = InstallMarker {
        pkg_id: None,
        version: "1.0".into(),
        bsum: None,
    };
    fs::write(
        dir.join(INSTALL_MARKER_FILE),
        serde_json::to_string(&marker).unwrap(),
    )
    .unwrap();
    let path = dir.display().to_string();
    db.with_conn(|conn| {
        CoreRepository::insert(
            conn,
            &soar_db::models::core::NewPackage {
                repo_name: "local",
                pkg_name: "tool",
                version: "1.0",
                installed_path: &path,
                installed_date: "2026-12-16 00:00:00",
                profile: "default",
                is_installed: false,
                ..Default::default()
            },
        )
    })
    .unwrap();
    let existing: InstalledPackage = db
        .with_conn(|conn| {
            CoreRepository::list_filtered(conn, None, None, None, None, None, None, None, None)
        })
        .unwrap()
        .pop()
        .unwrap()
        .into();
    target.existing_install = Some(existing);

    install_single_package(
        &ctx,
        &target,
        db.clone(),
        false,
        false,
        PortableConfig::default(),
        InstallMode::Install,
    )
    .await
    .unwrap();

    assert!(!dir.join("leftover").exists());
    assert!(dir.join("tool").is_file());
}

#[tokio::test]
async fn a_failed_install_removes_the_command_it_linked() {
    let root = tempfile::tempdir().unwrap();
    let db = DieselDatabase::open_core(root.path().join("soar.db")).unwrap();
    let (ctx, mut target) = local_tool(root.path(), "1.0", None);
    let mut appimage = [0u8; 809];
    appimage[..4].copy_from_slice(b"\x7fELF");
    appimage[8..11].copy_from_slice(b"AI\x02");
    fs::write(root.path().join("tool"), appimage).unwrap();
    let not_a_dir = root.path().join("home");
    fs::write(&not_a_dir, "a file").unwrap();
    target.portable_home = Some(not_a_dir.display().to_string());

    let result = install_single_package(
        &ctx,
        &target,
        db.clone(),
        false,
        false,
        PortableConfig::default(),
        InstallMode::Install,
    )
    .await;

    assert!(result.is_err(), "the install was expected to fail");
    assert!(root.path().join("bin/tool").symlink_metadata().is_err());
    assert_eq!(db.with_conn(CoreRepository::count).unwrap(), 0);
    assert_eq!(
        entries(&root.path().join("packages")),
        Vec::<PathBuf>::new()
    );
    assert_eq!(fs::read_to_string(&not_a_dir).unwrap(), "a file");
}

#[tokio::test]
async fn a_file_soar_does_not_own_leaves_the_install_without_that_command() {
    let root = tempfile::tempdir().unwrap();
    let db = DieselDatabase::open_core(root.path().join("soar.db")).unwrap();
    let (ctx, mut target) = local_tool(root.path(), "1.0", None);
    target.package.files = Some(vec![soar_db::models::types::PackageFile {
        source: String::new(),
        to: "bin/tl".into(),
        alias: Vec::new(),
        env: Vec::new(),
    }]);
    let mine = root.path().join("bin/tl");
    fs::write(&mine, "mine").unwrap();

    let (dir, symlinks, _) = install_single_package(
        &ctx,
        &target,
        db.clone(),
        false,
        false,
        PortableConfig::default(),
        InstallMode::Install,
    )
    .await
    .unwrap();

    assert!(symlinks.is_empty());
    assert_eq!(fs::read_to_string(&mine).unwrap(), "mine");
    assert!(dir.join("bin/tl").is_file());
    assert_eq!(pending_count(&db), 0);
}

#[tokio::test]
async fn a_failed_install_leaves_a_directory_it_did_not_create() {
    let root = tempfile::tempdir().unwrap();
    let db = DieselDatabase::open_core(root.path().join("soar.db")).unwrap();
    let (ctx, target) = local_tool(root.path(), "1.0", Some(WRONG_BSUM));
    let dir = root
        .path()
        .join("packages")
        .join(install_dir_name(&target.package));
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("kept"), "not from this attempt").unwrap();

    for _ in 0..2 {
        let error = install_single_package(
            &ctx,
            &target,
            db.clone(),
            false,
            false,
            PortableConfig::default(),
            InstallMode::Install,
        )
        .await
        .unwrap_err();

        assert!(error.to_string().contains("not created by soar"), "{error}");
        assert_eq!(
            fs::read_to_string(dir.join("kept")).unwrap(),
            "not from this attempt"
        );
        assert!(InstallMarker::read_from_dir(&dir).is_none());
        assert_eq!(db.with_conn(CoreRepository::count).unwrap(), 0);
        assert_eq!(pending_count(&db), 0);
    }
}

#[tokio::test]
async fn a_blocked_command_keeps_the_portable_setup_of_its_binary() {
    let root = tempfile::tempdir().unwrap();
    let db = DieselDatabase::open_core(root.path().join("soar.db")).unwrap();
    let (ctx, mut target) = local_tool(root.path(), "1.0", None);
    let mut appimage = [0u8; 809];
    appimage[..4].copy_from_slice(b"\x7fELF");
    appimage[8..11].copy_from_slice(b"AI\x02");
    fs::write(root.path().join("tool"), appimage).unwrap();
    fs::write(root.path().join("bin/tool"), "mine").unwrap();
    let data = root.path().join("data");
    target.portable_home = Some(data.display().to_string());

    let (dir, symlinks, _) = install_single_package(
        &ctx,
        &target,
        db.clone(),
        false,
        false,
        PortableConfig::default(),
        InstallMode::Install,
    )
    .await
    .unwrap();

    assert!(symlinks.is_empty());
    assert_eq!(
        fs::read_to_string(root.path().join("bin/tool")).unwrap(),
        "mine"
    );
    assert!(dir.join("tool.home").is_symlink());
}

#[tokio::test]
async fn a_blocked_command_fails_a_portable_install_with_no_default_binary() {
    let root = tempfile::tempdir().unwrap();
    let db = DieselDatabase::open_core(root.path().join("soar.db")).unwrap();
    let (ctx, mut target) = local_tool(root.path(), "1.0", None);
    target.package.files = Some(vec![soar_db::models::types::PackageFile {
        source: String::new(),
        to: "bin/tl".into(),
        alias: Vec::new(),
        env: Vec::new(),
    }]);
    let mine = root.path().join("bin/tl");
    fs::write(&mine, "mine").unwrap();
    target.portable_home = Some(root.path().join("data").display().to_string());

    let error = install_single_package(
        &ctx,
        &target,
        db.clone(),
        false,
        false,
        PortableConfig::default(),
        InstallMode::Install,
    )
    .await
    .unwrap_err();

    assert!(error.to_string().contains("portable setup"), "{error}");
    assert_eq!(fs::read_to_string(&mine).unwrap(), "mine");
    assert_eq!(db.with_conn(CoreRepository::count).unwrap(), 0);
    assert_eq!(
        entries(&root.path().join("packages")),
        Vec::<PathBuf>::new()
    );
}

#[tokio::test]
async fn an_install_records_itself_when_its_pending_snapshot_is_gone() {
    let root = tempfile::tempdir().unwrap();
    let db = DieselDatabase::open_core(root.path().join("soar.db")).unwrap();
    let (ctx, mut target) = local_tool(root.path(), "1.0", None);
    let dir = root
        .path()
        .join("packages")
        .join(install_dir_name(&target.package));
    let path = dir.display().to_string();
    let id = db
        .with_conn(|conn| {
            CoreRepository::insert(
                conn,
                &soar_db::models::core::NewPackage {
                    repo_name: "local",
                    pkg_name: "tool",
                    version: "1.0",
                    installed_path: &path,
                    installed_date: "2026-12-16 00:00:00",
                    profile: "default",
                    is_installed: false,
                    ..Default::default()
                },
            )
        })
        .unwrap();
    let existing: InstalledPackage = db
        .with_conn(|conn| {
            CoreRepository::list_filtered(conn, None, None, None, None, None, None, None, None)
        })
        .unwrap()
        .pop()
        .unwrap()
        .into();
    target.existing_install = Some(existing);
    db.with_conn(|conn| CoreRepository::delete(conn, id))
        .unwrap();

    install_single_package(
        &ctx,
        &target,
        db.clone(),
        false,
        false,
        PortableConfig::default(),
        InstallMode::Install,
    )
    .await
    .unwrap();

    let rows = db
        .with_conn(|conn| {
            CoreRepository::list_filtered(conn, None, None, None, None, None, None, None, None)
        })
        .unwrap();
    assert_eq!(rows.len(), 1);
    assert!(rows[0].is_installed);
}

#[tokio::test]
async fn a_pending_install_finished_by_another_run_is_left_alone() {
    let root = tempfile::tempdir().unwrap();
    let db = DieselDatabase::open_core(root.path().join("soar.db")).unwrap();
    let (ctx, mut target) = local_tool(root.path(), "1.0", None);
    let dir = root
        .path()
        .join("packages")
        .join(install_dir_name(&target.package));
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("tool"), "installed").unwrap();
    let path = dir.display().to_string();
    db.with_conn(|conn| {
        CoreRepository::insert(
            conn,
            &soar_db::models::core::NewPackage {
                repo_name: "local",
                pkg_name: "tool",
                version: "1.0",
                installed_path: &path,
                installed_date: "2026-12-16 00:00:00",
                profile: "default",
                is_installed: true,
                ..Default::default()
            },
        )
    })
    .unwrap();
    let mut snapshot: InstalledPackage = db
        .with_conn(|conn| {
            CoreRepository::list_filtered(conn, None, None, None, None, None, None, None, None)
        })
        .unwrap()
        .pop()
        .unwrap()
        .into();
    snapshot.is_installed = false;
    target.existing_install = Some(snapshot);

    let (installed_dir, _, _) = install_single_package(
        &ctx,
        &target,
        db.clone(),
        false,
        false,
        PortableConfig::default(),
        InstallMode::Install,
    )
    .await
    .unwrap();

    assert_eq!(installed_dir, PathBuf::new());
    assert_eq!(fs::read_to_string(dir.join("tool")).unwrap(), "installed");
}

#[tokio::test]
async fn a_pending_record_elsewhere_does_not_clear_a_foreign_directory() {
    let root = tempfile::tempdir().unwrap();
    let db = DieselDatabase::open_core(root.path().join("soar.db")).unwrap();
    let (ctx, mut target) = local_tool(root.path(), "1.0", None);
    let dir = root
        .path()
        .join("packages")
        .join(install_dir_name(&target.package));
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("kept"), "not from soar").unwrap();
    let elsewhere = root.path().join("old-packages/tool").display().to_string();
    db.with_conn(|conn| {
        CoreRepository::insert(
            conn,
            &soar_db::models::core::NewPackage {
                repo_name: "local",
                pkg_name: "tool",
                version: "1.0",
                installed_path: &elsewhere,
                installed_date: "2026-12-16 00:00:00",
                profile: "default",
                is_installed: false,
                ..Default::default()
            },
        )
    })
    .unwrap();
    let existing: InstalledPackage = db
        .with_conn(|conn| {
            CoreRepository::list_filtered(conn, None, None, None, None, None, None, None, None)
        })
        .unwrap()
        .pop()
        .unwrap()
        .into();
    target.existing_install = Some(existing);

    let error = install_single_package(
        &ctx,
        &target,
        db.clone(),
        false,
        false,
        PortableConfig::default(),
        InstallMode::Install,
    )
    .await
    .unwrap_err();

    assert!(error.to_string().contains("not created by soar"), "{error}");
    assert_eq!(
        fs::read_to_string(dir.join("kept")).unwrap(),
        "not from soar"
    );
}

#[tokio::test]
async fn the_last_kept_version_takes_the_desktop_entry_and_use_gives_it_back() {
    let root = tempfile::tempdir().unwrap();
    let applications = root.path().join("applications");
    fs::create_dir_all(&applications).unwrap();
    let mut config = local_tool(root.path(), "1.0", None).0.config().clone();
    config.desktop_path = Some(applications.display().to_string());
    config.db_path = Some(root.path().join("db").display().to_string());
    let ctx = SoarContext::new(config, Arc::new(soar_events::NullSink));
    let db = ctx.diesel_core_db().unwrap().clone();
    let mut dirs = Vec::new();
    for version in ["1.0", "2.0"] {
        let (_, mut target) = local_tool(root.path(), version, None);
        target.package.desktop_integration = None;
        target.keep_others = true;
        target.hooks = Some(soar_config::packages::PackageHooks {
            post_extract: Some(
                "printf '[Desktop Entry]\\nType=Application\\nName=Tool\\nExec=tool\\n' \
                 > \"$INSTALL_DIR/tool.desktop\""
                    .into(),
            ),
            ..Default::default()
        });
        let (dir, _, _) = install_single_package(
            &ctx,
            &target,
            db.clone(),
            false,
            false,
            PortableConfig::default(),
            InstallMode::Install,
        )
        .await
        .unwrap();
        dirs.push(dir);
    }
    let entry = applications.join("tool-soar.desktop");
    assert_eq!(fs::read_link(&entry).unwrap(), dirs[1].join("tool.desktop"));

    let first = db
        .with_conn(|conn| {
            CoreRepository::list_filtered(conn, None, None, None, None, None, None, None, None)
        })
        .unwrap()
        .into_iter()
        .find(|p| p.version == "1.0")
        .unwrap();
    crate::switch::switch_variant(&ctx, first.id as u64)
        .await
        .unwrap();

    assert_eq!(fs::read_link(&entry).unwrap(), dirs[0].join("tool.desktop"));
}

fn recorded_desktop_integration(db: &DieselDatabase, version: &str) -> Option<bool> {
    db.with_conn(|conn| {
        CoreRepository::list_filtered(conn, None, None, None, None, None, None, None, None)
    })
    .unwrap()
    .into_iter()
    .find(|p| p.version == version && p.is_installed)
    .unwrap()
    .desktop_integration
}

#[tokio::test]
async fn a_release_keeps_the_desktop_integration_of_the_install_it_replaces() {
    let root = tempfile::tempdir().unwrap();
    let db = DieselDatabase::open_core(root.path().join("soar.db")).unwrap();
    let (ctx, mut target) = local_tool(root.path(), "1.0", None);
    target.desktop_integration = Some(false);
    install_single_package(
        &ctx,
        &target,
        db.clone(),
        false,
        false,
        PortableConfig::default(),
        InstallMode::Install,
    )
    .await
    .unwrap();
    assert_eq!(recorded_desktop_integration(&db, "1.0"), Some(false));

    let (_, mut next) = local_tool(root.path(), "2.0", None);
    next.existing_install = Some(
        db.with_conn(|conn| {
            CoreRepository::list_filtered(conn, None, None, None, None, None, None, None, None)
        })
        .unwrap()
        .pop()
        .unwrap()
        .into(),
    );
    install_single_package(
        &ctx,
        &next,
        db.clone(),
        false,
        false,
        PortableConfig::default(),
        InstallMode::Update,
    )
    .await
    .unwrap();

    assert_eq!(recorded_desktop_integration(&db, "2.0"), Some(false));
}

#[tokio::test]
async fn an_install_that_does_not_say_records_no_desktop_integration() {
    let root = tempfile::tempdir().unwrap();
    let db = DieselDatabase::open_core(root.path().join("soar.db")).unwrap();
    let (ctx, target) = local_tool(root.path(), "1.0", None);
    install_single_package(
        &ctx,
        &target,
        db.clone(),
        false,
        false,
        PortableConfig::default(),
        InstallMode::Install,
    )
    .await
    .unwrap();

    assert_eq!(recorded_desktop_integration(&db, "1.0"), None);
}

/// A local `tool` that ships a desktop entry, with the global desktop
/// setting `global`. Returns the directory desktop entries are linked into.
fn tool_with_desktop_entry(
    root: &Path,
    global: Option<bool>,
) -> (SoarContext, InstallTarget, PathBuf) {
    let (ctx, mut target) = local_tool(root, "2.0", None);
    let applications = root.join("applications");
    fs::create_dir_all(&applications).unwrap();
    let mut config = ctx.config().clone();
    config.desktop_path = Some(applications.display().to_string());
    config.desktop_integration = global;
    let ctx = SoarContext::new(config, Arc::new(soar_events::NullSink));
    target.package.desktop_integration = None;
    target.hooks = Some(soar_config::packages::PackageHooks {
        post_extract: Some(
            "printf '[Desktop Entry]\\nType=Application\\nName=Tool\\nExec=tool\\n' \
             > \"$INSTALL_DIR/tool.desktop\""
                .into(),
        ),
        ..Default::default()
    });
    (ctx, target, applications)
}

/// Installs [`tool_with_desktop_entry`] with the package setting `setting`,
/// and tells whether soar linked its desktop entry.
async fn links_a_desktop_entry(global: Option<bool>, setting: Option<bool>) -> bool {
    let root = tempfile::tempdir().unwrap();
    let db = DieselDatabase::open_core(root.path().join("soar.db")).unwrap();
    let (ctx, mut target, applications) = tool_with_desktop_entry(root.path(), global);
    target.desktop_integration = setting;

    install_single_package(
        &ctx,
        &target,
        db,
        false,
        false,
        PortableConfig::default(),
        InstallMode::Install,
    )
    .await
    .unwrap();

    applications
        .join("tool-soar.desktop")
        .symlink_metadata()
        .is_ok()
}

#[tokio::test]
async fn a_local_install_gets_a_desktop_entry_by_default() {
    assert!(links_a_desktop_entry(None, None).await);
}

#[tokio::test]
async fn the_global_setting_turns_off_desktop_entries_of_an_install() {
    assert!(!links_a_desktop_entry(Some(false), None).await);
}

#[tokio::test]
async fn the_setting_of_a_package_overrides_the_global_one() {
    assert!(links_a_desktop_entry(Some(false), Some(true)).await);
    assert!(!links_a_desktop_entry(Some(true), Some(false)).await);
}

#[tokio::test]
async fn an_update_of_an_unlinked_variant_takes_no_entry_the_configuration_turns_off() {
    let root = tempfile::tempdir().unwrap();
    let db = DieselDatabase::open_core(root.path().join("soar.db")).unwrap();
    let (ctx, mut target, applications) = tool_with_desktop_entry(root.path(), Some(false));
    let old = root.path().join("packages/tool-1.0");
    fs::create_dir_all(&old).unwrap();
    let path = old.display().to_string();
    db.with_conn(|conn| {
        CoreRepository::insert(
            conn,
            &soar_db::models::core::NewPackage {
                repo_name: "local",
                pkg_name: "tool",
                version: "1.0",
                installed_path: &path,
                installed_date: "2026-12-17 00:00:00",
                profile: "default",
                is_installed: true,
                unlinked: true,
                desktop_integration: Some(true),
                ..Default::default()
            },
        )
    })
    .unwrap();
    target.existing_install = Some(
        db.with_conn(|conn| {
            CoreRepository::list_filtered(conn, None, None, None, None, None, None, None, None)
        })
        .unwrap()
        .pop()
        .unwrap()
        .into(),
    );
    assert_eq!(target.desktop_integration(), Some(true));

    install_single_package(
        &ctx,
        &target,
        db,
        false,
        false,
        PortableConfig::default(),
        InstallMode::Update,
    )
    .await
    .unwrap();

    assert!(
        applications
            .join("tool-soar.desktop")
            .symlink_metadata()
            .is_err()
    );
}

/// Installs [`tool_with_desktop_entry`], then installs it again without
/// desktop integration in place of the first install, from a copy at another
/// path when `elsewhere`. Tells whether the desktop entry is still linked.
async fn keeps_the_entry_after_a_reinstall_without_desktop(elsewhere: bool) -> bool {
    let root = tempfile::tempdir().unwrap();
    let db = DieselDatabase::open_core(root.path().join("soar.db")).unwrap();
    let (ctx, mut target, applications) = tool_with_desktop_entry(root.path(), None);
    let install = |target: InstallTarget| {
        let (ctx, db) = (&ctx, db.clone());
        async move {
            install_single_package(
                ctx,
                &target,
                db,
                false,
                false,
                PortableConfig::default(),
                InstallMode::Install,
            )
            .await
            .unwrap();
        }
    };
    install(target.clone()).await;
    let entry = applications.join("tool-soar.desktop");
    assert!(entry.symlink_metadata().is_ok());

    target.existing_install = Some(
        db.with_conn(|conn| {
            CoreRepository::list_filtered(conn, None, None, None, None, None, None, None, None)
        })
        .unwrap()
        .pop()
        .unwrap()
        .into(),
    );
    target.desktop_integration = Some(false);
    if elsewhere {
        let copy = root.path().join("copy/tool");
        fs::create_dir_all(copy.parent().unwrap()).unwrap();
        fs::copy(root.path().join("tool"), &copy).unwrap();
        target.package.download_url = format!("file://{}", copy.display());
    }
    install(target).await;

    entry.symlink_metadata().is_ok()
}

#[tokio::test]
async fn a_reinstall_links_no_entry_for_an_app_with_its_own() {
    let root = tempfile::tempdir().unwrap();
    let db = DieselDatabase::open_core(root.path().join("soar.db")).unwrap();
    let (ctx, mut target, applications) = tool_with_desktop_entry(root.path(), None);
    let install = |target: InstallTarget| {
        let (ctx, db) = (&ctx, db.clone());
        async move {
            install_single_package(
                ctx,
                &target,
                db,
                false,
                false,
                PortableConfig::default(),
                InstallMode::Install,
            )
            .await
            .unwrap();
        }
    };
    install(target.clone()).await;
    let entry = applications.join("tool-soar.desktop");
    assert!(entry.symlink_metadata().is_ok());
    let installed: InstalledPackage = db
        .with_conn(|conn| {
            CoreRepository::list_filtered(conn, None, None, None, None, None, None, None, None)
        })
        .unwrap()
        .pop()
        .unwrap()
        .into();
    let own = applications.join("Tool.desktop");
    let content = format!(
        "[Desktop Entry]\nType=Application\nName=Tool\nExec={}/tool %U\n",
        installed.installed_path
    );
    fs::write(&own, &content).unwrap();
    target.existing_install = Some(installed);

    install(target).await;

    assert!(
        entry.symlink_metadata().is_err(),
        "soar kept a second entry"
    );
    assert_eq!(fs::read_to_string(&own).unwrap(), content);
}

#[tokio::test]
async fn a_reinstall_without_desktop_integration_removes_the_entry() {
    assert!(!keeps_the_entry_after_a_reinstall_without_desktop(false).await);
}

#[tokio::test]
async fn a_replacement_without_desktop_integration_removes_the_entry_of_the_old_install() {
    assert!(!keeps_the_entry_after_a_reinstall_without_desktop(true).await);
}

#[tokio::test]
async fn a_forced_install_of_another_version_keeps_the_desktop_setting() {
    let root = tempfile::tempdir().unwrap();
    let (ctx, mut first) = local_tool(root.path(), "1.0", None);
    let mut config = ctx.config().clone();
    config.db_path = Some(root.path().join("db").display().to_string());
    let ctx = SoarContext::new(config, Arc::new(soar_events::NullSink));
    let db = ctx.diesel_core_db().unwrap().clone();
    first.desktop_integration = Some(false);
    let report = perform_installation(&ctx, vec![first], &InstallOptions::default())
        .await
        .unwrap();
    assert_eq!(report.installed.len(), 1);
    let (_, next) = local_tool(root.path(), "2.0", None);
    assert!(next.existing_install.is_none());

    let report = perform_installation(&ctx, vec![next], &InstallOptions::default())
        .await
        .unwrap();

    assert_eq!(report.installed.len(), 1);
    assert_eq!(recorded_desktop_integration(&db, "2.0"), Some(false));
}

/// Installs `targets` one at a time through `ctx`, as separate requests.
async fn install_each(ctx: &SoarContext, targets: Vec<InstallTarget>) {
    for target in targets {
        let report = perform_installation(ctx, vec![target], &InstallOptions::default())
            .await
            .unwrap();
        assert_eq!(
            report.installed.len(),
            1,
            "failed: {:?}",
            report.failed.len()
        );
    }
}

/// A context for `root` whose core database lives there too.
fn context_with_db(root: &Path) -> SoarContext {
    let (ctx, _) = local_tool(root, "1.0", None);
    let mut config = ctx.config().clone();
    config.db_path = Some(root.join("db").display().to_string());
    SoarContext::new(config, Arc::new(soar_events::NullSink))
}

#[tokio::test]
async fn a_package_without_an_id_does_not_take_the_setting_of_one_with_an_id() {
    let root = tempfile::tempdir().unwrap();
    let ctx = context_with_db(root.path());
    let (_, plain) = local_tool(root.path(), "1.0", None);
    let (_, mut special) = local_tool(root.path(), "2.0", None);
    special.package.pkg_id = Some("special".into());
    special.desktop_integration = Some(false);
    special.keep_others = true;
    let (_, next) = local_tool(root.path(), "3.0", None);

    install_each(&ctx, vec![plain, special, next]).await;

    let db = ctx.diesel_core_db().unwrap();
    assert_eq!(recorded_desktop_integration(db, "3.0"), None);
}

#[tokio::test]
async fn a_reinstall_of_a_kept_version_keeps_its_own_setting() {
    let root = tempfile::tempdir().unwrap();
    let ctx = context_with_db(root.path());
    let (_, first) = local_tool(root.path(), "1.0", None);
    let (_, mut second) = local_tool(root.path(), "2.0", None);
    second.desktop_integration = Some(false);
    second.keep_others = true;
    install_each(&ctx, vec![first, second]).await;
    let db = ctx.diesel_core_db().unwrap().clone();
    let (_, mut again) = local_tool(root.path(), "1.0", None);
    again.existing_install = Some(
        db.with_conn(|conn| {
            CoreRepository::list_filtered(
                conn,
                None,
                None,
                None,
                Some("1.0"),
                None,
                None,
                None,
                None,
            )
        })
        .unwrap()
        .pop()
        .unwrap()
        .into(),
    );
    again.keep_others = true;

    install_each(&ctx, vec![again]).await;

    assert_eq!(recorded_desktop_integration(&db, "1.0"), None);
}

#[tokio::test]
async fn a_family_spelled_in_another_case_keeps_the_desktop_setting() {
    let root = tempfile::tempdir().unwrap();
    let ctx = context_with_db(root.path());
    let (_, mut first) = local_tool(root.path(), "1.0", None);
    first.package.pkg_family = Some("Desktop".into());
    first.desktop_integration = Some(false);
    let (_, mut next) = local_tool(root.path(), "2.0", None);
    next.package.pkg_family = Some("desktop".into());

    install_each(&ctx, vec![first, next]).await;

    let db = ctx.diesel_core_db().unwrap();
    assert_eq!(recorded_desktop_integration(db, "2.0"), Some(false));
}

#[tokio::test]
async fn the_newest_kept_version_gives_its_setting_when_none_is_linked() {
    let root = tempfile::tempdir().unwrap();
    let ctx = context_with_db(root.path());
    let (_, first) = local_tool(root.path(), "1.0", None);
    let (_, mut second) = local_tool(root.path(), "2.0", None);
    second.desktop_integration = Some(false);
    second.keep_others = true;
    install_each(&ctx, vec![first, second]).await;
    let db = ctx.diesel_core_db().unwrap().clone();
    db.with_conn(|conn| {
        let rows =
            CoreRepository::list_filtered(conn, None, None, None, None, None, None, None, None)?;
        for row in rows {
            CoreRepository::set_unlinked(conn, row.id, true)?;
        }
        Ok(())
    })
    .unwrap();
    let (_, mut third) = local_tool(root.path(), "3.0", None);
    third.keep_others = true;

    install_each(&ctx, vec![third]).await;

    assert_eq!(recorded_desktop_integration(&db, "3.0"), Some(false));
}

/// An ELF program built for `machine`.
fn elf_for(machine: u16) -> Vec<u8> {
    let mut elf = vec![0u8; 809];
    elf[..6].copy_from_slice(b"\x7fELF\x02\x01");
    elf[16] = 2;
    elf[18..20].copy_from_slice(&machine.to_le_bytes());
    elf
}

/// An ELF program built for a machine that this system does not run, or
/// `None` on a system that soar lets run everything.
fn foreign_elf() -> Option<Vec<u8>> {
    let machine = [62, 243]
        .into_iter()
        .find(|&m| !soar_utils::elf::host_runs(m));
    if machine.is_none() {
        eprintln!("skipping: every machine runs here");
    }
    machine.map(elf_for)
}

/// A machine that this system runs.
fn native_machine() -> u16 {
    [62, 3, 183, 40, 243, 258, 21, 22]
        .into_iter()
        .find(|&m| soar_utils::elf::host_runs(m))
        .unwrap()
}

/// A hook that writes the header of a program built for `machine` to `name`
/// in the install directory.
fn writes_program(name: &str, machine: u16) -> soar_config::packages::PackageHooks {
    let header: String = elf_for(machine)[..20]
        .iter()
        .map(|byte| format!("\\{byte:03o}"))
        .collect();
    soar_config::packages::PackageHooks {
        post_extract: Some(format!("printf '{header}' > \"$INSTALL_DIR/{name}\"")),
        ..Default::default()
    }
}

/// Fails unless `result` is a refusal by the arch check.
fn assert_refused<T>(result: SoarResult<T>) {
    match result {
        Err(err) => assert!(err.to_string().contains("--no-arch-check"), "{err}"),
        Ok(_) => panic!("the install was expected to be refused"),
    }
}

async fn install_tool(
    ctx: &SoarContext,
    target: &InstallTarget,
    db: &DieselDatabase,
    mode: InstallMode,
) -> SoarResult<(PathBuf, Vec<(PathBuf, PathBuf)>, Vec<(PathBuf, PathBuf)>)> {
    // An environment override must never redirect the install out of the
    // temporary directory that the fixture configured.
    let config = ctx.config();
    let configured = |path: Option<&String>| PathBuf::from(path.unwrap());
    assert_eq!(
        config.get_bin_path().unwrap(),
        configured(config.bin_path.as_ref())
    );
    assert_eq!(
        config.get_packages_path(None).unwrap(),
        configured(config.profile["default"].packages_path.as_ref())
    );
    install_single_package(
        ctx,
        target,
        db.clone(),
        false,
        false,
        PortableConfig::default(),
        mode,
    )
    .await
}

fn only_install(db: &DieselDatabase) -> InstalledPackage {
    let mut rows = db
        .with_conn(|conn| {
            CoreRepository::list_filtered(conn, None, None, None, None, None, None, None, None)
        })
        .unwrap();
    assert_eq!(rows.len(), 1);
    rows.pop().unwrap().into()
}

#[tokio::test]
async fn refuses_a_package_built_for_a_machine_this_system_does_not_run() {
    let Some(foreign) = foreign_elf() else {
        return;
    };
    let root = tempfile::tempdir().unwrap();
    let db = DieselDatabase::open_core(root.path().join("soar.db")).unwrap();
    let (ctx, target) = local_tool(root.path(), "1.0", None);
    fs::write(root.path().join("tool"), &foreign).unwrap();

    let err = install_tool(&ctx, &target, &db, InstallMode::Install)
        .await
        .unwrap_err();

    assert!(err.to_string().contains("--no-arch-check"), "{err}");
    assert_eq!(db.with_conn(CoreRepository::count).unwrap(), 0);
    assert!(entries(&root.path().join("packages")).is_empty());
    assert!(entries(&root.path().join("bin")).is_empty());
}

#[tokio::test]
async fn a_package_with_a_program_for_this_system_installs() {
    let Some(foreign) = foreign_elf() else {
        return;
    };
    let root = tempfile::tempdir().unwrap();
    let db = DieselDatabase::open_core(root.path().join("soar.db")).unwrap();
    let (ctx, mut target) = local_tool(root.path(), "1.0", None);
    fs::write(root.path().join("tool"), &foreign).unwrap();
    target.hooks = Some(writes_program("helper", native_machine()));

    install_tool(&ctx, &target, &db, InstallMode::Install)
        .await
        .unwrap();

    assert_eq!(db.with_conn(CoreRepository::count).unwrap(), 1);
}

#[tokio::test]
async fn skipping_the_arch_check_installs_a_package_of_another_machine() {
    let Some(foreign) = foreign_elf() else {
        return;
    };
    let root = tempfile::tempdir().unwrap();
    let db = DieselDatabase::open_core(root.path().join("soar.db")).unwrap();
    let (ctx, mut target) = local_tool(root.path(), "1.0", None);
    fs::write(root.path().join("tool"), &foreign).unwrap();
    target.arch_check = Some(false);

    install_tool(&ctx, &target, &db, InstallMode::Install)
        .await
        .unwrap();

    assert_eq!(db.with_conn(CoreRepository::count).unwrap(), 1);
}

#[tokio::test]
async fn a_refused_reinstall_keeps_the_working_install() {
    let Some(foreign) = foreign_elf() else {
        return;
    };
    let root = tempfile::tempdir().unwrap();
    let db = DieselDatabase::open_core(root.path().join("soar.db")).unwrap();
    let (ctx, target) = local_tool(root.path(), "1.0", None);
    let (dir, _, _) = install_tool(&ctx, &target, &db, InstallMode::Install)
        .await
        .unwrap();
    let working = fs::read(dir.join("tool")).unwrap();
    let mut target = target;
    target.existing_install = Some(only_install(&db));
    fs::write(root.path().join("tool"), &foreign).unwrap();

    let result = install_tool(&ctx, &target, &db, InstallMode::Install).await;

    assert!(result.is_err(), "the reinstall was expected to fail");
    assert!(only_install(&db).is_installed);
    assert_eq!(fs::read(dir.join("tool")).unwrap(), working);
    assert_eq!(
        fs::read(root.path().join("bin/tool")).unwrap(),
        working,
        "the command no longer runs the working install"
    );
}

/// Installs a `tool` built for another machine at 1.0 with the check
/// skipped, of `old_family` and with the `old_hooks`, then returns a target
/// for 2.0 of the same build, of `new_family`, that replaces it.
async fn foreign_update(
    root: &Path,
    db: &DieselDatabase,
    old_family: Option<&str>,
    new_family: Option<&str>,
    old_hooks: Option<soar_config::packages::PackageHooks>,
) -> Option<(SoarContext, InstallTarget, Vec<u8>)> {
    let foreign = foreign_elf()?;
    let (ctx, mut target) = local_tool(root, "1.0", None);
    fs::write(root.join("tool"), &foreign).unwrap();
    target.arch_check = Some(false);
    target.package.pkg_family = old_family.map(Into::into);
    target.hooks = old_hooks;
    install_tool(&ctx, &target, db, InstallMode::Install)
        .await
        .unwrap();
    let (ctx, mut target) = local_tool(root, "2.0", None);
    fs::write(root.join("tool"), &foreign).unwrap();
    target.existing_install = Some(only_install(db));
    target.package.pkg_family = new_family.map(Into::into);
    Some((ctx, target, foreign))
}

#[tokio::test]
async fn an_update_keeps_the_exemption_of_the_install_it_replaces() {
    let root = tempfile::tempdir().unwrap();
    let db = DieselDatabase::open_core(root.path().join("soar.db")).unwrap();
    let Some((ctx, target, foreign)) = foreign_update(root.path(), &db, None, None, None).await
    else {
        return;
    };

    let (dir, _, _) = install_tool(&ctx, &target, &db, InstallMode::Update)
        .await
        .unwrap();

    assert_eq!(fs::read(dir.join("tool")).unwrap(), foreign);
}

#[tokio::test]
async fn a_family_spelled_in_another_case_keeps_the_exemption() {
    let root = tempfile::tempdir().unwrap();
    let db = DieselDatabase::open_core(root.path().join("soar.db")).unwrap();
    let Some((ctx, target, _)) =
        foreign_update(root.path(), &db, Some("Vendor"), Some("vendor"), None).await
    else {
        return;
    };

    install_tool(&ctx, &target, &db, InstallMode::Update)
        .await
        .unwrap();
}

#[tokio::test]
async fn an_install_of_another_family_does_not_take_the_exemption_of_one_it_replaces() {
    let root = tempfile::tempdir().unwrap();
    let db = DieselDatabase::open_core(root.path().join("soar.db")).unwrap();
    let Some((ctx, target, _)) = foreign_update(root.path(), &db, None, Some("other"), None).await
    else {
        return;
    };

    let result = install_tool(&ctx, &target, &db, InstallMode::Update).await;

    assert_refused(result);
}

#[tokio::test]
async fn an_update_of_an_install_that_was_checked_is_checked() {
    let Some(foreign) = foreign_elf() else {
        return;
    };
    let root = tempfile::tempdir().unwrap();
    let db = DieselDatabase::open_core(root.path().join("soar.db")).unwrap();
    let (ctx, mut target) = local_tool(root.path(), "1.0", None);
    fs::write(root.path().join("tool"), &foreign).unwrap();
    target.hooks = Some(writes_program("helper", native_machine()));
    install_tool(&ctx, &target, &db, InstallMode::Install)
        .await
        .unwrap();
    let (ctx, mut target) = local_tool(root.path(), "2.0", None);
    fs::write(root.path().join("tool"), &foreign).unwrap();
    target.existing_install = Some(only_install(&db));

    let result = install_tool(&ctx, &target, &db, InstallMode::Update).await;

    assert_refused(result);
}

#[tokio::test]
async fn a_forced_install_of_another_version_keeps_the_exemption() {
    let Some(foreign) = foreign_elf() else {
        return;
    };
    let root = tempfile::tempdir().unwrap();
    let (ctx, mut first) = local_tool(root.path(), "1.0", None);
    fs::write(root.path().join("tool"), &foreign).unwrap();
    let ctx = with_own_db(&ctx, root.path());
    first.arch_check = Some(false);
    let report = perform_installation(&ctx, vec![first], &InstallOptions::default())
        .await
        .unwrap();
    assert_eq!(report.installed.len(), 1);
    let (_, next) = local_tool(root.path(), "2.0", None);
    fs::write(root.path().join("tool"), &foreign).unwrap();
    assert!(next.existing_install.is_none());

    let report = perform_installation(&ctx, vec![next], &InstallOptions::default())
        .await
        .unwrap();

    assert_eq!(
        report.installed.len(),
        1,
        "failed: {:?}",
        report.failed.len()
    );
}

#[test]
fn a_pipe_does_not_stall_reading_machines() {
    let dir = tempfile::tempdir().unwrap();
    let status = std::process::Command::new("mkfifo")
        .arg(dir.path().join("pipe"))
        .status()
        .unwrap();
    assert!(status.success());
    let path = dir.path().to_path_buf();
    let (sender, receiver) = std::sync::mpsc::channel();
    // Opening a pipe blocks the thread, so it runs on one of its own.
    std::thread::spawn(move || {
        let mut foreign = HashSet::new();
        sender.send((runs_here(&path, &mut foreign, &mut None), foreign))
    });

    let (runs, foreign) = receiver
        .recv_timeout(Duration::from_secs(30))
        .expect("reading the machines stalled on the pipe");

    assert!(!runs && foreign.is_empty());
}

#[tokio::test]
async fn an_interrupted_update_does_not_vouch_for_itself() {
    let Some(foreign) = foreign_elf() else {
        return;
    };
    let root = tempfile::tempdir().unwrap();
    let db = DieselDatabase::open_core(root.path().join("soar.db")).unwrap();
    let (ctx, target) = local_tool(root.path(), "1.0", None);
    install_tool(&ctx, &target, &db, InstallMode::Install)
        .await
        .unwrap();
    let (ctx, mut target) = local_tool(root.path(), "2.0", None);
    fs::write(root.path().join("tool"), &foreign).unwrap();
    target.existing_install = Some(only_install(&db));
    let attempt = root
        .path()
        .join("packages")
        .join(install_dir_name(&target.package));
    fs::create_dir_all(&attempt).unwrap();
    fs::write(attempt.join("tool"), &foreign).unwrap();
    let marker = soar_core::package::install::InstallMarker {
        pkg_id: target.package.pkg_id.clone(),
        version: "2.0".into(),
        bsum: None,
    };
    fs::write(
        attempt.join(INSTALL_MARKER_FILE),
        serde_json::to_string(&marker).unwrap(),
    )
    .unwrap();

    let result = install_tool(&ctx, &target, &db, InstallMode::Update).await;

    assert_refused(result);
}

#[tokio::test]
async fn an_integrated_file_for_another_machine_is_refused() {
    let Some(foreign) = foreign_elf() else {
        return;
    };
    let root = tempfile::tempdir().unwrap();
    let db = DieselDatabase::open_core(root.path().join("soar.db")).unwrap();
    let (ctx, mut target) = local_tool(root.path(), "1.0", None);
    fs::write(root.path().join("tool"), &foreign).unwrap();
    target.integrate = true;

    let result = install_tool(&ctx, &target, &db, InstallMode::Install).await;

    assert_refused(result);
}

#[tokio::test]
async fn a_hidden_program_for_another_machine_is_checked() {
    let Some(machine) = foreign_elf().map(|elf| u16::from_le_bytes([elf[18], elf[19]])) else {
        return;
    };
    let root = tempfile::tempdir().unwrap();
    let db = DieselDatabase::open_core(root.path().join("soar.db")).unwrap();
    let (ctx, mut target) = local_tool(root.path(), "1.0", None);
    fs::write(root.path().join("tool"), "#!/bin/sh\nexec \"$0-real\"\n").unwrap();
    target.hooks = Some(writes_program(".tool-real", machine));

    let result = install_tool(&ctx, &target, &db, InstallMode::Install).await;

    assert_refused(result);
}

#[tokio::test]
async fn the_no_arch_check_option_reaches_every_target() {
    let Some(foreign) = foreign_elf() else {
        return;
    };
    let root = tempfile::tempdir().unwrap();
    let (ctx, target) = local_tool(root.path(), "1.0", None);
    fs::write(root.path().join("tool"), &foreign).unwrap();
    let ctx = with_own_db(&ctx, root.path());
    let options = InstallOptions {
        no_arch_check: true,
        ..Default::default()
    };

    let report = perform_installation(&ctx, vec![target], &options)
        .await
        .unwrap();

    assert_eq!(
        report.installed.len(),
        1,
        "failed: {:?}",
        report.failed.len()
    );
}

/// `ctx` with its core database under `root`. A `SOAR_*` path override must
/// never send the writes of a fixture to a real store, so the paths that the
/// install writes are checked.
fn with_own_db(ctx: &SoarContext, root: &Path) -> SoarContext {
    let mut config = ctx.config().clone();
    config.db_path = Some(root.join("db").display().to_string());
    assert_eq!(config.get_db_path().unwrap(), root.join("db"));
    assert!(config.get_bin_path().unwrap().starts_with(root));
    assert!(config.get_packages_path(None).unwrap().starts_with(root));
    SoarContext::new(config, Arc::new(soar_events::NullSink))
}

/// Installs a foreign `tool` 1.0 exempt from the arch check, through the
/// database of a context for `root`, and returns that context.
async fn exempt_foreign_install(root: &Path, foreign: &[u8], pkg_id: Option<&str>) -> SoarContext {
    let (ctx, mut first) = local_tool(root, "1.0", None);
    fs::write(root.join("tool"), foreign).unwrap();
    let ctx = with_own_db(&ctx, root);
    first.package.pkg_id = pkg_id.map(String::from);
    first.arch_check = Some(false);
    let report = perform_installation(&ctx, vec![first], &InstallOptions::default())
        .await
        .unwrap();
    assert_eq!(report.installed.len(), 1);
    ctx
}

/// The install of `tool` that `ctx` recorded.
fn recorded_install(ctx: &SoarContext) -> InstalledPackage {
    only_install(ctx.diesel_core_db().unwrap())
}

#[tokio::test]
async fn a_declared_arch_check_overrides_the_recorded_exemption() {
    let Some(foreign) = foreign_elf() else {
        return;
    };
    let root = tempfile::tempdir().unwrap();
    let ctx = exempt_foreign_install(root.path(), &foreign, None).await;
    let (_, mut next) = local_tool(root.path(), "2.0", None);
    next.existing_install = Some(recorded_install(&ctx));
    next.arch_check = Some(true);
    fs::write(root.path().join("tool"), &foreign).unwrap();

    let report = perform_installation(&ctx, vec![next], &InstallOptions::default())
        .await
        .unwrap();

    assert_eq!(report.failed.len(), 1);
    assert!(
        report.failed[0].error.contains("--no-arch-check"),
        "{}",
        report.failed[0].error
    );
}

#[tokio::test]
async fn an_exemption_does_not_reach_a_package_of_another_id() {
    let Some(foreign) = foreign_elf() else {
        return;
    };
    let root = tempfile::tempdir().unwrap();
    let ctx = exempt_foreign_install(root.path(), &foreign, Some("alpha")).await;
    let (_, mut replacing) = local_tool(root.path(), "2.0", None);
    replacing.package.pkg_id = Some("beta".into());
    replacing.existing_install = Some(recorded_install(&ctx));
    let (_, mut beside) = local_tool(root.path(), "3.0", None);
    beside.package.pkg_id = Some("beta".into());
    fs::write(root.path().join("tool"), &foreign).unwrap();

    for target in [replacing, beside] {
        assert!(!target.arch_exempt());
        let report = perform_installation(&ctx, vec![target], &InstallOptions::default())
            .await
            .unwrap();
        assert_eq!(report.failed.len(), 1, "installed a package of another id");
    }
}

#[tokio::test]
async fn a_pending_install_does_not_hide_the_exemption() {
    let Some(foreign) = foreign_elf() else {
        return;
    };
    let root = tempfile::tempdir().unwrap();
    let ctx = exempt_foreign_install(root.path(), &foreign, None).await;
    let mut pending = recorded_install(&ctx);
    pending.is_installed = false;
    pending.version = "2.0".into();
    pending.arch_check = None;
    let (_, mut next) = local_tool(root.path(), "2.0", None);
    next.existing_install = Some(pending);
    fs::write(root.path().join("tool"), &foreign).unwrap();

    let report = perform_installation(&ctx, vec![next], &InstallOptions::default())
        .await
        .unwrap();

    assert_eq!(
        report.installed.len(),
        1,
        "failed: {:?}",
        report.failed.len()
    );
}

#[tokio::test]
async fn an_install_of_another_id_does_not_hide_the_exemption() {
    let Some(foreign) = foreign_elf() else {
        return;
    };
    let root = tempfile::tempdir().unwrap();
    let ctx = exempt_foreign_install(root.path(), &foreign, None).await;
    let mut legacy = recorded_install(&ctx);
    legacy.pkg_id = Some("legacy".into());
    legacy.version = "2.0".into();
    legacy.arch_check = None;
    let (_, mut next) = local_tool(root.path(), "2.0", None);
    fs::write(root.path().join("tool"), &foreign).unwrap();
    next.existing_install = Some(legacy);

    let report = perform_installation(&ctx, vec![next], &InstallOptions::default())
        .await
        .unwrap();

    assert_eq!(
        report.installed.len(),
        1,
        "failed: {:?}",
        report.failed.len()
    );
}

#[tokio::test]
async fn the_newest_kept_version_decides_the_check_when_none_is_linked() {
    let Some(foreign) = foreign_elf() else {
        return;
    };
    let root = tempfile::tempdir().unwrap();
    let ctx = exempt_foreign_install(root.path(), &foreign, None).await;
    let (_, mut checked) = local_tool(root.path(), "2.0", None);
    checked.arch_check = Some(true);
    checked.keep_others = true;
    let report = perform_installation(&ctx, vec![checked], &InstallOptions::default())
        .await
        .unwrap();
    assert_eq!(report.installed.len(), 1);
    let db = ctx.diesel_core_db().unwrap().clone();
    db.with_conn(|conn| {
        let rows =
            CoreRepository::list_filtered(conn, None, None, None, None, None, None, None, None)?;
        for row in rows {
            CoreRepository::set_unlinked(conn, row.id, true)?;
        }
        Ok(())
    })
    .unwrap();
    let (_, mut next) = local_tool(root.path(), "3.0", None);
    fs::write(root.path().join("tool"), &foreign).unwrap();
    next.keep_others = true;

    let report = perform_installation(&ctx, vec![next], &InstallOptions::default())
        .await
        .unwrap();

    assert_eq!(
        report.failed.len(),
        1,
        "took the exemption of an older version"
    );
}

#[tokio::test]
async fn an_exemption_does_not_reach_a_package_of_another_repository_or_name() {
    let Some(foreign) = foreign_elf() else {
        return;
    };
    let root = tempfile::tempdir().unwrap();
    let ctx = exempt_foreign_install(root.path(), &foreign, None).await;
    for (repo, name) in [("stable", "tool"), ("local", "other")] {
        let mut row = recorded_install(&ctx);
        row.repo_name = repo.into();
        row.pkg_name = name.into();
        let (_, mut next) = local_tool(root.path(), "2.0", None);
        next.existing_install = Some(row);

        assert!(!next.arch_exempt(), "took the exemption of {repo}/{name}");
    }
}

#[test]
fn a_directory_that_cannot_be_read_fails_the_check() {
    use std::os::unix::fs::PermissionsExt;

    let dir = tempfile::tempdir().unwrap();
    let hidden = dir.path().join("lib");
    fs::create_dir(&hidden).unwrap();
    fs::set_permissions(&hidden, fs::Permissions::from_mode(0o111)).unwrap();
    // A privileged user reads it anyway.
    let readable = fs::read_dir(&hidden).is_ok();

    let result = check_machines("tool", dir.path());

    fs::set_permissions(&hidden, fs::Permissions::from_mode(0o755)).unwrap();
    if readable {
        return;
    }
    let err = result.unwrap_err().to_string();
    assert!(err.contains("reading package directory"), "{err}");
}

#[test]
fn a_program_that_runs_here_passes_beside_directories_that_cannot_be_read() {
    use std::os::unix::fs::PermissionsExt;

    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join("f"), elf_for(native_machine())).unwrap();
    let hidden: Vec<_> = ["a", "c", "e", "g", "i", "k"]
        .into_iter()
        .map(|name| dir.path().join(name))
        .collect();
    for hidden in &hidden {
        fs::create_dir(hidden).unwrap();
        fs::set_permissions(hidden, fs::Permissions::from_mode(0o111)).unwrap();
    }

    let result = check_machines("tool", dir.path());

    for hidden in &hidden {
        fs::set_permissions(hidden, fs::Permissions::from_mode(0o755)).unwrap();
    }
    result.unwrap();
}
