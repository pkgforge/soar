use std::{
    fs::{self, File},
    os::unix::fs::symlink,
};

use soar_db::models::types::PackageProvide;
use tempfile::tempdir;

use super::{path_inside_packages, remove_command_links, remove_provide_symlinks};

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
