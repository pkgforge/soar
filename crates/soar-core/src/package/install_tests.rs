use std::{
    fs,
    path::{Path, PathBuf},
};

use soar_db::models::types::{PackageExtra, PackageFile, PackageProvide};
use tempfile::tempdir;

use super::{
    Package, apply_file_layout, calculate_checksum, checksummed_binary, clear_for_promotion,
    install_extras, relative_to, resolve_source, validate_relative_path,
};

/// Runs `install_extras`, which never waits on anything, to completion.
fn install_side_files(package: &Package, dir: &Path) {
    let future = std::pin::pin!(install_extras(package, dir, 8));
    let mut cx = std::task::Context::from_waker(std::task::Waker::noop());
    match std::future::Future::poll(future, &mut cx) {
        std::task::Poll::Ready(result) => result.unwrap(),
        std::task::Poll::Pending => panic!("install_extras waited"),
    }
}

/// A package with one side file at `to`, served from nowhere, so any
/// download attempt fails.
fn with_side_file(to: &str, blake3: Option<String>) -> Package {
    Package {
        extra: Some(vec![PackageExtra {
            url: "http://127.0.0.1:9/unreachable".into(),
            to: to.into(),
            blake3,
            sha256: None,
        }]),
        ..Default::default()
    }
}

#[test]
fn a_retry_archive_skips_existing_members_and_keeps_only_its_checkpoint() {
    use std::os::unix::fs::symlink;

    use soar_dl::{
        types::ResumeInfo,
        xattr::{remove_resume, write_resume},
    };

    let root = tempdir().unwrap();
    let output = root.path().join("hello");
    fs::create_dir(&output).unwrap();
    let url = "https://example.invalid/pkg.zip";
    let reserve = || super::RetryArchive::reserve(&output, url).unwrap();
    let slot = |i| {
        root.path()
            .join(format!(".soar-download-{}-{i}", super::hash_string(url)))
    };
    let member = output.join("hello");
    fs::write(&member, b"keep").unwrap();
    let progress = ResumeInfo {
        downloaded: 4,
        total: 10,
        etag: Some("\"v1\"".into()),
        last_modified: None,
        segments: None,
    };
    if write_resume(&member, &progress).is_err() {
        eprintln!("skipping: filesystem lacks user xattrs");
        return;
    }
    symlink(&output, slot(0)).unwrap();
    for i in 1..=3 {
        fs::create_dir(slot(i)).unwrap();
    }
    symlink(&member, slot(1).join("hello")).unwrap();
    let linked = output.join("linked");
    fs::write(&linked, b"also").unwrap();
    write_resume(&linked, &progress).unwrap();
    fs::hard_link(&linked, slot(2).join("hello")).unwrap();
    fs::write(slot(3).join("hello"), b"ship").unwrap();

    let first = reserve();
    assert_eq!(first.dir, slot(4));
    fs::write(&first.path, b"cut").unwrap();
    drop(first);
    assert!(!slot(4).exists());

    let second = reserve();
    fs::write(&second.path, b"part").unwrap();
    write_resume(&second.path, &progress).unwrap();
    drop(second);
    let third = reserve();
    assert_eq!(fs::read(&third.path).unwrap(), b"part");
    remove_resume(&third.path).unwrap();
    drop(third);
    assert!(!slot(4).exists());
    assert_eq!(fs::read(member).unwrap(), b"keep");
    assert_eq!(fs::read(linked).unwrap(), b"also");
    assert_eq!(fs::read(slot(3).join("hello")).unwrap(), b"ship");
}

#[test]
fn a_leftover_program_without_a_hash_is_removed() {
    let dir = tempdir().unwrap();
    let program = dir.path().join("helper");
    fs::copy(std::env::current_exe().unwrap(), &program).unwrap();
    fs::write(dir.path().join("LICENSE"), "text").unwrap();

    install_side_files(&with_side_file("helper", None), dir.path());
    install_side_files(&with_side_file("LICENSE", None), dir.path());

    assert!(!program.exists());
    assert!(dir.path().join("LICENSE").exists());
}

