//! Release fetching from git forges.

use std::{
    cell::RefCell,
    collections::HashMap,
    fmt,
    rc::Rc,
    sync::{LazyLock, PoisonError, RwLock},
};

use percent_encoding::percent_decode_str;
use releasekit::{
    Forge as _, Release,
    client::{HeaderMap, HttpClient, Response},
    platform::{GitHub, GitLab, Gitea},
};

use crate::{
    error::{DownloadError, describe_request_error},
    http_client::SHARED_AGENT,
};

const CODEBERG_URL: &str = "https://codeberg.org";

/// Release notes are prose, and a long history of them outgrows the default
/// body limit.
const MAX_RESPONSE_SIZE: u64 = 32 * 1024 * 1024;

/// The environment variable holding the token for each Gitea or Forgejo host.
static INSTANCE_TOKEN_VARS: LazyLock<RwLock<HashMap<String, String>>> =
    LazyLock::new(|| RwLock::new(HashMap::new()));

/// Declares which environment variable holds the token for each Gitea or
/// Forgejo host, keyed by host and, where the instance uses one, port.
///
/// Nothing else is ever sent a token. GitHub, GitLab and Codeberg each run on
/// one known host, so their variables can be read directly, but a Gitea or
/// Forgejo instance is whatever host names itself one: a URL soar was handed
/// rather than asked for could otherwise collect the credential meant for
/// somewhere else.
pub fn set_instance_token_vars(vars: HashMap<String, String>) {
    let mut tokens = INSTANCE_TOKEN_VARS
        .write()
        .unwrap_or_else(PoisonError::into_inner);
    *tokens = vars
        .into_iter()
        .map(|(host, var)| (host.trim().to_ascii_lowercase(), var))
        .collect();
}

/// The variable holding `instance`'s token, where one was declared.
///
/// An `http://` instance has none: a token is not worth sending in the clear.
fn instance_token_var(instance: &str) -> Option<String> {
    let authority = instance.strip_prefix("https://")?;
    let authority = authority
        .split_once('/')
        .map_or(authority, |(authority, _)| authority)
        .to_ascii_lowercase();

    INSTANCE_TOKEN_VARS
        .read()
        .unwrap_or_else(PoisonError::into_inner)
        .get(&authority)
        .cloned()
}

/// A git forge soar can fetch releases from.
///
/// Gitea and Forgejo are the same API, so one variant covers both.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Forge {
    /// github.com.
    GitHub,
    /// gitlab.com.
    GitLab,
    /// codeberg.org.
    Codeberg,
    /// A Gitea or Forgejo instance, named by its base URL.
    Gitea {
        /// Base URL of the instance, such as `https://git.example.com`.
        instance: String,
    },
}

impl Forge {
    /// Fetches the releases of `project`, or the single release `tag` names.
    ///
    /// `project` is `owner/repo`, or a numeric project id on GitLab.
    pub fn fetch_releases(
        &self,
        project: &str,
        tag: Option<&str>,
    ) -> Result<Vec<Release>, DownloadError> {
        let releases = match self {
            Self::GitHub => {
                GitHub::new(SoarClient)
                    .with_token_from_env(&["GITHUB_TOKEN", "GH_TOKEN"])
                    .fetch_releases(project, tag)
            }
            Self::GitLab => {
                GitLab::new(SoarClient)
                    .with_token_from_env(&["GITLAB_TOKEN", "GL_TOKEN"])
                    .fetch_releases(project, tag)
            }
            Self::Codeberg => {
                Gitea::new(SoarClient, CODEBERG_URL)
                    .with_token_from_env(&["CODEBERG_TOKEN"])
                    .fetch_releases(project, tag)
            }
            Self::Gitea {
                instance,
            } => {
                let mut gitea = Gitea::new(SoarClient, instance);
                if let Some(ref var) = instance_token_var(instance) {
                    gitea = gitea.with_token_from_env(&[var]);
                }
                gitea.fetch_releases(project, tag)
            }
        };

        releases.map_err(Into::into)
    }
}

impl fmt::Display for Forge {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::GitHub => f.write_str("GitHub"),
            Self::GitLab => f.write_str("GitLab"),
            Self::Codeberg => f.write_str("Codeberg"),
            Self::Gitea {
                instance,
            } => write!(f, "{instance}"),
        }
    }
}

/// A file of a GitHub release.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GithubAsset {
    /// The project, as `owner/repo` in lowercase.
    pub project: String,
    /// The tag of the release.
    pub tag: String,
    /// The name of the file, in lowercase.
    pub name: String,
}

