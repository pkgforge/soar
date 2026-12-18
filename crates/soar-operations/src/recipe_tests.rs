use std::{fs, path::Path};

use soar_config::packages::{Locked, PackagesConfig};
use tempfile::TempDir;

use super::*;

fn declared(text: &str, locked: Option<Locked>) -> (TempDir, ResolvedPackage) {
    let dir = TempDir::new().unwrap();
    let entry = dir.path().join("soar.stav");
    fs::write(&entry, format!("import \"soar/host\" as host\n\n{text}")).unwrap();
    let config = PackagesConfig::load(Some(entry.to_str().unwrap())).unwrap();
    let mut pkg = config.resolved_packages().remove(0);
    pkg.locked = locked;
    (dir, pkg)
}

fn plan_of(pkg: &ResolvedPackage, newest: bool) -> Result<Package, String> {
    plan(pkg, pkg.recipe.as_deref().unwrap(), newest).map(|(package, _)| package)
}

#[test]
fn a_named_version_installs_its_artifact() {
    let (_dir, pkg) = declared(
        r#"
recipe tool {
  version     = "1.2.0"
  description = "A tool"
  update      = github(repo = "owner/tool")
  artifact main {
    arch    = host.arch
    url     = "https://example.com/v#{self.version}/tool.tar.gz"
    root    = "tool-#{self.version}"
    install = { "tool" = "bin/tool" }
    links   = { "bin/t" = "tool" }
    blake3  = "abc"
  }
  extra "LICENSE" {
    url = "https://example.com/LICENSE"
  }
}
"#,
        None,
    );

    let package = plan_of(&pkg, false).unwrap();
    assert_eq!(package.repo_name, "local");
    assert_eq!(package.pkg_name, "tool");
    assert_eq!(package.version, "1.2.0");
    assert_eq!(
        package.download_url,
        "https://example.com/v1.2.0/tool.tar.gz"
    );
    assert_eq!(package.bsum.as_deref(), Some("abc"));
    assert_eq!(package.description, "A tool");
    let files = package.files.unwrap();
    assert_eq!(files.len(), 1);
    assert_eq!(files[0].source, "tool-1.2.0/tool");
    assert_eq!(files[0].to, "bin/tool");
    assert_eq!(files[0].alias, ["bin/t"]);
    let extra = package.extra.unwrap();
    assert_eq!(extra[0].to, "LICENSE");
    assert_eq!(extra[0].url, "https://example.com/LICENSE");
}

#[test]
fn the_lock_gives_the_version_url_and_checksum() {
    let locked = Locked {
        version: "2.0.0".to_owned(),
        repo: None,
        pkg_id: None,
        family: None,
        url: Some("https://example.com/tool-2.0.0-linux.tar.gz".to_owned()),
        bsum: Some("def".to_owned()),
        layout: None,
    };
    let (_dir, pkg) = declared(
        r#"
recipe tool {
  update = github(repo = "owner/tool")
  artifact main {
    arch  = host.arch
    asset = "tool-*-linux.tar.gz"
  }
}
"#,
        Some(locked),
    );

    let package = plan_of(&pkg, false).unwrap();
    assert_eq!(package.version, "2.0.0");
    assert_eq!(
        package.download_url,
        "https://example.com/tool-2.0.0-linux.tar.gz"
    );
    assert_eq!(package.bsum.as_deref(), Some("def"));
    assert!(package.files.is_none());
}

#[test]
fn a_locked_checksum_only_holds_for_the_locked_url() {
    let locked = Locked {
        version: "2.0.0".to_owned(),
        repo: None,
        pkg_id: None,
        family: None,
        url: Some("https://example.com/old.tar.gz".to_owned()),
        bsum: Some("def".to_owned()),
        layout: None,
    };
    let (_dir, pkg) = declared(
        r#"
recipe tool {
  update = github(repo = "owner/tool")
  artifact main {
    arch = host.arch
    url  = "https://example.com/tool-#{self.version}.tar.gz"
  }
}
"#,
        Some(locked),
    );

    let package = plan_of(&pkg, false).unwrap();
    assert_eq!(
        package.download_url,
        "https://example.com/tool-2.0.0.tar.gz"
    );
    assert_eq!(package.bsum, None);
}

#[test]
fn an_extra_needs_a_url() {
    let (_dir, pkg) = declared(
        r#"
recipe tool {
  version = "1.0"
  update  = github(repo = "owner/tool")
  artifact main {
    arch = host.arch
    url  = "https://example.com/tool"
  }
  extra "LICENSE" {
    repo = "https://github.com/owner/tool"
    path = "LICENSE"
  }
}
"#,
        None,
    );

    let err = plan_of(&pkg, false).unwrap_err();
    assert!(err.contains("extra `LICENSE` needs a `url`"), "{err}");
}

