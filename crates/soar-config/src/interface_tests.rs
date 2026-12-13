use stav::{ImportRoot, MemoryLoader};

use super::*;
use crate::test_utils::{in_config_dir, with_env};

fn checks(interface: &str, file: &str) -> std::result::Result<(), String> {
    let loader = MemoryLoader::new().with_file("etc/soar.stav", file);
    let (host, mut root) = Host::from_interface("soar.stav", interface, loader)
        .map_err(|err| format!("reading the interface: {err}"))?;
    root.entries.push("etc/soar.stav".into());
    root.import_roots.push(ImportRoot::new("etc"));
    stav::check(&host, &root)
        .map(drop)
        .map_err(|diagnostics| format!("{diagnostics:?}"))
}

fn words(list: &[&str]) -> Vec<String> {
    list.iter().map(|word| (*word).to_owned()).collect()
}

/// Runs `f` with the user's data directory in a temporary directory, which
/// it is given.
fn in_data_dir(f: impl FnOnce(&Path)) {
    let data = tempfile::tempdir().unwrap();
    with_env(
        vec![("XDG_DATA_HOME", data.path().to_str().unwrap())],
        || f(data.path()),
    );
}

#[test]
fn the_program_checks_against_its_interface() {
    let interface = program(words(&["jq", "jq@1.7.1"])).unwrap();

    checks(
        &interface,
        "settings {\n  parallel = 2\n}\n\nrepository extra {\n  url = \"https://e\"\n}\n\npackages \
         = [jq, ripgrep@14.1.0]\n\npackage gh {\n  github = \"cli/cli\"\n  asset_pattern = \
         \"gh_*_linux_#{goarch(self.arch)}.tar.gz\"\n}\n",
    )
    .unwrap();
    assert!(checks(&interface, "settings {\n  parallel = \"many\"\n}\n").is_err());
    assert!(interface.contains("jq@1.7.1"));
}

#[test]
fn values_that_are_not_package_words_are_left_out() {
    let interface = program(words(&["jq", "bad name", "@x"])).unwrap();

    assert!(!interface.contains("bad name"));
    assert!(!interface.contains("@x"));
}

#[test]
fn a_catalog_too_large_for_stav_keeps_the_names_or_nothing() {
    let names: Vec<String> = (0..80_000).map(|i| format!("package-number-{i}")).collect();
    let mut all = names.clone();
    all.extend(
        names
            .iter()
            .map(|name| format!("{name}@1.2.3-with-a-long-build-tag")),
    );

    let interface = program(all).unwrap();

    assert!(interface.len() <= MAX_SIZE);
    assert!(interface.contains("package-number-79999"));
    assert!(!interface.contains("@1.2.3"));

    let huge: Vec<String> = (0..400_000)
        .map(|i| format!("package-number-{i}"))
        .collect();
    let interface = program(huge).unwrap();
    assert!(interface.len() <= MAX_SIZE);
    checks(&interface, "packages = [jq]\n").unwrap();
}

#[test]
fn the_lock_file_checks_against_its_interface() {
    checks(
        &lock().unwrap(),
        "#! host soar/lock\n\nlock jq {\n  x86_64 {\n    version  = \"1.7.1\"\n    declared = \
         \"x\"\n  }\n}\n",
    )
    .unwrap();
}

#[test]
fn interfaces_are_written_again_only_when_what_they_describe_changes() {
    in_data_dir(|data| {
        let repos = vec![("main".to_owned(), Some("e1".to_owned()))];

        refresh(false, &repos, || Ok(words(&["jq"]))).unwrap();
        let program = data.join("stav/hosts/soar.stav");
        assert!(fs::read_to_string(&program).unwrap().contains("jq"));
        assert!(data.join("stav/hosts/soar/lock.stav").is_file());
        assert_eq!(
            fs::metadata(&program).unwrap().permissions().mode() & 0o777,
            0o644
        );

        refresh(false, &repos, || panic!("nothing changed")).unwrap();

        let moved = vec![("main".to_owned(), Some("e2".to_owned()))];
        refresh(false, &moved, || Ok(words(&["yq"]))).unwrap();
        assert!(fs::read_to_string(&program).unwrap().contains("yq"));

        refresh(false, &[], || Ok(Vec::new())).unwrap();
        assert!(!fs::read_to_string(&program).unwrap().contains("yq"));
    });
}

