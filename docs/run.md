---
title: Run Packages
description: Run packages on demand without installing them into your PATH or desktop environment.
---

# Run Packages

Soar lets you run packages without installing them permanently on your system. The package files are still downloaded and stored, but they are not integrated into your system PATH or desktop environment. This is ideal for trying out applications or running one-off tasks.

## Run vs Install

| Feature | `soar run` | `soar install` |
|---------|-----------|----------------|
| **PATH Integration** | ❌ Not added to PATH | ✅ Added to profile's bin directory |
| **Desktop Integration** | ❌ No desktop entries | ✅ Desktop entries created |
| **Persistence** | ✅ Files stored for reuse | ✅ Permanently installed |
| **Symlinks** | ❌ No symlinks created | ✅ Symlinks for `provides` entries |
| **Quick Access** | Must use full command | Available from anywhere |
| **Cleanup** | `soar clean --cache`, or removal from the cache directory | Managed via `soar remove` |
| **Use Case** | Try before installing, one-off tasks | Daily use applications |

::: tip When to use run
Reach for `run` when testing a new tool, running a security scanner occasionally, trying different versions, or when you do not want to clutter your PATH.
:::

## Basic Usage

The basic syntax for running a package is:

```sh
soar run <package> [-- command arguments...]
```

The first argument after `run` is the package name. The arguments after `--` go to the package's binary. Without `--`, soar reads an argument that starts with `-` as its own option.

### Example: run feroxbuster

```sh
soar run feroxbuster -- --url https://example.com --depth 2
```

### Example: run a specific version

```sh
soar run python@3.11 -- --version
```

## Command Options

The `run` command supports several options to control package selection and behavior.

### `--yes` / `-y`

Skip all prompts and automatically select the first available package variant.

```sh
soar run --yes feroxbuster
```

This is useful for scripting or when you are confident in the default selection.

### `--repo-name <REPO>` / `-r <REPO>`

Specify which repository to fetch the package from.

```sh
soar run --repo-name main python
```

This is helpful when the same package exists in multiple repositories.

## Command Passing

The arguments after `--` are passed directly to the package's binary:

```sh
soar run feroxbuster -- --url https://example.com --depth 2 --threads 10
```

In this example:

- `feroxbuster` is the package name.
- `--url https://example.com --depth 2 --threads 10` are arguments passed to feroxbuster.

::: info Argument parsing
The first non-option argument is treated as the package name. Arguments that do not start with `-` can follow it directly, as in `soar run jq '.name' data.json`. Put `--` before the first argument that starts with `-`, because soar reads such an argument as its own option. For example, soar reads `-c` in `soar run python -c 'print(1)'` as its `--config` option.
:::

### Example: running with complex arguments

```sh
soar run python -- -c "print('Hello from Soar!')"
```

```sh
soar run node -- --eval "console.log('Node.js via Soar')"
```

## Storage and Caching

Soar caches run packages in the `bin` directory of its cache to avoid
re-downloading. By default that is `~/.local/share/soar/cache/bin`. The
`cache` entry of `settings { paths }` and the `SOAR_CACHE` variable move it,
and `soar env` shows the cache directory in use.
Each package version gets its own directory there, named
`<name>-<version>-<hash>`, as in `jq-1.8.2-4311c64431be`. The hash is the
first 12 characters of the checksum the package publishes. A package without a
checksum gets a hash of its repository, family, name, version and source
instead.

- **Downloads once.** The package is downloaded on first run.
- **Reuses cached binary.** Subsequent runs use the cached copy. When the cached binary is the downloaded file itself and the package publishes a checksum, soar first checks it against that checksum, unless you pass `--no-verify`. It downloads the file again if it no longer matches. An archive without a file list is an exception. Its cached binary is the file taken out of the archive, which does not match the checksum of the archive. Unless you pass `--no-verify`, Soar then downloads the archive again on each run, and a run without network access fails.
- **Validates checksums.** A download that does not match the published checksum is an error. With `--no-verify`, Soar skips this check. An OCI download is checked against its digest instead, even with `--no-verify`. A package with neither a checksum nor an OCI digest runs only with `--no-verify`.
- **Separate from installed packages.** Run packages use the cache directory, not the packages directory.

::: info Cached binaries persist
Cached binaries persist for faster subsequent execution. When you no longer need them, run `soar clean --cache`, or delete their directories from the `bin` directory of the cache.
:::

## Practical Examples

### Try before you install

```sh
# Test a network scanner
soar run feroxbuster -- --help

# If you like it, install it permanently
soar install feroxbuster
```

### Run specific versions

```sh
# Run Python 3.11 for a specific script
soar run python@3.11 script.py

# Run Node.js 20 for a project
soar run node@20 -- --version
```

### Run from a specific repository

```sh
# Run from the 'testing' repository
soar run --repo-name testing experimental-tool

# Run a specific version
soar run nvim@0.10.1 -- --version
```

### One-off tasks

```sh
# Run a security audit without installing tools permanently
soar run semgrep -- --config auto /path/to/code

# Process a file with a specialized tool
soar run jq '.filter | map(select(.value > 10))' data.json
```

### Scripting with --yes

```sh
#!/bin/bash
# Automated security scan
soar run --yes feroxbuster -- --url "$TARGET" --output scan-results.txt
soar run --yes nuclei -- -u "$TARGET" -severity critical
```

## Cleanup

Run packages are stored in the cache directory and are not tracked in the installed packages database. To remove them:

```sh
# Clean all cached run packages
soar clean --cache

# Or remove the directory of one package version, with the default cache path
rm -r ~/.local/share/soar/cache/bin/<name>-<version>-<hash>
```

If you changed the cache path, use the cache directory that `soar env` shows.

`soar clean --cache` deletes the whole cache directory that `soar env` shows.
It deletes everything under that directory. With the default paths, only
`soar run` keeps files there, so the command removes cached run packages and
nothing that is installed. If you set the cache path, use a directory that
holds nothing else. Profiles can share one cache directory, for
example when they have the same root or when the cache path is set. The
command then removes the cached run packages of all of them. Run
`soar -p <profile> env` to see the cache directory of a profile.

::: warning Run packages are not tracked by soar remove
Use `soar clean --cache` to remove cached run packages, or delete their directories from the `bin` directory of the cache.
:::

## Tips and Best Practices

1. **Use `--yes` in scripts** to avoid interactive prompts.
2. **Name a version** with `package@version` when you need exact version control.
3. **Use `--repo-name`** to select packages from specific repositories.
4. **Pass `--help`** to see package-specific options: `soar run package -- --help`.
5. **Combine with shell features** for powerful one-liners.

::: tip Create aliases for frequently-run packages
```sh
alias py311='soar run python@3.11 --'
alias node20='soar run node@20 --'
```
:::
