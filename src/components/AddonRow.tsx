import { useSortable } from '@dnd-kit/sortable'
import { CSS } from '@dnd-kit/utilities'
import {
  AlertTriangle, ArrowDown, ArrowUp, Copy, FlaskConical, FolderOpen, GripVertical, Info, MoreHorizontal, Shield,
  ShieldOff, Trash2
} from 'lucide-react'
import { memo } from 'react'
import { api, versionString } from '../lib/api'
import { McText, stripFormatting } from '../lib/mc'
import { useStore } from '../lib/store'
import type { Addon } from '../lib/types'
import { AddonIcon } from './AddonIcon'
import { Badge, Checkbox, IconButton, Menu, Spinner, Switch, cx, type MenuItem } from './ui'

export interface RowProps {
  addon: Addon
  enabled: boolean
  position: number | null
  enabledCount: number
  sortable?: boolean
  locked: boolean
}

export function AddonBadges({ addon }: { addon: Addon }) {
  return (
    <>
      {addon.development && <Badge tone="info">DEV</Badge>}
      {addon.world && (
        <Badge tone="info" title={`Stored inside the world folder (${addon.path}), so only this world can use it`}>
          World pack
        </Badge>
      )}
      {addon.isDefault && <Badge tone="neutral">Default</Badge>}
      {addon.duplicateOf && (
        <Badge tone="danger" title="Installed in both the normal and development folders">Duplicate</Badge>
      )}
      {addon.missingDependencies.length > 0 && (
        <Badge tone="danger" title="Required packs MCBManager can't find. You can still enable it.">
          {addon.missingDependencies.length} missing dep{addon.missingDependencies.length > 1 ? 's' : ''}
        </Badge>
      )}
      {!addon.compatible && (
        <Badge tone="warn" title="Requires a newer Minecraft version than the server runs">
          Needs MC {versionString(addon.minEngineVersion)}
        </Badge>
      )}
      {addon.betaApiDependencies.length > 0 && (
        <Badge tone="warn" title={addon.betaApiDependencies.join(', ')}>
          <FlaskConical className="size-3" /> Beta APIs
        </Badge>
      )}
    </>
  )
}

export async function revealAddon(addon: Addon) {
  const { toast, fail } = useStore.getState()
  try {
    const remote = await api.revealAddon(addon.id)
    if (remote) {
      await navigator.clipboard.writeText(remote)
      toast({ kind: 'info', title: 'Remote path copied', body: remote })
    }
  } catch (e) {
    fail(e)
  }
}

export async function confirmDelete(addons: Addon[]) {
  const { confirm, deleteAddons } = useStore.getState()
  const many = addons.length > 1
  const ok = await confirm({
    title: many ? `Delete ${addons.length} packs?` : `Delete ${stripFormatting(addons[0].name)}?`,
    body: (
      <div className="space-y-3">
        <p>
          {many ? 'These packs' : 'This pack'} will be removed from every world and deleted from the server. This can't be undone.
        </p>
        {many && (
          <ul className="max-h-40 overflow-y-auto rounded-lg bg-surface-2 border border-line p-2 text-[13px] space-y-0.5">
            {addons.map((a) => <li key={a.id} className="truncate">• {stripFormatting(a.name)}</li>)}
          </ul>
        )}
        <p className="text-xs text-faint">Deletion runs in the background, so you can keep working.</p>
      </div>
    ),
    confirmLabel: many ? `Delete ${addons.length} packs` : 'Delete pack',
    danger: true
  })
  if (ok) await deleteAddons(addons)
}

