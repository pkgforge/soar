use std::{
    fs,
    path::Path,
    sync::{Arc, MutexGuard},
};

use soar_config::{
    config::{CONFIG, Config, PATH_ENV_SUFFIXES, path_env_var},
    profile::Profile,
    repository::Repository,
};
use soar_db::{connection::DbConnection, migration::DbType, models::core::NewPackage};
use soar_events::NullSink;
use soar_registry::RemotePackage;
use soar_utils::hash::calculate_checksum;
use tempfile::TempDir;

use super::*;
use crate::test_http::{serve, serve_with_head};

const REPO: &str = "main";

struct Fixture {
    ctx: SoarContext,
    root: TempDir,
    _turn: MutexGuard<'static, ()>,
}

/// A context whose every path lies in a temporary directory, with one
/// repository that lists `entries` and is never synced.
fn fixture(entries: &[String]) -> Fixture {
    let root = TempDir::new().unwrap();
    let turn = crate::test_env::data_home(&root.path().join("data"));
    let path = |name: &str| root.path().join(name).display().to_string();

    let mut config = Config::default_config(&["none"]);
    config.repositories = vec![Repository {
        name: REPO.to_owned(),
        url: "https://example.invalid/metadata.json".to_owned(),
        desktop_integration: Some(false),
        pubkey: None,
        enabled: Some(true),
        signature_verification: Some(false),
        sync_interval: Some("never".to_owned()),
    }];
    config.sync_interval = Some("never".to_owned());
    config.db_path = Some(path("db"));
    config.repositories_path = Some(path("repos"));
    config.bin_path = Some(path("bin"));
    config.cache_path = Some(path("cache"));
    config.desktop_path = Some(path("desktop"));
    config.portable_dirs = Some(path("portable"));
    config.default_profile = "default".to_owned();
    config.profile.insert(
        "default".to_owned(),
        Profile {
            root_path: path("root"),
            packages_path: Some(path("packages")),
        },
    );
    *CONFIG.write().unwrap() = Some(config.clone());

    fs::create_dir_all(root.path().join("bin")).unwrap();
    let repo_dir = root.path().join("repos").join(REPO);
    fs::create_dir_all(&repo_dir).unwrap();
    let packages: Vec<RemotePackage> =
        serde_json::from_str(&format!("[{}]", entries.join(","))).unwrap();
    let mut db = DbConnection::open(repo_dir.join("metadata.db"), DbType::Metadata).unwrap();
    MetadataRepository::import_packages(db.conn(), &packages, REPO).unwrap();

    Fixture {
        ctx: SoarContext::new(config, Arc::new(NullSink)),
        root,
        _turn: turn,
    }
}

fn entry(version: &str, bsum: &str, provides: &str) -> String {
    format!(
        r#"{{"pkg_id":"foo","pkg_name":"foo","version":"{version}",
            "download_url":"https://example.com/foo-{version}.tar.xz",
            "description":"x","bsum":"{bsum}","provides":["{provides}"]}}"#
    )
}

/// Records `foo` as installed, without a checksum when `checksum` is empty.
fn installed(fx: &Fixture, repo: &str, version: &str, checksum: &str, url: Option<&str>) {
    fx.ctx
        .diesel_core_db()
        .unwrap()
        .with_conn(|conn| {
            CoreRepository::insert(
                conn,
                &NewPackage {
                    repo_name: repo,
                    pkg_id: (repo != "local").then_some("foo"),
                    pkg_name: "foo",
                    version,
                    checksum: (!checksum.is_empty()).then_some(checksum),
                    download_url: url,
                    installed_path: "/packages/foo",
                    installed_date: "2026-12-12 00:00:00",
                    profile: "default",
                    is_installed: true,
                    ..Default::default()
                },
            )
        })
        .unwrap();
}

fn locked(version: &str) -> Locked {
    Locked {
        version: version.to_owned(),
        repo: Some(REPO.to_owned()),
        pkg_id: None,
        family: None,
        url: None,
        bsum: None,
        layout: None,
    }
}

fn declared(locked: Option<Locked>) -> ResolvedPackage {
    ResolvedPackage {
        name: "foo".to_owned(),
        locked,
        ..Default::default()
    }
}

async fn diff_of(fx: &Fixture, pkg: ResolvedPackage) -> ApplyDiff {
    compute_diff(&fx.ctx, &[pkg], false).await.unwrap()
}

fn target(pairs: &[(ResolvedPackage, InstallTarget)]) -> &Package {
    assert_eq!(pairs.len(), 1, "expected one package");
    &pairs[0].1.package
}

#[tokio::test]
async fn a_locked_version_is_installed_over_the_newest() {
    let fx = fixture(&[entry("1.0", "aa", "foo"), entry("2.0", "bb", "foo")]);

    let diff = diff_of(&fx, declared(Some(locked("1.0")))).await;

    assert_eq!(target(&diff.to_install).version, "1.0");
}

#[tokio::test]
async fn a_version_the_user_writes_wins_over_the_lock() {
    let fx = fixture(&[entry("1.0", "aa", "foo"), entry("2.0", "bb", "foo")]);
    installed(&fx, REPO, "1.0", "aa", None);
    let mut pkg = declared(Some(locked("1.0")));
    pkg.version = Some("2.0".to_owned());

    let diff = diff_of(&fx, pkg).await;

    assert_eq!(target(&diff.to_update).version, "2.0");
}

#[tokio::test]
async fn an_install_at_the_locked_version_stays_after_the_repository_drops_it() {
    let fx = fixture(&[entry("2.0", "bb", "foo")]);
    installed(&fx, REPO, "1.0", "aa", None);
    let lock = Locked {
        bsum: Some("aa".to_owned()),
        ..locked("1.0")
    };

    let diff = diff_of(&fx, declared(Some(lock.clone()))).await;

    assert!(diff.to_install.is_empty() && diff.to_update.is_empty());
    assert_eq!(diff.to_lock, [("foo".to_owned(), lock)]);
}

#[tokio::test]
async fn a_dropped_version_installs_from_its_locked_url_while_the_layout_matches() {
    let fx = fixture(&[entry("2.0", "bb", "foo")]);
    let newest = find_in_metadata(
        fx.ctx.metadata_manager().await.unwrap(),
        &declared(None),
        None,
        None,
    )
    .unwrap();
    let lock = Locked {
        url: Some("https://example.com/foo-1.0.tar.xz".to_owned()),
        bsum: Some("aa".to_owned()),
        layout: Some(newest[0].layout_digest()),
        ..locked("1.0")
    };

    let diff = diff_of(&fx, declared(Some(lock))).await;

    let package = target(&diff.to_install);
    assert_eq!(package.version, "1.0");
    assert_eq!(package.download_url, "https://example.com/foo-1.0.tar.xz");
    assert_eq!(package.bsum.as_deref(), Some("aa"));
    assert!(package.ghcr_pkg.is_none());
}

