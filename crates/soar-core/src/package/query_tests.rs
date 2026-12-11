use super::PackageQuery;

#[test]
fn parses_every_supported_shape() {
    let q = PackageQuery::try_from("ripgrep").unwrap();
    assert_eq!(q.name.as_deref(), Some("ripgrep"));
    assert_eq!(q.family, None);

    let q = PackageQuery::try_from("bat/bat@0.24.0:bincache").unwrap();
    assert_eq!(q.family.as_deref(), Some("bat"));
    assert_eq!(q.name.as_deref(), Some("bat"));
    assert_eq!(q.version.as_deref(), Some("0.24.0"));
    assert_eq!(q.repo_name.as_deref(), Some("bincache"));
}

#[test]
fn a_third_segment_is_not_a_query() {
    // Unanchored, this matched from the middle and silently dropped `a`.
    assert!(PackageQuery::try_from("a/b/c").is_err());
}
