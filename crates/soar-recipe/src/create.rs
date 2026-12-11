//! Writes a new recipe for a GitHub project from its metadata and its
//! latest release, then pins that release.

use std::{collections::BTreeMap, fs, os::unix::fs::PermissionsExt, path::Path};

use soar_dl::http_client::SHARED_AGENT;

use crate::{
    Arch, Update,
    measure::{Packing, packing_of, walk},
    repo::{PACKAGES_DIR, Problem},
    resolve::{self, Outcome, Release, is_sidecar},
    write::{label, string},
};

/// The tag pattern a recipe gets when it names none, as in the prelude.
pub(crate) const DEFAULT_TAG: &str = r"v?(\d[^@]*)(?:@.*)?";

/// Words in an asset name that mark a build for another system.
const FOREIGN: [&str; 17] = [
    "windows", "win64", "win32", "darwin", "macos", "apple", "freebsd", "openbsd", "netbsd",
    "android", ".exe", ".msi", ".dmg", ".deb", ".rpm", ".flatpak", ".pkg.tar",
];

/// The extensions of archives, longest first.
const ARCHIVE_EXTENSIONS: [&str; 10] = [
    ".tar.gz", ".tar.xz", ".tar.zst", ".tar.bz2", ".tgz", ".txz", ".tbz", ".zip", ".tar", ".7z",
];

/// What a new recipe says that GitHub cannot tell.
#[derive(Debug, Clone, Default)]
pub struct NewRecipe {
    /// The package name.
    pub name: String,
    /// The GitHub repository, as `owner/name`.
    pub repo: String,
    /// The ids of its maintainers.
    pub maintainers: Vec<String>,
    /// The SPDX licence expression, when the repository names none or the
    /// wrong one.
    pub license: Option<String>,
    /// The description, when the repository has none or a poor one.
    pub description: Option<String>,
}

/// Writes `packages/<name>/package.stav` in the repository at `root` and
/// pins the current release.
///
/// The recipe is kept when resolving fails, so that it can be finished by
/// hand.
pub fn create(root: &Path, new: &NewRecipe) -> Result<Outcome, Problem> {
    let dir = root.join(PACKAGES_DIR).join(&new.name);
    let recipe = dir.join(crate::PACKAGE_FILE);
    let fail = |message: String| Problem::file(&recipe, message);
    crate::symbols::package(&new.name).map_err(fail)?;
    if dir.exists() {
        return Err(fail("the package already exists".to_owned()));
    }
    let known =
        crate::maintainers(stav_caps::DiskLoader::default(), root).map_err(Problem::Stav)?;
    if new.maintainers.is_empty() {
        return Err(fail("a package needs a maintainer".to_owned()));
    }
    if let Some(id) = new.maintainers.iter().find(|id| !known.contains_key(*id)) {
        return Err(fail(format!(
            "`{id}` is not in {}",
            crate::MAINTAINERS_FILE
        )));
    }

    let about = about(&new.repo).map_err(fail)?;
    let description = new
        .description
        .clone()
        .or(about.description)
        .ok_or_else(|| fail("the repository has no description; pass one".to_owned()))?;
    let license = new
        .license
        .clone()
        .or(about.license)
        .ok_or_else(|| fail("the repository names no SPDX licence; pass one".to_owned()))?;
    crate::symbols::license(&license).map_err(fail)?;

    let update = Update::Github {
        repo: new.repo.clone(),
        tag: DEFAULT_TAG.to_owned(),
        prerelease: false,
    };
    let release =
        resolve::latest(&update).map_err(|e| fail(format!("{e}; write `tag` by hand")))?;
    let chosen = choose_assets(&release);
    if chosen.is_empty() {
        return Err(fail(
            "the latest release has no Linux build for any architecture".to_owned(),
        ));
    }
    let mut text = format!(
        "name = {}\ndescription = {}\nhomepage = [{}]\nlicense = {}\nmaintainer = [{}]\n\nupdate github {{ repo = {} }}\n",
        string(&new.name),
        string(&description),
        string(&about.homepage),
        string(&license),
        new.maintainers
            .iter()
            .map(|m| label(m))
            .collect::<Vec<_>>()
            .join(", "),
        string(&new.repo),
    );
    let mut artifacts = Vec::new();
    for (arch, (name, url)) in chosen {
        if name.contains(['*', '?', '[', ']', '{', '}']) {
            return Err(fail(format!(
                "the asset `{name}` cannot be written as a pattern"
            )));
        }
        let layout = layout(&name, &url, &release.version).map_err(fail)?;
        artifacts.push((arch, name, layout));
    }
    text.push_str(&write_artifacts(&artifacts, &release.version));
    let text = stav::format(&text).unwrap_or(text);
    fs::create_dir_all(&dir).map_err(|e| fail(e.to_string()))?;
    fs::write(&recipe, text).map_err(|e| fail(e.to_string()))?;
    resolve::resolve(root, &new.name, resolve::Options::default())
}

