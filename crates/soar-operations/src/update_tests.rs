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
            "missing" => assert!(declared_here().unwrap().packages.is_empty()),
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
    let dir = ctx
        .config()
        .get_packages_path(None)
        .unwrap()
        .join(format!("{repo}-{family}-{version}"));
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
                    installed_path: dir.to_str().unwrap(),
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

    add(&ctx, "local", "example.invalid.a", "1", None);
    std::fs::write(
        "packages.stav",
        "package tool {\n version = \"3\"\n url = \"https://example.invalid/b/tool\"\n}\n",
    )
    .unwrap();
    assert!(targets(&ctx, "other/tool:local").await.is_empty());
    assert!(
        targets(&ctx, "example.invalid.b/tool:main")
            .await
            .is_empty()
    );
    let fresh = targets(&ctx, "example.invalid.b/tool:local").await;
    assert_eq!(fresh.len(), 1);
    assert_eq!(
        fresh[0].package.pkg_family.as_deref(),
        Some("example.invalid.b")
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
    let a = add(&ctx, "local", "example.invalid.a", "1", None);
    add(&ctx, "local", "example.invalid.b", "2", None);
    std::fs::write(
        "packages.stav",
        r#"package tool { version_command = "echo 3; echo https://example.invalid/a/tool" }"#,
    )
    .unwrap();

    assert!(
        targets(&ctx, "example.invalid.b/tool:local")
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
    for query in ["example.invalid.a/tool", "tool"] {
        let updates = targets(&ctx, query).await;
        assert_eq!(updates.len(), 1);
        assert_eq!(updates[0].existing_install.as_ref().unwrap().id, a);
        assert_eq!(
            updates[0].package.pkg_family.as_deref(),
            Some("example.invalid.a")
        );
    }
    assert_eq!(available(), 2);
}

#[tokio::test]
async fn update_respects_an_explicit_stav_version_with_a_version_command() {
    let Some(ctx) =
        update_fixture("update_respects_an_explicit_stav_version_with_a_version_command")
    else {
        return;
    };
    let declare = |version: &str| {
        std::fs::write(
            "packages.stav",
            format!(
                r#"packages = [tool@{version}]
package tool {{
    url = "https://example.invalid/a/tool"
    version_command = "echo v2"
    bsum = "aa"
}}"#
            ),
        )
        .unwrap();
    };
    declare("1");
    let named = ["tool".to_owned()];
    assert!(check_updates(&ctx, Some(&named)).await.is_err());
    add(&ctx, "local", "example.invalid.a", "0", None);
    assert!(check_updates(&ctx, Some(&named)).await.is_err());
    assert!(check_updates(&ctx, None).await.is_err());

    declare("2");
    let update = targets(&ctx, "tool").await;
    assert_eq!(update.len(), 1);
    assert_eq!(update[0].package.version, "2");
    assert_eq!(update[0].package.bsum.as_deref(), Some("aa"));
}

#[tokio::test]
async fn an_unavailable_explicit_command_does_not_block_other_updates() {
    let Some(ctx) = update_fixture("an_unavailable_explicit_command_does_not_block_other_updates")
    else {
        return;
    };
    let declare = |cmd: &str| {
        std::fs::write(
            "packages.stav",
            format!(
                r#"package tool {{
    version = "2"
    version_command = "{cmd}"
}}
"#
            ),
        )
        .unwrap();
    };
    declare("exit 1");
    assert!(targets(&ctx, "tool").await.is_empty());
    add(&ctx, "local", "example.invalid.a", "1", None);
    add(&ctx, "main", "a", "1", None);
    for cmd in ["exit 1", "echo 2"] {
        declare(cmd);
        let plan = check_updates(&ctx, None).await.unwrap();
        assert_eq!(plan.updates.len(), 1);
        assert_eq!(plan.updates[0].repo_name, "main");
    }

    // A switched-away release still satisfies the explicit declaration.
    let retained = add(&ctx, "local", "example.invalid.a", "2", None);
    ctx.diesel_core_db()
        .unwrap()
        .with_conn(|conn| CoreRepository::set_unlinked(conn, retained as i32, true))
        .unwrap();
    declare("echo 3");
    assert!(targets(&ctx, "tool:local").await.is_empty());
}

#[tokio::test]
async fn a_version_command_returning_a_retained_release_leaves_the_active_version_alone() {
    let Some(ctx) = update_fixture(
        "a_version_command_returning_a_retained_release_leaves_the_active_version_alone",
    ) else {
        return;
    };
    let old = add(&ctx, "local", "example.invalid.a", "1", None);
    add(&ctx, "local", "example.invalid.a", "2", None);
    ctx.diesel_core_db()
        .unwrap()
        .with_conn(|conn| CoreRepository::set_unlinked(conn, old as i32, true))
        .unwrap();
    std::fs::write(
        "packages.stav",
        r#"package tool { version_command = "echo 1; echo https://example.invalid/a/tool" }"#,
    )
    .unwrap();
    assert!(targets(&ctx, "tool").await.is_empty());
    assert!(check_updates(&ctx, None).await.unwrap().updates.is_empty());
}

