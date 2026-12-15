//! The identity of a package installed from a URL.

/// The family of a package downloaded from `url`: its host and the first two
/// directories of its path.
///
/// A new release usually moves to a new URL, so the filename and any
/// directory named after the release are left out. The family then stays the
/// same from one release to the next, and soar replaces the old install. A
/// directory is named after the release when it holds `version` or is itself
/// a dotted version, such as `v1.2.3`. A number without a dot, such as an
/// upload id, is not a release. On a forge, the directories before `releases`
/// name the project and always stay.
///
/// ```
/// use soar_utils::url::url_family;
///
/// let gh = "https://github.com/user/repo/releases/download/v1.2/tool-1.2.AppImage";
/// assert_eq!(url_family(gh, "1.2").as_deref(), Some("github.com.user.repo"));
///
/// let builds = "https://dl.example.com/builds/app-4.2.892-x86_64.AppImage";
/// assert_eq!(url_family(builds, "4.2.892").as_deref(), Some("dl.example.com.builds"));
///
/// let nested = "https://example.com/app/1.2.3/app.AppImage";
/// assert_eq!(url_family(nested, "unknown").as_deref(), Some("example.com.app"));
/// ```
pub fn url_family(url: &str, version: &str) -> Option<String> {
    let url = url.trim().to_lowercase();
    let rest = url
        .strip_prefix("https://")
        .or_else(|| url.strip_prefix("http://"))?;
    let rest = rest.split(['?', '#']).next().unwrap_or(rest);
    let (host, path) = rest.split_once('/')?;

    let mut segments: Vec<&str> = path.split('/').filter(|s| !s.is_empty()).collect();
    segments.pop();

    let project = segments.iter().position(|s| *s == "releases").unwrap_or(0);
    let mut family = host.to_owned();
    for (_, segment) in segments
        .into_iter()
        .enumerate()
        .take_while(|&(i, s)| i < project || !names_release(s, version))
        .take(2)
    {
        family.push('.');
        family.push_str(segment);
    }
    Some(family)
}

/// Whether a directory is named after a release: it is a dotted version
/// itself, or holds `version` as a whole word, with or without a `v`.
fn names_release(segment: &str, version: &str) -> bool {
    let bare = segment.strip_prefix('v').unwrap_or(segment);
    if bare.contains('.')
        && bare.starts_with(|c: char| c.is_ascii_digit())
        && bare.chars().all(|c| c.is_ascii_digit() || c == '.')
    {
        return true;
    }
    if version.is_empty() || !version.starts_with(|c: char| c.is_ascii_digit()) {
        return false;
    }
    let version = version.to_lowercase();
    let part_of_word = |c: char| c.is_ascii_alphanumeric() || c == '.';
    segment.match_indices(&version).any(|(at, _)| {
        let prefix = &segment[..at];
        let before = prefix
            .strip_suffix('v')
            .unwrap_or(prefix)
            .chars()
            .next_back();
        let after = segment[at + version.len()..].chars().next();
        !before.is_some_and(part_of_word) && !after.is_some_and(part_of_word)
    })
}

#[cfg(test)]
#[path = "url_tests.rs"]
mod tests;
