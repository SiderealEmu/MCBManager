import { open } from '@tauri-apps/plugin-dialog'
import { CheckCircle2, FolderOpen, HardDrive, KeyRound, Network, PlugZap, TriangleAlert } from 'lucide-react'
import { useState, type ChangeEvent } from 'react'
import { api, ApiError } from '../lib/api'
import { useStore } from '../lib/store'
import type { ConnectionInput, ConnectionType, Settings } from '../lib/types'
import { Button, Field, Input, Segmented, cx } from './ui'

export function ConnectionForm({ onSaved, onCancel, submitLabel = 'Save connection' }: {
  onSaved: (s: Settings) => void
  onCancel?: () => void
  submitLabel?: string
}) {
  const settings = useStore((s) => s.settings)
  const confirm = useStore((s) => s.confirm)
  const [type, setType] = useState<ConnectionType>(settings?.connectionType ?? 'local')
  const [form, setForm] = useState({
    serverPath: settings?.serverPath ?? '',
    sftpHost: settings?.sftpHost ?? '',
    sftpPort: String(settings?.sftpPort ?? 22),
    sftpUsername: settings?.sftpUsername ?? '',
    sftpPassword: '',
    sftpKeyFile: settings?.sftpKeyFile ?? '',
    sftpRemotePath: settings?.sftpRemotePath ?? '',
    sftpTimeout: String(settings?.sftpTimeout ?? 10),
    sftpStatusHost: settings?.sftpStatusHost ?? ''
  })
  const [passwordTouched, setPasswordTouched] = useState(false)
  const [testing, setTesting] = useState(false)
  const [saving, setSaving] = useState(false)
  const [result, setResult] = useState<{ ok: boolean; looks?: boolean; message: string } | null>(null)

  const set = (k: keyof typeof form) => (e: ChangeEvent<HTMLInputElement>) => {
    setForm({ ...form, [k]: e.target.value })
    setResult(null)
    if (k === 'sftpPassword') setPasswordTouched(true)
  }

  const input = (): ConnectionInput => ({
    connectionType: type,
    serverPath: form.serverPath,
    sftpHost: form.sftpHost,
    sftpPort: Number(form.sftpPort) || 22,
    sftpUsername: form.sftpUsername,
    sftpPassword: passwordTouched ? form.sftpPassword : null,
    sftpKeyFile: form.sftpKeyFile,
    sftpRemotePath: form.sftpRemotePath,
    sftpTimeout: Number(form.sftpTimeout) || 10,
    sftpStatusHost: form.sftpStatusHost
  })

  const test = async () => {
    setTesting(true)
    setResult(null)
    try {
      const r = await api.testConnection(input())
      setResult({ ok: true, looks: r.looksLikeServer, message: r.message })
      return r
    } catch (e) {
      setResult({ ok: false, message: e instanceof ApiError ? e.message : String(e) })
      return null
    } finally {
      setTesting(false)
    }
  }

  const save = async () => {
    setSaving(true)
    try {
      const r = await test()
      if (!r) return
      if (!r.looksLikeServer) {
        const ok = await confirm({
          title: "This doesn't look like a server folder",
          body: "No server.properties, behavior_packs, resource_packs or worlds were found. Use it anyway? Pack folders will be created as needed.",
          confirmLabel: 'Use this folder'
        })
        if (!ok) return
      }
      onSaved(await api.saveConnection(input()))
    } catch (e) {
      setResult({ ok: false, message: e instanceof ApiError ? e.message : String(e) })
    } finally {
      setSaving(false)
    }
  }

  return (
    <div className="space-y-5">
      <Segmented
        value={type}
        onChange={(v) => { setType(v); setResult(null) }}
        className="w-full"
        options={[
          { value: 'local', label: <><HardDrive className="size-4" /> Local folder</> },
          { value: 'sftp', label: <><Network className="size-4" /> SFTP server</> }
        ]}
      />

      {type === 'local' ? (
        <Field label="Server folder" hint="The folder containing server.properties, behavior_packs and resource_packs.">
          <div className="flex gap-2">
            <Input className="flex-1" value={form.serverPath} onChange={set('serverPath')} placeholder="/path/to/bedrock-server" />
            <Button
              variant="subtle"
              icon={<FolderOpen className="size-4" />}
              onClick={async () => {
                const r = await open({ directory: true, title: 'Choose your Bedrock server folder' })
                if (typeof r === 'string') { setForm({ ...form, serverPath: r }); setResult(null) }
              }}
            >
              Browse
            </Button>
          </div>
        </Field>
      ) : (
        <div className="grid grid-cols-6 gap-x-3 gap-y-4">
          <div className="col-span-4"><Field label="Host"><Input value={form.sftpHost} onChange={set('sftpHost')} placeholder="play.example.com" /></Field></div>
          <div className="col-span-2"><Field label="Port"><Input value={form.sftpPort} onChange={set('sftpPort')} inputMode="numeric" /></Field></div>
          <div className="col-span-3"><Field label="Username"><Input value={form.sftpUsername} onChange={set('sftpUsername')} autoComplete="off" /></Field></div>
          <div className="col-span-3">
            <Field label="Password">
              <Input
                type="password"
                value={form.sftpPassword}
                onChange={set('sftpPassword')}
                autoComplete="new-password"
                placeholder={settings?.sftpHasPassword && !passwordTouched ? '•••••••• (saved)' : 'Optional with a key'}
              />
            </Field>
          </div>
          <div className="col-span-6">
            <Field label="Server folder on the remote machine" hint="Absolute path to the folder containing server.properties.">
              <Input value={form.sftpRemotePath} onChange={set('sftpRemotePath')} placeholder="/home/minecraft/bedrock" />
            </Field>
          </div>
          <div className="col-span-6">
            <Field label="Private key (optional)" hint="Your SSH agent and ~/.ssh keys are tried automatically. The password doubles as the key passphrase.">
              <div className="flex gap-2">
                <Input className="flex-1" value={form.sftpKeyFile} onChange={set('sftpKeyFile')} placeholder="~/.ssh/id_ed25519" />
                <Button
                  variant="subtle"
                  icon={<KeyRound className="size-4" />}
                  onClick={async () => {
                    const r = await open({ title: 'Choose a private key' })
                    if (typeof r === 'string') setForm({ ...form, sftpKeyFile: r })
                  }}
                >
                  Browse
                </Button>
              </div>
            </Field>
          </div>
          <div className="col-span-4">
            <Field label="Status host (optional)" hint="Used to ping the game server when it differs from the SFTP host.">
              <Input value={form.sftpStatusHost} onChange={set('sftpStatusHost')} placeholder={form.sftpHost || 'Same as host'} />
            </Field>
          </div>
          <div className="col-span-2"><Field label="Timeout (s)"><Input value={form.sftpTimeout} onChange={set('sftpTimeout')} inputMode="numeric" /></Field></div>
        </div>
      )}

      {result && (
        <div
          className={cx(
            'flex gap-3 p-3 rounded-xl border text-sm',
            !result.ok ? 'bg-danger/10 border-danger/25' : result.looks ? 'bg-accent/10 border-accent/25' : 'bg-warn/10 border-warn/25'
          )}
        >
          {result.ok && result.looks ? (
            <CheckCircle2 className="size-4 text-accent shrink-0 mt-0.5" />
          ) : (
            <TriangleAlert className={cx('size-4 shrink-0 mt-0.5', result.ok ? 'text-warn' : 'text-danger')} />
          )}
          <span className="break-words min-w-0">{result.message}</span>
        </div>
      )}

      <div className="flex items-center gap-2 pt-1">
        <Button variant="subtle" icon={<PlugZap className="size-4" />} loading={testing && !saving} onClick={test}>
          Test connection
        </Button>
        <div className="flex-1" />
        {onCancel && <Button variant="ghost" onClick={onCancel}>Cancel</Button>}
        <Button variant="primary" loading={saving} onClick={save}>{submitLabel}</Button>
      </div>
    </div>
  )
}
