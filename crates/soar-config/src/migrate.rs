//! Moves the deprecated `config.toml` and `packages.toml` into the entry file.
//!
//! The stav written means the same as the TOML it replaces. Before anything
//! is moved, the new entry file is read back and checked to resolve to the
//! same settings and packages, so a migration that would change what soar
//! does stops instead.

use std::{
    collections::{BTreeMap, HashMap, HashSet},
    fs,
    io::Write,
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
};

use serde_json::Value as Json;
use soar_utils::{
    stav::{label, string},
    system::platform,
};

use crate::{
    config::{
        CONFIG_PATH, Config, is_system_mode, path_env, path_env_var, resolve_mode_path,
        resolve_soar_root,
    },
    config_stav,
    display::ProgressStyle,
    entry::{self, is_stav},
    error::{ConfigError, Result},
    packages::{Locked, PackageOptions, PackageSpec, PackagesConfig, ResolvedPackage},
    packages_stav,
    repository::{Repository, get_platform_repositories, parse_sync_interval},
    utils::write_atomic,
};

/// What a migration did.
#[derive(Debug)]
pub struct Migration {
    /// The entry file written.
    pub entry: PathBuf,
    /// Each TOML file moved into it, and where the file now is.
    pub moved: Vec<(PathBuf, PathBuf)>,
    /// What the user should know: values soar left out and why, and
    /// variables that still name a moved file.
    pub notes: Vec<String>,
}

/// The TOML files a migration moves.
struct Sources {
    config: Option<PathBuf>,
    packages: Option<PathBuf>,
}

/// Moves `config.toml` and `packages.toml` into the entry file, keeping each
/// as a `.bak` file beside it.
///
/// `installed` gives, for some of the given declarations, what soar has
/// installed in the tree of the given settings from the source each one
/// declares. A version soar wrote back for one of those packages moves into
/// the lock file when it is the version installed.
pub fn migrate(
    installed: impl FnOnce(&Config, &[ResolvedPackage]) -> Result<Installed>,
) -> Result<Migration> {
    let entry = entry::path();
    if entry.symlink_metadata().is_ok() && !entry.try_exists()? {
        return Err(ConfigError::Custom(format!(
            "{} is a symlink to a file that does not exist",
            entry.display()
        )));
    }
    let sources = sources(&entry)?;
    if sources.config.is_none() && sources.packages.is_none() {
        return Err(ConfigError::Custom(format!(
            "there is no config.toml or packages.toml to move into {}",
            entry.display()
        )));
    }
    let mut moved: Vec<(PathBuf, PathBuf)> = Vec::new();
    for source in [&sources.config, &sources.packages].into_iter().flatten() {
        if moved.iter().any(|(seen, _)| same_entry(seen, source)) {
            continue;
        }
        let backup = backup_path(source);
        if backup.symlink_metadata().is_ok() {
            return Err(ConfigError::Custom(format!(
                "{} already exists; move it away first",
                backup.display()
            )));
        }
        moved.push((source.clone(), backup));
    }

    let dir = entry.parent().unwrap_or(Path::new("."));
    fs::create_dir_all(dir).map_err(|err| at("creating", dir, err))?;
    let held = entry::lock(&entry)?;
    let existing = match fs::read_to_string(&entry) {
        Ok(text) => Some(text),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => None,
        Err(err) => return Err(at("reading", &entry, err)),
    };

    let read: Vec<(PathBuf, String)> = moved
        .iter()
        .map(|(source, _)| Ok((source.clone(), fs::read_to_string(source)?)))
        .collect::<Result<_>>()?;
    let text_of = |path: &Path| {
        read.iter()
            .find(|(source, _)| same_entry(source, path))
            .map(|(_, text)| text.as_str())
            .unwrap_or_default()
    };

    let system_mode = is_system_mode();
    let mut notes = Vec::new();
    let mut text = existing.clone().unwrap_or_else(|| HEADER.to_owned());
    let toml_config = match &sources.config {
        Some(path) => {
            let mut config: Config = toml::from_str(text_of(path))?;
            config.system_mode = system_mode;
            push_section(
                &mut text,
                &render_settings(&config, system_mode, &mut notes)?,
            );
            Some(config)
        }
        None => None,
    };
    let toml_packages = match &sources.packages {
        Some(path) => Some(toml::from_str::<PackagesConfig>(text_of(path))?),
        None => None,
    };
    let before = Snapshot::now(
        &entry,
        existing.is_some(),
        toml_config,
        toml_packages,
        system_mode,
    )?;
    let mut records = Vec::new();
    if before.packages_from_toml {
        let mut rendered = before.packages.clone();
        records = drop_written_versions(&mut rendered, &before.settings, installed, &mut notes)?;
        push_section(&mut text, &render_packages(&rendered)?);
    }
    let unversioned: HashSet<&str> = records.iter().map(|(name, _)| name.as_str()).collect();

    let mut candidate = tempfile::Builder::new()
        .prefix(".soar.migrate.")
        .suffix(".stav")
        .tempfile_in(dir)
        .map_err(|err| at("creating a file in", dir, err))?;
    candidate.write_all(text.as_bytes())?;
    candidate.as_file().sync_all()?;
    check(candidate.path(), &entry, &before, &unversioned, system_mode)?;
    let mode = mode_for(&entry, &moved)?;
    let lock = if records.is_empty() {
        None
    } else {
        packages_stav::stage_lock(candidate.path(), &entry, &records, mode).map_err(|err| {
            ConfigError::Custom(format!(
                "soar cannot write {}, so nothing was moved: {err}",
                packages_stav::lock_path(&entry).display()
            ))
        })?
    };
    candidate
        .as_file()
        .set_permissions(fs::Permissions::from_mode(mode))?;

    commit(
        candidate,
        &text,
        mode,
        &entry,
        existing.as_deref(),
        &read,
        &moved,
    )?;
    drop(held);
    let published = lock.map_or(Ok(()), |lock| lock.publish(&entry));
    if let Err(err) = crate::interface::name_in(&entry, system_mode)
        .and_then(|()| crate::interface::ensure(system_mode))
    {
        notes.push(format!(
            "soar could not set up its stav interface for {}: {err}",
            entry.display()
        ));
    }
    if let Err(err) = published {
        notes.push(format!(
            "soar could not record the installed versions in {}: {err}. The next `soar apply` \
             may update {}",
            packages_stav::lock_path(&entry).display(),
            unversioned.iter().copied().collect::<Vec<_>>().join(", ")
        ));
    }
    for suffix in ["CONFIG", "PACKAGES_CONFIG"] {
        let var = path_env_var(suffix, system_mode);
        if let Some(value) = path_env(suffix, system_mode)
            && moved.iter().any(|(source, _)| Path::new(&value) == source)
        {
            notes.push(format!(
                "{var} still names {value}; point it at {} or unset it",
                entry.display()
            ));
        }
    }
    Ok(Migration {
        entry,
        moved,
        notes,
    })
}

