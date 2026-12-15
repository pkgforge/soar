use std::path::Path;

use diesel::connection::SimpleConnection as _;

use super::*;
use crate::connection::DbConnection;

#[derive(QueryableByName)]
struct UserVersion {
    #[diesel(sql_type = Integer)]
    user_version: i32,
}

fn packages_db() -> SqliteConnection {
    db_with_columns(&METADATA_JSON_COLUMNS)
}

fn db_with_columns(columns: &[&str]) -> SqliteConnection {
    let mut conn = SqliteConnection::establish(":memory:").unwrap();
    sql_query(format!("CREATE TABLE packages ({});", columns.join(", ")))
        .execute(&mut conn)
        .unwrap();
    conn
}

fn user_version(conn: &mut SqliteConnection) -> i32 {
    sql_query("PRAGMA user_version;")
        .get_result::<UserVersion>(conn)
        .unwrap()
        .user_version
}

fn set_user_version(conn: &mut SqliteConnection, version: i32) {
    sql_query(format!("PRAGMA user_version = {version};"))
        .execute(conn)
        .unwrap();
}

fn insert(conn: &mut SqliteConnection, licenses: &str) {
    sql_query(format!(
        "INSERT INTO packages (licenses) VALUES ({licenses});"
    ))
    .execute(conn)
    .unwrap();
}

fn count(conn: &mut SqliteConnection, predicate: &str) -> i32 {
    sql_query(format!(
        "SELECT count(*) AS n FROM packages WHERE {predicate};"
    ))
    .get_result::<Count>(conn)
    .unwrap()
    .n
}

#[test]
fn text_json_becomes_jsonb() {
    let mut conn = packages_db();
    insert(&mut conn, "'[\"MIT\"]'");

    assert_eq!(migrate_metadata_json_to_jsonb(&mut conn).unwrap(), 1);
    assert_eq!(count(&mut conn, "json_valid(licenses, 8)"), 1);
}

#[test]
fn a_jsonb_array_is_not_mistaken_for_text_json() {
    // `jsonb('["htop"]')` is a five byte payload, giving it the header byte
    // 5B that also opens a text array.
    let mut conn = packages_db();
    insert(&mut conn, "jsonb('[\"htop\"]')");
    insert(&mut conn, "jsonb('[\"abcdef\"]')");

    assert_eq!(migrate_metadata_json_to_jsonb(&mut conn).unwrap(), 0);
}

#[test]
fn text_that_is_not_json_is_left_alone() {
    let mut conn = packages_db();
    insert(&mut conn, "'not json at all'");

    assert_eq!(migrate_metadata_json_to_jsonb(&mut conn).unwrap(), 0);
    assert_eq!(count(&mut conn, "typeof(licenses) = 'text'"), 1);
}

#[test]
fn a_pass_that_fails_partway_converts_nothing() {
    // A database missing the column converted last: the columns before it
    // convert, and then the pass fails with seven updates to undo.
    let (last, rest) = METADATA_JSON_COLUMNS.split_last().unwrap();
    let mut conn = db_with_columns(rest);
    insert(&mut conn, "'[\"MIT\"]'");

    let err = migrate_metadata_json_to_jsonb(&mut conn).unwrap_err();
    assert!(err.to_string().contains(last), "unexpected error: {err}");
    assert_eq!(count(&mut conn, "typeof(licenses) = 'text'"), 1);
    assert!(!holds_jsonb(&mut conn).unwrap());
}

#[test]
fn a_converted_database_is_left_alone() {
    let mut conn = packages_db();
    insert(&mut conn, "'[\"MIT\"]'");

    migrate_metadata_json_to_jsonb(&mut conn).unwrap();
    insert(&mut conn, "'[\"GPL-3.0\"]'");

    // The mark says the database has been converted, so a row added
    // afterwards is the writer's business rather than this migration's.
    assert_eq!(migrate_metadata_json_to_jsonb(&mut conn).unwrap(), 0);
}

