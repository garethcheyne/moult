# Moult

A Windows disk space app for developers. WizTree shows what is big; Moult also
shows what is safe to delete and what it costs to get back.

## Status (2026-12-30)

- The owner agreed to the name Moult and said to start building.
- **Working:** a desktop app that reads the whole drive (folder tree, map and biggest
  files, filling in live), finds dev caches and Docker storage, and cleans build folders
  and caches. A right-click menu opens, recycles or deletes anything. Biggest files can be
  ticked and removed together. Folders show which app they belong to, with its uninstaller.
- **Dashboard:** the first page. Physical disks, network mounts and servers are kept apart, as the owner asked.
- **Old projects** (`Tidy.tsx`, `tidy.rs`): build folders in projects untouched for 1 to 12 months. An optional
  sign-in check (`--tidy`, in the user's Run key) asks at most once a week, for 1 GB or more. It only asks.
- **Watching** (`watch.rs`, `Watching.tsx`): an optional icon by the clock (`--tray`, in the same Run line as `--tidy`, never both).
  Free space every 5 minutes, Docker daily, old projects weekly while the PC is idle. It only tells, in the prompt window.
- **User profiles** (Other tools): removes people who left, through Windows' `DeleteProfile`, then `NetUserDel`
  for local accounts. Only `moult.exe --users`, a separate administrator window, can remove. Its real test makes
  and removes users, so it runs only on GitHub's throwaway PC (`MOULT_USER_TEST=1`), never on the owner's.
- **Settings:** built-in rules can be turned off, and the user adds folders or names to treat as build output.
- **Text size:** `text.rs` zooms the whole window (Small to Extra large), as the sizes in `styles.css` are fixed. Check a new
  layout at Extra large in the smallest window: 760 × 560 there is only 585 × 431 to the page.
- **Problem log:** off by default, and only failures, never activity: the owner chose both. `crates/moult-scan/src/issues.rs` writes and
  removes names; `src-tauri/src/issues.rs` makes the zip; the interface calls the backend through `invoke` in `src/issues.ts`, which notes errors.
- **Portable copy:** the same program with `portable.txt` beside it (`portable.rs`). Settings go in `Moult data`
  there. No sign-in check, and no self-update: it opens the download page.
- **Drives:** lists fixed, USB and mapped network drives. Network drives are view only (the guard
  refuses them), and USB drives have no Recycle Bin, so only "Delete for good" is offered.
- **Docker:** removes build cache, unused images and volumes, and compacts its disk. The
  owner's disk went from 159 to 68 GB in 71 seconds on 2026-12-30, with 38 containers.
- **Git page:** compares repositories with their live remotes, pushes, and removes synced ones.
- **Windows page:** shrinks the page file, turns hibernation off, empties the Recycle Bin.
  The first two need an administrator. The owner has used both on their PC.
- **Network:** adds any server over SSH and shows its disks, folders, biggest files and known
  caches. Tested on containers and, look-only, on the owner's Proxmox server. Not on macOS.
- **Server cleaning:** off for each server until the user allows it. Caches, unused Docker images,
  build cache, and picked files or folders. Tested only on throwaway Debian, Alpine and Docker
  containers. Proxmox hosts, storage boxes and anything but Linux stay view only.
- **Installer:** branded, shows `LICENSE.txt`, and installs it with the open source licences.
- **Help page:** a guide and About. The owner doesn't want every open source part listed in the app;
  `THIRD-PARTY-LICENCES.txt`, installed beside it, must stay because those licences require it.
- **Updates:** Moult looks for a newer release when it starts, and installs it when the user agrees.
  Tested on a local server with test-named copies, including a corrupt and a mislabelled update.
  The first release, 2026.12.30.1, came out on 2026-12-30 and is installed on the owner's PC.
- GitHub repository: garethcheyne/moult. The owner agreed to make it public on 2026-12-30, so
  nothing personal goes in it.

## Files

- `crates/moult-scan/`: the scanner. Only reads. `projects.rs` holds the build folder
  rules, `caches.rs` the cache locations, `docker.rs` Docker and its virtual disk.
- `crates/moult-scan/src/run.rs`: runs other programs with a time limit. Use it, not `Command::output`.
- `crates/moult-scan/src/inside.rs`: what would be lost inside a build folder: other repositories, Terraform state.
- `crates/moult-scan/src/rules.rs`: which built-in rules are off, and the user's own. `src-tauri/src/rules.rs`
  checks and saves them.
- `crates/moult-scan/src/tree.rs`: the whole-drive walk, without administrator rights.
  Reading the NTFS file table instead would be faster but needs them.
- `crates/moult-clean/`: the only code that deletes. Keep it that way. `guard.rs` lists
  the places it always refuses. `docker.rs` runs Docker's commands and the compact steps,
  `compact.rs` shrinks a virtual disk, `memory.rs` changes page file and hibernation.
  `server.rs` deletes on servers. `examples/server_lab.rs` tries it, and only connects to this PC.
- `crates/moult-scan/src/users.rs` lists users and decides who is locked; `crates/moult-clean/src/users.rs` removes.
- `crates/moult-remote/`: SSH. `link.rs` connects, `access.rs` adds and removes Moult's key (the
  only change this crate makes to a server), `look.rs` finds disks, `walk.rs` measures with `find` or
  `du`, `known.rs` lists known places, `seal.rs` encrypts keys. `examples/lab.rs` tries it all
  against a throwaway server; `examples/peek.rs` measures a real one without adding a key.