/// Installs `candidate`, whose text is `text`, as `entry`, and moves each
/// source to its backup, or leaves everything as it was.
///
/// Each source is linked to its backup first, which fails rather than
/// replaces a backup that appeared meanwhile, and the linked file must still
/// have the text that `read` holds. The sources go away only once the entry
/// is in place, and only while they are still the files that were linked,
/// with that text.
fn commit(
    candidate: tempfile::NamedTempFile,
    text: &str,
    mode: u32,
    entry: &Path,
    existing: Option<&str>,
    read: &[(PathBuf, String)],
    moved: &[(PathBuf, PathBuf)],
) -> Result<()> {
    let changed = |path: &Path| {
        ConfigError::Custom(format!(
            "{} changed while soar migrated it; run the migration again",
            path.display()
        ))
    };
    if fs::read_to_string(entry).ok().as_deref() != existing {
        return Err(changed(entry));
    }
    let was = |source: &Path| {
        read.iter()
            .find(|(path, _)| path == source)
            .map(|(_, text)| text.as_str())
    };
    for (done, (source, backup)) in moved.iter().enumerate() {
        if let Err(err) = fs::hard_link(source, backup) {
            drop_backups(&moved[..done]);
            return Err(at("keeping a backup at", backup, err));
        }
        if fs::read_to_string(backup).ok().as_deref() != was(source) {
            drop_backups(&moved[..=done]);
            return Err(changed(source));
        }
    }
    // A symlinked entry is written at its target, so the link stays.
    let linked = entry
        .symlink_metadata()
        .is_ok_and(|m| m.file_type().is_symlink());
    let installed = match existing {
        _ if linked => publish_at(&fs::canonicalize(entry)?, text, mode),
        Some(_) => candidate.persist(entry).map(drop).map_err(|err| err.error),
        None => {
            candidate
                .persist_noclobber(entry)
                .map(drop)
                .map_err(|err| err.error)
        }
    };
    if let Err(err) = installed {
        drop_backups(moved);
        return Err(at("writing", entry, err));
    }
    for (done, (source, backup)) in moved.iter().enumerate() {
        // An editor that saves in place keeps the inode, so the text is
        // compared as well.
        let unchanged =
            same_inode(source, backup) && fs::read_to_string(source).ok().as_deref() == was(source);
        let removed = if unchanged {
            fs::remove_file(source)
        } else {
            Err(std::io::Error::other("it changed while soar migrated it"))
        };
        if let Err(err) = removed {
            for (source, backup) in &moved[..done] {
                if source.symlink_metadata().is_err() {
                    let _ = fs::hard_link(backup, source);
                }
            }
            let mut left = drop_backups(moved);
            let restored = match existing {
                Some(text) => write_atomic(entry, text),
                None => fs::remove_file(entry),
            };
            if restored.is_err() {
                left.push(format!("{} (the migrated entry)", entry.display()));
            }
            let mut message = format!("removing {}: {err}", source.display());
            if !left.is_empty() {
                message.push_str(&format!(
                    ". soar could not put everything back; these files remain: {}",
                    left.join(", ")
                ));
            }
            return Err(ConfigError::Custom(message));
        }
    }
    Ok(())
}

/// Removes each backup that is only another name for its source, and returns
/// the others, which hold the only copy of what was migrated.
fn drop_backups(moved: &[(PathBuf, PathBuf)]) -> Vec<String> {
    let mut kept = Vec::new();
    for (source, backup) in moved {
        if same_inode(source, backup) {
            let _ = fs::remove_file(backup);
        } else if backup.symlink_metadata().is_ok() {
            kept.push(backup.display().to_string());
        }
    }
    kept
}

