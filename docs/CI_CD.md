# Validation and release

Topic branches target develop. Only a same-repository pull request from develop can merge into master. A master push checks the corresponding merged PR. The required check name remains **Quality Gate**.

## Checks

- Linux runs shared Rust linting, cargo-deny, local tests and static checks for the offline defaults.
- Windows checks the desktop host, including permission tests.
- The UI job uses the frozen dependency lock and builds with TypeScript and Vite.
- No application credentials, hosted database, migration step, Docker registry or deployment target are required.

Use the commands in [CONTRIBUTING](../CONTRIBUTING.md). Run the following only when explicitly testing the public providers. The first command queries the public feeds and streams Windows installers through a checksum verifier. The second imports a Wikisumber EPUB twice into an isolated temporary library and opens it locally.

~~~sh
cargo test --locked -p yomiri-services --test public_sources -- --ignored --nocapture
cargo test --locked -p yomiri-desktop --lib live_indonesian_book -- --ignored --nocapture
~~~

See the [Phase 4 report](PHASE_4.md) for tested conditions and device checks.

## Windows and Android release

1. Align the Cargo workspace, Tauri, root and UI package versions and update Cargo.lock. Add one matching changelog entry. Preview with python .github/scripts/release-notes.py vX.Y.Z.
2. Test the [offline and restore checklist](OFFLINE_GUIDE.md) on a disposable library. Check network traffic at startup, when idle, after closing a book and after permission revocation. Include an old backup and documents referencing external resources.
3. Merge develop into master through review. Wait for the push workflow on that exact commit.
4. With release authorization, run **Windows and Android release** from master using the matching vX.Y.Z tag. Leave publication disabled to review a draft. Dispatch from master so the signing job can use the protected environment.
5. The workflow validates version and commit, tests the NSIS and WiX bundles, signs both Windows update packages and the Android ARM64 package and compares all six downloads against the draft before publication. Check Latest, the tag commit and SHA256SUMS.txt. Windows Authenticode signing remains separate.

Keep asset names Yomiri_X.Y.Z_x64-setup.exe, Yomiri_X.Y.Z_x64.msi and Yomiri_X.Y.Z_arm64.apk. The client accepts published assets up to 96 MiB with a GitHub SHA-256 digest. Never auto-execute downloaded packages.

### Windows update signatures

Restrict the GitHub environment `windows-updater` to master and configure `TAURI_SIGNING_PRIVATE_KEY` (the encrypted Tauri key file contents) and `TAURI_SIGNING_PRIVATE_KEY_PASSWORD` (the matching password). The workflow fails before publication if signing or verification fails. Keep an encrypted offline backup of the key and password. Windows DPAPI recovery depends on the originating Windows profile. Never upload a DPAPI blob as a password, print secrets in logs or commit the private key.

The signing job uses the locked Tauri CLI and includes the target version in the signed comment. It verifies both detached `.sig` files with the public key in `apps/desktop/tauri.conf.json`. Publish these exact files alongside the EXE and MSI. Changing the key without a transition release prevents installed clients from accepting future updates.

Before publishing, test a previous installation of each bundle type against a newer signed build on a disposable Windows machine and an Android ARM64 device. Check cancellation, a failed signature, insufficient space, OS confirmation, and reopening a book after the upgrade. The first client with in-app installation is v0.4.1.

### Android signing

Restrict the GitHub environment `android-release` to the branch `master`.
Its secrets are `ANDROID_KEYSTORE_BASE64` (PKCS12), `ANDROID_KEY_ALIAS`,
`ANDROID_KEYSTORE_PASSWORD` and `ANDROID_KEY_PASSWORD`. The signing job
uses Android SDK tools on a fresh runner. Only its signing step receives secrets.
Keep an independent encrypted copy of the original key and store the password
in a password manager. Reuse the same key for updates to `app.yomiri.reader`.

Run `apksigner verify --verbose --print-certs Yomiri_X.Y.Z_arm64.apk` and
compare the signer SHA-256 with
`ca9ec16a1ef87973129cbd6fe1ce19137959441b194c223edb170b4add985a70`.
Before each release, check that the version code increases and test an update
over the previous release on a disposable ARM64 device with a sample library.
For debug installations, export and verify a full external backup before
uninstalling. Restore after installing the signed release.