#[tokio::test]
async fn a_dropped_version_is_not_installed_as_another_package_of_its_name() {
    let fx =
        fixture(&[entry("2.0", "bb", "foo").replace(r#""pkg_id":"foo""#, r#""pkg_id":"other""#)]);
    let newest = find_in_metadata(
        fx.ctx.metadata_manager().await.unwrap(),
        &declared(None),
        None,
        None,
    )
    .unwrap();
    let lock = Locked {
        pkg_id: Some("foo".to_owned()),
        url: Some("https://example.com/foo-1.0.tar.xz".to_owned()),
        bsum: Some("aa".to_owned()),
        layout: Some(newest[0].layout_digest()),
        ..locked("1.0")
    };

    let diff = diff_of(&fx, declared(Some(lock))).await;

    assert!(diff.to_install.is_empty());
    assert_eq!(diff.not_found.len(), 1);
}

#[tokio::test]
async fn a_dropped_version_laid_out_differently_now_is_not_installed() {
    let fx = fixture(&[entry("2.0", "bb", "foo-renamed")]);
    let lock = Locked {
        url: Some("https://example.com/foo-1.0.tar.xz".to_owned()),
        bsum: Some("aa".to_owned()),
        layout: Some("0123456789abcdef".to_owned()),
        ..locked("1.0")
    };

    let diff = diff_of(&fx, declared(Some(lock))).await;

    assert!(diff.to_install.is_empty());
    assert!(diff.not_found[0].contains("soar update foo"));
}

#[tokio::test]
async fn a_rebuilt_locked_version_is_not_installed() {
    let fx = fixture(&[entry("1.0", "rebuilt", "foo")]);
    let lock = Locked {
        bsum: Some("original".to_owned()),
        ..locked("1.0")
    };

    let diff = diff_of(&fx, declared(Some(lock))).await;

    assert!(diff.to_install.is_empty());
    assert!(diff.not_found[0].contains("not the build the lock file records"));
}

#[tokio::test]
async fn a_package_in_sync_is_recorded_as_installed() {
    let fx = fixture(&[entry("2.0", "bb", "foo")]);
    installed(&fx, REPO, "2.0", "bb", None);

    let diff = diff_of(&fx, declared(None)).await;

    let (name, lock) = &diff.to_lock[0];
    assert_eq!(name, "foo");
    assert_eq!(lock.version, "2.0");
    assert_eq!(lock.repo.as_deref(), Some(REPO));
    assert_eq!(
        lock.url.as_deref(),
        Some("https://example.com/foo-2.0.tar.xz")
    );
    assert_eq!(lock.bsum.as_deref(), Some("bb"));
    assert!(lock.layout.is_some());
}

#[tokio::test]
async fn another_build_of_the_locked_version_is_installed_again() {
    let fx = fixture(&[entry("1.0", "original", "foo")]);
    installed(&fx, REPO, "1.0", "other", None);
    let lock = Locked {
        bsum: Some("original".to_owned()),
        ..locked("1.0")
    };

    let diff = diff_of(&fx, declared(Some(lock))).await;

    assert!(diff.in_sync.is_empty() && diff.to_lock.is_empty());
    assert_eq!(target(&diff.to_update).bsum.as_deref(), Some("original"));
}

fn url_lock(url: &str) -> Locked {
    Locked {
        repo: None,
        pkg_id: None,
        family: None,
        url: Some(url.to_owned()),
        bsum: Some("aa".to_owned()),
        ..locked("1.0")
    }
}

fn url_declared(lock: Locked) -> ResolvedPackage {
    ResolvedPackage {
        url: Some("https://example.com/foo".to_owned()),
        ..declared(Some(lock))
    }
}

#[tokio::test]
async fn a_locked_url_package_at_its_url_stays() {
    let fx = fixture(&[]);
    installed(&fx, "local", "1.0", "aa", Some("https://a.example/foo"));

    let diff = diff_of(&fx, url_declared(url_lock("https://a.example/foo"))).await;

    assert!(diff.to_install.is_empty() && diff.to_update.is_empty());
    assert_eq!(diff.in_sync.len(), 1);
}

#[tokio::test]
async fn a_locked_url_package_of_another_build_is_installed_again() {
    let fx = fixture(&[]);
    installed(&fx, "local", "1.0", "bb", Some("https://a.example/foo"));

    let diff = diff_of(&fx, url_declared(url_lock("https://a.example/foo"))).await;

    assert!(diff.in_sync.is_empty() && diff.to_lock.is_empty());
    assert_eq!(target(&diff.to_update).bsum.as_deref(), Some("aa"));
}

#[tokio::test]
async fn an_install_without_a_checksum_is_checked_against_the_lock() {
    let fx = fixture(&[]);
    installed(&fx, "local", "1.0", "", Some("https://a.example/foo"));

    let diff = diff_of(&fx, url_declared(url_lock("https://a.example/foo"))).await;

    assert!(diff.in_sync.is_empty() && diff.to_lock.is_empty());
    assert_eq!(target(&diff.to_update).bsum.as_deref(), Some("aa"));
}

#[tokio::test]
async fn a_locked_url_package_from_another_url_is_installed_again() {
    let fx = fixture(&[]);
    installed(&fx, "local", "1.0", "aa", Some("https://b.example/foo"));

    let diff = diff_of(&fx, url_declared(url_lock("https://a.example/foo"))).await;

    let package = target(&diff.to_update);
    assert_eq!(package.download_url, "https://a.example/foo");
    assert_eq!(package.bsum.as_deref(), Some("aa"));
}

#[tokio::test]
async fn a_locked_version_command_package_does_not_run_its_command() {
    let fx = fixture(&[]);
    let pkg = ResolvedPackage {
        version_command: Some("exit 1".to_owned()),
        ..declared(Some(url_lock("https://a.example/foo")))
    };

    let diff = diff_of(&fx, pkg).await;

    assert!(diff.not_found.is_empty());
    assert_eq!(
        target(&diff.to_install).download_url,
        "https://a.example/foo"
    );
}

#[tokio::test]
async fn a_version_command_cannot_override_an_explicit_stav_version() {
    let fx = fixture(&[]);
    let path = fx.root.path().join("soar.stav");
    let url = "https://a.example/foo-2";
    fs::write(
        &path,
        format!(
            r#"package foo {{
    version = "1"
    pinned = true
    version_command = "echo 2; echo {url}"
}}"#
        ),
    )
    .unwrap();
    let pkg = PackagesConfig::load_from(&path)
        .unwrap()
        .resolved_packages();
    for already_installed in [false, true] {
        if already_installed {
            // The command reports what is installed, not what was requested.
            installed(&fx, "local", "2", "aa", Some(url));
        }
        let err = compute_diff_for_file(&fx.ctx, &pkg, true, &path)
            .await
            .err()
            .expect("a conflicting version must stop planning");
        let message = err.to_string();
        assert!(message.contains("foo") && message.contains("version_command"));
        assert!(message.contains('1') && message.contains('2'));
    }
}

#[tokio::test]
async fn an_unavailable_explicit_command_keeps_its_predecessor_and_allows_other_work() {
    let fx = replacement();
    installed(&fx, "old", "1", "aa", None);
    for command in ["exit 1", "echo 2"] {
        let failed = ResolvedPackage {
            name: "foo".into(),
            repo: Some("local".into()),
            version: Some("2".into()),
            version_command: Some(command.into()),
            ..Default::default()
        };
        let other = ResolvedPackage {
            name: "extra".into(),
            repo: Some(REPO.into()),
            ..Default::default()
        };
        let diff = compute_diff(&fx.ctx, &[failed, other], true).await.unwrap();
        assert_eq!(diff.not_found.len(), 1);
        assert!(diff.not_found[0].contains("foo") && diff.not_found[0].contains("version_command"));
        assert!(diff.to_remove.is_empty());
        assert_eq!(target(&diff.to_install).pkg_name, "extra");
    }
}

#[tokio::test]
async fn an_installed_explicit_version_skips_the_command_even_with_an_older_copy() {
    let fx = fixture(&[]);
    installed(&fx, "local", "1", "aa", None);
    installed(&fx, "local", "2", "bb", None);
    let pkg = ResolvedPackage {
        version: Some("v2".to_owned()),
        version_command: Some("echo 3".to_owned()),
        ..declared(None)
    };
    let diff = diff_of(&fx, pkg).await;
    assert_eq!(diff.in_sync.len(), 1);
    assert!(diff.not_found.is_empty() && !diff.has_changes());
}

#[tokio::test]
async fn a_matching_version_command_keeps_the_declared_source_and_checksum() {
    let fx = fixture(&[]);
    let mut pkg = commanded("https://a.example/foo-{version}");
    pkg.version = Some("v1.0".to_owned());
    pkg.bsum = Some("aa".to_owned());
    pkg.locked = Some(Locked {
        version: "2.0".to_owned(),
        bsum: Some("bb".to_owned()),
        ..url_lock("https://other.example/foo-2.0")
    });
    let diff = diff_of(&fx, pkg.clone()).await;
    let package = target(&diff.to_install);
    assert_eq!(package.version, "1.0");
    assert_eq!(package.download_url, "https://a.example/foo-1.0");
    assert_eq!(package.bsum.as_deref(), Some("aa"));

    installed(&fx, "local", "1.0", "aa", Some(&package.download_url));
    pkg.version_command = Some("exit 1".to_owned());
    let diff = diff_of(&fx, pkg).await;
    assert_eq!(diff.in_sync.len(), 1);
    assert!(diff.not_found.is_empty() && !diff.has_changes());
}

#[tokio::test]
async fn a_version_command_still_updates_the_version_recorded_in_toml() {
    let fx = fixture(&[]);
    let path = fx.root.path().join("packages.toml");
    let url = "https://a.example/foo-2";
    installed(&fx, "local", "2", "aa", Some(url));
    fs::write(
        &path,
        format!(
            r#"[packages.foo]
version = "1"
url = "{url}"
version_command = "echo 2"
"#,
        ),
    )
    .unwrap();
    let resolve = || {
        PackagesConfig::load_from(&path)
            .unwrap()
            .resolved_packages()
    };
    let diff = compute_diff_for_file(&fx.ctx, &resolve(), false, &path)
        .await
        .unwrap();
    assert_eq!(
        diff.pending_version_updates,
        [("foo".to_owned(), "2".to_owned())]
    );
    execute_apply(&fx.ctx, diff, false, path.to_str().unwrap())
        .await
        .unwrap();
    assert_eq!(resolve()[0].version.as_deref(), Some("2"));
}

#[tokio::test]
async fn a_version_command_without_a_url_resolves_through_the_command() {
    let fx = fixture(&[entry("2.0", "bb", "foo")]);
    let pkg = ResolvedPackage {
        version_command: Some("printf '1.5\\nhttps://a.example/foo-1.5\\n'".to_owned()),
        ..declared(None)
    };

    let diff = diff_of(&fx, pkg).await;

    let package = target(&diff.to_install);
    assert_eq!(package.version, "1.5");
    assert_eq!(package.download_url, "https://a.example/foo-1.5");
}

#[tokio::test]
async fn only_the_install_that_succeeded_is_recorded() {
    let fx = fixture(&[]);
    installed(&fx, REPO, "2.0", "bb", None);
    installed(&fx, "other", "2.0", "cc", None);
    let package = |repo: &str| {
        Package {
            repo_name: repo.to_owned(),
            pkg_id: Some("foo".to_owned()),
            pkg_name: "foo".to_owned(),
            version: "2.0".to_owned(),
            ..Default::default()
        }
    };
    let succeeded = InstalledInfo {
        pkg_name: "foo".to_owned(),
        pkg_family: None,
        repo_name: REPO.to_owned(),
        version: "2.0".to_owned(),
        install_dir: Default::default(),
        symlinks: Vec::new(),
        shared: Vec::new(),
        notes: None,
    };

    let records = installed_locks(
        fx.ctx.diesel_core_db().unwrap(),
        &[
            ("foo".to_owned(), package(REPO)),
            ("foo".to_owned(), package("other")),
        ],
        &[succeeded],
    );

    assert_eq!(records.len(), 1);
    assert_eq!(records[0].1.repo.as_deref(), Some(REPO));
    assert_eq!(records[0].1.bsum.as_deref(), Some("bb"));
}

#[tokio::test]
async fn a_failed_family_update_restores_the_active_command() {
    use crate::update::{check_updates, perform_update};

    // Update reads its declaration from the process-wide default path.
    const CHILD: &str = "SOAR_FAMILY_UPDATE_PROBE";
    if std::env::var_os(CHILD).is_none() {
        let home = TempDir::new().unwrap();
        let status = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "apply::tests::a_failed_family_update_restores_the_active_command",
            ])
            .current_dir(home.path())
            .env_clear()
            .env(CHILD, "1")
            .env("HOME", home.path())
            .env("TMPDIR", std::env::temp_dir())
            .env("TMPPREFIX", std::env::temp_dir().join("zsh"))
            .env("SOAR_PACKAGES_CONFIG", home.path().join("packages.stav"))
            .status()
            .unwrap();
        assert!(status.success());
        return;
    }

    let body = b"\x7fELF\0\0\0\0family bytes";
    let port = serve(body.to_vec());
    let fx = fixture(&[serde_json::json!({
        "pkg_name":"tool", "pkg_family":"b", "version":"1", "description":"fixture",
        "download_url": format!("http://127.0.0.1:{port}/tool")
    })
    .to_string()]);
    let old = fx.root.path().join("packages/a");
    let link = fx.root.path().join("bin/tool");
    fs::create_dir_all(&old).unwrap();
    fs::write(old.join("tool"), b"old").unwrap();
    std::os::unix::fs::symlink(old.join("tool"), &link).unwrap();
    let record = |fx: &Fixture, repo, family, path: &Path, unlinked| {
        fx.ctx
            .diesel_core_db()
            .unwrap()
            .with_conn(|conn| {
                CoreRepository::insert(
                    conn,
                    &NewPackage {
                        repo_name: repo,
                        pkg_name: "tool",
                        pkg_family: Some(family),
                        version: "1",
                        installed_path: path.to_str().unwrap(),
                        installed_date: "2026-12-12 00:00:00",
                        profile: "default",
                        is_installed: true,
                        unlinked,
                        ..Default::default()
                    },
                )
            })
            .unwrap();
    };
    record(&fx, REPO, "a", &old, false);

    // The pathless URL derives its family from the package name. A local
    // update uses the declaration's mappings even when it is already installed.
    let inactive = fx.root.path().join("packages/inactive");
    fs::create_dir_all(&inactive).unwrap();
    fs::write(inactive.join("tool"), b"inactive").unwrap();
    record(&fx, "local", "tool", &inactive, true);
    let unrelated = fx.root.path().join("bin/unrelated");
    fs::write(&unrelated, b"untouched").unwrap();
    fs::write(
        "packages.stav",
        format!(
            r#"package tool {{
    version_command = "echo 2; echo http://127.0.0.1:{port}"
    binaries = [{{ source = "tool" }}, {{ source = "missing" }}]
}}"#
        ),
    )
    .unwrap();
    let local = check_updates(&fx.ctx, Some(&["tool/tool".to_owned()]))
        .await
        .unwrap();
    assert_eq!(local.updates.len(), 1);
    let existing = local.updates[0].target.existing_install.as_ref().unwrap();
    assert_eq!(existing.pkg_family.as_deref(), Some("tool"));
    assert!(existing.unlinked);
    let failed = perform_update(&fx.ctx, local, false, true).await.unwrap();
    assert_eq!(failed.failed.len(), 1);
    assert!(failed.failed[0].error.contains("missing"));
    assert_eq!(fs::read_link(&link).unwrap(), old.join("tool"));
    assert_eq!(fs::read(inactive.join("tool")).unwrap(), b"inactive");
    assert_eq!(fs::read(&unrelated).unwrap(), b"untouched");
    assert!(!Path::new("packages.lock.stav").exists());

    // A fresh family has no predecessor row to draw the active command from.
    let plan = async || {
        check_updates(&fx.ctx, Some(&["b/tool:main".to_owned()]))
            .await
            .unwrap()
    };
    fs::write(
        "packages.stav",
        r#"package tool {
    repo = "main"
    binaries = [{ source = "tool" }, { source = "missing" }]
}"#,
    )
    .unwrap();
    let first = plan().await;
    assert_eq!(first.updates.len(), 1);
    assert!(first.updates[0].target.existing_install.is_none());
    let broken = first.updates[0].target.binaries.clone();
    let failed = perform_update(&fx.ctx, first, false, true).await.unwrap();
    assert_eq!(failed.failed.len(), 1);
    assert!(failed.failed[0].error.contains("missing"));
    assert_eq!(fs::read_link(&link).unwrap(), old.join("tool"));
    assert!(!Path::new("packages.lock.stav").exists());

    fs::write("packages.stav", "package tool { repo = \"main\" }\n").unwrap();
    let retry = perform_update(&fx.ctx, plan().await, false, true)
        .await
        .unwrap();
    assert_eq!(retry.updated.len(), 1, "{:?}", retry.failed);
    assert_eq!(fs::read(&link).unwrap(), body);
    assert_eq!(fs::read(old.join("tool")).unwrap(), b"old");
    drop(fx);

    // A catalog can drop families. Inject the same late failure on the
    // selected target, without relying on a filesystem-specific name limit.
    let fx = fixture(&[serde_json::json!({
        "pkg_name":"tool", "version":"2", "description":"fixture",
        "download_url":format!("http://127.0.0.1:{port}/tool")
    })
    .to_string()]);
    let old = fx.root.path().join("packages/a");
    let inactive = fx.root.path().join("packages/b");
    let link = fx.root.path().join("bin/tool");
    for dir in [&old, &inactive] {
        fs::create_dir_all(dir).unwrap();
        fs::write(dir.join("tool"), b"old").unwrap();
    }
    std::os::unix::fs::symlink(old.join("tool"), &link).unwrap();
    record(&fx, REPO, "a", &old, false);
    record(&fx, REPO, "b", &inactive, true);
    let mut dropped = check_updates(&fx.ctx, Some(&["b/tool:main".to_owned()]))
        .await
        .unwrap();
    assert_eq!(dropped.updates.len(), 1);
    let target = &mut dropped.updates[0].target;
    assert!(target.package.pkg_family.is_none());
    assert_eq!(
        target
            .existing_install
            .as_ref()
            .unwrap()
            .pkg_family
            .as_deref(),
        Some("b")
    );
    target.binaries = broken;
    let failed = perform_update(&fx.ctx, dropped, false, true).await.unwrap();
    assert_eq!(failed.failed.len(), 1);
    assert!(failed.failed[0].error.contains("missing"));
    assert_eq!(fs::read_link(&link).unwrap(), old.join("tool"));
}

