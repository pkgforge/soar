---
title: Declarative Package Management
description: Declare packages in soar.stav and apply them in one command to keep consistent environments across machines.
---

# Declarative Package Management

Soar supports declarative package management through `soar.stav`. Define your desired packages and apply them in one command to maintain consistent environments across machines. The same file holds soar's settings, which [Configuration](./configuration.md) describes.

This page covers the file structure, every package field, advanced features such as hooks, builds, sandboxing, and portable mode, and the commands used to apply your configuration.

## Configuration File

Generate `~/.config/soar/soar.stav`:

```sh
soar defpackages
```

See [Writing Packages in Stav](#writing-packages-in-stav) for its syntax. The
`packages.toml` format that the rest of this page describes still works, but it
is deprecated. Soar warns each time it reads one, and a future release stops
reading it. Run `soar config --migrate` to move it into `soar.stav`. Soar
checks that the new file declares the same packages before it moves anything,
and keeps the old file as `packages.toml.bak`. See
[Moving From config.toml](./configuration.md#moving-from-config-toml).

## File Structure

The `packages.toml` file supports two top-level sections:

- **`[defaults]`** - Default settings applied to all packages
- **`[packages]`** - Package specifications

```toml
[defaults]
profile = "default"
binary_only = false
install_patterns = ["!*.log", "!SBUILD"]

[packages]
# Package specifications go here
```

## Defaults Section

The `[defaults]` section sets default values that apply to all packages unless overridden.

| Field | Type | Description |
|-------|------|-------------|
| `profile` | String | Default profile to install packages to |
| `binary_only` | Boolean | Only extract binaries, skip other files |
| `install_patterns` | Array of Strings | File patterns to include/exclude during installation |
| `sandbox` | Object | Default sandbox configuration applied to all packages. Per-package `sandbox` blocks override individual fields; `fs_read`/`fs_write` lists are concatenated with these defaults |

## Packages Section

The `[packages]` section contains package specifications in multiple formats.

### Simple String Format

```toml
[packages]
# Latest version (never pinned)
bat = "*"

# Specific version (auto-pinned for repo packages)
ripgrep = "14.1.0"

# Using table format (auto-pinned for repo packages)
fd = { version = "9.0.0" }

# Remote packages are not auto-pinned
remote-tool = { url = "https://example.com/tool.tar.gz" }
```

### Version Resolution and Pinning

| Spec Format | Version | Pinned | Notes |
|-------------|---------|--------|-------|
| `pkg = "*"` | Latest | No | Always installs latest version |
| `pkg = "1.2.3"` | 1.2.3 | Yes (repo only) | Pinned for repository packages |
| `pkg = { version = "1.2.3" }` | 1.2.3 | Yes (repo only) | Pinned for repository packages |
| `pkg = { url = "..." }` | Detected | No | Remote packages not auto-pinned |
| `pkg = { version = "1.2.3", pinned = false }` | 1.2.3 | Yes | `pinned = false` does **not** unpin a versioned repo package |
| `pkg = { url = "...", pinned = true }` | Detected | Yes | Explicitly pin remote package |

**Key points:**
- Repository packages with a specific version are always pinned. Setting `pinned = false` does not override this. A versioned non-remote package stays pinned.
- Remote packages (url and forge sources) are never auto-pinned unless you explicitly set `pinned = true`
- `soar update` skips pinned packages, also when you name one. To move a declared version, write the new one and run `soar apply`
- Version `*` always resolves to latest and is never pinned
- Only `url`, `version_command` and versioned forge (`github`, `gitlab`, `codeberg`, `gitea`) packages have the installed version written back to `packages.toml`. A repository package is asked for its version on every apply, so a `"*"` declaration stays `"*"` rather than turning into a pin
- A forge package with no version or `version = "*"` is left as written. Once installed, `soar apply` keeps it without asking the forge as long as the installed release still matches the declared repository, `asset_pattern` and `tag_pattern`. `soar update` moves it to the newest release

### Detailed Format

```toml
[packages.my_package]
family = "my-project"
repo = "soarpkgs"
version = "1.0.0"
pinned = true
portable = { home = "~/.pkg", config = "~/.pkg/config" }
```

## Package Options Reference

| Field | Type | Description |
|-------|------|-------------|
| `version` | String | Package version to install (`"*"` for latest) |
| `family` | String | Project a package belongs to, used to pick between packages sharing a name |
| `pkg_id` | String | **Deprecated.** Repositories publishing the declarative format have no package id; use `family` |
| `repo` | String | Install from a specific repository |
| `url` | String | Install directly from a URL |
| `bsum` | String | Expected BLAKE3 checksum (hex) for `url` and forge downloads; install aborts on mismatch |
| `pinned` | Boolean | Prevent automatic updates (default: `false`) |
| `profile` | String | Install to a specific profile |
| `system` | Boolean | Install into the system tree rather than your own (see [System-Wide Packages](#system-wide-packages)) |
| `github` | String | GitHub repo in `owner/repo` format |
| `gitlab` | String | GitLab repo in `owner/repo` format |
| `codeberg` | String | Codeberg repo in `owner/repo` format |
| `gitea` | String | Gitea or Forgejo repo URL, such as `https://git.example.com/owner/repo`. Also spelled `forgejo` |
| `asset_pattern` | String | Glob pattern to match release assets |
| `tag_pattern` | String | Glob pattern to match release tags |
| `include_prerelease` | Boolean | Include pre-release versions |
| `version_command` | String | Custom command to fetch latest version and download URL |
| `binary_only` | Boolean | Only extract binaries, skip other files |
| `desktop_integration` | Boolean | `false` installs the package without a desktop entry or icon, for an app that adds its own. `soar apply` uses it when it installs or updates the package, and later updates keep it |
| `arch_check` | Boolean | `false` installs a package built for a machine this system does not run, for a system that runs it through an emulator. `true` checks it again after an install without the check. Unset keeps the setting of the installed package (default: checked) |
| `verify` | Boolean | `false` installs the download without checking its checksum, for a package whose upstream replaces its files in place (see [Packages Without Verification](#packages-without-verification)) |
| `binaries` | Array | Map multiple binaries to custom names (see [Binary Mappings](#binary-mappings)) |
| `install_patterns` | Array | **Deprecated.** Only the OCI download path applies these; the declarative format does not use them |
| `portable` | Object | Configure portable directories (see [Portable](#portable)) |
| `hooks` | Object | Lifecycle hooks (see [Hooks](#hooks)) |
| `build` | Object | Build from source (see [Build From Source](#build-from-source)) |
| `sandbox` | Object | Security sandbox (see [Sandbox](#sandbox)) |
| `pkg_type` | String | Override package type detection |
| `entrypoint` | String | Entry point executable name |
| `nested_extract` | String | Path to nested archive to extract |
| `extract_root` | String | Subdirectory to treat as root |
| `arch_map` | Object | Map standard architecture names to custom values used by the package source (see [Architecture Mapping](#architecture-mapping)) |

### Binary Mappings

Map multiple executables within a package to custom symlink names. The `source` field supports glob patterns to match multiple files at once.

| Field | Type | Description |
|-------|------|-------------|
| `source` | String | Path or glob pattern to match executables within package |
| `link_as` | String | Custom symlink name (optional, defaults to the source filename) |

When a glob matches multiple files, each is symlinked using its original filename. `link_as` is only used when a single file matches.

### Hooks

Execute commands at various stages of the package lifecycle:

| Hook | Description |
|------|-------------|
| `post_download` | Run after download, before extraction |
| `post_extract` | Run after extraction |
| `post_install` | Run after symlinks created |
| `pre_remove` | Run before package removal |

**Available environment variables:** `$INSTALL_DIR`, `$BIN_DIR`, `$PKG_NAME`, `$PKG_ID`, `$PKG_VERSION`

```toml
[packages.myapp]
url = "https://example.com/myapp-1.0.0.tar.gz"
hooks = { post_install = "myapp --init" }
```

### Build From Source

| Field | Type | Description |
|-------|------|-------------|
| `commands` | Array | Shell commands to run sequentially |
| `dependencies` | Array | Required tools (checked via `which`) |

**Available environment variables:** `$INSTALL_DIR`, `$BIN_DIR`, `$PKG_NAME`, `$PKG_ID`, `$PKG_VERSION`, `$NPROC`

```toml
[packages.custom-tool]
url = "https://example.com/tool-1.0.0.tar.gz"

[packages.custom-tool.build]
commands = ["make -j$NPROC", "make install PREFIX=$INSTALL_DIR"]
dependencies = ["gcc", "make"]
```

### Sandbox

Restrict filesystem and network access for hooks and build commands using Linux's Landlock LSM (kernel 5.13+).

| Field | Type | Description |
|-------|------|-------------|
| `enabled` | Boolean | Whether sandboxing is enabled (default: `true` when Landlock is available). Set to `false` to skip sandboxing entirely (overrides `require`) |
| `require` | Boolean | Fail if Landlock is unavailable instead of falling back to unsandboxed execution (default: `false`) |
| `fs_read` | Array | Additional readable paths (beyond defaults like `/usr`, `/lib`) |
| `fs_write` | Array | Additional writable paths (beyond install dir and `/tmp`) |
| `network` | Boolean | Allow network access (requires Landlock V4+, kernel 6.7+) |

Before running a sandboxed hook or build, soar expands [path variables](./configuration.md#paths)
in `fs_read` and `fs_write`, including paths from `defaults.sandbox`. These use
soar's environment, not variables it gives the command, such as `$INSTALL_DIR`.
An empty path or a variable that expands to an empty string stops the command
before it runs. Only use variables you trust: values such as `/` or `..` can
give the command access to more files than you intended.

```toml
[packages.untrusted-tool]
url = "https://example.com/tool-1.0.0.tar.gz"
sandbox = { require = true, network = false }
```

### Portable

Configure portable mode for AppImage, FlatImage, RunImage, and Wrappe packages. Creates symlinks from expected data directories to custom locations.

| Field | Type | Description |
|-------|------|-------------|
| `path` | String | Base directory for all four AppImage and RunImage paths, overriding individual settings; also used by Wrappe |
| `home` | String | Portable home directory |
| `config` | String | Portable config directory |
| `share` | String | Portable share directory |
| `cache` | String | Portable cache directory |

**Format support:** AppImage/RunImage (all fields), FlatImage (only `config`), Wrappe (only `path`)

On a fresh install, `soar apply` expands [path variables](./configuration.md#paths)
in all five fields. If you retry an incomplete install, soar uses the current
command-line options or package declaration, not paths from the failed attempt.
Updates and reinstalls reuse the recorded absolute paths for nonempty values.

Write `""` to use the default portable directory for a supported field. Soar
records `""` rather than the directory it selects. Changing the default (for
example, with `SOAR_PORTABLE_DIRS` or `SOAR_SYSTEM_PORTABLE_DIRS`) can therefore
redirect a link on the next update or reinstall. Wrappe needs a nonempty
`path` to create a link.

```toml
[packages.obsidian]
url = "https://example.com/obsidian.AppImage"
portable = { path = "~/.obsidian-data" }
```

### System-Wide Packages

Install a package under the system root rather than your own tree. Requires root, which `soar apply` asks for on its own.

```toml
[packages.docker]
version = "*"
system = true
```

`soar apply` installs the unmarked packages first, then hands the marked ones to a second pass that asks for root. A file with nothing marked asks for no password. Packages declared in `/etc/soar/soar.stav` are system-wide by definition and need no marker. The second pass reads only the packages of your file. Its settings come from `/etc/soar/soar.stav`, so your own paths never apply to the system tree.

`--prune` reaches that pass too, but it keeps whatever the machine's packages file declares, so pruning against your own file cannot remove an administrator's packages. That file is `/etc/soar/soar.stav`, unless `SOAR_SYSTEM_PACKAGES_CONFIG` or `SOAR_SYSTEM_CONFIG` names another one. Then only the packages of that other file are kept.

### Architecture Mapping

`arch_map` is a per-package field that maps standard architecture names to the
custom values used by a package source. The keys are the bare architecture
names reported by the running system (`x86_64` or `aarch64`), and the values
are whatever the source uses (e.g. `amd64`, `arm64`, `x64`). The mapped value
is substituted for the `{arch}` placeholder in `url` and `asset_pattern`.

```toml
[packages.mytool]
url = "https://example.com/mytool-{version}-{arch}.tar.gz"

[packages.mytool.arch_map]
x86_64 = "amd64"
aarch64 = "arm64"
```

On an `x86_64` machine this resolves `{arch}` to `amd64`. If no mapping is
provided for the current architecture, the bare name (`x86_64`/`aarch64`) is
used as-is. The `{os}` placeholder resolves to the operating system (e.g.
`linux`), and `{version}` resolves to the package version with any leading
`v` stripped.

## Writing Packages in Stav

Packages are declared in [stav](https://docs.rs/stav), a typed configuration
language, in `~/.config/soar/soar.stav`. Generate a starter file with:

```sh
soar defpackages
```

::: tip
[Configuration Examples](./examples.md) has complete stav configurations,
from a short package list to recipes made from data and packages built from
source.
:::

A `packages.toml` beside `soar.stav` is still read while `soar.stav` declares
no packages. If both declare packages, soar stops and asks you to keep one.
`--packages` and `SOAR_PACKAGES_CONFIG` name another file, in stav or in TOML.

### Listing Packages

A package without options needs no block. List it in `packages`, as `name` or
`name@version`. A name that starts with a digit is written as a string:

```stav
packages = [bat, fd, jq, yt-dlp, ripgrep@14.1.0, "7z"]
```

### Packages With Options

A `package` block takes the options of a table in `packages.toml`, with three
exceptions. There is no `arch_map`, because `self.arch` builds the URL
directly. Gitea and Forgejo repositories are always written as `gitea`. The
deprecated `pkg_id` and `install_patterns` are gone. The block label is the
package name:

```stav
defaults {
  profile = "default"
}

package obsidian {
  portable { path = "${XDG_DATA_HOME}/obsidian" }
}

package gh {
  github        = "cli/cli"
  asset_pattern = "gh_*_linux_#{goarch(self.arch)}.tar.gz"
}
```

`self.arch` is the architecture soar runs on (`x86_64`, `aarch64` or
`riscv64`), and `goarch` gives the name Go tools use for it (`amd64`, `arm64`).
`soar config --migrate` writes an `arch_map` as a `match` on `self.arch` in each
field that used `{arch}`.
A package may be listed in `packages` and have a block too. If both name a
version, they must agree.

For both packages and recipes, the pass that uses a [portable](#portable) or
[sandbox](#sandbox) path expands it. For example, `$SOAR_ROOT/data` and
`${SOAR_ROOT}/data` read `SOAR_ROOT` in the user pass and `SOAR_SYSTEM_ROOT` in
the [system pass](#system-wide-packages). Soar does not expand environment
variables in download URLs, checksums or paths inside a package. The shell
expands variables in hooks, build commands and `version_command`.

### Recipes

A `recipe` block declares a package that no repository has. It uses the same
fields as a recipe in a soar repository, but only `update` and the artifacts
are necessary. Soar finds the newest release with `update`, installs the
artifact for the architecture it runs on, and records the version, the
download URL and the BLAKE3 checksum in the lock. The block label is the
package name:

```stav
import "soar/host" as host

recipe zellij {
  update = github(repo = "zellij-org/zellij")

  artifact main {
    arch    = host.arch
    asset   = "zellij-#{self.arch}-unknown-linux-musl.tar.gz"
    install = { "zellij" = "bin/zellij" }
  }
}
```

| Field | Description |
|-------|-------------|
| `update` | Where releases come from. `github(repo = "owner/name")` reads the releases of a GitHub repository. Its `tag` is a regular expression whose first capture group is the version, and the default removes a leading `v`. `prerelease = true` includes pre-releases. `html(url = "...", pattern = "...")` reads the version from the first capture group of `pattern` on a web page. |
| `version` | The version to install. Leave it out to install the newest release. `soar update` does not change a version that you write. |
| `artifact <label>` | One download for one architecture. |
| `extra "<path>"` | A side file to install at `<path>` in the package, from its `url`. |
| `description`, `homepage` | What the package is, and its web pages. |
| `profile`, `portable`, `hooks`, `sandbox`, `system` | The same as in a `package` block. |

An artifact takes these fields:

| Field | Description |
|-------|-------------|
| `arch` | The architecture the download runs on. |
| `url` | The download. Write `#{self.version}` where the version goes. |
| `asset` | A glob, ignoring case, that selects exactly one asset of the GitHub release. Use it in place of `url`. |
| `root` | The directory in the archive that the paths of `install` start from. |
| `install` | Paths in the archive and the paths in the package they install to. Soar links each file below `bin/` into its bin directory. |
| `install_as` | The path in the package for a download that is a single file, such as `bin/jq`. |
| `links` | Symbolic links to create, from the link to its target. |
| `blake3` | The checksum of the download. If you write it, soar does not install a download that does not match. |
| `sha256` | Soar does not check it. An artifact or extra with a `sha256` and no `blake3` is refused, so it is never installed unchecked. |

`host.arch` is the architecture soar runs on, after `import "soar/host" as
host`. Inside an artifact, `self.arch` is the `arch` of that artifact, so a
single artifact with `arch = host.arch` serves every architecture. To give each
architecture a different download, write one artifact for each, with
`arch = x86_64`, `arch = aarch64` and so on. A map key cannot use `self`, so
put a directory name that contains the version in `root`, not in the keys of
`install`.

Soar locks every recipe, also one that names its version, so that the lock
holds the checksum of each download. A recipe install is in sync while it is
the build and the layout that the recipe and its lock describe. A download
that moves to another URL with the same `blake3` is not installed again. If
you change what a recipe installs, such as its install paths or its version,
the next apply installs it again. The old install stays in use until the new
one is complete. `soar update` finds the newest release of each recipe that
names no version, and records it in the lock.

Hooks read `#{self.version}` as the version of the install they run for. A
recipe that names its version only tells soar about that version. If it has a
`pre_remove` hook and you change the version, run `soar apply` before you
remove the package. Until then, soar does not remove the package, because it
cannot know the hook of the installed version.

### Splitting Into Files

Lay the files out however you like. `include` adds what another file
declares, and `packages` lists from every file are merged:

```stav
packages = [bat]

include "./dev/tools.stav"
include "./desktop.stav"
```

Included files must sit in the directory of `soar.stav` or below it.

### The Lock File

Soar never rewrites the files you write. It records what it installs for each
declared package in `soar.lock.stav`, beside the entry file. Commit the lock
file with your configuration, so that other machines install the same
versions.

For each package, the lock records the version, the download URL, the BLAKE3
checksum of the download, and for a repository package, the repository and
the id and family of the package. `soar apply` installs exactly
that. It does not look for newer versions, and it does not run a
`version_command` again. If the download does not match the recorded
checksum, soar does not install it. `soar update` installs newer versions and
records them in the lock.

The lock applies only to recipes and to packages whose declarations name no
version. A version you write always wins. If you change where a declaration gets its
package, such as its `url`, `github`, `asset_pattern`, `bsum` or `repo`, or the
version, `update`, profile, artifacts and side files of a recipe, soar ignores
the old record
and resolves the package again on the next apply. When you
remove a declaration, the next apply removes its record.

Repositories sometimes drop old versions. An installed package at its locked
version stays as it is. On a machine without it, soar downloads the locked URL
and checks it against the locked checksum. It does this only while the newest
entry of the package installs it the same way, with the same binaries, files
and side files, which the `layout` digest in the lock records. If that is not
the case, or if the download is not available, `soar apply` reports the
package and does not install it. Run `soar update <name>` to install the
newest version from the same repository and record it in the lock. If the
repository has a different build of the locked version, `soar apply` also
reports the package. To accept that build, remove the entry of the package
from the lock file.

While a repository still lists the locked version, its entry decides how soar
installs it, and the lock only checks that the download is the locked build.
A repository that fixes the binaries or files of an entry changes the install
without a change of version.

Each architecture has its own record, so machines of different architectures
can share one lock file. A `packages.toml` has no lock file. Soar writes
versions back into that file instead.

## Forge Integration

Install packages directly from the releases of GitHub, GitLab, Codeberg, Gitea or Forgejo:

```toml
[packages]
# From GitHub releases
gh-release = { github = "cli/cli" }

# With asset pattern
gh-release = {
  github = "cli/cli",
  asset_pattern = "gh_*_linux_amd64.tar.gz"
}

# With tag pattern
gh-beta = {
  github = "owner/repo",
  tag_pattern = "v2*",
  include_prerelease = true
}

# From GitLab
gl-release = { gitlab = "gitlab-org/gitlab" }

# From Codeberg
cb-release = { codeberg = "owner/repo", asset_pattern = "*x86_64*.AppImage" }

# From any Gitea or Forgejo instance, named by the full repository URL
self-hosted = {
  gitea = "https://git.example.com/owner/repo",
  asset_pattern = "*x86_64*.AppImage"
}
```

Every forge field takes the same asset and tag options. `gitea` and `forgejo`
are the same field under two names: the two forges speak one API, so an
instance running either is asked the same way. Codeberg has its own field
because soar knows the host already.

Set `GITHUB_TOKEN`, `GITLAB_TOKEN` or `CODEBERG_TOKEN` to raise rate limits or
reach a private repository. A Gitea or Forgejo instance has no fixed host, so
it is sent a token only where you name the variable holding it under
[`forge_tokens`](./configuration.md#forge-rate-limits).

::: warning Glob patterns, not regex
`asset_pattern` and `tag_pattern` use **glob patterns**, not regex. Supported patterns include:
- `*` matches any sequence of characters
- `?` matches any single character
- `[abc]` matches any character in the set
- `[!abc]` matches any character not in the set
:::

## Version Command

The `version_command` field is used for custom URL packages to detect what version is available from a remote source BEFORE installation. This tells soar what version it would download if it were to install the package.

### When It Runs

The `version_command` runs BEFORE installation for custom URL packages to:

1. **Detect remote version**: Query the remote source to find what version is available
2. **Generate download URL**: Optionally provide the exact download URL for that version
3. **Report size**: Optionally provide the download size for progress display

This is primarily useful for custom URL packages where the download URL needs the version number substituted, but the version isn't embedded in the URL you configure.

### Choosing a Version

In `soar.stav`, a version written in the package block or in the package list
wins even without `pinned = true`. If that version is installed, soar skips
the command. Otherwise, when `soar apply` or `soar update` resolves
the package, the command must report that version. A single leading `v` is
optional: `v1.2` matches `1.2`. A different version stops the plan before
soar downloads the package or rewrites the lock. A command that reports
`2` cannot supply a download for a declaration of `1`. If the command
fails or provides no usable URL and no `url` is configured, Soar reports
the unresolved package and continues with the others. A failed command
never falls back to downloading the configured URL.

To follow the command instead, omit `version` or use `"*"`. The lock then
records the selected version for the next apply. In the deprecated
`packages.toml`, soar writes back the installed version, so the command can
still return a newer version.

### Output Format

The `version_command` outputs up to three lines:

```
<remote_version>
<download_url_for_that_version>
<size_in_bytes>
```

- **Line 1** (required): The version available at the remote source (e.g., `1.2.3` or `v1.2.3`)
- **Line 2** (optional): Download URL for that version. If omitted or empty, soar uses the `url` field with `{version}` placeholder substituted
- **Line 3** (optional): Size of download in bytes for progress display

### When to Use version_command

Use `version_command` for custom URL packages when:

1. **Your URL uses `{version}` placeholder** but you need to dynamically discover what version is available
2. **The remote source has a version API or endpoint** you can query
3. **You need to parse a download page** to extract version information
4. **You want to provide a custom download URL** that differs from the template

::: info
For forge packages, soar already handles version detection automatically. You typically don't need `version_command` unless you have special requirements.
:::

### Examples

**Query GitHub API for latest release:**

```toml
[packages.my-tool]
url = "https://example.com/downloads/my-tool-{version}.tar.gz"
version_command = """
  curl -s https://api.github.com/repos/owner/my-tool/releases/latest | \\
  jq -r '.tag_name'
"""
```

This fetches the latest release tag from GitHub and outputs it. Soar then uses that version to substitute into the `url` field.

**Query a version.json endpoint:**

```toml
[packages.api-tool]
url = "https://example.com/downloads/tool-{version}.zip"
version_command = """
  VERSION=$(curl -s https://example.com/api/tool/latest | jq -r '.version')
  echo "$VERSION"
  echo "https://example.com/downloads/tool-$VERSION.zip"
  echo "$(curl -sI https://example.com/downloads/tool-$VERSION.zip | grep -i content-length | awk '{print $2}' | tr -d '\\r')"
"""
```

This queries a version.json API endpoint, extracts the version, constructs the download URL, and even fetches the file size.

**Parse a download page for version:**

```toml
[packages.scrape-tool]
url = "https://example.com/downloads/tool-{version}.tar.gz"
version_command = """
  curl -s https://example.com/downloads.html | \\
  grep -oP 'tool-\\d+\\.\\d+\\.\\d+\\.tar\\.gz' | \\
  sed 's/tool-//' | sed 's/.tar.gz//' | \\
  sort -V | tail -n1
"""
```

This scrapes the downloads page, extracts version numbers from filenames, and returns the latest one.

**Strip version prefix:**

```toml
[packages.custom-tool]
url = "https://example.com/{version}/download.tar.gz"
# Remote returns "v1.2.3" but we want "1.2.3"
version_command = """
  VERSION=$(curl -s https://example.com/latest | grep -oP 'v\\d+\\.\\d+\\.\\d+')
  echo "${VERSION#v}"  # Strip 'v' prefix
"""
```

### Best Practices

1. **Use jq for JSON APIs**: More reliable than grep for parsing
    ```toml
    version_command = "curl -s https://api.example.com/latest | jq -r '.version'"
    ```

2. **Handle missing API endpoints gracefully**: Return a fallback version
    ```toml
    version_command = "curl -s https://example.com/version.txt || echo '0.0.0'"
    ```

3. **Use -s flag with curl**: Suppress progress bars for clean output
    ```toml
    version_command = "curl -s https://example.com/latest-version"
    ```

4. **Test your command manually**: Verify it outputs exactly 3 lines
    ```sh
    curl -s https://api.github.com/repos/owner/repo/releases/latest | jq -r '.tag_name'
    echo ""
    echo ""
    ```

5. **Consider rate limiting**: Add delays or respect rate limits when querying APIs frequently

## Simple vs Detailed Configuration

### When to Use Simple Version Strings

Simple strings are ideal for straightforward package installations:

```toml
[packages]
# Latest version from default repository
bat = "*"

# Specific version (auto-pinned for repo packages)
ripgrep = "14.1.0"

# Inline table for minor customization
fd = { version = "9.0.0", repo = "soarpkgs" }
```

**Use simple strings when:**
- Installing from the default repository with standard settings
- You only need to specify version and optionally repo/profile
- No custom asset patterns, hooks, or build configuration needed
- Quick one-line configuration is sufficient

### When to Use Detailed Tables

Full table format is needed for advanced configurations:

```toml
[packages.myapp]
github = "owner/repo"
asset_pattern = "myapp_*_linux_amd64.tar.gz"
hooks = { post_install = "myapp --init" }
pinned = true
```

**Use detailed tables when you need:**
- Forge releases with `asset_pattern`, `tag_pattern`, or `include_prerelease`
- Direct URL installation with `url`
- Version fetching via `version_command` for URL packages
- Build from source with `build` commands and dependencies
- Multiple binary mappings with `binaries`
- Lifecycle hooks (`post_install`, `pre_remove`, etc.)
- Sandbox restrictions for untrusted packages
- Portable mode for AppImage/FlatImage/RunImage/Wrappe
- Custom install patterns or `binary_only`
- Explicit pinning control (especially for URL packages)

### Decision Guide

| Requirement | Format | Example |
|-------------|--------|---------|
| Latest version from repo | Simple string | `pkg = "*"` |
| Specific version from repo | Simple string | `pkg = "1.2.3"` |
| From custom repository | Inline table | `pkg = { version = "*", repo = "custom" }` |
| Forge releases | Full table | See the Forge Integration section above |
| Direct URL download | Full table | `pkg = { url = "https://..." }` |
| Build from source | Full table | See BuildConfig section |
| Multiple binaries | Full table | See BinaryMapping section |
| Post-install setup | Full table | `pkg = { version = "1.0", hooks = {...} }` |
| Security sandboxing | Full table | `pkg = { version = "1.0", sandbox = {...} }` |

## Complete Examples

These examples are in TOML. For examples in stav, see
[Configuration Examples](./examples.md).

::: code-group

```toml [Minimal]
[packages]
bat = "*"
ripgrep = "*"
soar = "0.5.2"
7z = { repo = "soarpkgs" }
```

```toml [Advanced]
[defaults]
profile = "default"
binary_only = false
install_patterns = ["!*.log", "!SBUILD"]

[packages]
bat = "*"

[packages.obsidian]
version = "1.5.0"
pinned = true
portable = { home = "~/.obsidian-data" }

[packages.gh-cli]
github = "cli/cli"
asset_pattern = "gh_*_linux_amd64.tar.gz"

[packages.custom-tool]
url = "https://example.com/tool-1.0.0.tar.gz"

[packages.custom-tool.build]
commands = ["make -j$NPROC", "make install PREFIX=$INSTALL_DIR"]
dependencies = ["gcc", "make"]

[packages.untrusted-tool]
url = "https://example.com/tool-1.0.0.tar.gz"
hooks = { post_install = "$INSTALL_DIR/setup.sh" }
sandbox = { require = true, network = false }
```

:::

## Full Reference Example

The configuration below uses every available option at least once. Because several options are alternatives to one another, the example spreads them across multiple packages rather than forcing them into a single entry.

::: info Pick one source per package
Each package draws from a single source: a registry entry (`family` and `repo`), a direct `url`, a forge repo (`github`, `gitlab`, `codeberg` or `gitea`), or a `version_command`. The source-specific fields follow from that choice, so treat this as a field reference rather than a template to copy verbatim.
:::

```toml
[defaults]
profile = "default"                          # default profile for every package
binary_only = false                          # extract everything, not just the binary
install_patterns = ["!*.log", "!SBUILD"]     # deprecated; only the OCI path applies these

# Sandbox defaults are merged into every package. Per-package sandbox blocks
# override these fields, and fs_read/fs_write are concatenated.
[defaults.sandbox]
enabled = true                               # sandbox hooks and builds when Landlock is available
require = false                              # do not fail when Landlock is unavailable
network = false                              # block outbound network access
fs_read = ["/etc/ssl"]                       # extra readable paths
fs_write = ["/tmp/soar-build"]               # extra writable paths

# Registry package pinned to a specific variant, version, and repository.
[packages.bat]
family = "bat"                               # disambiguate packages that share a name
version = "0.24.0"                           # specific version ("*" means latest)
repo = "soarpkgs"                            # install from this repository
pinned = true                                # never update automatically
profile = "default"                          # override the default profile
binary_only = true                           # only extract the binary
install_patterns = ["!*.1"]                  # override the default patterns

# GitHub release, selecting the asset, tag, and a remapped architecture.
[packages.gh-cli]
github = "cli/cli"                           # owner/repo
asset_pattern = "gh_*_linux_amd64.tar.gz"    # glob that selects the asset
tag_pattern = "v*"                           # glob that selects the release tag
include_prerelease = false                   # skip pre-releases
extract_root = "gh_2.40.0_linux_amd64"       # treat this subdirectory as the archive root
arch_map = { x86_64 = "amd64", aarch64 = "arm64" }  # remap arch names for the source

# GitLab release with a checksum pin.
[packages.glab]
gitlab = "gitlab-org/cli"
asset_pattern = "*linux_amd64.tar.gz"
bsum = "9f2d...hex..."                        # BLAKE3 checksum; install aborts on mismatch

# Codeberg release.
[packages.cb-tool]
codeberg = "owner/repo"                      # owner/repo on codeberg.org
asset_pattern = "*x86_64*.AppImage"

# Gitea or Forgejo release, on an instance soar has to be told about.
[packages.self-hosted-tool]
gitea = "https://git.example.com/owner/repo"  # full repository URL; `forgejo` also works
asset_pattern = "*x86_64*.AppImage"

# Direct URL install with custom type, entrypoint, nested archive, and binaries.
[packages.custom-tool]
url = "https://example.com/tool-1.0.0.tar.gz"  # direct download (a "local" package)
bsum = "abc1...hex..."                        # verify the download
pkg_type = "archive"                         # override package-type detection
entrypoint = "tool"                          # executable name inside the package
nested_extract = "inner/payload.tar.gz"      # extract an archive nested inside the archive
binaries = [                                 # map several executables to symlink names
  { source = "bin/tool", link_as = "tool" },
  { source = "bin/toolctl", link_as = "tc" },
]

# AppImage kept self-contained with portable directories. Portable dirs apply
# only to AppImage, RunImage, FlatImage, and Wrappe packages (FlatImage honors
# only config, Wrappe only path); archives and plain binaries ignore them.
[packages.obsidian]
url = "https://example.com/Obsidian-1.5.0.AppImage"  # an AppImage source
pkg_type = "appimage"

[packages.obsidian.portable]
# path = "~/.obsidian"                       # use one base instead of the four paths below
home = "~/.obsidian/home"                    # portable HOME
config = "~/.obsidian/config"                # portable config dir
share = "~/.obsidian/share"                  # portable data dir
cache = "~/.obsidian/cache"                  # portable cache dir

# Resolve version and download URL with a custom command, plus lifecycle hooks.
[packages.nightly-app]
version_command = "curl -s https://example.com/latest"  # line 1: version, line 2: URL, line 3: size (optional)

[packages.nightly-app.hooks]
post_download = "echo downloaded"            # after download, before extraction
post_extract = "echo extracted"              # after extraction
post_install = "$INSTALL_DIR/setup.sh"       # after symlinks are created
pre_remove = "echo removing"                 # before the package is removed

# Build from source with a per-package sandbox override.
[packages.from-source]
url = "https://example.com/src-1.0.0.tar.gz"

[packages.from-source.build]
commands = ["make -j$NPROC", "make install PREFIX=$INSTALL_DIR"]  # env: $INSTALL_DIR $PKG_NAME $PKG_VERSION $NPROC
dependencies = ["gcc", "make"]               # soar warns if these are missing from PATH

[packages.from-source.sandbox]
enabled = true
require = true                               # fail if Landlock is unavailable
network = true                               # allow network access (needs kernel 6.7+)
fs_read = ["/opt/sdk"]
fs_write = ["/tmp/build"]
```

## Applying Packages

### Basic Apply

To install all packages declared in your `soar.stav`:

```sh
soar apply
```

When a declared package is not found, or does not install, update or
uninstall, soar still applies the other packages. It then names each failure
with its reason and exits with status 1, so that scripts and CI can detect an
incomplete apply. A dry run reports the packages it cannot find and exits with
status 0.

A declared package whose files changed after soar installed it, such as an
AppImage that updated itself, stays as it is while its declaration does not
change. Soar shows a warning for it. See
[Modified Packages](./health.md#modified-packages).

### Packages Without Verification

Some projects replace the files of a release in place, such as a nightly build
that keeps one URL. The published checksum is then out of date, and soar
refuses the download. Set `verify = false` to install that package anyway:

```stav
package some-nightly {
  verify = false
}
```

`soar apply`, and `soar update` for the declared package, then skip the checksum
of this package and still check every other one. The setting also covers the
checksum in the lock file, so two machines can install different builds of the
same version. Soar records the checksum of the build it installed.

Without the check, only the connection to the server protects the download.
Remove the setting once the published checksum is right again. A recipe has no
such setting, because it names its own checksums.

### Apply Options

| Option | Flag | Description |
|--------|------|-------------|
| Prune | `--prune` | Remove packages that are not declared |
| Dry run | `--dry-run` | Show what would be done without making changes |
| Yes | `--yes` | Auto-confirm all prompts |
| Config | `--packages <path>` | Read the packages from another file |
| No verify | `--no-verify` | Skip checksum verification for every package (security risk). To skip it for one, set `verify = false` in its block |
| Only system | `--only-system` | With `--system`, apply only the packages marked `system = true`. `soar apply` passes this to the privileged pass itself |

### Pruning Unlisted Packages

To also remove packages that are not declared in your `soar.stav`:

```sh
soar apply --prune
```

::: warning
`--prune` removes installed packages missing from the selected packages file.
Declare every package you want to keep.

When you change the repository or family of a package, Soar waits for the
replacement before pruning the old installation. If the replacement cannot be
resolved, the old installation stays out of the removal plan. If the download
or installation fails, Soar skips the planned removal. Other undeclared
packages can still be removed. Fix the reported problem and rerun
`soar apply --prune` with the same packages file.
:::

### Dry Run

Preview what would be installed without making changes:

```sh
soar apply --dry-run
```

### Custom Config File

Read the packages from another file:

```sh
soar apply --packages /path/to/other.stav
```

Unlike `SOAR_PACKAGES_CONFIG`, `--packages` takes a literal filename. Use
double quotes to let the shell expand a variable: `soar apply --packages "$HOME/work.stav"`.

## Defpackages Command

Generate a starter `soar.stav`:

```sh
soar defpackages
```

This creates `~/.config/soar/soar.stav`, the same file `soar defconfig`
writes. It refuses to run when `soar.stav` already exists, or when a
`config.toml` or `packages.toml` sits beside it. Run `soar config --migrate`
to move those files instead.

## Environment Override

Soar reads packages from `soar.stav`, or from the stav file that `SOAR_CONFIG`
or `-c` names, unless the `SOAR_PACKAGES_CONFIG` environment variable names
another file:

```sh
export SOAR_PACKAGES_CONFIG=/path/to/packages.stav
soar apply
```

In system mode the variable is `SOAR_SYSTEM_PACKAGES_CONFIG`, defaulting to
`/etc/soar/soar.stav`. `SOAR_PACKAGES_CONFIG` is ignored there, so a user's
file never becomes the machine's file by accident.

## Best Practices

- **Version Pinning**: Pin versions for production tools, use `*` for development
- **Profiles**: Set default profile in `[defaults]`, override per-package if needed
- **Portable Mode**: Use for AppImage/FlatImage/RunImage/Wrappe packages to keep data self-contained
- **Hooks**: Use `post_install` for setup, `pre_remove` for cleanup
- **Sandbox**: Enable for untrusted tools to restrict filesystem and network access
- **Dry Run**: Always run `soar apply --dry-run` to verify changes
- **Version Commands**: Use `version_command` for URL packages to enable automatic updates

For troubleshooting, see [Health Check](./health.md)
