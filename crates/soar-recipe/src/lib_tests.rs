use std::{fs, path::Path};

use tempfile::TempDir;

use super::*;

const FIXTURE: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/gh");

/// Copies the gh fixture into a fresh directory, with `edit` applied to the
/// recipe and `pin` written as the pin of 2.106.0.
fn fixture(name: &str, edit: impl Fn(String) -> String, pin: Option<&str>) -> TempDir {
    let dir = tempfile::Builder::new()
        .prefix(&format!("soar-recipe-{name}-"))
        .tempdir()
        .unwrap();
    let recipe = fs::read_to_string(Path::new(FIXTURE).join(PACKAGE_FILE)).unwrap();
    fs::write(dir.path().join(PACKAGE_FILE), edit(recipe)).unwrap();
    let original = fs::read_to_string(Path::new(FIXTURE).join("2.106.0.pin.stav")).unwrap();
    fs::write(
        dir.path().join("2.106.0.pin.stav"),
        pin.unwrap_or(&original),
    )
    .unwrap();
    dir
}

fn known() -> Known {
    Known {
        packages: vec!["gh".to_owned(), "git".to_owned()],
        maintainers: vec!["qaidvoid".to_owned()],
    }
}

fn eval(dir: &Path) -> Result<Evaluated, Diagnostics> {
    evaluate(
        &disk_host(known()),
        dir,
        "2.106.0",
        Some(&dir.join("2.106.0.pin.stav")),
    )
}

fn error_of(dir: &Path) -> String {
    let Err(err) = eval(dir) else {
        panic!("the recipe evaluates");
    };
    err.to_string()
}

#[test]
fn evaluates_a_pinned_version() {
    let package = package(&eval(Path::new(FIXTURE)).unwrap()).unwrap();
    assert_eq!(package.version, "2.106.0");
    assert_eq!(
        package.source.as_deref(),
        Some("https://github.com/cli/cli")
    );
    let x86 = &package.artifacts["x86_64"];
    assert_eq!(x86.arch, Arch::X86_64);
    assert_eq!(x86.root, "gh_2.106.0_linux_amd64");
    assert_eq!(x86.size, Some(15101741));
    assert_eq!(package.artifacts["aarch64"].arch, Arch::Aarch64);
}

#[test]
fn a_stale_pin_conflicts_with_the_recipe() {
    let dir = fixture(
        "stale",
        |r| r.replace("v#{self.version}", "#{self.version}"),
        None,
    );
    assert!(error_of(dir.path()).contains("E0501"));
}

#[test]
fn a_pin_cannot_add_an_artifact() {
    let pin = "artifact riscv64 {\n  arch = riscv64\n  url = \"https://github.com/cli/cli/releases/download/v2.106.0/gh_2.106.0_linux_riscv64.tar.gz\"\n}\n";
    let problems = |dir: &Path| {
        let mut problems = Vec::new();
        repo::load_recipe(&disk_host(known()), dir, "gh", &mut problems);
        problems
            .iter()
            .map(ToString::to_string)
            .collect::<Vec<_>>()
            .join("\n")
    };

    let dir = fixture("arch", |r| r, Some(pin));
    let found = problems(dir.path());
    assert!(found.contains("adds artifact `riscv64`"), "{found}");

    let with_riscv = |r: String| r.replace("[x86_64, aarch64]", "[x86_64, aarch64, riscv64]");
    let dir = fixture("arch-declared", with_riscv, Some(pin));
    assert_eq!(problems(dir.path()), "");
}

#[test]
fn licenses_must_be_spdx() {
    let dir = fixture("license", |r| r.replace("\"MIT\"", "\"GPL-3.0\""), None);
    assert!(error_of(dir.path()).contains("not an SPDX expression"));
}

#[test]
fn categories_must_be_freedesktop() {
    let dir = fixture(
        "category",
        |r| r.replace("ConsoleOnly", "Consoleonly"),
        None,
    );
    let error = error_of(dir.path());
    assert!(error.contains("E0450"), "{error}");
    assert!(error.contains("ConsoleOnly"), "{error}");
}

