
## [0.9.1](https://github.com/pkgforge/soar/compare/soar-db-v0.9.0...soar-db-v0.9.1) - 2027-01-01

### ⚙️ Miscellaneous Tasks

- Updated the following local packages: soar-utils, soar-registry - ([0000000](https://github.com/pkgforge/soar/commit/0000000))

## [0.9.0](https://github.com/pkgforge/soar/compare/soar-db-v0.8.1...soar-db-v0.9.0) - 2026-12-21

### ⛰️  Features

- *(cli)* [**breaking**] Remove the #all selector ([#276](https://github.com/pkgforge/soar/pull/276)) - ([d2f931e](https://github.com/pkgforge/soar/commit/d2f931e67b3c2ca28caa23d2023ccaf149c341cd))
- *(config)* Install packages from recipes in soar.stav ([#260](https://github.com/pkgforge/soar/pull/260)) - ([6737342](https://github.com/pkgforge/soar/commit/6737342550e5583a209d56f349398e3d62072083))
- *(config)* Lock every declared package in soar.lock.stav ([#256](https://github.com/pkgforge/soar/pull/256)) - ([8eee584](https://github.com/pkgforge/soar/commit/8eee5849aedb19f807c05bdd90560b812f4965ba))
- *(install)* Keep an app's own desktop entry with its install ([#293](https://github.com/pkgforge/soar/pull/293)) - ([d067b33](https://github.com/pkgforge/soar/commit/d067b335d22df21f3de45e56e363945c3c37bcc2))
- *(install)* Refuse a package built for another machine ([#291](https://github.com/pkgforge/soar/pull/291)) - ([38058f6](https://github.com/pkgforge/soar/commit/38058f68dbe35d8f4f239d68b9c43fe55ea4ec0b))
- *(install)* Let a package opt out of desktop integration ([#289](https://github.com/pkgforge/soar/pull/289)) - ([0cc367d](https://github.com/pkgforge/soar/commit/0cc367d409a16063b3fb5d7f496c886b6a77cf5e))
- *(install)* Keep several versions of a package side by side ([#250](https://github.com/pkgforge/soar/pull/250)) - ([069fcb2](https://github.com/pkgforge/soar/commit/069fcb2df39b479f664f61f080d983acb8e8c581))
- *(package)* Detect packages modified outside soar ([#247](https://github.com/pkgforge/soar/pull/247)) - ([75f9446](https://github.com/pkgforge/soar/commit/75f9446312669e41e39bbf5de3282bd5c9ec48f6))
- *(package)* Support per-file environment variables via bin wrappers ([#246](https://github.com/pkgforge/soar/pull/246)) - ([abd1d9b](https://github.com/pkgforge/soar/commit/abd1d9b9ee549b49d9fa263030f160db43ea366b))

### 🐛 Bug Fixes

- *(db)* Count installed packages without a nul byte - ([3c9a7b3](https://github.com/pkgforge/soar/commit/3c9a7b3bd765eab94a0e52660bd18b71610c19a3))
- *(db)* Make core schema upgrades atomic - ([2ad8c25](https://github.com/pkgforge/soar/commit/2ad8c25b21d87e103df66757637c948b7fac7847))
- *(db)* Read an older schema through a migrated copy ([#252](https://github.com/pkgforge/soar/pull/252)) - ([be27b3a](https://github.com/pkgforge/soar/commit/be27b3a5bc0e036172cc03e716147deb0eb0db1f))
- *(install)* Pick the newest build, by date for hash versions ([#272](https://github.com/pkgforge/soar/pull/272)) - ([2923290](https://github.com/pkgforge/soar/commit/2923290bb0b379acea45428194c69f46d7005e66))
- *(install)* Keep url install identity across releases ([#265](https://github.com/pkgforge/soar/pull/265)) - ([12a4516](https://github.com/pkgforge/soar/commit/12a4516406deae7ce0ca1625b9acf5a8fad809ac))
- *(install)* Drop the stale record on a reinstall in place ([#248](https://github.com/pkgforge/soar/pull/248)) - ([a3eeb24](https://github.com/pkgforge/soar/commit/a3eeb241dc90d81ef1aeae5312a1a48c910e7173))
- *(profile)* Record the profile a package installs into ([#283](https://github.com/pkgforge/soar/pull/283)) - ([b6be0ef](https://github.com/pkgforge/soar/commit/b6be0ef0c927b0ead1d20017e4fc2061ec17072d))
- *(search)* Make --exact match the whole package name ([#270](https://github.com/pkgforge/soar/pull/270)) - ([f4024b9](https://github.com/pkgforge/soar/commit/f4024b9eda19216bbe5e956cdb3f9a9dfa45d456))
- *(update)* Refuse conflicting catalog identities - ([a1168e3](https://github.com/pkgforge/soar/commit/a1168e3c13769c3c26924fbe2d8e4de062842222))

### 🧪 Testing

- Move tests into _tests.rs files and drop coverage-only tests ([#254](https://github.com/pkgforge/soar/pull/254)) - ([9fce54b](https://github.com/pkgforge/soar/commit/9fce54ba3f02dc5653eab892357040ba0eb6b782))

## [0.8.1](https://github.com/pkgforge/soar/compare/soar-db-v0.8.0...soar-db-v0.8.1) - 2026-11-14

### ⚙️ Miscellaneous Tasks

- Updated the following local packages: soar-registry - ([0000000](https://github.com/pkgforge/soar/commit/0000000))

## [0.8.0](https://github.com/pkgforge/soar/compare/soar-db-v0.7.2...soar-db-v0.8.0) - 2026-10-27

### ⛰️  Features

- Support codeberg, gitea and forgejo release sources ([#209](https://github.com/pkgforge/soar/pull/209)) - ([af71c58](https://github.com/pkgforge/soar/commit/af71c583140bc493f194d4fef04399de4327f0ff))

### 🐛 Bug Fixes

- *(db)* Point maintainer links at the maintainers table ([#228](https://github.com/pkgforge/soar/pull/228)) - ([7b653ae](https://github.com/pkgforge/soar/commit/7b653ae391c27ea065ebbdf0d2dac47678251073))
- *(db)* Harden migrations, search, sizes, and read-only URIs ([#222](https://github.com/pkgforge/soar/pull/222)) - ([d7e0d7d](https://github.com/pkgforge/soar/commit/d7e0d7d78c362587fd7d9461c7391792485ed374))
- *(fs)* Contain symlinks, traversal, and link ownership ([#215](https://github.com/pkgforge/soar/pull/215)) - ([879974c](https://github.com/pkgforge/soar/commit/879974c679cbf17301a05016872f3c70713249dc))
- *(sandbox)* Enforce prebuilt ruleset and fail closed ([#214](https://github.com/pkgforge/soar/pull/214)) - ([dfe7a08](https://github.com/pkgforge/soar/commit/dfe7a08a35a1114425795f0e5008190e03b1c7e4))

### 🚜 Refactor

- [**breaking**] Drop build log fields and keep typed package errors ([#229](https://github.com/pkgforge/soar/pull/229)) - ([e5fce6d](https://github.com/pkgforge/soar/commit/e5fce6d87eb4df97ddedfa7c8edc0a4a2347a166))
- Deprecate build_log and build_script fields ([#221](https://github.com/pkgforge/soar/pull/221)) - ([6770ba3](https://github.com/pkgforge/soar/commit/6770ba3624687237169d1d8d1e20b0e8a6a299a1))

### ⚙️ Miscellaneous Tasks

- Move to edition 2024 and upgrade dependencies ([#217](https://github.com/pkgforge/soar/pull/217)) - ([8942cb3](https://github.com/pkgforge/soar/commit/8942cb309629c28b3e0d455c3f7c8698a364f067))

## [0.7.2](https://github.com/pkgforge/soar/compare/soar-db-v0.7.1...soar-db-v0.7.2) - 2026-09-05

### ⚙️ Miscellaneous Tasks

- Updated the following local packages: soar-registry - ([0000000](https://github.com/pkgforge/soar/commit/0000000))

## [0.7.1](https://github.com/pkgforge/soar/compare/soar-db-v0.7.0...soar-db-v0.7.1) - 2026-08-31

### 🐛 Bug Fixes

- *(db)* Stop reconverting JSONB metadata columns on every open ([#203](https://github.com/pkgforge/soar/pull/203)) - ([a5ea564](https://github.com/pkgforge/soar/commit/a5ea564b6ac8840b4d0fbc8790fe960265c83e3b))

## [0.7.0](https://github.com/pkgforge/soar/compare/soar-db-v0.6.1...soar-db-v0.7.0) - 2026-08-15

### ⛰️  Features

- *(cli)* Expose soar to frontends with JSON output and a plugin manifest ([#194](https://github.com/pkgforge/soar/pull/194)) - ([6846b89](https://github.com/pkgforge/soar/commit/6846b893dedb373ed6d4254b13548b43be407fe5))
- Serve soarpkgs on riscv64 and refresh the readme ([#198](https://github.com/pkgforge/soar/pull/198)) - ([2224691](https://github.com/pkgforge/soar/commit/22246912045678b45969e69b1ee23da6af43fd26))

### 🐛 Bug Fixes

- *(search)* Match a package whose family the metadata has dropped ([#201](https://github.com/pkgforge/soar/pull/201)) - ([e6057fb](https://github.com/pkgforge/soar/commit/e6057fb7763e4b679beb2e5d8d38c89f4e3218bc))
- *(update)* Let the artifact decide where the version cannot - ([c656564](https://github.com/pkgforge/soar/commit/c656564f1d39548f3343acc0d049b1b01b370b00))

### 📚 Documentation

- Refresh README and CONTRIBUTING ([#199](https://github.com/pkgforge/soar/pull/199)) - ([6479cec](https://github.com/pkgforge/soar/commit/6479ceca42d8e1c452aaa11512457f10d98b6f5c))

## [0.6.1](https://github.com/pkgforge/soar/compare/soar-db-v0.6.0...soar-db-v0.6.1) - 2026-08-05

### ⚙️ Miscellaneous Tasks

- Updated the following local packages: soar-registry - ([0000000](https://github.com/pkgforge/soar/commit/0000000))

## [0.6.0](https://github.com/pkgforge/soar/compare/soar-db-v0.5.5...soar-db-v0.6.0) - 2026-08-02

### ⛰️  Features

- *(install)* Record where a URL install came from - ([d6c83ad](https://github.com/pkgforge/soar/commit/d6c83adf7ee42783d1f415b3c1c2a601f6b6d9c1))
- *(remove)* Accept the URL a package was installed from - ([cb95df8](https://github.com/pkgforge/soar/commit/cb95df8a081d4d363ec1c9fde3b6e207dc3ab218))
- *(update)* Update URL-installed AppImages over zsync - ([509df1f](https://github.com/pkgforge/soar/commit/509df1fb1ca0d0e50d12f6eee1652d368acb71ba))
- [**breaking**] Consume the declarative index, drop the pkg_id requirement ([#186](https://github.com/pkgforge/soar/pull/186)) - ([3a35ad7](https://github.com/pkgforge/soar/commit/3a35ad7774e7ac3d8c055e4257cb3e9dff5be2fe))

### 🐛 Bug Fixes

- *(update)* Keep matching when a repo stops publishing families - ([a04c9a7](https://github.com/pkgforge/soar/commit/a04c9a75cf5807dd89aa5bbcaa3397f8aee97f14))

### 📚 Documentation

- Cover forge tokens and rate limits - ([ccdd34a](https://github.com/pkgforge/soar/commit/ccdd34ad3f09a90994b85e917a45885fd1c3e413))
- Refresh the readme and contributing guidelines - ([5ecd397](https://github.com/pkgforge/soar/commit/5ecd397e853d7d601677766ccf73dc68c063f015))

## [0.5.5](https://github.com/pkgforge/soar/compare/soar-db-v0.5.4...soar-db-v0.5.5) - 2026-07-16

### 🐛 Bug Fixes

- *(security)* Validate pkg_name and pkg_id as path components ([#184](https://github.com/pkgforge/soar/pull/184)) - ([97a0f57](https://github.com/pkgforge/soar/commit/97a0f57e3a4bd398dbf98c50be060a928e1aacff))
- *(security)* Validate repository names to block path traversal ([#183](https://github.com/pkgforge/soar/pull/183)) - ([c4b34f9](https://github.com/pkgforge/soar/commit/c4b34f9e0755ee43f2598dc4da783866394ea5fd))
- *(security)* Validate provides names to block path traversal ([#182](https://github.com/pkgforge/soar/pull/182)) - ([034b085](https://github.com/pkgforge/soar/commit/034b085b8938fd9b8e724d43372c3ef93b9ef411))

## [0.5.4](https://github.com/pkgforge/soar/compare/soar-db-v0.5.3...soar-db-v0.5.4) - 2026-06-25

### ⚙️ Miscellaneous Tasks

- Update Cargo.toml dependencies - ([0000000](https://github.com/pkgforge/soar/commit/0000000))

## [0.5.3](https://github.com/pkgforge/soar/compare/soar-db-v0.5.2...soar-db-v0.5.3) - 2026-06-06

### ⚙️ Miscellaneous Tasks

- Updated the following local packages: soar-registry - ([0000000](https://github.com/pkgforge/soar/commit/0000000))

## [0.5.2](https://github.com/pkgforge/soar/compare/soar-db-v0.5.1...soar-db-v0.5.2) - 2026-06-04

### ⚙️ Miscellaneous Tasks

- Updated the following local packages: soar-registry - ([0000000](https://github.com/pkgforge/soar/commit/0000000))

## [0.5.1](https://github.com/pkgforge/soar/compare/soar-db-v0.5.0...soar-db-v0.5.1) - 2026-04-10

### ⛰️  Features

- *(search)* Add fuzzy search and "did you mean?" suggestions - ([934b0ff](https://github.com/pkgforge/soar/commit/934b0ffe6f9014a833f9c9bbe1b41772298932c5))

## [0.5.0](https://github.com/pkgforge/soar/compare/soar-db-v0.4.0...soar-db-v0.5.0) - 2026-02-24

### ⛰️  Features

- *(provides)* Add @ prefix to symlink packages directly to bin - ([cc8458a](https://github.com/pkgforge/soar/commit/cc8458ab722f4287315fee7a457be0191c10a19d))

### 🐛 Bug Fixes

- *(clippy)* Apply clippy suggestions - ([7b85532](https://github.com/pkgforge/soar/commit/7b85532d78baa32ee9541a2d764242656a8c07ba))
- *(provides)* Remove provides filter and add bin_symlink_names helper - ([5ed1951](https://github.com/pkgforge/soar/commit/5ed1951c71c47e12098e6485c607fd5c315fb5a4))

### 🚜 Refactor

- *(db)* Add pkg_family, drop recurse_provides - ([1d97b6d](https://github.com/pkgforge/soar/commit/1d97b6d0f9dc230a306fee936dc6571a0a658be3))
- *(system)* Add per-context system mode support - ([10544ac](https://github.com/pkgforge/soar/commit/10544ac8a2bd896152448f79650c6d98db0d960a))

### 📚 Documentation

- *(readme)* Update readme - ([4fc58a7](https://github.com/pkgforge/soar/commit/4fc58a774b4c968db8f4d69f7f809378573b4145))

### ⚙️ Miscellaneous Tasks

- *(manifest)* Remove deprecated authors field - ([0bf1231](https://github.com/pkgforge/soar/commit/0bf123139798f2efb1674c8a14eaaf4f4640dc2a))

## [0.4.0](https://github.com/pkgforge/soar/compare/soar-db-v0.3.2...soar-db-v0.4.0) - 2026-02-04

### ⛰️  Features

- *(nest)* [**breaking**] Remove nest functionality - ([dc21853](https://github.com/pkgforge/soar/commit/dc21853a2506d93d5ade9e2c4015c3a12b24c199))

## [0.3.2](https://github.com/pkgforge/soar/compare/soar-db-v0.3.1...soar-db-v0.3.2) - 2026-01-24

### ⚙️ Miscellaneous Tasks

- Updated the following local packages: soar-registry - ([0000000](https://github.com/pkgforge/soar/commit/0000000))

## [0.3.1](https://github.com/pkgforge/soar/compare/soar-db-v0.3.0...soar-db-v0.3.1) - 2026-01-17

### ⚙️ Miscellaneous Tasks

- Updated the following local packages: soar-registry - ([0000000](https://github.com/pkgforge/soar/commit/0000000))

## [0.3.0](https://github.com/pkgforge/soar/compare/soar-db-v0.2.0...soar-db-v0.3.0) - 2026-01-17

### 🚜 Refactor

- *(db)* Drop with_pkg_id - ([fa99208](https://github.com/pkgforge/soar/commit/fa99208ec1132c720c0065c7ab3eb235db187d34))
- *(error)* Don't override error messages - ([e44342f](https://github.com/pkgforge/soar/commit/e44342f3c23b9cdbe23df2739bcf04bde4138025))
- *(query)* Update query field icons - ([695a427](https://github.com/pkgforge/soar/commit/695a427ef6a4874cb212cdceed192f94150c5548))

## [0.2.0](https://github.com/pkgforge/soar/compare/soar-db-v0.1.0...soar-db-v0.2.0) - 2025-12-28

### 🐛 Bug Fixes

- *(install)* Fix force reinstall cleanup and resume file corruption - ([c6150f7](https://github.com/pkgforge/soar/commit/c6150f72855249bd048194514dd3bdbca1beb21c))

## [0.1.0] - 2025-12-26

### ⛰️  Features

- *(crate)* Init soar-db crate ([#98](https://github.com/pkgforge/soar/pull/98)) - ([8f84b79](https://github.com/pkgforge/soar/commit/8f84b791c7dd2a429baf1e529da0315b33bdc799))
