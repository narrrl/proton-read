# Privacy

Proton Read has no server and no account with its developer. There is no telemetry, no crash
reporting and no update check. This page lists what goes where.

## Connections

| To | What | When |
|---|---|---|
| Proton | Requests for your account's Drive and the shares you added | When you use a Drive source |
| Proton's verification page (`verify.proton.me`) | What that page asks for | Only if Proton asks for it while signing in |
| AniList | The search text you entered | Only when you tap search under **Find metadata** |
| AniList's image host | A request for one cover, which shows it your IP address | Only after you choose a match |

## What the app writes to your Drive

Nothing, unless you turn on sync. With sync on, it creates:

- a device named `proton-read`, listed beside your computers in Drive,
- a folder `reading` in it,
- one `.json` file per installation, named with a random id.

Each file holds, for Drive series only: your place, reading direction, read marks, finished series
and bookmarks, each with the time it changed. Series and files are named by their Drive ids. File
names, titles, share links, passwords and imported files are not in it. The files are end-to-end
encrypted like any other file in Drive.

An installation writes only its own file. A file that has not changed for 90 days is merged and
moved to the trash. **Settings → Delete synced data** moves all of them to the trash.

Your comics are never changed, moved or deleted.

## What stays on your device

| What | Protection |
|---|---|
| Your Proton session, key passphrases, share links and their passwords | Encrypted with a key in the Android Keystore, or in the iOS Keychain for this device only |
| Catalogs, file names, places, bookmarks, AniList matches | The app's private storage, not encrypted by the app |
| Recently read blocks of Drive files, up to 1 GiB, and covers | The app's private storage, **decrypted** |
| Offline copies and imported files | The app's private storage, **decrypted** |

The app's private storage is protected by the system: other apps cannot read it, and it is
encrypted while a phone that has a screen lock is switched off. None of it is included in system
backups.

Your password is used to sign in and is not kept.

## Removing it

- **Clear cache** in Settings deletes cached blocks and covers.
- **Remove** on a source deletes its catalog, places, bookmarks, cached blocks and offline copies.
- **Sign out** does the same for all folders of your account. Shares and imported files stay.
- Uninstalling the app deletes everything on the device. Sync files stay in your Drive until you
  delete them.

An offline copy of a share stays readable after the link has expired, until you remove it.
