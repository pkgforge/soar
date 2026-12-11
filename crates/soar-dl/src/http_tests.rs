use super::strong_etag;

#[test]
fn only_strong_entity_tags_are_usable_for_if_range() {
    for tag in ["\"\"", "\"abc!#$%\""] {
        assert_eq!(strong_etag(tag), Some(tag));
    }
    for tag in ["W/\"abc\"", "abc", "\"a b\"", "\"a\"b\"", "\"a\n\""] {
        assert_eq!(strong_etag(tag), None);
    }
}