#[test]
fn a_leftover_side_file_is_kept_only_while_it_matches_its_hash() {
    let dir = tempdir().unwrap();
    let file = dir.path().join("helper");
    fs::copy(std::env::current_exe().unwrap(), &file).unwrap();
    let sum = calculate_checksum(&file).unwrap();

    install_side_files(
        &with_side_file("helper", Some(sum.to_uppercase())),
        dir.path(),
    );
    assert!(file.exists(), "a matching file was dropped");

    install_side_files(&with_side_file("helper", Some("0".repeat(64))), dir.path());
    assert!(!file.exists(), "a mismatched file was kept");
}

#[test]
fn a_side_file_can_go_in_a_directory() {
    let dir = tempdir().unwrap();
    let sum = calculate_checksum(std::env::current_exe().unwrap()).unwrap();
    fs::create_dir_all(dir.path().join("bin")).unwrap();
    fs::copy(
        std::env::current_exe().unwrap(),
        dir.path().join("bin/helper"),
    )
    .unwrap();

    install_side_files(&with_side_file("bin/helper", Some(sum)), dir.path());

    assert!(dir.path().join("bin/helper").is_file());
}

#[test]
fn a_side_file_is_never_written_through_a_link() {
    use std::os::unix::fs::symlink;
    let root = tempdir().unwrap();
    let outside = root.path().join("outside");
    let install = root.path().join("install");
    fs::create_dir_all(&outside).unwrap();
    fs::create_dir_all(&install).unwrap();
    fs::write(outside.join("LICENSE"), "keep").unwrap();
    symlink(&outside, install.join("share")).unwrap();

    install_side_files(
        &with_side_file("share/LICENSE", Some("0".repeat(64))),
        &install,
    );

    assert_eq!(fs::read(outside.join("LICENSE")).unwrap(), b"keep");
}

#[test]
fn alias_beside_its_target_is_just_the_name() {
    assert_eq!(
        relative_to("bin/fdfind", "bin/fd").unwrap(),
        Path::new("fd")
    );
}

#[test]
fn extract_paths_reject_only_parent_components() {
    for ok in ["foo..bar", "a/..b", "..a/b", "./bin", "a/b"] {
        assert!(validate_relative_path(ok, "extract_root").is_ok(), "{ok}");
    }
    for bad in ["..", "../x", "a/../b", "a/..", "/abs"] {
        assert!(
            validate_relative_path(bad, "extract_root").is_err(),
            "{bad}"
        );
    }
}

#[test]
fn alias_in_another_directory_climbs_out() {
    assert_eq!(
        relative_to("share/man/man1/fdfind.1", "share/man/man1/fd.1").unwrap(),
        Path::new("fd.1")
    );
    assert_eq!(
        relative_to("bin/fd", "libexec/fd").unwrap(),
        Path::new("../libexec/fd")
    );
    assert_eq!(relative_to("fd", "bin/fd").unwrap(), Path::new("bin/fd"));
}

#[test]
fn ambiguous_basename_resolves_to_first_match() {
    let present = vec![PathBuf::from("/pkg/a/tool"), PathBuf::from("/pkg/b/tool")];
    let hit = resolve_source(
        "bin/tool",
        Path::new("/pkg"),
        &present,
        Path::new("/artifact"),
    );
    assert_eq!(hit, Some(PathBuf::from("/pkg/a/tool")));
}

#[test]
fn promotion_clears_a_planted_link_without_following_it() {
    use std::os::unix::fs::symlink;
    let root = tempdir().unwrap();
    let outside = root.path().join("outside");
    fs::create_dir_all(&outside).unwrap();
    fs::write(outside.join("keep"), b"keep").unwrap();

    let link = root.path().join("to");
    symlink(&outside, &link).unwrap();
    clear_for_promotion(&link);

    assert!(link.symlink_metadata().is_err(), "link itself is gone");
    assert_eq!(fs::read(outside.join("keep")).unwrap(), b"keep");
}

