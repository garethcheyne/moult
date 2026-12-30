import { invoke as call, type InvokeArgs } from '@tauri-apps/api/core'

// The answer to these is often "no", which is no problem.
const QUIET = ['can_remove', 'note_issue']

let on = true
/** Tells the problem log that something failed. Does nothing once the log says it's off. */
export function note(text: string) {
  if (on) void call<boolean>('note_issue', { text }).then((is) => { on = is }, () => {})
}
/** The user turned the log on or off. */
export const setNoting = (is: boolean) => { on = is }

/** Asks the backend for something, and tells the problem log when it fails. */
export async function invoke<T>(command: string, args?: Record<string, unknown>): Promise<T> {
  try {
    return await call<T>(command, args as InvokeArgs)
  } catch (e) {
    // Other arguments can hold a password.
    const path = typeof args?.path === 'string' ? ` (${args.path})` : ''
    if (!QUIET.includes(command)) note(`${command} failed${path}: ${String(e)}`)
    throw e
  }
}

/** Notes what breaks in the interface itself. */
export function watchWindow() {
  window.addEventListener('error', (e) => note(`Interface: ${(e.error as Error | null)?.stack ?? e.message}`))
  window.addEventListener('unhandledrejection', (e) => note(`Interface: ${(e.reason as Error | null)?.stack ?? String(e.reason)}`))
}