#[tokio::test]
async fn an_apply_records_what_it_installs_and_installs_it_again_from_the_lock() {
    let fx = fixture(&[]);
    let program = Path::new("/usr/bin/true");
    let port = serve(fs::read(program).unwrap());
    let entry = fx.root.path().join("soar.stav");
    fs::write(
        &entry,
        format!("package hello {{ url = \"http://127.0.0.1:{port}/hello\" }}\n"),
    )
    .unwrap();
    let entry_path = entry.to_string_lossy().to_string();
    let resolve = || {
        PackagesConfig::load(Some(&entry_path))
            .unwrap()
            .resolved_packages()
    };

    let diff = compute_diff(&fx.ctx, &resolve(), false).await.unwrap();
    let report = execute_apply(&fx.ctx, diff, false, &entry_path)
        .await
        .unwrap();
    assert_eq!(report.installed_count, 1);

    let hello = resolve().pop().unwrap();
    let lock = hello.locked.expect("the install is recorded");
    assert_eq!(
        lock.url.as_deref(),
        Some(format!("http://127.0.0.1:{port}/hello").as_str())
    );
    assert_eq!(lock.bsum, Some(calculate_checksum(program).unwrap()));

    let again = compute_diff(&fx.ctx, &resolve(), false).await.unwrap();
    assert!(again.to_install.is_empty() && again.to_update.is_empty());
    assert_eq!(again.in_sync.len(), 1);
}

/// Environment overrides outrank even the paths in the fixture. Remove them
/// only in a child, so parallel tests never observe a changed environment.
fn rerun_with_fixture_paths(test: &str) -> bool {
    let mut child = std::process::Command::new(std::env::current_exe().unwrap());
    let mut overridden = false;
    for suffix in PATH_ENV_SUFFIXES {
        for system in [false, true] {
            let key = path_env_var(suffix, system);
            if std::env::var_os(&key).is_some() {
                child.env_remove(key);
                overridden = true;
            }
        }
    }
    if overridden {
        let status = child
            .arg("--exact")
            .arg(format!("apply::tests::{test}"))
            .status()
            .unwrap();
        assert!(status.success());
    }
    overridden
}

/// Removal also checks the XDG icon directory. Exercise it only in an
/// isolated home, with no path overrides inherited from the parent.
fn rerun_prune(test: &str) -> bool {
    const CHILD: &str = "SOAR_TEST_PRUNE";
    if std::env::var_os(CHILD).is_some() {
        return false;
    }
    let home = TempDir::new().unwrap();
    let status = std::process::Command::new(std::env::current_exe().unwrap())
        .arg("--exact")
        .arg(format!("apply::tests::{test}"))
        .current_dir(home.path())
        .env_clear()
        .env(CHILD, "1")
        .env("HOME", home.path())
        .env("TMPDIR", std::env::temp_dir())
        .env("TMPPREFIX", std::env::temp_dir().join("zsh"))
        .status()
        .unwrap();
    assert!(status.success());
    true
}

// A different fixture from the replacement so rollback and checksum
// failures are observable without depending on programs installed on PATH.
const PREVIOUS: &[u8] = b"\x7fELF\0\0\0\0\0\0\0\x01";

/// A command and its installed row in the repository we are switching away from.
fn old_command(fx: &Fixture, name: &str) -> u64 {
    let dir = fx.root.path().join("packages").join(name);
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join(name), PREVIOUS).unwrap();
    std::os::unix::fs::symlink(dir.join(name), fx.root.path().join("bin").join(name)).unwrap();
    old_variant(fx, "old", name, &dir);
    crate::switch::list_variants(&fx.ctx, name).unwrap()[0]
        .package
        .id
}

fn old_variant(fx: &Fixture, repo: &str, name: &str, dir: &Path) {
    fx.ctx
        .diesel_core_db()
        .unwrap()
        .with_conn(|conn| {
            CoreRepository::insert(
                conn,
                &NewPackage {
                    repo_name: repo,
                    pkg_name: name,
                    version: "1",
                    installed_path: dir.to_str().unwrap(),
                    installed_date: "2026-12-12 00:00:00",
                    profile: "default",
                    is_installed: true,
                    ..Default::default()
                },
            )
        })
        .unwrap();
}

fn assert_old_command(fx: &Fixture, id: u64) {
    let rows = crate::switch::list_variants(&fx.ctx, "foo").unwrap();
    assert!(rows.iter().any(|v| v.package.id == id && v.is_active));
    let command = fx.root.path().join("bin/foo");
    assert_eq!(
        command.read_link().unwrap(),
        fx.root.path().join("packages/foo/foo")
    );
    assert_eq!(fs::read(command).unwrap(), PREVIOUS);
}

fn replacement() -> Fixture {
    let program = crate::test_http::PROGRAM;
    let port = serve(program.as_bytes().to_vec());
    let package = serde_json::json!({
        "pkg_name": "foo", "version": "2", "description": "fixture",
        "download_url": format!("http://127.0.0.1:{port}/foo"),
        "bsum": soar_utils::hash::hash_string(program),
    });
    let extra = serde_json::json!({
        "pkg_name": "extra", "version": "1", "description": "fixture",
        "download_url": format!("http://127.0.0.1:{port}/extra"),
    });
    fixture(&[package.to_string(), extra.to_string()])
}

async fn prune_plan(fx: &Fixture, path: &str) -> ApplyDiff {
    let packages = PackagesConfig::load(Some(path))
        .unwrap()
        .resolved_packages();
    compute_diff(&fx.ctx, &packages, true).await.unwrap()
}

#[tokio::test]
async fn prune_excludes_the_predecessor_when_a_replacement_is_missing() {
    if rerun_prune("prune_excludes_the_predecessor_when_a_replacement_is_missing") {
        return;
    }
    let fx = fixture(&[]);
    let old = old_command(&fx, "foo");
    old_command(&fx, "foobar");
    let path = fx.root.path().join("selected.stav");
    let path = path.to_str().unwrap();
    fs::write(path, "package Foo { repo = \"main\" }\n").unwrap();

    let diff = prune_plan(&fx, path).await;
    assert_eq!(diff.not_found, ["Foo"]);
    assert_eq!(diff.to_remove.len(), 1);
    assert_eq!(diff.to_remove[0].pkg_name, "foobar");
    let report = execute_apply(&fx.ctx, diff, false, path).await.unwrap();
    assert_eq!(report.removed_count, 1);
    assert_old_command(&fx, old);
    assert!(!fx.root.path().join("packages/foobar").exists());
}

#[tokio::test]
async fn prune_waits_for_a_verified_download_then_removes_the_predecessor_on_retry() {
    if rerun_prune("prune_waits_for_a_verified_download_then_removes_the_predecessor_on_retry") {
        return;
    }
    let fx = replacement();
    let old = old_command(&fx, "foo");
    old_command(&fx, "extra");
    let path = fx.root.path().join("selected.stav");
    let path = path.to_str().unwrap();
    fs::write(path, "package foo { repo = \"main\" }\n").unwrap();
    let mut diff = prune_plan(&fx, path).await;
    assert_eq!(diff.to_remove.len(), 2);
    // The first mirror returns different bytes with the same package name and version.
    let bad = serve(PREVIOUS.to_vec());
    diff.to_install[0].1.package.download_url = format!("http://127.0.0.1:{bad}/foo");
    let report = execute_apply(&fx.ctx, diff, false, path).await.unwrap();
    assert_eq!(report.failed.len(), 1);
    assert_eq!(report.removed_count, 1);
    assert_old_command(&fx, old);
    assert!(!fx.root.path().join("packages/extra").exists());
    assert!(!fx.root.path().join("selected.lock.stav").exists());

    let diff = prune_plan(&fx, path).await;
    let report = execute_apply(&fx.ctx, diff, false, path).await.unwrap();
    assert_eq!(report.installed_count, 1);
    assert_eq!(report.removed_count, 1);
    assert!(!fx.root.path().join("packages/foo").exists());
    assert_eq!(
        fs::read(fx.root.path().join("bin/foo")).unwrap(),
        crate::test_http::PROGRAM.as_bytes()
    );
    let again = prune_plan(&fx, path).await;
    assert!(!again.has_changes());
    assert_eq!(
        again.read[0].locked.as_ref().unwrap().repo.as_deref(),
        Some(REPO)
    );
}

#[tokio::test]
async fn an_unresolved_replacement_keeps_its_command_when_another_mapping_fails() {
    if rerun_prune("an_unresolved_replacement_keeps_its_command_when_another_mapping_fails") {
        return;
    }
    let fx = replacement();
    let old = old_command(&fx, "extra");
    let path = fx.root.path().join("selected.stav");
    let path = path.to_str().unwrap();
    fs::write(
        path,
        r#"package extra { repo = "absent" }
package foo {
    repo = "main"
    binaries = [{ source = "foo", link_as = "extra" }, { source = "missing" }]
}
"#,
    )
    .unwrap();
    let diff = prune_plan(&fx, path).await;
    assert!(diff.to_remove.is_empty());
    assert_eq!(diff.not_found, ["extra"]);
    let report = execute_apply(&fx.ctx, diff, false, path).await.unwrap();
    assert_eq!((report.failed.len(), report.removed_count), (1, 0));
    assert_eq!(
        crate::switch::list_variants(&fx.ctx, "extra").unwrap()[0]
            .package
            .id,
        old
    );
    assert_eq!(
        fs::read(fx.root.path().join("bin/extra")).unwrap(),
        PREVIOUS
    );
}

#[tokio::test]
async fn prune_keeps_the_working_command_if_a_later_mapping_fails() {
    if rerun_prune("prune_keeps_the_working_command_if_a_later_mapping_fails") {
        return;
    }
    let fx = replacement();
    let old = old_command(&fx, "foo");
    let path = fx.root.path().join("selected.stav");
    let path = path.to_str().unwrap();
    fs::write(
        path,
        r#"package foo {
  repo = "main"
  binaries = [{ source = "foo" }, { source = "missing" }]
}
"#,
    )
    .unwrap();
    let diff = prune_plan(&fx, path).await;
    let report = execute_apply(&fx.ctx, diff, false, path).await.unwrap();
    assert_eq!(report.failed.len(), 1);
    assert_eq!(report.removed_count, 0);
    assert_old_command(&fx, old);
}

