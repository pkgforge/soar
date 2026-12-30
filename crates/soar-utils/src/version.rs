//! Ordering for the version strings repositories actually publish.
//!
//! Comparison is segment-wise: a version is split into runs of digits and runs
//! of non-digits, and matching runs are compared numerically when both are
//! numeric and lexically otherwise. This avoids the two ways a plain string
//! comparison gets it wrong, `10` sorting below `9` and `1.10` below `1.9`.
//!
//! Strict semver is deliberately not used. Most published versions carry a
//! rebuild revision as `-N`, which semver reads as a prerelease and therefore
//! ranks *below* the plain version, the opposite of what it means here. Others
//! (`1.05`, `7.1-2`, `r1287.fef2b38-1`) are not valid semver at all.
//!
//! A version built from a commit hash has no order to recover: hashes carry no
//! time. Those compare equal to each other and below any ordinary version.
//! [`compare_releases`] orders them by the date they were published instead.

use std::cmp::Ordering;

/// Compare two version strings.
///
/// ```
/// use std::cmp::Ordering;
/// use soar_utils::version::compare_versions;
///
/// assert_eq!(compare_versions("10.4.2", "9.0.0"), Ordering::Greater);
/// assert_eq!(compare_versions("1.10.0", "1.9.0"), Ordering::Greater);
/// assert_eq!(compare_versions("1.14.0-2", "1.14.0-1"), Ordering::Greater);
/// assert_eq!(compare_versions("2026.05.24", "2026.05.23"), Ordering::Greater);
/// assert_eq!(compare_versions("v2.0.0", "1.0.0"), Ordering::Greater);
/// assert_eq!(compare_versions("1.0.3-r6", "1.0.3"), Ordering::Greater);
/// ```
pub fn compare_versions(a: &str, b: &str) -> Ordering {
    let (a, b) = (untagged(a), untagged(b));

    // Two commit hashes carry no order at all, and segment rules would invent
    // one, letting an arbitrary hash read as an upgrade or a downgrade. A hash
    // ranks below any ordinary version rather than being compared segment-wise
    // against one, which would leave the ordering intransitive: two hashes
    // equal to each other yet landing on opposite sides of the same tag, which
    // is enough to panic `sort_by`.
    match (is_commit_hash(a), is_commit_hash(b)) {
        (true, true) => return Ordering::Equal,
        (true, false) => return Ordering::Less,
        (false, true) => return Ordering::Greater,
        (false, false) => {}
    }

    let mut left = segments(a);
    let mut right = segments(b);

    loop {
        match (left.next(), right.next()) {
            (None, None) => return Ordering::Equal,
            // A trailing segment means opposite things depending on its
            // shape: a number is a further release (1.2.1 over 1.2, or the
            // rebuild in 1.14.0-1 over 1.14.0), while text is a prerelease
            // (1.2rc and 0.5.7-beta both precede their release).
            (Some(x), None) => return extra_segment_order(x),
            (None, Some(y)) => return extra_segment_order(y).reverse(),
            (Some(x), Some(y)) => {
                match compare_segment(x, y) {
                    Ordering::Equal => continue,
                    other => return other,
                }
            }
        }
    }
}

/// Compare two releases, each a version and the date it was published.
///
/// The versions decide where they can. Where they cannot, as between two
/// commit hashes, the later RFC 3339 date wins. A release with a missing or
/// unreadable date ranks below one with a date, and two such releases are
/// equal.
///
/// ```
/// use std::cmp::Ordering;
/// use soar_utils::version::compare_releases;
///
/// let older = ("f532be3d3", Some("2026-10-22T17:17:34Z"));
/// let newer = ("639a8dfb4", Some("2026-12-02T07:45:22Z"));
/// assert_eq!(compare_releases(newer, older), Ordering::Greater);
/// assert_eq!(compare_releases(("1.0", newer.1), ("2.0", older.1)), Ordering::Less);
/// ```
pub fn compare_releases(a: (&str, Option<&str>), b: (&str, Option<&str>)) -> Ordering {
    let time = |date: Option<&str>| date.and_then(|d| d.parse::<jiff::Timestamp>().ok());
    compare_versions(a.0, b.0).then_with(|| time(a.1).cmp(&time(b.1)))
}

