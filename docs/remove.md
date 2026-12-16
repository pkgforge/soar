---
title: Removing Packages
description: Remove installed packages with soar, including specific variants, multiple packages at once, and cleanup of broken or partial installations.
---

# Remove Packages

Soar provides straightforward commands for removing installed packages from your system. This guide covers the removal options, what happens during removal, and troubleshooting tips.

## Usage

To remove a package, use the `remove` command or one of its aliases.

### Removing a single package

::: code-group

```sh [remove]
soar remove <package>
```

```sh [r]
soar r <package>
```

```sh [del]
soar del <package>
```

:::

Example: remove `7z`.

```sh
soar remove 7z
```

### Command options

The `remove` command supports the following options.

| Option | Description |
|--------|-------------|
| `--yes` | Skip confirmation prompts. When asked to choose one variant, select the first match. With `--all`, remove all matches. |
| `--all` | Remove every installed variant that matches the supplied package query. |

#### Using --yes

Skip interactive prompts when removing packages.

```sh
# Remove without confirmation
soar remove --yes 7z

# Automatically select first match when multiple variants exist
soar remove --yes bat
```

#### Using --all

With a bare name, remove every installed variant across all families, repositories and versions.

```sh
# Remove every installed variant of bat
soar remove --all bat

# Remove all installed versions of rg in the ripgrep family
soar remove --all ripgrep/rg

# Remove with --yes to skip bulk confirmation
soar remove --all --yes cat
```

::: warning Check the scope
`--all` keeps any family, repository, version or legacy package ID in the query.
For example, `soar remove --all ripgrep/rg:main` removes only the matching
installs from `main`. Adding `--yes` skips the bulk confirmation.
:::

### Removing multiple packages

Remove multiple packages in a single command.

```sh
soar remove <package1> <package2> <package3>
```

Example: remove `7z` and `bat`.

```sh
soar remove 7z bat
```

::: info
If you provide only the package name and several variants match, you will be prompted to select ONE package to remove. Use `--all` to remove all variants.
:::

### Removing a package installed from a URL

A package installed from a URL can be removed by that URL, which saves working
out what it installed as:

```sh
soar remove https://github.com/owner/repo/releases/download/v1.2.3/tool-linux-x86_64.AppImage
```

This keeps working after the package has been updated, when the URL no longer
matches the artifact currently installed.

### Removing a package from a specific family

```sh
soar remove <family>/<package>
```

Example: remove `rg` as published by the ripgrep project.

```sh
soar remove ripgrep/rg
```

If that family is not installed, Soar reports the query as not installed
and leaves other families alone. If several variants of the requested
family match, only those variants enter the selection.

An existing local path takes precedence over a package query. If
`ripgrep/rg` also exists in the current directory, run the family query
from another directory or qualify it with its repository.

## What Happens During Removal

When you remove a package, Soar performs these cleanup operations.

1. **Pre-Remove Hook** (if configured)
2. **Binary Symlink Removal** from `~/.local/share/soar/bin`
3. **Provides Symlink Cleanup** for alternative names
4. **Desktop Entry Removal** from `~/.local/share/applications`
5. **Icon Symlink Cleanup** from `~/.local/share/icons`
6. **Package Directory Removal** from `~/.local/share/soar/packages`
7. **Cache Handling**: download cache preserved (use `soar clean --cache` to reclaim)
8. **Database Cleanup**: removes the package record and portable entries

Example output:

```
Removed 7z#upstream.release:official (24.08)
  - Removed binary: ~/.local/share/soar/bin/7z
  - Removed directory: ~/.local/share/soar/packages/7z-24.08
  - Reclaimed 2.3 MiB
```

## Partial vs Complete Removal

### Complete removal

A complete removal occurs when:

- The package was successfully installed (`is_installed = true`)
- All files and symlinks are properly cleaned up
- The package is removed from the database

This is the normal and expected removal process.

### Partial removal (broken packages)

A partial or incomplete installation can occur when:

- The installation process was interrupted (network failure, system crash)
- Disk space ran out during installation
- The package was manually deleted from the filesystem

These are marked as **broken packages** in Soar's database (`is_installed = false`).

#### Identifying broken packages

To check for broken or incomplete installations:

```sh
soar health
```

Example output showing broken packages:

```
Broken Packages (1):
  7z#upstream.release:official /home/user/.local/share/soar/packages/7z-24.08
```

#### Removing broken packages

To remove all broken packages:

```sh
soar clean --broken
```

This command:

- Lists all broken packages in the database
- Removes their directories (if they still exist)
- Removes any leftover symlinks
- Cleans up database entries

## Exit Status

Soar removes every package that it can. If a named package is not installed
or fails to remove, soar exits with status 1 after it handles the other
packages. If you cancel a prompt, that is not a failure. See
[Exit Status](./cli-reference.md#exit-status).

## Troubleshooting

### Stuck or incomplete removals

Check system health and fix broken symlinks.

```sh
soar health
soar clean --broken-symlinks
```

### Package will not remove

Check file permissions, ensure the package is not running, and use verbose mode.

```sh
ls -la ~/.local/share/soar/packages/
pgrep -a <package>
soar --verbose remove <package>
```

For more help, see [Health Check](./health.md).

### Manual cleanup

For manual cleanup of stuck packages:

1. Find the package directory.

   ```sh
   soar info | grep <package>
   ```

2. Remove the directory manually.

   ```sh
   rm -rf ~/.local/share/soar/packages/<package-directory>
   ```

3. Remove symlinks manually.

   ```sh
   rm -f ~/.local/share/soar/bin/<package>
   ```

4. Run a health check.

   ```sh
   soar health
   ```

5. Clean up any remaining broken symlinks.

   ```sh
   soar clean --broken-symlinks
   ```

::: warning Destructive commands
The `rm -rf` and `rm -f` commands above permanently delete files. Double-check each path before running them, since there is no undo.
:::
