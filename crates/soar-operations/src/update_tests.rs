use soar_config::packages::Locked;

use super::*;

fn package(repo: &str) -> Package {
    Package {
        repo_name: repo.to_owned(),
        pkg_name: "foo".to_owned(),
        ..Default::default()
    }
}

fn declared() -> ResolvedPackage {
    ResolvedPackage {
        name: "foo".to_owned(),
        ..Default::default()
    }
}

#[test]
fn an_update_moves_only_the_lock_of_the_declared_source() {
    let locked_to_main = ResolvedPackage {
        locked: Some(Locked {
            version: "1.0".to_owned(),
            repo: Some("main".to_owned()),
            pkg_id: None,
            family: None,
            url: None,
            bsum: None,
            layout: None,
        }),
        ..declared()
    };
    assert!(declares(&locked_to_main, &package("main")));
    assert!(!declares(&locked_to_main, &package("other")));

    let locked_to_alpha = ResolvedPackage {
        locked: Some(Locked {
            version: "1.0".to_owned(),
            repo: Some("main".to_owned()),
            pkg_id: Some("alpha.foo".to_owned()),
            family: Some("alpha".to_owned()),
            url: None,
            bsum: None,
            layout: None,
        }),
        ..declared()
    };
    let of = |family: &str| {
        Package {
            pkg_id: Some(format!("{family}.foo")),
            pkg_family: Some(family.to_owned()),
            ..package("main")
        }
    };
    assert!(declares(&locked_to_alpha, &of("alpha")));
    assert!(!declares(&locked_to_alpha, &of("beta")));

    let from_url = ResolvedPackage {
        url: Some("https://example.com/foo".to_owned()),
        ..declared()
    };
    assert!(declares(&from_url, &package("local")));
    assert!(!declares(&from_url, &package("main")));

    let system_wide = ResolvedPackage {
        system: true,
        ..declared()
    };
    assert!(!declares(&system_wide, &package("main")));
}

fn query(text: &str) -> PackageQuery {
    PackageQuery::try_from(text).unwrap()
}

#[test]
fn a_query_narrows_the_declaration_it_names() {
    let declared = ResolvedPackage {
        name: "foo".to_owned(),
        ..Default::default()
    };

    let narrowed = narrowed(&declared, &query("foo:extra")).unwrap();
    assert_eq!(narrowed.repo.as_deref(), Some("extra"));
    assert!(super::narrowed(&declared, &query("bar")).is_none());
}

#[test]
fn a_query_for_another_repository_skips_the_declaration() {
    let declared = ResolvedPackage {
        name: "foo".to_owned(),
        repo: Some("main".to_owned()),
        ..Default::default()
    };

    assert!(narrowed(&declared, &query("foo:other")).is_none());
    assert!(narrowed(&declared, &query("foo:main")).is_some());
    assert!(narrowed(&declared, &query("foo")).is_some());
}

#[test]
fn a_broken_packages_override_stops_the_update_but_a_missing_file_does_not() {
    // The environment is process-wide, so the check runs in a child process.
    const PROBE: &str = "SOAR_TEST_DECLARED_PROBE";
    if let Ok(expected) = std::env::var(PROBE) {
        match expected.as_str() {
            "missing" => assert!(declared_here().unwrap().is_empty()),
            "error" => assert!(declared_here().is_err()),
            _ => unreachable!(),
        }
        return;
    }

    let root = tempfile::tempdir().unwrap();
    let check = |path: &Path, expected: &str| {
        let status = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "update::tests::a_broken_packages_override_stops_the_update_but_a_missing_file_does_not",
            ])
            .env(PROBE, expected)
            .env("HOME", root.path())
            .env("SOAR_PACKAGES_CONFIG", path)
            .env_remove("SOAR_TEST_UNSET")
            .status()
            .unwrap();
        assert!(status.success(), "{}", path.display());
    };
    let path = root.path().join("packages.stav");
    check(&path, "missing");
    std::os::unix::fs::symlink("packages.stav", &path).unwrap();
    check(&path, "error");
    check(Path::new("$SOAR_TEST_UNSET/packages.stav"), "error");
}
