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

#[test]
fn any_non_empty_no_color_disables_colors() {
    use std::ffi::OsStr;

    assert!(wants_color(None, true));
    assert!(wants_color(Some(OsStr::new("")), true));
    for value in ["1", "0", "false"] {
        assert!(!wants_color(Some(OsStr::new(value)), true), "{value}");
    }
}

#[test]
fn colors_stay_off_unless_both_streams_are_terminals() {
    assert!(!wants_color(None, false));
}

#[test]
fn a_complete_command_succeeds() {
    assert!(check_requested("not done", 0, 0).is_ok());
}

#[test]
fn a_failed_package_fails_the_command() {
    let err = check_requested("not done", 2, 0).unwrap_err().to_string();
    assert!(err.contains("not done: 2 failed"), "{err}");
    assert!(!err.contains("not found"), "{err}");
}

#[test]
fn a_missing_package_fails_the_command() {
    let err = check_requested("not done", 3, 1).unwrap_err().to_string();
    assert!(err.contains("not done: 3 failed, 1 not found"), "{err}");
}

#[test]
fn a_closed_pipe_drops_output_without_a_panic() {
    ignore_broken_pipe(Ok(()));
    ignore_broken_pipe(Err(io::ErrorKind::BrokenPipe.into()));
}

#[test]
#[should_panic(expected = "failed printing output")]
fn other_output_errors_still_panic() {
    ignore_broken_pipe(Err(io::ErrorKind::StorageFull.into()));
}

#[test]
fn a_prompt_is_refused_once_output_was_lost() {
    ignore_broken_pipe(Err(io::ErrorKind::BrokenPipe.into()));
    let mut shown = Vec::new();
    assert!(ask("Proceed? ", &mut shown, &mut "y\n".as_bytes()).is_err());
    assert!(shown.is_empty());
}
