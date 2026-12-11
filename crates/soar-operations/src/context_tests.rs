use super::*;

fn mode(path: &Path) -> u32 {
    fs::metadata(path).unwrap().permissions().mode() & 0o777
}

#[test]
fn replaced_metadata_keeps_the_old_mode_and_starts_like_a_created_file() {
    let dir = tempfile::tempdir().unwrap();
    let created = dir.path().join("created");
    File::create(&created).unwrap();
    let db = dir.path().join("metadata.db");

    replace_metadata_db(MetadataContent::Json(Vec::new()), &db, "repo").unwrap();
    assert_eq!(mode(&db), mode(&created));

    fs::set_permissions(&db, fs::Permissions::from_mode(0o640)).unwrap();
    replace_metadata_db(MetadataContent::Json(Vec::new()), &db, "repo").unwrap();
    assert_eq!(mode(&db), 0o640);

    let left: Vec<_> = fs::read_dir(dir.path())
        .unwrap()
        .map(|e| e.unwrap().file_name())
        .collect();
    assert_eq!(left.len(), 2, "temporary files left behind: {left:?}");
}
