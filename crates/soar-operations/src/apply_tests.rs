use std::{
    fs,
    path::Path,
    sync::{Arc, Mutex, MutexGuard},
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

/// Repository paths are read from the global configuration, and the stav
/// interfaces from the environment, so the tests that set them take turns.
static GLOBAL_CONFIG: Mutex<()> = Mutex::new(());

const REPO: &str = "main";

struct Fixture {
    ctx: SoarContext,
    root: TempDir,
    _turn: MutexGuard<'static, ()>,
}

/// A context whose every path lies in a temporary directory, with one
/// repository that lists `entries` and is never synced.
fn fixture(entries: &[String]) -> Fixture {
    let turn = GLOBAL_CONFIG.lock().unwrap_or_else(|e| e.into_inner());
    let root = TempDir::new().unwrap();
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
    // SAFETY: test-only, and taken in turns with the other fixtures by
    // `GLOBAL_CONFIG`. Loading the metadata writes the stav interfaces there.
    unsafe { std::env::set_var("XDG_DATA_HOME", path("data")) };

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
    assert_eq!(report.failed_count, 1);
    let db = fx.ctx.diesel_core_db().unwrap();
    let pending = db
        .with_conn(CoreRepository::list_broken)
        .unwrap()
        .pop()
        .unwrap();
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
    assert_eq!(installed.id, pending.id as u64);
    assert_eq!(installed.installed_path, pending.installed_path);
    assert!(
        db.with_conn(|c| CoreRepository::get_portable(c, pending.id))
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
async fn retrying_apply_can_replace_its_own_extraction_scratch() {
    if rerun_with_fixture_paths("retrying_apply_can_replace_its_own_extraction_scratch") {
        return;
    }
    retry_archive("post_download").await;
}

#[tokio::test]
async fn retrying_apply_can_download_after_promoting_a_directory_with_the_package_name() {
    if rerun_with_fixture_paths(
        "retrying_apply_can_download_after_promoting_a_directory_with_the_package_name",
    ) {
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
    fs::write(
        entry,
        format!(
            r#"package hello {{
  url = "http://127.0.0.1:{port}/hello.gz"
  version = "1"
  hooks {{ {hook} = "test -f .retry || {{ : > .retry && exit 13; }}" }}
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

    let diff = compute_diff(&fx.ctx, &resolve(), false).await.unwrap();
    let report = execute_apply(&fx.ctx, diff, false, entry).await.unwrap();
    assert_eq!(report.failed_count, 1);
    let db = fx.ctx.diesel_core_db().unwrap();
    let pending = db
        .with_conn(CoreRepository::list_broken)
        .unwrap()
        .pop()
        .unwrap();
    let dir = Path::new(&pending.installed_path);
    assert!(dir.join(".retry").is_file());
    let cache = dir.join("hello");
    let extracted = dir.join("SOAR_AUTOEXTRACT/hello");
    if hook == "post_download" {
        assert_eq!(fs::read(&cache).unwrap(), gzip);
        assert_eq!(fs::read(&extracted).unwrap(), program);
        fs::write(&extracted, b"stale").unwrap();
    } else {
        // Model a post-extraction layout that has taken the archive's
        // former place. A retry must still use "hello" as the gzip basename.
        assert_eq!(fs::read(&cache).unwrap(), program);
        fs::rename(&cache, dir.join("runner")).unwrap();
        fs::create_dir(&cache).unwrap();
        fs::rename(dir.join("runner"), cache.join("runner")).unwrap();
    }

    let diff = compute_diff(&fx.ctx, &resolve(), false).await.unwrap();
    let report = execute_apply(&fx.ctx, diff, false, entry).await.unwrap();
    assert_eq!(report.installed_count, 1);
    let installed = installed_local(db, "hello", None, None).unwrap().unwrap();
    assert_eq!(installed.id, pending.id as u64);
    assert_eq!(fs::read(fx.root.path().join("bin/hello")).unwrap(), program);
    assert_eq!(fs::read(cache).unwrap(), program);
    assert!(!extracted.exists());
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
                        pkg_family: Some("example.invalid.a.foo"),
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
    let other = select(Some("EXAMPLE.invalid.b.foo"));
    let diff = compute_diff(&fx.ctx, std::slice::from_ref(&other), true)
        .await
        .unwrap();
    assert_eq!(
        target(&diff.to_install).pkg_family.as_deref(),
        Some("example.invalid.b.foo")
    );
    assert!(diff.to_install[0].1.existing_install.is_none());
    assert_eq!(diff.to_remove.len(), 2);

    for family in [None, Some("EXAMPLE.invalid.a.foo")] {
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
