/** Всё движение окна: сроки и кривые — из таблицы движения макета. Двигаются только `transform` и `opacity`. */
import type { Directive } from 'vue'

const E = 'cubic-bezier(.32,.72,0,1)'
const O = 'cubic-bezier(.23,1,.32,1)'
/** Столько после клавиши ничего не запускается: кто работает клавишами, движения не ждёт. */
const AFTER_KEY = 450

export function mayMove({ now, keyAt, reduced, active }: { now: number; keyAt: number; reduced: boolean; active: boolean }) {
  return !reduced && active && now - keyAt >= AFTER_KEY
}

let keyAt = -Infinity
// На спуске: открытый список дальше себя клавиши не пускает.
window.addEventListener('keydown', () => (keyAt = performance.now()), true)

// В jsdom matchMedia нет.
const reduced = window.matchMedia?.('(prefers-reduced-motion: reduce)')
const watched = () => !reduced?.matches && document.visibilityState === 'visible' && document.hasFocus()
const allowed = () => mayMove({ now: performance.now(), keyAt, reduced: !!reduced?.matches, active: watched() })

const running = new WeakMap<Element, Animation>()
/** Идущее недолгое: ушло окно — встаёт на место. */
const short = new Set<Animation>()

/** `resume` — начать с того места, где блок застало прежнее движение. */
function play(el: Element, frames: Keyframe[], options: KeyframeAnimationOptions, resume = true) {
  const old = running.get(el)
  // Законченное уже уступило стилю: начинать с него — никуда не двигаться.
  if (resume && old?.playState === 'running') {
    const { transform, opacity } = getComputedStyle(el)
    frames = [{ ...frames[0], transform, opacity }, ...frames.slice(1)]
  }
  old?.cancel()
  running.delete(el)
  // В jsdom animate нет.
  if (!el.animate || !allowed()) return
  const animation = el.animate(frames, options)
  running.set(el, animation)
  short.add(animation)
  for (const end of ['finish', 'cancel']) animation.addEventListener(end, () => short.delete(animation))
  return animation
}

const between = (value: number, low: number, high: number) => Math.min(Math.max(value, low), high)

/** Откуда до нынешнего места блока; `null` — он никуда не переехал. Прежнее движение снимается, чтобы не мерить его. */
function path(el: Element, from: DOMRect) {
  running.get(el)?.cancel()
  running.delete(el)
  const to = el.getBoundingClientRect()
  const x = from.left + from.width / 2 - to.left - to.width / 2
  const y = from.top + from.height / 2 - to.top - to.height / 2
  const far = Math.hypot(x, y)
  return far < 3 ? null : { x, y, far }
}

/** Переезд: блок уже стоит на новом месте, `from` — где он был виден до того. */
export function move(el: Element, from: DOMRect) {
  const way = path(el, from)
  if (!way) return
  const { x, y, far } = way
  const tilt = between(x / 22, -11, 11)
  play(
    el,
    [
      { transform: `translate(${x}px,${y}px)` },
      { transform: `perspective(1200px) translate(${x * 0.42}px,${y * 0.42}px) rotateY(${-tilt}deg) scale(1.06)`, offset: 0.42 },
      { transform: 'none' },
    ],
    { duration: between(260 + far * 0.55, 300, 600), easing: E },
    false,
  )
}

/** Спуск на этаж: сначала вверх, потом к новому месту и вниз. */
export function descend(el: Element, from: DOMRect) {
  const way = path(el, from)
  if (!way) return
  const { x, y } = way
  play(
    el,
    [
      { transform: `translate(${x}px,${y}px)` },
      { transform: `translate(${x * 0.48}px,${y * 0.48 - 28}px)`, offset: 0.4 },
      { transform: `translate(${x * 0.07}px,${y * 0.07 - 22}px)`, offset: 0.72 },
      { transform: 'none' },
    ],
    { duration: 720, easing: 'cubic-bezier(.45,.05,.35,1)' },
    false,
  )
}

const GROWTH = {
  window: { scale: 0.4, duration: 340, easing: E },
  menu: { scale: 0.965, duration: 140, easing: O },
}
export type Growth = keyof typeof GROWTH

/** Середина нажатого в точках самого блока: из неё он растёт и в неё уходит. */
function origin(el: Element, anchor: { left: number; top: number; right: number; bottom: number }) {
  const box = el.getBoundingClientRect()
  return `${(anchor.left + anchor.right) / 2 - box.left}px ${(anchor.top + anchor.bottom) / 2 - box.top}px`
}

