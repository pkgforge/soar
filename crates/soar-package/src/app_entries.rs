//! Desktop entries that an app writes for itself.
//!
//! Some apps write a desktop entry for themselves when they start, as a
//! regular file in the desktop directory, with an `Exec` that runs the file
//! they were started from. When that file lies in an install directory, the
//! entry belongs to that install: soar moves it to the install that takes
//! over, and removes it when the install goes. An entry that runs a command
//! by name, or through the bin directory, belongs to no install and is left
//! alone.

use std::{
    fs,
    io::Write,
    os::unix::fs::PermissionsExt,
    path::{Component, Path, PathBuf},
};

use nix::unistd::{AccessFlags, access};
use tracing::{debug, warn};

use crate::error::{ErrorContext, Result};

/// The largest file that is read as a desktop entry.
const MAX_ENTRY_SIZE: u64 = 1 << 20;

/// The keys whose paths follow the program to another install.
/// The characters of the desktop entry specification that an `Exec` path
/// cannot hold without escaping or quoting, apart from spaces, and `%`,
/// which starts a field code.
const RESERVED: &str = "\"'`$\\%><~|&;*?#()";

const PATH_KEYS: [&str; 4] = ["Exec", "TryExec", "Icon", "Path"];

/// A desktop entry that an app wrote for itself, whose program lies in an
/// install directory.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AppEntry {
    /// The desktop entry file.
    pub path: PathBuf,
    /// The install directory, as the entry names it.
    dir: PathBuf,
    /// The program, relative to `dir`.
    program: PathBuf,
    /// Whether the menu shows the entry.
    shown: bool,
}

/// The entries in `desktop_dir` that an app wrote for itself and that run a
/// program inside `install_dir`. The directory is matched as given and as
/// resolved, since an app names the file it runs from by its real path.
///
/// A missing desktop directory holds no entries. Any other error reading it
/// is returned, since a caller that deletes the install would otherwise
/// leave its entries behind.
pub fn find(desktop_dir: &Path, install_dir: &Path) -> std::io::Result<Vec<AppEntry>> {
    let mut dirs = vec![install_dir.to_path_buf()];
    if let Some(real) = real_path(install_dir)
        && real != install_dir
    {
        dirs.push(real);
    }
    let entries = match fs::read_dir(desktop_dir) {
        Ok(entries) => entries,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(err) => return Err(err),
    };
    let paths = entries
        .map(|entry| entry.map(|entry| entry.path()))
        .collect::<std::io::Result<Vec<_>>>()?;
    let mut found: Vec<AppEntry> = paths
        .into_iter()
        .filter(|path| path.extension().is_some_and(|ext| ext == "desktop"))
        .filter_map(|path| {
            let (program, shown) = read_entry(&path)?;
            dirs.iter().find_map(|dir| {
                let rel = program.strip_prefix(dir).ok()?;
                rel.components().next()?;
                Some(AppEntry {
                    path: path.clone(),
                    dir: dir.clone(),
                    program: rel.to_path_buf(),
                    shown,
                })
            })
        })
        .collect();
    found.sort_by(|a, b| a.path.cmp(&b.path));
    Ok(found)
}

/// Points each of `entries` at the same program in `install_dir`, the
/// install that takes over. An entry is left as it is when `install_dir`
/// lacks its program, or when its paths cannot be rewritten as they are
/// written.
pub fn move_to(entries: &[AppEntry], install_dir: &Path) {
    for entry in entries {
        if let Err(err) = move_entry(entry, install_dir) {
            warn!(
                "could not point the desktop entry {} at {}: {err}",
                entry.path.display(),
                install_dir.display()
            );
        }
    }
}

/// Moves the entries in `desktop_dir` that run a program inside `from` to
/// the same program in `to`, as [`move_to`] does.
pub fn move_between(desktop_dir: &Path, from: &Path, to: &Path) {
    move_to(&find(desktop_dir, from).unwrap_or_default(), to);
}

