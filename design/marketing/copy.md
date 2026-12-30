# Ready-to-post texts

Pictures are in `out/`. Make them again with `node design/marketing/make.mjs`. They show a made-up PC.

## One line

See what fills your disk, what's safe to delete, and what it costs to get back.

## Short post (with `social.png`)

It's always node_modules. Except on my PC, where it came third.

Moult is a free, open-source Windows app that shows what's filling your disk, what's safe to delete, and what it costs to get back.

https://github.com/garethcheyne/moult

## LinkedIn (with `square.png`)

I measured the build folders on my dev machine: 66 GB of .next, 38 GB of Rust target folders and 36 GB of node_modules. Docker was holding another 159 GB.

So I built Moult, a free, open-source disk space app for Windows developers. Plenty of tools show you what's big. Moult also tells you what happens if you delete it: it rebuilds itself, it needs a download, or you should check first.

It also shrinks Docker Desktop's virtual disk, which doesn't get smaller when you delete images. Mine went from 159 GB to 68 GB in 71 seconds.

It's early, and it deletes for good, so read the list before you press the button.

https://www.err403.com/apps/moult

## Reddit or Hacker News

Title: Moult: an open-source Windows disk space app that knows what's safe to delete

Most disk tools show what is big, not what deleting it costs. Moult labels each folder: rebuilds itself, needs a download, check first, or leave alone. It looks for a project file beside a build folder, and asks Git before trusting a common name like `build`. It also compacts Docker Desktop's virtual disk and restarts your containers afterwards. Rust and Tauri, MIT licence. The installer isn't code signed yet, so Windows may warn you. I'd like to hear about anything it labels wrong.

https://github.com/garethcheyne/moult

## Which picture goes where

| File | Size | Use |
|---|---|---|
| `social.png` | 1200 × 630 | Link previews, X, Facebook |
| `square.png` | 1080 × 1080 | LinkedIn, Instagram |
| `promo.png` | 1400 × 560 | Banner on the apps page |
| The rest | 1280 × 800 | Screenshots |
