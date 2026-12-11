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
