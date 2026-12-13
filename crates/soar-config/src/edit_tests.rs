use std::fs;

use tempfile::TempDir;

use super::*;
use crate::config::Config;

struct Program {
    dir: TempDir,
}

impl Program {
    fn new(entry: &str) -> Self {
        let dir = TempDir::new().unwrap();
        fs::write(dir.path().join("soar.stav"), entry).unwrap();
        Self {
            dir,
        }
    }

    fn with(self, name: &str, text: &str) -> Self {
        fs::write(self.dir.path().join(name), text).unwrap();
        self
    }

    fn entry(&self) -> PathBuf {
        self.dir.path().join("soar.stav")
    }

    fn read(&self, name: &str) -> String {
        fs::read_to_string(self.dir.path().join(name)).unwrap()
    }

    fn set(&self, path: &str, value: &str) -> Result<()> {
        apply(
            &self.entry(),
            &[Change::Set(parse_path(path).unwrap(), value.to_owned())],
        )
    }

    fn unset(&self, path: &str) -> Result<()> {
        apply(&self.entry(), &[Change::Unset(parse_path(path).unwrap())])
    }

    fn config(&self) -> Config {
        let mut config = config_stav::load(&self.entry(), false).unwrap();
        config.resolve().unwrap();
        config
    }
}

#[test]
fn a_path_splits_at_dots_outside_quotes() {
    assert_eq!(
        parse_path("settings.forge_tokens.\"git.example.com\"").unwrap(),
        ["settings", "forge_tokens", "git.example.com"]
    );
    assert!(parse_path("settings..parallel").is_err());
    assert!(parse_path("settings.\"open").is_err());
}

#[test]
fn a_written_value_is_replaced_where_it_is() {
    let program = Program::new("# mine\nsettings {\n  parallel = 2 # two\n}\n");

    program.set("settings.parallel", "3").unwrap();

    assert_eq!(
        program.read("soar.stav"),
        "# mine\nsettings {\n  parallel = 3 # two\n}\n"
    );
}

#[test]
fn a_new_field_goes_into_the_block_that_holds_its_neighbours() {
    let program = Program::new("settings {\n  parallel = 2\n}\n\npackages = [jq]\n");

    program.set("settings.display.progress", "minimal").unwrap();

    assert_eq!(
        program.read("soar.stav"),
        "settings {\n  parallel = 2\n  display {\n    progress = minimal\n  }\n}\n\npackages = \
         [jq]\n"
    );
}

#[test]
fn without_a_block_one_is_added_to_the_entry_file() {
    let program = Program::new("packages = [jq]\n");

    program
        .set("repository.extra.url", "\"https://e.com/m\"")
        .unwrap();

    assert_eq!(
        program.read("soar.stav"),
        "packages = [jq]\n\nrepository extra {\n  url = \"https://e.com/m\"\n}\n"
    );
    assert!(
        program
            .config()
            .repositories
            .iter()
            .any(|repo| repo.name == "extra")
    );
}

#[test]
fn an_entry_file_that_does_not_exist_is_written() {
    let dir = TempDir::new().unwrap();
    let entry = dir.path().join("soar.stav");

    apply(
        &entry,
        &[Change::Set(
            parse_path("settings.parallel").unwrap(),
            "2".to_owned(),
        )],
    )
    .unwrap();

    assert_eq!(
        fs::read_to_string(entry).unwrap(),
        "settings {\n  parallel = 2\n}\n"
    );
}

#[test]
fn a_block_in_an_included_file_is_edited_there() {
    let program = Program::new("include \"./repos.stav\"\n").with(
        "repos.stav",
        "repository extra {\n  url = \"https://e.com/m\"\n}\n",
    );

    program.set("repository.extra.enabled", "false").unwrap();

    assert_eq!(program.read("soar.stav"), "include \"./repos.stav\"\n");
    assert_eq!(
        program.read("repos.stav"),
        "repository extra {\n  url     = \"https://e.com/m\"\n  enabled = false\n}\n"
    );
}