/// Whether an entry in `desktop_dir` that an app wrote for itself shows in
/// the menu and runs `program`, the command of an install in `install_dir`.
/// Soar then links no entry of its own for the install, so the app shows
/// once. A hidden entry, such as a handler of a URL scheme, an entry that
/// only some desktops show, or one that runs another program of the install,
/// does not count.
pub fn shows_program(desktop_dir: &Path, install_dir: &Path, program: &Path) -> bool {
    let Ok(program) = fs::canonicalize(program) else {
        return false;
    };
    find(desktop_dir, install_dir)
        .unwrap_or_default()
        .iter()
        .any(|entry| {
            entry.shown
                && fs::canonicalize(entry.dir.join(&entry.program))
                    .is_ok_and(|runs| runs == program)
        })
}

/// Removes `entries`. An entry that the app has since pointed elsewhere is
/// kept.
pub fn remove(entries: &[AppEntry]) {
    for entry in entries {
        if !still_runs(entry) {
            continue;
        }
        if let Err(err) = fs::remove_file(&entry.path)
            && err.kind() != std::io::ErrorKind::NotFound
        {
            warn!(
                "could not remove the desktop entry {}: {err}",
                entry.path.display()
            );
        }
    }
}

fn move_entry(entry: &AppEntry, to: &Path) -> Result<()> {
    if entry.dir == to || !still_runs(entry) {
        return Ok(());
    }
    let target = to.join(&entry.program);
    if !fs::metadata(&target).is_ok_and(|meta| meta.is_file()) {
        debug!(
            entry = %entry.path.display(),
            "keeping a desktop entry whose program the new install lacks"
        );
        return Ok(());
    }
    let (Some(from), Some(to_text)) = (writable(&entry.dir), writable(to)) else {
        debug!(entry = %entry.path.display(), "keeping a desktop entry whose paths need escaping");
        return Ok(());
    };
    // Only a quoted path can hold a space, so a path that gains one would
    // split the command.
    let blank = |c: char| c == ' ' || c == '\t';
    if to_text.contains(blank) && !from.contains(blank) {
        return Ok(());
    }
    let content = fs::read_to_string(&entry.path)
        .with_context(|| format!("reading {}", entry.path.display()))?;
    let moved = repoint(&content, from, to_text);
    // A path that the entry escapes, such as `\s` for a space, is not
    // rewritten, and the entry would then still name the old install.
    if main_exec(&moved).and_then(program) != Some(target) || names_path(&moved, from) {
        return Ok(());
    }
    replace_file(&entry.path, &moved)
}

/// Whether `entry` is still a regular file that runs its program, as it did
/// when it was found.
fn still_runs(entry: &AppEntry) -> bool {
    read_entry(&entry.path).is_some_and(|(program, _)| program == entry.dir.join(&entry.program))
}

/// The program that the desktop entry at `path` runs, and whether the menu
/// shows the entry, when it is a regular file of a reasonable size whose
/// `Exec` names a program by an absolute path.
fn read_entry(path: &Path) -> Option<(PathBuf, bool)> {
    let meta = fs::symlink_metadata(path).ok()?;
    if !meta.is_file() || meta.len() > MAX_ENTRY_SIZE {
        return None;
    }
    let content = fs::read_to_string(path).ok()?;
    let program = main_exec(&content).and_then(program)?;
    // An entry that only some desktops show may be hidden in this one.
    let shown = main_value(&content, "Type") == Some("Application")
        && main_value(&content, "NoDisplay") != Some("true")
        && main_value(&content, "Hidden") != Some("true")
        && main_value(&content, "OnlyShowIn").is_none()
        && main_value(&content, "NotShowIn").is_none()
        // A desktop starts such an entry over D-Bus and not through `Exec`.
        && main_value(&content, "DBusActivatable") != Some("true")
        && main_value(&content, "TryExec").is_none_or(|try_exec| can_run(&unescape(try_exec)));
    Some((program, shown))
}

/// The value of `Exec` in the `[Desktop Entry]` group.
fn main_exec(content: &str) -> Option<&str> {
    main_value(content, "Exec")
}

