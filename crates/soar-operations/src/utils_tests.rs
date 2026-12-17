use std::{
    collections::HashMap,
    fs::{self, File},
    path::{Path, PathBuf},
};

use soar_config::packages::BinaryMapping;
use soar_core::SoarResult;
use soar_db::models::types::{PackageFile, PackageProvide};
use tempfile::{TempDir, tempdir};

use super::{
    InstalledIndex, NameCounts, create_provide_symlinks, has_desktop_integration, is_installed,
    mangle_package_symlinks, replaceable_link,
};
/// One installed package of `name`, recorded under `family`.
fn installed_as(name: &str, family: Option<&str>, installed: bool) -> InstalledIndex {
    HashMap::from([(
        ("soarpkgs".to_string(), name.to_string()),
        vec![(family.map(str::to_string), installed)],
    )])
}

/// A repository offering `name` that many times over.
fn offering(name: &str, times: usize) -> NameCounts {
    HashMap::from([(("soarpkgs".to_string(), name.to_string()), times)])
}

#[test]
fn a_family_dropped_by_later_metadata_still_matches_what_was_installed() {
    // Installed when the metadata named the family after the package
    // itself. The repository has since stopped carrying one.
    let index = installed_as("widget", Some("widget"), true);

    assert!(is_installed(
        &index,
        &offering("widget", 1),
        "soarpkgs",
        "widget",
        None
    ));
    assert!(is_installed(
        &index,
        &offering("widget", 1),
        "soarpkgs",
        "widget",
        Some("widget")
    ));
}

#[test]
fn a_family_that_tells_two_packages_apart_still_has_to_match() {
    // busybox is not the package's own name, so it goes on counting.
    let index = installed_as("cat", Some("busybox"), true);

    assert!(is_installed(
        &index,
        &offering("cat", 2),
        "soarpkgs",
        "cat",
        Some("busybox")
    ));
    assert!(!is_installed(
        &index,
        &offering("cat", 2),
        "soarpkgs",
        "cat",
        Some("toybox")
    ));
    assert!(!is_installed(
        &index,
        &offering("cat", 2),
        "soarpkgs",
        "cat",
        None
    ));
}

#[test]
fn a_family_renamed_outright_matches_where_the_name_stands_for_one_package() {
    // Installed under a family the metadata no longer carries at all, so
    // there is nothing left to match on but the name.
    let index = installed_as("newpipe", Some("some.long.upstream-appimage"), true);

    assert!(is_installed(
        &index,
        &offering("newpipe", 1),
        "soarpkgs",
        "newpipe",
        None
    ));
}

#[test]
fn a_name_held_twice_over_is_not_matched_on_the_name_alone() {
    // Two builds of the name held at once, so which was meant is unclear
    // however few the repository offers.
    let index: InstalledIndex = HashMap::from([(
        ("soarpkgs".to_string(), "cat".to_string()),
        vec![
            (Some("busybox".to_string()), true),
            (Some("toybox".to_string()), true),
        ],
    )]);

    assert!(!is_installed(
        &index,
        &offering("cat", 1),
        "soarpkgs",
        "cat",
        None
    ));
}

#[test]
fn a_package_only_ever_uninstalled_is_not_installed() {
    let index = installed_as("widget", Some("widget"), false);

    assert!(!is_installed(
        &index,
        &offering("widget", 1),
        "soarpkgs",
        "widget",
        None
    ));
}

fn setup() -> (TempDir, PathBuf, PathBuf) {
    let root = tempdir().unwrap();
    let install = root.path().join("install");
    let bin = root.path().join("bin");
    fs::create_dir_all(&install).unwrap();
    fs::create_dir_all(&bin).unwrap();
    (root, install, bin)
}

/// A live target that only lexically sits under the packages root is
/// someone else's link: `..` resolves outside it.
#[test]
fn a_dotdot_target_is_not_owned() {
    use std::os::unix::fs::symlink;
    let root = tempdir().unwrap();
    let packages = root.path().join("packages");
    let install = packages.join("pkg-1.0");
    let bin = root.path().join("bin");
    fs::create_dir_all(&install).unwrap();
    fs::create_dir_all(&bin).unwrap();
    let outside = root.path().join("outside");
    fs::write(&outside, b"mine").unwrap();
    let link = bin.join("tool");
    symlink(format!("{}/../../outside", install.display()), &link).unwrap();
    assert!(
        link.exists(),
        "target resolves, so the link is not dangling"
    );
    assert!(!replaceable_link(&link, &packages));
    assert!(link.symlink_metadata().is_ok(), "the link stays");
}

