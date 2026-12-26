// Снимает страницу на данных макета в Chrome без окна и сравнивает с образцом. Зовёт scripts/window-look.sh.
import { spawn } from 'node:child_process'
import { existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs'
import { createServer as createHttp } from 'node:http'
import { tmpdir } from 'node:os'
import { dirname, join } from 'node:path'
import { setTimeout as sleep } from 'node:timers/promises'
import { fileURLToPath } from 'node:url'
import { parseArgs } from 'node:util'
import { createServer } from 'vite'

/** Срок на экран, мс; первый включает запуск сервера и браузера. */
const LIMIT = 15000
/** Точка отличается, если какой-то из цветов разошёлся больше: меньшее — сглаживание букв. */
const NOISE = 16

const window_ = dirname(fileURLToPath(import.meta.url))
const out = join(window_, '..', 'target', 'look')
const { CHROME, SHOTS } = process.env

let chrome, profile, vite, http, watchdog

async function close() {
  clearTimeout(watchdog)
  if (chrome && chrome.exitCode === null && chrome.signalCode === null) {
    const gone = new Promise((done) => chrome.once('exit', done))
    chrome.kill()
    await gone
  }
  if (profile) rmSync(profile, { recursive: true, force: true, maxRetries: 5, retryDelay: 100 })
  http?.close()
  http?.closeAllConnections()
  await vite?.close()
}

async function quit(code, why) {
  if (why) console.log(why)
  await close()
  process.exit(code)
}

for (const signal of ['SIGINT', 'SIGTERM', 'SIGHUP']) process.on(signal, () => quit(130))

const deadline = (name) => {
  clearTimeout(watchdog)
  watchdog = setTimeout(() => quit(1, `${name}: не уложился в ${LIMIT / 1000} с`), LIMIT)
}

/** Разговор с Chrome по протоколу DevTools. */
async function devtools() {
  profile = mkdtempSync(join(tmpdir(), 'bdvr-look-'))
  chrome = spawn(
    CHROME,
    ['--headless=new', '--remote-debugging-port=0', `--user-data-dir=${profile}`, '--no-first-run', '--hide-scrollbars', '--force-color-profile=srgb'],
    { stdio: 'ignore', env: { ...process.env, TZ: 'Asia/Tashkent' } },
  )
  const active = join(profile, 'DevToolsActivePort')
  let lines = []
  while (lines.length < 2) {
    if (chrome.exitCode !== null) throw new Error('Chrome закрылся сам')
    await sleep(50)
    lines = existsSync(active) ? readFileSync(active, 'utf8').split('\n') : []
  }
  const socket = new WebSocket(`ws://127.0.0.1:${lines[0]}${lines[1]}`)
  await new Promise((done, fail) => {
    socket.onopen = done
    socket.onerror = () => fail(new Error('нет связи с Chrome'))
  })
  const waiting = new Map()
  const errors = []
  let last = 0
  socket.onmessage = ({ data }) => {
    const message = JSON.parse(data)
    if (message.method === 'Runtime.exceptionThrown') {
      const { exception, text } = message.params.exceptionDetails
      errors.push(exception?.description ?? text)
    }
    const asked = waiting.get(message.id)
    if (!asked) return
    waiting.delete(message.id)
    if (message.error) asked.fail(new Error(message.error.message))
    else asked.done(message.result)
  }
  const send = (method, params = {}, sessionId) =>
    new Promise((done, fail) => {
      waiting.set(++last, { done, fail })
      socket.send(JSON.stringify({ id: last, method, params, sessionId }))
    })
  return { send, errors }
}

/** Новая вкладка: команды в неё и вычисление в ней. */
async function tab({ send }) {
  const { targetId } = await send('Target.createTarget', { url: 'about:blank' })
  const { sessionId } = await send('Target.attachToTarget', { targetId, flatten: true })
  const ask = (method, params) => send(method, params, sessionId)
  const run = async (expression) => {
    const { result, exceptionDetails } = await ask('Runtime.evaluate', { expression, awaitPromise: true, returnByValue: true })
    if (exceptionDetails) throw new Error(exceptionDetails.exception?.description ?? exceptionDetails.text)
    return result.value
  }
  await ask('Runtime.enable')
  return { ask, run, close: () => send('Target.closeTarget', { targetId }) }
}

async function shoot(browser, url, { width, height, dark }) {
  const page = await tab(browser)
  // Размер задаётся странице напрямую: у --window-size headless отнимает 87 px высоты.
  await page.ask('Emulation.setDeviceMetricsOverride', { width, height, deviceScaleFactor: 1, mobile: false })
  await page.ask('Emulation.setEmulatedMedia', {
    features: [
      { name: 'prefers-color-scheme', value: dark ? 'dark' : 'light' },
      { name: 'prefers-reduced-motion', value: 'reduce' },
    ],
  })
  // Часы макета: иначе прогноз и черта темпа на снимке зависели бы от дня, когда его сняли.
  await page.ask('Page.enable')
  await page.ask('Page.addScriptToEvaluateOnNewDocument', { source: `Date.now = () => Date.parse('2026-12-24T14:21:00+05:00')` })
  browser.errors.length = 0
  await page.ask('Page.navigate', { url })
  // Готово, когда нарисована карточка выбранной задачи и шрифты на месте; где инспектор спрятан образцом — без неё.
  // Экран с сессией готов, когда терминал нарисовал строки.
  const ready = `new URLSearchParams(location.search).get('screen')?.startsWith('Session') ? !!document.querySelector('section.agent [data-row]') : new URLSearchParams(location.search).get('screen') === 'Read' ? !!document.querySelector('#app dialog [data-code]') : new URLSearchParams(location.search).get('screen') === 'Task' ? !!document.querySelector('#popped .task aside section') && !!document.querySelector('#app aside.card section') : (!!document.querySelector('#app aside.card section') || (!!document.querySelector('#app main h1') && !!JSON.parse(localStorage.getItem('inspector') ?? '{}').hidden) || !!document.querySelector('#app .create .facts b') || !!document.querySelector('#app aside.fixes li'))`
  while (!(await page.run(ready).catch(() => false))) {
    if (browser.errors.length) throw new Error(`страница упала: ${browser.errors[0]}`)
    await sleep(50)
  }
  await page.run(`document.fonts.ready.then(() => new Promise((done) => requestAnimationFrame(() => requestAnimationFrame(done))))`)
  const { data } = await page.ask('Page.captureScreenshot', { format: 'png' })
  await page.close()
  return data
}

/** Считается в странице: у Node нет своего разбора PNG. */
async function compare(sample, ours, noise, bare) {
  const load = async (data) => {
    const image = new Image()
    image.src = 'data:image/png;base64,' + data
    await image.decode()
    return image
  }
  const [theirs, mine] = [await load(sample), await load(ours)]
  // Окно на образце: вокруг него полоса меню (28) и рабочий стол (6), это система.
  const [dx, dy] = bare ? [0, 0] : [6, 28]
  const [w, h] = bare ? [theirs.width, theirs.height] : [theirs.width - 12, theirs.height - 34]
  const canvas = (width, height) => {
    const c = document.createElement('canvas')
    c.width = width
    c.height = height
    return c.getContext('2d', { willReadFrequently: true })
  }
  const pixels = (image, x, y) => {
    const c = canvas(w, h)
    c.drawImage(image, -x, -y)
    return c.getImageData(0, 0, w, h)
  }
  const a = pixels(theirs, dx, dy)
  const b = pixels(mine, 0, 0)
  const marks = new ImageData(w, h)
  const differs = new Uint8Array(w * h)
  for (let i = 0; i < w * h; i++) {
    const at = i * 4
    const off = [0, 1, 2].some((k) => Math.abs(a.data[at + k] - b.data[at + k]) > noise)
    differs[i] = off
    const pale = 180 + (a.data[at] + a.data[at + 1] + a.data[at + 2]) / 12
    marks.data.set(off ? [230, 0, 120, 255] : [pale, pale, pale, 255], at)
  }
  // Области окна: слева панель 258, справа инспектор 344, в середине сверху заголовок и путь, снизу шкала.
  const [left, right] = [258, w - 344]
  const areas = [
    ['панель слева', 0, 0, left, h],
    ['заголовок', left, 0, right - left, 86],
    ['путь', left, 86, right - left, 106],
    ['середина', left, 192, right - left, h - 192 - 166],
    ['шкала времени', left, h - 166, right - left, 166],
    ['инспектор', right, 0, w - right, h],
    ['всё окно', 0, 0, w, h],
  ]
  const shares = areas.map(([name, x, y, width, height]) => {
    let off = 0
    for (let row = y; row < y + height; row++) for (let i = row * w + x; i < row * w + x + width; i++) off += differs[i]
    return [name, (100 * off) / (width * height)]
  })
  const gap = 16
  const all = canvas(w * 3 + gap * 2, h + 28)
  all.fillStyle = '#80848c'
  all.fillRect(0, 0, all.canvas.width, all.canvas.height)
  all.fillStyle = '#ffffff'
  all.font = '600 14px sans-serif'
  ;['образец', 'наше', 'разница'].forEach((label, n) => all.fillText(label, n * (w + gap) + 8, 19))
  all.putImageData(a, 0, 28)
  all.putImageData(b, w + gap, 28)
  all.putImageData(marks, 2 * (w + gap), 28)
  all.strokeStyle = '#14161c'
  for (const [, x, y, width, height] of areas.slice(0, -1)) all.strokeRect(2 * (w + gap) + x + 0.5, 28 + y + 0.5, width - 1, height - 1)
  return { shares, png: all.canvas.toDataURL('image/png').split(',')[1] }
}

async function main() {
  let args
  try {
    args = parseArgs({ allowPositionals: true, options: { dark: { type: 'boolean' }, width: { type: 'string' } } })
  } catch (e) {
    return quit(2, e.message)
  }
  const { positionals, values } = args
  const width = values.width === undefined ? undefined : Number(values.width)
  if (width !== undefined && !(Number.isInteger(width) && width > 0)) return quit(2, `ширина — целое число точек, а не «${values.width}»`)

  deadline('запуск')
  http = createHttp()
  // Только прослойка, а сервер свой: сервер Vite вешает свои обработчики сигналов и выходит раньше, чем закрыт Chrome.
  vite = await createServer({ configFile: join(window_, 'vite.config.ts'), root: join(window_, 'ui'), logLevel: 'error', server: { middlewareMode: true, hmr: { server: http }, watch: null } })
  const { screens } = await vite.ssrLoadModule('/demo/shop.ts')
  const names = positionals.length ? positionals : Object.keys(screens)
  const unknown = names.find((name) => !Object.hasOwn(screens, name))
  if (unknown) return quit(2, `состояние экрана ${unknown} не описано, есть: ${Object.keys(screens).join(', ')}`)
  const missing = names.find((name) => !existsSync(join(SHOTS, `${name}.png`)))
  if (missing) return quit(2, `нет образца ${join(SHOTS, `${missing}.png`)}`)

  http.on('request', vite.middlewares)
  await new Promise((done) => http.listen(0, '127.0.0.1', done))
  const address = `http://127.0.0.1:${http.address().port}`
  const browser = await devtools()
  mkdirSync(out, { recursive: true })

  for (const name of names) {
    deadline(name)
    const sample = readFileSync(join(SHOTS, `${name}.png`))
    // Ширина и высота в заголовке PNG; из них вычитаются меню и рабочий стол вокруг окна.
    const bare = !!screens[name].bare
    const size = { width: sample.readUInt32BE(16) - (bare ? 0 : 12), height: sample.readUInt32BE(20) - (bare ? 0 : 34) }
    const asked = { width: width ?? size.width, height: size.height, dark: !!values.dark }
    const ours = await shoot(browser, `${address}/demo/index.html?screen=${name}`, asked)
    // Образец снят в одном виде: с другой темой или шириной сравнивать нечего.
    const other = [values.dark && 'dark', asked.width !== size.width && asked.width].filter(Boolean)
    if (other.length) {
      const file = join(out, `${[name, ...other].join('-')}.png`)
      writeFileSync(file, Buffer.from(ours, 'base64'))
      console.log(`${name}: образца для такой темы или ширины нет, только наш снимок: ${file}`)
      continue
    }
    const page = await tab(browser)
    const { shares, png } = await page.run(`(${compare})(${JSON.stringify(sample.toString('base64'))}, ${JSON.stringify(ours)}, ${NOISE}, ${bare})`)
    await page.close()
    const file = join(out, `${name}.png`)
    writeFileSync(file, Buffer.from(png, 'base64'))
    console.log(`${name}: ${file}`)
    for (const [area, share] of shares) console.log(`  ${area.padEnd(14)} ${share.toFixed(1).padStart(5)}%`)
  }
  await quit(0)
}

main().catch((e) => quit(1, e.message))
