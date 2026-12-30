//! Pins the current release of a package: finds it, downloads every
//! artifact and extra, measures them, and writes `<version>.pin.stav`.

use std::{
    collections::{BTreeSet, HashMap},
    fs::{self, File},
    io::{Read, Write},
    path::{Path, PathBuf},
};

use regex::Regex;
use sha2::{Digest, Sha256};
use soar_dl::{
    forge::{self, AssetChecksums, GithubAsset},
    http_client::SHARED_AGENT,
};

use crate::{
    Extra, PIN_SUFFIX, Package, Update,
    measure::measure,
    repo::{PACKAGES_DIR, Problem},
    write::{self, Fetched, PinnedArtifact},
};

/// Starts the message of a problem that every later request to GitHub
/// would share, so that a caller can stop instead of repeating it.
pub const RATE_LIMITED: &str =
    "GitHub refused the request, as it does once a rate limit is used up";

/// The largest web page or ref list that resolve reads, in bytes.
const MAX_PAGE: u64 = 16 << 20;

/// The extensions of files that sit next to a release asset to sign,
/// verify or update it, which are never the artifact.
const SIDECARS: [&str; 9] = [
    ".sig", ".asc", ".zsync", ".txt", ".pem", ".sbom", ".json", ".intoto", ".jsonl",
];

/// How to resolve.
#[derive(Debug, Clone, Copy, Default)]
pub struct Options {
    /// Resolves the current release again even when it is pinned.
    pub force: bool,
}

/// What resolving a package did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    /// The current release was already pinned, and upstream has not replaced
    /// its files as far as it tells.
    Current {
        /// The current version.
        version: String,
    },
    /// The current release was pinned.
    Pinned {
        /// The version that was pinned.
        version: String,
        /// The pin file that was written.
        path: PathBuf,
        /// Pins of other versions that were removed, because they named a
        /// URL that now serves this release.
        replaced: Vec<PathBuf>,
        /// The files that this version was pinned with before, and that
        /// upstream has replaced since.
        changed: Vec<Changed>,
    },
}

/// A file that upstream replaced without a new version.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Changed {
    /// Where it is downloaded from.
    pub url: String,
    /// The SHA-256 checksum that was pinned.
    pub old: String,
    /// The SHA-256 checksum of what is served now.
    pub new: String,
}

/// A release of a package.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Release {
    /// The version the release becomes.
    pub version: String,
    /// When it was published, or when it was found for a web page.
    pub date: String,
    /// Its downloadable files, as names and URLs.
    pub assets: Vec<(String, String)>,
    /// The checksums that the forge reports for them, if it reports any.
    pub checksums: AssetChecksums,
}

