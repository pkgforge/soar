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
    os::unix::fs::{MetadataExt, lchown},
    path::{Path, PathBuf},
};

use serde::Deserialize;
use soar_utils::{
    hash::hash_string,
    stav::{label, string},
};
use stav::{
    AttrPath, Diagnostics, Evaluated, Host, HostModule, HostValues, ImportRoot, Limits, RootSpec,
    Source, SymbolType, Value,
};
use tracing::{info, warn};

use crate::{
    error::{ConfigError, Result},
    packages::{
        Locked, PackageDefaults, PackageOptions, PackageSpec, PackagesConfig, ResolvedPackage,
    },
    utils::write_atomic,
};

/// The schema and helpers in scope in every packages file.
pub const PRELUDE: &str = include_str!("packages.prelude.stav");

const HOST_MODULE: &str = "soar/host";

const LOCK_PRELUDE: &str = "\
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
# each package whose declaration names no version, and `soar apply` installs
# exactly that. `soar update` moves an entry forward. `declared` is a digest of
# where the declaration says to get the package, and changing that makes soar
# resolve the package again.
";

#[derive(Deserialize)]
struct Declared {
    defaults: Option<PackageDefaults>,
    packages: Vec<String>,
    package: BTreeMap<String, PackageOptions>,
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

/// Reads the packages declared by the entry file `entry`, with what its lock
/// file records for them.
pub fn load(entry: &Path) -> Result<PackagesConfig> {
    let mut config = declared(entry)?;
    for (name, mut by_arch) in read_lock(&lock_path(entry))? {
        let Some(recorded) = by_arch.remove(ARCH) else {
            continue;
        };
        if let Some(spec) = config.packages.get(&name)
            && names_no_version(spec)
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
/// user decides its version. Entries for packages no longer declared that way
/// are dropped.
///
/// `read` holds the declarations as soar read them before it installed
/// anything. A record is left out when its declaration changed since then, or
/// when another run changed its lock entry, so a slow run cannot undo a newer
/// one or tie a download to a declaration that did not ask for it.
pub fn record(entry: &Path, records: &[(String, Locked)], read: &[ResolvedPackage]) -> Result<()> {
    let config = declared(entry)?;
    let lockable = |name: &str| config.packages.get(name).filter(|s| names_no_version(s));

    let path = lock_path(entry);
    // Held on the entry itself, so the root pass of a system-wide apply and
    // the user's own runs wait for each other.
    let held = fs::File::open(entry)?;
    held.lock()?;
    let mut lock = read_lock(&path)?;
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
        let unchanged = read.iter().any(|pkg| {
            pkg.name == *name
                && pkg.declared.as_deref() == Some(declared.as_str())
                && pkg.locked == current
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
        return Ok(());
    }
    let rendered = render_lock(&lock);
    if exists && fs::read_to_string(&path)? == rendered {
        return keep_owner(entry, &path);
    }
    // The file may be in place even when a later step of the write failed.
    let written = write_atomic(&path, &rendered);
    if path.exists() {
        keep_owner(entry, &path)?;
    }
    written?;
    info!("Updated {}", path.display());
    Ok(())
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

/// Whether a declaration leaves the version to soar.
fn names_no_version(spec: &PackageSpec) -> bool {
    match spec {
        PackageSpec::Simple(version) => version == "*",
        PackageSpec::Detailed(opts) => opts.version.as_deref().is_none_or(|v| v == "*"),
    }
}

/// A digest of where a declaration says to get its package, so a lock entry
/// is only used while that stays as it was.
#[allow(deprecated)]
pub(crate) fn digest(spec: &PackageSpec) -> String {
    let PackageSpec::Detailed(opts) = spec else {
        return hash_string("")[..16].to_owned();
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
    let evaluated = evaluate(entry).map_err(stav_error)?;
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

    Ok(PackagesConfig {
        defaults: declared.defaults,
        packages,
        locked: HashMap::new(),
    })
}

fn evaluate(entry: &Path) -> std::result::Result<Evaluated, Diagnostics> {
    let dir = entry.parent().unwrap_or(Path::new("."));
    let mut root = RootSpec::new(
        "Packages",
        vec![entry.to_path_buf()],
        vec![ImportRoot::new(dir)],
    );
    root.unique_attributes = true;
    let arch = Value::Variant {
        ty: "Arch".to_owned(),
        name: std::env::consts::ARCH.to_owned(),
        fields: None,
    };
    let values = HostValues::new().with(HOST_MODULE, "arch", arch);
    stav::check(&host(), &root)?.eval_with(&Limits::default(), &values)
}

fn host() -> Host {
    let mut host = Host::new(stav_caps::DiskLoader::default());
    host.prelude
        .push(Source::new("soar/packages.stav", PRELUDE));
    host.implicit_parts.push(Source::new(
        "soar/host.stav",
        format!("import \"{HOST_MODULE}\" as host\n\narch = host.arch\n"),
    ));
    host.host_modules.push(HostModule {
        path: HOST_MODULE.to_owned(),
        source: "## The architecture soar runs on.\nlet arch: Arch = x86_64\n".to_owned(),
    });
    host.symbols = vec![SymbolType {
        name: "Pkg".to_owned(),
        words: true,
        strings: true,
        constructor: "pkg".to_owned(),
        complete: false,
        parse: package_word,
        values: Vec::new(),
        values_from: None,
    }];
    host
}

/// Accepts a package name, optionally followed by `@` and a version.
fn package_word(text: &str) -> std::result::Result<String, String> {
    let (name, version) = match text.split_once('@') {
        Some((name, version)) => (name, Some(version)),
        None => (text, None),
    };
    let mut chars = name.chars();
    let name_ok = chars.next().is_some_and(|c| c.is_ascii_alphanumeric())
        && chars.all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '+' | '-'));
    if !name_ok {
        return Err(format!("`{text}` is not a package name"));
    }
    if version.is_some_and(|v| v.is_empty() || v == "*") {
        return Err(format!(
            "`{text}` has no version after `@`; leave the `@` out for the latest"
        ));
    }
    Ok(text.to_owned())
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

fn render_lock(lock: &Recorded) -> String {
    let mut out = LOCK_HEADER.to_owned();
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

fn stav_error(diagnostics: Diagnostics) -> ConfigError {
    ConfigError::Stav(diagnostics.to_string())
}

#[cfg(test)]
#[path = "packages_stav_tests.rs"]
mod tests;
