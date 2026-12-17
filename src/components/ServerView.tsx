import { Activity, Globe2, Hash, MapPin, Server, Signal, Users } from 'lucide-react'
import type { ReactNode } from 'react'
import { McText } from '../lib/mc'
import { useStore } from '../lib/store'
import { Button, cx } from './ui'

function Tile({ icon, label, value, sub }: { icon: ReactNode; label: string; value: ReactNode; sub?: ReactNode }) {
  return (
    <div className="p-4 rounded-2xl bg-surface border border-line">
      <div className="flex items-center gap-2 text-xs text-muted">{icon}{label}</div>
      <div className="mt-2 text-xl font-semibold tracking-tight truncate">{value}</div>
      {sub && <div className="mt-0.5 text-xs text-faint truncate">{sub}</div>}
    </div>
  )
}

const HIGHLIGHT = [
  'server-name', 'level-name', 'gamemode', 'difficulty', 'max-players', 'server-port', 'server-portv6', 'online-mode',
  'allow-cheats', 'view-distance', 'tick-distance', 'default-player-permission-level', 'texturepack-required', 'level-seed'
]

export function ServerView() {
  const snapshot = useStore((s) => s.snapshot)
  const status = useStore((s) => s.status)
  const { openModal } = useStore.getState()
  const props = snapshot?.properties ?? {}
  const ping = status.ping
  const rest = Object.keys(props).filter((k) => !HIGHLIGHT.includes(k)).sort()
  const enabledTotal = (snapshot?.worlds ?? []).reduce((n, w) => n + w.behavior.length + w.resource.length, 0)

  return (
    <div className="space-y-6">
      <div className="grid grid-cols-2 xl:grid-cols-4 gap-3">
        <Tile
          icon={<Activity className="size-3.5" />}
          label="Status"
          value={<span className={cx(status.state === 'running' ? 'text-accent' : status.state === 'stopped' ? 'text-danger' : 'text-warn')}>
            {status.state === 'running' ? 'Online' : status.state === 'stopped' ? 'Offline' : status.state === 'missing' ? 'Not found' : '…'}
          </span>}
          sub={ping ? <McText text={ping.motd} /> : status.error ?? undefined}
        />
        <Tile icon={<Server className="size-3.5" />} label="Version" value={ping?.version || snapshot?.serverVersion || 'Unknown'} sub={ping ? 'Live' : snapshot?.serverVersion ? 'Last seen' : undefined} />
        <Tile icon={<Users className="size-3.5" />} label="Players" value={ping ? `${ping.players} / ${ping.maxPlayers}` : `— / ${props['max-players'] ?? '—'}`} sub={ping?.gamemode} />
        <Tile icon={<Signal className="size-3.5" />} label="Latency" value={ping ? `${ping.latencyMs} ms` : '—'} sub={`${snapshot?.addons.length ?? 0} packs installed · ${enabledTotal} enabled`} />
      </div>

      <div className="p-5 rounded-2xl bg-surface border border-line">
        <div className="flex items-center gap-3">
          <MapPin className="size-4 text-muted" />
          <div className="flex-1 min-w-0">
            <div className="text-xs text-muted">{snapshot?.connectionType === 'sftp' ? 'SFTP connection' : 'Local folder'}</div>
            <div className="font-mono text-sm truncate selectable">{snapshot?.location}</div>
          </div>
          <Button variant="subtle" onClick={() => openModal('connection')}>Change</Button>
        </div>
      </div>

      <div className="p-5 rounded-2xl bg-surface border border-line">
        <h3 className="flex items-center gap-2 text-sm font-semibold"><Globe2 className="size-4 text-muted" />Worlds</h3>
        <div className="mt-3 grid sm:grid-cols-2 gap-2">
          {snapshot?.worlds.map((w) => (
            <div key={w.name} className="flex items-center gap-3 p-3 rounded-xl bg-surface-2 border border-line">
              <span className="flex-1 truncate text-sm font-medium">{w.name}</span>
              {w.name === props['level-name'] && <span className="text-[11px] font-semibold text-accent">ACTIVE</span>}
              <span className="text-xs text-muted tabular-nums">{w.behavior.length} BP · {w.resource.length} RP</span>
            </div>
          ))}
          {!snapshot?.worlds.length && <div className="text-sm text-muted">No worlds yet. Start the server once to create one.</div>}
        </div>
      </div>

      <div className="p-5 rounded-2xl bg-surface border border-line">
        <h3 className="flex items-center gap-2 text-sm font-semibold"><Hash className="size-4 text-muted" />server.properties</h3>
        {Object.keys(props).length ? (
          <div className="mt-3 grid md:grid-cols-2 gap-x-8">
            {[...HIGHLIGHT.filter((k) => k in props), ...rest].map((k) => (
              <div key={k} className="flex items-center gap-4 py-2 border-b border-line">
                <span className="flex-1 text-xs font-mono text-muted truncate">{k}</span>
                <span className="text-[13px] font-medium truncate max-w-[50%] selectable">{props[k] || <span className="text-faint">empty</span>}</span>
              </div>
            ))}
          </div>
        ) : (
          <p className="mt-2 text-sm text-muted">server.properties wasn't found in the server folder.</p>
        )}
      </div>
    </div>
  )
}
