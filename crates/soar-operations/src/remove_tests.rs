use std::{
    path::{Path, PathBuf},
    sync::Arc,
};

use soar_config::config::Config;
use soar_db::models::core::NewPackage;
use soar_events::NullSink;

use super::*;

fn context(root: &Path) -> SoarContext {
    let mut config = Config::default_config::<&str>(&[]);
    config.db_path = Some(root.join("db").display().to_string());
    // A SOAR_DB override must never redirect fixture writes to a real store.
    assert_eq!(config.get_db_path().unwrap(), root.join("db"));
    SoarContext::new(config, Arc::new(NullSink))
}

fn add(ctx: &SoarContext, repo: &str, version: &str, unlinked: bool) -> InstalledPackage {
    let db = ctx.diesel_core_db().unwrap();
    let id = db
        .with_conn(|conn| {
            CoreRepository::insert(
                conn,
                &NewPackage {
                    repo_name: repo,
                    pkg_name: "foo",
                    version,
                    installed_path: &format!("/packages/{repo}-{version}"),
                    installed_date: "2026-12-09 00:00:00",
                    profile: "default",
                    is_installed: true,
                    unlinked,
                    ..Default::default()
                },
            )
        })
        .unwrap();
    db.with_conn(|conn| CoreRepository::find_by_id(conn, id))
        .unwrap()
        .unwrap()
        .into()
}

#[test]
fn the_newest_version_of_the_same_package_takes_over() {
    let root = tempfile::tempdir().unwrap();
    let ctx = context(root.path());
    let gone = add(&ctx, "a", "3", false);
    add(&ctx, "a", "1", true);
    let newest = add(&ctx, "a", "2", true);
    add(&ctx, "b", "9", true);
    ctx.diesel_core_db()
        .unwrap()
        .with_conn(|conn| CoreRepository::delete(conn, gone.id as i32))
        .unwrap();

    let next = successor(&ctx, &gone).unwrap().unwrap();

    assert_eq!(next.id, newest.id);
}

#[test]
fn nothing_takes_over_while_another_install_is_linked() {
    let root = tempfile::tempdir().unwrap();
    let ctx = context(root.path());
    let gone = add(&ctx, "a", "2", false);
    add(&ctx, "a", "1", true);
    add(&ctx, "b", "1", false);

    assert!(successor(&ctx, &gone).unwrap().is_none());
}

fn variant(
    ctx: &SoarContext,
    family: Option<&str>,
    repo: &str,
    version: &str,
    pkg_id: Option<&str>,
) -> u64 {
    ctx.diesel_core_db()
        .unwrap()
        .with_conn(|conn| {
            CoreRepository::insert(
                conn,
                &NewPackage {
                    repo_name: repo,
                    pkg_family: family,
                    pkg_name: "tool",
                    pkg_id,
                    version,
                    installed_path: &format!("/packages/{repo}-{family:?}-{version}-{pkg_id:?}"),
                    installed_date: "2026-12-09 00:00:00",
                    profile: "default",
                    is_installed: true,
                    ..Default::default()
                },
            )
        })
        .unwrap() as u64
}

fn resolve(ctx: &SoarContext, target: &str, all: bool) -> RemoveResolveResult {
    resolve_removals(ctx, &[target.to_owned()], all)
        .unwrap()
        .pop()
        .unwrap()
}

fn resolved_ids(ctx: &SoarContext, target: &str, all: bool) -> Vec<u64> {
    let RemoveResolveResult::Resolved(rows) = resolve(ctx, target, all) else {
        panic!("expected a resolved target: {target}, all={all}");
    };
    rows.into_iter().map(|row| row.id).collect()
}

#[test]
fn a_missing_family_never_falls_back_to_another_install() {
    let root = tempfile::tempdir().unwrap();
    let ctx = context(root.path());
    let a = variant(&ctx, Some("a"), "main", "1", None);
    for all in [false, true] {
        assert!(matches!(
            resolve(&ctx, "b/tool", all),
            RemoveResolveResult::NotInstalled(target) if target == "b/tool"
        ));
        assert_eq!(resolved_ids(&ctx, "tool", all), [a]);
        assert_eq!(resolved_ids(&ctx, "a/tool", all), [a]);
    }
}

#[test]
fn family_limits_both_the_picker_and_bulk_removal() {
    let root = tempfile::tempdir().unwrap();
    let ctx = context(root.path());
    let a = variant(&ctx, Some("a"), "main", "1", None);
    let b = variant(&ctx, Some("B"), "main", "1", None);
    let legacy = variant(&ctx, None, "main", "1", None);
    assert_eq!(resolved_ids(&ctx, "b/tool", false), [b]);
    assert!(matches!(
        resolve(&ctx, "tool", false),
        RemoveResolveResult::Ambiguous { candidates, .. } if candidates.len() == 3
    ));

    let other = variant(&ctx, Some("b"), "extra", "2", None);
    assert_eq!(resolved_ids(&ctx, "tool", true), [a, b, legacy, other]);
    assert_eq!(resolved_ids(&ctx, "b/tool", true), [b, other]);
    let RemoveResolveResult::Ambiguous {
        query,
        candidates,
    } = resolve(&ctx, "b/tool", false)
    else {
        panic!("expected a choice between the two b variants");
    };
    assert_eq!(query, "b/tool");
    assert_eq!(
        candidates.into_iter().map(|row| row.id).collect::<Vec<_>>(),
        [b, other]
    );
}

