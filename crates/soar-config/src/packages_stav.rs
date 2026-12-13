//! Declarative packages written in stav.
//!
//! The entry file, such as `soar.stav`, may include other files below its
//! directory, so a user lays them out however they like. Soar never rewrites
//! them: what it installs for each declared package goes to the lock file
//! beside the entry, such as `soar.lock.stav`, and later applies install
//! exactly that.

use std::{
    collections::{BTreeMap, HashMap},
    fs,
    io::Write,
    os::unix::fs::{MetadataExt, PermissionsExt, lchown},
    path::{Path, PathBuf},
};

use serde::Deserialize;
use soar_utils::{
    hash::hash_string,
    stav::{label, string},
};
use stav::{AttrPath, Evaluated, Host, ImportRoot, Limits, RootSpec, Source};
use tracing::{info, warn};

use crate::{
    config::is_system_mode,
    entry::{self, stav_error},
    error::{ConfigError, Result},
    packages::{
        Locked, PackageDefaults, PackageOptions, PackageSpec, PackagesConfig, ResolvedPackage,
    },
    recipe::Recipe,
    utils::write_atomic,
};

pub(crate) const LOCK_PRELUDE: &str = "\
struct Entry {
  version:  Str
  repo:     Option<Str>
  pkg_id:   Option<Str>
  family:   Option<Str>
  url:      Option<Str>
  bsum:     Option<Str>
  layout:   Option<Str>
  declared: Str
}

struct ByArch {
  x86_64:  Option<Entry>
  aarch64: Option<Entry>
  riscv64: Option<Entry>
}

struct Lock {
  locked: Map<Str, ByArch> = {} block lock
}
";

const LOCK_HEADER: &str = "\
# Written by soar. For each architecture, it records what was installed for
# each recipe and each package whose declaration names no version, and
# `soar apply` installs exactly that. `soar update` moves an entry forward. `declared` is a digest of
# where the declaration says to get the package, and changing that makes soar
# resolve the package again.
";

#[derive(Deserialize)]
struct Declared {
    defaults: Option<PackageDefaults>,
    packages: Vec<String>,
    package: BTreeMap<String, PackageOptions>,
    recipe: BTreeMap<String, Recipe>,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
struct Entry {
    version: String,
    repo: Option<String>,
    pkg_id: Option<String>,
    family: Option<String>,
    url: Option<String>,
    bsum: Option<String>,
    layout: Option<String>,
    declared: String,
}

impl Entry {
    fn new(locked: Locked, declared: String) -> Self {
        Self {
            version: locked.version,
            repo: locked.repo,
            pkg_id: locked.pkg_id,
            family: locked.family,
            url: locked.url,
            bsum: locked.bsum,
            layout: locked.layout,
            declared,
        }
    }