#[test]
fn a_block_inside_a_condition_keeps_its_indentation() {
    let program = Program::new(
        "import \"soar/host\" as host\n\nif host.arch == host.arch {\n  repository extra {\n    url \
         = \"https://e.com/m\"\n  }\n}\n",
    );

    program
        .set("repository.extra.sync_interval", "\"never\"")
        .unwrap();

    assert!(
        program
            .read("soar.stav")
            .contains("  repository extra {\n    url           = \"https://e.com/m\"\n    sync_interval = \"never\"\n  }\n")
    );
}

#[test]
fn a_file_that_was_not_formatted_keeps_its_layout() {
    let program = Program::new("settings {   parallel = 2 }\n");

    program.set("settings.search_limit", "9").unwrap();

    assert_eq!(
        program.read("soar.stav"),
        "settings {   parallel = 2\n  search_limit = 9\n}\n"
    );
}

#[test]
fn a_computed_value_is_left_to_the_user() {
    let program = Program::new(
        "settings {\n  parallel = match self.arch {\n    aarch64 => 1\n    _ => 2\n  }\n}\n",
    );

    let err = program.set("settings.parallel", "3").unwrap_err();

    assert!(err.to_string().contains("computed at"), "{err}");
    assert!(err.to_string().contains("soar.stav:2"), "{err}");
}

#[test]
fn a_value_that_something_else_overrides_is_refused() {
    let program = Program::new("settings {\n  parallel = force(2)\n}\n");

    let before = program.read("soar.stav");
    assert!(program.set("settings.parallel", "3").is_err());
    assert_eq!(program.read("soar.stav"), before);
}

#[test]
fn an_edit_soar_would_reject_writes_nothing() {
    let program = Program::new("packages = [jq]\n");

    let err = program
        .set("repository.extra.enabled", "false")
        .unwrap_err();

    assert!(err.to_string().contains("needs a `url`"), "{err}");
    assert_eq!(program.read("soar.stav"), "packages = [jq]\n");
}

#[test]
fn text_is_read_as_the_value_the_attribute_takes() {
    let program = Program::new("");
    let set = |path: &str, text: &str| set_text(&program.entry(), &parse_path(path).unwrap(), text);

    set("settings.parallel", "3").unwrap();
    set("settings.display.progress", "minimal").unwrap();
    set("settings.paths.bin", "~/bin").unwrap();
    set("settings.sync_interval", "6h").unwrap();
    set("settings.display.icons", "false").unwrap();
    assert!(set("settings.parallel", "many").is_err());

    let config = program.config();
    assert_eq!(config.parallel_limit, Some(3));
    assert_eq!(config.bin_path.as_deref(), Some("~/bin"));
    assert_eq!(config.display().icons, Some(false));
    assert_eq!(config.repositories[0].sync_interval.as_deref(), Some("6h"));
}

#[test]
fn unsetting_a_block_removes_it_without_a_gap() {
    let program = Program::new(
        "settings {\n  parallel = 2\n}\n\nrepository extra {\n  url = \"https://e.com/m\"\n}\n\npackages = [jq]\n",
    );

    program.unset("repository.extra").unwrap();

    assert_eq!(
        program.read("soar.stav"),
        "settings {\n  parallel = 2\n}\n\npackages = [jq]\n"
    );
}

#[test]
fn unsetting_a_field_leaves_its_block() {
    let program = Program::new("settings {\n  parallel     = 2\n  search_limit = 9\n}\n");

    program.unset("settings.parallel").unwrap();

    assert_eq!(
        program.read("soar.stav"),
        "settings {\n  search_limit = 9\n}\n"
    );
    assert_eq!(program.config().parallel_limit, Some(4));
}

#[test]
fn a_built_in_repository_is_turned_off_with_a_block_of_its_own() {
    let program = Program::new("packages = [jq]\n");

    program.set("repository.soarpkgs.enabled", "false").unwrap();

    assert!(
        program
            .read("soar.stav")
            .ends_with("repository soarpkgs {\n  enabled = false\n}\n")
    );
    assert_eq!(program.config().repositories[0].enabled, Some(false));
}

