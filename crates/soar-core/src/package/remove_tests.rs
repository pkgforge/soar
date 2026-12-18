use std::{
    fs::{self, File},
    os::unix::fs::symlink,
    path::Path,
};

use soar_config::{config::Config, profile::Profile};
use soar_db::models::types::PackageProvide;
use tempfile::tempdir;

use super::{
    has_managed_name, owning_profile, path_inside_packages, remove_command_links,
    remove_desktop_links, remove_install_links, remove_provide_symlinks,
};

#[test]
fn removes_owned_provide_symlink() {
    let install = tempdir().unwrap();
    let bin = tempdir().unwrap();
    let target = install.path().join("clipcat");
    File::create(&target).unwrap();
    let link = bin.path().join("clipcat");
    symlink(&target, &link).unwrap();

    let provides = vec![PackageProvide::from_string("clipcat")];
    let removed = remove_provide_symlinks(bin.path(), &provides, install.path()).unwrap();

    assert_eq!(removed, vec![link.clone()]);
    assert!(link.symlink_metadata().is_err());
    assert!(target.exists(), "only the symlink should be removed");
}

#[test]
fn removes_commands_beyond_what_provides_declares() {
    let install = tempdir().unwrap();
    let bin = tempdir().unwrap();
    for name in ["tool", "helper"] {
        File::create(install.path().join(name)).unwrap();
        symlink(install.path().join(name), bin.path().join(name)).unwrap();
    }
    let provides = vec![PackageProvide::from_string("tool")];
    let mut removed = Vec::new();
    remove_command_links(bin.path(), install.path(), Some(&provides), &mut removed).unwrap();

    assert!(bin.path().join("tool").symlink_metadata().is_err());
    assert!(bin.path().join("helper").symlink_metadata().is_err());
}

#[test]
fn skips_symlink_owned_by_another_package() {
    let install = tempdir().unwrap();
    let other = tempdir().unwrap();
    let bin = tempdir().unwrap();
    let other_target = other.path().join("clipcat");
    File::create(&other_target).unwrap();
    let link = bin.path().join("clipcat");
    symlink(&other_target, &link).unwrap();

    let provides = vec![PackageProvide::from_string("clipcat")];
    let removed = remove_provide_symlinks(bin.path(), &provides, install.path()).unwrap();

    assert!(removed.is_empty());
    assert!(
        link.symlink_metadata().is_ok(),
        "another package's link stays"
    );
}

#[test]
fn skips_regular_file() {
    let install = tempdir().unwrap();
    let bin = tempdir().unwrap();
    let file = bin.path().join("clipcat");
    File::create(&file).unwrap();

    let provides = vec![PackageProvide::from_string("clipcat")];
    let removed = remove_provide_symlinks(bin.path(), &provides, install.path()).unwrap();

    assert!(removed.is_empty());
    assert!(file.exists(), "a non-symlink file is never removed");
}

#[test]
fn rejects_path_traversal_in_provide_name() {
    let root = tempdir().unwrap();
    let bin = root.path().join("bin");
    let install = root.path().join("install");
    fs::create_dir_all(&bin).unwrap();
    fs::create_dir_all(&install).unwrap();

    // bin.join("../victim") resolves to root/victim, outside bin.
    let victim = root.path().join("victim");
    File::create(&victim).unwrap();

    let provides = vec![PackageProvide::from_string("clipcat=>../victim")];
    let removed = remove_provide_symlinks(&bin, &provides, &install).unwrap();

    assert!(removed.is_empty());
    assert!(
        victim.exists(),
        "traversal must not touch files outside bin"
    );
}

#[test]
fn only_a_contained_path_may_be_deleted() {
    use std::path::Path;
    let packages = Path::new("/data/packages");
    assert!(path_inside_packages(
        Path::new("/data/packages/foo-1.0-abc123"),
        packages
    ));
    // A sibling of the root sharing a string prefix is a different component.
    assert!(!path_inside_packages(
        Path::new("/data/packages-evil/x"),
        packages
    ));
    // A lexical prefix with an escape folded in.
    assert!(!path_inside_packages(
        Path::new("/data/packages/../evil"),
        packages
    ));
    // The root itself is never a valid target: wiping it would take every
    // installed package with it.
    assert!(!path_inside_packages(Path::new("/data/packages"), packages));
    assert!(!path_inside_packages(
        Path::new("/data/packages/"),
        packages
    ));
    // Outside the tree entirely, and a relative path never matches.
    assert!(!path_inside_packages(Path::new("/tmp/evil"), packages));
    assert!(!path_inside_packages(Path::new("foo-1.0"), packages));
}

