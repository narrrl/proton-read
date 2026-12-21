# Proton Read

A private bookshelf for the books, comics and manga you keep in Proton Drive. Open a shared volume without an account. Take a series on the train. Pick up on a tablet at the same panel or sentence.

**Proposal for 1.0 · Android phones and tablets, iPhone and iPad.** Ship both mobile clients together. Publish a Windows and Linux preview only if the experiment below clears its cost and quality gates. This is a new, unofficial community client in the Rust suite. It supplies no catalog of books.

[Open the interactive design study](design.html) locally in a browser. Try continuing a manga, changing direction, opening a novel and adjusting type. All titles and pages are fictional. The study explores interaction and visual hierarchy. See the [working preview and build instructions](README.md) for implementation status.

## Implementation checkpoint

- **Local reading** has a Rust mixed-release catalog, SQLite import library, UniFFI interface, Compose and SwiftUI clients, and a separate browser test harness. Mobile uses app-private copies with a cover grid, a Continue shortcut, zoom and pan, archive-specific bookmarks, import progress and confirmed series removal. The library stores serialized archive manifests and reconstructs chapter mappings on open.
- **Drive** uses a shared Rust block reader. Android previews account folders, devices and public shares as independent catalogs. iOS still needs the catalog screens.
- **Next gate** is a real Android and iPhone import, kill and resume run plus a live protected share across a volume boundary. Measure cold open, transfer bytes and image memory. Verify removal and import progress on large collections. Measure the cost of rebuilding visible cover thumbnails and test wide spreads next. Live account verification, encrypted saves, sync, EPUB and PDF remain open.

## Product decisions

| From Proton Stream | Decision for Read |
| --- | --- |
| Paste a public share or select Drive folders | Keep both, including protected links. Add a local file picker and Open in Read. No login wall. |
| One tile per series, episodes inferred from names | One spine per series, volumes and chapters underneath. Standalone books never require a series. Users can repair grouping without renaming files. |
| Continue watching and large cinematic artwork | Put the exact next page within one tap. Use intact portrait covers, a copper bookmark and a compact place label. Never reveal an unread panel on Home. |
| Seek and buffer video | Resolve a page or chapter to byte ranges. Warm one turn ahead. Make expensive whole-file opens explicit. |
| Remember audio and subtitle choices | Remember direction, spread pairing and fit by series. Keep text size and margins local to each device. |
| Up next countdown | Offer the next chapter or volume at the end. No countdown, auto-finish on scrub, or unwanted mobile download. |
| Optional metadata providers | Use filenames and embedded metadata by default. Allow an explicit AniList search with editable text, per-series match selection and a clear action. |
| Drive-backed history | Reuse the per-device file pattern with explicit opt-in. Track logical positions, independent bookmarks and deliberate rereads. Keep share secrets on the device. |
| Suite themes and native shells | Match the library. Give the page its own paper and ink settings. Omit the player, TV, casting, CLI and server variants. |

**North star test.** On a fresh install paste a protected folder link, open volume 2 while scanning continues, switch to right-to-left, bookmark a spread and save the volume. In airplane mode kill and relaunch, resume, finish, and see which volume is available next. Reconnect and sync to an iPad with the same source. Separately change a novel's font size and rotate mid-sentence. Neither trip should require hunting for the place again.

## What ships

| Format | 1.0 promise | How it opens |
| --- | --- | --- |
| CBZ / ZIP | JPEG, PNG and static WebP pages, nested folders, ComicInfo.xml, Unicode filenames, ZIP64 subject to limits | Read archive directory first, fetch individual entries. Offer a complete copy for compatible archives that cannot seek efficiently. |
| Image folders | One folder of ordered pages per chapter or volume, same image types | Fetch individual files. Offer folder mode explicitly for ambiguous photo collections. |
| Reflowable EPUB 2/3 | DRM-free prose, navigation, inline images, internal links, footnotes, publisher formatting toggle, selections and in-book search | Stage a complete protected local copy before opening in the native reader. Show size, progress and cancellation. |
| PDF | Unlocked, static pages, outlines where present, page jump, zoom, spreads and bookmarks | Complete local copy, native PDF renderer, bounded tiles. No forms, scripting, editing or OCR. |

