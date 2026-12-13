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
