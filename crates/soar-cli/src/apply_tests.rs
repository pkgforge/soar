use std::ffi::OsString;

use super::*;

fn args(list: &[&str]) -> Vec<OsString> {
    list.iter().map(OsString::from).collect()
}

#[test]
fn the_system_pass_drops_every_form_of_the_settings_file() {
    let kept = without_config(
        args(&[
            "-c",
            "a.stav",
            "--config",
            "b.stav",
            "--config=c.stav",
            "-cd.stav",
            "apply",
            "--prune",
            "--",
            "-c",
        ])
        .into_iter(),
    );

    assert_eq!(kept, args(&["apply", "--prune", "--", "-c"]));
}

#[test]
fn a_settings_file_in_a_cluster_of_short_options_is_dropped() {
    let kept =
        without_config(args(&["-vcuser.stav", "-vc", "user.stav", "-Pc", "apply"]).into_iter());

    assert_eq!(kept, args(&["-v", "-v", "-Pc", "apply"]));
}

#[test]
fn a_complete_apply_succeeds() {
    assert!(check_applied(0, 0).is_ok());
}

#[test]
fn a_failed_package_fails_the_apply() {
    let err = check_applied(0, 2).unwrap_err().to_string();
    assert!(err.contains("2 failed to apply"), "{err}");
    assert!(!err.contains("not found"), "{err}");
}

#[test]
fn a_missing_declaration_fails_the_apply() {
    let err = check_applied(1, 3).unwrap_err().to_string();
    assert!(err.contains("3 failed to apply, 1 not found"), "{err}");
}
