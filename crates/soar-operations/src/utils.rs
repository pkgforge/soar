use std::{
    collections::{HashMap, HashSet},
    ffi::{OsStr, OsString},
    fs,
    os::unix,
    path::{Component, Path, PathBuf},
    sync::{Arc, LazyLock, Mutex},
};

use soar_config::{
    config::Config,
    error::ConfigError,
    packages::{BinaryMapping, PackageHooks, PackagesConfig, ResolvedPackage, SandboxConfig},
};
use soar_core::{
    SoarResult,
    database::{
        connection::DieselDatabase,
        models::{InstalledPackage, Package},
    },
    error::{ErrorContext, SoarError},
    package::{local::LocalPackage, url::UrlPackage},
    utils::{shared_link_targets, substitute_placeholders},
};
use soar_db::{
    models::types::{PackageFile, PackageProvide},
    repository::core::{CoreRepository, SortDirection},
};
use soar_utils::{
    fs::{is_elf, make_executable_contained, read_file_signature},
    path::{is_safe_component, is_same_path},
};
use tracing::{debug, warn};

/// Whether an install of `package` gets desktop entries and icons.
///
/// `setting` is the choice made for the install, with `--no-desktop` or in
/// `soar.stav`, and it decides when it is set. Otherwise the repository index
/// can turn them off for the package, and the configuration decides.
pub fn has_desktop_integration(package: &Package, setting: Option<bool>, config: &Config) -> bool {
    setting.unwrap_or_else(|| {
        match package.desktop_integration {
            Some(false) => false,
            _ => config.has_desktop_integration(&package.repo_name),
        }
    })
}

/// The hooks and sandbox configuration of each declared package, by name.
#[derive(Default)]
pub struct DeclaredHooks(HashMap<String, ResolvedPackage>);

impl DeclaredHooks {
    /// The hooks and sandbox configuration for the install of `name` at
    /// `version` from `repo`. A recipe gives the hooks of that version. When
    /// it cannot say what they were and it declares no `pre_remove` hook, the
    /// install has none to run. A recipe says nothing about an install from a
    /// repository.
    pub fn of(
        &self,
        name: &str,
        repo: &str,
        version: &str,
    ) -> SoarResult<(Option<PackageHooks>, Option<SandboxConfig>)> {
        let Some(declared) = self.0.get(name) else {
            return Ok((None, None));
        };
        let hooks = match &declared.recipe {
            Some(_) if repo != "local" => return Ok((None, None)),
            Some(recipe) => {
                match recipe.at(version) {
                    Ok(at) => {
                        let sandbox =
                            SandboxConfig::merge(declared.sandbox.as_ref(), at.sandbox.as_ref());
                        return Ok((at.hooks, sandbox));
                    }
                    Err(_) if recipe.hooks.as_ref().is_none_or(|h| h.pre_remove.is_none()) => None,
                    Err(e) => {
                        return Err(SoarError::Custom(format!(
                            "reading the hooks of {name} {version}: {e}"
                        )));
                    }
                }
            }
            _ => declared.hooks.clone(),
        };
        Ok((hooks, declared.sandbox.clone()))
    }
}

/// Reads the hooks and sandbox configuration that the packages file at
/// `packages_path`, or the default one, declares.
///
/// A missing file declares none. A file that cannot be read is an error, so a
/// `pre_remove` hook meant to stop a removal is never skipped. Callers read
/// this before they remove anything, so an error leaves nothing half done.
pub fn declared_hooks(packages_path: Option<&str>) -> SoarResult<DeclaredHooks> {
    let config = match PackagesConfig::load(packages_path) {
        Ok(c) => c,
        Err(ConfigError::PackagesConfigNotFound(_)) => return Ok(DeclaredHooks::default()),
        Err(e) => return Err(e.into()),
    };

    Ok(DeclaredHooks(
        config
            .resolved_packages()
            .into_iter()
            .map(|p| (p.name.clone(), p))
            .collect(),
    ))
}

/// `packages_root` and the packages trees of every configured profile, which
/// share one bin directory.
fn packages_roots(packages_root: &Path) -> Vec<PathBuf> {
    let config = soar_config::config::get_config();
    let profiles = config
        .profile
        .keys()
        .filter_map(|name| config.get_packages_path(Some(name.clone())).ok());
    std::iter::once(packages_root.to_path_buf())
        .chain(profiles)
        .collect()
}

