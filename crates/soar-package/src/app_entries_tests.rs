use std::{fs, os::unix::fs::PermissionsExt, path::Path};

use tempfile::TempDir;

use super::*;

/// A desktop directory and two installs of an app, each with its program.
struct Fixture {
    root: TempDir,
}

impl Fixture {
    fn new() -> Self {
        let root = TempDir::new().unwrap();
        fs::create_dir_all(root.path().join("applications")).unwrap();
        for dir in ["packages/app-1", "packages/app-2"] {
            let dir = root.path().join(dir);
            fs::create_dir_all(&dir).unwrap();
            fs::write(dir.join("app"), "").unwrap();
            fs::write(dir.join("app.png"), "").unwrap();
        }
        Self {
            root,
        }
    }

    fn desktop(&self) -> PathBuf {
        self.root.path().join("applications")
    }

    fn install(&self, version: u8) -> PathBuf {
        self.root.path().join(format!("packages/app-{version}"))
    }

    fn write_entry(&self, name: &str, content: &str) -> PathBuf {
        let path = self.desktop().join(name);
        fs::write(&path, content).unwrap();
        path
    }
}

fn entry(exec: &str) -> String {
    format!("[Desktop Entry]\nType=Application\nName=App\nExec={exec}\n")
}

#[test]
fn an_entry_that_runs_a_program_in_the_install_is_its_own() {
    let fx = Fixture::new();
    let path = fx.write_entry(
        "App.desktop",
        &entry(&format!("\"{}/app\" %U", fx.install(1).display())),
    );

    let found = find(&fx.desktop(), &fx.install(1)).unwrap();

    assert_eq!(found.len(), 1);
    assert_eq!(found[0].path, path);
    assert!(find(&fx.desktop(), &fx.install(2)).unwrap().is_empty());
}

#[test]
fn an_entry_that_runs_a_command_by_name_or_from_elsewhere_belongs_to_no_install() {
    let fx = Fixture::new();
    fx.write_entry("by-name.desktop", &entry("app %U"));
    fx.write_entry("bin.desktop", &entry("/usr/bin/app"));
    fx.write_entry("relative.desktop", &entry("packages/app-1/app"));

    assert!(find(&fx.desktop(), &fx.install(1)).unwrap().is_empty());
}

#[test]
fn a_linked_entry_is_not_an_apps_own() {
    let fx = Fixture::new();
    let shipped = fx.install(1).join("app.desktop");
    fs::write(&shipped, entry(&format!("{}/app", fx.install(1).display()))).unwrap();
    std::os::unix::fs::symlink(&shipped, fx.desktop().join("app-soar.desktop")).unwrap();

    assert!(find(&fx.desktop(), &fx.install(1)).unwrap().is_empty());
}

#[test]
fn an_install_whose_name_extends_another_is_another_install() {
    let fx = Fixture::new();
    let longer = fx.root.path().join("packages/app-10");
    fs::create_dir_all(&longer).unwrap();
    fx.write_entry("App.desktop", &entry(&format!("{}/app", longer.display())));

    assert!(find(&fx.desktop(), &fx.install(1)).unwrap().is_empty());
}

#[test]
fn an_install_is_found_by_the_real_path_that_the_app_runs_from() {
    let fx = Fixture::new();
    let linked_root = fx.root.path().join("linked");
    std::os::unix::fs::symlink(fx.root.path().join("packages"), &linked_root).unwrap();
    let real = fs::canonicalize(fx.install(1)).unwrap();
    fx.write_entry("App.desktop", &entry(&format!("{}/app", real.display())));

    assert_eq!(
        find(&fx.desktop(), &linked_root.join("app-1"))
            .unwrap()
            .len(),
        1
    );
}

#[test]
fn a_program_run_through_env_is_the_one_after_the_variables() {
    let fx = Fixture::new();
    fx.write_entry(
        "App.desktop",
        &entry(&format!("env A=1 B=2 {}/app %U", fx.install(1).display())),
    );

    assert_eq!(find(&fx.desktop(), &fx.install(1)).unwrap().len(), 1);
}

#[test]
fn a_program_that_climbs_out_of_the_install_is_not_its_own() {
    let fx = Fixture::new();
    fx.write_entry(
        "App.desktop",
        &entry(&format!("{}/../app-2/app", fx.install(1).display())),
    );

    assert!(find(&fx.desktop(), &fx.install(1)).unwrap().is_empty());
}

