//! The entry file, `soar.stav`.
//!
//! One stav program holds soar's settings and the packages it keeps
//! installed. The entry file may include other files below its directory, so
//! a user lays them out however they like. `config.toml` and `packages.toml`
//! still work beside it, but they are deprecated.

use std::{
    borrow::Cow,
    collections::{HashMap, HashSet},
    fs,
    io::Write,
    path::{Path, PathBuf},
    sync::{LazyLock, Mutex},
};

use soar_utils::{
    path::{resolve_path_exact_with, xdg_config_home},
    stav::{label, string},
};
use stav::{
    AttrPath, Checked, Diagnostics, Evaluated, Host, HostModule, HostValues, ImportRoot, Limits,
    LoadError, Loader, Priority, RelPath, RootSpec, Source, SymbolType, TokenKind, Value,
};
use stav_caps::DiskLoader;
use tracing::{info, warn};

use crate::{
    config::{CONFIG_PATH, is_system_mode, mode_env_name, path_env, resolve_mode_path},
    error::{ConfigError, Result},
};

/// The schema and helpers in scope in every file of the program.
pub const PRELUDE: &str = include_str!("soar.prelude.stav");

/// The name of the entry file.
pub const FILE_NAME: &str = "soar.stav";

const HOST_MODULE: &str = "soar/host";

const SETTINGS: &[&str] = &["settings", "profile", "repository"];
const PACKAGES: &[&str] = &["defaults", "packages", "package", "recipe"];

/// Where soar reads its settings from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SettingsFile {
    /// A stav entry file.
    Stav(PathBuf),
    /// A deprecated `config.toml`.
    Toml(PathBuf),
    /// No file, so every setting has its default. The path is where the
    /// entry file would be.
    Default(PathBuf),
}

impl SettingsFile {
    /// The file the settings come from, or would come from.
    pub fn path(&self) -> &Path {
        match self {
            Self::Stav(path) | Self::Toml(path) | Self::Default(path) => path,
        }
    }
}

/// The entry file that `soar defconfig` writes.
pub const TEMPLATE: &str = r#"# Soar's settings and the packages it keeps installed, written in stav.
# `soar apply` installs the packages, and `soar apply --prune` also removes
# the packages that are not declared.
#
# Split this file however you like: `include "./dev.stav"` adds what that file
# declares. Soar records what it installs in soar.lock.stav.

# Each setting shows its default. Remove the `#` from a line to change it.
#
# settings {
#   profile          = "default"
#   parallel         = 4
#   connections      = 8
#   ghcr_connections = 8
#   search_limit     = 20
#   sync_interval    = "3h"
#
#   paths {
#     bin = "~/.local/share/soar/bin"
#   }
#
#   display {
#     progress = modern
#     icons    = true
#     spinners = true
#   }
#
#   forge_tokens {
#     "git.example.com" = "GITEA_TOKEN"
#   }
# }

# The `default` profile installs into soar's data directory. Other profiles
# install where their `root` says.
#
# profile work {
#   root = "~/work/soar"
# }

# `soarpkgs` is built in. Other repositories need a `url`.
#
# repository example {
#   url    = "https://example.com/metadata.sdb.zstd"
#   pubkey = "RWQ..."
# }

# Options every package starts from, such as the profile it installs into.
#
# defaults {
#   profile = "work"
# }

# Packages that need no options, as `name` or `name@version`.
packages = []

# A package with options. `arch` is the architecture soar runs on.
#
# package gh {
#   github        = "cli/cli"
#   asset_pattern = "gh_*_linux_#{goarch(self.arch)}.tar.gz"
# }

# A package that no repository has, from its releases. Put
# `import "soar/host" as host` at the top of the file for `host.arch`.
#
# recipe zellij {
#   update = github(repo = "zellij-org/zellij")
#
#   artifact main {
#     arch    = host.arch
#     asset   = "zellij-#{self.arch}-unknown-linux-musl.tar.gz"
#     install = { "zellij" = "bin/zellij" }
#   }
# }
"#;