/// Replaces `target` with `text`, with the permissions `mode` from the
/// start, through a new file beside it.
/// Replaces `target` with `text`. Every step that can fail comes before the
/// rename, so an error means `target` is as it was. A failed sync after it
/// only leaves the new text less certain to survive a crash.
fn publish_at(target: &Path, text: &str, mode: u32) -> std::io::Result<()> {
    let dir = target.parent().unwrap_or(Path::new("."));
    let dir_file = fs::File::open(dir)?;
    let mut file = tempfile::Builder::new()
        .prefix(".soar.migrate.")
        .suffix(".stav")
        .tempfile_in(dir)?;
    file.as_file()
        .set_permissions(fs::Permissions::from_mode(mode))?;
    file.write_all(text.as_bytes())?;
    file.as_file().sync_all()?;
    file.persist(target).map_err(|err| err.error)?;
    if let Err(err) = dir_file.sync_all() {
        tracing::warn!(
            "syncing the directory of {}: {err}; it is written but may not survive a crash",
            target.display()
        );
    }
    Ok(())
}

fn same_inode(a: &Path, b: &Path) -> bool {
    use std::os::unix::fs::MetadataExt;
    match (fs::symlink_metadata(a), fs::symlink_metadata(b)) {
        (Ok(a), Ok(b)) => (a.dev(), a.ino()) == (b.dev(), b.ino()),
        _ => false,
    }
}

fn at(doing: &str, path: &Path, err: std::io::Error) -> ConfigError {
    ConfigError::Custom(format!("{doing} {}: {err}", path.display()))
}

/// Whether `a` and `b` name the same directory entry. A symlink is its own
/// entry, apart from the file it points at, since moving it leaves that file.
fn same_entry(a: &Path, b: &Path) -> bool {
    let entry = |path: &Path| {
        let dir = path
            .parent()
            .filter(|dir| !dir.as_os_str().is_empty())
            .unwrap_or(Path::new("."));
        Some(fs::canonicalize(dir).ok()?.join(path.file_name()?))
    };
    match (entry(a), entry(b)) {
        (Some(a), Some(b)) => a == b,
        _ => a == b,
    }
}

/// The permissions for the new entry: no more open than the entry it
/// replaces, or than any file moved into it.
fn mode_for(entry: &Path, moved: &[(PathBuf, PathBuf)]) -> Result<u32> {
    let mut mode = match fs::metadata(entry) {
        Ok(metadata) => metadata.permissions().mode() & 0o777,
        Err(_) => 0o666,
    };
    for (source, _) in moved {
        mode &= fs::metadata(source)?.permissions().mode();
    }
    Ok(mode)
}

/// What soar has installed for some packages, by name, as the lock file
/// records it.
pub type Installed = HashMap<String, Locked>;

/// Moves the versions soar wrote back for packages it updates itself, and
/// that they do not pin, into lock records, and returns those.
///
/// In `packages.toml`, soar keeps the version of such a package up to date.
/// In `soar.stav`, a version is the user's, and the lock file keeps track.
/// A version that is not the one installed stays, since soar has not
/// installed it, and from then on soar does not change it.
fn drop_written_versions(
    packages: &mut PackagesConfig,
    settings: &Config,
    installed: impl FnOnce(&Config, &[ResolvedPackage]) -> Result<Installed>,
    notes: &mut Vec<String>,
) -> Result<Vec<(String, Locked)>> {
    // A package that goes to the system tree is not in the database of a
    // user, so it keeps its version there.
    let mut tracked: Vec<ResolvedPackage> = packages
        .packages
        .iter()
        .filter(|(_, spec)| matches!(spec, PackageSpec::Detailed(opts) if opts.version.is_some()))
        .map(|(name, spec)| spec.resolve(name, packages.defaults.as_ref()))
        .filter(|resolved| {
            !resolved.pinned
                && (resolved.version_command.is_some() || resolved.has_forge_source())
                && (settings.system_mode || !resolved.system)
        })
        .collect();
    if tracked.is_empty() {
        return Ok(Vec::new());
    }
    tracked.sort_by(|a, b| a.name.cmp(&b.name));
    let installed = installed(settings, &tracked)?;
    let mut records = Vec::new();
    for name in tracked.into_iter().map(|resolved| resolved.name) {
        let Some(PackageSpec::Detailed(opts)) = packages.packages.get_mut(&name) else {
            continue;
        };
        let version = opts.version.clone().unwrap_or_default();
        let at = version.strip_prefix('v').unwrap_or(&version);
        match installed.get(&name) {
            Some(locked) if locked.url.is_some() && locked.version == at => {
                opts.version = None;
                records.push((name, locked.clone()));
            }
            _ => {
                notes.push(format!(
                    "`{name}` keeps version {version}, which is not the one installed. soar no \
                     longer changes it, so remove it from soar.stav to follow new versions"
                ));
            }
        }
    }
    Ok(records)
}

const HEADER: &str = "\
# Soar's settings and the packages it keeps installed, written in stav.
# `soar apply` installs the packages. Soar records what it installs in
# soar.lock.stav.
";

