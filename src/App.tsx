import { getCurrentWebview } from '@tauri-apps/api/webview'
import { getCurrentWindow } from '@tauri-apps/api/window'
import { AlertTriangle, CloudOff, RefreshCw, Settings2 } from 'lucide-react'
import { useEffect, useState } from 'react'
import { events } from './lib/api'
import { useStore } from './lib/store'
import { AddonList } from './components/AddonList'
import { DetailsDrawer } from './components/DetailsDrawer'
import { Header, RunningBanner } from './components/Header'
import { ImportDialog } from './components/ImportDialog'
import { ConfirmDialog, DropOverlay, FirstRunDialog, Toasts } from './components/Overlays'
import { ServerView } from './components/ServerView'
import { SettingsDialog } from './components/SettingsDialog'
import { Sidebar } from './components/Sidebar'
import { Button, Spinner } from './components/ui'
import { Welcome } from './components/Welcome'

function useTheme() {
  const theme = useStore((s) => s.settings?.theme ?? 'dark')
  useEffect(() => {
    const media = window.matchMedia('(prefers-color-scheme: dark)')
    const apply = () => {
      const dark = theme === 'dark' || (theme === 'system' && media.matches)
      document.documentElement.classList.toggle('dark', dark)
    }
    apply()
    getCurrentWindow().setTheme(theme === 'system' ? null : theme).catch(() => {})
    media.addEventListener('change', apply)
    return () => media.removeEventListener('change', apply)
  }, [theme])
}

function useBackendEvents() {
  useEffect(() => {
    const st = useStore.getState
    const subs = [
      events.status((s) => st().setStatus(s)),
      events.library((s) => st().setSnapshot(s)),
      events.deleteState((e) => {
        const snap = st().snapshot
        if (snap) {
          const deleteStates = { ...snap.deleteStates }
          if (e.state) deleteStates[e.id] = e.state
          else delete deleteStates[e.id]
          useStore.setState({ snapshot: { ...snap, deleteStates } })
        }
        if (!e.state && e.error) st().toast({ kind: 'error', title: 'Delete failed', body: e.error })
      })
    ]
    return () => subs.forEach((p) => p.then((un) => un()))
  }, [])
}

function useShortcuts() {
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      const st = useStore.getState()
      const mod = e.metaKey || e.ctrlKey
      if (e.key === 'F5' || (mod && e.key.toLowerCase() === 'r')) {
        e.preventDefault()
        if (st.settings?.configured) st.refresh()
      } else if (mod && e.key.toLowerCase() === 'i' && st.settings?.configured) {
        e.preventDefault()
        st.openModal('import')
      } else if (mod && e.key === ',') {
        e.preventDefault()
        st.openModal('settings')
      }
    }
    window.addEventListener('keydown', onKey)
    return () => window.removeEventListener('keydown', onKey)
  }, [])
}

function useFileDrop() {
  const [over, setOver] = useState(false)
  useEffect(() => {
    const un = getCurrentWebview().onDragDropEvent((event) => {
      const st = useStore.getState()
      const allowed = !!st.settings?.configured && st.modal !== 'import'
      const p = event.payload
      if (p.type === 'enter' || p.type === 'over') setOver(allowed)
      else if (p.type === 'leave') setOver(false)
      else if (p.type === 'drop') {
        setOver(false)
        if (allowed && p.paths.length) st.openModal('import', p.paths)
      }
    })
    return () => {
      un.then((f) => f())
    }
  }, [])
  return over
}

function LoadError() {
  const error = useStore((s) => s.loadError)
  const loading = useStore((s) => s.loading)
  const { refresh, openModal } = useStore.getState()
  return (
    <div className="h-full grid place-items-center">
      <div className="text-center max-w-md">
        <div className="mx-auto size-16 rounded-2xl bg-danger/10 border border-danger/25 grid place-items-center">
          <CloudOff className="size-7 text-danger" />
        </div>
        <h3 className="mt-5 text-lg font-semibold">Couldn't reach your server files</h3>
        <p className="mt-2 text-sm text-muted break-words selectable">{error}</p>
        <div className="mt-5 flex justify-center gap-2">
          <Button variant="subtle" icon={<Settings2 className="size-4" />} onClick={() => openModal('connection')}>Connection settings</Button>
          <Button variant="primary" loading={loading} icon={<RefreshCw className="size-4" />} onClick={() => refresh()}>Retry</Button>
        </div>
      </div>
    </div>
  )
}

function ScanWarnings() {
  const warnings = useStore((s) => s.snapshot?.warnings) ?? []
  const [open, setOpen] = useState(false)
  if (!warnings.length) return null
  return (
    <div className="mb-5 rounded-xl border border-warn/25 bg-warn/5">
      <button onClick={() => setOpen(!open)} className="w-full flex items-center gap-3 px-4 h-10 text-sm text-left">
        <AlertTriangle className="size-4 text-warn" />
        <span>{warnings.length} pack folder{warnings.length === 1 ? '' : 's'} couldn't be read</span>
        <span className="ml-auto text-xs text-muted">{open ? 'Hide' : 'Show'}</span>
      </button>
      {open && (
        <ul className="px-4 pb-3 space-y-1 text-xs font-mono text-muted selectable">
          {warnings.map((w) => <li key={w}>{w}</li>)}
        </ul>
      )}
    </div>
  )
}

export default function App() {
  const ready = useStore((s) => s.ready)
  const configured = useStore((s) => s.settings?.configured)
  const snapshot = useStore((s) => s.snapshot)
  const loading = useStore((s) => s.loading)
  const loadError = useStore((s) => s.loadError)
  const view = useStore((s) => s.view)

  useTheme()
  useBackendEvents()
  useShortcuts()
  const dropping = useFileDrop()

  useEffect(() => {
    useStore.getState().init().catch((e) => useStore.getState().fail(e, "Couldn't start"))
  }, [])

  let content
  if (!ready) {
    content = <div className="h-full grid place-items-center"><Spinner className="size-6 text-accent" /></div>
  } else if (!configured) {
    content = <Welcome />
  } else {
    content = (
      <div className="h-full flex">
        <Sidebar />
        <main className="flex-1 min-w-0 flex flex-col">
          <Header />
          <RunningBanner />
          <div className="flex-1 overflow-y-auto">
            {!snapshot && loadError ? (
              <LoadError />
            ) : !snapshot && loading ? (
              <div className="h-full grid place-items-center text-muted"><Spinner className="size-6 text-accent" /></div>
            ) : (
              <div className="max-w-5xl mx-auto px-6 py-6 min-h-full">
                <ScanWarnings />
                {view === 'server' ? <ServerView /> : <AddonList />}
              </div>
            )}
          </div>
        </main>
        <DetailsDrawer />
      </div>
    )
  }

  return (
    <>
      {content}
      <ImportDialog />
      <SettingsDialog />
      <FirstRunDialog />
      <ConfirmDialog />
      <Toasts />
      <DropOverlay active={dropping} />
    </>
  )
}