/// A link whose target cannot even be statted is not dangling: a loop
/// reads as missing through `exists` but must stay put.
#[test]
fn an_unreadable_target_is_not_dangling() {
    use std::os::unix::fs::symlink;
    let root = tempdir().unwrap();
    let packages = root.path().join("packages");
    let bin = root.path().join("bin");
    fs::create_dir_all(&packages).unwrap();
    fs::create_dir_all(&bin).unwrap();
    let a = bin.join("a");
    let b = bin.join("b");
    symlink(&b, &a).unwrap();
    symlink(&a, &b).unwrap();
    assert!(!a.exists(), "a loop never resolves");
    assert!(!replaceable_link(&a, &packages));
    assert!(a.symlink_metadata().is_ok(), "the link stays");
}

#[test]
fn a_target_inside_the_root_is_owned() {
    use std::os::unix::fs::symlink;
    let root = tempdir().unwrap();
    let packages = root.path().join("packages");
    let install = packages.join("pkg-1.0");
    let bin = root.path().join("bin");
    fs::create_dir_all(&install).unwrap();
    fs::create_dir_all(&bin).unwrap();
    let target = install.join("tool");
    fs::write(&target, b"#!/bin/sh\n").unwrap();
    let link = bin.join("tool");
    symlink(&target, &link).unwrap();
    assert!(replaceable_link(&link, &packages));
}

fn is_symlink(path: &std::path::Path) -> bool {
    path.symlink_metadata()
        .map(|m| m.file_type().is_symlink())
        .unwrap_or(false)
}

fn permission_bits(path: &std::path::Path) -> u32 {
    use std::os::unix::fs::PermissionsExt;
    path.metadata().unwrap().permissions().mode() & 0o777
}

#[test]
fn command_rollback_restores_the_exact_displaced_link_for_every_layout() {
    use std::os::unix::fs::symlink;

    for layout in ["default", "provide", "mapped", "listed"] {
        let (root, install, bin) = setup();
        let old = root.path().join("old");
        fs::create_dir(&old).unwrap();
        fs::write(old.join("tool"), "working").unwrap();
        let link = bin.join("tool");
        symlink("../old/tool", &link).unwrap();

        let source = if layout == "listed" {
            fs::create_dir(install.join("bin")).unwrap();
            install.join("bin/tool")
        } else {
            install.join("tool")
        };
        fs::write(&source, "#!/bin/sh\n").unwrap();
        let mappings = [BinaryMapping {
            source: "tool".into(),
            link_as: Some("tool".into()),
        }];
        let provides = [PackageProvide::from_string("tool")];
        let mut pending = super::PendingCommands::default();
        super::link_commands(
            &install,
            &bin,
            (layout == "provide").then_some(&provides),
            "tool",
            "1",
            None,
            (layout == "mapped").then_some(&mappings),
            None,
            None,
            Some(&mut pending),
            false,
        )
        .unwrap();
        assert_eq!(fs::read_link(&link).unwrap(), source, "{layout}");
        drop(pending);
        assert_eq!(
            fs::read_link(&link).unwrap(),
            PathBuf::from("../old/tool"),
            "{layout}"
        );
        assert_eq!(fs::read_to_string(&link).unwrap(), "working");
    }
}

#[test]
fn command_rollback_leaves_a_later_owner_alone() {
    use std::os::unix::fs::symlink;

    let (root, install, bin) = setup();
    let second = root.path().join("second");
    fs::create_dir(&second).unwrap();
    let mut pending = super::PendingCommands::default();
    let provides = ["shared", "private", "first"].map(PackageProvide::from_string);
    for name in ["shared", "private", "first"] {
        fs::write(install.join(name), "first").unwrap();
    }
    // A temporarily displaced directory makes old links look stale.
    let stale = bin.join("stale");
    symlink(install.join("stale"), &stale).unwrap();
    super::link_commands(
        &install,
        &bin,
        Some(&provides),
        "first",
        "1",
        None,
        None,
        None,
        None,
        Some(&mut pending),
        false,
    )
    .unwrap();
    assert!(!stale.is_symlink());
    fs::write(second.join("shared"), "second").unwrap();
    create_provide_symlinks(&second, &bin, &provides[..1], None).unwrap();
    fs::remove_file(bin.join("private")).unwrap();
    fs::write(bin.join("private"), "mine").unwrap();
    drop(pending);
    assert_eq!(fs::read_link(&stale).unwrap(), install.join("stale"));
    assert_eq!(
        fs::read_link(bin.join("shared")).unwrap(),
        second.join("shared")
    );
    assert_eq!(fs::read_to_string(bin.join("private")).unwrap(), "mine");
    assert!(!bin.join("first").is_symlink());
}