#[test]
fn promotion_still_clears_real_directories_files_and_nothing() {
    let root = tempdir().unwrap();
    let dir = root.path().join("dir");
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("f"), b"x").unwrap();
    clear_for_promotion(&dir);
    assert!(!dir.exists());

    let file = root.path().join("file");
    fs::write(&file, b"x").unwrap();
    clear_for_promotion(&file);
    assert!(!file.exists());

    clear_for_promotion(&root.path().join("missing"));
}

#[test]
fn layout_drops_a_planted_staging_link_without_following_it() {
    use std::os::unix::fs::symlink;
    let root = tempdir().unwrap();
    let install = root.path().join("install");
    fs::create_dir_all(&install).unwrap();
    fs::write(install.join("tool"), b"tool").unwrap();

    let outside = root.path().join("outside");
    fs::create_dir_all(&outside).unwrap();
    fs::write(outside.join("keep"), b"keep").unwrap();
    symlink(&outside, install.join(".soar-layout")).unwrap();

    let files = vec![PackageFile {
        source: "tool".to_string(),
        to: "bin/tool".to_string(),
        alias: Vec::new(),
        env: Vec::new(),
    }];
    apply_file_layout(&files, &install, &install.join("tool")).unwrap();

    assert!(install.join("bin").join("tool").exists());
    assert_eq!(fs::read(outside.join("keep")).unwrap(), b"keep");
    assert!(!install.join(".soar-layout").exists());
}

#[test]
fn env_files_get_a_wrapper_in_the_layout() {
    use std::os::unix::fs::PermissionsExt;
    let root = tempdir().unwrap();
    let install = root.path().join("install");
    fs::create_dir_all(&install).unwrap();
    fs::write(install.join("tool"), b"tool").unwrap();

    let files = vec![PackageFile {
        source: "tool".to_string(),
        to: "bin/tool".to_string(),
        alias: vec!["bin/tool-alias".to_string()],
        env: vec![
            "TOOL_HOME={install_dir}/share".to_string(),
            "plain=it's fine".to_string(),
            "CFG=$HOME/.config/tool".to_string(),
        ],
    }];
    apply_file_layout(&files, &install, &install.join("tool")).unwrap();

    let wrapper = install.join(".wrappers").join("tool");
    assert!(install.join("bin").join("tool").exists());
    let script = fs::read_to_string(&wrapper).unwrap();
    assert!(script.starts_with("#!/bin/sh\n"));
    assert!(script.contains(&format!("export TOOL_HOME=\"{}/share\"", install.display())));
    assert!(script.contains("export plain=\"it's fine\""));
    assert!(script.contains("export CFG=\"$HOME/.config/tool\""));
    assert!(script.contains(&format!("exec '{}/bin/tool' \"$@\"", install.display())));
    let mode = wrapper.metadata().unwrap().permissions().mode();
    assert_eq!(mode & 0o111, 0o111);

    let alias_wrapper = install.join(".wrappers").join("tool-alias");
    let alias_script = fs::read_to_string(&alias_wrapper).unwrap();
    assert!(alias_script.contains("export TOOL_HOME="));
    assert!(alias_script.contains(&format!(
        "exec '{}/bin/tool-alias' \"$@\"",
        install.display()
    )));
}

#[test]
fn env_outside_bin_writes_no_wrapper() {
    let root = tempdir().unwrap();
    let install = root.path().join("install");
    fs::create_dir_all(&install).unwrap();
    fs::write(install.join("share"), b"share").unwrap();

    let files = vec![PackageFile {
        source: "share".to_string(),
        to: "share/tool".to_string(),
        alias: Vec::new(),
        env: vec!["A=1".to_string()],
    }];
    apply_file_layout(&files, &install, &install.join("share")).unwrap();

    assert!(install.join("share").join("tool").exists());
    assert!(!install.join(".wrappers").exists());
}