/// A config whose `default` and `work` profiles, bin and desktop directories
/// all lie under `root`.
fn two_profiles(root: &Path) -> Config {
    let mut config = Config::default_config_for_mode(&["none"], false);
    for name in ["default", "work"] {
        config.profile.insert(
            name.to_string(),
            Profile {
                root_path: root.join(name).display().to_string(),
                packages_path: None,
            },
        );
    }
    config.bin_path = Some(root.join("bin").display().to_string());
    config.desktop_path = Some(root.join("desktop").display().to_string());
    config
}

#[test]
fn owning_profile_finds_the_tree_of_a_row_recorded_as_default() {
    let root = tempdir().unwrap();
    let config = two_profiles(root.path());
    let path = root.path().join("work/packages/foo-1.0-abc");

    assert_eq!(owning_profile(&config, "default", &path), "work");
}

#[test]
fn owning_profile_keeps_a_recorded_profile_whose_tree_holds_the_path() {
    let root = tempdir().unwrap();
    let mut config = two_profiles(root.path());
    config.profile.get_mut("work").unwrap().packages_path =
        Some(root.path().join("default/packages").display().to_string());
    let path = root.path().join("default/packages/foo-1.0-abc");

    assert_eq!(owning_profile(&config, "default", &path), "default");
    assert_eq!(owning_profile(&config, "work", &path), "work");
}

#[test]
fn owning_profile_keeps_the_record_when_no_tree_holds_the_path() {
    let root = tempdir().unwrap();
    let config = two_profiles(root.path());
    let path = root.path().join("elsewhere/foo-1.0-abc");

    assert_eq!(owning_profile(&config, "default", &path), "default");
}

#[test]
fn owning_profile_prefers_the_most_specific_tree() {
    let root = tempdir().unwrap();
    let mut config = two_profiles(root.path());
    config.profile.get_mut("work").unwrap().packages_path = Some(
        root.path()
            .join("default/packages/work")
            .display()
            .to_string(),
    );
    let path = root.path().join("default/packages/work/foo-1.0-abc");

    assert_eq!(owning_profile(&config, "default", &path), "work");
    assert_eq!(owning_profile(&config, "gone", &path), "work");
}

#[test]
fn owning_profile_keeps_the_record_for_a_path_that_is_another_tree() {
    let root = tempdir().unwrap();
    let mut config = two_profiles(root.path());
    let path = root.path().join("work/packages/tool-1.0-abc");
    config.profile.get_mut("default").unwrap().packages_path = Some(path.display().to_string());
    config.profile.get_mut("work").unwrap().packages_path = None;

    assert_eq!(owning_profile(&config, "gone", &path), "gone");
}

/// Runs a future that never waits on anything to completion.
fn ready<F: std::future::Future>(future: F) -> F::Output {
    let future = std::pin::pin!(future);
    let mut cx = std::task::Context::from_waker(std::task::Waker::noop());
    match future.poll(&mut cx) {
        std::task::Poll::Ready(output) => output,
        std::task::Poll::Pending => panic!("future waited"),
    }
}

#[test]
fn removes_a_profile_install_recorded_as_default() {
    use soar_db::{models::core::NewPackage, repository::core::CoreRepository};

    use super::PackageRemover;
    use crate::database::connection::DieselDatabase;

    let root = tempdir().unwrap();
    let config = two_profiles(root.path());
    let dir = root.path().join("work/packages/foo-1.0-abc");
    fs::create_dir_all(&dir).unwrap();
    File::create(dir.join("foo")).unwrap();
    let bin = root.path().join("bin");
    fs::create_dir_all(&bin).unwrap();
    symlink(dir.join("foo"), bin.join("foo")).unwrap();

    let db = DieselDatabase::open_core(root.path().join("soar.db")).unwrap();
    let id = db
        .with_conn(|conn| {
            CoreRepository::insert(
                conn,
                &NewPackage {
                    repo_name: "local",
                    pkg_name: "foo",
                    version: "1.0",
                    installed_path: &dir.to_string_lossy(),
                    installed_date: "2026-12-12 00:00:00",
                    profile: "default",
                    is_installed: true,
                    ..Default::default()
                },
            )
        })
        .unwrap();
    let package = db
        .with_conn(|conn| CoreRepository::find_by_id_with_portable(conn, id))
        .unwrap()
        .unwrap()
        .into();

    ready(async {
        PackageRemover::new(package, db.clone(), config)
            .await
            .remove()
            .await
    })
    .unwrap();

    assert!(!dir.exists());
    assert!(bin.join("foo").symlink_metadata().is_err());
    assert!(
        db.with_conn(|conn| CoreRepository::find_by_id_with_portable(conn, id))
            .unwrap()
            .is_none()
    );
}