#[test]
fn a_label_that_is_not_a_word_is_quoted() {
    let program = Program::new("");

    program
        .set("repository.\"my.repo\".url", "\"https://e.com/m\"")
        .unwrap();
    program
        .set("repository.\"my.repo\".enabled", "false")
        .unwrap();

    assert_eq!(
        program.read("soar.stav"),
        "repository \"my.repo\" {\n  url     = \"https://e.com/m\"\n  enabled = false\n}\n"
    );
}

#[test]
fn a_value_is_read_with_its_default() {
    let program = Program::new("settings {\n  parallel = 2\n}\n");
    let get = |path: &str| get(&program.entry(), &parse_path(path).unwrap()).unwrap();

    assert_eq!(get("settings.parallel"), serde_json::json!(2));
    assert_eq!(get("settings.search_limit"), serde_json::json!(20));
    assert_eq!(
        get("settings.display.progress"),
        serde_json::json!("modern")
    );
    assert_eq!(get("repository.soarpkgs.enabled"), serde_json::json!(true));
    assert!(super::get(&program.entry(), &parse_path("settings.nothing").unwrap()).is_err());
}

#[test]
fn a_block_can_be_replaced_in_one_edit() {
    let program = Program::new("repository soarpkgs {\n  sync_interval = \"1h\"\n}\n");
    let path = parse_path("repository.soarpkgs").unwrap();

    apply(
        &program.entry(),
        &[
            Change::Unset(path.clone()),
            Change::Set(
                [path, vec!["enabled".to_owned()]].concat(),
                "false".to_owned(),
            ),
        ],
    )
    .unwrap();

    assert_eq!(
        program.read("soar.stav"),
        "repository soarpkgs {\n  enabled = false\n}\n"
    );
}

#[test]
fn a_block_left_empty_goes_too() {
    let program = Program::new(
        "settings {\n  parallel = 2\n  paths {\n    bin = \"~/bin\"\n  }\n}\n\npackages = [jq]\n",
    );

    program.unset("settings.paths.bin").unwrap();
    assert_eq!(
        program.read("soar.stav"),
        "settings {\n  parallel = 2\n}\n\npackages = [jq]\n"
    );

    program.unset("settings.parallel").unwrap();
    assert_eq!(program.read("soar.stav"), "packages = [jq]\n");
}

#[test]
fn a_path_reads_the_escapes_a_label_is_written_with() {
    let name = "a\"b.c\\#";
    let path = format!("repository.{}.url", label(name));

    assert_eq!(parse_path(&path).unwrap(), ["repository", name, "url"]);
}

#[test]
fn a_computed_collection_is_not_removed_for_one_entry() {
    let text = "repository = if true {\n  {\n    extra = { url = \"https://extra\" }\n    second \
                = { url = \"https://second\" }\n  }\n} else {\n  {}\n}\n";
    let program = Program::new(text);

    let err = program.unset("repository.extra").unwrap_err();

    assert!(err.to_string().contains("soar.stav:1"), "{err}");
    assert_eq!(program.read("soar.stav"), text);
}

#[test]
fn a_value_bound_to_a_name_is_not_replaced_or_removed() {
    let text = "let n = 2\n\nsettings {\n  parallel = n\n}\n";
    let program = Program::new(text);

    assert!(program.set("settings.parallel", "3").is_err());
    assert!(program.unset("settings.parallel").is_err());
    assert_eq!(program.read("soar.stav"), text);
}

#[test]
fn a_computed_value_is_not_removed() {
    let text = "settings {\n  parallel = match self.arch { aarch64 => 1, _ => 2 }\n}\n";
    let program = Program::new(text);

    assert!(program.unset("settings.parallel").is_err());
    assert_eq!(program.read("soar.stav"), text);
}

