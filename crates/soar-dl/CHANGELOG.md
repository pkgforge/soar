
## [0.14.2](https://github.com/pkgforge/soar/compare/soar-dl-v0.14.1...soar-dl-v0.14.2) - 2027-01-01

### 🐛 Bug Fixes

- *(dl)* Keep downloads inside their directory ([#298](https://github.com/pkgforge/soar/pull/298)) - ([07247d2](https://github.com/pkgforge/soar/commit/07247d25e57371f811ad25ee3b8ba57d2a094490))
- *(recipe)* Re-pin files replaced under the same version ([#297](https://github.com/pkgforge/soar/pull/297)) - ([4489be3](https://github.com/pkgforge/soar/commit/4489be3fcbf9698bcb534e7087e49fd2dd6b822a))

## [0.14.1](https://github.com/pkgforge/soar/compare/soar-dl-v0.14.0...soar-dl-v0.14.1) - 2026-12-21

### ⛰️  Features

- *(config)* Declare packages in stav ([#255](https://github.com/pkgforge/soar/pull/255)) - ([c41f228](https://github.com/pkgforge/soar/commit/c41f228f0967fc19d36ecce2b8a2bb8549316f7e))

### 🐛 Bug Fixes

- *(cli)* Stop panicking when stdout is a closed pipe ([#280](https://github.com/pkgforge/soar/pull/280)) - ([0213f0c](https://github.com/pkgforge/soar/commit/0213f0c69494c404f8fa9c966c6b53113a7319e8))
- *(download)* Extract bare output names into the current directory - ([36ae4ff](https://github.com/pkgforge/soar/commit/36ae4ff4e7467ba9dc0d49bab5702a9efbc50edb))
- *(download)* Preserve approved replacement files on failure - ([95c29ee](https://github.com/pkgforge/soar/commit/95c29eec15047002af3131d145467e318c80a0ee))
- *(download)* Preserve existing HTTP outputs by default - ([b6ab09e](https://github.com/pkgforge/soar/commit/b6ab09e9d1f8f2bd1ffbe5316698cca3daff75c3))
- *(download)* Preserve OCI manifest outputs on failure - ([4cba7a6](https://github.com/pkgforge/soar/commit/4cba7a64b57053c6a23c92b4c2005feed79d074c))
- *(download)* Preserve skipped and declined OCI blobs - ([df436fa](https://github.com/pkgforge/soar/commit/df436fa14ebf3fd9050748c1a1f92e1f2db2b2eb))
- *(install)* Leave nothing behind when an install fails ([#282](https://github.com/pkgforge/soar/pull/282)) - ([95cb753](https://github.com/pkgforge/soar/commit/95cb75363048a6ae72b904604aac953e6706ca94))

### 🧪 Testing

- Move tests into _tests.rs files and drop coverage-only tests ([#254](https://github.com/pkgforge/soar/pull/254)) - ([9fce54b](https://github.com/pkgforge/soar/commit/9fce54ba3f02dc5653eab892357040ba0eb6b782))

## [0.14.0](https://github.com/pkgforge/soar/compare/soar-dl-v0.13.0...soar-dl-v0.14.0) - 2026-11-14

### ⛰️  Features

- *(dl)* Segmented multi-connection downloads ([#234](https://github.com/pkgforge/soar/pull/234)) - ([a2df667](https://github.com/pkgforge/soar/commit/a2df6673dc895c105899cdd82ef59016696fe40c))

### 🐛 Bug Fixes

- *(dl)* Use system trust for TLS verification ([#236](https://github.com/pkgforge/soar/pull/236)) - ([a752c79](https://github.com/pkgforge/soar/commit/a752c795e6093db9b45735c51a297fd029da83ed))

## [0.13.0](https://github.com/pkgforge/soar/compare/soar-dl-v0.12.2...soar-dl-v0.13.0) - 2026-10-27

### ⛰️  Features

- Support codeberg, gitea and forgejo release sources ([#209](https://github.com/pkgforge/soar/pull/209)) - ([af71c58](https://github.com/pkgforge/soar/commit/af71c583140bc493f194d4fef04399de4327f0ff))

### 🐛 Bug Fixes

- *(dl)* Bound stalls and harden resume, OCI and output writes ([#216](https://github.com/pkgforge/soar/pull/216)) - ([8229155](https://github.com/pkgforge/soar/commit/822915557a248cb2c96f903044ae29509a501dff))
- *(events)* Throttle download progress and test the JSON stream ([#227](https://github.com/pkgforge/soar/pull/227)) - ([5f0b825](https://github.com/pkgforge/soar/commit/5f0b8256f19ac0b97eb5ff1af7a5950b54cda2eb))
- Name the host when a request lookup fails - ([eb6e0ab](https://github.com/pkgforge/soar/commit/eb6e0ab9b20e9837b03a1156092894d07602418a))

### ⚙️ Miscellaneous Tasks

- Move to edition 2024 and upgrade dependencies ([#217](https://github.com/pkgforge/soar/pull/217)) - ([8942cb3](https://github.com/pkgforge/soar/commit/8942cb309629c28b3e0d455c3f7c8698a364f067))

## [0.12.2](https://github.com/pkgforge/soar/compare/soar-dl-v0.12.1...soar-dl-v0.12.2) - 2026-08-31

### ⛰️  Features

- *(progress)* Show feedback while waiting on the remote ([#206](https://github.com/pkgforge/soar/pull/206)) - ([c2b536d](https://github.com/pkgforge/soar/commit/c2b536da1f1238cc34c40efceab35516c9b95366))

### 🐛 Bug Fixes

- *(zsync)* Require https and honor pinned checksums - ([c1a0d9a](https://github.com/pkgforge/soar/commit/c1a0d9af0bf05c5eddfb4cbfd7946255c09a6d84))

### 🎨 Styling

- Fmt - ([3af0b8e](https://github.com/pkgforge/soar/commit/3af0b8ea04a6d2bfd768ecfd55f6e461f6c60b22))

## [0.12.1](https://github.com/pkgforge/soar/compare/soar-dl-v0.12.0...soar-dl-v0.12.1) - 2026-08-15

### ⛰️  Features

- Serve soarpkgs on riscv64 and refresh the readme ([#198](https://github.com/pkgforge/soar/pull/198)) - ([2224691](https://github.com/pkgforge/soar/commit/22246912045678b45969e69b1ee23da6af43fd26))

### 📚 Documentation

- Refresh README and CONTRIBUTING ([#199](https://github.com/pkgforge/soar/pull/199)) - ([6479cec](https://github.com/pkgforge/soar/commit/6479ceca42d8e1c452aaa11512457f10d98b6f5c))

## [0.12.0](https://github.com/pkgforge/soar/compare/soar-dl-v0.11.0...soar-dl-v0.12.0) - 2026-08-05

### ⛰️  Features

- *(cli)* Add --ipv4 and --ipv6 flags - ([2ee8e22](https://github.com/pkgforge/soar/commit/2ee8e228e25216505685b301d349eab47cd8fb24))

### 🐛 Bug Fixes

- *(dl)* Tolerate filesystems without xattr support - ([f7080c3](https://github.com/pkgforge/soar/commit/f7080c32007616712392525c1055ad308a86b684))
- *(dl)* Surface underlying download errors - ([d06823a](https://github.com/pkgforge/soar/commit/d06823a96aa346a4708f0feae74669545304e9cd))
- *(http)* Honor proxy env vars and bound connect time - ([3a43c0f](https://github.com/pkgforge/soar/commit/3a43c0fd79dee8d8331abd8427f618c2066601c5))

## [0.11.0](https://github.com/pkgforge/soar/compare/soar-dl-v0.10.2...soar-dl-v0.11.0) - 2026-08-02

### ⛰️  Features

- *(install)* Record where a URL install came from - ([d6c83ad](https://github.com/pkgforge/soar/commit/d6c83adf7ee42783d1f415b3c1c2a601f6b6d9c1))
- *(update)* Accept the URL a package was installed from - ([5434005](https://github.com/pkgforge/soar/commit/5434005c15c3a49ee91a37456adf5dc064a6eef3))
- *(update)* Follow a release source when no feed is declared - ([178b87a](https://github.com/pkgforge/soar/commit/178b87a48b34dfab3af4f986569c6fb3ec8d1244))
- *(update)* Update URL-installed AppImages over zsync - ([509df1f](https://github.com/pkgforge/soar/commit/509df1fb1ca0d0e50d12f6eee1652d368acb71ba))
- [**breaking**] Consume the declarative index, drop the pkg_id requirement ([#186](https://github.com/pkgforge/soar/pull/186)) - ([3a35ad7](https://github.com/pkgforge/soar/commit/3a35ad7774e7ac3d8c055e4257cb3e9dff5be2fe))

### 📚 Documentation

- Cover forge tokens and rate limits - ([ccdd34a](https://github.com/pkgforge/soar/commit/ccdd34ad3f09a90994b85e917a45885fd1c3e413))
- Refresh the readme and contributing guidelines - ([5ecd397](https://github.com/pkgforge/soar/commit/5ecd397e853d7d601677766ccf73dc68c063f015))

## [0.10.2](https://github.com/pkgforge/soar/compare/soar-dl-v0.10.1...soar-dl-v0.10.2) - 2026-07-16

### ⚙️ Miscellaneous Tasks

- Updated the following local packages: soar-utils - ([0000000](https://github.com/pkgforge/soar/commit/0000000))

## [0.10.1](https://github.com/pkgforge/soar/compare/soar-dl-v0.10.0...soar-dl-v0.10.1) - 2026-06-25

### ⚙️ Miscellaneous Tasks

- Update Cargo.toml dependencies - ([0000000](https://github.com/pkgforge/soar/commit/0000000))

## [0.10.0](https://github.com/pkgforge/soar/compare/soar-dl-v0.9.1...soar-dl-v0.10.0) - 2026-06-04

### 🐛 Bug Fixes

- *(dl)* Verify download integrity ([#168](https://github.com/pkgforge/soar/pull/168)) - ([336f2dd](https://github.com/pkgforge/soar/commit/336f2dde6cb8d1c112f4f558129ed53bf0888d03))
- *(oci)* Confine untrusted layer titles to the output directory - ([c9db71d](https://github.com/pkgforge/soar/commit/c9db71d4cf31e343e06c8b1079eec154c459b571))

## [0.9.1](https://github.com/pkgforge/soar/compare/soar-dl-v0.9.0...soar-dl-v0.9.1) - 2026-04-10

### ⚡ Performance

- *(dl,core)* Fix mutex contention in parallel downloads and database - ([084979d](https://github.com/pkgforge/soar/commit/084979d848174c23fde6b59669f75e58adbc36f3))

## [0.9.0](https://github.com/pkgforge/soar/compare/soar-dl-v0.8.0...soar-dl-v0.9.0) - 2026-02-24

### 🚜 Refactor

- *(download)* Remove proxy api - ([1d3e0ac](https://github.com/pkgforge/soar/commit/1d3e0acc8346834009711cb9f1ad4fbd3454849e))

### 📚 Documentation

- *(readme)* Update readme - ([4fc58a7](https://github.com/pkgforge/soar/commit/4fc58a774b4c968db8f4d69f7f809378573b4145))

### ⚙️ Miscellaneous Tasks

- *(manifest)* Remove deprecated authors field - ([0bf1231](https://github.com/pkgforge/soar/commit/0bf123139798f2efb1674c8a14eaaf4f4640dc2a))

## [0.8.0](https://github.com/pkgforge/soar/compare/soar-dl-v0.7.3...soar-dl-v0.8.0) - 2026-02-04

### ⛰️  Features

- *(self)* Add release notes display and improve update UX - ([e63648c](https://github.com/pkgforge/soar/commit/e63648c0ded70e694a89ab16a65c10649692adf7))

## [0.7.3](https://github.com/pkgforge/soar/compare/soar-dl-v0.7.2...soar-dl-v0.7.3) - 2026-01-24

### ⛰️  Features

- *(platforms)* Allow fallback token env for github/gitlab - ([ca94243](https://github.com/pkgforge/soar/commit/ca942433caf6a37f2816d2da87891b0bb1f6a593))

### 🐛 Bug Fixes

- *(dl)* Handle ureq StatusCode in fallback logic - ([27f5738](https://github.com/pkgforge/soar/commit/27f5738e78f5eb9e83eda9dc99879c2ae2381087))
- *(test)* Fix failing doctest - ([54e9107](https://github.com/pkgforge/soar/commit/54e91075754d78b0b7bd218eec4c680176af9b69))

## [0.7.2](https://github.com/pkgforge/soar/compare/soar-dl-v0.7.1...soar-dl-v0.7.2) - 2026-01-17

### ⛰️  Features

- *(apply)* Allow applying ghcr packages - ([06e2b73](https://github.com/pkgforge/soar/commit/06e2b73fce7f4189527b8868bb9adfe14d0600cc))

### 🐛 Bug Fixes

- *(clippy)* Apply clippy suggestions - ([1b45180](https://github.com/pkgforge/soar/commit/1b45180380790576d50f5c2430038efb0ca6d3a5))

### 🚜 Refactor

- *(error)* Don't override error messages - ([e44342f](https://github.com/pkgforge/soar/commit/e44342f3c23b9cdbe23df2739bcf04bde4138025))

## [0.7.1](https://github.com/pkgforge/soar/compare/soar-dl-v0.7.0...soar-dl-v0.7.1) - 2025-12-28

### 🐛 Bug Fixes

- *(install)* Use deterministic hash for package without checksum - ([7a7a060](https://github.com/pkgforge/soar/commit/7a7a06049c61ba38a52921c51cb90b57aee4b809))
- *(install)* Fix force reinstall cleanup and resume file corruption - ([c6150f7](https://github.com/pkgforge/soar/commit/c6150f72855249bd048194514dd3bdbca1beb21c))

## [0.7.0] - 2025-12-26

### ⛰️  Features

- *(crate)* Init soar-dl crate ([#102](https://github.com/pkgforge/soar/pull/102)) - ([8be00ab](https://github.com/pkgforge/soar/commit/8be00ab414accb3d03302b6bf85073919d73565d))

## [0.6.3] - 2025-06-03

### Changed

- Only create extract dir if the download is archive

### Fixed

- Fix file target when output path is provided

## [0.6.2] - 2025-06-01

### Changed

- Update dependencies

## [0.6.1] - 2025-05-17

### Added

- Add OCI resumability

### Changed

- Use async stdout
- Set default overwrite prompt
- Treat URL as direct link if only it has scheme and host

## [0.6.0] - 2025-05-04

### Added

- Add resumability and overwrite prompting
- Add glob support

### Changed

- Allow specifying http headers, proxy and user agent
- Use shared http client
- Allow specifying extract directory; fix extract when output is not specified
- Handle encoded tags, allow / and trim quotes in tags

## [0.5.3] - 2025-04-06

### Added

- Add support for streaming response to stdout

### Changed

- Revert "use hickory-dns"

## [0.5.2] - 2025-04-06

### Changed

- Update dependencies
- Use hickory-dns

## [0.5.1] - 2025-04-01

### Fixed

- Fix archive extract dir

## [0.5.0] - 2025-03-22

### Added

- Add support for archives

### Changed

- Prioritize filename from response header if not provided

## [0.4.2] - 2025-02-28

### Changed

- Truncate existing file instead of append

### Fixed

- Fix gitlab regex

## [0.4.0] - 2025-02-24

### Changed

- Fetch directly using tag api if tag is provided

## [0.3.5] - 2025-02-16

### Changed

- Return error if url is invalid

## [0.3.4] - 2025-02-08

### Changed

- Enhance OCI download state & support retries on OCI rate limit

## [0.3.3] - 2025-01-27

### Fixed

- Fix parsing github release without name

## [0.3.2] - 2025-01-25

### Added

- Add keyword matching support for OCI downloads
- Add custom API and concurrency support for OCI downloads

## [0.3.1] - 2025-01-18

### Fixed

- Fix oci download progress

## [0.3.0] - 2025-01-18

### Added

- Add oci blob download support
- Add support for download OCI packages

### Changed

- Simplify download state

## [0.2.0] - 2025-01-11

### Changed

- Handle github/gitlab project passed as link

## [0.1.2] - 2024-12-19

### Added

- Add name field to releases

## [0.1.1] - 2024-12-05

### Added

- Add workflow

### Changed

- Handle tags
- Initialize soar-dl
- Initial commit

[0.6.3]: https://github.com/pkgforge/soar-dl/compare/v0.6.2..v0.6.3
[0.6.2]: https://github.com/pkgforge/soar-dl/compare/v0.6.1..v0.6.2
[0.6.1]: https://github.com/pkgforge/soar-dl/compare/v0.6.0..v0.6.1
[0.6.0]: https://github.com/pkgforge/soar-dl/compare/v0.5.3..v0.6.0
[0.5.3]: https://github.com/pkgforge/soar-dl/compare/v0.5.2..v0.5.3
[0.5.2]: https://github.com/pkgforge/soar-dl/compare/v0.5.1..v0.5.2
[0.5.1]: https://github.com/pkgforge/soar-dl/compare/v0.5.0..v0.5.1
[0.5.0]: https://github.com/pkgforge/soar-dl/compare/v0.4.2..v0.5.0
[0.4.2]: https://github.com/pkgforge/soar-dl/compare/v0.4.0..v0.4.2
[0.4.0]: https://github.com/pkgforge/soar-dl/compare/v0.3.5..v0.4.0
[0.3.5]: https://github.com/pkgforge/soar-dl/compare/v0.3.4..v0.3.5
[0.3.4]: https://github.com/pkgforge/soar-dl/compare/v0.3.3..v0.3.4
[0.3.3]: https://github.com/pkgforge/soar-dl/compare/v0.3.2..v0.3.3
[0.3.2]: https://github.com/pkgforge/soar-dl/compare/v0.3.1..v0.3.2
[0.3.1]: https://github.com/pkgforge/soar-dl/compare/v0.3.0..v0.3.1
[0.3.0]: https://github.com/pkgforge/soar-dl/compare/v0.2.0..v0.3.0
[0.2.0]: https://github.com/pkgforge/soar-dl/compare/v0.1.2..v0.2.0
[0.1.2]: https://github.com/pkgforge/soar-dl/compare/v0.1.1..v0.1.2
