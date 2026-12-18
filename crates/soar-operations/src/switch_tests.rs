use std::{fs, os::unix::fs::PermissionsExt, path::Path, sync::Arc};

use soar_config::config::Config;
use soar_db::models::core::NewPackage;
use soar_events::NullSink;

use super::*;

/// A context with its paths under `root`. It holds the turn of the tests
/// that change the environment, since loading the metadata writes the stav
/// interfaces into the data directory.
struct Context {
    ctx: SoarContext,
    _turn: std::sync::MutexGuard<'static, ()>,
}

impl std::ops::Deref for Context {
    type Target = SoarContext;

    fn deref(&self) -> &SoarContext {
        &self.ctx
    }
}

fn context(root: &Path) -> Context {
    context_with(root, |_| {})
}

fn context_with(root: &Path, edit: impl FnOnce(&mut Config)) -> Context {
    let turn = crate::test_env::data_home(&root.join("data"));
    let mut config = Config::default_config::<&str>(&[]);
    config.db_path = Some(root.join("db").display().to_string());
    config.bin_path = Some(root.join("bin").display().to_string());
    config.repositories_path = Some(root.join("repos").display().to_string());
    config.repositories = Vec::new();
    config.desktop_path = Some(root.join("desktop").display().to_string());
    edit(&mut config);
    // An environment override must never redirect fixture writes out of
    // the temporary directory.
    assert_eq!(config.get_db_path().unwrap(), root.join("db"));
    assert_eq!(config.get_bin_path().unwrap(), root.join("bin"));
    assert_eq!(config.get_desktop_path().unwrap(), root.join("desktop"));
    fs::create_dir_all(root.join("bin")).unwrap();
    Context {
        ctx: SoarContext::new(config, Arc::new(NullSink)),
        _turn: turn,
    }
}

fn add(ctx: &SoarContext, root: &Path, repo: &str, installed: bool) -> u64 {
    add_version(ctx, root, repo, "1", installed)
}

fn add_version(ctx: &SoarContext, root: &Path, repo: &str, version: &str, installed: bool) -> u64 {
    let dir = root.join("packages").join(format!("{repo}-{version}"));
    fs::create_dir_all(dir.join("bin")).unwrap();
    let bin = dir.join("bin/foo");
    fs::write(&bin, "#!/bin/sh\n").unwrap();
    fs::set_permissions(&bin, fs::Permissions::from_mode(0o755)).unwrap();
    let dir = dir.display().to_string();
    let id = ctx
        .diesel_core_db()
        .unwrap()
        .with_conn(|conn| {
            CoreRepository::insert(
                conn,
                &NewPackage {
                    repo_name: repo,
                    pkg_id: Some(repo),
                    pkg_name: "foo",
                    version,
                    installed_path: &dir,
                    installed_date: "2026-10-19 00:00:00",
                    profile: "default",
                    is_installed: installed,
                    unlinked: true,
                    ..Default::default()
                },
            )
        })
        .unwrap();
    id as u64
}

#[tokio::test]
async fn switching_follows_the_row_id_and_skips_unfinished_installs() {
    let root = tempfile::tempdir().unwrap();
    let ctx = context(root.path());
    let first = add(&ctx, root.path(), "first", true);
    let pending = add(&ctx, root.path(), "pending", false);
    let last = add(&ctx, root.path(), "last", true);

    let listed: Vec<u64> = list_variants(&ctx, "foo")
        .unwrap()
        .iter()
        .map(|v| v.package.id)
        .collect();
    assert_eq!(listed, [first, last]);

    assert!(switch_variant(&ctx, pending).await.is_err());
    assert!(switch_variant(&ctx, last + (1 << 32)).await.is_err());

    switch_variant(&ctx, last).await.unwrap();
    let active: Vec<u64> = list_variants(&ctx, "foo")
        .unwrap()
        .iter()
        .filter(|v| v.is_active)
        .map(|v| v.package.id)
        .collect();
    assert_eq!(active, [last]);
    assert_eq!(
        fs::read_link(root.path().join("bin/foo")).unwrap(),
        root.path().join("packages/last-1/bin/foo")
    );
}

#[tokio::test]
async fn switching_versions_moves_every_command() {
    use std::os::unix::fs::symlink;

    let root = tempfile::tempdir().unwrap();
    let ctx = context(root.path());
    let old = root.path().join("packages/repo-1/bin");
    let bin = root.path().join("bin");
    add_version(&ctx, root.path(), "repo", "1", true);
    fs::write(old.join("only-old"), "#!/bin/sh\n").unwrap();
    symlink(old.join("foo"), bin.join("foo")).unwrap();
    symlink(old.join("only-old"), bin.join("only-old")).unwrap();
    let new = add_version(&ctx, root.path(), "repo", "2", true);

    switch_variant(&ctx, new).await.unwrap();

    let active: Vec<u64> = list_variants(&ctx, "foo")
        .unwrap()
        .iter()
        .filter(|v| v.is_active)
        .map(|v| v.package.id)
        .collect();
    assert_eq!(active, [new]);
    assert_eq!(
        fs::read_link(bin.join("foo")).unwrap(),
        root.path().join("packages/repo-2/bin/foo")
    );
    assert!(fs::symlink_metadata(bin.join("only-old")).is_err());
}