#[test]
fn command_rollback_skips_aborted_overlapping_publishers_in_either_order() {
    use std::os::unix::fs::symlink;

    for first_done in [true, false] {
        for (keep_bar, keep_foo, winner) in [
            (false, false, "foo-v1"),
            (true, false, "bar-v2"),
            (false, true, "foo-v2"),
            (true, true, "foo-v2"),
        ] {
            let (root, _, bin) = setup();
            let publish = |dir: &str| {
                let dir = root.path().join(dir);
                fs::create_dir(&dir).unwrap();
                fs::write(dir.join("foo"), "new").unwrap();
                let mut pending = super::PendingCommands::default();
                create_provide_symlinks(
                    &dir,
                    &bin,
                    &[PackageProvide::from_string("foo")],
                    Some(&mut pending),
                )
                .unwrap();
                pending
            };
            let initial = root.path().join("foo-v1");
            fs::create_dir(&initial).unwrap();
            fs::write(initial.join("foo"), "working").unwrap();
            let link = bin.join("foo");
            symlink(initial.join("foo"), &link).unwrap();
            // Different package locks permit bar and foo to publish the
            // same command, then finish recording in either order.
            let bar = publish("bar-v2");
            let foo = publish("foo-v2");
            let finish = |pending: super::PendingCommands, keep| {
                if keep {
                    pending.keep();
                }
            };
            if first_done {
                finish(bar, keep_bar);
                assert_eq!(
                    fs::read_link(&link).unwrap(),
                    root.path().join("foo-v2/foo")
                );
                finish(foo, keep_foo);
            } else {
                finish(foo, keep_foo);
                finish(bar, keep_bar);
            }
            assert_eq!(
                fs::read_link(&link).unwrap(),
                root.path().join(winner).join("foo")
            );
        }
    }
}

#[test]
fn command_rollback_tracks_stale_removal_and_republication_across_targets() {
    use std::os::unix::fs::symlink;

    let (root, install, bin) = setup();
    let stale = bin.join("foo");
    let original = install.join("missing");
    symlink(&original, &stale).unwrap();
    let mut first = super::PendingCommands::default();
    super::clear_stale_commands(&bin, &install, Some(&mut first));
    assert!(!stale.is_symlink());
    let mut second = super::PendingCommands::default();
    let provides = [
        PackageProvide::from_string("foo"),
        PackageProvide::from_string("bar"),
    ];
    let other = root.path().join("other");
    fs::create_dir(&other).unwrap();
    for dir in [&install, &other] {
        fs::write(dir.join("foo"), "new").unwrap();
        fs::write(dir.join("bar"), "extra").unwrap();
    }
    create_provide_symlinks(&other, &bin, &provides, Some(&mut second)).unwrap();
    create_provide_symlinks(&install, &bin, &provides[..1], Some(&mut first)).unwrap();
    drop(first);
    assert_eq!(fs::read_link(&stale).unwrap(), other.join("foo"));
    assert_eq!(fs::read_link(bin.join("bar")).unwrap(), other.join("bar"));
    drop(second);
    assert_eq!(fs::read_link(&stale).unwrap(), original);
    assert!(!bin.join("bar").is_symlink());
}

#[test]
fn retiring_a_hidden_command_leaves_other_restore_targets_intact() {
    use std::os::unix::fs::symlink;

    let (root, first_dir, bin) = setup();
    let retired = root.path().join("retired");
    fs::create_dir(&retired).unwrap();
    fs::write(retired.join("legacy"), "old").unwrap();
    symlink(&retired, root.path().join("alias")).unwrap();
    symlink("../alias/legacy", bin.join("legacy")).unwrap();
    fs::write(root.path().join("other"), "working").unwrap();
    symlink("../other", bin.join("other")).unwrap();

    let second_dir = root.path().join("second");
    fs::create_dir(&second_dir).unwrap();
    let publish = |dir: &std::path::Path| {
        fs::write(dir.join("legacy"), "next").unwrap();
        fs::write(dir.join("other"), "next").unwrap();
        let mut pending = super::PendingCommands::default();
        let provides = ["legacy", "other"].map(PackageProvide::from_string);
        create_provide_symlinks(dir, &bin, &provides, Some(&mut pending)).unwrap();
        pending
    };
    let first = publish(&first_dir);
    let second = publish(&second_dir);
    super::retire_commands(&bin, &retired);
    drop(first);
    assert_eq!(
        bin.join("legacy").read_link().unwrap(),
        second_dir.join("legacy")
    );
    drop(second);
    assert!(!bin.join("legacy").is_symlink());
    assert_eq!(
        bin.join("other").read_link().unwrap(),
        PathBuf::from("../other")
    );
    assert_eq!(fs::read_to_string(bin.join("other")).unwrap(), "working");
}

