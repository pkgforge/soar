//! The stav host interfaces that let editors and `stav check` check soar's
//! files.
//!
//! soar writes them itself into the directory where stav looks for an
//! installed interface, so they match the soar that runs. A `stav.host`
//! beside the default `soar.stav` names the interface for every file of the
//! program, and the lock file names its own in a directive.

use std::{
    collections::{BTreeSet, HashMap},
    fs,
    io::{Read as _, Seek as _, SeekFrom, Write as _},
    os::unix::fs::PermissionsExt as _,
    path::{Path, PathBuf},
};

use soar_utils::{hash::hash_string, path::xdg_data_home};
use stav::{Host, RootSpec, Source};

use crate::{
    entry::{self, FILE_NAME},
    error::{ConfigError, Result},
    packages_stav,
};

/// The file that names the interface of every stav file in its directory.
const HOST_FILE: &str = "stav.host";

/// The most bytes an interface takes. stav refuses an installed interface
/// over 4 MiB, which would cost editors the whole schema, not only the
/// completions.
const MAX_SIZE: usize = 3 * 1024 * 1024;

/// The names of the interfaces of the program and of the lock file.
///
/// The system's have names of their own: stav looks in the user's data
/// directory first, where the user's interfaces would otherwise win.
pub fn names(system_mode: bool) -> (&'static str, &'static str) {
    if system_mode {
        ("soar/system", "soar/system-lock")
    } else {
        ("soar", "soar/lock")
    }
}

/// Where stav finds the interfaces that soar installs: the user's data
/// directory, or for the system, a directory that stav searches for every
/// user.
pub fn dir(system_mode: bool) -> PathBuf {
    let data = if system_mode {
        PathBuf::from("/usr/local/share")
    } else {
        xdg_data_home()
    };
    data.join("stav/hosts")
}

/// Writes the interfaces again unless the ones in place were written for the
/// same schema and the same repositories.
///
/// `repositories` names each enabled repository with the etag of its
/// metadata. The program interface ends with a digest of what it was written
/// for, and is written after the lock interface, so a failure is retried the
/// next time. Configurations that share the interfaces, such as two
/// databases, each see what the others wrote. `packages` gives the completion
/// values, the names and `name@version` of the packages in the repositories.
pub fn refresh(
    system_mode: bool,
    repositories: &[(String, Option<String>)],
    packages: impl FnOnce() -> Result<Vec<String>>,
) -> Result<()> {
    let dir = dir(system_mode);
    let (program_name, lock_name) = names(system_mode);
    let mut key = program(Vec::new())?;
    key.push_str(&lock()?);
    key.push_str(&dir.to_string_lossy());
    for (name, etag) in repositories {
        key.push_str(&format!("\n{name} {}", etag.as_deref().unwrap_or("-")));
    }
    let stamp = format!("\n# Written by soar for {}\n", hash_string(&key));
    if path_of(&dir, lock_name).is_file() && ends_with(&path_of(&dir, program_name), &stamp) {
        return Ok(());
    }
    write(system_mode, packages()?, &stamp)
}

/// Whether the file at `path` ends with `tail`.
fn ends_with(path: &Path, tail: &str) -> bool {
    let Ok(mut file) = fs::File::open(path) else {
        return false;
    };
    let mut end = vec![0; tail.len()];
    file.seek(SeekFrom::End(-(tail.len() as i64))).is_ok()
        && file.read_exact(&mut end).is_ok()
        && end == tail.as_bytes()
}

/// Writes the interfaces without completions, unless they are in place, for
/// a program that soar just wrote before it synced any metadata.
pub fn ensure(system_mode: bool) -> Result<()> {
    let (program_name, lock_name) = names(system_mode);
    let dir = dir(system_mode);
    if path_of(&dir, program_name).is_file() && path_of(&dir, lock_name).is_file() {
        return Ok(());
    }
    write(system_mode, Vec::new(), "")
}

