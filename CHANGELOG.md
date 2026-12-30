# Changelog

Every Moult release, newest first. Moult shows this when it finds an update, so write for
the people using it. Add changes under Unreleased. The release workflow gives them their version,
`yyyy.mm.dd.build`: the date, then 1 for the first release that day, 2 for the next.

## [Unreleased]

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
