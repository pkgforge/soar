//! The identity of a package installed from a URL.

/// The family of a package downloaded from `url`: its host and up to two
/// directories of its path, ending before a directory named after the release.
///
/// A new release usually moves to a new URL, so the filename and the release
/// directory are left out. The family then stays the same from one release to
/// the next, and soar replaces the old install. A directory is named after the
/// release when it holds `version` as a whole word, such as `1.2.3`, `v1.2.3`
/// or `app-1.2.3`. A number alone, such as an upload id, is not a release. In a forge release URL, such as
/// `owner/repo/releases/download/<tag>/<asset>`, the directories before the
/// release route always stay.
///
/// A URL with a query keeps its filename and a hash of its path and query in
/// the family, since the query can choose what is downloaded.
///
/// When in doubt, a directory stays in the family. Two releases with two
/// families leave a duplicate install, while two unrelated downloads with one
/// family can make soar replace or remove the wrong one.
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
/// let nested = "https://example.com/app/1.2.3/app-1.2.3.AppImage";
/// assert_eq!(url_family(nested, "1.2.3").as_deref(), Some("example.com.app"));
/// ```
pub fn url_family(url: &str, version: &str) -> Option<String> {
    let url = url.trim();
    let scheme = url.get(..8).unwrap_or(url).to_ascii_lowercase();
    let rest = if scheme.starts_with("https://") {
        &url[8..]
    } else if scheme.starts_with("http://") {
        &url[7..]
    } else {
        return None;
    };
    let rest = rest.split('#').next().unwrap_or(rest);
    // The query keeps its case: a server can tell `Alpha` from `alpha`.
    let (target, query) = rest.split_once('?').unwrap_or((rest, ""));
    let rest = target.to_lowercase();
    let (host, path) = match rest.split_once('/') {
        Some(parts) => parts,
        None if !query.is_empty() => (rest.as_str(), ""),
        None => return None,
    };

    let mut segments: Vec<&str> = path.split('/').filter(|s| !s.is_empty()).collect();
    let endpoint = segments.pop().unwrap_or_default();

    // A forge can serve under a path prefix, so its release route is matched
    // at the end of the path, by its whole shape. The directories before it
    // name the project.
    let project = match segments.as_slice() {
        [project @ .., "releases", "download", _]
        | [project @ .., "releases", "latest", "download"]
        | [project @ .., "-", "releases", _, "downloads"]
            if !project.is_empty() =>
        {
            project.len()
        }
        _ => 0,
    };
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
    // A query can choose the file, as `download?file=tool.AppImage` does, or
    // only sign the request. Which one it does is unknown, so it stays in the
    // family as a hash, which keeps a token out of what soar shows. The path
    // goes into the hash as written, since a server can route `download` and
    // `download/` apart.
    if !query.is_empty() {
        let path = target.split_once('/').map_or("", |(_, path)| path);
        if !endpoint.is_empty() {
            family.push('.');
            family.push_str(endpoint);
        }
        family.push('-');
        family.push_str(&crate::hash::hash_string(&format!("{path}?{query}"))[..12]);
    }
    Some(family)
}

/// Whether a directory is named after a release: it holds `version` as a
/// whole word, with or without a `v`. A number alone is an upload id, even
/// when it equals the version.
fn names_release(segment: &str, version: &str) -> bool {
    if segment.chars().all(|c| c.is_ascii_digit()) {
        return false;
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
