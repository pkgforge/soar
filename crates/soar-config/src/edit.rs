//! Edits the stav program in place, for `soar repo` and `soar config set`.
//!
//! An edit changes only the statement that declares what it changes, in
//! whichever file of the program that is. It works on the text of each file
//! as it was when the edit began, evaluates the whole program with the
//! change, and writes nothing unless the result is one soar accepts and the
//! files did not change meanwhile. A value that the program computes, or one
//! declared together with other values, is never rewritten.

use std::{
    collections::{HashMap, HashSet},
    fs,
    path::{Path, PathBuf},
};

use soar_utils::stav::{label, string};
use stav::{
    AttrPath, Contribution, Evaluated, NodeKind, Priority, SyntaxNode, TokenKind, Value, ast,
};
use tracing::warn;

use crate::{
    config::{Config, is_system_mode},
    config_stav,
    entry::{self, SettingsFile, stav_error},
    error::{ConfigError, Result},
    packages_stav,
    utils::{stage, target_of, write_atomic},
};

/// The fields whose entries are written as labelled blocks, such as
/// `repository name { ... }`.
const LABELLED: [&str; 4] = ["profile", "repository", "package", "recipe"];

/// A change to the program.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Change {
    /// Sets the attribute at the path to a stav value, such as `4`, `true`,
    /// `minimal` or `"~/bin"`.
    Set(Vec<String>, String),
    /// Removes what declares the attribute at the path, so it falls back to
    /// its default.
    Unset(Vec<String>),
}

/// Parses a dotted attribute path such as `repository.extra.url`. A key
/// that is not a plain word is a stav string: `settings.forge_tokens."git.example.com"`.
pub fn parse_path(text: &str) -> Result<Vec<String>> {
    let invalid = || ConfigError::Custom(format!("`{text}` is not an attribute path"));
    let mut keys = Vec::new();
    let mut rest = text;
    loop {
        let (key, after) = match rest.strip_prefix('"') {
            Some(quoted) => unquote(quoted).ok_or_else(invalid)?,
            None => {
                let (key, after) = rest.split_at(rest.find('.').unwrap_or(rest.len()));
                (key.to_owned(), after)
            }
        };
        if key.is_empty() {
            return Err(invalid());
        }
        keys.push(key);
        match after.strip_prefix('.') {
            Some(next) => rest = next,
            None if after.is_empty() => return Ok(keys),
            None => return Err(invalid()),
        }
    }
}

/// Reads a string written by [`string`], without its opening quote, up to
/// its closing quote. Returns the string and the text after it.
fn unquote(text: &str) -> Option<(String, &str)> {
    let mut out = String::new();
    let mut chars = text.char_indices();
    while let Some((at, c)) = chars.next() {
        match c {
            '"' => return Some((out, &text[at + 1..])),
            '\\' => {
                out.push(match chars.next()?.1 {
                    '\\' => '\\',
                    '"' => '"',
                    '#' => '#',
                    'n' => '\n',
                    't' => '\t',
                    'r' => '\r',
                    _ => return None,
                });
            }
            '#' => return None,
            c => out.push(c),
        }
    }
    None
}

/// The entry file that settings are edited in. Settings that a deprecated
/// `config.toml` holds are not edited in stav, so this is `None` for them.
pub fn settings_entry() -> Result<Option<PathBuf>> {
    match entry::settings_file()? {
        SettingsFile::Toml(_) => Ok(None),
        SettingsFile::Default(path) if !entry::is_stav(&path) => {
            Err(ConfigError::Custom(format!(
                "soar reads its settings from {}, which does not exist; soar edits only a \
                 .stav file",
                path.display()
            )))
        }
        file => Ok(Some(file.path().to_path_buf())),
    }
}

/// The value of the attribute at `path` in the program whose entry file is
/// `entry`, defaults included.
pub fn get(entry: &Path, path: &[String]) -> Result<serde_json::Value> {
    let entry = &std::path::absolute(entry)?;
    let mut edited = HashMap::new();
    if !entry.try_exists()? {
        edited.insert(entry.to_path_buf(), String::new());
    }
    let (_, evaluated) = entry::evaluate_with(entry, edited).map_err(stav_error)?;
    evaluated.get(&attr_path(path)).map_err(stav_error)
}

/// Applies `changes` to the program whose entry file is `entry`, writing the
/// entry file when it does not exist.
pub fn apply(entry: &Path, changes: &[Change]) -> Result<()> {
    Edit::begin(entry)?.apply(changes)
}

/// Sets the attribute at `path` to `text`, as [`Edit::set_text`] does.
pub fn set_text(entry: &Path, path: &[String], text: &str) -> Result<()> {
    Edit::begin(entry)?.set_text(path, text)
}