#[test]
fn dotted_declarations_are_removed_with_what_holds_them() {
    let program = Program::new(
        "settings {\n  parallel = 2\n}\n\nsettings.paths.bin = \"/custom/bin\"\nsettings.search_limit = 9\n",
    );

    program.unset("settings").unwrap();

    assert_eq!(program.read("soar.stav"), "");
}

#[test]
fn comments_keep_the_block_they_are_in() {
    let program = Program::new("# General\nsettings {\n  # Keep this.\n  parallel = 2\n}\n");

    program.unset("settings.parallel").unwrap();

    assert_eq!(
        program.read("soar.stav"),
        "# General\nsettings {\n  # Keep this.\n}\n"
    );
}

#[test]
fn unsetting_the_last_field_of_an_entry_keeps_the_entry() {
    let program = Program::new(
        "settings {\n  profile = \"work\"\n}\n\nprofile work {\n  root = \"/srv/work\"\n}\n",
    );

    program.unset("profile.work.root").unwrap();

    assert!(program.read("soar.stav").contains("profile work {"));
    assert!(program.config().profile.contains_key("work"));
}

#[test]
fn a_value_in_a_map_literal_is_left_to_the_user() {
    let text = "settings {\n  forge_tokens = { \"git.example.com\" = \"TOKEN\" }\n}\n";
    let program = Program::new(text);

    assert!(
        program
            .set("settings.forge_tokens.\"git.example.com\"", "\"NEW\"")
            .is_err()
    );
    assert!(
        program
            .unset("settings.forge_tokens.\"git.example.com\"")
            .is_err()
    );
    assert_eq!(program.read("soar.stav"), text);
}

#[test]
fn a_map_written_as_a_block_takes_new_keys() {
    let program = Program::new("settings {\n  forge_tokens {\n    \"a.com\" = \"A\"\n  }\n}\n");

    program
        .set("settings.forge_tokens.\"b.com\"", "\"B\"")
        .unwrap();

    let tokens = program.config().forge_tokens.unwrap();
    assert_eq!(tokens["a.com"], "A");
    assert_eq!(tokens["b.com"], "B");
}

#[test]
fn a_block_without_a_final_newline_is_found() {
    let program = Program::new("settings { parallel = 2 }");

    program.set("settings.search_limit", "9").unwrap();

    assert_eq!(program.read("soar.stav").matches("settings").count(), 1);
    assert_eq!(program.config().search_limit, Some(9));
}

#[test]
fn what_is_written_is_what_was_checked() {
    let program = Program::new("settings {\n  parallel = 2\n}\n");

    program.set("settings.search_limit", "9").unwrap();

    assert_eq!(
        program.read("soar.stav"),
        "settings {\n  parallel     = 2\n  search_limit = 9\n}\n"
    );
}

#[test]
fn an_edit_that_breaks_the_packages_writes_nothing() {
    let text = "settings {\n  profile = \"default\"\n}\n\nprofile work {}\n\npackages = \
                [jq@default]\n\npackage jq {\n  version = self.settings.profile\n}\n";
    let program = Program::new(text);

    assert!(program.set("settings.profile", "\"work\"").is_err());
    assert_eq!(program.read("soar.stav"), text);
}

#[test]
fn a_failed_first_edit_writes_no_entry() {
    let dir = TempDir::new().unwrap();
    let entry = dir.path().join("soar.stav");

    assert!(
        apply(
            &entry,
            &[Change::Set(
                parse_path("settings.parallel").unwrap(),
                "0".into()
            )]
        )
        .is_err()
    );
    assert!(
        apply(
            &entry,
            &[Change::Unset(parse_path("settings.parallel").unwrap())]
        )
        .is_ok()
    );

    assert!(!entry.exists());
}

#[test]
fn an_unknown_setting_is_not_unset() {
    let program = Program::new("settings {\n  parallel = 2\n}\n");

    let err = program.unset("settings.paralell").unwrap_err();

    assert!(err.to_string().contains("names no setting"), "{err}");
}

