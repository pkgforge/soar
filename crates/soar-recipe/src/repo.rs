//! A repository of recipes on disk: `maintainers.stav` at its root and one
//! directory per package under `packages/`.

use std::{
    cmp::Ordering,
    collections::{BTreeMap, BTreeSet},
    fmt, fs,
    io::ErrorKind,
    path::{Path, PathBuf},
};

use soar_utils::version::compare_versions;
use stav::{Diagnostics, Host};

use crate::{Package, Person};

/// The directory of a repository that holds one directory per package.
pub const PACKAGES_DIR: &str = "packages";

/// One pinned version of a package, evaluated.
#[derive(Debug, Clone)]
pub struct Pinned {
    /// The version, from the name of the pin file.
    pub version: String,
    /// The pin file.
    pub path: PathBuf,
    /// The package as this version evaluates.
    pub package: Package,
}

/// A package directory and its pinned versions, newest first.
#[derive(Debug, Clone)]
pub struct Recipe {
    /// The package name, which is the name of its directory.
    pub name: String,
    /// The package directory.
    pub dir: PathBuf,
    /// The pinned versions, newest release first.
    pub pins: Vec<Pinned>,
}

/// Something wrong with a repository.
#[derive(Debug)]
pub enum Problem {
    /// A program did not check or evaluate, or names something unknown.
    Stav(Diagnostics),
    /// A file could not be read, or breaks a rule of the repository.
    File {
        /// The file or directory the problem is about.
        path: PathBuf,
        /// What is wrong.
        message: String,
    },
}

impl Problem {
    pub(crate) fn file(path: &Path, message: impl Into<String>) -> Self {
        Self::File {
            path: path.to_path_buf(),
            message: message.into(),
        }
    }
}

impl fmt::Display for Problem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Stav(diagnostics) => write!(f, "{}", diagnostics.to_string().trim_end()),
            Self::File {
                path,
                message,
            } => write!(f, "{}: {message}", path.display()),
        }
    }
}

/// A repository of recipes, read from disk.
#[derive(Debug, Clone)]
pub struct Repo {
    /// The root of the repository.
    pub root: PathBuf,
    /// Everyone that recipes may name as a maintainer, by id.
    pub maintainers: BTreeMap<String, Person>,
    /// Every package directory, whether or not it was read.
    pub names: BTreeSet<String>,
    /// The packages that were read, by name.
    pub recipes: Vec<Recipe>,
}

impl Repo {
    /// Reads the repository at `root`, keeping the packages that `only`
    /// names, or every package when `only` is empty.
    ///
    /// Whatever cannot be read is returned as a problem, and the rest is
    /// read anyway, so one broken recipe does not hide the others.
    pub fn load(root: &Path, only: &[String]) -> (Self, Vec<Problem>) {
        let mut problems = Vec::new();
        let maintainers = crate::maintainers(stav_caps::DiskLoader::default(), root)
            .unwrap_or_else(|d| {
                problems.push(Problem::Stav(d));
                BTreeMap::new()
            });

        let packages = root.join(PACKAGES_DIR);
        let found = discover(&packages);
        // A package that could not be read, or a listing that broke off, is
        // reported already, and says nothing about whether a package exists.
        for name in only {
            if found.complete && !found.names.contains(name) && !found.unreadable.contains(name) {
                problems.push(Problem::file(
                    &packages.join(name),
                    "there is no such package",
                ));
            }
        }
        problems.extend(found.problems);
        // One that could not be read still exists for those that depend on it.
        let names: BTreeSet<String> = found.names.union(&found.unreadable).cloned().collect();

        let host = crate::disk_host(crate::Known {
            packages: names.iter().cloned().collect(),
            maintainers: maintainers.keys().cloned().collect(),
        });
        let mut recipes = Vec::new();
        for name in &found.names {
            if !only.is_empty() && !only.contains(name) {
                continue;
            }
            let dir = packages.join(name);
            let recipe = load_recipe(&host, &dir, name, &mut problems);
            recipes.push(recipe);
        }

        let repo = Self {
            root: root.to_path_buf(),
            maintainers,
            names,
            recipes,
        };
        (repo, problems)
    }
}

/// Returns the name of every package in the directory `packages`: each
/// directory in it that holds a recipe.
///
/// # Errors
///
/// Returns a message naming every path that could not be read.
pub fn package_dirs(packages: &Path) -> Result<BTreeSet<String>, String> {
    let found = discover(packages);
    if found.problems.is_empty() {
        return Ok(found.names);
    }
    let messages: Vec<String> = found.problems.iter().map(ToString::to_string).collect();
    Err(messages.join("; "))
}