/// Whether soar may replace whatever stands at `link` in a bin directory.
///
/// Only a link soar owns, resolving into `packages_root` or the packages tree
/// of another profile, or a genuinely dangling link. Anything else belongs to someone else and is
/// left alone.
///
/// Targets are resolved before comparing: a raw target can smuggle `..`
/// past a lexical prefix check. Anything unresolvable stays put. A target
/// that exists but cannot be read is not dangling: `exists` hides every
/// metadata error, so only `NotFound` permits replacement.
fn replaceable_link(link: &Path, packages_root: &Path) -> bool {
    match fs::read_link(link) {
        Ok(target) => {
            match fs::metadata(link) {
                Ok(_) => {
                    let absolute = if target.is_absolute() {
                        target
                    } else {
                        link.parent().unwrap_or_else(|| Path::new(".")).join(target)
                    };
                    let Ok(resolved) = fs::canonicalize(&absolute) else {
                        return false;
                    };
                    packages_roots(packages_root)
                        .iter()
                        .filter_map(|root| fs::canonicalize(root).ok())
                        .any(|root| resolved.starts_with(root))
                }
                Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
                    debug!(path = %link.display(), target = %target.display(), "claiming a dangling link");
                    true
                }
                Err(_) => false,
            }
        }
        Err(_) => fs::metadata(link).is_err_and(|err| err.kind() == std::io::ErrorKind::NotFound),
    }
}

// Package locks are per package name, but several installs in the same
// process can publish one command before any of them records its result.
// Serialize only the slot edits, never downloads, hooks or database work.
type CommandChanges = HashMap<PathBuf, Vec<CommandChange>>;
static COMMAND_CHANGES: LazyLock<Mutex<CommandChanges>> = LazyLock::new(Mutex::default);

struct CommandChange {
    owner: Arc<()>,
    previous: Option<OsString>,
    replacement: Option<OsString>,
}

impl CommandChange {
    fn undo(self, link: &Path) {
        match fs::read_link(link) {
            Ok(current) if self.replacement.as_deref() == Some(current.as_os_str()) => {
                if let Err(e) = fs::remove_file(link) {
                    warn!("could not undo command {}: {e}", link.display());
                    return;
                }
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            // Another install or the user has taken this name.
            _ => return,
        }
        if let Some(previous) = self.previous
            && let Err(e) = unix::fs::symlink(previous, link)
            && e.kind() != std::io::ErrorKind::AlreadyExists
        {
            warn!("could not restore command {}: {e}", link.display());
        }
    }
}

/// Commands touched by one apply or update target. The active variant
/// flags cannot tell which links a mapping will displace.
#[derive(Default)]
pub(crate) struct PendingCommands {
    owner: Arc<()>,
    links: Vec<PathBuf>,
    recorded: bool,
}

impl PendingCommands {
    fn remember(
        &mut self,
        changes: &mut CommandChanges,
        link: &Path,
        previous: Option<OsString>,
        replacement: Option<OsString>,
    ) {
        let stack = changes.entry(link.to_owned()).or_default();
        if stack.last().is_some_and(|top| top.replacement != previous) {
            // A change outside this chain took precedence.
            stack.clear();
        }
        stack.push(CommandChange {
            owner: self.owner.clone(),
            previous,
            replacement,
        });
        self.links.push(link.to_owned());
    }