/// Returns the `artifact` blocks for `artifacts`, as their architectures,
/// asset names and layouts, of release `version`. Archives that install
/// the same files share one map.
fn write_artifacts(artifacts: &[(Arch, String, Option<Layout>)], version: &str) -> String {
    let installs: Vec<_> = artifacts
        .iter()
        .map(|(_, _, layout)| layout.as_ref().map(|l| &l.install))
        .collect();
    let shared = match installs.as_slice() {
        [Some(first), rest @ ..] if !rest.is_empty() => {
            rest.iter().all(|i| *i == Some(*first)).then_some(*first)
        }
        _ => None,
    };
    let map = |install: &BTreeMap<String, String>, indent: &str| {
        install
            .iter()
            .map(|(from, to)| format!("{indent}{} = {}\n", label(from), string(to)))
            .collect::<String>()
    };

    let mut text = String::new();
    if let Some(install) = shared {
        text.push_str(&format!(
            "\nlet files: Map<Str, Str> = {{\n{}}}\n",
            map(install, "  ")
        ));
    }
    for (arch, name, layout) in artifacts {
        text.push_str(&format!("\nartifact {arch} {{\n  arch = {arch}\n"));
        text.push_str(&format!("  asset = {}\n", template(name, version)));
        if let Some(layout) = layout {
            if !layout.root.is_empty() {
                text.push_str(&format!("  root = {}\n", template(&layout.root, version)));
            }
            if shared.is_some() {
                text.push_str("  install = files\n");
            } else {
                text.push_str(&format!(
                    "  install {{\n{}  }}\n",
                    map(&layout.install, "    ")
                ));
            }
        }
        text.push_str("}\n");
    }
    text
}

/// What a GitHub repository says about itself.
struct About {
    description: Option<String>,
    homepage: String,
    license: Option<String>,
}

fn about(repo: &str) -> Result<About, String> {
    let url = format!("https://api.github.com/repos/{repo}");
    let mut request = SHARED_AGENT
        .get(&url)
        .header("Accept", "application/vnd.github+json");
    if let Some(token) = ["GITHUB_TOKEN", "GH_TOKEN"]
        .iter()
        .find_map(|v| std::env::var(v).ok().filter(|t| !t.is_empty()))
    {
        request = request.header("Authorization", &format!("Bearer {token}"));
    }
    let info: serde_json::Value = request
        .call()
        .map_err(|e| format!("{url}: {e}"))?
        .body_mut()
        .read_json()
        .map_err(|e| format!("{url}: {e}"))?;
    let text = |v: &serde_json::Value| {
        v.as_str()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
    };
    let homepage = text(&info["homepage"])
        .or_else(|| text(&info["html_url"]))
        .unwrap_or_else(|| format!("https://github.com/{repo}"));
    let license = text(&info["license"]["spdx_id"]).filter(|id| id != "NOASSERTION");
    Ok(About {
        description: text(&info["description"]),
        homepage,
        license,
    })
}

/// The names that builds for `arch` use in their file names.
fn aliases(arch: Arch) -> &'static [&'static str] {
    match arch {
        Arch::X86_64 => &["x86_64", "amd64", "x86-64", "x64"],
        Arch::Aarch64 => &["aarch64", "arm64"],
        Arch::Riscv64 => &["riscv64"],
    }
}

/// Returns the best Linux asset of `release` for each architecture that
/// has one: a onelf, then a musl build, then an AppImage, then anything
/// else, and the shortest name among equals.
pub(crate) fn choose_assets(release: &Release) -> BTreeMap<Arch, (String, String)> {
    let mut chosen = BTreeMap::new();
    for arch in Arch::ALL {
        let best = release
            .assets
            .iter()
            .filter(|(name, _)| {
                let lower = name.to_ascii_lowercase();
                !is_sidecar(name)
                    && aliases(arch).iter().any(|a| lower.contains(a))
                    && !FOREIGN.iter().any(|f| lower.contains(f))
                    && (lower.contains("linux")
                        || lower.ends_with(".appimage")
                        || lower.ends_with(".onelf"))
            })
            .min_by_key(|(name, _)| {
                let lower = name.to_ascii_lowercase();
                let rank = if lower.ends_with(".onelf") {
                    0
                } else if lower.contains("musl") {
                    1
                } else if lower.ends_with(".appimage") {
                    2
                } else {
                    3
                };
                (rank, name.len(), name.clone())
            });
        if let Some(asset) = best {
            chosen.insert(arch, asset.clone());
        }
    }
    chosen
}