#[test]
fn the_publishers_user_version_is_left_alone() {
    let mut conn = packages_db();
    set_user_version(&mut conn, 7);
    insert(&mut conn, "'[\"MIT\"]'");

    assert_eq!(migrate_metadata_json_to_jsonb(&mut conn).unwrap(), 1);
    assert_eq!(user_version(&mut conn), 7);
}

#[test]
fn a_user_version_that_looks_like_a_mark_is_not_one() {
    // 20260817 marked a converted database while the mark lived in
    // `user_version`. A publisher is free to use that number for something
    // else, and doing so must not pass for a conversion that never ran.
    let mut conn = packages_db();
    set_user_version(&mut conn, 20260817);
    insert(&mut conn, "'[\"MIT\"]'");

    assert_eq!(migrate_metadata_json_to_jsonb(&mut conn).unwrap(), 1);
    assert_eq!(count(&mut conn, "json_valid(licenses, 8)"), 1);
    assert_eq!(user_version(&mut conn), 20260817);
}

fn pending(conn: &mut SqliteConnection) -> usize {
    conn.pending_migrations(CORE_MIGRATIONS).unwrap().len()
}

#[test]
fn a_database_from_before_diesel_is_adopted() {
    let mut conn = SqliteConnection::establish(":memory:").unwrap();
    for sql in [
        include_str!("../migrations/core/2025-10-19-024753-0000_create_packages/up.sql"),
        include_str!("../migrations/core/2025-10-19-081644-0000_create_portable_packages/up.sql"),
    ] {
        conn.batch_execute(sql).unwrap();
    }

    apply_migrations(&mut conn, &DbType::Core).unwrap();
    assert_eq!(pending(&mut conn), 0);
}

#[test]
fn a_later_migration_finding_its_table_is_not_skipped() {
    let mut conn = SqliteConnection::establish(":memory:").unwrap();
    for _ in 0..3 {
        conn.run_next_migration(CORE_MIGRATIONS).unwrap();
    }
    // A view passes the stranded-table check but still blocks CREATE TABLE.
    conn.batch_execute("CREATE VIEW packages_new AS SELECT 1 AS n;")
        .unwrap();
    let before = pending(&mut conn);

    let err = apply_migrations(&mut conn, &DbType::Core).unwrap_err();
    assert!(
        err.to_string().contains("view packages_new already exists"),
        "{err}"
    );
    assert_eq!(
        pending(&mut conn),
        before,
        "a failed migration was recorded"
    );
}

const REBUILD_SQL: &str =
    include_str!("../migrations/core/2026-07-28-000000-0000_declarative_format/up.sql");

fn before_rebuild(path: &Path) -> SqliteConnection {
    let mut conn = SqliteConnection::establish(path.to_str().unwrap()).unwrap();
    for _ in 0..3 {
        conn.run_next_migration(CORE_MIGRATIONS).unwrap();
    }
    conn.batch_execute(
        "INSERT INTO packages (id, repo_name, pkg_id, pkg_name, version, size, installed_path,
                               installed_date, profile, is_installed)
         VALUES (42, 'local', 'tool.app', 'tool', '1', 55, '/pkg/tool', '2026-07-01', 'work', 1);
         INSERT INTO portable_package (package_id, portable_home, portable_config, portable_cache)
         VALUES (42, '/home/tool', '/config/tool', '');",
    )
    .unwrap();
    conn
}

fn rows(conn: &mut SqliteConnection, from: &str) -> i32 {
    sql_query(format!("SELECT count(*) AS n FROM {from}"))
        .get_result::<Count>(conn)
        .unwrap()
        .n
}

fn assert_installation(conn: &mut SqliteConnection, table: &str) {
    assert_eq!(rows(conn, table), 1);
    assert_eq!(rows(conn, "portable_package"), 1);
    let installed = format!(
        "{table} JOIN portable_package ON id = package_id
         WHERE id = 42 AND is_installed AND pkg_id = 'tool.app' AND version = '1'
         AND profile = 'work' AND installed_path = '/pkg/tool' AND portable_home = '/home/tool'
         AND portable_config = '/config/tool' AND portable_cache = ''"
    );
    assert_eq!(rows(conn, &installed), 1);
}

