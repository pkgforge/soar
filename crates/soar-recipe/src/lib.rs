#![warn(missing_docs)]

//! Package recipes for soar, written in [stav](https://docs.rs/stav).
//!
//! A package lives in a directory of its own. `package.stav` is written by
//! people and says what the package is, where its releases come from and how
//! to install one. Each `<version>.pin.stav` is written by `soar recipe resolve`
//! and records what was downloaded for that version: URLs, hashes, sizes and
//! what each file needs from the host.
//!
//! A pinned version is evaluated as one stav program whose entry files are
//! `package.stav` and the pin, so the two merge: a pin that disagrees with
//! the recipe is a conflict, not a silent override.

use std::{
    collections::{BTreeMap, BTreeSet},
    fs, io,
    path::{Path, PathBuf},
};

use repo::PACKAGES_DIR;
use serde::Deserialize;
use stav::{
    AttrPath, Diagnostics, Evaluated, Host, HostModule, HostValues, ImportRoot, Limits, Loader,
    RootSpec, Source, SymbolType, Value, ValueSource,
};

pub mod check;
pub mod create;
mod elf;
pub mod index;
pub mod measure;
pub mod repo;
pub mod resolve;
mod symbols;
pub mod verify;
mod write;

/// The file a package's recipe is written in.
pub const PACKAGE_FILE: &str = "package.stav";

/// The file at the root of a repository that lists its maintainers.
pub const MAINTAINERS_FILE: &str = "maintainers.stav";

/// The suffix of a pin file, after the version it pins.
pub const PIN_SUFFIX: &str = ".pin.stav";

/// The types and helpers of a recipe that soar's own configuration shares:
/// architectures, update sources, artifacts and extras.
pub const TYPES: &str = include_str!("types.stav");

/// The schema of a recipe in a repository, in scope after [`TYPES`].
pub const PRELUDE: &str = include_str!("prelude.stav");

/// The schema of `maintainers.stav`.
pub const MAINTAINERS_PRELUDE: &str = include_str!("maintainers.stav");

const RELEASE_MODULE: &str = "soar/release";

/// The names a repository defines, which its recipes may refer to.
#[derive(Debug, Clone, Default)]
pub struct Known {
    /// Every package, by the name of its directory.
    pub packages: Vec<String>,
    /// Every maintainer id in `maintainers.stav`.
    pub maintainers: Vec<String>,
}

/// Returns a host for recipes that reads them with `loader`, where `known`
/// holds the only packages and maintainers that a recipe may name.
/// Dependencies, maintainers and categories outside their lists are
/// refused when a recipe is checked.
pub fn host(loader: impl Loader + 'static, known: Known) -> Host {
    let mut host = Host::new(loader);
    host.prelude.push(Source::new("soar/types.stav", TYPES));
    host.prelude.push(Source::new("soar/prelude.stav", PRELUDE));
    host.implicit_parts.push(Source::new(
        "soar/release.stav",
        format!("import \"{RELEASE_MODULE}\" as release\n\nversion = release.version\n"),
    ));
    host.host_modules.push(HostModule {
        path: RELEASE_MODULE.to_owned(),
        source: "## The version being evaluated.\nlet version: Str = \"0\"\n".to_owned(),
    });
    host.symbols = vec![
        SymbolType {
            name: "Pkg".to_owned(),
            words: true,
            strings: true,
            constructor: "pkg".to_owned(),
            complete: true,
            parse: symbols::package,
            values: known.packages,
            values_from: Some(ValueSource::Paths {
                pattern: format!("../{PACKAGES_DIR}/*/{PACKAGE_FILE}"),
            }),
        },
        SymbolType {
            name: "Maintainer".to_owned(),
            words: true,
            strings: true,
            constructor: "maintainer".to_owned(),
            complete: true,
            parse: symbols::listed,
            values: known.maintainers,
            values_from: Some(ValueSource::Labels {
                file: format!("../{MAINTAINERS_FILE}"),
                kind: "maintainer".to_owned(),
            }),
        },
        SymbolType {
            name: "License".to_owned(),
            words: false,
            strings: true,
            constructor: "license".to_owned(),
            complete: false,
            parse: symbols::license,
            values: Vec::new(),
            values_from: None,
        },
        SymbolType {
            name: "Category".to_owned(),
            words: true,
            strings: true,
            constructor: "category".to_owned(),
            complete: true,
            parse: symbols::listed,
            values: symbols::CATEGORIES
                .iter()
                .map(|c| (*c).to_owned())
                .collect(),
            values_from: None,
        },
    ];
    host
}

/// Returns a host for `maintainers.stav` that reads it with `loader`.
fn maintainers_host(loader: impl Loader + 'static) -> Host {
    let mut host = Host::new(loader);
    host.prelude
        .push(Source::new("soar/maintainers.stav", MAINTAINERS_PRELUDE));
    host
}