/// Whether `candidate` supersedes `current`.
pub fn is_newer(candidate: &str, current: &str) -> bool {
    compare_versions(candidate, current) == Ordering::Greater
}

/// A version without the `v` a tag is often written with.
///
/// The letter is decoration rather than a segment: `v1.2.3` and `1.2.3` are
/// one release. Left on, it would be compared against the other version's
/// leading digit, and text ranks below numeric, so every tagged version would
/// sort below every bare one whatever the numbers said.
fn untagged(version: &str) -> &str {
    version
        .strip_prefix(['v', 'V'])
        .filter(|rest| rest.starts_with(|c: char| c.is_ascii_digit()))
        .unwrap_or(version)
}

/// Whether a version carries an order at all.
///
/// One built from a commit hash does not: hashes carry no time, so two of them
/// compare equal and neither can ever supersede the other. Choosing between
/// such builds takes something the version does not hold, such as the checksum
/// of the artifact each one names.
pub fn is_ordered(version: &str) -> bool {
    !is_commit_hash(version)
}

/// Whether a version is nothing but a commit hash.
///
/// Requires a letter, so a long run of digits stays a version: 20260412 is a
/// date, not a hash.
fn is_commit_hash(version: &str) -> bool {
    version.len() >= 7
        && version.len() <= 40
        && version.chars().all(|c| c.is_ascii_hexdigit())
        && version.chars().any(|c| c.is_ascii_alphabetic())
}

/// How a version compares against one that stopped earlier, judged by the
/// first segment the longer one carries alone.
fn extra_segment_order(segment: &str) -> Ordering {
    if segment.starts_with(|c: char| c.is_ascii_digit()) {
        Ordering::Greater
    } else {
        Ordering::Less
    }
}

fn compare_segment(a: &str, b: &str) -> Ordering {
    let is_number = |segment: &str| segment.starts_with(|c: char| c.is_ascii_digit());
    match (is_number(a), is_number(b)) {
        // Compared as digits, since a number too large for an integer would
        // otherwise count as text and leave the ordering intransitive.
        (true, true) => {
            let (a, b) = (a.trim_start_matches('0'), b.trim_start_matches('0'));
            a.len().cmp(&b.len()).then_with(|| a.cmp(b))
        }
        // A numeric segment outranks a textual one, so 1.2 beats 1.2rc.
        (true, false) => Ordering::Greater,
        (false, true) => Ordering::Less,
        (false, false) => a.cmp(b),
    }
}

/// Split a version into runs of digits and runs of everything else,
/// discarding the separators between them.
fn segments(version: &str) -> impl Iterator<Item = &str> {
    let mut rest = version;
    std::iter::from_fn(move || {
        loop {
            let mut after_dash = false;
            while let Some(c) = rest.chars().next() {
                if c.is_ascii_alphanumeric() {
                    break;
                }
                after_dash |= c == '-';
                rest = &rest[c.len_utf8()..];
            }
            if rest.is_empty() {
                return None;
            }
            let numeric = rest.starts_with(|c: char| c.is_ascii_digit());
            let end = rest
                .find(|c: char| c.is_ascii_digit() != numeric || !c.is_ascii_alphanumeric())
                .unwrap_or(rest.len());
            let (seg, tail) = rest.split_at(end);
            rest = tail;

            // `-r6` is the sixth build of a release, which `-6` already says.
            // Dropping the letter lets both take the one path, rather than
            // this one reading as a prerelease and ranking below the release
            // it is a rebuild of.
            if after_dash
                && seg.eq_ignore_ascii_case("r")
                && rest.starts_with(|c: char| c.is_ascii_digit())
            {
                continue;
            }

            return Some(seg);
        }
    })
}

#[cfg(test)]
#[path = "version_tests.rs"]
mod tests;
