use std::sync::LazyLock;

use percent_encoding::percent_decode_str;
use regex::Regex;
use url::Url;

#[derive(Debug)]
pub enum PlatformUrl {
    Github {
        project: String,
        tag: Option<String>,
    },
    Gitlab {
        project: String,
        tag: Option<String>,
    },
    Codeberg {
        project: String,
        tag: Option<String>,
    },
    Gitea {
        instance: String,
        project: String,
        tag: Option<String>,
    },
    Oci {
        reference: String,
    },
    Direct {
        url: String,
    },
}

static GITHUB_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^(?i)(?:https?://)?(?:github(?:\.com)?[:/])([^/@]+/[^/@]+)(?:@([^\r\n]+))?$")
        .expect("unable to compile github release regex")
});

static GITLAB_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"^(?i)(?:https?://)?(?:gitlab(?:\.com)?[:/])((?:\d+)|(?:[^/@]+(?:/[^/@]+)*))(?:@([^\r\n]+))?$",
    )
    .expect("unable to compile gitlab release regex")
});

static CODEBERG_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^(?i)(?:https?://)?(?:codeberg(?:\.org)?[:/])([^/@]+/[^/@]+)(?:@([^\r\n]+))?$")
        .expect("unable to compile codeberg release regex")
});

impl PlatformUrl {
    /// Classifies an input string as a platform URL and returns the corresponding `PlatformUrl` variant.
    ///
    /// This inspects the input URL (or reference) and returns:
    /// - `Oci` when the normalized string starts with `ghcr.io/` (treated as an OCI reference).
    /// - `Github` when it matches the GitHub repository pattern, extracting project and optional tag.
    /// - `Codeberg` when it matches the Codeberg repository pattern.
    /// - `Gitea` when it is prefixed `gitea:` or `forgejo:`, which is what names an
    ///   instance soar cannot recognize from its host alone.
    /// - `Gitlab` when it matches the GitLab repository pattern, extracting project and optional tag
    ///   (except when the project looks like an API path or contains `/-/`, which is treated as `Direct`).
    /// - `Direct` when the input parses as a valid URL with a scheme and host.
    ///
    /// Returns `None` if the input cannot be classified or parsed as a valid URL.
    ///
    /// # Examples
    ///
    /// ```
    /// use soar_dl::platform::PlatformUrl;
    ///
    /// // OCI reference
    /// let _ = PlatformUrl::parse("ghcr.io/myorg/myimage:latest").unwrap();
    ///
    /// // GitHub repo
    /// let _ = PlatformUrl::parse("https://github.com/owner/repo/releases/tag/v1.0").unwrap();
    ///
    /// // Direct URL
    /// let _ = PlatformUrl::parse("https://example.com/resource").unwrap();
    /// ```
    pub fn parse(url: impl AsRef<str>) -> Option<Self> {
        let url = url.as_ref();

        let normalized = url
            .trim_start_matches("https://")
            .trim_start_matches("http://");
        if normalized.starts_with("ghcr.io/") {
            return Some(Self::Oci {
                reference: normalized.to_string(),
            });
        }

        if let Some((instance, project, tag)) = parse_gitea_target(url, true) {
            return Some(Self::Gitea {
                instance,
                project,
                tag,
            });
        }

        if let Some((project, tag)) = Self::parse_repo(&GITHUB_RE, url) {
            return Some(Self::Github {
                project,
                tag,
            });
        }

        if let Some((project, tag)) = Self::parse_repo(&CODEBERG_RE, url) {
            return Some(Self::Codeberg {
                project,
                tag,
            });
        }

        if let Some((project, tag)) = Self::parse_repo(&GITLAB_RE, url) {
            if project.starts_with("api/") || project.contains("/-/") {
                return Url::parse(url).ok().map(|_| {
                    Self::Direct {
                        url: url.to_string(),
                    }
                });
            }
            return Some(Self::Gitlab {
                project,
                tag,
            });
        }

        Url::parse(url)
            .ok()
            .filter(|u| !u.scheme().is_empty() && u.host().is_some())
            .map(|_| {
                Self::Direct {
                    url: url.to_string(),
                }
            })
    }

    /// Extracts a repository project path and an optional tag from `url` using `re`.
    ///
    /// The returned `project` is the first capture group as a `String`. The optional `tag`
    /// is taken from the second capture group (if present), with surrounding quotes and
    /// spaces removed and URI-decoded. Returns `None` if the regex does not match.
    fn parse_repo(re: &Regex, url: &str) -> Option<(String, Option<String>)> {
        let caps = re.captures(url)?;
        let project = caps.get(1)?.as_str().to_string();
        let tag = caps.get(2).and_then(|m| clean_tag(m.as_str()));

        Some((project, tag))
    }
}

/// A tag as the publisher spells it, out of how a URL had to carry it.
fn clean_tag(raw: &str) -> Option<String> {
    let trimmed = raw.trim_matches(&['\'', '"', ' '][..]);
    if trimmed.is_empty() {
        return None;
    }
    percent_decode_str(trimmed)
        .decode_utf8()
        .ok()
        .map(|cow| cow.into_owned())
}

/// A Gitea or Forgejo target as its instance, the project on it and an
/// optional tag.
///
/// A bare instance URL looks exactly like a direct download link, so
/// `require_prefix` asks for the explicit `gitea:` or `forgejo:` marker. A
/// value passed to `--gitea` already says which forge it is and does not need
/// one.
///
/// The last two path segments name the project, so an instance served under a
/// path prefix parses the same as one served at the root.
///
/// # Examples
///
/// ```
/// use soar_dl::platform::parse_gitea_target;
///
/// let (instance, project, tag) =
///     parse_gitea_target("gitea:git.example.com/owner/repo@v1.0", true).unwrap();
/// assert_eq!(instance, "https://git.example.com");
/// assert_eq!(project, "owner/repo");
/// assert_eq!(tag.as_deref(), Some("v1.0"));
/// ```
pub fn parse_gitea_target(
    input: &str,
    require_prefix: bool,
) -> Option<(String, String, Option<String>)> {
    let target = input.trim();
    let stripped =
        strip_prefix_ci(target, "gitea:").or_else(|| strip_prefix_ci(target, "forgejo:"));
    if require_prefix && stripped.is_none() {
        return None;
    }
    let target = stripped.unwrap_or(target);

    let (scheme, rest) = match strip_prefix_ci(target, "https://") {
        Some(rest) => ("https://", rest),
        None => {
            match strip_prefix_ci(target, "http://") {
                Some(rest) => ("http://", rest),
                None => ("https://", target),
            }
        }
    };

    let last_segment = rest.rfind('/').map(|idx| idx + 1).unwrap_or(0);
    let (rest, tag) = match rest[last_segment..].split_once('@') {
        Some((repo, tag)) => (&rest[..last_segment + repo.len()], clean_tag(tag)),
        None => (rest, None),
    };

    let (head, repo) = rest.rsplit_once('/')?;
    let (base, owner) = head.rsplit_once('/')?;
    if base.is_empty() || owner.is_empty() || repo.is_empty() || base.contains('@') {
        return None;
    }

    Some((format!("{scheme}{base}"), format!("{owner}/{repo}"), tag))
}

fn strip_prefix_ci<'a>(input: &'a str, prefix: &str) -> Option<&'a str> {
    input
        .get(..prefix.len())
        .filter(|head| head.eq_ignore_ascii_case(prefix))
        .map(|head| &input[head.len()..])
}

#[cfg(test)]
#[path = "platform_tests.rs"]
mod tests;
