use diesel::{QueryDsl as _, RunQueryDsl as _};
use soar_registry::RemotePackage;

use super::{MetadataRepository, UpdateLookup, escape_like, supersedes_unordered};
use crate::{connection::DbConnection, migration::DbType, schema::metadata::packages};

const HELD: &str = "89c99d2a9";
const OFFERED: &str = "0f3a21b";

#[test]
fn a_different_artifact_supersedes_a_version_carrying_no_order() {
    assert!(supersedes_unordered(
        (OFFERED, None),
        Some("bsum-new"),
        (HELD, None),
        Some("bsum-old")
    ));
}

#[test]
fn the_same_artifact_supersedes_nothing() {
    assert!(!supersedes_unordered(
        (OFFERED, None),
        Some("bsum-same"),
        (HELD, None),
        Some("bsum-same")
    ));
}

#[test]
fn a_version_that_can_be_ordered_is_left_to_the_version() {
    // Ordinary versions are settled by comparing them, so a rebuild
    // publishing a new checksum under the same version is not an update
    // this decides.
    assert!(!supersedes_unordered(
        ("3.5.2", None),
        Some("bsum-new"),
        ("3.5.2", None),
        Some("bsum-old")
    ));
    assert!(!supersedes_unordered(
        ("3.5.3", None),
        Some("bsum-new"),
        (HELD, None),
        Some("bsum-old")
    ));
}

#[test]
fn nothing_is_claimed_where_a_checksum_is_missing() {
    assert!(!supersedes_unordered(
        (OFFERED, None),
        None,
        (HELD, None),
        Some("bsum-old")
    ));
    assert!(!supersedes_unordered(
        (OFFERED, None),
        Some("bsum-new"),
        (HELD, None),
        None
    ));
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

fn update_from(
    catalog: &[(Option<&str>, Option<&str>, &str)],
    family: Option<&str>,
    id: Option<&str>,
) -> Option<String> {
    let entries: Vec<_> = catalog
        .iter()
        .map(|(family, id, version)| {
            serde_json::json!({
                "pkg_name": "tool", "pkg_family": family, "pkg_id": id, "version": version,
                "description": "fixture", "download_url": "https://example.invalid/tool"
            })
        })
        .collect();
    let mut db = db_with(&serde_json::to_string(&entries).unwrap());
    MetadataRepository::find_newer_version(db.conn(), "tool", id, family, "1", None)
        .unwrap()
        .map(|p| p.version)
}

#[test]
fn an_ambiguous_legacy_install_is_not_reported_as_current() {
    let mut db = db_with(
        r#"[
            {"pkg_name":"tool","pkg_family":"a","version":"2","description":"a","download_url":"https://example.invalid/a"},
            {"pkg_name":"tool","pkg_family":"b","version":"3","description":"b","download_url":"https://example.invalid/b"}
        ]"#,
    );
    let mut lookup = |name, family, version| {
        MetadataRepository::check_for_update(db.conn(), name, Some("legacy"), family, version, None)
            .unwrap()
    };
    assert!(matches!(
        lookup("tool", None, "1"),
        UpdateLookup::IdentityConflict
    ));
    assert!(matches!(lookup("gone", None, "1"), UpdateLookup::NoUpdate));
    assert!(matches!(
        lookup("tool", Some("a"), "2"),
        UpdateLookup::NoUpdate
    ));
    assert!(matches!(
        lookup("tool", Some("b"), "1"),
        UpdateLookup::Newer(package) if package.version == "3"
    ));
}

#[test]
fn an_update_never_crosses_a_published_family_or_id() {
    let b = Some("b");
    let old = Some("old");
    let other_family = (Some("a"), old, "9");
    let other_id = (b, Some("different"), "10");
    assert_eq!(update_from(&[other_family], b, old), None);
    assert_eq!(update_from(&[other_id], b, old), None);
    assert_eq!(update_from(&[other_family, other_id], b, old), None);
    assert_eq!(update_from(&[other_family, (None, old, "3")], b, old), None);
    assert_eq!(update_from(&[other_id, (b, None, "3")], b, old), None);
}

