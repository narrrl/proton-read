# Proton Read

An unofficial community reader in development. See the [product plan](PLAN.md) and [original design study](design.html). The mobile preview imports CBZ and ZIP files into a private library. The desktop development reader supports local folders and an experimental Proton Drive visitor session. Android 0.2 adds experimental Drive sign-in, public shares, streaming and optional AniList matches. The iOS app has the same Sources tab for Drive sign-in and public shares, still unverified on a device. Reading progress stays on each device.

## Android catalogs

1. Open the **Sources** tab whenever you want to connect. For a device backup choose **Sign in to Proton Drive → Browse Drive and devices**, select the device (for example **nthinkpad**), then **Documents → manga → Add this folder**. The device folder must already be backed up to Proton Drive. An authenticator code and separate mailbox password are supported. Security-key-only login is unavailable.
2. For a guest catalog choose **Add public share** and paste the full Proton Drive link including its fragment. Enter the custom password if needed. No account is required.
3. Give each folder or share a distinct name. Choose a source, or **View in Library** from its menu, to filter the Library by it. Without a filter the Library combines all sources while keeping identically named series separate. **Scan for changes** in the source menu rescans manually. A failed or empty scan keeps the previous catalog.
4. Put one series per folder. Scanning lists files recursively and groups archives by their immediate parent folder. **Files** lists volumes first, then loose releases. **Chapters** includes recognized singles and adds chapters found inside opened volumes. A collected version takes priority for duplicate chapter numbers. Files remains available for choosing a specific edition.
5. Opening a remote archive reads the ZIP directory, optional ComicInfo.xml and requested images through whole Drive blocks. Blocks go through the same engine as Proton Stream: a 96 MiB memory ring, read-ahead of four blocks while you read forward, and a 1 GiB on-disk block cache beside the catalog database, so reopening a volume needs no download. Signing out or removing a source deletes the cached blocks. Small archives can fit in one block. The shelf can fetch Drive thumbnails. Remote reading needs a connection and skips full-file manifest verification. Use trusted sources.

**Metadata** works on local imports on both platforms and on Android Drive titles. **Search AniList** sends the editable search text to AniList. Review the results and tap **Use this match** to save credits, description, genres, publication details and a cover when available. This allows requests to AniList’s image host, which can see your IP address and the requested image. The app caches successful cover downloads. **Clear AniList match** removes the selection and cached cover. There is no automatic title lookup or upload of files or reading history.

Android Keystore protects the saved account session, key passphrases and share secrets. Catalog details, filenames, matches, bookmarks and progress use app-private SQLite without additional encryption. Removing a catalog clears its local records. Signing out clears account catalogs while retaining public shares and imports. Neither action modifies Drive. Live account, guest share and provider flows still need device testing.

## Mobile imports

The [Android Compose app](android/app/src/main/java/io/narl/protonread/MainActivity.kt) and [iOS SwiftUI app](ios/ProtonRead/ProtonReadApp.swift) use the same [UniFFI bridge](crates/read-bridge/src/lib.rs) and [Rust library](crates/read-app/src/lib.rs). Both are development builds. Allow space for a full local copy of each archive.

1. Tap **+** on the Shelf, choose **Import files** and enter a series name. Choose one or more trusted CBZ or ZIP files for that series and language. To add more later, use the same series name. Duplicate filenames are skipped.
2. Select a cover to open its details. Long-press a cover for Resume and Remove. Covers use the first image of the first sorted archive. **Chapters** opens the preferred edition and marks read chapters with a check and the current one with a copper ribbon. **Volumes** lets you choose a particular archive, including releases with unknown chapter boundaries.
3. Choose **Start reading** or select a chapter. Swipe right or tap the left side to advance in RTL mode. Swipe left or tap the right side to advance in LTR mode. Tap the center to show or hide the controls. Hidden controls give the page the whole screen. Drag the slider to preview a page number and release to jump; the notice that follows offers a way back. At the end of a file an end card names the next volume or chapter. At a known gap, choose the next available chapter from Contents.
4. Pinch or double-tap to zoom, then drag to pan. Double-tap again to fit the page. Zoomed taps and pans cannot advance the page.
5. Tap the bookmark icon while reading, then **Contents → Bookmarks** to revisit a page. Tap the copper bookmark on a saved page to remove it. Bookmark locations stay with their original file if a collected edition arrives later.
6. Reopen the app and tap **Continue** on the Shelf. The most recent book leads the Shelf, other books in progress follow under **Reading**, and unread series appear newest first. SQLite stores each imported archive's index, the last decoded page and reading direction. Adding an overlapping volume preserves the active file. Browser history and mobile history are independent.

