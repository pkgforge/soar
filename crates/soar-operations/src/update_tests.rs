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
            url: None,
            bsum: None,
            layout: None,
        }),
        ..declared()
    };
    assert!(declares(&locked_to_main, &package("main")));
    assert!(!declares(&locked_to_main, &package("other")));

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