/// What a look through the packages directory found.
struct Discovered {
    /// The packages that hold a recipe.
    names: BTreeSet<String>,
    /// The entries whose recipe could not be looked at.
    unreadable: BTreeSet<String>,
    /// Whether every entry of the directory was seen.
    complete: bool,
    /// A problem for each thing that could not be read.
    problems: Vec<Problem>,
}

/// Looks through the directory `packages`, so that an entry that cannot be
/// read does not hide the others.
fn discover(packages: &Path) -> Discovered {
    let mut found = Discovered {
        names: BTreeSet::new(),
        unreadable: BTreeSet::new(),
        complete: true,
        problems: Vec::new(),
    };
    let entries = match fs::read_dir(packages) {
        Ok(entries) => entries,
        Err(e) => {
            found.complete = false;
            found.problems.push(Problem::file(packages, e.to_string()));
            return found;
        }
    };
    for entry in entries {
        let entry = match entry {
            Ok(entry) => entry,
            Err(e) => {
                found.complete = false;
                found.problems.push(Problem::file(packages, e.to_string()));
                continue;
            }
        };
        let name = entry.file_name().to_string_lossy().into_owned();
        let recipe = entry.path().join(crate::PACKAGE_FILE);
        match fs::metadata(&recipe) {
            Ok(meta) if meta.is_file() => {
                found.names.insert(name);
            }
            Ok(_) => {}
            Err(e) if matches!(e.kind(), ErrorKind::NotFound | ErrorKind::NotADirectory) => {}
            Err(e) => {
                found.unreadable.insert(name);
                found.problems.push(Problem::file(&recipe, e.to_string()));
            }
        }
    }
    found
}

pub(crate) fn load_recipe(
    host: &Host,
    dir: &Path,
    name: &str,
    problems: &mut Vec<Problem>,
) -> Recipe {
    let mut pins = Vec::new();
    let found = crate::pins(dir).unwrap_or_else(|e| {
        problems.push(Problem::file(dir, e.to_string()));
        Vec::new()
    });
    for (version, path) in found {
        let evaluated = match crate::evaluate(host, dir, &version, Some(&path)) {
            Ok(evaluated) => evaluated,
            Err(d) => {
                problems.push(Problem::Stav(d));
                continue;
            }
        };
        match crate::package(&evaluated) {
            Ok(package) => {
                if package.name != name {
                    let message = format!("the package is named `{}`, not `{name}`", package.name);
                    problems.push(Problem::file(&dir.join(crate::PACKAGE_FILE), message));
                }
                // A pin records what resolve fetched for the recipe, so
                // everything in it has to be declared there first.
                match crate::evaluate(host, dir, &version, None).and_then(|e| crate::package(&e)) {
                    Ok(recipe) => {
                        for added in downloads(&package).difference(&downloads(&recipe)) {
                            let message =
                                format!("the pin adds {added}, which the recipe does not declare");
                            problems.push(Problem::file(&path, message));
                        }
                    }
                    Err(d) => problems.push(Problem::Stav(d)),
                }
                pins.push(Pinned {
                    version,
                    path,
                    package,
                });
            }
            Err(d) => problems.push(Problem::Stav(d)),
        }
    }
    pins.sort_by(|a, b| {
        newest_first(
            (a.package.date.as_deref(), &a.version),
            (b.package.date.as_deref(), &b.version),
        )
    });
    Recipe {
        name: name.to_owned(),
        dir: dir.to_path_buf(),
        pins,
    }
}

/// Returns every artifact and extra of `package`, by how a recipe names
/// them.
fn downloads(package: &Package) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    for to in package.extras.keys() {
        out.insert(format!("extra `{to}`"));
    }
    for (label, artifact) in &package.artifacts {
        out.insert(format!("artifact `{label}`"));
        for to in artifact.extras.keys() {
            out.insert(format!("extra `{to}` of artifact `{label}`"));
        }
    }
    out
}

/// Orders releases, as their dates and versions, newest first: by the time
/// of the date, then by version, and by the text of the version when that
/// cannot tell.
pub(crate) fn newest_first(a: (Option<&str>, &str), b: (Option<&str>, &str)) -> Ordering {
    let time = |date: Option<&str>| date.and_then(|d| d.parse::<jiff::Timestamp>().ok());
    time(b.0)
        .cmp(&time(a.0))
        .then_with(|| compare_versions(b.1, a.1))
        .then_with(|| b.1.cmp(a.1))
}

#[cfg(test)]
#[path = "repo_tests.rs"]
mod tests;