#[test]
fn a_string_or_none_is_never_read_as_something_else() {
    let program = Program::new(
        "settings {\n  parallel = if self.repository[\"soarpkgs\"].url == none { 0 } else { 2 \
         }\n}\n\nrepository soarpkgs {\n  url = \"old\"\n}\n",
    );

    assert!(
        set_text(
            &program.entry(),
            &parse_path("repository.soarpkgs.url").unwrap(),
            "none"
        )
        .is_err()
    );
    assert!(program.read("soar.stav").contains("url = \"old\""));
}

#[test]
fn a_file_changed_during_the_edit_is_not_overwritten() {
    let program = Program::new("settings {\n  parallel = 2\n}\n");
    let edit = Edit::begin(&program.entry()).unwrap();
    fs::write(program.entry(), "settings {\n  parallel = 5\n}\n").unwrap();

    let err = edit
        .apply(&[Change::Set(
            parse_path("settings.parallel").unwrap(),
            "3".into(),
        )])
        .unwrap_err();

    assert!(err.to_string().contains("changed"), "{err}");
    assert!(program.read("soar.stav").contains("parallel = 5"));
}

#[test]
fn files_are_written_together_or_not_at_all() {
    let program = Program::new("include \"./a.stav\"\ninclude \"./sub/b.stav\"\n").with(
        "a.stav",
        "repository extra {\n  url = \"https://example.org\"\n}\n",
    );
    fs::create_dir(program.dir.path().join("sub")).unwrap();
    fs::write(
        program.dir.path().join("sub/b.stav"),
        "repository extra {\n  enabled = false\n}\n",
    )
    .unwrap();
    let sub = program.dir.path().join("sub");
    fs::set_permissions(&sub, std::os::unix::fs::PermissionsExt::from_mode(0o500)).unwrap();
    // A process that ignores permissions, such as root, can still write there.
    let probe = sub.join("probe");
    if fs::write(&probe, "").is_ok() {
        fs::remove_file(&probe).unwrap();
        fs::set_permissions(&sub, std::os::unix::fs::PermissionsExt::from_mode(0o700)).unwrap();
        return;
    }

    let result = program.unset("repository.extra");
    fs::set_permissions(&sub, std::os::unix::fs::PermissionsExt::from_mode(0o700)).unwrap();

    assert!(result.is_err());
    assert!(program.read("a.stav").contains("https://example.org"));
}

#[test]
fn a_block_with_several_fields_is_removed_whole() {
    let program = Program::new(
        "repository extra {\n  url     = \"https://e\"\n  enabled = false\n}\n\nsettings {\n  \
         parallel     = 2\n  search_limit = 9\n}\n",
    );

    program.unset("repository.extra").unwrap();
    program.unset("settings").unwrap();

    assert_eq!(program.read("soar.stav"), "");
}

#[test]
fn a_whole_map_literal_is_removed() {
    let program = Program::new(
        "settings {\n  forge_tokens = { \"git.example.com\" = \"TOKEN\" }\n}\n\nrepository.extra = \
         { url = \"https://e\" }\n",
    );

    program.unset("settings.forge_tokens").unwrap();
    program.unset("repository.extra").unwrap();

    assert_eq!(program.read("soar.stav"), "");
}

#[test]
fn a_value_beside_one_under_another_condition_is_refused() {
    let other = if std::env::consts::ARCH == "aarch64" {
        "x86_64"
    } else {
        "aarch64"
    };
    let text = format!(
        "import \"soar/host\" as host\n\nsettings {{\n  if host.arch == {other} {{\n    parallel = \
         2\n  }}\n}}\n"
    );
    let program = Program::new(&text);

    let err = program.set("settings.parallel", "7").unwrap_err();

    assert!(err.to_string().contains("under a condition"), "{err}");
    assert_eq!(program.read("soar.stav"), text);
}

