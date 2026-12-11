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
