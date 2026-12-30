# Repository Guidelines

Soar is a distro-independent package manager for Linux. It installs prebuilt portable packages, such as static binaries, onelf and AppImages, into the user's home directory without root. It reads package metadata that repositories publish and does not build or host packages itself. Several versions of one package can coexist, and the user picks which one is active.

## Package invariants

- **No remote code execution by default.** Never run repository-supplied code automatically. Execution requires an explicit user request, such as `soar run` or a locally configured hook.
- **Ownership.** Switch variants by database row ID. On removal, unlink only commands pointing into that installation. Leave regular files and other packages’ links alone. The one exception is a desktop entry that an app wrote for itself and whose `Exec` program is inside the removed installation. Move such an entry to the install that takes over, or delete it.
- **Reproducibility.** When a `soar.lock.stav` entry applies, `soar apply` must reject downloads whose BLAKE3 checksum differs, even if the version matches. The only exceptions are explicit: `--no-verify`, or `verify = false` in the package's block.
- **Persistence.** Preserve installed package records across core database migrations. Only the metadata database is a rebuildable cache.
- **Output.** Queries with `--json` write one document to stdout and progress to stderr. Define public fields in `json_output.rs` independently of internal models.

## Workspace

- Crates live in `crates/<name>/`. Keep presentation in `soar-cli`, workflows in `soar-operations`, package logic in `soar-core` and SQLite access in `soar-db`. Desktop assets live in `soar-cli/assets/`.
- Supporting crates: `soar-config` (settings and `soar.stav`), `soar-registry` (repository metadata), `soar-dl` (downloads), `soar-package` (format detection and desktop integration), `soar-recipe` (stav recipes), `soar-events` (progress events) and `soar-utils` (shared helpers).
- Inherit shared dependencies from `[workspace.dependencies]`.
- Build with `cargo build --locked --workspace`. Run the local binary with `cargo run -p soar-cli -- --help`.

## Version control and releases

- Run `jj root` first. If it succeeds, use `jj` throughout. Otherwise use Git. Review the diff before committing. Never push or open a pull request unless asked.
- Use Conventional Commits, for example `fix(remove): preserve another package's links`. Keep the summary lowercase, imperative and under 72 characters. Describe the change and link relevant issues in the pull request.
- Leave version bumps, `CHANGELOG.md` and publishing to release-plz.

## Code and documentation

- Use four spaces, `snake_case` for functions and `UpperCamelCase` for types. Document public items. Comment on non-obvious constraints.
- Update `docs/` when behavior changes. Run `bun install` and `bun run build` there.

## Tests

- Put unit tests in a sibling `<module>_tests.rs`. Follow the pattern at the end of `crates/soar-core/src/package/remove.rs`.

  ```rust
  #[cfg(test)]
  #[path = "remove_tests.rs"]
  mod tests;
  ```

- Name tests after the behavior they protect, such as `skips_symlink_owned_by_another_package`. Use `#[tokio::test]` for async tests. Test migrations against populated databases. CI has no coverage threshold.
- `fuzz/` is a separate workspace with targets for the main parsers of untrusted input. When fuzzing finds a bug, add a unit test and keep the input in `fuzz/seeds/<target>/`. `cargo test --manifest-path fuzz/Cargo.toml` replays the seeds.

## Validation gates

Run from the workspace root before committing code.

```sh
cargo +nightly fmt --all -- --check
cargo +nightly clippy --all-targets --all-features -- -D warnings
cargo test --locked --all-features --workspace
cargo machete
cargo deny --workspace --all-features check
```

Verify the affected behavior. Report failed or skipped checks.
