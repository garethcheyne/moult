# Changelog

Every Moult release, newest first. Moult shows this when it finds an update, so write for
the people using it. Add changes under Unreleased. The release workflow gives them their version,
`yyyy.mm.dd.build`: the date, then 1 for the first release that day, 2 for the next.

## [Unreleased]

## [2026.12.31.5]

### New
- A problem log, in Settings under General. It's off until you turn it on. Moult then writes down what fails and why, and saves it as a zip to attach to a report. Passwords, your user name and your servers are left out, and nothing is ever sent.

## [2026.12.31.4]

### New
- Choose the text size in Settings, under General: Small, Medium, Large or Extra large. It scales everything in Moult's windows.

### Improved
- Ticked rows have room around the tick box and the size, instead of touching the edges.
- Text and spacing are tighter, so more fits on each page. Large is about the size it was before.
- A long project name stays on one line, and its last folder always shows. Point at it to read the whole path.

## [2026.12.31.3]

### New
- Moult can stay by the clock and watch for you. Turn it on in Settings, under Watching. It tells you when a drive runs low or fills quickly, when Docker containers have sat stopped for weeks, when Docker's disk can shrink, and when old projects have build folders to clear. It's off until you choose it, and never deletes anything by itself.
- The Docker page lists stopped containers, how long ago they stopped and what they were made from. You remove them one at a time.

## [2026.12.31.2]

### Improved
- Sizes show what you would really get back. A file with several names in one folder counts once, and files other folders still use are named apart. Rust's `target` folders often read several GB too high.
- A clean-up tool or Docker command that hangs is stopped, or given up on, after a time limit, so it can't keep Moult busy for ever.
- Moult stops reading if a server sends far more than it should.

## [2026.12.31.1]

A full review of what Moult deletes, and what it says before it does.

### Safer
- A build folder with a Git repository inside it, or Terraform's record of what it made, is no longer offered as a quick clean if work could be lost.
- Git: notes, hidden changes, repositories inside repositories and every file only you have now count as "only on this PC". Deleting from the right-click menu shows the same warnings, and those with local files have to be ticked one at a time.
- Docker: compacting names containers started with `--rm` first, because Docker deletes them when it stops. Images that can't be downloaded again are marked "Check first".
- Caches on a network drive, Deno's saved data and your ccache settings are left alone.
- Programs you installed inside a project folder are no longer mistaken for build output.
- Servers: a file held open by a container is recognised, even if the container knows it by another name.
- If deleting a folder you picked stops partway, it gets its own name back, and Moult says what is gone.
- Moult's settings are kept if the file is damaged or the PC loses power while saving.

### Improved
- You can stop an update while it downloads.
- Pressing Escape twice no longer hides a window that is still working.
- Old temporary files are judged by when they arrived on this PC, so something you just unpacked isn't "old".
- User profiles names OneDrive and other unusual folders before you remove someone.
- Moult opens straight away after it was stopped by force. Before, it could fail to start for a while without saying why.

## [2026.12.30.3]

### Improved
- If a user can't be removed because a file of theirs is open, Moult says which program has it. It also waits a little for someone who has just signed out.
- Closing Moult while it's cleaning asks first, and says why when it has to finish.
- The name and the line under it are better spaced, and the menu lines up.

## [2026.12.30.2]

### New
- A dashboard with everything at a glance: what can go, this PC's disks, network mounts and your servers.
- Old projects: finds build folders in projects you haven't touched for 1, 3, 6 or 12 months. It can check when you sign in to Windows and ask you about them. It never deletes by itself.
- Settings: turn any built-in rule off, and add your own folders or folder names to treat as build output.
- Build folders and caches for many more languages and tools, including C and C++, PHP, Go, Swift, Flutter, Scala, Elixir, Haskell, Zig, Unity, Unreal and Godot.
- User profiles: removes people who no longer use a PC, with their files, settings and local account, the way Windows does it. Needs an administrator.
- A portable copy: unpack the zip and run it, with nothing to install.

### Improved
- The menu is grouped by what you want to do, and physical disks are apart from network mounts.
- You can clean caches while the rest of the disk is still being read.
- Help is shorter: the long list of open source parts is gone. Their licences are in a file installed beside Moult.

## [2026.12.30.1]

The first release.

### New
- See what fills your drives, as a tree, a map and a list of the biggest files.
- Clear developer caches and build files, with a label for what each one costs to get back.
- Remove unused Docker images, volumes and build cache, and compact Docker's disk.
- Compare Git repositories with their remotes before you remove them.
- Look at servers over SSH, and clean them once you allow it.
- Moult finds its own updates and installs them when you say so.
