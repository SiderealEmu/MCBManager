import { invoke } from '@tauri-apps/api/core'
import { listen, type UnlistenFn } from '@tauri-apps/api/event'
import type {
  ConnectionInput, ImportEvent, ImportReport, PackType, ServerStatus, Settings, Snapshot, UpdateInfo, AppError
} from './types'

export class ApiError extends Error {
  code: string
  constructor(e: AppError) {
    super(e.message)
    this.code = e.code
  }
}

async function call<T>(cmd: string, args?: Record<string, unknown>): Promise<T> {
  try {
    return await invoke<T>(cmd, args)
  } catch (e) {
    if (e && typeof e === 'object' && 'message' in e) throw new ApiError(e as AppError)
    throw new ApiError({ code: 'error', message: String(e) })
  }
}

export const api = {
  getSettings: () => call<Settings>('get_settings'),
  updateSettings: (patch: Partial<Pick<Settings, 'theme' | 'autoEnableAfterImport' | 'checkForUpdates' | 'defaultPacksDetected'>>) =>
    call<Settings>('update_settings', { patch }),
  testConnection: (input: ConnectionInput) =>
    call<{ looksLikeServer: boolean; message: string }>('test_connection', { input }),
  saveConnection: (input: ConnectionInput) => call<Settings>('save_connection', { input }),
  refresh: () => call<Snapshot>('refresh_library'),
  setEnabled: (world: string, id: string, enabled: boolean) => call<Snapshot>('set_addon_enabled', { world, id, enabled }),
  setSubpack: (world: string, id: string, subpack: string | null) =>
    call<Snapshot>('set_addon_subpack', { world, id, subpack }),
  bulkSetEnabled: (world: string, ids: string[], enabled: boolean) =>
    call<{ snapshot: Snapshot; changed: number; skipped: string[] }>('bulk_set_enabled', { world, ids, enabled }),
  reorder: (world: string, packType: PackType, order: string[]) => call<Snapshot>('reorder_addons', { world, packType, order }),
  deleteAddons: (ids: string[]) => call<number>('delete_addons', { ids }),
  icon: (path: string) => call<string | null>('get_icon', { path }),
  setDefaultPacks: (uuids: string[], isDefault: boolean) => call<Snapshot>('set_default_packs', { uuids, isDefault }),
  markAllCurrentDefault: () => call<Snapshot>('mark_all_current_default'),
  resetDefaultDetection: () => call<Snapshot>('reset_default_detection'),
  importAddons: (paths: string[], toDevelopment: boolean, world: string | null) =>
    call<{ report: ImportReport; snapshot: Snapshot; autoEnabled: number }>('import_addons', { paths, toDevelopment, world }),
  status: (force = false) => call<ServerStatus>('get_status', { force }),
  checkUpdates: () => call<UpdateInfo>('check_updates'),
  revealAddon: (id: string) => call<string | null>('reveal_addon', { id }),
  openUrl: (url: string) => call<void>('open_url', { url })
}

export const events = {
  status: (cb: (s: ServerStatus) => void): Promise<UnlistenFn> => listen<ServerStatus>('status', (e) => cb(e.payload)),
  library: (cb: (s: Snapshot) => void): Promise<UnlistenFn> => listen<Snapshot>('library', (e) => cb(e.payload)),
  deleteState: (cb: (e: { id: string; state: string | null; error: string | null }) => void): Promise<UnlistenFn> =>
    listen('delete-state', (e) => cb(e.payload as { id: string; state: string | null; error: string | null })),
  importProgress: (cb: (e: ImportEvent) => void): Promise<UnlistenFn> =>
    listen<ImportEvent>('import-progress', (e) => cb(e.payload))
}

export const SUPPORTED_EXTENSIONS = ['mcaddon', 'mcpack', 'zip']
export const versionString = (v: number[]) => v.join('.')
