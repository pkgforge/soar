
## [0.8.1](https://github.com/pkgforge/soar/compare/soar-operations-v0.8.0...soar-operations-v0.8.1) - 2027-01-01

### ⛰️  Features

- *(apply)* Add a per-package verify option ([#295](https://github.com/pkgforge/soar/pull/295)) - ([7aa5585](https://github.com/pkgforge/soar/commit/7aa55855bc76750b15b1cf09240feb9647b61721))

## [0.8.0](https://github.com/pkgforge/soar/compare/soar-operations-v0.7.2...soar-operations-v0.8.0) - 2026-12-21

### ⛰️  Features

- *(cli)* [**breaking**] Remove the #all selector ([#276](https://github.com/pkgforge/soar/pull/276)) - ([d2f931e](https://github.com/pkgforge/soar/commit/d2f931e67b3c2ca28caa23d2023ccaf149c341cd))
- *(cli)* [**breaking**] Remove the --pkg-id flag ([#268](https://github.com/pkgforge/soar/pull/268)) - ([3f82676](https://github.com/pkgforge/soar/commit/3f826769cdaf2a6069b73390ae41ed3bb2ed0a3f))
- *(config)* Install packages from recipes in soar.stav ([#260](https://github.com/pkgforge/soar/pull/260)) - ([6737342](https://github.com/pkgforge/soar/commit/6737342550e5583a209d56f349398e3d62072083))
- *(config)* Write stav host interfaces for editors ([#259](https://github.com/pkgforge/soar/pull/259)) - ([b42f909](https://github.com/pkgforge/soar/commit/b42f90975e0135ce2cbb42fb0802bbc340ef8d5c))
- *(config)* Edit soar.stav in place for repo and config set ([#258](https://github.com/pkgforge/soar/pull/258)) - ([16ca00b](https://github.com/pkgforge/soar/commit/16ca00b4f6c917085d8cbe6d4ae9a733a539e889))
- *(config)* Move settings to soar.stav and deprecate TOML ([#257](https://github.com/pkgforge/soar/pull/257)) - ([85e3fde](https://github.com/pkgforge/soar/commit/85e3fdedef400598f18ddd66dc5ea80f718b65c9))
- *(config)* Lock every declared package in soar.lock.stav ([#256](https://github.com/pkgforge/soar/pull/256)) - ([8eee584](https://github.com/pkgforge/soar/commit/8eee5849aedb19f807c05bdd90560b812f4965ba))
- *(config)* Declare packages in stav ([#255](https://github.com/pkgforge/soar/pull/255)) - ([c41f228](https://github.com/pkgforge/soar/commit/c41f228f0967fc19d36ecce2b8a2bb8549316f7e))
- *(install)* Keep an app's own desktop entry with its install ([#293](https://github.com/pkgforge/soar/pull/293)) - ([d067b33](https://github.com/pkgforge/soar/commit/d067b335d22df21f3de45e56e363945c3c37bcc2))
- *(install)* Refuse a package built for another machine ([#291](https://github.com/pkgforge/soar/pull/291)) - ([38058f6](https://github.com/pkgforge/soar/commit/38058f68dbe35d8f4f239d68b9c43fe55ea4ec0b))
- *(install)* Let a package opt out of desktop integration ([#289](https://github.com/pkgforge/soar/pull/289)) - ([0cc367d](https://github.com/pkgforge/soar/commit/0cc367d409a16063b3fb5d7f496c886b6a77cf5e))
- *(install)* Keep other versions with --keep ([#267](https://github.com/pkgforge/soar/pull/267)) - ([479e5d1](https://github.com/pkgforge/soar/commit/479e5d197302d34d159fb96c3e65d12007090f7d))
- *(install)* Keep several versions of a package side by side ([#250](https://github.com/pkgforge/soar/pull/250)) - ([069fcb2](https://github.com/pkgforge/soar/commit/069fcb2df39b479f664f61f080d983acb8e8c581))
- *(package)* Detect packages modified outside soar ([#247](https://github.com/pkgforge/soar/pull/247)) - ([75f9446](https://github.com/pkgforge/soar/commit/75f9446312669e41e39bbf5de3282bd5c9ec48f6))
- *(package)* Support per-file environment variables via bin wrappers ([#246](https://github.com/pkgforge/soar/pull/246)) - ([abd1d9b](https://github.com/pkgforge/soar/commit/abd1d9b9ee549b49d9fa263030f160db43ea366b))
- *(recipe)* Add the stav recipe format ([#253](https://github.com/pkgforge/soar/pull/253)) - ([9fb30a5](https://github.com/pkgforge/soar/commit/9fb30a512ae11b9d2eeb40d49a72c6bcd7f2be2d))

### 🐛 Bug Fixes

- *(apply)* Warn about packages modified outside soar - ([c0275c3](https://github.com/pkgforge/soar/commit/c0275c302afe808209cd3f2c8afc8558c268c0cb))
- *(apply)* Exit non-zero when declared packages fail - ([be36f76](https://github.com/pkgforge/soar/commit/be36f768432762fe0c4171b459625e01564b5a77))
- *(apply)* Honor explicit stav versions with commands - ([8cdeb16](https://github.com/pkgforge/soar/commit/8cdeb16c6ce57f152dd06c6a3d6244d597835b61))
- *(apply)* Keep working installs when replacements fail - ([0dede9c](https://github.com/pkgforge/soar/commit/0dede9c2c77a682c698d5a130270a6de414d0b25))
- *(cli)* [**breaking**] Exit with status 1 when a named package fails ([#277](https://github.com/pkgforge/soar/pull/277)) - ([069d59a](https://github.com/pkgforge/soar/commit/069d59a3d3c44cfde214efa1f8eefd629bfea054))
- *(config)* Expand variables in paths and apply declared portable paths ([#262](https://github.com/pkgforge/soar/pull/262)) - ([cc0041a](https://github.com/pkgforge/soar/commit/cc0041a5b898b4f7cb1f833dd5d855ae3bdd3d90))
- *(download)* Preserve existing HTTP outputs by default - ([b6ab09e](https://github.com/pkgforge/soar/commit/b6ab09e9d1f8f2bd1ffbe5316698cca3daff75c3))
- *(install)* Honor the desktop_integration settings ([#290](https://github.com/pkgforge/soar/pull/290)) - ([b950920](https://github.com/pkgforge/soar/commit/b950920f9750e0218afba9afaf0116670def4fdb))
- *(install)* Leave nothing behind when an install fails ([#282](https://github.com/pkgforge/soar/pull/282)) - ([95cb753](https://github.com/pkgforge/soar/commit/95cb75363048a6ae72b904604aac953e6706ca94))
- *(install)* Install a url of another family as its own package ([#281](https://github.com/pkgforge/soar/pull/281)) - ([a4cca59](https://github.com/pkgforge/soar/commit/a4cca59abbf24ca5ec4204652cf40175e320335a))
- *(install)* Pick the newest build, by date for hash versions ([#272](https://github.com/pkgforge/soar/pull/272)) - ([2923290](https://github.com/pkgforge/soar/commit/2923290bb0b379acea45428194c69f46d7005e66))
- *(install)* Keep url install identity across releases ([#265](https://github.com/pkgforge/soar/pull/265)) - ([12a4516](https://github.com/pkgforge/soar/commit/12a4516406deae7ce0ca1625b9acf5a8fad809ac))
- *(install)* Preserve shared links on failed replacement - ([46f628b](https://github.com/pkgforge/soar/commit/46f628b16fd1f7f56f3afadc75c0a6e8d839d9a4))
- *(install)* Link a script that is named for its package ([#249](https://github.com/pkgforge/soar/pull/249)) - ([03830c4](https://github.com/pkgforge/soar/commit/03830c4068733454bfd212f3763dc9572e533976))
- *(package)* Refresh the icon theme after changing icons ([#292](https://github.com/pkgforge/soar/pull/292)) - ([a9bda26](https://github.com/pkgforge/soar/commit/a9bda260d529e461727755035126670fe94e189b))
- *(profile)* Record the profile a package installs into ([#283](https://github.com/pkgforge/soar/pull/283)) - ([b6be0ef](https://github.com/pkgforge/soar/commit/b6be0ef0c927b0ead1d20017e4fc2061ec17072d))
- *(remove)* Honor the requested package family - ([efa1adc](https://github.com/pkgforge/soar/commit/efa1adc214e7221737cb6d20c40b8ffdd3c6ce60))
- *(run)* Reuse a binary taken out of an archive ([#285](https://github.com/pkgforge/soar/pull/285)) - ([2cfe312](https://github.com/pkgforge/soar/commit/2cfe312e525aa568f66a6e7be102904b5a586b54))
- *(run)* Make extracted binaries executable - ([16fed65](https://github.com/pkgforge/soar/commit/16fed6511ea8f02d0494128571dd23a1b0f7900c))
- *(run)* Promote the single directory of an archive - ([2076336](https://github.com/pkgforge/soar/commit/20763366140c630f93366339214b16d032d52c76))
- *(search)* Make --exact match the whole package name ([#270](https://github.com/pkgforge/soar/pull/270)) - ([f4024b9](https://github.com/pkgforge/soar/commit/f4024b9eda19216bbe5e956cdb3f9a9dfa45d456))
- *(update)* Keep the family of a url install ([#275](https://github.com/pkgforge/soar/pull/275)) - ([9a1527e](https://github.com/pkgforge/soar/commit/9a1527e518d3ee93a6a1375cbe1c5cdf426b3069))
- *(update)* Skip pinned packages on a named update ([#273](https://github.com/pkgforge/soar/pull/273)) - ([e972f5a](https://github.com/pkgforge/soar/commit/e972f5ac340a5ef94d85e9dea9c87196c311e6d6))
- *(update)* Keep previous versions when requested - ([c4fead4](https://github.com/pkgforge/soar/commit/c4fead424a63219c1513c6b8f04be530dfe90d05))
- *(update)* Refuse conflicting catalog identities - ([a1168e3](https://github.com/pkgforge/soar/commit/a1168e3c13769c3c26924fbe2d8e4de062842222))
- *(update)* Honor the requested package family - ([59fa673](https://github.com/pkgforge/soar/commit/59fa673ec8a693f0351d5bebc32ffd32f1e49c07))
- *(use)* Keep desktop entries of url and local installs ([#271](https://github.com/pkgforge/soar/pull/271)) - ([9352b3f](https://github.com/pkgforge/soar/commit/9352b3f9bd5f235d666f07259ed7fefad3ae108e))

### 🧪 Testing

- *(apply)* Keep the stav interfaces out of the user's data ([#263](https://github.com/pkgforge/soar/pull/263)) - ([c49fbd2](https://github.com/pkgforge/soar/commit/c49fbd201cb6d3a2bfe8cb6fda98eb06e879a611))
- Move tests into _tests.rs files and drop coverage-only tests ([#254](https://github.com/pkgforge/soar/pull/254)) - ([9fce54b](https://github.com/pkgforge/soar/commit/9fce54ba3f02dc5653eab892357040ba0eb6b782))

## [0.7.2](https://github.com/pkgforge/soar/compare/soar-operations-v0.7.1...soar-operations-v0.7.2) - 2026-11-15

### ⛰️  Features

- *(package)* Provide onelf dependency sets - ([e7c0700](https://github.com/pkgforge/soar/commit/e7c07004c5baf4a155bd1752aad0e104ca6246ba))

## [0.7.1](https://github.com/pkgforge/soar/compare/soar-operations-v0.7.0...soar-operations-v0.7.1) - 2026-11-14

### ⛰️  Features

- *(dl)* Segmented multi-connection downloads ([#234](https://github.com/pkgforge/soar/pull/234)) - ([a2df667](https://github.com/pkgforge/soar/commit/a2df6673dc895c105899cdd82ef59016696fe40c))

### 🐛 Bug Fixes

- *(apply)* Leave floating forge versions in packages.toml ([#239](https://github.com/pkgforge/soar/pull/239)) - ([2f143a3](https://github.com/pkgforge/soar/commit/2f143a3b7da4b44e8af02da986fb33618b22339b))

## [0.7.0](https://github.com/pkgforge/soar/compare/soar-operations-v0.6.0...soar-operations-v0.7.0) - 2026-10-27

### ⛰️  Features

- *(install)* Integrate local files in place with --integrate - ([8f14c0b](https://github.com/pkgforge/soar/commit/8f14c0b09526a53ee8fde549809adc986922ec85))
- Support codeberg, gitea and forgejo release sources ([#209](https://github.com/pkgforge/soar/pull/209)) - ([af71c58](https://github.com/pkgforge/soar/commit/af71c583140bc493f194d4fef04399de4327f0ff))

### 🐛 Bug Fixes

- *(events)* Throttle download progress and test the JSON stream ([#227](https://github.com/pkgforge/soar/pull/227)) - ([5f0b825](https://github.com/pkgforge/soar/commit/5f0b8256f19ac0b97eb5ff1af7a5950b54cda2eb))
- *(fs)* Contain symlinks, traversal, and link ownership ([#215](https://github.com/pkgforge/soar/pull/215)) - ([879974c](https://github.com/pkgforge/soar/commit/879974c679cbf17301a05016872f3c70713249dc))
- *(install)* Drop unhashed side programs, warn on unpinned URLs ([#224](https://github.com/pkgforge/soar/pull/224)) - ([2d3fa80](https://github.com/pkgforge/soar/commit/2d3fa80ca7f9252ed1978169767c7d95fae49a1f))
- *(registry)* Replace metadata atomically and harden sync ([#223](https://github.com/pkgforge/soar/pull/223)) - ([aca7793](https://github.com/pkgforge/soar/commit/aca7793556a823237adb41f7a74566b1c1941d57))
- *(sandbox)* Enforce prebuilt ruleset and fail closed ([#214](https://github.com/pkgforge/soar/pull/214)) - ([dfe7a08](https://github.com/pkgforge/soar/commit/dfe7a08a35a1114425795f0e5008190e03b1c7e4))
- Harden variant switching, symlink cleanup and path checks ([#230](https://github.com/pkgforge/soar/pull/230)) - ([2c1a148](https://github.com/pkgforge/soar/commit/2c1a148f0d160eaebbca6fa8c01c1d9be99b0462))

### ⚙️ Miscellaneous Tasks

- Move to edition 2024 and upgrade dependencies ([#217](https://github.com/pkgforge/soar/pull/217)) - ([8942cb3](https://github.com/pkgforge/soar/commit/8942cb309629c28b3e0d455c3f7c8698a364f067))

## [0.6.0](https://github.com/pkgforge/soar/compare/soar-operations-v0.5.1...soar-operations-v0.6.0) - 2026-09-05

### 🐛 Bug Fixes

- *(apply)* Make "*" install the newest and stay unpinned - ([8ddda1c](https://github.com/pkgforge/soar/commit/8ddda1c3a3de3852284986aa3d2138645d638df9))
- *(apply)* Write version updates to the file being applied - ([7ac7cf0](https://github.com/pkgforge/soar/commit/7ac7cf02871163a38ddc315019206834e77b9601))
- *(install)* Show only the newest of each package in the picker - ([7aab102](https://github.com/pkgforge/soar/commit/7aab102c4a3d1eedb92d57d621ff3ef982bf0521))

## [0.5.1](https://github.com/pkgforge/soar/compare/soar-operations-v0.5.0...soar-operations-v0.5.1) - 2026-08-31

### ⛰️  Features

- *(progress)* Show feedback while waiting on the remote ([#206](https://github.com/pkgforge/soar/pull/206)) - ([c2b536d](https://github.com/pkgforge/soar/commit/c2b536da1f1238cc34c40efceab35516c9b95366))

### 🐛 Bug Fixes

- *(db)* Stop reconverting JSONB metadata columns on every open ([#203](https://github.com/pkgforge/soar/pull/203)) - ([a5ea564](https://github.com/pkgforge/soar/commit/a5ea564b6ac8840b4d0fbc8790fe960265c83e3b))
- *(system)* Only escalate for commands that write - ([1d7f1ef](https://github.com/pkgforge/soar/commit/1d7f1ef39e4cb6860423e365b8a7fbb8c8f15324))

## [0.5.0](https://github.com/pkgforge/soar/compare/soar-operations-v0.4.1...soar-operations-v0.5.0) - 2026-08-15

### ⛰️  Features

- *(cli)* Expose soar to frontends with JSON output and a plugin manifest ([#194](https://github.com/pkgforge/soar/pull/194)) - ([6846b89](https://github.com/pkgforge/soar/commit/6846b893dedb373ed6d4254b13548b43be407fe5))
- Serve soarpkgs on riscv64 and refresh the readme ([#198](https://github.com/pkgforge/soar/pull/198)) - ([2224691](https://github.com/pkgforge/soar/commit/22246912045678b45969e69b1ee23da6af43fd26))

### 🐛 Bug Fixes

- *(search)* Match a package whose family the metadata has dropped ([#201](https://github.com/pkgforge/soar/pull/201)) - ([e6057fb](https://github.com/pkgforge/soar/commit/e6057fb7763e4b679beb2e5d8d38c89f4e3218bc))
- *(update)* Let the artifact decide where the version cannot - ([c656564](https://github.com/pkgforge/soar/commit/c656564f1d39548f3343acc0d049b1b01b370b00))

### 📚 Documentation

- Refresh README and CONTRIBUTING ([#199](https://github.com/pkgforge/soar/pull/199)) - ([6479cec](https://github.com/pkgforge/soar/commit/6479ceca42d8e1c452aaa11512457f10d98b6f5c))

## [0.4.1](https://github.com/pkgforge/soar/compare/soar-operations-v0.4.0...soar-operations-v0.4.1) - 2026-08-05

### 🐛 Bug Fixes

- *(core)* Create system-mode database when writable - ([6b5d35e](https://github.com/pkgforge/soar/commit/6b5d35e57a240e1c90f6e01d7bdf13c6ea560d77))

## [0.4.0](https://github.com/pkgforge/soar/compare/soar-operations-v0.3.2...soar-operations-v0.4.0) - 2026-08-02

### ⛰️  Features

- *(remove)* Accept the URL a package was installed from - ([cb95df8](https://github.com/pkgforge/soar/commit/cb95df8a081d4d363ec1c9fde3b6e207dc3ab218))
- *(update)* Accept the URL a package was installed from - ([5434005](https://github.com/pkgforge/soar/commit/5434005c15c3a49ee91a37456adf5dc064a6eef3))
- *(update)* Follow a release source when no feed is declared - ([178b87a](https://github.com/pkgforge/soar/commit/178b87a48b34dfab3af4f986569c6fb3ec8d1244))
- *(update)* Update URL-installed AppImages over zsync - ([509df1f](https://github.com/pkgforge/soar/commit/509df1fb1ca0d0e50d12f6eee1652d368acb71ba))
- [**breaking**] Consume the declarative index, drop the pkg_id requirement ([#186](https://github.com/pkgforge/soar/pull/186)) - ([3a35ad7](https://github.com/pkgforge/soar/commit/3a35ad7774e7ac3d8c055e4257cb3e9dff5be2fe))

### 🐛 Bug Fixes

- *(remove)* Drop '#all', which duplicated a bare name - ([28fc0fc](https://github.com/pkgforge/soar/commit/28fc0fc2c26af6401275856224d9691044050733))
- *(update)* Say why a source check failed - ([64e115e](https://github.com/pkgforge/soar/commit/64e115e70895839c57b94b2ee3d9d58ef7923ed8))
- *(update)* Trust the checksum, not the version label - ([e05092d](https://github.com/pkgforge/soar/commit/e05092db24e9ff4a60c65a2e368d5f92fc8e9e0d))

### 📚 Documentation

- Cover forge tokens and rate limits - ([ccdd34a](https://github.com/pkgforge/soar/commit/ccdd34ad3f09a90994b85e917a45885fd1c3e413))
- Refresh the readme and contributing guidelines - ([5ecd397](https://github.com/pkgforge/soar/commit/5ecd397e853d7d601677766ccf73dc68c063f015))

## [0.3.2](https://github.com/pkgforge/soar/compare/soar-operations-v0.3.1...soar-operations-v0.3.2) - 2026-07-16

### 🐛 Bug Fixes

- *(install)* Resolve main binary from provides for checksum - ([51da135](https://github.com/pkgforge/soar/commit/51da1359bac2fa78c454b690b9d767b58c5d42b7))
- *(security)* Validate pkg_name and pkg_id as path components ([#184](https://github.com/pkgforge/soar/pull/184)) - ([97a0f57](https://github.com/pkgforge/soar/commit/97a0f57e3a4bd398dbf98c50be060a928e1aacff))
- *(security)* Validate repository names to block path traversal ([#183](https://github.com/pkgforge/soar/pull/183)) - ([c4b34f9](https://github.com/pkgforge/soar/commit/c4b34f9e0755ee43f2598dc4da783866394ea5fd))
- *(security)* Validate provides names to block path traversal ([#182](https://github.com/pkgforge/soar/pull/182)) - ([034b085](https://github.com/pkgforge/soar/commit/034b085b8938fd9b8e724d43372c3ef93b9ef411))

## [0.3.1](https://github.com/pkgforge/soar/compare/soar-operations-v0.3.0...soar-operations-v0.3.1) - 2026-06-27

### 🐛 Bug Fixes

- *(install)* Resolve package URLs on declarative installs - ([50c200f](https://github.com/pkgforge/soar/commit/50c200f3571a769e36a7bdf8c6aa8e45294b876e))

## [0.3.0](https://github.com/pkgforge/soar/compare/soar-operations-v0.2.3...soar-operations-v0.3.0) - 2026-06-25

### ⛰️  Features

- *(metadata)* Add metadata signature verification - ([ebd1b2f](https://github.com/pkgforge/soar/commit/ebd1b2fc2efea85cbb60289c910325d619c28fe0))

## [0.2.3](https://github.com/pkgforge/soar/compare/soar-operations-v0.2.2...soar-operations-v0.2.3) - 2026-06-14

### ⛰️  Features

- *(install)* Install packages from a local file path - ([20ce381](https://github.com/pkgforge/soar/commit/20ce38171ac2fd58862ba862f304fb1757cdbaf2))

## [0.2.2](https://github.com/pkgforge/soar/compare/soar-operations-v0.2.1...soar-operations-v0.2.2) - 2026-06-06

### ⛰️  Features

- *(install)* Implicit-trust model for user-declared sources + checksum pinning ([#171](https://github.com/pkgforge/soar/pull/171)) - ([d395448](https://github.com/pkgforge/soar/commit/d395448ffd10a54f28287fefe86380bbda71c674))

## [0.2.1](https://github.com/pkgforge/soar/compare/soar-operations-v0.2.0...soar-operations-v0.2.1) - 2026-06-04

### 🐛 Bug Fixes

- *(dl)* Verify download integrity ([#168](https://github.com/pkgforge/soar/pull/168)) - ([336f2dd](https://github.com/pkgforge/soar/commit/336f2dde6cb8d1c112f4f558129ed53bf0888d03))
- *(progress)* Emit build/hook events to clear spinner during build - ([306f001](https://github.com/pkgforge/soar/commit/306f00120e23834658d17b82bfc3eec6f22280d3))
- *(search)* Dedup "did you mean?" suggestions across repos - ([85d5b8e](https://github.com/pkgforge/soar/commit/85d5b8ee205c26dc307a5f3354571b6ddb322377))

## [0.2.0](https://github.com/pkgforge/soar/compare/soar-operations-v0.1.0...soar-operations-v0.2.0) - 2026-04-10

### ⛰️  Features

- *(cli)* Add `soar repo` subcommand for repository management - ([08d7c18](https://github.com/pkgforge/soar/commit/08d7c18697ff7a8467c5d60475877db1dff45636))
- *(packages)* Add arch_map for custom arch name mapping - ([61c0efb](https://github.com/pkgforge/soar/commit/61c0efb1e95127bde2574480a3971ff2f57e125a))
- *(repo)* Add repository management operations (add, update, remove) - ([fc76b6f](https://github.com/pkgforge/soar/commit/fc76b6f9b97d3ae53b760d33fd1a2cf258eb165a))
- *(search)* Add fuzzy search and "did you mean?" suggestions - ([934b0ff](https://github.com/pkgforge/soar/commit/934b0ffe6f9014a833f9c9bbe1b41772298932c5))

### 🐛 Bug Fixes

- *(clippy)* Apply clippy suggestions - ([03b1d5a](https://github.com/pkgforge/soar/commit/03b1d5ab8d41a09289a2f246b2986d18a49dd64b))
- *(update)* Resolve placeholders in package URLs - ([8a67312](https://github.com/pkgforge/soar/commit/8a67312c1178fea5c58cf35572313bc89c515cf0))

## [0.1.0](https://github.com/pkgforge/soar/compare/soar-operations-v0.0.0...soar-operations-v0.1.0) - 2026-02-24

### ⛰️  Features

- *(crates)* Add soar-operations for frontend-agnostic operations ([#157](https://github.com/pkgforge/soar/pull/157)) - ([932b1e5](https://github.com/pkgforge/soar/commit/932b1e55d6eb3e878115ae9c3ad9cd97ea1f4ebc))
- *(provides)* Add @ prefix to symlink packages directly to bin - ([cc8458a](https://github.com/pkgforge/soar/commit/cc8458ab722f4287315fee7a457be0191c10a19d))

### 🐛 Bug Fixes

- *(config)* Respect repository enabled flag - ([efb6b31](https://github.com/pkgforge/soar/commit/efb6b3108e6e690d2caa32bdb3d0bfdf93cc59d5))
- *(health)* Use absolute path for health check - ([f88bf7e](https://github.com/pkgforge/soar/commit/f88bf7e782f1eeedad3f96c109daef2862cb16da))
- *(provides)* Remove provides filter and add bin_symlink_names helper - ([5ed1951](https://github.com/pkgforge/soar/commit/5ed1951c71c47e12098e6485c607fd5c315fb5a4))

### 🚜 Refactor

- *(cli)* Use operations from shared crate ([#158](https://github.com/pkgforge/soar/pull/158)) - ([2a2f1be](https://github.com/pkgforge/soar/commit/2a2f1be5db831de95c2d99e114d02c80870f2165))
- *(pubkey)* Use inline key string instead of fetching from URL - ([f2f3e5c](https://github.com/pkgforge/soar/commit/f2f3e5c1190fd79d18732ea2efb4b668d8130f03))
- *(system)* Add per-context system mode support - ([10544ac](https://github.com/pkgforge/soar/commit/10544ac8a2bd896152448f79650c6d98db0d960a))
