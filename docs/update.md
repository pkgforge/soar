---
title: Update Packages
description: Keep installed packages current with soar update, including options, version determination, and recovery behavior.
---

# Update Packages

Soar keeps your installed packages current with a single command family. This guide covers every update operation, the available options, and how Soar determines and applies new versions.

## Quick Start

Update all installed packages to their latest versions:

```sh
soar update
```

Update specific packages by name:

```sh
soar update <package1> <package2>
```

For example, update `7z` and `bat` together:

```sh
soar update 7z bat
```

When several projects publish the same name, use `family/name` to choose
the installed package. You can also specify its installed version and repository:

```sh
soar update busybox/cat
soar update --check busybox/cat@1.36.1:main
```

Soar selects the first package matching all the qualifiers. When several
versions of that package are installed, it checks the active version unless
you name a specific installed version. If none matches, a declaration in
`soar.stav` can still supply a fresh install of the requested family.
Soar does not select another installed family instead.
For a local package, a family-qualified update also skips a download whose
URL resolves to a different family.

## Update Options

The `update` command supports the following options:

| Option | Description |
|--------|-------------|
| `--ask` | Prompt for confirmation before updating each package |
| `--keep` | Install the update and retain older versions |
| `--no-verify` | Skip checksum and signature verification |

### Ask for Confirmation

Use `--ask` to review each package before it is updated:

```sh
soar update --ask
soar update <package> --ask
```

Soar prompts for each package update so you can approve or skip it.

### Keep Older Versions

Use `--keep` to install the update alongside the previous version:

```sh
soar update bat --keep
```

When upgrading an active package, the new version normally takes its
place. Soar leaves unrelated files in the command directory alone. To
switch back, run [`soar use bat`](./use.md) and select the older version.
Retained copies take up disk space and are not pinned by this option.
A later upgrade without `--keep` can remove unpinned versions.