#[tokio::test]
async fn switching_to_a_url_install_restores_its_desktop_entry() {
    let root = tempfile::tempdir().unwrap();
    let ctx = context(root.path());
    add_version(&ctx, root.path(), "local", "1", true);
    let local = add_version(&ctx, root.path(), "local", "2", true);
    let dir = root.path().join("packages/local-2");
    fs::write(dir.join("bin/foo"), "#!/bin/sh\nexec true\n").unwrap();
    let entry = dir.join("foo.desktop");
    fs::write(
        &entry,
        "[Desktop Entry]\nType=Application\nName=Foo\nExec=foo\n",
    )
    .unwrap();

    switch_variant(&ctx, local).await.unwrap();

    assert_eq!(
        fs::read_link(root.path().join("desktop/foo-soar.desktop")).unwrap(),
        entry
    );
}

#[tokio::test]
async fn switching_to_an_install_without_desktop_integration_links_no_entry() {
    let root = tempfile::tempdir().unwrap();
    let ctx = context(root.path());
    add_version(&ctx, root.path(), "local", "1", true);
    let dir = root.path().join("packages/local-2");
    fs::create_dir_all(dir.join("bin")).unwrap();
    fs::write(dir.join("bin/foo"), "#!/bin/sh\nexec true\n").unwrap();
    fs::set_permissions(dir.join("bin/foo"), fs::Permissions::from_mode(0o755)).unwrap();
    fs::write(
        dir.join("foo.desktop"),
        "[Desktop Entry]\nType=Application\nName=Foo\nExec=foo\n",
    )
    .unwrap();
    let path = dir.display().to_string();
    let id = ctx
        .diesel_core_db()
        .unwrap()
        .with_conn(|conn| {
            CoreRepository::insert(
                conn,
                &NewPackage {
                    repo_name: "local",
                    pkg_id: Some("local"),
                    pkg_name: "foo",
                    version: "2",
                    installed_path: &path,
                    installed_date: "2026-12-17 00:00:00",
                    profile: "default",
                    is_installed: true,
                    unlinked: true,
                    desktop_integration: Some(false),
                    ..Default::default()
                },
            )
        })
        .unwrap();

    switch_variant(&ctx, id as u64).await.unwrap();

    assert!(
        fs::symlink_metadata(root.path().join("desktop/foo-soar.desktop")).is_err(),
        "no desktop entry was expected"
    );
    assert_eq!(
        fs::read_link(root.path().join("bin/foo")).unwrap(),
        dir.join("bin/foo")
    );
}

#[tokio::test]
async fn switching_to_a_url_install_follows_the_global_desktop_setting() {
    let root = tempfile::tempdir().unwrap();
    let ctx = context_with(root.path(), |config| {
        config.desktop_integration = Some(false);
    });
    add_version(&ctx, root.path(), "local", "1", true);
    let local = add_version(&ctx, root.path(), "local", "2", true);
    let dir = root.path().join("packages/local-2");
    fs::write(
        dir.join("foo.desktop"),
        "[Desktop Entry]\nType=Application\nName=Foo\nExec=foo\n",
    )
    .unwrap();
    // Linked before the setting was turned off.
    fs::create_dir_all(root.path().join("desktop")).unwrap();
    std::os::unix::fs::symlink(
        dir.join("foo.desktop"),
        root.path().join("desktop/foo-soar.desktop"),
    )
    .unwrap();

    switch_variant(&ctx, local).await.unwrap();

    assert!(
        fs::symlink_metadata(root.path().join("desktop/foo-soar.desktop")).is_err(),
        "no desktop entry was expected"
    );
}

#[tokio::test]
async fn switching_to_a_variant_without_a_command_skips_desktop_integration() {
    let root = tempfile::tempdir().unwrap();
    let ctx = context(root.path());
    add_version(&ctx, root.path(), "local", "1", true);
    let local = add_version(&ctx, root.path(), "local", "2", true);
    fs::remove_dir_all(root.path().join("packages/local-2/bin")).unwrap();

    switch_variant(&ctx, local).await.unwrap();
}