- `src-tauri/src/network.rs` keeps the servers in `devices.json`, beside `settings.json`.
- `src-tauri/`: the window and its commands. Settings: `settings.json` in the app's
  config folder (`%APPDATA%\local.moult.desktop`).
- `src-tauri/src/`: `main.rs` starts the app; the commands are in `cleaning.rs`, `folders.rs`,
  `git.rs`, `windows.rs` and `network.rs`.
- `src/`: the React interface. `App.tsx` is the frame, `scan.ts` runs scans, `model.ts` holds the
  sums. One file per page in `pages/`, per dialog in `dialogs/`, shared pieces in `parts/`.
- `LICENSE.txt`: MIT, chosen by the owner. The copyright holder and publisher are `err403.com`:
  the owner doesn't want their name shown.
- `.github/workflows/release.yml` makes a release, with `scripts/version.mjs` for versions and notes.
  `CHANGELOG.md` has the notes. `src-tauri/src/update.rs` and `src/updates.ts` are the app's side.
- `scripts/licences.mjs` writes `THIRD-PARTY-LICENCES.txt`. Run it after
  changing dependencies. `scripts/icon.py` builds `icon.ico`.
- `design/banner/`: the README banner, `banner.html` rendered to `banner.png`.
- `design/marketing/`: screenshots of a made-up PC, artwork and post texts. `make.mjs` makes the pictures.
- `design/installer/`: the installer artwork as HTML. The bitmaps are in `src-tauri/installer/`.
- `design/mockup.html`: the original mockup, with an early idea of the SSH flow.
  Online copy: https://claude.ai/artifact/VUcrtMhxGWSLhMMrHatzAX
- `design/network-mockup.html`: an early idea for the network page. Its numbers are made up.
- `crates/moult-scan/src/repos.rs` compares repositories; `src-tauri/src/sync.rs` fetches and pushes.
- `design/logo/`: the logo. `moult-small.svg`, without the shell, is used at 16 and 24 px.

## Commands

- `pnpm tauri dev`: run it. `pnpm release`: installer. Plain `tauri build` puts
  the builder's Windows user name in the program.
- `gh workflow run release.yml`: publish a release. Add `-f publish=false` to only test and build.
  Don't push to `main` while it runs: its last step pushes there and would fail.
