/** Цвет знака терминала: первые шестнадцать — из палитры окна, остальные считаются, как у xterm. */
import type { Paint, Run } from '../../../core'

const LEVELS = [0, 95, 135, 175, 215, 255]

function colour(paint: Paint | undefined) {
  if (!paint || paint === 'default') return undefined
  if ('rgb' in paint) return `rgb(${paint.rgb.join(' ')})`
  const n = paint.index
  if (n < 16) return `var(--ansi-${n})`
  if (n >= 232) return `rgb(${Array(3).fill(8 + (n - 232) * 10).join(' ')})`
  const cube = n - 16
  return `rgb(${[36, 6, 1].map((step) => LEVELS[Math.floor(cube / step) % 6]).join(' ')})`
}

export function paint({ text, look, sign }: Run, cols: number) {
  let color = colour(look.fg) ?? (look.dim ? 'var(--tty-dim)' : undefined)
  let background = colour(look.bg)
  if (look.inverse) [color, background] = [background ?? 'var(--tty)', color ?? 'var(--tty-text)']
  return {
    class: { bold: look.bold, italic: look.italic, under: look.underline, sign, bar: background && text.length >= cols },
    style: { color, background, width: sign ? `${sign}ch` : undefined },
  }
}