/// An edit of the program whose entry file is given to [`Edit::begin`].
///
/// Other soar processes that edit the program or write its lock file wait
/// until the edit is dropped.
pub struct Edit {
    _held: fs::File,
    files: Files,
    evaluated: Evaluated,
}

impl Edit {
    /// Locks the program and reads it as it is now.
    pub fn begin(entry: &Path) -> Result<Self> {
        if std::env::var_os("SOAR_STEALTH").is_some() {
            return Err(ConfigError::Custom(
                "soar does not change its settings in stealth mode".to_owned(),
            ));
        }
        let entry = &std::path::absolute(entry)?;
        let held = entry::lock(entry)?;
        let (files, evaluated) = Files::read(entry)?;
        Ok(Self {
            _held: held,
            files,
            evaluated,
        })
    }

    /// The settings as the program declares them before the edit.
    pub fn config(&self) -> Result<Config> {
        let mut config = config_stav::from_evaluated(&self.evaluated, is_system_mode())?;
        config.resolve()?;
        Ok(config)
    }

    /// Applies `changes` in order, and writes the files they change when the
    /// program with them is one soar accepts. On an error, nothing is
    /// written.
    pub fn apply(&self, changes: &[Change]) -> Result<()> {
        let mut files = self.files.clone();
        for change in changes {
            let program = files.evaluate()?;
            match change {
                Change::Set(path, value) => set(&mut files, &program, path, value)?,
                Change::Unset(path) => unset(&mut files, &program, path)?,
            }
        }
        let program = files.evaluate()?;
        for (i, change) in changes.iter().enumerate() {
            program.check(change, &changes[i + 1..])?;
        }
        kept_entries(&self.evaluated, &program.evaluated, changes)?;
        files.format();
        let program = files.evaluate()?;
        config_stav::from_evaluated(&program.evaluated, is_system_mode())?.resolve()?;
        packages_stav::from_evaluated(&program.evaluated, &files.entry)?;
        files.write()
    }

    /// Sets the attribute at `path` to `text`, read as a stav value when it
    /// is one the attribute accepts and as a string otherwise. `true` sets a
    /// `Bool` and `minimal` a variant, while `~/bin` or `3h` set a string.
    ///
    /// A string literal of any kind, or `none`, is always read as written.
    pub fn set_text(&self, path: &[String], text: &str) -> Result<()> {
        let first = self.apply(&[Change::Set(path.to_vec(), text.to_owned())]);
        let literal = stav::lex(text)
            .tokens
            .iter()
            .find(|token| !token.kind.is_trivia() && token.kind != TokenKind::Newline)
            .is_some_and(|token| {
                matches!(
                    token.kind,
                    TokenKind::StrStart
                        | TokenKind::MStrStart
                        | TokenKind::RawStrStart
                        | TokenKind::RawMStrStart
                        | TokenKind::NoneKw
                )
            });
        match first {
            Err(ConfigError::Stav(_)) if !literal => {
                self.apply(&[Change::Set(path.to_vec(), string(text))])
                    .map_err(|second| {
                        match second {
                            ConfigError::Stav(_) => first.unwrap_err(),
                            other => other,
                        }
                    })
            }
            other => other,
        }
    }
}

/// The files of the program: their text when the edit began, and the text
/// the edit gives those it changes.
#[derive(Clone)]
struct Files {
    entry: PathBuf,
    /// `None` for an entry file that does not exist yet.
    original: HashMap<PathBuf, Option<String>>,
    /// The file each path named when the edit began, which a symlink can
    /// change.
    targets: HashMap<PathBuf, PathBuf>,
    edited: HashMap<PathBuf, String>,
}

impl Files {
    fn read(entry: &Path) -> Result<(Self, Evaluated)> {
        let exists = entry.try_exists()?;
        if !exists && entry.symlink_metadata().is_ok() {
            return Err(ConfigError::Custom(format!(
                "{} is a symlink to a file that does not exist",
                entry.display()
            )));
        }
        let mut overlay = HashMap::new();
        if !exists {
            overlay.insert(entry.to_path_buf(), String::new());
        }
        let (checked, evaluated) = entry::evaluate_with(entry, overlay).map_err(stav_error)?;
        let mut original: HashMap<PathBuf, Option<String>> = checked
            .files()
            .filter(|(_, name)| Path::new(name).is_absolute())
            .map(|(id, name)| (PathBuf::from(name), checked.source(id).map(str::to_owned)))
            .collect();
        if !exists {
            original.insert(entry.to_path_buf(), None);
        }
        let targets = original
            .keys()
            .filter_map(|path| Some((path.clone(), target_of(path).ok()?)))
            .collect();
        let files = Self {
            entry: entry.to_path_buf(),
            original,
            targets,
            edited: HashMap::new(),
        };
        Ok((files, evaluated))
    }

