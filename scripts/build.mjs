// Builds the installer: pnpm release. Extra arguments go to `tauri build`.
// The release workflow also sets MOULT_VERSION and the key that signs updates.
// Rust writes the folder of every source file into the program, which would show the Windows
// user name of whoever built it. This shortens those paths first.
import { spawnSync } from 'node:child_process'
import { homedir } from 'node:os'
import { join } from 'node:path'

const cargo = process.env.CARGO_HOME ?? join(homedir(), '.cargo')
const rustup = process.env.RUSTUP_HOME ?? join(homedir(), '.rustup')
// The last match wins, so the most general comes first.
const flags = [[homedir(), '~'], [rustup, 'rustup'], [cargo, 'cargo'], [process.cwd(), 'moult']]
  .map(([from, to]) => `--remap-path-prefix=${from}=${to}`)
const env = { ...process.env, CARGO_ENCODED_RUSTFLAGS: flags.join('\x1f') }
const config = {
  ...(env.MOULT_VERSION && { version: env.MOULT_VERSION }),
  ...(env.TAURI_SIGNING_PRIVATE_KEY && { bundle: { createUpdaterArtifacts: true } }),
}
const args = [...process.argv.slice(2), '--config', JSON.stringify(config)].map((a) => `"${a.replaceAll('"', '\\"')}"`).join(' ')
process.exit(spawnSync(`pnpm tauri build ${args}`, { env, shell: true, stdio: 'inherit' }).status ?? 1)