#[test]
fn a_family_combines_with_repository_version_and_legacy_id() {
    let root = tempfile::tempdir().unwrap();
    let ctx = context(root.path());
    variant(&ctx, Some("a"), "main", "1", Some("old"));
    let b = variant(&ctx, Some("b"), "main", "1", Some("old"));
    variant(&ctx, Some("b"), "extra", "1", Some("old"));
    variant(&ctx, Some("b"), "main", "2", Some("old"));
    let other = variant(&ctx, Some("b"), "main", "1", Some("other"));
    for all in [false, true] {
        assert_eq!(resolved_ids(&ctx, "b/tool#old@1:main", all), [b]);
        assert!(matches!(
            resolve(&ctx, "b/tool@2:extra", all),
            RemoveResolveResult::NotInstalled(target) if target == "b/tool@2:extra"
        ));
    }
    assert_eq!(resolved_ids(&ctx, "b/tool@1:main", true), [b, other]);
    assert!(resolve_removals(&ctx, &["b/tool#all".into()], true).is_err());
}

#[test]
fn a_url_naming_several_kept_releases_asks_which_to_remove() {
    let root = tempfile::tempdir().unwrap();
    let ctx = context(root.path());
    let family = Some("dl.example.com.builds");
    let old = variant(&ctx, family, "local", "1.0", None);
    let new = variant(&ctx, family, "local", "2.0", None);
    let url = "https://dl.example.com/builds/tool-3.0-x86_64.AppImage";

    let RemoveResolveResult::Ambiguous {
        candidates, ..
    } = resolve(&ctx, url, false)
    else {
        panic!("{url} did not ask which release to remove");
    };
    assert_eq!(candidates.len(), 2);
    assert_eq!(resolved_ids(&ctx, url, true), [old, new]);
}

/// A context whose paths lie under a temporary root, with linked `foo` 2,
/// kept `foo` 1 when asked for, and an entry that `foo` 2 wrote for itself.
struct OwnEntry {
    ctx: SoarContext,
    /// The linked install.
    linked: InstalledPackage,
    /// The entry that the app wrote.
    entry: PathBuf,
    /// The install directories of `foo` 1 and `foo` 2.
    dirs: [PathBuf; 2],
    _turn: std::sync::MutexGuard<'static, ()>,
}

fn app_with_own_entry(root: &Path, kept: bool) -> OwnEntry {
    let turn = crate::test_env::data_home(&root.join("data"));
    // Removal reads the hooks that the packages file declares.
    // SAFETY: test-only, and changed only by the holder of the turn.
    unsafe { std::env::set_var("SOAR_PACKAGES_CONFIG", root.join("packages.stav")) };
    let mut config = Config::default_config::<&str>(&[]);
    config.db_path = Some(root.join("db").display().to_string());
    config.bin_path = Some(root.join("bin").display().to_string());
    config.desktop_path = Some(root.join("applications").display().to_string());
    config.repositories = Vec::new();
    config.profile.get_mut("default").unwrap().packages_path =
        Some(root.join("packages").display().to_string());
    let ctx = SoarContext::new(config, Arc::new(NullSink));
    std::fs::create_dir_all(root.join("bin")).unwrap();
    std::fs::create_dir_all(root.join("applications")).unwrap();
    let dirs = ["1", "2"].map(|version| root.join(format!("packages/foo-{version}")));
    let mut linked = None;
    for (version, dir) in [("1", &dirs[0]), ("2", &dirs[1])] {
        if version == "1" && !kept {
            continue;
        }
        std::fs::create_dir_all(dir).unwrap();
        std::fs::write(dir.join("foo"), "").unwrap();
        let db = ctx.diesel_core_db().unwrap();
        let id = db
            .with_conn(|conn| {
                CoreRepository::insert(
                    conn,
                    &NewPackage {
                        repo_name: "local",
                        pkg_name: "foo",
                        version,
                        installed_path: &dir.display().to_string(),
                        installed_date: "2026-12-09 00:00:00",
                        profile: "default",
                        is_installed: true,
                        unlinked: version == "1",
                        desktop_integration: Some(false),
                        ..Default::default()
                    },
                )
            })
            .unwrap();
        linked = Some(
            db.with_conn(|conn| CoreRepository::find_by_id(conn, id))
                .unwrap()
                .unwrap()
                .into(),
        );
    }
    let entry = root.join("applications/Foo.desktop");
    std::fs::write(&entry, own_entry(&dirs[1])).unwrap();
    OwnEntry {
        ctx,
        linked: linked.unwrap(),
        entry,
        dirs,
        _turn: turn,
    }
}

fn own_entry(dir: &Path) -> String {
    format!(
        "[Desktop Entry]\nType=Application\nName=Foo\nExec={}/foo %U\n",
        dir.display()
    )
}

#[tokio::test]
async fn removing_the_linked_install_hands_the_apps_entry_to_the_one_that_takes_over() {
    let root = tempfile::tempdir().unwrap();
    let fx = app_with_own_entry(root.path(), true);

    let report = perform_removal(&fx.ctx, vec![fx.linked.clone()])
        .await
        .unwrap();

    assert_eq!(report.relinked.len(), 1, "{:?}", report.failed);
    assert_eq!(
        std::fs::read_to_string(&fx.entry).unwrap(),
        own_entry(&fx.dirs[0])
    );
}

#[tokio::test]
async fn removing_the_last_install_removes_the_apps_entry() {
    let root = tempfile::tempdir().unwrap();
    let fx = app_with_own_entry(root.path(), false);

    let report = perform_removal(&fx.ctx, vec![fx.linked.clone()])
        .await
        .unwrap();

    assert_eq!(report.removed.len(), 1, "{:?}", report.failed);
    assert!(std::fs::symlink_metadata(&fx.entry).is_err());
}