    fn text(&self, path: &Path) -> Result<String> {
        if let Some(text) = self.edited.get(path) {
            return Ok(text.clone());
        }
        match self.original.get(path) {
            Some(text) => Ok(text.clone().unwrap_or_default()),
            None => {
                Err(ConfigError::Custom(format!(
                    "{} is not a file of the program",
                    path.display()
                )))
            }
        }
    }

    /// Evaluates the program from the texts of the edit, so every file reads
    /// as it did when the edit began unless the edit changed it.
    fn evaluate(&self) -> Result<Program> {
        let mut overlay: HashMap<PathBuf, String> = self
            .original
            .iter()
            .map(|(path, text)| (path.clone(), text.clone().unwrap_or_default()))
            .collect();
        overlay.extend(self.edited.clone());
        let (checked, evaluated) =
            entry::evaluate_with(&self.entry, overlay).map_err(stav_error)?;
        let sources = checked
            .files()
            .filter_map(|(id, name)| {
                Some((id, (PathBuf::from(name), checked.source(id)?.to_owned())))
            })
            .collect();
        Ok(Program {
            sources,
            evaluated,
        })
    }

    /// Replaces the bytes `range` of `path` with `with`.
    fn splice(&mut self, path: &Path, range: std::ops::Range<usize>, with: &str) -> Result<()> {
        let mut text = self.text(path)?;
        text.replace_range(range, with);
        self.edited.insert(path.to_path_buf(), text);
        Ok(())
    }

    /// Formats each edited file that was formatted before, or empty.
    fn format(&mut self) {
        for (path, text) in &mut self.edited {
            let before = self
                .original
                .get(path)
                .cloned()
                .flatten()
                .unwrap_or_default();
            let formatted =
                before.trim().is_empty() || stav::format(&before).is_ok_and(|f| f == before);
            if formatted && let Ok(canonical) = stav::format(text) {
                *text = canonical;
            }
        }
    }

    /// Writes each edited file, all of them or none.
    ///
    /// Every file is staged first. Just before the first is published,
    /// every file of the program is read again, edited or not, and nothing
    /// is written if one of them changed since the edit began, or if a
    /// symlink to an edited file now points elsewhere. A new file is only
    /// created, never replaced. Other soar commands take the same lock, but
    /// a program such as a text editor does not, so a save between this
    /// check and the rename can still be lost.
    fn write(self) -> Result<()> {
        let mut staged = Vec::new();
        for (path, text) in &self.edited {
            staged.push((
                path,
                stage(path, text).map_err(|err| at("writing", path, err))?,
            ));
        }
        for (path, file) in &staged {
            let now = target_of(path).map_err(|err| at("reading", path, err))?;
            if now != file.target() || self.targets.get(*path).is_some_and(|was| was != &now) {
                return Err(ConfigError::Custom(format!(
                    "{} now points to another file; nothing was written",
                    path.display()
                )));
            }
        }
        for (path, original) in &self.original {
            let now = match fs::read_to_string(path) {
                Ok(now) => Some(now),
                Err(err) if err.kind() == std::io::ErrorKind::NotFound => None,
                Err(err) => return Err(at("reading", path, err)),
            };
            if &now != original {
                return Err(ConfigError::Custom(format!(
                    "{} changed while soar edited the program; nothing was written",
                    path.display()
                )));
            }
        }
        let mut published: Vec<(&PathBuf, fs::File)> = Vec::new();
        for (path, file) in staged {
            match file.publish(self.original[path].is_some()) {
                Ok(dir) => published.push((path, dir)),
                Err(err) => {
                    let mut left = Vec::new();
                    for (path, _) in &published {
                        let restored = match &self.original[*path] {
                            Some(text) => write_atomic(path, text),
                            None => fs::remove_file(path),
                        };
                        if let Err(err) = restored {
                            left.push(format!("{} ({err})", path.display()));
                        }
                    }
                    let mut message = format!("writing {}: {err}", path.display());
                    if !left.is_empty() {
                        message.push_str(&format!(
                            ". soar could not put back what it wrote to {}",
                            left.join(", ")
                        ));
                    }
                    return Err(ConfigError::Custom(message));
                }
            }
        }
        // The edit is in place once renamed. A failed sync only leaves it
        // less certain to survive a crash, which is no reason to report
        // that nothing changed.
        for (path, dir) in published {
            if let Err(err) = dir.sync_all() {
                warn!(
                    "syncing the directory of {}: {err}; the edit is written but may not survive a crash",
                    path.display()
                );
            }
        }
        Ok(())
    }
}

fn at(doing: &str, path: &Path, err: std::io::Error) -> ConfigError {
    ConfigError::Custom(format!("{doing} {}: {err}", path.display()))
}

