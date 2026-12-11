use diesel::{QueryDsl as _, RunQueryDsl as _};
use soar_registry::RemotePackage;

use super::{MetadataRepository, escape_like, supersedes_unordered};
use crate::{connection::DbConnection, migration::DbType, schema::metadata::packages};

const HELD: &str = "89c99d2a9";
const OFFERED: &str = "0f3a21b";

#[test]
fn a_different_artifact_supersedes_a_version_carrying_no_order() {
    assert!(supersedes_unordered(
        OFFERED,
        Some("bsum-new"),
        HELD,
        Some("bsum-old")
    ));
}

#[test]
fn the_same_artifact_supersedes_nothing() {
    assert!(!supersedes_unordered(
        OFFERED,
        Some("bsum-same"),
        HELD,
        Some("bsum-same")
    ));
}

#[test]
fn a_version_that_can_be_ordered_is_left_to_the_version() {
    // Ordinary versions are settled by comparing them, so a rebuild
    // publishing a new checksum under the same version is not an update
    // this decides.
    assert!(!supersedes_unordered(
        "3.5.2",
        Some("bsum-new"),
        "3.5.2",
        Some("bsum-old")
    ));
    assert!(!supersedes_unordered(
        "3.5.3",
        Some("bsum-new"),
        HELD,
        Some("bsum-old")
    ));
}

#[test]
fn nothing_is_claimed_where_a_checksum_is_missing() {
    assert!(!supersedes_unordered(OFFERED, None, HELD, Some("bsum-old")));
    assert!(!supersedes_unordered(OFFERED, Some("bsum-new"), HELD, None));
}

fn db_with(entries: &str) -> DbConnection {
    let packages: Vec<RemotePackage> = serde_json::from_str(entries).unwrap();
    let mut db = DbConnection::open(":memory:", DbType::Metadata).unwrap();
    MetadataRepository::import_packages(db.conn(), &packages, "repo").unwrap();
    db
}

fn entry(name: &str, extra: &str) -> String {
    format!(
        r#"{{"pkg_id":"{name}.org","pkg_name":"{name}","version":"1",
               "download_url":"https://example.com/{name}","description":"x"{extra}}}"#
    )
}

#[test]
fn the_largest_storable_size_is_kept() {
    let max = i64::MAX;
    let mut db = db_with(&format!(
        "[{}]",
        entry("big", &format!(r#","size_raw":{max}"#))
    ));
    let size: Option<i64> = packages::table
        .select(packages::size)
        .first(db.conn())
        .unwrap();
    assert_eq!(size, Some(i64::MAX));
}

#[test]
fn maintainers_link_regardless_of_package_ids() {
    let mut db = db_with(&format!(
        "[{}]",
        entry(
            "solo",
            r#","maintainers":["Alice (alice@example.com)","Bob (bob@example.com)"]"#
        )
    ));
    let id: i32 = packages::table
        .select(packages::id)
        .first(db.conn())
        .unwrap();
    let mut names: Vec<_> = MetadataRepository::get_maintainers(db.conn(), id)
        .unwrap()
        .into_iter()
        .map(|m| m.name)
        .collect();
    names.sort();
    assert_eq!(names, ["Alice", "Bob"]);

    MetadataRepository::delete_all(db.conn()).unwrap();
}

#[test]
fn like_escaping_covers_the_escape_character() {
    assert_eq!(escape_like(r"a\b%c_d"), r"a\\b\%c\_d");
}

#[test]
fn a_size_beyond_i64_is_stored_as_unknown() {
    let max = u64::MAX;
    let mut db = db_with(&format!(
        "[{}]",
        entry(
            "big",
            &format!(r#","size_raw":{max},"ghcr_size_raw":{max}"#)
        )
    ));
    let (size, ghcr_size): (Option<i64>, Option<i64>) = packages::table
        .select((packages::size, packages::ghcr_size))
        .first(db.conn())
        .unwrap();
    assert_eq!((size, ghcr_size), (None, None));
}

#[test]
fn search_wildcards_are_matched_literally() {
    let mut db = db_with(&format!("[{},{}]", entry("a_c", ""), entry("abc", "")));
    let names = |found: Vec<crate::models::metadata::Package>| {
        found.into_iter().map(|p| p.pkg_name).collect::<Vec<_>>()
    };

    let conn = db.conn();
    assert_eq!(
        names(MetadataRepository::search(conn, "a_c", None).unwrap()),
        ["a_c"]
    );
    assert_eq!(
        names(MetadataRepository::search_case_sensitive(conn, "a_c", None).unwrap()),
        ["a_c"]
    );
    assert_eq!(MetadataRepository::count_search(conn, "a_c").unwrap(), 1);
    assert!(
        MetadataRepository::search(conn, "%", None)
            .unwrap()
            .is_empty()
    );
}
