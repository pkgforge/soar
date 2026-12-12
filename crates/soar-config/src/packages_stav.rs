//! Declarative packages written in stav.
//!
//! The entry file, such as `packages.stav`, may include other files below its
//! directory, so a user lays them out however they like. Soar never rewrites
//! them: what it records about an install goes to the lock file beside the
//! entry, `packages.lock.stav`.

use std::{
    collections::{BTreeMap, HashMap},
    path::{Path, PathBuf},
};

use serde::Deserialize;
use soar_utils::{
    error::UtilsError,
    hash::hash_string,
    lock::FileLock,
    stav::{label, string},
};
use stav::{
    AttrPath, Diagnostics, Evaluated, Host, HostModule, HostValues, ImportRoot, Limits, RootSpec,
    Source, SymbolType, Value,
};
use tracing::info;

use crate::{
    error::{ConfigError, Result},
    packages::{PackageDefaults, PackageOptions, PackageSpec, PackagesConfig},
    utils::write_atomic,
};

/// The schema and helpers in scope in every packages file.
pub const PRELUDE: &str = include_str!("packages.prelude.stav");

const HOST_MODULE: &str = "soar/host";

const LOCK_PRELUDE: &str = "\
struct Locked {
  version:      Str
  url:          Option<Str>
  declared_url: Option<Str>
}

struct ByArch {
  x86_64:  Option<Locked>
  aarch64: Option<Locked>
  riscv64: Option<Locked>
}

struct Lock {
  locked: Map<Str, ByArch> = {} block lock
}
";

const LOCK_HEADER: &str = "\
# Written by soar. It records, for each architecture, the version installed
# for each package whose declaration names none, and is only used while that
# declaration's `url` stays as it was.
";

#[derive(Deserialize)]
struct Declared {
    defaults: Option<PackageDefaults>,
    packages: Vec<String>,
    package: BTreeMap<String, PackageOptions>,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
struct Locked {
    version: String,
    url: Option<String>,
    declared_url: Option<String>,
}

#[derive(Deserialize)]
struct Lock {
    locked: BTreeMap<String, BTreeMap<String, Option<Locked>>>,
}

/// What a lock file records, by package and then by architecture.
type Recorded = BTreeMap<String, BTreeMap<String, Locked>>;

const ARCH: &str = std::env::consts::ARCH;

/// Returns the lock file that belongs to the entry file `entry`.
pub fn lock_path(entry: &Path) -> PathBuf {
    entry.with_extension("lock.stav")
}

/// Reads the packages declared by the entry file `entry`, with what its lock
/// file records applied.
pub fn load(entry: &Path) -> Result<PackagesConfig> {
    let mut config = declared(entry)?;
    for (name, mut by_arch) in read_lock(&lock_path(entry))? {
        let Some(locked) = by_arch.remove(ARCH) else {
            continue;
        };
        if let Some(PackageSpec::Detailed(opts)) = config.packages.get_mut(&name)
            && opts.version.is_none()
            && opts.url == locked.declared_url
        {
            opts.version = Some(locked.version);
            if locked.url.is_some() {
                opts.url = locked.url;
            }
        }
    }
    Ok(config)
}

/// Records in the lock file of `entry` that `name` is installed at `version`,
/// downloaded from `url` when that changed.
///
/// A package whose declaration names its own version, or that has no options
/// at all, is left out: the user decides its version.
pub fn record(entry: &Path, name: &str, url: Option<&str>, version: Option<&str>) -> Result<()> {
    let config = declared(entry)?;
    let Some(PackageSpec::Detailed(opts)) = config.packages.get(name) else {
        info!(
            "Left '{name}' out of {}: it is declared without options",
            lock_path(entry).display()
        );
        return Ok(());
    };
    if opts.version.is_some() {
        info!(
            "Left '{name}' out of {}: its declaration names a version",
            lock_path(entry).display()
        );
        return Ok(());
    }

    let path = lock_path(entry);
    let canonical = entry.canonicalize()?.with_extension("lock.stav");
    let key = format!(
        "stav-lock-{}",
        &hash_string(&canonical.to_string_lossy())[..16]
    );
    let _held = FileLock::acquire(&key).map_err(UtilsError::from)?;
    let mut lock = read_lock(&path)?;
    let current = lock
        .get(name)
        .and_then(|by_arch| by_arch.get(ARCH))
        .filter(|l| l.declared_url == opts.url)
        .cloned();
    let Some(version) = version
        .map(str::to_owned)
        .or_else(|| current.as_ref().map(|l| l.version.clone()))
    else {
        return Ok(());
    };
    let url = url
        .map(str::to_owned)
        .or_else(|| current.and_then(|l| l.url));
    lock.entry(name.to_owned()).or_default().insert(
        ARCH.to_owned(),
        Locked {
            version,
            url,
            declared_url: opts.url.clone(),
        },
    );
    write_atomic(&path, &render_lock(&lock))?;
    info!("Recorded '{name}' in {}", path.display());
    Ok(())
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
        for (arch, locked) in by_arch {
            out.push_str(&format!("  {arch} {{\n"));
            out.push_str(&format!("    version = {}\n", string(&locked.version)));
            if let Some(url) = &locked.url {
                out.push_str(&format!("    url = {}\n", string(url)));
            }
            if let Some(url) = &locked.declared_url {
                out.push_str(&format!("    declared_url = {}\n", string(url)));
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