#[tokio::test]
async fn a_recorded_release_already_retained_is_not_an_update() {
    let Some(ctx) = update_fixture("a_recorded_release_already_retained_is_not_an_update") else {
        return;
    };
    let port = crate::test_http::serve_response(true, |port| {
        let url = format!("http://127.0.0.1:{port}/org/tool/releases/download/v2/tool");
        serde_json::to_vec(&serde_json::json!([{
            "tag_name":"v2", "published_at":"2026-01-01T00:00:00Z",
            "assets":[{"name":"tool","size":1,"browser_download_url":url}]
        }]))
        .unwrap()
    });
    let family = format!("127.0.0.1:{port}.org.tool");
    let url = format!("http://127.0.0.1:{port}/org/tool/releases/download/v1/tool");
    let first = add(&ctx, "local", &family, "1", None);
    let db = ctx.diesel_core_db().unwrap();
    db.with_conn(|conn| CoreRepository::set_install_source(conn, first as i32, Some(&url), None))
        .unwrap();
    assert_eq!(targets(&ctx, "tool").await[0].package.version, "2");
    let second = add(&ctx, "local", &family, "2", None);
    db.with_conn(|conn| CoreRepository::set_unlinked(conn, second as i32, true))
        .unwrap();
    assert!(targets(&ctx, "tool").await.is_empty());
    assert!(check_updates(&ctx, None).await.unwrap().updates.is_empty());
}

#[test]
fn a_recorded_feed_compares_the_retained_build_by_checksum() {
    use std::fs;

    let Some(ctx) = update_fixture("a_recorded_feed_compares_the_retained_build_by_checksum")
    else {
        return;
    };
    let db = ctx.diesel_core_db().unwrap();
    let install = |version: &str| {
        let id = add(&ctx, "local", "example.invalid.org.tool", version, None);
        let row: InstalledPackage = db
            .with_conn(|conn| CoreRepository::find_by_id_with_portable(conn, id as i32))
            .unwrap()
            .unwrap()
            .into();
        fs::create_dir_all(&row.installed_path).unwrap();
        fs::write(Path::new(&row.installed_path).join("tool"), version).unwrap();
        row
    };
    let source = install("1");
    let plan = |sha1| {
        let target = zsync::ZsyncTarget {
            filename: Some("tool-2.0".into()),
            urls: vec!["tool-2.0".into()],
            sha1: Some(sha1),
            length: 3,
            mtime: None,
        };
        plan_feed_update(
            &source,
            &ctx,
            "https://example.invalid/org/tool/feed".into(),
            target,
        )
        .unwrap()
    };
    fs::write("published", "2.0").unwrap();
    let same = zsync::file_sha1("published").unwrap();
    assert!(matches!(plan(same.clone()), FeedOutcome::Update(_)));
    let retained = install("2.0");
    db.with_conn(|conn| CoreRepository::set_unlinked(conn, retained.id as i32, true))
        .unwrap();
    assert!(matches!(plan(same), FeedOutcome::NoUpdate));
    fs::write("rebuilt", b"2.1").unwrap();
    let FeedOutcome::Update(update) = plan(zsync::file_sha1("rebuilt").unwrap()) else {
        panic!("changed feed was ignored")
    };
    assert_eq!(update.target.existing_install.unwrap().id, retained.id);
    db.with_conn(|conn| CoreRepository::set_pinned(conn, retained.id as i32, true))
        .unwrap();
    assert!(matches!(
        plan(zsync::file_sha1("rebuilt").unwrap()),
        FeedOutcome::NoUpdate
    ));
}

#[test]
fn a_feed_update_keeps_the_family_and_takes_the_release_tag_as_version() {
    use std::fs;

    let Some(ctx) =
        update_fixture("a_feed_update_keeps_the_family_and_takes_the_release_tag_as_version")
    else {
        return;
    };
    let db = ctx.diesel_core_db().unwrap();
    let id = add(&ctx, "local", "127.0.0.1:8000.app", "0.11.4", None);
    let source: InstalledPackage = db
        .with_conn(|conn| CoreRepository::find_by_id_with_portable(conn, id as i32))
        .unwrap()
        .unwrap()
        .into();
    fs::create_dir_all(&source.installed_path).unwrap();
    fs::write(Path::new(&source.installed_path).join("tool"), "0.11.4").unwrap();
    fs::write("published", "0.13.0").unwrap();
    let target = zsync::ZsyncTarget {
        filename: Some("tool-linux-x86_64.appimage".into()),
        urls: vec!["tool-linux-x86_64.appimage".into()],
        sha1: Some(zsync::file_sha1("published").unwrap()),
        length: 6,
        mtime: Some("Wed, 09 Dec 2026 12:00:00 GMT".into()),
    };

    let FeedOutcome::Update(update) = plan_feed_update(
        &source,
        &ctx,
        "https://github.com/org/tool/releases/download/v0.13.0/tool-linux-x86_64.appimage.zsync"
            .into(),
        target,
    )
    .unwrap() else {
        panic!("the changed feed was ignored")
    };

    assert_eq!(
        update.target.package.pkg_family.as_deref(),
        Some("127.0.0.1:8000.app")
    );
    assert_eq!(update.target.package.version, "0.13.0");
    assert_eq!(update.target.existing_install.unwrap().id, source.id);
}