/** Окно, меню или список выбора растёт из нажатого. */
export function grow(el: Element, anchor: Parameters<typeof origin>[1], kind: Growth) {
  const { scale, duration, easing } = GROWTH[kind]
  const transformOrigin = origin(el, anchor)
  play(
    el,
    [
      { opacity: 0, transform: `scale(${scale})`, transformOrigin },
      { opacity: 1, offset: 0.4 },
      { opacity: 1, transform: 'none', transformOrigin },
    ],
    { duration, easing },
  )
}

/**
 * Уход блока, который сейчас уберут из страницы. Звать, пока он на месте; вернувшееся — после того,
 * как его убрали: блок ненадолго встаёт поверх, где стоял, и нажатий не ловит.
 */
function leave(el: HTMLElement, frames: (from: Element) => Keyframe[], options: KeyframeAnimationOptions) {
  if (!el.animate || !allowed()) return () => {}
  const box = el.getBoundingClientRect()
  const way = frames(el)
  const scrolled = [el, ...el.querySelectorAll('*')].map((n) => [n, n.scrollTop] as const).filter(([, top]) => top)
  return () => {
    // Свойствами, а не атрибутом style: его запрещает CSP окна.
    Object.assign(el.style, { position: 'fixed', left: `${box.left}px`, top: `${box.top}px`, width: `${box.width}px`, height: `${box.height}px`, margin: '0', pointerEvents: 'none' })
    el.inert = true
    el.setAttribute('aria-hidden', 'true')
    el.removeAttribute('role')
    for (const n of [el, ...el.querySelectorAll('[id]')]) n.removeAttribute('id')
    document.body.append(el)
    for (const [n, top] of scrolled) n.scrollTop = top
    const animation = play(el, way, { ...options, fill: 'forwards' })
    if (!animation) return el.remove()
    for (const end of ['finish', 'cancel']) animation.addEventListener(end, () => el.remove())
  }
}

/** Окно, меню или список выбора уходит туда, откуда вырос. */
export function shrink(el: HTMLElement, anchor: Parameters<typeof origin>[1], kind: Growth) {
  const { scale, easing } = GROWTH[kind]
  return leave(
    el,
    (from) => {
      const transformOrigin = origin(from, anchor)
      return [
        { opacity: 1, transform: 'none', transformOrigin },
        { opacity: 0, transform: `scale(${scale})`, transformOrigin },
      ]
    },
    { duration: 150, easing },
  )
}

/** Поворот схемы: каждый кусок доходит от прежнего вида до нового. Звать до смены, вернувшееся — после. */
export function turn(root: Element) {
  const were = [...root.querySelectorAll('[data-turn]')].map((el) => [el, getComputedStyle(el).transform] as const)
  return () => {
    for (const [el, from] of were) {
      // Идущий поворот снимается раньше, чем читается, куда идти.
      running.get(el)?.cancel()
      play(el, [{ transform: from }, { transform: getComputedStyle(el).transform }], { duration: 420, easing: E }, false)
    }
  }
}

/** Прежний раздел гаснет. */
export const fade = (el: HTMLElement) => leave(el, () => [{ opacity: 1 }, { opacity: 0 }], { duration: 120, easing: E })

/** Новый раздел поднимается снизу, а стоящий выше в списке слева опускается сверху. */
export function enter(el: Element, from: 'below' | 'above') {
  const way = from === 'below' ? 1 : -1
  const transformOrigin = from === 'below' ? '50% 100%' : '50% 0%'
  play(
    el,
    [
      { opacity: 0, transform: `perspective(1200px) translateY(${way * 22}px) rotateX(${way * 30}deg)`, transformOrigin },
      { opacity: 1, offset: 0.35 },
      { opacity: 1, transform: 'none', transformOrigin },
    ],
    { duration: 420, easing: E },
  )
}

/** Карточка вопроса раскрывается от верхнего края. */
export function unfold(el: Element) {
  const transformOrigin = '50% 0%'
  play(
    el,
    [
      { opacity: 0.25, transform: 'perspective(900px) rotateX(-64deg)', transformOrigin },
      { opacity: 1, offset: 0.5 },
      { opacity: 1, transform: 'none', transformOrigin },
    ],
    { duration: 380, easing: E },
  )
}

