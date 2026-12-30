use super::*;

#[test]
fn numeric_segments_beat_string_order() {
    assert_eq!(compare_versions("10.4.2", "9.0.0"), Ordering::Greater);
    assert_eq!(compare_versions("1.10.0", "1.9.0"), Ordering::Greater);
    assert_eq!(compare_versions("1.06", "1.05"), Ordering::Greater);
}

#[test]
fn rebuild_revision_is_newer_not_older() {
    // semver would call these prereleases and rank them below 1.14.0
    assert_eq!(compare_versions("1.14.0-1", "1.14.0"), Ordering::Greater);
    assert_eq!(compare_versions("2.0.19-4", "2.0.19-3"), Ordering::Greater);
    assert_eq!(compare_versions("0.2.4-4", "0.2.4-3"), Ordering::Greater);
}

#[test]
fn a_lettered_revision_is_a_rebuild_like_a_bare_one() {
    assert_eq!(compare_versions("1.0.3-r6", "1.0.3"), Ordering::Greater);
    assert_eq!(compare_versions("1.0.3-r7", "1.0.3-r6"), Ordering::Greater);
    assert_eq!(compare_versions("1.0.3-r6", "1.0.3-6"), Ordering::Equal);
    // A rebuild of a release still ranks below the next release.
    assert_eq!(compare_versions("1.0.3-r6", "1.0.4"), Ordering::Less);
}

#[test]
fn a_release_candidate_is_not_a_revision() {
    // `rc` is not `r` followed by digits, so it stays a prerelease.
    assert_eq!(compare_versions("1.2.0-rc1", "1.2.0"), Ordering::Less);
    assert_eq!(
        compare_versions("1.2.0-rc2", "1.2.0-rc1"),
        Ordering::Greater
    );
}

#[test]
fn a_leading_v_is_not_part_of_the_version() {
    assert_eq!(compare_versions("v1.2.3", "1.2.3"), Ordering::Equal);
    assert_eq!(compare_versions("v2.0.0", "1.0.0"), Ordering::Greater);
    assert_eq!(compare_versions("1.0.0", "v2.0.0"), Ordering::Less);
    assert_eq!(compare_versions("v1.0.3-r6", "1.0.3"), Ordering::Greater);
    assert_eq!(compare_versions("V1.2.3", "v1.2.3"), Ordering::Equal);
    // A version that merely starts with a letter keeps it.
    assert_eq!(compare_versions("vim", "vim"), Ordering::Equal);
}

#[test]
fn dates_order_naturally() {
    assert_eq!(
        compare_versions("2026.05.24", "2026.05.23"),
        Ordering::Greater
    );
    assert_eq!(
        compare_versions("2026.05.24.1.dda726e-1", "2026.05.23.1.aaa111b-1"),
        Ordering::Greater
    );
}

#[test]
fn dates_compare_whatever_separates_them() {
    // hyphen-separated, the ISO form
    assert_eq!(
        compare_versions("2026-04-12", "2026-04-11"),
        Ordering::Greater
    );
    assert_eq!(
        compare_versions("2026-05-01", "2026-04-30"),
        Ordering::Greater
    );
    assert_eq!(
        compare_versions("2027-01-01", "2026-12-31"),
        Ordering::Greater
    );
    // leading zeros are numeric, not text
    assert_eq!(compare_versions("2026-04-09", "2026-04-10"), Ordering::Less);
    // the separator itself carries no meaning
    assert_eq!(
        compare_versions("2026-04-12", "2026.04.12"),
        Ordering::Equal
    );
    assert_eq!(
        compare_versions("2026-04-12-2", "2026-04-12"),
        Ordering::Greater
    );
}

#[test]
fn equal_versions_compare_equal() {
    assert_eq!(compare_versions("1.2.3", "1.2.3"), Ordering::Equal);
    assert_eq!(compare_versions("89c99d2a9", "89c99d2a9"), Ordering::Equal);
}

#[test]
fn commit_hashes_have_no_meaningful_order() {
    // Neither supersedes the other, so neither can drive an upgrade.
    assert_eq!(compare_versions("89c99d2a9", "0f3a21b"), Ordering::Equal);
    assert_eq!(compare_versions("0f3a21b", "89c99d2a9"), Ordering::Equal);
    assert!(!is_newer("89c99d2a9", "0f3a21b"));
    assert!(!is_newer("0f3a21b", "89c99d2a9"));
}

