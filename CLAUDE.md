# Moult

A Windows disk space app for developers. WizTree shows what is big; Moult also
shows what is safe to delete and what it costs to get back.

## Status (2026-12-30)

- The owner agreed to the name Moult and said to start building.
- **Working: a read-only desktop app** that scans build folders, package caches and
  Docker. There is no delete code anywhere yet; the basket only lists and copies.
- Next: cleaning for local caches and Docker, including the guided compact. Then SSH.
- Git repository created; nothing committed yet.

## Files

- `crates/moult-scan/`: the scanner. Only reads. `projects.rs` holds the build folder
  rules, `caches.rs` the cache locations, `docker.rs` Docker and its virtual disk.
- `src-tauri/`: the window and its commands. Settings: `settings.json` in the app's
  config folder (`%APPDATA%\local.moult.desktop`).
- `src/`: the React interface. `model.ts` holds the sums, `Sunburst.tsx` the map.
- `design/mockup.html`: the original mockup, with SSH and cleaning flows not built yet.
  Online copy: https://claude.ai/artifact/VUcrtMhxGWSLhMMrHatzAX
- `design/logo/`: the logo. The shell is hard to see at 16 px, so the taskbar needs a
  simpler version.

## Commands

- `pnpm tauri dev`: run it. `pnpm tauri build`: installer.
- `cargo test -p moult-scan`, `pnpm test`, `cargo clippy --workspace --all-targets`.
- `cargo run -p moult-scan --example report`: the scan as text, without the window.

## Rules the code keeps

- Space inside Docker's virtual disk is shown apart from drive space: removing images or
  build cache frees nothing in Windows until the disk is compacted.
- node_modules files hard-linked to the pnpm store count once, under the store.
- Committed files, or a common name such as `build` that Git doesn't ignore, always mean
  "Check first". Volumes are never added in bulk.
- Docker is never started by a scan.

## What the owner asked for

- A Windows Rust app with a graphically pleasing UI, inspired by `C:\Apps\WizTree`.
- Show where storage is used, with helpful clean-up tools.
- Show developer cache folders. If Docker is installed, help clean that too.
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
