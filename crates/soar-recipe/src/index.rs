//! The index soar reads today: one file per host, one entry per package and
//! pinned version.

use std::{fs, path::Path};

use serde::Serialize;
use sha2::Digest as _;

use crate::{
    Arch, Artifact, Format, Package, Person,
    repo::{Problem, Repo},
};

/// The index format this module writes.
pub const FORMAT: u32 = 1;

/// The directory of a repository that holds licence texts which are the same
/// for every project, such as the GPL.
pub const LICENSES_DIR: &str = "licenses";

/// An index for one host.
#[derive(Debug, Serialize)]
pub struct Index {
    /// The index format, [`FORMAT`].
    pub format: u32,
    /// Every package at every pinned version, by name and then newest first.
    pub packages: Vec<Entry>,
}

/// One package at one pinned version.
#[derive(Debug, Serialize)]
pub struct Entry {
    /// The package name.
    pub pkg_name: String,
    /// `static`, `appimage` or `onelf`, from the measured format.
    pub pkg_type: Option<String>,
    /// What the package is, in one line.
    pub description: Option<String>,
    /// The pinned version.
    pub version: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    /// When the release was published.
    pub date: Option<String>,
    /// The artifact to download.
    pub download_url: String,
    /// The size of the artifact in bytes.
    pub size: Option<u64>,
    /// Where the source code lives.
    pub src_url: Vec<String>,
    /// The project's web pages.
    pub homepage: Vec<String>,
    /// The SPDX license expression, as the only element.
    pub license: Vec<String>,
    /// The maintainers, each as `Name (contact)`.
    pub maintainer: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    /// What a user must have or do on the host.
    pub note: Vec<String>,
    /// freedesktop.org menu categories.
    pub category: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    /// Names of the project on repology.org.
    pub repology: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    /// The SHA-256 hash of the artifact.
    pub shasum: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    /// The BLAKE3 hash of the artifact, which soar verifies.
    pub bsum: Option<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    /// Side files to install alongside the artifact.
    pub extra: Vec<ExtraFile>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    /// What to take out of the artifact. Empty means the artifact itself is
    /// the package.
    pub files: Vec<FileMapping>,
}

/// A file taken out of the artifact.
#[derive(Debug, Clone, Serialize)]
pub struct FileMapping {
    /// The path in the artifact, or empty for the artifact itself.
    pub source: String,
    /// Where it is installed, relative to the package directory.
    pub to: String,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    /// Links to it, relative to the package directory.
    pub alias: Vec<String>,
}

/// A side file installed alongside the artifact.
#[derive(Debug, Clone, Serialize)]
pub struct ExtraFile {
    /// The download.
    pub url: String,
    /// Where it is installed, relative to the package directory.
    pub to: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    /// The BLAKE3 hash of the file.
    pub blake3: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    /// The SHA-256 hash of the file.
    pub sha256: Option<String>,
}

/// Builds the index of `repo` for `arch`.
///
/// When `licenses_url` is given, a package whose licence has a shared text
/// in the repository's `licenses/` directory, and that installs no
/// `LICENSE` of its own, gets that text from `<licenses_url>/<file>`.
pub fn index(repo: &Repo, arch: Arch, licenses_url: Option<&str>) -> Result<Index, Vec<Problem>> {
    let mut entries = Vec::new();
    let mut problems = Vec::new();
    for recipe in &repo.recipes {
        for pin in &recipe.pins {
            if pin.package.disabled.is_some() {
                continue;
            }
            match entry(repo, &pin.package, arch, licenses_url) {
                Ok(Some(entry)) => entries.push(entry),
                Ok(None) => {}
                Err(message) => problems.push(Problem::file(&pin.path, message)),
            }
        }
    }
    if !problems.is_empty() {
        return Err(problems);
    }
    entries.sort_by(|a, b| {
        a.pkg_name.cmp(&b.pkg_name).then_with(|| {
            crate::repo::newest_first(
                (a.date.as_deref(), &a.version),
                (b.date.as_deref(), &b.version),
            )
        })
    });
    Ok(Index {
        format: FORMAT,
        packages: entries,
    })
}

