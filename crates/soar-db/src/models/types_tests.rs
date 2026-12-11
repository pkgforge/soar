use super::*;

#[test]
fn env_accepts_a_list_or_nothing() {
    let many: PackageFile =
        serde_json::from_str(r#"{"source": "xyz", "to": "bin/xyz", "env": ["A=1", "B=two"]}"#)
            .unwrap();
    assert_eq!(many.env, vec!["A=1", "B=two"]);

    let none: PackageFile = serde_json::from_str(r#"{"source": "xyz", "to": "bin/xyz"}"#).unwrap();
    assert!(none.env.is_empty());
}

#[test]
fn test_bin_symlink_names_plain() {
    let p = PackageProvide::from_string("clipcatd");
    assert_eq!(p.bin_symlink_names(), vec!["clipcatd"]);
}

#[test]
fn test_bin_symlink_names_at_prefix() {
    let p = PackageProvide::from_string("@clipcat-menu");
    assert!(p.symlink_to_bin);
    assert_eq!(p.bin_symlink_names(), vec!["clipcat-menu"]);
}

#[test]
fn test_bin_symlink_names_keep_both() {
    let p = PackageProvide::from_string("clipcatd==clipcat");
    assert_eq!(p.bin_symlink_names(), vec!["clipcatd", "clipcat"]);
}

#[test]
fn test_bin_symlink_names_keep_target_only() {
    let p = PackageProvide::from_string("clipcatd=>clipcat");
    assert_eq!(p.bin_symlink_names(), vec!["clipcat"]);
}

#[test]
fn test_bin_symlink_names_alias() {
    let p = PackageProvide::from_string("clipcatd:clipcat");
    assert_eq!(p.bin_symlink_names(), vec!["clipcat"]);
}

#[test]
fn test_provide_is_safe() {
    assert!(PackageProvide::from_string("clipcatd").is_safe());
    assert!(PackageProvide::from_string("clipcatd==clipcat").is_safe());
    assert!(PackageProvide::from_string("@clipcat-menu").is_safe());

    assert!(!PackageProvide::from_string("clipcatd=>../../../../home/user/.bashrc").is_safe());
    assert!(!PackageProvide::from_string("../evil").is_safe());
    assert!(!PackageProvide::from_string("ok==../evil").is_safe());
    assert!(!PackageProvide::from_string("@../evil").is_safe());
}

#[test]
fn stamp_goes_stale_when_the_file_changes() {
    let dir = tempfile::tempdir().unwrap();
    let bin = dir.path().join("app");
    fs::write(&bin, b"v1").unwrap();

    let stamp = FileStamp::of(&bin).unwrap();
    assert!(!stamp.is_stale());

    // The change time is only as fine as the kernel's clock tick.
    let tick = std::time::Duration::from_millis(20);

    std::thread::sleep(tick);
    fs::write(&bin, b"v2").unwrap();
    assert!(stamp.is_stale(), "written in place");

    let stamp = FileStamp::of(&bin).unwrap();
    let next = dir.path().join("app.new");
    fs::write(&next, b"v3").unwrap();
    fs::rename(&next, &bin).unwrap();
    assert!(stamp.is_stale(), "replaced by rename");

    let stamp = FileStamp::of(&bin).unwrap();
    fs::remove_file(&bin).unwrap();
    assert!(stamp.is_stale(), "removed");
}

#[test]
fn a_link_stamp_goes_stale_when_the_link_is_pointed_elsewhere() {
    let dir = tempfile::tempdir().unwrap();
    let link = dir.path().join("alias");
    fs::write(dir.path().join("v1"), b"v1").unwrap();
    fs::write(dir.path().join("v2"), b"v2").unwrap();
    std::os::unix::fs::symlink("v1", &link).unwrap();

    let stamp = FileStamp::of(&link).unwrap();
    assert_ne!(stamp, FileStamp::of(&dir.path().join("v1")).unwrap());
    assert!(!stamp.is_stale());

    let next = dir.path().join("alias.new");
    std::os::unix::fs::symlink("v2", &next).unwrap();
    fs::rename(&next, &link).unwrap();
    assert!(stamp.is_stale());
}
