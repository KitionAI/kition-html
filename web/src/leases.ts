/**
 * The leases the page's edits take while other editors share it (`kit.json`
 * `collaboration.leases`; docs/architecture.md, "Editing one HTML file together").
 *
 * - Every command that writes has a plan here: the scope it holds while it runs, or none when what
 *   it writes merges as text (`Page.source` merges character by character). A command that writes
 *   and has no plan is refused with a notice while a host coordinates leases, never run unleased.
 * - A lease held across a dialog (Replace HTML…) is confirmed again before the dialog's change is
 *   written: it may have expired while the connection was down, and someone else may hold it now.
 */
import type { HostConnection, KitLease, KitLeases, LeaseOutcome } from '@kition/base/editor'

/** What a command holds while it runs: `scope` null takes no lease. */
export type LeasePlan = { scope: string | null; permission?: 'edit' | 'comment' }
export type Refusal = Extract<LeaseOutcome, { granted: false }>

const NONE: LeasePlan = { scope: null }

/** The commands that read: they take no lease. */
const READS = new Set(['preview.click', 'preview.advance', 'edit.find', 'file.inspect', 'file.render', 'file.properties', 'comment.list'])

/**
 * The comment commands that name a thread or a comment by `id` (kition-sdk's comment commands): on
 * a thread (`thread:<id>`, as comment.list reads it) they hold it, taken with the `comment`
 * permission; on one comment (`comment:<id>`) they hold nothing, since only its author changes it.
 */
const THREAD_COMMANDS = new Set(['comment.reply', 'comment.edit', 'comment.resolve', 'comment.move', 'comment.delete'])

/**
 * The plan of `command` with `params`: `null` when it writes and has no plan. `mutates` answers
 * whether a command not named here writes (the engine's catalogue); unknown counts as writing.
 */
export function planLease(command: string, params: Record<string, unknown>, mutates: (command: string) => boolean | undefined): LeasePlan | null {
  if (READS.has(command)) return NONE
  switch (command) {
    // A whole page written at once (Replace HTML…, an agent's or a script's source).
    case 'file.setSource':
      return { scope: 'page' }
    // Text edits of the source, undo and redo of them: they merge as text.
    case 'edit.replace':
    case 'edit.undo':
    case 'edit.redo':
      return NONE
    // A new thread is new: nothing to hold. A person who may only comment runs it too.
    case 'comment.add':
      return { scope: null, permission: 'comment' }
  }
  // A thread's commands hold the thread, never the page.
  if (THREAD_COMMANDS.has(command)) {
    const id = typeof params.id === 'string' ? params.id : ''
    if (id.startsWith('thread:')) return { scope: id, permission: 'comment' }
    if (id.startsWith('comment:')) return { scope: null, permission: 'comment' }
    return null
  }
  return mutates(command) === false ? NONE : null
}

/** Whether this session still holds `scope`, else a fresh grant of it (L2): the refusal, or null. */
export async function confirmHeld(leases: Pick<KitLeases, 'reconfirm'>, scope: string): Promise<Refusal | null> {
  const outcome = await leases.reconfirm(scope)
  return outcome.granted ? null : (outcome as Refusal)
}

/** The strings a refusal is told in. */
export type LeaseStrings = (key: 'leaseHeld' | 'leaseHeldSomeone' | 'leaseUnreachable' | 'leaseUnplanned', values?: Record<string, string>) => string

/** Tells the person why a change was not made: who holds it now, or that the others cannot be reached. */
export function tellRefusal(host: HostConnection, t: LeaseStrings, refusal: Refusal, colourOf: (principalId: string, color?: string) => string) {
  if (refusal.reason === 'held') {
    const holder: KitLease['holder'] | null = refusal.holder
    const title = holder ? t('leaseHeld', { name: holder.name }) : t('leaseHeldSomeone')
    const coloured = holder && (holder.color || host.init.capabilities.includes('notice-color'))
    host.notify(coloured ? { level: 'info', title, color: colourOf(holder.principalId, holder.color) } : { level: 'info', title })
  } else if (refusal.reason === 'unavailable') {
    host.notify({ level: 'warning', title: t('leaseUnreachable') })
  }
}
