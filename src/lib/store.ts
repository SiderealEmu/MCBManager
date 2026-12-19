import type { ReactNode } from 'react'
import { create } from 'zustand'
import { api, ApiError } from './api'
import { stripFormatting } from './mc'
import type { Addon, PackType, ServerStatus, Settings, Snapshot, UpdateInfo } from './types'

export type View = 'behavior' | 'resource' | 'dev-behavior' | 'dev-resource' | 'server'

export interface Toast {
  id: number
  kind: 'success' | 'error' | 'info' | 'warning'
  title: string
  body?: string
}

export interface ConfirmRequest {
  title: string
  body: ReactNode
  confirmLabel: string
  danger?: boolean
  resolve: (ok: boolean) => void
}

interface State {
  ready: boolean
  settings: Settings | null
  snapshot: Snapshot | null
  status: ServerStatus
  loading: boolean
  loadError: string | null
  view: View
  world: string
  search: string
  showDefaults: boolean
  selected: string[]
  detailsId: string | null
  modal: null | 'settings' | 'import' | 'connection' | 'defaults' | 'firstRun'
  importPaths: string[]
  toasts: Toast[]
  confirmReq: ConfirmRequest | null
  update: UpdateInfo | null
  pending: Record<string, boolean>
}

interface Actions {
  init: () => Promise<void>
  refresh: (quiet?: boolean) => Promise<void>
  setSnapshot: (s: Snapshot) => void
  setSettings: (s: Settings) => void
  setStatus: (s: ServerStatus) => void
  setView: (v: View) => void
  setWorld: (w: string) => void
  setSearch: (q: string) => void
  setShowDefaults: (v: boolean) => void
  toggleSelected: (id: string, on?: boolean) => void
  setSelected: (ids: string[]) => void
  openDetails: (id: string | null) => void
  openModal: (m: State['modal'], importPaths?: string[]) => void
  toast: (t: Omit<Toast, 'id'>) => void
  dismissToast: (id: number) => void
  confirm: (r: Omit<ConfirmRequest, 'resolve'>) => Promise<boolean>
  resolveConfirm: (ok: boolean) => void
  fail: (e: unknown, title?: string) => void
  setEnabled: (addon: Addon, enabled: boolean) => Promise<void>
  reorder: (packType: PackType, order: string[]) => Promise<void>
  setSubpack: (addon: Addon, subpack: string | null) => Promise<void>
  bulkEnable: (ids: string[], enabled: boolean) => Promise<void>
  deleteAddons: (addons: Addon[]) => Promise<void>
  setUpdate: (u: UpdateInfo | null) => void
  setDefault: (uuids: string[], isDefault: boolean) => Promise<void>
}

let toastId = 1