/// The value of `key` in the `[Desktop Entry]` group.
fn main_value<'a>(content: &'a str, key: &str) -> Option<&'a str> {
    let mut in_main = false;
    for line in content.lines() {
        let line = line.trim();
        if line.starts_with('[') {
            in_main = line == "[Desktop Entry]";
            continue;
        }
        if in_main
            && let Some((name, value)) = line.split_once('=')
            && name.trim() == key
        {
            return Some(value.trim());
        }
    }
    None
}

/// The program that an `Exec` value runs, when it is an absolute path that
/// does not climb out of a directory. A program run through `env` is the
/// first argument after the variables.
fn program(exec: &str) -> Option<PathBuf> {
    let mut args = exec_args(exec)?.into_iter();
    let mut first = args.next()?;
    if Path::new(&first)
        .file_name()
        .is_some_and(|name| name == "env")
    {
        first = args.find(|arg| !arg.contains('='))?;
    }
    let path = PathBuf::from(first);
    (path.is_absolute() && !path.components().any(|c| c == Component::ParentDir)).then_some(path)
}

/// The arguments of an `Exec` value, as the desktop entry specification
/// quotes them. `None` for an unterminated quote.
fn exec_args(exec: &str) -> Option<Vec<String>> {
    let exec = unescape(exec);
    let mut chars = exec.chars().peekable();
    let mut args = Vec::new();
    loop {
        while chars.next_if(|c| *c == ' ' || *c == '\t').is_some() {}
        let Some(&first) = chars.peek() else {
            return Some(args);
        };
        let mut arg = String::new();
        if first == '"' {
            chars.next();
            loop {
                match chars.next()? {
                    '"' => break,
                    '\\' => arg.push(chars.next()?),
                    c => arg.push(c),
                }
            }
        } else {
            while let Some(c) = chars.next_if(|c| *c != ' ' && *c != '\t') {
                arg.push(c);
            }
        }
        args.push(arg);
    }
}

/// A string value with the escapes of the desktop entry specification
/// undone. A backslash before any other character stays for the quoting of
/// `Exec`.
fn unescape(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    let mut chars = value.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match chars.next() {
            Some('s') => out.push(' '),
            Some('n') => out.push('\n'),
            Some('t') => out.push('\t'),
            Some('r') => out.push('\r'),
            Some('\\') => out.push('\\'),
            Some(other) => {
                out.push('\\');
                out.push(other);
            }
            None => out.push('\\'),
        }
    }
    out
}

/// Whether `program`, a path or a command name that `PATH` finds, is an
/// executable file, as a desktop checks the `TryExec` of an entry.
fn can_run(program: &str) -> bool {
    let executable = |path: &Path| {
        fs::metadata(path).is_ok_and(|m| m.is_file()) && access(path, AccessFlags::X_OK).is_ok()
    };
    if program.contains('/') {
        return executable(Path::new(program));
    }
    std::env::var_os("PATH")
        .is_some_and(|dirs| std::env::split_paths(&dirs).any(|dir| executable(&dir.join(program))))
}

/// `path` as text that an `Exec` value holds as it is, inside quotes or
/// out: one without the characters that need escaping or quoting there,
/// apart from spaces.
fn writable(path: &Path) -> Option<&str> {
    path.to_str()
        .filter(|text| !text.contains(|c: char| RESERVED.contains(c) || c.is_control()))
}

/// `content` with each path that starts with `from` in the path keys of
/// every group made to start with `to` instead.
fn repoint(content: &str, from: &str, to: &str) -> String {
    content
        .split_inclusive('\n')
        .map(|line| {
            match path_key(line) {
                Some("Exec") => replace_paths(line, from, to),
                Some(_) => replace_value(line, from, to),
                None => line.to_owned(),
            }
        })
        .collect()
}

/// The key of `line` when it is one that holds paths.
/// A localized key, such as `Icon[de]`, is the key it localizes.
fn path_key(line: &str) -> Option<&str> {
    line.split_once('=')
        .and_then(|(key, _)| key.trim().split('[').next())
        .filter(|key| PATH_KEYS.contains(key))
}