    pub(crate) fn keep(mut self) {
        self.recorded = true;
    }
}

impl Drop for PendingCommands {
    fn drop(&mut self) {
        let mut changes = COMMAND_CHANGES.lock().unwrap_or_else(|e| e.into_inner());
        for link in self.links.iter().rev() {
            let Some(stack) = changes.get_mut(link) else {
                continue;
            };
            let Some(index) = stack
                .iter()
                .rposition(|change| Arc::ptr_eq(&change.owner, &self.owner))
            else {
                continue;
            };
            let change = stack.remove(index);
            if self.recorded {
                // This publication supersedes every earlier owner.
                stack.drain(..index);
            } else if let Some(next) = stack.get_mut(index) {
                // A later publisher can still fail. It must restore our
                // predecessor, never our abandoned command.
                next.previous = change.previous;
            } else {
                change.undo(link);
            }
            if stack.is_empty() {
                changes.remove(link);
            }
        }
    }
}

/// Runs `f` while no install in this process can publish a command, so links
/// that `f` reads are still the ones it removes.
pub(crate) fn with_command_slots<R>(f: impl FnOnce() -> R) -> R {
    let _slots = COMMAND_CHANGES.lock().unwrap_or_else(|e| e.into_inner());
    f()
}

/// An install can retire a command while a different target temporarily
/// shadows it. Forget that destination in the undo chain, or unlink the
/// command if rollback just restored it. An alias of the package store
/// names the same owner; the last component may itself be a symlink.
pub(crate) fn retire_commands(bin: &Path, retired: &Path) {
    let (Some(store), Some(name)) = (retired.parent(), retired.file_name()) else {
        return;
    };
    let mut changes = COMMAND_CHANGES.lock().unwrap_or_else(|e| e.into_inner());
    let owner = fs::canonicalize(retired).unwrap_or_else(|_| retired.to_owned());
    let belongs = |target: &OsStr| {
        let target = bin.join(target);
        target.parent().is_some_and(|parent| {
            match fs::canonicalize(parent) {
                Ok(dir) => dir.starts_with(&owner),
                // After cleanup only the store itself is guaranteed to
                // remain. Compare that directory and the package basename,
                // allowing aliases but not a same-named foreign tree.
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                    parent.ancestors().any(|dir| {
                        dir.file_name() == Some(name)
                            && dir.parent().is_some_and(|root| is_same_path(root, store))
                            && parent.strip_prefix(dir).is_ok_and(|rest| {
                                rest.components().all(|c| matches!(c, Component::Normal(_)))
                            })
                    })
                }
                Err(_) => false,
            }
        })
    };
    for (link, stack) in changes.iter_mut() {
        if link.parent() == Some(bin) {
            for change in stack {
                if change.previous.as_deref().is_some_and(belongs) {
                    change.previous = None;
                }
            }
        }
    }
    for entry in fs::read_dir(bin).into_iter().flatten().flatten() {
        let link = entry.path();
        if let Ok(target) = fs::read_link(&link)
            && belongs(target.as_os_str())
            && let Err(e) = fs::remove_file(&link)
        {
            warn!("could not remove retired command {}: {e}", link.display());
        }
    }
}

/// Retain the original spelling of any managed link until the installation
/// is recorded. A later mapping can still fail.
fn publish_command(
    link: &Path,
    source: &Path,
    packages_root: &Path,
    pending: Option<&mut PendingCommands>,
    prepare: impl FnOnce() -> SoarResult<()>,
) -> SoarResult<bool> {
    let mut changes = COMMAND_CHANGES.lock().unwrap_or_else(|e| e.into_inner());
    let occupied = link.exists() || link.is_symlink();
    if occupied && !replaceable_link(link, packages_root) {
        warn!(path = %link.display(), "not linking a command over a file soar does not own");
        return Ok(false);
    }
    prepare()?;
    let previous = if occupied && pending.is_some() {
        Some(
            fs::read_link(link)
                .with_context(|| format!("reading command {}", link.display()))?
                .into_os_string(),
        )
    } else {
        None
    };
    if occupied {
        fs::remove_file(link).with_context(|| format!("removing command {}", link.display()))?;
    }
    let result = unix::fs::symlink(source, link);
    if let Some(pending) = pending {
        pending.remember(
            &mut changes,
            link,
            previous,
            result.is_ok().then(|| source.as_os_str().to_owned()),
        );
    } else if result.is_ok() {
        changes.remove(link);
    }
    result.with_context(|| {
        format!(
            "creating symlink {} -> {}",
            source.display(),
            link.display()
        )
    })?;
    Ok(true)
}

