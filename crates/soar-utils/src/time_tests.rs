use super::*;

#[test]
fn test_parse_duration() {
    assert_eq!(parse_duration("1s"), Some(1000));
    assert_eq!(parse_duration("1m"), Some(60 * 1000));
    assert_eq!(parse_duration("1h"), Some(60 * 60 * 1000));
    assert_eq!(parse_duration("1d"), Some(24 * 60 * 60 * 1000));
    assert_eq!(
        parse_duration("1d1h"),
        Some(24 * 60 * 60 * 1000 + 60 * 60 * 1000)
    );
    assert_eq!(
        parse_duration("1d1h1m"),
        Some(24 * 60 * 60 * 1000 + 60 * 60 * 1000 + 60 * 1000)
    );
    assert_eq!(
        parse_duration("1d1h1m1s"),
        Some(24 * 60 * 60 * 1000 + 60 * 60 * 1000 + 60 * 1000 + 1000)
    );
    assert_eq!(parse_duration("1d1h1m1s1"), None);
    assert_eq!(parse_duration("1d1h1m1s1a"), None);
    assert_eq!(parse_duration("fail"), None);
    assert_eq!(parse_duration(""), None);
}

#[test]
fn test_integer_overflow() {
    assert_eq!(
        parse_duration("340282366920938463463374607431768211456"),
        None
    );
    assert_eq!(
        parse_duration("340282366920938463463374607431768211455h"),
        None
    );
    assert_eq!(
        parse_duration("1h340282366920938463463374607431768211455s"),
        None
    );
}
