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
case "${1:-bindings}" in
  bindings)
    generate kotlin android/app/build/generated/bridge
    generate swift ios/build/generated ;;
  android)
    generate kotlin android/app/build/generated/bridge
    cargo ndk --platform 30 -t arm64-v8a -t x86_64 -o android/app/build/generated/jni build --locked -p read-bridge
    cd android
    "${GRADLE:-gradle8}" --no-daemon assembleDebug ;;
  ios)
    generate swift ios/build/generated
    for target in aarch64-apple-ios aarch64-apple-ios-sim; do
      cargo build --locked -p read-bridge --release --target "$target"
    done
    cd ios
    xcodegen generate
    xcodebuild -project ProtonRead.xcodeproj -scheme ProtonRead -sdk iphonesimulator -destination 'generic/platform=iOS Simulator' ARCHS=arm64 CODE_SIGNING_ALLOWED=NO build ;;
  *) echo "Usage: scripts/mobile.sh [bindings|android|ios]" >&2; exit 1 ;;
esac
