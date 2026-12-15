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

// The package file and repository paths are process-wide. Give each check a
// private home and local catalog so it never observes an actual installation.
fn update_fixture(test: &str) -> Option<SoarContext> {
    const PROBE: &str = "SOAR_TEST_UPDATE_FAMILY";
    let Some(home) = std::env::var_os(PROBE) else {
        let home = tempfile::tempdir().unwrap();
        let status = std::process::Command::new(std::env::current_exe().unwrap())
            .arg("--exact")
            .arg(format!("update::tests::{test}"))
            .current_dir(home.path())
            .env_clear()
            .env(PROBE, home.path())
            .env("HOME", home.path())
            .env("SOAR_ROOT", home.path())
            .env("SOAR_PACKAGES_CONFIG", home.path().join("packages.stav"))
            .env("TMPDIR", std::env::temp_dir())
            .env("TMPPREFIX", std::env::temp_dir().join("zsh"))
            .status()
            .unwrap();
        assert!(status.success());
        return None;
    };

    let home = Path::new(&home);
    assert_eq!(std::env::current_dir().unwrap(), home);
    let mut config = soar_config::config::Config::default_config(&["none"]);
    assert_eq!(config.get_db_path().unwrap(), home.join("db"));
    let catalog = home.join("catalog.json");
    std::fs::write(
        &catalog,
        r#"[
            {"pkg_name":"tool","pkg_family":"a","version":"10","description":"a","download_url":"https://example.invalid/a"},
            {"pkg_name":"tool","pkg_family":"B","pkg_id":"legacy","version":"20","description":"b","download_url":"https://example.invalid/b"}
        ]"#,
    )
    .unwrap();
    config.repositories = ["main", "other"]
        .map(|repo| {
            soar_config::repository::Repository {
                name: repo.to_owned(),
                url: catalog.display().to_string(),
                desktop_integration: Some(false),
                pubkey: None,
                enabled: Some(true),
                signature_verification: Some(false),
                sync_interval: None,
            }
        })
        .into();
    Some(SoarContext::new(
        config,
        std::sync::Arc::new(soar_events::NullSink),
    ))
}

fn add(ctx: &SoarContext, repo: &str, family: &str, version: &str, id: Option<&str>) -> u64 {
    ctx.diesel_core_db()
        .unwrap()
        .with_conn(|conn| {
            CoreRepository::insert(
                conn,
                &soar_db::models::core::NewPackage {
                    repo_name: repo,
                    pkg_family: Some(family),
                    pkg_name: "tool",
                    pkg_id: id,
                    version,
                    installed_path: &format!("/packages/{repo}-{family}-{version}"),
                    installed_date: "2026-01-01 00:00:00",
                    profile: "default",
                    is_installed: true,
                    ..Default::default()
                },
            )
        })
        .unwrap() as u64
}

async fn targets(ctx: &SoarContext, text: &str) -> Vec<InstallTarget> {
    check_updates(ctx, Some(&[text.to_owned()]))
        .await
        .unwrap()
        .updates
        .into_iter()
        .map(|u| u.target)
        .collect()
}

#[tokio::test]
async fn update_selects_the_requested_family_before_limiting_installs() {
    let Some(ctx) = update_fixture("update_selects_the_requested_family_before_limiting_installs")
    else {
        return;
    };
    let selected = async |text: &str| {
        targets(&ctx, text)
            .await
            .into_iter()
            .map(|t| t.existing_install.unwrap().id)
            .collect::<Vec<_>>()
    };
    let a = add(&ctx, "main", "a", "1", None);
    assert!(selected("b/tool").await.is_empty());
    let b = add(&ctx, "main", "B", "2", None);
    assert_eq!(selected("b/tool").await, [b]);
    assert_eq!(selected("tool").await, [a]);
    assert!(selected("b/tool@1:main").await.is_empty());
    let other = add(&ctx, "other", "B", "3", None);
    assert_eq!(selected("b/tool:other").await, [other]);
    let older = add(&ctx, "main", "B", "1", Some("legacy"));
    assert_eq!(selected("b/tool:main").await, [b]);
    assert_eq!(selected("b/tool#legacy@1:main").await, [older]);
}