#[test]
fn a_raw_string_is_never_read_as_something_else() {
    let program = Program::new(
        "settings {\n  parallel = if self.repository[\"soarpkgs\"].url == \"new\" { 0 } else { 2 \
         }\n}\n\nrepository soarpkgs {\n  url = \"old\"\n}\n",
    );

    let path = parse_path("repository.soarpkgs.url").unwrap();
    assert!(set_text(&program.entry(), &path, "r\"new\"").is_err());
    assert!(program.read("soar.stav").contains("url = \"old\""));
}

#[test]
fn values_with_spaces_and_lines_are_set() {
    let program = Program::new("");

    program.set("settings.parallel", " 4 ").unwrap();
    program
        .set("settings.completions", "[\n  bash,\n  zsh,\n]")
        .unwrap();

    let config = program.config();
    assert_eq!(config.parallel_limit, Some(4));
    assert_eq!(config.completions.unwrap(), ["bash", "zsh"]);
}

#[test]
fn a_negative_number_is_a_value_written_out() {
    let program =
        Program::new("repository extra {\n  url      = \"https://e\"\n  priority = -2\n}\n");

    program.set("repository.extra.priority", "-3").unwrap();
    program.unset("repository.extra.priority").unwrap();

    assert!(!program.read("soar.stav").contains("priority"));
}

#[test]
fn a_symlink_to_nothing_is_not_replaced() {
    let dir = TempDir::new().unwrap();
    let entry = dir.path().join("soar.stav");
    std::os::unix::fs::symlink(dir.path().join("missing.stav"), &entry).unwrap();

    assert!(
        apply(
            &entry,
            &[Change::Set(
                parse_path("settings.parallel").unwrap(),
                "6".into()
            )]
        )
        .is_err()
    );
    assert!(
        fs::symlink_metadata(&entry)
            .unwrap()
            .file_type()
            .is_symlink()
    );
}

#[test]
fn an_included_file_changed_during_the_edit_stops_it() {
    let program = Program::new("include \"./dep.stav\"\n\nsettings {\n  search_limit = 9\n}\n")
        .with("dep.stav", "settings.parallel = 2\n");
    let edit = Edit::begin(&program.entry()).unwrap();
    fs::write(
        program.dir.path().join("dep.stav"),
        "settings.parallel = 3\n",
    )
    .unwrap();

    let err = edit
        .apply(&[Change::Set(
            parse_path("settings.search_limit").unwrap(),
            "10".into(),
        )])
        .unwrap_err();

    assert!(err.to_string().contains("dep.stav changed"), "{err}");
    assert!(program.read("soar.stav").contains("search_limit = 9"));
}

#[test]
fn a_list_declared_in_two_places_is_not_set_in_one() {
    let program =
        Program::new("include \"./more.stav\"\n\nsettings {\n  completions = [bash]\n}\n")
            .with("more.stav", "settings.completions = [zsh]\n");

    let err = program.set("settings.completions", "[fish]").unwrap_err();

    assert!(err.to_string().contains("in 2 places"), "{err}");
    assert!(program.read("soar.stav").contains("[bash]"));
}

#[test]
fn a_new_setting_does_not_go_into_a_block_under_a_condition() {
    let text = format!(
        "import \"soar/host\" as host\n\nif host.arch == {} {{\n  settings {{\n    parallel = \
         2\n  }}\n}}\n\nsettings {{\n  search_limit = 30\n}}\n",
        std::env::consts::ARCH
    );
    let program = Program::new(&text);

    program.set("settings.connections", "4").unwrap();

    let written = program.read("soar.stav");
    let condition = written.find("if host").unwrap();
    let block_end = condition + written[condition..].find("\n}\n").unwrap();
    assert!(
        written.find("connections").unwrap() > block_end,
        "{written}"
    );
    assert_eq!(program.config().download_concurrency, Some(4));
}