#[test]
fn cleanup_takes_only_soar_links_to_the_top_of_the_install() {
    let root = tempdir().unwrap();
    let config = two_profiles(root.path());
    let desktop = root.path().join("desktop");
    fs::create_dir_all(&desktop).unwrap();
    let installed = root.path().join("default/packages/foo-1.0-abc");
    let other = root.path().join("default/packages/foo-1.0-abcd");
    for dir in [&installed, &other] {
        fs::create_dir_all(dir).unwrap();
        fs::write(dir.join("foo.desktop"), "").unwrap();
    }
    let ours = desktop.join("foo-soar.desktop");
    let theirs = desktop.join("bar-soar.desktop");
    let unnamed = desktop.join("com.example.Foo.desktop");
    symlink(installed.join("foo.desktop"), &ours).unwrap();
    symlink(other.join("foo.desktop"), &theirs).unwrap();
    symlink(installed.join("foo.desktop"), &unnamed).unwrap();

    remove_desktop_links(&config, &installed).unwrap();

    assert!(ours.symlink_metadata().is_err());
    for kept in [&theirs, &unnamed] {
        assert!(
            kept.symlink_metadata().is_ok(),
            "{} was removed",
            kept.display()
        );
    }
}

#[test]
fn only_a_name_with_the_soar_suffix_and_an_extension_is_managed() {
    assert!(has_managed_name(Path::new("apps/foo-soar.svg")));
    assert!(has_managed_name(Path::new("foo-soar.desktop")));
    assert!(!has_managed_name(Path::new("apps/custom-soar")));
    assert!(!has_managed_name(Path::new("apps/custom-soar.")));
    assert!(!has_managed_name(Path::new("com.example.Foo.desktop")));
}

/// Runs `test` in a child process whose XDG_DATA_HOME is a fresh directory,
/// and returns that directory inside the child. Other tests can read
/// XDG_DATA_HOME in parallel.
fn icon_test_root(test: &str) -> Option<std::path::PathBuf> {
    const CHILD: &str = "SOAR_TEST_ICON_CASE";
    if std::env::var(CHILD).as_deref() == Ok(test) {
        let root = std::env::current_dir().unwrap();
        assert_eq!(
            soar_utils::path::icons_dir(false),
            root.join("data/icons/hicolor")
        );
        return Some(root);
    }

    let dir = tempdir().unwrap();
    let root = dir.path().canonicalize().unwrap();
    let mut child = std::process::Command::new(std::env::current_exe().unwrap());
    child
        .arg("--exact")
        .arg(format!("package::remove::tests::{test}"))
        .current_dir(&root)
        .env("HOME", &root)
        .env("XDG_DATA_HOME", root.join("data"))
        .env("XDG_CONFIG_HOME", root.join("config"));
    // Soar takes its paths from these before its config.
    for (name, _) in std::env::vars_os() {
        if name.to_string_lossy().starts_with("SOAR_") {
            child.env_remove(name);
        }
    }
    child.env(CHILD, test);
    let status = child.status().unwrap();
    assert!(status.success(), "{test} failed: {status}");
    // An exact filter that matches zero tests also exits successfully.
    assert!(root.join("ran").exists(), "{test} did not run");
    None
}

#[test]
fn removing_an_icon_marks_the_icon_theme_changed() {
    let Some(root) = icon_test_root("removing_an_icon_marks_the_icon_theme_changed") else {
        return;
    };
    fs::write(root.join("ran"), "").unwrap();
    let mut config = Config::default_config::<&str>(&[]);
    config.bin_path = Some(root.join("bin").display().to_string());
    config.desktop_path = Some(root.join("applications").display().to_string());
    let theme = root.join("data/icons/hicolor");
    let apps = theme.join("scalable/apps");
    fs::create_dir_all(&apps).unwrap();
    let install = root.join("packages/tool-1.0-aaaaaaaaaaaa");
    let other = root.join("packages/other-1.0-aaaaaaaaaaaa");
    fs::create_dir_all(&install).unwrap();
    fs::create_dir_all(&other).unwrap();
    File::create(install.join("tool.svg")).unwrap();
    symlink(install.join("tool.svg"), apps.join("tool-soar.svg")).unwrap();
    let long_ago = std::time::SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(1_000_000);
    File::open(&theme).unwrap().set_modified(long_ago).unwrap();

    remove_install_links(&config, &other, None).unwrap();
    assert_eq!(fs::metadata(&theme).unwrap().modified().unwrap(), long_ago);

    remove_install_links(&config, &install, None).unwrap();
    assert!(apps.join("tool-soar.svg").symlink_metadata().is_err());
    assert!(fs::metadata(&theme).unwrap().modified().unwrap() > long_ago);
}
