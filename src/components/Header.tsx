import { Eye, EyeOff, FileDown, Lock, RefreshCw, Search, X } from 'lucide-react'
import { useEffect, useRef } from 'react'
import { useStore } from '../lib/store'
import { Button, IconButton, Kbd, cx } from './ui'

const TITLES = {
  behavior: 'Behavior packs',
  resource: 'Resource packs',
  'dev-behavior': 'Development behavior packs',
  'dev-resource': 'Development resource packs',
  server: 'Server'
}

export const isMac = navigator.userAgent.includes('Mac')

export function Header() {
  const view = useStore((s) => s.view)
  const search = useStore((s) => s.search)
  const world = useStore((s) => s.world)
  const loading = useStore((s) => s.loading)
  const showDefaults = useStore((s) => s.showDefaults)
  const { setSearch, refresh, openModal, setShowDefaults } = useStore.getState()
  const ref = useRef<HTMLInputElement>(null)

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if ((e.metaKey || e.ctrlKey) && e.key.toLowerCase() === 'k') {
        e.preventDefault()
        ref.current?.focus()
        ref.current?.select()
      }
    }
    window.addEventListener('keydown', onKey)
    return () => window.removeEventListener('keydown', onKey)
  }, [])

  return (
    <header className="h-16 shrink-0 flex items-center gap-3 px-6 border-b border-line">
      <div className="min-w-0 mr-auto">
        <h1 className="text-[17px] font-semibold tracking-tight truncate">{TITLES[view]}</h1>
        {view !== 'server' && world && <div className="text-xs text-muted truncate">World · {world}</div>}
      </div>
      {view !== 'server' && (
        <>
          <div className="relative w-72">
            <Search className="absolute left-3 top-1/2 -translate-y-1/2 size-4 text-faint" />
            <input
              ref={ref}
              value={search}
              onChange={(e) => setSearch(e.target.value)}
              onKeyDown={(e) => e.key === 'Escape' && (setSearch(''), ref.current?.blur())}
              placeholder="Search packs"
              spellCheck={false}
              className="w-full h-9 pl-9 pr-14 rounded-lg bg-surface-2 border border-line text-sm placeholder:text-faint focus:outline-none focus:border-accent/60 focus:ring-4 focus:ring-accent/10"
            />
            <span className="absolute right-2 top-1/2 -translate-y-1/2 flex items-center gap-0.5">
              {search ? (
                <IconButton label="Clear search" className="size-6" onClick={() => setSearch('')}><X className="size-3.5" /></IconButton>
              ) : (
                <><Kbd>{isMac ? '⌘' : 'Ctrl'}</Kbd><Kbd>K</Kbd></>
              )}
            </span>
          </div>
          <Button
            variant="ghost"
            onClick={() => setShowDefaults(!showDefaults)}
            icon={showDefaults ? <Eye className="size-4" /> : <EyeOff className="size-4" />}
            className={cx(showDefaults && 'text-fg')}
            title="Show or hide default packs"
          >
            Defaults
          </Button>
        </>
      )}
      <IconButton label="Refresh (F5)" onClick={() => refresh()} disabled={loading} className="size-9">
        <RefreshCw className={cx('size-4', loading && 'animate-spin')} />
      </IconButton>
      <Button variant="primary" icon={<FileDown className="size-4" />} onClick={() => openModal('import')}>
        Import
      </Button>
    </header>
  )
}

export function RunningBanner() {
  const running = useStore((s) => s.status.state === 'running')
  const local = useStore((s) => s.snapshot?.connectionType === 'local')
  if (!running) return null
  return (
    <div className="flex items-center gap-3 px-6 py-2.5 bg-warn/10 border-b border-warn/25 text-sm">
      <Lock className="size-4 text-warn" />
      <span className="font-medium">The server is running.</span>
      <span className="text-muted">
        Changes are locked until it stops{local ? '' : ' (status comes from pinging the server)'}, so files aren't changed while they're in use.
      </span>
    </div>
  )
}