Handle local copies and remote sources with the same reader controls. Detect content by signature and structure. Report unsupported formats individually. Keep the rest of the library usable. List skipped pages in a repair sheet with retry and original filename. Never silently omit a broken page from numbering.

**Next, in order.** Investigate CBR/RAR first because existing comic libraries depend on it. Gate on redistribution terms, maintained mobile builds, bounded extraction and solid-archive performance. Then fixed-layout EPUB and vertical Japanese prose, selectable PDF text and search, highlight export, optional new-volume notifications and additional suite palettes. Revisit priority with opt-in tester feedback. Defer MOBI/AZW, CB7, hosted catalogs, social features, OCR and automatic panel detection. No DRM removal, scraping or source file modification.

## Using it

1. **First launch.** Show an open-book mark and three actions, “Add a Drive folder”, “Paste a share link”, “Open a file”. Offer a bundled two-page original sample. Read the clipboard only on paste. Preview the source name, scope, grouping and network policy before adding. Sign-in supports the suite's session restore, verification, authenticator and mailbox unlock flows. Explain unsupported challenges. Local imports copy into app storage after a size check and explain how to remove that copy.
2. **Shelf.** Return here on launch. One large current book, then a short row of other in-progress titles and a grid of recent additions. With no history, lead with recent additions. Hide empty sections. The cover opens details, the primary action resumes, and the position label opens the navigator. Pin or hide a title without losing its place. Keep shelf order still during background scans until refresh.
3. **Library.** Instant local search across title, series, author, artist and filenames, including aliases. Grid and compact list. Combine format, source, status, saved and collection filters, sort by title, last read or added. Show active filters and a clear action. Long press or use the visible menu for multi-select, save, collect and mark read. Settings and Sources live behind the account icon, reachable without signing in.
4. **Details.** Full uncropped cover, title, creators, source, format, description, count and a single Start or Resume action. Expand the current volume, collapse completed ones. A gap between 6 and 8 says “Volume 7 missing”. Offer the next available item explicitly. Show sizes beside save controls. Edit metadata, split, merge, reorder, change cover, or reset overrides from the menu. A single novel goes straight to its contents.
5. **Saved.** Works cold and offline. Separate available items, imports, and the queue. Save a book, selected chapters or a whole series with a size estimate and free-space check. Default bulk transfers to Wi-Fi. Pause, resume, retry and remove per item. An optional “Keep next volume ready” saves one ahead on Wi-Fi. Never evict explicit saves. Removing a download keeps bookmarks and Drive files. Confirm removal of a local-only import.
6. **Sources.** Show last successful scan, added/ignored counts, pending sync, retry and reauthorize. Scan incrementally, preserve the last good catalog on partial failure, and never mark a failed walk as an empty folder. Removing a source previews affected downloads and local history. Offer a separate history erase. Expiry blocks new requests, explains the failure and offers link replacement. Explain at save time that offline copies can outlive a link.

### The reader

Tap the middle to show or dismiss chrome. Top bar has Back, title and Bookmark. Bottom has contents, current position, a draggable navigator and display settings. Dragging previews destinations without changing progress. Release commits once, with “Back to previous place”. A direct page field and labeled Previous and Next buttons give alternatives to gestures. Back dismisses a sheet, then chrome, then returns to the same shelf position. Preserve the system back gesture.

**Comics and manga.** First open uses explicit preference, then embedded direction, then left-to-right with a visible first-use direction picker. Right-to-left means left tap or right swipe advances, the first page sits on the right, and the progress control starts at the right. Mirror navigation only. Never mirror art. Direction and interface language are independent. Double tap toggles fit and zoom at the touched point. Pinch and pan take priority over turns. Require a fresh gesture at the edge to leave a zoomed page.

- Portrait defaults to one page. Wide screens offer two when both remain legible. Keep the cover solo, respect declared spreads, show landscape artwork alone and allow a one-page pairing shift. Preserve the focused page through rotation and split view.
- Long strip mode stacks full-width pages without seams. Decode tall pages in tiles, preserve a normalized vertical anchor, and let users choose a small gap. A strip is always read downward.
- Contents combines chapter list, bookmarks and a thumbnail scrubber. Hide future thumbnails until the user asks for previews. Optional trim is reversible and never affects stored coordinates. The final page offers Finish, Next volume and Back to shelf. A missing offline volume offers “Save when online”.

