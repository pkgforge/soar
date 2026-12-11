use super::*;

#[test]
fn the_manifest_is_valid_toml() {
    let parsed: toml::Value =
        toml::from_str(&manifest(&["default".into()])).expect("manifest must parse");
    assert_eq!(parsed["schema_version"].as_integer(), Some(1));
    assert_eq!(parsed["id"].as_str(), Some("soar"));
    let connections = parsed["config"]
        .as_array()
        .unwrap()
        .iter()
        .find(|entry| entry["key"].as_str() == Some("download_concurrency"))
        .expect("download concurrency setting");
    assert_eq!(connections["default"].as_integer(), Some(8));
}

#[test]
fn every_operation_names_a_real_subcommand() {
    use clap::CommandFactory;

    let parsed: toml::Value = toml::from_str(&manifest(&["default".into()])).unwrap();
    let known: Vec<String> = crate::cli::Args::command()
        .get_subcommands()
        .map(|sub| sub.get_name().to_string())
        .collect();

    for (op, table) in parsed["ops"].as_table().expect("ops table") {
        let args = table["args"].as_array().expect("args array");
        // The first argument that is not a global flag is the subcommand.
        let subcommand = args
            .iter()
            .filter_map(|a| a.as_str())
            .find(|a| !a.starts_with('-'))
            .unwrap_or_else(|| panic!("{op} names no subcommand"));
        assert!(
            known.iter().any(|k| k == subcommand),
            "{op} runs `{subcommand}`, which this soar does not have"
        );
    }
}
