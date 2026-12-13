//! Recipes in `soar.stav`: packages that soar installs from their releases,
//! described as a recipe in a repository describes one.

use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
};

use serde::{Deserialize, Deserializer};
use soar_recipe::{Arch, Artifact, Extra, Update};
use soar_utils::hash::hash_string;
use stav::AttrPath;

use crate::{
    entry::{self, stav_error},
    error::{ConfigError, Result},
    packages::{PackageHooks, PortableConfig, SandboxConfig},
};

/// A `recipe` block, as the program evaluates it.
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct Recipe {
    /// Where releases come from, and how a release becomes a version.
    pub update: Update,
    /// The version the recipe names, or `None` to leave it to soar. Until
    /// soar picks one, the recipe's strings read [`UNRESOLVED`] for it.
    #[serde(deserialize_with = "named_version")]
    pub version: Option<String>,
    /// What the package is, in one line.
    pub description: Option<String>,
    /// The project's web pages.
    pub homepage: Vec<String>,
    /// The downloadable files, by label.
    pub artifacts: BTreeMap<String, Artifact>,
    /// Side files, by the path they are installed to.
    pub extras: BTreeMap<String, Extra>,
    /// The profile to install into.
    pub profile: Option<String>,
    /// Portable directories for the package.
    pub portable: Option<PortableConfig>,
    /// Commands run at stages of an install or a removal.
    pub hooks: Option<PackageHooks>,
    /// How hooks are sandboxed.
    pub sandbox: Option<SandboxConfig>,
    /// Whether the package installs into the system tree.
    pub system: Option<bool>,
    #[serde(skip)]
    origin: Origin,
}

/// What a recipe's version reads before soar picks one. It keeps a path
/// such as `tool/#{self.version}/bin` valid, and makes the lock digest tell
/// apart strings that differ only in where the version goes.
pub const UNRESOLVED: &str = "{version}";

/// Where a recipe was read from, which is not part of what it declares.
#[derive(Debug, Clone, Default)]
struct Origin {
    entry: PathBuf,
    name: String,
}

impl PartialEq for Origin {
    fn eq(&self, _: &Self) -> bool {
        true
    }
}

fn named_version<'de, D: Deserializer<'de>>(d: D) -> std::result::Result<Option<String>, D::Error> {
    let version = String::deserialize(d)?;
    Ok((version != UNRESOLVED).then_some(version))
}

impl Recipe {
    /// Gives the recipe `name`, read from the program whose entry file is
    /// `entry`, what [`Recipe::at`] needs to read it again.
    pub(crate) fn declared(mut self, entry: &Path, name: &str) -> Self {
        self.origin = Origin {
            entry: entry.to_path_buf(),
            name: name.to_owned(),
        };
        self
    }

    /// Returns the recipe as it reads at `version`, which its strings name
    /// as `#{self.version}`. A recipe that names its own version only reads
    /// at that one, since the program no longer says what it was at another.
    pub fn at(&self, version: &str) -> Result<Recipe> {
        if let Some(named) = &self.version {
            if named != version {
                return Err(ConfigError::Custom(format!(
                    "recipe `{}` names version {named}, so it does not say how {version} reads",
                    self.origin.name
                )));
            }
            return Ok(self.clone());
        }
        let Origin {
            entry,
            name,
        } = &self.origin;
        let evaluated = entry::evaluate_recipe_at(entry, name, version)?;
        let path = AttrPath::new(["recipe", name.as_str()]);
        let recipe: Recipe = evaluated.get(&path).map_err(stav_error)?;
        if recipe.version.as_deref() != Some(version) {
            return Err(ConfigError::Custom(format!(
                "recipe `{name}` does not read at version {version}"
            )));
        }
        Ok(recipe.declared(entry, name))
    }

    /// Returns the label and the artifact for `arch`.
    pub fn artifact(&self, arch: Arch) -> Result<(&str, &Artifact)> {
        let mut found = self.artifacts.iter().filter(|(_, a)| a.arch == arch);
        match (found.next(), found.next()) {
            (Some((label, artifact)), None) => Ok((label, artifact)),
            (None, _) => {
                Err(ConfigError::Custom(format!(
                    "recipe `{}` has no artifact for {arch}",
                    self.origin.name
                )))
            }
            (Some((first, _)), Some((second, _))) => {
                Err(ConfigError::Custom(format!(
                    "artifacts `{first}` and `{second}` of recipe `{}` are both for {arch}",
                    self.origin.name
                )))
            }
        }
    }

    /// A digest of what the recipe installs and where, so a lock entry is
    /// only used while that stays as it was.
    pub(crate) fn digest(&self) -> String {
        let text = format!(
            "{:?}\n{:?}\n{:?}\n{:?}\n{:?}",
            self.version, self.update, self.artifacts, self.extras, self.profile
        );
        hash_string(&text)[..16].to_owned()
    }
}

#[cfg(test)]
#[path = "recipe_tests.rs"]
mod tests;
