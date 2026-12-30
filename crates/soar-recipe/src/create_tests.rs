use super::*;

fn release(names: &[&str]) -> Release {
    Release {
        version: "1.2.0".to_owned(),
        date: String::new(),
        assets: names
            .iter()
            .map(|n| ((*n).to_owned(), format!("https://example.com/{n}")))
            .collect(),
        checksums: Default::default(),
    }
}

#[test]
fn the_default_tag_is_the_schemas() {
    assert!(crate::TYPES.contains(&format!("tag: Str = r\"{DEFAULT_TAG}\"")));
}

#[test]
fn chooses_one_linux_build_per_arch() {
    let found = choose_assets(&release(&[
        "tool-1.2.0-x86_64-unknown-linux-gnu.tar.gz",
        "tool-1.2.0-x86_64-unknown-linux-musl.tar.gz",
        "tool-1.2.0-x86_64-unknown-linux-musl.tar.gz.sha256",
        "tool-1.2.0-aarch64-unknown-linux-gnu.tar.gz",
        "tool-1.2.0-x86_64-pc-windows-msvc.zip",
        "tool-1.2.0-aarch64-apple-darwin.tar.gz",
        "tool_1.2.0_amd64.deb",
    ]));
    assert_eq!(
        found[&Arch::X86_64].0,
        "tool-1.2.0-x86_64-unknown-linux-musl.tar.gz"
    );
    assert_eq!(
        found[&Arch::Aarch64].0,
        "tool-1.2.0-aarch64-unknown-linux-gnu.tar.gz"
    );
    assert!(!found.contains_key(&Arch::Riscv64));
}

#[test]
fn templates_the_version() {
    assert_eq!(
        template("tool-1.2.0-x86_64.tar.gz", "1.2.0"),
        "\"tool-#{self.version}-x86_64.tar.gz\""
    );
    assert_eq!(template("a#b", "1"), "\"a\\#b\"");
}

#[test]
fn strips_archive_extensions() {
    assert_eq!(stem("tool-1.2.0.tar.gz"), Some("tool-1.2.0"));
    assert_eq!(stem("tool.ZIP"), Some("tool"));
    assert_eq!(stem("tool.AppImage"), None);
}

/// Returns a directory holding `files`, as paths, contents and whether
/// they are executable, the way an archive extracts them.
fn extracted(files: &[(&str, &[u8], bool)]) -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    for (path, bytes, executable) in files {
        let at = dir.path().join(path);
        fs::create_dir_all(at.parent().unwrap()).unwrap();
        fs::write(&at, bytes).unwrap();
        let mode = if *executable { 0o755 } else { 0o644 };
        fs::set_permissions(&at, fs::Permissions::from_mode(mode)).unwrap();
    }
    dir
}

#[test]
fn lays_out_programs_scripts_and_licences() {
    let dir = extracted(&[
        ("tool-1.2.0/tool", b"\x7fELF", true),
        ("tool-1.2.0/helper", b"#!/bin/sh\n", true),
        ("tool-1.2.0/LICENSE", b"text", false),
        ("tool-1.2.0/README.md", b"text", false),
    ]);
    let layout = read_layout(dir.path(), "1.2.0").unwrap();
    assert_eq!(layout.root, "tool-1.2.0");
    let install: Vec<_> = layout
        .install
        .iter()
        .map(|(a, b)| (a.as_str(), b.as_str()))
        .collect();
    assert_eq!(
        install,
        [
            ("LICENSE", "LICENSE"),
            ("helper", "bin/helper"),
            ("tool", "bin/tool")
        ]
    );
}

#[test]
fn a_layout_needs_a_program() {
    let dir = extracted(&[
        ("tool/LICENSE", b"text", false),
        ("tool/tool", b"#!/bin/sh\n", false),
    ]);
    let error = read_layout(dir.path(), "1.2.0").unwrap_err();
    assert!(error.contains("no program"), "{error}");
}

#[test]
fn a_versioned_program_is_left_to_the_author() {
    let dir = extracted(&[("bin/tool-1.2.0", b"\x7fELF", true), ("README", b"", false)]);
    let error = read_layout(dir.path(), "1.2.0").unwrap_err();
    assert!(error.contains("bin/tool-1.2.0"), "{error}");
}

#[test]
fn two_programs_cannot_share_a_name() {
    let dir = extracted(&[
        ("bin/foo", b"\x7fELF", true),
        ("libexec/foo", b"\x7fELF", true),
    ]);
    let error = read_layout(dir.path(), "1.2.0").unwrap_err();
    assert!(error.contains("both install as `bin/foo`"), "{error}");
}

fn laid_out(root: &str, install: &[(&str, &str)]) -> Option<Layout> {
    Some(Layout {
        root: root.to_owned(),
        install: install
            .iter()
            .map(|(a, b)| ((*a).to_owned(), (*b).to_owned()))
            .collect(),
    })
}

#[test]
fn archives_with_one_layout_share_it() {
    let artifacts = [
        (
            Arch::X86_64,
            "tool-1.2.0-x86_64.tar.gz".to_owned(),
            laid_out("tool-x86_64", &[("tool", "bin/tool")]),
        ),
        (
            Arch::Aarch64,
            "tool-1.2.0-aarch64.tar.gz".to_owned(),
            laid_out("tool-aarch64", &[("tool", "bin/tool")]),
        ),
    ];
    let text = write_artifacts(&artifacts, "1.2.0");
    assert!(
        text.contains("let files: Map<Str, Str> = {\n  tool = \"bin/tool\"\n}"),
        "{text}"
    );
    assert_eq!(text.matches("install = files").count(), 2, "{text}");
    assert!(stav::format(&text).is_ok());

    let mut differing = artifacts;
    differing[1].2 = laid_out("", &[("tool", "bin/tool"), ("LICENSE", "LICENSE")]);
    let text = write_artifacts(&differing, "1.2.0");
    assert!(!text.contains("let files"), "{text}");
    assert_eq!(text.matches("  install {").count(), 2, "{text}");
}