#[test]
fn creates_symlink_for_plain_provide() {
    let (_root, install, bin) = setup();
    File::create(install.join("clipcat")).unwrap();

    let provides = vec![PackageProvide::from_string("clipcat")];
    let created = create_provide_symlinks(&install, &bin, &provides, None).unwrap();

    let link = bin.join("clipcat");
    assert_eq!(created, vec![(install.join("clipcat"), link.clone())]);
    assert_eq!(fs::read_link(&link).unwrap(), install.join("clipcat"));
}

#[test]
fn a_missing_provide_leaves_an_existing_command_alone() {
    let (root, install, bin) = setup();
    let other = root.path().join("other");
    fs::create_dir_all(&other).unwrap();
    File::create(other.join("helper")).unwrap();
    let link = bin.join("helper");
    std::os::unix::fs::symlink(other.join("helper"), &link).unwrap();

    let provides = vec![PackageProvide::from_string("helper")];
    let created = create_provide_symlinks(&install, &bin, &provides, None).unwrap();

    assert!(created.is_empty());
    assert_eq!(fs::read_link(&link).unwrap(), other.join("helper"));
}

#[test]
fn a_dangling_provide_is_not_linked() {
    let (_root, install, bin) = setup();
    std::os::unix::fs::symlink(install.join("gone"), install.join("helper")).unwrap();

    let provides = vec![PackageProvide::from_string("helper")];
    let created = create_provide_symlinks(&install, &bin, &provides, None).unwrap();

    assert!(created.is_empty());
    assert!(bin.join("helper").symlink_metadata().is_err());
}

#[test]
fn creates_both_symlinks_for_keep_both() {
    let (_root, install, bin) = setup();
    File::create(install.join("clipcatd")).unwrap();

    let provides = vec![PackageProvide::from_string("clipcatd==clipcat")];
    let created = create_provide_symlinks(&install, &bin, &provides, None).unwrap();

    assert_eq!(created.len(), 2);
    assert!(is_symlink(&bin.join("clipcatd")));
    assert!(is_symlink(&bin.join("clipcat")));
}

#[test]
fn skips_unsafe_target() {
    let (root, install, bin) = setup();
    // bin.join("../victim") resolves to root/victim, outside bin.
    let victim = root.path().join("victim");
    File::create(&victim).unwrap();

    let provides = vec![PackageProvide::from_string("clipcat=>../victim")];
    let created = create_provide_symlinks(&install, &bin, &provides, None).unwrap();

    assert!(created.is_empty());
    assert!(
        victim.symlink_metadata().unwrap().file_type().is_file(),
        "unsafe target must not be replaced by a symlink"
    );
}

#[test]
fn skips_unsafe_symlink_to_bin_name() {
    let (root, install, bin) = setup();
    let victim = root.path().join("evil");
    File::create(&victim).unwrap();

    let provides = vec![PackageProvide::from_string("@../evil")];
    let created = create_provide_symlinks(&install, &bin, &provides, None).unwrap();

    assert!(created.is_empty());
    assert!(victim.symlink_metadata().unwrap().file_type().is_file());
}

#[test]
fn leaves_a_foreign_file_for_provide_names() {
    let (_root, install, bin) = setup();
    File::create(install.join("clipcat")).unwrap();
    let keep = bin.join("clipcat");
    fs::write(&keep, b"mine").unwrap();

    let provides = vec![PackageProvide::from_string("clipcat")];
    let created = create_provide_symlinks(&install, &bin, &provides, None).unwrap();

    assert!(created.is_empty());
    assert_eq!(fs::read(&keep).unwrap(), b"mine");
}

#[test]
fn replaces_an_owned_provide_symlink() {
    use std::os::unix::fs::symlink;
    let (_root, install, bin) = setup();
    let target = install.join("clipcat");
    File::create(&target).unwrap();
    symlink(&target, bin.join("clipcat")).unwrap();

    let provides = vec![PackageProvide::from_string("clipcat")];
    let created = create_provide_symlinks(&install, &bin, &provides, None).unwrap();

    assert_eq!(created.len(), 1);
    assert_eq!(fs::read_link(bin.join("clipcat")).unwrap(), target);
}

