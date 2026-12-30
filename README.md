<img src="design/banner/banner.png" width="100%" alt="Moult: see what fills your disk, and shed what’s safe to lose">

A Windows disk space app for developers. It shows what is using space, what is
safe to remove, and what it costs to get back.

> Early version. It deletes files for good, so read the review list before you clean.

Moult is free. If it saves you time or space, you can buy me a coffee:

<a href="https://buymeacoffee.com/acejvszkeo"><img src="https://cdn.buymeacoffee.com/buttons/v2/default-yellow.png" alt="Buy Me a Coffee" height="40"></a>

## What it does

- **Dashboard:** what can go, this PC's disks, network mounts and your servers, on one page.
- **Folders:** a tree and a zoomable map of the whole drive, filling in as it is read. Works for
  USB drives too, and for mapped network drives, which are view only.
- **Biggest files:** the 200 largest files on the drive. Tick as many as you like and remove
  them together. Mailboxes, databases and app files are labelled "Check first".
- **Dev caches:** `node_modules`, `.next`, `target`, `bin`/`obj`, npm, Cargo, Gradle,
  NuGet, Playwright and more. It knows about 25 languages and tools, from C++ and PHP to Unity.
- **Old projects:** build folders in projects you haven't touched for 1, 3, 6 or 12 months. If you
  turn it on, Moult checks when you sign in to Windows and asks you about them, at most once a week.
- **Watching:** if you turn it on, Moult stays by the clock and tells you when a drive runs low or fills
  quickly, and when Docker or old projects have something to clear. It never deletes by itself.
  It never deletes by itself.
- **Settings:** turn off any built-in rule, or add your own folders and folder names to treat as
  build output.
- **Git:** compares every repository in your project folders with its live remote. Shows
  which are safe to remove, which hold work that exists only on this PC, and which project
  folders aren't in Git. Push, remove build files or remove repositories, one or all at once.
- **Docker:** images, volumes, build cache, and the free space trapped in Docker
  Desktop's virtual disk. Remove what you don't need, then compact the disk: Moult stops
  Docker, shrinks the disk and starts everything again.
- **Windows:** the page file, hibernation file and Recycle Bin, with safe ways to shrink them.
- **User profiles:** removes people who no longer use the PC. Windows does the removing, so its records,
  their files and their local account go together. Needs an administrator.
- **Apps:** folders show which app they belong to, with a link to its uninstaller.
- **Clean:** tick items, review them, then delete.
- **Right-click** anything to open it in Explorer, copy its path, move it to the Recycle
  Bin or delete it for good.

Every item has a label:

| Label | Meaning |
|---|---|
| Rebuilds itself | The next build or run makes it again |
| Needs a download | It comes back, but has to be downloaded |
| Check first | It may hold something you can't get back. Never added in bulk |
| Leave alone | In use |
| Needs a compact | Empty space inside Docker's virtual disk |

### Servers

Add any server you can reach over SSH, such as Linux, macOS or a storage box. Moult shows its
disks, folders, biggest files, and known caches and logs. Nothing is installed there, and nothing
can be deleted until you allow it.

**Cleaning** is off for every server until you choose "Allow cleaning". You can then remove caches,
unused Docker images, build cache, and files or folders you pick. Moult shows the exact commands and
asks you to type the server's name first. There is no Recycle Bin on a server, so it's final.

It refuses system folders, known databases, container storage, keys, other disks, folders that a
container uses, and anything a program has open. An account that isn't the administrator can't see
what other people's programs have open. Proxmox hosts, storage boxes and macOS stay view only.

You sign in once with a password or key file, which isn't saved. Moult then uses a key of its
own, encrypted for your Windows account. Removing the server from Moult takes that key off again.

## How it stays safe

- A folder's name is never enough. A matching project file must sit beside it, and Git
  must ignore common names such as `build` and `dist`.
- Folders with files committed to Git are always "Check first".
- Each item is checked again just before it is removed, and skipped if it changed.
- A folder with open files is skipped whole, not half deleted.
- Links are removed, never followed.
- Windows, installed programs, your main profile folders, Docker's data, Git history, SSH keys
  and saved sign-ins can't be deleted, by right-click or by ticking.
- Where a tool has its own clean command, such as `npm cache clean`, Moult runs that.
- Files that `node_modules` shares with the pnpm store are counted once.

## Install it

Download the newest `Moult_…_x64-setup.exe` from
[Releases](https://github.com/garethcheyne/moult/releases/latest) and run it. It installs for your
account only, so it needs no administrator. Windows may warn about an unknown publisher, because the
installer has no Windows code signing certificate yet.

**Portable copy:** to run Moult without installing it, download `Moult_…_x64-portable.zip`, unpack it and
run `Moult.exe`. It keeps its settings in `Moult data` beside it. It can't check old projects at
sign-in, and you update it by unpacking the newer zip over it. Keys for servers only work in the
Windows account that made them. It needs Microsoft Edge WebView2, which Windows 11 has.

Moult looks for a newer version when it starts, and installs it only when you say so. You can turn
that off under Help > About. Each update is signed, and Moult refuses one that isn't.

## Build it

You need Windows, [Rust](https://rustup.rs), Node.js, pnpm and the
[Tauri prerequisites](https://v2.tauri.app/start/prerequisites/).

```sh
pnpm install
pnpm tauri dev      # run it
pnpm release        # make an installer
```

The installer lands in `target/release/bundle/nsis`.

After changing dependencies, run `node scripts/licences.mjs` to update the licence lists.

Tests:

```sh
cargo test --workspace
pnpm test
```

To print a scan as text, without the window:

```sh
cargo run -p moult-scan --example report -- C:\path\to\projects
```

## Release it

1. Write what changed under `Unreleased` in [CHANGELOG.md](CHANGELOG.md), and push it to `main`.
2. On GitHub, open Actions > Release > Run workflow, or run `gh workflow run release.yml`.

The workflow picks the version, tests, builds, signs and publishes. Versions are
`yyyy.mm.dd.build`, such as `2026.12.30.1`. Untick "Publish" to only test and build.

Updates are signed with the repository secret `TAURI_SIGNING_PRIVATE_KEY`. Its public half is in
`src-tauri/tauri.conf.json`. **If that key is lost, installed copies can't be updated again**, so
keep a backup of it. A fork needs its own key and its own address there.

## Layout

| Folder | Contents |
|---|---|
| `crates/moult-scan` | Finds and labels things. Only reads |
| `crates/moult-clean` | The only code that deletes, here or on a server |
| `crates/moult-remote` | Servers over SSH. Changes only its own key there |
| `src-tauri` | The window and its commands |
| `src` | The React interface |
| `design` | Logo, installer artwork and the original mockup |
| `scripts` | Builds the installer, versions, icon and licence lists |

## Not built yet

- Folders that need administrator rights to read

## Licence

© 2026 err403.com. Open source under the MIT licence: see [LICENSE.txt](LICENSE.txt). The other
software in Moult keeps its own licences, listed in
[THIRD-PARTY-LICENCES.txt](THIRD-PARTY-LICENCES.txt), which is installed with it.
