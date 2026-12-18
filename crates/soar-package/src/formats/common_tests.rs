use std::{
    fs::{self, File},
    path::Path,
    time::SystemTime,
};

use soar_config::config::Config;
use tempfile::TempDir;

use super::{
    create_portable_link, desktop_command, exec_line, integrate_package, integrate_pending_package,
    link_icon, managed_icon_name, setup_portable_dir, symlink_desktop_with_config,
    symlink_icon_with_mode, with_wm_class,
};
use crate::traits::PackageExt;

/// An alias the shared bin directory holds is rewritten to that stable
/// path, so a GUI entry survives package upgrades. The alias must be
/// this package's own, resolving inside the install directory.
#[test]
fn a_shared_bin_alias_is_kept_as_the_command() {
    use std::os::unix::fs::symlink;

    let dir = TempDir::new().unwrap();
    let bin = dir.path().join("bin");
    fs::create_dir_all(&bin).unwrap();
    let target = dir.path().join("gui-binary");
    fs::write(&target, "elf").unwrap();
    symlink(&target, bin.join("tool-gui")).unwrap();

    let command = desktop_command(dir.path(), "tool-gui", &bin.to_string_lossy(), "tool");
    assert_eq!(command, bin.join("tool-gui").display().to_string());
}

/// Another package's command of the same name is never adopted.
#[test]
fn a_foreign_shared_alias_is_not_adopted() {
    use std::os::unix::fs::symlink;

    let dir = TempDir::new().unwrap();
    let other = TempDir::new().unwrap();
    let shared = other.path().join("shared-bin");
    fs::create_dir_all(shared.join("pkg")).unwrap();
    let target = shared.join("pkg/binary");
    fs::write(&target, "elf").unwrap();
    symlink(&target, shared.join("tool-gui")).unwrap();
    let bin = dir.path().join("bin");
    fs::create_dir_all(&bin).unwrap();

    assert_eq!(
        desktop_command(dir.path(), "tool-gui", &shared.to_string_lossy(), "tool"),
        format!("{}/tool", shared.display())
    );
}

/// Without a shared alias, an alias beside the binary in the install
/// directory is still kept.
#[test]
fn a_package_local_alias_is_kept_as_the_command() {
    use std::os::unix::fs::symlink;

    let dir = TempDir::new().unwrap();
    let bin = dir.path().join("bin");
    fs::create_dir_all(&bin).unwrap();
    symlink("/real/target", bin.join("tool-gui")).unwrap();
    let shared = dir.path().join("absent");

    let command = desktop_command(dir.path(), "tool-gui", &shared.to_string_lossy(), "tool");
    assert_eq!(command, bin.join("tool-gui").display().to_string());
}

/// A command no alias of the package carries falls back to the package
/// binary, and the default command is never re-derived.
#[test]
fn an_unknown_command_falls_back_to_the_package_binary() {
    let dir = TempDir::new().unwrap();
    let bin = dir.path().join("bin");
    fs::create_dir_all(&bin).unwrap();

    assert_eq!(
        desktop_command(dir.path(), "xdg-open", &bin.to_string_lossy(), "tool"),
        format!("{}/tool", bin.display())
    );
    assert_eq!(
        desktop_command(dir.path(), "tool", &bin.to_string_lossy(), "tool"),
        format!("{}/tool", bin.display())
    );
}

/// A command given by path is matched on its file name: a system binary
/// is never adopted, and an entry soar already rewrote keeps its alias.
#[test]
fn a_command_path_is_matched_on_its_file_name() {
    use std::os::unix::fs::symlink;

    let dir = TempDir::new().unwrap();
    let bin = dir.path().join("bin");
    fs::create_dir_all(&bin).unwrap();
    fs::write(bin.join("tool"), "elf").unwrap();
    symlink("tool", bin.join("tool-gui")).unwrap();
    let bin_path = bin.to_string_lossy();

    assert_eq!(
        desktop_command(dir.path(), "/bin/sh", &bin_path, "tool"),
        format!("{bin_path}/tool")
    );
    let rewritten = bin.join("tool-gui").display().to_string();
    assert_eq!(
        desktop_command(dir.path(), &rewritten, &bin_path, "tool"),
        rewritten
    );
}

struct TestPackage;

impl PackageExt for TestPackage {
    fn pkg_name(&self) -> &str {
        "desktop"
    }

    fn pkg_id(&self) -> Option<&str> {
        None
    }

    fn pkg_family(&self) -> Option<&str> {
        None
    }

    fn version(&self) -> &str {
        "3.5"
    }

    fn repo_name(&self) -> &str {
        "local"
    }
}

/// Writes `ENTRY` into a temporary install dir and integrates it, then
/// hands back what the rewritten desktop file ended up saying.
fn integrated_desktop(icon_name: Option<&str>) -> (TempDir, String) {
    let dir = TempDir::new().unwrap();
    let mut config = Config::default_config::<&str>(&[]);
    config.bin_path = Some(dir.path().join("bin").to_string_lossy().into_owned());
    config.desktop_path = Some(
        dir.path()
            .join("applications")
            .to_string_lossy()
            .into_owned(),
    );
    fs::create_dir_all(dir.path().join("applications")).unwrap();

    let real_path = dir.path().join("desktop.desktop");
    fs::write(&real_path, ENTRY).unwrap();
    symlink_desktop_with_config(
        dir.path(),
        &real_path,
        &TestPackage,
        icon_name,
        None,
        &config,
    )
    .unwrap();

    let content = fs::read_to_string(&real_path).unwrap();
    (dir, content)
}

#[test]
fn a_shipped_icon_is_referenced_by_its_managed_name() {
    let (_dir, content) = integrated_desktop(Some("noteboard"));
    assert!(content.contains("Icon=noteboard-soar"), "{content}");
}

