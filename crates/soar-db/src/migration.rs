// `QueryableByName` expands to `Type { field: field }`, which clippy
// reports against the field it was generated from.
#![allow(clippy::redundant_field_names)]

use std::error::Error;

use diesel::{
    Connection, QueryResult, QueryableByName, RunQueryDsl, SqliteConnection, sql_query,
    sql_types::Integer,
};
use diesel_migrations::{EmbeddedMigrations, MigrationHarness, embed_migrations};
use tracing::trace;

pub const CORE_MIGRATIONS: EmbeddedMigrations = embed_migrations!("migrations/core");
pub const METADATA_MIGRATIONS: EmbeddedMigrations = embed_migrations!("migrations/metadata");

#[derive(Clone, Copy, Debug)]
pub enum DbType {
    Core,
    Metadata,
}

fn get_migrations(db_type: &DbType) -> EmbeddedMigrations {
    match db_type {
        DbType::Core => CORE_MIGRATIONS,
        DbType::Metadata => METADATA_MIGRATIONS,
    }
}

/// Whether `conn` has migrations still to run.
///
/// A check that cannot complete counts as pending, so a caller falls back to
/// migrating rather than reading a schema it does not know.
pub(crate) fn has_pending(conn: &mut SqliteConnection, db_type: &DbType) -> bool {
    conn.has_pending_migration(get_migrations(db_type))
        .unwrap_or(true)
}

/// The date prefix of the migrations that create the schema soar had before it
/// used Diesel. A database from then already holds those tables.
const PRE_DIESEL_BASELINE: &str = "20251019";

pub fn apply_migrations(
    conn: &mut SqliteConnection,
    db_type: &DbType,
) -> Result<(), Box<dyn Error + Send + Sync + 'static>> {
    loop {
        match conn.run_pending_migrations(get_migrations(db_type)) {
            Ok(_) => return Ok(()),
            Err(e) if e.to_string().contains("already exists") => {
                if !mark_baseline_applied(conn, db_type)? {
                    return Err(e);
                }
            }
            Err(e) => return Err(e),
        }
    }
}

/// Records the first pending migration as applied if it is one of the
/// baseline migrations, whose tables a pre-Diesel database already has.
///
/// Any later migration that fails is reported instead, since recording it
/// would skip a schema change that never happened.
fn mark_baseline_applied(
    conn: &mut SqliteConnection,
    db_type: &DbType,
) -> Result<bool, Box<dyn Error + Send + Sync + 'static>> {
    let pending = conn.pending_migrations(get_migrations(db_type))?;
    let Some(first) = pending.first() else {
        return Ok(false);
    };
    let version = first.name().version().to_string();
    if !version.starts_with(PRE_DIESEL_BASELINE) {
        return Ok(false);
    }
    sql_query("INSERT INTO __diesel_schema_migrations (version) VALUES (?1)")
        .bind::<diesel::sql_types::Text, _>(version)
        .execute(conn)?;

    Ok(true)
}

/// The JSON columns of a published metadata database.
const METADATA_JSON_COLUMNS: [&str; 8] = [
    "licenses",
    "homepages",
    "notes",
    "source_urls",
    "categories",
    "provides",
    "snapshots",
    "replaces",
];

/// The table soar writes into a metadata database once its JSON columns hold
/// JSONB, so the conversion runs once per fetched database instead of on every
/// open.
///
/// `user_version` is where a mark like this would otherwise go, but a published
/// database is generated elsewhere and that field belongs to whoever generated
/// it: writing to it would overwrite whatever it meant to them, and a value
/// that happened to match would leave text JSON in place with nothing to say
/// so. A table of soar's own can mean only what soar means by it.
const JSONB_MARKER_TABLE: &str = "soar_jsonb_converted";

#[derive(QueryableByName)]
struct Count {
    #[diesel(sql_type = Integer)]
    n: i32,
}

/// Whether this database has already had its JSON columns converted.
///
/// Read from `sqlite_master`, which answers without writing anything, so a
/// database this process cannot write is still one it can open.
fn holds_jsonb(conn: &mut SqliteConnection) -> QueryResult<bool> {
    let found = sql_query(format!(
        "SELECT count(*) AS n FROM sqlite_master WHERE type = 'table' AND name = '{JSONB_MARKER_TABLE}'"
    ))
    .get_result::<Count>(conn)?;

    Ok(found.n > 0)
}

/// Whether a column still holds JSON as text rather than JSONB.
///
/// `json_valid` with flag 8 answers "is this definitely JSONB", and with flag 1
/// "is this text that parses as JSON", which a blob holding text JSON also
/// satisfies. The first byte cannot tell the two apart: `5B` and `7B` open a
/// text array and object, but are equally the header of a JSONB array with a 5
/// or 7 byte payload, so `["htop"]` re-encoded as JSONB still looks unconverted
/// to that test. Anything that is neither is left alone, since `jsonb()` would
/// only fail on it.
fn is_text_json(column: &str) -> String {
    format!("{column} IS NOT NULL AND json_valid({column}, 1) AND NOT json_valid({column}, 8)")
}

/// Convert a metadata database's text JSON columns to JSONB binary format.
///
/// Published metadata is generated elsewhere and an older generator stores JSON
/// as text, which the queries here cannot read. Only this path still needs the
/// conversion: the core database has been written as JSONB for several releases.
///
/// The database records that it has been converted, so one opened again is a
/// single read of `sqlite_master` away from being left alone.
///
/// Every column and the mark itself land together, so a pass that fails partway
/// leaves the database as it was rather than converted in part, and the mark can
/// never outlast the conversion it stands for.
pub fn migrate_metadata_json_to_jsonb(
    conn: &mut SqliteConnection,
) -> Result<usize, Box<dyn Error + Send + Sync + 'static>> {
    if holds_jsonb(conn)? {
        trace!("metadata JSON columns already hold JSONB");
        return Ok(0);
    }

    let total = conn.transaction(|conn| {
        let mut total = 0;
        for column in METADATA_JSON_COLUMNS {
            trace!(column, "converting JSON column to JSONB");
            let query = format!(
                "UPDATE packages SET {column} = jsonb({column}) WHERE {}",
                is_text_json(column)
            );
            total += sql_query(&query).execute(conn)?;
        }

        sql_query(format!(
            "CREATE TABLE IF NOT EXISTS {JSONB_MARKER_TABLE} (converted_at TEXT NOT NULL)"
        ))
        .execute(conn)?;
        sql_query(format!(
            "INSERT INTO {JSONB_MARKER_TABLE} (converted_at) VALUES (datetime('now'))"
        ))
        .execute(conn)?;

        QueryResult::Ok(total)
    })?;

    Ok(total)
}

#[cfg(test)]
#[path = "migration_tests.rs"]
mod tests;