fn entry(
    repo: &Repo,
    package: &Package,
    arch: Arch,
    licenses_url: Option<&str>,
) -> Result<Option<Entry>, String> {
    let mut pinned = package
        .artifacts
        .iter()
        .filter(|(_, a)| a.arch == arch && a.blake3.is_some());
    let Some((label, artifact)) = pinned.next() else {
        return Ok(None);
    };
    if let Some((other, _)) = pinned.next() {
        return Err(format!(
            "artifacts `{label}` and `{other}` are both for {arch}, which format {FORMAT} cannot express"
        ));
    }
    let url = artifact
        .url
        .clone()
        .ok_or_else(|| format!("artifact `{label}` has no `url`"))?;

    let files = file_mappings(artifact)?;

    let mut extra: Vec<ExtraFile> = package
        .extras
        .iter()
        .chain(&artifact.extras)
        .filter_map(|(to, e)| {
            Some(ExtraFile {
                url: e.url.clone()?,
                to: to.clone(),
                blake3: e.blake3.clone(),
                sha256: e.sha256.clone(),
            })
        })
        .collect();
    let has_license =
        extra.iter().any(|e| e.to == "LICENSE") || files.iter().any(|f| f.to == "LICENSE");
    if let (Some(base), false) = (licenses_url, has_license) {
        extra.extend(shared_license(&repo.root, &package.license, base)?);
    }

    Ok(Some(Entry {
        pkg_name: package.name.clone(),
        pkg_type: artifact.format.map(|f| {
            match f {
                Format::Binary => "static",
                Format::Appimage => "appimage",
                Format::Onelf => "onelf",
            }
            .to_owned()
        }),
        description: Some(package.description.clone()),
        version: package.version.clone(),
        date: package.date.clone(),
        download_url: url,
        size: artifact.size,
        src_url: package.source.iter().cloned().collect(),
        homepage: package.homepage.clone(),
        license: vec![package.license.clone()],
        maintainer: package
            .maintainer
            .iter()
            .map(|id| repo.maintainers.get(id).map_or_else(|| id.clone(), display))
            .collect(),
        note: package.note.clone(),
        category: package.category.iter().cloned().collect(),
        repology: package.repology.clone(),
        shasum: artifact.sha256.clone(),
        bsum: artifact.blake3.clone(),
        extra,
        files,
    }))
}

/// Returns what `artifact` installs and the links to each of its files.
pub(crate) fn file_mappings(artifact: &Artifact) -> Result<Vec<FileMapping>, String> {
    let mut files: Vec<FileMapping> = artifact
        .install_as
        .iter()
        .map(|to| {
            FileMapping {
                source: String::new(),
                to: to.clone(),
                alias: Vec::new(),
            }
        })
        .collect();
    files.extend(
        artifact
            .install
            .iter()
            .map(|(from, to)| {
                FileMapping {
                    source: join(&artifact.root, from),
                    to: to.clone(),
                    alias: Vec::new(),
                }
            })
            .collect::<Vec<_>>(),
    );
    for (link, target) in &artifact.links {
        let points_to = link_target(link, target)
            .ok_or_else(|| format!("link `{link}` points outside the package"))?;
        let file = files
            .iter_mut()
            .find(|f| f.to == points_to)
            .ok_or_else(|| {
                format!(
                    "link `{link}` points at `{points_to}`, which is not a path that `install` or `install_as` writes"
                )
            })?;
        file.alias.push(link.clone());
    }
    Ok(files)
}

/// Returns the path in the package that `target`, written into the link
/// `link`, points at, or `None` when it points outside the package.
fn link_target(link: &str, target: &str) -> Option<String> {
    if target.starts_with('/') {
        return None;
    }
    let mut parts: Vec<&str> = Vec::new();
    for part in parent(link).split('/').chain(target.split('/')) {
        match part {
            "" | "." => {}
            ".." => {
                parts.pop()?;
            }
            part => parts.push(part),
        }
    }
    (!parts.is_empty()).then(|| parts.join("/"))
}

/// The shared text for the one licence in `expression` that has one, as
/// `LICENSE`.
fn shared_license(root: &Path, expression: &str, base: &str) -> Result<Option<ExtraFile>, String> {
    let parsed = spdx::Expression::parse(expression).map_err(|e| e.to_string())?;
    let mut stems: Vec<String> = parsed
        .requirements()
        .filter_map(|r| r.req.license.id())
        .map(|id| {
            id.name
                .trim_end_matches("-only")
                .trim_end_matches("-or-later")
                .to_owned()
        })
        .filter(|stem| {
            root.join(LICENSES_DIR)
                .join(format!("{stem}.txt"))
                .is_file()
        })
        .collect();
    stems.dedup();
    let [stem] = stems.as_slice() else {
        return Ok(None);
    };
    let file = format!("{stem}.txt");
    let text = fs::read(root.join(LICENSES_DIR).join(&file)).map_err(|e| e.to_string())?;
    Ok(Some(ExtraFile {
        url: format!("{}/{file}", base.trim_end_matches('/')),
        to: "LICENSE".to_owned(),
        blake3: Some(blake3::hash(&text).to_hex().to_string()),
        sha256: Some(crate::hex(&sha2::Sha256::digest(&text))),
    }))
}

fn display(person: &Person) -> String {
    match (&person.email, &person.github) {
        (Some(email), _) => format!("{} ({email})", person.name),
        (None, Some(login)) => format!("{} (github.com/{login})", person.name),
        (None, None) => person.name.clone(),
    }
}

fn join(dir: &str, path: &str) -> String {
    if dir.is_empty() {
        path.to_owned()
    } else {
        format!("{}/{path}", dir.trim_end_matches('/'))
    }
}

fn parent(path: &str) -> &str {
    path.rsplit_once('/').map_or("", |(dir, _)| dir)
}

#[cfg(test)]
#[path = "index_tests.rs"]
mod tests;