- `cargo test --workspace`, `pnpm test`, `cargo clippy --workspace --all-targets`.
- `cargo run -p moult-scan --example report`: the scan as text, without the window.

## Rules the code keeps

- Versions are `yyyy.mm.dd.build`, chosen by the owner. Tauri gets `2026.12.30+1` for `2026.12.30.1`;
  `shown` in `model.ts` turns it back. Local builds stay 0.1.0, so they're offered the newest release.
- An update must be signed for the version it claims (`requireSignedVersion`). It never installs while
  cleaning. The release signs in its own job, after the build, so no build script can read the key;
  `version.mjs check` then proves installed copies would accept it. The private key is the secret `TAURI_SIGNING_PRIVATE_KEY`, never in the repository.
- Space inside Docker's virtual disk is shown apart from drive space: removing images or
  build cache frees nothing in Windows until the disk is compacted.
- node_modules files hard-linked to the pnpm store count once, under the store.
- `Size.bytes` is what removing a folder frees: a hard-linked file counts once, and only if all its names are
  inside. The rest is `elsewhere`. Only files from 16 KB are asked, as opening every file made scans far slower.
- A tool that runs too long is stopped with everything it started (`Halt::All`). For Docker and WSL only the
  command is (`Halt::One`), or stopping it would end Docker Desktop. A deletion on a server has no time limit.
- A new build folder rule needs a project file beside it, and `true` (Git must ignore it) if the name is common.
  Leave out folders that can hold more than build output; the list is above `RULES` in `projects.rs`.
- Never delete a user's folder by hand: Windows' record would stay, and break their next sign-in. Anyone signed
  in, running a service, damaged or outside `C:\Users` is locked, and is looked up again just before removal.
- Closing the window quits, unless the user turned Watching on: then the icon stays, and `watch::rest` lets go of the scan. While it cleans, closing asks first (`Closing.tsx`); while Docker is
  compacted or a user removed, it refuses and says why.
- Moult's main window never runs as administrator. The administrator window answers only `users::COMMANDS`.
- A settings file that can't be read is never replaced. Read and write them only with `load` and `write` in `main.rs`.
- Everything must pass `guard::check` just before deletion, caches and each old Temp entry too: the user's own
  rules and tools' settings can name any folder.
- A build folder holding another repository with unsaved work, or Terraform state, is never a quick clean (`inside::loss`).
- Git runs a repository's own programs (filters, fsmonitor, hooks). Look with `own_programs` before asking it anything.
- Committed files, or a common name such as `build` that Git doesn't ignore, always mean
  "Check first". Volumes are never added in bulk.
- Docker is never started by a scan, nor by watching. A stopped container is always "Check first", removed by its ID without force.
- Compacting: trim inside the disk, stop Docker Desktop, `wsl --shutdown`, compact, start
  Docker and the same containers again, whatever failed. WSL holds every disk until all of
  WSL stops, so other running Linux systems, and `--rm` containers, are named first. No administrator is needed.
- Every list is a sortable `Table` (`parts/Table.tsx`). What can't be ticked shows a lock, not a
  greyed tick box. Actions on what is ticked sit in the bottom bar.
- A repository is "in sync" only if the remote, asked at that moment (`ls-remote`), has every
  commit of every branch and tag, with no stash or uncommitted change. It is asked again just
  before removal. Files only Git ignores, such as `.env`, are named and must be ticked by hand.
- The problem log goes to public reports. Never note arguments or Git's words, and `issues::hide` a new kind of name before it can be in an error.
- Pushes never force and never commit. Git's own error text is never shown: it can hold a password.
- Nothing about the owner's own network goes in the code: it must work for any server.
- A server must show the host key the user confirmed, or Moult doesn't sign in. Passwords and
  passphrases are never saved. Moult's key is sealed with Windows DPAPI for this account.
