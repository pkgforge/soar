
## [0.17.0](https://github.com/pkgforge/soar/compare/soar-config-v0.16.0...soar-config-v0.17.0) - 2027-01-01

### ⛰️  Features

- *(apply)* Add a per-package verify option ([#295](https://github.com/pkgforge/soar/pull/295)) - ([7aa5585](https://github.com/pkgforge/soar/commit/7aa55855bc76750b15b1cf09240feb9647b61721))

### ⚙️ Miscellaneous Tasks

- Upgrade stav to 0.8 - ([5e61782](https://github.com/pkgforge/soar/commit/5e61782b505858d9a10b7becd48b2125ad797246))

## [0.16.0](https://github.com/pkgforge/soar/compare/soar-config-v0.15.0...soar-config-v0.16.0) - 2026-12-21

### ⛰️  Features

- *(config)* Install packages from recipes in soar.stav ([#260](https://github.com/pkgforge/soar/pull/260)) - ([6737342](https://github.com/pkgforge/soar/commit/6737342550e5583a209d56f349398e3d62072083))
- *(config)* Write stav host interfaces for editors ([#259](https://github.com/pkgforge/soar/pull/259)) - ([b42f909](https://github.com/pkgforge/soar/commit/b42f90975e0135ce2cbb42fb0802bbc340ef8d5c))
- *(config)* Edit soar.stav in place for repo and config set ([#258](https://github.com/pkgforge/soar/pull/258)) - ([16ca00b](https://github.com/pkgforge/soar/commit/16ca00b4f6c917085d8cbe6d4ae9a733a539e889))
- *(config)* Move settings to soar.stav and deprecate TOML ([#257](https://github.com/pkgforge/soar/pull/257)) - ([85e3fde](https://github.com/pkgforge/soar/commit/85e3fdedef400598f18ddd66dc5ea80f718b65c9))
- *(config)* Lock every declared package in soar.lock.stav ([#256](https://github.com/pkgforge/soar/pull/256)) - ([8eee584](https://github.com/pkgforge/soar/commit/8eee5849aedb19f807c05bdd90560b812f4965ba))
- *(config)* Declare packages in stav ([#255](https://github.com/pkgforge/soar/pull/255)) - ([c41f228](https://github.com/pkgforge/soar/commit/c41f228f0967fc19d36ecce2b8a2bb8549316f7e))
- *(install)* Refuse a package built for another machine ([#291](https://github.com/pkgforge/soar/pull/291)) - ([38058f6](https://github.com/pkgforge/soar/commit/38058f68dbe35d8f4f239d68b9c43fe55ea4ec0b))
- *(install)* Let a package opt out of desktop integration ([#289](https://github.com/pkgforge/soar/pull/289)) - ([0cc367d](https://github.com/pkgforge/soar/commit/0cc367d409a16063b3fb5d7f496c886b6a77cf5e))

### 🐛 Bug Fixes

- *(apply)* Honor explicit stav versions with commands - ([8cdeb16](https://github.com/pkgforge/soar/commit/8cdeb16c6ce57f152dd06c6a3d6244d597835b61))
- *(config)* Expand variables in paths and apply declared portable paths ([#262](https://github.com/pkgforge/soar/pull/262)) - ([cc0041a](https://github.com/pkgforge/soar/commit/cc0041a5b898b4f7cb1f833dd5d855ae3bdd3d90))
- *(install)* Honor the desktop_integration settings ([#290](https://github.com/pkgforge/soar/pull/290)) - ([b950920](https://github.com/pkgforge/soar/commit/b950920f9750e0218afba9afaf0116670def4fdb))

### 📚 Documentation

- Fix run cache, removal and system mode paths ([#279](https://github.com/pkgforge/soar/pull/279)) - ([4277613](https://github.com/pkgforge/soar/commit/4277613030087fa1b323a54051de0b72fb34267f))

### 🧪 Testing

- Move tests into _tests.rs files and drop coverage-only tests ([#254](https://github.com/pkgforge/soar/pull/254)) - ([9fce54b](https://github.com/pkgforge/soar/commit/9fce54ba3f02dc5653eab892357040ba0eb6b782))

## [0.15.0](https://github.com/pkgforge/soar/compare/soar-config-v0.14.0...soar-config-v0.15.0) - 2026-11-14

### ⛰️  Features

- *(dl)* Segmented multi-connection downloads ([#234](https://github.com/pkgforge/soar/pull/234)) - ([a2df667](https://github.com/pkgforge/soar/commit/a2df6673dc895c105899cdd82ef59016696fe40c))

### 🐛 Bug Fixes

- *(apply)* Leave floating forge versions in packages.toml ([#239](https://github.com/pkgforge/soar/pull/239)) - ([2f143a3](https://github.com/pkgforge/soar/commit/2f143a3b7da4b44e8af02da986fb33618b22339b))

## [0.14.0](https://github.com/pkgforge/soar/compare/soar-config-v0.13.0...soar-config-v0.14.0) - 2026-10-27

### ⛰️  Features

- Support codeberg, gitea and forgejo release sources ([#209](https://github.com/pkgforge/soar/pull/209)) - ([af71c58](https://github.com/pkgforge/soar/commit/af71c583140bc493f194d4fef04399de4327f0ff))

### 🐛 Bug Fixes

- *(cli)* Harden prompts, flags, self-update, and config checks ([#218](https://github.com/pkgforge/soar/pull/218)) - ([235c424](https://github.com/pkgforge/soar/commit/235c4242683200a3df900984fedd81499b08a740))
- *(config)* Isolate system-mode paths behind SOAR_SYSTEM_* ([#212](https://github.com/pkgforge/soar/pull/212)) - ([d079157](https://github.com/pkgforge/soar/commit/d079157517c4dd0418a62e103d721067e8447743))

### ⚙️ Miscellaneous Tasks

- Move to edition 2024 and upgrade dependencies ([#217](https://github.com/pkgforge/soar/pull/217)) - ([8942cb3](https://github.com/pkgforge/soar/commit/8942cb309629c28b3e0d455c3f7c8698a364f067))

## [0.13.0](https://github.com/pkgforge/soar/compare/soar-config-v0.12.2...soar-config-v0.13.0) - 2026-09-05

### ⛰️  Features

- *(apply)* Add system = true for system-wide packages - ([57a6f9e](https://github.com/pkgforge/soar/commit/57a6f9e062140c60312e7b2e577a9dbe8ef21485))

### 🐛 Bug Fixes

- *(system)* Read packages.toml from /etc in system mode - ([4a35364](https://github.com/pkgforge/soar/commit/4a353647863c5821f1d36de596544016cacffd5a))

## [0.12.2](https://github.com/pkgforge/soar/compare/soar-config-v0.12.1...soar-config-v0.12.2) - 2026-08-31

### ⚙️ Miscellaneous Tasks

- Update Cargo.toml dependencies - ([0000000](https://github.com/pkgforge/soar/commit/0000000))

## [0.12.1](https://github.com/pkgforge/soar/compare/soar-config-v0.12.0...soar-config-v0.12.1) - 2026-08-15

### ⛰️  Features

- Serve soarpkgs on riscv64 and refresh the readme ([#198](https://github.com/pkgforge/soar/pull/198)) - ([2224691](https://github.com/pkgforge/soar/commit/22246912045678b45969e69b1ee23da6af43fd26))

### 📚 Documentation

- Refresh README and CONTRIBUTING ([#199](https://github.com/pkgforge/soar/pull/199)) - ([6479cec](https://github.com/pkgforge/soar/commit/6479ceca42d8e1c452aaa11512457f10d98b6f5c))

## [0.12.0](https://github.com/pkgforge/soar/compare/soar-config-v0.11.0...soar-config-v0.12.0) - 2026-08-02

### ⛰️  Features

- [**breaking**] Consume the declarative index, drop the pkg_id requirement ([#186](https://github.com/pkgforge/soar/pull/186)) - ([3a35ad7](https://github.com/pkgforge/soar/commit/3a35ad7774e7ac3d8c055e4257cb3e9dff5be2fe))

### 📚 Documentation

- Cover forge tokens and rate limits - ([ccdd34a](https://github.com/pkgforge/soar/commit/ccdd34ad3f09a90994b85e917a45885fd1c3e413))
- Refresh the readme and contributing guidelines - ([5ecd397](https://github.com/pkgforge/soar/commit/5ecd397e853d7d601677766ccf73dc68c063f015))

## [0.11.0](https://github.com/pkgforge/soar/compare/soar-config-v0.10.0...soar-config-v0.11.0) - 2026-07-16

### 🐛 Bug Fixes

- *(security)* Validate repository names to block path traversal ([#183](https://github.com/pkgforge/soar/pull/183)) - ([c4b34f9](https://github.com/pkgforge/soar/commit/c4b34f9e0755ee43f2598dc4da783866394ea5fd))

## [0.10.0](https://github.com/pkgforge/soar/compare/soar-config-v0.9.0...soar-config-v0.10.0) - 2026-06-25

### ⛰️  Features

- *(metadata)* Add metadata signature verification - ([ebd1b2f](https://github.com/pkgforge/soar/commit/ebd1b2fc2efea85cbb60289c910325d619c28fe0))

## [0.9.0](https://github.com/pkgforge/soar/compare/soar-config-v0.8.0...soar-config-v0.9.0) - 2026-06-06

### ⛰️  Features

- *(install)* Implicit-trust model for user-declared sources + checksum pinning ([#171](https://github.com/pkgforge/soar/pull/171)) - ([d395448](https://github.com/pkgforge/soar/commit/d395448ffd10a54f28287fefe86380bbda71c674))

## [0.8.0](https://github.com/pkgforge/soar/compare/soar-config-v0.7.0...soar-config-v0.8.0) - 2026-06-04

### ⛰️  Features

- *(sandbox)* Add enabled flag and global defaults - ([a3a4431](https://github.com/pkgforge/soar/commit/a3a4431873a79da17e1c4026846ebd44ea24ab71))

## [0.7.0](https://github.com/pkgforge/soar/compare/soar-config-v0.6.0...soar-config-v0.7.0) - 2026-04-10

### ⛰️  Features

- *(packages)* Add arch_map for custom arch name mapping - ([61c0efb](https://github.com/pkgforge/soar/commit/61c0efb1e95127bde2574480a3971ff2f57e125a))
- *(repo)* Add repository management operations (add, update, remove) - ([fc76b6f](https://github.com/pkgforge/soar/commit/fc76b6f9b97d3ae53b760d33fd1a2cf258eb165a))

## [0.6.0](https://github.com/pkgforge/soar/compare/soar-config-v0.5.0...soar-config-v0.6.0) - 2026-02-24

### 🐛 Bug Fixes

- *(clippy)* Apply clippy suggestions - ([7b85532](https://github.com/pkgforge/soar/commit/7b85532d78baa32ee9541a2d764242656a8c07ba))

### 🚜 Refactor

- *(pubkey)* Use inline key string instead of fetching from URL - ([f2f3e5c](https://github.com/pkgforge/soar/commit/f2f3e5c1190fd79d18732ea2efb4b668d8130f03))
- *(repositories)* Add soarpkgs, drop bincache and pkgcache - ([d07d602](https://github.com/pkgforge/soar/commit/d07d602dc9e972944b7516ac798036e5ddcc689f))
- *(system)* Add per-context system mode support - ([10544ac](https://github.com/pkgforge/soar/commit/10544ac8a2bd896152448f79650c6d98db0d960a))

### 📚 Documentation

- *(readme)* Update readme - ([4fc58a7](https://github.com/pkgforge/soar/commit/4fc58a774b4c968db8f4d69f7f809378573b4145))

### ⚙️ Miscellaneous Tasks

- *(manifest)* Remove deprecated authors field - ([0bf1231](https://github.com/pkgforge/soar/commit/0bf123139798f2efb1674c8a14eaaf4f4640dc2a))

## [0.5.0](https://github.com/pkgforge/soar/compare/soar-config-v0.4.0...soar-config-v0.5.0) - 2026-02-04

### ⛰️  Features

- *(config)* Allow setting path for desktop files - ([50c0335](https://github.com/pkgforge/soar/commit/50c033592d5611f4a982c20c45a0242b4826e93d))
- *(nest)* [**breaking**] Remove nest functionality - ([dc21853](https://github.com/pkgforge/soar/commit/dc21853a2506d93d5ade9e2c4015c3a12b24c199))

### 🐛 Bug Fixes

- *(config)* Fix default repositories detection - ([22c121e](https://github.com/pkgforge/soar/commit/22c121ed2f134274a1edca9a174a4efa076b91c9))

### 🚜 Refactor

- *(config)* Remove --external flag - ([3b53b8b](https://github.com/pkgforge/soar/commit/3b53b8bd91e322df21f7e4466f7d7640330fb613))

## [0.4.0](https://github.com/pkgforge/soar/compare/soar-config-v0.3.0...soar-config-v0.4.0) - 2026-01-24

### ⛰️  Features

- *(config)* Add placeholder support and remove update field - ([824d060](https://github.com/pkgforge/soar/commit/824d0600b342ad5c921fffb3677102377f74ec47))
- *(config)* Make link_as optional and add glob support in binary maps - ([c3945ee](https://github.com/pkgforge/soar/commit/c3945ee556b00713d9f71eb5119a7580d19d6ce1))

## [0.3.0](https://github.com/pkgforge/soar/compare/soar-config-v0.2.0...soar-config-v0.3.0) - 2026-01-17

### 🐛 Bug Fixes

- *(system)* [**breaking**] Change system install path to /opt/soar - ([e694e30](https://github.com/pkgforge/soar/commit/e694e305958fb5def3c5e06946e4e8fa4c625b1a))

## [0.2.0](https://github.com/pkgforge/soar/compare/soar-config-v0.1.1...soar-config-v0.2.0) - 2026-01-17

### ⛰️  Features

- *(cli)* Add system-wide package management ([#141](https://github.com/pkgforge/soar/pull/141)) - ([f8d4f1c](https://github.com/pkgforge/soar/commit/f8d4f1c4e0e230427cd037355ba4a23da5b28a6b))
- *(install)* Add entrypoint option and executable discovery fallbacks - ([b77cffd](https://github.com/pkgforge/soar/commit/b77cffdd6cbdfd66518c1613313d53e1c102a7a2))
- *(packages)* Add github/gitlab as first-class package sources ([#142](https://github.com/pkgforge/soar/pull/142)) - ([2fc3c3b](https://github.com/pkgforge/soar/commit/2fc3c3b4f8e08dd9eac828dbf4f77128f186c91f))
- *(packages)* Add hooks, build commands, and sandbox support ([#140](https://github.com/pkgforge/soar/pull/140)) - ([a776d61](https://github.com/pkgforge/soar/commit/a776d61c7e7f57567a05b18c1baf683c96f08dff))
- *(update)* Allow updating remote URL packages ([#137](https://github.com/pkgforge/soar/pull/137)) - ([af13bb6](https://github.com/pkgforge/soar/commit/af13bb637c8c4c4a89cfdac451e39b105e7ee378))

### 🐛 Bug Fixes

- *(packages)* Skip version fetching when installed version matches ([#143](https://github.com/pkgforge/soar/pull/143)) - ([4325206](https://github.com/pkgforge/soar/commit/4325206829ddc161b9243782bedbb0b47a612c28))

## [0.1.1](https://github.com/pkgforge/soar/compare/soar-config-v0.1.0...soar-config-v0.1.1) - 2025-12-28

### ⚙️ Miscellaneous Tasks

- Updated the following local packages: soar-utils - ([0000000](https://github.com/pkgforge/soar/commit/0000000))

## [0.1.0] - 2025-12-26

### ⛰️  Features

- *(crate)* Init soar-config crate ([#108](https://github.com/pkgforge/soar/pull/108)) - ([135af26](https://github.com/pkgforge/soar/commit/135af260d83f009d1edb42f28599ba097280874a))
