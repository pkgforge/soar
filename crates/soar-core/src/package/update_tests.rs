use std::fs;

use tempfile::tempdir;

use super::partition_old_versions;
use crate::SoarResult;

fn roots(
    root1: &std::path::Path,
    root2: &std::path::Path,
) -> impl Fn(&str) -> SoarResult<std::path::PathBuf> + use<> {
    let root1 = root1.to_path_buf();
    let root2 = root2.to_path_buf();
    move |profile| {
        Ok(match profile {
            "p1" => root1.clone(),
            "p2" => root2.clone(),
            _ => return Err(crate::error::SoarError::Custom("unknown profile".into())),
        })
    }
}

#[test]
fn contained_rows_clear_missing_rows_clear_and_outside_rows_keep() {
    let tmp = tempdir().unwrap();
    let root1 = tmp.path().join("root1");
    let root2 = tmp.path().join("root2");
    fs::create_dir_all(&root1).unwrap();
    fs::create_dir_all(&root2).unwrap();
    let inside = root1.join("foo-1.0-abc");
    fs::create_dir_all(&inside).unwrap();
    let outside = tmp.path().join("outside");
    fs::create_dir_all(&outside).unwrap();

    let rows = vec![
        (1, inside.to_string_lossy().into_owned(), "p1".to_string()),
        (
            2,
            root1.join("gone-1.0-abc").to_string_lossy().into_owned(),
            "p1".to_string(),
        ),
        (3, outside.to_string_lossy().into_owned(), "p1".to_string()),
    ];
    let (clear, keep) = partition_old_versions(&rows, &roots(&root1, &root2)).unwrap();

    assert_eq!(clear.len(), 2);
    assert!(clear.iter().any(|(id, _, _)| *id == 1));
    assert!(clear.iter().any(|(id, _, _)| *id == 2));
    assert_eq!(keep.len(), 1);
    assert!(keep[0].ends_with("outside"));
}

#[test]
fn each_row_is_measured_against_its_own_profile_root() {
    let tmp = tempdir().unwrap();
    let root1 = tmp.path().join("root1");
    let root2 = tmp.path().join("root2");
    fs::create_dir_all(&root1).unwrap();
    fs::create_dir_all(&root2).unwrap();
    // Inside root1 but outside root2.
    let dir = root1.join("foo-1.0-abc");
    fs::create_dir_all(&dir).unwrap();
    let path = dir.to_string_lossy().into_owned();

    let rows = vec![(1, path.clone(), "p2".to_string())];
    let (clear, keep) = partition_old_versions(&rows, &roots(&root1, &root2)).unwrap();
    assert!(clear.is_empty());
    assert_eq!(keep, vec![path.clone()]);

    let rows = vec![(1, path, "p1".to_string())];
    let (clear, keep) = partition_old_versions(&rows, &roots(&root1, &root2)).unwrap();
    assert_eq!(clear.len(), 1);
    assert!(keep.is_empty());
}

#[test]
fn a_resolver_failure_aborts_instead_of_guessing() {
    let tmp = tempdir().unwrap();
    let dir = tmp.path().join("foo-1.0-abc");
    fs::create_dir_all(&dir).unwrap();
    // Existing, so the resolver runs.
    let rows = vec![(1, dir.to_string_lossy().into_owned(), "nope".to_string())];
    let root = std::path::PathBuf::from("/tmp/root");
    assert!(partition_old_versions(&rows, &roots(&root, &root)).is_err());
}

#[test]
fn an_old_record_naming_the_new_install_another_way_keeps_its_directory() {
    use soar_db::{models::core::NewPackage, repository::core::CoreRepository};

    use crate::database::{connection::DieselDatabase, models::Package};

    let root = tempdir().unwrap();
    let store = root.path().join("store");
    let dir = store.join("foo-1.0-abc");
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("foo"), "new").unwrap();
    std::os::unix::fs::symlink(&store, root.path().join("alias")).unwrap();
    let alias_dir = root.path().join("alias/foo-1.0-abc");

    let db = DieselDatabase::open_core(root.path().join("soar.db")).unwrap();
    for path in [&dir, &alias_dir] {
        db.with_conn(|conn| {
            CoreRepository::insert(
                conn,
                &NewPackage {
                    repo_name: "local",
                    pkg_name: "foo",
                    version: "1.0",
                    installed_path: &path.to_string_lossy(),
                    installed_date: "2026-12-12 00:00:00",
                    profile: "default",
                    is_installed: true,
                    ..Default::default()
                },
            )
        })
        .unwrap();
    }
    let mut config = soar_config::config::Config::default_config::<&str>(&[]);
    let profile = config.profile.get_mut("default").unwrap();
    profile.packages_path = Some(store.display().to_string());
    let package = Package {
        pkg_name: "foo".to_owned(),
        repo_name: "local".to_owned(),
        version: "1.0".to_owned(),
        ..Default::default()
    };

    super::remove_old_versions(&package, &db, false, &config).unwrap();

    assert_eq!(fs::read_to_string(dir.join("foo")).unwrap(), "new");
    let left = db
        .with_conn(|conn| {
            CoreRepository::list_filtered(conn, None, None, None, None, None, None, None, None)
        })
        .unwrap();
    assert_eq!(left.len(), 1);
}