#[test]
fn files_cannot_occupy_the_wrapper_dir() {
    let root = tempdir().unwrap();
    let install = root.path().join("install");
    fs::create_dir_all(&install).unwrap();
    fs::write(install.join("tool"), b"tool").unwrap();
    fs::write(install.join("data"), b"data").unwrap();
    fs::write(install.join("extra"), b"extra").unwrap();

    let files = vec![
        PackageFile {
            source: "data".to_string(),
            to: "share/data".to_string(),
            alias: vec![".wrappers/tool".to_string()],
            env: Vec::new(),
        },
        PackageFile {
            source: "extra".to_string(),
            to: ".wrappers/extra".to_string(),
            alias: Vec::new(),
            env: Vec::new(),
        },
        PackageFile {
            source: "tool".to_string(),
            to: "bin/tool".to_string(),
            alias: Vec::new(),
            env: vec!["A=1".to_string()],
        },
    ];
    apply_file_layout(&files, &install, &install.join("tool")).unwrap();

    let wrappers = install.join(".wrappers");
    assert_eq!(fs::read(install.join("share/data")).unwrap(), b"data");
    let wrapper = wrappers.join("tool");
    assert!(fs::symlink_metadata(&wrapper).unwrap().is_file());
    assert!(
        fs::read_to_string(&wrapper)
            .unwrap()
            .contains("export A=\"1\"")
    );
    assert!(!wrappers.join("extra").exists());
}

#[test]
fn install_dir_stays_literal_in_env_values() {
    let root = tempdir().unwrap();
    let install = root.path().join("in$stall`x`");
    fs::create_dir_all(&install).unwrap();
    fs::write(install.join("tool"), b"tool").unwrap();

    let files = vec![PackageFile {
        source: "tool".to_string(),
        to: "bin/tool".to_string(),
        alias: Vec::new(),
        env: vec!["H={install_dir}/$HOME".to_string()],
    }];
    apply_file_layout(&files, &install, &install.join("tool")).unwrap();

    let script = fs::read_to_string(install.join(".wrappers").join("tool")).unwrap();
    let dir = root.path().display();
    assert!(script.contains(&format!("export H=\"{dir}/in\\$stall\\`x\\`/$HOME\"")));
}

#[test]
fn invalid_env_entry_fails_the_install() {
    let root = tempdir().unwrap();
    let install = root.path().join("install");
    fs::create_dir_all(&install).unwrap();
    fs::write(install.join("tool"), b"tool").unwrap();

    let files = vec![PackageFile {
        source: "tool".to_string(),
        to: "bin/tool".to_string(),
        alias: Vec::new(),
        env: vec!["no-equals-sign".to_string()],
    }];
    assert!(apply_file_layout(&files, &install, &install.join("tool")).is_err());
    assert!(install.join("tool").exists());
    assert!(!install.join(".soar-layout").exists());
}

#[test]
fn layout_takes_a_whole_directory() {
    let root = tempdir().unwrap();
    let install = root.path().join("install");
    fs::create_dir_all(install.join("pkg-1.0/share/man/man1")).unwrap();
    fs::write(install.join("pkg-1.0/tool"), b"tool").unwrap();
    fs::write(install.join("pkg-1.0/share/man/man1/tool.1"), b"man").unwrap();
    fs::write(install.join("pkg-1.0/share/junk"), b"junk").unwrap();

    let files = vec![
        PackageFile {
            source: "pkg-1.0/tool".to_string(),
            to: "bin/tool".to_string(),
            alias: Vec::new(),
            env: Vec::new(),
        },
        PackageFile {
            source: "pkg-1.0/share/man".to_string(),
            to: "share/man".to_string(),
            alias: Vec::new(),
            env: Vec::new(),
        },
    ];
    apply_file_layout(&files, &install, &install.join("tool")).unwrap();

    assert_eq!(
        fs::read(install.join("share/man/man1/tool.1")).unwrap(),
        b"man"
    );
    assert!(install.join("bin/tool").is_file());
    assert!(!install.join("share/junk").exists());
    assert!(!install.join("pkg-1.0").exists());
}

fn file(source: &str, to: &str) -> PackageFile {
    PackageFile {
        source: source.to_string(),
        to: to.to_string(),
        alias: Vec::new(),
        env: Vec::new(),
    }
}