/// Finds the TOML files soar reads now, and refuses when the entry file
/// already declares what one of them does.
fn sources(entry: &Path) -> Result<Sources> {
    let configured = CONFIG_PATH.read().unwrap().clone();
    let config = if is_stav(&configured) {
        match entry::legacy_settings(&configured) {
            Some(legacy) if legacy.try_exists()? => Some(legacy),
            _ => None,
        }
    } else {
        configured.try_exists()?.then_some(configured)
    };
    let packages = match entry::packages_file()? {
        path if !is_stav(&path) && path.try_exists()? => Some(path),
        _ => None,
    };
    if config.is_some() && entry.try_exists()? && entry::declares_settings(entry)? {
        return Err(ConfigError::Custom(format!(
            "{} declares settings already",
            entry.display()
        )));
    }
    let beside = entry::legacy_settings(entry)
        .into_iter()
        .chain([entry::legacy_packages(entry)]);
    for beside in beside {
        let moved = [&config, &packages]
            .into_iter()
            .flatten()
            .any(|source| same_entry(source, &beside));
        if !moved && beside.try_exists()? {
            return Err(ConfigError::Custom(format!(
                "soar would still read {} beside {} after the migration; migrate without the \
                 override that hides it, or move it away",
                beside.display(),
                entry.display()
            )));
        }
    }
    if let Some(var) = ["PACKAGES_CONFIG"].into_iter().find_map(|suffix| {
        let path = path_env(suffix, is_system_mode())?;
        let program = fs::canonicalize(&path).unwrap_or_else(|_| PathBuf::from(&path));
        let entry = fs::canonicalize(entry).unwrap_or_else(|_| entry.to_path_buf());
        (config.is_some() && is_stav(Path::new(&path)) && program != entry)
            .then(|| path_env_var(suffix, is_system_mode()))
    }) {
        return Err(ConfigError::Custom(format!(
            "soar reads packages from the stav program that {var} names, and cannot check that \
             moving the settings keeps them the same; unset {var} to migrate"
        )));
    }
    Ok(Sources {
        config,
        packages,
    })
}

fn backup_path(path: &Path) -> PathBuf {
    let mut name = path.file_name().unwrap_or_default().to_os_string();
    name.push(".bak");
    path.with_file_name(name)
}

fn push_section(text: &mut String, section: &str) {
    if section.is_empty() {
        return;
    }
    if !text.is_empty() && !text.ends_with("\n\n") {
        text.push_str(if text.ends_with('\n') { "\n" } else { "\n\n" });
    }
    text.push_str(section);
}

/// Lines of a block body, each `key = value` or a nested block.
#[derive(Default)]
struct Body(Vec<String>);

impl Body {
    fn set(&mut self, key: &str, value: impl Into<String>) {
        self.0.push(format!("{} = {}", label(key), value.into()));
    }

    fn block(&mut self, head: &str, body: Body) {
        if !body.0.is_empty() {
            self.0.push(body.render(head));
        }
    }

    fn render(self, head: &str) -> String {
        let mut out = format!("{head} {{\n");
        for line in self.0 {
            for line in line.lines() {
                out.push_str(&format!("  {line}\n"));
            }
        }
        out.push('}');
        out
    }
}

fn format_stav(text: &str) -> Result<String> {
    stav::format(text).map_err(|diagnostics| {
        let messages: Vec<String> = diagnostics.iter().map(|d| d.message.clone()).collect();
        ConfigError::Custom(format!(
            "soar wrote stav it cannot read back: {}",
            messages.join("; ")
        ))
    })
}

fn bool_text(value: bool) -> String {
    value.to_string()
}

