use std::fs;

use soar_config::packages::PackagesConfig;
use soar_utils::path::home_dir;

use super::*;

#[test]
fn sandbox_paths_expand_after_defaults_and_recipe_evaluation() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("soar.stav");
    let source = r#"
import "soar/host" as host

defaults {
  sandbox {
    require = true
    fs_read = ["$HOME/shared"]
    fs_write = ["${HOME}/cache"]
  }
}
package tool {
  sandbox {
    network = true
    fs_read = ["${HOME}/headers"]
    fs_write = ["$HOME/output"]
  }
  hooks { post_install = "echo $HOME ${PKG_NAME}" }
  build { commands = ["echo ${NPROC} $INSTALL_DIR"] }
}
recipe other {
  update = github(repo = "owner/other")
  sandbox {
    fs_read = ["${HOME}/sdk/#{self.version}"]
    fs_write = ["$HOME/build/#{self.version}"]
  }
  artifact main {
    arch = host.arch
    url = "https://example.com/other"
  }
}
"#;
    fs::write(&path, source).unwrap();
    let packages = PackagesConfig::load(path.to_str())
        .unwrap()
        .resolved_packages();
    let tool = packages.iter().find(|p| p.name == "tool").unwrap();
    let settings = tool.sandbox.as_ref().unwrap();
    let sandbox = resolved_sandbox(Some(settings), false).unwrap();
    let home = home_dir();
    assert_eq!(sandbox.fs_read, [home.join("shared"), home.join("headers")]);
    assert_eq!(sandbox.fs_write, [home.join("cache"), home.join("output")]);
    assert!(sandbox.required && sandbox.network.allow_all);
    assert_eq!(settings.fs_read, ["$HOME/shared", "${HOME}/headers"]);
    assert_eq!(settings.fs_write, ["${HOME}/cache", "$HOME/output"]);
    assert_eq!(
        tool.hooks.as_ref().unwrap().post_install.as_deref(),
        Some("echo $HOME ${PKG_NAME}")
    );
    assert_eq!(
        tool.build.as_ref().unwrap().commands,
        ["echo ${NPROC} $INSTALL_DIR"]
    );

    let other = packages.iter().find(|p| p.name == "other").unwrap();
    let at = other.recipe.as_ref().unwrap().at("2.0").unwrap();
    let merged = SandboxConfig::merge(other.sandbox.as_ref(), at.sandbox.as_ref());
    let sandbox = resolved_sandbox(merged.as_ref(), true).unwrap();
    assert_eq!(sandbox.fs_read, [home.join("shared"), home.join("sdk/2.0")]);
    assert_eq!(
        sandbox.fs_write,
        [home.join("cache"), home.join("build/2.0")]
    );
    assert!(sandbox.required && !sandbox.network.allow_all);
    assert_eq!(fs::read_to_string(path).unwrap(), source);
}

#[test]
fn invalid_sandbox_paths_fail_in_the_selected_pass() {
    let settings = SandboxConfig {
        fs_read: vec!["$HOME/ok".into()],
        fs_write: vec!["${SOAR_ABSENT_SANDBOX_TEST}/out".into()],
        ..Default::default()
    };
    for (system, variable) in [
        (false, "SOAR_ABSENT_SANDBOX_TEST"),
        (true, "SOAR_SYSTEM_ABSENT_SANDBOX_TEST"),
    ] {
        let err = resolved_sandbox(Some(&settings), system)
            .unwrap_err()
            .to_string();
        assert!(
            err.contains("sandbox.fs_write") && err.contains(&format!("'{variable}'")),
            "{err}"
        );
    }

    let settings = SandboxConfig {
        fs_read: vec!["${UNCLOSED".into()],
        ..Default::default()
    };
    let err = resolved_sandbox(Some(&settings), false)
        .unwrap_err()
        .to_string();
    assert!(
        err.contains("sandbox.fs_read") && err.contains("Unclosed"),
        "{err}"
    );
}