#[test]
fn a_download_must_come_from_the_web() {
    let (_dir, pkg) = declared(
        r#"
recipe tool {
  version = "1.0"
  update  = github(repo = "owner/tool")
  artifact main {
    arch = host.arch
    url  = "file:///srv/tool"
  }
}
"#,
        None,
    );

    let err = plan_of(&pkg, false).unwrap_err();
    assert!(err.contains("not a web URL"), "{err}");
}

#[test]
fn checksums_are_compared_in_lowercase() {
    let (_dir, pkg) = declared(
        r#"
recipe tool {
  version = "1.0"
  update  = github(repo = "owner/tool")
  artifact main {
    arch   = host.arch
    url    = "https://example.com/tool"
    blake3 = " ABC "
  }
}
"#,
        None,
    );

    assert_eq!(plan_of(&pkg, false).unwrap().bsum.as_deref(), Some("abc"));
}

#[test]
fn hooks_read_the_version_that_installs() {
    let locked = Locked {
        version: "2.0".to_owned(),
        repo: None,
        pkg_id: None,
        family: None,
        url: Some("https://example.com/tool".to_owned()),
        bsum: None,
        layout: None,
    };
    let (_dir, pkg) = declared(
        r#"
recipe tool {
  update = github(repo = "owner/tool")
  hooks { post_install = "echo #{self.version}" }
  artifact main {
    arch = host.arch
    url  = "https://example.com/tool"
  }
}
"#,
        Some(locked),
    );

    let (package, at) = plan(&pkg, pkg.recipe.as_deref().unwrap(), false).unwrap();
    let install = target(&pkg, package, &at, None);
    let hooks = install.hooks.unwrap();
    assert_eq!(hooks.post_install.as_deref(), Some("echo 2.0"));
}

#[test]
fn an_install_is_in_place_only_with_the_layout_of_the_recipe() {
    let locked = Locked {
        version: "1.0".to_owned(),
        repo: None,
        pkg_id: None,
        family: None,
        url: Some("https://example.com/tool.tar.gz".to_owned()),
        bsum: Some("abc".to_owned()),
        layout: None,
    };
    let recipe = |command: &str| {
        format!(
            r#"
recipe tool {{
  update = github(repo = "owner/tool")
  artifact main {{
    arch    = host.arch
    url     = "https://example.com/tool.tar.gz"
    install = {{ "tool" = "bin/{command}" }}
  }}
}}
"#
        )
    };
    let (_old, old) = declared(&recipe("oldcmd"), Some(locked.clone()));
    let (_new, new) = declared(&recipe("newcmd"), Some(locked));
    let old = plan_of(&old, false).unwrap();
    let new = plan_of(&new, false).unwrap();
    let unchecked = Package {
        bsum: None,
        ..old.clone()
    };
    let at = |package: &Package| format!("/packages/{}", crate::install::install_dir_name(package));

    let packages = Path::new("/packages");

    assert!(crate::install::installs_into(&at(&old), &old, packages));
    assert!(crate::install::installs_into(
        &at(&unchecked),
        &old,
        packages
    ));
    assert!(!crate::install::installs_into(&at(&old), &new, packages));
    assert!(!crate::install::installs_into(
        &at(&old),
        &old,
        Path::new("/other/packages")
    ));
}

#[test]
fn a_sha256_without_a_blake3_is_refused() {
    let (_dir, pkg) = declared(
        r#"
recipe tool {
  version = "1.0"
  update  = github(repo = "owner/tool")
  artifact main {
    arch   = host.arch
    url    = "https://example.com/tool"
    sha256 = "0000000000000000000000000000000000000000000000000000000000000000"
  }
}
"#,
        None,
    );

    let err = plan_of(&pkg, false).unwrap_err();
    assert!(err.contains("sha256"), "{err}");
}

#[test]
fn removal_hooks_read_the_installed_version() {
    let (dir, _) = declared(
        r#"
recipe tool {
  update = github(repo = "owner/tool")
  hooks { pre_remove = "echo #{self.version}" }
  artifact main {
    arch = host.arch
    url  = "https://example.com/tool"
  }
}
"#,
        None,
    );
    let entry = dir.path().join("soar.stav");
    let declared = crate::utils::declared_hooks(Some(entry.to_str().unwrap())).unwrap();

    let (hooks, _) = declared.of("tool", "local", "2.0").unwrap();
    assert_eq!(hooks.unwrap().pre_remove.as_deref(), Some("echo 2.0"));
}

