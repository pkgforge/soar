---
title: Configuration
description: Reference for soar's settings in soar.stav, its repositories and profiles, environment variables, and common fixes.
---

# Configuration

Soar reads its settings from `~/.config/soar/soar.stav`, the same file that
declares the packages it keeps installed (see
[Declarative Package Management](./declarative.md)). The file is written in
[stav](https://docs.rs/stav), a typed configuration language. Every block is
optional. Without the file, or without any settings in it, soar uses its
defaults.

::: tip Quick Start
Run `soar defconfig` to write a `soar.stav` that documents every setting.
:::

::: warning
`config.toml` still works, but it is deprecated and a future release stops
reading it. Run `soar config --migrate` to move it into `soar.stav`. See
[Moving From config.toml](#moving-from-config-toml).
:::

## Where Soar Looks

| Mode | File |
|------|------|
| User | `~/.config/soar/soar.stav`, or the file `SOAR_CONFIG` or `-c` names |
| System (`--system`) | `/etc/soar/soar.stav`, or the file `SOAR_SYSTEM_CONFIG` names |

Soar [expands paths](#paths) in `-c`, `SOAR_CONFIG`, `SOAR_PACKAGES_CONFIG`
and their system equivalents. For example, single quotes in
`export SOAR_CONFIG='${XDG_CONFIG_HOME}/soar/work.stav'` leave the expansion to
soar. A path that does not end in `.stav` is read as a deprecated TOML file.

## An Example

```stav
settings {
  parallel      = 2
  sync_interval = "6h"

  paths {
    bin = "~/.local/bin"
  }

  display {
    progress = minimal
  }
}

profile work {
  root = "~/work/soar"
}

repository example {
  url    = "https://example.com/metadata.sdb.zstd"
  pubkey = "RWQ..."
}
```

[Configuration Examples](./examples.md) shows settings, profiles and
repositories together with packages.

## Settings

The `settings` block holds how soar works. Each field shows its default.

| Field | Type | Default | Description |
|-------|------|---------|-------------|
| `profile` | String | `"default"` | The profile commands use when `--profile` names none |
| `parallel` | Integer, 1 to 64 | `4` | How many packages install at the same time |
| `connections` | Integer, 1 to 64 | `8` | How many connections each download opens. More than one splits a file into parts when the server supports ranges and supplies a strong ETag |
| `ghcr_connections` | Integer, 1 to 64 | `8` | How many parts of a GHCR package download at the same time |
| `search_limit` | Integer, 1 or more | `20` | How many results a search shows |
| `sync_interval` | String | `"3h"` | How long repository metadata stays fresh. A repository can set its own |
| `verify_signatures` | Boolean | not set | Whether repository metadata must be signed. A repository can set its own |
| `desktop_integration` | Boolean | not set | Whether packages get desktop entries and icons. A repository can set its own. Packages installed from a URL or a local file follow this value. See [What an Install Links](./install.md#what-an-install-links) |
| `completions` | List of `bash`, `zsh`, `fish` | auto | The shells to link package completions for. Defaults to those whose completion directory exists |
| `paths` | Block | | Where soar keeps its files, below |
| `display` | Block | | How soar shows its output, below |
| `forge_tokens` | Map | `{}` | The token variable for each Gitea or Forgejo host. See [Forge Rate Limits](#forge-rate-limits) |

`sync_interval` takes a duration such as `"30m"`, `"6h"` or `"1d"`. It also
takes `"always"` to sync on every command, `"never"`, and `"auto"`, which is
three hours.

When `verify_signatures` is not set anywhere, soar checks the metadata of each
repository that has a `pubkey`. `true` makes a repository without a `pubkey` an
error, and `false` turns the check off.

### Paths

A path that is not set lies under the root of the profile that
`settings.profile` names. For the built-in `default` profile, this root is
`~/.local/share/soar`, or `/opt/soar` in system mode. There are two
exceptions. The cache lies under the root of the profile in use. Desktop
entries go to `$XDG_DATA_HOME/applications`, usually
`~/.local/share/applications`, or to `/usr/local/share/applications` in
system mode.

In `settings.paths` and a profile's `root` and `packages`, `~/bin`, `$HOME/bin`
and `${HOME}/bin` mean the same thing. Soar expands variables once, when it
uses the path, without changing your file. Relative paths start at the current
working directory. An undefined variable is an error unless it has a fallback
(`HOME`, `XDG_CONFIG_HOME`, `XDG_DATA_HOME` or `XDG_CACHE_HOME`).

| Field | Default | Description |
|-------|---------|-------------|
| `bin` | `<root>/bin` | The directory of the links to installed executables |
| `cache` | `<root>/cache` | The download cache |
| `db` | `<root>/db` | The directory of the database of installed packages |
| `desktop` | the one desktops read | The directory of desktop entries |
| `repositories` | `<root>/repos` | The directory of repository metadata |
| `portable` | `<root>/portable-dirs` | The directory that portable packages keep their data in. Only AppImage, FlatImage, RunImage and Wrappe packages use it |

Add the `bin` directory to your `PATH`:

```sh
export PATH="$HOME/.local/share/soar/bin:$PATH"
```

### Display

| Field | Default | Description |
|-------|---------|-------------|
| `progress` | `modern` | The progress bar: `modern`, `classic` or `minimal` |
| `icons` | `true` | Show Unicode icons |
| `spinners` | `true` | Show animated spinners |

`progress` is a word, not a string:

```stav
settings {
  display {
    progress = classic
    icons    = false
  }
}
```

## Profiles

A `profile` block declares a separate tree of installed packages. The block
label is the name of the profile. The `default` profile always exists, so a
block for it only changes it.

A profile has its own packages and cache directories. All profiles share the
bin directory, the database, the repository metadata and the portable data
directory. These come from the root of the profile that `settings { profile }`
names, unless `settings.paths` or an environment variable sets them.

| Field | Default | Description |
|-------|---------|-------------|
| `root` | `~/.local/share/soar`, or `/opt/soar` in system mode | The directory that holds the profile's packages and cache |
| `packages` | `<root>/packages` | Where the profile keeps packages |

```stav
settings {
  profile = "work"
}

profile work {
  root = "~/work/soar"
}
```

See [Profiles](./profiles.md) for how to use them.

## Repositories

::: tip
`soar repo add/update/remove` do not yet change `soar.stav`. Edit its
`repository` blocks instead. See [Repository Management](./repo.md).
:::

A `repository` block declares a source of package metadata. The block label is
the name of the repository. It must not be `local`, and it must be usable as a
directory name.

For local metadata, `url` accepts a [path](#paths) starting with `/`, `.`, `~`
or `$`, or a path after `file://`, such as `file://${HOME}/repo/metadata.json`.
Soar does not expand variables in HTTP or HTTPS URLs.

| Field | Default | Description |
|-------|---------|-------------|
| `url` | none | The URL of the metadata. A built-in repository needs none |
| `pubkey` | none | The minisign key that signs the metadata |
| `enabled` | `true` | `false` turns the repository off |
| `priority` | `0` | When several repositories have a package, soar takes it from the one with the highest priority. Repositories with the same priority go by name |
| `verify_signatures` | from `settings` | Whether the metadata must be signed |
| `desktop_integration` | from `settings`, else `true` | Whether packages get desktop entries and icons |
| `sync_interval` | from `settings` | How long the metadata stays fresh |

A value that a repository sets wins over the one in `settings`, so `settings`
gives the default for every repository:

```stav
settings {
  sync_interval = "1d"
}

repository example {
  url           = "https://example.com/metadata.sdb.zstd"
  sync_interval = "1h"
}
```

### The Built-In Repository

`soarpkgs`, the unified package repository, is always declared on the
platforms it publishes for: aarch64, riscv64 and x86_64 Linux. It needs no
`url` or `pubkey`, its signatures are checked, and its packages get desktop
entries. A repository that you declare is added beside it. To turn it off:

```stav
repository soarpkgs {
  enabled = false
}
```

## Splitting Into Files

Settings can live in any file of the program, like packages do. `include` adds
what another file below the directory of `soar.stav` declares:

```stav
include "./settings.stav"
include "./repositories.stav"
```

## Settings by Architecture

A setting can depend on the architecture soar runs on. In a value, `match` on
`self.arch`:

```stav
settings {
  parallel = match self.arch {
    aarch64 => 2
    _       => 4
  }
}
```

An `if` condition cannot use `self`. Import the `soar/host` module and test its
`arch` instead:

```stav
import "soar/host" as host

if host.arch == aarch64 {
  settings {
    connections = 4
  }
}
```

## Editor Support

Editors with the stav language server, and `stav check`, can check
`soar.stav` with soar's schema. They show type errors as you type, the
documentation of each setting, and completions for package names and
versions. They do not evaluate the program, so soar can still refuse a file
that they accept: for example, a package name that is not valid, or an
`include` of a file outside the directory of `soar.stav`.

soar keeps this working on its own. When it refreshes the repository metadata,
it writes a description of its schema, a host interface, to
`~/.local/share/stav/hosts/soar.stav`. It writes the file again when the
schema changes with a new soar, and when a repository changes, is turned on or
is turned off. In system mode, root writes `soar/system.stav` to
`/usr/local/share/stav/hosts/` instead.

A file `stav.host` beside `soar.stav` tells editors which interface to use:

```stav
host = "soar"
```

`soar defconfig` and `soar config --migrate` write this file beside the
default `soar.stav` when it is not there. In system mode it names
`soar/system`. It applies to every stav file in the directory and below, so a
file that you include is checked too. `soar.lock.stav` names its own interface
in its first line.

## Managing Configuration

::: code-group

```sh [View]
soar config
```

```sh [Edit]
soar config -e
```

```sh [Custom path]
soar -c /path/to/soar.stav [subcommand]
```

```sh [Write a default file]
soar defconfig
```

:::

`soar config` prints the file soar reads its settings from. `soar config -e`
opens it in `$EDITOR`, or in the editor you name, as in `soar config -e nano`.
It opens the file even when the file does not load, so a mistake can always be
fixed.

`soar defconfig` writes `soar.stav` with every setting written out in comments.
`soar defconfig -r soarpkgs` names the built-in repositories to keep, and
turns the others off. It refuses to run when `soar.stav` already exists, or
when a `config.toml` or `packages.toml` beside it would conflict with it.

## Changing One Setting

```sh
soar config get settings.parallel
soar config set settings.parallel 2
soar config set settings.paths.bin ~/bin
soar config set repository.soarpkgs.enabled false
soar config unset settings.parallel
```

A setting is named by its path, such as `settings.display.progress` or
`repository.extra.url`. A key that is not a plain word is quoted:
`settings.forge_tokens."git.example.com"`. `soar config get` prints the value
with its default applied, and prints JSON with `--json`.

soar changes only a value that is written out in full, in a block or as
`key = value`. It does not change a value that the program computes, such as
one in a `match`, a `let` or a function, or one inside a map or struct
literal such as `forge_tokens = { ... }`. soar shows where such a value is, so
that you can edit it there.

`soar config set` reads the value as the type the setting has, so `2` is a
number, `false` a boolean, `minimal` a progress style, and `~/bin` or `6h` a
string. It changes the value where your files declare it, even in an included
file. When nothing declares it yet, soar adds it to the block it belongs in, or
adds a new block to `soar.stav`. `soar config unset` removes the declaration,
so the setting has its default again. Nothing else in your files changes, and a
file that `stav fmt` formatted stays formatted.

Soar evaluates the whole program with the change before it writes anything. It
refuses a change that would not load, that something else overrides, or that
would edit a value your files compute, such as one inside a `match`, and it
names the place to edit by hand.

## Moving From config.toml

`config.toml` and `packages.toml` still work. Soar warns each time it reads
one, and a future release stops reading them.

```sh
soar config --migrate
```

This moves `config.toml` and `packages.toml` into `soar.stav`. Settings that
have their default values are left out. When `soar.stav` already declares
packages, the settings are added at its end. Before anything moves, soar reads
the new `soar.stav` back and checks that it gives the same settings and
packages as the TOML files. If it does not, soar stops and changes nothing.
soar also stops when a TOML file changes during the migration, and when a
`config.toml` or `packages.toml` that it does not move would still be read
after it.
Each TOML file is kept beside `soar.stav` with `.bak` added to its name. In
system mode, `soar --system config --migrate` moves the files in `/etc/soar`.

While both files exist, soar reads settings from `config.toml` until
`soar.stav` declares any. A `soar.stav` with `settings`, `profile` or
`repository` blocks beside a `config.toml` is an error, so keep only one of
them. The same goes for packages in `soar.stav` beside a `packages.toml`.

| `config.toml` | `soar.stav` |
|---------------|-------------|
| `default_profile` | `settings { profile }` |
| `parallel_limit` | `settings { parallel }` |
| `download_concurrency` | `settings { connections }` |
| `ghcr_concurrency` | `settings { ghcr_connections }` |
| `search_limit` | `settings { search_limit }` |
| `sync_interval` | `settings { sync_interval }` |
| `signature_verification` | `settings { verify_signatures }` |
| `desktop_integration` | `settings { desktop_integration }` |
| `completions` | `settings { completions }` |
| `bin_path`, `cache_path`, `db_path`, `desktop_path` | `settings { paths { bin, cache, db, desktop } }` |
| `repositories_path`, `portable_dirs` | `settings { paths { repositories, portable } }` |
| `[display] progress_style` | `settings { display { progress } }` |
| `[display] icons`, `spinners` | `settings { display { icons, spinners } }` |
| `[forge_tokens]` | `settings { forge_tokens }` |
| `[profile.X] root_path` | `profile X { root }` |
| `[profile.X] packages_path` | `profile X { packages }` |
| `[[repositories]]` with `name = "X"` | `repository X { ... }` |
| `signature_verification` of a repository | `verify_signatures` of a `repository` block |

Two settings have no equivalent and are left out. `parallel = false` never
had an effect. Set `parallel = 1` to install one package at a time.
`cross_repo_updates` was never implemented.

`install_patterns` and the `pkg_id` of a package are deprecated, and
`soar.stav` does not have them. soar still applies them, so the migration
stops when it finds one. Remove it from the TOML file, or replace `pkg_id`
with `family`, and run the migration again. In `packages.toml`, soar writes the
version of a `version_command` or forge package back into the file. When that
version is the one installed, the migration moves it into `soar.lock.stav`, so
the next `soar apply` installs nothing new. Otherwise the version stays in
`soar.stav`, and soar does not change it from then on. A version that pins the
package always stays.

The lock records the install for the architecture of the machine that ran the
migration. If you share `soar.stav` with a machine of another architecture,
`soar apply` there installs the newest release of a package whose version
moved into the lock. To keep that machine at the old version, write the
version back into its declaration in `soar.stav`.

In `config.toml`, `sync_interval`, `desktop_integration` and a `false`
`signature_verification` overrode the value of every repository. In
`soar.stav`, a repository's own value wins. The migration keeps what your file
did, so it leaves out the repository values that the TOML file overrode.

In `config.toml`, the order of `[[repositories]]` decided which repository a
package came from. In `soar.stav`, `priority` decides it. If the order of your
repositories is not the order of their names, the migration gives each one a
`priority` that keeps the order.

## Environment Variables

| Variable | Description |
|----------|-------------|
| `SOAR_CONFIG` | The file soar reads its settings from |
| `SOAR_PACKAGES_CONFIG` | The file soar reads its packages from |
| `SOAR_ROOT` | Root directory override (affects all profiles) |
| `SOAR_CACHE` | Cache directory override |
| `SOAR_BIN` | Binary directory override |
| `SOAR_DB` | Database path override |
| `SOAR_PACKAGES` | Packages directory override |
| `SOAR_REPOSITORIES` | Repositories directory override |
| `SOAR_PORTABLE_DIRS` | Portable directories path override |
| `RUST_LOG` | Debug logging level (`debug`, `info`, `trace`) |

::: info
Environment variables take precedence over the settings and profile paths in
`soar.stav`.
:::

::: warning
System mode (`--system`) reads the `SOAR_SYSTEM_`-prefixed variant of each path
variable, such as `SOAR_SYSTEM_ROOT` and `SOAR_SYSTEM_CONFIG`, and ignores the
unprefixed ones. When escalating through `sudo` or `doas`, Soar explicitly
forwards only the `SOAR_SYSTEM_*` path overrides listed in the
[CLI reference](./cli-reference.md#system-mode). Other variables, including
`HOME`, come from the process running Soar and may differ after escalation.
Soar expands a path once: it does not expand references inside a substituted
value.
:::

## Common Issues

### The File Does Not Load

Soar prints where the mistake is, and what it expected there. Most commands
need the file to load, but `soar config -e` opens it anyway, so you can fix
it.

### Command Not Found

Add the `bin` directory to your PATH in `~/.bashrc` or `~/.zshrc`.

### Repository Not Syncing

Run `soar sync` manually. Check network connectivity and repository URLs.

### Forge Rate Limits

Installing or updating a package from a release uses that forge's API, and both
limit how often you may ask. Once a limit is reached, the check reports an HTTP
403 and leaves the package alone.

**GitHub** allows 60 requests an hour unauthenticated, and 5,000 with a token.
This is the limit you are likely to meet: a handful of packages checked a few
times over an hour will reach it. Set `GITHUB_TOKEN` or `GH_TOKEN`.

**GitLab** counts per minute rather than per hour, and applies different limits
to different endpoints, so a token is rarely needed. Set `GITLAB_TOKEN` or
`GL_TOKEN` if you do meet one; the current figures are listed under
[rate limits on GitLab.com](https://docs.gitlab.com/user/gitlab_com/#rate-limits-on-gitlabcom).

**Codeberg** reads `CODEBERG_TOKEN`. What a self-hosted instance allows is up
to whoever runs it.

**Gitea and Forgejo** have no fixed host, so each instance names the variable
holding its token, and a host that is not listed is never sent one:

```stav
settings {
  forge_tokens {
    "git.example.com"    = "GITEA_TOKEN"
    "git.other.org:3000" = "OTHER_FORGE_TOKEN"
  }
}
```

The key is the host the instance URL spells, including a port where it uses
one, and the value is the name of the environment variable, not the token, so
no secret is written to the file. Soar talks to an instance it was never told
about, since a download URL can name one, but it does so without a credential.
A token is also withheld from an `http://` instance, which would carry it in
the clear.

A token variable may be left unset, and one that is set but empty is ignored
rather than sent, since sending an empty token earns a 401 on every request.

### Signature Verification Failed

Verify the `pubkey` value is correct. Run `soar sync` to update repository data.

### Garbled Output

Switch to the classic display:

```stav
settings {
  display {
    progress = classic
    icons    = false
  }
}
```
