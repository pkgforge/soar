use std::{
    fs,
    path::Path,
    sync::{
        Mutex, PoisonError,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
    thread,
};

use soar_core::{SoarResult, error::SoarError};
use soar_recipe::{
    Arch, INTERFACE_DIR, check,
    create::{NewRecipe, create},
    repo::{PACKAGES_DIR, Problem, Repo, package_dirs},
    resolve::{Options, Outcome, RATE_LIMITED, resolve},
    verify::verify,
};

use crate::{
    cli::RecipeAction,
    utils::{errln, outln},
};

/// Runs a `soar recipe` command.
pub fn handle_recipe_action(action: RecipeAction) -> SoarResult<()> {
    match action {
        RecipeAction::Check {
            root,
            strict,
            packages,
        } => run_check(&root, strict, &packages),
        RecipeAction::Index {
            root,
            arch,
            licenses_url,
            output,
        } => {
            let arch = Arch::from_platform(&arch).ok_or_else(|| {
                SoarError::Custom(format!("`{arch}` is not a platform soar installs for"))
            })?;
            let repo = load(&root, &[])?;
            let index = soar_recipe::index::index(&repo, arch, licenses_url.as_deref())
                .map_err(|problems| fail(&problems))?;
            let json = serde_json::to_string_pretty(&index)
                .map_err(|e| SoarError::Custom(format!("writing the index: {e}")))?;
            match output {
                Some(path) => write_index(&path, &json)?,
                None => outln!("{json}"),
            }
            Ok(())
        }
        RecipeAction::Resolve {
            root,
            force,
            jobs,
            packages,
        } => run_resolve(&root, force, jobs.into(), packages),
        RecipeAction::Verify {
            root,
            jobs,
            packages,
        } => run_verify(&root, jobs.into(), packages),
        RecipeAction::New {
            root,
            name,
            repo,
            maintainers,
            license,
            description,
        } => {
            let new = NewRecipe {
                name,
                repo,
                maintainers,
                license,
                description,
            };
            let outcome = create(&root, &new).map_err(|problem| fail(&[problem]))?;
            report(&new.name, &outcome);
            Ok(())
        }
        RecipeAction::Interface {
            root,
        } => {
            let dir = root.join(INTERFACE_DIR);
            fs::create_dir_all(&dir)
                .map_err(|e| SoarError::Custom(format!("creating {}: {e}", dir.display())))?;
            for (name, text) in soar_recipe::interfaces() {
                let path = dir.join(name);
                fs::write(&path, text)
                    .map_err(|e| SoarError::Custom(format!("writing {}: {e}", path.display())))?;
            }
            Ok(())
        }
    }
}

/// Pins the current release of each of `packages` in the repository at
/// `root`, or of every package when none is given, `jobs` at a time, and
/// fails when one of them could not be pinned.
fn run_resolve(root: &Path, force: bool, jobs: usize, packages: Vec<String>) -> SoarResult<()> {
    let packages = or_every_package(root, packages)?;
    let options = Options {
        force,
    };
    in_parallel("resolve", &packages, jobs, |name| {
        let outcome = resolve(root, name, options).map_err(|p| p.to_string())?;
        report(name, &outcome);
        Ok(())
    })
}

/// Downloads everything the newest pin of each of `packages` names, or of
/// every package when none is given, `jobs` at a time, and fails when a
/// download is gone, differs from its hashes, or no longer measures as
/// pinned.
fn run_verify(root: &Path, jobs: usize, packages: Vec<String>) -> SoarResult<()> {
    let packages = or_every_package(root, packages)?;
    let repo = load(root, &packages)?;
    in_parallel("verify", &packages, jobs, |name| {
        let recipe = repo
            .recipes
            .iter()
            .find(|r| r.name == name)
            .ok_or("there is no such package")?;
        let pin = recipe.pins.first().ok_or("nothing is pinned")?;
        let problems = verify(pin)?;
        if problems.is_empty() {
            outln!("{name}: {} matches its pin", pin.version);
            return Ok(());
        }
        Err(format!(
            "{} does not match {}:\n  {}",
            pin.version,
            pin.path.display(),
            problems.join("\n  ")
        ))
    })
}

/// Returns `packages` once each, or every package of the repository at
/// `root` when it is empty.
fn or_every_package(root: &Path, mut packages: Vec<String>) -> SoarResult<Vec<String>> {
    if packages.is_empty() {
        packages = package_dirs(&root.join(PACKAGES_DIR))
            .map_err(|e| SoarError::Custom(format!("reading the packages: {e}")))?
            .into_iter()
            .collect();
    }
    packages.sort();
    packages.dedup();
    Ok(packages)
}

/// Runs `work` on each of `packages`, `jobs` at a time, printing what
/// fails, and fails naming the packages that did. A rate limit stops the
/// run, since every later request would be refused too.
fn in_parallel(
    verb: &str,
    packages: &[String],
    jobs: usize,
    work: impl Fn(&str) -> Result<(), String> + Sync,
) -> SoarResult<()> {
    let next = AtomicUsize::new(0);
    let limited = AtomicBool::new(false);
    let failed = Mutex::new(Vec::new());
    thread::scope(|scope| {
        for _ in 0..jobs.min(packages.len()) {
            scope.spawn(|| {
                while !limited.load(Ordering::Relaxed) {
                    let Some(name) = packages.get(next.fetch_add(1, Ordering::Relaxed)) else {
                        break;
                    };
                    if let Err(message) = work(name) {
                        errln!("error: {name}: {message}");
                        if message.contains(RATE_LIMITED) {
                            limited.store(true, Ordering::Relaxed);
                        }
                        failed
                            .lock()
                            .unwrap_or_else(PoisonError::into_inner)
                            .push(name.as_str());
                    }
                }
            });
        }
    });
    let mut failed = failed.into_inner().unwrap_or_else(PoisonError::into_inner);
    let tried = next.load(Ordering::Relaxed).min(packages.len());
    if limited.load(Ordering::Relaxed) && tried < packages.len() {
        errln!(
            "stopped, with {} packages not tried",
            packages.len() - tried
        );
    }
    if failed.is_empty() {
        return Ok(());
    }
    failed.sort_unstable();
    Err(SoarError::Custom(format!(
        "could not {verb} {}",
        failed.join(", ")
    )))
}

/// Prints what resolving the package `name` did.
fn report(name: &str, outcome: &Outcome) {
    match outcome {
        Outcome::Current {
            version,
        } => outln!("{name}: {version} is pinned"),
        Outcome::Pinned {
            version,
            path,
            replaced,
            changed,
        } => {
            outln!("{name}: pinned {version} in {}", path.display());
            for old in replaced {
                outln!(
                    "{name}: removed {}, whose URL now serves {version}",
                    old.display()
                );
            }
            // The update workflow of soarpkgs lists these in its pull request.
            for file in changed {
                outln!(
                    "{name}: {version} was replaced upstream: {} had sha256 {}, now {}",
                    file.url,
                    file.old,
                    file.new
                );
            }
        }
    }
}

/// Checks the repository at `root`, printing every finding, and fails when
/// there is an error, or a warning under `strict`.
fn run_check(root: &Path, strict: bool, packages: &[String]) -> SoarResult<()> {
    let (repo, mut errors) = Repo::load(root, packages);
    let mut report = check::check(&repo);
    errors.extend(report.errors);
    report.warnings.extend(stale_interfaces(root));
    for warning in &report.warnings {
        errln!("warning: {warning}");
    }
    for error in &errors {
        errln!("error: {error}");
    }
    let failed = errors.len() + if strict { report.warnings.len() } else { 0 };
    errln!(
        "{} packages, {} errors, {} warnings",
        repo.recipes.len(),
        errors.len(),
        report.warnings.len()
    );
    if failed > 0 {
        return Err(SoarError::Custom(format!("{failed} problems")));
    }
    Ok(())
}

/// Writes `json` to `path`, creating the directories it goes in.
fn write_index(path: &Path, json: &str) -> SoarResult<()> {
    let error = |e: std::io::Error| SoarError::Custom(format!("writing {}: {e}", path.display()));
    if let Some(dir) = path.parent().filter(|dir| !dir.as_os_str().is_empty()) {
        fs::create_dir_all(dir).map_err(error)?;
    }
    fs::write(path, format!("{json}\n")).map_err(error)
}

/// Returns a problem for each interface file of `root` that is missing or
/// differs from what this soar writes.
fn stale_interfaces(root: &Path) -> Vec<Problem> {
    let mut command = "soar recipe interface".to_owned();
    if root != Path::new(".") {
        command.push_str(&format!(" --root {}", root.display()));
    }
    soar_recipe::interfaces()
        .into_iter()
        .filter_map(|(name, text)| {
            let path = root.join(INTERFACE_DIR).join(name);
            let state = match fs::read_to_string(&path) {
                Ok(current) if current == text => return None,
                Ok(_) => "out of date",
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => "missing",
                Err(_) => "unreadable",
            };
            Some(Problem::File {
                path,
                message: format!("{state}; run `{command}`"),
            })
        })
        .collect()
}

/// Reads the repository at `root`, failing on any problem.
fn load(root: &Path, only: &[String]) -> SoarResult<Repo> {
    let (repo, problems) = Repo::load(root, only);
    if problems.is_empty() {
        Ok(repo)
    } else {
        Err(fail(&problems))
    }
}

/// Prints `problems` and returns the error that stops the command.
fn fail(problems: &[Problem]) -> SoarError {
    for problem in problems {
        errln!("error: {problem}");
    }
    SoarError::Custom(format!("{} problems", problems.len()))
}

#[cfg(test)]
#[path = "recipe_tests.rs"]
mod tests;