/// Pins the current release of the package `name` in the repository at
/// `root`.
pub fn resolve(root: &Path, name: &str, options: Options) -> Result<Outcome, Problem> {
    let dir = root.join(PACKAGES_DIR).join(name);
    let recipe = dir.join(crate::PACKAGE_FILE);
    let maintainers =
        crate::maintainers(stav_caps::DiskLoader::default(), root).map_err(Problem::Stav)?;
    let packages = crate::repo::package_dirs(&root.join(PACKAGES_DIR))
        .map_err(|m| Problem::file(&root.join(PACKAGES_DIR), m))?;
    let host = crate::disk_host(crate::Known {
        packages: packages.into_iter().collect(),
        maintainers: maintainers.into_keys().collect(),
    });
    let read = |version: &str, pin: Option<&Path>| {
        crate::evaluate(&host, &dir, version, pin)
            .and_then(|e| crate::package(&e))
            .map_err(Problem::Stav)
    };

    let template = read("0", None)?;
    let release = latest(&template.update).map_err(|m| Problem::file(&recipe, m))?;
    if !is_file_name(&release.version) {
        let message = format!("the version `{}` cannot name a pin file", release.version);
        return Err(Problem::file(&recipe, message));
    }
    let pin_path = dir.join(format!("{}{PIN_SUFFIX}", release.version));
    let previous = match pin_path
        .exists()
        .then(|| read(&release.version, Some(&pin_path)))
    {
        Some(Err(_)) if options.force => None,
        pinned => pinned.transpose()?,
    };
    let mut checksums = release.checksums.clone();
    if let Some(pinned) = &previous
        && !options.force
    {
        add_other_checksums(&mut checksums, pinned).map_err(|m| Problem::file(&pin_path, m))?;
        if changed(pinned, |url| checksums.get(url)).is_empty() {
            return Ok(Outcome::Current {
                version: release.version,
            });
        }
    }

    let package = read(&release.version, None)?;
    let scratch = tempfile::tempdir().map_err(|e| Problem::file(&dir, e.to_string()))?;
    let (artifacts, extras) =
        fetch_all(&package, &release, scratch.path()).map_err(|m| Problem::file(&recipe, m))?;

    // Written beside the pin and moved over it only once it reads back, so
    // a failure keeps the previous pin and leaves nothing that looks current.
    let text = write::pin(&release.date, &artifacts, &extras);
    let fail = |e: std::io::Error| Problem::file(&pin_path, e.to_string());
    let mut draft = tempfile::Builder::new()
        .prefix(".")
        .suffix(".stav")
        .tempfile_in(&dir)
        .map_err(fail)?;
    draft.write_all(text.as_bytes()).map_err(fail)?;
    let name = draft.path().file_name().unwrap_or_default();
    read(&release.version, Some(&dir.join(name)))?;
    draft.persist(&pin_path).map_err(|e| fail(e.error))?;

    let urls: Vec<&str> = artifacts.iter().map(|a| a.file.url.as_str()).collect();
    let mut replaced = Vec::new();
    for (version, path) in crate::pins(&dir).map_err(|e| Problem::file(&dir, e.to_string()))? {
        if version == release.version {
            continue;
        }
        let Ok(old) = read(&version, Some(&path)) else {
            continue;
        };
        let moved = old
            .artifacts
            .values()
            .any(|a| a.url.as_deref().is_some_and(|u| urls.contains(&u)));
        if moved {
            fs::remove_file(&path).map_err(|e| Problem::file(&path, e.to_string()))?;
            replaced.push(path);
        }
    }

    // The new pin may name files of a newer release of the same version, so
    // what GitHub reports still counts for a file that was not downloaded.
    let downloaded: HashMap<&str, &str> = artifacts
        .iter()
        .flat_map(|a| std::iter::once(&a.file).chain(a.extras.iter().map(|(_, file)| file)))
        .chain(extras.iter().map(|(_, file)| file))
        .map(|file| (file.url.as_str(), file.sha256.as_str()))
        .collect();
    let changed = previous.map_or_else(Vec::new, |pinned| {
        changed(&pinned, |url| {
            downloaded.get(url).copied().or_else(|| checksums.get(url))
        })
    });

    Ok(Outcome::Pinned {
        version: release.version,
        path: pin_path,
        replaced,
        changed,
    })
}

/// Returns the URL and the SHA-256 checksum of each file that `pinned`
/// records.
fn pinned_files(pinned: &Package) -> impl Iterator<Item = (&str, &str)> {
    let extras = pinned
        .artifacts
        .values()
        .flat_map(|a| a.extras.values())
        .chain(pinned.extras.values())
        .map(|e| (&e.url, &e.sha256));
    pinned
        .artifacts
        .values()
        .map(|a| (&a.url, &a.sha256))
        .chain(extras)
        .filter_map(|(url, sha256)| Some((url.as_deref()?, sha256.as_deref()?)))
}

/// Adds what GitHub reports for the files of `pinned` outside the repository
/// it tracks. `checksums` already covers the tracked one.
fn add_other_checksums(checksums: &mut AssetChecksums, pinned: &Package) -> Result<(), String> {
    let tracked = match &pinned.update {
        Update::Github {
            repo, ..
        } => Some(repo),
        Update::Html {
            ..
        } => None,
    };
    let others: BTreeSet<(String, String)> = pinned_files(pinned)
        .filter_map(|(url, _)| GithubAsset::from_url(url))
        .filter(|asset| !tracked.is_some_and(|repo| repo.eq_ignore_ascii_case(&asset.project)))
        .map(|asset| (asset.project, asset.tag))
        .collect();
    for (project, tag) in others {
        checksums.extend(github_releases(&project, Some(&tag))?.1);
    }
    Ok(())
}

/// Returns the files of `pinned` that upstream replaced, where `served` gives
/// the SHA-256 checksum of what a URL serves now, if that is known.
fn changed<'a>(pinned: &Package, served: impl Fn(&str) -> Option<&'a str>) -> Vec<Changed> {
    pinned_files(pinned)
        .filter_map(|(url, old)| {
            let new = served(url)?;
            (!new.eq_ignore_ascii_case(old)).then(|| {
                Changed {
                    url: url.to_owned(),
                    old: old.to_owned(),
                    new: new.to_owned(),
                }
            })
        })
        .collect()
}

/// Whether `version` is a single file name, which a pin file can be named
/// after.
fn is_file_name(version: &str) -> bool {
    !version.is_empty() && !version.contains('/') && version != "." && version != ".."
}

