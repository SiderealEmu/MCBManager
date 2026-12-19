// Dev-only fake backend so the UI can be previewed in a plain browser
// (`npm run dev:web`). Never included in production builds.
import { emit } from '@tauri-apps/api/event'
import { mockIPC, mockWindows } from '@tauri-apps/api/mocks'
import type { Addon, Settings, Snapshot } from '../lib/types'

const uuid = (n: number) => `${n.toString(16).padStart(8, '0')}-4b1d-4c3a-9e2f-${(n * 7919).toString(16).padStart(12, '0')}`

function addon(n: number, name: string, type: 'behavior' | 'resource', extra: Partial<Addon> = {}): Addon {
  const folder = name.replace(/§./g, '').replace(/[^\w]+/g, '_')
  const dev = extra.development ?? false
  const dir = `${dev ? 'development_' : ''}${type}_packs`
  return {
    id: `${dir}/${folder}`, uuid: uuid(n), name, description: '', version: [1, n % 4, n % 3], packType: type, development: dev,
    path: `${dir}/${folder}`, folderName: folder, iconPath: null, minEngineVersion: [1, 20, 0], author: '', url: '', license: '',
    formatVersion: '2', dependencies: [], subpacks: [], capabilities: [], isDefault: false, compatible: true,
    missingDependencies: [], betaApiDependencies: [], duplicateOf: null, world: null, ...extra
  }
}

const addons: Addon[] = [
  addon(1, '§6Better§r Furniture', 'behavior', { description: 'Over 200 craftable furniture blocks: chairs, tables, lamps and more.', author: 'Lumen Studios', url: 'https://example.com/furniture', license: 'CC BY-NC 4.0', dependencies: [{ id: uuid(101), version: '1.2.0', minecraft: false, beta: false }, { id: '@minecraft/server', version: '1.11.0', minecraft: true, beta: false }] }),
  addon(2, 'True Survival', 'behavior', { description: 'Thirst, temperature and a harder night cycle.', author: 'Kestrel' }),
  addon(3, 'Waystones+', 'behavior', { description: 'Fast travel between discovered waystones.', author: 'Arcanist', dependencies: [{ id: '@minecraft/server', version: '1.13.0-beta', minecraft: true, beta: true }], betaApiDependencies: ['@minecraft/server'] }),
  addon(4, 'Dragon Mounts', 'behavior', { description: 'Tame, breed and ride dragons.', missingDependencies: [uuid(404)], dependencies: [{ id: uuid(404), version: '2.0.0', minecraft: false, beta: false }] }),
  addon(5, 'Ore Spawns Overhaul', 'behavior', { description: 'Rebalanced ore distribution for 1.21 caves.', minEngineVersion: [1, 22, 0], compatible: false }),
  addon(6, 'Vanilla Tweaks', 'behavior', { isDefault: true, description: 'Shipped with the server.' }),
  addon(7, 'Chemistry', 'behavior', { isDefault: true }),
  addon(101, '§bBetter Furniture§r Resources', 'resource', { description: 'Models and textures for Better Furniture.', author: 'Lumen Studios' }),
  addon(102, 'Faithful 32x', 'resource', { description: 'A crisp 32x take on the default textures.', subpacks: [{ folderName: 'low', name: 'Low', memoryTier: 1 }, { folderName: 'high', name: 'High', memoryTier: 2 }] }),
  addon(103, 'Clear Glass', 'resource', { description: 'Removes the streaks from glass blocks.' }),
  addon(104, 'Actions & Stuff', 'resource', { description: 'Animated player actions and new item models.', author: 'Oreville' }),
  addon(201, 'Test Mobs', 'behavior', { development: true, description: 'Work-in-progress mobs.' }),
  addon(2, 'True Survival', 'behavior', { development: true, description: 'Dev copy.' }),
  addon(301, 'Skyblock Map Logic', 'behavior', { world: 'Bedrock level', id: 'worlds/Bedrock level/behavior_packs/Skyblock', path: 'worlds/Bedrock level/behavior_packs/Skyblock', description: 'Shipped inside the world.' })
]
const ts = addons.find((a) => a.development && a.uuid === uuid(2))!
ts.duplicateOf = 'behavior_packs/True_Survival'
addons.find((a) => !a.development && a.uuid === uuid(2))!.duplicateOf = ts.path
addons.sort((a, b) => a.name.replace(/§./g, '').localeCompare(b.name.replace(/§./g, '')))

const worlds = [
  { name: 'Bedrock level', behavior: [uuid(1), uuid(3), uuid(6)], resource: [uuid(101), uuid(102)], subpacks: { [uuid(102)]: 'high' } as Record<string, string> },
  { name: 'Creative Test', behavior: [], resource: [uuid(103)], subpacks: {} as Record<string, string> }
]

const welcome = new URLSearchParams(location.search).has('welcome')
let settings: Settings = {
  connectionType: 'local', serverPath: '/srv/bedrock', sftpHost: '', sftpPort: 22, sftpUsername: '', sftpHasPassword: false,
  sftpKeyFile: '', sftpRemotePath: '', sftpTimeout: 10, sftpStatusHost: '', theme: 'dark', autoEnableAfterImport: true,
  checkForUpdates: true, defaultPacksDetected: true, defaultPackUuids: [uuid(6), uuid(7)], configured: !welcome,
  location: '/srv/bedrock', configPath: '~/.minecraft_addon_manager/config.json'
}
const deleteStates: Record<string, string> = {}

