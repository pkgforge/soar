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
