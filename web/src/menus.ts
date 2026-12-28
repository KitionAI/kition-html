/**
 * The HTML editor's Edit menu: one catalog of rows (the engine's Edit commands), drawn by
 * kit-editor's `EditorFrame` in every display mode. Declared here, not built from the engine's
 * command list, so the frame has its Edit tab from the first drawing (it would show Menus until the
 * engine answered). The File menu is kit-editor's (`fileTab`, KitCommon CM-S1).
 */
import type { MenuRow } from '@kition/base/editor'

const EDIT = ['Edit']

/**
 * The Edit menu's rows; `t` gives Find… and Replace… their shared labels (KitCommon CM-T1) in the
 * host's locale.
 */
export function htmlMenus(t: (key: string) => string): readonly MenuRow[] {
  return [
    { path: EDIT, label: 'Replace HTML…', command: 'file.setSource' },
    { path: EDIT, label: '---', command: '---' },
    { path: EDIT, label: 'Undo', command: 'edit.undo' },
    { path: EDIT, label: 'Redo', command: 'edit.redo' },
    { path: EDIT, label: '---', command: '---' },
    { path: EDIT, label: t('commonFind'), command: 'edit.find', shortcut: 'Cmd+F' },
    { path: EDIT, label: t('commonReplace'), command: 'edit.replace', shortcut: 'Cmd+Alt+F' },
  ]
}

/** The tab the editor opens on. */
export const EDIT_TAB = 'Edit'