#[tokio::test]
async fn a_foreign_file_in_bin_dir_survives_mangling() {
    let (_root, install, bin) = setup();
    fs::write(install.join("tool"), b"#!/bin/sh\n").unwrap();
    let keep = bin.join("tool");
    fs::write(&keep, b"mine").unwrap();

    let binaries = vec![BinaryMapping {
        source: "tool".to_string(),
        link_as: None,
    }];
    let created = mangle_package_symlinks(
        &install,
        &bin,
        None,
        "pkg",
        "1.0",
        None,
        Some(&binaries),
        None,
        None,
    )
    .await
    .unwrap();

    assert!(created.is_empty());
    assert_eq!(fs::read(&keep).unwrap(), b"mine");
}

#[tokio::test]
async fn a_foreign_symlink_in_bin_dir_survives_mangling() {
    use std::os::unix::fs::symlink;
    let (_root, install, bin) = setup();
    let other = tempdir().unwrap();
    let foreign_target = other.path().join("tool");
    fs::write(&foreign_target, b"foreign").unwrap();
    fs::write(install.join("tool"), b"#!/bin/sh\n").unwrap();
    symlink(&foreign_target, bin.join("tool")).unwrap();

    let binaries = vec![BinaryMapping {
        source: "tool".to_string(),
        link_as: None,
    }];
    let created = mangle_package_symlinks(
        &install,
        &bin,
        None,
        "pkg",
        "1.0",
        None,
        Some(&binaries),
        None,
        None,
    )
    .await
    .unwrap();

    assert!(created.is_empty());
    assert_eq!(fs::read_link(bin.join("tool")).unwrap(), foreign_target);
}

#[tokio::test]
async fn an_owned_link_is_replaced() {
    use std::os::unix::fs::symlink;
    let (_root, install, bin) = setup();
    let source = install.join("tool");
    fs::write(&source, b"#!/bin/sh\n").unwrap();
    symlink(&source, bin.join("tool")).unwrap();

    let binaries = vec![BinaryMapping {
        source: "tool".to_string(),
        link_as: None,
    }];
    let created = mangle_package_symlinks(
        &install,
        &bin,
        None,
        "pkg",
        "1.0",
        None,
        Some(&binaries),
        None,
        None,
    )
    .await
    .unwrap();

    assert_eq!(created.len(), 1);
    assert_eq!(fs::read_link(bin.join("tool")).unwrap(), source);
}

#[tokio::test]
async fn a_dangling_link_is_claimed() {
    use std::os::unix::fs::symlink;
    let (_root, install, bin) = setup();
    let source = install.join("tool");
    fs::write(&source, b"#!/bin/sh\n").unwrap();
    symlink("/nonexistent/soar-test-target", bin.join("tool")).unwrap();

    let binaries = vec![BinaryMapping {
        source: "tool".to_string(),
        link_as: None,
    }];
    let created = mangle_package_symlinks(
        &install,
        &bin,
        None,
        "pkg",
        "1.0",
        None,
        Some(&binaries),
        None,
        None,
    )
    .await
    .unwrap();

    assert_eq!(created.len(), 1);
    assert_eq!(fs::read_link(bin.join("tool")).unwrap(), source);
}

#[tokio::test]
async fn a_symlinked_source_is_never_chmodded_through() {
    use std::os::unix::fs::{PermissionsExt, symlink};
    let (_root, install, bin) = setup();
    let other = tempdir().unwrap();
    let victim = other.path().join("tool");
    fs::write(&victim, b"#!/bin/sh\n").unwrap();
    fs::set_permissions(&victim, fs::Permissions::from_mode(0o644)).unwrap();
    let packaged_bin = install.join("bin");
    fs::create_dir_all(&packaged_bin).unwrap();
    symlink(&victim, packaged_bin.join("tool")).unwrap();

    let files = vec![PackageFile {
        source: String::new(),
        to: "bin/tool".to_string(),
        alias: Vec::new(),
        env: Vec::new(),
    }];
    let created = mangle_package_symlinks(
        &install,
        &bin,
        None,
        "pkg",
        "1.0",
        None,
        None,
        None,
        Some(&files),
    )
    .await
    .unwrap();

    assert_eq!(created.len(), 1);
    assert_eq!(permission_bits(&victim), 0o644);
    assert_eq!(
        fs::read_link(bin.join("tool")).unwrap(),
        packaged_bin.join("tool")
    );
}

