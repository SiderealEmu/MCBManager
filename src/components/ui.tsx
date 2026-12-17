import { AnimatePresence, motion } from 'motion/react'
import { X } from 'lucide-react'
import {
  forwardRef, useEffect, useRef, useState,
  type ButtonHTMLAttributes, type InputHTMLAttributes, type ReactNode
} from 'react'

export function cx(...parts: (string | false | null | undefined)[]) {
  return parts.filter(Boolean).join(' ')
}

type ButtonVariant = 'primary' | 'secondary' | 'ghost' | 'danger' | 'subtle'

const buttonStyles: Record<ButtonVariant, string> = {
  primary:
    'bg-accent text-accent-fg hover:bg-accent-strong shadow-[0_0_0_1px_color-mix(in_srgb,var(--accent)_40%,transparent),0_6px_20px_-8px_color-mix(in_srgb,var(--accent)_70%,transparent)]',
  secondary: 'bg-surface-3 text-fg hover:bg-line-strong border border-line',
  ghost: 'text-muted hover:text-fg hover:bg-surface-3',
  subtle: 'bg-surface-2 text-fg border border-line hover:border-line-strong',
  danger: 'bg-danger/12 text-danger hover:bg-danger/20 border border-danger/25'
}

export interface ButtonProps extends ButtonHTMLAttributes<HTMLButtonElement> {
  variant?: ButtonVariant
  size?: 'sm' | 'md' | 'lg'
  icon?: ReactNode
  loading?: boolean
}

export const Button = forwardRef<HTMLButtonElement, ButtonProps>(function Button(
  { variant = 'secondary', size = 'md', icon, loading, className, children, disabled, ...rest },
  ref
) {
  return (
    <button
      ref={ref}
      disabled={disabled || loading}
      className={cx(
        'inline-flex items-center justify-center gap-2 rounded-lg font-medium whitespace-nowrap transition-all duration-150',
        'disabled:opacity-50 disabled:pointer-events-none active:scale-[0.98]',
        size === 'sm' && 'h-8 px-3 text-[13px]',
        size === 'md' && 'h-9 px-3.5 text-sm',
        size === 'lg' && 'h-11 px-5 text-[15px]',
        buttonStyles[variant],
        className
      )}
      {...rest}
    >
      {loading ? <Spinner className="size-4" /> : icon}
      {children}
    </button>
  )
})

export function IconButton({
  label, className, children, ...rest
}: ButtonHTMLAttributes<HTMLButtonElement> & { label: string }) {
  return (
    <button
      aria-label={label}
      title={label}
      className={cx(
        'inline-grid place-items-center size-8 rounded-lg text-muted hover:text-fg hover:bg-surface-3 transition-colors',
        'disabled:opacity-40 disabled:pointer-events-none',
        className
      )}
      {...rest}
    >
      {children}
    </button>
  )
}

export function Spinner({ className }: { className?: string }) {
  return (
    <svg className={cx('animate-spin', className)} viewBox="0 0 24 24" fill="none">
      <circle cx="12" cy="12" r="9" stroke="currentColor" strokeOpacity="0.2" strokeWidth="3" />
      <path d="M21 12a9 9 0 0 0-9-9" stroke="currentColor" strokeWidth="3" strokeLinecap="round" />
    </svg>
  )
}

export function Switch({
  checked, onChange, disabled, label, busy
}: { checked: boolean; onChange: (v: boolean) => void; disabled?: boolean; label?: string; busy?: boolean }) {
  return (
    <button
      role="switch"
      aria-checked={checked}
      aria-label={label}
      disabled={disabled}
      onClick={(e) => {
        e.stopPropagation()
        onChange(!checked)
      }}
      className={cx(
        'relative h-6 w-10 shrink-0 rounded-full transition-colors duration-200 disabled:opacity-40',
        checked ? 'bg-accent' : 'bg-surface-3 ring-1 ring-inset ring-line-strong',
        busy && 'opacity-70'
      )}
    >
      <motion.span
        layout
        transition={{ type: 'spring', stiffness: 700, damping: 35 }}
        className={cx(
          'absolute top-1 size-4 rounded-full shadow-sm grid place-items-center',
          checked ? 'left-5 bg-accent-fg' : 'left-1 bg-muted'
        )}
      >
        {busy && <Spinner className="size-3 text-accent" />}
      </motion.span>
    </button>
  )
}