#[tokio::test]
async fn switching_to_an_install_without_desktop_integration_keeps_its_portable_layout() {
    let root = tempfile::tempdir().unwrap();
    let ctx = context(root.path());
    add_version(&ctx, root.path(), "local", "1", true);
    let dir = root.path().join("packages/local-2");
    fs::create_dir_all(dir.join("bin")).unwrap();
    let bin = dir.join("bin/foo");
    let mut bytes = [0u8; 809];
    bytes[8..12].copy_from_slice(&soar_package::FLATIMAGE_MAGIC_BYTES);
    fs::write(&bin, bytes).unwrap();
    fs::set_permissions(&bin, fs::Permissions::from_mode(0o755)).unwrap();
    let data = root.path().join("data");
    let path = dir.display().to_string();
    let id = ctx
        .diesel_core_db()
        .unwrap()
        .with_conn(|conn| {
            let id = CoreRepository::insert(
                conn,
                &NewPackage {
                    repo_name: "local",
                    pkg_id: Some("local"),
                    pkg_name: "foo",
                    version: "2",
                    installed_path: &path,
                    installed_date: "2026-12-17 00:00:00",
                    profile: "default",
                    is_installed: true,
                    unlinked: true,
                    desktop_integration: Some(false),
                    ..Default::default()
                },
            )?;
            CoreRepository::upsert_portable(conn, id, None, None, data.to_str(), None, None)?;
            Ok(id)
        })
        .unwrap();

    switch_variant(&ctx, id as u64).await.unwrap();

    assert_eq!(
        fs::read_link(bin.with_file_name(".foo.config")).unwrap(),
        data.join("foo.config")
    );
}

#[tokio::test]
async fn switching_to_a_variant_the_index_lacks_keeps_its_desktop_entry() {
    let root = tempfile::tempdir().unwrap();
    let ctx = context(root.path());
    add(&ctx, root.path(), "first", true);
    let second = add(&ctx, root.path(), "second", true);
    let dir = root.path().join("packages/second-1");
    fs::write(
        dir.join("foo.desktop"),
        "[Desktop Entry]\nType=Application\nName=Foo\nExec=foo\n",
    )
    .unwrap();
    let entry = root.path().join("desktop/foo-soar.desktop");
    fs::create_dir_all(entry.parent().unwrap()).unwrap();
    std::os::unix::fs::symlink(dir.join("foo.desktop"), &entry).unwrap();

    switch_variant(&ctx, second).await.unwrap();

    assert_eq!(fs::read_link(&entry).unwrap(), dir.join("foo.desktop"));
}

#[tokio::test]
async fn switching_to_a_variant_the_index_lacks_removes_entries_the_settings_turn_off() {
    let root = tempfile::tempdir().unwrap();
    // A configured repository would be synced into the global repositories
    // path, so the setting comes from `settings` instead.
    let ctx = context_with(root.path(), |config| {
        config.desktop_integration = Some(false);
    });
    add(&ctx, root.path(), "first", true);
    let second = add(&ctx, root.path(), "second", true);
    let dir = root.path().join("packages/second-1");
    fs::write(
        dir.join("foo.desktop"),
        "[Desktop Entry]\nType=Application\nName=Foo\nExec=foo\n",
    )
    .unwrap();
    let entry = root.path().join("desktop/foo-soar.desktop");
    fs::create_dir_all(entry.parent().unwrap()).unwrap();
    std::os::unix::fs::symlink(dir.join("foo.desktop"), &entry).unwrap();

    switch_variant(&ctx, second).await.unwrap();

    assert!(fs::symlink_metadata(&entry).is_err());
}

#[tokio::test]
async fn switching_moves_the_linked_variants_entry_and_links_none_of_soars() {
    let root = tempfile::tempdir().unwrap();
    let ctx = context(root.path());
    let first = add_version(&ctx, root.path(), "local", "1", true);
    let second = add_version(&ctx, root.path(), "local", "2", true);
    add_version(&ctx, root.path(), "local", "3", true);
    ctx.diesel_core_db()
        .unwrap()
        .with_conn(|conn| CoreRepository::link_by_row_id(conn, first as i32))
        .unwrap();
    let (first_dir, second_dir) = (
        root.path().join("packages/local-1"),
        root.path().join("packages/local-2"),
    );
    fs::write(
        second_dir.join("foo.desktop"),
        "[Desktop Entry]\nType=Application\nName=Foo\nExec=foo\n",
    )
    .unwrap();
    let own = root.path().join("desktop/Foo.desktop");
    fs::create_dir_all(own.parent().unwrap()).unwrap();
    fs::write(
        &own,
        format!(
            "[Desktop Entry]\nType=Application\nName=Foo\nExec=\"{}/bin/foo\" %U\n",
            first_dir.display()
        ),
    )
    .unwrap();
    let kept = root.path().join("desktop/Foo 3.desktop");
    let kept_entry = format!(
        "[Desktop Entry]\nType=Application\nName=Foo 3\nExec={}/packages/local-3/bin/foo\n",
        root.path().display()
    );
    fs::write(&kept, &kept_entry).unwrap();

    switch_variant(&ctx, second).await.unwrap();

    assert_eq!(
        fs::read_to_string(&kept).unwrap(),
        kept_entry,
        "the entry of a kept variant moved"
    );
    assert_eq!(
        fs::read_to_string(&own).unwrap(),
        format!(
            "[Desktop Entry]\nType=Application\nName=Foo\nExec=\"{}/bin/foo\" %U\n",
            second_dir.display()
        )
    );
    assert!(
        fs::symlink_metadata(root.path().join("desktop/foo-soar.desktop")).is_err(),
        "soar linked a second entry"
    );
}