#[test]
fn layout_refuses_a_directory_behind_a_link() {
    use std::os::unix::fs::symlink;
    let root = tempdir().unwrap();
    let install = root.path().join("install");
    let outside = root.path().join("outside");
    fs::create_dir_all(outside.join("sub")).unwrap();
    fs::write(outside.join("sub/keep"), b"keep").unwrap();
    fs::create_dir_all(&install).unwrap();
    fs::write(install.join("tool"), b"tool").unwrap();
    symlink(&outside, install.join("link")).unwrap();

    let files = vec![file("tool", "bin/tool"), file("link/sub", "share/sub")];
    apply_file_layout(&files, &install, &install.join("tool")).unwrap();

    assert_eq!(fs::read(outside.join("sub/keep")).unwrap(), b"keep");
    assert!(!install.join("share/sub").exists());
}

#[test]
fn layout_never_writes_through_a_link_it_placed() {
    use std::os::unix::fs::symlink;
    let root = tempdir().unwrap();
    let install = root.path().join("install");
    let outside = root.path().join("outside");
    fs::create_dir_all(&outside).unwrap();
    fs::create_dir_all(install.join("payload")).unwrap();
    fs::write(install.join("keep"), b"new").unwrap();
    symlink(&outside, install.join("payload/man")).unwrap();

    let files = vec![file("payload", "share"), file("keep", "share/man/keep")];
    assert!(apply_file_layout(&files, &install, &install.join("keep")).is_err());

    assert!(!outside.join("keep").exists());
    assert_eq!(fs::read(install.join("keep")).unwrap(), b"new");
    assert!(install.join("payload/man").is_symlink());
}

#[test]
fn layout_refuses_overlapping_sources() {
    let root = tempdir().unwrap();
    let install = root.path().join("install");
    fs::create_dir_all(install.join("pkg/share")).unwrap();
    fs::write(install.join("pkg/share/x"), b"x").unwrap();

    for files in [
        vec![file("pkg/share", "share"), file("pkg/share/x", "bin/x")],
        vec![file("pkg/share/x", "bin/x"), file("pkg/share", "share")],
        vec![file("pkg/share", "share/a"), file("pkg/share", "share/b")],
    ] {
        assert!(apply_file_layout(&files, &install, &install.join("x")).is_err());
        assert_eq!(fs::read(install.join("pkg/share/x")).unwrap(), b"x");
    }
}

#[test]
fn layout_never_replaces_what_an_earlier_entry_placed() {
    let root = tempdir().unwrap();
    let install = root.path().join("install");
    fs::create_dir_all(install.join("payload")).unwrap();
    fs::write(install.join("payload/config"), b"shipped").unwrap();
    fs::write(install.join("override"), b"override").unwrap();

    let files = vec![file("payload", "share"), file("override", "share/config")];
    assert!(apply_file_layout(&files, &install, &install.join("override")).is_err());

    assert_eq!(
        fs::read(install.join("payload/config")).unwrap(),
        b"shipped"
    );
    assert_eq!(fs::read(install.join("override")).unwrap(), b"override");
}

#[test]
fn a_side_file_with_no_place_is_skipped() {
    let dir = tempdir().unwrap();
    fs::create_dir_all(dir.path().join("bin")).unwrap();
    fs::write(dir.path().join("bin/tool"), b"tool").unwrap();

    install_side_files(&with_side_file("bin/tool/LICENSE", None), dir.path());

    assert_eq!(fs::read(dir.path().join("bin/tool")).unwrap(), b"tool");
}

#[test]
fn a_directory_as_written_beats_a_stripped_file() {
    let root = tempdir().unwrap();
    let install = root.path().join("install");
    fs::create_dir_all(install.join("pkg/bin")).unwrap();
    fs::write(install.join("pkg/bin/tool"), b"tool").unwrap();
    fs::write(install.join("bin"), b"unrelated").unwrap();

    let files = vec![file("pkg/bin", "bin")];
    apply_file_layout(&files, &install, &install.join("bin")).unwrap();

    assert_eq!(fs::read(install.join("bin/tool")).unwrap(), b"tool");
}

