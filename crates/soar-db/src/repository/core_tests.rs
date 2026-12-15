use super::*;
use crate::{connection::DbConnection, migration::DbType};

fn add(conn: &mut SqliteConnection, version: &str, path: &str) -> i32 {
    CoreRepository::insert(
        conn,
        &NewPackage {
            repo_name: "local",
            pkg_name: "demo",
            version,
            installed_path: path,
            installed_date: "2026-12-09 00:00:00",
            profile: "default",
            is_installed: true,
            ..Default::default()
        },
    )
    .unwrap()
}

fn ids(conn: &mut SqliteConnection) -> Vec<i32> {
    packages::table
        .select(packages::id)
        .order(packages::id.asc())
        .load(conn)
        .unwrap()
}

#[test]
fn unlinking_others_keeps_only_the_named_version() {
    let mut db = DbConnection::open(":memory:", DbType::Core).unwrap();
    let conn = db.conn();
    add(conn, "1", "/packages/demo-1");
    let kept = add(conn, "2", "/packages/demo-2");

    let stale = CoreRepository::unlink_others(conn, "demo", "local", None, None, "2").unwrap();

    assert_eq!(stale, ["/packages/demo-1"]);
    let linked: Vec<i32> = packages::table
        .filter(packages::unlinked.eq(false))
        .select(packages::id)
        .load(conn)
        .unwrap();
    assert_eq!(linked, [kept]);
}

#[test]
fn unlinking_all_but_a_row_unlinks_another_row_of_its_version() {
    let mut db = DbConnection::open(":memory:", DbType::Core).unwrap();
    let conn = db.conn();
    add(conn, "1", "/packages/demo-1-appimage");
    let kept = add(conn, "1", "/packages/demo-1-archive");

    let stale = CoreRepository::unlink_all_but(conn, "demo", kept).unwrap();

    assert_eq!(stale, ["/packages/demo-1-appimage"]);
}

#[test]
fn a_reinstall_replaces_the_record_for_its_directory() {
    let mut db = DbConnection::open(":memory:", DbType::Core).unwrap();
    let conn = db.conn();
    let other = add(conn, "1", "/packages/demo-1");
    add(conn, "2", "/packages/demo-2");
    let latest = add(conn, "2", "/packages/demo-2");

    let deleted = CoreRepository::delete_replaced(conn, None, None, "demo", "local").unwrap();

    assert_eq!(deleted, 1);
    assert_eq!(ids(conn), [other, latest]);
}
