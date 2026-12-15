use std::fs;

use super::*;

fn messages(root: &Path) -> Vec<String> {
    stale_interfaces(root)
        .iter()
        .map(ToString::to_string)
        .collect()
}

#[test]
fn writes_the_index_into_a_directory_that_does_not_exist() {
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("dist/x86_64-linux.json");
    write_index(&path, "{}").unwrap();
    assert_eq!(fs::read_to_string(path).unwrap(), "{}\n");
}

#[test]
fn reports_interfaces_that_were_never_written_as_missing() {
    let root = tempfile::tempdir().unwrap();
    let messages = messages(root.path());
    assert!(!messages.is_empty());
    assert!(
        messages.iter().all(|m| m.contains("missing")),
        "{messages:?}"
    );
}

#[test]
fn reports_an_interface_that_differs_as_out_of_date() {
    let root = tempfile::tempdir().unwrap();
    let dir = root.path().join(INTERFACE_DIR);
    fs::create_dir_all(&dir).unwrap();
    let interfaces = soar_recipe::interfaces();
    for (name, text) in &interfaces {
        fs::write(dir.join(name), text).unwrap();
    }
    assert!(messages(root.path()).is_empty());

    let (name, _) = &interfaces[0];
    fs::write(dir.join(name), "").unwrap();
    let messages = messages(root.path());
    assert_eq!(messages.len(), 1, "{messages:?}");
    assert!(messages[0].contains("out of date"), "{messages:?}");
}