**Prose.** Default to a paged column, with scrolling available. Choose publisher or reader typography, size, line spacing, margins, ragged or justified alignment and paper. Keep a comfortable 55–75 character measure where space permits. Preview changes in place, pin the first visible sentence and restore after relayout. Support chapter navigation, text search with context, footnote return, bookmarks, highlights and short notes. Build search locally on demand. A bookmark is available even when text cannot be selected. Show chapter and percentage across devices, page counts only for the current layout.

**Accessibility.** Respect system type, reduced motion and high contrast. Provide VoiceOver and TalkBack reading order, meaningful control names, chapter headings, EPUB alt text, page numbers and available page descriptions. Be honest about image-only pages. Announce direction changes once. Support keyboards, switches and page turn remotes through standard next/previous commands. Test large type at 200%, both interface directions and one-handed reach. Use at least 48 dp on Android and 44 pt on iOS for controls.

## Art direction

A quiet reading room in the suite's colors. The repeated shape is a **copper ribbon** tucked into the current cover. Inside the reader it becomes the saved-page mark, with a separate accessible state. Keep the surrounding page still. A wide video banner cropped the artwork and left little room for titles, so the cover and its place label share a compact row. No borrowed backdrops, autoplay, ratings or progress rings on every book.

~~~text
Shelf · phone                    Library · tablet
Shelf                  Search    Shelf  | Library                  Search
┌──────────┐                     Books  | All   Reading   Unread   Saved
│        ▼ │  Glass Harbor       Saved  |
│  cover   │  Vol. 3 · Ch. 14           | [cover] [cover] [cover] [cover]
│          │  Page 42 of 186            | title   title   title   title
└──────────┘  [Continue]                | author  author  author  author
Reading                                 |
[cover] [cover] [cover]          Reader · landscape manga
Recently added                   ┌─────────────────┬──────────────────┐
[cover] [cover] [cover]          │     page 43     │      page 42     │
Shelf     Library     Saved      └─────────────────┴──────────────────┘
~~~

- Use Stream's Proton dark page #100E17, raised #17141F, ink #F4F2FA, muted #AAA4BD, violet #6D4AFF and copper #D69B77. Light page #FAF9FC, ink #1B1340. Resolve contrasting foregrounds with the suite palette. Target 4.5:1 for text and 3:1 for controls. Copper marks reading state, violet marks actions. Use shapes and labels too.
- Inter for navigation and metadata at 14–17, Inter Display at 24–32 for titles. Start prose at 19 with 1.55 line height in a book serif such as Literata, with system fallback and font license review. Paper choices are white, warm paper, charcoal and black independent of the app theme. Keep original comic colors.
- Align to the leading edge. Phone gutters 16, wide 24, cover gaps 12. Fit intact covers in 2:3 slots, bottom aligned, with two caption lines. Use a typographic cloth spine for absent artwork. At narrow widths or large type switch to a list. Tablets get a rail and dismissible contents pane. The page consumes the whole safe reading area when controls hide.
- Transition the selected cover into place over 180 ms, omit under reduced motion. No page curl. Use a short crossfade only for intentional chapter jumps. Show the previous page until the new one is ready with a small cancellable loading indicator.
- Icon brief for the suite's 256-unit SVG grid: violet folded open book with a central negative-space gutter, copper backing and ribbon. Keep the silhouette distinct at launcher size. Supply adaptive, monochrome and iOS artwork plus a simple one-color mark.

## Engineering plan

Use a Cargo workspace with released suite crates, pinned lockfile and no sibling path requirements. Match Stream's initial Android 11+ Compose/Material 3 and iOS/iPadOS 17+ SwiftUI targets. One UniFFI surface for Kotlin and Swift. Build both from the first vertical slice. Rust owns durable behavior, native clients own layout, platform file access, secure storage, accessibility, rendering and gestures.