#[test]
fn identity_is_chosen_before_version_ordering() {
    let b = Some("b");
    let c = Some("c");
    let id = Some("legacy");
    let variants = [(c, Some("other"), "10"), (Some("B"), Some("LEGACY"), "2")];
    assert_eq!(update_from(&variants, b, id).as_deref(), Some("2"));
    assert_eq!(update_from(&[(b, id, "1"), (c, id, "3")], b, id), None);
    assert_eq!(
        update_from(&[(None, None, "2"), (c, id, "10")], None, None).as_deref(),
        Some("2")
    );
}

#[test]
fn dropped_identifiers_need_one_unambiguous_identity_across_versions() {
    let b = Some("b");
    let c = Some("c");
    let id = Some("old");
    let many = [(b, None, "1"), (c, None, "4")];
    assert_eq!(update_from(&many, None, id), None);
    assert_eq!(
        update_from(&[(b, Some("other"), "2"), (b, id, "3")], b, None),
        None
    );
    assert_eq!(
        update_from(&[(None, None, "10"), (None, None, "9")], b, id).as_deref(),
        Some("10")
    );
    assert_eq!(update_from(&many, c, id).as_deref(), Some("4"));
    assert_eq!(
        update_from(&[(None, id, "2"), (None, Some("other"), "9")], b, id).as_deref(),
        Some("2")
    );
}

#[test]
fn exact_search_matches_the_whole_name_only() {
    let mut db = db_with(&format!(
        "[{},{},{}]",
        entry("bat", ""),
        entry("libation", ""),
        entry("Bat", "")
    ));
    let names = |found: Vec<crate::models::metadata::Package>| {
        let mut names: Vec<_> = found.into_iter().map(|p| p.pkg_name).collect();
        names.sort();
        names
    };

    let conn = db.conn();
    assert_eq!(
        names(MetadataRepository::search_exact(conn, "bat", false).unwrap()),
        ["Bat", "bat"]
    );
    assert_eq!(
        names(MetadataRepository::search_exact(conn, "bat", true).unwrap()),
        ["bat"]
    );
    assert!(
        MetadataRepository::search_exact(conn, "ba_", false)
            .unwrap()
            .is_empty()
    );
}

#[test]
fn case_sensitive_search_matches_case() {
    let mut db = db_with(&format!(
        "[{},{}]",
        entry("ripgrep", ""),
        entry("RipGrep", "")
    ));
    let names = |found: Vec<crate::models::metadata::Package>| {
        let mut names: Vec<_> = found.into_iter().map(|p| p.pkg_name).collect();
        names.sort();
        names
    };

    let conn = db.conn();
    assert!(
        MetadataRepository::search_case_sensitive(conn, "RIPGREP", None)
            .unwrap()
            .is_empty()
    );
    assert_eq!(
        names(MetadataRepository::search_case_sensitive(conn, "pGr", None).unwrap()),
        ["RipGrep"]
    );
    assert_eq!(
        names(MetadataRepository::search_case_sensitive(conn, "grep", None).unwrap()),
        ["ripgrep"]
    );
}

#[test]
fn case_sensitive_search_has_no_wildcards() {
    let mut db = db_with(&format!(
        "[{},{},{}]",
        entry("a_c", ""),
        entry("abc", ""),
        entry("a[b]*?%", "")
    ));
    let conn = db.conn();
    for (term, expected) in [
        ("a_c", "a_c"),
        ("[b]", "a[b]*?%"),
        ("*?", "a[b]*?%"),
        ("%", "a[b]*?%"),
    ] {
        let found: Vec<_> = MetadataRepository::search_case_sensitive(conn, term, None)
            .unwrap()
            .into_iter()
            .map(|p| p.pkg_name)
            .collect();
        assert_eq!(found, [expected], "{term}");
    }
}