#[tokio::test]
async fn prune_restores_each_owned_link_when_two_variants_are_marked_active() {
    if rerun_prune("prune_restores_each_owned_link_when_two_variants_are_marked_active") {
        return;
    }
    let fx = replacement();
    let root = fx.root.path();
    let bin = root.join("bin");
    let command = bin.join("foo");
    let alias = bin.join("other-command");
    let first = old_command(&fx, "foo");
    let first_target = command.read_link().unwrap();
    fs::rename(&command, &alias).unwrap();

    // Updating a previously inactive variant can leave both rows marked
    // active. A link's destination, not the order of the rows, decides ownership.
    let second = root.join("packages/second");
    fs::create_dir_all(&second).unwrap();
    fs::write(second.join("foo"), PREVIOUS).unwrap();
    old_variant(&fx, REPO, "foo", &second);
    std::os::unix::fs::symlink(root.join("packages"), root.join("store")).unwrap();
    let second_target = root.join("store/second/foo");
    std::os::unix::fs::symlink(&second_target, &command).unwrap();

    let path = root.join("selected.stav");
    let path = path.to_str().unwrap();
    fs::write(path, r#"package foo {
  repo = "main"
  binaries = [{ source = "foo" }, { source = "foo", link_as = "other-command" }, { source = "missing" }]
}
"#).unwrap();
    let diff = prune_plan(&fx, path).await;
    assert_eq!(diff.to_remove[0].id, first);
    assert_eq!(diff.to_update.len(), 1);
    let report = execute_apply(&fx.ctx, diff, false, path).await.unwrap();
    assert_eq!(report.failed.len(), 1);
    assert_eq!(report.removed_count, 0);
    assert_eq!(command.read_link().unwrap(), second_target);
    assert_eq!(alias.read_link().unwrap(), first_target);

    fs::write(path, "package foo { repo = \"main\" }\n").unwrap();
    let diff = prune_plan(&fx, path).await;
    let report = execute_apply(&fx.ctx, diff, false, path).await.unwrap();
    assert_eq!(report.updated_count, 1);
    assert_eq!(report.removed_count, 1);
    assert_eq!(
        fs::read(command).unwrap(),
        crate::test_http::PROGRAM.as_bytes()
    );
    assert!(!alias.is_symlink());
}

#[tokio::test]
async fn prune_restores_another_declared_packages_command_after_a_failed_mapping() {
    if rerun_prune("prune_restores_another_declared_packages_command_after_a_failed_mapping") {
        return;
    }
    let fx = replacement();
    let old = old_command(&fx, "foo");
    let root = fx.root.path();
    let dir = root.join("packages/extra");
    fs::create_dir(&dir).unwrap();
    fs::write(dir.join("extra"), PREVIOUS).unwrap();
    old_variant(&fx, REPO, "extra", &dir);
    let extra = root.join("bin/extra");
    let original = Path::new("../packages/extra/extra");
    std::os::unix::fs::symlink(original, &extra).unwrap();

    let path = root.join("selected.stav");
    let path = path.to_str().unwrap();
    let source = r#"package extra { repo = "main" }
package foo {
  repo = "main"
  binaries = [{ source = "foo" }, { source = "foo", link_as = "extra" }, { source = "missing" }]
}
"#;
    fs::write(path, source).unwrap();
    for _ in 0..2 {
        let diff = prune_plan(&fx, path).await;
        assert_eq!(diff.in_sync, ["extra@1"]);
        assert_eq!(diff.to_remove.len(), 1);
        let report = execute_apply(&fx.ctx, diff, false, path).await.unwrap();
        assert_eq!(report.failed.len(), 1);
        assert_eq!(report.removed_count, 0);
        assert_old_command(&fx, old);
        assert_eq!(extra.read_link().unwrap(), original);
    }
    fs::write(path, source.replace(r#", { source = "missing" }"#, "")).unwrap();
    let diff = prune_plan(&fx, path).await;
    let report = execute_apply(&fx.ctx, diff, false, path).await.unwrap();
    assert_eq!(report.installed_count, 1);
    assert_eq!(report.removed_count, 1);
    assert_eq!(
        extra.read_link().unwrap(),
        root.join("bin/foo").read_link().unwrap()
    );
    assert!(dir.join("extra").is_file());
}

fn pin_foo(fx: &Fixture) {
    let id = crate::switch::list_variants(&fx.ctx, "foo").unwrap()[0]
        .package
        .id;
    fx.ctx
        .diesel_core_db()
        .unwrap()
        .with_conn(|conn| CoreRepository::set_pinned(conn, id as i32, true))
        .unwrap();
}

// None runs apply. Some(keep) runs the same replacement as an update
// with or without --keep, while the failed mapping is still pending.
async fn replace_with_failed_mapping(
    fx: &Fixture,
    path: &str,
    rollback_first: bool,
    update_keep: Option<bool>,
) {
    use soar_config::packages::BinaryMapping;

    use crate::utils::{PendingCommands, link_commands};

    let bin = fx.root.path().join("bin");
    let store = fx.root.path().join("packages");
    let legacy = bin.join("legacy");
    let original = legacy.read_link().unwrap();
    let diff = prune_plan(fx, path).await;
    assert_eq!(diff.to_update.len(), 1);
    assert_eq!(diff.to_remove.len(), 1);

    // Hold bar's failed mapping open while foo records the new
    // version, or let it roll back just before that notification.
    let bar = store.join("bar-v2");
    fs::create_dir(&bar).unwrap();
    fs::write(bar.join("bar"), crate::test_http::PROGRAM).unwrap();
    let mut pending = Some(PendingCommands::default());
    let mappings = [
        BinaryMapping {
            source: "bar".into(),
            link_as: Some("legacy".into()),
        },
        BinaryMapping {
            source: "missing".into(),
            link_as: None,
        },
    ];
    assert!(
        link_commands(
            &bar,
            &bin,
            None,
            "bar",
            "2",
            None,
            Some(&mappings),
            None,
            None,
            pending.as_mut(),
            false,
        )
        .is_err()
    );
    assert_eq!(legacy.read_link().unwrap(), bar.join("bar"));
    if rollback_first {
        drop(pending.take());
        assert_eq!(legacy.read_link().unwrap(), original);
    }
    if let Some(keep) = update_keep {
        let mut target = diff.to_update.into_iter().next().unwrap().1;
        assert!(target.package.pkg_family.is_none());
        target.keep_others = keep;
        let report = install_targets(
            &fx.ctx,
            vec![target],
            &InstallOptions::default(),
            InstallMode::Update,
        )
        .await
        .unwrap();
        assert_eq!((report.installed.len(), report.failed.len()), (1, 0));
    } else {
        let report = execute_apply(&fx.ctx, diff, false, path).await.unwrap();
        assert_eq!((report.updated_count, report.failed.len()), (1, 0));
    }
    if !rollback_first {
        assert_eq!(legacy.read_link().unwrap(), bar.join("bar"));
    }
    drop(pending);
}

#[tokio::test]
async fn prune_does_not_restore_commands_of_a_retired_version_after_an_overlap() {
    if rerun_prune("prune_does_not_restore_commands_of_a_retired_version_after_an_overlap") {
        return;
    }
    use std::os::unix::fs::symlink;

    for (pinned, in_place, update_keep) in [
        (false, false, None),
        (true, false, None),
        (false, true, None),
        (true, false, Some(true)),
        (false, true, Some(false)),
    ] {
        for rollback_first in [false, true] {
            let fx = replacement();
            let root = fx.root.path();
            let bin = root.join("bin");
            let store = root.join("packages");
            old_command(&fx, "other");
            let selected = root.join("selected.stav");
            let path = selected.to_str().unwrap();
            fs::write(
                path,
                "package foo {\n repo = \"main\"\n version = \"2\"\n}\n",
            )
            .unwrap();
            let package = &prune_plan(&fx, path).await.to_install[0].1.package;
            let dir = if in_place {
                crate::install::install_dir_name(package)
            } else {
                "foo-v1".to_string()
            };
            symlink(&store, root.join("store")).unwrap();
            let actual = store.join(&dir);
            let alias = root.join("store").join(&dir);
            fs::create_dir(&actual).unwrap();
            fs::write(actual.join("foo"), PREVIOUS).unwrap();
            old_variant(&fx, REPO, "foo", if in_place { &alias } else { &actual });
            if pinned {
                pin_foo(&fx);
            }
            let legacy = bin.join("legacy");
            let original = if pinned || in_place { &alias } else { &actual }.join("foo");
            symlink(&original, &legacy).unwrap();
            replace_with_failed_mapping(&fx, path, rollback_first, update_keep).await;
            if in_place {
                assert_eq!(legacy.read_link().unwrap(), original);
                assert_eq!(
                    fs::read(&legacy).unwrap(),
                    crate::test_http::PROGRAM.as_bytes()
                );
            } else {
                let variants = crate::switch::list_variants(&fx.ctx, "foo").unwrap();
                let old = variants.iter().find(|v| v.package.version == "1");
                assert_eq!(old.map(|v| v.is_active), pinned.then_some(false));
                assert_eq!(actual.exists(), pinned);
                assert!(
                    !legacy.is_symlink(),
                    "pinned={pinned}, rollback_first={rollback_first}, update_keep={update_keep:?}"
                );
            }
            assert_eq!(
                fs::read(bin.join("foo")).unwrap(),
                crate::test_http::PROGRAM.as_bytes()
            );
        }
    }
}

#[tokio::test]
async fn prune_does_not_restore_a_removed_recipe_layout_after_an_overlap() {
    if rerun_prune("prune_does_not_restore_a_removed_recipe_layout_after_an_overlap") {
        return;
    }
    let program = crate::test_http::PROGRAM;
    let port = serve(program.as_bytes().to_vec());
    let checksum = soar_utils::hash::hash_string(program);
    for (pinned, alias, update_keep) in [
        (false, false, None),
        (false, true, None),
        (true, true, None),
        (false, true, Some(false)),
        (false, true, Some(true)),
        (true, true, Some(true)),
    ] {
        for rollback_first in [false, true] {
            let fx = fixture(&[]);
            let root = fx.root.path();
            let selected = root.join("selected.stav");
            let path = selected.to_str().unwrap();
            let recipe = |command: &str| {
                format!(
                    r#"import "soar/host" as host
recipe foo {{
  version = "1"
  update = github(repo = "owner/foo")
  artifact main {{
    arch = host.arch
    url = "http://127.0.0.1:{port}/foo"
    blake3 = "{checksum}"
    install_as = "bin/{command}"
  }}
}}
"#
                )
            };
            fs::write(path, recipe("legacy")).unwrap();
            let first = prune_plan(&fx, path).await;
            assert!(!first.to_install[0].1.pinned);
            let report = execute_apply(&fx.ctx, first, false, path).await.unwrap();
            assert_eq!(report.installed_count, 1);
            if pinned {
                pin_foo(&fx);
            }
            let legacy = root.join("bin/legacy");
            let old = legacy.read_link().unwrap();
            let store = root.join("packages");
            let foreign = root.join("foreign").join(old.strip_prefix(&store).unwrap());
            let unrelated = root.join("bin/unrelated");
            std::os::unix::fs::symlink(&foreign, &unrelated).unwrap();
            if alias {
                std::os::unix::fs::symlink(&store, root.join("alias")).unwrap();
                let target = root.join("alias").join(old.strip_prefix(&store).unwrap());
                fs::remove_file(&legacy).unwrap();
                std::os::unix::fs::symlink(target, &legacy).unwrap();
            }
            let original = legacy.read_link().unwrap();
            old_command(&fx, "other");
            fs::write(path, recipe("new")).unwrap();
            replace_with_failed_mapping(&fx, path, rollback_first, update_keep).await;
            assert_eq!(old.exists(), pinned);
            assert_eq!(unrelated.read_link().unwrap(), foreign);
            assert_eq!(
                legacy.is_symlink(),
                pinned,
                "alias={alias}, rollback_first={rollback_first}, update_keep={update_keep:?}"
            );
            if pinned {
                assert_eq!(legacy.read_link().unwrap(), original);
            }
            assert_eq!(fs::read(root.join("bin/new")).unwrap(), program.as_bytes());
        }
    }
}

#[tokio::test]
async fn a_fresh_apply_links_and_records_expanded_and_default_portable_paths() {
    if rerun_with_fixture_paths(
        "a_fresh_apply_links_and_records_expanded_and_default_portable_paths",
    ) {
        return;
    }
    let mut fx = fixture(&[]);
    let portable = fx.root.path().join("selected-portable");
    let mut config = fx.ctx.config().clone();
    config.portable_dirs = Some(portable.display().to_string());
    assert_eq!(config.get_portable_dirs().unwrap(), portable);
    fx.ctx = SoarContext::new(config, Arc::new(NullSink));
    let port = serve(b"\x7fELF\0\0\0\0RI\x02\0".to_vec());
    let entry = fx.root.path().join("soar.stav");
    // Keep the expanded home beneath the fixture, not in the user's directory.
    let root = fx.root.path().display();
    let home = soar_utils::path::home_dir();
    assert!(
        !home
            .components()
            .any(|c| c == std::path::Component::ParentDir)
    );
    let source = format!(
        r#"package hello {{
  url = "http://127.0.0.1:{port}/hello"
  portable {{
    home = "{root}/data$HOME"
    cache = ""
  }}
}}
"#
    );
    fs::write(&entry, &source).unwrap();
    let packages = PackagesConfig::load(entry.to_str()).unwrap();
    let diff = compute_diff(&fx.ctx, &packages.resolved_packages(), false)
        .await
        .unwrap();
    let report = execute_apply(&fx.ctx, diff, false, entry.to_str().unwrap())
        .await
        .unwrap();
    assert_eq!(report.installed_count, 1);
    let installed = installed_local(fx.ctx.diesel_core_db().unwrap(), "hello", None, None)
        .unwrap()
        .unwrap();
    let expected = format!("{root}/data{}", home.display());
    assert_eq!(installed.portable_home.as_deref(), Some(expected.as_str()));
    let link = Path::new(&installed.installed_path).join("hello.home");
    assert_eq!(
        fs::read_link(link).unwrap(),
        Path::new(&expected).join("hello.home")
    );
    assert_eq!(installed.portable_cache.as_deref(), Some(""));
    let cache = fs::read_link(Path::new(&installed.installed_path).join("hello.cache")).unwrap();
    let family = installed.pkg_family.as_deref().unwrap();
    assert_eq!(cache, portable.join(format!("hello-{family}/hello.cache")));
    assert!(cache.is_dir());
    assert!(!fx.root.path().join("portable").exists());
    assert_eq!(fs::read_to_string(entry).unwrap(), source);
}