/// Creates the bin-directory symlinks declared by a package's `provides`.
///
/// Provides whose name or target is not a safe single path component are skipped
/// (see [`PackageProvide::is_safe`]) so untrusted metadata cannot escape
/// `install_dir`/`bin_dir` when building symlink paths. Returns the created
/// `(source, link)` pairs.
fn create_provide_symlinks(
    install_dir: &Path,
    bin_dir: &Path,
    provides: &[PackageProvide],
    mut pending: Option<&mut PendingCommands>,
) -> SoarResult<Vec<(PathBuf, PathBuf)>> {
    let mut symlinks = Vec::new();
    let mut processed_paths = HashSet::new();
    let packages_root = install_dir.parent().unwrap_or(install_dir);
    for provide in provides {
        if !provide.is_safe() {
            warn!(
                provide = provide.name,
                "skipping provide with unsafe path component"
            );
            continue;
        }
        let real_path = install_dir.join(provide.name.clone());
        // Linking a name the package does not hold, or one that is a link to
        // nothing, would leave a dead command and replace another package's
        // working one with it.
        if matches!(fs::metadata(&real_path), Err(e) if e.kind() == std::io::ErrorKind::NotFound) {
            warn!(
                provide = provide.name,
                "skipping provide that is not in the package"
            );
            continue;
        }

        for name in provide.bin_symlink_names() {
            let target_path = bin_dir.join(name);
            if !processed_paths.insert(target_path.clone()) {
                continue;
            }
            // An env wrapper on disk outranks the plain binary, here and on
            // every relink path that has no file list at hand.
            let wrapper = install_dir.join(".wrappers").join(name);
            let source_path = if wrapper.exists() {
                wrapper
            } else {
                real_path.clone()
            };
            if !publish_command(
                &target_path,
                &source_path,
                packages_root,
                pending.as_deref_mut(),
                || Ok(()),
            )? {
                continue;
            }
            symlinks.push((source_path, target_path));
        }
    }
    Ok(symlinks)
}

/// Link a package's man pages and completions where the system looks for them.
///
/// A destination already holding something soar did not put there is left
/// alone: a distro package or a hand-written completion outranks ours.
/// Linking is best effort, so a recorded install never fails here.
pub fn link_shared_files(
    install_dir: &Path,
    bin_dir: &Path,
    shells: &[String],
) -> Vec<(PathBuf, PathBuf)> {
    // A link pointing anywhere inside soar's own package tree is soar's,
    // including one left by an older version of this package: an install
    // directory carries its version, so the path never matches the new one.
    let packages_root = install_dir.parent().unwrap_or(install_dir);
    let mut linked = Vec::new();
    for (relative, destination, enabled) in shared_link_targets(bin_dir, shells) {
        if !enabled {
            continue;
        }
        let source_root = install_dir.join(relative);
        if !source_root.is_dir() {
            continue;
        }
        for source in walk_files(&source_root) {
            let Ok(rest) = source.strip_prefix(&source_root) else {
                continue;
            };
            let link = destination.join(rest);
            if let Some(parent) = link.parent()
                && fs::create_dir_all(parent).is_err()
            {
                continue;
            }
            match fs::read_link(&link) {
                // ours, from this package or an older version of it
                Ok(target) if target.starts_with(packages_root) => {
                    fs::remove_file(&link).ok();
                }
                Ok(_) | Err(_) if link.exists() || link.is_symlink() => {
                    debug!(path = %link.display(), "leaving a file soar does not own");
                    continue;
                }
                _ => {}
            }
            if unix::fs::symlink(&source, &link).is_ok() {
                linked.push((source, link));
            }
        }
    }
    linked
}

/// Every regular file under `dir`, recursively, skipping symlinks and the
/// bookkeeping entries soar writes alongside a package.
fn walk_files(dir: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let Ok(entries) = fs::read_dir(dir) else {
        return out;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_symlink() {
            continue;
        }
        if path.is_dir() {
            out.extend(walk_files(&path));
        } else if !entry.file_name().to_string_lossy().starts_with('.') {
            out.push(path);
        }
    }
    out
}

/// Removes the links in `bin_dir` that point into `install_dir` at nothing,
/// which an install in another layout, or one that replaced it, leaves.
pub(crate) fn remove_stale_links(bin_dir: &Path, install_dir: &Path) {
    clear_stale_commands(bin_dir, install_dir, None);
}

fn clear_stale_commands(
    bin_dir: &Path,
    install_dir: &Path,
    mut pending: Option<&mut PendingCommands>,
) {
    for entry in fs::read_dir(bin_dir).into_iter().flatten().flatten() {
        let link = entry.path();
        let mut changes = COMMAND_CHANGES.lock().unwrap_or_else(|e| e.into_inner());
        let Ok(to) = fs::read_link(&link) else {
            continue;
        };
        if !to.starts_with(install_dir) || link.exists() || fs::remove_file(&link).is_err() {
            continue;
        }
        if let Some(pending) = pending.as_deref_mut() {
            // The previous directory may only have been moved aside.
            pending.remember(&mut changes, &link, Some(to.into_os_string()), None);
        } else {
            changes.remove(&link);
        }
    }
}