#[tokio::test]
async fn env_files_link_to_their_wrapper() {
    let (_root, install, bin) = setup();
    let packaged_bin = install.join("bin");
    fs::create_dir_all(&packaged_bin).unwrap();
    fs::write(packaged_bin.join("tool"), b"#!/bin/sh\n").unwrap();
    std::os::unix::fs::symlink("tool", packaged_bin.join("alias")).unwrap();
    let wrappers = install.join(".wrappers");
    fs::create_dir_all(&wrappers).unwrap();
    fs::write(wrappers.join("tool"), b"#!/bin/sh\n").unwrap();
    fs::write(wrappers.join("alias"), b"#!/bin/sh\n").unwrap();

    let files = vec![PackageFile {
        source: String::new(),
        to: "bin/tool".to_string(),
        alias: vec!["bin/alias".to_string()],
        env: vec!["A=1".to_string()],
    }];
    let created = mangle_package_symlinks(
        &install,
        &bin,
        None,
        "pkg",
        "1.0",
        None,
        None,
        None,
        Some(&files),
    )
    .await
    .unwrap();

    assert_eq!(created.len(), 2);
    assert_eq!(
        fs::read_link(bin.join("tool")).unwrap(),
        wrappers.join("tool")
    );
    assert_eq!(
        fs::read_link(bin.join("alias")).unwrap(),
        wrappers.join("alias")
    );
    assert_eq!(permission_bits(&packaged_bin.join("tool")) & 0o111, 0o111);
}

#[tokio::test]
async fn an_alias_beside_its_target_still_links() {
    use std::os::unix::fs::symlink;
    let (_root, install, bin) = setup();
    let packaged_bin = install.join("bin");
    fs::create_dir_all(&packaged_bin).unwrap();
    fs::write(packaged_bin.join("tool"), b"#!/bin/sh\n").unwrap();
    symlink("tool", packaged_bin.join("alias")).unwrap();

    let files = vec![PackageFile {
        source: String::new(),
        to: "bin/tool".to_string(),
        alias: vec!["bin/alias".to_string()],
        env: Vec::new(),
    }];
    let created = mangle_package_symlinks(
        &install,
        &bin,
        None,
        "pkg",
        "1.0",
        None,
        None,
        None,
        Some(&files),
    )
    .await
    .unwrap();

    assert_eq!(created.len(), 2);
    assert_eq!(
        fs::read_link(bin.join("alias")).unwrap(),
        packaged_bin.join("alias")
    );
}

/// A file list can place `bin/` whole, and an extra can add a command
/// beside a listed one; neither names each command in the list.
#[tokio::test]
async fn every_command_a_layout_leaves_in_bin_is_linked() {
    let (_root, install, bin) = setup();
    let packaged_bin = install.join("bin");
    fs::create_dir_all(packaged_bin.join("nested")).unwrap();
    fs::write(packaged_bin.join("tool"), b"#!/bin/sh\n").unwrap();
    fs::write(packaged_bin.join("daemon"), b"#!/bin/sh\n").unwrap();
    fs::write(packaged_bin.join("nested/inner"), b"#!/bin/sh\n").unwrap();

    let files = vec![PackageFile {
        source: "bin".to_string(),
        to: "bin".to_string(),
        alias: Vec::new(),
        env: Vec::new(),
    }];
    let created = mangle_package_symlinks(
        &install,
        &bin,
        None,
        "pkg",
        "1.0",
        None,
        None,
        None,
        Some(&files),
    )
    .await
    .unwrap();

    let mut linked: Vec<_> = created
        .iter()
        .map(|(_, link)| link.file_name().unwrap().to_owned())
        .collect();
    linked.sort();
    assert_eq!(linked, ["daemon", "tool"]);
    assert!(!bin.join("nested").exists());
}

/// The first link stands for the package, so a listed command leads
/// whatever else the layout left in `bin/`.
#[tokio::test]
async fn listed_commands_are_linked_first() {
    let (_root, install, bin) = setup();
    let packaged_bin = install.join("bin");
    fs::create_dir_all(&packaged_bin).unwrap();
    for name in ["app", "a-helper", "z-helper"] {
        fs::write(packaged_bin.join(name), b"#!/bin/sh\n").unwrap();
    }

    let files = vec![PackageFile {
        source: String::new(),
        to: "bin/app".to_string(),
        alias: Vec::new(),
        env: Vec::new(),
    }];
    let created = mangle_package_symlinks(
        &install,
        &bin,
        None,
        "pkg",
        "1.0",
        None,
        None,
        None,
        Some(&files),
    )
    .await
    .unwrap();

    let linked: Vec<_> = created
        .iter()
        .map(|(_, link)| link.file_name().unwrap().to_owned())
        .collect();
    assert_eq!(linked, ["app", "a-helper", "z-helper"]);
}

