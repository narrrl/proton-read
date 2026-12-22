# Architecture

```text
Android (Compose)          iOS (SwiftUI)
          \                 /
           read-bridge (UniFFI)
          /                 \
     read-app            read-drive ── proton-drive-rs, proton-media-rs
          \                 /
              read-core
```

| Crate | Does |
|---|---|
| `read-core` | Reads a ZIP directory, recognizes volume and chapter numbers, and builds one catalog from the files of a series. Knows nothing about storage or network. |
| `read-app` | The library of imported files: SQLite, places, read marks and bookmarks. |
| `read-drive` | Sign-in, sources, scanning, reading through Drive blocks, offline copies, sync and AniList. |
| `read-bridge` | The interface both apps use, with the threads behind it. |
| `read-local` | A development reader for the browser. Not shipped. |

## Reading a page from Drive

A Drive file is a list of blocks of up to 4 MiB, each decrypted on its own. A ZIP archive has its
directory at the end. Opening a volume therefore reads the last block and the blocks the page lies
in, not the file. `proton-media-rs`, the engine of Proton Stream, keeps recent blocks in memory and
up to 1 GiB of them on disk, and reads ahead while you go forward. The parsed directory stays in
memory as long as the archive is in use.

A PDF cannot be read that way with the system's PDF renderers, so it opens from an offline copy.
Rust stores and counts its pages; `PdfRenderer` and `CGPDFDocument` draw them.

## Work does not queue behind other work

Each kind of work has its own threads in `read-bridge`: the page on screen, pages read ahead,
covers, the catalog and account, and downloads. The two apps decode images in matching lanes.
Shared state is behind short locks that are never held across a request. A lock that work holds
shared, and that signing out or removing a source takes alone, makes sure nothing is written back
after a wipe.

## Offline copies

A copy is written block by block to a `.part` file and renamed when complete, so its length says
where to continue. Copies are keyed by the file's revision. They open through the same reader as
Drive blocks, from a file instead of the network.

## Sync

Drive cannot merge files, so each installation writes only its own and reads the others. Every
place, mark and bookmark is a register: a key, a value and the time it was set. The newest time
wins, which makes merging independent of order. Keys use Drive node ids, which are the same on
every device. Entries dated later than their file's upload are treated as written at the upload,
so a clock running ahead does not win forever.

## Storage

Both databases carry a schema version and upgrade in steps. Places are stored by file and page, not
by chapter number, so a new volume that covers the same chapters does not move them.