#[test]
fn an_entry_with_no_shipped_icon_keeps_its_own_icon() {
    let (_dir, content) = integrated_desktop(None);
    assert!(content.contains("Icon=desktop"), "{content}");
    assert!(!content.contains("-soar"), "{content}");
}

/// An entry whose file is called `desktop`, while the app is not.
const ENTRY: &str = "\
[Desktop Entry]
Name[de]=NoteBoard Schreibtisch
Name=NoteBoard
Icon=desktop

[Desktop Action new-note]
Name=New Note
";

#[test]
fn an_icon_is_named_after_its_package() {
    assert_eq!(managed_icon_name("xed", "xed"), "xed");
    assert_eq!(managed_icon_name("tool", "gui"), "tool-gui");
    assert_eq!(
        managed_icon_name("gnome-text-editor", "org.gnome.TextEditor"),
        "gnome-text-editor-org.gnome.TextEditor"
    );
}

struct EvilPackage;

impl PackageExt for EvilPackage {
    fn pkg_name(&self) -> &str {
        "../evil"
    }

    fn pkg_id(&self) -> Option<&str> {
        None
    }

    fn pkg_family(&self) -> Option<&str> {
        None
    }

    fn version(&self) -> &str {
        "1.0"
    }

    fn repo_name(&self) -> &str {
        "local"
    }
}

#[test]
fn an_unsafe_icon_name_is_refused_before_any_file_is_touched() {
    // The source path does not exist: the name check runs first, so the
    // refusal must not depend on image processing succeeding.
    for name in ["../evil", "a/b"] {
        let err = symlink_icon_with_mode(
            Path::new("/nonexistent"),
            "/nonexistent/icon.png",
            name,
            false,
        )
        .unwrap_err();
        assert!(err.to_string().contains("unsafe name"), "{err}");
    }
}

#[test]
fn a_desktop_path_with_no_file_name_is_an_error_not_a_panic() {
    let dir = TempDir::new().unwrap();
    let mut config = Config::default_config::<&str>(&[]);
    config.desktop_path = Some(
        dir.path()
            .join("applications")
            .to_string_lossy()
            .into_owned(),
    );
    let err = symlink_desktop_with_config(
        dir.path(),
        dir.path().join(".."),
        &TestPackage,
        None,
        None,
        &config,
    )
    .unwrap_err();
    assert!(
        err.to_string()
            .contains("cannot determine desktop file name"),
        "{err}"
    );
}

#[test]
fn an_unsafe_package_name_is_refused_for_portable_links() {
    let dir = TempDir::new().unwrap();
    let err = create_portable_link(dir.path(), dir.path(), "../evil", "home").unwrap_err();
    assert!(err.to_string().contains("unsafe package name"), "{err}");
    assert!(!dir.path().join("evil.home").exists());
}

#[test]
fn portable_setup_refuses_an_unsafe_package_name() {
    let dir = TempDir::new().unwrap();
    let err = setup_portable_dir(
        dir.path().join("evil"),
        &EvilPackage,
        None,
        None,
        None,
        None,
        None,
    )
    .unwrap_err();
    assert!(err.to_string().contains("unsafe package name"), "{err}");
}

#[test]
fn a_symlinked_desktop_entry_is_rejected_and_left_untouched() {
    use std::os::unix::fs::symlink;
    let dir = TempDir::new().unwrap();
    let mut config = Config::default_config::<&str>(&[]);
    config.desktop_path = Some(
        dir.path()
            .join("applications")
            .to_string_lossy()
            .into_owned(),
    );
    fs::create_dir_all(dir.path().join("applications")).unwrap();

    let victim = dir.path().join("victim.desktop");
    fs::write(&victim, ENTRY).unwrap();
    let link = dir.path().join("evil.desktop");
    symlink(&victim, &link).unwrap();

    let err = symlink_desktop_with_config(dir.path(), &link, &TestPackage, None, None, &config)
        .unwrap_err();
    assert!(err.to_string().contains("not a regular file"), "{err}");
    assert_eq!(fs::read_to_string(&victim).unwrap(), ENTRY);
    assert!(
        fs::read_dir(dir.path().join("applications"))
            .unwrap()
            .next()
            .is_none(),
        "no link may be created for a rejected entry"
    );
}

#[test]
fn a_symlinked_icon_is_rejected_before_it_is_opened() {
    use std::os::unix::fs::symlink;
    let dir = TempDir::new().unwrap();
    let victim = dir.path().join("victim.dat");
    fs::write(&victim, b"not an image").unwrap();
    let link = dir.path().join("evil.png");
    symlink(&victim, &link).unwrap();

    let err = symlink_icon_with_mode(dir.path(), &link, "noteboard", false).unwrap_err();
    assert!(err.to_string().contains("not a regular file"), "{err}");
    assert_eq!(fs::read(&victim).unwrap(), b"not an image");
}

#[test]
fn a_read_only_desktop_entry_still_integrates() {
    use std::os::unix::fs::PermissionsExt;
    let dir = TempDir::new().unwrap();
    let mut config = Config::default_config::<&str>(&[]);
    config.bin_path = Some(dir.path().join("bin").to_string_lossy().into_owned());
    config.desktop_path = Some(
        dir.path()
            .join("applications")
            .to_string_lossy()
            .into_owned(),
    );
    fs::create_dir_all(dir.path().join("applications")).unwrap();

    // Renaming over the original needs write permission on the directory,
    // not on the file, so a read-only entry rewrites fine.
    let real_path = dir.path().join("desktop.desktop");
    fs::write(&real_path, ENTRY).unwrap();
    fs::set_permissions(&real_path, fs::Permissions::from_mode(0o444)).unwrap();
    symlink_desktop_with_config(
        dir.path(),
        &real_path,
        &TestPackage,
        Some("noteboard"),
        None,
        &config,
    )
    .unwrap();

    let content = fs::read_to_string(&real_path).unwrap();
    assert!(content.contains("Icon=noteboard-soar"), "{content}");
}

