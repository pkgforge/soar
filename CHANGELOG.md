
## [0.15.1](https://github.com/pkgforge/soar/compare/v0.15.0...v0.15.1) - 2027-01-01

### ⛰️  Features

- *(apply)* Add a per-package verify option ([#295](https://github.com/pkgforge/soar/pull/295)) - ([7aa5585](https://github.com/pkgforge/soar/commit/7aa55855bc76750b15b1cf09240feb9647b61721))
- *(plugin)* Print the aeris manifest in stav - ([e9818fc](https://github.com/pkgforge/soar/commit/e9818fccd6a7ab916d15a5825d3e39419a0d0ea1))

### 🐛 Bug Fixes

- *(dl)* Keep downloads inside their directory ([#298](https://github.com/pkgforge/soar/pull/298)) - ([07247d2](https://github.com/pkgforge/soar/commit/07247d25e57371f811ad25ee3b8ba57d2a094490))
- *(recipe)* Re-pin files replaced under the same version ([#297](https://github.com/pkgforge/soar/pull/297)) - ([4489be3](https://github.com/pkgforge/soar/commit/4489be3fcbf9698bcb534e7087e49fd2dd6b822a))

### 🧪 Testing

- Fuzz the parsers that read untrusted input ([#299](https://github.com/pkgforge/soar/pull/299)) - ([1f38bc0](https://github.com/pkgforge/soar/commit/1f38bc0e4775a4b21528567267f74bfe10d33729))

### ⚙️ Miscellaneous Tasks

- Upgrade stav to 0.8 - ([5e61782](https://github.com/pkgforge/soar/commit/5e61782b505858d9a10b7becd48b2125ad797246))

## [0.15.0](https://github.com/pkgforge/soar/compare/v0.14.2...v0.15.0) - 2026-12-21

### ⛰️  Features

- *(cli)* [**breaking**] Remove the --pkg-id flag ([#268](https://github.com/pkgforge/soar/pull/268)) - ([3f82676](https://github.com/pkgforge/soar/commit/3f826769cdaf2a6069b73390ae41ed3bb2ed0a3f))
- *(cli)* [**breaking**] Remove the #all selector ([#276](https://github.com/pkgforge/soar/pull/276)) - ([d2f931e](https://github.com/pkgforge/soar/commit/d2f931e67b3c2ca28caa23d2023ccaf149c341cd))
- *(config)* Edit soar.stav in place for repo and config set ([#258](https://github.com/pkgforge/soar/pull/258)) - ([16ca00b](https://github.com/pkgforge/soar/commit/16ca00b4f6c917085d8cbe6d4ae9a733a539e889))
- *(config)* Move settings to soar.stav and deprecate TOML ([#257](https://github.com/pkgforge/soar/pull/257)) - ([85e3fde](https://github.com/pkgforge/soar/commit/85e3fdedef400598f18ddd66dc5ea80f718b65c9))
- *(config)* Lock every declared package in soar.lock.stav ([#256](https://github.com/pkgforge/soar/pull/256)) - ([8eee584](https://github.com/pkgforge/soar/commit/8eee5849aedb19f807c05bdd90560b812f4965ba))
- *(config)* Declare packages in stav ([#255](https://github.com/pkgforge/soar/pull/255)) - ([c41f228](https://github.com/pkgforge/soar/commit/c41f228f0967fc19d36ecce2b8a2bb8549316f7e))
- *(config)* Install packages from recipes in soar.stav ([#260](https://github.com/pkgforge/soar/pull/260)) - ([6737342](https://github.com/pkgforge/soar/commit/6737342550e5583a209d56f349398e3d62072083))
- *(config)* Write stav host interfaces for editors ([#259](https://github.com/pkgforge/soar/pull/259)) - ([b42f909](https://github.com/pkgforge/soar/commit/b42f90975e0135ce2cbb42fb0802bbc340ef8d5c))
- *(install)* Refuse a package built for another machine ([#291](https://github.com/pkgforge/soar/pull/291)) - ([38058f6](https://github.com/pkgforge/soar/commit/38058f68dbe35d8f4f239d68b9c43fe55ea4ec0b))
- *(install)* Let a package opt out of desktop integration ([#289](https://github.com/pkgforge/soar/pull/289)) - ([0cc367d](https://github.com/pkgforge/soar/commit/0cc367d409a16063b3fb5d7f496c886b6a77cf5e))
- *(install)* Keep other versions with --keep ([#267](https://github.com/pkgforge/soar/pull/267)) - ([479e5d1](https://github.com/pkgforge/soar/commit/479e5d197302d34d159fb96c3e65d12007090f7d))
- *(install)* Keep several versions of a package side by side ([#250](https://github.com/pkgforge/soar/pull/250)) - ([069fcb2](https://github.com/pkgforge/soar/commit/069fcb2df39b479f664f61f080d983acb8e8c581))
- *(install)* Keep an app's own desktop entry with its install ([#293](https://github.com/pkgforge/soar/pull/293)) - ([d067b33](https://github.com/pkgforge/soar/commit/d067b335d22df21f3de45e56e363945c3c37bcc2))
- *(package)* Detect packages modified outside soar ([#247](https://github.com/pkgforge/soar/pull/247)) - ([75f9446](https://github.com/pkgforge/soar/commit/75f9446312669e41e39bbf5de3282bd5c9ec48f6))
- *(package)* Support per-file environment variables via bin wrappers ([#246](https://github.com/pkgforge/soar/pull/246)) - ([abd1d9b](https://github.com/pkgforge/soar/commit/abd1d9b9ee549b49d9fa263030f160db43ea366b))
- *(recipe)* Add the stav recipe format ([#253](https://github.com/pkgforge/soar/pull/253)) - ([9fb30a5](https://github.com/pkgforge/soar/commit/9fb30a512ae11b9d2eeb40d49a72c6bcd7f2be2d))
- *(url)* Support ptyxis terminal - ([5e9e5d6](https://github.com/pkgforge/soar/commit/5e9e5d63b7a9dbf65ca42b754d710d8291d32855))

### 🐛 Bug Fixes

- *(apply)* Warn about packages modified outside soar - ([c0275c3](https://github.com/pkgforge/soar/commit/c0275c302afe808209cd3f2c8afc8558c268c0cb))
- *(apply)* Exit non-zero when declared packages fail - ([be36f76](https://github.com/pkgforge/soar/commit/be36f768432762fe0c4171b459625e01564b5a77))
- *(apply)* Honor explicit stav versions with commands - ([8cdeb16](https://github.com/pkgforge/soar/commit/8cdeb16c6ce57f152dd06c6a3d6244d597835b61))
- *(apply)* Keep working installs when replacements fail - ([0dede9c](https://github.com/pkgforge/soar/commit/0dede9c2c77a682c698d5a130270a6de414d0b25))
- *(cli)* Stop panicking when stdout is a closed pipe ([#280](https://github.com/pkgforge/soar/pull/280)) - ([0213f0c](https://github.com/pkgforge/soar/commit/0213f0c69494c404f8fa9c966c6b53113a7319e8))
- *(cli)* [**breaking**] Exit with status 1 when a named package fails ([#277](https://github.com/pkgforge/soar/pull/277)) - ([069d59a](https://github.com/pkgforge/soar/commit/069d59a3d3c44cfde214efa1f8eefd629bfea054))
- *(cli)* Respect NO_COLOR and skip colors off a terminal ([#274](https://github.com/pkgforge/soar/pull/274)) - ([ec3745e](https://github.com/pkgforge/soar/commit/ec3745efdb630c2f51dfda4392caf335831af670))
- *(config)* Expand variables in paths and apply declared portable paths ([#262](https://github.com/pkgforge/soar/pull/262)) - ([cc0041a](https://github.com/pkgforge/soar/commit/cc0041a5b898b4f7cb1f833dd5d855ae3bdd3d90))
- *(db)* Read an older schema through a migrated copy ([#252](https://github.com/pkgforge/soar/pull/252)) - ([be27b3a](https://github.com/pkgforge/soar/commit/be27b3a5bc0e036172cc03e716147deb0eb0db1f))
- *(db)* Count installed packages without a nul byte - ([3c9a7b3](https://github.com/pkgforge/soar/commit/3c9a7b3bd765eab94a0e52660bd18b71610c19a3))
- *(db)* Make core schema upgrades atomic - ([2ad8c25](https://github.com/pkgforge/soar/commit/2ad8c25b21d87e103df66757637c948b7fac7847))
- *(download)* Preserve approved replacement files on failure - ([95c29ee](https://github.com/pkgforge/soar/commit/95c29eec15047002af3131d145467e318c80a0ee))
- *(download)* Preserve existing HTTP outputs by default - ([b6ab09e](https://github.com/pkgforge/soar/commit/b6ab09e9d1f8f2bd1ffbe5316698cca3daff75c3))
- *(download)* Preserve skipped and declined OCI blobs - ([df436fa](https://github.com/pkgforge/soar/commit/df436fa14ebf3fd9050748c1a1f92e1f2db2b2eb))
- *(download)* Extract bare output names into the current directory - ([36ae4ff](https://github.com/pkgforge/soar/commit/36ae4ff4e7467ba9dc0d49bab5702a9efbc50edb))
- *(download)* Preserve OCI manifest outputs on failure - ([4cba7a6](https://github.com/pkgforge/soar/commit/4cba7a64b57053c6a23c92b4c2005feed79d074c))
- *(install)* Pick the newest build, by date for hash versions ([#272](https://github.com/pkgforge/soar/pull/272)) - ([2923290](https://github.com/pkgforge/soar/commit/2923290bb0b379acea45428194c69f46d7005e66))
- *(install)* Keep url install identity across releases ([#265](https://github.com/pkgforge/soar/pull/265)) - ([12a4516](https://github.com/pkgforge/soar/commit/12a4516406deae7ce0ca1625b9acf5a8fad809ac))
- *(install)* Honor the desktop_integration settings ([#290](https://github.com/pkgforge/soar/pull/290)) - ([b950920](https://github.com/pkgforge/soar/commit/b950920f9750e0218afba9afaf0116670def4fdb))
- *(install)* Leave nothing behind when an install fails ([#282](https://github.com/pkgforge/soar/pull/282)) - ([95cb753](https://github.com/pkgforge/soar/commit/95cb75363048a6ae72b904604aac953e6706ca94))
- *(install)* Drop the stale record on a reinstall in place ([#248](https://github.com/pkgforge/soar/pull/248)) - ([a3eeb24](https://github.com/pkgforge/soar/commit/a3eeb241dc90d81ef1aeae5312a1a48c910e7173))
- *(install)* Install a url of another family as its own package ([#281](https://github.com/pkgforge/soar/pull/281)) - ([a4cca59](https://github.com/pkgforge/soar/commit/a4cca59abbf24ca5ec4204652cf40175e320335a))
- *(install)* Preserve shared links on failed replacement - ([46f628b](https://github.com/pkgforge/soar/commit/46f628b16fd1f7f56f3afadc75c0a6e8d839d9a4))
- *(install)* Link a script that is named for its package ([#249](https://github.com/pkgforge/soar/pull/249)) - ([03830c4](https://github.com/pkgforge/soar/commit/03830c4068733454bfd212f3763dc9572e533976))
- *(package)* Refresh the icon theme after changing icons ([#292](https://github.com/pkgforge/soar/pull/292)) - ([a9bda26](https://github.com/pkgforge/soar/commit/a9bda260d529e461727755035126670fe94e189b))
- *(package)* Name icons after the package that ships them ([#278](https://github.com/pkgforge/soar/pull/278)) - ([68edb0e](https://github.com/pkgforge/soar/commit/68edb0edc4eb11699adad29893bc47040c25e8d4))
- *(package)* Match windows to renamed desktop entries ([#266](https://github.com/pkgforge/soar/pull/266)) - ([7e5b56e](https://github.com/pkgforge/soar/commit/7e5b56e538a2bfc3c49d03b3853a4cd893e0ba9b))
- *(package)* Link svg icons under hicolor/scalable - ([16e2946](https://github.com/pkgforge/soar/commit/16e2946c5e8206f6e38affd6469d977c8bb59276))
- *(profile)* Record the profile a package installs into ([#283](https://github.com/pkgforge/soar/pull/283)) - ([b6be0ef](https://github.com/pkgforge/soar/commit/b6be0ef0c927b0ead1d20017e4fc2061ec17072d))
- *(recipe)* Create index dirs and name missing interfaces - ([c2e9e85](https://github.com/pkgforge/soar/commit/c2e9e85761b9c822fa1a2bdb24b0c396a9b15f06))
- *(recipe)* Warn rather than fail on a stale interface ([#264](https://github.com/pkgforge/soar/pull/264)) - ([051892d](https://github.com/pkgforge/soar/commit/051892d79aa366bba5708bbd72ca7ac61462677b))
- *(remove)* Honor the requested package family - ([efa1adc](https://github.com/pkgforge/soar/commit/efa1adc214e7221737cb6d20c40b8ffdd3c6ce60))
- *(run)* Make extracted binaries executable - ([16fed65](https://github.com/pkgforge/soar/commit/16fed6511ea8f02d0494128571dd23a1b0f7900c))
- *(run)* Reuse a binary taken out of an archive ([#285](https://github.com/pkgforge/soar/pull/285)) - ([2cfe312](https://github.com/pkgforge/soar/commit/2cfe312e525aa568f66a6e7be102904b5a586b54))
- *(run)* Promote the single directory of an archive - ([2076336](https://github.com/pkgforge/soar/commit/20763366140c630f93366339214b16d032d52c76))
- *(search)* Make --exact match the whole package name ([#270](https://github.com/pkgforge/soar/pull/270)) - ([f4024b9](https://github.com/pkgforge/soar/commit/f4024b9eda19216bbe5e956cdb3f9a9dfa45d456))
- *(update)* Honor the requested package family - ([59fa673](https://github.com/pkgforge/soar/commit/59fa673ec8a693f0351d5bebc32ffd32f1e49c07))
- *(update)* Keep previous versions when requested - ([c4fead4](https://github.com/pkgforge/soar/commit/c4fead424a63219c1513c6b8f04be530dfe90d05))
- *(update)* Refuse conflicting catalog identities - ([a1168e3](https://github.com/pkgforge/soar/commit/a1168e3c13769c3c26924fbe2d8e4de062842222))
- *(update)* Keep the family of a url install ([#275](https://github.com/pkgforge/soar/pull/275)) - ([9a1527e](https://github.com/pkgforge/soar/commit/9a1527e518d3ee93a6a1375cbe1c5cdf426b3069))
- *(update)* Skip pinned packages on a named update ([#273](https://github.com/pkgforge/soar/pull/273)) - ([e972f5a](https://github.com/pkgforge/soar/commit/e972f5ac340a5ef94d85e9dea9c87196c311e6d6))
- *(use)* Keep desktop entries of url and local installs ([#271](https://github.com/pkgforge/soar/pull/271)) - ([9352b3f](https://github.com/pkgforge/soar/commit/9352b3f9bd5f235d666f07259ed7fefad3ae108e))

### 🚜 Refactor

- *(core)* Replace chrono with jiff - ([38e9314](https://github.com/pkgforge/soar/commit/38e9314a660301848833bcfd9283249b1b39d031))

### 📚 Documentation

- Fix run cache, removal and system mode paths ([#279](https://github.com/pkgforge/soar/pull/279)) - ([4277613](https://github.com/pkgforge/soar/commit/4277613030087fa1b323a54051de0b72fb34267f))

### ⚡ Performance

- *(cli)* Use mimalloc as the allocator on musl - ([c78a62b](https://github.com/pkgforge/soar/commit/c78a62b8e5a675e67a9e8c9c428bf488fc01df30))

### 🧪 Testing

- *(apply)* Keep the stav interfaces out of the user's data ([#263](https://github.com/pkgforge/soar/pull/263)) - ([c49fbd2](https://github.com/pkgforge/soar/commit/c49fbd201cb6d3a2bfe8cb6fda98eb06e879a611))
- Move tests into _tests.rs files and drop coverage-only tests ([#254](https://github.com/pkgforge/soar/pull/254)) - ([9fce54b](https://github.com/pkgforge/soar/commit/9fce54ba3f02dc5653eab892357040ba0eb6b782))

## [0.14.2](https://github.com/pkgforge/soar/compare/v0.14.1...v0.14.2) - 2026-11-15

### ⛰️  Features

- *(package)* Provide onelf dependency sets - ([e7c0700](https://github.com/pkgforge/soar/commit/e7c07004c5baf4a155bd1752aad0e104ca6246ba))

### 🐛 Bug Fixes

- *(package)* Read onelf resources from stipplefs payloads - ([67f0b4e](https://github.com/pkgforge/soar/commit/67f0b4e5d9fd672cae9a5d9d2a4c8096a4dde6c5))

## [0.14.1](https://github.com/pkgforge/soar/compare/v0.14.0...v0.14.1) - 2026-11-14

### ⛰️  Features

- *(dl)* Segmented multi-connection downloads ([#234](https://github.com/pkgforge/soar/pull/234)) - ([a2df667](https://github.com/pkgforge/soar/commit/a2df6673dc895c105899cdd82ef59016696fe40c))

### 🐛 Bug Fixes

- *(apply)* Leave floating forge versions in packages.toml ([#239](https://github.com/pkgforge/soar/pull/239)) - ([2f143a3](https://github.com/pkgforge/soar/commit/2f143a3b7da4b44e8af02da986fb33618b22339b))
- *(dl)* Use system trust for TLS verification ([#236](https://github.com/pkgforge/soar/pull/236)) - ([a752c79](https://github.com/pkgforge/soar/commit/a752c795e6093db9b45735c51a297fd029da83ed))
- *(package)* Preserve entrypoint commands in desktop files - ([7f9b68a](https://github.com/pkgforge/soar/commit/7f9b68a5316f5496e553544f9eeb2e03664970b3))
- *(package)* Verify onelf manifest checksum per version - ([82e048d](https://github.com/pkgforge/soar/commit/82e048d271823aab67a12e92a34d18298aeab4e9))

### ⚙️ Miscellaneous Tasks

- *(package)* Log skipped install entries at debug - ([6ea0ca7](https://github.com/pkgforge/soar/commit/6ea0ca7ed907ce281b96933334f0a19c62dd0a5d))

## [0.14.0](https://github.com/pkgforge/soar/compare/v0.13.4...v0.14.0) - 2026-10-27

### ⛰️  Features

- *(install)* Integrate local files in place with --integrate - ([8f14c0b](https://github.com/pkgforge/soar/commit/8f14c0b09526a53ee8fde549809adc986922ec85))
- Support codeberg, gitea and forgejo release sources ([#209](https://github.com/pkgforge/soar/pull/209)) - ([af71c58](https://github.com/pkgforge/soar/commit/af71c583140bc493f194d4fef04399de4327f0ff))

### 🐛 Bug Fixes

- *(cli)* Build json2db output in an exclusive temp file ([#220](https://github.com/pkgforge/soar/pull/220)) - ([0ec29cd](https://github.com/pkgforge/soar/commit/0ec29cdb3f768abdc2b534ebc806fcbaf9c4a3e0))
- *(cli)* Keep logs off stdout for download -o - ([#219](https://github.com/pkgforge/soar/pull/219)) - ([593f9e6](https://github.com/pkgforge/soar/commit/593f9e6d7aa5f475d084a58d09c6957a39414f67))
- *(cli)* Harden prompts, flags, self-update, and config checks ([#218](https://github.com/pkgforge/soar/pull/218)) - ([235c424](https://github.com/pkgforge/soar/commit/235c4242683200a3df900984fedd81499b08a740))
- *(config)* Isolate system-mode paths behind SOAR_SYSTEM_* ([#212](https://github.com/pkgforge/soar/pull/212)) - ([d079157](https://github.com/pkgforge/soar/commit/d079157517c4dd0418a62e103d721067e8447743))
- *(db)* Point maintainer links at the maintainers table ([#228](https://github.com/pkgforge/soar/pull/228)) - ([7b653ae](https://github.com/pkgforge/soar/commit/7b653ae391c27ea065ebbdf0d2dac47678251073))
- *(db)* Harden migrations, search, sizes, and read-only URIs ([#222](https://github.com/pkgforge/soar/pull/222)) - ([d7e0d7d](https://github.com/pkgforge/soar/commit/d7e0d7d78c362587fd7d9461c7391792485ed374))
- *(dl)* Bound stalls and harden resume, OCI and output writes ([#216](https://github.com/pkgforge/soar/pull/216)) - ([8229155](https://github.com/pkgforge/soar/commit/822915557a248cb2c96f903044ae29509a501dff))
- *(events)* Throttle download progress and test the JSON stream ([#227](https://github.com/pkgforge/soar/pull/227)) - ([5f0b825](https://github.com/pkgforge/soar/commit/5f0b8256f19ac0b97eb5ff1af7a5950b54cda2eb))
- *(fs)* Contain symlinks, traversal, and link ownership ([#215](https://github.com/pkgforge/soar/pull/215)) - ([879974c](https://github.com/pkgforge/soar/commit/879974c679cbf17301a05016872f3c70713249dc))
- *(install)* Drop unhashed side programs, warn on unpinned URLs ([#224](https://github.com/pkgforge/soar/pull/224)) - ([2d3fa80](https://github.com/pkgforge/soar/commit/2d3fa80ca7f9252ed1978169767c7d95fae49a1f))
- *(package)* Bound onelf reads and surface integration errors ([#226](https://github.com/pkgforge/soar/pull/226)) - ([56b21a5](https://github.com/pkgforge/soar/commit/56b21a5845c06b254c3aa92d56dae3576a186f47))
- *(registry)* Replace metadata atomically and harden sync ([#223](https://github.com/pkgforge/soar/pull/223)) - ([aca7793](https://github.com/pkgforge/soar/commit/aca7793556a823237adb41f7a74566b1c1941d57))
- *(sandbox)* Enforce prebuilt ruleset and fail closed ([#214](https://github.com/pkgforge/soar/pull/214)) - ([dfe7a08](https://github.com/pkgforge/soar/commit/dfe7a08a35a1114425795f0e5008190e03b1c7e4))
- Harden variant switching, symlink cleanup and path checks ([#230](https://github.com/pkgforge/soar/pull/230)) - ([2c1a148](https://github.com/pkgforge/soar/commit/2c1a148f0d160eaebbca6fa8c01c1d9be99b0462))
- Name the host when a request lookup fails - ([eb6e0ab](https://github.com/pkgforge/soar/commit/eb6e0ab9b20e9837b03a1156092894d07602418a))

### 🚜 Refactor

- Deprecate build_log and build_script fields ([#221](https://github.com/pkgforge/soar/pull/221)) - ([6770ba3](https://github.com/pkgforge/soar/commit/6770ba3624687237169d1d8d1e20b0e8a6a299a1))
- [**breaking**] Drop build log fields and keep typed package errors ([#229](https://github.com/pkgforge/soar/pull/229)) - ([e5fce6d](https://github.com/pkgforge/soar/commit/e5fce6d87eb4df97ddedfa7c8edc0a4a2347a166))

### ⚙️ Miscellaneous Tasks

- Move to edition 2024 and upgrade dependencies ([#217](https://github.com/pkgforge/soar/pull/217)) - ([8942cb3](https://github.com/pkgforge/soar/commit/8942cb309629c28b3e0d455c3f7c8698a364f067))

## [0.13.4](https://github.com/pkgforge/soar/compare/v0.13.3...v0.13.4) - 2026-09-05

### ⛰️  Features

- *(apply)* Add system = true for system-wide packages - ([57a6f9e](https://github.com/pkgforge/soar/commit/57a6f9e062140c60312e7b2e577a9dbe8ef21485))

### 🐛 Bug Fixes

- *(apply)* Write version updates to the file being applied - ([7ac7cf0](https://github.com/pkgforge/soar/commit/7ac7cf02871163a38ddc315019206834e77b9601))
- *(apply)* Make "*" install the newest and stay unpinned - ([8ddda1c](https://github.com/pkgforge/soar/commit/8ddda1c3a3de3852284986aa3d2138645d638df9))
- *(install)* Show only the newest of each package in the picker - ([7aab102](https://github.com/pkgforge/soar/commit/7aab102c4a3d1eedb92d57d621ff3ef982bf0521))
- *(integrate)* Derive icon name from the desktop entry name - ([1a01304](https://github.com/pkgforge/soar/commit/1a0130415a03692d532aec9f202effcca54c8e55))
- *(system)* Read packages.toml from /etc in system mode - ([4a35364](https://github.com/pkgforge/soar/commit/4a353647863c5821f1d36de596544016cacffd5a))

## [0.13.3](https://github.com/pkgforge/soar/compare/v0.13.2...v0.13.3) - 2026-08-31

### ⛰️  Features

- *(progress)* Show feedback while waiting on the remote ([#206](https://github.com/pkgforge/soar/pull/206)) - ([c2b536d](https://github.com/pkgforge/soar/commit/c2b536da1f1238cc34c40efceab35516c9b95366))

### 🐛 Bug Fixes

- *(db)* Stop reconverting JSONB metadata columns on every open ([#203](https://github.com/pkgforge/soar/pull/203)) - ([a5ea564](https://github.com/pkgforge/soar/commit/a5ea564b6ac8840b4d0fbc8790fe960265c83e3b))
- *(progress)* Clear the batch bar when the batch finishes - ([6cfe25e](https://github.com/pkgforge/soar/commit/6cfe25e8be64aa6492f2e145c921a536c1a344f7))
- *(system)* Only escalate for commands that write - ([1d7f1ef](https://github.com/pkgforge/soar/commit/1d7f1ef39e4cb6860423e365b8a7fbb8c8f15324))
- *(zsync)* Require https and honor pinned checksums - ([c1a0d9a](https://github.com/pkgforge/soar/commit/c1a0d9af0bf05c5eddfb4cbfd7946255c09a6d84))

### 🎨 Styling

- Fmt - ([3af0b8e](https://github.com/pkgforge/soar/commit/3af0b8ea04a6d2bfd768ecfd55f6e461f6c60b22))

### ⚙️ Miscellaneous Tasks

- Update Cargo.toml dependencies - ([0000000](https://github.com/pkgforge/soar/commit/0000000))

## [0.13.2](https://github.com/pkgforge/soar/compare/v0.13.1...v0.13.2) - 2026-08-15

### ⛰️  Features

- *(cli)* Install packages from soar:// links ([#197](https://github.com/pkgforge/soar/pull/197)) - ([e447e7c](https://github.com/pkgforge/soar/commit/e447e7cf9ea96a2c06300277b0856c91d557b279))
- *(cli)* Expose soar to frontends with JSON output and a plugin manifest ([#194](https://github.com/pkgforge/soar/pull/194)) - ([6846b89](https://github.com/pkgforge/soar/commit/6846b893dedb373ed6d4254b13548b43be407fe5))
- Serve soarpkgs on riscv64 and refresh the readme ([#198](https://github.com/pkgforge/soar/pull/198)) - ([2224691](https://github.com/pkgforge/soar/commit/22246912045678b45969e69b1ee23da6af43fd26))

### 🐛 Bug Fixes

- *(desktop)* Leave no space after a command with no arguments - ([87ae748](https://github.com/pkgforge/soar/commit/87ae74891ccc620dfdf4b27a63d1caf741df3ec8))
- *(plugin-manifest)* Let update name the package it means - ([fe0397d](https://github.com/pkgforge/soar/commit/fe0397d9eaee30c9ae91b5288ee81c20d705b328))
- *(registry)* Read the date the metadata actually publishes ([#196](https://github.com/pkgforge/soar/pull/196)) - ([2772841](https://github.com/pkgforge/soar/commit/277284138cfd9e344d72048cca5be6cac7147ae8))
- *(search)* Match a package whose family the metadata has dropped ([#201](https://github.com/pkgforge/soar/pull/201)) - ([e6057fb](https://github.com/pkgforge/soar/commit/e6057fb7763e4b679beb2e5d8d38c89f4e3218bc))
- *(update)* Let the artifact decide where the version cannot - ([c656564](https://github.com/pkgforge/soar/commit/c656564f1d39548f3343acc0d049b1b01b370b00))

### 📚 Documentation

- Refresh README and CONTRIBUTING ([#199](https://github.com/pkgforge/soar/pull/199)) - ([6479cec](https://github.com/pkgforge/soar/commit/6479ceca42d8e1c452aaa11512457f10d98b6f5c))

## [0.13.1](https://github.com/pkgforge/soar/compare/v0.13.0...v0.13.1) - 2026-08-05

### ⛰️  Features

- *(cli)* Add --ipv4 and --ipv6 flags - ([2ee8e22](https://github.com/pkgforge/soar/commit/2ee8e228e25216505685b301d349eab47cd8fb24))

### 🐛 Bug Fixes

- *(cli)* Print info entries in package query format - ([2291b37](https://github.com/pkgforge/soar/commit/2291b3727f5ea47e9dac19b7f691363609cf157f))
- *(core)* Create system-mode database when writable - ([6b5d35e](https://github.com/pkgforge/soar/commit/6b5d35e57a240e1c90f6e01d7bdf13c6ea560d77))
- *(dl)* Surface underlying download errors - ([d06823a](https://github.com/pkgforge/soar/commit/d06823a96aa346a4708f0feae74669545304e9cd))
- *(dl)* Tolerate filesystems without xattr support - ([f7080c3](https://github.com/pkgforge/soar/commit/f7080c32007616712392525c1055ad308a86b684))
- *(http)* Honor proxy env vars and bound connect time - ([3a43c0f](https://github.com/pkgforge/soar/commit/3a43c0fd79dee8d8331abd8427f618c2066601c5))

## [0.13.0](https://github.com/pkgforge/soar/compare/v0.12.7...v0.13.0) - 2026-08-02

### ⛰️  Features

- *(install)* Record where a URL install came from - ([d6c83ad](https://github.com/pkgforge/soar/commit/d6c83adf7ee42783d1f415b3c1c2a601f6b6d9c1))
- *(package)* Add onelf support - ([0059732](https://github.com/pkgforge/soar/commit/0059732adb754a15505f6345c86a3cf693ed8d23))
- *(remove)* Accept the URL a package was installed from - ([cb95df8](https://github.com/pkgforge/soar/commit/cb95df8a081d4d363ec1c9fde3b6e207dc3ab218))
- *(update)* Follow a release source when no feed is declared - ([178b87a](https://github.com/pkgforge/soar/commit/178b87a48b34dfab3af4f986569c6fb3ec8d1244))
- *(update)* Update URL-installed AppImages over zsync - ([509df1f](https://github.com/pkgforge/soar/commit/509df1fb1ca0d0e50d12f6eee1652d368acb71ba))
- *(update)* Accept the URL a package was installed from - ([5434005](https://github.com/pkgforge/soar/commit/5434005c15c3a49ee91a37456adf5dc064a6eef3))
- [**breaking**] Consume the declarative index, drop the pkg_id requirement ([#186](https://github.com/pkgforge/soar/pull/186)) - ([3a35ad7](https://github.com/pkgforge/soar/commit/3a35ad7774e7ac3d8c055e4257cb3e9dff5be2fe))

### 🐛 Bug Fixes

- *(remove)* Drop '#all', which duplicated a bare name - ([28fc0fc](https://github.com/pkgforge/soar/commit/28fc0fc2c26af6401275856224d9691044050733))
- *(update)* Keep matching when a repo stops publishing families - ([a04c9a7](https://github.com/pkgforge/soar/commit/a04c9a75cf5807dd89aa5bbcaa3397f8aee97f14))
- *(update)* Say why a source check failed - ([64e115e](https://github.com/pkgforge/soar/commit/64e115e70895839c57b94b2ee3d9d58ef7923ed8))
- *(update)* Trust the checksum, not the version label - ([e05092d](https://github.com/pkgforge/soar/commit/e05092db24e9ff4a60c65a2e368d5f92fc8e9e0d))
- *(url)* Take the version from the release tag, not the arch - ([21de292](https://github.com/pkgforge/soar/commit/21de292d87eccb96fda730cd0937629cf5600a98))

### 📚 Documentation

- Cover forge tokens and rate limits - ([ccdd34a](https://github.com/pkgforge/soar/commit/ccdd34ad3f09a90994b85e917a45885fd1c3e413))
- Refresh the readme and contributing guidelines - ([5ecd397](https://github.com/pkgforge/soar/commit/5ecd397e853d7d601677766ccf73dc68c063f015))

## [0.12.7](https://github.com/pkgforge/soar/compare/v0.12.6...v0.12.7) - 2026-07-16

### ⛰️  Features

- *(metadata)* Support local metadata source ([#181](https://github.com/pkgforge/soar/pull/181)) - ([487850d](https://github.com/pkgforge/soar/commit/487850d4dc589d7456558c833b587f0921ed6e2a))

### 🐛 Bug Fixes

- *(install)* Resolve main binary from provides for checksum - ([51da135](https://github.com/pkgforge/soar/commit/51da1359bac2fa78c454b690b9d767b58c5d42b7))
- *(security)* Validate repository names to block path traversal ([#183](https://github.com/pkgforge/soar/pull/183)) - ([c4b34f9](https://github.com/pkgforge/soar/commit/c4b34f9e0755ee43f2598dc4da783866394ea5fd))
- *(security)* Validate pkg_name and pkg_id as path components ([#184](https://github.com/pkgforge/soar/pull/184)) - ([97a0f57](https://github.com/pkgforge/soar/commit/97a0f57e3a4bd398dbf98c50be060a928e1aacff))
- *(security)* Validate provides names to block path traversal ([#182](https://github.com/pkgforge/soar/pull/182)) - ([034b085](https://github.com/pkgforge/soar/commit/034b085b8938fd9b8e724d43372c3ef93b9ef411))
- *(self)* Update atomacially to avoid bricking on failure ([#180](https://github.com/pkgforge/soar/pull/180)) - ([c4afeb3](https://github.com/pkgforge/soar/commit/c4afeb308ccf7a9aef24e47270352f3f2d129930))

## [0.12.6](https://github.com/pkgforge/soar/compare/v0.12.5...v0.12.6) - 2026-06-27

### 🐛 Bug Fixes

- *(install)* Resolve package URLs on declarative installs - ([50c200f](https://github.com/pkgforge/soar/commit/50c200f3571a769e36a7bdf8c6aa8e45294b876e))

## [0.12.5](https://github.com/pkgforge/soar/compare/v0.12.4...v0.12.5) - 2026-06-25

### ⛰️  Features

- *(metadata)* Add metadata signature verification - ([ebd1b2f](https://github.com/pkgforge/soar/commit/ebd1b2fc2efea85cbb60289c910325d619c28fe0))

### 🐛 Bug Fixes

- *(cli)* Fix exclude help and fmt - ([5ce4514](https://github.com/pkgforge/soar/commit/5ce45141ba5be6bcdc3f907375f5fd98accd4dbe))

## [0.12.4](https://github.com/pkgforge/soar/compare/v0.12.3...v0.12.4) - 2026-06-16

### ⛰️  Features

- *(install)* Install packages from a local file path - ([20ce381](https://github.com/pkgforge/soar/commit/20ce38171ac2fd58862ba862f304fb1757cdbaf2))

### 🐛 Bug Fixes

- *(integrate)* Don't clobber desktop Icon field when package ships no matching icon - ([caf1ba6](https://github.com/pkgforge/soar/commit/caf1ba6dd7df4cb227161dfa2530acc985e04dd3))

## [0.12.3](https://github.com/pkgforge/soar/compare/v0.12.2...v0.12.3) - 2026-06-13

### ⛰️  Features

- *(install)* Implicit-trust model for user-declared sources + checksum pinning ([#171](https://github.com/pkgforge/soar/pull/171)) - ([d395448](https://github.com/pkgforge/soar/commit/d395448ffd10a54f28287fefe86380bbda71c674))

## [0.12.2](https://github.com/pkgforge/soar/compare/v0.12.1...v0.12.2) - 2026-06-04

### ⛰️  Features

- *(cli)* Add shell completions command - ([401fb04](https://github.com/pkgforge/soar/commit/401fb0466844bd05acdb5d847e19d0dcd5d4141b))
- *(sandbox)* Add enabled flag and global defaults - ([a3a4431](https://github.com/pkgforge/soar/commit/a3a4431873a79da17e1c4026846ebd44ea24ab71))

### 🐛 Bug Fixes

- *(dl)* Verify download integrity ([#168](https://github.com/pkgforge/soar/pull/168)) - ([336f2dd](https://github.com/pkgforge/soar/commit/336f2dde6cb8d1c112f4f558129ed53bf0888d03))
- *(integrate)* Don't treat package binary as desktop file - ([a7d8a4f](https://github.com/pkgforge/soar/commit/a7d8a4fd89a3c31d4b00cc9dc43acdeb13d293bd))
- *(oci)* Confine untrusted layer titles to the output directory - ([c9db71d](https://github.com/pkgforge/soar/commit/c9db71d4cf31e343e06c8b1079eec154c459b571))
- *(progress)* Emit build/hook events to clear spinner during build - ([306f001](https://github.com/pkgforge/soar/commit/306f00120e23834658d17b82bfc3eec6f22280d3))
- *(search)* Dedup "did you mean?" suggestions across repos - ([85d5b8e](https://github.com/pkgforge/soar/commit/85d5b8ee205c26dc307a5f3354571b6ddb322377))

## [0.12.1](https://github.com/pkgforge/soar/compare/v0.12.0...v0.12.1) - 2026-04-10

### ⛰️  Features

- *(cli)* Add `soar repo` subcommand for repository management - ([08d7c18](https://github.com/pkgforge/soar/commit/08d7c18697ff7a8467c5d60475877db1dff45636))
- *(packages)* Add arch_map for custom arch name mapping - ([61c0efb](https://github.com/pkgforge/soar/commit/61c0efb1e95127bde2574480a3971ff2f57e125a))
- *(repo)* Add repository management operations (add, update, remove) - ([fc76b6f](https://github.com/pkgforge/soar/commit/fc76b6f9b97d3ae53b760d33fd1a2cf258eb165a))
- *(search)* Add fuzzy search and "did you mean?" suggestions - ([934b0ff](https://github.com/pkgforge/soar/commit/934b0ffe6f9014a833f9c9bbe1b41772298932c5))

### 🐛 Bug Fixes

- *(clippy)* Apply clippy suggestions - ([03b1d5a](https://github.com/pkgforge/soar/commit/03b1d5ab8d41a09289a2f246b2986d18a49dd64b))
- *(update)* Resolve placeholders in package URLs - ([8a67312](https://github.com/pkgforge/soar/commit/8a67312c1178fea5c58cf35572313bc89c515cf0))

### ⚡ Performance

- *(dl,core)* Fix mutex contention in parallel downloads and database - ([084979d](https://github.com/pkgforge/soar/commit/084979d848174c23fde6b59669f75e58adbc36f3))

## [0.12.0](https://github.com/pkgforge/soar/compare/v0.11.0...v0.12.0) - 2026-02-24

### ⛰️  Features

- *(cli)* Add subcommand to convert json to sqlite db - ([16fdeca](https://github.com/pkgforge/soar/commit/16fdecae0898c1e15c5d0ca1ea67c5b414ef7c76))
- *(crates)* Add soar-events for frontend-agnostic event reporting ([#156](https://github.com/pkgforge/soar/pull/156)) - ([ea2e72b](https://github.com/pkgforge/soar/commit/ea2e72ba8f56674f16105e22bcc99b6ca6a9d62e))
- *(crates)* Add soar-operations for frontend-agnostic operations ([#157](https://github.com/pkgforge/soar/pull/157)) - ([932b1e5](https://github.com/pkgforge/soar/commit/932b1e55d6eb3e878115ae9c3ad9cd97ea1f4ebc))
- *(lock)* Add locking for concurrent process safety ([#154](https://github.com/pkgforge/soar/pull/154)) - ([e3bef6a](https://github.com/pkgforge/soar/commit/e3bef6a09435e83a524b719f7b9f3e0d133c6b64))
- *(provides)* Add @ prefix to symlink packages directly to bin - ([cc8458a](https://github.com/pkgforge/soar/commit/cc8458ab722f4287315fee7a457be0191c10a19d))

### 🐛 Bug Fixes

- *(clippy)* Apply clippy suggestions - ([7b85532](https://github.com/pkgforge/soar/commit/7b85532d78baa32ee9541a2d764242656a8c07ba))
- *(config)* Respect repository enabled flag - ([efb6b31](https://github.com/pkgforge/soar/commit/efb6b3108e6e690d2caa32bdb3d0bfdf93cc59d5))
- *(desktop)* Preserve flags/args in Exec/TryExec - ([465422d](https://github.com/pkgforge/soar/commit/465422ddef77b1d7d69015cb1bcfa5643d86845f))
- *(health)* Use absolute path for health check - ([f88bf7e](https://github.com/pkgforge/soar/commit/f88bf7e782f1eeedad3f96c109daef2862cb16da))
- *(provides)* Remove provides filter and add bin_symlink_names helper - ([5ed1951](https://github.com/pkgforge/soar/commit/5ed1951c71c47e12098e6485c607fd5c315fb5a4))
- *(substitute)* Normalize package version - ([c66c4c2](https://github.com/pkgforge/soar/commit/c66c4c23ff9f68c7926c3ffb81ac18553f9ce604))
- *(sync)* Properly respect sync_interval for repository updates - ([84a653c](https://github.com/pkgforge/soar/commit/84a653cbad7b84373301e44974a388fec8db9028))

### 🚜 Refactor

- *(cli)* Use operations from shared crate ([#158](https://github.com/pkgforge/soar/pull/158)) - ([2a2f1be](https://github.com/pkgforge/soar/commit/2a2f1be5db831de95c2d99e114d02c80870f2165))
- *(db)* Add pkg_family, drop recurse_provides - ([1d97b6d](https://github.com/pkgforge/soar/commit/1d97b6d0f9dc230a306fee936dc6571a0a658be3))
- *(download)* Remove proxy api - ([1d3e0ac](https://github.com/pkgforge/soar/commit/1d3e0acc8346834009711cb9f1ad4fbd3454849e))
- *(pubkey)* Use inline key string instead of fetching from URL - ([f2f3e5c](https://github.com/pkgforge/soar/commit/f2f3e5c1190fd79d18732ea2efb4b668d8130f03))
- *(repositories)* Add soarpkgs, drop bincache and pkgcache - ([d07d602](https://github.com/pkgforge/soar/commit/d07d602dc9e972944b7516ac798036e5ddcc689f))
- *(system)* Add per-context system mode support - ([10544ac](https://github.com/pkgforge/soar/commit/10544ac8a2bd896152448f79650c6d98db0d960a))

### 📚 Documentation

- *(readme)* Update readme - ([4fc58a7](https://github.com/pkgforge/soar/commit/4fc58a774b4c968db8f4d69f7f809378573b4145))

### ⚙️ Miscellaneous Tasks

- *(manifest)* Remove deprecated authors field - ([0bf1231](https://github.com/pkgforge/soar/commit/0bf123139798f2efb1674c8a14eaaf4f4640dc2a))

## [0.11.0](https://github.com/pkgforge/soar/compare/v0.10.3...v0.11.0) - 2026-02-04

### ⛰️  Features

- *(config)* Allow setting path for desktop files - ([50c0335](https://github.com/pkgforge/soar/commit/50c033592d5611f4a982c20c45a0242b4826e93d))
- *(nest)* [**breaking**] Remove nest functionality - ([dc21853](https://github.com/pkgforge/soar/commit/dc21853a2506d93d5ade9e2c4015c3a12b24c199))
- *(self)* Add release notes display and improve update UX - ([e63648c](https://github.com/pkgforge/soar/commit/e63648c0ded70e694a89ab16a65c10649692adf7))

### 🐛 Bug Fixes

- *(config)* Fix default repositories detection - ([22c121e](https://github.com/pkgforge/soar/commit/22c121ed2f134274a1edca9a174a4efa076b91c9))

### 🚜 Refactor

- *(config)* Remove --external flag - ([3b53b8b](https://github.com/pkgforge/soar/commit/3b53b8bd91e322df21f7e4466f7d7640330fb613))

## [0.10.3](https://github.com/pkgforge/soar/compare/v0.10.2...v0.10.3) - 2026-01-24

### ⛰️  Features

- *(config)* Make link_as optional and add glob support in binary maps - ([c3945ee](https://github.com/pkgforge/soar/commit/c3945ee556b00713d9f71eb5119a7580d19d6ce1))
- *(config)* Add placeholder support and remove update field - ([824d060](https://github.com/pkgforge/soar/commit/824d0600b342ad5c921fffb3677102377f74ec47))
- *(platforms)* Allow fallback token env for github/gitlab - ([ca94243](https://github.com/pkgforge/soar/commit/ca942433caf6a37f2816d2da87891b0bb1f6a593))

### 🐛 Bug Fixes

- *(dl)* Handle ureq StatusCode in fallback logic - ([27f5738](https://github.com/pkgforge/soar/commit/27f5738e78f5eb9e83eda9dc99879c2ae2381087))
- *(test)* Fix failing doctest - ([54e9107](https://github.com/pkgforge/soar/commit/54e91075754d78b0b7bd218eec4c680176af9b69))

## [0.10.2](https://github.com/pkgforge/soar/compare/v0.10.1...v0.10.2) - 2026-01-17

### 🐛 Bug Fixes

- *(system)* [**breaking**] Change system install path to /opt/soar - ([e694e30](https://github.com/pkgforge/soar/commit/e694e305958fb5def3c5e06946e4e8fa4c625b1a))

## [0.10.1](https://github.com/pkgforge/soar/compare/v0.10.0...v0.10.1) - 2026-01-17

### 🐛 Bug Fixes

- *(system)* Fix sudo escalation - ([91f9715](https://github.com/pkgforge/soar/commit/91f97159132c82b2433cb83e9df967d640e865bb))

## [0.10.0](https://github.com/pkgforge/soar/compare/v0.9.1...v0.10.0) - 2026-01-17

### ⛰️  Features

- *(apply)* Allow applying ghcr packages - ([06e2b73](https://github.com/pkgforge/soar/commit/06e2b73fce7f4189527b8868bb9adfe14d0600cc))
- *(cli)* Add system-wide package management ([#141](https://github.com/pkgforge/soar/pull/141)) - ([f8d4f1c](https://github.com/pkgforge/soar/commit/f8d4f1c4e0e230427cd037355ba4a23da5b28a6b))
- *(install)* Add entrypoint option and executable discovery fallbacks - ([b77cffd](https://github.com/pkgforge/soar/commit/b77cffdd6cbdfd66518c1613313d53e1c102a7a2))
- *(packages)* Add hooks, build commands, and sandbox support ([#140](https://github.com/pkgforge/soar/pull/140)) - ([a776d61](https://github.com/pkgforge/soar/commit/a776d61c7e7f57567a05b18c1baf683c96f08dff))
- *(packages)* Add github/gitlab as first-class package sources ([#142](https://github.com/pkgforge/soar/pull/142)) - ([2fc3c3b](https://github.com/pkgforge/soar/commit/2fc3c3b4f8e08dd9eac828dbf4f77128f186c91f))
- *(packages)* Add snapshot version support with URL placeholders - ([099f96c](https://github.com/pkgforge/soar/commit/099f96c2dea4a559b47cad6da98dd0ee10633a02))
- *(sandbox)* Add landlock for sandboxing - ([32687c6](https://github.com/pkgforge/soar/commit/32687c67cce0f880d44d407376b5cb7b57b75f48))
- *(update)* Allow updating remote URL packages ([#137](https://github.com/pkgforge/soar/pull/137)) - ([af13bb6](https://github.com/pkgforge/soar/commit/af13bb637c8c4c4a89cfdac451e39b105e7ee378))

### 🐛 Bug Fixes

- *(clippy)* Apply clippy suggestions - ([1b45180](https://github.com/pkgforge/soar/commit/1b45180380790576d50f5c2430038efb0ca6d3a5))
- *(packages)* Skip version fetching when installed version matches ([#143](https://github.com/pkgforge/soar/pull/143)) - ([4325206](https://github.com/pkgforge/soar/commit/4325206829ddc161b9243782bedbb0b47a612c28))

### 🚜 Refactor

- *(db)* Drop with_pkg_id - ([fa99208](https://github.com/pkgforge/soar/commit/fa99208ec1132c720c0065c7ab3eb235db187d34))
- *(error)* Don't override error messages - ([e44342f](https://github.com/pkgforge/soar/commit/e44342f3c23b9cdbe23df2739bcf04bde4138025))
- *(query)* Update query field icons - ([695a427](https://github.com/pkgforge/soar/commit/695a427ef6a4874cb212cdceed192f94150c5548))

## [0.9.1](https://github.com/pkgforge/soar/compare/v0.9.0...v0.9.1) - 2025-12-28

### ⛰️  Features

- *(appimage)* Handle dwarfs appimage extraction - ([4781e9c](https://github.com/pkgforge/soar/commit/4781e9cb8d943cd8b1c4ad2723ef8b7f154f8476))

### 🐛 Bug Fixes

- *(apply)* Allow tracking versioning with URL packages ([#129](https://github.com/pkgforge/soar/pull/129)) - ([0b7deb6](https://github.com/pkgforge/soar/commit/0b7deb6733cbfe390cf7f3b5de670fc2010dc260))
- *(install)* Fix force reinstall cleanup and resume file corruption - ([c6150f7](https://github.com/pkgforge/soar/commit/c6150f72855249bd048194514dd3bdbca1beb21c))
- *(install)* Handle removed packages, always show selection with --show - ([2b72975](https://github.com/pkgforge/soar/commit/2b72975c3f1dfc10d1e991cae73c267a8d5580cb))
- *(install)* Use deterministic hash for package without checksum - ([7a7a060](https://github.com/pkgforge/soar/commit/7a7a06049c61ba38a52921c51cb90b57aee4b809))

## [0.9.0](https://github.com/pkgforge/soar/compare/v0.8.1...v0.9.0) - 2025-12-26

### ⛰️  Features

- *(crate)* Init soar-utils crate ([#92](https://github.com/pkgforge/soar/pull/92)) - ([26a9d92](https://github.com/pkgforge/soar/commit/26a9d92237d419946186bf084f8b45fad21cc4a1))
- *(crate)* Init soar-db crate ([#98](https://github.com/pkgforge/soar/pull/98)) - ([8f84b79](https://github.com/pkgforge/soar/commit/8f84b791c7dd2a429baf1e529da0315b33bdc799))
- *(crate)* Init soar-dl crate ([#102](https://github.com/pkgforge/soar/pull/102)) - ([8be00ab](https://github.com/pkgforge/soar/commit/8be00ab414accb3d03302b6bf85073919d73565d))
- *(crate)* Init soar-config crate ([#108](https://github.com/pkgforge/soar/pull/108)) - ([135af26](https://github.com/pkgforge/soar/commit/135af260d83f009d1edb42f28599ba097280874a))
- *(crate)* Init soar-registry crate ([#119](https://github.com/pkgforge/soar/pull/119)) - ([21070db](https://github.com/pkgforge/soar/commit/21070db1414c47c6cb391bb6261df07e007e77dd))
- *(crate)* Init soar-package crate ([#120](https://github.com/pkgforge/soar/pull/120)) - ([7915faf](https://github.com/pkgforge/soar/commit/7915faff8f12e35b6392324b9e4f1c697a760d2e))
- *(install)* Allow remote package install - ([e060033](https://github.com/pkgforge/soar/commit/e060033ed1da14a9370650c5eddce6fc1f771c8d))
- *(packages)* Add declarative installation - ([1e95aca](https://github.com/pkgforge/soar/commit/1e95acabf2e6940c4012d49eb5f09d918fdd1983))
- *(progress)* Allow disabling progress bar - ([29e04ff](https://github.com/pkgforge/soar/commit/29e04ff5c41cad2aa55140a5ea938c278debb69d))

### 🐛 Bug Fixes

- *(install)* Handle resume on package install - ([f92350f](https://github.com/pkgforge/soar/commit/f92350fb2f57dc84ee4df06881e17a9d59a28eee))
- *(update)* Resolve random package install on update - ([eaa0058](https://github.com/pkgforge/soar/commit/eaa0058548462f987e290e5f883927691ff9fb3c))

### 🚜 Refactor

- *(integration)* Integrate soar with modular crates ([#123](https://github.com/pkgforge/soar/pull/123)) - ([2d340e5](https://github.com/pkgforge/soar/commit/2d340e54ac79fd31087370712f4e189b3391bd16))
- *(log)* Add debug logs - ([cdbf808](https://github.com/pkgforge/soar/commit/cdbf8085f78d31518686b7be65772d70eb0108dc))
- *(log)* Add more debug logs - ([96f5ac9](https://github.com/pkgforge/soar/commit/96f5ac927f7eefdebead243841dc71efd9825c65))
- *(package)* Improve install/remove user experience - ([df8ad1c](https://github.com/pkgforge/soar/commit/df8ad1cd895b224c582d7d56583182594e0ae200))

### ⚡ Performance

- *(list)* Use minimal struct for listing packages - ([71570c7](https://github.com/pkgforge/soar/commit/71570c7c48f9225db7007e52860d4d55a9f41901))

### ⚙️ Miscellaneous Tasks

- *(ci)* Ignore libsqlite-sys from machete - ([ca0f988](https://github.com/pkgforge/soar/commit/ca0f988df9973df521e73f50fb5ef1745f2295ea))
- *(crate)* Downgrade crates to ready for publishing - ([3ef7b12](https://github.com/pkgforge/soar/commit/3ef7b12caced8ca5ffee427b2b881ea1154ae2a3))
- *(docs)* Fix readme - ([90d8abb](https://github.com/pkgforge/soar/commit/90d8abb9206a304be4c3d8cd5d11ae40584242d6))
- *(docs)* Update readme, bump msrv - ([5158af0](https://github.com/pkgforge/soar/commit/5158af067ecf3981585aad4f3097d675f65331d1))

## [0.8.1](https://github.com/pkgforge/soar/compare/v0.8.0...v0.8.1) - 2025-09-19

### 🐛 Bug Fixes

- *(sql)* Fix sql syntax - ([58b3a05](https://github.com/pkgforge/soar/commit/58b3a05460fa6ee29873736c278f6be2abd0dac8))

### ⚙️ Miscellaneous Tasks

- *(cli)* Remove bi-directional conflicts_with - ([ff0b62f](https://github.com/pkgforge/soar/commit/ff0b62fd4203bd49e61a7fb2f9a255b6b61a9d27))

## [0.8.0](https://github.com/pkgforge/soar/compare/v0.7.0...v0.8.0) - 2025-09-17

### ⛰️  Features

- *(portable_cache)* Add support for creating portable cache dir - ([09787c2](https://github.com/pkgforge/soar/commit/09787c24b0a4cd6dedc9647a74d8318b1bb8e7dc))

### 🐛 Bug Fixes

- *(nest)* Show error if no nest is removed - ([e157596](https://github.com/pkgforge/soar/commit/e157596bbebdfa0aa21e391d42ab844055011274))

### 🚜 Refactor

- *(cli)* [**breaking**] Reorder nest add args to <name> <url> - ([8c63b78](https://github.com/pkgforge/soar/commit/8c63b782cb35b6b905d98cde7b7d330fd7b4596f))

### 📚 Documentation

- *(readme)* Simplify readme - ([9b09e1f](https://github.com/pkgforge/soar/commit/9b09e1f92eba35edb4c97cd7f280de755ce78deb))

### ⚙️ Miscellaneous Tasks

- *(migrations)* Merge database migrations - ([53229ea](https://github.com/pkgforge/soar/commit/53229eac6a145b2f8b90c558d871c6412c5b379a))

## [0.7.0](https://github.com/pkgforge/soar/compare/v0.6.6...v0.7.0) - 2025-08-23

### ⛰️  Features

- *(nest)* Implement initial nest support - ([278a20c](https://github.com/pkgforge/soar/commit/278a20c95a7b56a28de809d1ff10cd0e50abf6d3))
- *(nest)* Add sync interval for nest, parallelize fetch nest metadata - ([ccffd4c](https://github.com/pkgforge/soar/commit/ccffd4cef92bd8185e0b9d314938f909895bfda7))

### 🐛 Bug Fixes

- *(update)* Fix package fetch query on update - ([3757750](https://github.com/pkgforge/soar/commit/3757750aee8f3980f43e8d807e84c819f7c8ec8f))

## [0.6.6](https://github.com/pkgforge/soar/compare/v0.6.5...v0.6.6) - 2025-08-17

### ⛰️  Features

- *(cli)* Make --yes also apply to file overwrites - ([082e37e](https://github.com/pkgforge/soar/commit/082e37e13c9a3a999113200793755d65141e5ac1))
- *(install)* Allow skipping checksum verification - ([c3d0f72](https://github.com/pkgforge/soar/commit/c3d0f7277c7693b83ca83661af1db6c5cc55ceda))

### 🐛 Bug Fixes

- *(install)* Correctly handle partial or broken installations - ([9280467](https://github.com/pkgforge/soar/commit/92804674fc616676990e6d0f83d4f19f3cad60b2))
- *(portable)* Improve portable directory handling - ([dd88b3b](https://github.com/pkgforge/soar/commit/dd88b3bb02c71722297aab550b2f13cd6a41dfdc))

### 🚜 Refactor

- *(self)* Make self feature optional - ([2c2016d](https://github.com/pkgforge/soar/commit/2c2016d000a26be07cdb9715228f4ae052b9e1be))

## [0.6.5](https://github.com/pkgforge/soar/compare/v0.6.4...v0.6.5) - 2025-07-12

### 🐛 Bug Fixes

- *(checksum)* Handle checksum verification for direct downloads - ([db48108](https://github.com/pkgforge/soar/commit/db481080c7ac1d8f8542b4c2ca5a3559f97203c0))
- *(clippy)* Apply clippy suggestions - ([18e4a51](https://github.com/pkgforge/soar/commit/18e4a51cf50481d674d9480c36a97451007a9215))

### 🚜 Refactor

- *(search)* Sort search results by name - ([6672d91](https://github.com/pkgforge/soar/commit/6672d914ff982dc59c41a3b33703f2365d361581))

## [0.6.4](https://github.com/pkgforge/soar/compare/v0.6.3...v0.6.4) - 2025-06-26

### ⛰️  Features

- *(repositories)* Enable repositories based on platform - ([b865447](https://github.com/pkgforge/soar/commit/b865447667f7ed536a7a6b39f05ba5233a9f08f0))
- *(repositories)* Add new repositories - ([a6e0a7d](https://github.com/pkgforge/soar/commit/a6e0a7d59b06be31202ff185101e4da91b9a7739))

### 🚜 Refactor

- *(repositories)* Make repositories list maintainable and flexible - ([a3752ec](https://github.com/pkgforge/soar/commit/a3752ece95933eca7d7f95945f5c7127613dc992))

### 📚 Documentation

- *(readme)* Add refs on hosts, redistribution & sponsors ([#67](https://github.com/pkgforge/soar/pull/67)) - ([50b2011](https://github.com/pkgforge/soar/commit/50b2011c0b58f18fd82f966132d829800127ce71))

### ⚙️ Miscellaneous Tasks

- Add CI attestations, cross-rs, and improve install script ([#75](https://github.com/pkgforge/soar/pull/75)) - ([8fae192](https://github.com/pkgforge/soar/commit/8fae19287124b9f1c25c8971919aa7d2ea9d7132))

## [0.6.3](https://github.com/pkgforge/soar/compare/v0.6.2...v0.6.3) - 2025-06-12

### ⛰️  Features

- *(install)* Support soar_syms directory - ([cb71c1d](https://github.com/pkgforge/soar/commit/cb71c1d55c3be9cf44d38176aa4ef75f203aced6))
- *(repository)* Handle recurse provides - ([10878a7](https://github.com/pkgforge/soar/commit/10878a786a22897864dafdfcab82e4f46732e7f7))

### 🐛 Bug Fixes

- *(install)* Don't check if the file inside SOAR_SYMS dir is ELF - ([cf020c8](https://github.com/pkgforge/soar/commit/cf020c83da17e4a227d1eff446d4dfde92421da2))
- *(install)* Handle alias provide strategy - ([319940c](https://github.com/pkgforge/soar/commit/319940c251b6c00d9de6b6e0f50b94f6de7f08f9))
- *(metadata)* Filter non-existing repos and prevent empty db creation - ([3353ab5](https://github.com/pkgforge/soar/commit/3353ab55699251aea8f8541a690ce417087c8e3e))

## [0.6.2](https://github.com/pkgforge/soar/compare/v0.6.1...v0.6.2) - 2025-06-03

### 🚜 Refactor

- *(checksum)* Save checksum from metadata as is for installed package - ([55b1f34](https://github.com/pkgforge/soar/commit/55b1f34911543743f52d92fd5618d1e47134896c))

### ⚙️ Miscellaneous Tasks

- *(dep)* Update soar-dl to fix install issues - ([0a591ef](https://github.com/pkgforge/soar/commit/0a591ef29a834d22e8a064ffcb3b9be850da4e4b))

## [0.6.1](https://github.com/pkgforge/soar/compare/v0.6.0...v0.6.1) - 2025-06-02

### 🐛 Bug Fixes

- *(database)* Update package insert statement - ([7c3ab9d](https://github.com/pkgforge/soar/commit/7c3ab9dec424dd69ba419809adb5cdc49831c464))

## [0.6.0](https://github.com/pkgforge/soar/compare/v0.5.15...v0.6.0) - 2025-06-01

### ⛰️  Features

- *(config)* Allow env vars, add comments on default config - ([6799a70](https://github.com/pkgforge/soar/commit/6799a70ef7f83c3b7434776089716ecd8bda7183))
- *(config)* Add global overrides for repo config - ([9f15193](https://github.com/pkgforge/soar/commit/9f151931da874b8edd6e6c1eb2df1af2849e5f25))
- *(config)* Allow stealth mode (skip reading config file) - ([6ee0954](https://github.com/pkgforge/soar/commit/6ee0954a2dc8a62fd6121323e3a8a52f387560c6))
- *(config)* Allow selectively enabling repos for default config - ([6acab85](https://github.com/pkgforge/soar/commit/6acab852eb04f7c37584f80f475bf773d2241d74))
- *(package)* Add support for extracting archives - ([cc139cb](https://github.com/pkgforge/soar/commit/cc139cb64b35fe74f624c4b2bbf7faf99f8ed71d))
- *(package)* Symlink all binaries in install dir if no provides - ([8defec2](https://github.com/pkgforge/soar/commit/8defec279d33e78fb8b2a772a94b14b500e0a4e5))
- *(package)* Support portable share dir - ([57bd08d](https://github.com/pkgforge/soar/commit/57bd08d7b0cd8e1878f76853a4d29eda6209e269))
- *(request)* Add ability to set custom proxy, header and user-agent - ([4d403b8](https://github.com/pkgforge/soar/commit/4d403b8b9db2582a8c43690d31deaa248a6e3355))
- *(runimage)* Support portable dir for runimages - ([a084b19](https://github.com/pkgforge/soar/commit/a084b1931dac8fd5fe0ba86ff3af97c70d653a20))

### 🐛 Bug Fixes

- *(package)* Apply sig variant patterns automatically - ([25ee70e](https://github.com/pkgforge/soar/commit/25ee70e93bc497e4e2a4b665969af963f79515a9))
- *(package)* Handle provide without target - ([6ff23b7](https://github.com/pkgforge/soar/commit/6ff23b76c36ef40091d0be5b7a46d19834ddf662))
- *(package)* Handle provides condition to keep both - ([f46e90e](https://github.com/pkgforge/soar/commit/f46e90e0604b48fccf5d26c1a2ff1ce7800a662c))
- *(query)* Include all columns in default database query - ([be82784](https://github.com/pkgforge/soar/commit/be82784e473831820a044c7bbc0fd68a229f3862))
- *(run)* Support full package syntax - ([f2a9b19](https://github.com/pkgforge/soar/commit/f2a9b19d7ac23d8a8e43688f90ed024afe72d08f))
- *(signature)* Skip signature verification if original file doesn't exist - ([cf0da95](https://github.com/pkgforge/soar/commit/cf0da95961dbd5ab263ba66d0a2b2334ea3f1abf))
- *(update)* Prevent updating partially installed packages - ([b4b718d](https://github.com/pkgforge/soar/commit/b4b718d30acd1b29a2d8c962eaaf7a3d73bfb7bf))

### 🚜 Refactor

- *(metadata)* Update metadata database fields - ([0d8dc7f](https://github.com/pkgforge/soar/commit/0d8dc7f3b703ba815290e5228e0c2403f3f483b1))

### 📚 Documentation

- *(readme)* Refactor readme & install script ([#49](https://github.com/pkgforge/soar/pull/49)) - ([63594c3](https://github.com/pkgforge/soar/commit/63594c37f93fa402e4ab899178c5c1fd34d88352))

## [0.5.15](https://github.com/pkgforge/soar/compare/v0.5.14...v0.5.15) - 2025-05-04

### ⛰️  Features

- *(ask)* Support ask flag for install/update - ([228cb76](https://github.com/pkgforge/soar/commit/228cb7630553a5e5340d937ba7960127c39f0a92))
- *(info)* Add count flag to show unique installed package count only - ([e4fcf89](https://github.com/pkgforge/soar/commit/e4fcf895d5797045224276a34bc1caa3b7a08522))

### 🐛 Bug Fixes

- *(config)* Reload config after setting custom config path - ([18128ba](https://github.com/pkgforge/soar/commit/18128bab86214b151aa5057363a0c27c4b39b726))
- *(provides)* Only allow provides with link to pkg_name - ([2be5dee](https://github.com/pkgforge/soar/commit/2be5dee941ef425d33327b9e2170d2a6c84ccf1b))

### 🚜 Refactor

- *(list)* Improve package list output - ([1118025](https://github.com/pkgforge/soar/commit/111802552c9bc7608d2cd1bf126954163fdfac03))
- *(stable)* Remove use of unstable features - ([4084db5](https://github.com/pkgforge/soar/commit/4084db5041d788c1c6cf319b4a77cd5ede256699))

## [0.5.14](https://github.com/pkgforge/soar/compare/v0.5.13...v0.5.14) - 2025-03-23

### ⛰️  Features

- *(install)* Show installed path and symlinks - ([ab22401](https://github.com/pkgforge/soar/commit/ab22401832b9855ca8edbfb3b1df38636d2bb380))

### 🐛 Bug Fixes

- *(clean)* Remove package entirely on clean broken package - ([03d67be](https://github.com/pkgforge/soar/commit/03d67be974c9bade1bad6ec3a5f124d31473eb7f))
- *(clippy)* Apply clippy suggestions - ([0be9c71](https://github.com/pkgforge/soar/commit/0be9c71c4e3c9917ea35c92bc02a2a1b4a98cf33))
- *(fs)* Remove filtering from process_dir, delegate to caller - ([e60139b](https://github.com/pkgforge/soar/commit/e60139bc5dafbcfd485df102d1feda57faae4393))
- *(integration)* Fix check for no desktop integration note - ([1344248](https://github.com/pkgforge/soar/commit/1344248942d87dae379fcac84de631978d29f95b))

## [0.5.13](https://github.com/pkgforge/soar/compare/v0.5.12...v0.5.13) - 2025-03-10

### ⛰️  Features

- *(health)* Check if bin is in PATH - ([2c06017](https://github.com/pkgforge/soar/commit/2c06017a11e409b9207d55d86292e984ab105715))
- *(install)* Add partial support for excluding files on install - ([f496bf5](https://github.com/pkgforge/soar/commit/f496bf5f67dc9c71fab1c61d53e33f8047cab862))
- *(package)* Handle replaced pkg_id - ([61a47fb](https://github.com/pkgforge/soar/commit/61a47fb0aa52e47719c845e21d94e524fa26466e))
- *(package)* Handle multiple desktop/icon integration - ([c5b6e4a](https://github.com/pkgforge/soar/commit/c5b6e4aeb8235372b77281b532dfdee7c3b73e79))
- *(package)* Track excluded package installation files - ([a7ca6c0](https://github.com/pkgforge/soar/commit/a7ca6c01301784cf6f06c3a31b6bf47f174f39df))

## [0.5.12](https://github.com/pkgforge/soar/compare/v0.5.11...v0.5.12) - 2025-03-02

### 🐛 Bug Fixes

- *(args)* Make top level flags global - ([2b6d14b](https://github.com/pkgforge/soar/commit/2b6d14b5b0a90342920c15f5e3d638a4319457f7))
- *(self_update)* Fix channel switch - ([aff38ec](https://github.com/pkgforge/soar/commit/aff38ec43d6448fc87e9f1e261c551ff7b60270a))

### 📚 Documentation

- *(readme)* Update readme ([#27](https://github.com/pkgforge/soar/pull/27)) - ([8ee5c74](https://github.com/pkgforge/soar/commit/8ee5c74828a9c060894a8c6f5bb69e2a786ce353))

## [0.5.11](https://github.com/pkgforge/soar/compare/v0.5.10...v0.5.11) - 2025-03-01

### 🐛 Bug Fixes

- *(self_update)* Use semver version comparison - ([96af984](https://github.com/pkgforge/soar/commit/96af984560e9924f63a75f0c65d2b4868c03afd5))

## [0.5.10](https://github.com/pkgforge/soar/compare/v0.5.9...v0.5.10) - 2025-03-01

### ⛰️  Features

- *(health)* Add basic health functionality - ([b5ba25b](https://github.com/pkgforge/soar/commit/b5ba25b090daf36023ff752bd06a4592a445030a))

### 🐛 Bug Fixes

- *(config)* Handle bin and repositories path - ([e7537de](https://github.com/pkgforge/soar/commit/e7537de771d9540ea0838b873d2f903ca4055c05))
- *(metadata)* Prevent crash on metadata fetch failure - ([42cf13f](https://github.com/pkgforge/soar/commit/42cf13f8375895121bb8d295a8d8a1fb0b568b28))

### Contributors

* @QaidVoid

## [0.5.9](https://github.com/pkgforge/soar/compare/v0.5.8..v0.5.9) - 2025-02-26

### 🐛 Bug Fixes

- *(deps)* Update soar-dl to resolve append bug - ([65d56ce](https://github.com/pkgforge/soar/commit/65d56ceee940d905df346c4e8e1c9dd079af0a95))
- *(exe)* Fix self executable path - ([2918a57](https://github.com/pkgforge/soar/commit/2918a576ba72401e3d698f3ed683a32f0e83eb58))
- *(run)* Make soar flags passable after package name - ([c35e7d0](https://github.com/pkgforge/soar/commit/c35e7d0fecc6a0de87ba6c5abb4e258c8241f81e))

### ⚙️ Miscellaneous Tasks

- *(script)* Improve install script (#24) - ([d83eb6e](https://github.com/pkgforge/soar/commit/d83eb6eb0e472ebb2d9e38b0a29e88c72192e0d9))


## [0.5.8](https://github.com/pkgforge/soar/compare/v0.5.7..v0.5.8) - 2025-02-25

### 🐛 Bug Fixes

- *(integration)* Create parent dir if doesn't exist - ([c450fae](https://github.com/pkgforge/soar/commit/c450fae16496b3edb5f59708de947959b866b12a))
- *(yes)* Handle auto-select first package in download - ([89aaa73](https://github.com/pkgforge/soar/commit/89aaa73c536d4ab33325973ce67e870f2986dd26))

### 🚜 Refactor

- *(cleanup)* Improve cleanup - ([83b2813](https://github.com/pkgforge/soar/commit/83b2813aad4291589498cf2016b4bbc4dd517838))
- *(error)* Improve I/O error messages - ([ca7b971](https://github.com/pkgforge/soar/commit/ca7b97147ee478243712926db561038abda6f5a2))

### ⚡ Performance

- *(run)* Improve run performance for cached binary - ([b4178b3](https://github.com/pkgforge/soar/commit/b4178b3d5c5327518cd854e1b69e9288e63b6fa5))


## [0.5.7](https://github.com/pkgforge/soar/compare/v0.5.6..v0.5.7) - 2025-02-17

### ⛰️  Features

- *(download)* Try downloading package if url is invalid - ([6bd2a34](https://github.com/pkgforge/soar/commit/6bd2a34123b0e7c41c8923e44ffd9ae205013438))

### 🐛 Bug Fixes

- *(config)* Print default config if config file doesn't exist - ([3ba2a63](https://github.com/pkgforge/soar/commit/3ba2a63e2e67db511ba57340b73a328615148db1))
- *(metadata)* Fix metadata sync interval handling - ([c2de6a7](https://github.com/pkgforge/soar/commit/c2de6a78d83cbbeaf9b8eec69daef6a6a5fbf0ea))
- *(query)* Handle full package query - ([bb944c0](https://github.com/pkgforge/soar/commit/bb944c0eef586c64e817370545522c63b59e9498))


## [0.5.6](https://github.com/pkgforge/soar/compare/v0.5.5..v0.5.6) - 2025-02-15

### ⛰️  Features

- *(signature)* Add minisign signature verification - ([afe39a6](https://github.com/pkgforge/soar/commit/afe39a6f59373a6be985806062bde2294a35ab3f))
- *(sync)* Add option to set sync interval for each repository - ([06c7b64](https://github.com/pkgforge/soar/commit/06c7b646d1a5044f33b9c5019db9cdb53f4bb640))
- *(wrappe)* Add wrappe desktop integration support - ([a8d362f](https://github.com/pkgforge/soar/commit/a8d362f5e30e3e43da178e89480ff6f7b83f9a79))

### 🐛 Bug Fixes

- *(env)* Use info instead of warn for `env` command output note - ([0cb5874](https://github.com/pkgforge/soar/commit/0cb5874651621b961fefa485f3319e52f41235c8))
- *(run)* Use ghcr_blob to pull the binary - ([322cc01](https://github.com/pkgforge/soar/commit/322cc01d62b2fc18ce107cf001c8ebce845107b1))
- *(size)* Calculate directory size for installed packages info - ([0698f0f](https://github.com/pkgforge/soar/commit/0698f0f741fbd7583f1e6aff62b99ad6a9b99723))


## [0.5.5](https://github.com/pkgforge/soar/compare/v0.5.4..v0.5.5) - 2025-02-11

### ⛰️  Features

- *(config)* Add subcommand to print or edit config - ([e2e6687](https://github.com/pkgforge/soar/commit/e2e668737fcdc9f00d1a622a1803f8f218403499))
- *(config)* Add ability to use custom config path and set custom root for default config - ([04d2e9b](https://github.com/pkgforge/soar/commit/04d2e9ba40d8e76e1ed789b69d51e1bb2031f698))

### 🐛 Bug Fixes

- *(install)* Improve force install - ([17fcb2e](https://github.com/pkgforge/soar/commit/17fcb2e9463528c6121f8d46f4b1b1f434059bf2))
- *(metadata)* Handle etag updates correctly - ([d5787a7](https://github.com/pkgforge/soar/commit/d5787a7bde93c4922bfd192be38357dbd7398260))

### ⚡ Performance

- *(list)* Optimise package search and list - ([81576e8](https://github.com/pkgforge/soar/commit/81576e8c5664228999373b71f66e88249d0e97f3))


## [0.5.4](https://github.com/pkgforge/soar/compare/v0.5.3..v0.5.4) - 2025-02-11

### ⛰️  Features

- *(inspect)* Read logs and build script from existing install - ([5ee8912](https://github.com/pkgforge/soar/commit/5ee89120ee31526a59e7294289d2ac34d0036963))
- *(install)* Track portable dirs - ([6daca67](https://github.com/pkgforge/soar/commit/6daca67d37d4447149131542b67df338b10c52b7))
- *(install)* Add flag to suppress install notes - ([8b4ae6f](https://github.com/pkgforge/soar/commit/8b4ae6fed85acd656abeec73710df86562c93b6b))
- *(repos)* Allow setting up external repos - ([6ef67bf](https://github.com/pkgforge/soar/commit/6ef67bf3a3272e895f7b07f6f5082f3d6db6ead7))

### 🐛 Bug Fixes

- *(download)* Retry on GHCR rate limit - ([393df6a](https://github.com/pkgforge/soar/commit/393df6a43d8e41447474645fd696eb70234f272d))
- *(repos)* Use platform specific external repos - ([cc017b5](https://github.com/pkgforge/soar/commit/cc017b58ec8e5b151773e064198d8857dde7aa2d))

### 🚜 Refactor

- *(error)* Improve config errors - ([c8f39ab](https://github.com/pkgforge/soar/commit/c8f39ab28e5a82d7c16235a2dc3d0a35ed43664b))
- *(install)* Show package notes after installation - ([55b5526](https://github.com/pkgforge/soar/commit/55b55269491c87847e79ebf64ea40f1959e4b186))
- *(type)* Loosen up package types - ([41acaea](https://github.com/pkgforge/soar/commit/41acaea42e1950b3ed67e593023f65743d23329e))

### ⚙️ Miscellaneous Tasks

- *(workflow)* Update github workflows - ([baffeff](https://github.com/pkgforge/soar/commit/baffeff5ab1c8360b0d54f4cfbdaf80dfa910a4e))


## [0.5.3](https://github.com/pkgforge/soar/compare/v0.5.2..v0.5.3) - 2025-02-04

### ⛰️  Features

- *(metadata)* Add support for zstd compressed sqlite database - ([1cae955](https://github.com/pkgforge/soar/commit/1cae9551e49d4e3819e1f7c9c15edd059155711d))
- *(self)* Allow switching soar release channels - ([25acb9c](https://github.com/pkgforge/soar/commit/25acb9cb83919ca75c2d20157c1b884fb9bd4114))

### 🐛 Bug Fixes

- *(install)* Use ghcr size, switch to official ghcr API - ([58b812c](https://github.com/pkgforge/soar/commit/58b812ca2611c9771b219b8ac716e64ae49f0141))
- *(nightly)* Fix nightly version - ([9f7bd79](https://github.com/pkgforge/soar/commit/9f7bd79551bdbcc31902d0e5d1aab78db1984cd9))

### ⚡ Performance

- *(metadata)* Parallelize metadata fetch, use gzip on request - ([3863707](https://github.com/pkgforge/soar/commit/3863707a33d00cd066fa6ad3e071d55c384c6476))

### ⚙️ Miscellaneous Tasks

- *(config)* Update default repository URLs to use sdb.zstd format - ([b76127e](https://github.com/pkgforge/soar/commit/b76127e3997623f6508237f4532750c005113c8f))


## [0.5.2](https://github.com/pkgforge/soar/compare/v0.5.1..v0.5.2) - 2025-01-30

### 🐛 Bug Fixes

- *(icon)* Fix desktop icon integration - ([7d09ff4](https://github.com/pkgforge/soar/commit/7d09ff43d35daa7173787a0a06ec378bb3b44d40))
- *(integration)* Skip desktop integration for static/dynamic package - ([0d10c12](https://github.com/pkgforge/soar/commit/0d10c12819863bbd541cb6aa974876514e71dbeb))
- *(remove)* Ignore error if package path is already removed - ([58cb283](https://github.com/pkgforge/soar/commit/58cb283109854f0fafe6515cf256521fac49da2a))
- *(self_update)* Fix version check - ([86d02cc](https://github.com/pkgforge/soar/commit/86d02ccf1e8f89ae4c3c2073a859c9d7d28809ef))

### ⚡ Performance

- *(remove)* Don't load metadata databases on package removal - ([229e265](https://github.com/pkgforge/soar/commit/229e2654322f7a7d01945935b2df3a50f156ef27))
- *(state)* Lazy load databases - ([823dea4](https://github.com/pkgforge/soar/commit/823dea48287eb367172ce1cfc3462d6ae63eee25))

### ⚙️ Miscellaneous Tasks

- *(script)* Update install script - ([126e5d4](https://github.com/pkgforge/soar/commit/126e5d4c094671ac6421fa8271e8b50d086c023d))


## [0.5.1](https://github.com/pkgforge/soar/compare/v0.5.0..v0.5.1) - 2025-01-27

### 🐛 Bug Fixes

- *(update)* Handle multi-profile update - ([569347f](https://github.com/pkgforge/soar/commit/569347f2ee7ad137917428ec9454c81f43c7708c))

### ⚙️ Miscellaneous Tasks

- *(cargo)* Update cargo manifest - ([ad18d0c](https://github.com/pkgforge/soar/commit/ad18d0c6d3a3089815ed050844a76265e4900aa2))


## [0.5.0](https://github.com/pkgforge/soar/compare/v0.4.8..v0.5.0) - 2025-01-27

### ⛰️  Features

- *(color)* Add no-color support - ([0d66b76](https://github.com/pkgforge/soar/commit/0d66b7688f6c886a520ec5ebf2cdc121a29fa646))
- *(ghcr)* Use ghcr as default download source for package - ([671fa9b](https://github.com/pkgforge/soar/commit/671fa9b2b87ccefac6618591c00d6782dfe88469))
- *(install)* Implement install with pkg_id - ([f8573a1](https://github.com/pkgforge/soar/commit/f8573a1689f74b08bb87caa32a937d7fb1fb5e1d))
- *(json_where)* Add json array condition support - ([0b84535](https://github.com/pkgforge/soar/commit/0b8453514dbc8039cc402f779e04cdec895f949e))
- *(package)* Enhance pkg_id handling for install/update - ([63cf070](https://github.com/pkgforge/soar/commit/63cf0703a7af761fcb37a67ef3bc10d52c11ea71))
- *(profile)* Add profile support - ([45c6c97](https://github.com/pkgforge/soar/commit/45c6c97c50fb93992b3317b08a329817a4350acb))
- *(provides)* Add provides support - ([937a447](https://github.com/pkgforge/soar/commit/937a447dcde90e1c630c54866a405d7a9613331b))
- *(soar-db)* Initialize soar-db - ([be59788](https://github.com/pkgforge/soar/commit/be59788433eebf03ee56e19402391701eb3b84a1))
- *(use-package)* Implement use package and improve installation - ([723bf3b](https://github.com/pkgforge/soar/commit/723bf3b74156702bae2959ebcfcffaec73cbf05b))

### 🐛 Bug Fixes

- *(install)* Fix installation error handling - ([8b540d4](https://github.com/pkgforge/soar/commit/8b540d4faea4039ad6f357f7d638b3528c3e3a58))
- *(path)* Fix home path - ([b4d3a53](https://github.com/pkgforge/soar/commit/b4d3a53658089edfb26ced1199cf03f968c03d97))
- *(script)* Fix install script - ([115056f](https://github.com/pkgforge/soar/commit/115056ff251ee0e2c8e2f8cb859e97049a7e046b))
- *(struct)* Fix database and package struct to use new metadata - ([322af28](https://github.com/pkgforge/soar/commit/322af283e7a269191dc7921a23eefcd42d502276))
- *(update)* Fix package update functionality - ([c6bf461](https://github.com/pkgforge/soar/commit/c6bf461393365a94897d54f0eeffd7b50825258e))

### 🚜 Refactor

- *(db)* Use builder pattern for queries and map using column names - ([b2827f7](https://github.com/pkgforge/soar/commit/b2827f7ebf2e2eb0dd017ab59db57b2f50b0ad3d))
- *(db)* Simplify database migration - ([1975da5](https://github.com/pkgforge/soar/commit/1975da5b5f000ad4a7a9341915bce0aabe3e41c5))
- *(db)* Simplify database query builders - ([82b20b9](https://github.com/pkgforge/soar/commit/82b20b9dff81dba73171ac5df94a6d6b78fcc6d6))
- *(ghcr)* Use pkgforge ghcr api - ([f745fff](https://github.com/pkgforge/soar/commit/f745fff8f5e6e95067e7ede1ebe80593ef3ca3eb))
- *(project)* Rewrite and switch to sqlite - ([6c3d5f5](https://github.com/pkgforge/soar/commit/6c3d5f58b3b576505805242a938f378340023b4b))
- *(run)* Enhance run capability - ([58d49a1](https://github.com/pkgforge/soar/commit/58d49a113ea0fd98ecc3dc99c30b1dc5ab4f3e38))

### 📚 Documentation

- *(readme)* Update README (#13) - ([25a3947](https://github.com/pkgforge/soar/commit/25a3947124a192ec70350d98c34b0d2b2a2b4629))

### ⚡ Performance

- *(query)* Optimize packages list SQL query - ([826f343](https://github.com/pkgforge/soar/commit/826f3430b164e9b2f42ac25981f05af74a1e25ef))

### ⚙️ Miscellaneous Tasks

- *(readme)* Add gif, new doc links, community chat & more (#8) - ([cfe7341](https://github.com/pkgforge/soar/commit/cfe73416e2b4b4a349480d437e65bfd57a0e7724))
- *(workflow)* Employ @pkgforge-bot to auto respond to Issues & Discussions (#7) - ([8bda58b](https://github.com/pkgforge/soar/commit/8bda58b22758b6760a325357589951aa3ed57931))

## New Contributors ❤️

* @Azathothas made their first contribution in [#13](https://github.com/pkgforge/soar/pull/13)

## [0.4.8](https://github.com/pkgforge/soar/compare/v0.4.7..v0.4.8) - 2024-11-25

### ⛰️  Features

- *(builder)* Add initial support for build scripts - ([39acf1a](https://github.com/pkgforge/soar/commit/39acf1abaa5c801f98e671bc957ed85cc1e9ee28))
- *(download)* Add gitlab support - ([4a34c82](https://github.com/pkgforge/soar/commit/4a34c828cc2bc91ce8d11faae475df8bb8ec35d9))
- *(download)* Use pkgforge api to fetch github assets - ([9a20792](https://github.com/pkgforge/soar/commit/9a20792b697237957b60cb6b0f2a84eb76bfd191))
- *(download)* Support comma-separated keywords in filters - ([38a4eb1](https://github.com/pkgforge/soar/commit/38a4eb1d4a5fdf145896e3c1ed04b8e2e2707b08))
- *(github)* Accept GITHUB_TOKEN for github downloads - ([d6c2b57](https://github.com/pkgforge/soar/commit/d6c2b57bb2a51e180624ee2454d56023773888c4))
- *(self)* Add self update - ([e4ba2af](https://github.com/pkgforge/soar/commit/e4ba2af100db09f490412eb1b6ad7ffb1654d600))

### 🐛 Bug Fixes

- *(config)* Override config using env, make inner paths optional - ([58f5a17](https://github.com/pkgforge/soar/commit/58f5a1771fa222a22905d047538a050e17c12be9))
- *(download)* Fix github regex - ([cd6e048](https://github.com/pkgforge/soar/commit/cd6e0488cb5f31b21b1a7843d8027a7431a19da2))
- *(package)* Sort package selection order - ([7b6c490](https://github.com/pkgforge/soar/commit/7b6c490c37abf425b1b8408d131773777c2556d1))


## [0.4.7](https://github.com/pkgforge/soar/compare/v0.4.6..v0.4.7) - 2024-11-13

### 🐛 Bug Fixes

- *(download)* Fix github regex pattern and make filter case-insensitive - ([546cb62](https://github.com/pkgforge/soar/commit/546cb622d37285ec1ccc57eab6a40ac834ae9bab))
- *(flatimage)* Fix flatimage portable config symlink path - ([37075ec](https://github.com/pkgforge/soar/commit/37075ec3795de426c64b88abcd1854a52298cfe2))
- Read config, allow stdin anywhere, ignore invalid package - ([0a8d1bd](https://github.com/pkgforge/soar/commit/0a8d1bd6ec4c99762fd08c9f23117ea929844c78))


## [0.4.6](https://github.com/pkgforge/soar/compare/v0.4.5..v0.4.6) - 2024-11-12

### 🐛 Bug Fixes

- *(args)* Fix clap responses - ([af655eb](https://github.com/pkgforge/soar/commit/af655eb5e4cfb5214738c0989868d12d84eccc00))


## [0.4.5](https://github.com/pkgforge/soar/compare/v0.4.4..v0.4.5) - 2024-11-12

### ⛰️  Features

- *(cli)* Allow stdin input as args - ([5e1fcaf](https://github.com/pkgforge/soar/commit/5e1fcafe4134b948ec8e860332d448e75fa90d44))
- *(download)* Add ergonomic flags for github asset matching - ([e47083d](https://github.com/pkgforge/soar/commit/e47083d3fc87b39fe938d035748de89f89161c45))
- *(download)* Allow regex filter for github asset - ([85736a6](https://github.com/pkgforge/soar/commit/85736a6de8a8cb63aaa7197c5f1cdf8c880e1e5b))
- *(download)* Allow specifying tagname for github downloads - ([fcf5ba4](https://github.com/pkgforge/soar/commit/fcf5ba4328eb7e9ebaec72e43a6235fb6cbf3857))
- *(download)* Add support for downloading github release - ([9ca101d](https://github.com/pkgforge/soar/commit/9ca101d1a4e7105c0ac5da4ded625f032e12513c))

### 📚 Documentation

- *(readme)* Add autoplay videos - ([80cfceb](https://github.com/pkgforge/soar/commit/80cfceb122d519ab57b460386d51182e9884391c))

### ⚙️ Miscellaneous Tasks

- *(workflow)* Update release workflow - ([e0b9a58](https://github.com/pkgforge/soar/commit/e0b9a5886bcdafb27a2af0cae42f72ec6d5beda1))


## [0.4.4](https://github.com/pkgforge/soar/compare/v0.4.3..v0.4.4) - 2024-11-09

### ⛰️  Features

- *(env)* Add environment variables support - ([426c380](https://github.com/pkgforge/soar/commit/426c3803a35801f94e71851ed9ba5773b5c6ff2f))
- *(log)* Add tracing, verbosity, json output - ([424b0e3](https://github.com/pkgforge/soar/commit/424b0e35eb36a4ef3779bb4c69c054f4137130a4))

### 🐛 Bug Fixes

- *(log)* Write info to stdout - ([295d6f7](https://github.com/pkgforge/soar/commit/295d6f7801af0a7714bf7b7409c602586a6885b9))

### 🚜 Refactor

- *(install)* Use filename as binary name for local install - ([ff004ae](https://github.com/pkgforge/soar/commit/ff004aed99e972bc7f0812354c54d4498e413bc6))


## [0.4.3](https://github.com/pkgforge/soar/compare/v0.4.2..v0.4.3) - 2024-11-08

### 🐛 Bug Fixes

- *(install)* Fix package case handling & replacement - ([5af3cfc](https://github.com/pkgforge/soar/commit/5af3cfc43a63ee1201baebd24c628a5f5246cf4d))
- *(install)* Add constraints to local installs binary name - ([bfe004f](https://github.com/pkgforge/soar/commit/bfe004fdf7e8d6fc3fc1be27818ad9cc4a892978))

### 🚜 Refactor

- *(search)* Add description search and limit - ([4bbe1f3](https://github.com/pkgforge/soar/commit/4bbe1f397a157734218c2df8a9e88e3a4a1187ad))


## [0.4.2](https://github.com/pkgforge/soar/compare/v0.4.1..v0.4.2) - 2024-11-05

### ⛰️  Features

- *(install)* Implement local package install - ([457f117](https://github.com/pkgforge/soar/commit/457f117c69d2ad646c2c8780ab329d88d9fb755a))

### 🐛 Bug Fixes

- *(flatimage)* Handle flatimage portable config and non-existent desktop - ([33448e2](https://github.com/pkgforge/soar/commit/33448e2f2bfb21072b565d537f52d6c93e6a9b88))

### 🚜 Refactor

- *(config)* Move default soar dir, use without config file - ([ca7437b](https://github.com/pkgforge/soar/commit/ca7437b9f970677af8fb3d90d08082ea998faa7f))

### ⚙️ Miscellaneous Tasks

- *(icon)* Add logo - ([70c9fd1](https://github.com/pkgforge/soar/commit/70c9fd1345e0a8b1385bec8b3264f25100f09e90))
- *(workflow|cargo)* Auto-assign issues/PRs, update repo url - ([e17258e](https://github.com/pkgforge/soar/commit/e17258e603190e05f2e6ff1ad6ef76a73aff1b60))


## [0.4.1](https://github.com/pkgforge/soar/compare/v0.4.0..v0.4.1) - 2024-11-04

### 🐛 Bug Fixes

- *(sigpipe)* Terminate if pipe is broken - ([bc50076](https://github.com/pkgforge/soar/commit/bc50076f6cee0101a927f40757c74ed0067bf0ee))

### ⚙️ Miscellaneous Tasks

- *(cargo)* Update package name - ([381dd66](https://github.com/pkgforge/soar/commit/381dd66c80842debd78226e752ee474c5a2ae9d8))


## [0.4.0](https://github.com/pkgforge/soar/compare/v0.3.1..v0.4.0) - 2024-11-04

### ⛰️  Features

- *(download)* Add progressbar & output file path support - ([f7dcea8](https://github.com/pkgforge/soar/commit/f7dcea8ef6a19e3a8496c78d1ea9097846ecff28))
- *(download)* Fallback to download package if invalid URL - ([eccbb87](https://github.com/pkgforge/soar/commit/eccbb87e640af2477e3c55fe41c0e344f6b25da0))
- *(flatimage)* Integrate flatimage using remote files - ([e94d480](https://github.com/pkgforge/soar/commit/e94d48085fb2e64f61b09053d0c6578d2e7761cb))
- *(inspect)* Add inspect command to view build script - ([bcef36c](https://github.com/pkgforge/soar/commit/bcef36cbc0045230357ca37afb5c7480f4cab046))
- *(progress)* Re-implement installation progress bar - ([89ed804](https://github.com/pkgforge/soar/commit/89ed804e396944b4e53a8091c0024e261509add5))
- *(yes)* Skip prompts and select first value - ([286743e](https://github.com/pkgforge/soar/commit/286743e60c900a915fd6821ff47e13a66ceaf234))

### 🐛 Bug Fixes

- *(download)* Don't hold downloads in memory - ([baf33d9](https://github.com/pkgforge/soar/commit/baf33d997a8f2a75d965094aa129ad44348fc194))
- *(health)* Check fusermount3 and use fusermount as fallback - ([3cef007](https://github.com/pkgforge/soar/commit/3cef007d12351c2226f1006961795b7a6a4f4ed8))
- *(image)* Fix image rendering - ([b190bd0](https://github.com/pkgforge/soar/commit/b190bd0eaa09fd2357939fd0986e62d94fcfcb4a))
- *(package)* Fix multi-repo install handling - ([8654fbb](https://github.com/pkgforge/soar/commit/8654fbbc4c84c7f632f9e971732f60b960c01fd9))
- *(remove)* Improve package removal - ([3f0307a](https://github.com/pkgforge/soar/commit/3f0307aab929ed83e2f602cf33763162095cd343))
- *(update)* Fix update progressbar - ([948a42e](https://github.com/pkgforge/soar/commit/948a42eab471a6dde413636ba0b8c0933e7d47c0))

### 🚜 Refactor

- *(health)* Separate user namespaces and fuse issues - ([4b7fd4f](https://github.com/pkgforge/soar/commit/4b7fd4f9219ce93a8b7612b38f1d68cf38b5ee0d))
- *(image)* Reduce image handling complexity - ([39e9c1b](https://github.com/pkgforge/soar/commit/39e9c1b3e97a6c628abe5d092adafba37ff30b9d))
- *(list)* Sort list output - ([2c8d894](https://github.com/pkgforge/soar/commit/2c8d8945ad80d4578d815b72b5791fd111257f26))
- *(project)* Minor refactor - ([0b0bd06](https://github.com/pkgforge/soar/commit/0b0bd06811fbe3d7a91d6e46a5b2598a4ffe5957))

### 📚 Documentation

- *(README)* Fix installation instructions - ([b2fc746](https://github.com/pkgforge/soar/commit/b2fc74664da9463a82d1f445d1560c28d7134f66))
- *(readme)* Update README - ([2fb53cc](https://github.com/pkgforge/soar/commit/2fb53cc42378d17c64388a7b780298ab82de103e))

### ⚙️ Miscellaneous Tasks

- *(script)* Update install script - ([a18cba3](https://github.com/pkgforge/soar/commit/a18cba3092c892173d00551796d1b8c489cf8324))
- *(script)* Add install script - ([7bea339](https://github.com/pkgforge/soar/commit/7bea3393b1d9f6ada476b9f3b55b875051ef8f6f))
- *(workflow)* Remove existing nightly before publishing new - ([e1171af](https://github.com/pkgforge/soar/commit/e1171af85b6816c512cdf1ab91c01580ba5195a8))


## [0.3.1](https://github.com/pkgforge/soar/compare/v0.3.0..v0.3.1) - 2024-10-26

### 🐛 Bug Fixes

- *(config)* Fix default config url - ([1862a7e](https://github.com/pkgforge/soar/commit/1862a7eb7ca6106bd3834ec6cf24a85e9e09ccc3))


## [0.3.0](https://github.com/pkgforge/soar/compare/v0.2.0..v0.3.0) - 2024-10-26

### ⛰️  Features

- *(appimage)* Allow providing portable home/config dir for appimage - ([446958e](https://github.com/pkgforge/soar/commit/446958e3a57a58c0a42de3f2103f6f7995a791cf))
- *(appimage)* Implement appimage integration - ([3d7fbe1](https://github.com/pkgforge/soar/commit/3d7fbe198e53c1e0b3d88e48d7f917e0f0c6ee30))
- *(collection)* Allow dynamic collection names - ([d37bad0](https://github.com/pkgforge/soar/commit/d37bad073642e04276140c3e40d85399fa9a86c5))
- *(color)* Implement colorful logging - ([61d9ceb](https://github.com/pkgforge/soar/commit/61d9ceb1f39c43fa86cc2da8ab8292e4ffa2ec70))
- *(health)* Include fuse check - ([ee9d3b7](https://github.com/pkgforge/soar/commit/ee9d3b7984ce67c13f712d7efc22c3619b18903e))
- *(health)* Add health check command - ([293960f](https://github.com/pkgforge/soar/commit/293960fa9eb5365a34d5794ef8889ff111087aac))
- *(image)* Add halfblock image support - ([a1e2dc3](https://github.com/pkgforge/soar/commit/a1e2dc37d5b9b30f76e7e8c59a4126afe517b58f))
- *(image)* Add sixel support - ([88433d3](https://github.com/pkgforge/soar/commit/88433d3c2b399f4269b4885514b88b1ca7c5a14b))
- *(image)* Kitty graphics protocol image support for query - ([fb1da68](https://github.com/pkgforge/soar/commit/fb1da6891f1dfcf24ef2f9ad50d7cba68d3b0b87))
- *(pkg)* Fetch remote image/desktop file if pkg is not appimage - ([2e5b15e](https://github.com/pkgforge/soar/commit/2e5b15e1622d60f99d1e29a5885cbf0f31691a84))

### 🐛 Bug Fixes

- *(appimage)* Sanity checks for kernel features & user namespace - ([b8dd511](https://github.com/pkgforge/soar/commit/b8dd511d2425848b2f479660ce9349c7ec90a243))
- *(appimage)* Prevent creating portable dirs by default - ([cc66cd3](https://github.com/pkgforge/soar/commit/cc66cd3580eb4b8d039ac09c2ae279f3c1c1ba26))
- *(appimage)* Set default portable path if arg is not provided - ([5a34205](https://github.com/pkgforge/soar/commit/5a34205d6e2016cd336021f520dae6b0996810a7))
- *(appimage)* Use path check for ownership - ([7181629](https://github.com/pkgforge/soar/commit/7181629ad4b94c7bcefa3d50348f3964be80aae7))
- *(appimage)* Handle symlinks and use proper icon path - ([aee9282](https://github.com/pkgforge/soar/commit/aee92820469db7a39aea30c5cc1fca56ba7a8e05))
- *(fetch)* Fetch default icons only when fetcher is called - ([fdefcd5](https://github.com/pkgforge/soar/commit/fdefcd59d54fe3357f0c096cca26d1fdedf27001))
- *(image)* Fetch default fallback image - ([bc92204](https://github.com/pkgforge/soar/commit/bc9220451e2f22d6fba8761d487afee4485f2fd1))
- *(registry)* Update outdated local registry - ([6a967df](https://github.com/pkgforge/soar/commit/6a967df7a249e1ebb42a61cbec661908d0b2343d))
- *(userns-check)* Check clone_newuser support - ([2e1cf13](https://github.com/pkgforge/soar/commit/2e1cf1332af9a858482ddd48cea035d0e8ead98c))
- *(wrap)* Fix text wrapping - ([e7b6d71](https://github.com/pkgforge/soar/commit/e7b6d71e38720ad95bf4914fe63e6395b0d8f0ab))

### 🚜 Refactor

- *(collection)* Rename root_path to collection - ([a480c85](https://github.com/pkgforge/soar/commit/a480c8581a7531ed9b8c94ebedf16975c4bdaf63))
- *(color)* Update colors in query - ([adc257b](https://github.com/pkgforge/soar/commit/adc257bf8235b17512eae113d8f96a5916aa1e6a))
- *(package)* Reduce hard-coded collections - ([041e824](https://github.com/pkgforge/soar/commit/041e824fca58e3c2c24f5417e1a7a772ce563746))

### ⚙️ Miscellaneous Tasks

- *(readme)* Update Readme - ([8f43a68](https://github.com/pkgforge/soar/commit/8f43a6843e73530dcca086591831bb0c415f78a0))
- *(workflow)* Run nightly on every commit - ([42ddf90](https://github.com/pkgforge/soar/commit/42ddf90857a1c9a0ff264dbac45e1fda114c0935))
- *(workflow)* Add nightly workflow - ([f697a5f](https://github.com/pkgforge/soar/commit/f697a5f86adc4c75822e0c8fc3b3a0e7dacd9479))

## New Contributors ❤️

* @dependabot[bot] made their first contribution in [#1](https://github.com/pkgforge/soar/pull/1)

## [0.2.0](https://github.com/pkgforge/soar/compare/v0.1.0..v0.2.0) - 2024-10-11

### ⛰️  Features

- *(download)* Introduce ability to download arbitrary files - ([7f7339a](https://github.com/pkgforge/soar/commit/7f7339ab6d3d8a5aba7f8ba44997589ffd50fc94))
- *(run)* Run remote binary without metadata - ([695e0da](https://github.com/pkgforge/soar/commit/695e0dac7e696f759722f2e3d173365446ab6a32))

### 🐛 Bug Fixes

- *(inspect)* Show error if log can't be fetched, and warn if log too large - ([82785fb](https://github.com/pkgforge/soar/commit/82785fb5206c9491143544e76caa44e31c7c9122))
- *(run)* Fix run command - ([c2409fe](https://github.com/pkgforge/soar/commit/c2409fe5136bd65079e45b1e0b5c47c921b44f94))

### 🚜 Refactor

- *(output)* Update command outputs - ([0967773](https://github.com/pkgforge/soar/commit/09677738ff6ad1b6d7a10359dd2a4650e1b474a2))


## [0.1.0] - 2024-10-10

### ⛰️  Features

- *(cli)* Implement CLI commands structure - ([11f6214](https://github.com/pkgforge/soar/commit/11f62145740ca7cdf8aa94b58aa48fa3b498e9f0))
- *(config)* Implement config loading - ([abbaaf6](https://github.com/pkgforge/soar/commit/abbaaf66f2325641415487db1b4705e052300131))
- *(info)* Implement display installed package info - ([a79e9dd](https://github.com/pkgforge/soar/commit/a79e9dd9709ebbcdd74349f02f0be2ae160d02e6))
- *(inspect)* Add command to inspect CI logs - ([50d6b60](https://github.com/pkgforge/soar/commit/50d6b609abe37b421a353496be69637b1a022818))
- *(install)* Track and implement installed packages list - ([51e2f96](https://github.com/pkgforge/soar/commit/51e2f968b4d9306154e61e2ebb44ea6df4483f1a))
- *(install)* Implement package install - ([aaf1c89](https://github.com/pkgforge/soar/commit/aaf1c894f9c0caf5292afe9e7b4b1de2d5550d5e))
- *(list)* List available packages - ([17a50b7](https://github.com/pkgforge/soar/commit/17a50b76cb921a026940ff8f8451a30e86dbb3cb))
- *(query)* Query detailed package info - ([0f6facd](https://github.com/pkgforge/soar/commit/0f6facd18041485ce8ac6b56ad8b07f5e79afdf0))
- *(remove)* Implement packages removal - ([e676064](https://github.com/pkgforge/soar/commit/e6760645621eea1119e48b073bb14f11c24b4b15))
- *(run)* Run packages without installing them - ([16e820a](https://github.com/pkgforge/soar/commit/16e820a2145f7c2fa32d9deaf7621e813b2e1bb7))
- *(search)* Implement package search feature - ([313c2a5](https://github.com/pkgforge/soar/commit/313c2a54c4149f948cb78b544299029f646a70e1))
- *(symlink)* Implement ownership check for binary symlinks - ([6575072](https://github.com/pkgforge/soar/commit/65750728261d769d953ec9426d27ec53d5a8ed1a))
- *(update)* Implement update package - ([c58269b](https://github.com/pkgforge/soar/commit/c58269b9a1a5668c68bb3ea93142c56f7a558276))
- *(use)* Add ability to switch package variants - ([de2264d](https://github.com/pkgforge/soar/commit/de2264db461d85beab921179f1761abf49fe20cf))

### 🐛 Bug Fixes

- *(install)* Use case-sensitive package name - ([1abd650](https://github.com/pkgforge/soar/commit/1abd6500073614e4adc245a1d97887bfa418df8e))
- *(parse)* Fix remote registry parser - ([b8175c5](https://github.com/pkgforge/soar/commit/b8175c513c7bd4f4827ccf9a2df3defb5bdbbbd8))
- *(update)* Resolve update deadlock - ([e8c56bc](https://github.com/pkgforge/soar/commit/e8c56bcf1ba913b832a4307f0329bf6564d61cff))

### 🚜 Refactor

- *(command)* Update commands and cleanup on sync - ([555737c](https://github.com/pkgforge/soar/commit/555737c044f3cd0c4e5750808941f14621fe03d5))
- *(package)* Use binary checksum in install path - ([4a6e3c4](https://github.com/pkgforge/soar/commit/4a6e3c406904df96a039860c83940ed7c66f6192))
- *(project)* Re-organize whole codebase - ([2705168](https://github.com/pkgforge/soar/commit/270516888e8cff65b078f15bc91217ef5ee6b7d2))
- *(project)* Update data types and improve readability - ([ac4a93a](https://github.com/pkgforge/soar/commit/ac4a93a01c7460331c98d844874020781cd5f074))
- *(project)* Reduce complexity - ([cfc5962](https://github.com/pkgforge/soar/commit/cfc59628235d4600f4462357c3bbe48f4b3445e9))

### ⚙️ Miscellaneous Tasks

- *(README)* Add readme - ([9531d23](https://github.com/pkgforge/soar/commit/9531d23049553fc9b04befe9ad939fd17a3ac02c))
- *(hooks)* Add cliff & git commit hooks - ([6757cf7](https://github.com/pkgforge/soar/commit/6757cf75aa08e7b966503a142bbc4f1a44634902))

## New Contributors ❤️

* @QaidVoid made their first contribution

<!-- generated by git-cliff -->
