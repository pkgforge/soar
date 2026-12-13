use std::{fs, path::PathBuf};

use soar_config::{
    config::{CONFIG, Config},
    edit::{self, Change, Edit},
    error::ConfigError,
    repository::{Repository, get_platform_repositories},
};
use soar_core::{
    SoarResult,
    error::{ErrorContext, SoarError},
};

use crate::SoarContext;

/// Fields that can be updated on an existing repository.
pub struct RepoUpdate {
    pub url: Option<String>,
    pub enabled: Option<bool>,
    pub pubkey: Option<String>,
    pub desktop_integration: Option<bool>,
    pub signature_verification: Option<bool>,
    pub sync_interval: Option<String>,
}

impl RepoUpdate {
    /// The changes to the `repository` block of `name` in stav.
    fn changes(self, name: &str) -> Vec<Change> {
        let set = |field: &str, value: String| {
            Change::Set(
                vec!["repository".to_owned(), name.to_owned(), field.to_owned()],
                value,
            )
        };
        let text = |value: String| soar_utils::stav::string(&value);
        [
            self.url.map(|v| set("url", text(v))),
            self.pubkey.map(|v| set("pubkey", text(v))),
            self.enabled.map(|v| set("enabled", v.to_string())),
            self.desktop_integration
                .map(|v| set("desktop_integration", v.to_string())),
            self.signature_verification
                .map(|v| set("verify_signatures", v.to_string())),
            self.sync_interval.map(|v| set("sync_interval", text(v))),
        ]
        .into_iter()
        .flatten()
        .collect()
    }
}

/// Loads a fresh config from disk, applies the mutation, validates, saves, and updates the global.
fn modify_config(mutate: impl FnOnce(&mut Config) -> SoarResult<()>) -> SoarResult<()> {
    // The same lock as a migration, which moves this file away.
    let _held = soar_config::entry::lock(&soar_config::entry::path())?;
    let mut config = Config::new()?;
    mutate(&mut config)?;
    config.save()?;

    let mut global = CONFIG.write()?;
    *global = Some(config);
    Ok(())
}

/// Applies `changes` to the program `edit` holds, and reloads the
/// configuration.
fn commit(edit: &Edit, changes: &[Change]) -> SoarResult<()> {
    edit.apply(changes)?;
    *CONFIG.write()? = Some(Config::new()?);
    Ok(())
}

/// The repository `name` as the program `edit` holds declares it.
fn find_repository(edit: &Edit, name: &str) -> SoarResult<Repository> {
    edit.config()?
        .repositories
        .into_iter()
        .find(|r| r.name == name)
        .ok_or_else(|| ConfigError::RepositoryNotFound(name.to_string()).into())
}

impl SoarContext {
    /// Add a new repository to the configuration.
    pub fn add_repository(&self, repo: Repository) -> SoarResult<()> {
        if let Some(entry) = edit::settings_entry()? {
            let edit = Edit::begin(&entry)?;
            if find_repository(&edit, &repo.name).is_ok() {
                return Err(ConfigError::DuplicateRepositoryName(repo.name).into());
            }
            let update = RepoUpdate {
                url: Some(repo.url),
                enabled: repo.enabled,
                pubkey: repo.pubkey,
                desktop_integration: repo.desktop_integration,
                signature_verification: repo.signature_verification,
                sync_interval: repo.sync_interval,
            };
            return commit(&edit, &update.changes(&repo.name));
        }
        modify_config(|config| {
            if config.repositories.iter().any(|r| r.name == repo.name) {
                return Err(soar_config::error::ConfigError::DuplicateRepositoryName(
                    repo.name.clone(),
                )
                .into());
            }

            config.repositories.push(repo);
            config.resolve()?;
            Ok(())
        })
    }