/// An evaluated program, with the text of each of its files.
struct Program {
    sources: HashMap<stav::FileId, (PathBuf, String)>,
    evaluated: Evaluated,
}

/// Where a contribution was written.
struct Site {
    path: PathBuf,
    start: usize,
    end: usize,
}

impl Program {
    fn site(&self, contribution: &Contribution) -> Site {
        let path = self
            .sources
            .get(&contribution.at.file)
            .map(|(path, _)| path.clone())
            .unwrap_or_default();
        Site {
            path,
            start: contribution.at.span.start,
            end: contribution.at.span.end,
        }
    }

    /// What the program itself writes for the attribute at `path`, rather
    /// than the defaults the schema declares.
    fn written(&self, path: &[String]) -> Vec<Contribution> {
        self.evaluated
            .contributions(&attr_path(path))
            .into_iter()
            .filter(|c| c.priority != Priority::Declared)
            .collect()
    }

    /// The paths of the attribute at `path` and of everything inside it.
    fn below(&self, path: &[String]) -> Result<Vec<Vec<String>>> {
        let value = self
            .evaluated
            .value_at(&attr_path(path))
            .map_err(|_| ConfigError::Custom(format!("`{}` names no setting", dotted(path))))?;
        let mut paths = Vec::new();
        collect_paths(path.to_vec(), value, &mut paths);
        Ok(paths)
    }

    fn line(&self, site: &Site) -> String {
        let line = self
            .sources
            .values()
            .find(|(path, _)| *path == site.path)
            .map(|(_, text)| text[..site.start.min(text.len())].matches('\n').count() + 1)
            .unwrap_or(0);
        format!("{}:{line}", site.path.display())
    }

    /// Whether `path` names an entry of a map, such as a repository.
    fn is_entry(&self, path: &[String]) -> bool {
        let Some((key, map)) = path.split_last() else {
            return false;
        };
        matches!(
            self.evaluated.value_at(&attr_path(map)),
            Ok(Value::Map(entries)) if entries.iter().any(|(name, _)| name == key)
        )
    }

    fn text_at(&self, site: &Site) -> Option<&str> {
        let (_, text) = self.sources.values().find(|(path, _)| *path == site.path)?;
        text.get(site.start..site.end)
    }

    /// Checks that `change` took effect, given the changes `later` that
    /// follow it.
    fn check(&self, change: &Change, later: &[Change]) -> Result<()> {
        match change {
            Change::Set(path, value) => {
                let superseded = later.iter().any(|c| {
                    match c {
                        Change::Set(set, _) => set == path,
                        Change::Unset(unset) => path.starts_with(unset),
                    }
                });
                if superseded {
                    return Ok(());
                }
                let written = self.written(path);
                if written.iter().filter(|c| c.won).any(|c| {
                    self.text_at(&self.site(c))
                        .is_some_and(|at| same_text(at, value))
                }) {
                    return Ok(());
                }
                let winner = written.iter().find(|c| c.won).map(|c| self.site(c));
                Err(ConfigError::Custom(match winner {
                    Some(site) => {
                        format!(
                            "`{}` is decided at {}, which wins over the change; edit it there",
                            dotted(path),
                            self.line(&site)
                        )
                    }
                    None => format!("`{}` could not be set", dotted(path)),
                }))
            }
            Change::Unset(path) => {
                // What a later change sets again is meant to stay.
                let set_again = |below: &[String]| {
                    later
                        .iter()
                        .any(|c| matches!(c, Change::Set(set, _) if set.starts_with(below)))
                };
                let Ok(paths) = self.below(path) else {
                    return Ok(());
                };
                for below in paths.iter().filter(|below| !set_again(below)) {
                    if let Some(left) = self.written(below).first() {
                        return Err(ConfigError::Custom(format!(
                            "`{}` is still declared at {}",
                            dotted(path),
                            self.line(&self.site(left))
                        )));
                    }
                }
                Ok(())
            }
        }
    }
}

/// Whether two texts of a value are the same but for the indentation of
/// their lines.
fn same_text(a: &str, b: &str) -> bool {
    a.trim()
        .lines()
        .map(str::trim)
        .eq(b.trim().lines().map(str::trim))
}

fn collect_paths(path: Vec<String>, value: &Value, out: &mut Vec<Vec<String>>) {
    let children: &[(String, Value)] = match value {
        Value::Struct {
            fields, ..
        } => fields,
        Value::Map(entries) => entries,
        _ => &[],
    };
    for (key, child) in children {
        let mut below = path.clone();
        below.push(key.clone());
        collect_paths(below, child, out);
    }
    out.push(path);
}

fn attr_path(path: &[String]) -> AttrPath {
    AttrPath::new(path.iter().map(String::as_str))
}