/// `bin/..` slips past a slash check; the gate must see through it.
#[tokio::test]
async fn a_dotdot_file_list_entry_never_leaves_the_bin_dir() {
    let (root, install, bin) = setup();
    let victim = root.path().join("evil");
    File::create(&victim).unwrap();

    let files = vec![PackageFile {
        source: String::new(),
        to: "bin/../evil".to_string(),
        alias: Vec::new(),
        env: Vec::new(),
    }];
    let created = mangle_package_symlinks(
        &install,
        &bin,
        None,
        "pkg",
        "1.0",
        None,
        None,
        None,
        Some(&files),
    )
    .await
    .unwrap();

    assert!(created.is_empty());
    assert!(
        victim.symlink_metadata().unwrap().file_type().is_file(),
        "unsafe entry must not replace the file outside bin"
    );
}

/// `link_as` is free-form metadata; unchecked it escapes the bin dir.
#[tokio::test]
async fn an_unsafe_link_as_never_leaves_the_bin_dir() {
    let (root, install, bin) = setup();
    fs::write(install.join("tool"), b"#!/bin/sh\n").unwrap();
    let victim = root.path().join("evil");
    File::create(&victim).unwrap();

    let binaries = vec![BinaryMapping {
        source: "tool".to_string(),
        link_as: Some("../evil".to_string()),
    }];
    let created = mangle_package_symlinks(
        &install,
        &bin,
        None,
        "pkg",
        "1.0",
        None,
        Some(&binaries),
        None,
        None,
    )
    .await
    .unwrap();

    assert!(created.is_empty());
    assert!(
        victim.symlink_metadata().unwrap().file_type().is_file(),
        "unsafe link name must not replace the file outside bin"
    );
}

#[tokio::test]
async fn a_script_named_for_the_package_is_linked() {
    let (_root, install, bin) = setup();
    let script = install.join("tool.sh");
    fs::write(&script, b"#!/bin/sh\n").unwrap();

    let created = mangle_package_symlinks(
        &install, &bin, None, "tool.sh", "1.0", None, None, None, None,
    )
    .await
    .unwrap();

    assert_eq!(created.len(), 1);
    assert_eq!(fs::read_link(bin.join("tool.sh")).unwrap(), script);
}

#[tokio::test]
async fn a_script_with_another_name_is_not_linked() {
    let (_root, install, bin) = setup();
    fs::write(install.join("install.sh"), b"#!/bin/sh\n").unwrap();

    let created =
        mangle_package_symlinks(&install, &bin, None, "tool", "1.0", None, None, None, None)
            .await
            .unwrap();

    assert!(created.is_empty());
}

/// The fallback link deletes first, so an unsafe name is refused here.
#[tokio::test]
async fn an_unsafe_package_name_refuses_the_fallback_link() {
    let (_root, install, bin) = setup();
    // ELF magic only: discovery reads the header, never executes.
    fs::write(install.join("tool"), [0x7f, b'E', b'L', b'F']).unwrap();

    let err = mangle_package_symlinks(
        &install, &bin, None, "../evil", "1.0", None, None, None, None,
    )
    .await
    .unwrap_err();

    assert!(
        err.to_string().contains("not a valid path component"),
        "{err}"
    );
}

#[tokio::test]
async fn a_link_left_by_an_earlier_layout_is_removed() {
    use std::os::unix::fs::symlink;
    let (_root, install, bin) = setup();
    fs::create_dir_all(install.join("bin")).unwrap();
    fs::write(install.join("bin/new"), b"#!/bin/sh\n").unwrap();
    symlink(install.join("bin/old"), bin.join("old")).unwrap();
    let elsewhere = tempdir().unwrap();
    symlink(elsewhere.path().join("gone"), bin.join("foreign")).unwrap();

    mangle_package_symlinks(&install, &bin, None, "pkg", "1.0", None, None, None, None)
        .await
        .unwrap();

    assert!(!bin.join("old").is_symlink());
    assert!(bin.join("new").is_symlink());
    assert!(bin.join("foreign").is_symlink());
}

fn link_for_install(
    install: &Path,
    bin: &Path,
    provides: Option<&[PackageProvide]>,
) -> SoarResult<Vec<(PathBuf, PathBuf)>> {
    super::link_commands(
        install, bin, provides, "tool", "1", None, None, None, None, None, true,
    )
}

#[test]
fn an_install_with_no_executable_fails() {
    let (_root, install, bin) = setup();
    fs::write(install.join("README"), b"text\n").unwrap();

    let err = link_for_install(&install, &bin, None).unwrap_err();

    assert!(err.to_string().contains("no executable found"), "{err}");
}

