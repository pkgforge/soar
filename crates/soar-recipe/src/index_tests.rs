use super::*;

fn linking(install: &[(&str, &str)], links: &[(&str, &str)]) -> Artifact {
    let pairs = |list: &[(&str, &str)]| {
        list.iter()
            .map(|(a, b)| ((*a).to_owned(), (*b).to_owned()))
            .collect()
    };
    Artifact {
        arch: Arch::X86_64,
        url: None,
        asset: None,
        root: String::new(),
        install: pairs(install),
        install_as: None,
        links: pairs(links),
        depends: Default::default(),
        extras: Default::default(),
        format: None,
        abi: None,
        blake3: None,
        sha256: None,
        size: None,
    }
}

#[test]
fn link_targets_are_read_from_the_link() {
    assert_eq!(
        link_target("bin/alias", "tool"),
        Some("bin/tool".to_owned())
    );
    assert_eq!(
        link_target("bin/alias", "../bin/tool"),
        Some("bin/tool".to_owned())
    );
    assert_eq!(
        link_target("bin/alias", "./../libexec/tool"),
        Some("libexec/tool".to_owned())
    );
    assert_eq!(link_target("alias", "../tool"), None);
    assert_eq!(link_target("bin/alias", "/usr/bin/tool"), None);
    assert_eq!(link_target("bin/alias", ".."), None);
}

#[test]
fn links_attach_to_the_file_they_name() {
    let artifact = linking(
        &[("tool", "bin/tool")],
        &[("bin/alias", "../bin/tool"), ("bin/other", "tool")],
    );
    let files = file_mappings(&artifact).unwrap();
    assert_eq!(files[0].alias, ["bin/alias", "bin/other"]);

    let artifact = linking(&[("tool", "bin/tool")], &[("bin/alias", "missing")]);
    assert!(file_mappings(&artifact).is_err());
    let artifact = linking(&[("tool", "bin/tool")], &[("alias", "../tool")]);
    assert!(file_mappings(&artifact).is_err());
}
