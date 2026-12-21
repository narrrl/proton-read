#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
cargo build --locked -p read-bridge --features bindgen
case "$(uname)" in
  Darwin) lib=target/debug/libread_bridge.dylib ;;
  Linux) lib=target/debug/libread_bridge.so ;;
  *) echo "Use a Linux or macOS build host" >&2; exit 1 ;;
esac
generate() {
  target/debug/read-bindgen generate --no-format --metadata-no-deps --language "$1" --out-dir "$2" "$lib"
}
version="$(sed -n 's/^version = "\([^"]*\)"/\1/p' Cargo.toml | head -n1)"
android_libs() {
  generate kotlin android/app/build/generated/bridge
  cargo ndk --platform 30 -t arm64-v8a -t x86_64 -o android/app/build/generated/jni build --locked --release -p read-bridge
}
ios_project() {
  generate swift ios/build/generated
  # Only the static library: Xcode links it into the app, and linking the
  # cdylib for iOS fails. The deployment target matches ios/project.yml, so
  # C dependencies (aws-lc, SQLite) are built against the same SDK floor.
  for target in "$@"; do
    IPHONEOS_DEPLOYMENT_TARGET=17.0 cargo rustc --locked -p read-bridge --lib --release \
      --target "$target" --crate-type staticlib
  done
  (cd ios && xcodegen generate)
}
case "${1:-bindings}" in
  bindings)
    generate kotlin android/app/build/generated/bridge
    generate swift ios/build/generated ;;
  android)
    android_libs
    "${GRADLE:-gradle8}" -p android --no-daemon assembleDebug ;;
  # Signed when the PR_ANDROID_* variables name a keystore; see
  # scripts/build-signed-android.py. No configuration cache or daemon keeps
  # the signing environment.
  android-release)
    android_libs
    "${GRADLE:-gradle8}" -p android --no-daemon --no-configuration-cache assembleRelease ;;
  ios)
    ios_project aarch64-apple-ios aarch64-apple-ios-sim
    xcodebuild -project ios/ProtonRead.xcodeproj -scheme ProtonRead -sdk iphonesimulator -destination 'generic/platform=iOS Simulator' ARCHS=arm64 CODE_SIGNING_ALLOWED=NO build ;;
  # Unsigned: SideStore and AltStore re-sign it with the viewer's own Apple ID.
  ipa)
    ios_project aarch64-apple-ios
    xcodebuild -project ios/ProtonRead.xcodeproj -scheme ProtonRead -configuration Release \
      -sdk iphoneos -destination 'generic/platform=iOS' -derivedDataPath ios/build/DerivedData \
      CODE_SIGNING_ALLOWED=NO CODE_SIGNING_REQUIRED=NO CODE_SIGN_IDENTITY= build
    stage=ios/build/ipa
    rm -rf "$stage"
    mkdir -p "$stage/Payload" dist
    cp -R ios/build/DerivedData/Build/Products/Release-iphoneos/ProtonRead.app "$stage/Payload/"
    rm -f "dist/proton-read-$version-ios.ipa"
    (cd "$stage" && zip -qry "../../../dist/proton-read-$version-ios.ipa" Payload) ;;
  *) echo "Usage: scripts/mobile.sh [bindings|android|android-release|ios|ipa]" >&2; exit 1 ;;
esac
