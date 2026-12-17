//! Soar's settings written in stav, in the `settings`, `profile` and
//! `repository` blocks of the entry file.

use std::{
    collections::{BTreeMap, HashMap},
    path::Path,
};

use serde::Deserialize;
use soar_utils::system::platform;
use stav::{AttrPath, Evaluated};

use crate::{
    config::{Config, resolve_soar_root},
    display::{DisplaySettings, ProgressStyle},
    entry::{self, stav_error},
    error::{ConfigError, Result},
    profile::Profile,
    repository::{Repository, get_platform_repositories, parse_sync_interval},
};

#[derive(Deserialize)]
struct Declared {
    settings: Settings,
    profile: BTreeMap<String, ProfileBlock>,
    repository: BTreeMap<String, RepositoryBlock>,
}

#[derive(Deserialize)]
struct Settings {
    profile: String,
    parallel: u32,
    connections: usize,
    ghcr_connections: usize,
    search_limit: usize,
    sync_interval: String,
    verify_signatures: Option<bool>,
    desktop_integration: Option<bool>,
    completions: Option<Vec<String>>,
    paths: Paths,
    display: Display,
    forge_tokens: HashMap<String, String>,
}

#[derive(Deserialize)]
struct Paths {
    bin: Option<String>,
    cache: Option<String>,
    db: Option<String>,
    desktop: Option<String>,
    repositories: Option<String>,
    portable: Option<String>,
}

#[derive(Deserialize)]
struct Display {
    progress: ProgressStyle,
    icons: bool,
    spinners: bool,
}

#[derive(Deserialize)]
struct ProfileBlock {
    root: Option<String>,
    packages: Option<String>,
}

#[derive(Deserialize)]
struct RepositoryBlock {
    url: Option<String>,
    pubkey: Option<String>,
    enabled: bool,
    priority: i64,
    verify_signatures: Option<bool>,
    desktop_integration: Option<bool>,
    sync_interval: Option<String>,
}

/// Reads the settings of the program whose entry file is `entry`, for the
/// given mode. The result still has to be resolved.
pub fn load(entry: &Path, system_mode: bool) -> Result<Config> {
    from_evaluated(&entry::evaluate(entry)?, system_mode)
}

/// Reads the settings of an evaluated program, for the given mode.
pub(crate) fn from_evaluated(evaluated: &Evaluated, system_mode: bool) -> Result<Config> {
    let declared: Declared = evaluated.get(&AttrPath::root()).map_err(stav_error)?;
    declared.into_config(system_mode)
}

impl Declared {
    // Still populated while the OCI path exists; see the field's deprecation.
    #[allow(deprecated)]
    fn into_config(self, system_mode: bool) -> Result<Config> {
        let Self {
            settings,
            profile,
            repository,
        } = self;
        if parse_sync_interval(&settings.sync_interval).is_none() {
            return Err(ConfigError::InvalidSyncInterval(settings.sync_interval));
        }
        let root = resolve_soar_root(system_mode);
        let profile = profile
            .into_iter()
            .map(|(name, block)| {
                let profile = Profile {
                    root_path: block.root.unwrap_or_else(|| root.clone()),
                    packages_path: block.packages,
                };
                (name, profile)
            })
            .collect();

        let built_in = get_platform_repositories();
        let platform = platform();
        let mut repository: Vec<_> = repository.into_iter().collect();
        repository.sort_by_key(|(_, block)| std::cmp::Reverse(block.priority));
        let mut repositories = Vec::new();
        for (name, block) in repository {
            let info = built_in.iter().find(|info| info.name == name);
            let url = match (block.url, info) {
                (Some(url), _) => url,
                (None, Some(info)) if info.platforms.contains(&platform.as_str()) => {
                    info.url_template.replace("{}", &platform)
                }
                (None, Some(_)) => continue,
                (None, None) => {
                    return Err(ConfigError::Custom(format!(
                        "repository `{name}` needs a `url`"
                    )));
                }
            };
            repositories.push(Repository {
                url,
                pubkey: block
                    .pubkey
                    .or_else(|| info.and_then(|info| info.pubkey).map(String::from)),
                desktop_integration: block
                    .desktop_integration
                    .or(settings.desktop_integration)
                    .or_else(|| info.and_then(|info| info.desktop_integration)),
                enabled: Some(block.enabled),
                signature_verification: block.verify_signatures.or(settings.verify_signatures),
                sync_interval: Some(
                    block
                        .sync_interval
                        .unwrap_or(settings.sync_interval.clone()),
                ),
                name,
            });
        }

        let Paths {
            bin,
            cache,
            db,
            desktop,
            repositories: repositories_path,
            portable,
        } = settings.paths;
        Ok(Config {
            default_profile: settings.profile,
            profile,
            repositories,
            cache_path: cache,
            db_path: db,
            bin_path: bin,
            desktop_path: desktop,
            repositories_path,
            portable_dirs: portable,
            parallel: Some(true),
            parallel_limit: Some(settings.parallel),
            ghcr_concurrency: Some(settings.ghcr_connections),
            download_concurrency: Some(settings.connections),
            search_limit: Some(settings.search_limit),
            cross_repo_updates: None,
            completions: settings.completions,
            install_patterns: None,
            signature_verification: None,
            desktop_integration: None,
            sync_interval: None,
            display: Some(DisplaySettings {
                progress_style: Some(settings.display.progress),
                icons: Some(settings.display.icons),
                spinners: Some(settings.display.spinners),
            }),
            forge_tokens: (!settings.forge_tokens.is_empty()).then_some(settings.forge_tokens),
            system_mode,
            local_desktop_integration: settings.desktop_integration,
        })
    }
}

#[cfg(test)]
#[path = "config_stav_tests.rs"]
mod tests;
