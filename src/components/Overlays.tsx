import { AnimatePresence, motion } from 'motion/react'
import { AlertTriangle, CheckCircle2, FileDown, Info, X, XCircle } from 'lucide-react'
import { api } from '../lib/api'
import { useStore } from '../lib/store'
import { Button, IconButton, Modal } from './ui'

export function Toasts() {
  const toasts = useStore((s) => s.toasts)
  const dismiss = useStore((s) => s.dismissToast)
  const icons = {
    success: <CheckCircle2 className="size-5 text-accent" />,
    error: <XCircle className="size-5 text-danger" />,
    warning: <AlertTriangle className="size-5 text-warn" />,
    info: <Info className="size-5 text-info" />
  }
  return (
    <div className="fixed bottom-5 right-5 z-[60] flex flex-col gap-2 w-[380px] max-w-[calc(100vw-40px)] pointer-events-none">
      <AnimatePresence initial={false}>
        {toasts.map((t) => (
          <motion.div
            key={t.id}
            layout
            initial={{ opacity: 0, y: 16, scale: 0.96 }}
            animate={{ opacity: 1, y: 0, scale: 1 }}
            exit={{ opacity: 0, x: 40 }}
            transition={{ type: 'spring', stiffness: 500, damping: 38 }}
            className="pointer-events-auto flex gap-3 p-3.5 rounded-xl bg-surface border border-line-strong shadow-2xl"
          >
            <span className="mt-0.5">{icons[t.kind]}</span>
            <div className="flex-1 min-w-0">
              <div className="text-sm font-semibold">{t.title}</div>
              {t.body && <div className="mt-0.5 text-[13px] text-muted break-words selectable">{t.body}</div>}
            </div>
            <IconButton label="Dismiss" className="size-6 -mr-1 -mt-1" onClick={() => dismiss(t.id)}>
              <X className="size-3.5" />
            </IconButton>
          </motion.div>
        ))}
      </AnimatePresence>
    </div>
  )
}

export function ConfirmDialog() {
  const req = useStore((s) => s.confirmReq)
  const resolve = useStore((s) => s.resolveConfirm)
  return (
    <Modal
      open={!!req}
      onClose={() => resolve(false)}
      title={req?.title}
      width={460}
      footer={
        <>
          <Button variant="ghost" onClick={() => resolve(false)}>Cancel</Button>
          <Button variant={req?.danger ? 'danger' : 'primary'} autoFocus onClick={() => resolve(true)}>
            {req?.confirmLabel}
          </Button>
        </>
      }
    >
      <div className="text-sm text-muted leading-relaxed">{req?.body}</div>
    </Modal>
  )
}

export function DropOverlay({ active }: { active: boolean }) {
  return (
    <AnimatePresence>
      {active && (
        <motion.div
          initial={{ opacity: 0 }}
          animate={{ opacity: 1 }}
          exit={{ opacity: 0 }}
          className="fixed inset-0 z-[70] p-4 bg-bg/70 backdrop-blur-sm pointer-events-none"
        >
          <div className="size-full rounded-3xl border-2 border-dashed border-accent/70 bg-accent/5 grid place-items-center">
            <motion.div initial={{ scale: 0.9 }} animate={{ scale: 1 }} className="text-center">
              <div className="mx-auto size-20 rounded-3xl bg-accent/15 grid place-items-center">
                <FileDown className="size-9 text-accent" />
              </div>
              <div className="mt-5 text-xl font-semibold">Drop to import</div>
              <div className="mt-1 text-sm text-muted">.mcaddon, .mcpack, .zip or pack folders</div>
            </motion.div>
          </div>
        </motion.div>
      )}
    </AnimatePresence>
  )
}

export function FirstRunDialog() {
  const modal = useStore((s) => s.modal)
  const count = useStore((s) => s.snapshot?.addons.filter((a) => !a.development).length ?? 0)
  const { openModal, setSnapshot, setSettings, fail } = useStore.getState()
  const choose = async (allDefault: boolean) => {
    try {
      if (allDefault) setSnapshot(await api.markAllCurrentDefault())
      setSettings(await api.updateSettings({ defaultPacksDetected: true }))
      openModal(null)
    } catch (e) {
      fail(e)
    }
  }
  return (
    <Modal
      open={modal === 'firstRun'}
      onClose={() => {}}
      dismissable={false}
      width={560}
      title="One quick question"
      description={`We found ${count} pack${count === 1 ? '' : 's'} already on this server. Have you installed any custom addons yourself?`}
    >
      <div className="grid gap-3 pb-1">
        <button
          onClick={() => choose(true)}
          className="text-left p-4 rounded-2xl border border-line hover:border-accent/60 hover:bg-accent/5 transition"
        >
          <div className="font-medium">No, these all came with the server</div>
          <div className="mt-1 text-sm text-muted">
            They'll be marked as default packs and hidden from your lists, so you only see addons you add.
          </div>
        </button>
        <button
          onClick={() => choose(false)}
          className="text-left p-4 rounded-2xl border border-line hover:border-line-strong hover:bg-surface-2 transition"
        >
          <div className="font-medium">Yes, I've installed custom packs</div>
          <div className="mt-1 text-sm text-muted">Everything stays visible. You can mark individual packs as default later.</div>
        </button>
      </div>
    </Modal>
  )
}