export const useStore = create<State & Actions>((set, get) => ({
  ready: false,
  settings: null,
  snapshot: null,
  status: { state: '', ping: null, error: null },
  loading: false,
  loadError: null,
  view: 'behavior',
  world: localStorage.getItem('mcb.world') ?? '',
  search: '',
  showDefaults: localStorage.getItem('mcb.showDefaults') === '1',
  selected: [],
  detailsId: null,
  modal: null,
  importPaths: [],
  toasts: [],
  confirmReq: null,
  update: null,
  pending: {},

  init: async () => {
    const settings = await api.getSettings()
    set({ settings, ready: true })
    if (settings.configured) {
      await get().refresh()
      if (!get().settings?.defaultPacksDetected && get().snapshot?.addons.length) set({ modal: 'firstRun' })
    }
    api.status(true).then((s) => set({ status: s })).catch(() => {})
    if (settings.checkForUpdates) {
      api.checkUpdates().then((u) => u.updateAvailable && set({ update: u })).catch(() => {})
    }
  },

  refresh: async (quiet = false) => {
    if (!quiet) set({ loading: true })
    try {
      const snapshot = await api.refresh()
      get().setSnapshot(snapshot)
      set({ loadError: null })
    } catch (e) {
      set({ loadError: e instanceof Error ? e.message : String(e) })
      if (!quiet) get().fail(e, "Couldn't load addons")
    } finally {
      set({ loading: false })
    }
  },

  setSnapshot: (snapshot) => {
    const names = snapshot.worlds.map((w) => w.name)
    let world = get().world
    if (!names.includes(world)) {
      world = snapshot.properties['level-name'] && names.includes(snapshot.properties['level-name'])
        ? snapshot.properties['level-name']
        : names[0] ?? ''
    }
    const ids = new Set(snapshot.addons.map((a) => a.id))
    let view = get().view
    if (view === 'dev-behavior' && !snapshot.addons.some((a) => a.development && a.packType === 'behavior')) view = 'behavior'
    if (view === 'dev-resource' && !snapshot.addons.some((a) => a.development && a.packType === 'resource')) view = 'resource'
    set({
      snapshot,
      world,
      view,
      selected: get().selected.filter((id) => ids.has(id)),
      detailsId: get().detailsId && ids.has(get().detailsId!) ? get().detailsId : null
    })
  },
  setSettings: (settings) => set({ settings }),
  setStatus: (status) => set({ status }),
  setView: (view) => set({ view, selected: [] }),
  setWorld: (world) => {
    localStorage.setItem('mcb.world', world)
    set({ world })
  },
  setSearch: (search) => set({ search }),
  setShowDefaults: (showDefaults) => {
    localStorage.setItem('mcb.showDefaults', showDefaults ? '1' : '0')
    set({ showDefaults })
  },
  toggleSelected: (id, on) => {
    const sel = new Set(get().selected)
    const next = on ?? !sel.has(id)
    if (next) sel.add(id)
    else sel.delete(id)
    set({ selected: [...sel] })
  },
  setSelected: (selected) => set({ selected }),
  openDetails: (detailsId) => set({ detailsId }),
  openModal: (modal, importPaths) => set({ modal, importPaths: importPaths ?? [] }),
  toast: (t) => {
    const id = toastId++
    set({ toasts: [...get().toasts, { ...t, id }] })
    setTimeout(() => get().dismissToast(id), t.kind === 'error' ? 7000 : 4000)
  },
  dismissToast: (id) => set({ toasts: get().toasts.filter((t) => t.id !== id) }),
  confirm: (r) => new Promise<boolean>((resolve) => set({ confirmReq: { ...r, resolve } })),
  resolveConfirm: (ok) => {
    get().confirmReq?.resolve(ok)
    set({ confirmReq: null })
  },
  fail: (e, title) => {
    const err = e instanceof ApiError ? e : new ApiError({ code: 'error', message: String(e) })
    if (err.code === 'server_running') {
      get().toast({ kind: 'warning', title: 'Server is running', body: err.message })
      api.status(true).then((s) => set({ status: s })).catch(() => {})
      return
    }
    get().toast({ kind: 'error', title: title ?? 'Something went wrong', body: err.message })
  },

  setEnabled: async (addon, enabled) => {
    const { world, snapshot } = get()
    if (!world || !snapshot) {
      get().toast({ kind: 'warning', title: 'No world selected', body: 'Pick a world in the sidebar first.' })
      return
    }
    // Optimistic update keeps the switch instant even over SFTP.
    const key = addon.packType
    const optimistic: Snapshot = {
      ...snapshot,
      worlds: snapshot.worlds.map((w) =>
        w.name !== world
          ? w
          : { ...w, [key]: enabled ? [...w[key].filter((u) => u !== addon.uuid), addon.uuid] : w[key].filter((u) => u !== addon.uuid) }
      )
    }
    set({ snapshot: optimistic, pending: { ...get().pending, [addon.id]: true } })
    try {
      get().setSnapshot(await api.setEnabled(world, addon.id, enabled))
      const missing = addon.missingDependencies.length
      if (enabled && missing) {
        get().toast({
          kind: 'warning',
          title: `Enabled ${stripFormatting(addon.name)}`,
          body: `It needs ${missing} pack${missing === 1 ? '' : 's'} MCBManager can't find. If the server doesn't load it, install the missing dependencies.`
        })
      }
    } catch (e) {
      set({ snapshot })
      get().fail(e, `Couldn't ${enabled ? 'enable' : 'disable'} ${addon.name}`)
    } finally {
      const p = { ...get().pending }
      delete p[addon.id]
      set({ pending: p })
    }
  },

  setSubpack: async (addon, subpack) => {
    const { world, snapshot } = get()
    if (!world || !snapshot) return
    const optimistic: Snapshot = {
      ...snapshot,
      worlds: snapshot.worlds.map((w) => {
        if (w.name !== world) return w
        const subpacks = { ...w.subpacks }
        if (subpack) subpacks[addon.uuid] = subpack
        else delete subpacks[addon.uuid]
        return { ...w, subpacks }
      })
    }
    set({ snapshot: optimistic })
    try {
      get().setSnapshot(await api.setSubpack(world, addon.id, subpack))
    } catch (e) {
      set({ snapshot })
      get().fail(e, "Couldn't change the subpack")
    }
  },

  reorder: async (packType, order) => {
    const { world, snapshot } = get()
    if (!world || !snapshot) return
    const optimistic: Snapshot = {
      ...snapshot,
      worlds: snapshot.worlds.map((w) => {
        if (w.name !== world) return w
        const rest = w[packType].filter((u) => !order.includes(u))
        return { ...w, [packType]: [...order, ...rest] }
      })
    }
    set({ snapshot: optimistic })
    try {
      get().setSnapshot(await api.reorder(world, packType, order))
    } catch (e) {
      set({ snapshot })
      get().fail(e, "Couldn't change load order")
    }
  },

  bulkEnable: async (ids, enabled) => {
    const { world } = get()
    if (!world) {
      get().toast({ kind: 'warning', title: 'No world selected', body: 'Pick a world in the sidebar first.' })
      return
    }
    try {
      const missing = enabled
        ? (get().snapshot?.addons ?? []).filter((a) => ids.includes(a.id) && a.missingDependencies.length).length
        : 0
      const r = await api.bulkSetEnabled(world, ids, enabled)
      get().setSnapshot(r.snapshot)
      set({ selected: [] })
      const notes = [
        r.skipped.length ? `Skipped: ${r.skipped.join(', ')}` : '',
        missing ? `${missing} of them ${missing === 1 ? 'is' : 'are'} missing dependencies.` : ''
      ].filter(Boolean)
      get().toast({
        kind: notes.length ? 'warning' : 'success',
        title: `${enabled ? 'Enabled' : 'Disabled'} ${r.changed} pack${r.changed === 1 ? '' : 's'}`,
        body: notes.length ? notes.join(' ') : undefined
      })
    } catch (e) {
      get().fail(e)
    }
  },

  deleteAddons: async (addons) => {
    if (!addons.length) return
    try {
      const n = await api.deleteAddons(addons.map((a) => a.id))
      set({ selected: get().selected.filter((id) => !addons.some((a) => a.id === id)) })
      if (n > 1) get().toast({ kind: 'info', title: `Deleting ${n} packs in the background` })
    } catch (e) {
      get().fail(e, "Couldn't delete")
    }
  },

  setUpdate: (update) => set({ update }),

  setDefault: async (uuids, isDefault) => {
    try {
      get().setSnapshot(await api.setDefaultPacks(uuids, isDefault))
      set({ settings: await api.getSettings() })
    } catch (e) {
      get().fail(e)
    }
  }
}))

/** Packs for a given sidebar view. */
export function packsForView(addons: Addon[], view: View, world: string | null): Addon[] {
  return packsOfType(addons, view).filter((a) => !a.world || a.world === world)
}

function packsOfType(addons: Addon[], view: View): Addon[] {
  switch (view) {
    case 'behavior':
      return addons.filter((a) => a.packType === 'behavior' && !a.development)
    case 'resource':
      return addons.filter((a) => a.packType === 'resource' && !a.development)
    case 'dev-behavior':
      return addons.filter((a) => a.packType === 'behavior' && a.development)
    case 'dev-resource':
      return addons.filter((a) => a.packType === 'resource' && a.development)
    default:
      return []
  }
}

export const viewPackType = (v: View): PackType => (v === 'resource' || v === 'dev-resource' ? 'resource' : 'behavior')