const OCTOBER: &str = "2026-10-22T17:17:34Z";
const NOVEMBER: &str = "2026-11-22T18:51:17Z";
const DECEMBER: &str = "2026-12-02T07:45:22Z";

#[test]
fn an_older_dated_build_does_not_supersede_a_newer_one() {
    assert!(!supersedes_unordered(
        (OFFERED, Some(OCTOBER)),
        Some("bsum-new"),
        (HELD, Some(DECEMBER)),
        Some("bsum-old")
    ));
    assert!(supersedes_unordered(
        (OFFERED, Some(DECEMBER)),
        Some("bsum-new"),
        (HELD, Some(OCTOBER)),
        Some("bsum-old")
    ));
}

fn hash_update(catalog: &[(&str, Option<&str>)], installed: &str) -> Option<String> {
    let entries: Vec<_> = catalog
        .iter()
        .map(|(version, date)| {
            serde_json::json!({
                "pkg_name": "basiliskii", "version": version, "date": date,
                "bsum": format!("bsum-{version}"), "description": "fixture",
                "download_url": "https://example.invalid/basiliskii"
            })
        })
        .collect();
    let mut db = db_with(&serde_json::to_string(&entries).unwrap());
    let checksum = format!("bsum-{installed}");
    MetadataRepository::find_newer_version(
        db.conn(),
        "basiliskii",
        None,
        None,
        installed,
        Some(&checksum),
    )
    .unwrap()
    .map(|p| p.version)
}

#[test]
fn the_latest_dated_commit_hash_is_the_update() {
    let catalog = [
        ("0407cbd51", Some(NOVEMBER)),
        ("639a8dfb4", Some(DECEMBER)),
        ("f532be3d3", Some(OCTOBER)),
    ];
    assert_eq!(
        hash_update(&catalog, "f532be3d3").as_deref(),
        Some("639a8dfb4")
    );
    assert_eq!(hash_update(&catalog, "639a8dfb4"), None);
}

#[test]
fn undated_commit_hashes_still_follow_a_changed_checksum() {
    let catalog = [("0407cbd51", None), ("639a8dfb4", None)];
    assert_eq!(
        hash_update(&catalog, "639a8dfb4").as_deref(),
        Some("0407cbd51")
    );
}

#[test]
fn an_undated_commit_hash_is_not_an_update_to_a_dated_one() {
    let catalog = [
        ("0407cbd51", None),
        ("639a8dfb4", Some(DECEMBER)),
        ("f532be3d3", Some(OCTOBER)),
    ];
    assert_eq!(hash_update(&catalog, "639a8dfb4"), None);
}

#[test]
fn an_undated_candidate_does_not_hide_the_latest_dated_one() {
    let catalog = [
        ("0f3a21b", Some(DECEMBER)),
        ("0407cbd51", None),
        ("f532be3d3", Some(NOVEMBER)),
        ("89c99d2a9", Some(OCTOBER)),
    ];
    assert_eq!(
        hash_update(&catalog, "89c99d2a9").as_deref(),
        Some("0f3a21b")
    );
}

#[test]
fn the_installed_build_is_dated_by_its_row_in_any_case() {
    let catalog = [("639a8dfb4", Some(DECEMBER)), ("f532be3d3", Some(OCTOBER))];
    let entries: Vec<_> = catalog
        .iter()
        .map(|(version, date)| {
            serde_json::json!({
                "pkg_name": "basiliskii", "version": version, "date": date,
                "bsum": format!("bsum-{version}"), "description": "fixture",
                "download_url": "https://example.invalid/basiliskii"
            })
        })
        .collect();
    let mut db = db_with(&serde_json::to_string(&entries).unwrap());
    let newer = MetadataRepository::find_newer_version(
        db.conn(),
        "basiliskii",
        None,
        None,
        "639A8DFB4",
        Some("bsum-639a8dfb4"),
    )
    .unwrap();
    assert!(newer.is_none());
}
