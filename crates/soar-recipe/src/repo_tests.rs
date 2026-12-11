use super::*;

#[test]
fn pins_of_one_day_go_by_version() {
    let day = Some("2026-01-01T00:00:00Z");
    assert_eq!(
        newest_first((day, "2.9.0"), (day, "2.10.0")),
        Ordering::Greater
    );
    assert_eq!(
        newest_first((None, "2.10.0"), (None, "2.9.0")),
        Ordering::Less
    );
    let later = Some("2026-02-01T00:00:00Z");
    assert_eq!(
        newest_first((later, "2.9.0"), (day, "2.10.0")),
        Ordering::Less
    );
}

#[test]
fn dates_compare_as_times() {
    let whole = Some("2026-01-01T00:00:00Z");
    let later = Some("2026-01-01T00:00:00.1Z");
    assert_eq!(newest_first((later, "1.0"), (whole, "2.0")), Ordering::Less);
}

#[test]
fn an_unreadable_package_is_reported() {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::tempdir().unwrap();
    for name in ["tool", "other"] {
        fs::create_dir_all(dir.path().join(name)).unwrap();
        fs::write(dir.path().join(name).join(crate::PACKAGE_FILE), "").unwrap();
    }
    fs::create_dir_all(dir.path().join("notes")).unwrap();
    assert_eq!(
        package_dirs(dir.path())
            .unwrap()
            .into_iter()
            .collect::<Vec<_>>(),
        ["other", "tool"]
    );

    let locked = dir.path().join("tool");
    fs::set_permissions(&locked, fs::Permissions::from_mode(0o000)).unwrap();
    // A process that overrides file permissions, such as root, can still
    // look inside, and then there is nothing to report.
    if fs::metadata(locked.join(crate::PACKAGE_FILE)).is_ok() {
        fs::set_permissions(&locked, fs::Permissions::from_mode(0o755)).unwrap();
        return;
    }
    let result = package_dirs(dir.path());
    let found = discover(dir.path());
    fs::set_permissions(&locked, fs::Permissions::from_mode(0o755)).unwrap();
    let error = result.unwrap_err();
    assert!(error.contains("tool"), "{error}");
    assert_eq!(found.names.into_iter().collect::<Vec<_>>(), ["other"]);
    assert_eq!(found.unreadable.into_iter().collect::<Vec<_>>(), ["tool"]);
    assert_eq!(found.problems.len(), 1);
}

#[test]
fn an_unreadable_package_is_not_called_missing() {
    use std::os::unix::fs::PermissionsExt;
    let root = tempfile::tempdir().unwrap();
    let locked = root.path().join(PACKAGES_DIR).join("tool");
    fs::create_dir_all(&locked).unwrap();
    fs::write(locked.join(crate::PACKAGE_FILE), "").unwrap();
    fs::set_permissions(&locked, fs::Permissions::from_mode(0o000)).unwrap();
    if fs::metadata(locked.join(crate::PACKAGE_FILE)).is_ok() {
        fs::set_permissions(&locked, fs::Permissions::from_mode(0o755)).unwrap();
        return;
    }
    let (_, problems) = Repo::load(root.path(), &["tool".to_string(), "gone".to_string()]);
    fs::set_permissions(&locked, fs::Permissions::from_mode(0o755)).unwrap();

    let missing: Vec<String> = problems
        .iter()
        .map(ToString::to_string)
        .filter(|p| p.contains("there is no such package"))
        .collect();
    assert_eq!(missing.len(), 1, "{missing:?}");
    assert!(missing[0].contains("gone"), "{missing:?}");
    assert!(
        problems
            .iter()
            .any(|p| p.to_string().contains("tool") && !p.to_string().contains("no such")),
    );
}

#[test]
fn a_dependency_that_cannot_be_read_still_exists() {
    use std::os::unix::fs::PermissionsExt;
    let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
    let root = tempfile::tempdir().unwrap();
    fs::copy(
        fixtures.join(crate::MAINTAINERS_FILE),
        root.path().join(crate::MAINTAINERS_FILE),
    )
    .unwrap();
    let gh = root.path().join(PACKAGES_DIR).join("gh");
    fs::create_dir_all(&gh).unwrap();
    let recipe = fs::read_to_string(fixtures.join("gh").join(crate::PACKAGE_FILE)).unwrap();
    fs::write(
        gh.join(crate::PACKAGE_FILE),
        format!("{recipe}\ndepends = [tool]\n"),
    )
    .unwrap();
    fs::copy(
        fixtures.join("gh/2.106.0.pin.stav"),
        gh.join("2.106.0.pin.stav"),
    )
    .unwrap();
    let locked = root.path().join(PACKAGES_DIR).join("tool");
    fs::create_dir_all(&locked).unwrap();
    fs::write(locked.join(crate::PACKAGE_FILE), "").unwrap();
    fs::set_permissions(&locked, fs::Permissions::from_mode(0o000)).unwrap();
    if fs::metadata(locked.join(crate::PACKAGE_FILE)).is_ok() {
        fs::set_permissions(&locked, fs::Permissions::from_mode(0o755)).unwrap();
        return;
    }
    let (repo, problems) = Repo::load(root.path(), &[]);
    fs::set_permissions(&locked, fs::Permissions::from_mode(0o755)).unwrap();

    let problems: Vec<String> = problems.iter().map(ToString::to_string).collect();
    assert_eq!(problems.len(), 1, "{problems:?}");
    assert!(problems[0].contains("tool"), "{problems:?}");
    assert_eq!(repo.recipes.len(), 1);
    assert_eq!(repo.recipes[0].pins.len(), 1);
}