fn dotted(path: &[String]) -> String {
    path.iter()
        .map(|key| label(key))
        .collect::<Vec<_>>()
        .join(".")
}

fn set(files: &mut Files, program: &Program, path: &[String], value: &str) -> Result<()> {
    let value = value.trim();
    let winners: Vec<Contribution> = program
        .written(path)
        .into_iter()
        .filter(|c| c.won)
        .collect();
    if winners.len() > 1 {
        let lines: Vec<String> = winners
            .iter()
            .map(|c| program.line(&program.site(c)))
            .collect();
        return Err(ConfigError::Custom(format!(
            "`{}` is declared in {} places, at {}, and their values combine; edit them there",
            dotted(path),
            winners.len(),
            lines.join(", ")
        )));
    }
    if let Some(winner) = winners.into_iter().next() {
        let site = program.site(&winner);
        let text = files.text(&site.path)?;
        let parsed = stav::parse(&text);
        let refused = || {
            if winner.priority == Priority::Plain {
                uneditable(program, &site, path)
            } else {
                ConfigError::Custom(format!(
                    "`{}` is decided at {}, which wins over the change; edit it there",
                    dotted(path),
                    program.line(&site)
                ))
            }
        };
        let root = parsed.tree.root();
        let bound = bound_names(root);
        if winner.priority == Priority::Default
            && let Some(attr) = default_statement_at(root, &site, &bound)
        {
            if declared_path(attr).as_deref() == Some(path) {
                return files.splice(&site.path, site.start..site.end, value);
            }
            return Err(refused());
        }
        let (statement, value_node) = statement_at(root, &site).ok_or_else(refused)?;
        let declares_it = declared_path(statement).as_deref() == Some(path);
        match value_node {
            Some(node) if declares_it && is_literal(node, &bound) => {
                return files.splice(&site.path, site.start..site.end, value);
            }
            _ => return Err(refused()),
        }
    }

    // A declaration added beside one under a condition would conflict with
    // it wherever the condition holds.
    if let Some(at) = inactive(files, program, |declared| path.starts_with(declared))? {
        return Err(ConfigError::Custom(format!(
            "`{}` is declared at {at}, under a condition that does not hold here; edit it there",
            dotted(path)
        )));
    }

    for depth in (1..path.len()).rev() {
        let prefix = &path[..depth];
        // A block under an `if` holds only what applies where the condition
        // holds. It takes a new value only for an entry, such as a
        // repository, that is declared nowhere else.
        let mut blocks = Vec::new();
        let mut unconditional = false;
        let mut paths = program.below(prefix).unwrap_or_default();
        if !paths.iter().any(|p| p == prefix) {
            paths.push(prefix.to_vec());
        }
        for below in paths {
            for contribution in program.written(&below) {
                let site = program.site(&contribution);
                let text = files.text(&site.path)?;
                let parsed = stav::parse(&text);
                let Some((statement, value)) = statement_at(parsed.tree.root(), &site) else {
                    continue;
                };
                let conditional = under_condition(statement);
                unconditional |= !conditional;
                if below == prefix
                    && value.is_none()
                    && declared_path(statement).as_deref() == Some(prefix)
                {
                    blocks.push((conditional, site));
                }
            }
        }
        let only_conditional = program.is_entry(prefix) && !unconditional;
        blocks.sort_by_key(|(conditional, _)| *conditional);
        if let Some((_, site)) = blocks
            .into_iter()
            .find(|(conditional, _)| !conditional || only_conditional)
        {
            let text = files.text(&site.path)?;
            let indent = indent_of(&text, site.start);
            let inner = format!("{indent}  ");
            let body = nested(&path[depth..], value, false).replace('\n', &format!("\n{inner}"));
            let close = site.end - 1;
            let open = text[..close].trim_end().len();
            return files.splice(
                &site.path,
                open..close,
                &format!("\n{inner}{body}\n{indent}"),
            );
        }
    }

    let entry = files.entry.clone();
    let text = files.text(&entry)?;
    let separator = match text.trim_end().len() {
        0 => "",
        _ => "\n",
    };
    let block = nested(path, value, true);
    let end = text.trim_end().len();
    files.splice(&entry, end..text.len(), &format!("{separator}\n{block}\n"))
}

