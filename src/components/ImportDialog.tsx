import { open } from '@tauri-apps/plugin-dialog'
import {
  AlertTriangle, ArrowUpCircle, CheckCircle2, ChevronRight, FileArchive, FilePlus2, Folder, FolderPlus, TerminalSquare, X,
  XCircle
} from 'lucide-react'
import { useEffect, useRef, useState, type RefObject } from 'react'
import { api, events, SUPPORTED_EXTENSIONS, versionString } from '../lib/api'
import { McText } from '../lib/mc'
import { useStore } from '../lib/store'
import type { ImportReport } from '../lib/types'
import { clearIconCache } from './AddonIcon'
import { Badge, Button, IconButton, Modal, ProgressBar, Switch, cx } from './ui'

type Phase = 'pick' | 'running' | 'done'

const baseName = (p: string) => p.split(/[\\/]/).filter(Boolean).pop() ?? p
const isArchive = (p: string) => SUPPORTED_EXTENSIONS.some((e) => p.toLowerCase().endsWith(`.${e}`))

function formatBytesProgress(label: string, current: number, total: number) {
  if (/upload|archive/i.test(label) && total > 4096) {
    const mb = (n: number) => (n / 1048576).toFixed(n > 10485760 ? 0 : 1)
    return `${mb(current)} / ${mb(total)} MB`
  }
  return `${current} / ${total}`
}