#[tokio::test]
async fn a_release_update_keeps_the_family_of_the_install() {
    let Some(ctx) = update_fixture("a_release_update_keeps_the_family_of_the_install") else {
        return;
    };
    let port = crate::test_http::serve_response(true, |port| {
        let url = format!("http://127.0.0.1:{port}/org/tool/releases/download/v2/tool");
        serde_json::to_vec(&serde_json::json!([{
            "tag_name":"v2", "published_at":"2026-01-01T00:00:00Z",
            "assets":[{"name":"tool","size":1,"browser_download_url":url}]
        }]))
        .unwrap()
    });
    let url = format!("http://127.0.0.1:{port}/org/tool/releases/download/v1/tool");
    let id = add(&ctx, "local", "example.app", "1", None);
    ctx.diesel_core_db()
        .unwrap()
        .with_conn(|conn| CoreRepository::set_install_source(conn, id as i32, Some(&url), None))
        .unwrap();

    let targets = targets(&ctx, "tool").await;

    assert_eq!(
        targets[0].package.pkg_family.as_deref(),
        Some("example.app")
    );
    assert_eq!(targets[0].existing_install.as_ref().unwrap().id, id);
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

#[tokio::test]
async fn a_named_update_skips_a_pinned_package_and_says_how_to_move_it() {
    let Some(ctx) = update_fixture("a_named_update_skips_a_pinned_package_and_says_how_to_move_it")
    else {
        return;
    };
    let events = std::sync::Arc::new(soar_events::CollectorSink::default());
    let ctx = SoarContext::new(ctx.config().clone(), events.clone());
    let id = add(&ctx, "main", "a", "1", None);
    let db = ctx.diesel_core_db().unwrap();
    db.with_conn(|conn| CoreRepository::set_pinned(conn, id as i32, true))
        .unwrap();

    assert!(targets(&ctx, "tool").await.is_empty());
    assert!(targets(&ctx, "a/tool:main").await.is_empty());
    assert!(check_updates(&ctx, None).await.unwrap().updates.is_empty());
    let pinned = events
        .events()
        .into_iter()
        .filter(|event| {
            matches!(
                event,
                SoarEvent::UpdateCheck {
                    status: UpdateCheckStatus::Skipped { reason },
                    ..
                } if reason == "pinned"
            )
        })
        .count();
    assert_eq!(pinned, 2);

    let pkg: InstalledPackage = db
        .with_conn(|conn| {
            CoreRepository::list_filtered(conn, None, None, None, None, None, None, None, None)
        })
        .unwrap()
        .remove(0)
        .into();
    let hint = |stav: &str| {
        std::fs::write("packages.stav", stav).unwrap();
        pinned_hint(&pkg, &declared_here().unwrap())
    };
    let keep = "`soar install a/tool:main --keep`";
    assert!(hint("packages = []\n").contains(keep));
    assert!(
        hint("package tool {\n url = \"https://example.invalid/tool\"\n pinned = true\n}\n")
            .contains(keep)
    );
    assert!(hint("package tool {\n version = \"1\"\n repo = \"other\"\n}\n").contains(keep));
    assert!(hint("package tool {\n version = \"2\"\n}\n").contains(keep));
    let locked = |version: &str| {
        let declarations = Declarations {
            path: "packages.stav".into(),
            packages: vec![ResolvedPackage {
                pinned: true,
                locked: Some(Locked {
                    version: version.to_owned(),
                    repo: None,
                    pkg_id: None,
                    family: None,
                    url: None,
                    bsum: None,
                    layout: None,
                }),
                name: "tool".to_owned(),
                ..Default::default()
            }],
        };
        pinned_hint(&pkg, &declarations)
    };
    assert!(locked("2").contains(keep));
    assert!(locked("1").contains("`soar apply`"));
    let declared = hint("package tool {\n version = \"1\"\n}\n");
    assert!(
        declared.contains("packages.stav") && declared.contains("`soar apply`"),
        "{declared}"
    );
}

#[tokio::test]
async fn keep_upgrades_and_leaves_the_old_version_switchable() {
    if let Some(ctx) = update_fixture("keep_upgrades_and_leaves_the_old_version_switchable") {
        upgrade(&ctx, true, false).await;
    }
}

#[tokio::test]
async fn a_normal_upgrade_removes_the_superseded_version() {
    if let Some(ctx) = update_fixture("a_normal_upgrade_removes_the_superseded_version") {
        upgrade(&ctx, false, false).await;
    }
}

#[tokio::test]
async fn updating_a_retained_version_links_only_the_new_version() {
    if let Some(ctx) = update_fixture("updating_a_retained_version_links_only_the_new_version") {
        upgrade(&ctx, true, true).await;
    }
}

async fn upgrade(ctx: &SoarContext, keep: bool, from_retained: bool) {
    use std::fs;

    use crate::{
        install::perform_installation,
        switch::{list_variants, switch_variant},
    };

    let bin = ctx.config().get_bin_path().unwrap();
    fs::create_dir_all(&bin).unwrap();
    let program = crate::test_http::PROGRAM;
    let checksum = soar_utils::hash::hash_string(program);
    let port = crate::test_http::serve(program.as_bytes().to_vec());
    let url = format!("http://127.0.0.1:{port}/tool");
    let publish = |version: &str| {
        let entries = serde_json::json!([{
            "pkg_name": "tool", "pkg_family": "a", "version": version,
            "description": "fixture", "download_url": url, "bsum": checksum,
        }]);
        fs::write("catalog.json", entries.to_string()).unwrap();
    };
    publish("2");
    fs::write("packages.stav", "package tool { repo = \"main\" }\n").unwrap();
    let old = InstallTarget {
        package: Package {
            pkg_name: "tool".to_owned(),
            repo_name: "main".to_owned(),
            pkg_family: Some("a".to_owned()),
            version: "1".to_owned(),
            download_url: url.clone(),
            bsum: Some(checksum.clone()),
            ..Default::default()
        },
        ..Default::default()
    };
    let initial = perform_installation(ctx, vec![old], &InstallOptions::default())
        .await
        .unwrap();
    assert_eq!(initial.installed.len(), 1, "{:?}", initial.failed);
    let old_dir = &initial.installed[0].install_dir;
    let old_id = list_variants(ctx, "tool").unwrap()[0].package.id;
    let command = bin.join("tool");
    assert_eq!(command.canonicalize().unwrap(), old_dir.join("tool"));

    let plan = check_updates(ctx, Some(&["tool".to_owned()]))
        .await
        .unwrap();
    assert_eq!(plan.updates.len(), 1);
    let report = perform_update(ctx, plan, keep, false).await.unwrap();
    assert_eq!(report.updated.len(), 1, "{:?}", report.failed);
    let new_dir = &report.updated[0].install_dir;
    assert_ne!(new_dir, old_dir);
    assert_eq!(command.canonicalize().unwrap(), new_dir.join("tool"));
    let versions = list_variants(ctx, "tool").unwrap();
    let active = versions.iter().filter(|v| v.is_active).collect::<Vec<_>>();
    assert_eq!(active.len(), 1);
    assert_eq!(active[0].package.version, "2");
    assert_eq!(
        declared_here().unwrap().packages[0]
            .locked
            .as_ref()
            .unwrap()
            .version,
        "2"
    );
    assert_eq!(old_dir.exists(), keep);
    assert_eq!(versions.len(), if keep { 2 } else { 1 });
    if keep {
        assert_eq!(versions[0].package.id, old_id);
        assert_eq!(fs::read(old_dir.join("tool")).unwrap(), program.as_bytes());
        // Retaining version 1 must not make it the source of every update.
        publish("3");
        let next = SoarContext::new(ctx.config().clone(), ctx.events().clone());
        next.sync().await.unwrap();
        let explicit = check_updates(&next, Some(&["a/tool@1:main".to_owned()]))
            .await
            .unwrap();
        assert_eq!(explicit.updates.len(), 1);
        assert_eq!(
            explicit.updates[0]
                .target
                .existing_install
                .as_ref()
                .unwrap()
                .id,
            old_id
        );
        let named = targets(&next, "tool").await;
        assert_eq!(named[0].existing_install.as_ref().unwrap().version, "2");
        let plan = check_updates(&next, None).await.unwrap();
        assert_eq!(plan.updates.len(), 1);
        assert_eq!(plan.updates[0].current_version, "2");
        // One update names the retained version explicitly. The other
        // starts at the active version, then the user switches while the
        // confirmation is open. Both must restore the links in use when
        // installation starts, even after moving the first one.
        let selector = if from_retained {
            "a/tool@1:main"
        } else {
            "tool"
        };
        let check = async || {
            check_updates(&next, Some(&[selector.to_owned()]))
                .await
                .unwrap()
        };
        // Apply has the same source/owner distinction, including if the
        // user switches versions after seeing the plan.
        let declaration = ResolvedPackage {
            name: "tool".into(),
            repo: Some("main".into()),
            version: Some("3".into()),
            binaries: Some(
                ["tool", "missing"]
                    .map(|source| {
                        soar_config::packages::BinaryMapping {
                            source: source.into(),
                            link_as: None,
                        }
                    })
                    .into(),
            ),
            ..Default::default()
        };
        let apply = crate::apply::compute_diff(&next, &[declaration], false)
            .await
            .unwrap();
        assert_eq!(
            apply.to_update[0]
                .1
                .existing_install
                .as_ref()
                .unwrap()
                .version,
            "2"
        );
        let failures = [(false, check().await), (true, check().await)];
        let owner = if from_retained {
            new_dir
        } else {
            switch_variant(ctx, old_id).await.unwrap();
            old_dir
        };
        let failed = crate::apply::execute_apply(&next, apply, false, "packages.stav")
            .await
            .unwrap();
        assert_eq!(failed.failed.len(), 1);
        assert_eq!(command.canonicalize().unwrap(), owner.join("tool"));
        for (keep_previous, mut broken) in failures {
            broken.updates[0].target.binaries = Some(
                ["tool", "missing"]
                    .map(|name| {
                        soar_config::packages::BinaryMapping {
                            source: name.into(),
                            link_as: None,
                        }
                    })
                    .into(),
            );
            let failed = perform_update(&next, broken, keep_previous, false)
                .await
                .unwrap();
            assert_eq!(failed.failed.len(), 1);
            assert!(failed.failed[0].error.contains("missing"));
            assert_eq!(command.canonicalize().unwrap(), owner.join("tool"));
            assert!(old_dir.join("tool").is_file() && new_dir.join("tool").is_file());
            let after_failure = list_variants(ctx, "tool").unwrap();
            assert_eq!(after_failure.len(), 2);
            assert_eq!(after_failure[0].is_active, !from_retained);
            assert_eq!(after_failure[1].is_active, from_retained);
        }
        let plan = if from_retained { explicit } else { plan };
        let report = perform_update(&next, plan, true, false).await.unwrap();
        assert_eq!(report.updated.len(), 1, "{:?}", report.failed);
        assert_eq!(
            command.canonicalize().unwrap(),
            report.updated[0].install_dir.join("tool")
        );
        assert!(new_dir.join("tool").is_file());
        let versions = list_variants(ctx, "tool").unwrap();
        assert_eq!(versions.len(), 3);
        assert!(versions[2].is_active && !versions[1].is_active && !versions[0].is_active);
        switch_variant(ctx, old_id).await.unwrap();
        assert_eq!(command.canonicalize().unwrap(), old_dir.join("tool"));
        let switched = list_variants(ctx, "tool").unwrap();
        assert!(switched[0].is_active && !switched[1].is_active && !switched[2].is_active);
    }
}

#[tokio::test]
async fn keep_replaces_the_same_recipe_version_but_retains_older_versions() {
    use std::fs;

    use crate::switch::{list_variants, switch_variant};

    let Some(ctx) =
        update_fixture("keep_replaces_the_same_recipe_version_but_retains_older_versions")
    else {
        return;
    };
    let bin = ctx.config().get_bin_path().unwrap();
    fs::create_dir_all(&bin).unwrap();
    let program = crate::test_http::PROGRAM;
    let port = crate::test_http::serve(program.as_bytes().to_vec());
    let checksum = soar_utils::hash::hash_string(program);
    let declare = |version: &str, command: &str| {
        fs::write(
            "packages.stav",
            format!(
                r#"import "soar/host" as host
recipe tool {{
    version = "{version}"
    update = github(repo = "fixture/tool")
    artifact main {{
        arch = host.arch
        url = "http://127.0.0.1:{port}/tool"
        blake3 = "{checksum}"
        install_as = "bin/{command}"
    }}
}}
"#
            ),
        )
        .unwrap();
    };
    let query = ["tool".to_owned()];
    let update = async || {
        let plan = check_updates(&ctx, Some(&query)).await.unwrap();
        assert_eq!(plan.updates.len(), 1);
        let report = perform_update(&ctx, plan, true, false).await.unwrap();
        assert_eq!(report.updated.len(), 1, "{:?}", report.failed);
        report.updated.into_iter().next().unwrap().install_dir
    };

    declare("1", "tool");
    let first = update().await;
    let first_id = list_variants(&ctx, "tool").unwrap()[0].package.id;
    declare("2", "tool");
    let second = update().await;
    let apply_plan = async || {
        let packages = PackagesConfig::load(None).unwrap().resolved_packages();
        crate::apply::compute_diff(&ctx, &packages, false)
            .await
            .unwrap()
    };
    assert!(!apply_plan().await.has_changes());
    declare("2", "moved");
    let changed = apply_plan().await;
    assert_eq!(
        Path::new(
            &changed.to_update[0]
                .1
                .existing_install
                .as_ref()
                .unwrap()
                .installed_path
        ),
        second
    );
    let mut broken = check_updates(&ctx, Some(&query)).await.unwrap();
    let package = broken.updates[0].target.package.clone();
    broken.updates[0].target.package.bsum = Some("00".repeat(32));
    let failed = perform_update(&ctx, broken, true, false).await.unwrap();
    assert_eq!(failed.failed.len(), 1);
    assert_eq!(
        bin.join("tool").canonicalize().unwrap(),
        second.join("bin/tool")
    );
    let replacement = update().await;

    let variants = list_variants(&ctx, "tool").unwrap();
    assert_eq!(variants.len(), 2);
    assert_eq!(variants[0].package.id, first_id);
    assert!(!variants[0].is_active && variants[1].is_active);
    let current = get_existing(&package, ctx.diesel_core_db().unwrap())
        .unwrap()
        .unwrap();
    assert_eq!(Path::new(&current.installed_path), replacement);
    assert!(!second.exists());
    assert!(!bin.join("tool").is_symlink());
    assert_eq!(
        bin.join("moved").canonicalize().unwrap(),
        replacement.join("bin/moved")
    );
    assert!(targets(&ctx, "tool").await.is_empty());
    switch_variant(&ctx, first_id).await.unwrap();
    assert_eq!(
        bin.join("tool").canonicalize().unwrap(),
        first.join("bin/tool")
    );
    assert!(!bin.join("moved").is_symlink());

    // An identical retained build is not a reason to undo a switch.
    assert!(targets(&ctx, "tool").await.is_empty());
    assert!(check_updates(&ctx, None).await.unwrap().updates.is_empty());

    // The selected source and replacement can be different rows. A bare
    // update starts at 1 but replaces the retained build of 2.
    declare("2", "rebuilt");
    let retained_id = current.id;
    let pin = |value| {
        ctx.diesel_core_db()
            .unwrap()
            .with_conn(|conn| CoreRepository::set_pinned(conn, retained_id as i32, value))
            .unwrap();
    };
    pin(true);
    assert!(targets(&ctx, "tool").await.is_empty());
    pin(false);
    let explicit = ["tool@2".to_owned()];
    for (selector, source) in [
        (None, "1"),
        (Some(&query[..]), "1"),
        (Some(&explicit[..]), "2"),
    ] {
        let plan = check_updates(&ctx, selector).await.unwrap();
        assert_eq!(plan.updates.len(), 1);
        let update = &plan.updates[0];
        assert_eq!(update.current_version, source);
        assert_eq!(
            update.target.existing_install.as_ref().unwrap().id,
            retained_id
        );
    }
    let stale = check_updates(&ctx, None).await.unwrap();
    let plan = check_updates(&ctx, Some(&query)).await.unwrap();
    let report = perform_update(&ctx, plan, true, false).await.unwrap();
    assert_eq!(report.updated.len(), 1, "{:?}", report.failed);
    let variants = list_variants(&ctx, "tool").unwrap();
    assert_eq!(variants.len(), 2);
    assert_eq!(variants[0].package.id, first_id);
    assert!(!variants[0].is_active && variants[1].is_active);
    assert!(first.join("bin/tool").is_file());
    assert!(!replacement.exists());
    assert!(!bin.join("tool").is_symlink());
    assert_eq!(
        bin.join("rebuilt").canonicalize().unwrap(),
        report.updated[0].install_dir.join("bin/rebuilt")
    );
    assert!(targets(&ctx, "tool").await.is_empty());
    let skipped = perform_update(&ctx, stale, false, false).await.unwrap();
    assert!(skipped.updated.is_empty() && skipped.failed.is_empty());
    assert_eq!(list_variants(&ctx, "tool").unwrap().len(), 2);

    declare("2", "applied");
    let report = crate::apply::execute_apply(&ctx, apply_plan().await, false, "packages.stav")
        .await
        .unwrap();
    assert_eq!((report.updated_count, report.failed.len()), (1, 0));
    assert!(bin.join("applied").is_file());
    assert!(!bin.join("rebuilt").is_symlink());
    assert!(!apply_plan().await.has_changes());
}

#[tokio::test]
async fn an_install_that_replaced_itself_is_not_updated() {
    let Some(ctx) = update_fixture("an_install_that_replaced_itself_is_not_updated") else {
        return;
    };
    let id = add(&ctx, "main", "a", "1", None);
    let packages = ctx.config().get_packages_path(None).unwrap();
    std::fs::create_dir_all(&packages).unwrap();
    let run_file = packages.join("tool");
    std::fs::write(&run_file, b"build soar installed").unwrap();
    let stamp = soar_db::models::types::FileStamp::of(&run_file).unwrap();
    ctx.diesel_core_db()
        .unwrap()
        .with_conn(|conn| CoreRepository::set_file_stamps(conn, id as i32, &[stamp]))
        .unwrap();
    assert_eq!(targets(&ctx, "tool").await.len(), 1);

    // A self-updating AppImage writes its new build beside itself and
    // renames it over the file it runs from.
    let next = run_file.with_extension("next");
    std::fs::write(&next, b"build the package updated itself to").unwrap();
    std::fs::rename(next, &run_file).unwrap();
    assert!(targets(&ctx, "tool").await.is_empty());
    let plan = check_updates(&ctx, None).await.unwrap();
    assert!(plan.updates.is_empty());
}

#[tokio::test]
async fn a_named_package_that_is_not_installed_is_reported() {
    let Some(ctx) = update_fixture("a_named_package_that_is_not_installed_is_reported") else {
        return;
    };
    add(&ctx, "main", "a", "10", None);
    let named = [
        "tool".to_owned(),
        "nosuchpkg".to_owned(),
        "https://example.invalid/none".to_owned(),
    ];
    let plan = check_updates(&ctx, Some(&named)).await.unwrap();
    assert!(plan.updates.is_empty());
    assert_eq!(
        plan.not_installed,
        ["nosuchpkg", "https://example.invalid/none"]
    );
}

#[tokio::test]
async fn an_update_keeps_a_package_without_desktop_integration() {
    use std::fs;

    use crate::{install::perform_installation, switch::list_variants};

    let Some(ctx) = update_fixture("an_update_keeps_a_package_without_desktop_integration") else {
        return;
    };
    fs::create_dir_all(ctx.config().get_bin_path().unwrap()).unwrap();
    let program = crate::test_http::PROGRAM;
    let checksum = soar_utils::hash::hash_string(program);
    let port = crate::test_http::serve(program.as_bytes().to_vec());
    let url = format!("http://127.0.0.1:{port}/tool");
    let entries = serde_json::json!([{
        "pkg_name": "tool", "pkg_family": "a", "version": "2",
        "description": "fixture", "download_url": url, "bsum": checksum,
    }]);
    fs::write("catalog.json", entries.to_string()).unwrap();
    let old = InstallTarget {
        package: Package {
            pkg_name: "tool".to_owned(),
            repo_name: "main".to_owned(),
            pkg_family: Some("a".to_owned()),
            version: "1".to_owned(),
            download_url: url.clone(),
            bsum: Some(checksum.clone()),
            ..Default::default()
        },
        ..Default::default()
    };
    let options = InstallOptions {
        no_desktop: true,
        ..Default::default()
    };
    let initial = perform_installation(&ctx, vec![old], &options)
        .await
        .unwrap();
    assert_eq!(initial.installed.len(), 1, "{:?}", initial.failed);

    let plan = check_updates(&ctx, Some(&["tool".to_owned()]))
        .await
        .unwrap();
    assert_eq!(plan.updates.len(), 1);
    let report = perform_update(&ctx, plan, false, false).await.unwrap();
    assert_eq!(report.updated.len(), 1, "{:?}", report.failed);

    let versions = list_variants(&ctx, "tool").unwrap();
    assert_eq!(versions.len(), 1);
    assert_eq!(versions[0].package.version, "2");
    assert_eq!(versions[0].package.desktop_integration, Some(false));
}

#[tokio::test]
async fn a_declared_arch_check_reaches_a_repository_update() {
    use std::fs;

    use crate::install::perform_installation;

    let Some(ctx) = update_fixture("a_declared_arch_check_reaches_a_repository_update") else {
        return;
    };
    let Some(machine) = [62u16, 243]
        .into_iter()
        .find(|&m| !soar_utils::elf::host_runs(m))
    else {
        return;
    };
    fs::create_dir_all(ctx.config().get_bin_path().unwrap()).unwrap();
    let program = crate::test_http::PROGRAM;
    let old_url = format!(
        "http://127.0.0.1:{}/tool",
        crate::test_http::serve(program.as_bytes().to_vec())
    );
    let mut foreign = vec![0u8; 809];
    foreign[..6].copy_from_slice(b"\x7fELF\x02\x01");
    foreign[16] = 2;
    foreign[18..20].copy_from_slice(&machine.to_le_bytes());
    let new_url = format!(
        "http://127.0.0.1:{}/tool",
        crate::test_http::serve(foreign.clone())
    );
    fs::write("foreign", &foreign).unwrap();
    let entries = serde_json::json!([{
        "pkg_name": "tool", "pkg_family": "a", "version": "2",
        "description": "fixture", "download_url": new_url,
        "bsum": soar_utils::hash::calculate_checksum("foreign").unwrap(),
    }]);
    fs::write("catalog.json", entries.to_string()).unwrap();
    fs::write(
        "packages.stav",
        "package tool {\n  repo = \"main\"\n  arch_check = false\n}\n",
    )
    .unwrap();
    let old = InstallTarget {
        package: Package {
            pkg_name: "tool".to_owned(),
            repo_name: "main".to_owned(),
            pkg_family: Some("a".to_owned()),
            version: "1".to_owned(),
            download_url: old_url,
            bsum: Some(soar_utils::hash::hash_string(program)),
            ..Default::default()
        },
        ..Default::default()
    };
    let initial = perform_installation(&ctx, vec![old], &InstallOptions::default())
        .await
        .unwrap();
    assert_eq!(initial.installed.len(), 1, "{:?}", initial.failed);

    let plan = check_updates(&ctx, Some(&["tool".to_owned()]))
        .await
        .unwrap();
    let report = perform_update(&ctx, plan, false, false).await.unwrap();

    assert_eq!(report.updated.len(), 1, "{:?}", report.failed);
}

#[tokio::test]
async fn a_declaration_without_verification_reaches_a_repository_update() {
    use std::fs;

    use crate::install::perform_installation;

    let Some(ctx) =
        update_fixture("a_declaration_without_verification_reaches_a_repository_update")
    else {
        return;
    };
    fs::create_dir_all(ctx.config().get_bin_path().unwrap()).unwrap();
    let program = crate::test_http::PROGRAM;
    let url = format!(
        "http://127.0.0.1:{}/tool",
        crate::test_http::serve(program.as_bytes().to_vec())
    );
    let entries = serde_json::json!([{
        "pkg_name": "tool", "pkg_family": "a", "version": "2",
        "description": "fixture", "download_url": url,
        "bsum": soar_utils::hash::hash_string("replaced upstream"),
    }]);
    fs::write("catalog.json", entries.to_string()).unwrap();
    fs::write("packages.stav", "package tool { repo = \"main\" }\n").unwrap();
    let old = InstallTarget {
        package: Package {
            pkg_name: "tool".to_owned(),
            repo_name: "main".to_owned(),
            pkg_family: Some("a".to_owned()),
            version: "1".to_owned(),
            download_url: url,
            bsum: Some(soar_utils::hash::hash_string(program)),
            ..Default::default()
        },
        ..Default::default()
    };
    let initial = perform_installation(&ctx, vec![old], &InstallOptions::default())
        .await
        .unwrap();
    assert_eq!(initial.installed.len(), 1, "{:?}", initial.failed);

    let tool = ["tool".to_owned()];
    let plan = check_updates(&ctx, Some(&tool)).await.unwrap();
    let refused = perform_update(&ctx, plan, false, false).await.unwrap();
    assert_eq!(refused.failed.len(), 1);

    fs::write(
        "packages.stav",
        "package tool {\n  repo = \"main\"\n  verify = false\n}\n",
    )
    .unwrap();
    let plan = check_updates(&ctx, Some(&tool)).await.unwrap();
    let report = perform_update(&ctx, plan, false, false).await.unwrap();
    assert_eq!(report.updated.len(), 1, "{:?}", report.failed);
}

#[tokio::test]
async fn an_update_moves_the_apps_own_entry_to_the_new_version() {
    use std::fs;

    use crate::{install::perform_installation, switch::list_variants};

    let Some(ctx) = update_fixture("an_update_moves_the_apps_own_entry_to_the_new_version") else {
        return;
    };
    fs::create_dir_all(ctx.config().get_bin_path().unwrap()).unwrap();
    let program = crate::test_http::PROGRAM;
    let checksum = soar_utils::hash::hash_string(program);
    let port = crate::test_http::serve(program.as_bytes().to_vec());
    let url = format!("http://127.0.0.1:{port}/tool");
    let entries = serde_json::json!([{
        "pkg_name": "tool", "pkg_family": "a", "version": "2",
        "description": "fixture", "download_url": url, "bsum": checksum,
    }]);
    fs::write("catalog.json", entries.to_string()).unwrap();
    let old = InstallTarget {
        package: Package {
            pkg_name: "tool".to_owned(),
            repo_name: "main".to_owned(),
            pkg_family: Some("a".to_owned()),
            version: "1".to_owned(),
            download_url: url.clone(),
            bsum: Some(checksum.clone()),
            ..Default::default()
        },
        ..Default::default()
    };
    let initial = perform_installation(&ctx, vec![old], &InstallOptions::default())
        .await
        .unwrap();
    assert_eq!(initial.installed.len(), 1, "{:?}", initial.failed);
    let old_dir = std::path::PathBuf::from(
        &list_variants(&ctx, "tool").unwrap()[0]
            .package
            .installed_path,
    );
    assert!(old_dir.join("tool").is_file());
    fs::write(old_dir.join("only-old"), "").unwrap();
    let desktop = ctx.config().get_desktop_path().unwrap();
    fs::create_dir_all(&desktop).unwrap();
    let entry = |program: &Path| {
        format!(
            "[Desktop Entry]\nType=Application\nName=Tool\nExec={} %U\n",
            program.display()
        )
    };
    let own = desktop.join("Tool.desktop");
    fs::write(&own, entry(&old_dir.join("tool"))).unwrap();
    let stranded = desktop.join("Stranded.desktop");
    fs::write(&stranded, entry(&old_dir.join("only-old"))).unwrap();

    let plan = check_updates(&ctx, Some(&["tool".to_owned()]))
        .await
        .unwrap();
    let report = perform_update(&ctx, plan, false, false).await.unwrap();
    assert_eq!(report.updated.len(), 1, "{:?}", report.failed);

    let versions = list_variants(&ctx, "tool").unwrap();
    assert_eq!(versions.len(), 1);
    let new_dir = Path::new(&versions[0].package.installed_path);
    assert_ne!(new_dir, old_dir);
    assert!(!old_dir.exists());
    assert_eq!(
        fs::read_to_string(&own).unwrap(),
        entry(&new_dir.join("tool"))
    );
    assert!(
        fs::symlink_metadata(&stranded).is_err(),
        "an entry of the removed version stayed"
    );
}
