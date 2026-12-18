---
title: Installing Packages
description: Install packages with soar from repositories, specific families, repositories, or direct URLs, with options for portable, binary-only, and non-interactive installs.
---

# Installing Packages

Soar offers several flexible ways to install packages. This guide covers every installation method, the supported input types, and the flags that control how packages are fetched and set up.

## Installation Flow

`soar install` accepts several forms of input and resolves each one differently:

| Input | Example | How soar resolves it |
|-------|---------|----------------------|
| Package name | `soar install bat` | Searches all synced repositories. If several packages match, soar prompts you to choose, or selects the first match when `--yes` is set. |
| `family/name` | `soar install ripgrep/rg` | Picks one project when several publish a command of the same name. |
| `name#pkg_id` | `soar install cat#busybox` | Deprecated. Repositories publishing the declarative format have no package id; use `family/name`. |
| `name:repo` | `soar install 7z:soarpkgs` | Searches a specific repository. |
| `name@version` | `soar install soar@0.5.2` | Pins the package at a specific version. |
| URL | `soar install https://example.com/app.AppImage` | Downloads and installs directly from the URL. |

Once the input resolves to a package, soar downloads and installs it. The sections below cover each input type in detail.

## What an Install Links

A package from a repository publishing the declarative format states where each
of its files belongs, and soar puts them where the system looks for them:

| File | Linked to |
|------|-----------|
| Commands | The bin directory, which is `~/.local/share/soar/bin` by default |
| Manual pages | `share/man` beside the bin directory, which `man` finds through PATH with no `MANPATH` set |
| Shell completions | The completion directory of each shell listed in `completions` |

Licences and other side files are installed inside the package directory and
are not linked. Removing a package unlinks only what points back into it, so a
manual page or completion installed by your distribution is left alone.

Soar does not replace a file in the bin directory that it did not create, such
as a script of your own or a link to another location. The install continues
without that command, and soar shows a warning that names the file. To use the
command from the package, move your file away and reinstall the package.

An install with portable directories needs a command to set them up. If your
file blocks every command of the package and the package has no binary at its
default path, the install fails with "portable setup needs a linked command".

A desktop entry is linked into the desktop directory (`desktop_path`, for a
user by default `~/.local/share/applications`) with `-soar` added to its name,
as in `nvim-soar.desktop`, and its `Exec` runs the installed command. A desktop
matches a window to its entry by the entry's `StartupWMClass`, or by the
entry's file name when it has none. Thus soar adds `StartupWMClass` with the
upstream name of the entry to an entry that has none, so that the window can
keep its icon in the dock or taskbar. This works when the app names its windows
after its entry, as the file name fallback expects. Another entry with that
name is the same app, so both entries can stay, and the desktop chooses which
of them represents its windows. An onelf package stores its entries under its
own names, such as `default.desktop`, not under the name the app uses. Thus
soar cannot tell the window class from the name, and does not add
`StartupWMClass` to these entries.

An icon is linked into the icons directory, which is
`~/.local/share/icons/hicolor` for a user and `/usr/local/share/icons/hicolor`
with `--system`. A PNG icon is resized to the nearest supported size and goes
to that size's directory, as in `128x128/apps`. An SVG icon goes to
`scalable/apps`. The link is named after the package with `-soar` added, as in
`xed-soar.png`, and the `Icon` of the desktop entry is set to that name. The
link to an icon file with a different name, such as the icon of a second
entry, has the package name and then the file name, as in `tool-gui-soar.svg`
for the `gui.svg` icon of `tool`. Thus two apps with the same display name
keep their own icons. Soar replaces an icon link only when it points nowhere,
into the same install, or to a file of the same name in another version of
the package, which is a directory named after the package beside it. Soar
leaves other icon links alone.