/// Writes the template to `path`, with the built-in repositories in `off`
/// turned off.
///
/// It refuses when `path` exists, or when a deprecated TOML file that soar
/// reads, or would read without an override, would conflict with it.
pub fn generate(path: &Path, off: &[&str]) -> Result<()> {
    let mut beside = legacy_settings(path)
        .into_iter()
        .chain([legacy_packages(path)]);
    let legacy = match (settings_file()?, packages_file()?) {
        (SettingsFile::Toml(toml), _) => Some(toml),
        (_, packages) if !is_stav(&packages) && packages.try_exists()? => Some(packages),
        _ => beside.find(|file| file.try_exists().unwrap_or(true)),
    };
    if let Some(legacy) = legacy {
        return Err(ConfigError::Custom(format!(
            "soar reads {}. Run `soar config --migrate` to move it into {}",
            legacy.display(),
            path.display()
        )));
    }
    let mut text = TEMPLATE.to_owned();
    for name in off {
        text.push_str(&format!(
            "\nrepository {} {{\n  enabled = false\n}}\n",
            label(name)
        ));
    }
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let mut file = match fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
    {
        Err(err) if err.kind() == std::io::ErrorKind::AlreadyExists => {
            return Err(ConfigError::ConfigAlreadyExists(path.display().to_string()));
        }
        file => file?,
    };
    file.write_all(text.as_bytes())?;
    info!("Wrote {}", path.display());
    let system_mode = is_system_mode();
    if let Err(err) = crate::interface::name_in(path, system_mode)
        .and_then(|()| crate::interface::ensure(system_mode))
    {
        warn!(
            "Could not set up soar's stav interface for {}: {err}",
            path.display()
        );
    }
    Ok(())
}

/// Whether `path` is a stav file rather than a TOML one.
pub fn is_stav(path: &Path) -> bool {
    path.extension().is_some_and(|ext| ext == "stav")
}

/// Selects the settings file at startup. A command-line path takes
/// precedence over the environment. Store the result as a literal path:
/// an expanded directory name can itself contain dollar signs.
///
/// Call this after choosing the mode and before loading the global
/// configuration to expand the selected file override.
pub fn select_settings_file(argument: Option<&str>) -> Result<()> {
    let mode = is_system_mode();
    let selected = match argument {
        Some(path) => resolve_mode_path(path, mode)?,
        None => file_override("CONFIG", mode)?.unwrap_or_else(|| default_dir(mode).join(FILE_NAME)),
    };
    *CONFIG_PATH.write().unwrap() = selected;
    Ok(())
}

pub(crate) fn file_override(suffix: &str, system_mode: bool) -> Result<Option<PathBuf>> {
    path_env(suffix, system_mode)
        .map(|path| resolve_filename(&path, system_mode))
        .transpose()
}

pub(crate) fn resolve_filename(path: &str, system_mode: bool) -> Result<PathBuf> {
    Ok(resolve_path_exact_with(path, |var| {
        mode_env_name(var, system_mode)
    })?)
}

/// The entry file: the configured path when it is a stav file, or else
/// `soar.stav` beside it.
pub fn path() -> PathBuf {
    entry_for(&CONFIG_PATH.read().unwrap(), is_system_mode())
}

/// The entry file for the configured settings path `configured`: that path
/// when it names a stav file, and otherwise `soar.stav` where soar looks for
/// it by default. A custom TOML settings file never moves the packages.
fn entry_for(configured: &Path, system_mode: bool) -> PathBuf {
    if is_stav(configured) {
        configured.to_path_buf()
    } else {
        default_dir(system_mode).join(FILE_NAME)
    }
}

/// The directory soar reads its files from when nothing names them.
pub(crate) fn default_dir(system_mode: bool) -> PathBuf {
    if system_mode {
        PathBuf::from("/etc/soar")
    } else {
        xdg_config_home().join("soar")
    }
}

/// The `config.toml` that soar reads beside the entry file `entry`, which it
/// does only beside a `soar.stav`.
pub(crate) fn legacy_settings(entry: &Path) -> Option<PathBuf> {
    entry
        .file_name()
        .is_some_and(|name| name == FILE_NAME)
        .then(|| entry.with_file_name("config.toml"))
}

/// The `packages.toml` that soar reads beside the entry file `entry`, unless
/// the packages environment variable names another file.
pub(crate) fn legacy_packages(entry: &Path) -> PathBuf {
    entry.with_file_name("packages.toml")
}

