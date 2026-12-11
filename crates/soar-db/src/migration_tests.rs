use diesel::connection::SimpleConnection as _;

use super::*;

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
    conn.batch_execute("CREATE TABLE packages_new (id INTEGER);")
        .unwrap();
    let before = pending(&mut conn);

    let err = apply_migrations(&mut conn, &DbType::Core).unwrap_err();
    assert!(err.to_string().contains("already exists"), "{err}");
    assert_eq!(
        pending(&mut conn),
        before,
        "a failed migration was recorded"
    );
}
