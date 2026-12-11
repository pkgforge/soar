use std::fs;

use tempfile::tempdir;

use super::partition_old_versions;
use crate::SoarResult;

fn roots(
    root1: &std::path::Path,
    root2: &std::path::Path,
) -> impl Fn(&str) -> SoarResult<std::path::PathBuf> + use<> {
    let root1 = root1.to_path_buf();
    let root2 = root2.to_path_buf();
    move |profile| {
        Ok(match profile {
            "p1" => root1.clone(),
            "p2" => root2.clone(),
            _ => return Err(crate::error::SoarError::Custom("unknown profile".into())),
        })
    }
}

#[test]
fn contained_rows_clear_missing_rows_clear_and_outside_rows_keep() {
    let tmp = tempdir().unwrap();
    let root1 = tmp.path().join("root1");
    let root2 = tmp.path().join("root2");
    fs::create_dir_all(&root1).unwrap();
    fs::create_dir_all(&root2).unwrap();
    let inside = root1.join("foo-1.0-abc");
    fs::create_dir_all(&inside).unwrap();
    let outside = tmp.path().join("outside");
    fs::create_dir_all(&outside).unwrap();

    let rows = vec![
        (1, inside.to_string_lossy().into_owned(), "p1".to_string()),
        (
            2,
            root1.join("gone-1.0-abc").to_string_lossy().into_owned(),
            "p1".to_string(),
        ),
        (3, outside.to_string_lossy().into_owned(), "p1".to_string()),
    ];
    let (clear, keep) = partition_old_versions(&rows, &roots(&root1, &root2)).unwrap();

    assert_eq!(clear.len(), 2);
    assert!(clear.iter().any(|(id, _, _)| *id == 1));
    assert!(clear.iter().any(|(id, _, _)| *id == 2));
    assert_eq!(keep.len(), 1);
    assert!(keep[0].ends_with("outside"));
}

#[test]
fn each_row_is_measured_against_its_own_profile_root() {
    let tmp = tempdir().unwrap();
    let root1 = tmp.path().join("root1");
    let root2 = tmp.path().join("root2");
    fs::create_dir_all(&root1).unwrap();
    fs::create_dir_all(&root2).unwrap();
    // Inside root1 but outside root2.
    let dir = root1.join("foo-1.0-abc");
    fs::create_dir_all(&dir).unwrap();
    let path = dir.to_string_lossy().into_owned();

    let rows = vec![(1, path.clone(), "p2".to_string())];
    let (clear, keep) = partition_old_versions(&rows, &roots(&root1, &root2)).unwrap();
    assert!(clear.is_empty());
    assert_eq!(keep, vec![path.clone()]);

    let rows = vec![(1, path, "p1".to_string())];
    let (clear, keep) = partition_old_versions(&rows, &roots(&root1, &root2)).unwrap();
    assert_eq!(clear.len(), 1);
    assert!(keep.is_empty());
}

#[test]
fn a_resolver_failure_aborts_instead_of_guessing() {
    let tmp = tempdir().unwrap();
    let dir = tmp.path().join("foo-1.0-abc");
    fs::create_dir_all(&dir).unwrap();
    // Existing, so the resolver runs.
    let rows = vec![(1, dir.to_string_lossy().into_owned(), "nope".to_string())];
    let root = std::path::PathBuf::from("/tmp/root");
    assert!(partition_old_versions(&rows, &roots(&root, &root)).is_err());
}