const snap = (): Snapshot => ({
  configured: settings.configured, connectionType: settings.connectionType, location: settings.location, serverFound: true,
  addons: structuredClone(addons), worlds: structuredClone(worlds), warnings: [],
  properties: { 'server-name': 'Weekend SMP', 'level-name': 'Bedrock level', gamemode: 'survival', difficulty: 'normal', 'max-players': '10', 'server-port': '19132', 'server-portv6': '19133', 'online-mode': 'true', 'allow-cheats': 'false', 'view-distance': '32', 'tick-distance': '4' },
  serverVersion: '1.21.50', deleteStates: { ...deleteStates }
})

const sleep = (ms: number) => new Promise((r) => setTimeout(r, ms))
let running = new URLSearchParams(location.search).has('running')

export function install() {
  mockWindows('main')
  mockIPC(async (cmd, args) => {
    const a = (args ?? {}) as Record<string, any>
    await sleep(cmd === 'refresh_library' ? 250 : 60)
    switch (cmd) {
      case 'get_settings': return settings
      case 'update_settings': settings = { ...settings, ...a.patch }; return settings
      case 'test_connection': return { looksLikeServer: true, message: 'Connected. This looks like a Bedrock server folder.' }
      case 'save_connection': settings = { ...settings, configured: true, serverPath: a.input.serverPath, location: a.input.serverPath || 'sftp://…' }; return settings
      case 'refresh_library': return snap()
      case 'get_status':
        return running
          ? { state: 'running', ping: { motd: 'Weekend SMP', version: '1.21.50', players: 3, maxPlayers: 10, levelName: 'Bedrock level', gamemode: 'Survival', latencyMs: 2 }, error: null }
          : { state: 'stopped', ping: null, error: 'Server not responding' }
      case 'set_addon_enabled': {
        const ad = addons.find((x) => x.id === a.id)!
        const w = worlds.find((x) => x.name === a.world)!
        const list = w[ad.packType]
        if (a.enabled && !list.includes(ad.uuid)) list.push(ad.uuid)
        if (!a.enabled) w[ad.packType] = list.filter((u) => u !== ad.uuid)
        return snap()
      }
      case 'bulk_set_enabled': {
        for (const id of a.ids) {
          const ad = addons.find((x) => x.id === id)!
          const w = worlds.find((x) => x.name === a.world)!
          if (a.enabled && !w[ad.packType].includes(ad.uuid)) w[ad.packType].push(ad.uuid)
          if (!a.enabled) w[ad.packType] = w[ad.packType].filter((u) => u !== ad.uuid)
        }
        return { snapshot: snap(), changed: a.ids.length, skipped: [] }
      }
      case 'set_addon_subpack': {
        const ad = addons.find((x) => x.id === a.id)!
        const w = worlds.find((x) => x.name === a.world)!
        if (a.subpack) w.subpacks[ad.uuid] = a.subpack
        else delete w.subpacks[ad.uuid]
        return snap()
      }
      case 'reorder_addons': {
        const w = worlds.find((x) => x.name === a.world)!
        w[a.packType as 'behavior'] = [...a.order, ...w[a.packType as 'behavior'].filter((u: string) => !a.order.includes(u))]
        return snap()
      }
      case 'delete_addons': {
        for (const id of a.ids) {
          deleteStates[id] = 'queued'
          emit('delete-state', { id, state: 'queued', error: null })
        }
        ;(async () => {
          for (const id of a.ids) {
            deleteStates[id] = 'deleting'
            emit('delete-state', { id, state: 'deleting', error: null })
            await sleep(900)
            delete deleteStates[id]
            const i = addons.findIndex((x) => x.id === id)
            if (i >= 0) addons.splice(i, 1)
            emit('delete-state', { id, state: null, error: null })
            emit('library', snap())
          }
        })()
        return a.ids.length
      }
      case 'set_default_packs':
        for (const ad of addons) if (a.uuids.includes(ad.uuid)) ad.isDefault = a.isDefault
        return snap()
      case 'mark_all_current_default': return snap()
      case 'reset_default_detection': return snap()
      case 'import_addons': {
        const steps = ['Extracting Cool Addon.mcaddon', 'Installing behavior pack 1/2', 'Installing resource pack 2/2']
        for (let i = 0; i < steps.length; i++) {
          emit('import-progress', { message: steps[i], progress: i / steps.length, step: null, log: steps[i] })
          for (let j = 1; j <= 5; j++) {
            await sleep(140)
            emit('import-progress', { message: null, progress: -1, step: { label: 'Copying files', current: j * 4, total: 20 }, log: null })
          }
        }
        const nb = addon(300 + addons.length, 'Cool Addon', 'behavior', { description: 'Freshly imported.' })
        addons.push(nb)
        return {
          report: {
            imported: [{ name: 'Cool Addon', uuid: nb.uuid, path: nb.path, packType: 'behavior', development: false, version: [1, 0, 0], updatedFrom: null, source: 'Cool Addon' },
              { name: 'Faithful 32x', uuid: uuid(102), path: 'resource_packs/Faithful_32x', packType: 'resource', development: false, version: [1, 3, 0], updatedFrom: [1, 2, 0], source: 'x' }],
            warnings: ['Cool Addon requires Minecraft 1.21.60 but the server runs 1.21.50. It may not work correctly.'],
            errors: [], log: steps
          },
          snapshot: snap(), autoEnabled: 1
        }
      }
      case 'check_updates': return { currentVersion: '2.0.0', latestVersion: '2.0.0', releaseUrl: '', releaseNotes: '', updateAvailable: false }
      case 'get_icon': return null
      case 'reveal_addon': return '/srv/bedrock/' + a.id
      case 'plugin:app|version': return '2.0.0'
      default: return null
    }
  }, { shouldMockEvents: true })
}