// Reads the deprecated fields to say they are left out.
#[allow(deprecated)]
fn render_settings(config: &Config, system_mode: bool, notes: &mut Vec<String>) -> Result<String> {
    let root = resolve_soar_root(system_mode);
    let defaults = Config::default_config::<&str>(&[]);
    let mut settings = Body::default();
    if config.default_profile != "default" {
        settings.set("profile", string(&config.default_profile));
    }
    if config.parallel == Some(false) {
        notes.push(
            "`parallel = false` had no effect and is left out; `parallel = 1` in `settings` \
             installs one package at a time"
                .to_owned(),
        );
    }
    let limits = [
        ("parallel", config.parallel_limit.map(|n| n as usize), 4),
        ("connections", config.download_concurrency, 8),
        ("ghcr_connections", config.ghcr_concurrency, 8),
        ("search_limit", config.search_limit, 20),
    ];
    for (key, value, default) in limits {
        if let Some(value) = value.filter(|value| *value != default) {
            settings.set(key, value.to_string());
        }
    }
    if let Some(interval) = &config.sync_interval {
        settings.set("sync_interval", string(interval));
    }
    if let Some(verify) = config.signature_verification {
        settings.set("verify_signatures", bool_text(verify));
    }
    if let Some(desktop) = config.desktop_integration {
        settings.set("desktop_integration", bool_text(desktop));
    }
    if let Some(shells) = &config.completions {
        if let Some(shell) = shells
            .iter()
            .find(|shell| !["bash", "zsh", "fish"].contains(&shell.as_str()))
        {
            return Err(ConfigError::Custom(format!(
                "`completions` names {shell}, which soar does not link completions for"
            )));
        }
        settings.set("completions", format!("[{}]", shells.join(", ")));
    }

    let default_root = config
        .profile
        .get(&config.default_profile)
        .map_or(root.as_str(), |profile| profile.root_path.as_str())
        .to_owned();
    let mut paths = Body::default();
    let path_fields = [
        ("bin", &config.bin_path, Some(format!("{default_root}/bin"))),
        (
            "cache",
            &config.cache_path,
            // Without a cache path, each profile caches under its own root.
            config
                .profile
                .values()
                .all(|profile| profile.root_path == default_root)
                .then(|| format!("{default_root}/cache")),
        ),
        ("db", &config.db_path, Some(format!("{default_root}/db"))),
        ("desktop", &config.desktop_path, None),
        (
            "repositories",
            &config.repositories_path,
            Some(format!("{default_root}/repos")),
        ),
        (
            "portable",
            &config.portable_dirs,
            Some(format!("{default_root}/portable-dirs")),
        ),
    ];
    for (key, value, default) in path_fields {
        if let Some(value) = value
            .as_ref()
            .filter(|value| Some(*value) != default.as_ref())
        {
            paths.set(key, string(value));
        }
    }
    settings.block("paths", paths);

    if let Some(display) = &config.display {
        let mut body = Body::default();
        if let Some(style) = display
            .progress_style
            .as_ref()
            .filter(|s| **s != ProgressStyle::Modern)
        {
            let name = match style {
                ProgressStyle::Classic => "classic",
                ProgressStyle::Modern => "modern",
                ProgressStyle::Minimal => "minimal",
            };
            body.set("progress", name);
        }
        if let Some(icons) = display.icons.filter(|icons| !icons) {
            body.set("icons", bool_text(icons));
        }
        if let Some(spinners) = display.spinners.filter(|spinners| !spinners) {
            body.set("spinners", bool_text(spinners));
        }
        settings.block("display", body);
    }
    if let Some(tokens) = config
        .forge_tokens
        .as_ref()
        .filter(|tokens| !tokens.is_empty())
    {
        let tokens: BTreeMap<_, _> = tokens.iter().collect();
        let mut body = Body::default();
        for (host, var) in tokens {
            body.set(host, string(var));
        }
        settings.block("forge_tokens", body);
    }
    if config.install_patterns.as_ref() != defaults.install_patterns.as_ref()
        && config.install_patterns.is_some()
    {
        return Err(ConfigError::Custom(
            "config.toml sets `install_patterns`, which soar.stav does not have; remove it and \
             run the migration again"
                .to_owned(),
        ));
    }

    let mut out = Vec::new();
    if !settings.0.is_empty() {
        out.push(settings.render("settings"));
    }

    let mut profiles: Vec<_> = config.profile.iter().collect();
    profiles.sort_by_key(|(name, _)| *name);
    for (name, profile) in profiles {
        let mut body = Body::default();
        if profile.root_path != root {
            body.set("root", string(&profile.root_path));
        }
        let default_packages = format!("{}/packages", profile.root_path);
        if let Some(packages) = profile
            .packages_path
            .as_ref()
            .filter(|packages| **packages != default_packages)
        {
            body.set("packages", string(packages));
        }
        if name != "default" || !body.0.is_empty() {
            out.push(body.render(&format!("profile {}", label(name))));
        }
    }

    let platform = platform();
    for info in get_platform_repositories() {
        if info.platforms.contains(&platform.as_str())
            && !config
                .repositories
                .iter()
                .any(|repo| repo.name == info.name)
        {
            let mut body = Body::default();
            body.set("enabled", "false");
            out.push(body.render(&format!("repository {}", label(info.name))));
        }
    }
    let mut by_name: Vec<&str> = config
        .repositories
        .iter()
        .map(|r| r.name.as_str())
        .collect();
    by_name.sort_unstable();
    let in_order = config
        .repositories
        .iter()
        .map(|r| r.name.as_str())
        .eq(by_name.iter().copied());
    let count = config.repositories.len();
    for (index, repo) in config.repositories.iter().enumerate() {
        // Stav orders repositories by name, so a different TOML order becomes
        // priorities, the first repository the highest.
        let priority = (!in_order).then_some(count - index);
        out.extend(render_repository(config, repo, priority, &platform));
    }

    if out.is_empty() {
        return Ok(String::new());
    }
    format_stav(&(out.join("\n\n") + "\n"))
}

fn render_repository(
    config: &Config,
    repo: &Repository,
    priority: Option<usize>,
    platform: &str,
) -> Option<String> {
    let info = get_platform_repositories()
        .into_iter()
        .find(|info| info.name == repo.name && info.platforms.contains(&platform));
    let mut body = Body::default();
    let built_in_url = info
        .as_ref()
        .map(|info| info.url_template.replace("{}", platform));
    if Some(&repo.url) != built_in_url.as_ref() {
        body.set("url", string(&repo.url));
    }
    let built_in_key = info.as_ref().and_then(|info| info.pubkey);
    if let Some(pubkey) = repo
        .pubkey
        .as_deref()
        .filter(|pubkey| Some(*pubkey) != built_in_key)
    {
        body.set("pubkey", string(pubkey));
    }
    if repo.enabled == Some(false) {
        body.set("enabled", "false");
    }
    if let Some(priority) = priority {
        body.set("priority", priority.to_string());
    }
    if config.signature_verification != Some(false)
        && let Some(verify) = repo.signature_verification
    {
        body.set("verify_signatures", bool_text(verify));
    }
    let built_in_desktop = info.as_ref().and_then(|info| info.desktop_integration);
    if config.desktop_integration.is_none()
        && let Some(desktop) = repo
            .desktop_integration
            .filter(|desktop| Some(*desktop) != built_in_desktop)
    {
        body.set("desktop_integration", bool_text(desktop));
    }
    if config.sync_interval.is_none()
        && let Some(interval) = &repo.sync_interval
    {
        body.set("sync_interval", string(interval));
    }
    if info.is_some() && body.0.is_empty() {
        return None;
    }
    Some(body.render(&format!("repository {}", label(&repo.name))))
}

