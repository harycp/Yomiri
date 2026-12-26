# Contributing to Yomiri

You can help by testing a book, clarifying a setup step, or fixing a bug. If a
chapter looks wrong, a few lines of original text in a tiny test book can be
more useful than a screenshot of an entire page.

## Choose a starting point

- [Report a bug](https://github.com/harycp/Yomiri/issues/new?template=bug_report.yml) with the platform, app version, file format and steps to reproduce.
- [Suggest a feature](https://github.com/harycp/Yomiri/issues/new?template=feature_request.yml) by describing what you are trying to do while reading.
- Send sensitive reports privately using [SECURITY.md](SECURITY.md).

Search [existing issues](https://github.com/harycp/Yomiri/issues) before opening
a new one. For a large feature or a new dependency, discuss the approach first.

## Set up a working copy

Fork [harycp/Yomiri](https://github.com/harycp/Yomiri) and clone your fork.
Run these commands from its root, choosing a descriptive branch name.

```sh
git remote add upstream https://github.com/harycp/Yomiri.git
git fetch upstream develop
git switch -c fix/reader-position upstream/develop
pnpm --dir apps/ui install --frozen-lockfile
```

See the [development guide](README.md#development) for tool versions and the
desktop launch command. Use a test vault. No database service or credentials are required.

## Find the relevant code

| Area | Start here |
| --- | --- |
| Reader controls and layout | [UI](apps/ui/src) and the [design system](docs/QUIET_IVORY_DESIGN_SYSTEM.md) |
| Desktop and Android integration | [Tauri host](apps/desktop/src) |
| Parsing, documents and shared types | [Formats](crates/yomiri-formats) and [models](crates/yomiri-models) |
| Library, backups and synchronization | [Storage](crates/yomiri-storage) and [sync](crates/yomiri-sync) |
| Network clients and offline services | [Services](crates/yomiri-services) |
| Network policy | [Device permissions](apps/desktop/src/permissions.rs) and [privacy](PRIVACY.md) |

Read the relevant [engineering guidelines](AGENTS.md) before editing. Keep
file access in Rust, route client credentials through the platform vault, and
keep secrets out of backups and releases. Preserve existing user libraries
and reading positions when changing storage or rendering.

## Verify your changes

Select the checks for the code you touched. Run them from the workspace root.

```sh
# Shared Rust crates
cargo test --locked --workspace --exclude yomiri-desktop
python .github/scripts/offline-policy.py
cargo clippy --locked --workspace --exclude yomiri-desktop --all-targets -- -D warnings

# Desktop host
cargo test --locked -p yomiri-desktop --lib
cargo clippy --locked -p yomiri-desktop --all-targets -- -D warnings

# TypeScript and production UI bundle
pnpm --dir apps/ui build
```

For reader changes, reopen a sample book and verify that the same passage
and its highlights survive. For sync changes, exercise an offline edit,
reconnect, then check both devices. For UI changes, include a screenshot
using a sample library with no private information.

## Open a pull request

Push your topic branch to your fork, then choose **harycp/Yomiri → develop**
as the base on GitHub. Link the issue, explain the reader-visible effect,
and list what you tested. Mention any checks you could not run.

Keep unrelated formatting changes, generated builds, real credentials and
private books out of the patch. Update the lockfile when dependencies change.
The maintainer handles [releases from develop to master](docs/CI_CD.md).

By contributing, you agree to make your contribution available under the
project's [AGPL-3.0-or-later license](LICENSE).