    /// Update an existing repository's configuration.
    pub fn update_repository(&self, name: &str, update: RepoUpdate) -> SoarResult<()> {
        if let Some(entry) = edit::settings_entry()? {
            let edit = Edit::begin(&entry)?;
            find_repository(&edit, name)?;
            return commit(&edit, &update.changes(name));
        }
        modify_config(|config| {
            let repo = config
                .repositories
                .iter_mut()
                .find(|r| r.name == name)
                .ok_or_else(|| {
                    soar_config::error::ConfigError::RepositoryNotFound(name.to_string())
                })?;

            if let Some(url) = update.url {
                repo.url = url;
            }
            if let Some(enabled) = update.enabled {
                repo.enabled = Some(enabled);
            }
            if let Some(pubkey) = update.pubkey {
                repo.pubkey = Some(pubkey);
            }
            if let Some(desktop_integration) = update.desktop_integration {
                repo.desktop_integration = Some(desktop_integration);
            }
            if let Some(signature_verification) = update.signature_verification {
                repo.signature_verification = Some(signature_verification);
            }
            if let Some(sync_interval) = update.sync_interval {
                repo.sync_interval = Some(sync_interval);
            }

            config.resolve()?;
            Ok(())
        })
    }

    /// Remove a repository from the configuration and clean up its data.
    ///
    /// In stav, a repository built into soar cannot be removed, so it is
    /// turned off instead. The configuration is saved before the data is
    /// deleted. A deletion that fails names what is left, since a later run
    /// cannot tell it from a directory that is not soar's.
    pub fn remove_repository(&self, name: &str) -> SoarResult<()> {
        if let Some(entry) = edit::settings_entry()? {
            let edit = Edit::begin(&entry)?;
            let before = edit.config()?;
            find_repository(&edit, name)?;
            let data = repository_data(&before, name)?;
            let path = vec!["repository".to_owned(), name.to_owned()];
            let mut changes = vec![Change::Unset(path.clone())];
            if get_platform_repositories()
                .iter()
                .any(|info| info.name == name)
            {
                changes.push(Change::Set(
                    [path, vec!["enabled".to_owned()]].concat(),
                    "false".to_owned(),
                ));
            }
            commit(&edit, &changes)?;
            return remove_repository_data(name, data);
        }
        let mut data = Data::None;
        modify_config(|config| {
            let idx = config
                .repositories
                .iter()
                .position(|r| r.name == name)
                .ok_or_else(|| ConfigError::RepositoryNotFound(name.to_string()))?;
            data = repository_data(config, name)?;
            config.repositories.remove(idx);
            Ok(())
        })?;
        remove_repository_data(name, data)
    }
}

/// What removing the metadata of a repository deletes.
enum Data {
    None,
    /// A symlink, which goes without what it points at.
    Link(PathBuf),
    Dir(PathBuf),
}

/// Finds the metadata that `config` keeps for the repository `name`, and
/// checks it is soar's to delete, before anything changes.
fn repository_data(config: &Config, name: &str) -> SoarResult<Data> {
    if !soar_utils::path::is_safe_component(name) {
        return Err(ConfigError::InvalidRepositoryName(name.to_owned()).into());
    }
    let repos_dir = config.get_repositories_path()?;
    let repo_path = repos_dir.join(name);
    let meta = match fs::symlink_metadata(&repo_path) {
        Ok(meta) => meta,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(Data::None),
        Err(err) => {
            return Err(err)
                .with_context(|| format!("reading metadata for {}", repo_path.display()));
        }
    };
    if meta.file_type().is_symlink() {
        return Ok(Data::Link(repo_path));
    }
    // Canonicalize before deleting: `Path::parent` is lexical, so a name like
    // ".." would pass a parent check while still resolving outside the
    // repositories directory.
    let repos_dir = repos_dir
        .canonicalize()
        .with_context(|| format!("canonicalizing repositories dir {}", repos_dir.display()))?;
    let target = repo_path
        .canonicalize()
        .with_context(|| format!("canonicalizing repository path {}", repo_path.display()))?;
    if target == repos_dir || !target.starts_with(&repos_dir) {
        return Err(ConfigError::InvalidRepositoryName(name.to_owned()).into());
    }
    Ok(Data::Dir(repo_path))
}

/// Deletes what [`repository_data`] found for the repository `name`, which
/// the configuration no longer declares.
fn remove_repository_data(name: &str, data: Data) -> SoarResult<()> {
    let (path, removed) = match data {
        Data::None => return Ok(()),
        Data::Link(path) => {
            let removed = fs::remove_file(&path);
            (path, removed)
        }
        Data::Dir(path) => {
            let removed = fs::remove_dir_all(&path);
            (path, removed)
        }
    };
    removed.map_err(|err| {
        SoarError::Custom(format!(
            "{name} is removed from the configuration, but its data at {} is left: {err}",
            path.display()
        ))
    })
}