/// The fields `{arch}` is replaced in, with the `arch_map` of the package.
const ARCH_FIELDS: [&str; 4] = ["url", "asset_pattern", "extract_root", "nested_extract"];

fn render_packages(packages: &PackagesConfig) -> Result<String> {
    let mut out = Vec::new();
    if let Some(defaults) = &packages.defaults {
        let mut value = serde_json::to_value(defaults).map_err(json_error)?;
        drop_deprecated(&mut value, "defaults")?;
        let body = object_body(&value);
        if !body.0.is_empty() {
            out.push(body.render("defaults"));
        }
    }

    let list_at = out.len();
    let mut names: Vec<_> = packages.packages.keys().collect();
    names.sort();
    let mut simple = Vec::new();
    for name in names {
        match &packages.packages[name] {
            PackageSpec::Simple(version) => {
                let word = if version == "*" {
                    name.clone()
                } else {
                    format!("{name}@{version}")
                };
                simple.push(if entry::is_package_word(&word) {
                    word
                } else {
                    string(&word)
                });
            }
            PackageSpec::Detailed(opts) => out.push(render_package(name, opts)?),
            PackageSpec::Recipe(_) => {
                return Err(ConfigError::Custom(format!(
                    "`{name}` is a recipe, which a TOML packages file cannot declare"
                )));
            }
        }
    }
    if !simple.is_empty() {
        out.insert(
            list_at,
            format!("packages = [\n  {},\n]", simple.join(",\n  ")),
        );
    }
    if out.is_empty() {
        return Ok(String::new());
    }
    format_stav(&(out.join("\n\n") + "\n"))
}

fn render_package(name: &str, opts: &PackageOptions) -> Result<String> {
    let mut value = serde_json::to_value(opts).map_err(json_error)?;
    let Json::Object(fields) = &mut value else {
        unreachable!("package options serialize as a map");
    };
    drop_deprecated_fields(fields, name)?;
    if fields.get("pinned") == Some(&Json::Bool(false)) {
        fields.remove("pinned");
    }
    let arch_map = fields.remove("arch_map");

    let mut body = Body::default();
    for (key, field) in fields.iter() {
        if field.is_null() {
            continue;
        }
        match (&arch_map, field) {
            (Some(Json::Object(map)), Json::String(text))
                if ARCH_FIELDS.contains(&key.as_str()) =>
            {
                body.set(key, arch_string(text, map));
            }
            (Some(Json::Object(map)), Json::Array(items)) if key == "binaries" => {
                let items: Vec<String> = items
                    .iter()
                    .map(|item| {
                        inline_with(item, |key, text| {
                            (key == "source").then(|| arch_string(text, map))
                        })
                    })
                    .collect();
                body.set(key, format!("[{}]", items.join(", ")));
            }
            (_, Json::Object(_)) => body.block(&label(key), object_body(field)),
            _ => body.set(key, inline(field)),
        }
    }
    Ok(body.render(&format!("package {}", label(name))))
}

fn drop_deprecated(value: &mut Json, owner: &str) -> Result<()> {
    match value {
        Json::Object(fields) => drop_deprecated_fields(fields, owner),
        _ => Ok(()),
    }
}

/// Removes the empty deprecated fields, and refuses ones with a value:
/// soar.stav has no place for them, and soar still applies them.
fn drop_deprecated_fields(fields: &mut serde_json::Map<String, Json>, owner: &str) -> Result<()> {
    let replacements = [
        ("pkg_id", "replace it with `family`, or remove it"),
        ("install_patterns", "remove it"),
    ];
    for (field, fix) in replacements {
        if fields.remove(field).is_some_and(|value| !value.is_null()) {
            return Err(ConfigError::Custom(format!(
                "`{owner}` sets `{field}`, which soar.stav does not have; {fix} in packages.toml \
                 and run the migration again"
            )));
        }
    }
    Ok(())
}

/// A string that puts in, for `{arch}`, what `map` maps the running
/// architecture to, and otherwise the architecture's own name.
fn arch_string(text: &str, map: &serde_json::Map<String, Json>) -> String {
    let arms: Vec<String> = ["x86_64", "aarch64", "riscv64"]
        .into_iter()
        .map(|arch| {
            let to = map.get(arch).and_then(Json::as_str).unwrap_or(arch);
            format!("{arch} => {}", string(to))
        })
        .collect();
    let choice = format!("#{{match self.arch {{ {} }}}}", arms.join(", "));
    let parts: Vec<String> = text
        .split("{arch}")
        .map(|part| {
            let quoted = string(part);
            quoted[1..quoted.len() - 1].to_owned()
        })
        .collect();
    format!("\"{}\"", parts.join(&choice))
}

fn object_body(value: &Json) -> Body {
    let mut body = Body::default();
    if let Json::Object(fields) = value {
        for (key, field) in fields {
            match field {
                Json::Null => {}
                Json::Object(_) => body.block(&label(key), object_body(field)),
                _ => body.set(key, inline(field)),
            }
        }
    }
    body
}

fn inline(value: &Json) -> String {
    inline_with(value, |_, _| None)
}