export function Checkbox({
  checked, onChange, label, className
}: { checked: boolean; onChange: (v: boolean) => void; label?: string; className?: string }) {
  return (
    <button
      role="checkbox"
      aria-checked={checked}
      aria-label={label}
      onClick={(e) => {
        e.stopPropagation()
        onChange(!checked)
      }}
      className={cx(
        'size-[18px] shrink-0 rounded-[5px] grid place-items-center transition-colors',
        checked ? 'bg-accent text-accent-fg' : 'ring-1 ring-inset ring-line-strong hover:ring-muted bg-surface',
        className
      )}
    >
      {checked && (
        <svg viewBox="0 0 16 16" className="size-3" fill="none" stroke="currentColor" strokeWidth="2.5">
          <path d="M3.5 8.5l3 3 6-7" strokeLinecap="round" strokeLinejoin="round" />
        </svg>
      )}
    </button>
  )
}

export function Badge({
  tone = 'neutral', children, className, title
}: { tone?: 'neutral' | 'accent' | 'danger' | 'warn' | 'info' | 'bp' | 'rp'; children: ReactNode; className?: string; title?: string }) {
  const tones = {
    neutral: 'bg-surface-3 text-muted ring-line',
    accent: 'bg-accent/12 text-accent ring-accent/25',
    danger: 'bg-danger/12 text-danger ring-danger/25',
    warn: 'bg-warn/12 text-warn ring-warn/25',
    info: 'bg-info/12 text-info ring-info/25',
    bp: 'bg-bp/12 text-bp ring-bp/25',
    rp: 'bg-rp/12 text-rp ring-rp/25'
  }
  return (
    <span
      title={title}
      className={cx(
        'inline-flex items-center gap-1 h-5 px-1.5 rounded-md text-[11px] font-semibold ring-1 ring-inset whitespace-nowrap',
        tones[tone],
        className
      )}
    >
      {children}
    </span>
  )
}

export const Input = forwardRef<HTMLInputElement, InputHTMLAttributes<HTMLInputElement> & { icon?: ReactNode }>(
  function Input({ className, icon, ...rest }, ref) {
    return (
      <div className={cx('relative flex items-center', className)}>
        {icon && <span className="absolute left-3 text-faint pointer-events-none">{icon}</span>}
        <input
          ref={ref}
          spellCheck={false}
          className={cx(
            'w-full h-9 rounded-lg bg-surface-2 border border-line px-3 text-sm text-fg placeholder:text-faint',
            'focus:outline-none focus:border-accent/60 focus:ring-4 focus:ring-accent/10 transition',
            !!icon && 'pl-9'
          )}
          {...rest}
        />
      </div>
    )
  }
)

export function Field({ label, hint, children }: { label: string; hint?: ReactNode; children: ReactNode }) {
  return (
    <label className="block space-y-1.5">
      <span className="text-[13px] font-medium text-fg">{label}</span>
      {children}
      {hint && <span className="block text-xs text-muted leading-relaxed">{hint}</span>}
    </label>
  )
}

export function Segmented<T extends string>({
  value, onChange, options, className
}: { value: T; onChange: (v: T) => void; options: { value: T; label: ReactNode }[]; className?: string }) {
  return (
    <div className={cx('inline-flex p-1 rounded-xl bg-surface-2 border border-line gap-1', className)}>
      {options.map((o) => (
        <button
          key={o.value}
          onClick={() => onChange(o.value)}
          className={cx(
            'relative flex-1 h-8 px-3.5 rounded-lg text-sm font-medium transition-colors inline-flex items-center justify-center gap-2',
            value === o.value ? 'text-fg' : 'text-muted hover:text-fg'
          )}
        >
          {value === o.value && (
            <motion.span
              layoutId={`seg-${options.map((x) => x.value).join('-')}`}
              className="absolute inset-0 rounded-lg bg-surface-3 ring-1 ring-line-strong shadow-sm"
              transition={{ type: 'spring', stiffness: 500, damping: 38 }}
            />
          )}
          <span className="relative inline-flex items-center gap-2">{o.label}</span>
        </button>
      ))}
    </div>
  )
}

