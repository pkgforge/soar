use super::*;

#[test]
fn a_b3sum_file_yields_its_digest() {
    let digest = "a".repeat(64);
    assert_eq!(
        parse_b3sum(&format!("{digest}  soar-x86_64-linux\n")),
        Some(digest)
    );
    assert_eq!(parse_b3sum(""), None);
    assert_eq!(parse_b3sum("<html>not found</html>"), None);
    assert_eq!(parse_b3sum(&"z".repeat(64)), None);
}
