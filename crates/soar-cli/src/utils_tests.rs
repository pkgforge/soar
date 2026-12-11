use super::*;

#[test]
fn only_an_explicit_yes_proceeds() {
    for yes in ["y", "Y", "yes", "YES", "Yes"] {
        assert!(is_yes(yes), "{yes}");
    }
    for no in ["", "n", "no", "yep", "y es", "1"] {
        assert!(!is_yes(no), "{no:?}");
    }
}

#[test]
fn a_closed_stdin_is_not_an_answer() {
    assert!(read_answer(&mut "".as_bytes()).is_err());
    assert_eq!(read_answer(&mut "\n".as_bytes()).unwrap(), "");
    assert_eq!(read_answer(&mut "  Yes \n".as_bytes()).unwrap(), "Yes");
}