fn unset(files: &mut Files, program: &Program, path: &[String]) -> Result<()> {
    let mut seen = HashSet::new();
    let mut removals: HashMap<PathBuf, Vec<std::ops::Range<usize>>> = HashMap::new();
    let mut refused = Vec::new();
    for below in program.below(path)? {
        for contribution in program.written(&below) {
            let site = program.site(&contribution);
            if !seen.insert((site.path.clone(), site.start, site.end)) {
                continue;
            }
            let text = files.text(&site.path)?;
            match removal(&text, program, &site, path) {
                Ok(range) => removals.entry(site.path.clone()).or_default().push(range),
                Err(err) => refused.push((site, err)),
            }
        }
    }
    // A part of a statement that goes as a whole, such as an entry of a map
    // literal, goes with it.
    let covered = |site: &Site| {
        removals.get(&site.path).is_some_and(|ranges| {
            ranges
                .iter()
                .any(|range| range.start <= site.start && site.end <= range.end)
        })
    };
    if let Some((_, err)) = refused.into_iter().find(|(site, _)| !covered(site)) {
        return Err(err);
    }
    if let Some(at) = inactive(files, program, |declared| declared.starts_with(path))? {
        return Err(ConfigError::Custom(format!(
            "`{}` is also declared at {at}, under a condition that does not hold here; edit it there",
            dotted(path)
        )));
    }
    for (file, mut ranges) in removals {
        ranges.sort_by_key(|range| (range.start, std::cmp::Reverse(range.end)));
        let mut outermost: Vec<std::ops::Range<usize>> = Vec::new();
        for range in ranges {
            match outermost.last_mut() {
                Some(last) if range.start < last.end => last.end = last.end.max(range.end),
                _ => outermost.push(range),
            }
        }
        for range in outermost.into_iter().rev() {
            files.splice(&file, range, "")?;
        }
    }
    Ok(())
}

/// The bytes to remove from `text` to remove what is written at `site`, for
/// an unset of `path`.
fn removal(
    text: &str,
    program: &Program,
    site: &Site,
    path: &[String],
) -> Result<std::ops::Range<usize>> {
    let parsed = stav::parse(text);
    let root = parsed.tree.root();
    let bound = bound_names(root);
    let found = match default_statement_at(root, site, &bound) {
        Some(attr) => Some((attr, None)),
        None => statement_at(root, site),
    };
    let Some((statement, value)) = found else {
        return Err(uneditable(program, site, path));
    };
    let Some(declared) = declared_path(statement) else {
        return Err(uneditable(program, site, path));
    };
    if !declared.starts_with(path) {
        return Err(ConfigError::Custom(format!(
            "`{}` is declared together with other values at {}; edit it there",
            dotted(path),
            program.line(site)
        )));
    }
    if value.is_some_and(|value| !is_literal(value, &bound)) {
        return Err(uneditable(program, site, path));
    }
    let span = emptied(statement, path).span();
    Ok(whole_lines(text, span.start, span.end))
}

/// The first statement in the files of the program that declares a path that
/// `selects` accepts without contributing: one under a condition that does
/// not hold on this machine.
fn inactive(
    files: &Files,
    program: &Program,
    selects: impl Fn(&[String]) -> bool,
) -> Result<Option<String>> {
    let mut paths: Vec<&PathBuf> = files.original.keys().collect();
    paths.sort();
    for file in paths {
        let text = files.text(file)?;
        let parsed = stav::parse(&text);
        let mut pending = vec![parsed.tree.root()];
        while let Some(node) = pending.pop() {
            let declared = (node.kind() == NodeKind::Attr)
                .then(|| declared_path(node))
                .flatten()
                .filter(|declared| selects(declared));
            let span = node.span();
            let contributes = |declared: &[String]| {
                program.written(declared).iter().any(|c| {
                    let site = program.site(c);
                    site.path == *file && span.start <= site.start && site.end <= span.end
                })
            };
            if declared.is_some_and(|declared| !contributes(&declared)) {
                let line = text[..node.span().start].matches('\n').count() + 1;
                return Ok(Some(format!("{}:{line}", file.display())));
            }
            pending.extend(node.children());
        }
    }
    Ok(None)
}

/// The statement to remove to remove `statement`: the outermost block that
/// would be left with nothing in it, or `statement` itself. A labelled
/// block, such as `profile work { }`, stays unless the edit removes the
/// entry it declares, and a block with comments in it stays too.
fn emptied<'a>(statement: SyntaxNode<'a>, path: &[String]) -> SyntaxNode<'a> {
    let mut removed = statement;
    while let Some(body) = removed.parent().filter(|p| p.kind() == NodeKind::Body)
        && let Some(block) = body.parent().filter(|p| p.kind() == NodeKind::Block)
        && ast::Block::cast(block).is_some_and(|b| {
            b.label().is_none() || declared_path(block).is_some_and(|d| d.starts_with(path))
        })
        && only(body, removed)
    {
        removed = block;
    }
    removed
}

/// Whether `body` holds nothing but `statement`, not even a comment.
fn only(body: SyntaxNode<'_>, statement: SyntaxNode<'_>) -> bool {
    let (outer, inner) = (body.span(), statement.span());
    let text = body.text();
    let before = &text[..inner.start - outer.start];
    let after = &text[inner.end - outer.start..];
    before.trim_start_matches('{').trim().is_empty()
        && after.trim_end_matches('}').trim().is_empty()
}