#[test]
fn hashes_rank_below_ordinary_versions() {
    // Sorting a mixed list needs a total order. Comparing each hash
    // segment-wise against the tag would put one above it and one below,
    // while the two stay equal to each other.
    assert_eq!(compare_versions("0f3a21b", "5.0"), Ordering::Less);
    assert_eq!(compare_versions("89c99d2a9", "5.0"), Ordering::Less);
    assert_eq!(compare_versions("5.0", "89c99d2a9"), Ordering::Greater);

    let mut versions = ["89c99d2a9", "5.0", "0f3a21b", "4.9"];
    versions.sort_by(|a, b| compare_versions(b, a));
    assert_eq!(&versions[..2], &["5.0", "4.9"]);
}

#[test]
fn digit_runs_are_versions_not_hashes() {
    // a date-like version must keep comparing normally
    assert_eq!(compare_versions("20260413", "20260412"), Ordering::Greater);
}

#[test]
fn longer_version_wins_when_prefix_matches() {
    assert_eq!(compare_versions("1.2.1", "1.2"), Ordering::Greater);
    assert_eq!(compare_versions("3.13.1", "3.13"), Ordering::Greater);
}

#[test]
fn text_segments_rank_below_numeric() {
    // a text suffix is a prerelease and precedes the plain version
    assert_eq!(compare_versions("1.2", "1.2rc"), Ordering::Greater);
    assert_eq!(compare_versions("0.5.7", "0.5.7-beta"), Ordering::Greater);
    // between two prereleases, order is lexical
    assert_eq!(
        compare_versions("0.5.7-beta", "0.5.7-alpha"),
        Ordering::Greater
    );
}

#[test]
fn commit_hashes_are_ordered_by_their_dates() {
    let november = ("0407cbd51", Some("2026-11-22T18:51:17Z"));
    let december = ("639a8dfb4", Some("2026-12-02T07:45:22Z"));
    assert_eq!(compare_releases(december, november), Ordering::Greater);
    assert_eq!(compare_releases(november, december), Ordering::Less);
}

#[test]
fn dates_in_other_offsets_are_compared_as_instants() {
    let utc = ("0407cbd51", Some("2026-11-22T18:51:17Z"));
    let later_in_kathmandu = ("639a8dfb4", Some("2026-11-23T00:40:00+05:45"));
    assert_eq!(compare_releases(later_in_kathmandu, utc), Ordering::Greater);
}

#[test]
fn an_undated_commit_hash_ranks_below_a_dated_one() {
    let dated = ("639a8dfb4", Some("2026-12-02T07:45:22Z"));
    let undated = ("0407cbd51", None);
    assert_eq!(compare_releases(dated, undated), Ordering::Greater);
    assert_eq!(compare_releases(undated, dated), Ordering::Less);
    assert_eq!(
        compare_releases(("0407cbd51", Some("yesterday")), dated),
        Ordering::Less
    );
}

#[test]
fn undated_commit_hashes_are_equal() {
    assert_eq!(
        compare_releases(("639a8dfb4", None), ("0407cbd51", Some("yesterday"))),
        Ordering::Equal
    );
}

#[test]
fn versions_that_can_be_ordered_ignore_dates() {
    let old_but_late = ("1.0.0", Some("2026-12-02T07:45:22Z"));
    let new_but_early = ("2.0.0", Some("2026-10-22T17:17:34Z"));
    assert_eq!(
        compare_releases(new_but_early, old_but_late),
        Ordering::Greater
    );
    assert_eq!(
        compare_releases(("1.0.0", None), ("639a8dfb4", Some("2026-12-02T07:45:22Z"))),
        Ordering::Greater
    );
}

#[test]
fn a_number_of_any_length_is_a_number() {
    let huge = "20555555555555555555555";
    assert_eq!(compare_versions(huge, "9"), Ordering::Greater);
    assert_eq!(compare_versions(huge, "rc"), Ordering::Greater);
    assert_eq!(
        compare_versions(&format!("1.{huge}"), "1"),
        Ordering::Greater
    );
    assert_eq!(
        compare_versions(huge, "20555555555555555555556"),
        Ordering::Less
    );
    assert_eq!(compare_versions("1.007", "1.7"), Ordering::Equal);
    assert_eq!(compare_versions("1.0", "1.00"), Ordering::Equal);
}
