import { getVersion } from '@tauri-apps/api/app'
import { Coffee, Code2, Info, Monitor, Moon, Network, RefreshCw, Shield, SlidersHorizontal, Sun } from 'lucide-react'
import { useEffect, useMemo, useState, type ReactNode } from 'react'
import { api } from '../lib/api'
import { McText } from '../lib/mc'
import { useStore } from '../lib/store'
import { AddonIcon } from './AddonIcon'
import { ConnectionForm } from './ConnectionForm'
import { Badge, Button, Checkbox, Input, Modal, Segmented, Switch, cx } from './ui'
import { buildInfo, buildLabel } from '../lib/buildInfo'

type Tab = 'general' | 'connection' | 'defaults' | 'about'

function SettingRow({ title, description, children }: { title: string; description?: ReactNode; children: ReactNode }) {
  return (
    <div className="flex items-center gap-6 py-4 border-b border-line last:border-0">
      <div className="flex-1">
        <div className="text-sm font-medium">{title}</div>
        {description && <div className="mt-0.5 text-xs text-muted leading-relaxed">{description}</div>}
      </div>
      {children}
    </div>
  )
}

export function SettingsDialog() {
  const modal = useStore((s) => s.modal)
  const settings = useStore((s) => s.settings)
  const snapshot = useStore((s) => s.snapshot)
  const { openModal, setSettings, refresh, toast, fail, confirm, setSnapshot, setUpdate, setDefault } = useStore.getState()
  const [tab, setTab] = useState<Tab>('general')
  const [version, setVersion] = useState('')
  const [checking, setChecking] = useState(false)
  const [filter, setFilter] = useState('')

  useEffect(() => {
    getVersion().then(setVersion).catch(() => {})
  }, [])
  useEffect(() => {
    if (modal === 'connection') setTab('connection')
    else if (modal === 'settings') setTab((t) => t)
  }, [modal])

  const patch = async (p: Parameters<typeof api.updateSettings>[0]) => {
    try {
      setSettings(await api.updateSettings(p))
    } catch (e) {
      fail(e)
    }
  }

  const packs = useMemo(() => {
    const seen = new Set<string>()
    return (snapshot?.addons ?? [])
      .filter((a) => !a.development && !seen.has(a.uuid) && seen.add(a.uuid))
      .filter((a) => !filter || a.name.toLowerCase().includes(filter.toLowerCase()))
      .sort((a, b) => Number(b.isDefault) - Number(a.isDefault) || a.name.localeCompare(b.name))
  }, [snapshot, filter])

  const tabs: { id: Tab; label: string; icon: ReactNode }[] = [
    { id: 'general', label: 'General', icon: <SlidersHorizontal className="size-4" /> },
    { id: 'connection', label: 'Connection', icon: <Network className="size-4" /> },
    { id: 'defaults', label: 'Default packs', icon: <Shield className="size-4" /> },
    { id: 'about', label: 'About', icon: <Info className="size-4" /> }
  ]

  return (
    <Modal open={modal === 'settings' || modal === 'connection'} onClose={() => openModal(null)} width={820} title="Settings">
      <div className="flex gap-6 min-h-[440px]">
        <nav className="w-44 shrink-0 space-y-1">
          {tabs.map((t) => (
            <button
              key={t.id}
              onClick={() => setTab(t.id)}
              className={cx(
                'w-full flex items-center gap-2.5 h-9 px-3 rounded-lg text-sm font-medium transition-colors',
                tab === t.id ? 'bg-surface-3 text-fg' : 'text-muted hover:text-fg hover:bg-surface-2'
              )}
            >
              {t.icon} {t.label}
            </button>
          ))}
        </nav>

        <div className="flex-1 min-w-0">
          {tab === 'general' && settings && (
            <div>
              <SettingRow title="Appearance">
                <Segmented
                  value={settings.theme}
                  onChange={(theme) => patch({ theme })}
                  options={[
                    { value: 'dark', label: <><Moon className="size-4" /> Dark</> },
                    { value: 'light', label: <><Sun className="size-4" /> Light</> },
                    { value: 'system', label: <><Monitor className="size-4" /> System</> }
                  ]}
                />
              </SettingRow>
              <SettingRow title="Enable addons after import" description="Newly imported packs are switched on in the selected world automatically.">
                <Switch checked={settings.autoEnableAfterImport} onChange={(v) => patch({ autoEnableAfterImport: v })} />
              </SettingRow>
              <SettingRow title="Check for updates on startup" description="Looks for a newer MCBManager release on GitHub.">
                <Switch checked={settings.checkForUpdates} onChange={(v) => patch({ checkForUpdates: v })} />
              </SettingRow>
              <SettingRow title="Configuration file" description={<span className="font-mono selectable">{settings.configPath}</span>}>
                <span />
              </SettingRow>
            </div>
          )}

          {tab === 'connection' && (
            <ConnectionForm
              submitLabel="Save & reconnect"
              onSaved={async (s) => {
                setSettings(s)
                openModal(null)
                toast({ kind: 'success', title: 'Connection saved', body: s.location })
                await refresh()
              }}
            />
          )}

          {tab === 'defaults' && (
            <div className="flex flex-col h-full">
              <p className="text-sm text-muted">
                Default packs ship with the server (or you've chosen to hide them). They're hidden from lists unless "Show defaults" is on,
                and bulk actions never touch them.
              </p>
              <div className="flex items-center gap-2 mt-4">
                <Input className="flex-1" placeholder="Filter packs…" value={filter} onChange={(e) => setFilter(e.target.value)} />
                <Button
                  variant="subtle"
                  onClick={async () => {
                    const ok = await confirm({
                      title: 'Reset default pack detection?',
                      body: "All packs will be unmarked, and you'll be asked again which packs came with the server.",
                      confirmLabel: 'Reset'
                    })
                    if (!ok) return
                    try {
                      setSnapshot(await api.resetDefaultDetection())
                      setSettings(await api.getSettings())
                      openModal('firstRun')
                    } catch (e) {
                      fail(e)
                    }
                  }}
                >
                  Reset detection
                </Button>
              </div>
              <div className="mt-3 rounded-xl border border-line divide-y divide-line max-h-[340px] overflow-y-auto">
                {packs.map((a) => (
                  <label key={a.uuid} className="flex items-center gap-3 px-3 py-2 cursor-pointer hover:bg-surface-2">
                    <Checkbox checked={a.isDefault} onChange={(v) => setDefault([a.uuid], v)} />
                    <AddonIcon addon={a} size={28} className="rounded-md" />
                    <span className="flex-1 min-w-0 text-sm truncate"><McText text={a.name} /></span>
                    <Badge tone={a.packType === 'behavior' ? 'bp' : 'rp'}>{a.packType === 'behavior' ? 'BP' : 'RP'}</Badge>
                  </label>
                ))}
                {!packs.length && <div className="p-6 text-center text-sm text-muted">No packs found.</div>}
              </div>
            </div>
          )}

          {tab === 'about' && (
            <div className="space-y-5">
              <div>
                <div className="text-2xl font-semibold tracking-tight">MCBManager</div>
                <div className="text-sm text-muted select-text">
                  Version {version || buildInfo.version} · {buildLabel()}
                </div>
                <div className="text-xs text-faint">Built {buildInfo.date}</div>
              </div>
              <p className="text-sm text-muted leading-relaxed">
                Import, enable and order behavior and resource packs on Minecraft Bedrock Dedicated Servers, locally or over SFTP.
              </p>
              <div className="flex flex-wrap gap-2">
                <Button
                  variant="subtle"
                  loading={checking}
                  icon={<RefreshCw className="size-4" />}
                  onClick={async () => {
                    setChecking(true)
                    try {
                      const u = await api.checkUpdates()
                      setUpdate(u.updateAvailable ? u : null)
                      toast(
                        u.updateAvailable
                          ? { kind: 'info', title: `Version ${u.latestVersion} is available`, body: 'Use the button in the sidebar to download it.' }
                          : { kind: 'success', title: "You're up to date", body: `Version ${u.currentVersion} is the latest.` }
                      )
                    } catch (e) {
                      fail(e)
                    } finally {
                      setChecking(false)
                    }
                  }}
                >
                  Check for updates
                </Button>
                <Button variant="subtle" icon={<Code2 className="size-4" />} onClick={() => api.openUrl('https://github.com/SiderealEmu/MCBManager')}>
                  GitHub
                </Button>
                <Button variant="subtle" icon={<Coffee className="size-4" />} onClick={() => api.openUrl('https://ko-fi.com/siderealemu')}>
                  Support on Ko-fi
                </Button>
              </div>
              <p className="text-xs text-faint">
                Found an addon that won't import? Report it on the{' '}
                <button className="text-info hover:underline" onClick={() => api.openUrl('https://github.com/SiderealEmu/MCBManager/issues')}>
                  issues page
                </button>
                .
              </p>
            </div>
          )}
        </div>
      </div>
    </Modal>
  )
}