| Boundary | Responsibilities | First implementation |
| --- | --- | --- |
| read-core | SQLite migrations, search, grouping, library queries, reading sessions, merge rules | proton-base-rs, suite rusqlite version, fixture clock and fake sources |
| read-source | Account and public links, browse, scan, stable identities, revision-aware reads | proton-sdk, proton-drive-rs, proton-drive-tree-rs, proton-auth-rs. A local adapter implements the same interface. |
| read-format | Probe, archive index, page order, embedded metadata, range planning, resource limits | Seekable ZIP reader on bounded workers. Share image manifests between folders and archives. |
| read-app | Commands, events, jobs, cache budgets, downloads, sync, appearance | Tokio, proton-media-rs for range math and coalescing. Evaluate its disk cache separately against the storage policy. |
| read-bridge | Typed records, cancellation, progress subscriptions, opaque publication handles | Generate both bindings in CI. No native credentials, unbounded bitmap arrays or blocking UI calls across the bridge. |
| android/ and ios/ | Navigation, image tiles, text selection, renderer adapters, lifecycle, downloads | Prototype Readium Kotlin and Swift for EPUB, Android PdfRenderer and Apple PDFKit for PDF. Validate against fixtures before committing to dependencies. |

Treat renderer choices as candidates. Prove common locator behavior, offline isolation, accessibility, typography, memory, OS minimums and license compatibility first. If an engine cannot isolate untrusted resources, keep that format gated. No bespoke HTML layout engine. No dependency on Stream's video stack. Port only audited application patterns with attribution. Move truly shared new behavior upstream once a second consumer needs it.

### Index and identify

- Store source, node, revision, publication, series, membership, ordered resource, override, position, annotation, collection, transfer and pending change separately. Index source/node, normalized sort keys and recent activity. Page the catalog. Keep extracted covers out of the main database.
- Key a remote item by stable provider scope and node ID, separate from revision and pathname. Test account and public-link identity across devices. Use an opaque stable mapping for links without exposing their secrets. Deduplicate overlapping roots only with proven matching identities. Local imports have a UUID and a content digest for explicit relinking. Never merge by title alone.
- Rank manual override above embedded OPF/ComicInfo, then filename and nearest meaningful folder. Preserve raw names. Parse “Glass Harbor v03 c014.5”, “Vol 3”, ranges and specials. Sort 2 before 10, preserve decimal chapters, put ambiguous extras in a visible Extras section. A bare year never creates a volume. Respect authoritative spine order. Exclude archive junk. Do not mix sibling series or silently join translations.
- Emit filenames first, lazy-load covers for the viewport, then enrich idle items within network limits. Bound parallel requests per source, coalesce refreshes, back off on throttling and reconcile periodic full scans with change events. Reindex only changed revisions. Invalidate stale offsets and previews together. Keep the pinned revision until replacement is complete.

### Mixed manga releases

Give each series one reading order and two views. **Chapters** is the default when chapter coverage is known. **Volumes** preserves collected editions, covers, extras and a section for standalone chapters. Both share one Continue action. In a volume-only library without chapter labels, default to Volumes. Never require readers to reorganize files.

~~~text
Glass Harbor                           Continue 187
Chapters    Volumes

  185    Volume 20                       Read
  186    Volume 20                       Read
  187    Single chapter                  Next
  188    Single chapter
~~~

**Model the story separately from its files.** A logical chapter belongs to a series and numbering scheme, with a stable ID and original display label. A release is a physical archive or folder in a specific edition and language. A mapping connects each chapter to one or more ordered spans of entries in a release, recording evidence, confidence and any user correction. Keep page-level locators, bookmarks and saved status tied to the exact release and revision. Track chapter completion across equivalent versions. Never count the same chapter twice.

