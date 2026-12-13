use std::{
    fs::{self, File},
    io::Write as _,
    os::unix::fs::PermissionsExt as _,
    path::Path,
    sync::Arc,
};

use once_cell::sync::OnceCell;
use soar_config::{
    config::{Config, is_system_mode},
    interface,
    repository::Repository,
};
use soar_core::{
    SoarResult,
    database::connection::{DieselDatabase, MetadataManager},
    error::{ErrorContext, SoarError},
};
use soar_db::{
    connection::DbConnection,
    migration::DbType,
    repository::{core::CoreRepository, metadata::MetadataRepository},
};
use soar_events::{EventSinkHandle, LogLevel, SoarEvent, SyncStage};
use soar_registry::{MetadataContent, metadata::fetch_metadata_for_mode};
use soar_utils::system::is_root;
use tokio::sync::OnceCell as AsyncOnceCell;
use tracing::{debug, trace};

type SyncTaskResult = (
    soar_registry::Result<Option<(String, MetadataContent)>>,
    String,
);

/// Ensures the core database file exists and is writable by this process.
fn ensure_core_db_file(path: &Path) -> SoarResult<()> {
    if path.is_file() {
        fs::OpenOptions::new()
            .write(true)
            .open(path)
            .with_context(|| format!("opening database file {}", path.display()))?;
        return Ok(());
    }

    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)
            .with_context(|| format!("creating database directory {}", parent.display()))?;
    }
    File::create(path).with_context(|| format!("creating database file {}", path.display()))?;

    Ok(())
}

