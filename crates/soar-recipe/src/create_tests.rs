use super::*;

fn release(names: &[&str]) -> Release {
    Release {
        version: "1.2.0".to_owned(),
        date: String::new(),
        assets: names
            .iter()
            .map(|n| ((*n).to_owned(), format!("https://example.com/{n}")))
            .collect(),
    }
}

#[test]
fn the_default_tag_is_the_preludes() {
    assert!(crate::PRELUDE.contains(&format!("tag: Str = r\"{DEFAULT_TAG}\"")));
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
