<div align="center">

<a href="images/logo.svg"><img src="images/logo.svg" alt="Proton Read icon" width="128" height="128"></a>

# Proton Read

**A private bookshelf for your Proton Drive.** Read the comics, manga and PDFs you keep in
Proton Drive, or that someone shared with you, on Android and iOS.

[![Check](https://github.com/narrrl/proton-read/actions/workflows/check.yml/badge.svg?branch=main)](https://github.com/narrrl/proton-read/actions/workflows/check.yml)
[![Release](https://img.shields.io/github/v/release/narrrl/proton-read?sort=semver)](https://github.com/narrrl/proton-read/releases/latest)
[![License: MIT / GPL-3.0](https://img.shields.io/badge/license-MIT%20%2F%20GPL--3.0-blue.svg)](#license)
[![Rust 1.96+](https://img.shields.io/badge/rust-1.96%2B-orange.svg)](https://www.rust-lang.org)

<img src="images/android-shelf.png" alt="The shelf, with the current book on top" width="24%">
<img src="images/android-details.png" alt="A series with its chapters" width="24%">
<img src="images/android-reader.png" alt="A page that follows the finger while turning" width="24%">
<img src="images/android-pages.png" alt="All pages of a volume" width="24%">

</div>

> [!IMPORTANT]
> This is an **unofficial**, community-built client. It is not affiliated with, endorsed by, or
> supported by Proton AG. "Proton" and "Proton Drive" are trademarks of Proton AG, used here only
> to describe what the software talks to. It provides no content: it opens what you keep in
> Proton Drive, what is shared with you, or files on your device.

## Features

**Shelf and library**

- **Your Drive, a share link, or files on the device.** Sign in and pick folders, paste a public
  link without an account, or import files. They all meet on one shelf.
- **Series from your folders.** One folder is one series. Volume and chapter numbers come from the
  file names, and chapters inside a volume are found too.
- **Continue where you stopped**, to the page. Finished series leave the shelf and stay in the
  library.
- **Search, sort and filter** by reading, unread, finished or offline.
- **Descriptions and covers from AniList**, only when you search for a match yourself.

**Reader**

- **CBZ, ZIP and PDF**, page by page.
- **Pages follow your finger**, right to left or left to right, one or two at a time, or as a
  long strip.
- **A preview above the slider and a grid of all pages**, with the way back after a jump.
- **Zoom** by pinch or double tap, sharp when you look closer.
- **Bookmarks**, volume and arrow keys on Android, and a page background of your choice.

**Drive**

- **Opens without downloading first.** A page fetches only the blocks it lies in.
- **Offline copies** of a file or a whole series, which resume after an interruption.
- **Sync across devices**, off until you turn it on: places, read marks and bookmarks, through
  your own Drive.

## Install

Every [release](https://github.com/narrrl/proton-read/releases/latest) has:

| Platform | Download |
|---|---|
| Android 11 or later | `proton-read-<version>-android.apk` |
| iOS and iPadOS 17 or later | `proton-read-<version>-ios.ipa`, unsigned, for SideStore or AltStore |

**Updates on Android:** [Obtainium](https://github.com/ImranR98/Obtainium) installs the APK from
this repository and updates it. Choose **Add App** and enter
`https://github.com/narrrl/proton-read`.

### Check a download

Each release after 0.9.3 comes with `SHA256SUMS`, and GitHub keeps a signed record of the workflow run
that built each file. To check a file, download `SHA256SUMS` into the same folder and run there:

```bash
sha256sum --check --ignore-missing SHA256SUMS
gh attestation verify proton-read-*-android.apk --repo narrrl/proton-read
```

The first command finds a damaged download. The second one, with the
[GitHub CLI](https://cli.github.com/), shows that the file was built by this repository and not
replaced later. `proton-read-<version>-sbom.cdx.json` lists every crate in the build, as a CycloneDX SBOM.

### First steps

Open the app and add a Drive folder, paste a share link or open a file. The
[user guide](docs/USER_GUIDE.md) covers the rest.

## Privacy

- **No server, no telemetry.** The app talks to Proton, and to AniList only when you search there.
- **Your session and the secrets of share links** are encrypted by the Android Keystore or the
  iOS Keychain. Your password is not kept.
- **Sync writes one small file per device** to your own Drive, end-to-end encrypted like
  everything there. Nothing else in Drive is ever changed.
- **Cached pages and offline copies are decrypted files** in the app's private storage.

[Privacy](docs/PRIVACY.md) lists every connection and every file.

## Documentation

- [User guide](docs/USER_GUIDE.md) and [privacy](docs/PRIVACY.md)
- For contributors: [contributing](CONTRIBUTING.md), [development](docs/DEVELOPMENT.md),
  [architecture](docs/ARCHITECTURE.md) and [releasing](docs/RELEASING.md)
- [Changelog](CHANGELOG.md), and the [original plan](docs/PLAN.md)

## Building

The library is Rust, the apps are Jetpack Compose and SwiftUI.

```sh
cargo test --workspace --features drive   # the library
scripts/mobile.sh android                 # a debug APK
scripts/mobile.sh ios                     # a simulator build, on macOS
```

[Development](docs/DEVELOPMENT.md) lists the tools each needs. Proton Read is built on
[`proton-sdk-rs`](https://github.com/narrrl/proton-sdk-rs) and shares its block engine with
[Proton Stream](https://github.com/narrrl/proton-stream).

## License

The Rust crates are [MIT](LICENSE) licensed. The Android and iOS applications and their combined
distributions are GPL-3.0-or-later; see [`android/LICENSE.md`](android/LICENSE.md) and
[`ios/LICENSE.md`](ios/LICENSE.md). [`NOTICE.md`](NOTICE.md) lists adapted and bundled work,
including the Inter typeface under the SIL Open Font License 1.1.
