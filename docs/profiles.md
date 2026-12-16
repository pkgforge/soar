---
title: Profiles
description: Separate package directories in soar, with path resolution, usage, and system mode.
---

# Profiles

Profiles keep packages for different purposes in separate directories. Each
profile has its own packages and cache directories under its root.

All profiles share one bin directory, one database, one set of repository
metadata and one portable data directory. These come from the root of the
default profile, which is the profile that `settings { profile }` names. Thus
the commands of every profile are linked into the same bin directory, and
`soar info` shows the installed packages of every profile.

## Profile Configuration

Each profile is declared in your Soar configuration file (`~/.config/soar/soar.stav` for user, `/etc/soar/soar.stav` for system) as a `profile` block. The block label is the name of the profile.

### Profile Structure

```stav
profile work {
  root     = "/path/to/profile/root"
  packages = "/path/to/packages"
}
```

- **`root`** (optional): Root directory for the profile's packages and cache. Defaults to `$XDG_DATA_HOME/soar`, or `/opt/soar` in system mode.
- **`packages`** (optional): Custom location for package storage. If not set, defaults to `<root>/packages`.

The `default` profile always exists, so a block for it only changes it. `settings { profile = "work" }` makes another profile the one that commands use when `--profile` names none.

::: warning
`settings { profile }` also chooses the root of the shared bin directory,
database, repository metadata and portable data. If the named profile has
another root, soar uses another database and bin directory, and it does not
see the packages recorded in the old database.
:::

### Path Resolution Priority

Soar resolves paths in this order (highest priority first):

1. **Environment variables** (`SOAR_BIN`, `SOAR_DB`, `SOAR_CACHE`, `SOAR_PACKAGES`, `SOAR_REPOSITORIES`, `SOAR_PORTABLE_DIRS`)
2. **Global configuration overrides** (`bin`, `db`, `cache` and the other fields of `settings { paths { ... } }`)
3. **Paths computed from a profile's `root`**

::: warning Precedence
Global configuration paths and environment variables take precedence over profile-computed paths. If you set `bin` in `settings { paths { ... } }` or the `SOAR_BIN` environment variable, soar uses it instead of `<root>/bin` of the default profile.
:::

### Computed Paths

Soar computes these paths when nothing overrides them. The packages and cache
paths come from the root of the profile in use. The other paths come from the
root of the default profile, whichever profile is in use.

| Path | Computed As | Can Override With |
|------|-------------|-------------------|
| Packages | `<root>/packages` of the profile in use (or its `packages`) | `SOAR_PACKAGES` env var |
| Cache | `<root>/cache` of the profile in use | `paths { cache }` or `SOAR_CACHE` env var |
| Binaries | `<root>/bin` of the default profile | `paths { bin }` or `SOAR_BIN` env var |
| Database | `<root>/db` of the default profile | `paths { db }` or `SOAR_DB` env var |
| Repositories | `<root>/repos` of the default profile | `paths { repositories }` or `SOAR_REPOSITORIES` env var |
| Portable Dirs | `<root>/portable-dirs` of the default profile | `paths { portable }` or `SOAR_PORTABLE_DIRS` env var |

`soar --profile <name> env` prints the paths that a profile uses.

### Minimal Configuration

The `default` profile needs no block. Its root is `~/.local/share/soar`, the
same as this block writes out:

```stav
profile default {
  root = "~/.local/share/soar"
}
```

This creates:

- `~/.local/share/soar/packages/` - Installed packages
- `~/.local/share/soar/bin/` - Binary symlinks (unless overridden globally)
- `~/.local/share/soar/cache/` - Download cache (unless overridden globally)
- `~/.local/share/soar/db/` - Package database (unless overridden globally)

### Custom Packages Path

```stav
profile production {
  root     = "/opt/soar/production"
  packages = "/opt/soar/production/packages"
}
```

## Using Profiles

### Specifying a Profile

Use the `--profile <name>` flag to install into a profile:

```bash
soar --profile dev install neovim
soar --profile testing install ripgrep
```

Soar records the profile of each installation. Commands that act on installed
packages, such as `info`, `remove`, `update` and `use`, find every package in
the shared database. Thus these commands need no `--profile`. An update keeps
a package in the profile it was installed into. A package that `soar.stav`
declares goes to the profile that the declaration names, or to the profile in
use when the declaration names none.

```bash
soar info
soar remove ripgrep
soar update
```

### Environment Variable Override

The `SOAR_ROOT` environment variable overrides the `root` setting for any profile:

```bash
SOAR_ROOT=/tmp/test-soar soar install neovim
```

In system mode the variable is `SOAR_SYSTEM_ROOT`. `SOAR_ROOT` is ignored there,
including inside a config value such as `db = "$SOAR_ROOT/db"`, which a
system config reads as `SOAR_SYSTEM_ROOT`.

### System Mode

Use the `--system` flag (`-S`) to operate in system-wide mode. This changes the config location to `/etc/soar/soar.stav` and typically requires root privileges:

```bash
sudo soar --system install git
sudo soar --system --profile global add node
```

## Profile Examples

### Development vs Production

```stav
# ~/.config/soar/soar.stav
profile dev {
  root = "~/dev-soar"
}

profile production {
  root = "~/prod-soar"
}
```

```bash
# Install development tools
soar --profile dev install rustc cargo node

# Install production-grade tools
soar --profile production install nginx postgresql
```

The packages go to `~/dev-soar/packages` and `~/prod-soar/packages`. Their
commands are linked into the bin directory of the default profile.

### System-Wide Profile

```stav
# /etc/soar/soar.stav
profile global {
  root = "/opt/soar"
}
```

```bash
sudo soar --system --profile global install git
```

## Directory Structure

The default profile, with `root = "~/.local/share/soar"`:

```
~/.local/share/soar/
├── bin/              # Symlinks to package binaries
├── cache/            # Download cache
├── db/               # Package database
├── packages/         # Installed packages
├── repos/            # Repository metadata
└── portable-dirs/    # Portable app data
```

Another profile, with `root = "~/dev-soar"`, holds only its own packages and
cache:

```
~/dev-soar/
├── cache/            # Download cache
└── packages/         # Installed packages
```

## Summary

Profiles keep packages in separate directories:

- **Configuration**: Declare profiles in `soar.stav` as `profile` blocks with optional `root` and `packages`
- **Usage**: Specify profiles with `--profile <name>` flag
- **Path Priority**: Environment variables > global config overrides > profile-computed paths
- **Computed Paths**: each profile's `root` holds its packages and cache. The bin, db, repos and portable-dirs paths come from the root of the default profile unless overridden
- **System Mode**: Use `--system` flag for system-wide installations
- **Environment Override**: `SOAR_ROOT` overrides profile `root` at runtime, and `SOAR_SYSTEM_ROOT` does the same in system mode
