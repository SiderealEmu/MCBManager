import { AnimatePresence, motion } from 'motion/react'
import {
  AlertTriangle, Check, CheckCircle2, Copy, ExternalLink, FlaskConical, FolderOpen, Puzzle, Shield, ShieldOff, Trash2,
  X, XCircle
} from 'lucide-react'
import { useEffect, useState, type ReactNode } from 'react'
import { api, versionString } from '../lib/api'
import { McText } from '../lib/mc'
import { useStore, type View } from '../lib/store'
import type { Addon } from '../lib/types'
import { AddonIcon } from './AddonIcon'
import { AddonBadges, confirmDelete, revealAddon } from './AddonRow'
import { Badge, Button, IconButton, Switch } from './ui'

function Row({ label, children }: { label: string; children: ReactNode }) {
  return (
    <div className="flex items-baseline gap-4 py-2 border-b border-line last:border-0">
      <span className="w-32 shrink-0 text-xs text-muted">{label}</span>
      <span className="flex-1 min-w-0 text-[13px] break-words selectable">{children}</span>
    </div>
  )
}

function Block({ title, children, icon }: { title: string; children: ReactNode; icon?: ReactNode }) {
  return (
    <div className="mt-6">
      <h4 className="flex items-center gap-2 text-xs font-semibold uppercase tracking-wider text-faint mb-2">{icon}{title}</h4>
      {children}
    </div>
  )
}

function CopyButton({ text }: { text: string }) {
  const [done, setDone] = useState(false)
  return (
    <IconButton
      label="Copy"
      className="size-6"
      onClick={async () => {
        await navigator.clipboard.writeText(text)
        setDone(true)
        setTimeout(() => setDone(false), 1400)
      }}
    >
      {done ? <Check className="size-3.5 text-accent" /> : <Copy className="size-3.5" />}
    </IconButton>
  )
}

function viewFor(a: Addon): View {
  return a.development ? (a.packType === 'behavior' ? 'dev-behavior' : 'dev-resource') : a.packType
}

