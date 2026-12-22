# Development

Run everything from the repository root. Generated bindings and binaries stay out of version
control.

## Rust

Rust 1.96 or later.

```sh
cargo fmt --all --check
cargo test --locked --workspace --features drive
cargo clippy --locked --workspace --features drive --all-targets -- -D warnings
```

CI uses Rust 1.96, whose lints can differ from newer versions: `cargo +1.96 clippy …` shows the
same result. The tests generate small archives. They need no account and no real books.

`vendor/` holds a copy of rPGP with a faster S2K loop, applied by `.cargo/config.toml`. See
[`vendor/README.md`](../vendor/README.md).

## Android

JDK 17 or 21, Gradle 8.14, SDK 36, Build Tools 37, NDK 30 and `cargo-ndk`. Gradle 8.14 does not run
on newer JDKs, so set `JAVA_HOME`. Set `ANDROID_HOME` and `ANDROID_NDK_HOME` as well.

```sh
rustup target add aarch64-linux-android x86_64-linux-android
scripts/mobile.sh android          # GRADLE names the Gradle executable, gradle8 by default
cd android && gradle8 --no-daemon testDebugUnitTest
```

The APK is `android/app/build/outputs/apk/debug/app-debug.apk`. It is a separate app, **Proton Read
Debug**, and installs beside the release. The tests run under Robolectric, without a phone.

On a test device. The TLS check needs a native library with the probe in it, which normal builds leave
out:

```sh
cargo ndk --platform 30 -t arm64-v8a -t x86_64 -o android/app/build/generated/jni \
  build --locked --release -p read-bridge \
  --config 'profile.release.package.read-bridge.debug-assertions=true' \
  --config 'profile.release.package.read-drive.debug-assertions=true'
(cd android && gradle8 --no-daemon installDebug)
# TLS to the Drive API, without signing in. Any HTTP answer is a pass.
adb shell am instrument -w io.narl.protonread.debug/io.narl.protonread.DriveTlsCheck
# List My files and devices with the saved session. Reports only a status.
adb shell am instrument -w io.narl.protonread.debug/io.narl.protonread.DriveBrowseCheck
```

[`CertificateVerifier.kt`](../android/app/src/main/java/org/rustls/platformverifier/CertificateVerifier.kt)
implements the JNI contract of rustls-platform-verifier 0.6.2. Check its method and result fields
when upgrading that crate.

## iOS

macOS, Xcode, XcodeGen and the targets `aarch64-apple-ios` and `aarch64-apple-ios-sim`.

```sh
scripts/mobile.sh ios         # unsigned simulator build
scripts/mobile.sh ios-launch  # start that build in a simulator, with a screenshot in dist/
scripts/mobile.sh ipa         # unsigned device build in dist/
```

Without a Mac, run the Check workflow on a branch. It builds both and keeps the debug APK and the
`.ipa` for 14 days.

## Bindings

`scripts/mobile.sh bindings` generates the Kotlin and Swift interfaces alone, on Linux or macOS.
Run it after changing `read-bridge`.

## Icon

Edit `images/logo.svg` and run `scripts/render-branding.py`. See
[`images/BRANDING.md`](../images/BRANDING.md).

## The browser reader

`read-local` serves one folder with one series to a browser on this computer. It exists to try the
library without a phone.

```sh
cargo run --locked -p read-local -- serve "$HOME/Comics/Glass Harbor"
cargo run --locked -p read-local -- scan "$HOME/Comics/Glass Harbor" > catalog.json
```

It listens on 127.0.0.1 and prints a private URL. With `--features drive`, `share` reads a public
link and its password from standard input:

```sh
read -rs -p 'Share URL  ' link && echo
read -rs -p 'Password  ' password && echo
printf '%s\n%s\n' "$link" "$password" | cargo run --locked -p read-local --features drive -- share
unset link password
```
