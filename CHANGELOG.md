# Changelog

## Unreleased

- iOS: a Sources tab to sign in to Proton Drive (with mailbox password, authenticator code and human verification), add Drive folders and device backups, and add public share links. Drive series appear on the shelf and in the library, and open in the reader like local ones.
- Faster opening of Drive archives: node key unlocks use Proton Stream's patched rPGP S2K loop.
- Android: the debug build is a separate app, Proton Read Debug, so it no longer blocks installing a release.
- CI keeps a debug APK and an unsigned `.ipa` from every check run, and caches Rust builds.

## 0.3.0

First public release.

- Comic and manga reader for CBZ and ZIP archives on Proton Drive and on the device.
- Shelf with a Continue card, Library with search, filters and sorting, and a details page with chapters, volumes and bookmarks.
- Reader with overlay controls, a page slider, right-to-left reading, two-page spreads, long-strip mode, and volume-key turns.
- Drive archives are read block by block with Proton Stream's engine: pages open without downloading the whole file, and recently read blocks are cached on the device.
- New icon in the Proton suite style.