/// Shipped symlinks are skipped where they stand.
#[tokio::test]
async fn integration_skips_shipped_symlinks_and_leaves_targets_alone() {
    use std::os::unix::fs::symlink;
    let dir = TempDir::new().unwrap();
    let config = Config::default_config::<&str>(&[]);
    // The default binary path: content the format probe reads as unknown.
    fs::write(dir.path().join("desktop"), vec![0u8; 900]).unwrap();

    let victim_icon = dir.path().join("victim.dat");
    fs::write(&victim_icon, b"not an image").unwrap();
    symlink(&victim_icon, dir.path().join("evil.png")).unwrap();
    let victim_entry = dir.path().join("victim.txt");
    fs::write(&victim_entry, ENTRY).unwrap();
    symlink(&victim_entry, dir.path().join("evil.desktop")).unwrap();

    integrate_package(
        dir.path(),
        &TestPackage,
        None,
        None,
        None,
        None,
        None,
        None,
        true,
        &config,
    )
    .await
    .unwrap();

    assert_eq!(fs::read(&victim_icon).unwrap(), b"not an image");
    assert_eq!(fs::read_to_string(&victim_entry).unwrap(), ENTRY);
}

#[test]
fn a_foreign_file_at_the_desktop_destination_survives() {
    let dir = TempDir::new().unwrap();
    let mut config = Config::default_config::<&str>(&[]);
    config.bin_path = Some(dir.path().join("bin").to_string_lossy().into_owned());
    let applications = dir.path().join("applications");
    config.desktop_path = Some(applications.to_string_lossy().into_owned());
    fs::create_dir_all(&applications).unwrap();

    let real_path = dir.path().join("desktop.desktop");
    fs::write(&real_path, ENTRY).unwrap();
    let occupant = applications.join("desktop-soar.desktop");
    fs::write(&occupant, b"mine").unwrap();

    symlink_desktop_with_config(
        dir.path(),
        &real_path,
        &TestPackage,
        Some("noteboard"),
        None,
        &config,
    )
    .unwrap();
    assert_eq!(fs::read(&occupant).unwrap(), b"mine");
}

/// Only the child gets the temporary icons directory. Other tests can read
/// XDG_DATA_HOME in parallel, even if the child panics.
fn icon_test_root(test: &str) -> Option<std::path::PathBuf> {
    const CHILD: &str = "SOAR_TEST_ICON_CASE";
    if std::env::var(CHILD).as_deref() == Ok(test) {
        let root = std::env::current_dir().unwrap();
        assert_eq!(std::env::var_os("HOME").as_deref(), Some(root.as_os_str()));
        assert_eq!(
            soar_utils::path::icons_dir(false),
            root.join("data/icons/hicolor")
        );
        return Some(root);
    }

    let dir = TempDir::new().unwrap();
    let root = dir.path().canonicalize().unwrap();
    // The icon resolver reads XDG_DATA_HOME as a Unicode string.
    assert!(
        root.to_str().is_some(),
        "icon test requires a UTF-8 temporary directory: {root:?}"
    );
    let mut child = std::process::Command::new(std::env::current_exe().unwrap());
    child
        .arg("--exact")
        .arg(format!("formats::common::tests::{test}"))
        .current_dir(&root)
        .env("HOME", &root)
        .env("XDG_DATA_HOME", root.join("data"))
        .env("XDG_CONFIG_HOME", root.join("config"));
    // Soar takes its paths from these before its config.
    for (name, _) in std::env::vars_os() {
        if name.to_string_lossy().starts_with("SOAR_") {
            child.env_remove(name);
        }
    }
    child.env(CHILD, test);
    let status = child.status().unwrap();
    assert!(status.success(), "{test} failed: {status}");
    // An exact filter that matches zero tests also exits successfully.
    assert!(
        root.join("data/icons/hicolor").is_dir(),
        "{test} did not run"
    );
    None
}

#[test]
fn a_foreign_file_at_the_icon_destination_survives() {
    let Some(dir) = icon_test_root("a_foreign_file_at_the_icon_destination_survives") else {
        return;
    };
    // 64x64 is a supported dimension, so no rewrite happens: the test
    // pins the link step, not the normalization.
    let source = dir.join("noteboard.png");
    image::DynamicImage::ImageRgb8(image::RgbImage::new(64, 64))
        .save(&source)
        .unwrap();
    let occupant = dir.join("data/icons/hicolor/64x64/apps/noteboard-soar.png");
    fs::create_dir_all(occupant.parent().unwrap()).unwrap();
    fs::write(&occupant, b"mine").unwrap();

    let link = symlink_icon_with_mode(&dir, &source, "noteboard", false).unwrap();
    assert_eq!(link, None);
    assert_eq!(fs::read(&occupant).unwrap(), b"mine");
}

#[test]
fn an_svg_icon_is_linked_as_scalable() {
    let Some(dir) = icon_test_root("an_svg_icon_is_linked_as_scalable") else {
        return;
    };
    let source = dir.join("noteboard.svg");
    fs::write(&source, b"<svg xmlns=\"http://www.w3.org/2000/svg\"/>").unwrap();

    let link = symlink_icon_with_mode(&dir, &source, "noteboard", false)
        .unwrap()
        .unwrap();
    assert_eq!(
        link,
        dir.join("data/icons/hicolor/scalable/apps/noteboard-soar.svg")
    );
    assert_eq!(fs::read_link(&link).unwrap(), source);
}