type Fetches = (Vec<PinnedArtifact>, Vec<(String, Fetched)>);

fn fetch_all(package: &Package, release: &Release, scratch: &Path) -> Result<Fetches, String> {
    let mut artifacts = Vec::new();
    for (label, artifact) in &package.artifacts {
        let url = match (&artifact.url, &artifact.asset) {
            (Some(url), _) => url.clone(),
            (None, Some(glob)) => pick_asset(&release.assets, glob)?.to_owned(),
            (None, None) => return Err(format!("artifact `{label}` has no `url` or `asset`")),
        };
        let work = scratch.join(format!("artifact-{}", artifacts.len()));
        fs::create_dir_all(&work).map_err(|e| e.to_string())?;
        let file =
            fetch(&url, &work.join("download")).map_err(|e| format!("artifact `{label}`: {e}"))?;
        let measured = measure(&work.join("download"), artifact, &work.join("extracted"))
            .map_err(|e| format!("artifact `{label}` ({url}): {e}"))?;
        let mut extras = Vec::new();
        for (to, extra) in &artifact.extras {
            let fetched = fetch_extra(extra, &work.join(format!("extra-{}", extras.len())))
                .map_err(|e| format!("artifact `{label}`, extra `{to}`: {e}"))?;
            extras.push((to.clone(), fetched));
        }
        let _ = fs::remove_dir_all(work.join("extracted"));
        artifacts.push(PinnedArtifact {
            label: label.clone(),
            file,
            format: measured.format,
            abi: measured.abi,
            extras,
        });
    }
    let mut extras = Vec::new();
    for (to, extra) in &package.extras {
        let fetched = fetch_extra(extra, &scratch.join(format!("extra-{}", extras.len())))
            .map_err(|e| format!("extra `{to}`: {e}"))?;
        extras.push((to.clone(), fetched));
    }
    Ok((artifacts, extras))
}

/// Finds the current release that `update` describes.
pub fn latest(update: &Update) -> Result<Release, String> {
    find(update, None)
}

/// Finds the release of `update` that becomes `version`. A web page names
/// only its current version, so an older one is not found there.
pub fn release(update: &Update, version: &str) -> Result<Release, String> {
    find(update, Some(version))
}

fn github_releases(
    repo: &str,
    tag: Option<&str>,
) -> Result<(Vec<soar_dl::releasekit::Release>, AssetChecksums), String> {
    forge::fetch_github_releases(repo, tag).map_err(|e| {
        let text = e.to_string();
        if text.contains("HTTP 403") || text.contains("HTTP 429") {
            format!("{RATE_LIMITED}; set GITHUB_TOKEN to raise it ({text})")
        } else {
            format!("fetching the releases of {repo}: {text}")
        }
    })
}

fn find(update: &Update, wanted: Option<&str>) -> Result<Release, String> {
    match update {
        Update::Github {
            repo,
            tag,
            prerelease,
        } => {
            let pattern = whole(tag)?;
            let (releases, checksums) = github_releases(repo, None)?;
            releases
                .iter()
                .filter(|r| *prerelease || !r.is_prerelease())
                .find_map(|r| {
                    let version = pattern.captures(r.tag())?.get(1)?.as_str().to_owned();
                    if wanted.is_some_and(|w| w != version) {
                        return None;
                    }
                    Some(Release {
                        version,
                        date: r.published_at().to_owned(),
                        assets: r
                            .assets()
                            .iter()
                            .map(|a| (a.name().to_owned(), a.url().to_owned()))
                            .collect(),
                        checksums: checksums.clone(),
                    })
                })
                .ok_or_else(|| {
                    match wanted {
                        Some(version) => format!("{repo} has no release of version {version}"),
                        None => format!("no release of {repo} has a tag that matches `{tag}`"),
                    }
                })
        }
        Update::Html {
            url,
            pattern,
        } => {
            let page = get_text(url)?;
            let pattern = Regex::new(pattern).map_err(|e| e.to_string())?;
            let version = pattern
                .captures(&page)
                .and_then(|c| c.get(1))
                .map(|m| m.as_str().to_owned())
                .ok_or_else(|| format!("`{pattern}` matches nothing on {url}"))?;
            if let Some(wanted) = wanted.filter(|w| *w != version) {
                return Err(format!(
                    "{url} names only its current version, {version}, and not {wanted}"
                ));
            }
            Ok(Release {
                version,
                date: now(),
                assets: Vec::new(),
                checksums: AssetChecksums::default(),
            })
        }
    }
}