/// Builds fetched metadata beside the live database and swaps it in only once
/// it is complete and migrated, so a failed sync leaves the old one in use.
fn replace_metadata_db(
    content: MetadataContent,
    metadata_db: &Path,
    repo_name: &str,
) -> SoarResult<()> {
    let dir = metadata_db
        .parent()
        .filter(|dir| !dir.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    // Created as `File::create` would, under the umask, rather than with
    // tempfile's private default: in system mode other users read this file.
    let mut staged = tempfile::Builder::new()
        .prefix("metadata.db.")
        .suffix(".tmp")
        .permissions(fs::Permissions::from_mode(0o666))
        .tempfile_in(dir)
        .with_context(|| format!("creating a temporary database in {}", dir.display()))?;

    match content {
        MetadataContent::SqliteDb(bytes) => {
            staged
                .write_all(&bytes)
                .and_then(|()| staged.as_file().sync_all())
                .with_context(|| format!("writing {}", staged.path().display()))?;
            // A published database was built by whatever soar the repository
            // runs, so it can predate the columns these queries name.
            // Opening it through the migration runner brings it up to them.
            DbConnection::open(staged.path(), DbType::Metadata)
                .map_err(|e| SoarError::Custom(format!("migrating repository metadata: {}", e)))?;
        }
        MetadataContent::Json(packages) => {
            let mut conn = DbConnection::open(staged.path(), DbType::Metadata)
                .map_err(|e| SoarError::Custom(format!("opening metadata database: {}", e)))?;
            MetadataRepository::import_packages(conn.conn(), &packages, repo_name)
                .map_err(|e| SoarError::Custom(format!("importing packages: {}", e)))?;
        }
    }

    // A write-ahead log left by an earlier process belongs to the old file
    // and would be replayed onto the new one. A process still reading the old
    // file keeps the handles it already has.
    for suffix in ["-wal", "-shm"] {
        let mut sidecar = metadata_db.as_os_str().to_os_string();
        sidecar.push(suffix);
        fs::remove_file(sidecar).ok();
    }
    if let Ok(existing) = fs::metadata(metadata_db) {
        fs::set_permissions(staged.path(), existing.permissions())
            .with_context(|| format!("setting permissions on {}", staged.path().display()))?;
    }
    staged
        .persist(metadata_db)
        .map_err(|e| e.error)
        .with_context(|| format!("replacing {}", metadata_db.display()))?;
    File::open(dir)
        .and_then(|dir| dir.sync_all())
        .with_context(|| format!("syncing {}", dir.display()))?;

    Ok(())
}

#[derive(Clone)]
pub struct SoarContext {
    inner: Arc<SoarContextInner>,
}

struct SoarContextInner {
    config: Config,
    events: EventSinkHandle,
    diesel_core_db: OnceCell<DieselDatabase>,
    metadata_manager: AsyncOnceCell<MetadataManager>,
}

impl SoarContext {
    pub fn new(config: Config, events: EventSinkHandle) -> Self {
        Self {
            inner: Arc::new(SoarContextInner {
                config,
                events,
                diesel_core_db: OnceCell::new(),
                metadata_manager: AsyncOnceCell::new(),
            }),
        }
    }

    #[inline]
    pub fn config(&self) -> &Config {
        &self.inner.config
    }

    #[inline]
    pub fn events(&self) -> &EventSinkHandle {
        &self.inner.events
    }

    pub fn diesel_core_db(&self) -> SoarResult<&DieselDatabase> {
        self.inner
            .diesel_core_db
            .get_or_try_init(|| self.create_diesel_core_db())
    }

    pub async fn metadata_manager(&self) -> SoarResult<&MetadataManager> {
        self.inner
            .metadata_manager
            .get_or_try_init(|| {
                async {
                    self.init_repo_dbs(false).await?;
                    self.create_metadata_manager()
                }
            })
            .await
    }

    pub async fn sync(&self) -> SoarResult<()> {
        debug!("starting sync");
        self.init_repo_dbs(true).await?;
        Ok(())
    }

    async fn init_repo_dbs(&self, force: bool) -> SoarResult<()> {
        debug!(
            force = force,
            repos = self.inner.config.repositories.len(),
            "initializing repository databases"
        );

        // The system metadata belongs to root, so a read-only command run
        // without it cannot refresh the copy on disk and has no business
        // failing over that: it answers from what is already there. An explicit
        // `sync` escalates first, so only the implicit refresh is skipped.
        if !force && is_system_mode() && !is_root() {
            debug!("system mode without root, skipping implicit metadata refresh");
            return Ok(());
        }

        let system_mode = self.config().is_system();
        let mut tasks = Vec::new();

        for repo in self
            .inner
            .config
            .repositories
            .iter()
            .filter(|r| r.is_enabled())
        {
            trace!(
                repo_name = repo.name,
                url = repo.url,
                "scheduling repository sync"
            );
            let repo_clone = repo.clone();
            let etag = self.read_repo_etag(&repo_clone);
            let events = self.inner.events.clone();
            let repo_name = repo.name.clone();

            let task: tokio::task::JoinHandle<SyncTaskResult> = tokio::task::spawn(async move {
                if force {
                    events.emit(SoarEvent::SyncProgress {
                        repo_name: repo_name.clone(),
                        stage: SyncStage::Fetching,
                    });
                }
                let result = fetch_metadata_for_mode(&repo_clone, force, etag, system_mode).await;
                (result, repo_name)
            });
            tasks.push((task, repo));
        }

        for (task, repo) in tasks {
            let (result, repo_name) = task
                .await
                .map_err(|err| SoarError::Custom(format!("Join handle error: {err}")))?;

            match result {
                Ok(Some((etag, content))) => {
                    if let Err(err) = self.store_metadata(repo, &repo_name, &etag, content).await {
                        self.inner.events.emit(SoarEvent::Log {
                            level: LogLevel::Error,
                            message: format!("Failed to sync repository {}: {err}", repo.name),
                        });
                    }
                }
                Ok(None) => {
                    if force {
                        self.inner.events.emit(SoarEvent::SyncProgress {
                            repo_name: repo_name.clone(),
                            stage: SyncStage::UpToDate,
                        });
                    }
                }
                Err(err) => {
                    self.inner.events.emit(SoarEvent::Log {
                        level: LogLevel::Error,
                        message: format!("Failed to sync repository {}: {err}", repo.name),
                    });
                }
            };
        }

        let generations: Vec<(String, Option<String>)> = self
            .inner
            .config
            .repositories
            .iter()
            .filter(|r| r.is_enabled())
            .map(|repo| (repo.name.clone(), self.repo_generation(repo)))
            .collect();
        self.refresh_interfaces(&generations);
        Ok(())
    }

    /// Writes soar's stav interfaces when the schema or the enabled
    /// repositories, given with the etags of their metadata, differ from what
    /// they were written for. Editors only lose checks and completions when
    /// this fails, so a failure is logged and does not stop the command.
    fn refresh_interfaces(&self, generations: &[(String, Option<String>)]) {
        let refreshed = interface::refresh(is_system_mode(), generations, || self.package_words());
        if let Err(err) = refreshed {
            debug!(%err, "could not write the stav interfaces");
        }
    }

    /// The name and `name@version` of every package of the enabled
    /// repositories, as completions for a package in `soar.stav`. A
    /// repository that cannot be read fails it, so incomplete completions are
    /// not taken for complete ones.
    fn package_words(&self) -> soar_config::error::Result<Vec<String>> {
        let mut words = Vec::new();
        for repo in self
            .inner
            .config
            .repositories
            .iter()
            .filter(|r| r.is_enabled())
        {
            let Ok(path) = repo.get_path().map(|dir| dir.join("metadata.db")) else {
                continue;
            };
            if !path.is_file() {
                continue;
            }
            let packages = DieselDatabase::open_metadata_readonly(&path)
                .and_then(|db| db.with_conn(MetadataRepository::list_all_minimal))
                .map_err(|err| {
                    soar_config::error::ConfigError::Custom(format!(
                        "listing the packages of {}: {err}",
                        repo.name
                    ))
                })?;
            for package in packages {
                words.push(format!("{}@{}", package.pkg_name, package.version));
                words.push(package.pkg_name);
            }
        }
        Ok(words)
    }

    /// Replaces a repository's metadata with what was fetched and checks the
    /// installed packages against it.
    async fn store_metadata(
        &self,
        repo: &Repository,
        repo_name: &str,
        etag: &str,
        content: MetadataContent,
    ) -> SoarResult<()> {
        let metadata_db_path = repo.get_path()?.join("metadata.db");

        self.inner.events.emit(SoarEvent::SyncProgress {
            repo_name: repo_name.to_string(),
            stage: SyncStage::Decompressing,
        });

        self.inner.events.emit(SoarEvent::SyncProgress {
            repo_name: repo_name.to_string(),
            stage: SyncStage::WritingDatabase,
        });

        replace_metadata_db(content, &metadata_db_path, &repo.name)?;

        self.inner.events.emit(SoarEvent::SyncProgress {
            repo_name: repo_name.to_string(),
            stage: SyncStage::Validating,
        });

        self.validate_packages(repo, etag).await?;

        self.inner.events.emit(SoarEvent::SyncProgress {
            repo_name: repo_name.to_string(),
            stage: SyncStage::Complete {
                package_count: None,
            },
        });
        Ok(())
    }

    async fn validate_packages(&self, repo: &Repository, etag: &str) -> SoarResult<()> {
        trace!(
            repo_name = repo.name,
            "validating installed packages against repository"
        );
        let diesel_core_db = self.diesel_core_db()?;
        let repo_name = repo.name.clone();

        let repo_path = repo.get_path()?;
        let metadata_db_path = repo_path.join("metadata.db");

        let metadata_db = DieselDatabase::open_metadata(&metadata_db_path)?;

        let installed_packages = diesel_core_db.with_conn(|conn| {
            CoreRepository::list_filtered(
                conn,
                Some(&repo_name),
                None,
                None,
                None,
                None,
                None,
                None,
                None,
            )
        })?;

        for pkg in installed_packages {
            // Replacement tracking is keyed by package id, which the
            // declarative format does not produce. Those rows have nothing to
            // look up here.
            let Some(pkg_id) = pkg.pkg_id.as_deref() else {
                continue;
            };
            let exists =
                metadata_db.with_conn(|conn| MetadataRepository::exists_by_pkg_id(conn, pkg_id))?;

            if !exists {
                let replacement = metadata_db
                    .with_conn(|conn| MetadataRepository::find_replacement_pkg_id(conn, pkg_id))?;

                if let Some(new_pkg_id) = replacement {
                    self.inner.events.emit(SoarEvent::Log {
                        level: LogLevel::Info,
                        message: format!(
                            "{} is replaced by {} in {}",
                            pkg_id, new_pkg_id, repo_name
                        ),
                    });

                    diesel_core_db.with_conn(|conn| {
                        CoreRepository::update_pkg_id(conn, &repo_name, Some(pkg_id), &new_pkg_id)
                    })?;
                }
            }
        }

        metadata_db
            .with_conn(|conn| MetadataRepository::update_repo_metadata(conn, &repo.name, etag))?;

        Ok(())
    }

    fn create_diesel_core_db(&self) -> SoarResult<DieselDatabase> {
        let core_db_file = self.config().get_db_path()?.join("soar.db");

        match ensure_core_db_file(&core_db_file) {
            Ok(()) => DieselDatabase::open_core(&core_db_file),
            Err(err) if self.config().is_system() && core_db_file.is_file() => {
                debug!(%err, "core database is not writable; opening readonly");
                DieselDatabase::open_core_readonly(&core_db_file)
            }
            Err(err) => Err(err),
        }
    }

    fn create_metadata_manager(&self) -> SoarResult<MetadataManager> {
        let readonly = self.config().is_system();
        debug!(readonly = readonly, "creating metadata manager");
        let mut manager = MetadataManager::new();

        for repo in self
            .inner
            .config
            .repositories
            .iter()
            .filter(|r| r.is_enabled())
        {
            if let Ok(repo_path) = repo.get_path() {
                let metadata_db = repo_path.join("metadata.db");
                if metadata_db.is_file() {
                    trace!(
                        repo_name = repo.name,
                        "adding repository to metadata manager"
                    );
                    if readonly {
                        manager.add_repo_readonly(&repo.name, metadata_db)?;
                    } else {
                        manager.add_repo(&repo.name, metadata_db)?;
                    }
                }
            }
        }

        debug!(repos = manager.repo_count(), "metadata manager created");
        Ok(manager)
    }

    /// What identifies the stored metadata of `repo`: where it came from and
    /// [`generation`].
    fn repo_generation(&self, repo: &Repository) -> Option<String> {
        let db = repo.get_path().ok()?.join("metadata.db");
        generation(self.read_repo_etag(repo), &db).map(|g| format!("{} {g}", repo.url))
    }

    fn read_repo_etag(&self, repo: &Repository) -> Option<String> {
        let repo_path = repo.get_path().ok()?;
        let metadata_db = repo_path.join("metadata.db");

        if !metadata_db.exists() {
            return None;
        }

        trace!(
            repo_name = repo.name,
            url = repo.url,
            path = %metadata_db.display(),
            "reading stored etag"
        );
        let mut conn = DbConnection::open(&metadata_db, DbType::Metadata).ok()?;
        MetadataRepository::get_repo_etag(conn.conn())
            .ok()
            .flatten()
    }
}

/// What identifies metadata stored in `db` with `etag`: the etag, or for a
/// server that sends none, when the database was last written.
fn generation(etag: Option<String>, db: &Path) -> Option<String> {
    etag.filter(|etag| !etag.is_empty()).or_else(|| {
        let modified = fs::metadata(db).ok()?.modified().ok()?;
        Some(format!("written {modified:?}"))
    })
}

#[cfg(test)]
#[path = "context_tests.rs"]
mod tests;
