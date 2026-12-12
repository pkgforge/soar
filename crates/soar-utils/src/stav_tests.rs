use super::*;

#[test]
fn strings_mean_their_text() {
    assert_eq!(string("plain"), "\"plain\"");
    assert_eq!(string("a\"b\\c"), "\"a\\\"b\\\\c\"");
    assert_eq!(string("#{x}"), "\"\\#{x}\"");
}

#[test]
fn labels_are_bare_words_when_they_can_be() {
    assert_eq!(label("x86_64"), "x86_64");
    assert_eq!(label("LICENSE"), "LICENSE");
    assert_eq!(label("bin/pueued"), "\"bin/pueued\"");
    assert_eq!(label("7zip"), "\"7zip\"");
    assert_eq!(label("match"), "\"match\"");
}