/// Whether a path key of `content`, read with its escapes, still names a
/// path in the directory `dir`.
fn names_path(content: &str, dir: &str) -> bool {
    content.lines().any(|line| {
        let line = unescape(line);
        repoint(&line, dir, "") != line
    })
}

/// `line`, whose value is a single path, with that path made to start with
/// `to` when it is `from` or a path in it.
fn replace_value(line: &str, from: &str, to: &str) -> String {
    let (key, value) = line.split_once('=').unwrap_or((line, ""));
    let path = value.trim_start();
    let lead = &value[..value.len() - path.len()];
    let (from, to) = (from.trim_end_matches('/'), to.trim_end_matches('/'));
    match path.strip_prefix(from) {
        Some(rest) if rest.starts_with('/') || rest.trim().is_empty() => {
            format!("{key}={lead}{to}{rest}")
        }
        _ => line.to_owned(),
    }
}

/// `line`, an `Exec`, with each `from` that starts a path replaced by `to`.
/// A path starts after the `=`, a quote or, outside quotes, a space, so a
/// longer path that ends with `from` is kept. It is the whole argument, or
/// `from` is a directory in it, so a path that only starts with the same
/// name is kept too.
fn replace_paths(line: &str, from: &str, to: &str) -> String {
    let mut out = String::with_capacity(line.len());
    let mut rest = 0;
    let (mut scanned, mut quoted, mut escaped) = (0, false, false);
    for (at, _) in line.match_indices(from) {
        for c in line[scanned..at].chars() {
            match c {
                _ if escaped => escaped = false,
                '\\' if quoted => escaped = true,
                '"' => quoted = !quoted,
                _ => {}
            }
        }
        scanned = at;
        let blank = |c: char| c == ' ' || c == '\t';
        let starts_path = line[..at]
            .chars()
            .next_back()
            .is_some_and(|c| c == '=' || c == '"' || (!quoted && blank(c)));
        let ends_name = from.ends_with('/')
            || line[at + from.len()..]
                .chars()
                .next()
                .is_none_or(|c| matches!(c, '/' | '"' | '\r' | '\n') || (!quoted && blank(c)));
        if starts_path && ends_name && at >= rest {
            out.push_str(&line[rest..at]);
            out.push_str(to);
            rest = at + from.len();
        }
    }
    out.push_str(&line[rest..]);
    out
}

/// The real path of `path`. When `path` is gone, it is the real path of
/// its nearest existing ancestor, with the rest of `path` after it.
fn real_path(path: &Path) -> Option<PathBuf> {
    let mut missing = Vec::new();
    let mut existing = path;
    loop {
        if let Ok(real) = fs::canonicalize(existing) {
            return Some(
                missing
                    .iter()
                    .rev()
                    .fold(real, |real, name| real.join(name)),
            );
        }
        missing.push(existing.file_name()?);
        existing = existing.parent()?;
    }
}

/// Replaces the file at `path` with `content` in one step, with the same
/// permissions.
fn replace_file(path: &Path, content: &str) -> Result<()> {
    let dir = path.parent().unwrap_or(Path::new("."));
    let mode = fs::metadata(path)
        .with_context(|| format!("reading metadata of {}", path.display()))?
        .permissions()
        .mode();
    let mut file = tempfile::Builder::new()
        .prefix(".")
        .suffix(".soar-tmp")
        .tempfile_in(dir)
        .with_context(|| format!("creating a file in {}", dir.display()))?;
    file.write_all(content.as_bytes())
        .with_context(|| "writing the desktop entry".into())?;
    file.as_file()
        .set_permissions(fs::Permissions::from_mode(mode & 0o7777))
        .with_context(|| "setting the permissions of the desktop entry".into())?;
    file.persist(path)
        .map_err(|err| err.error)
        .with_context(|| format!("replacing {}", path.display()))?;
    Ok(())
}

#[cfg(test)]
#[path = "app_entries_tests.rs"]
mod tests;
