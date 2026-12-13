fn no_rename(var: &str) -> String {
    var.to_string()
}

#[test]
fn test_is_safe_component() {
    assert!(super::is_safe_component("clipcat"));
    assert!(super::is_safe_component("clip-cat.1"));
    assert!(super::is_safe_component("soarpkgs"));

    assert!(!super::is_safe_component(""));
    assert!(!super::is_safe_component("."));
    assert!(!super::is_safe_component(".."));
    assert!(!super::is_safe_component("a/b"));
    assert!(!super::is_safe_component("alpha/"));
    assert!(!super::is_safe_component("alpha/."));
    assert!(!super::is_safe_component("../etc"));
    assert!(!super::is_safe_component("../../home/user/.bashrc"));
    assert!(!super::is_safe_component("/etc/passwd"));
}

use std::env;

use serial_test::serial;

use super::*;

fn set_env(key: &str, value: &str) {
    // SAFETY: test-only. Every test here that touches the environment
    // runs `#[serial]`, so none of them races this write.
    unsafe { env::set_var(key, value) }
}

fn remove_env(key: &str) {
    // SAFETY: as for `set_env`.
    unsafe { env::remove_var(key) }
}

#[test]
#[serial]
fn test_expand_variables_simple() {
    set_env("TEST_VAR", "test_value");

    let result = expand_variables("$TEST_VAR/path", &no_rename, false).unwrap();
    assert_eq!(result, "test_value/path");

    remove_env("TEST_VAR");
}

#[test]
#[serial]
fn test_expand_variables_braces() {
    set_env("TEST_VAR_BRACES", "test_value");

    let result = expand_variables("${TEST_VAR_BRACES}/path", &no_rename, false).unwrap();
    assert_eq!(result, "test_value/path");

    remove_env("TEST_VAR_BRACES");
}

#[test]
#[serial]
fn test_expand_variables_missing_braces() {
    set_env("TEST_VAR_MISSING_BRACES", "test_value");

    let result = expand_variables("${TEST_VAR_MISSING_BRACES", &no_rename, false);
    assert!(result.is_err());

    remove_env("TEST_VAR_MISSING_BRACES");
}

#[test]
fn test_expand_variables_missing_var() {
    let result = expand_variables("$THIS_VAR_DOESNT_EXIST", &no_rename, false);
    assert!(result.is_err());
}

#[test]
fn test_consume_var_name() {
    let mut chars = "VAR_NAME_123/extra".chars().peekable();
    let var_name = consume_var_name(&mut chars);
    assert_eq!(var_name, "VAR_NAME_123");
}

#[test]
#[serial]
fn test_xdg_directories() {
    // We need to set HOME to have a predictable home directory for the test
    set_env("HOME", "/tmp/home");
    let home = home_dir();
    assert_eq!(home, PathBuf::from("/tmp/home"));

    remove_env("XDG_CONFIG_HOME");
    remove_env("XDG_DATA_HOME");
    remove_env("XDG_CACHE_HOME");

    let config = xdg_config_home();
    let data = xdg_data_home();
    let cache = xdg_cache_home();

    assert_eq!(config, home.join(".config"));
    assert_eq!(data, home.join(".local/share"));
    assert_eq!(cache, home.join(".cache"));
    assert!(config.is_absolute());
    assert!(data.is_absolute());
    assert!(cache.is_absolute());

    set_env("XDG_CONFIG_HOME", "/tmp/config");
    set_env("XDG_DATA_HOME", "/tmp/data");
    set_env("XDG_CACHE_HOME", "/tmp/cache");

    assert_eq!(xdg_config_home(), PathBuf::from("/tmp/config"));
    assert_eq!(xdg_data_home(), PathBuf::from("/tmp/data"));
    assert_eq!(xdg_cache_home(), PathBuf::from("/tmp/cache"));

    remove_env("XDG_CONFIG_HOME");
    remove_env("XDG_DATA_HOME");
    remove_env("XDG_CACHE_HOME");
    remove_env("HOME");
}