#[tokio::test]
async fn retrying_apply_without_portable_paths_leaves_no_failed_home_link() {
    if rerun_with_fixture_paths("retrying_apply_without_portable_paths_leaves_no_failed_home_link")
    {
        return;
    }
    let fx = fixture(&[]);
    let port = serve(b"\x7fELF\0\0\0\0RI\x02\0".to_vec());
    let entry = fx.root.path().join("soar.stav");
    let entry = entry.to_str().unwrap();
    let root = fx.root.path().display();
    let blocked = fx.root.path().join("blocked");
    fs::write(&blocked, "mine").unwrap();
    let declaration =
        format!("package hello {{\n  url = \"http://127.0.0.1:{port}/hello\"\n  version = \"1\"\n");
    let resolve = || {
        PackagesConfig::load(Some(entry))
            .unwrap()
            .resolved_packages()
    };
    fs::write(
        entry,
        format!(
            "{declaration}  portable {{\n    home = \"{root}/data\"\n    cache = \"{root}/blocked\"\n  }}\n}}\n"
        ),
    )
    .unwrap();
    let diff = compute_diff(&fx.ctx, &resolve(), false).await.unwrap();
    let report = execute_apply(&fx.ctx, diff, false, entry).await.unwrap();
    assert_eq!(report.failed.len(), 1);
    let db = fx.ctx.diesel_core_db().unwrap();
    assert_eq!(db.with_conn(CoreRepository::count).unwrap(), 0);
    let data = fx.root.path().join("data/hello.home");
    assert!(
        data.is_dir(),
        "home must have been set up before cache failed"
    );
    fs::write(data.join("saved"), "keep").unwrap();

    fs::write(entry, format!("{declaration}}}\n")).unwrap();
    let diff = compute_diff(&fx.ctx, &resolve(), false).await.unwrap();
    let report = execute_apply(&fx.ctx, diff, false, entry).await.unwrap();
    assert_eq!(report.installed_count, 1);
    let installed = installed_local(db, "hello", None, None).unwrap().unwrap();
    assert!(
        db.with_conn(|c| CoreRepository::get_portable(c, installed.id as i32))
            .unwrap()
            .is_none()
    );
    let link = Path::new(&installed.installed_path).join("hello.home");
    assert_eq!(
        link.symlink_metadata().unwrap_err().kind(),
        std::io::ErrorKind::NotFound
    );
    assert_eq!(fs::read_to_string(data.join("saved")).unwrap(), "keep");
    assert_eq!(fs::read_to_string(blocked).unwrap(), "mine");
}

#[tokio::test]
async fn a_failed_post_download_hook_leaves_nothing_for_the_retry() {
    if rerun_with_fixture_paths("a_failed_post_download_hook_leaves_nothing_for_the_retry") {
        return;
    }
    retry_archive("post_download").await;
}

#[tokio::test]
async fn a_failed_post_extract_hook_leaves_nothing_for_the_retry() {
    if rerun_with_fixture_paths("a_failed_post_extract_hook_leaves_nothing_for_the_retry") {
        return;
    }
    retry_archive("post_extract").await;
}

async fn retry_archive(hook: &str) {
    let fx = fixture(&[]);
    // A gzip stream containing a synthetic ELF header, never executed.
    let program = b"\x7fELF\0\0\0\0\0\0\0\0";
    let gzip = b"\x1f\x8b\x08\0\0\0\0\0\x02\xff\xabw\xf5qc\x80\x02\0\xe4\xf0\x1a\xa3\x0c\0\0\0";
    let port = serve_with_head(gzip.to_vec(), false);
    let entry = fx.root.path().join("soar.stav");
    let entry = entry.to_str().unwrap();
    let flag = fx.root.path().join("retry");
    let flag = flag.display();
    fs::write(
        entry,
        format!(
            r#"package hello {{
  url = "http://127.0.0.1:{port}/hello.gz"
  version = "1"
  hooks {{ {hook} = "test -f '{flag}' || {{ : > '{flag}' && exit 13; }}" }}
}}
"#
        ),
    )
    .unwrap();
    let resolve = || {
        PackagesConfig::load(Some(entry))
            .unwrap()
            .resolved_packages()
    };
    let packages = fx.root.path().join("packages");
    let entries = || {
        fs::read_dir(&packages)
            .map(|d| d.count())
            .unwrap_or_default()
    };

    let diff = compute_diff(&fx.ctx, &resolve(), false).await.unwrap();
    let report = execute_apply(&fx.ctx, diff, false, entry).await.unwrap();
    assert_eq!(report.failed.len(), 1);
    let db = fx.ctx.diesel_core_db().unwrap();
    assert_eq!(db.with_conn(CoreRepository::count).unwrap(), 0);
    assert_eq!(entries(), 0);

    let diff = compute_diff(&fx.ctx, &resolve(), false).await.unwrap();
    let report = execute_apply(&fx.ctx, diff, false, entry).await.unwrap();
    assert_eq!(report.installed_count, 1);
    let installed = installed_local(db, "hello", None, None).unwrap().unwrap();
    let dir = Path::new(&installed.installed_path);
    assert_eq!(fs::read(fx.root.path().join("bin/hello")).unwrap(), program);
    assert_eq!(fs::read(dir.join("hello")).unwrap(), program);
    assert!(
        !fs::read_dir(dir)
            .unwrap()
            .any(|item| item.unwrap().path().is_dir())
    );
}

fn commanded(url: &str) -> ResolvedPackage {
    ResolvedPackage {
        url: Some(url.to_owned()),
        version_command: Some("echo 1.0".to_owned()),
        ..declared(None)
    }
}

#[tokio::test]
async fn a_retained_version_cannot_satisfy_another_local_family() {
    let fx = fixture(&[]);
    for version in ["1", "2"] {
        fx.ctx
            .diesel_core_db()
            .unwrap()
            .with_conn(|conn| {
                CoreRepository::insert(
                    conn,
                    &NewPackage {
                        repo_name: "local",
                        pkg_name: "foo",
                        pkg_family: Some("example.invalid.a"),
                        version,
                        installed_path: &format!("/packages/foo-{version}"),
                        installed_date: "2026-12-12 00:00:00",
                        profile: "default",
                        is_installed: true,
                        unlinked: version == "1",
                        ..Default::default()
                    },
                )
            })
            .unwrap();
    }
    let select = |family: Option<&str>| {
        ResolvedPackage {
            family: family.map(str::to_owned),
            version: Some("2".to_owned()),
            url: Some("https://example.invalid/b/foo".to_owned()),
            ..declared(None)
        }
    };
    let other = select(Some("EXAMPLE.invalid.b"));
    let diff = compute_diff(&fx.ctx, std::slice::from_ref(&other), true)
        .await
        .unwrap();
    assert_eq!(
        target(&diff.to_install).pkg_family.as_deref(),
        Some("example.invalid.b")
    );
    assert!(diff.to_install[0].1.existing_install.is_none());
    assert_eq!(diff.to_remove.len(), 2);

    for command in ["exit 1", "echo 2; echo https://example.invalid/a/foo"] {
        let missing = ResolvedPackage {
            url: None,
            version_command: Some(command.to_owned()),
            ..other.clone()
        };
        let diff = compute_diff(&fx.ctx, &[missing], true).await.unwrap();
        assert_eq!(diff.not_found.len(), 1);
        assert!(diff.in_sync.is_empty() && !diff.has_changes());
    }

    for family in [None, Some("EXAMPLE.invalid.a")] {
        let diff = compute_diff(&fx.ctx, &[select(family)], true)
            .await
            .unwrap();
        assert_eq!(diff.in_sync.len(), 1);
        assert!(!diff.has_changes());
    }
}

#[tokio::test]
async fn a_version_command_at_the_installed_version_and_url_is_in_sync() {
    let fx = fixture(&[]);
    installed(&fx, "local", "1.0", "aa", Some("https://a.example/foo-1.0"));

    let diff = diff_of(&fx, commanded("https://a.example/foo-{version}")).await;

    assert!(diff.to_update.is_empty() && diff.to_install.is_empty());
    assert_eq!(diff.in_sync.len(), 1);
}

#[tokio::test]
async fn a_version_command_at_the_installed_version_from_another_url_installs_it() {
    let fx = fixture(&[]);
    installed(&fx, "local", "1.0", "aa", Some("https://a.example/foo-1.0"));

    let diff = diff_of(&fx, commanded("https://b.example/foo-{version}")).await;

    assert!(diff.in_sync.is_empty() && diff.to_lock.is_empty());
    let changes: Vec<_> = diff
        .to_install
        .iter()
        .chain(&diff.to_update)
        .cloned()
        .collect();
    assert_eq!(target(&changes).download_url, "https://b.example/foo-1.0");
}

