import {
  DndContext, KeyboardSensor, PointerSensor, closestCenter, useSensor, useSensors, type DragEndEvent
} from '@dnd-kit/core'
import { SortableContext, arrayMove, sortableKeyboardCoordinates, verticalListSortingStrategy } from '@dnd-kit/sortable'
import { restrictToVerticalAxis } from './dndModifiers'
import { AnimatePresence, motion } from 'motion/react'
import {
  AlertOctagon, CheckCircle2, ChevronRight, CircleSlash, FileDown, Layers, MoreVertical, PackageOpen, Power, PowerOff,
  SearchX, Trash2, X
} from 'lucide-react'
import { useMemo, useState, type ReactNode } from 'react'
import { packsForView, useStore, viewPackType } from '../lib/store'
import type { Addon } from '../lib/types'
import { AddonRow, confirmDelete } from './AddonRow'
import { Button, IconButton, Menu, cx } from './ui'

function matches(a: Addon, q: string) {
  if (!q) return true
  const s = q.toLowerCase()
  return (
    a.name.toLowerCase().includes(s) ||
    a.description.toLowerCase().includes(s) ||
    a.author.toLowerCase().includes(s) ||
    a.uuid.toLowerCase().includes(s) ||
    a.folderName.toLowerCase().includes(s)
  )
}

function Section({
  id, title, count, tone, hint, children, defaultOpen = true
}: { id: string; title: string; count: number; tone?: 'danger'; hint?: ReactNode; children: ReactNode; defaultOpen?: boolean }) {
  const key = `mcb.section.${id}`
  const [open, setOpen] = useState(() => (localStorage.getItem(key) ?? (defaultOpen ? '1' : '0')) === '1')
  if (!count) return null
  return (
    <section>
      <button
        onClick={() => {
          localStorage.setItem(key, open ? '0' : '1')
          setOpen(!open)
        }}
        className="group flex items-center gap-2 w-full py-2 text-left"
      >
        <ChevronRight className={cx('size-4 text-faint transition-transform', open && 'rotate-90')} />
        <span className={cx('text-xs font-semibold uppercase tracking-wider', tone === 'danger' ? 'text-danger' : 'text-muted')}>
          {title}
        </span>
        <span className="text-xs text-faint tabular-nums">{count}</span>
        {hint && <span className="ml-auto text-xs text-faint">{hint}</span>}
      </button>
      <AnimatePresence initial={false}>
        {open && (
          <motion.div
            initial={{ height: 0, opacity: 0 }}
            animate={{ height: 'auto', opacity: 1 }}
            exit={{ height: 0, opacity: 0 }}
            transition={{ duration: 0.18 }}
            className="overflow-hidden"
          >
            <div className="space-y-1.5 pb-4">{children}</div>
          </motion.div>
        )}
      </AnimatePresence>
    </section>
  )
}

function Stat({ icon, label, value, tone }: { icon: ReactNode; label: string; value: number; tone?: string }) {
  return (
    <div className="flex items-center gap-2.5 px-3.5 h-11 rounded-xl bg-surface border border-line">
      <span className={cx('size-4', tone)}>{icon}</span>
      <span className="text-sm font-semibold tabular-nums">{value}</span>
      <span className="text-xs text-muted">{label}</span>
    </div>
  )
}