/// Writes an SVG icon at `path`, creating its directory.
fn write_svg(path: &Path) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, b"<svg xmlns=\"http://www.w3.org/2000/svg\"/>").unwrap();
}

#[test]
fn an_icon_link_into_another_package_is_kept() {
    let Some(dir) = icon_test_root("an_icon_link_into_another_package_is_kept") else {
        return;
    };
    let link = dir.join("data/icons/hicolor/scalable/apps/dillo-soar.svg");
    fs::create_dir_all(link.parent().unwrap()).unwrap();
    let install = dir.join("packages/dillo-3.3.0-aaaaaaaaaaaa");
    let source = install.join("dillo.svg");
    write_svg(&source);

    for other in [
        "packages/mybrowser-1.0-bbbbbbbbbbbb/mybrowser.svg",
        "packages/dillo-nightly-1.0-cccccccccccc/dillo-nightly.svg",
        "packages/mybrowser-1.0-bbbbbbbbbbbb/dillo.svg",
        "other-root/dillo-3.2.0-dddddddddddd/dillo.svg",
    ] {
        let other = dir.join(other);
        write_svg(&other);
        fs::remove_file(&link).ok();
        std::os::unix::fs::symlink(&other, &link).unwrap();

        let linked = symlink_icon_with_mode(&install, &source, "dillo", false).unwrap();
        assert_eq!(linked, None);
        assert_eq!(fs::read_link(&link).unwrap(), other);
    }
}

#[test]
fn an_icon_link_into_another_version_or_nowhere_is_replaced() {
    let Some(dir) = icon_test_root("an_icon_link_into_another_version_or_nowhere_is_replaced")
    else {
        return;
    };
    let link = dir.join("data/icons/hicolor/scalable/apps/dillo-soar.svg");
    fs::create_dir_all(link.parent().unwrap()).unwrap();
    let install = dir.join("packages/dillo-3.3.0-aaaaaaaaaaaa");
    let source = install.join("dillo.svg");
    write_svg(&source);
    let old = dir.join("packages/dillo-3.2.0-bbbbbbbbbbbb/dillo.svg");
    write_svg(&old);
    let moved = dir.join("packages/dillo-3.1.0-cccccccccccc/share/dillo.svg");
    write_svg(&moved);

    for previous in [
        old,
        moved,
        dir.join("packages/gone-1.0-eeeeeeeeeeee/gone.svg"),
    ] {
        fs::remove_file(&link).ok();
        std::os::unix::fs::symlink(&previous, &link).unwrap();

        let linked = symlink_icon_with_mode(&install, &source, "dillo", false).unwrap();
        assert_eq!(linked.as_deref(), Some(link.as_path()));
        assert_eq!(fs::read_link(&link).unwrap(), source);
    }
}

#[test]
fn an_icon_name_too_long_for_a_file_is_not_linked() {
    let Some(dir) = icon_test_root("an_icon_name_too_long_for_a_file_is_not_linked") else {
        return;
    };
    fs::create_dir_all(dir.join("data/icons/hicolor")).unwrap();
    let source = dir.join("gui.svg");
    write_svg(&source);
    let pkg_name = "a".repeat(250);

    let linked = symlink_icon_with_mode(&dir, &source, &pkg_name, false).unwrap();
    assert_eq!(linked, None);
}