1. Parse outer names first. Explicit volume, chapter and range labels are strong evidence. Interpret a bare trailing number as a chapter only with supporting context such as a run of sibling numbers and a matching series. Ignore years, release groups and fix suffixes. Keep chapter numbering that resets per volume scoped to that volume. Preserve decimals, letter suffixes, specials and omissions.
2. Read ZIP directory names without decoding images. Cache by revision, inspecting the current and adjacent volumes first on Drive. Use explicit chapter folders, page labels like `c176 (v20) - p008` and embedded navigation when available. Group by chapter then natural page order where numbering restarts. A spread named `p184-p185` is one image covering two printed pages. Never depend on ZIP insertion order. Retain covers, front matter and bonus pages even when their labels inherit the nearest chapter.
3. Distinguish **coverage** from **page boundaries**. A file labeled chapters 10–18 may have no jump points. Offer “Open volume” and a way to set starts while reading. For an unlabeled volume show one readable entry and keep singles visible. Offer a one-time “Which chapter follows this volume?” correction for a mixed library. Never interpolate from an average volume length. Conflicting evidence stays visible for review.
4. At a known boundary, offer the next logical chapter even when it lives in a different archive. Within a collected edition keep page turns continuous. Offer volume extras before leaving. Mark gaps only between confirmed compatible neighbors. If coverage is uncertain show “Check order” with filenames and editable mappings. Persist corrections through rescans and sync.
5. On overlap, keep the current release mid-read. For new chapters honor a pinned version, then prefer an available offline copy when disconnected, then the collected edition in the chosen language, then a single. Expose alternatives under “Versions”. Never discard files or silently transfer an exact page to another edition. If a release disappears, offer to restart that chapter in an available version and retain the original bookmark. Keep the saved copy until explicitly removed.
6. Downloads operate on physical files in 1.0. If a chapter requires saving a whole volume, show its name and size before confirmation. Deduplicate queued archives. A newly indexed volume containing only known chapters is a new edition, not new story progress. Only genuinely new chapters enter the unread count.

**Regression fixture for stage 1.** Generate synthetic ZIP directory entries with the following observed structure. Include no personal paths, real pages or links in the repository.

| Input | Expected result |
| --- | --- |
| 20 volumes with chapter counts 7, 9, 9, 9, 9, 9, 9, 9, 9, 9, 9, 6, 9, 10, 11, 10, 10, 11, 11, 11 and 44 bare-number singles 187–230 with plain numbered images | One series, 64 files, 230 distinct numbered chapters. Volume 20 spans 176–186. Finish 186 and offer 187. |
| Volume 20 starts with p008 in ZIP order, p000 near the end, and includes spreads | Start at p000. Each spread appears once. No invented missing pages. |
| Later add a synthetic volume covering 187–196 while reading single 190 | Still 230 chapters. Continue at the exact page in single 190. Offer the collected version for 191. Keep 197 reachable. |
| Remove chapter labels from volume 20 | No invented chapter starts. Show the volume and singles separately until evidence or a manual mapping resolves the boundary. |
| Two translations, repeated local chapter 1, bonus 12.5 and a missing single | No cross-language jumps, no accidental merges, stable bonus ordering and one actionable gap where supported. |

### Opening and saving

1. Resolve an immutable revision and size. Prefer a verified saved copy. Open an opaque session with a generation number. Cancel stale work on a jump or exit.
2. For ZIP, read the tail and central directory, validate offsets and sizes, then request the chosen entry's local header and compressed bytes through the suite block reader. Account for Drive block rounding. Validate integrity before display. Avoid extracting the archive. If a valid file needs a full copy, show the cost first. Reject unsafe inputs outright.
3. Prioritize visible page, adjacent turn, then cover work. Coalesce identical requests. Cancel prefetch on reverse, memory pressure or metered restrictions. Decode at viewport resolution, retain a small neighbor window, and tile zoom regions. Measure peak decoded memory separately from transfer cache. Pass bounded encoded resources or scoped file handles to native consumers.
4. Save downloads through a persistent job with expected revision, size, verified block map and atomic completion. Resume after termination only against the same revision. On disk full keep completed books intact and show required space. Test foreground completion on both OSes. Treat background time as opportunistic and show paused jobs when suspended. Mark Available only after an offline open check.
5. Keep disposable cache, explicit saves, temporary renderer files and local originals separate. Start with a 256 MiB disposable budget, adjustable and clearable. Never use cache eviction to delete user data. Show a storage breakdown. Defer whole-book text indexing until requested.

### Keeping a place

| Publication | Durable locator | Recovery after change |
| --- | --- | --- |
| Archive, folder, PDF | Revision, stable page reference, ordinal, normalized viewport focal point and strip offset | Match the entry or page identity, otherwise offer the closest ordinal with preview and retain old position. |
| EPUB | Spine href, fragment or text position, short surrounding quote, resource progression and total progression | Match fragment and quote, then nearest progression with a visible fallback. Never sync a rendered page number. |

Save after a settled turn, scroll pause, bookmark, explicit jump and on background. Persist locally before scheduling upload. Preview scrubs and prefetch never count. Separate current place, furthest point, finished state and reading pass. Mark unread or reread starts a new pass intentionally. Reopening an old bookmark cannot erase completion.

