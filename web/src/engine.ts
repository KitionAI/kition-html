import type { KitModuleManifest, PageFont } from '@kition/sdk/editor'
import manifest from '../../kit.json'

/** The commands that write only comment threads (kit.json `collaboration.comments.commands`): a commenter runs them. */
const COMMENT_COMMANDS = manifest.collaboration.comments.commands

/**
 * The engine, from this package's own folder. The fonts it draws pages with are files the kit brings
 * (`resources.lock.json`): it asks for Inter, and for those a page's text needs besides.
 */
export function engineManifest(): KitModuleManifest {
  return {
    kitId: manifest.id,
    base: new URL('./engine/', document.baseURI).href,
    module: 'kition_html_kit',
    documentClass: 'HtmlDocument',
    locked: true,
    commentCommands: COMMENT_COMMANDS,
    sharedComments: manifest.collaboration.comments.shared,
    collaboration: manifest.collaboration,
  }
}

/** The face the editor is written in. */
export const FONTS: PageFont[] = [{ path: 'fonts/inter/Inter-Variable.ttf', fontFamily: 'Inter', descriptors: { weight: '100 900' } }]
