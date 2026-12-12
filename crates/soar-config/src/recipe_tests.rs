use std::fs;

use tempfile::TempDir;

use super::*;
use crate::{
    packages::{Locked, PackageSpec, PackagesConfig},
    packages_stav,
};

const ZELLIJ: &str = r#"
import "soar/host" as host

recipe zellij {
  update = github(repo = "zellij-org/zellij")
  artifact main {
    arch    = host.arch
    url     = "https://example.com/v#{self.version}/zellij-#{self.arch}.tar.gz"
    root    = "zellij-#{self.version}"
    install = { "zellij" = "bin/zellij" }
  }
}
"#;

fn entry(dir: &TempDir, text: &str) -> PathBuf {
    let path = dir.path().join("soar.stav");
    fs::write(&path, text).unwrap();
    path
}

fn recipe<'a>(config: &'a PackagesConfig, name: &str) -> &'a Recipe {
    match config.packages.get(name) {
        Some(PackageSpec::Recipe(recipe)) => recipe,
        other => panic!("expected a recipe for {name}, got {other:?}"),
    }
}

fn host_arch() -> Arch {
    Arch::from_platform(std::env::consts::ARCH).unwrap()
}

#[test]
fn a_recipe_declares_a_package_that_leaves_its_version_to_soar() {
    let dir = TempDir::new().unwrap();
    let config = packages_stav::load(&entry(&dir, ZELLIJ)).unwrap();

    let zellij = recipe(&config, "zellij");
    assert_eq!(zellij.version, None);
    let resolved = config.resolved_packages();
    assert_eq!(resolved[0].version, None);
    assert!(!resolved[0].pinned);
    assert!(resolved[0].recipe.is_some());
}

#[test]
fn a_recipe_reads_again_at_a_version() {
    let dir = TempDir::new().unwrap();
    let config = packages_stav::load(&entry(&dir, ZELLIJ)).unwrap();

    let at = recipe(&config, "zellij").at("0.43.1").unwrap();
    let (label, artifact) = at.artifact(host_arch()).unwrap();
    assert_eq!(label, "main");
    assert_eq!(
        artifact.url.as_deref(),
        Some(format!("https://example.com/v0.43.1/zellij-{}.tar.gz", host_arch()).as_str())
    );
    assert_eq!(artifact.root, "zellij-0.43.1");
    assert_eq!(at.version.as_deref(), Some("0.43.1"));
}

