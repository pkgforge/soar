use super::*;

fn words(input: &'static str) -> impl FnOnce() -> SoarResult<String> {
    move || Ok(input.to_string())
}

#[test]
fn stdin_words_become_list_entries() {
    let mut values = vec!["a".to_string(), "-".to_string(), "z".to_string()];
    splice_stdin(&mut values, words("b --system\n c")).unwrap();
    assert_eq!(values, ["a", "b", "--system", "c", "z"]);
}

#[test]
fn stdin_is_read_only_for_a_dash() {
    let mut values = vec!["a".to_string()];
    splice_stdin(&mut values, || panic!("stdin read without a `-`")).unwrap();
    assert_eq!(values, ["a"]);
}

#[test]
fn a_dash_is_not_expanded_outside_the_lists() {
    let mut args = Args::parse_from(["soar", "download", "https://example.com/f", "-o", "-"]);
    expand_stdin(&mut args.command).unwrap();
    match args.command {
        cli::Commands::Download {
            links,
            output,
            ..
        } => {
            assert_eq!(links, ["https://example.com/f"]);
            assert_eq!(output.as_deref(), Some("-"));
        }
        _ => panic!("expected download"),
    }
}

#[test]
fn headers_must_be_name_colon_value() {
    let headers = parse_headers(&["X-Token: abc".to_string()]).unwrap();
    assert_eq!(headers.get("x-token").unwrap(), "abc");

    for bad in ["no-colon", "bad name: v", "X-Ok: bad\nvalue"] {
        assert!(parse_headers(&[bad.to_string()]).is_err(), "{bad:?}");
    }
}

#[test]
fn an_editor_may_carry_arguments() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("config with space.toml");
    fs::write(&path, "a").unwrap();

    open_in_editor("sed -i s/a/b/", &path).unwrap();
    assert_eq!(fs::read_to_string(&path).unwrap(), "b");

    assert!(open_in_editor("false", &path).is_err());
}

#[test]
fn the_escalation_tool_comes_from_a_root_owned_directory() {
    if let Some(tool) = find_escalation_tool() {
        assert!(
            ESCALATION_DIRS
                .iter()
                .any(|dir| tool.parent() == Some(Path::new(dir)))
        );
    }
}