export function ImportDialog() {
  const modal = useStore((s) => s.modal)
  const initialPaths = useStore((s) => s.importPaths)
  const world = useStore((s) => s.world)
  const settings = useStore((s) => s.settings)
  const { openModal, setSnapshot, toast, fail } = useStore.getState()
  const isOpen = modal === 'import'

  const [paths, setPaths] = useState<string[]>([])
  const [toDev, setToDev] = useState(() => localStorage.getItem('mcb.importDev') === '1')
  const [phase, setPhase] = useState<Phase>('pick')
  const [progress, setProgress] = useState(0)
  const [message, setMessage] = useState('')
  const [step, setStep] = useState<{ label: string; current: number; total: number } | null>(null)
  const [log, setLog] = useState<string[]>([])
  const [showLog, setShowLog] = useState(false)
  const [report, setReport] = useState<ImportReport | null>(null)
  const [autoEnabled, setAutoEnabled] = useState(0)
  const logRef = useRef<HTMLDivElement>(null)

  useEffect(() => {
    if (!isOpen) return
    setPhase('pick')
    setReport(null)
    setLog([])
    setProgress(0)
    setStep(null)
    setMessage('')
    setPaths(initialPaths)
    if (initialPaths.length) run(initialPaths)
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [isOpen])

  useEffect(() => {
    logRef.current?.scrollTo({ top: logRef.current.scrollHeight })
  }, [log, showLog])

  const addPaths = (more: string[]) => setPaths((p) => [...new Set([...p, ...more])])

  const pickFiles = async () => {
    const r = await open({ multiple: true, title: 'Choose addon files', filters: [{ name: 'Minecraft addons', extensions: SUPPORTED_EXTENSIONS }] })
    if (r) addPaths(Array.isArray(r) ? r : [r])
  }
  const pickFolder = async () => {
    const r = await open({ directory: true, multiple: true, title: 'Choose addon folders' })
    if (r) addPaths(Array.isArray(r) ? r : [r])
  }

  async function run(list: string[]) {
    if (!list.length) return
    setPhase('running')
    setShowLog(false)
    const unlisten = await events.importProgress((e) => {
      if (e.progress >= 0) setProgress(e.progress)
      if (e.message) {
        setMessage(e.message)
        setStep(null)
      }
      if (e.step) setStep(e.step)
      if (e.log) setLog((l) => [...l, e.log!])
    })
    try {
      const out = await api.importAddons(list, toDev, world || null)
      setSnapshot(out.snapshot)
      clearIconCache()
      setReport(out.report)
      setAutoEnabled(out.autoEnabled)
      setProgress(1)
      setPhase('done')
      const n = out.report.imported.length
      if (n) toast({ kind: out.report.errors.length ? 'warning' : 'success', title: `Imported ${n} pack${n === 1 ? '' : 's'}` })
    } catch (e) {
      fail(e, 'Import failed')
      setPhase('pick')
    } finally {
      unlisten()
    }
  }

  const close = () => phase !== 'running' && openModal(null)

  return (
    <Modal
      open={isOpen}
      onClose={close}
      dismissable={phase !== 'running'}
      width={600}
      title={phase === 'done' ? 'Import complete' : phase === 'running' ? 'Importing…' : 'Import addons'}
      description={
        phase === 'pick'
          ? 'Add .mcaddon, .mcpack or .zip files, or whole folders. Packs are detected, named and installed for you.'
          : undefined
      }
      footer={
        phase === 'pick' ? (
          <>
            <Button variant="ghost" onClick={close}>Cancel</Button>
            <Button variant="primary" disabled={!paths.length} onClick={() => run(paths)}>
              Import {paths.length ? `${paths.length} item${paths.length === 1 ? '' : 's'}` : ''}
            </Button>
          </>
        ) : phase === 'done' ? (
          <>
            <Button variant="ghost" onClick={() => { setPaths([]); setPhase('pick') }}>Import more</Button>
            <Button variant="primary" onClick={close}>Done</Button>
          </>
        ) : undefined
      }
    >
      {phase === 'pick' && (
        <div className="space-y-4">
          <div className="grid grid-cols-2 gap-3">
            <button onClick={pickFiles} className="group p-5 rounded-2xl border-2 border-dashed border-line-strong hover:border-accent/60 hover:bg-accent/5 transition text-left">
              <FilePlus2 className="size-6 text-accent" />
              <div className="mt-3 font-medium">Choose files</div>
              <div className="text-xs text-muted mt-0.5">.mcaddon · .mcpack · .zip</div>
            </button>
            <button onClick={pickFolder} className="group p-5 rounded-2xl border-2 border-dashed border-line-strong hover:border-accent/60 hover:bg-accent/5 transition text-left">
              <FolderPlus className="size-6 text-accent" />
              <div className="mt-3 font-medium">Choose folders</div>
              <div className="text-xs text-muted mt-0.5">Pack folders or folders of addon files</div>
            </button>
          </div>
          <p className="text-xs text-faint text-center">Tip: you can also drag files straight onto the window.</p>

          {paths.length > 0 && (
            <div className="rounded-xl border border-line divide-y divide-line max-h-52 overflow-y-auto">
              {paths.map((p) => (
                <div key={p} className="flex items-center gap-3 px-3 h-11">
                  {isArchive(p) ? <FileArchive className="size-4 text-muted" /> : <Folder className="size-4 text-muted" />}
                  <div className="flex-1 min-w-0">
                    <div className="text-sm truncate">{baseName(p)}</div>
                  </div>
                  <IconButton label="Remove" className="size-7" onClick={() => setPaths(paths.filter((x) => x !== p))}>
                    <X className="size-3.5" />
                  </IconButton>
                </div>
              ))}
            </div>
          )}

          <div className="flex items-center gap-3 p-3 rounded-xl bg-surface-2 border border-line">
            <div className="flex-1">
              <div className="text-sm font-medium">Install to development folders</div>
              <div className="text-xs text-muted">Use development_behavior_packs / development_resource_packs (no pack caching, handy for testing).</div>
            </div>
            <Switch checked={toDev} onChange={(v) => { setToDev(v); localStorage.setItem('mcb.importDev', v ? '1' : '0') }} />
          </div>
          {settings?.autoEnableAfterImport && world && (
            <p className="text-xs text-muted">Imported packs will be enabled in <span className="text-fg font-medium">{world}</span>.</p>
          )}
        </div>
      )}

      {phase === 'running' && (
        <div className="space-y-5 py-2">
          <div>
            <div className="flex items-center justify-between text-sm mb-2">
              <span className="font-medium truncate pr-4">{message || 'Starting…'}</span>
              <span className="tabular-nums text-muted">{Math.round(progress * 100)}%</span>
            </div>
            <ProgressBar value={progress} />
          </div>
          <div className={cx('transition-opacity', step ? 'opacity-100' : 'opacity-40')}>
            <div className="flex items-center justify-between text-xs text-muted mb-1.5">
              <span>{step?.label ?? 'Waiting for transfer…'}</span>
              {step && <span className="tabular-nums">{formatBytesProgress(step.label, step.current, step.total)}</span>}
            </div>
            <ProgressBar value={step ? step.current / Math.max(1, step.total) : 0} indeterminate={!step} className="h-1" />
          </div>
          <LogView log={log} open={showLog} setOpen={setShowLog} innerRef={logRef} />
        </div>
      )}

      {phase === 'done' && report && (
        <div className="space-y-4">
          {report.imported.length > 0 && (
            <div className="rounded-xl border border-line divide-y divide-line max-h-64 overflow-y-auto">
              {report.imported.map((p) => (
                <div key={p.path} className="flex items-center gap-3 px-3 py-2.5">
                  {p.updatedFrom ? <ArrowUpCircle className="size-4 text-info" /> : <CheckCircle2 className="size-4 text-accent" />}
                  <div className="flex-1 min-w-0">
                    <div className="text-sm font-medium truncate"><McText text={p.name} /></div>
                    <div className="text-xs text-muted font-mono truncate">{p.path}</div>
                  </div>
                  <span className="text-xs text-muted font-mono">
                    {p.updatedFrom ? `${versionString(p.updatedFrom)} → ` : ''}v{versionString(p.version)}
                  </span>
                  <Badge tone={p.packType === 'behavior' ? 'bp' : 'rp'}>{p.packType === 'behavior' ? 'BP' : 'RP'}</Badge>
                </div>
              ))}
            </div>
          )}
          {autoEnabled > 0 && (
            <p className="text-sm text-muted">Enabled {autoEnabled} pack{autoEnabled === 1 ? '' : 's'} in <span className="text-fg">{world}</span>.</p>
          )}
          {report.warnings.map((w, i) => (
            <div key={i} className="flex gap-3 p-3 rounded-xl bg-warn/10 border border-warn/25 text-sm">
              <AlertTriangle className="size-4 text-warn shrink-0 mt-0.5" /> {w}
            </div>
          ))}
          {report.errors.map((w, i) => (
            <div key={i} className="flex gap-3 p-3 rounded-xl bg-danger/10 border border-danger/25 text-sm">
              <XCircle className="size-4 text-danger shrink-0 mt-0.5" /> <span className="break-words min-w-0">{w}</span>
            </div>
          ))}
          {!report.imported.length && !report.errors.length && <p className="text-sm text-muted">Nothing was imported.</p>}
          <LogView log={report.log.length ? report.log : log} open={showLog} setOpen={setShowLog} innerRef={logRef} />
        </div>
      )}
    </Modal>
  )
}

function LogView({
  log, open, setOpen, innerRef
}: { log: string[]; open: boolean; setOpen: (v: boolean) => void; innerRef: RefObject<HTMLDivElement | null> }) {
  return (
    <div>
      <button onClick={() => setOpen(!open)} className="flex items-center gap-1.5 text-xs font-medium text-muted hover:text-fg">
        <ChevronRight className={cx('size-3.5 transition-transform', open && 'rotate-90')} />
        <TerminalSquare className="size-3.5" /> Import log ({log.length})
      </button>
      {open && (
        <div ref={innerRef} className="mt-2 max-h-48 overflow-y-auto rounded-xl bg-bg border border-line p-3 font-mono text-[11px] leading-relaxed text-muted selectable">
          {log.map((l, i) => <div key={i}>{l}</div>)}
        </div>
      )}
    </div>
  )
}