/// Writes `value` as a stav literal, with `string_at` choosing how a string
/// field of a map is written, when it returns one.
fn inline_with(value: &Json, string_at: impl Fn(&str, &str) -> Option<String> + Copy) -> String {
    match value {
        Json::Null => "none".to_owned(),
        Json::Bool(value) => value.to_string(),
        Json::Number(value) => value.to_string(),
        Json::String(text) => string(text),
        Json::Array(items) => {
            let items: Vec<String> = items
                .iter()
                .map(|item| inline_with(item, string_at))
                .collect();
            format!("[{}]", items.join(", "))
        }
        Json::Object(fields) => {
            let entries: Vec<String> = fields
                .iter()
                .filter(|(_, field)| !field.is_null())
                .map(|(key, field)| {
                    let written = match field {
                        Json::String(text) => string_at(key, text),
                        _ => None,
                    };
                    let written = written.unwrap_or_else(|| inline_with(field, string_at));
                    format!("{} = {written}", label(key))
                })
                .collect();
            format!("{{ {} }}", entries.join(", "))
        }
    }
}

fn json_error(err: serde_json::Error) -> ConfigError {
    ConfigError::Custom(err.to_string())
}

/// What soar reads before a migration: the settings and packages from the
/// TOML files where they come from those, and otherwise from the entry.
struct Snapshot {
    settings: Config,
    packages: PackagesConfig,
    packages_from_toml: bool,
}

impl Snapshot {
    fn now(
        entry: &Path,
        entry_exists: bool,
        toml_config: Option<Config>,
        toml_packages: Option<PackagesConfig>,
        system_mode: bool,
    ) -> Result<Self> {
        let mut settings = match toml_config {
            Some(config) => config,
            None if entry_exists => config_stav::load(entry, system_mode)?,
            None => Config::default_config_for_mode::<&str>(&[], system_mode),
        };
        settings.system_mode = system_mode;
        settings.resolve()?;
        let packages_from_toml = toml_packages.is_some();
        let packages = match toml_packages {
            Some(packages) => packages,
            None if entry_exists => packages_stav::load(entry)?,
            None => PackagesConfig::default(),
        };
        Ok(Self {
            settings,
            packages,
            packages_from_toml,
        })
    }
}

/// Checks that `candidate`, once it is `entry`, resolves to what soar reads
/// now: both the settings and the packages, since one part of the program
/// can read the other.
///
/// The packages in `unversioned` lost the version soar wrote for them, which
/// the lock file records instead.
fn check(
    candidate: &Path,
    entry: &Path,
    before: &Snapshot,
    unversioned: &HashSet<&str>,
    system_mode: bool,
) -> Result<()> {
    let mut settings = config_stav::load(candidate, system_mode)?;
    settings.resolve()?;
    let (was, mut now) = (Effective::of(&before.settings)?, Effective::of(&settings)?);
    // Stav always has a `default` profile. One that nothing selects changes
    // nothing.
    if !was.profiles.contains_key("default") && now.default_profile != "default" {
        now.profiles.remove("default");
        now.caches.remove("default");
    }
    if was != now {
        return Err(ConfigError::Custom(format!(
            "soar.stav would resolve {} differently after the migration, so nothing was moved. \
             Unless a part of soar.stav reads the settings, this is a bug in soar; please report \
             it",
            differing(&was, &now).join(", ")
        )));
    }

    let lock = packages_stav::lock_path(entry);
    let packages = packages_stav::load_with_lock(candidate, &lock)?;
    let recorded = packages_stav::recorded(&lock)?;
    let toml_locked = before.packages_from_toml
        && before
            .packages
            .packages
            .keys()
            .any(|name| recorded.contains(name));
    if toml_locked || packages.locked != before.packages.locked {
        return Err(ConfigError::Custom(format!(
            "{} records versions for packages the migration declares, which would change what \
             soar installs; move it away and run the migration again",
            lock.display()
        )));
    }
    let was = comparable(before.packages.resolved_packages(), unversioned);
    let now = comparable(packages.resolved_packages(), unversioned);
    if was != now {
        // Names only: a package's fields can hold private URLs and tokens.
        let mut differ: Vec<&str> = was
            .iter()
            .chain(&now)
            .map(|package| package.name.as_str())
            .filter(|name| {
                let find =
                    |list: &[ResolvedPackage]| list.iter().find(|p| p.name == *name).cloned();
                find(&was) != find(&now)
            })
            .collect();
        differ.dedup();
        return Err(ConfigError::Custom(format!(
            "soar.stav would declare {} differently after the migration, so nothing was moved. \
             Unless a part of soar.stav reads the settings, this is a bug in soar; please report \
             it",
            differ.join(", ")
        )));
    }
    Ok(())
}