export function DetailsDrawer() {
  const detailsId = useStore((s) => s.detailsId)
  const snapshot = useStore((s) => s.snapshot)
  const world = useStore((s) => s.world)
  const locked = useStore((s) => s.status.state === 'running')
  const pending = useStore((s) => (detailsId ? !!s.pending[detailsId] : false))
  const { openDetails, setEnabled, setDefault, setView, setSubpack } = useStore.getState()
  const addon = snapshot?.addons.find((a) => a.id === detailsId) ?? null

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => e.key === 'Escape' && openDetails(null)
    window.addEventListener('keydown', onKey)
    return () => window.removeEventListener('keydown', onKey)
  }, [openDetails])

  const order = addon ? snapshot?.worlds.find((w) => w.name === world)?.[addon.packType] ?? [] : []
  const position = addon ? order.indexOf(addon.uuid) : -1
  const currentWorld = snapshot?.worlds.find((w) => w.name === world)
  const selectedSubpack = addon ? currentWorld?.subpacks?.[addon.uuid] ?? null : null
  const byUuid = new Map(snapshot?.addons.map((a) => [a.uuid, a]) ?? [])

  return (
    <AnimatePresence>
      {addon && (
        <>
          <motion.div
            key="scrim"
            className="fixed inset-0 z-30 bg-black/30"
            initial={{ opacity: 0 }}
            animate={{ opacity: 1 }}
            exit={{ opacity: 0 }}
            onClick={() => openDetails(null)}
          />
          <motion.aside
            key="drawer"
            initial={{ x: 40, opacity: 0 }}
            animate={{ x: 0, opacity: 1 }}
            exit={{ x: 40, opacity: 0 }}
            transition={{ type: 'spring', stiffness: 420, damping: 38 }}
            className="fixed right-0 top-0 bottom-0 z-40 w-[460px] max-w-[92vw] flex flex-col bg-surface border-l border-line-strong shadow-2xl"
          >
            <div className="relative px-6 pt-6 pb-5 border-b border-line overflow-hidden">
              <div className="absolute inset-0 grid-glow opacity-70 pointer-events-none" />
              <IconButton label="Close" onClick={() => openDetails(null)} className="absolute right-4 top-4">
                <X className="size-4" />
              </IconButton>
              <div className="relative flex gap-4">
                <AddonIcon addon={addon} size={72} className="rounded-2xl" />
                <div className="min-w-0 pt-1">
                  <h3 className="text-lg font-semibold leading-snug pr-8"><McText text={addon.name} /></h3>
                  <div className="mt-1 flex items-center gap-2 text-sm text-muted">
                    <span className="font-mono">v{versionString(addon.version)}</span>
                    <span>·</span>
                    <Badge tone={addon.packType === 'behavior' ? 'bp' : 'rp'}>
                      {addon.packType === 'behavior' ? 'Behavior' : 'Resource'}
                    </Badge>
                  </div>
                  <div className="mt-2 flex flex-wrap gap-1.5"><AddonBadges addon={addon} /></div>
                </div>
              </div>
              <div className="relative mt-5 flex items-center gap-3 p-3 rounded-xl bg-surface-2 border border-line">
                <div className="flex-1 min-w-0">
                  <div className="text-sm font-medium">{position >= 0 ? 'Enabled' : 'Disabled'} in {world || 'no world'}</div>
                  <div className="text-xs text-muted">
                    {position >= 0 ? `Load priority #${position + 1} of ${order.length}` : 'Not loaded by this world'}
                  </div>
                </div>
                <Switch
                  checked={position >= 0}
                  busy={pending}
                  disabled={locked || pending || !world}
                  onChange={(v) => setEnabled(addon, v)}
                />
              </div>
            </div>

            <div className="flex-1 overflow-y-auto px-6 pb-6">
              {(addon.missingDependencies.length > 0 || addon.duplicateOf || !addon.compatible) && (
                <div className="mt-5 space-y-2">
                  {addon.duplicateOf && (
                    <div className="flex gap-3 p-3 rounded-xl bg-danger/10 border border-danger/25 text-sm">
                      <AlertTriangle className="size-4 text-danger shrink-0 mt-0.5" />
                      <span>
                        This pack is installed in both the normal and development folders. Bedrock can't load either until
                        one copy is deleted. The other copy is at <code className="font-mono text-xs">{addon.duplicateOf}</code>.
                      </span>
                    </div>
                  )}
                  {addon.missingDependencies.length > 0 && (
                    <div className="flex gap-3 p-3 rounded-xl bg-danger/10 border border-danger/25 text-sm">
                      <XCircle className="size-4 text-danger shrink-0 mt-0.5" />
                      <span>
                        Missing {addon.missingDependencies.length} required pack(s). You can still enable it, but the server
                        may not load it until they're installed.
                      </span>
                    </div>
                  )}
                  {!addon.compatible && (
                    <div className="flex gap-3 p-3 rounded-xl bg-warn/10 border border-warn/25 text-sm">
                      <AlertTriangle className="size-4 text-warn shrink-0 mt-0.5" />
                      <span>
                        Requires Minecraft {versionString(addon.minEngineVersion)}, but the server runs {snapshot?.serverVersion}.
                      </span>
                    </div>
                  )}
                </div>
              )}

              {addon.description && (
                <p className="mt-5 text-sm leading-relaxed text-fg/90 whitespace-pre-line selectable">
                  <McText text={addon.description} />
                </p>
              )}

              <Block title="Details">
                <div>
                  {addon.author && <Row label="Author">{addon.author}</Row>}
                  {addon.url && (
                    <Row label="Website">
                      <button onClick={() => api.openUrl(addon.url)} className="inline-flex items-center gap-1 text-info hover:underline">
                        {addon.url.replace(/^https?:\/\//, '')} <ExternalLink className="size-3" />
                      </button>
                    </Row>
                  )}
                  {addon.license && <Row label="License">{addon.license}</Row>}
                  <Row label="Min engine">{versionString(addon.minEngineVersion)}</Row>
                  {addon.formatVersion && <Row label="Format version">{addon.formatVersion}</Row>}
                  <Row label="UUID">
                    <span className="inline-flex items-center gap-1 font-mono text-xs">{addon.uuid}<CopyButton text={addon.uuid} /></span>
                  </Row>
                  <Row label="Folder"><span className="font-mono text-xs">{addon.path}</span></Row>
                </div>
              </Block>

              {addon.dependencies.length > 0 && (
                <Block title="Dependencies" icon={<Puzzle className="size-3.5" />}>
                  <div className="space-y-1.5">
                    {addon.dependencies.map((d) => {
                      const dep = byUuid.get(d.id)
                      const missing = addon.missingDependencies.includes(d.id)
                      return (
                        <button
                          key={d.id}
                          disabled={!dep}
                          onClick={() => {
                            if (!dep) return
                            setView(viewFor(dep))
                            openDetails(dep.id)
                          }}
                          className="w-full flex items-center gap-3 p-2.5 rounded-xl bg-surface-2 border border-line text-left enabled:hover:border-line-strong"
                        >
                          {dep ? (
                            <AddonIcon addon={dep} size={32} className="rounded-lg" />
                          ) : (
                            <div className="size-8 rounded-lg bg-surface-3 grid place-items-center">
                              {d.minecraft ? <FlaskConical className="size-4 text-muted" /> : <XCircle className="size-4 text-danger" />}
                            </div>
                          )}
                          <div className="flex-1 min-w-0">
                            <div className="text-[13px] font-medium truncate">
                              {dep ? <McText text={dep.name} /> : d.id}
                            </div>
                            <div className="text-xs text-muted font-mono truncate">{d.version || 'any version'}</div>
                          </div>
                          {d.minecraft ? (
                            <Badge tone={d.beta ? 'warn' : 'neutral'}>{d.beta ? 'Beta API' : 'Minecraft'}</Badge>
                          ) : missing ? (
                            <Badge tone="danger">Not installed</Badge>
                          ) : (
                            <CheckCircle2 className="size-4 text-accent" />
                          )}
                        </button>
                      )
                    })}
                  </div>
                </Block>
              )}

              {addon.subpacks.length > 0 && (
                <Block title={world ? `Subpack in ${world}` : 'Subpacks'}>
                  {position < 0 ? (
                    <>
                      <p className="text-xs text-muted mb-2">Enable this pack in the selected world to choose a subpack.</p>
                      <div className="flex flex-wrap gap-1.5">
                        {addon.subpacks.map((s) => (
                          <Badge key={s.folderName} tone="neutral">
                            {s.name || s.folderName}{s.memoryTier != null ? ` · tier ${s.memoryTier}` : ''}
                          </Badge>
                        ))}
                      </div>
                    </>
                  ) : (
                    <div className="flex flex-col gap-1" role="radiogroup" aria-label="Subpack">
                      {[{ folderName: '', name: 'None (pack default)', memoryTier: null }, ...addon.subpacks].map((s) => {
                        const active = (selectedSubpack ?? '') === s.folderName
                        return (
                          <button
                            key={s.folderName || '__none'}
                            role="radio"
                            aria-checked={active}
                            disabled={locked}
                            onClick={() => !active && setSubpack(addon, s.folderName || null)}
                            className={
                              'flex items-center gap-3 px-3 py-2 rounded-lg text-left text-[13px] border transition-colors disabled:opacity-50 ' +
                              (active ? 'border-accent bg-surface-3' : 'border-line hover:bg-surface-2')
                            }
                          >
                            <span className={'size-3.5 rounded-full border-2 ' + (active ? 'border-accent bg-accent' : 'border-faint')} />
                            <span className="flex-1 min-w-0 truncate">{s.name || s.folderName}</span>
                            {s.memoryTier != null && <span className="text-xs text-muted">tier {s.memoryTier}</span>}
                          </button>
                        )
                      })}
                    </div>
                  )}
                </Block>
              )}

              {addon.capabilities.length > 0 && (
                <Block title="Capabilities">
                  <div className="flex flex-wrap gap-1.5">
                    {addon.capabilities.map((c) => <Badge key={c} tone="info">{c}</Badge>)}
                  </div>
                </Block>
              )}
            </div>

            <div className="px-6 py-4 border-t border-line flex items-center gap-2">
              <Button variant="subtle" icon={<FolderOpen className="size-4" />} onClick={() => revealAddon(addon)}>
                {snapshot?.connectionType === 'sftp' ? 'Copy path' : 'Open folder'}
              </Button>
              <Button
                variant="subtle"
                icon={addon.isDefault ? <ShieldOff className="size-4" /> : <Shield className="size-4" />}
                onClick={() => setDefault([addon.uuid], !addon.isDefault)}
              >
                {addon.isDefault ? 'Not default' : 'Mark default'}
              </Button>
              <Button
                variant="danger"
                className="ml-auto"
                icon={<Trash2 className="size-4" />}
                disabled={locked || !!snapshot?.deleteStates[addon.id]}
                onClick={async () => {
                  await confirmDelete([addon])
                }}
              >
                Delete
              </Button>
            </div>
          </motion.aside>
        </>
      )}
    </AnimatePresence>
  )
}