/// Returns a regular expression that matches `pattern` against a whole
/// text, as stav's `matches` does.
fn whole(pattern: &str) -> Result<Regex, String> {
    Regex::new(&format!("^(?:{pattern})$")).map_err(|e| e.to_string())
}

fn now() -> String {
    jiff::Timestamp::now()
        .strftime("%Y-%m-%dT%H:%M:%SZ")
        .to_string()
}

/// Returns whether the asset `name` signs, verifies or updates another one.
pub(crate) fn is_sidecar(name: &str) -> bool {
    let name = name.to_ascii_lowercase();
    SIDECARS.iter().any(|ext| name.ends_with(ext))
        || name.rsplit_once('.').is_some_and(|(_, ext)| {
            ext.strip_prefix("sha").is_some_and(|rest| {
                rest.chars()
                    .all(|c| c.is_ascii_digit() || c == 's' || c == 'u' || c == 'm')
            })
        })
}

/// Returns the URL of the one asset whose name matches `glob`, ignoring
/// case and sidecar files.
pub fn pick_asset<'a>(assets: &'a [(String, String)], glob: &str) -> Result<&'a str, String> {
    let glob = glob.to_ascii_lowercase();
    let found: Vec<&(String, String)> = assets
        .iter()
        .filter(|(name, _)| !is_sidecar(name))
        .filter(|(name, _)| fast_glob::glob_match(&glob, name.to_ascii_lowercase()))
        .collect();
    match found.as_slice() {
        [(_, url)] => Ok(url),
        [] => Err(format!("no asset matches `{glob}`")),
        many => {
            let names: Vec<&str> = many.iter().map(|(n, _)| n.as_str()).collect();
            Err(format!("`{glob}` matches {}", names.join(", ")))
        }
    }
}

/// Describes the failed request to `url`. GitHub answers 429 once a rate
/// limit is used up, which every later request would meet too, so that is
/// marked for a caller to stop at.
fn refused(url: &str, error: &impl std::fmt::Display) -> String {
    let error = error.to_string();
    if is_github(url) && error.ends_with("http status: 429") {
        format!("{RATE_LIMITED} ({url}: {error})")
    } else {
        format!("{url}: {error}")
    }
}

/// Whether the host of `url` is GitHub's, or one of its subdomains.
fn is_github(url: &str) -> bool {
    let rest = url.split_once("://").map_or(url, |(_, rest)| rest);
    let authority = rest.split(['/', '?', '#']).next().unwrap_or_default();
    let host = authority.rsplit('@').next().unwrap_or_default();
    let host = host
        .split(':')
        .next()
        .unwrap_or_default()
        .to_ascii_lowercase();
    ["github.com", "githubusercontent.com"]
        .iter()
        .any(|domain| host == *domain || host.ends_with(&format!(".{domain}")))
}

/// Downloads `url` to `dest`, hashing it on the way.
pub(crate) fn fetch(url: &str, dest: &Path) -> Result<Fetched, String> {
    let response = SHARED_AGENT.get(url).call().map_err(|e| refused(url, &e))?;
    save(url, response.into_body().into_reader(), dest)
}

fn save(url: &str, mut reader: impl Read, dest: &Path) -> Result<Fetched, String> {
    let mut file = File::create(dest).map_err(|e| e.to_string())?;
    let mut blake3 = blake3::Hasher::new();
    let mut sha256 = Sha256::new();
    let mut size = 0u64;
    let mut buf = vec![0u8; 1 << 16];
    loop {
        let n = reader.read(&mut buf).map_err(|e| format!("{url}: {e}"))?;
        if n == 0 {
            break;
        }
        blake3.update(&buf[..n]);
        sha256.update(&buf[..n]);
        file.write_all(&buf[..n]).map_err(|e| e.to_string())?;
        size += n as u64;
    }
    Ok(Fetched {
        url: url.to_owned(),
        blake3: blake3.finalize().to_hex().to_string(),
        sha256: crate::hex(&sha256.finalize()),
        size,
    })
}

fn get_text(url: &str) -> Result<String, String> {
    SHARED_AGENT
        .get(url)
        .call()
        .map_err(|e| refused(url, &e))?
        .body_mut()
        .with_config()
        .limit(MAX_PAGE)
        .read_to_string()
        .map_err(|e| format!("{url}: {e}"))
}

