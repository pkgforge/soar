---
title: Configuration Examples
description: Complete soar.stav configurations, from a short package list to recipes generated from data, packages built from source and a recipe repository of your own.
---

# Configuration Examples

Each example on this page is a complete configuration. Put its files in
`~/.config/soar/` and run `soar apply --dry-run` to see what it does. The
examples start small and add one idea at a time.
[Declarative Package Management](./declarative.md) and
[Configuration](./configuration.md) describe each field.

## A Starting Point

A few settings, a list of packages from soarpkgs, and one package from the
GitHub releases of a project:

```stav
settings {
  parallel    = 4
  completions = [bash, zsh, fish]
}

# Packages from soarpkgs, by name. `@` holds a package at one version.
packages = [bat, fd, jq, ripgrep@16.0.0, yt-dlp]

# A package from the GitHub releases of a project. `goarch` names the
# architecture as Go tools do, such as `amd64`.
package gh {
  github        = "cli/cli"
  asset_pattern = "gh_*_linux_#{goarch(self.arch)}.tar.gz"
}
```

Soar records what it installs in `soar.lock.stav`, beside `soar.stav`. Keep
both files together, for example in a dotfiles repository, and every machine
installs the same versions.

## One File for Every Machine

`let` gives a value a name, `if` keeps or drops a group of declarations, and
`match` selects a value. With them, one configuration serves several
machines:

::: code-group

```stav [soar.stav]
import "soar/host" as host

# Turn groups of packages on and off.
let desktop = true
let work    = false

settings {
  parallel = match self.arch {
    aarch64 => 2
    _       => 4
  }
}

# Work tools install into their own tree.
profile work {
  root = "~/work/soar"
}

packages = [bat, fd, ripgrep]

if desktop {
  include "./desktop.stav"
}

if work {
  package k9s     { profile = "work" }
  package lazygit { profile = "work" }
}

# An `if` cannot read `self`, so it tests `host.arch`.
if host.arch == x86_64 {
  packages = [hyperfine]
}
```

```stav [desktop.stav]
packages = [btop]

# Obsidian keeps its data beside its other XDG data, not in ~/.config.
package obsidian {
  portable { path = "${XDG_DATA_HOME}/obsidian" }
}
```

:::

- `include` adds what another file declares. In an `if`, it adds the file
  only when the condition is true.
- `packages` can be set once in each body. The body of an `if` is a separate
  body, so it can add to the list.
- An `if` condition cannot read `self`. Import `soar/host` and test
  `host.arch`. In a value, `match self.arch` works.
- A package with `profile = "work"` installs into the tree of the `work`
  profile. See [Profiles](./profiles.md).

## Sharing Code Between Files

A file that you `include` is a part of the configuration. It can declare
packages and settings, but not types or functions. Put those in a library: a
file that you `import` under a name. Here, a library turns a GitHub
repository into a whole package:

::: code-group

```stav [soar.stav]
packages = [bat, jq]

include "./rust-tools.stav"
```

```stav [rust-tools.stav]
# Rust tools that publish a static musl build with each GitHub release.

import "./lib/releases.stav" as releases

let tools: Map<Str, Str> = {
  dust = "bootandy/dust",
  eza  = "eza-community/eza",
  sd   = "chmln/sd",
  xh   = "ducaale/xh",
}

package = {for name in keys(tools) -> name = releases.musl(tools[name], name)}
```

```stav [lib/releases.stav]
# Helpers for projects that publish their builds as GitHub releases.

import "soar/host" as host

## The target triple of a static musl build.
fn triple(a: Arch) -> Str = match a {
  x86_64  => "x86_64-unknown-linux-musl"
  aarch64 => "aarch64-unknown-linux-musl"
  riscv64 => "riscv64gc-unknown-linux-musl"
}

## A package from the GitHub releases of `repo`, from the static musl
## build for this machine, that links the executable `bin`.
fn musl(repo: Str, bin: Str) -> Package = Package {
  github        = repo
  asset_pattern = "*#{triple(host.arch)}.tar.gz"
  binaries      = [BinaryMapping { source = bin }]
}
```