export const AddonRow = memo(function AddonRow({ addon, enabled, position, enabledCount, sortable, locked }: RowProps) {
  const selected = useStore((s) => s.selected.includes(addon.id))
  const anySelected = useStore((s) => s.selected.length > 0)
  const deleteState = useStore((s) => s.snapshot?.deleteStates[addon.id])
  const pending = useStore((s) => !!s.pending[addon.id])
  const { setEnabled, toggleSelected, openDetails, snapshot, world, reorder, setDefault } = useStore.getState()

  const { attributes, listeners, setNodeRef, transform, transition, isDragging } = useSortable({
    id: addon.uuid,
    disabled: !sortable || locked
  })

  const busy = !!deleteState
  const hasIssues = addon.missingDependencies.length > 0 || !!addon.duplicateOf

  const move = (dir: -1 | 1) => {
    const w = snapshot?.worlds.find((x) => x.name === world)
    if (!w || position == null) return
    const order = [...w[addon.packType]]
    const i = order.indexOf(addon.uuid)
    const j = i + dir
    if (i < 0 || j < 0 || j >= order.length) return
    ;[order[i], order[j]] = [order[j], order[i]]
    reorder(addon.packType, order)
  }

  const counterpart = addon.duplicateOf ? snapshot?.addons.find((a) => a.path === addon.duplicateOf) : null

  const items: (MenuItem | 'sep')[] = [
    { label: 'Details', icon: <Info className="size-4" />, onSelect: () => openDetails(addon.id) },
    ...(position != null
      ? [
          { label: 'Raise priority', icon: <ArrowUp className="size-4" />, onSelect: () => move(-1), disabled: locked || position === 0 },
          { label: 'Lower priority', icon: <ArrowDown className="size-4" />, onSelect: () => move(1), disabled: locked || position >= enabledCount - 1 }
        ]
      : []),
    {
      label: snapshot?.connectionType === 'sftp' ? 'Copy remote path' : 'Open folder',
      icon: snapshot?.connectionType === 'sftp' ? <Copy className="size-4" /> : <FolderOpen className="size-4" />,
      onSelect: () => revealAddon(addon)
    },
    {
      label: addon.isDefault ? 'Unmark as default' : 'Mark as default',
      icon: addon.isDefault ? <ShieldOff className="size-4" /> : <Shield className="size-4" />,
      onSelect: () => setDefault([addon.uuid], !addon.isDefault)
    },
    'sep',
    ...(counterpart
      ? [{
          label: `Delete ${counterpart.development ? 'dev' : 'normal'} copy`,
          icon: <AlertTriangle className="size-4" />,
          danger: true,
          disabled: locked,
          onSelect: () => confirmDelete([counterpart])
        }]
      : []),
    { label: 'Delete', icon: <Trash2 className="size-4" />, danger: true, disabled: locked || busy, onSelect: () => confirmDelete([addon]) }
  ]

  return (
    <div
      ref={setNodeRef}
      style={{ transform: CSS.Translate.toString(transform), transition }}
      onClick={() => (anySelected ? toggleSelected(addon.id) : openDetails(addon.id))}
      className={cx(
        'group relative flex items-center gap-3 px-3 py-2.5 rounded-xl border transition-colors cursor-default',
        isDragging ? 'z-10 bg-surface-3 border-line-strong shadow-2xl' : 'bg-surface border-line hover:border-line-strong hover:bg-surface-2',
        selected && 'border-accent/50 bg-accent/5 hover:bg-accent/8',
        hasIssues && !selected && 'border-danger/25',
        busy && 'opacity-60'
      )}
    >
      <div className="flex items-center gap-1.5">
        <Checkbox
          label={`Select ${addon.name}`}
          checked={selected}
          onChange={(v) => toggleSelected(addon.id, v)}
          className={cx(!selected && !anySelected && 'opacity-0 group-hover:opacity-100')}
        />
        {sortable && (
          <button
            {...attributes}
            {...listeners}
            onClick={(e) => e.stopPropagation()}
            disabled={locked}
            aria-label="Drag to reorder"
            className="grid place-items-center w-5 h-8 rounded text-faint hover:text-fg cursor-grab active:cursor-grabbing disabled:cursor-not-allowed disabled:opacity-40 touch-none"
          >
            <GripVertical className="size-4" />
          </button>
        )}
      </div>

      {position != null && (
        <span className="w-6 text-center text-xs font-semibold tabular-nums text-faint">{position + 1}</span>
      )}

      <AddonIcon addon={addon} />

      <div className="flex-1 min-w-0">
        <div className="flex items-center gap-2 min-w-0">
          <span className="font-semibold text-[14px] truncate"><McText text={addon.name} /></span>
          <span className="text-xs text-faint font-mono shrink-0">v{versionString(addon.version)}</span>
          <div className="hidden md:flex items-center gap-1.5 min-w-0 overflow-hidden"><AddonBadges addon={addon} /></div>
        </div>
        <div className="mt-0.5 text-[13px] text-muted truncate">
          {addon.description ? <McText text={addon.description} /> : <span className="text-faint">No description</span>}
          {addon.author && <span className="text-faint"> · {addon.author}</span>}
        </div>
      </div>

      {busy ? (
        <span className="inline-flex items-center gap-2 text-xs font-medium text-muted px-2">
          <Spinner className="size-3.5" />
          {deleteState === 'queued' ? 'Queued' : 'Deleting…'}
        </span>
      ) : (
        <div className="flex items-center gap-1">
          <Switch
            checked={enabled}
            busy={pending}
            disabled={locked || pending || (!enabled && !!addon.duplicateOf)}
            label={enabled ? 'Disable' : 'Enable'}
            onChange={(v) => setEnabled(addon, v)}
          />
          <Menu
            trigger={
              <IconButton label="More actions" className="ml-1">
                <MoreHorizontal className="size-4" />
              </IconButton>
            }
            items={items}
          />
        </div>
      )}
    </div>
  )
})
