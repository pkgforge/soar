use super::*;

#[test]
fn pins_of_one_day_go_by_version() {
    let day = Some("2026-01-01T00:00:00Z");
    assert_eq!(
        newest_first((day, "2.9.0"), (day, "2.10.0")),
        Ordering::Greater
    );
    assert_eq!(
        newest_first((None, "2.10.0"), (None, "2.9.0")),
        Ordering::Less
    );
    let later = Some("2026-02-01T00:00:00Z");
    assert_eq!(
        newest_first((later, "2.9.0"), (day, "2.10.0")),
        Ordering::Less
    );
}

#[test]
fn dates_compare_as_times() {
    let whole = Some("2026-01-01T00:00:00Z");
    let later = Some("2026-01-01T00:00:00.1Z");
    assert_eq!(newest_first((later, "1.0"), (whole, "2.0")), Ordering::Less);
}
