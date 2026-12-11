use diesel::{QueryResult, QueryableByName, sql_types::Integer};
use diesel_migrations::MigrationHarness;

use super::*;
use crate::migration::{CORE_MIGRATIONS, METADATA_MIGRATIONS};

#[derive(QueryableByName)]
struct Count {
    #[diesel(sql_type = Integer)]
    n: i32,
}

fn portable_rows(conn: &mut SqliteConnection) -> i32 {
    sql_query("SELECT count(*) AS n FROM portable_package")
        .get_result::<Count>(conn)
        .unwrap()
        .n
}

fn add_package(conn: &mut SqliteConnection, id: i32, old_schema: bool) {
    // The old schema requires a `pkg_id`.
    let (columns, values) = if old_schema {
        (", pkg_id", ", 'x'")
    } else {
        ("", "")
    };
    sql_query(format!(
        "INSERT INTO packages (id, repo_name, pkg_name, version, size, installed_path, \
             installed_date, profile{columns}) VALUES ({id}, 'r', 'p', '1', 0, '/p', 'd', \
             'default'{values})"
    ))
    .execute(conn)
    .unwrap();
}

fn add_portable(conn: &mut SqliteConnection, package_id: i32) -> QueryResult<usize> {
    sql_query(format!(
        "INSERT INTO portable_package (package_id, portable_home) VALUES ({package_id}, '/h')"
    ))
    .execute(conn)
}

#[test]
fn core_foreign_keys_are_enforced() {
    let mut db = DbConnection::open(":memory:", DbType::Core).unwrap();
    let conn = db.conn();
    add_package(conn, 1, false);
    add_portable(conn, 1).unwrap();

    assert!(add_portable(conn, 99).is_err(), "row for a missing package");

    sql_query("DELETE FROM packages WHERE id = 1")
        .execute(conn)
        .unwrap();
    assert_eq!(portable_rows(conn), 0, "portable row outlived its package");
}

#[test]
fn upgrading_keeps_portable_settings() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("soar.db");
    {
        // The schema as it stood before `packages` was rebuilt.
        let mut conn = SqliteConnection::establish(path.to_str().unwrap()).unwrap();
        for _ in 0..3 {
            conn.run_next_migration(CORE_MIGRATIONS).unwrap();
        }
        add_package(&mut conn, 1, true);
        add_portable(&mut conn, 1).unwrap();
    }

    let mut db = DbConnection::open(&path, DbType::Core).unwrap();
    assert_eq!(
        portable_rows(db.conn()),
        1,
        "upgrading lost the package's portable settings"
    );
}

#[test]
fn upgrading_metadata_keeps_maintainer_links() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("repo.db");
    {
        let mut conn = SqliteConnection::establish(path.to_str().unwrap()).unwrap();
        for _ in 0..5 {
            conn.run_next_migration(METADATA_MIGRATIONS).unwrap();
        }
        for statement in [
            "INSERT INTO packages (id, pkg_name, version, download_url) \
                 VALUES (1, 'p', '1', 'https://x')",
            "INSERT INTO maintainers (id, contact, name) VALUES (1, 'a@x', 'A')",
            "INSERT INTO package_maintainers (maintainer_id, package_id) VALUES (1, 1)",
        ] {
            sql_query(statement).execute(&mut conn).unwrap();
        }
    }

    let mut db = DbConnection::open(&path, DbType::Metadata).unwrap();
    let conn = db.conn();
    let links = sql_query("SELECT count(*) AS n FROM package_maintainers")
        .get_result::<Count>(conn)
        .unwrap();
    assert_eq!(links.n, 1, "upgrading lost a maintainer link");
    let to_maintainers = sql_query(
        "SELECT count(*) AS n FROM pragma_foreign_key_list('package_maintainers') \
             WHERE \"from\" = 'maintainer_id' AND \"table\" = 'maintainers'",
    )
    .get_result::<Count>(conn)
    .unwrap();
    assert_eq!(to_maintainers.n, 1);
}

#[test]
fn upgrading_metadata_drops_build_fields_and_keeps_packages() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("repo.db");
    {
        // The schema as it stood before the build fields were dropped.
        let mut conn = SqliteConnection::establish(path.to_str().unwrap()).unwrap();
        for _ in 0..5 {
            conn.run_next_migration(METADATA_MIGRATIONS).unwrap();
        }
        sql_query(
            "INSERT INTO packages (pkg_name, version, download_url, build_log) \
                 VALUES ('p', '1', 'https://x', 'https://log')",
        )
        .execute(&mut conn)
        .unwrap();
    }

    let mut db = DbConnection::open(&path, DbType::Metadata).unwrap();
    let conn = db.conn();
    let packages = sql_query("SELECT count(*) AS n FROM packages")
        .get_result::<Count>(conn)
        .unwrap();
    assert_eq!(packages.n, 1, "upgrading lost a package");
    let build_columns = sql_query(
        "SELECT count(*) AS n FROM pragma_table_info('packages') \
             WHERE name IN ('build_script', 'build_log')",
    )
    .get_result::<Count>(conn)
    .unwrap();
    assert_eq!(build_columns.n, 0);
}

#[test]
fn readonly_opens_a_path_with_uri_characters() {
    let dir = tempfile::tempdir().unwrap();
    let sub = dir.path().join("a?b#c%d");
    std::fs::create_dir(&sub).unwrap();
    let path = sub.join("soar.db");
    drop(DbConnection::open(&path, DbType::Core).unwrap());

    let mut db = DbConnection::open_readonly(&path).unwrap();
    let tables = sql_query(
        "SELECT count(*) AS n FROM sqlite_master WHERE type = 'table' AND name = 'packages'",
    )
    .get_result::<Count>(db.conn())
    .unwrap();
    assert_eq!(tables.n, 1);
}

/// A read-only WAL core database one migration behind this soar, holding
/// one package.
fn database_one_migration_behind(path: &Path) {
    let mut conn = SqliteConnection::establish(&path.to_string_lossy()).unwrap();
    prepare(&mut conn).unwrap();
    while conn.pending_migrations(CORE_MIGRATIONS).unwrap().len() > 1 {
        conn.run_next_migration(CORE_MIGRATIONS).unwrap();
    }
    add_package(&mut conn, 1, false);
    drop(conn);
    let mut perms = fs::metadata(path).unwrap().permissions();
    perms.set_readonly(true);
    fs::set_permissions(path, perms).unwrap();
}

#[test]
fn readonly_reads_an_older_schema_through_a_migrated_copy() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("soar.db");
    database_one_migration_behind(&path);
    let before = fs::read(&path).unwrap();

    let mut db = DbConnection::open_readonly_migrated(&path, DbType::Core).unwrap();

    assert!(!has_pending(db.conn(), &DbType::Core));
    let rows = sql_query("SELECT count(*) AS n FROM packages")
        .get_result::<Count>(db.conn())
        .unwrap();
    assert_eq!(rows.n, 1);
    assert_eq!(fs::read(&path).unwrap(), before, "the file was written");
}

#[test]
fn readonly_sees_a_current_schema_as_current() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("soar.db");
    drop(DbConnection::open(&path, DbType::Core).unwrap());

    let mut db = DbConnection::open_readonly(&path).unwrap();

    assert!(!has_pending(db.conn(), &DbType::Core));
}
