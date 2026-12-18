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
fn unlinking_all_but_a_row_leaves_a_pending_install_alone() {
    let mut db = DbConnection::open(":memory:", DbType::Core).unwrap();
    let conn = db.conn();
    let kept = add(conn, "1", "/packages/demo-1");
    let pending = add(conn, "1", "/packages/demo-1-next");
    diesel::update(packages::table.filter(packages::id.eq(pending)))
        .set(packages::is_installed.eq(false))
        .execute(conn)
        .unwrap();

    let stale = CoreRepository::unlink_all_but(conn, "demo", kept).unwrap();

    assert!(stale.is_empty());
    let unlinked: bool = packages::table
        .filter(packages::id.eq(pending))
        .select(packages::unlinked)
        .first(conn)
        .unwrap();
    assert!(!unlinked);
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

#[test]
fn counting_installed_packages_counts_each_package_once() {
    let mut db = DbConnection::open(":memory:", DbType::Core).unwrap();
    let conn = db.conn();
    add(conn, "1", "/packages/demo-1");
    add(conn, "2", "/packages/demo-2");
    CoreRepository::insert(
        conn,
        &NewPackage {
            repo_name: "soarpkgs",
            pkg_name: "demo",
            pkg_family: Some("other"),
            version: "1",
            installed_path: "/packages/other-demo-1",
            installed_date: "2026-12-16 00:00:00",
            profile: "default",
            is_installed: true,
            ..Default::default()
        },
    )
    .unwrap();

    assert_eq!(
        CoreRepository::count_distinct_installed(conn, None).unwrap(),
        2
    );
    assert_eq!(
        CoreRepository::count_distinct_installed(conn, Some("local")).unwrap(),
        1
    );
}

#[test]
fn a_resumed_install_records_the_profile_that_finished_it() {
    let mut db = DbConnection::open(":memory:", DbType::Core).unwrap();
    let conn = db.conn();
    CoreRepository::insert(
        conn,
        &NewPackage {
            repo_name: "local",
            pkg_name: "demo",
            version: "1",
            installed_path: "/packages/demo-1",
            installed_date: "2026-12-09 00:00:00",
            profile: "work",
            is_installed: false,
            ..Default::default()
        },
    )
    .unwrap();

    let id = CoreRepository::record_installation(
        conn,
        "local",
        "demo",
        None,
        "1",
        0,
        None,
        None,
        "2026-12-09 00:00:00",
        "/packages/demo-1",
        "default",
        None,
        None,
    )
    .unwrap()
    .unwrap();

    let profile: String = packages::table
        .filter(packages::id.eq(id))
        .select(packages::profile)
        .first(conn)
        .unwrap();
    assert_eq!(profile, "default");
}

#[test]
fn only_linked_installs_are_listed_as_linked() {
    let mut db = DbConnection::open(":memory:", DbType::Core).unwrap();
    let conn = db.conn();
    let kept = add(conn, "1", "/packages/demo-1");
    add(conn, "2", "/packages/demo-2");
    let pending = add(conn, "3", "/packages/demo-3");
    diesel::update(packages::table.filter(packages::id.eq(kept)))
        .set(packages::unlinked.eq(true))
        .execute(conn)
        .unwrap();
    diesel::update(packages::table.filter(packages::id.eq(pending)))
        .set(packages::is_installed.eq(false))
        .execute(conn)
        .unwrap();

    assert_eq!(
        CoreRepository::linked_paths(conn, "demo").unwrap(),
        ["/packages/demo-2"]
    );
}
