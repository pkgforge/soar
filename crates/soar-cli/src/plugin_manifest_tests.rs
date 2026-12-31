use serde_json::Value;
use stav::{AttrPath, Host, ImportRoot, Limits, MemoryLoader, RootSpec, Source};

use super::*;

/// The manifest aeris reads, as it would read it.
fn read(text: &str) -> Value {
    let loader = MemoryLoader::new().with_file("aeris/soar.stav", text);
    let mut host = Host::new(loader);
    host.prelude.push(Source::new(
        "aeris/schema.stav",
        include_str!("plugin_manifest_schema.stav"),
    ));
    let root = RootSpec::new(
        "Manifest",
        vec!["aeris/soar.stav".into()],
        vec![ImportRoot::new("aeris")],
    );
    stav::check(&host, &root)
        .and_then(|checked| checked.eval(&Limits::default()))
        .and_then(|evaluated| evaluated.get(&AttrPath::root()))
        .unwrap_or_else(|diagnostics| panic!("the manifest does not check: {diagnostics:?}"))
}

fn printed() -> Value {
    read(&manifest(&["default".into(), "work".into()]))
}

#[test]
fn the_template_checks_as_it_is() {
    let template = read(TEMPLATE);
    assert_eq!(template["detect"]["min_version"], "0.0.0");
}

#[test]
fn the_manifest_names_this_soar_and_its_profiles() {
    let parsed = printed();
    assert_eq!(parsed["schema_version"], 3);
    assert_eq!(parsed["id"], "soar");
    assert_eq!(parsed["detect"]["min_version"], env!("CARGO_PKG_VERSION"));

    let profile = parsed["config"]
        .as_array()
        .unwrap()
        .iter()
        .find(|setting| setting["key"] == "settings.profile")
        .expect("profile setting");
    assert_eq!(
        profile["kind"]["select"]["options"],
        serde_json::json!(["default", "work"])
    );
}

#[test]
fn every_setting_is_one_soar_reads_with_its_default() {
    let dir = tempfile::TempDir::new().unwrap();
    let entry = dir.path().join("soar.stav");

    for setting in printed()["config"].as_array().unwrap() {
        let key = setting["key"].as_str().unwrap();
        let path = soar_config::edit::parse_path(key).unwrap();
        let value = soar_config::edit::get(&entry, &path)
            .unwrap_or_else(|err| panic!("{key} is not a setting: {err}"));
        match &setting["default"] {
            Value::Null => {
                assert!(
                    value.is_null(),
                    "{key} has the default {value}, which the manifest does not say"
                );
            }
            default => assert_eq!(&value, default, "{key} says its default is {default}"),
        }
    }
}

#[test]
fn every_operation_names_a_real_subcommand() {
    use clap::CommandFactory;

    let known: Vec<String> = crate::cli::Args::command()
        .get_subcommands()
        .map(|sub| sub.get_name().to_string())
        .collect();

    for (op, declared) in printed()["ops"].as_object().expect("ops") {
        let args = declared["args"].as_array().expect("args");
        // The first argument that is not a global flag is the subcommand.
        let subcommand = args
            .iter()
            .filter_map(Value::as_str)
            .find(|a| !a.starts_with('-'))
            .unwrap_or_else(|| panic!("{op} names no subcommand"));
        assert!(
            known.iter().any(|k| k == subcommand),
            "{op} runs `{subcommand}`, which this soar does not have"
        );
    }
}