fn uneditable(program: &Program, site: &Site, path: &[String]) -> ConfigError {
    ConfigError::Custom(format!(
        "`{}` is computed at {}; edit it there",
        dotted(path),
        program.line(site)
    ))
}

/// The statement written at `site`, with its value when it is a `key = value`
/// attribute: a block whose span is the site, or an attribute whose value's
/// span is.
fn statement_at<'a>(
    root: SyntaxNode<'a>,
    site: &Site,
) -> Option<(SyntaxNode<'a>, Option<SyntaxNode<'a>>)> {
    let nodes = nodes_at(root, site.start, site.end);
    if let Some(block) = nodes.iter().find(|node| node.kind() == NodeKind::Block) {
        return Some((*block, None));
    }
    nodes.iter().find_map(|node| {
        let attr = node.parent().filter(|p| p.kind() == NodeKind::Attr)?;
        let value = ast::Attr::cast(attr)?.value()?.syntax();
        (value.span() == node.span() && value.kind() == node.kind()).then_some((attr, Some(value)))
    })
}

/// Checks that each entry of a map, such as a profile or a repository, that
/// an unset goes through is still there, unless a change removes it.
///
/// Removing `profile.work.root = "..."` would otherwise remove the profile
/// `work` when nothing else declares it.
fn kept_entries(before: &Evaluated, after: &Evaluated, changes: &[Change]) -> Result<()> {
    let has_entry = |evaluated: &Evaluated, path: &[String]| {
        let (key, map) = path.split_last().expect("a path names something");
        matches!(
            evaluated.value_at(&attr_path(map)),
            Ok(Value::Map(entries)) if entries.iter().any(|(name, _)| name == key)
        )
    };
    let removed = |entry: &[String]| {
        changes
            .iter()
            .any(|c| matches!(c, Change::Unset(path) if entry.starts_with(path)))
    };
    for change in changes {
        let Change::Unset(path) = change else {
            continue;
        };
        for depth in 2..path.len() {
            let entry = &path[..depth];
            if has_entry(before, entry) && !removed(entry) && !has_entry(after, entry) {
                return Err(ConfigError::Custom(format!(
                    "unsetting `{}` would remove `{}`, which nothing else declares; unset `{}` \
                     to remove it",
                    dotted(path),
                    dotted(entry),
                    dotted(entry)
                )));
            }
        }
    }
    Ok(())
}

/// Whether `node` sits in an `if` statement.
fn under_condition(node: SyntaxNode<'_>) -> bool {
    let mut ancestor = node.parent();
    while let Some(node) = ancestor {
        if node.kind() == NodeKind::IfStmt {
            return true;
        }
        ancestor = node.parent();
    }
    false
}

/// The attribute whose value is `default(...)` of the literal at `site`.
fn default_statement_at<'a>(
    root: SyntaxNode<'a>,
    site: &Site,
    bound: &HashSet<String>,
) -> Option<SyntaxNode<'a>> {
    let literal = nodes_at(root, site.start, site.end)
        .into_iter()
        .find(|node| is_literal(*node, bound))?;
    let mut node = literal.parent();
    while let Some(ancestor) = node {
        if ancestor.kind() == NodeKind::Call {
            break;
        }
        node = ancestor.parent();
    }
    let call = ast::Call::cast(node?)?;
    let callee = call.callee()?.syntax();
    let mut args = call.args()?.args();
    let only = args
        .next()
        .filter(|arg| arg.name().is_none())?
        .value()?
        .syntax();
    let attr = call
        .syntax()
        .parent()
        .filter(|p| p.kind() == NodeKind::Attr)?;
    let is_value = ast::Attr::cast(attr)?.value()?.syntax().span() == call.syntax().span();
    (callee.kind() == NodeKind::Name
        && callee.text() == "default"
        && args.next().is_none()
        && only.span() == literal.span()
        && is_value)
        .then_some(attr)
}

