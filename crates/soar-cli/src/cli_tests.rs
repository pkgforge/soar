use super::*;

#[test]
fn download_connections_must_be_positive() {
    for value in ["0", "-1", "invalid"] {
        assert!(
            Args::try_parse_from([
                "soar",
                "download",
                "--connections",
                value,
                "https://example.com/file"
            ])
            .is_err()
        );
    }
    for (value, expected) in [("1", 1), ("8", 8)] {
        let args = Args::try_parse_from([
            "soar",
            "download",
            "--connections",
            value,
            "https://example.com/file",
        ])
        .unwrap();
        let Commands::Download {
            connections, ..
        } = args.command
        else {
            panic!("expected download command");
        };
        assert_eq!(connections, Some(expected));
    }
}

#[test]
fn config_flags_do_not_mix_with_a_config_subcommand() {
    use clap::Parser;

    assert!(Args::try_parse_from(["soar", "config", "--migrate", "set", "a", "b"]).is_err());
    assert!(Args::try_parse_from(["soar", "config", "set", "a", "b"]).is_ok());
}

#[test]
fn a_config_value_may_start_with_a_hyphen() {
    use clap::Parser;

    assert!(Args::try_parse_from(["soar", "config", "set", "repository.x.priority", "-2"]).is_ok());
}
