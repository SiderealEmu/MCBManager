import { motion } from 'motion/react'
import { Layers, ListOrdered, Network, Puzzle } from 'lucide-react'
import logo from '../assets/logo.png'
import { useStore } from '../lib/store'
import { ConnectionForm } from './ConnectionForm'

const FEATURES = [
  { icon: Layers, title: 'Drop in any addon', text: '.mcaddon, .mcpack, .zip or whole folders. No unzipping, no UUIDs.' },
  { icon: ListOrdered, title: 'Per-world load order', text: 'Enable packs per world and drag to set priority.' },
  { icon: Puzzle, title: 'Catches problems early', text: 'Missing dependencies, beta APIs, version mismatches and duplicates.' },
  { icon: Network, title: 'Local or SFTP', text: 'Manage a server on this machine or a remote host.' }
]

export function Welcome() {
  const { setSettings, refresh, openModal } = useStore.getState()
  return (
    <div className="h-full overflow-y-auto grid-glow">
      <div className="min-h-full grid lg:grid-cols-[1fr_520px] gap-12 max-w-6xl mx-auto px-10 py-14 items-center">
        <motion.div initial={{ opacity: 0, y: 12 }} animate={{ opacity: 1, y: 0 }} transition={{ duration: 0.4 }}>
          <img src={logo} alt="" className="size-16 rounded-2xl shadow-2xl" draggable={false} />
          <h1 className="mt-8 text-4xl font-semibold tracking-tight leading-tight">
            Addons for your Bedrock server,
            <br />
            <span className="text-accent">without the busywork.</span>
          </h1>
          <p className="mt-4 text-muted max-w-md leading-relaxed">
            Connect to your server folder and MCBManager handles extraction, pack detection, world configuration and load order.
          </p>
          <div className="mt-10 grid sm:grid-cols-2 gap-5 max-w-xl">
            {FEATURES.map((f) => (
              <div key={f.title} className="flex gap-3">
                <div className="size-9 shrink-0 rounded-xl bg-surface-2 border border-line grid place-items-center">
                  <f.icon className="size-4 text-accent" />
                </div>
                <div>
                  <div className="text-sm font-medium">{f.title}</div>
                  <div className="text-xs text-muted mt-0.5 leading-relaxed">{f.text}</div>
                </div>
              </div>
            ))}
          </div>
        </motion.div>

        <motion.div
          initial={{ opacity: 0, y: 16 }}
          animate={{ opacity: 1, y: 0 }}
          transition={{ duration: 0.4, delay: 0.08 }}
          className="rounded-2xl bg-surface border border-line-strong shadow-2xl p-6"
        >
          <h2 className="text-lg font-semibold">Connect your server</h2>
          <p className="text-sm text-muted mt-1 mb-5">Where are your Bedrock Dedicated Server files?</p>
          <ConnectionForm
            submitLabel="Connect"
            onSaved={async (s) => {
              setSettings(s)
              await refresh()
              const st = useStore.getState()
              if (!s.defaultPacksDetected && st.snapshot?.addons.length) openModal('firstRun')
            }}
          />
        </motion.div>
      </div>
    </div>
  )
}
