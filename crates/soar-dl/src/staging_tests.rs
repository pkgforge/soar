use super::*;

#[test]
fn publishing_read_only_directories_preserves_modes_and_never_replaces_an_existing_path() {
    for collision in [false, true] {
        let dir = tempfile::tempdir().unwrap();
        let source = dir.path().join("staged");
        let target = dir.path().join("output");
        fs::create_dir(&source).unwrap();
        fs::create_dir(&target).unwrap();
        let src = source.join("wrapper");
        let dst = target.join("wrapper");
        fs::create_dir(&src).unwrap();
        fs::set_permissions(&src, Permissions::from_mode(0o555)).unwrap();
        if collision {
            fs::create_dir(&dst).unwrap();
            fs::set_permissions(&dst, Permissions::from_mode(0o500)).unwrap();
        }

        let result = publish_member(&src, &dst, false);
        let mode = |p: &Path| p.metadata().unwrap().permissions().mode() & 0o7777;
        if collision {
            assert_eq!(result.unwrap_err().kind(), ErrorKind::AlreadyExists);
            assert_eq!(mode(&src), 0o555);
            assert_eq!(mode(&dst), 0o500);
        } else {
            result.unwrap();
            assert_eq!(mode(&dst), 0o555);
        }
    }
}

#[test]
fn merging_a_read_only_staged_directory_only_needs_write_on_the_staged_side() {
    let dir = tempfile::tempdir().unwrap();
    let source = dir.path().join("staged");
    let target = dir.path().join("output");
    fs::create_dir(&source).unwrap();
    fs::create_dir(&target).unwrap();
    fs::write(source.join("payload"), b"new").unwrap();
    fs::write(target.join("mine"), b"old").unwrap();
    fs::set_permissions(&source, Permissions::from_mode(0o555)).unwrap();
    let result = publish_member(&source.join("payload"), &target.join("payload"), false);
    assert_eq!(
        source.metadata().unwrap().permissions().mode() & 0o777,
        0o555
    );
    fs::set_permissions(&source, Permissions::from_mode(0o755)).unwrap();
    result.unwrap();
    assert_eq!(fs::read(target.join("payload")).unwrap(), b"new");
    assert_eq!(fs::read(target.join("mine")).unwrap(), b"old");
}
