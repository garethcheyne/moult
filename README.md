<img src="design/logo/moult-icon.svg" width="72" alt="">

# Moult

A Windows disk space app for developers. It shows what is using space, what is
safe to remove, and what it costs to get back.

> Early version. It deletes files for good, so read the review list before you clean.

## What it does

- **Map:** a zoomable view of build folders, package caches and Docker on each drive.
- **Dev caches:** `node_modules`, `.next`, `target`, `bin`/`obj`, npm, Cargo, Gradle,
  NuGet, Playwright and more, with search and a filter for projects unused for 3 months.
- **Docker:** images, volumes, build cache, and the free space trapped in Docker
  Desktop's virtual disk. View only for now.
- **Clean:** collect items in a basket, review them, then delete.

Every item has a label:

| Label | Meaning |
|---|---|
| Rebuilds itself | The next build or run makes it again |
| Needs a download | It comes back, but has to be downloaded |
| Check first | It may hold something you can't get back. Never added in bulk |
| Leave alone | In use |
| Needs a compact | Empty space inside Docker's virtual disk |

## How it stays safe

- A folder's name is never enough. A matching project file must sit beside it, and Git
  must ignore common names such as `build` and `dist`.
- Folders with files committed to Git are always "Check first".
- Each item is checked again just before it is removed, and skipped if it changed.
- A folder with open files is skipped whole, not half deleted.
- Links are removed, never followed.
- Where a tool has its own clean command, such as `npm cache clean`, Moult runs that.
- Files that `node_modules` shares with the pnpm store are counted once.

## Build it

You need Windows, [Rust](https://rustup.rs), Node.js, pnpm and the
[Tauri prerequisites](https://v2.tauri.app/start/prerequisites/).

```sh
pnpm install
pnpm tauri dev      # run it
pnpm tauri build    # make an installer
```

Tests:

```sh
cargo test --workspace
pnpm test
```

To print a scan as text, without the window:

```sh
cargo run -p moult-scan --example report -- C:\path\to\projects
```

## Layout

| Folder | Contents |
|---|---|
| `crates/moult-scan` | Finds and labels things. Only reads |
| `crates/moult-clean` | The only code that deletes |
| `src-tauri` | The window and its commands |
| `src` | The React interface |
| `design` | Logo and the original mockup |

## Not built yet

- Cleaning Docker, and a guided compact of its virtual disk
- Servers over SSH
- A map of the whole drive