:::

- `releases.musl` returns a `Package`, so one call declares a package.
- `{for name in keys(tools) -> name = ...}` makes a map with one package for
  each tool. Set as `package`, the map declares all of them.
- A library can import `soar/host` too. `host.arch` is the architecture that
  soar runs on.
- A `##` comment documents the declaration below it. Editors with the stav
  language server show it. See [Editor Support](./configuration.md#editor-support).

## Recipes From a List

A [recipe](./declarative.md#recipes) installs a package that no repository
has. It tells soar where the releases come from and what to install from the
download for each architecture. Soar finds the newest release, and the lock
records its version and checksum.

Here a list of tools becomes one recipe for each tool. The library gives the
list its types. `Layout` is a sum type: the archive of a tool is `flat` or
`nested`.

::: code-group

```stav [catalogue.stav]
# A small repository written as data. Each entry becomes a recipe: soar
# finds the newest GitHub release, installs the static musl build for this
# machine, and locks its checksum in soar.lock.stav.

import "soar/host" as host
import "./lib/tools.stav" as tools

let catalogue: List<tools.Tool> = [
  tools.Tool { name = "eza", repo = "eza-community/eza", asset = "eza_" },
  tools.Tool {
    name  = "just"
    repo  = "casey/just"
    asset = "just-*-"
    files = {
      "just.1"                 = "share/man/man1/just.1",
      "completions/just.bash"  = "share/bash-completion/completions/just",
      "completions/just.zsh"   = "share/zsh/site-functions/_just",
      "completions/just.fish"  = "share/fish/vendor_completions.d/just.fish",
    }
  },
  tools.Tool {
    name   = "sd"
    repo   = "chmln/sd"
    asset  = "sd-v*-"
    layout = nested
    files  = {
      "sd.1"                 = "share/man/man1/sd.1",
      "completions/sd.bash"  = "share/bash-completion/completions/sd",
      "completions/_sd"      = "share/zsh/site-functions/_sd",
      "completions/sd.fish"  = "share/fish/vendor_completions.d/sd.fish",
    }
  },
  tools.Tool {
    name   = "xh"
    repo   = "ducaale/xh"
    asset  = "xh-v*-"
    layout = nested
    files  = {
      "doc/xh.1"             = "share/man/man1/xh.1",
      "completions/xh.bash"  = "share/bash-completion/completions/xh",
      "completions/_xh"      = "share/zsh/site-functions/_xh",
      "completions/xh.fish"  = "share/fish/vendor_completions.d/xh.fish",
    }
  },
]

for tool in catalogue {
  recipe "#{tool.name}" {
    update      = github(repo = tool.repo)
    description = "#{tool.name}, from the releases of #{tool.repo}"
    homepage    = ["https://github.com/#{tool.repo}"]

    artifact main {
      arch    = host.arch
      asset   = "#{tool.asset}#{tools.musl(self.arch)}.tar.gz"
      root    = match tool.layout {
        flat   => ""
        nested => "#{tool.name}-v#{self.version}-#{tools.musl(self.arch)}"
      }
      install = union({ "#{tool.name}" = "bin/#{tool.name}" }, tool.files)
    }
  }
}
```

```stav [lib/tools.stav]
# Recipes for Rust tools that publish static musl builds with their
# GitHub releases.

## Where a project puts its files in the release archive.
type Layout =
  ## Everything sits at the top of the archive.
  | flat
  ## One directory named `<name>-v<version>-<target>` holds everything.
  | nested

## A Rust tool that publishes a static musl build with its releases.
struct Tool {
  name:   Str
  repo:   Str
  ## The asset for x86_64, as a glob. `*` stands for the version, and the
  ## target triple follows the name and version.
  asset:  Str
  layout: Layout = flat
  ## More files from the archive, by where they go in the package. soar
  ## links man pages and completions under `share/`.
  files:  Map<Str, Str> = {}
}

## The target triple of a static musl build.
fn musl(a: Arch) -> Str = match a {
  x86_64  => "x86_64-unknown-linux-musl"
  aarch64 => "aarch64-unknown-linux-musl"
  riscv64 => "riscv64gc-unknown-linux-musl"
}
```

:::

- A `for` loop can declare blocks. Each pass declares one `recipe`, with the
  name of the tool as its label.
- A variant such as `nested` is written without its type. Stav finds the type
  from the place the value goes, here the `layout` field of `Tool`.
- `union` merges two maps. The man pages and completions go below `share/`
  in the package, and soar links them where `man` and your shells find them.
  It links completions for the shells in `settings.completions`.

## Building From Source

A package with a `build` block runs shell commands after soar unpacks the
download. Here a library turns a GitHub repository into a package that cargo
builds from the source tarball of a tag:

::: code-group

```stav [build.stav]
import "./lib/cargo.stav" as cargo

# One release, held to the BLAKE3 checksum of its source tarball. Soar
# refuses a tarball that changed.
package.ripgrep = cargo.package(cargo.Crate {
  repo    = "BurntSushi/ripgrep"
  version = "16.0.0"
  bsum    = "4c3335b72754bdb04ad4db34468df1c14d16e7050625fc8b0fa3c31cd3d8fb17"
  bins    = ["rg"]
  extras  = [
    "bin/rg --generate man > share/man/man1/rg.1",
    "bin/rg --generate complete-bash > share/bash-completion/completions/rg",
    "bin/rg --generate complete-zsh > share/zsh/site-functions/_rg",
    "bin/rg --generate complete-fish > share/fish/vendor_completions.d/rg.fish",
  ]
})

# The newest release. The lock keeps the version that was built until
# `soar update` builds a newer one.
package.fd = cargo.package(cargo.Crate {
  repo       = "sharkdp/fd"
  tag_prefix = "v"
  bins       = ["fd"]
  extras     = [
    "cp doc/fd.1 share/man/man1/fd.1",
    "bin/fd --gen-completions bash > share/bash-completion/completions/fd",
    "bin/fd --gen-completions zsh > share/zsh/site-functions/_fd",
    "bin/fd --gen-completions fish > share/fish/vendor_completions.d/fd.fish",
  ]
})
```

```stav [lib/cargo.stav]
# Builds Rust projects from the source tarballs of their GitHub tags.

## A Rust project to build from a GitHub tag.
struct Crate {
  ## The GitHub repository, as `owner/name`.
  repo:       Str
  ## The version to build. Leave it out to follow the newest release.
  version:    Option<Str>
  ## What the tag puts before the version, such as `v`.
  tag_prefix: Str = ""
  ## The BLAKE3 checksum of the source tarball of `version`.
  bsum:       Option<Str>
  ## The executables that cargo builds.
  bins:       List<Str>
  features:   List<Str> = []
  ## Commands that run after the build, in the source tree. The new
  ## executables are in `bin/`. Man pages and completions go below `share/`.
  extras:     List<Str> = []
}

## A command that prints the newest version. It asks git, not the GitHub
## API, which limits requests without a token. A tag with more after the
## version, such as `-rc1`, does not count.
fn latest(c: Crate) -> Str =
  "git ls-remote --tags --refs https://github.com/#{c.repo} | sed -n 's|.*refs/tags/#{c.tag_prefix}\\([0-9][0-9.]*\\)$|\\1|p' | sort -V | tail -n 1"

## The cargo option that turns on the features of `c`.
fn feature_flag(c: Crate) -> Str =
  if nonEmpty(c.features) { " --features #{join(c.features, ",")}" } else { "" }

## Soar runs each command in its own shell, in the source tree. Cargo reads
## `.cargo/config.toml` in every parent directory, and the sandbox does not
## let the build read `~/.cargo`. So the first command copies the source to
## a temporary directory and builds there, with your toolchain but a private
## CARGO_HOME. Your cargo configuration and registry token stay out of the
## build. The last command removes everything except `bin/`, `share/` and
## the files of soar.
fn build_steps(c: Crate) -> List<Str> = flatten([
  [
    join([
      "set -eu",
      "cargo=\"$HOME/.cargo/bin/cargo\"",
      "pkg=\"$PWD\"",
      "src=$(mktemp -d)",
      "trap 'rm -rf \"$src\"' EXIT",
      "cp -R . \"$src/crate\"",
      "cd \"$src/crate\"",
      "export CARGO_HOME=\"$src/cargo\" CARGO_TARGET_DIR=\"$src/target\" RUSTC_WRAPPER=",
      "\"$cargo\" build --release --locked -j \"$NPROC\"#{feature_flag(c)}",
      "for bin in #{join(c.bins, " ")}; do install -Dm755 \"$CARGO_TARGET_DIR/release/$bin\" \"$pkg/bin/$bin\"; done",
    ], "\n"),
    "mkdir -p share/man/man1 share/bash-completion/completions share/zsh/site-functions share/fish/vendor_completions.d",
  ],
  c.extras,
  ["find . -mindepth 1 -maxdepth 1 ! -name bin ! -name share ! -name '.soar*' -exec rm -rf {} +"],
])

## A package that builds `c` in the Landlock sandbox of soar. The build can
## read the toolchain and reach crates.io, but not the rest of your home.
fn package(c: Crate) -> Package = Package {
  version         = c.version
  url             = "https://github.com/#{c.repo}/archive/refs/tags/#{c.tag_prefix}{version}.tar.gz"
  bsum            = c.bsum
  version_command = if c.version == none { latest(c) } else { none }
  binaries        = map(c.bins, fn(bin) = BinaryMapping { source = "bin/#{bin}" })
  build = Build {
    commands     = build_steps(c)
    dependencies = ["cargo", "cc", "git"]
  }
  sandbox = Sandbox {
    network = true
    fs_read = ["~/.cargo/bin", "~/.rustup"]
  }
  hooks = Hooks {
    post_install = join(map(c.bins, fn(bin) = "\"$INSTALL_DIR/bin/#{bin}\" --version"), " && ")
  }
}
```

:::

- When an archive holds a single directory, soar installs the contents of
  that directory. The build commands start in the source tree.
- Soar puts the version in place of `{version}` in `url`. For `fd`, the
  `version_command` finds the version. It runs only when soar resolves the
  package, and the lock keeps the result.
- The build commands can read `INSTALL_DIR`, `PKG_NAME`, `PKG_VERSION` and
  `NPROC`. See [Build From Source](./declarative.md#build-from-source).
- The build runs in the Landlock [sandbox](./declarative.md#sandbox). It can
  read the system directories, `~/.cargo/bin` and `~/.rustup`, and it can
  write only in the package directory and `/tmp`. `network = true` lets cargo
  download crates, and needs Linux 6.7 or later.
- If `CARGO_HOME` or `RUSTUP_HOME` names another directory, use that
  directory in `fs_read` and in the `cargo=` line. Soar expands variables in
  `fs_read`, but a variable that is not set stops the build.
- `RUSTC_WRAPPER=` turns off a compiler cache such as sccache, which the
  sandbox does not let the build use.
- The `post_install` hook runs each new executable once, so an executable
  that does not run fails the install. A package that fails does not stop
  the others. `soar apply` names it and exits with status 1.

## A Recipe Repository of Your Own

A recipe repository keeps one directory for each package, with its recipe and
a pin of its current release. `soar recipe` writes and checks the recipes,
and writes the index that soar reads as a repository. Start with
`maintainers.stav`, which names the maintainers:

```stav
maintainer me {
  name   = "Your Name"
  github = "your-github-name"
}
```

`soar recipe new` writes a recipe for a project that publishes builds on
GitHub. Then it pins the current release: it downloads each artifact and
records its checksum and size in `packages/<name>/<version>.pin.stav`.

```sh
mkdir ~/soar-recipes
cd ~/soar-recipes
soar recipe new bat sharkdp/bat -m me
soar recipe new hyperfine sharkdp/hyperfine -m me
soar recipe interface
```

`soar recipe interface` writes the files that editors use to check the
recipes. You can also write a recipe yourself, such as
`packages/dust/package.stav`. A recipe can declare functions, and a `for`
loop can declare its artifacts:

```stav
name        = "dust"
description = "A more intuitive version of du, written in Rust."
homepage    = ["https://github.com/bootandy/dust"]
license     = "Apache-2.0"
maintainer  = [me]

update github { repo = "bootandy/dust" }

## The target triple of the static musl build of dust.
fn musl(a: Arch) -> Str = match a {
  x86_64  => "x86_64-unknown-linux-musl"
  aarch64 => "aarch64-unknown-linux-musl"
  riscv64 => "riscv64gc-unknown-linux-musl"
}

let arches: List<Arch> = [x86_64, aarch64]

for arch in arches {
  artifact "#{arch}" {
    arch    = arch
    asset   = "dust-v#{self.version}-#{musl(arch)}.tar.gz"
    root    = "dust-v#{self.version}-#{musl(arch)}"
    install = { dust = "bin/dust" }
  }
}
```

Pin it, check the repository and write an index for each architecture:

```sh
soar recipe resolve dust
soar recipe check
soar recipe index --arch x86_64-linux -o dist/x86_64-linux.json
soar recipe index --arch aarch64-linux -o dist/aarch64-linux.json
```

- A recipe can import only files in its own directory or below it. Each
  package directory is complete in itself.
- `soar recipe resolve` pins the newest release again. Write the index again
  after it.
- A project sometimes replaces the files of a release without a new version.
  For files on GitHub, `soar recipe resolve` compares the checksums GitHub
  reports with the pinned ones. It pins a replaced file again and prints both
  checksums. Find out why the file changed before you publish the new pin.

## Putting It Together

This `soar.stav` uses the recipe repository, the catalogue and the source
builds above:

```stav
settings {
  parallel      = 4
  sync_interval = "6h"
  completions   = [bash, zsh, fish]
}

# Hooks and builds run under Landlock, and fail rather than run without it.
defaults {
  sandbox { require = true }
}

# Your own recipe repository. Soar reads the index for its architecture.
repository mine {
  url           = "~/soar-recipes/dist/#{self.arch}-linux.json"
  priority      = 10
  sync_interval = "always"
}

for name in ["bat", "dust", "hyperfine"] {
  package "#{name}" { repo = "mine" }
}

include "./catalogue.stav"

# Source builds need a Rust toolchain and take a while. Turn them off here,
# and `soar apply --prune` removes them.
let build_from_source = true

if build_from_source {
  include "./build.stav"
}
```

- A repository `url` can be a path. `#{self.arch}` selects the index for the
  architecture that soar runs on.
- `priority = 10` puts the repository before soarpkgs, which has the same
  packages. `sync_interval = "always"` reads the index on every command, so
  a new index takes effect at once.
- A `for` loop declares a `package` block for each name.
- `soar apply` installs all nine packages.

## Things to Know About Stav

- A file that you `include` cannot declare types, structs or functions. Put
  them in a library and `import` it.
- Each body can set `packages` once.
- Stav has no spread for lists. `flatten([a, b])` joins lists, and
  `union(a, b)` merges maps.
- A variant needs a known type. `let arches: List<Arch> = [x86_64, aarch64]`
  works, but `[x86_64, aarch64]` without a type is an unknown name.
- An `if` condition cannot read `self`. A `match` in a value can.
- `#{...}` puts a stav value in a string. Soar fills `{version}` without the
  `#`, and the shell expands `$VAR` in commands.
- An `include` or `import` path starts at the directory of the file it is in.
  Included files must be in the directory of `soar.stav` or below it.