Use a dedicated proton-read device namespace in the user's Drive, separate from Stream. Sync is optional even when signed in. Pull before first push. Each installation writes only its own versioned snapshot with a monotonic counter, known peer counters and per-record changes. Retry idempotently on reconnect, foreground, session close and Sync now. Keep unsupported future schema data intact and pause writes on incompatible versions.

- Sync places, status, bookmarks, notes, highlights, collections, manual corrections, series preferences and selected account folder references. Exclude passwords, public URLs, local paths, file bytes, device display choices and caches. Re-add public links on another device to attach matching history. Keep guest and signed-in libraries separate unless the user imports state.
- A causal successor wins. Concurrent conflicting positions keep both and ask “Continue here or on iPad?” with chapter and page. Never yank an active reader to a remote position. Merge annotation IDs independently, keep both concurrent note edits, retain deletion markers until active peers acknowledge them. Support retiring a stale device and require a fresh pull if it returns.
- Test two offline writers, clock skew, intentional rewind, delete versus edit, sign out during transfer and corrupt snapshots. Offer local history clearing and a separate confirmed synced reset with a generation marker so stale peers cannot repopulate it.

### Privacy and resilience

No analytics, ads or remote resources embedded in books. Allow provider artwork only after an explicit match and cache it locally. Allow only local publication resources, disable author scripts, reject unsafe navigation, confirm external links and isolate each publication. Disable XML external entities and archive path traversal. Cap entry count, decoded pixels, expansion, CPU time and metadata bytes before allocating. Reject nested archives, symlinks, overlapping entries and encrypted archives. Fuzz parsers and cancellation with synthetic inputs.

Use suite session handling with Keystore/Keychain-backed secret stores. Keep catalog and copies in private app storage, exclude sensitive files from backup, protect saved content with device-bound keys via reviewed libraries, and scope any necessary plaintext staging to a reading session with startup cleanup. Document residual exposure of thumbnails, index and renderer files on unlocked devices. Redact links, filenames, quotes, credentials and identifiers from logs and diagnostics. Verify with a network trace and log inspection. Offer an app-switcher privacy cover and biometric lock after core flows are stable.

Sign-out cancels tasks, closes renderer handles, clears account secrets, account data and staged copies after warning about unsynced changes. Keep unrelated local imports separate. Never delete originals from Drive. Document exactly which sync files Read writes and how users can remove them.

## Delivery sequence

Each row ends in a demonstrable build. These are dependency gates, with estimates deferred until the first device measurements.

| Stage | Work and exit test |
| --- | --- |
| 0 · Prove the hard parts | Scaffold both mobile apps and Rust CI. On a real phone of each family, open a remote CBZ near the end and log bytes fetched. Reflow the same EPUB across platforms, round-trip a quote, block remote loads and render a large PDF. Record engine, license and memory decisions. |
| 1 · Walking reader | Paste a share, list titles incrementally, read one CBZ on both platforms, change direction, kill, resume offline after saving. Add a local sample and regression tests. This is the first contributor milestone. |
| 2 · Illustrated library | Add account folders, protected links, local import, image folders, grouping repairs, search, saved queue, spreads, strip mode and tablet layouts. Complete the airplane-mode trip. |
| 3 · Books | Finish EPUB and PDF, contents, type controls, bookmarks, highlights, notes and accessible navigation. Pass cross-layout position tests and malformed file suite. |
| 4 · Private beta | Add opt-in sync, device management, offline conflicts and upgrade tests. Run a small reading diary study with prose, comic and manga readers. Fix lost-place and surprise-download reports before polishing animation. |
| 5 · Release candidate | Freeze schema and strings, audit dependencies and disclosures, run signed install and upgrade rehearsals, publish compatibility matrix, screenshots and recovery guide. Both mobile platforms pass the same journeys. |

**First issues in order.** Create the workspace and bridge with a fixture-only shelf. Check in a generator for original sample publications and expected locators. Build a byte-counting fake source with cancellation. Implement ZIP tail and one-page fetch. Wire a public share to it. In parallel with the archive work, run both native renderer trials. Record a go/no-go for each format and the desktop experiment in short decision records.

### Quality gates

