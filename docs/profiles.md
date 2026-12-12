---
title: Profiles
description: Isolated package environments in soar, with path resolution, usage, and system mode.
---

# Profiles

Profiles are isolated package environments that allow you to maintain separate package sets for different purposes. Each profile has its own root directory and package storage.

## Profile Configuration

Each profile is declared in your Soar configuration file (`~/.config/soar/soar.stav` for user, `/etc/soar/soar.stav` for system) as a `profile` block. The block label is the name of the profile.

### Profile Structure

```stav
profile work {
  root     = "/path/to/profile/root"
  packages = "/path/to/packages"
}
```

- **`root`** (optional): Root directory for the profile. Defaults to `$XDG_DATA_HOME/soar`, or `/opt/soar` in system mode.
- **`packages`** (optional): Custom location for package storage. If not set, defaults to `<root>/packages`.

The `default` profile always exists, so a block for it only changes it. `settings { profile = "work" }` makes another profile the one that commands use when `--profile` names none.

### Path Resolution Priority

Soar resolves paths in this order (highest priority first):

1. **Environment variables** (`SOAR_BIN`, `SOAR_DB`, `SOAR_CACHE`, `SOAR_PACKAGES`, `SOAR_REPOSITORIES`, `SOAR_PORTABLE_DIRS`)
2. **Global configuration overrides** (`bin`, `db`, `cache` and the other fields of `settings { paths { ... } }`)
3. **Profile-specific paths** (computed from `root`)

::: warning Precedence
Global configuration paths and environment variables take precedence over profile-computed paths. If you set `bin` in `settings { paths { ... } }` or the `SOAR_BIN` environment variable, it will be used instead of the profile's `<root>/bin`.
:::

### Computed Paths

From the `root`, Soar automatically derives these paths (unless overridden):

| Path | Computed As | Can Override With |
|------|-------------|-------------------|
| Packages | `<root>/packages` (or `packages` if set) | `SOAR_PACKAGES` env var |
| Binaries | `<root>/bin` | `paths { bin }` or `SOAR_BIN` env var |
| Database | `<root>/db` | `paths { db }` or `SOAR_DB` env var |
| Cache | `<root>/cache` | `paths { cache }` or `SOAR_CACHE` env var |
| Repositories | `<root>/repos` | `paths { repositories }` or `SOAR_REPOSITORIES` env var |
| Portable Dirs | `<root>/portable-dirs` | `paths { portable }` or `SOAR_PORTABLE_DIRS` env var |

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

Use the `--profile <name>` flag with any Soar command:

```bash
# Install to specific profile
soar --profile dev install neovim
soar --profile testing install ripgrep

# List packages in a profile
soar --profile dev list

# Remove from a profile
soar --profile testing remove ripgrep

# Update packages in a profile
soar --profile dev update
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

Profile with `root = "~/.local/share/soar"`:

```
~/.local/share/soar/
├── bin/              # Symlinks to package binaries
├── cache/            # Download cache
├── db/               # Package database
├── packages/         # Installed packages
├── repos/            # Repository metadata
└── portable-dirs/    # Portable app data
```

## Summary

Profiles provide simple, file-based environment isolation:

- **Configuration**: Declare profiles in `soar.stav` as `profile` blocks with optional `root` and `packages`
- **Usage**: Specify profiles with `--profile <name>` flag
- **Path Priority**: Environment variables > global config overrides > profile-computed paths
- **Computed Paths**: bin, db, cache, repos, portable-dirs are automatically derived from `root` unless overridden
- **System Mode**: Use `--system` flag for system-wide installations
- **Environment Override**: `SOAR_ROOT` overrides profile `root` at runtime, and `SOAR_SYSTEM_ROOT` does the same in system mode
