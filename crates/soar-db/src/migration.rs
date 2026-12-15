// `QueryableByName` expands to `Type { field: field }`, which clippy
// reports against the field it was generated from.
#![allow(clippy::redundant_field_names)]

use std::error::Error;

use diesel::{
    BoolExpressionMethods, Connection, ExpressionMethods, QueryDsl, QueryResult, QueryableByName,
    RunQueryDsl, SqliteConnection, sql_query, sql_types::Integer,
};
use diesel_migrations::{EmbeddedMigrations, MigrationHarness, embed_migrations};
use soar_utils::url::url_family;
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

/// The core migration that replaces `packages` to make `pkg_id` nullable.
const PACKAGE_REBUILD: &str = "202607280000000000";

/// The core migration after which the family of a URL install holds neither
/// its filename nor its release. [`rewrite_url_families`] updates the rows.
const URL_FAMILY: &str = "202612150000000000";

/// Apply outstanding migrations, including on a copy of a read-only database.
pub fn apply_migrations(
    conn: &mut SqliteConnection,
    db_type: &DbType,
) -> Result<(), Box<dyn Error + Send + Sync + 'static>> {
    if matches!(db_type, DbType::Core) {
        let pending = conn.pending_migrations(CORE_MIGRATIONS)?;
        if pending.is_empty() {
            return Ok(());
        }
        let is_pending =
            |version: &str| pending.iter().any(|m| m.name().version() == version.into());
        let refamily = is_pending(URL_FAMILY);
        if is_pending(PACKAGE_REBUILD) {
            return upgrade_through_rebuild(conn, refamily);
        }
        if refamily {
            return conn.immediate_transaction(|conn| {
                run_pending(conn, db_type)?;
                rewrite_url_families(conn)?;
                Ok(())
            });
        }
    }
    run_pending(conn, db_type)
}

/// The rebuild opts out of Diesel's transaction because SQLite only changes
/// foreign-key enforcement outside a transaction. Disable it here instead:
/// otherwise dropping `packages` cascades into `portable_package`. The outer
/// transaction covers both the rebuild and Diesel's migration record.
fn upgrade_through_rebuild(
    conn: &mut SqliteConnection,
    refamily: bool,
) -> Result<(), Box<dyn Error + Send + Sync + 'static>> {
    let enabled = sql_query("SELECT foreign_keys AS n FROM pragma_foreign_keys")
        .get_result::<Count>(conn)?
        .n
        != 0;
    sql_query("PRAGMA foreign_keys = OFF").execute(conn)?;
    let result = conn.immediate_transaction(|conn| {
        let staged = sql_query(
            "SELECT count(*) AS n FROM sqlite_schema
             WHERE type = 'table' AND name = 'packages_new' COLLATE NOCASE",
        )
        .get_result::<Count>(conn)?;
        if staged.n != 0 {
            return Err(
                "packages_new already exists, possibly from an interrupted upgrade. \
                        Back up the installed database before recovery. Do not drop this table."
                    .into(),
            );
        }
        // Check pending versions again under the write lock. Another process
        // may have finished upgrading while this one waited.
        run_pending(conn, &DbType::Core)?;
        if refamily {
            rewrite_url_families(conn)?;
        }
        Ok(())
    });
    if enabled {
        sql_query("PRAGMA foreign_keys = ON").execute(conn)?;
    }
    result
}

fn run_pending(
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

/// Gives each URL install the family that [`url_family`] derives from its
/// download URL.
///
/// Only a family that the old rule derived is rewritten, so a family that
/// came from anywhere else stays. An install with a portable directory named
/// after its family keeps the family too. A second pass changes nothing, which matters
/// when another process upgraded the database first.
fn rewrite_url_families(conn: &mut SqliteConnection) -> QueryResult<()> {
    use crate::schema::core::{packages::dsl::*, portable_package as portable};

    // An empty portable path stands for a directory named after the family,
    // so a new family would leave the settings kept there behind.
    let derived: Vec<i32> = portable::table
        .filter(
            portable::portable_path
                .eq("")
                .or(portable::portable_home.eq(""))
                .or(portable::portable_config.eq(""))
                .or(portable::portable_share.eq(""))
                .or(portable::portable_cache.eq("")),
        )
        .select(portable::package_id)
        .load(conn)?;
    let rows: Vec<(i32, Option<String>, Option<String>, String)> = packages
        .filter(repo_name.eq("local"))
        .order(id.asc())
        .select((id, pkg_family, download_url, version))
        .load(conn)?;
    for (row, family, url, row_version) in rows {
        let (Some(family), Some(url)) = (family, url) else {
            continue;
        };
        if derived.contains(&row) {
            continue;
        }
        if !legacy_url_family(&url).is_some_and(|old| old.eq_ignore_ascii_case(&family)) {
            continue;
        }
        if let Some(new) = url_family(&url, &row_version)
            && new != family
        {
            diesel::update(packages.filter(id.eq(row)))
                .set(pkg_family.eq(new))
                .execute(conn)?;
        }
    }
    Ok(())
}

/// The family that soar derived from a URL before [`URL_FAMILY`]: the host
/// and the first two segments of the path, filename included.
fn legacy_url_family(url: &str) -> Option<String> {
    let url = url.trim().to_lowercase();
    let rest = url
        .strip_prefix("https://")
        .or_else(|| url.strip_prefix("http://"))?;
    let (host, path) = rest.split_once('/')?;
    let parts: Vec<&str> = path.split('/').filter(|s| !s.is_empty()).take(2).collect();
    match parts.as_slice() {
        [] => None,
        parts => Some(format!("{host}.{}", parts.join("."))),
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
