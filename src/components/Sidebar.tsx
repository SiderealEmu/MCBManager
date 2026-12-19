import { motion } from 'motion/react'
import { Box, ChevronDown, Code2, Download, Globe2, Moon, Palette, Server, Settings, Sun, Users } from 'lucide-react'
import type { ReactNode } from 'react'
import logo from '../assets/logo.png'
import { api } from '../lib/api'
import { versionLabel } from '../lib/buildInfo'
import { packsForView, useStore, type View } from '../lib/store'
import type { ServerStatus } from '../lib/types'
import { cx } from './ui'

const STATE_LABEL: Record<ServerStatus['state'], string> = {
  running: 'Running',
  stopped: 'Stopped',
  missing: 'Server not found',
  unconfigured: 'Not configured',
  '': 'Checking…'
}

function StatusDot({ state }: { state: ServerStatus['state'] }) {
  const color =
    state === 'running' ? 'bg-accent' : state === 'stopped' ? 'bg-danger' : state === '' ? 'bg-faint' : 'bg-warn'
  return (
    <span className="relative grid place-items-center size-2.5">
      {state === 'running' && <span className="absolute inset-0 rounded-full bg-accent animate-ping opacity-50" />}
      <span className={cx('relative size-2.5 rounded-full', color)} />
    </span>
  )
}

function ServerCard() {
  const status = useStore((s) => s.status)
  const snapshot = useStore((s) => s.snapshot)
  const view = useStore((s) => s.view)
  const setView = useStore((s) => s.setView)
  const props = snapshot?.properties ?? {}
  const ping = status.ping
  const name = ping?.motd || props['server-name'] || 'Bedrock Server'
  const version = ping?.version || snapshot?.serverVersion

  return (
    <button
      onClick={() => setView('server')}
      className={cx(
        'w-full text-left rounded-xl p-3.5 border transition-all',
        view === 'server' ? 'bg-surface-3 border-line-strong' : 'bg-surface-2 border-line hover:border-line-strong'
      )}
    >
      <div className="flex items-center gap-2">
        <StatusDot state={status.state} />
        <span
          className={cx(
            'text-xs font-semibold uppercase tracking-wider',
            status.state === 'running' ? 'text-accent' : status.state === 'stopped' ? 'text-danger' : 'text-muted'
          )}
        >
          {STATE_LABEL[status.state]}
        </span>
        {ping && <span className="ml-auto text-[11px] text-faint font-mono">{ping.latencyMs} ms</span>}
      </div>
      <div className="mt-2 font-semibold text-[15px] truncate" title={name}>{name.replace(/§./g, '')}</div>
      <div className="mt-1.5 flex items-center gap-3 text-xs text-muted">
        <span className="inline-flex items-center gap-1"><Server className="size-3.5" />{version ? `v${version}` : 'Unknown'}</span>
        {ping && (
          <span className="inline-flex items-center gap-1"><Users className="size-3.5" />{ping.players}/{ping.maxPlayers}</span>
        )}
      </div>
      <div className="mt-2 text-[11px] text-faint font-mono truncate" title={snapshot?.location}>
        {snapshot?.location}
      </div>
    </button>
  )
}

function WorldPicker() {
  const worlds = useStore((s) => s.snapshot?.worlds) ?? []
  const world = useStore((s) => s.world)
  const setWorld = useStore((s) => s.setWorld)
  const levelName = useStore((s) => s.snapshot?.properties['level-name'])
  return (
    <div>
      <div className="px-1 mb-1.5 text-[11px] font-semibold uppercase tracking-wider text-faint">World</div>
      <div className="relative">
        <Globe2 className="absolute left-3 top-1/2 -translate-y-1/2 size-4 text-muted pointer-events-none" />
        <select
          value={world}
          onChange={(e) => setWorld(e.target.value)}
          disabled={!worlds.length}
          className="appearance-none w-full h-10 pl-9 pr-8 rounded-xl bg-surface-2 border border-line hover:border-line-strong text-sm font-medium truncate focus:outline-none focus:border-accent/60"
        >
          {!worlds.length && <option>No worlds found</option>}
          {worlds.map((w) => (
            <option key={w.name} value={w.name}>
              {w.name}{w.name === levelName ? ' (active)' : ''}
            </option>
          ))}
        </select>
        <ChevronDown className="absolute right-3 top-1/2 -translate-y-1/2 size-4 text-muted pointer-events-none" />
      </div>
    </div>
  )
}

