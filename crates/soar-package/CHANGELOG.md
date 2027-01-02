
## [0.9.1](https://github.com/pkgforge/soar/compare/soar-package-v0.9.0...soar-package-v0.9.1) - 2027-01-01

### ⚙️ Miscellaneous Tasks

- Updated the following local packages: soar-utils, soar-config - ([0000000](https://github.com/pkgforge/soar/commit/0000000))

## [0.9.0](https://github.com/pkgforge/soar/compare/soar-package-v0.8.1...soar-package-v0.9.0) - 2026-12-21

### ⛰️  Features

- *(install)* Keep an app's own desktop entry with its install ([#293](https://github.com/pkgforge/soar/pull/293)) - ([d067b33](https://github.com/pkgforge/soar/commit/d067b335d22df21f3de45e56e363945c3c37bcc2))
- *(install)* Let a package opt out of desktop integration ([#289](https://github.com/pkgforge/soar/pull/289)) - ([0cc367d](https://github.com/pkgforge/soar/commit/0cc367d409a16063b3fb5d7f496c886b6a77cf5e))

### 🐛 Bug Fixes

- *(config)* Expand variables in paths and apply declared portable paths ([#262](https://github.com/pkgforge/soar/pull/262)) - ([cc0041a](https://github.com/pkgforge/soar/commit/cc0041a5b898b4f7cb1f833dd5d855ae3bdd3d90))
- *(install)* Honor the desktop_integration settings ([#290](https://github.com/pkgforge/soar/pull/290)) - ([b950920](https://github.com/pkgforge/soar/commit/b950920f9750e0218afba9afaf0116670def4fdb))
- *(install)* Keep url install identity across releases ([#265](https://github.com/pkgforge/soar/pull/265)) - ([12a4516](https://github.com/pkgforge/soar/commit/12a4516406deae7ce0ca1625b9acf5a8fad809ac))
- *(package)* Refresh the icon theme after changing icons ([#292](https://github.com/pkgforge/soar/pull/292)) - ([a9bda26](https://github.com/pkgforge/soar/commit/a9bda260d529e461727755035126670fe94e189b))
- *(package)* Name icons after the package that ships them ([#278](https://github.com/pkgforge/soar/pull/278)) - ([68edb0e](https://github.com/pkgforge/soar/commit/68edb0edc4eb11699adad29893bc47040c25e8d4))
- *(package)* Match windows to renamed desktop entries ([#266](https://github.com/pkgforge/soar/pull/266)) - ([7e5b56e](https://github.com/pkgforge/soar/commit/7e5b56e538a2bfc3c49d03b3853a4cd893e0ba9b))
- *(package)* Link svg icons under hicolor/scalable - ([16e2946](https://github.com/pkgforge/soar/commit/16e2946c5e8206f6e38affd6469d977c8bb59276))
- *(use)* Keep desktop entries of url and local installs ([#271](https://github.com/pkgforge/soar/pull/271)) - ([9352b3f](https://github.com/pkgforge/soar/commit/9352b3f9bd5f235d666f07259ed7fefad3ae108e))

### 🧪 Testing

- Move tests into _tests.rs files and drop coverage-only tests ([#254](https://github.com/pkgforge/soar/pull/254)) - ([9fce54b](https://github.com/pkgforge/soar/commit/9fce54ba3f02dc5653eab892357040ba0eb6b782))

## [0.8.1](https://github.com/pkgforge/soar/compare/soar-package-v0.8.0...soar-package-v0.8.1) - 2026-11-15

### ⛰️  Features

- *(package)* Provide onelf dependency sets - ([e7c0700](https://github.com/pkgforge/soar/commit/e7c07004c5baf4a155bd1752aad0e104ca6246ba))

### 🐛 Bug Fixes

- *(package)* Read onelf resources from stipplefs payloads - ([67f0b4e](https://github.com/pkgforge/soar/commit/67f0b4e5d9fd672cae9a5d9d2a4c8096a4dde6c5))

## [0.8.0](https://github.com/pkgforge/soar/compare/soar-package-v0.7.0...soar-package-v0.8.0) - 2026-11-14

### 🐛 Bug Fixes

- *(package)* Preserve entrypoint commands in desktop files - ([7f9b68a](https://github.com/pkgforge/soar/commit/7f9b68a5316f5496e553544f9eeb2e03664970b3))
- *(package)* Verify onelf manifest checksum per version - ([82e048d](https://github.com/pkgforge/soar/commit/82e048d271823aab67a12e92a34d18298aeab4e9))

### ⚙️ Miscellaneous Tasks

- *(package)* Log skipped install entries at debug - ([6ea0ca7](https://github.com/pkgforge/soar/commit/6ea0ca7ed907ce281b96933334f0a19c62dd0a5d))

## [0.7.0](https://github.com/pkgforge/soar/compare/soar-package-v0.6.0...soar-package-v0.7.0) - 2026-10-27

### ⛰️  Features

- Support codeberg, gitea and forgejo release sources ([#209](https://github.com/pkgforge/soar/pull/209)) - ([af71c58](https://github.com/pkgforge/soar/commit/af71c583140bc493f194d4fef04399de4327f0ff))

### 🐛 Bug Fixes

- *(fs)* Contain symlinks, traversal, and link ownership ([#215](https://github.com/pkgforge/soar/pull/215)) - ([879974c](https://github.com/pkgforge/soar/commit/879974c679cbf17301a05016872f3c70713249dc))
- *(package)* Bound onelf reads and surface integration errors ([#226](https://github.com/pkgforge/soar/pull/226)) - ([56b21a5](https://github.com/pkgforge/soar/commit/56b21a5845c06b254c3aa92d56dae3576a186f47))

### 🚜 Refactor

- [**breaking**] Drop build log fields and keep typed package errors ([#229](https://github.com/pkgforge/soar/pull/229)) - ([e5fce6d](https://github.com/pkgforge/soar/commit/e5fce6d87eb4df97ddedfa7c8edc0a4a2347a166))

### ⚙️ Miscellaneous Tasks

- Move to edition 2024 and upgrade dependencies ([#217](https://github.com/pkgforge/soar/pull/217)) - ([8942cb3](https://github.com/pkgforge/soar/commit/8942cb309629c28b3e0d455c3f7c8698a364f067))

## [0.6.0](https://github.com/pkgforge/soar/compare/soar-package-v0.5.2...soar-package-v0.6.0) - 2026-09-05

### 🐛 Bug Fixes

- *(integrate)* Derive icon name from the desktop entry name - ([1a01304](https://github.com/pkgforge/soar/commit/1a0130415a03692d532aec9f202effcca54c8e55))

## [0.5.2](https://github.com/pkgforge/soar/compare/soar-package-v0.5.1...soar-package-v0.5.2) - 2026-08-31

### ⚙️ Miscellaneous Tasks

- Update Cargo.toml dependencies - ([0000000](https://github.com/pkgforge/soar/commit/0000000))

## [0.5.1](https://github.com/pkgforge/soar/compare/soar-package-v0.5.0...soar-package-v0.5.1) - 2026-08-15

### ⛰️  Features

- Serve soarpkgs on riscv64 and refresh the readme ([#198](https://github.com/pkgforge/soar/pull/198)) - ([2224691](https://github.com/pkgforge/soar/commit/22246912045678b45969e69b1ee23da6af43fd26))

### 🐛 Bug Fixes

- *(desktop)* Leave no space after a command with no arguments - ([87ae748](https://github.com/pkgforge/soar/commit/87ae74891ccc620dfdf4b27a63d1caf741df3ec8))

### 📚 Documentation

- Refresh README and CONTRIBUTING ([#199](https://github.com/pkgforge/soar/pull/199)) - ([6479cec](https://github.com/pkgforge/soar/commit/6479ceca42d8e1c452aaa11512457f10d98b6f5c))

## [0.5.0](https://github.com/pkgforge/soar/compare/soar-package-v0.4.2...soar-package-v0.5.0) - 2026-08-02

### ⛰️  Features

- *(package)* Add onelf support - ([0059732](https://github.com/pkgforge/soar/commit/0059732adb754a15505f6345c86a3cf693ed8d23))
- [**breaking**] Consume the declarative index, drop the pkg_id requirement ([#186](https://github.com/pkgforge/soar/pull/186)) - ([3a35ad7](https://github.com/pkgforge/soar/commit/3a35ad7774e7ac3d8c055e4257cb3e9dff5be2fe))

### 📚 Documentation

- Cover forge tokens and rate limits - ([ccdd34a](https://github.com/pkgforge/soar/commit/ccdd34ad3f09a90994b85e917a45885fd1c3e413))
- Refresh the readme and contributing guidelines - ([5ecd397](https://github.com/pkgforge/soar/commit/5ecd397e853d7d601677766ccf73dc68c063f015))

## [0.4.2](https://github.com/pkgforge/soar/compare/soar-package-v0.4.1...soar-package-v0.4.2) - 2026-07-16

### ⚙️ Miscellaneous Tasks

- Updated the following local packages: soar-utils, soar-config - ([0000000](https://github.com/pkgforge/soar/commit/0000000))

## [0.4.1](https://github.com/pkgforge/soar/compare/soar-package-v0.4.0...soar-package-v0.4.1) - 2026-06-25

### ⚙️ Miscellaneous Tasks

- Update Cargo.toml dependencies - ([0000000](https://github.com/pkgforge/soar/commit/0000000))

## [0.4.0](https://github.com/pkgforge/soar/compare/soar-package-v0.3.3...soar-package-v0.4.0) - 2026-06-14

### 🐛 Bug Fixes

- *(integrate)* Don't clobber desktop Icon field when package ships no matching icon - ([caf1ba6](https://github.com/pkgforge/soar/commit/caf1ba6dd7df4cb227161dfa2530acc985e04dd3))

## [0.3.3](https://github.com/pkgforge/soar/compare/soar-package-v0.3.2...soar-package-v0.3.3) - 2026-06-06

### ⚙️ Miscellaneous Tasks

- Updated the following local packages: soar-config - ([0000000](https://github.com/pkgforge/soar/commit/0000000))

## [0.3.2](https://github.com/pkgforge/soar/compare/soar-package-v0.3.1...soar-package-v0.3.2) - 2026-06-04

### 🐛 Bug Fixes

- *(dl)* Verify download integrity ([#168](https://github.com/pkgforge/soar/pull/168)) - ([336f2dd](https://github.com/pkgforge/soar/commit/336f2dde6cb8d1c112f4f558129ed53bf0888d03))
- *(integrate)* Don't treat package binary as desktop file - ([a7d8a4f](https://github.com/pkgforge/soar/commit/a7d8a4fd89a3c31d4b00cc9dc43acdeb13d293bd))

## [0.3.1](https://github.com/pkgforge/soar/compare/soar-package-v0.3.0...soar-package-v0.3.1) - 2026-04-10

### ⚙️ Miscellaneous Tasks

- Update Cargo.toml dependencies - ([0000000](https://github.com/pkgforge/soar/commit/0000000))

## [0.3.0](https://github.com/pkgforge/soar/compare/soar-package-v0.2.3...soar-package-v0.3.0) - 2026-02-24

### 🐛 Bug Fixes

- *(desktop)* Preserve flags/args in Exec/TryExec - ([465422d](https://github.com/pkgforge/soar/commit/465422ddef77b1d7d69015cb1bcfa5643d86845f))

### 🚜 Refactor

- *(system)* Add per-context system mode support - ([10544ac](https://github.com/pkgforge/soar/commit/10544ac8a2bd896152448f79650c6d98db0d960a))

### 📚 Documentation

- *(readme)* Update readme - ([4fc58a7](https://github.com/pkgforge/soar/commit/4fc58a774b4c968db8f4d69f7f809378573b4145))

### ⚙️ Miscellaneous Tasks

- *(manifest)* Remove deprecated authors field - ([0bf1231](https://github.com/pkgforge/soar/commit/0bf123139798f2efb1674c8a14eaaf4f4640dc2a))

## [0.2.3](https://github.com/pkgforge/soar/compare/soar-package-v0.2.2...soar-package-v0.2.3) - 2026-02-04

### ⛰️  Features

- *(config)* Allow setting path for desktop files - ([50c0335](https://github.com/pkgforge/soar/commit/50c033592d5611f4a982c20c45a0242b4826e93d))

## [0.2.2](https://github.com/pkgforge/soar/compare/soar-package-v0.2.1...soar-package-v0.2.2) - 2026-01-24

### ⚙️ Miscellaneous Tasks

- Updated the following local packages: soar-config - ([0000000](https://github.com/pkgforge/soar/commit/0000000))

## [0.2.1](https://github.com/pkgforge/soar/compare/soar-package-v0.2.0...soar-package-v0.2.1) - 2026-01-17

### ⚙️ Miscellaneous Tasks

- Updated the following local packages: soar-config - ([0000000](https://github.com/pkgforge/soar/commit/0000000))

## [0.2.0](https://github.com/pkgforge/soar/compare/soar-package-v0.1.1...soar-package-v0.2.0) - 2026-01-17

### ⛰️  Features

- *(apply)* Allow applying ghcr packages - ([06e2b73](https://github.com/pkgforge/soar/commit/06e2b73fce7f4189527b8868bb9adfe14d0600cc))
- *(cli)* Add system-wide package management ([#141](https://github.com/pkgforge/soar/pull/141)) - ([f8d4f1c](https://github.com/pkgforge/soar/commit/f8d4f1c4e0e230427cd037355ba4a23da5b28a6b))
- *(install)* Add entrypoint option and executable discovery fallbacks - ([b77cffd](https://github.com/pkgforge/soar/commit/b77cffdd6cbdfd66518c1613313d53e1c102a7a2))
- *(packages)* Add github/gitlab as first-class package sources ([#142](https://github.com/pkgforge/soar/pull/142)) - ([2fc3c3b](https://github.com/pkgforge/soar/commit/2fc3c3b4f8e08dd9eac828dbf4f77128f186c91f))

### 🚜 Refactor

- *(error)* Don't override error messages - ([e44342f](https://github.com/pkgforge/soar/commit/e44342f3c23b9cdbe23df2739bcf04bde4138025))

## [0.1.1](https://github.com/pkgforge/soar/compare/soar-package-v0.1.0...soar-package-v0.1.1) - 2025-12-28

### ⛰️  Features

- *(appimage)* Handle dwarfs appimage extraction - ([4781e9c](https://github.com/pkgforge/soar/commit/4781e9cb8d943cd8b1c4ad2723ef8b7f154f8476))

## [0.1.0] - 2025-12-26

### ⛰️  Features

- *(crate)* Init soar-package crate ([#120](https://github.com/pkgforge/soar/pull/120)) - ([7915faf](https://github.com/pkgforge/soar/commit/7915faff8f12e35b6392324b9e4f1c697a760d2e))