/** Черта остановки встаёт на путь. */
export function stop(el: Element) {
  play(el, [{ opacity: 0, transform: 'scaleY(.3)' }, { opacity: 1, transform: 'none' }], { duration: 280, easing: O })
}

/** Блок уже нового размера: дорастает до него из того места и размера, где был. */
export function stretch(el: Element, from: DOMRect) {
  running.get(el)?.cancel()
  running.delete(el)
  const to = el.getBoundingClientRect()
  if (!to.width || !from.width) return
  const start = `translate(${from.left - to.left}px,${from.top - to.top}px) scale(${from.width / to.width},${from.height / to.height})`
  play(el, [{ transform: start, transformOrigin: '0 0' }, { transform: 'none', transformOrigin: '0 0' }], { duration: 340, easing: E }, false)
}

/** Инспектор появился. */
export function slide(el: Element) {
  play(el, [{ opacity: 0, transform: 'translateX(26px)' }, { opacity: 1, transform: 'none' }], { duration: 280, easing: E })
}

/** Нажатое сразу чуть меньше, пока не отпустили. */
export function press(e: Event) {
  const el = e.currentTarget as HTMLButtonElement
  if (el.disabled) return
  const to = (from: string, transform: string) => play(el, [{ transform: from }, { transform }], { duration: 120, easing: O, fill: 'forwards' })
  to('none', 'scale(.97)')
  const release = () => {
    window.removeEventListener('pointerup', release)
    window.removeEventListener('pointercancel', release)
    to('scale(.97)', 'none')
  }
  window.addEventListener('pointerup', release)
  window.addEventListener('pointercancel', release)
}

/** Долгое движение занятого: кольцо шага и полоска хода. Остальное кончается само. */
const rings = new Map<Element, { make: () => Animation | undefined; animation?: Animation }>()

function endless(el: Element, frames: Keyframe[], duration: number, easing: string) {
  if (!el.animate || !watched()) return
  // Это не ответ на клавишу, а состояние: после неё оно не пропадает, а начинает позже.
  return el.animate(frames, { duration, easing, iterations: Infinity, delay: Math.max(keyAt + AFTER_KEY - performance.now(), 0) })
}

function keep(el: Element, make: () => Animation | undefined) {
  rings.set(el, { make, animation: make() })
  return () => {
    rings.get(el)?.animation?.cancel()
    rings.delete(el)
  }
}

/** Кольцо вокруг занятого; вернувшееся его останавливает. */
export const ring = (el: Element) =>
  keep(el, () =>
    endless(
      el,
      [
        { opacity: 0.75, transform: 'scale(1)' },
        { opacity: 0, transform: 'scale(1.34)', offset: 0.8 },
        { opacity: 0, transform: 'scale(1.34)' },
      ],
      1900,
      O,
    ),
  )

/** Полоска хода ходит по плитке идущего шага; доли она не называет: сколько осталось, неизвестно. */
const run = (el: Element) => keep(el, () => endless(el, [{ transform: 'none' }, { transform: 'translateX(400%)' }], 1900, E))

/** Окно ушло из вида или движение выключили — всё стоит; вернулось — кольца снова идут. */
function sync() {
  const on = watched()
  if (!on) for (const animation of short) animation.finish()
  for (const state of rings.values()) {
    if (on && !state.animation) state.animation = state.make()
    if (!on && state.animation) {
      state.animation.cancel()
      state.animation = undefined
    }
  }
}

window.addEventListener('focus', sync)
window.addEventListener('blur', sync)
document.addEventListener('visibilitychange', sync)
reduced?.addEventListener('change', sync)

const stops = new WeakMap<Element, () => void>()
export const vRing: Directive<Element> = {
  mounted: (el) => void stops.set(el, ring(el)),
  unmounted: (el) => stops.get(el)?.(),
}

export const vRun: Directive<Element> = {
  mounted: (el) => void stops.set(el, run(el)),
  unmounted: (el) => stops.get(el)?.(),
}

/** Значок раскрытия: повёрнут, когда раскрыто. Сам поворот задан стилем, здесь только путь к нему. */
export const vTurn: Directive<Element, boolean> = {
  updated: (el, { value, oldValue }) => {
    if (value === oldValue) return
    const [from, to] = value ? ['none', 'rotate(90deg)'] : ['rotate(90deg)', 'none']
    play(el, [{ transform: from }, { transform: to }], { duration: 120, easing: O })
  },
}