#[test]
fn a_side_file_never_replaces_a_directory() {
    let dir = tempdir().unwrap();
    fs::create_dir_all(dir.path().join("share/licenses/keep")).unwrap();

    install_side_files(
        &with_side_file("share/licenses", Some("0".repeat(64))),
        dir.path(),
    );

    assert!(dir.path().join("share/licenses/keep").is_dir());
}

#[test]
fn a_failed_layout_leaves_nothing_inside_what_it_restores() {
    let root = tempdir().unwrap();
    let install = root.path().join("install");
    fs::create_dir_all(install.join("payload")).unwrap();
    fs::write(install.join("payload/data"), b"data").unwrap();
    fs::write(install.join("tool"), b"tool").unwrap();
    fs::write(install.join("other"), b"other").unwrap();

    let mut tool = file("tool", "bin/tool");
    tool.alias = vec!["share/links/tool".to_string()];
    let mut bad = file("other", "bin/other");
    bad.env = vec!["bad".to_string()];
    let files = vec![
        file("payload", "share"),
        tool,
        file("tool", "share/tool"),
        file("tool", "share/deep/tool"),
        bad,
    ];
    assert!(apply_file_layout(&files, &install, &install.join("tool")).is_err());

    let mut left: Vec<_> = fs::read_dir(install.join("payload"))
        .unwrap()
        .map(|e| e.unwrap().file_name())
        .collect();
    left.sort();
    assert_eq!(left, ["data"]);
    assert_eq!(fs::read(install.join("tool")).unwrap(), b"tool");
    assert!(apply_file_layout(&files[..4], &install, &install.join("tool")).is_ok());
}

#[test]
fn a_parent_that_cannot_be_made_leaves_nothing_behind() {
    let root = tempdir().unwrap();
    let install = root.path().join("install");
    fs::create_dir_all(install.join("payload")).unwrap();
    fs::write(install.join("payload/data"), b"data").unwrap();
    fs::write(install.join("tool"), b"tool").unwrap();

    let too_long = "x".repeat(300);
    let files = vec![
        file("payload", "share"),
        file("tool", &format!("share/new/{too_long}/tool")),
    ];
    assert!(apply_file_layout(&files, &install, &install.join("tool")).is_err());

    let left: Vec<_> = fs::read_dir(install.join("payload"))
        .unwrap()
        .map(|e| e.unwrap().file_name())
        .collect();
    assert_eq!(left, ["data"]);
}

#[test]
fn a_failed_layout_puts_everything_back() {
    let root = tempdir().unwrap();
    let install = root.path().join("install");
    fs::create_dir_all(install.join("pkg/share")).unwrap();
    fs::write(install.join("pkg/share/doc"), b"doc").unwrap();
    fs::write(install.join("pkg/tool"), b"tool").unwrap();

    let mut bad = file("pkg/tool", "bin/tool");
    bad.env = vec!["bad".to_string()];
    let files = vec![file("pkg/share", "share"), bad];
    assert!(apply_file_layout(&files, &install, &install.join("tool")).is_err());

    assert_eq!(fs::read(install.join("pkg/share/doc")).unwrap(), b"doc");
    assert_eq!(fs::read(install.join("pkg/tool")).unwrap(), b"tool");
}

