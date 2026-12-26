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

## Windows release

1. Align the Cargo workspace, Tauri, root and UI package versions and update Cargo.lock. Add one matching changelog entry. Preview with python .github/scripts/release-notes.py vX.Y.Z.
2. Test the [offline and restore checklist](OFFLINE_GUIDE.md) on a disposable library. Check network traffic at startup, when idle, after closing a book and after permission revocation. Include an old backup and documents referencing external resources.
3. Merge develop into master through review. Wait for the push workflow on that exact commit.
4. With release authorization, run Windows release from master using the matching vX.Y.Z tag. Leave publication disabled to review a draft. Tag pushes also trigger release publication.
5. The workflow validates version and commit, builds and tests NSIS and WiX bundles, uploads the draft and compares downloaded files before publishing. Check Latest, the tag commit and the two public digests. Windows packages remain unsigned.

Keep asset names Yomiri_X.Y.Z_x64-setup.exe and Yomiri_X.Y.Z_x64.msi. A future signed Android ARM64 pipeline should publish Yomiri_X.Y.Z_arm64.apk. The client accepts published assets up to 96 MiB with a GitHub SHA-256 digest. Never auto-execute downloaded packages.