/// Downloads the extra `extra` to `dest`. A file of a repository is read
/// at the commit its default branch is on now, so the pin never moves.
fn fetch_extra(extra: &Extra, dest: &Path) -> Result<Fetched, String> {
    match (&extra.repo, &extra.path, &extra.url) {
        (Some(repo), Some(path), _) => {
            let commit = head_commit(repo)?;
            let mut failures = Vec::new();
            for url in raw_urls(repo, &commit, path) {
                match fetch_file(&url, dest) {
                    Ok(fetched) => return Ok(fetched),
                    Err(e) => failures.push(e),
                }
            }
            Err(format!(
                "cannot read `{path}` at {commit}: {}",
                failures.join("; ")
            ))
        }
        (_, _, Some(url)) => fetch(url, dest),
        _ => Err("it names no `url`, and no `repo` and `path`".to_owned()),
    }
}

/// Downloads `url` like [`fetch`], refusing a web page, which a forge
/// serves in place of a file it does not have.
fn fetch_file(url: &str, dest: &Path) -> Result<Fetched, String> {
    let response = SHARED_AGENT.get(url).call().map_err(|e| refused(url, &e))?;
    let html = response
        .headers()
        .get("content-type")
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| v.starts_with("text/html"));
    if html {
        return Err(format!("{url}: a web page, not a file"));
    }
    save(url, response.into_body().into_reader(), dest)
}

/// Returns the URLs that may serve the file `path` of the repository
/// `repo` at `commit`, for GitHub, GitLab, Gitea or Forgejo, and cgit.
pub(crate) fn raw_urls(repo: &str, commit: &str, path: &str) -> Vec<String> {
    let repo = repo.trim_end_matches('/').trim_end_matches(".git");
    if let Some(project) = repo.strip_prefix("https://github.com/") {
        return vec![format!(
            "https://raw.githubusercontent.com/{project}/{commit}/{path}"
        )];
    }
    vec![
        format!("{repo}/-/raw/{commit}/{path}"),
        format!("{repo}/raw/commit/{commit}/{path}"),
        format!("{repo}/plain/{path}?id={commit}"),
    ]
}

/// Returns the commit that the default branch of the git repository
/// `repo` is on, read over git's smart HTTP protocol.
fn head_commit(repo: &str) -> Result<String, String> {
    let base = repo.trim_end_matches('/');
    let mut urls = vec![format!("{base}/info/refs?service=git-upload-pack")];
    if !base.ends_with(".git") {
        urls.push(format!("{base}.git/info/refs?service=git-upload-pack"));
    }
    let mut failures = Vec::new();
    for url in urls {
        let body = SHARED_AGENT
            .get(&url)
            .call()
            .map_err(|e| refused(&url, &e))
            .and_then(|mut r| {
                r.body_mut()
                    .with_config()
                    .limit(MAX_PAGE)
                    .read_to_vec()
                    .map_err(|e| format!("{url}: {e}"))
            });
        match body {
            Ok(body) => {
                match head_of(&body) {
                    Some(commit) => return Ok(commit),
                    None => failures.push(format!("{url}: no default branch")),
                }
            }
            Err(e) if e.starts_with(RATE_LIMITED) => return Err(e),
            Err(e) => failures.push(e),
        }
    }
    Err(failures.join("; "))
}

/// Returns the commit of `HEAD` in a ref advertisement of git's smart HTTP
/// protocol.
pub(crate) fn head_of(advertisement: &[u8]) -> Option<String> {
    let mut refs = Vec::new();
    let mut head_target = None;
    let mut rest = advertisement;
    while rest.len() >= 4 {
        let len = usize::from_str_radix(std::str::from_utf8(&rest[..4]).ok()?, 16).ok()?;
        if len == 0 {
            rest = &rest[4..];
            continue;
        }
        if len < 4 || len > rest.len() {
            return None;
        }
        let line = std::str::from_utf8(&rest[4..len])
            .ok()?
            .trim_end_matches('\n');
        rest = &rest[len..];
        if line.starts_with('#') {
            continue;
        }
        let (named, capabilities) = line.split_once('\0').unwrap_or((line, ""));
        if let Some(target) = capabilities
            .split(' ')
            .find_map(|c| c.strip_prefix("symref=HEAD:"))
        {
            head_target = Some(target.to_owned());
        }
        let (commit, name) = named.split_once(' ')?;
        refs.push((commit.to_owned(), name.to_owned()));
    }
    let named = |wanted: &str| {
        refs.iter()
            .find(|(_, n)| n == wanted)
            .map(|(c, _)| c.clone())
    };
    named("HEAD").or_else(|| head_target.as_deref().and_then(named))
}

#[cfg(test)]
#[path = "resolve_tests.rs"]
mod tests;