/// Finds where the settings come from.
///
/// A configured TOML path is read as TOML. Otherwise a `config.toml` beside
/// `soar.stav` is still read, unless `soar.stav` declares settings too, which
/// is an error.
pub fn settings_file() -> Result<SettingsFile> {
    let configured = CONFIG_PATH.read().unwrap().clone();
    if !is_stav(&configured) {
        return Ok(if configured.try_exists()? {
            SettingsFile::Toml(configured)
        } else {
            SettingsFile::Default(configured)
        });
    }
    let entry_exists = configured.try_exists()?;
    if let Some(legacy) = legacy_settings(&configured)
        && legacy.try_exists()?
    {
        if entry_exists && declares(&evaluate(&configured)?, SETTINGS) {
            return Err(ConfigError::BothConfigs {
                toml: legacy.display().to_string(),
                stav: configured.display().to_string(),
                what: "settings",
                hint: "Keep the settings in one of them: remove config.toml, or the settings in \
                       soar.stav",
            });
        }
        return Ok(SettingsFile::Toml(legacy));
    }
    Ok(if entry_exists {
        SettingsFile::Stav(configured)
    } else {
        SettingsFile::Default(configured)
    })
}

/// Finds the file that declares packages.
///
/// The packages environment variable names it, or else it is the entry file.
/// A `packages.toml` where soar always looked for one is still read, unless
/// the entry file declares packages too, which is an error.
pub fn packages_file() -> Result<PathBuf> {
    let mode = is_system_mode();
    if let Some(path) = file_override("PACKAGES_CONFIG", mode)? {
        return Ok(path);
    }
    packages_file_for(&CONFIG_PATH.read().unwrap(), mode)
}

/// The file that declares the packages of the system tree, whatever `-c`
/// names, or `None` when the machine declares none.
///
/// A file that an environment variable names, or that a symlink points at,
/// must exist, since the machine then means to declare packages.
pub fn machine_packages_file() -> Result<Option<PathBuf>> {
    let (file, explicit) = if let Some(path) = file_override("PACKAGES_CONFIG", true)? {
        (path, true)
    } else {
        let configured = file_override("CONFIG", true)?;
        let explicit = configured.is_some();
        let path = configured.unwrap_or_else(|| default_dir(true).join(FILE_NAME));
        (packages_file_for(&path, true)?, explicit)
    };
    if file.try_exists()? {
        return Ok(Some(file));
    }
    if explicit || file.symlink_metadata().is_ok() {
        return Err(ConfigError::Custom(format!(
            "the machine declares its packages in {}, which does not exist",
            file.display()
        )));
    }
    Ok(None)
}

fn packages_file_for(configured: &Path, system_mode: bool) -> Result<PathBuf> {
    let entry = entry_for(configured, system_mode);
    let legacy = legacy_packages(&entry);
    if !legacy.try_exists()? {
        return Ok(entry);
    }
    if entry.try_exists()? && declares(&evaluate(&entry)?, PACKAGES) {
        return Err(ConfigError::BothConfigs {
            toml: legacy.display().to_string(),
            stav: entry.display().to_string(),
            what: "packages",
            hint: "Keep the packages in one of them, or name the file to use with --packages",
        });
    }
    Ok(legacy)
}

/// Warns, once for each file, that a TOML file is deprecated.
pub(crate) fn warn_deprecated(file: &Path) {
    static WARNED: LazyLock<Mutex<HashSet<PathBuf>>> = LazyLock::new(Default::default);
    if WARNED.lock().unwrap().insert(file.to_path_buf()) {
        warn!(
            "{} is deprecated, and a future release stops reading it. Run `soar config \
             --migrate` to move it into {FILE_NAME}",
            file.display()
        );
    }
}

/// Whether the program whose entry file is `entry` sets any settings.
pub(crate) fn declares_settings(entry: &Path) -> Result<bool> {
    Ok(declares(&evaluate(entry)?, SETTINGS))
}

/// Whether `text` can be written as a bare word in a `packages` list.
/// Whether `text` can stand unquoted in a `packages` list: a package name
/// that stav reads as one bare word, so not a keyword such as `true`.
pub(crate) fn is_package_word(text: &str) -> bool {
    let tokens = stav::lex(text).tokens;
    package_word(text).is_ok()
        && matches!(
            tokens.as_slice(),
            [word, eof] if matches!(word.kind, TokenKind::Ident | TokenKind::SymWord)
                && word.text(text) == text
                && eof.kind == TokenKind::Eof
        )
}