#[tokio::test]
async fn a_version_command_at_the_installed_version_from_another_path_installs_it() {
    let fx = fixture(&[]);
    installed(&fx, "local", "1.0", "aa", Some("https://a.example/foo-1.0"));

    let diff = diff_of(&fx, commanded("https://a.example/mirror/foo-{version}")).await;

    assert!(diff.in_sync.is_empty() && diff.to_lock.is_empty());
    let changes: Vec<_> = diff
        .to_install
        .iter()
        .chain(&diff.to_update)
        .cloned()
        .collect();
    assert_eq!(
        target(&changes).download_url,
        "https://a.example/mirror/foo-1.0"
    );
}

#[tokio::test]
async fn an_unchanged_ghcr_install_is_in_sync() {
    let fx = fixture(&[]);
    fx.ctx
        .diesel_core_db()
        .unwrap()
        .with_conn(|conn| {
            CoreRepository::insert(
                conn,
                &NewPackage {
                    repo_name: "local",
                    pkg_name: "foo",
                    pkg_family: Some("owner.foo"),
                    version: "1.0",
                    download_url: Some(""),
                    installed_path: "/packages/foo",
                    installed_date: "2026-12-12 00:00:00",
                    profile: "default",
                    is_installed: true,
                    ..Default::default()
                },
            )
        })
        .unwrap();
    let pkg = ResolvedPackage {
        url: Some("ghcr.io/owner/foo:1.0".to_owned()),
        ..declared(None)
    };

    let diff = diff_of(&fx, pkg).await;

    assert!(diff.to_update.is_empty() && diff.to_install.is_empty());
    assert_eq!(diff.in_sync.len(), 1);
}

fn migrated(url: Option<&str>, github: Option<&str>) -> ResolvedPackage {
    ResolvedPackage {
        url: url.map(str::to_owned),
        github: github.map(str::to_owned),
        asset_pattern: github.map(|_| "foo-*.tar.gz".to_owned()),
        version: Some("1.0".to_owned()),
        ..declared(None)
    }
}

/// What a migration finds for `pkg` when `foo` 1.0 was installed from
/// `url`. The database is closed first, as it is when a migration runs.
fn migration_finds(url: &str, pkg: ResolvedPackage) -> HashMap<String, Locked> {
    let root = TempDir::new().unwrap();
    let mut db = DbConnection::open(root.path().join("soar.db"), DbType::Core).unwrap();
    CoreRepository::insert(
        db.conn(),
        &NewPackage {
            repo_name: "local",
            pkg_name: "foo",
            version: "1.0",
            download_url: Some(url),
            installed_path: "/packages/foo",
            installed_date: "2026-12-12 00:00:00",
            profile: "default",
            is_installed: true,
            ..Default::default()
        },
    )
    .unwrap();
    drop(db);
    installed_local_locks_in(&root.path().join("soar.db"), &[pkg]).unwrap()
}

#[test]
fn a_migration_takes_an_install_from_the_declared_url() {
    let pkg = migrated(Some("https://a.example/foo-{version}"), None);

    let locks = migration_finds("https://a.example/foo-1.0", pkg);

    assert_eq!(locks["foo"].version, "1.0");
}

#[test]
fn a_migration_skips_an_install_from_another_url() {
    let pkg = migrated(Some("https://b.example/foo-{version}"), None);

    assert!(migration_finds("https://a.example/foo-1.0", pkg).is_empty());
}

#[test]
fn a_migration_skips_an_install_from_another_forge_project() {
    let release = "https://github.com/a/foo/releases/download/v1.0/foo-1.0.tar.gz";

    let ours = migration_finds(release, migrated(None, Some("a/foo")));
    let theirs = migration_finds(release, migrated(None, Some("b/foo")));

    assert_eq!(ours["foo"].url.as_deref(), Some(release));
    assert!(theirs.is_empty());
}

/// A recipe for `foo` 1.0 that downloads `url`, whose checksum is `blake3`.
fn recipe_at(dir: &TempDir, url: &str, blake3: &str) -> ResolvedPackage {
    let entry = dir.path().join("soar.stav");
    let text = format!(
        "import \"soar/host\" as host\n\nrecipe foo {{\n  version = \"1.0\"\n  update  = \
         github(repo = \"owner/foo\")\n  artifact main {{\n    arch   = host.arch\n    url    = \
         \"{url}\"\n    blake3 = \"{blake3}\"\n  }}\n}}\n"
    );
    fs::write(&entry, text).unwrap();
    PackagesConfig::load(Some(entry.to_str().unwrap()))
        .unwrap()
        .resolved_packages()
        .remove(0)
}

/// Records the build that `pkg` plans as installed from
/// `https://a.example/foo` into its directory under `packages`.
fn recipe_installed_from_a(fx: &Fixture, pkg: &ResolvedPackage, packages: &Path) {
    let (package, _) = crate::recipe::plan(pkg, pkg.recipe.as_deref().unwrap(), false).unwrap();
    let path = packages
        .join(crate::install::install_dir_name(&package))
        .display()
        .to_string();
    fx.ctx
        .diesel_core_db()
        .unwrap()
        .with_conn(|conn| {
            CoreRepository::insert(
                conn,
                &NewPackage {
                    repo_name: "local",
                    pkg_name: "foo",
                    version: "1.0",
                    checksum: Some("aa"),
                    download_url: Some("https://a.example/foo"),
                    installed_path: &path,
                    installed_date: "2026-12-12 00:00:00",
                    profile: "default",
                    is_installed: true,
                    ..Default::default()
                },
            )
        })
        .unwrap();
}

#[tokio::test]
async fn a_recipe_moved_to_another_mirror_keeps_its_install() {
    let fx = fixture(&[]);
    let dir = TempDir::new().unwrap();
    let pkg = recipe_at(&dir, "https://b.example/foo", "aa");
    let packages = fx.ctx.config().get_packages_path(None).unwrap();
    recipe_installed_from_a(&fx, &pkg, &packages);

    let diff = diff_of(&fx, pkg).await;

    assert!(diff.to_update.is_empty() && diff.to_install.is_empty());
    assert_eq!(diff.in_sync.len(), 1);
    assert_eq!(
        diff.to_lock[0].1.url.as_deref(),
        Some("https://b.example/foo")
    );
}

#[tokio::test]
async fn a_recipe_installed_under_another_root_is_installed_again() {
    let fx = fixture(&[]);
    let dir = TempDir::new().unwrap();
    let pkg = recipe_at(&dir, "https://a.example/foo", "aa");
    recipe_installed_from_a(&fx, &pkg, Path::new("/elsewhere/packages"));

    let diff = diff_of(&fx, pkg).await;

    assert!(diff.in_sync.is_empty() && diff.to_lock.is_empty());
    assert_eq!(diff.to_update.len(), 1);
}

#[tokio::test]
async fn an_update_keeps_a_recipe_moved_to_another_mirror() {
    let fx = fixture(&[]);
    let dir = TempDir::new().unwrap();
    let pkg = recipe_at(&dir, "https://b.example/foo", "aa");
    let packages = fx.ctx.config().get_packages_path(None).unwrap();
    recipe_installed_from_a(&fx, &pkg, &packages);
    let db = fx.ctx.diesel_core_db().unwrap().clone();
    let existing = installed_local(&db, "foo", None, None).unwrap().unwrap();
    let recipe = pkg.recipe.as_deref().unwrap();

    assert!(
        crate::update::check_recipe_update(&existing, &pkg, recipe, &fx.ctx)
            .unwrap()
            .is_none()
    );

    let rebuilt = recipe_at(&dir, "https://b.example/foo", "bb");
    let rebuilt_recipe = rebuilt.recipe.as_deref().unwrap();
    assert!(
        crate::update::check_recipe_update(&existing, &rebuilt, rebuilt_recipe, &fx.ctx)
            .unwrap()
            .is_some()
    );
}

#[tokio::test]
async fn an_update_does_not_take_the_url_for_a_changed_checksum() {
    let fx = fixture(&[]);
    let dir = TempDir::new().unwrap();
    let pkg = recipe_at(&dir, "https://a.example/foo", "bb");
    let packages = fx.ctx.config().get_packages_path(None).unwrap();
    recipe_installed_from_a(&fx, &pkg, &packages);
    let db = fx.ctx.diesel_core_db().unwrap().clone();
    let existing = installed_local(&db, "foo", None, None).unwrap().unwrap();
    let recipe = pkg.recipe.as_deref().unwrap();

    assert!(
        crate::update::check_recipe_update(&existing, &pkg, recipe, &fx.ctx)
            .unwrap()
            .is_some()
    );
}

#[tokio::test]
async fn shared_links_change_only_once_the_replacement_is_recorded() {
    if rerun_prune("shared_links_change_only_once_the_replacement_is_recorded") {
        return;
    }
    // A synthetic RunImage enables portable setup after command linking.
    let port = serve(b"\x7fELF\0\0\0\0RI\x02\0".to_vec());
    for mode in [
        InstallMode::Apply,
        InstallMode::Update,
        InstallMode::Install,
    ] {
        let mut fx = fixture(&[]);
        let mut config = fx.ctx.config().clone();
        config.completions = Some(vec!["bash".into()]);
        fx.ctx = SoarContext::new(config, Arc::new(NullSink));
        let root = fx.root.path();
        let path = root.join("selected.stav");
        let path = path.to_str().unwrap();
        let declare = |version: u8| {
            let extra = if version == 2 {
                " && echo extra > share/man/man1/extra.1"
            } else {
                ""
            };
            let source = format!(
                r#"package hello {{
    url = "http://127.0.0.1:{port}/hello"
    version = "{version}"
    portable {{ cache = "" }}
    hooks {{
        post_extract = "mkdir -p share/man/man1 share/bash-completion/completions && echo {version} > share/man/man1/hello.1 && echo {version} > share/bash-completion/completions/hello{extra}"
    }}
}}
"#
            );
            fs::write(path, source).unwrap();
        };
        declare(1);
        let first = execute_apply(&fx.ctx, prune_plan(&fx, path).await, false, path)
            .await
            .unwrap();
        assert_eq!(first.installed_count, 1);
        let page = root.join("share/man/man1/hello.1");
        let extra = page.with_file_name("extra.1");
        let completion =
            soar_utils::path::xdg_data_home().join("bash-completion/completions/hello");
        let links = [root.join("bin/hello"), page, completion.clone()];
        let previous = links.each_ref().map(|link| link.read_link().unwrap());

        declare(2);
        let mut plan = prune_plan(&fx, path).await;
        assert_eq!(plan.to_update.len(), 1);
        let mut target = plan.to_update.pop().unwrap().1;
        let mut failed = target.clone();
        let hooks = failed.hooks.as_mut().unwrap();
        hooks
            .post_extract
            .as_mut()
            .unwrap()
            .push_str(" && : > hello.cache");
        if mode == InstallMode::Install {
            // Force a reinstall into the same directory. Its files move
            // aside before the new ones are linked.
            failed.package.version = "1".into();
            assert_eq!(
                previous[0].parent().unwrap(),
                root.join("packages")
                    .join(crate::install::install_dir_name(&failed.package))
            );
        }
        let run = |target| {
            async {
                install_targets(&fx.ctx, vec![target], &InstallOptions::default(), mode)
                    .await
                    .unwrap()
            }
        };
        let report = run(failed).await;
        assert_eq!(report.failed.len(), 1);
        assert!(
            report.failed[0].error.contains("hello.cache"),
            "{:?}",
            report.failed
        );
        assert_eq!(
            links.each_ref().map(|link| link.read_link().unwrap()),
            previous
        );
        assert!(!extra.is_symlink());
        assert_eq!(fs::read_to_string(&completion).unwrap(), "1\n");
        assert_eq!(fs::read_to_string(&links[1]).unwrap(), "1\n");
        let installed = installed_local(fx.ctx.diesel_core_db().unwrap(), "hello", None, None)
            .unwrap()
            .unwrap();
        assert_eq!(installed.version, "1");

        // Even an error from a post-install hook happens after recording.
        if mode == InstallMode::Update {
            target.hooks.as_mut().unwrap().post_install =
                Some(r#"test -L "$BIN_DIR/../share/man/man1/extra.1" && exit 19"#.into());
        }
        let report = run(target).await;
        if mode == InstallMode::Update {
            assert!(
                report.failed[0].error.contains("exit code: 19"),
                "{:?}",
                report.failed
            );
        } else {
            assert_eq!(report.installed.len(), 1, "{:?}", report.failed);
        }
        assert_eq!(fs::read_to_string(&links[1]).unwrap(), "2\n");
        assert_eq!(fs::read_to_string(&completion).unwrap(), "2\n");
        assert_eq!(fs::read_to_string(&extra).unwrap(), "extra\n");
        fs::remove_file(completion).unwrap();
    }
}