#[test]
fn a_recipe_with_a_quoted_name_reads_again_at_a_version() {
    let dir = TempDir::new().unwrap();
    let text = ZELLIJ.replace("recipe zellij", r#"recipe "zellij-nightly""#);
    let config = packages_stav::load(&entry(&dir, &text)).unwrap();

    let at = recipe(&config, "zellij-nightly").at("1.0").unwrap();
    assert_eq!(at.version.as_deref(), Some("1.0"));
}

#[test]
fn a_version_the_recipe_names_wins() {
    let dir = TempDir::new().unwrap();
    let text = ZELLIJ.replace(
        "  update = github",
        "  version = \"0.40.0\"\n  update = github",
    );
    let config = packages_stav::load(&entry(&dir, &text)).unwrap();

    let zellij = recipe(&config, "zellij");
    assert_eq!(zellij.version.as_deref(), Some("0.40.0"));
    assert!(!config.resolved_packages()[0].pinned);
    assert_eq!(
        zellij.at("0.40.0").unwrap().version.as_deref(),
        Some("0.40.0")
    );
    assert!(zellij.at("0.43.1").is_err());
}

#[test]
fn a_name_is_either_a_package_or_a_recipe() {
    let dir = TempDir::new().unwrap();
    let text = format!("{ZELLIJ}\npackages = [zellij]\n");
    let err = packages_stav::load(&entry(&dir, &text)).unwrap_err();
    assert!(
        err.to_string()
            .contains("both as a package and as a recipe")
    );
}

#[test]
fn each_architecture_has_one_artifact() {
    let dir = TempDir::new().unwrap();
    let other = Arch::ALL.into_iter().find(|a| *a != host_arch()).unwrap();
    let text = ZELLIJ.replace("arch    = host.arch", &format!("arch    = {other}"));
    let config = packages_stav::load(&entry(&dir, &text)).unwrap();
    let err = recipe(&config, "zellij").artifact(host_arch()).unwrap_err();
    assert!(err.to_string().contains("has no artifact for"));

    let twice = ZELLIJ.replace(
        "  artifact main {",
        "  artifact again {\n    arch = host.arch\n    url = \"https://example.com/z\"\n  }\n  artifact main {",
    );
    let config = packages_stav::load(&entry(&dir, &twice)).unwrap();
    let err = recipe(&config, "zellij").artifact(host_arch()).unwrap_err();
    assert!(err.to_string().contains("are both for"));
}

#[test]
fn the_lock_holds_a_recipe_until_its_sources_change() {
    let dir = TempDir::new().unwrap();
    let path = entry(&dir, ZELLIJ);
    let locked = Locked {
        version: "0.43.1".to_owned(),
        repo: None,
        pkg_id: None,
        family: None,
        url: Some("https://example.com/v0.43.1/zellij.tar.gz".to_owned()),
        bsum: Some("abc".to_owned()),
        layout: None,
    };
    let read = packages_stav::load(&path).unwrap().resolved_packages();
    packages_stav::record(&path, &[("zellij".to_owned(), locked.clone())], &read).unwrap();
    let config = packages_stav::load(&path).unwrap();
    assert_eq!(config.locked.get("zellij"), Some(&locked));

    let described = ZELLIJ.replace(
        "  update = github",
        "  description = \"A terminal workspace\"\n  update = github",
    );
    fs::write(&path, described).unwrap();
    let config = packages_stav::load(&path).unwrap();
    assert_eq!(config.locked.get("zellij"), Some(&locked));

    fs::write(&path, ZELLIJ.replace("tar.gz", "tar.xz")).unwrap();
    let config = packages_stav::load(&path).unwrap();
    assert_eq!(config.locked.get("zellij"), None);
}

#[test]
fn a_recipe_with_its_own_version_is_locked_at_it() {
    let dir = TempDir::new().unwrap();
    let pinned = |version: &str| {
        ZELLIJ.replace(
            "  update = github",
            &format!("  version = \"{version}\"\n  update = github"),
        )
    };
    let path = entry(&dir, &pinned("0.40.0"));
    let locked = Locked {
        version: "0.40.0".to_owned(),
        repo: None,
        pkg_id: None,
        family: None,
        url: Some("https://example.com/v0.40.0/zellij.tar.gz".to_owned()),
        bsum: Some("abc".to_owned()),
        layout: None,
    };
    let read = packages_stav::load(&path).unwrap().resolved_packages();
    packages_stav::record(&path, &[("zellij".to_owned(), locked.clone())], &read).unwrap();
    let config = packages_stav::load(&path).unwrap();
    assert_eq!(config.locked.get("zellij"), Some(&locked));

    fs::write(&path, pinned("0.41.0")).unwrap();
    let config = packages_stav::load(&path).unwrap();
    assert_eq!(config.locked.get("zellij"), None);
}

#[test]
fn where_the_version_goes_is_part_of_the_digest() {
    let dir = TempDir::new().unwrap();
    let with = packages_stav::load(&entry(&dir, ZELLIJ)).unwrap();
    let without =
        packages_stav::load(&entry(&dir, &ZELLIJ.replace("v#{self.version}/", "v/"))).unwrap();
    assert_ne!(
        recipe(&with, "zellij").digest(),
        recipe(&without, "zellij").digest()
    );
}

#[test]
fn a_path_with_the_version_in_it_is_valid_before_the_version_is_known() {
    let dir = TempDir::new().unwrap();
    let text = ZELLIJ.replace(
        r#"root    = "zellij-#{self.version}""#,
        r#"root    = "zellij/#{self.version}/linux""#,
    );
    let config = packages_stav::load(&entry(&dir, &text)).unwrap();
    let at = recipe(&config, "zellij").at("1.0").unwrap();
    assert_eq!(at.artifact(host_arch()).unwrap().1.root, "zellij/1.0/linux");
}

#[test]
fn an_empty_version_is_refused() {
    let dir = TempDir::new().unwrap();
    let text = ZELLIJ.replace("  update = github", "  version = \"\"\n  update = github");
    let err = packages_stav::load(&entry(&dir, &text)).unwrap_err();
    assert!(err.to_string().contains("a version is not empty"), "{err}");
}

#[test]
fn recipes_from_different_files_compare_by_what_they_declare() {
    let one = TempDir::new().unwrap();
    let two = TempDir::new().unwrap();
    let a = packages_stav::load(&entry(&one, ZELLIJ)).unwrap();
    let b = packages_stav::load(&entry(&two, ZELLIJ)).unwrap();
    assert_eq!(recipe(&a, "zellij"), recipe(&b, "zellij"));
}
