// A made-up PC for the screenshots, in place of Moult's backend. Nothing here is a real person's.
;(() => {
  const G = 2 ** 30, DAY = 864e5, NOW = Date.now(), P = 'C:\\Dev\\'
  let next = 1
  const emit = (ch, list) => list.forEach((message, index) => window['_' + ch.id]({ index, message }))
  const item = (area, group, name, path, gb, safety, days, o = {}) => ({
    id: `${area}|${group}|${name}`, area, group, name, path, bytes: gb * G, safety, clean: safety === 'data' ? 'no' : 'folder', note: '',
    command: null, lastActive: days === null ? null : NOW - days * DAY, shared: false, elsewhere: 0, unreadable: 0, ...o,
  })
  const build = (dir, project, gb, safety, days, note = '') => item('build', dir, project, `${P}${project}\\${dir}`, gb, safety, days, { note })
  const cache = (tool, path, gb, safety, note) => item('cache', 'Package caches', tool, `C:\\Users\\sam\\${path}`, gb, safety, null, { note })
  const unity = 'Unity’s import cache', npm = 'npm install brings it back'
  const items = [
    build('node_modules', 'storefront', 6.8, 'download', 2, npm), build('node_modules', 'todo-app-final', 4.9, 'download', 402, npm),
    build('node_modules', 'todo-app-final-v2', 5.3, 'download', 377, npm), build('node_modules', 'portfolio-2023', 3.7, 'download', 811, npm),
    build('node_modules', 'hackathon', 7.2, 'download', 196, npm), build('node_modules', 'admin-portal', 6.1, 'download', 11, npm),
    build('target', 'ray-tracer', 14.2, 'rebuild', 243, 'cargo build makes it again'), build('target', 'chip8-emulator', 6.1, 'rebuild', 508, 'cargo build makes it again'),
    build('target', 'log-shipper', 9.3, 'rebuild', 4, 'cargo build makes it again'),
    build('.next', 'storefront', 7.8, 'rebuild', 2, 'next build makes it again'), build('.next', 'admin-portal', 5.2, 'rebuild', 11, 'next build makes it again'),
    build('Library', 'space-game', 18.6, 'rebuild', 623, unity), build('.venv', 'recipe-classifier', 5.4, 'download', 164, 'pip install brings it back'),
    build('bin', 'invoice-service', 1.2, 'rebuild', 37, 'dotnet build makes it again'), build('build', 'weather-widget', 0.9, 'data', 290, 'Git doesn’t ignore it'),
    cache('npm', 'AppData\\Local\\npm-cache', 6.7, 'download', 'Downloads again when a project needs it'), cache('Cargo', '.cargo\\registry', 3.9, 'download', 'Crates download again'),
    cache('Gradle', '.gradle\\caches', 8.4, 'download', 'Downloads again on the next build'), cache('NuGet', '.nuget\\packages', 5.5, 'download', 'Packages download again'),
    cache('Playwright browsers', 'AppData\\Local\\ms-playwright', 2.8, 'download', 'playwright install brings them back'),
  ]
  const docker = (group, name, gb, safety, o = {}) => item('docker', group, name, null, gb, safety, null, { clean: 'no', ...o })
  const rm = (what) => ({ command: `docker --context desktop-linux ${what}` })
  const inside = [
    docker('Virtual disk', 'Trapped free space', 71, 'compact', { path: 'C:\\Users\\sam\\AppData\\Local\\Docker\\wsl\\disk\\docker_data.vhdx', note: 'Compacting returns it to Windows' }),
    docker('Build cache', 'Build cache', 12.6, 'rebuild', { clean: 'commandOnly', note: 'Next image build is slower', ...rm('builder prune --all --force') }),
    docker('Unused images', 'Untagged 4f1c09aa27be', 3.1, 'rebuild', { clean: 'commandOnly', note: 'Left over from an earlier build', ...rm('image rm 4f1c09aa27be') }),
    docker('Unused images', 'Untagged 9be20d71c3f5', 2.4, 'rebuild', { clean: 'commandOnly', note: 'Left over from an earlier build', ...rm('image rm 9be20d71c3f5') }),
    docker('Unused images', 'mysql:8', 0.8, 'data', { note: 'Pull it again, or rebuild it if you made it', ...rm('image rm mysql:8') }),
    docker('Unused volumes', 'todo_pgdata', 1.9, 'data', { note: 'May hold a database', ...rm('volume rm todo_pgdata') }),
    docker('In use', 'Images', 21.7, 'keep', { note: 'Used by containers' }), docker('In use', 'Volumes', 6.3, 'keep', { note: 'Used by containers' }),
  ]

  // The folders of the drive, as [name, gigabytes, children]. Dev is made from the items above.
  const projects = {}
  for (const i of items.filter((i) => i.area === 'build')) (projects[i.name] ??= []).push([i.group, i.bytes / G])
  const sum = (kids) => kids.reduce((n, k) => n + k[1], 0)
  const dir = (name, kids) => [name, sum(kids), kids]
  const dev = dir('Dev', Object.entries(projects).map(([n, kids]) => dir(n, [...kids, ['assets', 0.4 + n.length / 20], ['src', 0.2]])))
  const root = dir('C:\\', [
    dev,
    dir('Users', [dir('sam', [
      dir('AppData', [dir('Local', [['npm-cache', 6.7], ['ms-playwright', 2.8], dir('Docker', [dir('wsl', [['disk', 118]])]), ['Programs', 9]]), dir('Roaming', [['Code', 4.1], ['Slack', 2.2]])]),
      ['Virtual machines', 98], dir('Videos', [['Screen recordings', 34], ['Drone', 21]]), dir('Pictures', [['2025', 19], ['2026', 26]]), dir('Downloads', [['ISOs', 23], ['zips', 8]]),
      dir('.gradle', [['caches', 8.4]]), dir('.nuget', [['packages', 5.5]]), dir('.cargo', [['registry', 3.9]]),
    ])]),
    dir('Program Files', [['Unity', 31], ['Microsoft Visual Studio', 27], ['JetBrains', 14], ['Adobe', 11], ['Docker', 4]]),
    dir('Windows', [['WinSxS', 13], ['System32', 11], ['Installer', 7]]),
    dir('Games', [['Steam', 252]]),
  ])
  const used = Math.round(root[1] + 28)
  const find = (path) => path.split('\\').filter(Boolean).slice(1).reduce((n, name) => n?.[2]?.find((k) => k[0] === name), root)
  const entry = (n, path, deep) => ({
    name: n[0], path, folder: true, bytes: n[1] * G, files: Math.round(n[1] * 1430), modified: NOW - (n[0].length % 9) * 3 * DAY, unreadable: 0,
    children: deep ? [...(n[2] ?? [])].sort((a, b) => b[1] - a[1]).map((k) => entry(k, path.replace(/\\$/, '') + '\\' + k[0], deep - 1)) : [],
  })
  const at = ({ path }, deep) => { const n = find(path); return n ? entry(n, path, deep) : null }
  const repo = (name, state, o = {}) => ({
    path: P + name, name, state, reasons: [], local: [], branch: 'main', web: `https://github.com/sam/${name}`, host: 'github', lastCommit: NOW - 40 * DAY, push: [], loose: null, ...o,
  })
  const repos = [
    repo('todo-app-final', 'synced'), repo('portfolio-2023', 'synced'), repo('chip8-emulator', 'synced'),
    repo('hackathon', 'onlyHere', { reasons: ['7 commits not on the remote'], push: [{ branch: 'main', commits: 7 }] }),
    repo('space-game', 'onlyHere', { reasons: ['2 stashes', '14 changed files not committed'] }),
    repo('storefront', 'extras', { reasons: ['.env isn’t in Git'], local: ['.env'] }),
  ]
  const answers = {
    info: () => ({ roots: ['C:\\Dev'], drives: [
      { name: 'C:', label: '', kind: 'fixed', total: 930 * G, free: (930 - used) * G }, { name: 'D:', label: 'Backup', kind: 'fixed', total: 1863 * G, free: 742 * G },
      { name: 'E:', label: 'USB', kind: 'removable', total: 58 * G, free: 31 * G },
    ] }),
    devices: () => [], tidy: () => ({ on: false, months: 3 }), auto_servers: () => false, auto_update: () => false, portable: () => false, text_size: () => 'medium',
    app_folders: () => [], watch: () => ({ on: false, low: { on: true, at: 20 }, fast: { on: true, at: 20 }, containers: { on: true, at: 30 }, disk: { on: true, at: 20 } }),
    scan: ({ channel }) => {
      emit(channel, [
        { type: 'docker', data: { state: 'ready', diskPath: inside[0].path, diskBytes: 118 * G, usedBytes: 47 * G, unknown: false } },
        ...[...items, ...inside].map((data) => ({ type: 'item', data })),
      ])
      return true
    },
    scan_drive: () => true, folder_map: (a) => at(a, 3), folder_list: (a) => at(a, 1), biggest_files: () => [], sizes: ({ paths }) => paths.map((p) => (find(p)?.[1] ?? 0) * G),
    scan_repos: ({ channel }) => { emit(channel, repos); return true }, why_not: ({ paths }) => paths.map(() => null), can_remove: () => null,
  }
  window.__TAURI_EVENT_PLUGIN_INTERNALS__ = { unregisterListener() {} }
  window.__TAURI_INTERNALS__ = {
    metadata: { currentWindow: { label: 'main' }, currentWebview: { label: 'main' } },
    transformCallback: (f) => { const i = next++; window['_' + i] = f; return i },
    unregisterCallback() {},
    invoke: async (name, args) => answers[name]?.(args ?? {}) ?? null,
  }
})()