On an empty Android shelf, **Try the eight-page sample comic** creates an optional eight-page comic on the device. It combines two chapters in one volume with a third in a separate archive. Use **Open files** for your own books.

### Display and settings

The **Display** button in the reader chooses the direction, **Pages** or **Long strip**, one or two pages at a time and the page background. Long strip mode stacks the pages of one file and is remembered per series. **Auto** shows two pages side by side in landscape on wide screens. Covers and landscape pages stay single. In right-to-left reading the earlier page sits on the right. Art is never mirrored.

**Settings** holds the app theme (dark, light or system), the direction for new series, the default page layout and background, the long-strip gap, and edge taps. Android also offers volume-key page turns. Arrow keys and page keys always turn pages on Android, following the reading direction. The screen stays on while a page is open unless you turn that off. These settings stay on the device. Reading positions and bookmarks are stored with the library as before.

Mobile imports are local only. **Remove series** asks for confirmation before removing all imported copies, bookmarks and progress for that series. Original files stay outside the app. Do not rely on the preview as your only copy.

### Building

Use Rust 1.96+ and the default Cargo target directory. Run from the repository root. Generated bindings and binaries stay out of version control.

- **Android 11+** requires JDK 17 or 21 (Gradle 8.14 does not run on newer JDKs, so set `JAVA_HOME`), Gradle 8.14.x, SDK 36, Build Tools 37, NDK 30 and cargo-ndk. Install Rust targets with `rustup target add aarch64-linux-android x86_64-linux-android`. Set `ANDROID_HOME` and `ANDROID_NDK_HOME`. Run `scripts/mobile.sh android` with `GRADLE` set to the Gradle executable if it differs from `gradle8`. The output is `android/app/build/outputs/apk/debug/app-debug.apk`. The debug build is `io.narl.protonread.debug`, named Proton Read Debug, so it installs beside the release instead of conflicting with it. Run the script again after Gradle clean to regenerate bindings and libraries.
- **iOS 17+** requires macOS, Xcode, XcodeGen and `rustup target add aarch64-apple-ios aarch64-apple-ios-sim`. Run `scripts/mobile.sh ios` for an unsigned Apple Silicon simulator build. Device signing is separate. CI builds the simulator app and the device `.ipa` on every push to main.
- **Test builds:** every run of the Check workflow, on main, a pull request or by hand on any branch, keeps the debug APK and the unsigned `.ipa` as artifacts for 14 days.
- **Android reader tests** run with `cd android && gradle8 --no-daemon testDebugUnitTest` after generating the Android bindings. They run locally under Robolectric and require no phone.
- **Bindings alone** can be generated with `scripts/mobile.sh bindings` on Linux or macOS.
- **Signed Android release:** `scripts/build-signed-android.py` builds `android/app/build/outputs/apk/release/app-release.apk` with the key in `~/Keys/proton-read` (`release.json` and `release.p12`, both mode 600). `scripts/mobile.sh ipa` builds an unsigned `.ipa` in `dist/` on macOS.
- **Patched crates:** `vendor/` holds a copy of rPGP with a faster S2K loop, applied by `.cargo/config.toml`. See `vendor/README.md`.
- **Branding:** edit `images/logo.svg`, then run `scripts/render-branding.py` (requires `rsvg-convert` and ImageMagick). It renders the Android adaptive and monochrome icon, the in-app mark and the iOS app icon. The generator is Proton Stream's, with a `read` target added.

### Releasing

Set the version in `Cargo.toml` and in `MARKETING_VERSION` in `ios/project.yml`, and add a `## <version>` entry to `CHANGELOG.md`. Then tag the commit on main with `v<version>` and push the tag. The Release workflow checks that the versions agree, runs the Rust checks, builds the signed APK and the unsigned `.ipa`, and publishes both with `SHA256SUMS` and the changelog entry. The Android version code follows from the version: major × 1,000,000 + minor × 1,000 + patch. Run the workflow by hand to rehearse a release without publishing.

### Android TLS smoke test

With the debug app installed, run `adb shell am instrument -w io.narl.protonread/.DriveTlsCheck` on a test device. This restarts the app process and checks the public Drive API host without opening the vault or sending a login request. Any HTTP response from the Rust probe confirms that TLS completed. The separate legacy check reproduces the older Android companion’s extra PKIX pass for comparison.