struct Named(&'static str);

impl PackageExt for Named {
    fn pkg_name(&self) -> &str {
        self.0
    }

    fn pkg_id(&self) -> Option<&str> {
        None
    }

    fn pkg_family(&self) -> Option<&str> {
        None
    }

    fn version(&self) -> &str {
        "1.0"
    }

    fn repo_name(&self) -> &str {
        "local"
    }
}

#[tokio::test]
async fn packages_sharing_an_app_name_keep_their_own_icons() {
    let Some(dir) = icon_test_root("packages_sharing_an_app_name_keep_their_own_icons") else {
        return;
    };
    let mut config = Config::default_config::<&str>(&[]);
    config.bin_path = Some(dir.join("bin").to_string_lossy().into_owned());
    config.desktop_path = Some(dir.join("applications").to_string_lossy().into_owned());
    config.desktop_integration = Some(true);

    for name in ["gnome-text-editor", "xed"] {
        let install = dir.join(format!("packages/{name}-1.0-aaaaaaaaaaaa"));
        write_svg(&install.join(format!("{name}.svg")));
        let mut bytes = [0; 809];
        bytes[..4].copy_from_slice(b"\x7fELF");
        let bin = install.join(name);
        fs::write(&bin, bytes).unwrap();
        fs::write(
            install.join(format!("{name}.desktop")),
            format!("[Desktop Entry]\nName=Text Editor\nExec={name}\nIcon={name}\n"),
        )
        .unwrap();

        integrate_pending_package(
            &install,
            &Named(name),
            Some(&bin),
            None,
            None,
            None,
            None,
            None,
            true,
            &config,
        )
        .await
        .unwrap()
        .keep();
    }

    for name in ["gnome-text-editor", "xed"] {
        let install = dir.join(format!("packages/{name}-1.0-aaaaaaaaaaaa"));
        let link = dir.join(format!("data/icons/hicolor/scalable/apps/{name}-soar.svg"));
        assert_eq!(
            fs::read_link(&link).unwrap(),
            install.join(format!("{name}.svg"))
        );
        let entry = fs::read_to_string(install.join(format!("{name}.desktop"))).unwrap();
        assert!(entry.contains(&format!("Icon={name}-soar\n")), "{entry}");
    }
}

#[test]
fn a_portable_target_holding_a_file_is_an_error_not_a_deletion() {
    let dir = TempDir::new().unwrap();
    let base = dir.path().join("portable");
    let target = dir.path().join("real");
    fs::write(&target, b"mine").unwrap();

    let err = create_portable_link(&base, &target, "pkg", "home").unwrap_err();
    assert!(!err.to_string().is_empty(), "{err}");
    assert_eq!(fs::read(&target).unwrap(), b"mine");
}

#[tokio::test]
async fn failed_portable_setup_restores_prior_links_without_touching_files() {
    use std::os::unix::fs::symlink;

    let dir = TempDir::new().unwrap();
    let config = Config::default_config::<&str>(&[]);
    let data = dir.path().join("data");
    let bin = dir.path().join("renamed.run");
    fs::write(&bin, b"\x7fELF\0\0\0\0RI\x02\0").unwrap();
    let home = bin.with_extension("home");
    let share = bin.with_extension("share");
    let cache = bin.with_extension("cache");
    let previous = "../old/./portable-home";
    symlink(previous, &home).unwrap();
    symlink(data.join("desktop.share"), &share).unwrap();
    fs::write(&cache, "not a link").unwrap();

    let result = integrate_package(
        dir.path(),
        &TestPackage,
        Some(&bin),
        data.to_str(),
        None,
        None,
        None,
        None,
        true,
        &config,
    )
    .await;
    assert!(result.is_err());
    assert!(data.join("desktop.config").is_dir());
    assert_eq!(fs::read_link(home).unwrap().as_os_str(), previous);
    assert!(!bin.with_extension("config").is_symlink());
    assert_eq!(fs::read_link(share).unwrap(), data.join("desktop.share"));
    assert_eq!(fs::read_to_string(cache).unwrap(), "not a link");
}

#[tokio::test]
async fn dropping_pending_portable_links_only_undoes_this_installs_writes() {
    use std::os::unix::fs::symlink;

    let dir = TempDir::new().unwrap();
    let config = Config::default_config::<&str>(&[]);
    let data = dir.path().join("data");
    let bin = dir.path().join("desktop");
    fs::write(&bin, b"\x7fELF\0\0\0\0RI\x02\0").unwrap();
    let home = bin.with_extension("home");
    let settings = bin.with_extension("config");
    let share = bin.with_extension("share");
    let cache = bin.with_extension("cache");
    symlink("../previous/home", &home).unwrap();
    symlink("../previous/config", &settings).unwrap();
    symlink("../previous/share", &share).unwrap();

    let pending = integrate_pending_package(
        dir.path(),
        &TestPackage,
        None,
        data.to_str(),
        None,
        None,
        None,
        None,
        true,
        &config,
    )
    .await
    .unwrap();
    for (link, kind) in [
        (&home, "home"),
        (&settings, "config"),
        (&share, "share"),
        (&cache, "cache"),
    ] {
        assert_eq!(
            fs::read_link(link).unwrap(),
            data.join(format!("desktop.{kind}"))
        );
    }
    fs::write(cache.join("mine"), "keep").unwrap();
    fs::remove_file(&settings).unwrap();
    symlink("../unrelated/dangling", &settings).unwrap();
    fs::remove_file(&share).unwrap();
    fs::write(&share, "not a link").unwrap();

    drop(pending);

    assert_eq!(fs::read_link(home).unwrap().as_os_str(), "../previous/home");
    assert_eq!(
        fs::read_link(settings).unwrap().as_os_str(),
        "../unrelated/dangling"
    );
    assert_eq!(fs::read_to_string(share).unwrap(), "not a link");
    assert!(!cache.is_symlink());
    assert_eq!(
        fs::read_to_string(data.join("desktop.cache/mine")).unwrap(),
        "keep"
    );
}

#[tokio::test]
async fn pending_portable_links_use_each_formats_actual_binary_and_suffix() {
    use crate::{APPIMAGE_MAGIC_BYTES, FLATIMAGE_MAGIC_BYTES, WRAPPE_MAGIC_BYTES};

    let config = Config::default_config::<&str>(&[]);
    for (magic, link, target) in [
        (&APPIMAGE_MAGIC_BYTES[..], "renamed.home", "desktop.home"),
        (
            &FLATIMAGE_MAGIC_BYTES[..],
            ".desktop.config",
            "desktop.config",
        ),
        (&WRAPPE_MAGIC_BYTES[..], ".desktop.wrappe", "desktop.wrappe"),
    ] {
        let dir = TempDir::new().unwrap();
        let data = dir.path().join("data");
        let bin = dir.path().join("renamed.run");
        let mut bytes = [0; 809];
        bytes[8..8 + magic.len()].copy_from_slice(magic);
        fs::write(&bin, bytes).unwrap();
        let pending = integrate_pending_package(
            dir.path(),
            &TestPackage,
            Some(&bin),
            data.to_str(),
            None,
            data.to_str(),
            None,
            None,
            true,
            &config,
        )
        .await
        .unwrap();
        let link = dir.path().join(link);
        assert_eq!(fs::read_link(&link).unwrap(), data.join(target));
        drop(pending);
        assert!(!link.is_symlink());
        assert!(data.join(target).is_dir());
    }
}

#[test]
fn a_command_with_no_arguments_ends_the_line() {
    assert_eq!(exec_line("Exec", "/old/bin", "/new/bin"), "Exec=/new/bin");
    assert_eq!(
        exec_line("TryExec", "/old/bin", "/new/bin"),
        "TryExec=/new/bin"
    );
}

#[test]
fn the_arguments_an_entry_carried_are_kept() {
    assert_eq!(
        exec_line("Exec", "/old/bin --flag %U", "/new/bin"),
        "Exec=/new/bin --flag %U"
    );
}

#[test]
fn a_placeholder_is_filled_where_it_stands() {
    assert_eq!(
        exec_line("Exec", "env FOO=1 {{pkg_path}} %F", "/new/bin"),
        "Exec=env FOO=1 /new/bin %F"
    );
}

#[test]
fn a_portable_directory_name_fits_a_file_name() {
    assert_eq!(
        super::portable_dir_name("tool", None, Some("example.com.app")),
        "tool-example.com.app"
    );
    let family = "f".repeat(300);
    let long = super::portable_dir_name("tool", None, Some(&family));
    assert!(long.len() <= 255, "{long}");
    assert_ne!(
        long,
        super::portable_dir_name("tool", None, Some(&"g".repeat(300)))
    );
}

#[test]
fn an_entry_without_a_wm_class_is_matched_by_its_upstream_name() {
    let dir = TempDir::new().unwrap();
    let mut config = Config::default_config::<&str>(&[]);
    config.bin_path = Some(dir.path().join("bin").to_string_lossy().into_owned());
    config.desktop_path = Some(
        dir.path()
            .join("applications")
            .to_string_lossy()
            .into_owned(),
    );
    fs::create_dir_all(dir.path().join("applications")).unwrap();
    let real_path = dir.path().join("desktop.desktop");
    fs::write(&real_path, ENTRY).unwrap();

    symlink_desktop_with_config(
        dir.path(),
        &real_path,
        &TestPackage,
        None,
        Some("org.example.NoteBoard"),
        &config,
    )
    .unwrap();

    let content = fs::read_to_string(&real_path).unwrap();
    let (entry, action) = content.split_once("[Desktop Action").unwrap();
    assert!(
        entry.contains("StartupWMClass=org.example.NoteBoard\n"),
        "{content}"
    );
    assert!(!action.contains("StartupWMClass"), "{content}");
}

#[test]
fn a_wm_class_goes_at_the_end_of_the_desktop_entry_group() {
    assert_eq!(
        with_wm_class(
            "[Desktop Entry]\nName=A\n\n[Desktop Action x]\nName=X\n",
            "a"
        ),
        "[Desktop Entry]\nName=A\nStartupWMClass=a\n\n[Desktop Action x]\nName=X\n"
    );
    assert_eq!(
        with_wm_class("[Desktop Entry]\nName=A", "a"),
        "[Desktop Entry]\nName=A\nStartupWMClass=a\n"
    );
    assert_eq!(
        with_wm_class("[Desktop Entry]\r\nName=A\r\n", "a"),
        "[Desktop Entry]\r\nName=A\r\nStartupWMClass=a\n"
    );
}

#[test]
fn an_entry_keeps_its_own_wm_class() {
    for entry in [
        "[Desktop Entry]\nStartupWMClass=upstream\n",
        "[Desktop Entry]\nStartupWMClass = upstream\n",
    ] {
        assert_eq!(with_wm_class(entry, "a"), entry);
    }
}

#[test]
fn a_wm_class_is_only_added_where_it_can_be_written() {
    let entry = "[Desktop Entry]\nName=A\n";
    for class in ["", "a\nExec=evil", "a\\b", " a", "a "] {
        assert_eq!(with_wm_class(entry, class), entry);
    }
    assert_eq!(with_wm_class("Name=A\n", "a"), "Name=A\n");
}

#[test]
fn an_indented_group_header_still_bounds_the_desktop_entry() {
    assert_eq!(
        with_wm_class(
            "[Desktop Entry]\nName=A\n  [Desktop Action x]\nName=X\n",
            "a"
        ),
        "[Desktop Entry]\nName=A\nStartupWMClass=a\n  [Desktop Action x]\nName=X\n"
    );
    assert_eq!(
        with_wm_class("  [Desktop Entry]\nName=A\n", "a"),
        "  [Desktop Entry]\nName=A\nStartupWMClass=a\n"
    );
}

/// Integrates a package whose binary has `magic` and which ships an entry
/// named `soar-test-wm-class.desktop`, and returns the entry soar wrote.
async fn walked_entry(magic: &[u8]) -> String {
    let dir = TempDir::new().unwrap();
    let mut config = Config::default_config::<&str>(&[]);
    config.bin_path = Some(dir.path().join("bin").to_string_lossy().into_owned());
    config.desktop_path = Some(
        dir.path()
            .join("applications")
            .to_string_lossy()
            .into_owned(),
    );
    config.desktop_integration = Some(true);
    fs::create_dir_all(dir.path().join("applications")).unwrap();
    let bin = dir.path().join("tool");
    let mut bytes = [0; 809];
    bytes[..4].copy_from_slice(b"\x7fELF");
    bytes[8..8 + magic.len()].copy_from_slice(magic);
    fs::write(&bin, bytes).unwrap();
    let entry = dir.path().join("soar-test-wm-class.desktop");
    fs::write(&entry, "[Desktop Entry]\nName=Tool\nExec=tool\n").unwrap();

    integrate_pending_package(
        dir.path(),
        &TestPackage,
        Some(&bin),
        None,
        None,
        None,
        None,
        None,
        true,
        &config,
    )
    .await
    .unwrap()
    .keep();
    fs::read_to_string(&entry).unwrap()
}

#[tokio::test]
async fn a_shipped_entry_is_matched_by_its_own_name() {
    let content = walked_entry(&[]).await;
    assert!(
        content.contains("StartupWMClass=soar-test-wm-class\n"),
        "{content}"
    );
}

#[tokio::test]
async fn an_entry_soar_wrote_for_an_appimage_gets_no_guessed_class() {
    let content = walked_entry(&crate::APPIMAGE_MAGIC_BYTES).await;
    assert!(!content.contains("StartupWMClass"), "{content}");
}

#[tokio::test]
async fn without_desktop_integration_only_portable_dirs_are_set_up() {
    let dir = TempDir::new().unwrap();
    let mut config = Config::default_config::<&str>(&[]);
    let applications = dir.path().join("applications");
    config.desktop_path = Some(applications.to_string_lossy().into_owned());
    fs::create_dir_all(&applications).unwrap();
    let bin = dir.path().join("desktop");
    let mut bytes = [0; 809];
    bytes[..4].copy_from_slice(b"\x7fELF");
    bytes[8..12].copy_from_slice(&crate::APPIMAGE_MAGIC_BYTES);
    fs::write(&bin, bytes).unwrap();
    let shipped = "[Desktop Entry]\nName=Tool\nExec=tool\n";
    let entry = dir.path().join("tool.desktop");
    fs::write(&entry, shipped).unwrap();
    let data = dir.path().join("data");

    integrate_pending_package(
        dir.path(),
        &TestPackage,
        Some(&bin),
        None,
        data.to_str(),
        None,
        None,
        None,
        false,
        &config,
    )
    .await
    .unwrap()
    .keep();

    assert_eq!(fs::read_dir(&applications).unwrap().count(), 0);
    assert_eq!(fs::read_to_string(&entry).unwrap(), shipped);
    assert_eq!(
        fs::read_link(bin.with_extension("home")).unwrap(),
        data.join("desktop.home")
    );
}

#[test]
fn the_portable_root_is_resolved_only_for_an_option_that_uses_it() {
    // The environment names the portable root before the configuration.
    if ["SOAR_PORTABLE_DIRS", "SOAR_TEST_UNSET_PORTABLE_ROOT"]
        .iter()
        .any(|var| std::env::var_os(var).is_some())
    {
        return;
    }
    let dir = TempDir::new().unwrap();
    let mut config = Config::default_config::<&str>(&[]);
    config.portable_dirs = Some("$SOAR_TEST_UNSET_PORTABLE_ROOT/portable".into());
    assert!(config.get_portable_dirs().is_err());
    let home = dir.path().join("home");
    let setup = |portable_home: Option<&str>| {
        let mut links = super::PendingPortableLinks::default();
        super::setup_portable_dir_with_config(
            dir.path().join("tool"),
            &TestPackage,
            None,
            portable_home,
            None,
            None,
            None,
            &config,
            &mut links,
        )
        .map(|()| links.keep())
    };

    setup(None).unwrap();
    setup(home.to_str()).unwrap();
    assert!(dir.path().join("tool.home").is_symlink());
    assert!(setup(Some("")).is_err());
}

/// The mtimes of the icon theme in `root` before and after integrating
/// `noteboard` from an install that holds `files`.
const SVG: &[u8] = b"<svg xmlns=\"http://www.w3.org/2000/svg\"/>";

/// A plain ELF program with no resources of its own.
fn elf_stub() -> Vec<u8> {
    let mut bytes = vec![0; 809];
    bytes[..4].copy_from_slice(b"\x7fELF");
    bytes
}

/// An onelf package whose stipplefs payload holds `files`, each named by its
/// path in the package, with `entrypoint` as its only entrypoint if given.
fn onelf_package(files: &[(&str, &[u8])], entrypoint: Option<&str>) -> Vec<u8> {
    use onelf_format::{
        Block, Entry, EntryKind, EntryPoint, EntryPointFlags, Flags, Footer, Manifest,
        ManifestHeader, WorkingDir, manifest::manifest_checksum,
    };
    use stipplefs::{
        read::Image,
        write::{Builder, Node, Options},
    };

    let mut builder = Builder::new(Options::default()).unwrap();
    for (i, (_, content)) in files.iter().enumerate() {
        let node = Node::File {
            content: content.to_vec(),
            mode: 0o644,
            uid: 0,
            gid: 0,
            link_group: None,
        };
        builder.insert(i.to_string().as_bytes(), node).unwrap();
    }
    let image = builder.build().unwrap();
    let image_view = Image::new(image.as_slice(), 0, image.len() as u64).unwrap();
    let reader = image_view.reader().unwrap();

    let mut strings = b"\0".to_vec();
    let mut add = |text: &str| {
        let at = strings.len() as u32;
        strings.extend_from_slice(text.as_bytes());
        strings.push(0);
        at
    };
    let mut entries = Vec::new();
    for (i, (path, content)) in files.iter().enumerate() {
        let ino = reader.resolve(i.to_string().as_bytes()).unwrap();
        entries.push(Entry {
            kind: EntryKind::File,
            parent: u32::MAX,
            name: add(path),
            mode: 0o644,
            mtime_secs: 0,
            mtime_nsec: 0,
            content_hash: [0; 32],
            blocks: vec![Block {
                payload_offset: 0,
                compressed_size: ino.into(),
                original_size: content.len() as u64,
                content_hash: [0; 32],
            }],
            symlink_target: 0,
        });
    }
    let entrypoints: Vec<EntryPoint> = entrypoint
        .map(|name| {
            EntryPoint {
                name: add(name),
                target_entry: 0,
                args: 0,
                working_dir: WorkingDir::Inherit,
                flags: EntryPointFlags::empty(),
            }
        })
        .into_iter()
        .collect();
    let manifest = Manifest {
        header: ManifestHeader {
            version: 3,
            entry_count: entries.len() as u32,
            string_table_size: strings.len() as u32,
            entrypoint_count: entrypoints.len() as u16,
            default_entrypoint: 0,
            lib_dir_count: 0,
            name_offset: 0,
            package_id: [0; 32],
            prefix_hash: [0; 32],
            footer_hash: [0; 32],
        },
        entrypoints,
        entries,
        lib_dir_offsets: vec![],
        string_table: strings,
    };
    let raw = manifest.serialize().unwrap();
    let compressed = zstd::bulk::compress(&raw, 3).unwrap();

    let mut package = elf_stub();
    let payload_offset = package.len() as u64;
    package.extend_from_slice(&image);
    let manifest_offset = package.len() as u64;
    package.extend_from_slice(&compressed);
    Footer {
        format_version: 1,
        flags: Flags::STIPPLE_PAYLOAD,
        manifest_offset,
        manifest_compressed: compressed.len() as u64,
        manifest_original: raw.len() as u64,
        payload_offset,
        payload_size: image.len() as u64,
        dict_offset: 0,
        dict_size: 0,
        manifest_checksum: manifest_checksum(&raw).unwrap(),
    }
    .write_to(&mut package)
    .unwrap();
    package
}

/// Integrates a package holding `files`, a desktop entry among them written
/// as bytes that are not UTF-8, and returns the mtime of the icon theme
/// before and after, and whether the integration succeeded.
async fn theme_mtime_after_integrating(
    root: &Path,
    files: &[&str],
    bin_bytes: &[u8],
) -> (SystemTime, SystemTime, bool) {
    let theme = root.join("data/icons/hicolor");
    // The size directory exists already, so linking an icon into it leaves
    // the theme directory as it was.
    fs::create_dir_all(theme.join("scalable/apps")).unwrap();
    let long_ago = SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(1_000_000);
    File::open(&theme).unwrap().set_modified(long_ago).unwrap();
    let mut config = Config::default_config::<&str>(&[]);
    config.desktop_path = Some(root.join("applications").to_string_lossy().into_owned());
    let install = root.join("packages/noteboard-1.0-aaaaaaaaaaaa");
    let bin = install.join("noteboard");
    fs::create_dir_all(&install).unwrap();
    fs::write(&bin, bin_bytes).unwrap();
    for file in files {
        if file.ends_with(".desktop") {
            fs::write(install.join(file), b"\xff\xfe").unwrap();
        } else {
            write_svg(&install.join(file));
        }
    }

    let integrated = integrate_pending_package(
        &install,
        &Named("noteboard"),
        Some(&bin),
        None,
        None,
        None,
        None,
        None,
        true,
        &config,
    )
    .await
    .map(|links| links.keep());

    (
        long_ago,
        fs::metadata(&theme).unwrap().modified().unwrap(),
        integrated.is_ok(),
    )
}

#[tokio::test]
async fn linking_an_icon_marks_the_icon_theme_changed() {
    let Some(dir) = icon_test_root("linking_an_icon_marks_the_icon_theme_changed") else {
        return;
    };

    let (before, after, integrated) =
        theme_mtime_after_integrating(&dir, &["noteboard.svg"], &elf_stub()).await;

    assert!(integrated);
    assert!(after > before);
}

#[tokio::test]
async fn an_icon_linked_before_a_failure_marks_the_icon_theme_changed() {
    let Some(dir) = icon_test_root("an_icon_linked_before_a_failure_marks_the_icon_theme_changed")
    else {
        return;
    };

    let (before, after, integrated) =
        theme_mtime_after_integrating(&dir, &["noteboard.svg", "noteboard.desktop"], &elf_stub())
            .await;

    assert!(!integrated, "the desktop entry was expected to fail");
    assert!(after > before);
}

#[tokio::test]
async fn an_install_without_an_icon_leaves_the_icon_theme_alone() {
    let Some(dir) = icon_test_root("an_install_without_an_icon_leaves_the_icon_theme_alone") else {
        return;
    };

    let (before, after, integrated) = theme_mtime_after_integrating(&dir, &[], &elf_stub()).await;

    assert!(integrated);
    assert_eq!(after, before);
}

#[tokio::test]
async fn an_icon_from_an_onelf_package_marks_the_icon_theme_changed() {
    let Some(dir) = icon_test_root("an_icon_from_an_onelf_package_marks_the_icon_theme_changed")
    else {
        return;
    };
    let package = onelf_package(&[(".onelf/icons/default.svg", SVG)], None);

    let (before, after, integrated) = theme_mtime_after_integrating(&dir, &[], &package).await;

    assert!(integrated);
    assert!(
        dir.join("data/icons/hicolor/scalable/apps/noteboard-soar.svg")
            .is_symlink()
    );
    assert!(after > before);
}

#[tokio::test]
async fn an_onelf_icon_linked_before_a_failed_desktop_entry_marks_the_icon_theme_changed() {
    let Some(dir) = icon_test_root(
        "an_onelf_icon_linked_before_a_failed_desktop_entry_marks_the_icon_theme_changed",
    ) else {
        return;
    };
    let package = onelf_package(
        &[
            (".onelf/desktop/default.desktop", b"\xff\xfe"),
            (".onelf/icons/default.svg", SVG),
        ],
        Some("noteboard"),
    );

    let (before, after, _) = theme_mtime_after_integrating(&dir, &[], &package).await;

    assert!(
        dir.join("data/icons/hicolor/scalable/apps/noteboard-soar.svg")
            .is_symlink()
    );
    assert!(after > before);
}

#[test]
fn a_failed_icon_link_counts_as_a_change_to_the_theme() {
    let dir = TempDir::new().unwrap();
    let mut changed = false;

    let linked = link_icon(
        dir.path(),
        &dir.path().join("tool.svg"),
        "tool",
        false,
        &mut changed,
    );

    assert!(linked.is_err());
    assert!(changed);
}