#[test]
fn configurations_that_share_the_interfaces_see_each_other_write() {
    in_data_dir(|data| {
        let a = vec![("a".to_owned(), Some("e1".to_owned()))];
        let b = vec![("b".to_owned(), Some("e1".to_owned()))];
        let program = data.join("stav/hosts/soar.stav");

        refresh(false, &a, || Ok(words(&["jq"]))).unwrap();
        refresh(false, &b, || Ok(words(&["yq"]))).unwrap();
        refresh(false, &a, || Ok(words(&["jq"]))).unwrap();

        let text = fs::read_to_string(&program).unwrap();
        assert!(text.contains("jq") && !text.contains("yq"));
        checks(&text, "packages = [jq]\n").unwrap();
    });
}

#[test]
fn a_failed_listing_keeps_the_interfaces_and_is_tried_again() {
    in_data_dir(|data| {
        let repos = vec![("main".to_owned(), Some("e1".to_owned()))];
        refresh(false, &repos, || Ok(words(&["jq"]))).unwrap();
        let moved = vec![("main".to_owned(), Some("e2".to_owned()))];

        let failed = refresh(false, &moved, || {
            Err(ConfigError::Custom("unreadable".to_owned()))
        });

        assert!(failed.is_err());
        let program = data.join("stav/hosts/soar.stav");
        assert!(fs::read_to_string(&program).unwrap().contains("jq"));
        refresh(false, &moved, || Ok(words(&["yq"]))).unwrap();
        assert!(fs::read_to_string(&program).unwrap().contains("yq"));
    });
}

#[test]
fn a_symlinked_interface_is_replaced_not_followed() {
    in_data_dir(|data| {
        let mine = data.join("mine.stav");
        fs::write(&mine, "kept").unwrap();
        fs::create_dir_all(data.join("stav/hosts")).unwrap();
        std::os::unix::fs::symlink(&mine, data.join("stav/hosts/soar.stav")).unwrap();

        refresh(false, &[], || Ok(Vec::new())).unwrap();

        assert_eq!(fs::read_to_string(&mine).unwrap(), "kept");
        assert!(
            !fs::symlink_metadata(data.join("stav/hosts/soar.stav"))
                .unwrap()
                .file_type()
                .is_symlink()
        );
    });
}

#[test]
fn only_the_default_entry_names_the_interface() {
    in_config_dir(|dir| {
        let project = dir.join("project");
        fs::create_dir_all(&project).unwrap();

        name_in(&project.join(FILE_NAME), false).unwrap();
        assert!(!project.join(HOST_FILE).exists());

        name_in(&dir.join(FILE_NAME), false).unwrap();
        assert_eq!(
            fs::read_to_string(dir.join(HOST_FILE)).unwrap(),
            "host = \"soar\"\n"
        );

        fs::write(dir.join(HOST_FILE), "host = \"mine\"\n").unwrap();
        name_in(&dir.join(FILE_NAME), false).unwrap();
        assert_eq!(
            fs::read_to_string(dir.join(HOST_FILE)).unwrap(),
            "host = \"mine\"\n"
        );
    });
}

#[test]
fn an_older_lock_file_gets_its_interface_named() {
    in_config_dir(|dir| {
        let lock = dir.join("soar.lock.stav");
        fs::write(&lock, "# Written by soar.\n").unwrap();

        name_in(&dir.join(FILE_NAME), false).unwrap();

        assert_eq!(
            fs::read_to_string(&lock).unwrap(),
            "#! host soar/lock\n# Written by soar.\n"
        );
    });
}

#[test]
fn the_system_has_interfaces_of_its_own() {
    assert_ne!(names(true).0, names(false).0);
    assert_ne!(names(true).1, names(false).1);
}