    fn locked(self) -> Locked {
        Locked {
            version: self.version,
            repo: self.repo,
            pkg_id: self.pkg_id,
            family: self.family,
            url: self.url,
            bsum: self.bsum,
            layout: self.layout,
        }
    }
}

#[derive(Deserialize)]
struct Lock {
    locked: BTreeMap<String, BTreeMap<String, Option<Entry>>>,
}

/// What a lock file records, by package and then by architecture.
type Recorded = BTreeMap<String, BTreeMap<String, Entry>>;

const ARCH: &str = std::env::consts::ARCH;

/// Returns the lock file that belongs to the entry file `entry`.
pub fn lock_path(entry: &Path) -> PathBuf {
    entry.with_extension("lock.stav")
}

/// The packages that the lock file `lock` records, on any architecture.
pub(crate) fn recorded(lock: &Path) -> Result<std::collections::HashSet<String>> {
    Ok(read_lock(lock)?
        .into_iter()
        .filter(|(_, by_arch)| !by_arch.is_empty())
        .map(|(name, _)| name)
        .collect())
}

/// Reads the packages declared by the entry file `entry`, with what its lock
/// file records for them.
pub fn load(entry: &Path) -> Result<PackagesConfig> {
    load_with_lock(entry, &lock_path(entry))
}

/// Reads the packages declared by `entry`, with what the lock file `lock`
/// records for them.
pub(crate) fn load_with_lock(entry: &Path, lock: &Path) -> Result<PackagesConfig> {
    let mut config = declared(entry)?;
    for (name, mut by_arch) in read_lock(lock)? {
        let Some(recorded) = by_arch.remove(ARCH) else {
            continue;
        };
        if let Some(spec) = config.packages.get(&name)
            && is_locked(spec)
            && recorded.declared == digest(spec)
        {
            config.locked.insert(name, recorded.locked());
        }
    }
    Ok(config)
}

/// Records in the lock file of `entry` what is installed for each package in
/// `records`, on this architecture.
///
/// A package whose declaration names its own version is left out, since the
/// user decides its version, unless a recipe declares it. Entries for packages
/// no longer declared that way are dropped.
///
/// `read` holds the declarations as soar read them before it installed
/// anything. A record is left out when its declaration changed since then, or
/// when another run changed its lock entry, so a slow run cannot undo a newer
/// one or tie a download to a declaration that did not ask for it.
pub fn record(entry: &Path, records: &[(String, Locked)], read: &[ResolvedPackage]) -> Result<()> {
    // The root pass of a system-wide apply and the user's own runs wait for
    // each other, and for an edit of the program.
    let _held = entry::lock(entry)?;
    let config = declared(entry)?;
    let path = lock_path(entry);
    let Some(rendered) = updated_lock(&config, &path, records, Some(read))? else {
        if path.exists() {
            keep_owner(entry, &path)?;
        }
        return Ok(());
    };
    // The file may be in place even when a later step of the write failed.
    let written = write_atomic(&path, &rendered);
    if path.exists() {
        keep_owner(entry, &path)?;
    }
    written?;
    info!("Updated {}", path.display());
    Ok(())
}

/// The text of the lock file at `path` with `records` added for what `config`
/// declares, and with the entries of packages it no longer locks dropped, or
/// `None` when the file stays as it is.
///
/// With `read`, a record is only added while its declaration and lock entry
/// are as `read` holds them, as [`record`] describes.
fn updated_lock(
    config: &PackagesConfig,
    path: &Path,
    records: &[(String, Locked)],
    read: Option<&[ResolvedPackage]>,
) -> Result<Option<String>> {
    let lockable = |name: &str| config.packages.get(name).filter(|s| is_locked(s));
    let mut lock = read_lock(path)?;
    for (name, locked) in records {
        let Some(spec) = lockable(name) else {
            continue;
        };
        let declared = digest(spec);
        let current = lock
            .get(name)
            .and_then(|by_arch| by_arch.get(ARCH))
            .filter(|entry| entry.declared == declared)
            .map(|entry| entry.clone().locked());
        let unchanged = read.is_none_or(|read| {
            read.iter().any(|pkg| {
                pkg.name == *name
                    && pkg.declared.as_deref() == Some(declared.as_str())
                    && pkg.locked == current
            })
        });
        if !unchanged {
            warn!("{name} changed while soar ran, so the lock file keeps what it records for it");
            continue;
        }
        lock.entry(name.clone())
            .or_default()
            .insert(ARCH.to_owned(), Entry::new(locked.clone(), declared));
    }
    for (name, by_arch) in &mut lock {
        if lockable(name).is_none() {
            by_arch.remove(ARCH);
        }
    }
    lock.retain(|_, by_arch| !by_arch.is_empty());

    let exists = path.try_exists()?;
    if lock.is_empty() && !exists {
        return Ok(None);
    }
    let rendered = render_lock(&lock);
    if exists && fs::read_to_string(path)? == rendered {
        return Ok(None);
    }
    Ok(Some(rendered))
}

/// A lock file written beside its place, to replace it once the program it
/// belongs to is in place.
pub(crate) struct StagedLock {
    file: tempfile::NamedTempFile,
    target: PathBuf,
    replace: bool,
    before: Option<String>,
}

/// Stages the lock file of the entry file `entry` with `records` added for
/// what the program whose entry file is `program` declares, or returns `None`
/// when the lock file stays as it is. The lock file is no more readable than
/// `mode` allows, since the records may hold private URLs.
///
/// A migration stages the lock file before it moves anything, so a lock file
/// that cannot be written stops it while the TOML files are still in place.
pub(crate) fn stage_lock(
    program: &Path,
    entry: &Path,
    records: &[(String, Locked)],
    mode: u32,
) -> Result<Option<StagedLock>> {
    let config = declared(program)?;
    let path = lock_path(entry);
    let Some(rendered) = updated_lock(&config, &path, records, None)? else {
        return Ok(None);
    };
    let replace = path.symlink_metadata().is_ok();
    let before = fs::read_to_string(&path).ok();
    let target = if path.is_symlink() {
        fs::canonicalize(&path)?
    } else {
        path
    };
    let dir = target
        .parent()
        .filter(|dir| !dir.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let mut file = tempfile::Builder::new()
        .prefix(".")
        .suffix(".tmp")
        .permissions(fs::Permissions::from_mode(0o666))
        .tempfile_in(dir)?;
    let existing = fs::metadata(&target).map_or(mode, |meta| meta.permissions().mode());
    file.as_file()
        .set_permissions(fs::Permissions::from_mode(existing & mode & 0o7777))?;
    file.write_all(rendered.as_bytes())?;
    file.as_file().sync_all()?;
    Ok(Some(StagedLock {
        file,
        target,
        replace,
        before,
    }))
}

impl StagedLock {
    /// Puts the lock file in place, with the owner of the entry file
    /// `entry`, unless something wrote it since it was staged.
    pub(crate) fn publish(self, entry: &Path) -> Result<()> {
        let held = fs::File::open(entry)?;
        held.lock()?;
        if fs::read_to_string(&self.target).ok() != self.before {
            return Err(ConfigError::Custom(format!(
                "{} changed meanwhile",
                self.target.display()
            )));
        }
        let dir = self
            .target
            .parent()
            .filter(|dir| !dir.as_os_str().is_empty())
            .unwrap_or(Path::new("."));
        let dir = fs::File::open(dir)?;
        if self.replace {
            self.file.persist(&self.target).map_err(|err| err.error)?;
        } else {
            self.file
                .persist_noclobber(&self.target)
                .map_err(|err| err.error)?;
        }
        if let Err(err) = dir.sync_all() {
            warn!(
                "syncing the directory of {}: {err}; the lock file is written but may not survive a crash",
                self.target.display()
            );
        }
        keep_owner(entry, &lock_path(entry))?;
        info!("Updated {}", self.target.display());
        Ok(())
    }
}

/// Gives the lock file the owner of the entry file when root wrote it, so the
/// root pass of a system-wide apply does not take a user's lock file away.
///
/// A symlinked lock file was written at its target, so the target is the file
/// that gets its owner back.
fn keep_owner(entry: &Path, lock: &Path) -> Result<()> {
    let owner = fs::metadata(entry)?;
    let file = fs::canonicalize(lock)?;
    let written = fs::symlink_metadata(&file)?;
    if written.uid() == 0 && (owner.uid(), owner.gid()) != (written.uid(), written.gid()) {
        lchown(&file, Some(owner.uid()), Some(owner.gid()))?;
    }
    Ok(())
}

/// Whether soar records what it installs for a declaration: one that leaves
/// the version to soar, or any recipe, whose lock also holds the download and
/// checksum of a version it names.
fn is_locked(spec: &PackageSpec) -> bool {
    match spec {
        PackageSpec::Simple(version) => version == "*",
        PackageSpec::Detailed(opts) => opts.version.as_deref().is_none_or(|v| v == "*"),
        PackageSpec::Recipe(_) => true,
    }
}

/// A digest of where a declaration says to get its package, so a lock entry
/// is only used while that stays as it was.
#[allow(deprecated)]
pub(crate) fn digest(spec: &PackageSpec) -> String {
    let opts = match spec {
        PackageSpec::Simple(_) => return hash_string("")[..16].to_owned(),
        PackageSpec::Recipe(recipe) => return recipe.digest(),
        PackageSpec::Detailed(opts) => opts,
    };
    let mut arch_map: Vec<_> = opts.arch_map.iter().flatten().collect();
    arch_map.sort();
    let fields = [
        ("url", opts.url.clone()),
        ("github", opts.github.clone()),
        ("gitlab", opts.gitlab.clone()),
        ("codeberg", opts.codeberg.clone()),
        ("gitea", opts.gitea.clone()),
        ("asset_pattern", opts.asset_pattern.clone()),
        ("tag_pattern", opts.tag_pattern.clone()),
        (
            "include_prerelease",
            opts.include_prerelease.map(|b| b.to_string()),
        ),
        ("version_command", opts.version_command.clone()),
        (
            "bsum",
            opts.bsum
                .as_ref()
                .map(|sum| sum.trim().to_ascii_lowercase()),
        ),
        ("repo", opts.repo.clone()),
        ("family", opts.family.clone()),
        ("pkg_id", opts.pkg_id.clone()),
        ("pkg_type", opts.pkg_type.clone()),
        (
            "arch_map",
            (!arch_map.is_empty()).then(|| format!("{arch_map:?}")),
        ),
    ];
    let text: String = fields
        .iter()
        .filter_map(|(key, value)| Some(format!("{key}={}\n", value.as_ref()?)))
        .collect();
    hash_string(&text)[..16].to_owned()
}

fn declared(entry: &Path) -> Result<PackagesConfig> {
    from_evaluated(&entry::evaluate(entry)?, entry)
}

/// The packages that the evaluated program `evaluated`, whose entry file is
/// `entry`, declares.
pub(crate) fn from_evaluated(evaluated: &Evaluated, entry: &Path) -> Result<PackagesConfig> {
    let declared: Declared = evaluated.get(&AttrPath::root()).map_err(stav_error)?;

    let mut packages: HashMap<String, PackageSpec> = declared
        .package
        .into_iter()
        .map(|(name, opts)| (name, PackageSpec::Detailed(Box::new(opts))))
        .collect();
    for word in declared.packages {
        let (name, version) = match word.split_once('@') {
            Some((name, version)) => (name.to_owned(), Some(version.to_owned())),
            None => (word, None),
        };
        let existing = match packages.get(&name) {
            Some(PackageSpec::Detailed(opts)) => opts.version.clone(),
            Some(PackageSpec::Simple(listed)) if listed != "*" => Some(listed.clone()),
            _ => None,
        };
        if let (Some(existing), Some(version)) = (&existing, &version)
            && existing != version
        {
            return Err(ConfigError::Custom(format!(
                "'{name}' is declared at two versions, {existing} and {version}"
            )));
        }
        let Some(version) = version else {
            packages
                .entry(name)
                .or_insert_with(|| PackageSpec::Simple("*".to_owned()));
            continue;
        };
        match packages.get_mut(&name) {
            Some(PackageSpec::Detailed(opts)) => opts.version = Some(version),
            _ => {
                packages.insert(name, PackageSpec::Simple(version));
            }
        }
    }

    for (name, recipe) in declared.recipe {
        if packages.contains_key(&name) {
            return Err(ConfigError::Custom(format!(
                "'{name}' is declared both as a package and as a recipe"
            )));
        }
        let recipe = recipe.declared(entry, &name);
        packages.insert(name, PackageSpec::Recipe(Box::new(recipe)));
    }

    Ok(PackagesConfig {
        defaults: declared.defaults,
        packages,
        locked: HashMap::new(),
    })
}

fn read_lock(path: &Path) -> Result<Recorded> {
    if !path.try_exists()? {
        return Ok(BTreeMap::new());
    }
    let mut host = Host::new(stav_caps::DiskLoader::default());
    host.prelude
        .push(Source::new("soar/packages-lock.stav", LOCK_PRELUDE));
    let dir = path.parent().unwrap_or(Path::new("."));
    let root = RootSpec::new("Lock", vec![path.to_path_buf()], vec![ImportRoot::new(dir)]);
    let lock: Lock = stav::check(&host, &root)
        .and_then(|checked| checked.eval(&Limits::default()))
        .and_then(|evaluated| evaluated.get(&AttrPath::root()))
        .map_err(stav_error)?;
    Ok(lock
        .locked
        .into_iter()
        .map(|(name, by_arch)| {
            let by_arch = by_arch
                .into_iter()
                .filter_map(|(arch, locked)| Some((arch, locked?)))
                .collect();
            (name, by_arch)
        })
        .collect())
}

/// Names the lock interface in the lock file of the program whose entry
/// file is `entry`, when a soar that did not name it wrote the file.
pub(crate) fn name_interface(entry: &Path) -> Result<()> {
    let path = lock_path(entry);
    let _held = entry::lock(entry)?;
    let text = match fs::read_to_string(&path) {
        Ok(text) => text,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(err) => return Err(err.into()),
    };
    if text.starts_with("#! host ") {
        return Ok(());
    }
    let (_, interface) = crate::interface::names(is_system_mode());
    write_atomic(&path, &format!("#! host {interface}\n{text}"))?;
    Ok(())
}

fn render_lock(lock: &Recorded) -> String {
    let (_, interface) = crate::interface::names(is_system_mode());
    let mut out = format!("#! host {interface}\n{LOCK_HEADER}");
    for (name, by_arch) in lock {
        out.push_str(&format!("\nlock {} {{\n", label(name)));
        for (arch, entry) in by_arch {
            out.push_str(&format!("  {arch} {{\n"));
            let fields = [
                ("version", Some(&entry.version)),
                ("repo", entry.repo.as_ref()),
                ("pkg_id", entry.pkg_id.as_ref()),
                ("family", entry.family.as_ref()),
                ("url", entry.url.as_ref()),
                ("bsum", entry.bsum.as_ref()),
                ("layout", entry.layout.as_ref()),
                ("declared", Some(&entry.declared)),
            ];
            for (key, value) in fields {
                if let Some(value) = value {
                    out.push_str(&format!("    {key:<8} = {}\n", string(value)));
                }
            }
            out.push_str("  }\n");
        }
        out.push_str("}\n");
    }
    out
}

#[cfg(test)]
#[path = "packages_stav_tests.rs"]
mod tests;
