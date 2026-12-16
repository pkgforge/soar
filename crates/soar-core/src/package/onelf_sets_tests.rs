use super::*;

const HASH: &str = "eadb7e22b8afff286414b648d29f0c3656707d35d7f2531c93cdefa5aba6bf3b";

#[test]
fn a_sets_table_yields_its_usable_pins() {
    let text = format!(
        "[gtk3]\nurl = \"https://example.com/gtk3.onelf\"\nblake3 = \"{}\"\npackages = []\n\n\
             [\"../escape\"]\nurl = \"https://example.com/x\"\nblake3 = \"{HASH}\"\n\n\
             [short]\nurl = \"https://example.com/y\"\nblake3 = \"abc\"\n\n\
             [nourl]\nblake3 = \"{HASH}\"\n",
        HASH.to_ascii_uppercase()
    );
    assert_eq!(
        parse_pins(&text),
        [SetPin {
            label: "gtk3".into(),
            url: "https://example.com/gtk3.onelf".into(),
            blake3: HASH.into(),
        }]
    );
    assert!(parse_pins("not toml [").is_empty());
}

/// A build no package records goes with soar's link to it, a recorded
/// one stays, and a link that is not soar's survives.
#[test]
fn only_unrecorded_builds_and_their_own_links_are_pruned() {
    use std::os::unix::fs::symlink;

    let dir = tempfile::tempdir().unwrap();
    let (store, links) = (dir.path().join("store"), dir.path().join("links"));
    let build = |label: &str, hash: char| {
        let relative = format!("{label}/{}.onelf", hash.to_string().repeat(64));
        let stored = store.join(&relative);
        fs::create_dir_all(stored.parent().unwrap()).unwrap();
        fs::write(&stored, b"build").unwrap();
        let link = links.join(&relative);
        fs::create_dir_all(link.parent().unwrap()).unwrap();
        (relative, stored, link)
    };
    let (kept, kept_stored, kept_link) = build("gtk3", 'a');
    symlink(&kept_stored, &kept_link).unwrap();
    let (_, gone_stored, gone_link) = build("gtk3", 'b');
    symlink(&gone_stored, &gone_link).unwrap();
    let (_, lone_stored, foreign_link) = build("qt6", 'c');
    let elsewhere = dir.path().join("elsewhere.onelf");
    fs::write(&elsewhere, b"build").unwrap();
    symlink(&elsewhere, &foreign_link).unwrap();

    prune_store(&store, &links, &HashSet::from([kept.clone()]), || {
        HashSet::from([kept.clone()])
    });

    assert!(kept_stored.is_file() && kept_link.is_file());
    assert!(!gone_stored.exists() && gone_link.symlink_metadata().is_err());
    assert!(!lone_stored.exists() && store.join("qt6").is_dir());
    assert!(foreign_link.is_file(), "a link that is not soar's stays");
}

/// A build that an install pins while the prune runs is read again under
/// the set lock and kept.
#[test]
fn a_build_pinned_during_the_prune_is_kept() {
    let dir = tempfile::tempdir().unwrap();
    let (store, links) = (dir.path().join("store"), dir.path().join("links"));
    let relative = format!("gtk3/{}.onelf", "d".repeat(64));
    let stored = store.join(&relative);
    fs::create_dir_all(stored.parent().unwrap()).unwrap();
    fs::write(&stored, b"build").unwrap();

    prune_store(&store, &links, &HashSet::new(), || {
        HashSet::from([relative.clone()])
    });

    assert!(stored.is_file());
}