#[tokio::test]
async fn a_missing_family_can_resolve_fresh_without_replacing_another_install() {
    let Some(ctx) =
        update_fixture("a_missing_family_can_resolve_fresh_without_replacing_another_install")
    else {
        return;
    };
    let b = add(&ctx, "main", "B", "1", None);
    assert_eq!(
        targets(&ctx, "b/tool").await[0]
            .existing_install
            .as_ref()
            .unwrap()
            .id,
        b
    );
    std::fs::write("packages.stav", "packages = [tool]\n").unwrap();
    let fresh = targets(&ctx, "a/tool:main").await;
    assert_eq!(fresh.len(), 1);
    assert_eq!(fresh[0].package.pkg_family.as_deref(), Some("a"));
    assert!(fresh[0].existing_install.is_none());

    add(&ctx, "local", "example.invalid.a.tool", "1", None);
    std::fs::write(
        "packages.stav",
        "package tool {\n version = \"3\"\n url = \"https://example.invalid/b/tool\"\n}\n",
    )
    .unwrap();
    assert!(targets(&ctx, "other/tool:local").await.is_empty());
    assert!(
        targets(&ctx, "example.invalid.b.tool/tool:main")
            .await
            .is_empty()
    );
    let fresh = targets(&ctx, "example.invalid.b.tool/tool:local").await;
    assert_eq!(fresh.len(), 1);
    assert_eq!(
        fresh[0].package.pkg_family.as_deref(),
        Some("example.invalid.b.tool")
    );
    assert!(fresh[0].existing_install.is_none());
}

#[tokio::test]
async fn a_qualified_local_update_rejects_a_download_from_another_family() {
    let Some(ctx) =
        update_fixture("a_qualified_local_update_rejects_a_download_from_another_family")
    else {
        return;
    };
    let events = std::sync::Arc::new(soar_events::CollectorSink::default());
    let ctx = SoarContext::new(ctx.config().clone(), events.clone());
    let a = add(&ctx, "local", "example.invalid.a.tool", "1", None);
    add(&ctx, "local", "example.invalid.b.tool", "2", None);
    std::fs::write(
        "packages.stav",
        r#"package tool { version_command = "echo 3; echo https://example.invalid/a/tool" }"#,
    )
    .unwrap();

    assert!(
        targets(&ctx, "example.invalid.b.tool/tool:local")
            .await
            .is_empty()
    );
    let available = || {
        events
            .events()
            .into_iter()
            .filter(|event| {
                matches!(
                    event,
                    SoarEvent::UpdateCheck {
                        status: UpdateCheckStatus::Available { .. },
                        ..
                    }
                )
            })
            .count()
    };
    assert_eq!(available(), 0);
    for query in ["example.invalid.a.tool/tool", "tool"] {
        let updates = targets(&ctx, query).await;
        assert_eq!(updates.len(), 1);
        assert_eq!(updates[0].existing_install.as_ref().unwrap().id, a);
        assert_eq!(
            updates[0].package.pkg_family.as_deref(),
            Some("example.invalid.a.tool")
        );
    }
    assert_eq!(available(), 2);
}

#[tokio::test]
async fn an_unpublished_install_cannot_update_to_another_family() {
    let Some(ctx) = update_fixture("an_unpublished_install_cannot_update_to_another_family") else {
        return;
    };
    std::fs::write(
        "catalog.json",
        r#"[{"pkg_name":"tool","pkg_family":"a","version":"10","description":"a","download_url":"https://example.invalid/a"}]"#,
    )
    .unwrap();
    let events = std::sync::Arc::new(soar_events::CollectorSink::default());
    let ctx = SoarContext::new(ctx.config().clone(), events.clone());
    add(&ctx, "main", "b", "1", None);
    assert!(targets(&ctx, "b/tool@1:main").await.is_empty());
    assert!(check_updates(&ctx, None).await.unwrap().updates.is_empty());
    let checks: Vec<_> = events
        .events()
        .into_iter()
        .filter_map(|event| {
            match event {
                SoarEvent::UpdateCheck {
                    status, ..
                } => Some(status),
                _ => None,
            }
        })
        .collect();
    assert_eq!(checks.len(), 2);
    for status in checks {
        assert!(matches!(
            status,
            UpdateCheckStatus::Skipped { reason } if reason.contains("family")
        ));
    }

    let a = add(&ctx, "main", "a", "1", None);
    let plan = check_updates(&ctx, None).await.unwrap();
    assert_eq!(plan.updates.len(), 1);
    let target = &plan.updates[0].target;
    assert_eq!(target.existing_install.as_ref().unwrap().id, a);
    assert_eq!(target.package.pkg_family.as_deref(), Some("a"));
}