/// Returns the root `name` of the files `entries`, which may not set one
/// attribute twice in one body.
fn root_spec(name: &str, entries: Vec<PathBuf>, imports: Vec<ImportRoot>) -> RootSpec {
    let mut spec = RootSpec::new(name, entries, imports);
    spec.unique_attributes = true;
    spec
}

/// Returns a host for recipes on disk, where `known` holds the only
/// packages and maintainers that a recipe may name.
pub fn disk_host(known: Known) -> Host {
    host(stav_caps::DiskLoader::default(), known)
}

/// Where a repository keeps the host interfaces that editors and `stav
/// check` read, relative to its root.
pub const INTERFACE_DIR: &str = "interface";

/// Returns the host interfaces that editors and `stav check` use to check a
/// repository as soar does, as file names in [`INTERFACE_DIR`] and texts:
/// one for recipes and pins, and one for `maintainers.stav`. They read the
/// packages and maintainer ids from the repository itself, so they only
/// change when soar does.
pub fn interfaces() -> [(&'static str, String); 2] {
    let package = disk_host(Known::default())
        .interface(&root_spec("Package", Vec::new(), Vec::new()))
        .expect("the recipe host has an interface");
    let maintainers = maintainers_host(stav_caps::DiskLoader::default())
        .interface(&root_spec("Maintainers", Vec::new(), Vec::new()))
        .expect("the maintainers host has an interface");
    [("package.stav", package), ("maintainers.stav", maintainers)]
}

/// Returns the pinned versions in the package directory `dir`, with the
/// path of each pin file, in no particular order.
pub fn pins(dir: &Path) -> io::Result<Vec<(String, PathBuf)>> {
    let mut found = Vec::new();
    for entry in fs::read_dir(dir)? {
        let path = entry?.path();
        let name = path.file_name().and_then(|n| n.to_str());
        if let Some(version) = name.and_then(|n| n.strip_suffix(PIN_SUFFIX)) {
            found.push((version.to_owned(), path.clone()));
        }
    }
    Ok(found)
}

/// Evaluates the recipe in `dir` for `version`, merged with the pin file
/// `pin` when one is given.
pub fn evaluate(
    host: &Host,
    dir: &Path,
    version: &str,
    pin: Option<&Path>,
) -> Result<Evaluated, Diagnostics> {
    let mut entries = vec![dir.join(PACKAGE_FILE)];
    entries.extend(pin.map(Path::to_path_buf));
    let root = root_spec("Package", entries, vec![ImportRoot::new(dir)]);
    let values = HostValues::new().with(RELEASE_MODULE, "version", Value::Str(version.to_owned()));
    stav::check(host, &root)?.eval_with(&Limits::default(), &values)
}

/// Returns the package that `evaluated` holds.
pub fn package(evaluated: &Evaluated) -> Result<Package, Diagnostics> {
    evaluated.get(&AttrPath::root())
}

/// Returns the maintainers listed in the `maintainers.stav` of the
/// repository at `repo`, read with `loader`, by id.
pub fn maintainers(
    loader: impl Loader + 'static,
    repo: &Path,
) -> Result<BTreeMap<String, Person>, Diagnostics> {
    let host = maintainers_host(loader);
    let root = root_spec(
        "Maintainers",
        vec![repo.join(MAINTAINERS_FILE)],
        vec![ImportRoot::new(repo)],
    );
    stav::check(&host, &root)?
        .eval(&Limits::default())?
        .get(&AttrPath::new(["maintainers"]))
}

/// A CPU architecture that soar installs for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Arch {
    /// 64-bit x86.
    X86_64,
    /// 64-bit ARM.
    Aarch64,
    /// 64-bit RISC-V.
    Riscv64,
}

impl Arch {
    /// Every architecture, in declaration order.
    pub const ALL: [Arch; 3] = [Arch::X86_64, Arch::Aarch64, Arch::Riscv64];

    /// Returns the name recipes use for the architecture.
    pub fn name(self) -> &'static str {
        match self {
            Self::X86_64 => "x86_64",
            Self::Aarch64 => "aarch64",
            Self::Riscv64 => "riscv64",
        }
    }

    /// Returns the architecture of a soar platform such as `x86_64-linux`,
    /// or of a bare name such as `x86_64`.
    pub fn from_platform(platform: &str) -> Option<Self> {
        let name = platform.split('-').next()?;
        Self::ALL.into_iter().find(|a| a.name() == name)
    }
}

impl std::fmt::Display for Arch {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.name())
    }
}