/// Writes a `stav.host` beside the entry file `entry`, unless one is there,
/// so editors check the program with soar's interface, and names the lock
/// interface in a lock file an older soar wrote.
///
/// Only the default entry gets one, since a `stav.host` covers its whole
/// directory and every directory below.
pub fn name_in(entry: &Path, system_mode: bool) -> Result<()> {
    let default = entry::default_dir(system_mode).join(FILE_NAME);
    if std::path::absolute(entry)? != std::path::absolute(default)? {
        return Ok(());
    }
    let path = entry.with_file_name(HOST_FILE);
    if path.symlink_metadata().is_err() {
        let (program_name, _) = names(system_mode);
        crate::utils::write_atomic(&path, &format!("host = \"{program_name}\"\n"))?;
    }
    packages_stav::name_interface(entry)
}

fn path_of(dir: &Path, name: &str) -> PathBuf {
    dir.join(format!("{name}.stav"))
}

/// Writes both interfaces, the program's last and ending with `stamp`.
fn write(system_mode: bool, packages: Vec<String>, stamp: &str) -> Result<()> {
    let dir = dir(system_mode);
    let (program_name, lock_name) = names(system_mode);
    publish(&path_of(&dir, lock_name), &lock()?)?;
    publish(&path_of(&dir, program_name), &(program(packages)? + stamp))
}

/// Replaces the file at `path` with `text`, readable by every user. A
/// symlink at `path` is replaced rather than followed, since these files are
/// soar's to write and the file it points at is not.
fn publish(path: &Path, text: &str) -> Result<()> {
    let dir = path.parent().unwrap_or(Path::new("."));
    let missing: Vec<&Path> = dir.ancestors().take_while(|dir| !dir.exists()).collect();
    fs::create_dir_all(dir)?;
    for created in missing {
        fs::set_permissions(created, fs::Permissions::from_mode(0o755))?;
    }
    let mut file = tempfile::Builder::new()
        .prefix(".")
        .suffix(".tmp")
        .tempfile_in(dir)?;
    file.as_file()
        .set_permissions(fs::Permissions::from_mode(0o644))?;
    file.write_all(text.as_bytes())?;
    file.as_file().sync_all()?;
    file.persist(path).map_err(|err| err.error)?;
    Ok(())
}

/// The interface of the program, with as many of `packages` as completion
/// values of `Pkg` as fit: all of them, else the names alone, else none.
fn program(packages: Vec<String>) -> Result<String> {
    let values: BTreeSet<String> = packages
        .into_iter()
        .filter(|value| !value.contains(char::is_whitespace) && entry::package_word(value).is_ok())
        .collect();
    let names: BTreeSet<String> = values
        .iter()
        .filter(|value| !value.contains('@'))
        .cloned()
        .collect();
    // stav refuses to write an interface over its own limit, so a failed
    // attempt is one that did not fit. Any other error shows on the last.
    for values in [values, names] {
        if let Ok(text) = program_with(values)
            && text.len() <= MAX_SIZE
        {
            return Ok(text);
        }
    }
    program_with(BTreeSet::new())
}

fn program_with(values: BTreeSet<String>) -> Result<String> {
    let mut host = entry::host(HashMap::new());
    for symbol in &mut host.symbols {
        if symbol.name == "Pkg" {
            symbol.values = values.iter().cloned().collect();
        }
    }
    let mut root = RootSpec::new("Soar", Vec::new(), Vec::new());
    root.unique_attributes = true;
    render(&host, &root)
}

/// The interface of the lock file.
fn lock() -> Result<String> {
    let mut host = Host::new(stav_caps::DiskLoader::default());
    host.prelude.push(Source::new(
        "soar/packages-lock.stav",
        packages_stav::LOCK_PRELUDE,
    ));
    render(&host, &RootSpec::new("Lock", Vec::new(), Vec::new()))
}

fn render(host: &Host, root: &RootSpec) -> Result<String> {
    host.interface(root)
        .map_err(|err| ConfigError::Custom(format!("writing a stav interface: {err}")))
}

#[cfg(test)]
#[path = "interface_tests.rs"]
mod tests;
