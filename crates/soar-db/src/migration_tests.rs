use std::path::Path;

use diesel::connection::SimpleConnection as _;

use super::*;
use crate::{connection::DbConnection, repository::core::CoreRepository};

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

/// A database at the schema just before [`URL_FAMILY`], with the URL installs
/// and other rows that the old rule left.
fn before_url_family() -> SqliteConnection {
    let mut conn = SqliteConnection::establish(":memory:").unwrap();
    while conn
        .pending_migrations(CORE_MIGRATIONS)
        .unwrap()
        .first()
        .is_some_and(|m| m.name().version() != URL_FAMILY.into())
    {
        conn.run_next_migration(CORE_MIGRATIONS).unwrap();
    }
    conn.batch_execute(
        "INSERT INTO packages (id, repo_name, pkg_name, pkg_family, version, size, installed_path,
                               installed_date, profile, is_installed, download_url)
         VALUES
         (1, 'local', 'beeper', 'dl.example.com.builds.beeper-4.2.892-x86_64.appimage', '4.2.892',
          1, '/pkg/1', '2026-06-05', 'default', 1,
          'https://dl.example.com/builds/beeper-4.2.892-x86_64.AppImage'),
         (2, 'local', 'nvim', '127.0.0.1:8244.nvim-0.11.4-x86_64.appimage', '0.11.4',
          1, '/pkg/2', '2026-12-15', 'default', 1,
          'http://127.0.0.1:8244/nvim-0.11.4-x86_64.appimage'),
         (3, 'local', 'nvim', '127.0.0.1:8244.nvim-0.11.5-x86_64.appimage', '0.11.5',
          1, '/pkg/3', '2026-12-15', 'default', 1,
          'http://127.0.0.1:8244/nvim-0.11.5-x86_64.appimage'),
         (4, 'local', 'soar', 'github.com.pkgforge.soar', '0.8.1',
          1, '/pkg/4', '2026-01-01', 'default', 1,
          'https://github.com/pkgforge/soar/releases/download/v0.8.1/soar-0.8.1-x86_64-linux'),
         (5, 'local', 'tool', 'chosen.elsewhere', '1.0',
          1, '/pkg/5', '2026-01-01', 'default', 1,
          'https://example.com/tool-1.0.tar.gz'),
         (6, 'soarpkgs', 'bat', 'example.com.files.bat-1.0.tar.gz', '1.0',
          1, '/pkg/6', '2026-01-01', 'default', 1,
          'https://example.com/files/bat-1.0.tar.gz'),
         (7, 'local', 'file', 'file-appimage', '1.0',
          1, '/pkg/7', '2026-01-01', 'default', 1, NULL);",
    )
    .unwrap();
    conn
}

fn family(conn: &mut SqliteConnection, row: i32) -> Option<String> {
    use crate::schema::core::packages::dsl::*;
    packages
        .filter(id.eq(row))
        .select(pkg_family)
        .first(conn)
        .unwrap()
}

#[test]
fn url_installs_lose_the_release_from_their_family() {
    let mut conn = before_url_family();

    apply_migrations(&mut conn, &DbType::Core).unwrap();

    assert_eq!(pending(&mut conn), 0);
    assert_eq!(
        family(&mut conn, 1).as_deref(),
        Some("dl.example.com.builds")
    );
    assert_eq!(family(&mut conn, 2).as_deref(), Some("127.0.0.1:8244"));
    assert_eq!(family(&mut conn, 2), family(&mut conn, 3));
}

#[test]
fn families_the_old_rule_did_not_derive_are_kept() {
    let mut conn = before_url_family();

    apply_migrations(&mut conn, &DbType::Core).unwrap();

    for (row, kept) in [
        (4, Some("github.com.pkgforge.soar")),
        (5, Some("chosen.elsewhere")),
        (6, Some("example.com.files.bat-1.0.tar.gz")),
        (7, Some("file-appimage")),
    ] {
        assert_eq!(family(&mut conn, row).as_deref(), kept, "row {row}");
    }
    assert_eq!(rows(&mut conn, "packages"), 7);
}

#[test]
fn rewriting_families_again_changes_nothing() {
    let mut conn = before_url_family();
    apply_migrations(&mut conn, &DbType::Core).unwrap();
    let before: Vec<_> = (1..=7).map(|row| family(&mut conn, row)).collect();

    rewrite_url_families(&mut conn).unwrap();

    let after: Vec<_> = (1..=7).map(|row| family(&mut conn, row)).collect();
    assert_eq!(before, after);
}

#[test]
fn a_failed_rewrite_leaves_the_migration_pending() {
    let mut conn = before_url_family();
    conn.batch_execute(
        "CREATE TRIGGER refuse BEFORE UPDATE OF pkg_family ON packages WHEN OLD.id = 3
         BEGIN SELECT RAISE(ABORT, 'family refused'); END;",
    )
    .unwrap();
    let before = pending(&mut conn);

    let err = apply_migrations(&mut conn, &DbType::Core).unwrap_err();

    assert!(err.to_string().contains("family refused"), "{err}");
    assert_eq!(pending(&mut conn), before);
    assert_eq!(
        family(&mut conn, 1).as_deref(),
        Some("dl.example.com.builds.beeper-4.2.892-x86_64.appimage")
    );
    assert_eq!(
        family(&mut conn, 2).as_deref(),
        Some("127.0.0.1:8244.nvim-0.11.4-x86_64.appimage")
    );
    conn.batch_execute("DROP TRIGGER refuse").unwrap();
    apply_migrations(&mut conn, &DbType::Core).unwrap();
    assert_eq!(
        family(&mut conn, 1).as_deref(),
        Some("dl.example.com.builds")
    );
}

