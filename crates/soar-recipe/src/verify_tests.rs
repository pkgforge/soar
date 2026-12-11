use super::*;
use crate::{Abi, Arch, Format};

fn pinned() -> Artifact {
    Artifact {
        arch: Arch::X86_64,
        url: Some("https://example.com/tool".to_owned()),
        asset: None,
        root: String::new(),
        install: Default::default(),
        install_as: None,
        links: Default::default(),
        depends: Default::default(),
        extras: Default::default(),
        format: Some(Format::Binary),
        abi: Some(Abi::Static),
        blake3: Some("b".to_owned()),
        sha256: Some("s".to_owned()),
        size: Some(4),
    }
}

fn fetched(blake3: &str, size: u64) -> Fetched {
    Fetched {
        url: "https://example.com/tool".to_owned(),
        blake3: blake3.to_owned(),
        sha256: "s".to_owned(),
        size,
    }
}

fn measured(abi: Abi) -> Result<Measured, String> {
    Ok(Measured {
        format: Format::Binary,
        abi,
    })
}

#[test]
fn a_matching_download_passes() {
    let problems = compare_artifact("a", &pinned(), &fetched("b", 4), measured(Abi::Static));
    assert!(problems.is_empty(), "{problems:?}");
}

#[test]
fn a_changed_download_is_reported() {
    let problems = compare_artifact("a", &pinned(), &fetched("x", 5), measured(Abi::Musl));
    assert_eq!(
        problems,
        [
            "a: the download has blake3 x",
            "a: the download is 5 bytes",
            "a: the download needs musl",
        ]
    );
}

#[test]
fn a_missing_install_path_is_reported() {
    let failed = Err("`bin/tool` is not in the archive".to_owned());
    let problems = compare_artifact("a", &pinned(), &fetched("b", 4), failed);
    assert_eq!(problems, ["a: `bin/tool` is not in the archive"]);
}

#[test]
fn an_unmeasured_pin_only_checks_hashes() {
    let artifact = Artifact {
        format: None,
        abi: None,
        ..pinned()
    };
    let problems = compare_artifact("a", &artifact, &fetched("b", 4), measured(Abi::Musl));
    assert!(problems.is_empty(), "{problems:?}");
}
