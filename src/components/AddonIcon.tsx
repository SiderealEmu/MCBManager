import { useEffect, useRef, useState } from 'react'
import { Box, Palette } from 'lucide-react'
import { api } from '../lib/api'
import { stripFormatting } from '../lib/mc'
import type { Addon } from '../lib/types'
import { cx } from './ui'

const cache = new Map<string, Promise<string | null>>()

export function clearIconCache() {
  cache.clear()
}

function loadIcon(path: string) {
  let p = cache.get(path)
  if (!p) {
    p = api.icon(path).catch(() => null)
    cache.set(path, p)
  }
  return p
}

function hue(s: string) {
  let h = 0
  for (let i = 0; i < s.length; i++) h = (h * 31 + s.charCodeAt(i)) % 360
  return h
}

export function AddonIcon({ addon, size = 44, className }: { addon: Pick<Addon, 'iconPath' | 'name' | 'uuid' | 'packType'>; size?: number; className?: string }) {
  const [src, setSrc] = useState<string | null>(null)
  const ref = useRef<HTMLDivElement>(null)

  useEffect(() => {
    setSrc(null)
    if (!addon.iconPath || !ref.current) return
    let alive = true
    const path = addon.iconPath
    const io = new IntersectionObserver((entries) => {
      if (entries.some((e) => e.isIntersecting)) {
        io.disconnect()
        loadIcon(path).then((s) => alive && setSrc(s))
      }
    }, { rootMargin: '200px' })
    io.observe(ref.current)
    return () => {
      alive = false
      io.disconnect()
    }
  }, [addon.iconPath])

  const name = stripFormatting(addon.name).trim()
  const initials = name.split(/[\s_-]+/).filter(Boolean).slice(0, 2).map((w) => w[0]?.toUpperCase()).join('') || '?'
  const h = hue(addon.uuid || name)
  const Fallback = addon.packType === 'behavior' ? Box : Palette

  return (
    <div
      ref={ref}
      style={{ width: size, height: size }}
      className={cx('relative shrink-0 rounded-xl overflow-hidden ring-1 ring-line-strong bg-surface-3', className)}
    >
      {src ? (
        <img src={src} alt="" draggable={false} className="size-full object-cover [image-rendering:pixelated]" />
      ) : (
        <div
          className="size-full grid place-items-center text-white/90 font-semibold"
          style={{
            background: `linear-gradient(135deg, hsl(${h} 55% 42%), hsl(${(h + 40) % 360} 60% 28%))`,
            fontSize: size * 0.32
          }}
        >
          {size >= 40 ? initials : <Fallback className="size-1/2" />}
        </div>
      )}
    </div>
  )
}