export function Modal({
  open, onClose, title, description, children, footer, width = 520, dismissable = true
}: {
  open: boolean
  onClose: () => void
  title?: ReactNode
  description?: ReactNode
  children?: ReactNode
  footer?: ReactNode
  width?: number
  dismissable?: boolean
}) {
  useEffect(() => {
    if (!open || !dismissable) return
    const onKey = (e: KeyboardEvent) => e.key === 'Escape' && onClose()
    window.addEventListener('keydown', onKey)
    return () => window.removeEventListener('keydown', onKey)
  }, [open, onClose, dismissable])

  return (
    <AnimatePresence>
      {open && (
        <motion.div
          className="fixed inset-0 z-50 grid place-items-center p-6"
          initial={{ opacity: 0 }}
          animate={{ opacity: 1 }}
          exit={{ opacity: 0 }}
          transition={{ duration: 0.15 }}
        >
          <div className="absolute inset-0 bg-black/55 backdrop-blur-[3px]" onClick={() => dismissable && onClose()} />
          <motion.div
            role="dialog"
            aria-modal
            initial={{ opacity: 0, y: 12, scale: 0.98 }}
            animate={{ opacity: 1, y: 0, scale: 1 }}
            exit={{ opacity: 0, y: 8, scale: 0.98 }}
            transition={{ type: 'spring', stiffness: 420, damping: 34 }}
            style={{ width }}
            className="relative max-w-full max-h-[calc(100vh-48px)] flex flex-col rounded-2xl bg-surface border border-line-strong shadow-2xl"
          >
            {(title || dismissable) && (
              <div className="flex items-start gap-4 px-6 pt-5 pb-1">
                <div className="flex-1 min-w-0">
                  {title && <h2 className="text-[17px] font-semibold tracking-tight">{title}</h2>}
                  {description && <p className="mt-1 text-sm text-muted leading-relaxed">{description}</p>}
                </div>
                {dismissable && (
                  <IconButton label="Close" onClick={onClose} className="-mr-2 -mt-1">
                    <X className="size-4" />
                  </IconButton>
                )}
              </div>
            )}
            <div className="px-6 py-4 overflow-y-auto">{children}</div>
            {footer && <div className="px-6 py-4 border-t border-line flex justify-end gap-2">{footer}</div>}
          </motion.div>
        </motion.div>
      )}
    </AnimatePresence>
  )
}

export interface MenuItem {
  label: string
  icon?: ReactNode
  onSelect: () => void
  danger?: boolean
  disabled?: boolean
}

export function Menu({ trigger, items, align = 'right' }: { trigger: ReactNode; items: (MenuItem | 'sep')[]; align?: 'left' | 'right' }) {
  const [open, setOpen] = useState(false)
  const ref = useRef<HTMLDivElement>(null)
  useEffect(() => {
    if (!open) return
    const close = (e: MouseEvent) => !ref.current?.contains(e.target as Node) && setOpen(false)
    const esc = (e: KeyboardEvent) => e.key === 'Escape' && setOpen(false)
    window.addEventListener('mousedown', close)
    window.addEventListener('keydown', esc)
    return () => {
      window.removeEventListener('mousedown', close)
      window.removeEventListener('keydown', esc)
    }
  }, [open])
  return (
    <div className="relative" ref={ref} onClick={(e) => e.stopPropagation()}>
      <div onClick={() => setOpen((o) => !o)}>{trigger}</div>
      <AnimatePresence>
        {open && (
          <motion.div
            initial={{ opacity: 0, y: -4, scale: 0.97 }}
            animate={{ opacity: 1, y: 0, scale: 1 }}
            exit={{ opacity: 0, y: -4, scale: 0.97 }}
            transition={{ duration: 0.12 }}
            className={cx(
              'absolute z-40 mt-1.5 min-w-52 p-1.5 rounded-xl bg-surface border border-line-strong shadow-2xl',
              align === 'right' ? 'right-0 origin-top-right' : 'left-0 origin-top-left'
            )}
          >
            {items.map((it, i) =>
              it === 'sep' ? (
                <div key={i} className="my-1 h-px bg-line" />
              ) : (
                <button
                  key={i}
                  disabled={it.disabled}
                  onClick={() => {
                    setOpen(false)
                    it.onSelect()
                  }}
                  className={cx(
                    'w-full flex items-center gap-2.5 px-2.5 h-8 rounded-lg text-[13px] text-left transition-colors disabled:opacity-40',
                    it.danger ? 'text-danger hover:bg-danger/10' : 'text-fg hover:bg-surface-3'
                  )}
                >
                  <span className="size-4 grid place-items-center opacity-80">{it.icon}</span>
                  {it.label}
                </button>
              )
            )}
          </motion.div>
        )}
      </AnimatePresence>
    </div>
  )
}

export function Kbd({ children }: { children: ReactNode }) {
  return (
    <kbd className="inline-grid place-items-center min-w-5 h-5 px-1 rounded-md bg-surface-3 border border-line text-[10px] font-mono text-muted">
      {children}
    </kbd>
  )
}

export function ProgressBar({ value, className, indeterminate }: { value: number; className?: string; indeterminate?: boolean }) {
  return (
    <div className={cx('h-1.5 rounded-full bg-surface-3 overflow-hidden', className)}>
      {indeterminate ? (
        <motion.div
          className="h-full w-1/3 rounded-full bg-accent"
          animate={{ x: ['-100%', '300%'] }}
          transition={{ repeat: Infinity, duration: 1.2, ease: 'easeInOut' }}
        />
      ) : (
        <motion.div
          className="h-full rounded-full bg-gradient-to-r from-accent-strong to-accent"
          animate={{ width: `${Math.max(0, Math.min(1, value)) * 100}%` }}
          transition={{ type: 'spring', stiffness: 120, damping: 24 }}
        />
      )}
    </div>
  )
}
