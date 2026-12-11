use clap::Parser as _;

use super::*;

#[test]
fn only_download_to_stdout_moves_logs_off_stdout() {
    let parse = |argv: &[&str]| Args::try_parse_from(argv).unwrap();
    assert!(writes_data_to_stdout(&parse(&[
        "soar", "dl", "x", "-o", "-"
    ])));
    assert!(!writes_data_to_stdout(&parse(&[
        "soar", "dl", "x", "-o", "f"
    ])));
    assert!(!writes_data_to_stdout(&parse(&["soar", "dl", "x"])));
    assert!(!writes_data_to_stdout(&parse(&["soar", "install", "-"])));
}
