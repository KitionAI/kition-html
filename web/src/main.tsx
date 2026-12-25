import { createRoot } from 'react-dom/client'
import { connectHost, createKitStrings, defineKitUi } from '@kition/sdk/editor'
import '@kition/sdk/editor/styles.css'
import './app.css'
import { App } from './App'
import { htmlMenus } from './menus'
import manifest from '../../kit.json'
import './commandIcons'

const root = createRoot(document.getElementById('root')!)
const font = new FontFace('Inter', `url(${new URL('./resources/fonts/Inter-Variable.ttf', document.baseURI).href})`, { weight: '100 900' })
document.fonts.add(font)
void font.load().catch(() => undefined)
const alone = window.setTimeout(() => root.render(<p className="kui-message">Open an HTML file from your workspace to use this editor.</p>), 3000)
// `agent`: kit.json's agent section, so an agent's `ai/run` through the editor is refused the
// commands and parameters kept for a person (`agent.editorOnly`), as the headless kit refuses them.
void connectHost({
  id: manifest.id, version: manifest.version, capabilities: ['ai', 'kdm-state', 'presence', 'lease', 'history-authors'], brand: manifest.ui.brand, display: manifest.ui.display,
  exports: manifest.exports, exportData: manifest.agent.export.data, agent: manifest.agent,
  ui: defineKitUi({ menus: htmlMenus(createKitStrings({}, 'en-US')), tools: [], panels: [{ id: 'panel:source', label: 'source' }], tabs: [], groups: [], controls: [] }),
}).then((host) => {
  window.clearTimeout(alone)
  root.render(<App host={host} />)
}).catch((error: unknown) => {
  window.clearTimeout(alone)
  root.render(<p role="alert">{String(error)}</p>)
})