#[test]
#[serial]
fn resolve_path_with_renames_the_variable_it_reads() {
    set_env("SOAR_RENAMED_ROOT", "/srv/soar");
    set_env("SOAR_ROOT", "/home/me");

    let rename = |var: &str| format!("SOAR_RENAMED_{}", &var[5..]);

    assert_eq!(
        resolve_path_with("$SOAR_ROOT/db", rename).unwrap(),
        PathBuf::from("/srv/soar/db")
    );
    assert_eq!(
        resolve_path_with("${SOAR_ROOT}/db", rename).unwrap(),
        PathBuf::from("/srv/soar/db")
    );
    assert_eq!(
        resolve_path("$SOAR_ROOT/db").unwrap(),
        PathBuf::from("/home/me/db")
    );

    let missing = resolve_path_with("$SOAR_ROOT/db", |_| "SOAR_ABSENT".to_string());
    assert!(missing.is_err());

    remove_env("SOAR_RENAMED_ROOT");
    remove_env("SOAR_ROOT");
}

#[test]
#[serial]
fn exact_filenames_keep_leading_and_trailing_whitespace() {
    let cwd = env::current_dir().unwrap();
    for name in [" file.toml", "file.toml ", " "] {
        assert_eq!(
            resolve_path_exact_with(name, no_rename).unwrap(),
            cwd.join(name)
        );
    }
}

#[test]
#[serial]
fn strict_paths_reject_each_empty_substitution_without_changing_ordinary_paths() {
    set_env("SOAR_TEST_EMPTY_PATH", "");
    for path in [
        "$SOAR_TEST_EMPTY_PATH",
        "${SOAR_TEST_EMPTY_PATH}/",
        "/base/$SOAR_TEST_EMPTY_PATH/rest",
        " ",
    ] {
        assert!(matches!(
            resolve_path_with_nonempty_vars(path, no_rename),
            Err(PathError::Empty)
        ));
    }
    assert_eq!(
        resolve_path("$SOAR_TEST_EMPTY_PATH/").unwrap(),
        Path::new("/")
    );
    assert_eq!(
        resolve_path_with_nonempty_vars("/path/$!/$", no_rename).unwrap(),
        Path::new("/path/$!/$")
    );
    assert_eq!(
        resolve_path_with_nonempty_vars("/ ", no_rename).unwrap(),
        Path::new("/ ")
    );
    remove_env("SOAR_TEST_EMPTY_PATH");

    let previous = env::var("HOME").ok();
    set_env("HOME", "");
    for path in ["~/", "$HOME/", "${HOME}/"] {
        assert!(matches!(
            resolve_path_with_nonempty_vars(path, no_rename),
            Err(PathError::Empty)
        ));
    }
    match previous {
        Some(value) => set_env("HOME", &value),
        None => remove_env("HOME"),
    }
}

#[test]
#[serial]
fn test_resolve_path() {
    set_env("HOME", "/tmp/home");

    assert!(resolve_path("").is_err());

    assert_eq!(
        resolve_path("/absolute/path").unwrap(),
        PathBuf::from("/absolute/path")
    );

    let expected_relative = env::current_dir().unwrap().join("relative/path");
    assert_eq!(resolve_path("relative/path").unwrap(), expected_relative);

    let home = home_dir();
    assert_eq!(resolve_path("~/path").unwrap(), home.join("path"));
    assert_eq!(resolve_path("~").unwrap(), home);

    let expected_tilde_middle = env::current_dir().unwrap().join("not/at/~/start");
    assert_eq!(
        resolve_path("not/at/~/start").unwrap(),
        expected_tilde_middle
    );
    remove_env("HOME");

    let result = resolve_path("${VAR");
    assert!(result.is_err());

    // Missing variable
    let result = resolve_path("${VAR}");
    assert!(result.is_err());
}

#[test]
#[serial]
fn test_home_dir() {
    set_env("HOME", "/tmp/home");
    assert_eq!(home_dir(), PathBuf::from("/tmp/home"));

    remove_env("HOME");
    let user = get_username().unwrap_or_else(|| nix::unistd::Uid::current().to_string());
    let expected = PathBuf::from(format!("/home/{user}"));
    assert_eq!(home_dir(), expected);
}