#[test]
fn post_install_validation_ignores_unused_and_disabled_grants() {
    use super::{Config, InstallTarget, PackageHooks, SandboxConfig};

    let config = Config::default_config_for_mode(&["none"], false);
    let mut target = InstallTarget {
        sandbox: Some(SandboxConfig {
            fs_read: vec!["${UNCLOSED".into()],
            ..Default::default()
        }),
        ..Default::default()
    };
    target.validate_post_install_sandbox(&config).unwrap();
    target.hooks = Some(PackageHooks {
        pre_remove: Some(":".into()),
        ..Default::default()
    });
    target.validate_post_install_sandbox(&config).unwrap();
    target.hooks.as_mut().unwrap().post_install = Some(":".into());
    let sandbox = target.sandbox.as_mut().unwrap();
    sandbox.enabled = Some(false);
    sandbox.require = Some(true);
    target.validate_post_install_sandbox(&config).unwrap();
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
fn a_retry_without_portable_paths_clears_those_of_the_failed_attempt() {
    use std::sync::Arc;

    use soar_db::repository::core::CoreRepository;

    use super::{Config, DieselDatabase, InstallTarget, PackageInstaller};

    let root = tempdir().unwrap();
    let dir = root.path().join("foo");
    let db = DieselDatabase::open_core(root.path().join("soar.db")).unwrap();
    let id = db
        .with_conn(|conn| {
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
    db.with_conn(|conn| {
        CoreRepository::upsert_portable(conn, id, None, None, None, Some("/old/share"), None)
    })
    .unwrap();

    let target = InstallTarget {
        package: Package {
            pkg_name: "foo".into(),
            version: "1.0".into(),
            repo_name: "local".into(),
            ..Default::default()
        },
        ..Default::default()
    };
    let installer = ready(PackageInstaller::new(
        &target,
        &dir,
        None,
        db.clone(),
        Vec::new(),
        Config::default_config_for_mode(&["none"], false),
        Arc::new(soar_events::NullSink),
        0,
    ))
    .unwrap();
    let recorded = ready(installer.record(true, None, None, None, None, None)).unwrap();

    assert_eq!(recorded, id);
    assert!(
        db.with_conn(|conn| CoreRepository::get_portable(conn, id))
            .unwrap()
            .is_none()
    );
}

#[test]
fn install_records_the_profile_it_installs_into() {
    use std::sync::Arc;

    use soar_db::repository::core::CoreRepository;

    use super::{Config, DieselDatabase, InstallTarget, PackageInstaller};

    let root = tempdir().unwrap();
    let db = DieselDatabase::open_core(root.path().join("soar.db")).unwrap();
    let target = InstallTarget {
        package: Package {
            pkg_name: "foo".into(),
            version: "1.0".into(),
            repo_name: "local".into(),
            ..Default::default()
        },
        profile: Some("work".into()),
        ..Default::default()
    };
    ready(PackageInstaller::new(
        &target,
        root.path().join("foo"),
        None,
        db.clone(),
        Vec::new(),
        Config::default_config_for_mode(&["none"], false),
        Arc::new(soar_events::NullSink),
        0,
    ))
    .unwrap();

    let rows = db
        .with_conn(|conn| {
            CoreRepository::list_filtered(conn, None, None, None, None, None, None, None, None)
        })
        .unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].profile, "work");
}

#[test]
fn a_linked_install_takes_the_apps_entry_of_the_linked_one_only() {
    use std::sync::Arc;

    use soar_db::repository::core::CoreRepository;

    use super::{Config, DieselDatabase, InstallTarget, PackageInstaller};

    let root = tempdir().unwrap();
    let packages = root.path().join("packages");
    let desktop = root.path().join("applications");
    fs::create_dir_all(&desktop).unwrap();
    let db = DieselDatabase::open_core(root.path().join("soar.db")).unwrap();
    for (version, unlinked) in [("1", false), ("2", true), ("3", true)] {
        let dir = packages.join(format!("foo-{version}"));
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("foo"), "").unwrap();
        db.with_conn(|conn| {
            CoreRepository::insert(
                conn,
                &soar_db::models::core::NewPackage {
                    repo_name: "local",
                    pkg_name: "foo",
                    version,
                    installed_path: &dir.to_string_lossy(),
                    installed_date: "2026-12-18 00:00:00",
                    profile: "default",
                    is_installed: version != "3",
                    unlinked,
                    ..Default::default()
                },
            )
        })
        .unwrap();
    }
    let entry = |version: &str| {
        format!(
            "[Desktop Entry]\nType=Application\nExec={}/foo-{version}/foo\n",
            packages.display()
        )
    };
    fs::write(desktop.join("Foo.desktop"), entry("1")).unwrap();
    fs::write(desktop.join("Foo 2.desktop"), entry("2")).unwrap();

    let mut config = Config::default_config_for_mode(&["none"], false);
    config.bin_path = Some(root.path().join("bin").display().to_string());
    config.desktop_path = Some(desktop.display().to_string());
    let target = InstallTarget {
        package: Package {
            pkg_name: "foo".into(),
            version: "3".into(),
            repo_name: "local".into(),
            ..Default::default()
        },
        ..Default::default()
    };
    let installer = ready(PackageInstaller::new(
        &target,
        packages.join("foo-3"),
        None,
        db.clone(),
        Vec::new(),
        config,
        Arc::new(soar_events::NullSink),
        0,
    ))
    .unwrap();
    ready(installer.record(false, None, None, None, None, None)).unwrap();

    assert_eq!(
        fs::read_to_string(desktop.join("Foo.desktop")).unwrap(),
        entry("3")
    );
    assert_eq!(
        fs::read_to_string(desktop.join("Foo 2.desktop")).unwrap(),
        entry("2")
    );
}

