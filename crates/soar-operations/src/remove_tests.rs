use std::{path::Path, sync::Arc};

use soar_config::config::Config;
use soar_db::models::core::NewPackage;
use soar_events::NullSink;

use super::*;

fn context(root: &Path) -> SoarContext {
    let mut config = Config::default_config::<&str>(&[]);
    config.db_path = Some(root.join("db").display().to_string());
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
