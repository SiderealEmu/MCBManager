import type { ReactNode } from 'react'

/** Strip Minecraft `§x` formatting codes. */
export const stripFormatting = (s: string) => s.replace(/§./g, '')

/** Render Minecraft `§` color/format codes as styled spans. */
export function McText({ text }: { text: string }): ReactNode {
  if (!text.includes('§')) return text
  const out: ReactNode[] = []
  let color = ''
  let bold = false
  let italic = false
  let underline = false
  let strike = false
  const parts = text.split(/(§.)/g)
  parts.forEach((part, i) => {
    if (/^§.$/.test(part)) {
      const c = part[1].toLowerCase()
      if (/[0-9a-g]/.test(c)) {
        color = c
        bold = italic = underline = strike = false
      } else if (c === 'l') bold = true
      else if (c === 'o') italic = true
      else if (c === 'n') underline = true
      else if (c === 'm') strike = true
      else if (c === 'r') {
        color = ''
        bold = italic = underline = strike = false
      }
      return
    }
    if (!part) return
    out.push(
      <span
        key={i}
        className={[
          color && `mc-${color}`,
          bold && 'font-bold',
          italic && 'italic',
          underline && 'underline',
          strike && 'line-through'
        ]
          .filter(Boolean)
          .join(' ')}
      >
        {part}
      </span>
    )
  })
  return <>{out}</>
}
