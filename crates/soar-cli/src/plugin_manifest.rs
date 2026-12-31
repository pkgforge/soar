//! The manifest describing how to drive this soar.
//!
//! A frontend that shells out to soar needs to know which arguments to pass and
//! how to read what comes back. Shipping that description in the binary keeps
//! the two from falling out of step.

/// The manifest, with the placeholder version and profiles that
/// [`manifest`] replaces.
const TEMPLATE: &str = include_str!("plugin_manifest.stav");

/// The line in [`TEMPLATE`] naming this soar's version.
const VERSION_LINE: &str = "let soar_version = \"0.0.0\"";

/// The line in [`TEMPLATE`] naming this machine's profiles.
const PROFILES_LINE: &str = "let profiles = [\"default\"]";

/// Describes soar's commands as this build accepts them.
///
/// `{selector}`, `{name}`, `{query}`, `{url}`, `{enabled}`, `{key}` and
/// `{value}` are the only substitutions a caller makes; `selector` says how to
/// build the first from a package's fields. `profiles` are the ones this
/// machine has, which is why the manifest is generated rather than shipped as
/// a file.
pub fn manifest(profiles: &[String]) -> String {
    let profiles = profiles
        .iter()
        .map(|profile| format!("{profile:?}"))
        .collect::<Vec<_>>()
        .join(", ");

    TEMPLATE
        .replacen(
            VERSION_LINE,
            &format!("let soar_version = {:?}", env!("CARGO_PKG_VERSION")),
            1,
        )
        .replacen(PROFILES_LINE, &format!("let profiles = [{profiles}]"), 1)
}

#[cfg(test)]
#[path = "plugin_manifest_tests.rs"]
mod tests;
