# Changelog

## Unreleased

## 0.9.4

- Loading pages from Drive takes less work on the device: decrypting costs about a third of the time it did (proton-sdk 0.19.2).
- A page or file that is not what its author signed is no longer opened. The signature is now checked first (proton-sdk 0.20).

## 0.9.3

- Cloud sync asks Proton for less: details of files in different folders come together (proton-sdk 0.19).
- Cloud sync lists its files without unlocking the content key of each one, so a sync takes less work on the device.

## 0.9.2

- You stay signed in when the system's key store refuses to save a renewed session for a moment. The app saves it again until it succeeds. Before, the next start asked for a new sign-in.
- The OpenPGP library is updated and wipes secrets from memory in more places (rPGP 0.23.1).

## 0.9.1

- A connection that drops while several pages wait for the same key is tried again instead of failing the chapter (proton-sdk 0.18).

## 0.9.0

- Offline copies: save a file or a whole Drive series, pause and continue, over Wi-Fi only unless you allow more. An interrupted download continues where it stopped. The Library has an Offline filter.
- Sync across devices: places, read marks and bookmarks of Drive series travel through your own Drive. It is off until you turn it on in Settings, and the synced files can be deleted there.
- PDF files, imported or from Drive.
- Open in Read: open or share CBZ, ZIP and PDF files from other apps. The app suggests the series name.
- Page turns follow the finger and slide into place. Settings can turn the motion off, and so does the system's reduced motion setting.
- A preview above the page slider, and a grid of all pages.
- Mark chapters, files and series as read or unread. Finished series leave the Shelf and have their own filter.
- The Continue button stays in view on a series, and chapters are grouped by volume. Long strips can be zoomed.
- Faster: pages, covers and scans no longer wait for each other, covers of Drive series are kept on the device, and pages are decoded for the size of the screen and again when zoomed.
- Android: importing files works. In earlier versions every import, the sample comic included, failed with "Permission denied".
- iOS: error messages are readable text.
- New icon.

## 0.4.0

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