impl GithubAsset {
    /// Reads the download URL of a release file. `None` for any other URL.
    ///
    /// GitHub ignores the letter case of a project and of a file name, but not
    /// that of a tag.
    pub fn from_url(url: &str) -> Option<Self> {
        let url = url.split(['?', '#']).next()?;
        let (project, asset) = url
            .strip_prefix("https://github.com/")?
            .split_once("/releases/download/")?;
        let (tag, name) = asset.rsplit_once('/')?;
        let decode = |text| percent_decode_str(text).decode_utf8().ok();
        Some(Self {
            project: project.to_ascii_lowercase(),
            tag: decode(tag)?.into_owned(),
            name: decode(name)?.to_ascii_lowercase(),
        })
    }
}

/// The SHA-256 checksums that GitHub reports for release files, by the project
/// and tag of a release, and by file name in it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AssetChecksums(HashMap<(String, String), HashMap<String, String>>);

impl AssetChecksums {
    /// Reads the checksums out of an API response that describes a release of
    /// `project` or a list of them. They are kept under the name that was
    /// asked for, since a renamed project answers with its new one. GitHub
    /// reports none for a file uploaded before it began to calculate them.
    pub fn from_response(project: &str, body: &str) -> Self {
        let Ok(body) = serde_json::from_str::<serde_json::Value>(body) else {
            return Self::default();
        };
        let releases = body.as_array().map_or(std::slice::from_ref(&body), |r| r);
        Self(
            releases
                .iter()
                .filter_map(|release| {
                    let tag = release["tag_name"].as_str()?;
                    let files = release["assets"]
                        .as_array()?
                        .iter()
                        .filter_map(|asset| {
                            let sha256 = asset["digest"].as_str()?.strip_prefix("sha256:")?;
                            let name = asset["name"].as_str()?.to_ascii_lowercase();
                            Some((name, sha256.to_ascii_lowercase()))
                        })
                        .collect();
                    Some(((project.to_ascii_lowercase(), tag.to_owned()), files))
                })
                .collect(),
        )
    }

    /// Whether the release that `asset` belongs to was read, even when GitHub
    /// reports no checksum for the file.
    pub fn covers(&self, asset: &GithubAsset) -> bool {
        self.0
            .contains_key(&(asset.project.clone(), asset.tag.clone()))
    }

    /// The checksum of the file at `url`, in lowercase hexadecimal.
    pub fn get(&self, url: &str) -> Option<&str> {
        let GithubAsset {
            project,
            tag,
            name,
        } = GithubAsset::from_url(url)?;
        self.0.get(&(project, tag))?.get(&name).map(String::as_str)
    }

    /// Adds the checksums of `other`.
    pub fn extend(&mut self, other: Self) {
        self.0.extend(other.0);
    }
}

/// Fetches the releases of the GitHub `project`, or the single release `tag`
/// names, with the checksums GitHub reports for their assets. Both come out
/// of one request.
pub fn fetch_github_releases(
    project: &str,
    tag: Option<&str>,
) -> Result<(Vec<Release>, AssetChecksums), DownloadError> {
    let client = KeepsBody::default();
    let releases = GitHub::new(client.clone())
        .with_token_from_env(&["GITHUB_TOKEN", "GH_TOKEN"])
        .fetch_releases(project, tag)?;
    let checksums = AssetChecksums::from_response(project, &client.body.borrow());
    Ok((releases, checksums))
}

/// Keeps the last response, for the fields that `releasekit` does not read.
#[derive(Clone, Default)]
struct KeepsBody {
    body: Rc<RefCell<String>>,
}

impl HttpClient for KeepsBody {
    fn get(&self, url: &str, headers: &HeaderMap) -> releasekit::error::Result<Response> {
        let response = SoarClient.get(url, headers)?;
        self.body.borrow_mut().clone_from(&response.body);
        Ok(response)
    }
}

/// The HTTP backend forge requests go out through, so they carry whatever
/// proxy, user agent and timeout soar is configured with.
#[derive(Clone)]
struct SoarClient;

impl HttpClient for SoarClient {
    fn get(&self, url: &str, headers: &HeaderMap) -> releasekit::error::Result<Response> {
        let mut req = SHARED_AGENT.get(url);
        for (key, value) in headers.iter() {
            req = req.header(key, value);
        }

        let mut resp = req.call().map_err(|err| {
            match err {
                ureq::Error::StatusCode(status) => {
                    releasekit::Error::Http {
                        status,
                        url: url.to_string(),
                    }
                }
                other => releasekit::Error::Network(describe_request_error(&other, url)),
            }
        })?;

        let status = resp.status().as_u16();
        if !resp.status().is_success() {
            return Err(releasekit::Error::Http {
                status,
                url: url.to_string(),
            });
        }

        let body = resp
            .body_mut()
            .with_config()
            .limit(MAX_RESPONSE_SIZE)
            .read_to_string()
            .map_err(|err| releasekit::Error::Network(err.to_string()))?;

        Ok(Response {
            status,
            body,
        })
    }
}

#[cfg(test)]
#[path = "forge_tests.rs"]
mod tests;