The [Android verifier](android/app/src/main/java/org/rustls/platformverifier/CertificateVerifier.kt) implements the JNI contract for rustls-platform-verifier 0.6.2. Android validates the chain and rustls verifies the hostname. Android 16 and later can take stapled OCSP data directly. Older devices use an explicit PKIX checker for supplied status data. Recheck the JNI method and result fields when upgrading rustls-platform-verifier.

### Android device browser regression test

On a signed-in debug device, `adb shell am instrument -w io.narl.protonread/.DriveBrowseCheck` restarts the process and lists My files and Devices twice through the normal saved session. The result reports only a status. It never adds catalogs or opens files. This exercises the cold and warm lookup paths from an Android coroutine thread. The Rust bridge runs SDK operations on a dedicated thread because the outer future of Tokio’s `block_on` runs on its caller’s stack.

## Desktop preview

Use Rust 1.96 or later. Give the preview **one folder containing one series, one language and one numbering scheme**. It reads files directly in that folder, without recursion. Keep separate translations in separate directories.

```sh
cargo run --locked -p read-local -- serve "$HOME/Documents/manga/Glass Harbor"
```

Open the temporary URL printed in your terminal. The preview listens on 127.0.0.1 port 8765. Keep that URL private. Stop the process with Ctrl+C. Restart it to rescan after adding files.

- Choose **Chapters** for a continuous sequence or **Volumes** to open a particular file, including releases with unknown boundaries. Search by number or filename. Choose a version beside a chapter when multiple releases contain it.
- Use the left edge or left arrow to advance in manga mode. Choose **RTL** to switch to left-to-right. Previous and Next work in either mode. Escape returns to the list.
- A successful page load saves the filename, entry name and direction in this browser's local storage under the series folder name. Same-named folders share that slot. Clearing site data removes it. No archive is extracted or modified.
- A new collected edition becomes the default for a fresh chapter. Continue stays on the last opened page if that exact file and entry still exist. Choose a chapter manually to cross a detected gap.

For a machine-readable catalog without a server, run

```sh
cargo run --locked -p read-local -- scan "$HOME/Documents/manga/Glass Harbor" > catalog.json
```

The JSON contains filenames and page names. Keep it private. Chapter versions point to a zero-based release index and a half-open range of sorted image indices. A spread occupies one index. Unassigned files appear in `unresolved`. Skipped archives are reported on stderr.

## Experimental public shares

The optional desktop feature reads a Proton Drive public file or one folder of archives through the suite SDK. For a trusted share, run the following in Bash. The two hidden prompts take the full share URL including its fragment, then an optional custom password. Press Enter for no password.

```bash
read -rs -p 'Share URL  ' link && echo
read -rs -p 'Password  ' password && echo
printf '%s\n%s\n' "$link" "$password" | cargo run --locked -p read-local --features drive -- share
unset link password
```

Open the loopback URL printed after indexing. Link credentials stay out of command arguments and the client skips browser progress storage for these sessions. The adapter opens each archive revision to read its directory, then fetches whole Drive blocks on demand. Indexing many small files may transfer most of their contents. There is no background refresh, nested folder traversal or offline persistence. The SDK's partial reads skip full-file manifest verification. Use only material you trust. Synthetic block reads are tested. Live public shares still need an end-to-end check.

## Scope

- [read-core](crates/read-core/src/lib.rs) reads the ZIP directory through a seekable input. It sorts numeric runs, recognizes chapter and volume tokens in names, infers bare chapter numbers from matching siblings, and indexes JPEG, PNG and WebP entries. It opens individual page bytes on demand. A successful scan does not verify every image.
- [read-local](crates/read-local/src) is a development harness with a browser reader. Use trusted archives. The preview limits entry count and per-image bytes but has no full resource sandbox, decoded-pixel budget or persistent index. It reopens the ZIP for each page.
- Name-based inference can be wrong. Explicit ranges without boundaries, mixed labeled and unlabeled pages, and repeated chapter numbers across different volumes are left for review. No manual mappings, sync, EPUB or PDF yet.

## Verify

```sh
cargo fmt --all --check
cargo test --locked --workspace --features drive
cargo clippy --locked --workspace --features drive --all-targets -- -D warnings
```

The [regression tests](crates/read-core/tests/series.rs) generate small in-memory archives. No real manga or account credentials are needed.