/// Locks the directory of the entry file `entry` against other soar
/// processes that write the program or its lock file, until the returned
/// file is dropped.
///
/// The directory is locked rather than the entry, since an edit replaces the
/// entry with a new file, which a second process would lock separately.
pub fn lock(entry: &Path) -> Result<fs::File> {
    let dir = match entry.parent() {
        Some(dir) if !dir.as_os_str().is_empty() => dir,
        _ => Path::new("."),
    };
    fs::create_dir_all(dir)?;
    let held = fs::File::open(dir)?;
    held.lock()?;
    Ok(held)
}

/// Whether the program sets any of `fields` itself, rather than leaving them
/// at their declared defaults.
fn declares(evaluated: &Evaluated, fields: &[&str]) -> bool {
    fields.iter().any(|field| {
        evaluated
            .priority(&AttrPath::new([*field]))
            .is_some_and(|priority| priority != Priority::Declared)
    })
}

/// Type checks and evaluates the program whose entry file is `entry`.
pub(crate) fn evaluate(entry: &Path) -> Result<Evaluated> {
    evaluate_with(entry, HashMap::new())
        .map(|(_, evaluated)| evaluated)
        .map_err(stav_error)
}

/// Type checks and evaluates the program whose entry file is `entry`, reading
/// the files in `edited` from there rather than from disk.
pub(crate) fn evaluate_with(
    entry: &Path,
    edited: HashMap<PathBuf, String>,
) -> std::result::Result<(Checked, Evaluated), Diagnostics> {
    run(entry, &host(edited))
}

/// Evaluates the program whose entry file is `entry` with the recipe `name`
/// at `version`, unless the recipe names its own.
pub(crate) fn evaluate_recipe_at(entry: &Path, name: &str, version: &str) -> Result<Evaluated> {
    let mut host = host(HashMap::new());
    host.implicit_parts.push(Source::new(
        "soar/version.stav",
        format!(
            "recipe.{}.version = default({})\n",
            label(name),
            string(version)
        ),
    ));
    run(entry, &host)
        .map(|(_, evaluated)| evaluated)
        .map_err(stav_error)
}

fn run(entry: &Path, host: &Host) -> std::result::Result<(Checked, Evaluated), Diagnostics> {
    let dir = entry.parent().unwrap_or(Path::new("."));
    let mut root = RootSpec::new(
        "Soar",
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
    let checked = stav::check(host, &root)?;
    let evaluated = checked.eval_with(&Limits::default(), &values)?;
    Ok((checked, evaluated))
}

/// Reads files from disk, except those it holds edited text for.
struct EditedLoader {
    disk: DiskLoader,
    edited: HashMap<PathBuf, String>,
}

impl Loader for EditedLoader {
    fn std_module(&self, name: &str) -> Option<Cow<'static, str>> {
        self.disk.std_module(name)
    }

    fn read(&self, root: &ImportRoot, rel: &RelPath) -> std::result::Result<String, LoadError> {
        match self.edited.get(&root.path().join(rel.as_str())) {
            Some(text) => Ok(text.clone()),
            None => self.disk.read(root, rel),
        }
    }

    fn list(
        &self,
        root: &ImportRoot,
        dir: Option<&RelPath>,
    ) -> std::result::Result<Vec<String>, LoadError> {
        self.disk.list(root, dir)
    }
}

pub(crate) fn host(edited: HashMap<PathBuf, String>) -> Host {
    let mut host = Host::new(EditedLoader {
        disk: DiskLoader::default(),
        edited,
    });
    host.prelude
        .push(Source::new("soar/types.stav", soar_recipe::TYPES));
    host.prelude.push(Source::new("soar/soar.stav", PRELUDE));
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
pub(crate) fn package_word(text: &str) -> std::result::Result<String, String> {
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

pub(crate) fn stav_error(diagnostics: Diagnostics) -> ConfigError {
    ConfigError::Stav(diagnostics.to_string())
}

#[cfg(test)]
#[path = "entry_tests.rs"]
mod tests;