#[test]
#[serial]
fn test_expand_variables_edge_cases() {
    set_env("HOME", "/tmp/home");

    assert_eq!(
        expand_variables("path/$", &no_rename, false).unwrap(),
        "path/$"
    );

    assert_eq!(
        expand_variables("path/$!invalid", &no_rename, false).unwrap(),
        "path/$!invalid"
    );

    set_env("VAR1", "val1");
    set_env("VAR2", "val2");
    assert_eq!(
        expand_variables("$VAR1/${VAR2}", &no_rename, false).unwrap(),
        "val1/val2"
    );
    remove_env("VAR1");
    remove_env("VAR2");

    let home_str = home_dir().to_string_lossy().to_string();
    assert_eq!(
        expand_variables("~/path", &no_rename, false).unwrap(),
        format!("{}/path", home_str)
    );
    assert_eq!(expand_variables("~", &no_rename, false).unwrap(), home_str);
    assert_eq!(
        expand_variables("a/~/b", &no_rename, false).unwrap(),
        "a/~/b"
    );
    remove_env("HOME");
}

#[test]
#[serial]
fn test_resolve_path_invalid_cwd() {
    let temp_dir = tempfile::tempdir().unwrap();
    let invalid_path = temp_dir.path().join("invalid");
    std::fs::create_dir(&invalid_path).unwrap();

    let original_cwd = env::current_dir().unwrap();
    env::set_current_dir(&invalid_path).unwrap();
    std::fs::remove_dir(&invalid_path).unwrap();

    let result = resolve_path("relative/path");
    assert!(result.is_err());

    env::set_current_dir(original_cwd).unwrap();
}

#[test]
#[serial]
fn test_expand_env_var_special_vars() {
    set_env("HOME", "/tmp/home");
    remove_env("XDG_CONFIG_HOME");
    remove_env("XDG_DATA_HOME");
    remove_env("XDG_CACHE_HOME");

    let mut result = String::new();
    expand_env_var("HOME", &mut result, "$HOME", &no_rename).unwrap();
    assert_eq!(result, "/tmp/home");

    result.clear();
    expand_env_var(
        "XDG_CONFIG_HOME",
        &mut result,
        "$XDG_CONFIG_HOME",
        &no_rename,
    )
    .unwrap();
    assert_eq!(result, "/tmp/home/.config");

    result.clear();
    expand_env_var("XDG_DATA_HOME", &mut result, "$XDG_DATA_HOME", &no_rename).unwrap();
    assert_eq!(result, "/tmp/home/.local/share");

    result.clear();
    expand_env_var("XDG_CACHE_HOME", &mut result, "$XDG_CACHE_HOME", &no_rename).unwrap();
    assert_eq!(result, "/tmp/home/.cache");

    remove_env("HOME");
}

#[test]
#[serial]
fn test_desktop_dir() {
    // User mode
    set_env("XDG_DATA_HOME", "/tmp/data");
    let desktop = desktop_dir(false);
    assert_eq!(desktop, PathBuf::from("/tmp/data/applications"));

    // System mode
    let desktop = desktop_dir(true);
    assert_eq!(desktop, PathBuf::from("/usr/local/share/applications"));
}

#[test]
#[serial]
fn test_icons_dir() {
    // User mode
    set_env("XDG_DATA_HOME", "/tmp/data");
    let icons = icons_dir(false);
    assert_eq!(icons, PathBuf::from("/tmp/data/icons/hicolor"));

    // System mode
    let icons = icons_dir(true);
    assert_eq!(icons, PathBuf::from("/usr/local/share/icons/hicolor"));
}

#[test]
fn a_path_through_a_symlink_is_the_same_path() {
    let root = tempfile::tempdir().unwrap();
    let store = root.path().join("store");
    let other = root.path().join("other");
    std::fs::create_dir(&store).unwrap();
    std::fs::create_dir(&other).unwrap();
    std::os::unix::fs::symlink(&store, root.path().join("alias")).unwrap();

    assert!(super::is_same_path(&store, &root.path().join("alias")));
    assert!(!super::is_same_path(&store, &other));
    assert!(super::is_same_path(
        std::path::Path::new("/missing/a"),
        std::path::Path::new("/missing/a")
    ));
}
