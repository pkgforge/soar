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
fn only_commands_using_the_settings_file_select_an_environment_override() {
    let selects = |command: &str, stealth| {
        let args = Args::try_parse_from(command.split_ascii_whitespace()).unwrap();
        selects_settings_file(&args, stealth)
    };
    assert!(!selects("soar recipe check", false));
    assert!(!selects("soar recipe check", true));
    assert!(selects("soar -c custom.stav recipe check", false));
    assert!(selects("soar -c custom.stav completions bash", true));
    assert!(selects(
        "soar -c custom.stav apply --packages pkgs.stav",
        true
    ));

    for command in [
        "soar completions bash",
        "soar plugin-manifest",
        "soar install hello",
        "soar apply --packages pkgs.stav",
        "soar --system apply --only-system --prune --packages pkgs.stav",
        "soar url soar://install/hello",
        "soar url --register",
        "soar clean --cache",
        "soar clean --broken-symlinks",
        "soar clean --cache --broken-symlinks",
        "soar search hello",
        "soar query hello",
        "soar list",
        "soar info",
        "soar info --count",
        "soar download https://example.com/hello",
        "soar health",
        "soar sync",
        "soar run hello",
        "soar use hello",
        "soar json2db input.json output.db",
        "soar repo list",
        #[cfg(feature = "self")]
        "soar self update",
    ] {
        assert!(selects(command, false), "{command}");
        assert!(!selects(command, true), "{command}");
    }
    for command in [
        "soar config",
        "soar defconfig",
        "soar repo remove main",
        "soar env",
        "soar defpackages",
        "soar apply",
        "soar apply --prune",
        "soar update --check",
        "soar remove hello",
        "soar clean",
        "soar clean --broken",
        "soar clean --cache --broken",
        "soar clean --broken-symlinks --broken",
        "soar clean --cache --broken-symlinks --broken",
    ] {
        assert!(selects(command, true), "{command}");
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