fn assert_upgrades_twice(path: &Path) {
    for _ in 0..2 {
        let mut db = DbConnection::open(path, DbType::Core).unwrap();
        assert_eq!(pending(&mut db), 0);
        assert_installation(&mut db, "packages");
        assert_eq!(count(&mut db, "pkg_family = 'tool.app'"), 1);
        assert_eq!(rows(&mut db, "pragma_foreign_key_check"), 0);
        assert_eq!(rows(&mut db, "pragma_foreign_keys WHERE foreign_keys"), 1);
    }
}

fn assert_rollback(fault: &str, expected: &str, undo: &str) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("soar.db");
    let mut conn = before_rebuild(&path);
    let before = pending(&mut conn);
    conn.batch_execute(fault).unwrap();
    let err = apply_migrations(&mut conn, &DbType::Core).unwrap_err();
    assert!(err.to_string().contains(expected), "{err}");
    let enforced = rows(&mut conn, "pragma_foreign_keys WHERE foreign_keys");
    drop(conn);

    let mut conn = SqliteConnection::establish(path.to_str().unwrap()).unwrap();
    assert_eq!(pending(&mut conn), before);
    assert_eq!(
        rows(&mut conn, "sqlite_schema WHERE name = 'packages_new'"),
        0
    );
    assert_eq!(
        rows(
            &mut conn,
            "pragma_table_info('packages') WHERE name = 'pkg_family'"
        ),
        0
    );
    assert_installation(&mut conn, "packages");
    assert_eq!(rows(&mut conn, "pragma_foreign_key_check"), 0);
    assert_eq!(enforced, 1, "foreign keys disabled after failure");
    conn.batch_execute(undo).unwrap();
    drop(conn);
    assert_upgrades_twice(&path);
}

#[test]
fn a_failed_rename_restores_the_dropped_packages_table() {
    // SQLite revalidates the view at RENAME, while its source table is missing.
    assert_rollback(
        "CREATE VIEW block_rename AS SELECT * FROM packages",
        "block_rename",
        "DROP VIEW block_rename",
    );
}

#[test]
fn failing_to_record_the_migration_rolls_back_the_rebuild() {
    assert_rollback(
        "CREATE TRIGGER reject_version BEFORE INSERT ON __diesel_schema_migrations
         BEGIN SELECT RAISE(ABORT, 'version rejected'); END",
        "version rejected",
        "DROP TRIGGER reject_version",
    );
}

#[test]
fn a_previously_stranded_table_is_diagnosed_and_preserved() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("soar.db");
    let mut conn = before_rebuild(&path);
    let before = pending(&mut conn);
    let (cut, _) = REBUILD_SQL.split_once("ALTER TABLE packages_new").unwrap();
    conn.batch_execute(cut).unwrap();
    drop(conn);

    let err = DbConnection::open(&path, DbType::Core)
        .err()
        .expect("a stranded staging table must not be replaced");
    assert!(err.to_string().contains("interrupted"), "{err}");
    let mut conn = SqliteConnection::establish(path.to_str().unwrap()).unwrap();
    assert_eq!(pending(&mut conn), before);
    assert_eq!(rows(&mut conn, "sqlite_schema WHERE name = 'packages'"), 0);
    assert_installation(&mut conn, "packages_new");
}

#[test]
fn an_old_rebuild_interrupted_after_rename_can_finish() {
    for cut in [
        REBUILD_SQL.split_once("UPDATE packages").unwrap().0,
        REBUILD_SQL,
    ] {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("soar.db");
        let mut conn = before_rebuild(&path);
        conn.batch_execute(cut).unwrap();
        drop(conn);
        assert_upgrades_twice(&path);
    }
}

#[test]
fn an_upgrade_preserves_explicitly_disabled_foreign_keys() {
    let dir = tempfile::tempdir().unwrap();
    let mut conn = before_rebuild(&dir.path().join("soar.db"));
    conn.batch_execute("PRAGMA foreign_keys = OFF;").unwrap();
    apply_migrations(&mut conn, &DbType::Core).unwrap();
    assert_eq!(rows(&mut conn, "pragma_foreign_keys WHERE foreign_keys"), 0);
    assert_installation(&mut conn, "packages");
}