Some apps add their own desktop entry when they start. Soar keeps such an
entry with the install that it runs, as
[Entries that apps write](#entries-that-apps-write) describes. To install such
an app without a desktop entry or icon from soar, pass `--no-desktop`. Updates of the package, installs of its
other versions and [`soar use`](./use.md) keep this setting. In `soar.stav`, set
`desktop_integration = false` in the block of the package.

Soar uses the first of these rules that applies:

1. A package installed with `--no-desktop`, or with `desktop_integration` in
   its block, follows that setting.
2. A package that its repository index marks without desktop integration gets
   no entries or icons.
3. A package from a repository follows the `desktop_integration` setting of
   that repository. This setting comes from
   [`settings`](./configuration.md#settings) when the repository does not set
   it.
4. A package installed from a URL or a local file follows `desktop_integration`
   in `settings`, and gets entries and icons when it is not set.

When these rules give no entries or icons, the install also removes the ones
that soar linked for the install that it replaces. Thus an update or a
reinstall removes them after a setting turns them off. As at
[removal](./remove.md), this does not include entries and icons in a
subdirectory of the package.

An update of a variant that is not the linked one does not take the entries
of the linked variant because of its own `desktop_integration = true`. For
such an update, only rules 2 to 4 can turn the entries on.

After it links or removes an icon, Soar updates the modification time of the
`hicolor` directory, which tells GNOME Shell and GTK to read the icons again.
They then also stop using an `icon-theme.cache` in that directory, since it is
older than the directory. Thus the app shows its icon the next time they read
the theme, without a restart of the shell.

### Entries that apps write

Some apps write a desktop entry for themselves when they start, so the
desktop can show the app twice. Soar takes an entry as the app's own when it
is a file in the desktop directory, not a link, and its `Exec` runs a program
in the directory of an install. Soar then does these things:

- When another install of the package takes the place of the linked one,
  through an install, an update or [`soar use`](./use.md), Soar points the
  entry at the same program in that install. Thus the entry still works after
  the old install goes. Soar changes only the paths in `Exec`, `TryExec`,
  `Icon` and `Path`. An entry of a kept install that was not linked stays as
  it is.
- When the entry runs the command of the linked install and the menu shows
  it, Soar does not link a desktop entry or icon of its own for it, and
  removes the ones that it linked before. A hidden entry, such as a handler
  for links, an entry that only some desktops show, an entry whose `TryExec`
  you cannot run, an entry that the desktop starts over D-Bus, or an entry
  for another program of the install, does not stop Soar from linking its
  own.
- When the install goes, through [`soar remove`](./remove.md) or after an
  update, Soar points the entry at the install that takes its place. When no
  install takes its place, or that install does not have the same program,
  Soar removes the entry, because it cannot run.

The app writes its entry when it starts, after the install. Thus the app
shows twice until Soar next installs, updates or links the package. An entry
that runs the app by name, or through the bin directory, belongs to no
install, and Soar leaves it alone. Soar also leaves an icon that the app
copied for itself, because nothing ties that icon to the install. Soar keeps
an entry that it cannot point at the other install, for example when that
install does not have the same program, while the install that it runs
stays. This applies to the desktop directory that Soar links into. In system
mode, Soar does not see the entries that an app writes in your home
directory.

### onelf dependency sets

An onelf package can run on a shared dependency set, such as GTK, instead of
bundling it. Soar fetches each set the package pins, checks it against the
pinned BLAKE3, keeps it in `onelf/platform` under the root of the profile the
package installs into, and links it into `~/.local/share/onelf/platform`
(`/usr/local/share/onelf/platform` with `--system`). The onelf runtime looks there first, so launching the package
fetches nothing into `~/.cache/onelf`. Packages pinning the same set share one
copy, and the set is removed with the last package that pins it.

If a set cannot be fetched, the install still succeeds and the package fetches
the set itself the first time it runs. A package packed with an onelf runtime
from before this directory existed does not look there, and keeps fetching its
sets into its own cache until it is rebuilt.

## When an Install Fails

When a download, a checksum check or another step fails before soar records
the install, soar deletes the package directory and the record of the failed
install. A version that was already installed stays installed and active.
The exception is a download that stopped part way and that the server can
continue. Soar keeps it, and the next install of the same version continues
the download. A `post_install` hook runs after soar records the install, so
its failure does not remove the install.

Soar does not install into a package directory that it did not create. If such
a directory has the name of the package, the install fails and the directory
stays as it is. Move it away and install again.

## Basic Installation

To install a package, use the `install` command or one of its aliases.

::: code-group

```sh [install]
soar install <package>
```

```sh [i]
soar i <package>
```

```sh [add]
soar add <package>
```

:::

Example: install the `soar` package.

```sh
soar add soar
```

## Input Types

A single argument to `soar add` can take several forms, each resolving the package differently.

### Package name

The plain name is searched across all synced repositories.

```sh
soar add bat
```

### Specific family

Where more than one project publishes a command of the same name, the family
says which one you mean. Prefix it with a `/`.

```sh
soar add <family>/<package>
```

Example: install `rg` as published by the ripgrep project.

```sh
soar add ripgrep/rg
```

The older `<package>#<pkg_id>` form still works and warns. Repositories
publishing the declarative format have no package id, so prefer the family.
The `<package>#all` selector was removed, and soar refuses it with an
error. Install by name, or use `<family>/<package>` to pick one variant.

### Specific repository

Append `:<repository_name>` to install from a specific repository.

```sh
soar add <package>:<repository_name>
```

Example: install the `7z` package from the `soarpkgs` repository.

```sh
soar add 7z:soarpkgs
```

### Pinned version

Append `@<version>` to pin the package at a specific version.

```sh
soar add <package>@<version>
```

Example: install the `soar` package and pin it at version `0.5.2`.

```sh
soar add soar@0.5.2
```

`soar update` skips a pinned package. See
[Pinned Packages](./update.md#pinned-packages).

::: warning No unpin yet
Currently there is no way to unpin the package. This will be introduced gradually.
To get a newer version, install it beside the pinned one with
`soar add <package> --keep`.
:::

### URL

You can install packages directly from a URL.

```sh
soar add <url>
```

Example: install an AppImage from a URL.

```sh
soar add https://example.com/releases/myapp-1.0.0.appimage
```

When installing from a URL, Soar attempts to automatically detect package metadata. You can override this behavior with the following flags.

| Flag | Description |
|------|-------------|
| `--name` | Override the package name |
| `--version` | Override the version |
| `--pkg-type` | Override the package type (e.g., appimage, flatimage, archive) |
| `--binary-only` | Install only binaries, skip other files |
| `--no-desktop` | Do not add a desktop entry or icon for the package |
| `--no-verify` | Skip checksum and signature verification |
| `--no-arch-check` | Install a package built for a machine this system does not run |
| `--portable [DIR]` | Set portable dir for home & config (optional value) |
| `--portable-home [DIR]` | Set custom home directory (optional value) |
| `--portable-config [DIR]` | Set custom config directory (optional value) |
| `--portable-share [DIR]` | Set custom share directory (optional value) |
| `--portable-cache [DIR]` | Set custom cache directory (optional value) |
| `--show` | Show all available variants for interactive selection |

Basic example:

```sh
soar add https://example.com/app.appimage --name myapp --version 2.0.0
```

Portable installation:

```sh
soar add https://example.com/app.AppImage \
  --name myapp \
  --portable-home ~/myapp
```

Soar identifies a package installed from a URL by its name and by where the
URL points: the host and the first two directories of the path. The filename
and a directory named after the release are not part of it. Thus the URL of a
newer release is the same package. To move to the newer release, install its
URL with `--force`. This replaces the installed release:

```sh
soar add https://example.com/releases/myapp-1.0.0.appimage
soar add https://example.com/releases/myapp-1.1.0.appimage --force
```

To keep the installed release, install the newer one with `--keep` instead.
Both releases stay installed, the newer one runs, and
[`soar use`](./use.md) switches between them:

```sh
soar add https://example.com/releases/myapp-1.1.0.appimage --keep
```

A query in the URL can select the file, as in `download?file=myapp.appimage`.
Thus a URL with a query keeps its filename and its query in the identity, and
each such URL is a different package. Soar keeps only a hash of the query, so a
token in the URL does not show in the package list. The name comes from the
path of the URL, not from the query. Use `--name` to give such a package a
better name.

A URL with another identity installs as another package, even when it gives
the same name. The new install runs, and the other one stays installed.
[`soar use`](./use.md) switches between them.

### Local file

You can install a file that is already on disk. Soar copies it into its packages directory. The path must look like a path, so a file in the current directory is written as `./file`.

```sh
soar add ./myapp-1.0.0-x86_64.AppImage
```

To leave the file where it is, pass `--integrate`. Soar links the file into the bin directory without copying it. For an AppImage or onelf binary, it also adds the desktop entry and icon the file ships. Any executable can be integrated, but archives are rejected, because they have to be extracted.

```sh
soar add ~/Applications/myapp.AppImage --integrate
```

An integrated file is listed and removed like any other package. `soar remove` takes away the links, desktop entry and icon, and leaves the file itself alone. `soar update` does not update it, because replacing the file is up to you. If you move or delete the file, the links stop working until you integrate it again.

## Installing Multiple Packages

List several packages after the command to install them together.

```sh
soar add <package1> <package2> <package3>
```

Example: install the `bat` and `7z` packages.

```sh
soar add bat 7z
```

## Portable Installation

Portable mode creates symlinks for application data directories (home, config, share, cache) to custom locations. This keeps application data self-contained or allows running from removable media.

::: warning Supported package types
Portable mode **only works** for AppImage, FlatImage, RunImage, and Wrappe packages. Static binaries and archive packages do **not support** portable mode.
:::

To install a package in portable mode:

```sh
soar add <package> --portable
```

You can specify custom directories for different data types.

| Flag | Description |
|------|-------------|
| `--portable [DIR]` | Set base portable directory (applies to home and config). Optional value: if no directory specified, uses package installation directory |
| `--portable-home [DIR]` | Custom home directory (creates symlink). Optional value |
| `--portable-config [DIR]` | Custom config directory (creates symlink). Optional value |
| `--portable-share [DIR]` | Custom share directory (creates symlink). Optional value |
| `--portable-cache [DIR]` | Custom cache directory (creates symlink). Optional value |

Example: install with a custom home directory.

```sh
soar add obsidian.AppImage --portable-home ~/.obsidian-data
```

Example: install with multiple custom directories.

```sh
soar add myapp.AppImage --portable-home ~/myapp --portable-config ~/myapp/config --portable-share ~/myapp/share --portable-cache ~/myapp/cache
```

::: info
Portable options create symlinks from the package's expected directories to your custom locations. These settings are stored in the database and reused on reinstallation.
:::

## Installation Flags

### Force installation

To force installation even if the package already exists, use the `--force` flag.

```sh
soar add <package> --force
```

Example: install the `bat` package even if it already exists.

```sh
soar add bat --force
```

### Keep other versions

`--keep` installs a package beside the versions that are already installed,
instead of in their place. Without a version, it installs the newest version.
The new install runs, and [`soar use`](./use.md) switches between the
versions.

```sh
soar add bat --keep
```

### Binary-only installation

By default, Soar extracts all files from a package. The `--binary-only` flag skips extracting non-essential files to save disk space.

```sh
soar add <package> --binary-only
```

This flag excludes:

- `*.png` and `*.svg` (icon files)
- `*.desktop` (desktop entry files)
- `LICENSE` (license files)
- `CHECKSUM` (checksum files)

Example: install `ripgrep` without icons, desktop files, and license.

```sh
soar add ripgrep --binary-only
```

::: info
This option is useful for minimal installations. However, excluding desktop files (`*.desktop`) means the package will not appear in your system's application menu.
:::

### Suppress package notes

Some packages display important information after installation. To suppress these notes, use the `--no-notes` flag.

```sh
soar add <package> --no-notes
```

Example: install `neovim` without displaying post-installation notes.

```sh
soar add neovim --no-notes
```

::: warning
Package notes often contain critical setup instructions or configuration tips. Use this flag with caution.
:::

### Interactive installation

By default, Soar installs a package automatically once your query resolves to a single match. Use the `--ask` flag to force a confirmation prompt before installation.

```sh
soar add <package> --ask
```

`--ask` is the opposite of `--yes`: it always prompts for confirmation before proceeding. To interactively choose between multiple variants of a package, use [`--show`](#show-package-information) instead.

### Non-interactive installation

By default, Soar prompts for confirmation before installing packages if multiple packages are found for the given query. To skip this prompt, use the `--yes` flag.

```sh
soar add <package> --yes
```

Example: install the `cat` package without confirmation.

```sh
soar add cat --yes
```

::: info
The `--yes` flag is useful for non-interactive installations, but it is generally recommended to use it with caution. It will install the first package if multiple packages are found.
:::

### Skip signature verification

By default, Soar verifies package signatures for security. To skip signature verification, use the `--no-verify` flag.

```sh
soar add <package> --no-verify
```

::: danger Security risk
Skipping signature verification exposes you to potentially compromised packages. Only use `--no-verify` with packages from trusted sources or during testing and development.
:::

Example: install a package from a trusted development build.

```sh
soar add https://internal.example.com/builds/myapp.appimage --no-verify
```

### Packages for another architecture

After the download, and before it links any command, Soar reads the ELF header
of each program and shared library in the package. When all of them are built
for machines that this system does not run, Soar refuses the install, and an
install that it was to replace stays. For example, an `aarch64` AppImage does
not install on an `x86_64` system. An `x86_64` system also runs `i386`
programs, and an `aarch64` system also runs 32-bit Arm programs. A package with
one program for this system installs, since an archive can ship programs for
several machines. Soar does not check a package that has no ELF programs, such
as one of scripts, and it does not check a recipe, which names the
architecture of each artifact itself. If Soar cannot read a directory of the
package and finds no program that runs on this system, the install fails,
since that directory can hold the programs.

If your system runs such programs through an emulator, such as qemu with
`binfmt_misc`, install the package with `--no-arch-check`:

```sh
soar add https://example.com/app-aarch64.AppImage --no-arch-check
```

Soar records that the package was installed this way. Updates, reinstalls and
installs of other versions of the package keep this setting, so they need no
flag. In `soar.stav`, set `arch_check = false` in the block of the package.
Set `arch_check = true` there to check the package again. `soar apply` and
updates of the declared package use the setting, and an install that passes
the check clears the recorded exemption. A plain `soar install` keeps the
recorded exemption.

### Show package information

To interactively browse and select package variants before installing, use the `--show` flag.

```sh
soar add <package> --show
```

This opens an interactive picker that displays:

- All available versions and variants of the package
- `[installed]` marker next to already-installed versions
- Package details (name, version, repository, family)

Example: browse all `bat` variants interactively.

```sh
soar add bat --show
```

::: info
Unlike a non-interactive display, `--show` always presents an interactive selection menu. You can choose which variant to install or cancel without installing anything.
:::

## Advanced Scenarios

### Combining flags

You can combine multiple installation options for complex scenarios.

```sh
soar add bat --yes --no-notes
soar add ripgrep --yes --binary-only
```

### Self-contained portable setup

For AppImage, FlatImage, RunImage, and Wrappe applications that need to be completely self-contained, for example on a USB drive:

```sh
soar add obsidian.AppImage \
  --portable-home /media/usb/obsidian/home \
  --portable-config /media/usb/obsidian/config
```

## Exit Status

Soar installs every package that it can. If a named package is not found or
fails to install, soar exits with status 1 after it handles the other
packages. A package that is already installed is skipped, and the command can
still exit with status 0. See [Exit Status](./cli-reference.md#exit-status).

## Troubleshooting

### Package not found

Check the package name spelling, sync repositories, or try installing from URL directly.

```sh
soar search <name>
soar sync
```

### Multiple packages found

Use `--ask` to choose interactively, specify a repository with `<package>:<repo>`, or use `--yes` for the first match.

### Permission denied

Verify profile permissions or use `sudo` with `--system` mode.

### Portable mode not working

Portable mode only works for AppImage, FlatImage, RunImage, and Wrappe packages. Static binaries and archives are not supported.

For more troubleshooting, see [Health Check](./health.md).

## Related Topics

- [Removing Packages](./remove.md)
- [Updating Packages](./update.md)
- [Searching Packages](./search.md)