#[test]
fn a_default_value_is_set_where_it_is_written() {
    let program = Program::new("settings {\n  parallel = default(2)\n}\n");

    program.set("settings.parallel", "5").unwrap();

    assert!(program.read("soar.stav").contains("parallel = default(5)"));
    assert_eq!(program.config().parallel_limit, Some(5));
}

#[test]
fn an_unset_does_not_remove_the_profile_it_goes_through() {
    let program =
        Program::new("settings.profile = \"work\"\n\nprofile.work.root = \"/srv/work\"\n");

    let err = program.unset("profile.work.root").unwrap_err();

    assert!(err.to_string().contains("unset `profile.work`"), "{err}");
    assert!(program.read("soar.stav").contains("/srv/work"));
}

#[test]
fn the_last_set_of_a_path_in_a_batch_decides() {
    let program = Program::new("settings {\n  parallel = 2\n}\n");
    let path = parse_path("settings.parallel").unwrap();

    apply(
        &program.entry(),
        &[
            Change::Set(path.clone(), "3".into()),
            Change::Set(path, "5".into()),
        ],
    )
    .unwrap();

    assert_eq!(program.config().parallel_limit, Some(5));
}

#[test]
fn a_default_value_is_unset_where_it_is_written() {
    let program = Program::new("settings {\n  parallel = default(2)\n  search_limit = 9\n}\n");

    program.unset("settings.parallel").unwrap();

    assert!(!program.read("soar.stav").contains("parallel"));
    assert_eq!(program.config().parallel_limit, Some(4));
}

#[test]
fn a_bound_name_in_a_default_is_not_replaced() {
    let program = Program::new("let n = 2\n\nsettings {\n  parallel = default(n)\n}\n");

    assert!(program.set("settings.parallel", "5").is_err());
    assert!(program.read("soar.stav").contains("default(n)"));
}

#[test]
fn an_unset_refuses_a_declaration_under_another_condition() {
    let other = if std::env::consts::ARCH == "aarch64" {
        "x86_64"
    } else {
        "aarch64"
    };
    let text = format!(
        "import \"soar/host\" as host\n\nsettings {{\n  if host.arch == {other} {{\n    parallel = \
         2\n  }}\n}}\n"
    );
    let program = Program::new(&text);

    let err = program.unset("settings.parallel").unwrap_err();

    assert!(err.to_string().contains("under a condition"), "{err}");
}

#[test]
fn a_field_of_an_entry_declared_outside_a_condition_is_not_set_inside_one() {
    let program = Program::new(
        "import \"soar/host\" as host\n\nrepository.extra.url = \"https://e.com/m\"\n\nif host.arch \
         == host.arch {\n  repository extra {\n    enabled = true\n  }\n}\n",
    );

    program
        .set("repository.extra.sync_interval", "\"never\"")
        .unwrap();

    let written = program.read("soar.stav");
    assert!(
        written.contains("  repository extra {\n    enabled = true\n  }\n"),
        "{written}"
    );
    assert!(
        written.ends_with("\nrepository extra {\n  sync_interval = \"never\"\n}\n"),
        "{written}"
    );
}

#[test]
fn a_symlink_that_moves_during_the_edit_stops_it() {
    let program = Program::new("include \"./link.stav\"\n")
        .with("a.stav", "settings {\n  parallel = 2\n}\n")
        .with("b.stav", "settings {\n  parallel = 2\n}\n");
    let link = program.dir.path().join("link.stav");
    std::os::unix::fs::symlink(program.dir.path().join("a.stav"), &link).unwrap();
    let edit = Edit::begin(&program.entry()).unwrap();

    fs::remove_file(&link).unwrap();
    std::os::unix::fs::symlink(program.dir.path().join("b.stav"), &link).unwrap();
    let err = edit
        .apply(&[Change::Set(
            parse_path("settings.parallel").unwrap(),
            "3".into(),
        )])
        .unwrap_err();

    assert!(err.to_string().contains("another file"), "{err}");
    assert!(program.read("a.stav").contains("parallel = 2"));
    assert!(program.read("b.stav").contains("parallel = 2"));
}