/// Creates symlinks from installed package binaries to the bin directory.
#[allow(clippy::too_many_arguments)]
pub async fn mangle_package_symlinks(
    install_dir: &Path,
    bin_dir: &Path,
    provides: Option<&[PackageProvide]>,
    pkg_name: &str,
    version: &str,
    entrypoint: Option<&str>,
    binaries: Option<&[BinaryMapping]>,
    arch_map: Option<&HashMap<String, String>>,
    files: Option<&[PackageFile]>,
) -> SoarResult<Vec<(PathBuf, PathBuf)>> {
    link_commands(
        install_dir,
        bin_dir,
        provides,
        pkg_name,
        version,
        entrypoint,
        binaries,
        arch_map,
        files,
        None,
        false,
    )
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn link_commands(
    install_dir: &Path,
    bin_dir: &Path,
    provides: Option<&[PackageProvide]>,
    pkg_name: &str,
    version: &str,
    entrypoint: Option<&str>,
    binaries: Option<&[BinaryMapping]>,
    arch_map: Option<&HashMap<String, String>>,
    files: Option<&[PackageFile]>,
    mut pending: Option<&mut PendingCommands>,
    require_command: bool,
) -> SoarResult<Vec<(PathBuf, PathBuf)>> {
    let mut symlinks = Vec::new();
    let mut found = false;
    let no_command =
        || SoarError::Custom(format!("{pkg_name}: no executable found in the package"));
    // Bin links point into this tree, so its parent measures ownership.
    let packages_root = install_dir.parent().unwrap_or(install_dir);
    clear_stale_commands(bin_dir, install_dir, pending.as_deref_mut());

    // A package laid out by its file list keeps only what the list and its
    // extras placed, so its `bin/` holds exactly its commands, whether they
    // were listed one by one, as a whole directory, or as an extra.
    let laid_out = files.is_some_and(|f| !f.is_empty());
    // One without a list has its own `bin/` stand in, but only where nothing
    // else describes the package. Reading the directory otherwise publishes
    // every executable an archive happens to ship, which for a toolchain is
    // dozens of them.
    let described = entrypoint.is_some()
        || binaries.is_some_and(|b| !b.is_empty())
        || provides.is_some_and(|p| !p.is_empty());
    let listed = (laid_out || !described)
        .then(|| {
            // Read rather than walk: an alias is a symlink, which walking skips.
            let mut entries: Vec<String> = fs::read_dir(install_dir.join("bin"))
                .into_iter()
                .flatten()
                .flatten()
                .filter(|e| e.path().is_file())
                .map(|e| format!("bin/{}", e.file_name().to_string_lossy()))
                .collect();
            // The first command stands for the package in desktop
            // integration, so the list's own order comes first.
            let named: Vec<&String> = files
                .into_iter()
                .flatten()
                .flat_map(|f| std::iter::once(&f.to).chain(&f.alias))
                .collect();
            entries.sort_by_key(|entry| {
                let at = named.iter().position(|n| *n == entry);
                (at.unwrap_or(usize::MAX), entry.clone())
            });
            entries
        })
        .filter(|entries| laid_out || !entries.is_empty());
    if let Some(listed) = listed {
        for path in &listed {
            {
                let Some(name) = path.strip_prefix("bin/") else {
                    continue;
                };
                // `bin/..` holds no slash but still escapes the bin
                // directory, so a slash check is not enough.
                if !is_safe_component(name) {
                    warn!(entry = name, "skipping file list entry with unsafe name");
                    continue;
                }
                // An env wrapper on disk is the fact that this command needs
                // it, so relink paths without the file list stay covered.
                let wrapper = install_dir.join(".wrappers").join(name);
                let real_path = install_dir.join(path);
                let source_path = if wrapper.exists() {
                    wrapper
                } else {
                    real_path.clone()
                };
                if !source_path.is_file() {
                    continue;
                }
                found = true;
                let link_path = bin_dir.join(name);
                if !publish_command(
                    &link_path,
                    &source_path,
                    packages_root,
                    pending.as_deref_mut(),
                    || {
                        set_executable(&source_path, install_dir)?;
                        if source_path != real_path {
                            set_executable(&real_path, install_dir)?;
                        }
                        Ok(())
                    },
                )? {
                    continue;
                }
                symlinks.push((source_path, link_path));
            }
        }
        if require_command && !laid_out && !found {
            return Err(no_command());
        }
        return Ok(symlinks);
    }

    if let Some(bins) = binaries
        && !bins.is_empty()
    {
        // Walked once: the tree does not change while the mappings are
        // resolved against it.
        let present = walk_files(install_dir);
        let rel_of = |path: &PathBuf| {
            path.strip_prefix(install_dir)
                .unwrap_or(path)
                .to_string_lossy()
                .to_string()
        };
        let matching = |pat: &str| -> Vec<PathBuf> {
            present
                .iter()
                .filter(|p| fast_glob::glob_match(pat, rel_of(p)))
                .cloned()
                .collect()
        };
        // One name cannot stand for two files, so the first mapping to
        // claim it keeps it.
        let mut claimed: HashSet<PathBuf> = HashSet::new();
        for mapping in bins {
            let source_pattern = substitute_placeholders(&mapping.source, Some(version), arch_map);
            // Try the most specific reading of the pattern first. Falling
            // straight back to the file name would pick an arbitrary one
            // when an archive ships the same binary for several
            // architectures, each under its own directory.

            let mut source_paths = matching(&source_pattern);
            // An archive with a single top-level directory has it promoted
            // away, so the recorded path still carries a component the
            // installed tree no longer has.
            if source_paths.is_empty()
                && let Some((_, rest)) = source_pattern.split_once('/')
            {
                source_paths = matching(rest);
            }
            // Last resort: the artifact was rearranged and only the name
            // survives. Several files can answer to it, so `link_as` is
            // dropped below and each keeps its own name.
            if source_paths.is_empty() {
                source_paths = present
                    .iter()
                    .filter(|p| {
                        p.file_name()
                            .map(|n| {
                                fast_glob::glob_match(
                                    &source_pattern,
                                    n.to_string_lossy().to_string(),
                                )
                            })
                            .unwrap_or(false)
                    })
                    .cloned()
                    .collect();
            }

            if source_paths.is_empty() {
                return Err(SoarError::Custom(format!(
                    "Binary source '{}' not found in package",
                    source_pattern
                )));
            }

            let single_match = source_paths.len() == 1;
            for source_path in source_paths {
                let link_name = if single_match {
                    mapping.link_as.as_deref()
                } else {
                    None
                }
                .unwrap_or_else(|| {
                    source_path
                        .file_name()
                        .and_then(|n| n.to_str())
                        .unwrap_or(&mapping.source)
                });
                // `link_as` comes from package metadata; ungated it
                // escapes the bin directory.
                if !is_safe_component(link_name) {
                    warn!(
                        link_as = link_name,
                        source = %source_path.display(),
                        "skipping binary mapping with unsafe link name"
                    );
                    continue;
                }
                let link_path = bin_dir.join(link_name);
                if !claimed.insert(link_path.clone()) {
                    warn!(
                        link = %link_path.display(),
                        source = %source_path.display(),
                        "skipping a second source for the same command"
                    );
                    continue;
                }

                set_executable(&source_path, install_dir)?;

                if !publish_command(
                    &link_path,
                    &source_path,
                    packages_root,
                    pending.as_deref_mut(),
                    || Ok(()),
                )? {
                    continue;
                }
                symlinks.push((source_path, link_path));
            }
        }
        return Ok(symlinks);
    }

    let provides = provides.unwrap_or_default();
    found = provides
        .iter()
        .any(|p| p.is_safe() && install_dir.join(&p.name).is_file());
    symlinks.extend(create_provide_symlinks(
        install_dir,
        bin_dir,
        provides,
        pending.as_deref_mut(),
    )?);

    if provides.is_empty() {
        let soar_syms = install_dir.join("SOAR_SYMS");
        let (is_syms, binaries_dir) = if soar_syms.is_dir() {
            (true, soar_syms.as_path())
        } else {
            (false, install_dir)
        };

        if let Some(executable) =
            find_executable(install_dir, binaries_dir, is_syms, pkg_name, entrypoint)?
        {
            found = true;
            set_executable(&executable, install_dir)?;

            // Upstream refuses these too; this holds for direct callers.
            if !is_safe_component(pkg_name) {
                return Err(SoarError::Custom(format!(
                    "Refusing to link binary: package name is not a valid path component: {pkg_name}"
                )));
            }
            let symlink_name = bin_dir.join(pkg_name);
            if !publish_command(
                &symlink_name,
                &executable,
                packages_root,
                pending,
                || Ok(()),
            )? {
                return Ok(symlinks);
            }
            symlinks.push((executable, symlink_name));
        } else {
            warn!("{pkg_name}: no executable found to link into the bin directory");
        }
    }
    if require_command && !found {
        return Err(no_command());
    }
    Ok(symlinks)
}

/// Adds the executable bits to `path`, which must live under `dir`.
///
/// `path` may itself be a symlink: recipe aliases are relative links, and
/// an integrated file is the user's own. The chmod stays bound to open
/// descriptors: a symlinked directory on the way down is only descended
/// through when it resolves inside `dir`, and an alias resolving outside
/// is linked as-is with a warning. Anything else non-regular is refused.
fn set_executable(path: &Path, dir: &Path) -> SoarResult<()> {
    if !make_executable_contained(dir, path)? {
        // The target keeps its mode; the caller links it as-is.
        warn!(
            path = %path.display(),
            "leaving mode alone outside the package tree; make it executable yourself"
        );
    }
    Ok(())
}

fn find_executable(
    install_dir: &Path,
    binaries_dir: &Path,
    is_syms: bool,
    pkg_name: &str,
    entrypoint: Option<&str>,
) -> SoarResult<Option<PathBuf>> {
    if let Some(entry) = entrypoint {
        let entrypoint_path = install_dir.join(entry);
        if entrypoint_path.is_file() {
            return Ok(Some(entrypoint_path));
        }
        if binaries_dir != install_dir {
            let entrypoint_in_syms = binaries_dir.join(entry);
            if entrypoint_in_syms.is_file() {
                return Ok(Some(entrypoint_in_syms));
            }
        }
    }

    // A file named for the package is its command, script or not. A single
    // file installed from a path or URL is kept under that name. The ELF
    // checks below only pick a binary out of an archive.
    if is_safe_component(pkg_name) {
        let named = binaries_dir.join(pkg_name);
        if named.is_file() && (is_elf(&named) || is_script(&named)) {
            return Ok(Some(named));
        }
    }

    let files: Vec<PathBuf> = fs::read_dir(binaries_dir)
        .with_context(|| {
            format!(
                "reading directory {} for executable discovery",
                binaries_dir.display()
            )
        })?
        .filter_map(|e| e.ok())
        .map(|e| e.path())
        .filter(|p| p.is_file() && (is_syms || is_elf(p)))
        .collect();

    let pkg_name_lower = pkg_name.to_lowercase();

    if let Some(found) = find_matching_executable(&files, pkg_name, &pkg_name_lower) {
        return Ok(Some(found));
    }

    let fallback_dirs = ["bin", "usr/bin", "usr/local/bin"];
    for fallback in fallback_dirs {
        let fallback_path = install_dir.join(fallback);
        if fallback_path.is_dir() {
            let exact_path = fallback_path.join(pkg_name);
            if exact_path.is_file() && is_elf(&exact_path) {
                return Ok(Some(exact_path));
            }
            if let Ok(entries) = fs::read_dir(&fallback_path) {
                let fallback_files: Vec<PathBuf> = entries
                    .filter_map(|e| e.ok())
                    .map(|e| e.path())
                    .filter(|p| p.is_file() && is_elf(p))
                    .collect();
                if let Some(found) =
                    find_matching_executable(&fallback_files, pkg_name, &pkg_name_lower)
                {
                    return Ok(Some(found));
                }
            }
        }
    }

    let mut all_files = Vec::new();
    collect_executables_recursive(install_dir, &mut all_files);

    if let Some(found) = find_matching_executable(&all_files, pkg_name, &pkg_name_lower) {
        return Ok(Some(found));
    }

    Ok(all_files.into_iter().next())
}

/// Whether `path` starts with a `#!` interpreter line.
fn is_script(path: &Path) -> bool {
    read_file_signature(path, 2).is_ok_and(|magic| magic == b"#!")
}

fn collect_executables_recursive(dir: &Path, files: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.filter_map(|e| e.ok()) {
        let path = entry.path();
        if path.is_symlink() {
            continue;
        }
        if path.is_dir() {
            collect_executables_recursive(&path, files);
        } else if path.is_file() && is_elf(&path) {
            files.push(path);
        }
    }
}

fn find_matching_executable(
    files: &[PathBuf],
    pkg_name: &str,
    pkg_name_lower: &str,
) -> Option<PathBuf> {
    files
        .iter()
        .find(|p| {
            p.file_name()
                .and_then(|n| n.to_str())
                .map(|n| n == pkg_name)
                .unwrap_or(false)
        })
        .or_else(|| {
            files.iter().find(|p| {
                p.file_name()
                    .and_then(|n| n.to_str())
                    .map(|n| n.to_lowercase() == *pkg_name_lower)
                    .unwrap_or(false)
            })
        })
        .or_else(|| {
            files.iter().find(|p| {
                p.file_stem()
                    .and_then(|n| n.to_str())
                    .map(|n| n.to_lowercase() == *pkg_name_lower)
                    .unwrap_or(false)
            })
        })
        .cloned()
}

/// What identifies a package apart from its version: repository, name, id and
/// family. Two entries sharing this are two versions of one package.
pub type PackageKey = (String, String, Option<String>, Option<String>);

/// Group versions using the installed database's collation. Repository
/// names are exact, the other three identifiers use SQLite NOCASE.
pub(crate) fn installed_identity(pkg: &impl soar_package::PackageExt) -> PackageKey {
    (
        pkg.repo_name().to_owned(),
        pkg.pkg_name().to_ascii_lowercase(),
        pkg.pkg_id().map(str::to_ascii_lowercase),
        pkg.pkg_family().map(str::to_ascii_lowercase),
    )
}

/// Installed packages by repository and name, each with the family it was
/// installed under, so a package sharing a name is not mistaken for it.
pub type InstalledIndex = HashMap<(String, String), Vec<(Option<String>, bool)>>;

/// How many packages a repository offers under each name.
pub type NameCounts = HashMap<(String, String), usize>;

pub fn is_installed(
    map: &InstalledIndex,
    offered: &NameCounts,
    repo_name: &str,
    pkg_name: &str,
    pkg_family: Option<&str>,
) -> bool {
    let key = (repo_name.to_string(), pkg_name.to_string());
    let Some(rows) = map.get(&key) else {
        return false;
    };

    if rows
        .iter()
        .any(|(family, installed)| *installed && family.as_deref() == pkg_family)
    {
        return true;
    }

    // Metadata can drop or rename the family a package was installed under,
    // leaving nothing to match on. Where the repository offers the name once
    // and one package is held under it, there is nothing else either could
    // mean. Anything less certain is left unmatched rather than guessed.
    if offered.get(&key).copied().unwrap_or(0) != 1 {
        return false;
    }

    let mut held = rows.iter().filter(|(_, installed)| *installed);
    held.next().is_some() && held.next().is_none()
}

/// The installed packages a URL or local path refers to.
///
/// A package installed from a URL is named by that URL as readily as by the
/// name derived from it, and the URL is what the caller has. An update
/// replaces the recorded source with the one it fetched, so the URL a package
/// was installed from stops matching it; it still names the package it
/// produced, which is what the caller means by it.
pub fn installed_from_source(
    diesel_db: &DieselDatabase,
    source: &str,
) -> SoarResult<Vec<InstalledPackage>> {
    let installed: Vec<InstalledPackage> = diesel_db
        .with_conn(|conn| CoreRepository::find_by_download_url(conn, source))?
        .into_iter()
        .map(Into::into)
        .filter(|ip: &InstalledPackage| ip.is_installed)
        .collect();
    if !installed.is_empty() {
        return Ok(installed);
    }

    let Some((name, family)) = package_from_source(source) else {
        return Ok(Vec::new());
    };
    Ok(diesel_db
        .with_conn(|conn| {
            CoreRepository::list_filtered(
                conn,
                Some("local"),
                Some(&name),
                None,
                None,
                Some(true),
                None,
                None,
                Some(SortDirection::Asc),
            )
        })?
        .into_iter()
        .map(Into::into)
        .filter(|ip: &InstalledPackage| ip.pkg_family.as_deref() == family.as_deref())
        .collect())
}

/// The package name and family a URL or local path installs as.
fn package_from_source(source: &str) -> Option<(String, Option<String>)> {
    let package = if LocalPackage::is_local(source) {
        LocalPackage::from_path(source, None, None, None, None)
            .ok()?
            .to_package()
    } else {
        UrlPackage::from_remote(source, None, None, None, None)
            .ok()?
            .to_package()
    };
    Some((package.pkg_name, package.pkg_family))
}

#[cfg(test)]
#[path = "utils_tests.rs"]
mod tests;