/// Every node that spans exactly `start..end`, outermost first.
fn nodes_at(node: SyntaxNode<'_>, start: usize, end: usize) -> Vec<SyntaxNode<'_>> {
    let span = node.span();
    if span.start > start || span.end < end {
        return Vec::new();
    }
    let mut found = Vec::new();
    if (span.start, span.end) == (start, end) {
        found.push(node);
    }
    for child in node.children() {
        found.extend(nodes_at(child, start, end));
    }
    found
}

/// The attribute path that `statement` declares, with the blocks around it,
/// or `None` when it sits in anything but blocks and `if` statements, such
/// as a function, a binding or a loop.
fn declared_path(statement: SyntaxNode<'_>) -> Option<Vec<String>> {
    let mut path = own_path(statement)?;
    let mut node = statement.parent();
    while let Some(ancestor) = node {
        match ancestor.kind() {
            NodeKind::Block => {
                let mut outer = own_path(ancestor)?;
                outer.extend(path);
                path = outer;
            }
            NodeKind::Body | NodeKind::IfStmt => {}
            NodeKind::File => return Some(path),
            _ => return None,
        }
        node = ancestor.parent();
    }
    Some(path)
}

/// The path that a block head or an attribute's key declares, relative to
/// where it is.
fn own_path(statement: SyntaxNode<'_>) -> Option<Vec<String>> {
    if let Some(attr) = ast::Attr::cast(statement) {
        return Some(attr.path()?.keys().map(|key| key_text(&key)).collect());
    }
    let block = ast::Block::cast(statement)?;
    let mut path = vec![block.kind()?.text().to_owned()];
    path.extend(block.label().map(|key| key_text(&key)));
    Some(path)
}

/// The names that `let` statements and functions bind anywhere in the file.
fn bound_names(root: SyntaxNode<'_>) -> HashSet<String> {
    let mut names = HashSet::new();
    let mut pending = vec![root];
    while let Some(node) = pending.pop() {
        let name = match node.kind() {
            NodeKind::Let => ast::Let::cast(node).and_then(|l| l.name()),
            NodeKind::FnDecl => ast::FnDecl::cast(node).and_then(|f| f.name()),
            _ => None,
        };
        names.extend(name.map(|token| token.text().to_owned()));
        pending.extend(node.children());
    }
    names
}

/// Whether `node` is a value written out in full, such as `4`, `"x"`,
/// `minimal` or a list of such values, rather than one computed. A name
/// that a `let` or a function in `bound` binds is computed.
fn is_literal(node: SyntaxNode<'_>, bound: &HashSet<String>) -> bool {
    match node.kind() {
        NodeKind::Literal | NodeKind::Symbol => true,
        NodeKind::UnaryExpr => {
            ast::UnaryExpr::cast(node).is_some_and(|expr| {
                expr.op() == Some(ast::UnaryOp::Neg)
                    && expr
                        .operand()
                        .is_some_and(|operand| operand.syntax().kind() == NodeKind::Literal)
            })
        }
        NodeKind::Name => !bound.contains(node.text().trim()),
        NodeKind::Str => {
            node.children()
                .all(|child| child.kind() != NodeKind::Interp)
        }
        NodeKind::List | NodeKind::Map | NodeKind::MapEntry | NodeKind::Paren => {
            node.children().all(|child| is_literal(child, bound))
        }
        _ => false,
    }
}

fn key_text(key: &ast::Key<'_>) -> String {
    match key {
        ast::Key::Str(text) => text.value().unwrap_or_default(),
        ast::Key::Name(token) => token.text().to_owned(),
    }
}

/// Writes `value` at `path` as nested blocks.
fn nested(path: &[String], value: &str, top: bool) -> String {
    match path {
        [key] => format!("{} = {value}", label(key)),
        [kind, entry, rest @ ..]
            if top && LABELLED.contains(&kind.as_str()) && !rest.is_empty() =>
        {
            block(
                &format!("{kind} {}", label(entry)),
                &nested(rest, value, false),
            )
        }
        [key, rest @ ..] => block(&label(key), &nested(rest, value, false)),
        [] => value.to_owned(),
    }
}

fn block(head: &str, body: &str) -> String {
    format!("{head} {{\n  {}\n}}", body.replace('\n', "\n  "))
}

/// The indentation of the line `at` is on.
fn indent_of(text: &str, at: usize) -> String {
    let line = &text[text[..at].rfind('\n').map_or(0, |i| i + 1)..at];
    line.chars().take_while(|c| c.is_whitespace()).collect()
}

/// Widens `start..end` to whole lines when nothing else is on them, and takes
/// a blank line with it so that removing a block leaves no gap behind.
fn whole_lines(text: &str, start: usize, end: usize) -> std::ops::Range<usize> {
    let line_start = text[..start].rfind('\n').map_or(0, |i| i + 1);
    let line_end = text[end..].find('\n').map_or(text.len(), |i| end + i + 1);
    if !text[line_start..start].trim().is_empty() || !text[end..line_end].trim().is_empty() {
        return start..end;
    }
    let after_blank = text[line_end..].starts_with('\n');
    let before_blank = line_start == 0 || text[..line_start].ends_with("\n\n");
    match (before_blank, after_blank) {
        (true, true) => line_start..line_end + 1,
        _ => line_start..line_end,
    }
}

#[cfg(test)]
#[path = "edit_tests.rs"]
mod tests;