#[test]
fn removal_hooks_of_another_version_than_the_named_one_are_not_guessed() {
    let (dir, _) = declared(
        r#"
recipe tool {
  version = "2.0"
  update  = github(repo = "owner/tool")
  hooks { pre_remove = "echo #{self.version}" }
  artifact main {
    arch = host.arch
    url  = "https://example.com/tool"
  }
}
"#,
        None,
    );
    let entry = dir.path().join("soar.stav");
    let declared = crate::utils::declared_hooks(Some(entry.to_str().unwrap())).unwrap();

    let (hooks, _) = declared.of("tool", "local", "2.0").unwrap();
    assert_eq!(hooks.unwrap().pre_remove.as_deref(), Some("echo 2.0"));
    assert!(declared.of("tool", "local", "1.0").is_err());
}

#[test]
fn a_recipe_without_a_pre_remove_hook_removes_any_version() {
    let (dir, _) = declared(
        r#"
recipe tool {
  version = "2.0"
  update  = github(repo = "owner/tool")
  hooks { post_install = "echo #{self.version}" }
  artifact main {
    arch = host.arch
    url  = "https://example.com/tool"
  }
}
"#,
        None,
    );
    let entry = dir.path().join("soar.stav");
    let declared = crate::utils::declared_hooks(Some(entry.to_str().unwrap())).unwrap();

    let (hooks, _) = declared.of("tool", "local", "1.0").unwrap();
    assert!(hooks.is_none());
}

#[test]
fn an_update_keeps_the_locked_checksum_of_a_named_version() {
    let text = r#"
recipe tool {
  version = "1.0"
  update  = github(repo = "owner/tool")
  artifact main {
    arch = host.arch
    url  = "https://example.com/tool"
  }
}
"#;
    let locked = Locked {
        version: "1.0".to_owned(),
        repo: None,
        pkg_id: None,
        family: None,
        url: Some("https://example.com/tool".to_owned()),
        bsum: Some("aa".to_owned()),
        layout: None,
    };
    let (_dir, pkg) = declared(text, Some(locked));

    assert_eq!(plan_of(&pkg, true).unwrap().bsum.as_deref(), Some("aa"));
}

#[test]
fn a_recipe_gives_no_hooks_to_an_install_from_a_repository() {
    let (dir, _) = declared(
        r#"
recipe tool {
  version = "1.0"
  update  = github(repo = "owner/tool")
  hooks { pre_remove = "echo recipe" }
  artifact main {
    arch = host.arch
    url  = "https://example.com/tool"
  }
}
"#,
        None,
    );
    let entry = dir.path().join("soar.stav");
    let declared = crate::utils::declared_hooks(Some(entry.to_str().unwrap())).unwrap();

    let (hooks, sandbox) = declared.of("tool", "soarpkgs", "1.0").unwrap();
    assert!(hooks.is_none() && sandbox.is_none());
}

#[test]
fn a_recipe_reads_its_profile_and_sandbox_at_the_version_it_installs() {
    let (dir, pkg) = declared(
        r#"
defaults { sandbox { fs_write = ["/srv/shared"] } }

recipe tool {
  update  = github(repo = "owner/tool")
  profile = "tool-#{self.version}"
  hooks { pre_remove = "echo #{self.version}" }
  sandbox { fs_write = ["/srv/tool-#{self.version}"] }
  artifact main {
    arch = host.arch
    url  = "https://example.com/tool-#{self.version}"
  }
}
"#,
        None,
    );
    let at = pkg.recipe.as_deref().unwrap().at("2.0").unwrap();

    let resolved = crate::recipe::at_version(&pkg, &at);

    assert_eq!(resolved.profile.as_deref(), Some("tool-2.0"));
    let sandbox = resolved.sandbox.unwrap();
    assert_eq!(sandbox.fs_write, ["/srv/shared", "/srv/tool-2.0"]);

    let entry = dir.path().join("soar.stav");
    let declared = crate::utils::declared_hooks(Some(entry.to_str().unwrap())).unwrap();
    let (_, sandbox) = declared.of("tool", "local", "2.0").unwrap();
    assert_eq!(sandbox.unwrap().fs_write, ["/srv/shared", "/srv/tool-2.0"]);
}

#[test]
fn a_recipe_install_skips_the_arch_check_without_recording_an_exemption() {
    let (_dir, pkg) = declared(
        r#"
recipe tool {
  version = "1.0"
  update  = github(repo = "owner/tool")
  artifact main {
    arch = host.arch
    url  = "https://example.com/tool"
  }
}
"#,
        None,
    );

    let (package, at) = plan(&pkg, pkg.recipe.as_deref().unwrap(), false).unwrap();

    let target = target(&pkg, package, &at, None);
    assert!(target.skips_arch_check());
    assert!(!target.arch_exempt());
}
