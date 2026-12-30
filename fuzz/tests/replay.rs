//! Replays every input in `seeds`, which holds the inputs that once broke soar
//! along with the examples that a fuzzer starts from.

use std::{fs, path::Path};

#[test]
fn every_seed_passes() {
    let seeds = Path::new(env!("CARGO_MANIFEST_DIR")).join("seeds");
    for (name, check) in soar_fuzz::TARGETS {
        let dir = seeds.join(name);
        let entries = fs::read_dir(&dir).unwrap_or_else(|e| panic!("{}: {e}", dir.display()));
        for entry in entries {
            let path = entry.unwrap().path();
            println!("{}", path.display());
            check(&fs::read(&path).unwrap());
        }
    }
}

/// A seed that stops at an early check gives a fuzzer nothing to start from.
#[test]
fn onelf_seeds_reach_the_payload() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("app");
    for name in ["blocks", "dictionary", "image", "stored"] {
        let seed = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("seeds/onelf")
            .join(name);
        let seed = fs::read(seed).unwrap();
        fs::write(&path, soar_fuzz::wrap_onelf(seed[0], &seed[1..]).unwrap()).unwrap();
        let icon = soar_package::formats::onelf::read_file(&path, soar_fuzz::ONELF_ICON);
        assert_eq!(icon.unwrap().as_deref(), Some(&b"an icon"[..]), "{name}");
    }
}