#[test]
fn clears_an_old_version_recorded_as_default_in_another_profile() {
    use soar_config::{config::Config, profile::Profile};
    use soar_db::{models::core::NewPackage, repository::core::CoreRepository};

    use crate::database::{connection::DieselDatabase, models::Package};

    let root = tempdir().unwrap();
    let mut config = Config::default_config_for_mode(&["none"], false);
    for name in ["default", "work"] {
        config.profile.insert(
            name.to_string(),
            Profile {
                root_path: root.path().join(name).display().to_string(),
                packages_path: None,
            },
        );
    }
    let old = root.path().join("work/packages/foo-1.0-abc");
    let new = root.path().join("work/packages/foo-2.0-def");
    fs::create_dir_all(&old).unwrap();
    fs::create_dir_all(&new).unwrap();

    let db = DieselDatabase::open_core(root.path().join("soar.db")).unwrap();
    for (version, path, profile) in [("1.0", &old, "default"), ("2.0", &new, "work")] {
        db.with_conn(|conn| {
            CoreRepository::insert(
                conn,
                &NewPackage {
                    repo_name: "local",
                    pkg_name: "foo",
                    version,
                    installed_path: &path.to_string_lossy(),
                    installed_date: "2026-12-12 00:00:00",
                    profile,
                    is_installed: true,
                    ..Default::default()
                },
            )
        })
        .unwrap();
    }
    let package = Package {
        pkg_name: "foo".to_owned(),
        repo_name: "local".to_owned(),
        version: "2.0".to_owned(),
        ..Default::default()
    };

    super::remove_old_versions(&package, &db, false, &config).unwrap();

    assert!(!old.exists());
    assert!(new.exists());
    let left = db
        .with_conn(|conn| {
            CoreRepository::list_filtered(conn, None, None, None, None, None, None, None, None)
        })
        .unwrap();
    assert_eq!(left.len(), 1);
    assert_eq!(left[0].version, "2.0");
}

#[test]
fn an_old_version_hands_the_apps_entry_to_the_newest_one() {
    hands_over_the_apps_entry(false);
}

#[test]
fn an_old_version_whose_directory_is_gone_hands_over_the_apps_entry() {
    hands_over_the_apps_entry(true);
}

fn hands_over_the_apps_entry(already_gone: bool) {
    use soar_db::{models::core::NewPackage, repository::core::CoreRepository};

    use crate::database::{connection::DieselDatabase, models::Package};

    let root = tempdir().unwrap();
    let store = root.path().join("store");
    let desktop = root.path().join("applications");
    fs::create_dir_all(&desktop).unwrap();
    let (old, new) = (store.join("foo-1"), store.join("foo-2"));
    let db = DieselDatabase::open_core(root.path().join("soar.db")).unwrap();
    for (version, dir, unlinked) in [("1", &old, true), ("2", &new, false)] {
        fs::create_dir_all(dir).unwrap();
        fs::write(dir.join("foo"), "").unwrap();
        db.with_conn(|conn| {
            CoreRepository::insert(
                conn,
                &NewPackage {
                    repo_name: "local",
                    pkg_name: "foo",
                    version,
                    installed_path: &dir.to_string_lossy(),
                    installed_date: "2026-12-18 00:00:00",
                    profile: "default",
                    is_installed: true,
                    unlinked,
                    ..Default::default()
                },
            )
        })
        .unwrap();
    }
    fs::write(old.join("only-old"), "").unwrap();
    let entry = |program: &std::path::Path| {
        format!(
            "[Desktop Entry]\nType=Application\nExec={}\n",
            program.display()
        )
    };
    fs::write(desktop.join("Foo.desktop"), entry(&old.join("foo"))).unwrap();
    fs::write(desktop.join("Gone.desktop"), entry(&old.join("only-old"))).unwrap();
    let mut config = soar_config::config::Config::default_config::<&str>(&[]);
    config.desktop_path = Some(desktop.display().to_string());
    config.profile.get_mut("default").unwrap().packages_path = Some(store.display().to_string());
    let package = Package {
        pkg_name: "foo".to_owned(),
        repo_name: "local".to_owned(),
        version: "2".to_owned(),
        ..Default::default()
    };

    if already_gone {
        fs::remove_dir_all(&old).unwrap();
    }

    super::remove_old_versions(&package, &db, false, &config).unwrap();

    assert!(!old.exists());
    assert_eq!(
        fs::read_to_string(desktop.join("Foo.desktop")).unwrap(),
        entry(&new.join("foo"))
    );
    assert!(!desktop.join("Gone.desktop").exists());
}