function NavItem({ view, icon, label }: { view: View; icon: ReactNode; label: string }) {
  const current = useStore((s) => s.view)
  const setView = useStore((s) => s.setView)
  const snapshot = useStore((s) => s.snapshot)
  const world = useStore((s) => s.world)
  const showDefaults = useStore((s) => s.showDefaults)
  const packs = packsForView(snapshot?.addons ?? [], view, world).filter((a) => showDefaults || !a.isDefault)
  const w = snapshot?.worlds.find((x) => x.name === world)
  const type = view.includes('resource') ? 'resource' : 'behavior'
  const enabled = packs.filter((a) => w?.[type].includes(a.uuid)).length
  const issues = packs.filter((a) => a.missingDependencies.length || a.duplicateOf).length
  const active = current === view

  return (
    <button
      onClick={() => setView(view)}
      className={cx(
        'relative w-full flex items-center gap-3 h-10 px-3 rounded-xl text-sm font-medium transition-colors',
        active ? 'text-fg' : 'text-muted hover:text-fg hover:bg-surface-2'
      )}
    >
      {active && (
        <motion.span
          layoutId="nav-active"
          className="absolute inset-0 rounded-xl bg-surface-3 ring-1 ring-line-strong"
          transition={{ type: 'spring', stiffness: 500, damping: 40 }}
        />
      )}
      <span className="relative">{icon}</span>
      <span className="relative flex-1 text-left truncate">{label}</span>
      {issues > 0 && <span className="relative size-1.5 rounded-full bg-danger" title={`${issues} need attention`} />}
      <span className="relative text-xs tabular-nums text-faint">
        {enabled}/{packs.length}
      </span>
    </button>
  )
}

export function Sidebar() {
  const snapshot = useStore((s) => s.snapshot)
  const openModal = useStore((s) => s.openModal)
  const update = useStore((s) => s.update)
  const settings = useStore((s) => s.settings)
  const setSettings = useStore((s) => s.setSettings)
  const hasDevBp = snapshot?.addons.some((a) => a.development && a.packType === 'behavior')
  const hasDevRp = snapshot?.addons.some((a) => a.development && a.packType === 'resource')
  const dark = document.documentElement.classList.contains('dark')

  return (
    <aside className="w-[272px] shrink-0 h-full flex flex-col border-r border-line bg-surface/60 backdrop-blur">
      <div className="flex items-center gap-3 px-5 h-16 shrink-0">
        <img src={logo} alt="" className="size-8 rounded-lg shadow-lg" draggable={false} />
        <div className="leading-tight">
          <div className="font-semibold tracking-tight">MCBManager</div>
          <div className="text-[11px] text-faint">Bedrock addon manager</div>
        </div>
      </div>

      <div className="px-4 space-y-4 flex-1 overflow-y-auto pb-4">
        <ServerCard />
        <WorldPicker />
        <nav className="space-y-1">
          <div className="px-1 mb-1.5 text-[11px] font-semibold uppercase tracking-wider text-faint">Packs</div>
          <NavItem view="behavior" icon={<Box className="size-4 text-bp" />} label="Behavior packs" />
          <NavItem view="resource" icon={<Palette className="size-4 text-rp" />} label="Resource packs" />
          {(hasDevBp || hasDevRp) && (
            <div className="px-1 pt-3 mb-1.5 text-[11px] font-semibold uppercase tracking-wider text-faint">Development</div>
          )}
          {hasDevBp && <NavItem view="dev-behavior" icon={<Code2 className="size-4 text-bp" />} label="Dev behavior" />}
          {hasDevRp && <NavItem view="dev-resource" icon={<Code2 className="size-4 text-rp" />} label="Dev resource" />}
        </nav>
      </div>

      <div className="p-3 border-t border-line space-y-2">
        {update && (
          <button
            onClick={() => api.openUrl(update.releaseUrl)}
            className="w-full flex items-center gap-2.5 px-3 h-10 rounded-xl bg-accent/10 text-accent text-sm font-medium ring-1 ring-inset ring-accent/25 hover:bg-accent/15"
          >
            <Download className="size-4" />
            Update to v{update.latestVersion}
          </button>
        )}
        <div className="flex gap-1">
          <button
            onClick={() => openModal('settings')}
            className="flex-1 flex items-center gap-2.5 px-3 h-10 rounded-xl text-sm font-medium text-muted hover:text-fg hover:bg-surface-2"
          >
            <Settings className="size-4" /> Settings
          </button>
          <button
            title="Toggle theme"
            onClick={async () => setSettings(await api.updateSettings({ theme: dark ? 'light' : 'dark' }))}
            className="size-10 grid place-items-center rounded-xl text-muted hover:text-fg hover:bg-surface-2"
          >
            {settings && dark ? <Sun className="size-4" /> : <Moon className="size-4" />}
          </button>
        </div>
        <div className="px-3 text-[11px] text-faint truncate select-text" title="App version and build">
          {versionLabel()}
        </div>
      </div>
    </aside>
  )
}