#[tokio::test]
async fn a_failed_install_cannot_hide_a_retiring_shared_owner() {
    use std::{os::unix::fs::symlink, path::PathBuf};

    use soar_core::package::remove::remove_install_links;
    use soar_events::{EventSink, InstallStage};

    use crate::utils::retire_commands;

    if rerun_prune("a_failed_install_cannot_hide_a_retiring_shared_owner") {
        return;
    }

    // A retained version can be deactivated by a different package
    // install while this one is between linking and recording.
    struct Retire {
        config: Config,
        first: PathBuf,
        second: PathBuf,
    }
    impl EventSink for Retire {
        fn emit(&self, event: SoarEvent) {
            if let SoarEvent::Installing {
                stage: InstallStage::DesktopIntegration,
                ..
            } = event
            {
                let bin = self.config.get_bin_path().unwrap();
                // The first retirement was announced before linking.
                remove_install_links(&self.config, &self.first, None).unwrap();
                retire_commands(&bin, &self.second);
                remove_install_links(&self.config, &self.second, None).unwrap();
                let shared = bin.parent().unwrap().join("share/man/man1");
                let taken = shared.join("taken.1");
                fs::remove_file(&taken).unwrap();
                fs::write(taken, "mine").unwrap();
                fs::remove_file(shared.join("deleted.1")).unwrap();
            }
        }
    }

    let mut fx = fixture(&[]);
    let root = fx.root.path();
    let store = root.join("packages");
    let bin = root.join("bin");
    let man = root.join("share/man");
    let shared = man.join("man1");
    fs::create_dir_all(&shared).unwrap();
    symlink(".", man.join("en")).unwrap();
    let first = store.join("first-1");
    let second = store.join("second-1");
    fs::create_dir_all(second.join("share")).unwrap();
    symlink(root.join("common"), second.join("share/man")).unwrap();
    fs::create_dir_all(root.join("common/man1")).unwrap();
    for (dir, name) in [(&first, "first"), (&second, "second")] {
        fs::create_dir_all(dir.join("share/man/man1")).unwrap();
        old_variant(&fx, "old", name, dir);
        let retired = fx
            .ctx
            .diesel_core_db()
            .unwrap()
            .with_conn(|conn| CoreRepository::unlink_others(conn, name, "new", None, None, "2"))
            .unwrap();
        assert_eq!(retired, [dir.to_str().unwrap()]);
        let page = dir.join(format!("share/man/man1/{name}.1"));
        fs::write(&page, "retained").unwrap();
        symlink(&page, shared.join(format!("{name}.1"))).unwrap();
    }
    let other = store.join("other-1");
    fs::create_dir(&other).unwrap();
    fs::write(other.join("page"), "other").unwrap();
    for name in ["taken.1", "deleted.1", "other.1"] {
        symlink(other.join("page"), shared.join(name)).unwrap();
    }
    fs::write(shared.join("local.1"), "local").unwrap();
    symlink(root.join("foreign"), shared.join("external.1")).unwrap();
    let config = fx.ctx.config().clone();
    fx.ctx = SoarContext::new(
        config.clone(),
        Arc::new(Retire {
            config,
            first,
            second,
        }),
    );
    let port = serve(b"\x7fELF\0\0\0\0RI\x02\0".to_vec());
    let path = root.join("selected.stav");
    let path = path.to_str().unwrap();
    fs::write(path, format!(r#"package hello {{
    url = "http://127.0.0.1:{port}/hello"
    version = "1"
    portable {{ cache = "" }}
    hooks {{
        post_extract = "mkdir -p share/man/man1 share/man/en/man1 && for n in first second taken deleted other local external alias; do : > share/man/man1/$n.1; done && : > share/man/en/man1/alias.1 && : > hello.cache"
    }}
}}
"#)).unwrap();
    let packages = PackagesConfig::load(Some(path))
        .unwrap()
        .resolved_packages();
    let plan = compute_diff(&fx.ctx, &packages, false).await.unwrap();
    retire_commands(&bin, &store.join("first-1"));
    let report = execute_apply(&fx.ctx, plan, false, path).await.unwrap();
    assert_eq!(report.failed.len(), 1);
    let leaked: Vec<_> = ["first.1", "second.1", "alias.1", "deleted.1"]
        .into_iter()
        .filter(|name| shared.join(name).is_symlink())
        .collect();
    assert!(
        leaked.is_empty(),
        "links published or resurrected: {leaked:?}"
    );
    assert_eq!(fs::read_to_string(shared.join("taken.1")).unwrap(), "mine");
    assert_eq!(fs::read_to_string(shared.join("other.1")).unwrap(), "other");
    assert_eq!(fs::read_to_string(shared.join("local.1")).unwrap(), "local");
    assert_eq!(
        shared.join("external.1").read_link().unwrap(),
        root.join("foreign")
    );
}

/// Stamps `file` as the run file of every installed `foo`, as soar does at
/// the end of an install.
fn stamp_run_file(fx: &Fixture, file: &Path) {
    let stamp = soar_db::models::types::FileStamp::of(file).unwrap();
    fx.ctx
        .diesel_core_db()
        .unwrap()
        .with_conn(|conn| {
            let rows = CoreRepository::list_filtered(
                conn, None, None, None, None, None, None, None, None,
            )?;
            for pkg in rows.iter().filter(|p| p.pkg_name == "foo") {
                CoreRepository::set_file_stamps(conn, pkg.id, std::slice::from_ref(&stamp))?;
            }
            Ok(())
        })
        .unwrap();
}

/// Replaces `file` as a self-updating AppImage does: a new file is renamed
/// over it.
fn replace_by_rename(file: &Path) {
    let next = file.with_extension("next");
    fs::write(&next, b"newer build").unwrap();
    fs::rename(next, file).unwrap();
}

async fn kept_modified_names(fx: &Fixture, pkg: ResolvedPackage) -> Vec<String> {
    let diff = compute_diff(&fx.ctx, std::slice::from_ref(&pkg), false)
        .await
        .unwrap();
    let installed: Vec<InstalledPackage> = fx
        .ctx
        .diesel_core_db()
        .unwrap()
        .with_conn(|conn| {
            CoreRepository::list_filtered(conn, None, None, None, None, None, None, None, None)
        })
        .unwrap()
        .into_iter()
        .map(Into::into)
        .collect();
    kept_modified(&[pkg], &installed, &diff)
        .iter()
        .map(|p| format!("{}@{}", p.pkg_name, p.version))
        .collect()
}

#[tokio::test]
async fn an_install_in_sync_that_changed_on_disk_is_reported() {
    let fx = fixture(&[entry("1.0", "aa", "foo")]);
    installed(&fx, REPO, "1.0", "aa", None);
    let file = fx.root.path().join("foo");
    fs::write(&file, b"build soar installed").unwrap();
    stamp_run_file(&fx, &file);

    assert!(kept_modified_names(&fx, declared(None)).await.is_empty());

    replace_by_rename(&file);
    assert_eq!(kept_modified_names(&fx, declared(None)).await, ["foo@1.0"]);
}

#[tokio::test]
async fn a_changed_older_release_that_the_update_removes_is_not_reported() {
    let fx = fixture(&[
        entry("1.0", "aa", "foo"),
        entry("2.0", "bb", "foo"),
        entry("3.0", "cc", "foo"),
    ]);
    installed(&fx, REPO, "1.0", "aa", None);
    installed(&fx, REPO, "2.0", "bb", None);
    let file = fx.root.path().join("foo");
    fs::write(&file, b"build soar installed").unwrap();
    stamp_run_file(&fx, &file);
    replace_by_rename(&file);
    let pkg = ResolvedPackage {
        version: Some("3.0".to_owned()),
        ..declared(None)
    };

    assert!(kept_modified_names(&fx, pkg).await.is_empty());
}

#[tokio::test]
async fn a_changed_install_that_apply_replaces_is_not_reported() {
    let fx = fixture(&[entry("1.0", "aa", "foo"), entry("2.0", "bb", "foo")]);
    installed(&fx, REPO, "1.0", "aa", None);
    let file = fx.root.path().join("foo");
    fs::write(&file, b"build soar installed").unwrap();
    stamp_run_file(&fx, &file);
    replace_by_rename(&file);

    let pkg = ResolvedPackage {
        version: Some("2.0".to_owned()),
        ..declared(None)
    };
    assert!(kept_modified_names(&fx, pkg).await.is_empty());
}

#[tokio::test]
async fn an_install_of_the_declared_url_under_an_older_family_is_in_sync() {
    let fx = fixture(&[]);
    let url = "https://example.com/files/foo-1.0.AppImage";
    fx.ctx
        .diesel_core_db()
        .unwrap()
        .with_conn(|conn| {
            CoreRepository::insert(
                conn,
                &NewPackage {
                    repo_name: "local",
                    pkg_name: "foo",
                    pkg_family: Some("example.com.files.foo-1.0.appimage"),
                    version: "1.0",
                    download_url: Some(url),
                    installed_path: "/packages/foo",
                    installed_date: "2026-12-12 00:00:00",
                    profile: "default",
                    is_installed: true,
                    ..Default::default()
                },
            )
        })
        .unwrap();
    let pkg = ResolvedPackage {
        url: Some(url.to_owned()),
        ..declared(None)
    };

    let diff = diff_of(&fx, pkg).await;

    assert!(diff.to_install.is_empty() && diff.to_update.is_empty());
    assert_eq!(diff.in_sync.len(), 1);
}

#[tokio::test]
async fn an_install_of_the_declared_url_with_another_checksum_is_updated() {
    let fx = fixture(&[]);
    let url = "https://example.com/files/foo-1.0.AppImage";
    for (family, checksum) in [
        ("example.com.files.foo-1.0.appimage", "aa"),
        ("example.com.files", "aa"),
    ] {
        let id = fx
            .ctx
            .diesel_core_db()
            .unwrap()
            .with_conn(|conn| {
                CoreRepository::insert(
                    conn,
                    &NewPackage {
                        repo_name: "local",
                        pkg_name: "foo",
                        pkg_family: Some(family),
                        version: "1.0",
                        checksum: Some(checksum),
                        download_url: Some(url),
                        installed_path: "/packages/foo",
                        installed_date: "2026-12-12 00:00:00",
                        profile: "default",
                        is_installed: true,
                        ..Default::default()
                    },
                )
            })
            .unwrap();
        let declared_with = |bsum: &str| {
            ResolvedPackage {
                url: Some(url.to_owned()),
                bsum: Some(bsum.to_owned()),
                ..declared(None)
            }
        };

        let same = diff_of(&fx, declared_with("AA")).await;
        assert_eq!(same.in_sync.len(), 1, "{family}");
        let other = diff_of(&fx, declared_with("bb")).await;
        assert_eq!(other.to_update.len(), 1, "{family}");

        fx.ctx
            .diesel_core_db()
            .unwrap()
            .with_conn(|conn| CoreRepository::delete(conn, id))
            .unwrap();
    }
}