A desktop entry that the app wrote for itself is pointed at the new
version. See [Entries that apps write](./install.md#entries-that-apps-write).

Soar keeps distinct versions. A recipe or update feed can replace a build
of the same version, for example after a change to the recipe's file layout.
A repository update skips a version that is already installed.
If the requested release is already installed and unchanged, updating
leaves your active version alone. Use `soar use` to switch between them.

To refresh repository metadata without installing anything, run `soar sync`.

### Skip Verification

Use `--no-verify` to skip signature and checksum verification during updates:

```sh
soar update <package> --no-verify
```

::: danger Security risk
Skipping verification exposes you to potentially compromised updates. Only use it with sources you trust.
:::

## Version Determination

### Repository Packages

For packages installed from repositories, Soar determines the latest version from the package database:

```sh
soar update bat
```

This updates `bat` to the latest version available in the repository it was installed from.

Soar checks the installed family and package ID before comparing versions.
If the repository drops one of those fields for every variant of that name,
Soar can still update the package when the remaining information identifies
a single variant. Several versions of that variant are fine. If the repository
publishes only a different family or ID, or the match is ambiguous, Soar warns
and skips the update. For example, an installed `b/tool` will not switch to
`a/tool` when `b/tool` disappears.

An older install may have a package ID and no recorded family. If the
repository now lists several families without IDs, run `soar search tool`
and check which project you want. Use `soar install --show tool` to select
the intended variant. A `family/name` query cannot select an installed
record with no family.

Some packages use a commit hash as their version. Commit hashes have no
order, so Soar compares the dates that the repository publishes for the
builds. The build with the later date is newer, and a build without a date
is older than a build with a date. Soar never offers an older build as an
update while the repository still lists the installed build. Soar does not
keep the date of an installed build, so an installed build that the
repository no longer lists counts as a build without a date. If neither
build has a date, Soar treats a build with a different checksum as an
update. `soar install` and `soar download` use the same
dates to pick the newest build.

### Packages Installed From a URL

A package installed from a URL records where it came from, so it can be checked
again later. You can name it by that URL or by the name it installed under:

```sh
soar update https://github.com/owner/repo/releases/download/v1.2.3/tool-linux-x86_64.AppImage
soar update tool
```

Soar decides what to update to in this order.

1. **The feed the artifact carries.** An AppImage can record where its updates
   come from in a `.upd_info` section. That is the publisher's own statement of
   how the package updates, so it is followed first, and the new artifact is
   fetched over [zsync](#delta-updates-over-zsync). Soar reads every form
   [appimageupdate](https://github.com/pkgforge-dev/appimageupdate) publishes:

   | Form |
   |------|
   | `zsync\|<url>` |
   | `gh-releases-zsync\|<owner>\|<repo>\|<tag>\|<filename>` |
   | `gl-releases-zsync\|<owner>\|<repo>\|<tag>\|<filename>` |
   | `cb-releases-zsync\|<owner>\|<repo>\|<tag>\|<filename>` |
   | `gitea-releases-zsync\|<instance>\|<owner>\|<repo>\|<tag>\|<filename>` |
   | `forgejo-releases-zsync\|<instance>\|<owner>\|<repo>\|<tag>\|<filename>` |

   `<filename>` is a glob. `<tag>` is a tag name, or `latest` for the newest
   stable release, `latest-pre` for the newest prerelease, or `latest-all` for
   whichever of the two is newest.
2. **The release the download came from.** Where the URL points at a release on
   GitHub, GitLab, Codeberg, Gitea or Forgejo, the newest release of that
   project decides. This is what covers archives and plain binaries, which have
   nowhere to carry a feed.
3. **Neither**, for a URL that is not a forge release and whose artifact
   declares nothing. There is no way to tell a new build from the installed one,
   so the package is left alone.

A feed that cannot be resolved at all, because the tag it names was deleted,
falls through to the release source rather than leaving the package stuck.

The update keeps the name and family that the package was installed under, even
when the feed or the release is on another host. It replaces the installed
release. With `--keep`, the installed release stays when the new version is a
different one. An update from the release source takes the
release tag as its version, without a leading `v`. An update from the feed does
the same when the new artifact is an asset of a forge release with a tag such
as `v1.2.3`. Otherwise it takes the version in the artifact's filename, or else
the build date of the artifact, such as `20261209`. When the feed gives
neither, the installed version stays.

::: tip
Checking a release uses the forge's API, which is rate limited. GitHub's limit
of 60 requests an hour is the one you are likely to meet; setting
`GITHUB_TOKEN` or `GH_TOKEN` raises it to 5,000. See
[Forge Rate Limits](./configuration.md#forge-rate-limits).
:::

### Delta Updates Over zsync

A publisher offering a zsync feed publishes a control file describing the
artifact block by block. Soar uses it twice: to decide whether the artifact
differs from the installed copy, without downloading it, and then to fetch only
the blocks that changed, reusing the rest from the copy already on disk. The
result is verified against the control file's checksums before it replaces the
installed package.

If you kept another version and the feed names it, Soar compares its
checksum too. An unchanged copy stays available for `soar use`. A new
build with the same version replaces that copy and becomes active.

Where a release publishes a `.zsync` file beside the artifact, an update
following that release uses it too.

## Profile Handling

Repository updates use the profile recorded for the installation. A recipe
can set its own profile in `soar.stav`. Changing it can move the installation
to another package directory even when the recipe version stays the same.

## Cross-Repository Update Behavior

A package always updates from the same repository it was installed from. Even if a newer version exists in a different repository, Soar will not use it.

::: warning
The update process ignores updates from any repository other than the one the package was installed from.
:::

To switch a package to a different repository, remove it and add it again from the new source:

```sh
# Remove from the original repository
soar remove bat

# Install from the new repository
soar add bat:soarpkgs
```

Future updates then follow the new repository:

```sh
# Installed from 'official', so only 'official' is checked for updates
soar update bat
```

## Update Behavior

### What Happens During an Update

When you update a package, Soar:

1. Checks for an update from the package's source.
2. Downloads it and performs the applicable integrity checks.
3. Installs the new files, updates command links and records the installation.
4. Removes superseded unpinned versions after a successful upgrade unless you
   requested `--keep`.

### Backup and Recovery

An upgrade to a distinct version leaves the current installation in place
while downloading the new one. For a replacement in the same directory,
Soar sets the old files aside temporarily so it can restore them if the
download fails. This temporary copy is discarded once the replacement is
recorded. It is not a backup of application data or changes made by hooks.

Soar publishes manual page and enabled shell completion links only after
it marks the package installed. A failure before that point leaves those
links alone. A failed `post_install` hook does not undo a recorded install
or its links.

### Packages Changed Outside Soar

Soar does not update a package whose files changed after Soar installed it,
such as an AppImage that updated itself. An update could put an older build
over the newer one. Soar shows a warning instead. See
[Modified Packages](./health.md#modified-packages).

### Pinned Packages

A package installed with a version, such as `soar install bat@0.26.1`, is
pinned. A version written in `soar.stav` pins a repository package too.
`soar update` skips a pinned package, also when you name it, and also with
`--keep`. When you name it, Soar shows a warning that tells you how to get
a newer version:

```sh
soar update bat
# [WARN] bat: pinned to 0.26.1, not updating it. Run `soar install bat:soarpkgs --keep` to install the newest version beside it.
```

`soar install bat:soarpkgs --keep` installs the newest version beside the
pinned one and makes it active. The pinned version stays installed, and
[`soar use bat`](./use.md) switches back to it. Later updates of `bat`
update the active version. If the newest version is already installed, the
install skips it. Run `soar use bat` to switch to it instead.

When the version comes from `soar.stav`, the warning names that file instead.
Write the new version there and run `soar apply`.

### Batch Updates

Update multiple packages in one command, optionally with confirmation:

```sh
soar update bat ripgrep fd
soar update --ask bat ripgrep fd
```

## Best Practices

Keep packages up to date for security fixes and new features:

```sh
soar update
```

Review updates before they apply with `--ask`:

```sh
soar update --ask
```

Verify package sources before updating:

```sh
soar info <package>
```

For critical applications, back up your data before updating:

```sh
soar update --ask <critical-app>
```

Update specific packages when you are concerned about compatibility:

```sh
soar update <package1> <package2>
```

## Scenarios

### Update All Packages

```sh
soar update
```

Updates all installed packages to their latest versions from their original repositories.

### Update with Confirmation

```sh
soar update --ask
```

Review each package update before proceeding.

### Update a Specific Package

```sh
soar update ripgrep
```

Updates only the `ripgrep` package.

### Update All Packages and Retain Older Versions

```sh
soar update --keep
```

Installs available updates while keeping previous versions available for `soar use`.

### Move a Package to a Different Repository

```sh
# Current setup uses the 'official' repository
soar remove bat

# Switch to the 'soarpkgs' repository
soar add bat:soarpkgs

# Future updates use 'soarpkgs'
soar update bat
```

## Exit Status

Soar updates every package that it can. If an update fails, or a package
named on the command line is not installed, soar exits with status 1 after it
handles the other packages. This also applies to `soar update --check`. A
package that is already up to date is not a failure. See
[Exit Status](./cli-reference.md#exit-status).

## Troubleshooting

### Update Fails with a Signature Error

Verify the package source is trusted, and only skip verification when you are certain:

```sh
soar info <package>
soar update --no-verify <package>  # Only if the source is trusted
```

### Update Is Stuck or Slow

Check your network connection and repository status:

```sh
soar sync
soar update <package>
```

### Version Did Not Change

Confirm the package actually has a newer version available:

```sh
soar query <package>
```

### Cannot Update from a Different Repository

This is by design. Remove the package and reinstall it from the new repository:

```sh
soar remove <package>
soar add <package>:<new-repo>
```

For more help, see [Health Check](./health.md).

## Related Commands

- [Installing Packages](./install.md)
- [Removing Packages](./remove.md)
- [Searching Packages](./search.md)
