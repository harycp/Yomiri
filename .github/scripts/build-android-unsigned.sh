#!/usr/bin/env bash
# Run only in a disposable Linux CI checkout. No signing credentials required.
set -euo pipefail
export JAVA_HOME="$JAVA_HOME_21_X64"
export PATH="$JAVA_HOME/bin:$PATH"
"$ANDROID_HOME/cmdline-tools/latest/bin/sdkmanager" "platforms;android-36" "build-tools;36.0.0" "ndk;28.2.13676358"
export NDK_HOME="$ANDROID_HOME/ndk/28.2.13676358"
rustup target add aarch64-linux-android
cargo fetch --locked --target aarch64-linux-android
cd apps/desktop
# Only the isolated Android checkout needs a shared library.
sed -i 's/^crate-type = \["rlib"\]$/crate-type = ["cdylib", "rlib"]/' Cargo.toml
../ui/node_modules/.bin/tauri android init --ci --skip-targets-install
node android/prepare.mjs
node ../ui/scripts/generate-icons.mjs
../ui/node_modules/.bin/tauri android build --ci --apk --split-per-abi --target aarch64
git diff --exit-code -- ../../Cargo.lock
cp gen/android/app/build/outputs/apk/arm64/release/app-arm64-release-unsigned.apk ../../unsigned.apk