- Deleting on a server: cleaning must be on for it, the user sees the exact command and types the
  server's name, and the backend checks all three again. The path must pass `server::guard` and
  `Facts::check`. The script enters the parent folder with `cd -P`, refuses links and anything open (also by
  device and inode, as containers use other paths), and `find -xdev` stays on one disk.
- Commands `moult-remote` sends only read; all commands use POSIX `sh`, and quote every path with `quote`.
- Paths starting with `/` belong to a server: joined with `/`, and case matters.
- "Select all" skips files that may hold something precious (`careful` in `model.ts`).
- Nothing inside `.git`, `.ssh` or Windows' saved sign-ins can be deleted.
- Cleaning takes item IDs, never paths. Each item is labelled again just before removal.
- Right-click deletes take a path, which must pass `guard::check` and be confirmed.
- A folder is renamed before deletion, which Windows refuses while files in it are open. What a person picked is
  renamed to `.moult-deleting-…` (`PICKED`), and gets its name back if deleting stops partway.
- "Check first" items can't be ticked for cleaning; the user removes them one at a time, from
  the right-click menu or a Docker row's Remove button. Files on the Biggest files page can. The one exception is `pnpm store prune`, which keeps everything still in use.
- Never test cleaning on the owner's real folders. Use temporary ones.

## What the owner asked for

- A Windows Rust app with a graphically pleasing UI, inspired by `C:\Apps\WizTree`.
- Show where storage is used, with helpful clean-up tools.
- Show developer cache folders. If Docker is installed, help clean that too.
- Network support must be generic, not made for the owner's own setup.
- Support network servers over SSH. After signing in, use keys that are stored
  encrypted inside the app.

## Proposed design (agent proposals; not each confirmed by the owner)

- **Stack:** Rust, Tauri 2, React, as in the owner's Shrike and Vault apps.
- **Views:** sunburst map, dev caches, Docker, and a clean-up basket with a review step.
- **Safety labels:** rebuilds itself, needs a download, your data, leave alone.
  Colour shows safety, not file type.
- **Build folders:** names like `build` or `bin` count only beside a matching project
  file and when Git ignores them. Prefer each tool's own clean command. Personal
  files go to the Recycle Bin.
- **Docker:** images, volumes, build cache, logs, and a guided compact of the virtual
  disk, which stops Docker Desktop. Never preselect volumes: they may hold databases.
- **Drive scan:** read the NTFS file table (needs admin), with a normal scan as fallback.
- **SSH sign-in:** confirm the host fingerprint, sign in once by password, create a key
  pair for that server, add the public key, reconnect to test it, discard the password.
- **SSH keys:** encrypted and tied to the Windows account, with Windows Hello or a
  passphrase to unlock. Use a Rust SSH library so unencrypted keys stay in memory.
  Offer test, replace key and remove access. Touch only Moult's authorized_keys line.
- **SSH scanning:** a small temporary Rust scanner, falling back to `du`. Skip network
  mounts by default. Report folders that could not be read.
- **SSH cleaning:** servers start read-only. Deletes are permanent, so show the exact
  commands and make the user type the server's name. Proxmox is view only at first.
- **Build order:** local dev caches and Docker, read-only SSH scan, SSH cleaning, then
  the full NTFS drive map.

## Measured on the owner's PC (2026-12-30)

- C: had 59 GB free of 930 GB.
- Docker's virtual disk was 159 GB while Docker reported about 62 GB in use, so about
  97 GB is probably trapped. Compacting it has not been tried.
- Under `C:\Apps\Projects`: `.next` 66 GB, `target` 38 GB, `node_modules` 36 GB.
- Package caches plus Temp: about 44 GB. pnpm may be double counted (shared files).
- Folder-by-folder scanning was slow; scanning in parallel took under a minute.
- Only measured. Nothing was cleaned.

## Similar tools

Zoop, Kerf, SlimWin and MangoDisk. Moult aims to differ through Docker compacting,
project-aware safety checks and design.