#[test]
fn an_install_with_a_derived_portable_directory_keeps_its_family() {
    let mut conn = before_url_family();
    conn.batch_execute(
        "INSERT INTO portable_package (package_id, portable_home) VALUES (1, '');
         INSERT INTO portable_package (package_id, portable_home) VALUES (2, '/chosen/home');",
    )
    .unwrap();

    apply_migrations(&mut conn, &DbType::Core).unwrap();

    assert_eq!(
        family(&mut conn, 1).as_deref(),
        Some("dl.example.com.builds.beeper-4.2.892-x86_64.appimage")
    );
    assert_eq!(family(&mut conn, 2).as_deref(), Some("127.0.0.1:8244"));
}

#[test]
fn installs_keep_their_records_and_default_desktop_integration() {
    let mut conn = SqliteConnection::establish(":memory:").unwrap();
    while conn
        .pending_migrations(CORE_MIGRATIONS)
        .unwrap()
        .first()
        .is_some_and(|m| m.name().version() != "202612170000000000".into())
    {
        conn.run_next_migration(CORE_MIGRATIONS).unwrap();
    }
    conn.batch_execute(
        "INSERT INTO packages (id, repo_name, pkg_id, pkg_name, pkg_family, version, size,
                               installed_path, installed_date, profile, pinned, is_installed,
                               download_url)
         VALUES
         (42, 'local', NULL, 'beeper', 'dl.example.com.builds', '4.2.892', 55, '/pkg/beeper',
          '2026-12-01', 'work', 1, 1, 'https://dl.example.com/builds/beeper-4.2.892.AppImage'),
         (43, 'soarpkgs', 'bat', 'bat', 'bat', '1.0', 7, '/pkg/bat', '2026-12-02', 'default', 0,
          1, NULL);
         INSERT INTO portable_package (package_id, portable_home) VALUES (42, '/home/beeper');",
    )
    .unwrap();

    apply_migrations(&mut conn, &DbType::Core).unwrap();

    assert_eq!(pending(&mut conn), 0);
    assert_eq!(rows(&mut conn, "packages"), 2);
    assert_eq!(count(&mut conn, "desktop_integration IS NULL"), 2);
    let beeper = CoreRepository::find_by_id_with_portable(&mut conn, 42)
        .unwrap()
        .unwrap();
    assert_eq!(
        (beeper.pkg_name.as_str(), beeper.version.as_str()),
        ("beeper", "4.2.892")
    );
    assert!(beeper.pinned && beeper.is_installed);
    assert_eq!(beeper.profile, "work");
    assert_eq!(beeper.portable_home.as_deref(), Some("/home/beeper"));
    assert_eq!(beeper.desktop_integration, None);
}

#[test]
fn installs_keep_their_records_and_have_the_arch_check() {
    let mut conn = SqliteConnection::establish(":memory:").unwrap();
    while conn
        .pending_migrations(CORE_MIGRATIONS)
        .unwrap()
        .first()
        .is_some_and(|m| m.name().version() != "202612170001000000".into())
    {
        conn.run_next_migration(CORE_MIGRATIONS).unwrap();
    }
    conn.batch_execute(
        "INSERT INTO packages (id, repo_name, pkg_id, pkg_name, pkg_family, version, size,
                               installed_path, installed_date, profile, pinned, is_installed,
                               download_url)
         VALUES
         (42, 'local', NULL, 'dostoevsky', 'github.com.meroving', '1.3.0', 55, '/pkg/dostoevsky',
          '2026-12-01', 'work', 1, 1, 'https://github.com/meroving/dostoevsky.AppImage'),
         (43, 'soarpkgs', 'bat', 'bat', 'bat', '1.0', 7, '/pkg/bat', '2026-12-02', 'default', 0,
          1, NULL);
         INSERT INTO portable_package (package_id, portable_home) VALUES (42, '/home/dost');",
    )
    .unwrap();

    apply_migrations(&mut conn, &DbType::Core).unwrap();

    assert_eq!(pending(&mut conn), 0);
    assert_eq!(count(&mut conn, "arch_check IS NULL"), 2);
    let app = crate::repository::core::CoreRepository::find_by_id_with_portable(&mut conn, 42)
        .unwrap()
        .unwrap();
    assert_eq!(
        (
            app.pkg_name.as_str(),
            app.version.as_str(),
            app.profile.as_str()
        ),
        ("dostoevsky", "1.3.0", "work")
    );
    assert!(app.pinned && app.is_installed);
    assert_eq!(app.portable_home.as_deref(), Some("/home/dost"));
    assert_eq!(app.arch_check, None);
}