Provisional targets, to be measured in release builds on named midrange Android hardware and the oldest supported test iPhone. Record p50/p95 over 30 runs, cold and warm separately. Use reproducible fixtures, a 30 Mbps / 80 ms simulated connection and a separate offline run. Publish regressions with device, file size and cache state.

| Check | Release target |
| --- | --- |
| Shelf with 10,000 indexed items | Cached shelf interactive within 1.5 s p95 from process start. Local search returns first window within 150 ms p95. |
| 300 MiB CBZ, small directory, 1 MiB target page | Already authorized cold open within 5 s p95. A jump to page 150 reads only directory, header, target and bounded neighbor blocks. Assert request traces. |
| Page turns and reflow | Prefetched turn within 100 ms p95, saved open within 1 s p95. Preserve the same paragraph or focused page after font change, rotation and process restart. |
| Stress | 500 turns, rapid jumps, 30,000-pixel strip and large PDF with no termination or sustained memory growth. Set per-device memory ceilings from stage 0. |
| Reliability | No silent lost bookmarks, stale account data, unrequested full transfers or network dependency for saved books. A crash at each download commit step is recoverable. |

Run Rust formatting, clippy, unit, migration, property, archive fuzz smoke and integration tests on pull requests. Generate and compile both bindings. Run Compose and SwiftUI navigation tests plus screenshot baselines for phone, tablet, light, dark, large type, RTL and offline states. Nightly test high latency, revoked links, changed revisions, low storage and interrupted upgrades. Keep live Drive smoke tests separate with disposable data and protected credentials. Never require a personal account for contributor tests.

### Publishing

- **Repository.** Propose MIT for original work, verify dependency and font terms, preserve upstream notices, maintain a license inventory and review name and icon before distribution. Provide README, unofficial affiliation notice, CONTRIBUTING, SECURITY, privacy policy, architecture notes, supported formats, changelog, issue templates and a sample library with documented rights. Localize strings from day one. Ship English first with translation tooling.
- **Android.** Start arm64 hardware and x86_64 emulators. Produce a signed APK with checksums for GitHub Releases and a signed AAB for Play testing. Use a distinct application ID and protected signing workflow. Test file intents, update continuity, backup exclusions, edge-to-edge and background transfer behavior.
- **iOS/iPadOS.** Build device and simulator artifacts on macOS. Target TestFlight then App Store with signing, entitlements, privacy disclosures, reviewer demo library, Files import and iPad multitasking tests. Offer a clearly labeled user-signable IPA following Stream if feasible. Store enrollment, credentials, actual submission and review are external milestones. Confirm current store requirements at release time.
- **Release operations.** Version mobile apps and schema together. Protect release tags and signing secrets, attach checksums, dependency inventory and build instructions. Rehearse upgrades from the previous beta. Roll out gradually, pause on data loss, retain recovery exports and ship forward fixes for irreversible migrations.
- **Windows/Linux decision.** Timebox a shared desktop trial to five engineering days after stage 0. Try Stream's egui shell over read-app with keyboard, mouse zoom and secure credential storage. Require both OS builds to open the same CBZ, restore progress and show a viable maintained EPUB/PDF renderer path with acceptable licenses and packaging. Stop if a new layout engine, separate sync implementation or major UI fork is needed. A successful trial earns a later preview with Windows portable ZIP and Linux tarball, clearly labeled for format gaps. No desktop dependency on the mobile launch.

## Local reference points

Baseline reviewed against proton-stream b990ac9 and proton-rs 4c33636. See Stream's [architecture](https://github.com/narrrl/proton-stream/blob/b990ac9/docs/ARCHITECTURE.md), [sync behavior](https://github.com/narrrl/proton-stream/blob/b990ac9/docs/ACCOUNT_AND_SYNC.md), [design tokens](https://github.com/narrrl/proton-stream/blob/b990ac9/docs/DESIGN-TOKENS.md), [Android](https://github.com/narrrl/proton-stream/blob/b990ac9/docs/ANDROID.md) and [iOS](https://github.com/narrrl/proton-stream/blob/b990ac9/docs/IOS.md) guides and the [shared Rust crates](https://github.com/narrrl/proton-rs/blob/4c33636/README.md). These are implementation references. All Read features, benchmarks and distribution channels above are proposed.