/// Returns `bytes` as lowercase hexadecimal.
pub(crate) fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// What an artifact needs from the host to run.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Abi {
    /// Has no program interpreter, so it runs on any Linux kernel.
    Static,
    /// Is linked dynamically against musl.
    Musl,
    /// Is linked dynamically against glibc.
    Glibc {
        /// The oldest glibc version that has every symbol version it needs.
        min: String,
    },
    /// Carries its own loader and libraries, as an anylinux AppImage or a
    /// onelf does.
    Bundled,
}

/// What an artifact installs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Format {
    /// Plain executables, whether the file is one, is compressed, or is an
    /// archive that `install` takes them out of.
    Binary,
    /// An AppImage.
    Appimage,
    /// A onelf bundle.
    Onelf,
}

/// Where releases come from, and how a release becomes a version.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Update {
    /// The releases of a GitHub repository.
    Github {
        /// The repository, as `owner/name`.
        repo: String,
        /// A regular expression that a release tag must match whole. Its
        /// first capture group is the version.
        tag: String,
        /// Whether pre-releases count as releases.
        prerelease: bool,
    },
    /// A web page that names the current version.
    Html {
        /// The page.
        url: String,
        /// A regular expression whose first capture group is the version.
        pattern: String,
    },
}

/// One downloadable file of a release, for one architecture.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Artifact {
    /// The architecture the file runs on.
    pub arch: Arch,
    /// The download. A recipe computes it from the version, or a pin
    /// records the asset that `asset` picked.
    pub url: Option<String>,
    /// A glob, ignoring case, that picks exactly one asset of the release.
    pub asset: Option<String>,
    /// The directory inside the archive that the paths of `install` start
    /// from.
    pub root: String,
    /// Paths in the archive, relative to `root`, and where they are
    /// installed. A directory is installed with everything below it.
    pub install: BTreeMap<String, String>,
    /// Where a single-file artifact is installed, when it is not simply the
    /// package's command.
    pub install_as: Option<String>,
    /// Symbolic links to create, from the link to the target written into
    /// it.
    pub links: BTreeMap<String, String>,
    /// Packages this artifact needs at run time, besides those of its
    /// package.
    pub depends: BTreeSet<String>,
    /// Side files for this artifact alone, by the path they are installed
    /// to.
    pub extras: BTreeMap<String, Extra>,
    /// How the file is packed, as `soar recipe resolve` measured it.
    pub format: Option<Format>,
    /// What the file needs from the host, as `soar recipe resolve` measured
    /// it.
    pub abi: Option<Abi>,
    /// The BLAKE3 hash of the file, which soar verifies the download
    /// against.
    pub blake3: Option<String>,
    /// The SHA-256 hash of the file, which forges report, so it can be
    /// checked against them.
    pub sha256: Option<String>,
    /// The size of the file in bytes.
    pub size: Option<u64>,
}

/// A file that the artifact does not carry, such as a licence.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Extra {
    /// A forge repository whose `path` `soar recipe resolve` pins to a
    /// commit.
    pub repo: Option<String>,
    /// The path of the file in `repo`.
    pub path: Option<String>,
    /// The download.
    pub url: Option<String>,
    /// The BLAKE3 hash of the file.
    pub blake3: Option<String>,
    /// The SHA-256 hash of the file.
    pub sha256: Option<String>,
}

/// Someone who looks after packages.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Person {
    /// The name the person goes by.
    pub name: String,
    /// An address to write to.
    pub email: Option<String>,
    /// The GitHub login, which pull requests mention.
    pub github: Option<String>,
}

/// A package, as one version of it evaluates.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Package {
    /// The name, which is also the name of its directory.
    pub name: String,
    /// What the package is, in one line.
    pub description: String,
    /// The project's web pages.
    pub homepage: Vec<String>,
    /// An SPDX license expression.
    pub license: String,
    /// freedesktop.org menu categories.
    pub category: BTreeSet<String>,
    /// The ids of its maintainers in `maintainers.stav`.
    pub maintainer: BTreeSet<String>,
    /// Names of the project on repology.org.
    pub repology: Vec<String>,
    /// What a user must have or do on the host for the package to work.
    pub note: Vec<String>,
    /// Why the package cannot be installed, when it cannot.
    pub disabled: Option<String>,
    /// Where releases come from.
    pub update: Update,
    /// Where the source code lives.
    pub source: Option<String>,
    /// Packages that every artifact needs at run time.
    pub depends: BTreeSet<String>,
    /// The version evaluated.
    pub version: String,
    /// When the release was published.
    pub date: Option<String>,
    /// The downloadable files, by label.
    pub artifacts: BTreeMap<String, Artifact>,
    /// Side files, by the path they are installed to.
    pub extras: BTreeMap<String, Extra>,
}

#[cfg(test)]
#[path = "lib_tests.rs"]
mod tests;