/// Returns `text` as a stav string literal, with every occurrence of
/// `version` written as `#{self.version}`.
pub(crate) fn template(text: &str, version: &str) -> String {
    if version.is_empty() {
        return string(text);
    }
    let parts: Vec<String> = text
        .split(version)
        .map(|part| {
            let quoted = string(part);
            quoted[1..quoted.len() - 1].to_owned()
        })
        .collect();
    format!("\"{}\"", parts.join("#{self.version}"))
}

/// Returns the name of an archive without its extension.
fn stem(name: &str) -> Option<&str> {
    let lower = name.to_ascii_lowercase();
    ARCHIVE_EXTENSIONS
        .iter()
        .find(|ext| lower.ends_with(*ext))
        .map(|ext| &name[..name.len() - ext.len()])
}

/// How an archive is laid out.
#[derive(Debug, PartialEq, Eq)]
struct Layout {
    /// The directory everything is in, or empty.
    root: String,
    /// What to install, from the path in the archive to the path in the
    /// package.
    install: BTreeMap<String, String>,
}

/// Downloads the asset `name` from `url` and, when it is an archive of
/// release `version`, reads what to install from it.
fn layout(name: &str, url: &str, version: &str) -> Result<Option<Layout>, String> {
    if stem(name).is_none() {
        return Ok(None);
    }
    let scratch = tempfile::tempdir().map_err(|e| e.to_string())?;
    let download = scratch.path().join("download");
    resolve::fetch(url, &download)?;
    if packing_of(&download)? != Packing::Archive {
        return Ok(None);
    }
    let extracted = scratch.path().join("extracted");
    fs::create_dir_all(&extracted).map_err(|e| e.to_string())?;
    compak::extract_archive(download.as_path(), extracted.as_path()).map_err(|e| e.to_string())?;
    read_layout(&extracted, version)
        .map(Some)
        .map_err(|e| format!("`{name}` {e}"))
}

/// Reads what to install from the archive extracted into `extracted`, of
/// release `version`: every executable program into `bin`, and the licence
/// files beside it.
fn read_layout(extracted: &Path, version: &str) -> Result<Layout, String> {
    let top = fs::read_dir(extracted)
        .and_then(Iterator::collect::<Result<Vec<_>, _>>)
        .map_err(|e| e.to_string())?;
    let root = match top.as_slice() {
        [only] if only.file_type().is_ok_and(|t| t.is_dir()) => {
            only.file_name().to_string_lossy().into_owned()
        }
        _ => String::new(),
    };
    let base = extracted.join(&root);
    let mut files = Vec::new();
    walk(&base, &mut files)?;
    let mut install = BTreeMap::new();
    let mut programs = 0;
    for file in files {
        let Ok(relative) = file.strip_prefix(&base) else {
            continue;
        };
        let relative = relative.to_string_lossy().into_owned();
        let file_name = file
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let upper = file_name.to_ascii_uppercase();
        let licence = !relative.contains('/')
            && ["LICENSE", "LICENCE", "COPYING", "UNLICENSE"]
                .iter()
                .any(|p| upper.starts_with(p));
        if licence {
            install.insert(relative, file_name);
            continue;
        }
        let executable = fs::metadata(&file).is_ok_and(|m| m.permissions().mode() & 0o111 != 0);
        if executable && is_program(&file) {
            let to = format!("bin/{file_name}");
            if let Some((other, _)) = install.iter().find(|(_, t)| **t == to) {
                return Err(format!(
                    "has `{other}` and `{relative}`, which would both install as `{to}`; write `install` by hand"
                ));
            }
            install.insert(relative, to);
            programs += 1;
        }
    }
    if programs == 0 {
        return Err("holds no program; write `install` by hand".to_owned());
    }
    if let Some(path) = install
        .keys()
        .find(|p| !version.is_empty() && p.contains(version))
    {
        return Err(format!(
            "has `{path}`, whose name changes with the version, which an install path cannot follow; write `install` by hand"
        ));
    }
    Ok(Layout {
        root,
        install,
    })
}

/// Whether the file at `path` is an ELF program or a script.
fn is_program(path: &Path) -> bool {
    let mut head = [0u8; 4];
    fs::File::open(path)
        .and_then(|mut f| std::io::Read::read_exact(&mut f, &mut head))
        .is_ok_and(|()| crate::elf::is_elf(&head) || head.starts_with(b"#!"))
}

#[cfg(test)]
#[path = "create_tests.rs"]
mod tests;