#[test]
fn a_new_build_of_the_same_version_takes_the_apps_entry() {
    use std::sync::Arc;

    use soar_db::repository::core::CoreRepository;

    use super::{Config, DieselDatabase, InstallTarget, PackageInstaller};

    let root = tempdir().unwrap();
    let packages = root.path().join("packages");
    let desktop = root.path().join("applications");
    fs::create_dir_all(&desktop).unwrap();
    let (old, new) = (packages.join("foo-1-old"), packages.join("foo-1-new"));
    for dir in [&old, &new] {
        fs::create_dir_all(dir).unwrap();
        fs::write(dir.join("foo"), "").unwrap();
    }
    let db = DieselDatabase::open_core(root.path().join("soar.db")).unwrap();
    db.with_conn(|conn| {
        CoreRepository::insert(
            conn,
            &soar_db::models::core::NewPackage {
                repo_name: "local",
                pkg_name: "foo",
                version: "1",
                installed_path: &old.to_string_lossy(),
                installed_date: "2026-12-18 00:00:00",
                profile: "default",
                is_installed: true,
                ..Default::default()
            },
        )
    })
    .unwrap();
    let entry = |dir: &Path| {
        format!(
            "[Desktop Entry]\nType=Application\nExec={}/foo\n",
            dir.display()
        )
    };
    fs::write(desktop.join("Foo.desktop"), entry(&old)).unwrap();

    let mut config = Config::default_config_for_mode(&["none"], false);
    config.bin_path = Some(root.path().join("bin").display().to_string());
    config.desktop_path = Some(desktop.display().to_string());
    let target = InstallTarget {
        package: Package {
            pkg_name: "foo".into(),
            version: "1".into(),
            repo_name: "local".into(),
            ..Default::default()
        },
        ..Default::default()
    };
    let installer = ready(PackageInstaller::new(
        &target,
        &new,
        None,
        db.clone(),
        Vec::new(),
        config,
        Arc::new(soar_events::NullSink),
        0,
    ))
    .unwrap();
    ready(installer.record(false, None, None, None, None, None)).unwrap();

    assert_eq!(
        fs::read_to_string(desktop.join("Foo.desktop")).unwrap(),
        entry(&new)
    );
}

#[test]
fn the_checksum_of_an_oci_package_describes_the_program_it_provides() {
    let dir = tempdir().unwrap();
    let mut package = Package {
        pkg_name: "tool".into(),
        ..Default::default()
    };
    assert_eq!(checksummed_binary(&package, dir.path()), None);

    fs::write(dir.path().join("tool"), "named after the package").unwrap();
    let named = Some(dir.path().join("tool"));
    assert_eq!(checksummed_binary(&package, dir.path()), named);

    package.provides = Some(vec![PackageProvide::from_string("tl")]);
    assert_eq!(checksummed_binary(&package, dir.path()), named);
    fs::write(dir.path().join("tl"), "provided").unwrap();
    assert_eq!(
        checksummed_binary(&package, dir.path()),
        Some(dir.path().join("tl"))
    );
}