/// The names of the settings that differ between `was` and `now`, without
/// their values, which can hold private URLs and tokens.
fn differing(was: &Effective, now: &Effective) -> Vec<String> {
    let mut names = Vec::new();
    let mut field = |name: &str, same: bool| {
        if !same {
            names.push(name.to_owned());
        }
    };
    field("profile", was.default_profile == now.default_profile);
    field("profiles", was.profiles == now.profiles);
    field("paths", was.paths == now.paths);
    field("caches", was.caches == now.caches);
    field("parallel", was.parallel == now.parallel);
    field("connections", was.connections == now.connections);
    field(
        "ghcr_connections",
        was.ghcr_connections == now.ghcr_connections,
    );
    field("search_limit", was.search_limit == now.search_limit);
    field("completions", was.completions == now.completions);
    field("display", was.display == now.display);
    field("forge_tokens", was.forge_tokens == now.forge_tokens);
    fn by_name(effective: &Effective) -> HashMap<&String, &EffectiveRepository> {
        effective
            .repositories
            .iter()
            .map(|(name, repo)| (name, repo))
            .collect()
    }
    let (before, after) = (by_name(was), by_name(now));
    let mut repositories: Vec<&String> = before
        .keys()
        .chain(after.keys())
        .copied()
        .filter(|name| before.get(name) != after.get(name))
        .collect();
    repositories.sort();
    repositories.dedup();
    if repositories.is_empty() && was.repositories != now.repositories {
        names.push("the order of the repositories".to_owned());
    }
    names.extend(
        repositories
            .into_iter()
            .map(|name| format!("repository {name}")),
    );
    names
}

/// What soar does with a configuration, whichever way it is written.
#[derive(Debug, PartialEq)]
struct Effective {
    default_profile: String,
    profiles: BTreeMap<String, (PathBuf, PathBuf)>,
    /// Only the enabled ones, since a disabled repository does nothing, in
    /// the order soar takes packages from them.
    repositories: Vec<(String, EffectiveRepository)>,
    paths: [PathBuf; 5],
    /// The cache of each profile, which differs when the profiles do.
    caches: BTreeMap<String, PathBuf>,
    parallel: u32,
    connections: Option<usize>,
    ghcr_connections: Option<usize>,
    search_limit: Option<usize>,
    completions: Option<Vec<String>>,
    display: (ProgressStyle, bool, bool),
    forge_tokens: HashMap<String, String>,
}

#[derive(Debug, PartialEq)]
struct EffectiveRepository {
    url: String,
    pubkey: Option<String>,
    verifies: bool,
    desktop_integration: bool,
    sync_interval: Option<u128>,
}

impl Effective {
    fn of(config: &Config) -> Result<Self> {
        let mode = config.system_mode;
        let profiles = config
            .profile
            .iter()
            .map(|(name, profile)| {
                let paths = (
                    profile.get_root_path(mode)?,
                    profile.get_packages_path(mode)?,
                );
                Ok((name.clone(), paths))
            })
            .collect::<Result<_>>()?;
        let repositories = config
            .repositories
            .iter()
            .filter(|repo| repo.is_enabled())
            .map(|repo| {
                let interval = config
                    .sync_interval
                    .clone()
                    .or(repo.sync_interval.clone())
                    .unwrap_or_else(|| "3h".to_owned());
                let effective = EffectiveRepository {
                    url: repo.url.clone(),
                    pubkey: repo.pubkey.clone(),
                    verifies: repo.verifies_with(config.signature_verification),
                    desktop_integration: config
                        .desktop_integration
                        .or(repo.desktop_integration)
                        .unwrap_or(true),
                    sync_interval: parse_sync_interval(&interval),
                };
                (repo.name.clone(), effective)
            })
            .collect();
        let caches = config
            .profile
            .iter()
            .map(|(name, profile)| {
                let cache = match &config.cache_path {
                    Some(path) => resolve_mode_path(path, mode)?,
                    None => profile.get_cache_path(mode)?,
                };
                Ok((name.clone(), cache))
            })
            .collect::<Result<_>>()?;
        let display = config.display();
        Ok(Self {
            default_profile: config.default_profile.clone(),
            profiles,
            repositories,
            paths: [
                config.get_bin_path()?,
                config.get_db_path()?,
                config.get_desktop_path()?,
                config.get_repositories_path()?,
                config.get_portable_dirs()?,
            ],
            caches,
            // What installs fall back to when `parallel = false` left it unset.
            parallel: config.parallel_limit.unwrap_or(4),
            connections: config.download_concurrency,
            ghcr_connections: config.ghcr_concurrency,
            search_limit: config.search_limit,
            completions: config.completions.clone(),
            display: (
                display.progress_style(),
                display.icons(),
                display.spinners(),
            ),
            forge_tokens: config.forge_tokens.clone().unwrap_or_default(),
        })
    }
}

/// The packages as stav can declare them: without the versions of the
/// packages in `unversioned`, or `arch_map`, whose mapping for this
/// architecture is already in place.
fn comparable(
    mut packages: Vec<ResolvedPackage>,
    unversioned: &HashSet<&str>,
) -> Vec<ResolvedPackage> {
    for package in &mut packages {
        // The digest follows how a declaration is written, not what it means.
        package.declared = None;
        if unversioned.contains(package.name.as_str()) {
            package.version = None;
        }
        if let Some(map) = package.arch_map.take() {
            let arch = std::env::consts::ARCH;
            let to = map.get(arch).map_or(arch, String::as_str);
            let replace = |text: &mut Option<String>| {
                if let Some(text) = text {
                    *text = text.replace("{arch}", to);
                }
            };
            replace(&mut package.url);
            replace(&mut package.asset_pattern);
            replace(&mut package.extract_root);
            replace(&mut package.nested_extract);
            for binary in package.binaries.iter_mut().flatten() {
                binary.source = binary.source.replace("{arch}", to);
            }
        }
    }
    packages.sort_by(|a, b| a.name.cmp(&b.name));
    packages
}

#[cfg(test)]
#[path = "migrate_tests.rs"]
mod tests;