#[test]
fn only_the_main_group_decides_whose_entry_it_is() {
    let fx = Fixture::new();
    fx.write_entry(
        "App.desktop",
        &format!(
            "[Desktop Entry]\nName=App\nExec=app\n\n[Desktop Action new]\nExec={}/app --new\n",
            fx.install(1).display()
        ),
    );

    assert!(find(&fx.desktop(), &fx.install(1)).unwrap().is_empty());
}

#[test]
fn exec_arguments_follow_the_quoting_of_the_specification() {
    assert_eq!(
        exec_args(r#""/opt/My App/run" --flag "say \"hi\"" %U"#).unwrap(),
        ["/opt/My App/run", "--flag", "say \"hi\"", "%U"]
    );
    // The string escapes come first, so a `\s` outside quotes separates.
    assert_eq!(
        exec_args(r"/opt/My\sApp/run").unwrap(),
        ["/opt/My", "App/run"]
    );
    assert_eq!(
        exec_args(r#""/opt/My\sApp/run""#).unwrap(),
        ["/opt/My App/run"]
    );
    assert_eq!(exec_args(r#""/opt/app"#), None);
}

#[test]
fn moving_points_every_path_of_the_entry_at_the_new_install() {
    let fx = Fixture::new();
    let (old, new) = (
        fx.install(1).display().to_string(),
        fx.install(2).display().to_string(),
    );
    let path = fx.write_entry(
        "App.desktop",
        &format!(
            "[Desktop Entry]\nName=App\nExec=\"{old}/app\" %U\nTryExec={old}/app\n\
             Icon={old}/app.png\nComment=Runs from {old}/app\n\n\
             [Desktop Action new]\nExec={old}/app --new\n"
        ),
    );
    fs::set_permissions(&path, fs::Permissions::from_mode(0o640)).unwrap();

    move_between(&fx.desktop(), &fx.install(1), &fx.install(2));

    assert_eq!(
        fs::read_to_string(&path).unwrap(),
        format!(
            "[Desktop Entry]\nName=App\nExec=\"{new}/app\" %U\nTryExec={new}/app\n\
             Icon={new}/app.png\nComment=Runs from {old}/app\n\n\
             [Desktop Action new]\nExec={new}/app --new\n"
        )
    );
    assert_eq!(
        fs::metadata(&path).unwrap().permissions().mode() & 0o777,
        0o640
    );
    assert_eq!(find(&fx.desktop(), &fx.install(2)).unwrap().len(), 1);
}

#[test]
fn moving_keeps_an_entry_whose_program_the_new_install_lacks() {
    let fx = Fixture::new();
    let content = entry(&format!("{}/app", fx.install(1).display()));
    let path = fx.write_entry("App.desktop", &content);
    let program = fx.install(2).join("app");
    let lacks: [&dyn Fn(); 3] = [
        &|| fs::remove_file(&program).unwrap(),
        &|| fs::create_dir(&program).unwrap(),
        &|| std::os::unix::fs::symlink("missing", &program).unwrap(),
    ];

    for lack in lacks {
        lack();
        move_between(&fx.desktop(), &fx.install(1), &fx.install(2));

        assert_eq!(fs::read_to_string(&path).unwrap(), content);
        let _ = fs::remove_dir(&program).or_else(|_| fs::remove_file(&program));
    }
}

#[test]
fn moving_keeps_an_entry_when_the_new_path_would_need_escaping() {
    let fx = Fixture::new();
    let content = entry(&format!("{}/app", fx.install(1).display()));
    let path = fx.write_entry("App.desktop", &content);

    for name in ["app-100%", "John's", "app~rc1", "app(2)", "app#2"] {
        let odd = fx.root.path().join("packages").join(name);
        fs::create_dir_all(&odd).unwrap();
        fs::write(odd.join("app"), "").unwrap();

        move_between(&fx.desktop(), &fx.install(1), &odd);

        assert_eq!(fs::read_to_string(&path).unwrap(), content, "{name}");
    }
}

#[test]
fn an_entry_whose_try_exec_cannot_run_does_not_stand_in_for_soars() {
    let fx = Fixture::new();
    let dir = fx.install(1);
    let command = dir.join("app");
    fs::set_permissions(&command, fs::Permissions::from_mode(0o755)).unwrap();
    let path = fx.write_entry(
        "App.desktop",
        &format!(
            "{}TryExec={}\n",
            entry(&command.display().to_string()),
            dir.join("missing").display()
        ),
    );
    assert!(!shows_program(&fx.desktop(), &dir, &command));

    fs::write(
        &path,
        format!(
            "{}TryExec={}\n",
            entry(&command.display().to_string()),
            command.display()
        ),
    )
    .unwrap();

    assert!(shows_program(&fx.desktop(), &dir, &command));
}

#[test]
fn a_path_that_only_ends_with_the_install_is_not_moved() {
    assert_eq!(
        repoint("Exec=/a/b/c/run /b/c/run\n", "/b/c/", "/x/"),
        "Exec=/a/b/c/run /x/run\n"
    );
}

#[test]
fn a_path_in_an_install_whose_name_extends_the_old_one_is_not_moved() {
    assert_eq!(
        repoint(
            "Exec=/p/app-10/run /p/app-1/run\nPath=/p/app-1\n",
            "/p/app-1",
            "/p/app-2"
        ),
        "Exec=/p/app-10/run /p/app-2/run\nPath=/p/app-2\n"
    );
}

#[test]
fn removing_takes_the_entry_unless_the_app_pointed_it_elsewhere() {
    let fx = Fixture::new();
    let gone = fx.write_entry(
        "Gone.desktop",
        &entry(&format!("{}/app", fx.install(1).display())),
    );
    let repointed = fx.write_entry(
        "Repointed.desktop",
        &entry(&format!("{}/app", fx.install(1).display())),
    );
    let found = find(&fx.desktop(), &fx.install(1)).unwrap();
    fs::write(
        &repointed,
        entry(&format!("{}/app", fx.install(2).display())),
    )
    .unwrap();

    remove(&found);

    assert!(fs::symlink_metadata(&gone).is_err());
    assert!(repointed.is_file());
}

#[test]
fn removing_an_entry_of_an_install_that_is_gone_still_works() {
    let fx = Fixture::new();
    let path = fx.write_entry(
        "App.desktop",
        &entry(&format!("{}/app", fx.install(1).display())),
    );
    let found = find(&fx.desktop(), &fx.install(1)).unwrap();
    fs::remove_dir_all(fx.install(1)).unwrap();

    remove(&found);

    assert!(fs::symlink_metadata(Path::new(&path)).is_err());
}

#[test]
fn only_a_shown_entry_of_the_command_stands_in_for_soars() {
    let fx = Fixture::new();
    let dir = fx.install(1);
    fs::write(dir.join("helper"), "").unwrap();
    let command = dir.join("app");
    fx.write_entry(
        "handler.desktop",
        &format!(
            "[Desktop Entry]\nType=Application\nNoDisplay=true\nExec={} %u\n",
            command.display()
        ),
    );
    fx.write_entry(
        "hidden.desktop",
        &format!("{}Hidden=true\n", entry(&command.display().to_string())),
    );
    fx.write_entry(
        "helper.desktop",
        &entry(&dir.join("helper").display().to_string()),
    );
    fx.write_entry(
        "link.desktop",
        &format!(
            "[Desktop Entry]\nType=Link\nExec={}\nURL=https://example.com\n",
            command.display()
        ),
    );
    fx.write_entry(
        "gnome.desktop",
        &format!(
            "{}OnlyShowIn=GNOME;\n",
            entry(&command.display().to_string())
        ),
    );
    fx.write_entry(
        "dbus.desktop",
        &format!(
            "{}DBusActivatable=true\n",
            entry(&command.display().to_string())
        ),
    );
    fx.write_entry(
        "not-kde.desktop",
        &format!("{}NotShowIn=KDE;\n", entry(&command.display().to_string())),
    );
    assert_eq!(find(&fx.desktop(), &dir).unwrap().len(), 7);
    assert!(!shows_program(&fx.desktop(), &dir, &command));

    fx.write_entry("App.desktop", &entry(&command.display().to_string()));

    assert!(shows_program(&fx.desktop(), &dir, &command));
}

#[test]
fn an_install_that_is_gone_is_found_through_the_real_path_of_its_parent() {
    let fx = Fixture::new();
    let alias = fx.root.path().join("alias");
    std::os::unix::fs::symlink(fx.root.path().join("packages"), &alias).unwrap();
    let real = fs::canonicalize(fx.install(1)).unwrap();
    let path = fx.write_entry("App.desktop", &entry(&format!("{}/app", real.display())));
    fs::remove_dir_all(fx.install(1)).unwrap();

    let found = find(&fx.desktop(), &alias.join("app-1")).unwrap();

    assert_eq!(found.len(), 1);
    assert_eq!(found[0].path, path);
}

#[test]
fn moving_points_the_working_directory_at_the_new_install() {
    let fx = Fixture::new();
    let (old, new) = (fx.install(1), fx.install(2));
    let path = fx.write_entry(
        "App.desktop",
        &format!(
            "{}Path={}\n",
            entry(&format!("{}/app", old.display())),
            old.display()
        ),
    );

    move_between(&fx.desktop(), &old, &new);

    assert_eq!(
        fs::read_to_string(&path).unwrap(),
        format!(
            "{}Path={}\n",
            entry(&format!("{}/app", new.display())),
            new.display()
        )
    );
}

#[test]
fn moving_keeps_an_entry_that_names_the_install_through_an_escape() {
    let fx = Fixture::new();
    let old = fx.root.path().join("packages/my app-1");
    let new = fx.root.path().join("packages/my app-2");
    for dir in [&old, &new] {
        fs::create_dir_all(dir).unwrap();
        fs::write(dir.join("app"), "").unwrap();
    }
    let content = format!(
        "[Desktop Entry]\nType=Application\nName=App\nExec=\"{}/app\"\nTryExec={}/app\n",
        old.display(),
        old.display().to_string().replace(' ', "\\s")
    );
    let path = fx.write_entry("App.desktop", &content);

    move_between(&fx.desktop(), &old, &new);

    assert_eq!(fs::read_to_string(&path).unwrap(), content);
}

#[test]
fn a_try_exec_that_this_user_cannot_run_does_not_stand_in_for_soars() {
    if nix::unistd::geteuid().is_root() {
        return;
    }
    let fx = Fixture::new();
    let dir = fx.install(1);
    let command = dir.join("app");
    fs::set_permissions(&command, fs::Permissions::from_mode(0o601)).unwrap();
    fx.write_entry(
        "App.desktop",
        &format!(
            "{}TryExec={}\n",
            entry(&command.display().to_string()),
            command.display()
        ),
    );

    assert!(!shows_program(&fx.desktop(), &dir, &command));
}

#[test]
fn a_sibling_whose_name_continues_with_a_space_is_not_moved() {
    assert_eq!(
        repoint(
            "Path=/p/app-1 data\nIcon=/p/app-1/icon.png\nExec=\"/p/app-1 data/x\" /p/app-1/run\n",
            "/p/app-1",
            "/p/app-2"
        ),
        "Path=/p/app-1 data\nIcon=/p/app-2/icon.png\nExec=\"/p/app-1 data/x\" /p/app-2/run\n"
    );
}

#[test]
fn moving_keeps_an_entry_when_only_the_new_path_has_a_space() {
    let fx = Fixture::new();
    let old = fx.root.path().join("packages/app\u{a0}1");
    let new = fx.root.path().join("packages/app 2");
    for dir in [&old, &new] {
        fs::create_dir_all(dir).unwrap();
        fs::write(dir.join("app"), "").unwrap();
    }
    let content = format!(
        "{}[Desktop Action New]\nExec={}/app --new\n",
        entry(&format!("\"{}/app\"", old.display())),
        old.display()
    );
    let path = fx.write_entry("App.desktop", &content);

    move_between(&fx.desktop(), &old, &new);

    assert_eq!(fs::read_to_string(&path).unwrap(), content);
}

#[test]
fn a_desktop_directory_that_cannot_be_read_is_an_error() {
    let fx = Fixture::new();
    assert!(
        find(&fx.root.path().join("missing"), &fx.install(1))
            .unwrap()
            .is_empty()
    );
    if nix::unistd::geteuid().is_root() {
        return;
    }
    fs::set_permissions(fx.desktop(), fs::Permissions::from_mode(0o000)).unwrap();

    let found = find(&fx.desktop(), &fx.install(1));

    fs::set_permissions(fx.desktop(), fs::Permissions::from_mode(0o755)).unwrap();
    assert!(found.is_err());
}

#[test]
fn a_localized_path_key_is_moved_with_the_key_it_localizes() {
    assert_eq!(
        repoint(
            "Icon[de]=/p/app-1/de.png\nName[de]=/p/app-1\n",
            "/p/app-1",
            "/p/app-2"
        ),
        "Icon[de]=/p/app-2/de.png\nName[de]=/p/app-1\n"
    );
}

#[test]
fn quotes_are_tracked_across_every_path_of_a_line() {
    assert_eq!(
        repoint(
            "Exec=\"/p/app-1/a \\\" /p/app-1 x\" /p/app-1 /p/app-1/b\n",
            "/p/app-1",
            "/p/app-2"
        ),
        "Exec=\"/p/app-2/a \\\" /p/app-1 x\" /p/app-2 /p/app-2/b\n"
    );
}