#[tokio::test]
async fn an_install_of_the_declared_url_without_a_checksum_is_verified() {
    let fx = fixture(&[]);
    let url = "https://example.com/files/foo-1.0.AppImage";
    fx.ctx
        .diesel_core_db()
        .unwrap()
        .with_conn(|conn| {
            CoreRepository::insert(
                conn,
                &NewPackage {
                    repo_name: "local",
                    pkg_name: "foo",
                    pkg_family: Some("example.com.files"),
                    version: "1.0",
                    download_url: Some(url),
                    installed_path: "/packages/foo",
                    installed_date: "2026-12-12 00:00:00",
                    profile: "default",
                    is_installed: true,
                    ..Default::default()
                },
            )
        })
        .unwrap();
    let declared_with = |bsum: Option<&str>| {
        ResolvedPackage {
            url: Some(url.to_owned()),
            bsum: bsum.map(str::to_owned),
            ..declared(None)
        }
    };

    assert_eq!(
        diff_of(&fx, declared_with(Some("aa")))
            .await
            .to_update
            .len(),
        1
    );
    assert_eq!(diff_of(&fx, declared_with(None)).await.in_sync.len(), 1);
}

#[tokio::test]
async fn verifying_an_install_of_the_declared_url_keeps_its_family() {
    let fx = fixture(&[]);
    let url = "https://example.com/files/foo-1.0.AppImage";
    let legacy = "example.com.files.foo-1.0.appimage";
    fx.ctx
        .diesel_core_db()
        .unwrap()
        .with_conn(|conn| {
            CoreRepository::insert(
                conn,
                &NewPackage {
                    repo_name: "local",
                    pkg_name: "foo",
                    pkg_family: Some(legacy),
                    version: "1.0",
                    checksum: Some("bb"),
                    download_url: Some(url),
                    installed_path: "/packages/foo",
                    installed_date: "2026-12-12 00:00:00",
                    profile: "default",
                    is_installed: true,
                    ..Default::default()
                },
            )
        })
        .unwrap();
    let pkg = ResolvedPackage {
        url: Some(url.to_owned()),
        bsum: Some("aa".to_owned()),
        ..declared(None)
    };

    let diff = diff_of(&fx, pkg).await;

    assert_eq!(target(&diff.to_update).pkg_family.as_deref(), Some(legacy));
    assert_eq!(target(&diff.to_update).bsum.as_deref(), Some("aa"));
}

#[tokio::test]
async fn keeping_versions_of_a_pkg_id_installs_only_the_newest_release() {
    use crate::{
        install::resolve_packages,
        types::{InstallOptions, ResolveResult},
    };

    let fx = fixture(&[
        entry("1.0", "aa", "foo"),
        entry("2.0", "bb", "foo"),
        entry("3.0", "cc", "foo"),
    ]);
    installed(&fx, REPO, "1.0", "aa", None);
    let keep = InstallOptions {
        keep: true,
        ..Default::default()
    };

    let results = resolve_packages(&fx.ctx, &["#foo".to_owned()], &keep)
        .await
        .unwrap();
    let [ResolveResult::Resolved(targets)] = results.as_slice() else {
        panic!("#foo did not resolve");
    };
    let versions: Vec<&str> = targets.iter().map(|t| t.package.version.as_str()).collect();
    assert_eq!(versions, ["3.0"]);
    assert!(targets[0].keep_others);
}

#[tokio::test]
async fn the_removed_all_selector_installs_nothing() {
    use crate::{install::resolve_packages, types::InstallOptions};

    let fx = fixture(&[entry("1.0", "aa", "foo")]);

    let err = resolve_packages(&fx.ctx, &["foo#all".to_owned()], &InstallOptions::default())
        .await
        .err()
        .expect("foo#all resolved");
    assert!(
        err.to_string().contains("#all selector was removed"),
        "{err}"
    );
}

#[tokio::test]
async fn a_family_is_not_installed_by_another_family_of_its_version() {
    use crate::{
        install::resolve_packages,
        types::{InstallOptions, ResolveResult},
    };

    let in_family = |family: &str, bsum: &str| {
        entry("2.0", bsum, "foo").replace(
            r#""pkg_id":"foo""#,
            &format!(r#""pkg_id":"foo","pkg_family":"{family}""#),
        )
    };
    let fx = fixture(&[in_family("a", "aa"), in_family("b", "bb")]);
    fx.ctx
        .diesel_core_db()
        .unwrap()
        .with_conn(|conn| {
            CoreRepository::insert(
                conn,
                &NewPackage {
                    repo_name: REPO,
                    pkg_id: Some("foo"),
                    pkg_name: "foo",
                    pkg_family: Some("a"),
                    version: "2.0",
                    installed_path: "/packages/foo",
                    installed_date: "2026-12-12 00:00:00",
                    profile: "default",
                    is_installed: true,
                    ..Default::default()
                },
            )
        })
        .unwrap();

    let results = resolve_packages(&fx.ctx, &["b/foo".to_owned()], &InstallOptions::default())
        .await
        .unwrap();
    let [ResolveResult::Resolved(targets)] = results.as_slice() else {
        panic!("b/foo did not resolve to an install");
    };
    assert_eq!(targets[0].package.pkg_family.as_deref(), Some("b"));
}

#[tokio::test]
async fn a_declaration_without_the_arch_check_installs_without_it() {
    let fx = fixture(&[entry("1.0", "aa", "foo")]);
    let mut pkg = declared(None);
    pkg.arch_check = Some(false);

    let diff = diff_of(&fx, pkg).await;

    assert_eq!(diff.to_install[0].1.arch_check, Some(false));
}

#[tokio::test]
async fn a_declaration_with_the_arch_check_asks_for_it() {
    let fx = fixture(&[entry("1.0", "aa", "foo")]);
    let mut pkg = declared(None);
    pkg.arch_check = Some(true);

    let diff = diff_of(&fx, pkg).await;

    assert_eq!(diff.to_install[0].1.arch_check, Some(true));
}

#[tokio::test]
async fn a_declaration_without_verification_accepts_a_rebuilt_locked_version() {
    let fx = fixture(&[entry("1.0", "rebuilt", "foo")]);
    let lock = Locked {
        bsum: Some("original".to_owned()),
        ..locked("1.0")
    };
    let mut pkg = declared(Some(lock));
    pkg.verify = Some(false);

    let diff = diff_of(&fx, pkg).await;

    assert!(diff.not_found.is_empty());
    assert!(diff.to_install[0].1.no_verify);
}

#[tokio::test]
async fn an_unverified_url_package_is_not_installed_again_over_its_declared_checksum() {
    let fx = fixture(&[]);
    let url = "https://example.com/foo";
    installed(&fx, "local", "1.0", "served", Some(url));
    let mut pkg = ResolvedPackage {
        url: Some(url.to_owned()),
        bsum: Some("declared".to_owned()),
        ..declared(None)
    };
    let url_pkg = UrlPackage::from_remote(url, Some("foo"), Some("1.0"), None, None).unwrap();
    let status = |pkg: &ResolvedPackage| {
        check_url_package_status(&url_pkg, pkg, fx.ctx.diesel_core_db().unwrap()).unwrap()
    };

    assert!(matches!(status(&pkg), UrlPackageStatus::ToUpdate(_)));
    pkg.verify = Some(false);
    assert!(matches!(status(&pkg), UrlPackageStatus::InSync(_)));
}

#[tokio::test]
async fn only_the_package_declared_without_verification_skips_its_checksum() {
    if rerun_prune("only_the_package_declared_without_verification_skips_its_checksum") {
        return;
    }
    let program = crate::test_http::PROGRAM;
    let port = serve(program.as_bytes().to_vec());
    let stale = |name: &str| {
        serde_json::json!({
            "pkg_name": name, "version": "1", "description": "fixture",
            "download_url": format!("http://127.0.0.1:{port}/{name}"),
            "bsum": soar_utils::hash::hash_string("replaced upstream"),
        })
        .to_string()
    };
    let fx = fixture(&[stale("rolling"), stale("stable")]);
    let path = fx.root.path().join("soar.stav");
    let path = path.to_str().unwrap();
    fs::write(
        path,
        "package rolling { verify = false }\npackage stable {}\n",
    )
    .unwrap();

    let diff = prune_plan(&fx, path).await;
    let report = execute_apply(&fx.ctx, diff, false, path).await.unwrap();

    assert_eq!(report.installed_count, 1);
    assert_eq!(report.failed.len(), 1);
    assert_eq!(report.failed[0].pkg_name, "stable");
    assert!(report.failed[0].error.contains("verify = false"));
    assert!(fx.root.path().join("bin/rolling").exists());
    assert!(!fx.root.path().join("bin/stable").exists());

    let again = prune_plan(&fx, path).await;
    assert_eq!(again.in_sync, ["rolling@1"]);
    assert_eq!(again.to_install.len(), 1);
    let rolling = again.read.iter().find(|p| p.name == "rolling").unwrap();
    assert_eq!(
        rolling.locked.as_ref().unwrap().bsum,
        Some(soar_utils::hash::hash_string(program))
    );

    // The option for every package covers the one that was refused.
    let report = execute_apply(&fx.ctx, again, true, path).await.unwrap();
    assert_eq!(report.installed_count, 1);
}

#[tokio::test]
async fn another_build_of_the_locked_version_stays_without_verification() {
    let fx = fixture(&[entry("1.0", "original", "foo")]);
    installed(&fx, REPO, "1.0", "other", None);
    let lock = Locked {
        bsum: Some("original".to_owned()),
        ..locked("1.0")
    };
    let mut pkg = declared(Some(lock));
    pkg.verify = Some(false);

    let diff = diff_of(&fx, pkg).await;

    assert!(!diff.has_changes());
    assert_eq!(diff.in_sync.len(), 1);
}

#[tokio::test]
async fn another_build_of_a_locked_url_package_stays_without_verification() {
    let fx = fixture(&[]);
    installed(&fx, "local", "1.0", "bb", Some("https://a.example/foo"));
    let mut pkg = url_declared(url_lock("https://a.example/foo"));
    pkg.verify = Some(false);

    let diff = diff_of(&fx, pkg).await;

    assert!(!diff.has_changes());
    assert_eq!(diff.in_sync.len(), 1);
}

#[tokio::test]
async fn an_interrupted_install_is_retried_with_verification_turned_off_or_on() {
    if rerun_prune("an_interrupted_install_is_retried_with_verification_turned_off_or_on") {
        return;
    }
    let bsum = soar_utils::hash::hash_string(crate::test_http::PROGRAM);
    for no_verify in [true, false] {
        let fx = replacement();
        let path = fx.root.path().join("soar.stav");
        let path = path.to_str().unwrap();
        fs::write(path, "package foo { repo = \"main\" }\n").unwrap();
        let diff = prune_plan(&fx, path).await;
        let attempt = fx
            .root
            .path()
            .join("packages")
            .join(crate::install::install_dir_name(target(&diff.to_install)));
        fs::create_dir_all(&attempt).unwrap();
        fs::write(attempt.join("foo"), "part of another build").unwrap();
        // The attempt was verified when the retry is not, and the reverse.
        let marker = soar_core::package::install::InstallMarker {
            pkg_id: None,
            version: "2".into(),
            bsum: no_verify.then(|| bsum.clone()),
        };
        fs::write(
            attempt.join(soar_core::constants::INSTALL_MARKER_FILE),
            serde_json::to_string(&marker).unwrap(),
        )
        .unwrap();

        let report = execute_apply(&fx.ctx, diff, no_verify, path).await.unwrap();

        assert_eq!(report.installed_count, 1, "{:?}", report.failed);
        assert_eq!(
            fs::read(fx.root.path().join("bin/foo")).unwrap(),
            crate::test_http::PROGRAM.as_bytes()
        );
    }
}