export function AddonList() {
  const snapshot = useStore((s) => s.snapshot)
  const view = useStore((s) => s.view)
  const world = useStore((s) => s.world)
  const search = useStore((s) => s.search)
  const showDefaults = useStore((s) => s.showDefaults)
  const selected = useStore((s) => s.selected)
  const status = useStore((s) => s.status)
  const { reorder, bulkEnable, setSelected, openModal } = useStore.getState()
  const locked = status.state === 'running'
  const packType = viewPackType(view)

  const sensors = useSensors(
    useSensor(PointerSensor, { activationConstraint: { distance: 4 } }),
    useSensor(KeyboardSensor, { coordinateGetter: sortableKeyboardCoordinates })
  )

  const { all, visible, attention, enabled, disabled, order } = useMemo(() => {
    const all = packsForView(snapshot?.addons ?? [], view, world)
    const order = snapshot?.worlds.find((w) => w.name === world)?.[packType] ?? []
    const pos = new Map(order.map((u, i) => [u, i]))
    const visible = all.filter((a) => (showDefaults || !a.isDefault) && matches(a, search))
    const attention = visible.filter((a) => a.missingDependencies.length || a.duplicateOf)
    const rest = visible.filter((a) => !attention.includes(a))
    const enabled = rest.filter((a) => pos.has(a.uuid)).sort((a, b) => pos.get(a.uuid)! - pos.get(b.uuid)!)
    const disabled = rest.filter((a) => !pos.has(a.uuid))
    return { all, visible, attention, enabled, disabled, order }
  }, [snapshot, view, world, packType, showDefaults, search])

  const posOf = (a: Addon) => {
    const i = order.indexOf(a.uuid)
    return i < 0 ? null : i
  }

  const customAll = all.filter((a) => !a.isDefault)
  const enabledTotal = all.filter((a) => order.includes(a.uuid)).length
  const canSort = !search

  const onDragEnd = (e: DragEndEvent) => {
    if (!e.over || e.active.id === e.over.id) return
    const from = order.indexOf(String(e.active.id))
    const to = order.indexOf(String(e.over.id))
    if (from < 0 || to < 0) return
    reorder(packType, arrayMove(order, from, to))
  }

  const selectedAddons = all.filter((a) => selected.includes(a.id))

  if (!all.length) {
    return (
      <div className="h-full grid place-items-center">
        <div className="text-center max-w-sm">
          <div className="mx-auto size-16 rounded-2xl bg-surface-2 border border-line grid place-items-center">
            <PackageOpen className="size-7 text-faint" />
          </div>
          <h3 className="mt-5 text-lg font-semibold">No {packType} packs yet</h3>
          <p className="mt-2 text-sm text-muted">
            Drop .mcaddon, .mcpack or .zip files anywhere in this window, or import a whole folder at once.
          </p>
          <Button variant="primary" className="mt-5" icon={<FileDown className="size-4" />} onClick={() => openModal('import')}>
            Import addons
          </Button>
        </div>
      </div>
    )
  }

  return (
    <div className="relative">
      <div className="flex flex-wrap items-center gap-2 mb-5">
        <Stat icon={<Layers className="size-4" />} label="total" value={visible.length} tone="text-muted" />
        <Stat icon={<CheckCircle2 className="size-4" />} label="enabled" value={enabled.length + attention.filter((a) => posOf(a) != null).length} tone="text-accent" />
        <Stat icon={<CircleSlash className="size-4" />} label="disabled" value={disabled.length + attention.filter((a) => posOf(a) == null).length} tone="text-faint" />
        {attention.length > 0 && <Stat icon={<AlertOctagon className="size-4" />} label="need attention" value={attention.length} tone="text-danger" />}
        <div className="ml-auto">
          <Menu
            trigger={<Button variant="subtle" size="md" icon={<MoreVertical className="size-4" />}>Bulk actions</Button>}
            items={[
              {
                label: 'Select all visible',
                icon: <CheckCircle2 className="size-4" />,
                onSelect: () => setSelected(visible.map((a) => a.id))
              },
              'sep',
              {
                label: 'Enable all custom packs',
                icon: <Power className="size-4" />,
                disabled: locked || !world,
                onSelect: () => bulkEnable(customAll.filter((a) => !order.includes(a.uuid)).map((a) => a.id), true)
              },
              {
                label: 'Disable all custom packs',
                icon: <PowerOff className="size-4" />,
                disabled: locked || !world,
                onSelect: () => bulkEnable(customAll.filter((a) => order.includes(a.uuid)).map((a) => a.id), false)
              },
              'sep',
              {
                label: 'Delete all custom packs',
                icon: <Trash2 className="size-4" />,
                danger: true,
                disabled: locked || !customAll.length,
                onSelect: () => confirmDelete(customAll)
              }
            ]}
          />
        </div>
      </div>

      {!visible.length && (
        <div className="py-20 text-center text-muted">
          <SearchX className="mx-auto size-8 text-faint" />
          <p className="mt-3 text-sm">
            {search ? `Nothing matches "${search}"` : 'Only default packs here. Turn on "Show defaults" to see them.'}
          </p>
        </div>
      )}

      <Section id="attention" title="Needs attention" count={attention.length} tone="danger" hint="Missing dependencies or duplicate installs">
        {attention.map((a) => (
          <AddonRow key={a.id} addon={a} enabled={posOf(a) != null} position={posOf(a)} enabledCount={enabledTotal} locked={locked} />
        ))}
      </Section>

      <Section
        id={`enabled-${view}`}
        title={`Enabled in ${world || 'world'}`}
        count={enabled.length}
        hint={canSort ? 'Drag to change priority · top loads first' : search ? 'Clear search to reorder' : undefined}
      >
        <DndContext sensors={sensors} collisionDetection={closestCenter} onDragEnd={onDragEnd} modifiers={[restrictToVerticalAxis]}>
          <SortableContext items={enabled.map((a) => a.uuid)} strategy={verticalListSortingStrategy}>
            {enabled.map((a) => (
              <AddonRow key={a.id} addon={a} enabled position={posOf(a)} enabledCount={enabledTotal} sortable={canSort} locked={locked} />
            ))}
          </SortableContext>
        </DndContext>
      </Section>

      <Section id={`disabled-${view}`} title="Disabled" count={disabled.length}>
        {disabled.map((a) => (
          <AddonRow key={a.id} addon={a} enabled={false} position={null} enabledCount={enabledTotal} locked={locked} />
        ))}
      </Section>

      <AnimatePresence>
        {selectedAddons.length > 0 && (
          <motion.div
            initial={{ y: 30, opacity: 0 }}
            animate={{ y: 0, opacity: 1 }}
            exit={{ y: 30, opacity: 0 }}
            className="sticky bottom-4 z-20 mx-auto w-fit flex items-center gap-2 p-2 pl-4 rounded-2xl bg-surface border border-line-strong shadow-2xl"
          >
            <span className="text-sm font-medium mr-2">{selectedAddons.length} selected</span>
            <Button size="sm" variant="secondary" icon={<Power className="size-4" />} disabled={locked}
              onClick={() => bulkEnable(selectedAddons.map((a) => a.id), true)}>Enable</Button>
            <Button size="sm" variant="secondary" icon={<PowerOff className="size-4" />} disabled={locked}
              onClick={() => bulkEnable(selectedAddons.map((a) => a.id), false)}>Disable</Button>
            <Button size="sm" variant="danger" icon={<Trash2 className="size-4" />} disabled={locked}
              onClick={() => confirmDelete(selectedAddons)}>Delete</Button>
            <IconButton label="Clear selection" onClick={() => setSelected([])}><X className="size-4" /></IconButton>
          </motion.div>
        )}
      </AnimatePresence>
    </div>
  )
}
