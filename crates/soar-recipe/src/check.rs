//! The rules a repository keeps beyond what its types already enforce.

use crate::repo::{Problem, Recipe, Repo};

/// The findings of a check.
#[derive(Debug, Default)]
pub struct Report {
    /// What is wrong.
    pub errors: Vec<Problem>,
    /// What is not finished yet, such as a hash or a measurement that
    /// `soar recipe resolve` has not written.
    pub warnings: Vec<Problem>,
}

/// Checks every recipe that `repo` read.
pub fn check(repo: &Repo) -> Report {
    let mut report = Report::default();
    for recipe in &repo.recipes {
        check_recipe(recipe, &mut report);
    }
    report
}

fn check_recipe(recipe: &Recipe, report: &mut Report) {
    if recipe.pins.is_empty() {
        let message = "nothing is pinned; run `soar recipe resolve`";
        report.errors.push(Problem::file(&recipe.dir, message));
        return;
    }
    for (i, pin) in recipe.pins.iter().enumerate() {
        let newest = i == 0;
        let at = &pin.path;
        let package = &pin.package;
        match &package.date {
            None => {
                report
                    .errors
                    .push(Problem::file(at, "the pin has no release date"));
            }
            Some(date) if date.parse::<jiff::Timestamp>().is_err() => {
                let message = format!("the release date `{date}` is not a timestamp");
                report.errors.push(Problem::file(at, message));
            }
            Some(_) => {}
        }
        for (label, artifact) in &package.artifacts {
            if let Err(message) = crate::index::file_mappings(artifact) {
                let message = format!("artifact `{label}`: {message}");
                report.errors.push(Problem::file(at, message));
            }
            if artifact.blake3.is_none() {
                if newest {
                    let message = format!("artifact `{label}` is not pinned");
                    report.errors.push(Problem::file(at, message));
                }
                continue;
            }
            if artifact.url.is_none() || artifact.sha256.is_none() || artifact.size.is_none() {
                let message = format!("artifact `{label}` needs `url`, `sha256` and `size`");
                report.errors.push(Problem::file(at, message));
            }
            if artifact.format.is_none() || artifact.abi.is_none() {
                let message = format!("artifact `{label}` has no measured `format` and `abi`");
                report.warnings.push(Problem::file(at, message));
            }
        }
        let artifact_extras = package.artifacts.values().flat_map(|a| &a.extras);
        for (to, extra) in package.extras.iter().chain(artifact_extras) {
            if extra.url.is_none() {
                let message = format!("extra `{to}` is not resolved");
                let list = if newest {
                    &mut report.errors
                } else {
                    &mut report.warnings
                };
                list.push(Problem::file(at, message));
            } else if extra.blake3.is_none() {
                let message = format!("extra `{to}` is not hashed");
                report.warnings.push(Problem::file(at, message));
            }
        }
    }
}