#[test]
fn an_install_whose_provide_is_missing_fails() {
    let (_root, install, bin) = setup();
    let provides = [PackageProvide::from_string("tool")];

    let err = link_for_install(&install, &bin, Some(&provides)).unwrap_err();

    assert!(err.to_string().contains("no executable found"), "{err}");
}

#[test]
fn an_install_with_only_directories_in_bin_fails() {
    let (_root, install, bin) = setup();
    fs::create_dir_all(install.join("bin/lib")).unwrap();

    let err = link_for_install(&install, &bin, None).unwrap_err();

    assert!(err.to_string().contains("no executable found"), "{err}");
}

#[test]
fn an_install_whose_command_is_blocked_still_succeeds() {
    let (_root, install, bin) = setup();
    fs::write(install.join("tool"), [0x7f, b'E', b'L', b'F']).unwrap();
    fs::write(bin.join("tool"), b"mine").unwrap();

    let created = link_for_install(&install, &bin, None).unwrap();

    assert!(created.is_empty());
    assert_eq!(fs::read(bin.join("tool")).unwrap(), b"mine");
}

#[test]
fn an_install_whose_provide_is_a_dangling_link_fails() {
    let (_root, install, bin) = setup();
    std::os::unix::fs::symlink(install.join("gone"), install.join("tool")).unwrap();
    let provides = [PackageProvide::from_string("tool")];

    let err = link_for_install(&install, &bin, Some(&provides)).unwrap_err();

    assert!(err.to_string().contains("no executable found"), "{err}");
}

#[test]
fn a_bin_dir_with_no_commands_falls_back_to_the_package_binary() {
    let (_root, install, bin) = setup();
    fs::create_dir_all(install.join("bin/assets")).unwrap();
    fs::write(install.join("tool"), [0x7f, b'E', b'L', b'F']).unwrap();

    let created = link_for_install(&install, &bin, None).unwrap();

    assert_eq!(created, [(install.join("tool"), bin.join("tool"))]);
}

#[tokio::test]
async fn a_switch_also_looks_past_a_bin_dir_with_no_files() {
    let (_root, install, bin) = setup();
    fs::create_dir_all(install.join("bin/assets")).unwrap();
    fs::write(install.join("tool"), [0x7f, b'E', b'L', b'F']).unwrap();

    let created =
        mangle_package_symlinks(&install, &bin, None, "tool", "1", None, None, None, None)
            .await
            .unwrap();

    assert_eq!(created, [(install.join("tool"), bin.join("tool"))]);
}

#[test]
fn an_install_whose_only_provide_is_a_directory_fails() {
    let (_root, install, bin) = setup();
    fs::create_dir_all(install.join("runner")).unwrap();
    fs::write(bin.join("runner"), b"mine").unwrap();
    let provides = [PackageProvide::from_string("runner")];

    let err = link_for_install(&install, &bin, Some(&provides)).unwrap_err();

    assert!(err.to_string().contains("no executable found"), "{err}");
}

/// Whether a package of the repository `extra`, whose setting is `repo`,
/// gets desktop entries when the index gives it `index` and the request
/// `setting`.
fn repository_desktop_integration(
    repo: Option<bool>,
    index: Option<bool>,
    setting: Option<bool>,
) -> bool {
    let mut config = soar_config::config::Config::default_config::<&str>(&[]);
    config.desktop_integration = None;
    config.repositories = vec![soar_config::repository::Repository {
        name: "extra".into(),
        url: "https://example.com/metadata".into(),
        desktop_integration: repo,
        pubkey: None,
        enabled: Some(true),
        signature_verification: None,
        sync_interval: None,
    }];
    let package = soar_core::database::models::Package {
        pkg_name: "tool".into(),
        repo_name: "extra".into(),
        desktop_integration: index,
        ..Default::default()
    };
    has_desktop_integration(&package, setting, &config)
}

#[test]
fn a_repository_package_follows_the_setting_of_its_repository() {
    assert!(repository_desktop_integration(None, None, None));
    assert!(!repository_desktop_integration(Some(false), None, None));
}

#[test]
fn the_index_turns_off_desktop_entries_that_the_repository_allows() {
    assert!(!repository_desktop_integration(
        Some(true),
        Some(false),
        None
    ));
}

#[test]
fn the_setting_of_a_package_overrides_its_repository_and_index() {
    assert!(repository_desktop_integration(
        Some(false),
        Some(false),
        Some(true)
    ));
    assert!(!repository_desktop_integration(
        Some(true),
        None,
        Some(false)
    ));
}