#[test]
fn install_paths_stay_inside() {
    let dir = fixture(
        "escape",
        |r| r.replace("\"bin/gh\"    =", "\"../gh\"    ="),
        None,
    );
    assert!(error_of(dir.path()).contains("install paths stay inside the archive"));
}

#[test]
fn the_root_stays_inside_the_archive() {
    let dir = fixture("root", |r| r.replace("root = \"gh_", "root = \"/gh_"), None);
    assert!(error_of(dir.path()).contains("the root stays inside the archive"));
}

#[test]
fn paths_are_written_one_way() {
    let link = |r: String| {
        r.replace(
            "    install {",
            "    links { \"bin//alias\" = \"gh\" }\n    install {",
        )
    };
    let dir = fixture("spelling", link, None);
    assert!(error_of(dir.path()).contains("links stay inside the package"));

    let extra =
        |r: String| format!("{r}\nextra \"/LICENSE\" {{ url = \"https://example.org/L\" }}\n");
    let dir = fixture("extra", extra, None);
    assert!(error_of(dir.path()).contains("extras stay inside the package"));
}

#[test]
fn unknown_dependencies_are_refused() {
    let dir = fixture(
        "depends",
        |r| format!("{r}\ndepends = [git, \"7zp\"]\n"),
        None,
    );
    let err = error_of(dir.path());
    assert!(err.contains("E0450"), "{err}");
    assert!(err.contains("7zp"), "{err}");
    assert!(!err.contains("`git`"), "{err}");
}

#[test]
fn finds_pins() {
    let found = pins(Path::new(FIXTURE)).unwrap();
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].0, "2.106.0");
}

#[test]
fn writes_interfaces() {
    let [(_, package), (_, maintainers)] = interfaces();
    assert!(package.contains("#! root Package"));
    assert!(package.contains("#! values-from Maintainer labels ../maintainers.stav maintainer"));
    assert!(package.contains("#! values-from Pkg paths ../packages/*/package.stav"));
    assert!(package.contains("#! values Category 2DGraphics"));
    assert!(package.contains("struct Artifact"));
    assert!(maintainers.contains("#! root Maintainers"));
}

#[test]
fn reads_maintainers() {
    let fixtures = Path::new(FIXTURE).parent().unwrap();
    let people = maintainers(stav_caps::DiskLoader::default(), fixtures).unwrap();
    assert_eq!(people["qaidvoid"].github.as_deref(), Some("QaidVoid"));
}

#[test]
fn unknown_maintainers_are_refused() {
    let host = disk_host(Known {
        maintainers: vec!["someone_else".to_owned()],
        ..known()
    });
    let dir = Path::new(FIXTURE);
    let Err(err) = evaluate(&host, dir, "2.106.0", Some(&dir.join("2.106.0.pin.stav"))) else {
        panic!("an unknown maintainer was accepted");
    };
    assert!(format!("{err:?}").contains("E0450"), "{err:?}");
}

#[test]
fn an_attribute_set_twice_in_one_body_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let recipe = fs::read_to_string(Path::new(FIXTURE).join(PACKAGE_FILE)).unwrap();
    let doubled = recipe.replacen("license", "license     = \"MIT\"\nlicense", 1);
    fs::write(dir.path().join(PACKAGE_FILE), doubled).unwrap();
    let Err(err) = evaluate(&disk_host(known()), dir.path(), "2.106.0", None) else {
        panic!("a repeated attribute was accepted");
    };
    assert!(format!("{err:?}").contains("E0310"), "{err:?}");
}

#[test]
fn interfaces_ask_for_unique_attributes() {
    let [(_, package), (_, maintainers)] = interfaces();
    assert!(package.contains("#! unique-attributes"));
    assert!(maintainers.contains("#! unique-attributes"));
}
