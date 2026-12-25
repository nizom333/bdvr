/** Всё, что набрано в форме новой задачи, и что с этим просят у программы. */
import { computed, onMounted, onUnmounted, reactive, ref, shallowRef, watch } from 'vue'
import type { Check, Core, Draft, Keep, Level, NewForm, Part } from '../../../core'
import { refused, type Words } from '../../../words'

export type Kind = 'task' | 'bug' | 'big'

const PICTURE = /\.(png|jpe?g|gif|webp|heic|tiff?)$/i
/** Пауза в наборе, после которой ищут похожую и спрашивают прогноз. */
const SETTLE = 300

export function useDraft(core: Core, path: string, words: () => Words, start: Kind) {
  const kind = ref<Kind>(start)
  const fields = reactive({
    title: '',
    details: '',
    criteria: [] as string[],
    files: [] as string[],
    complexity: null as Level | null,
    risky: false,
    stop: false,
    urgent: false,
    epic: null as string | null,
    shot: null as string | null,
    dropped: null as string | null,
  })
  const form = shallowRef<NewForm>({ log: null, epics: [] })
  const withLog = ref(true)
  const parts = ref<Part[]>([])
  const check = shallowRef<Check>({ alike: null, soon: null })
  const trouble = ref('')
  const busy = ref<'' | 'ask' | 'write'>('')

  const log = computed(() => fields.dropped ?? (kind.value === 'bug' && withLog.value ? (form.value.log?.path ?? null) : null))
  const draft = computed<Draft>(() => {
    const { dropped: _, ...rest } = fields
    return { ...rest, criteria: [...fields.criteria], files: [...fields.files], bug: kind.value === 'bug', log: log.value }
  })

  const asked = () => JSON.stringify([kind.value, fields.title, fields.epic, fields.complexity, fields.stop, fields.urgent])
  let checked = ''
  async function recheck() {
    const now = asked()
    try {
      const fresh = await core.compose.check(draft.value)
      // Пока спрашивали, набрали другое.
      if (now !== asked()) return
      check.value = fresh
      checked = fields.title
    } catch (e) {
      trouble.value = refused(words(), e)
    }
  }
  let wait: ReturnType<typeof setTimeout> | undefined
  watch(asked, () => {
    clearTimeout(wait)
    wait = setTimeout(recheck, SETTLE)
  })

  /** Отказ показывает форма, набранное остаётся. */
  async function run<T>(what: 'ask' | 'write', ask: () => Promise<T>) {
    if (busy.value) return undefined
    busy.value = what
    trouble.value = ''
    try {
      return await ask()
    } catch (e) {
      trouble.value = refused(words(), e)
    } finally {
      busy.value = ''
    }
  }

  /** «Дописать»: предложенное встаёт в поля, где его правят. */
  async function fill() {
    const got = await run('ask', () => core.compose.propose(path, draft.value))
    if (!got) return
    const fresh = (have: string[], more: string[]) => [...have, ...more.filter((m) => !have.includes(m))]
    fields.criteria = fresh(fields.criteria, got.criteria)
    fields.files = fresh(fields.files, got.files)
    fields.complexity ??= got.complexity
    fields.risky ||= got.risky
  }

  async function slice() {
    const got = await run('ask', () => core.compose.slice(path, draft.value))
    if (got) parts.value = got
  }

  /** Убирает часть: связи остальных считаются по номерам. */
  function drop(at: number) {
    parts.value = parts.value.filter((_, i) => i !== at).map((p) => ({ ...p, after: p.after.filter((a) => a !== at).map((a) => (a > at ? a - 1 : a)) }))
  }

  const ready = computed(() => {
    if (!fields.title.trim()) return false
    if (kind.value === 'big') return parts.value.length > 0
    return kind.value === 'bug' || fields.criteria.some((c) => c.trim())
  })

  async function write(keep: Keep) {
    // Похожую показывают до записи, даже если набирали быстрее, чем её искали.
    if (checked !== fields.title) {
      clearTimeout(wait)
      await recheck()
      if (check.value.alike) return undefined
    }
    return run('write', () => core.compose.write(path, draft.value, kind.value === 'big' ? parts.value : [], keep))
  }

  async function picture() {
    const got = await run('write', () => core.compose.picture(path))
    if (got) fields.shot = got
  }

  const attach = (paths: string[]) => paths.forEach((p) => (PICTURE.test(p) ? (fields.shot = p) : (fields.dropped = p)))

  function paste(e: ClipboardEvent) {
    if (![...(e.clipboardData?.items ?? [])].some((i) => i.type.startsWith('image/'))) return
    e.preventDefault()
    picture()
  }

  let off: (() => void) | undefined
  let gone = false
  onMounted(async () => {
    window.addEventListener('paste', paste)
    try {
      const unlisten = await core.compose.dropped(attach)
      if (gone) unlisten()
      else off = unlisten
      form.value = await core.compose.form(path)
    } catch (e) {
      trouble.value = refused(words(), e)
    }
  })
  onUnmounted(() => {
    gone = true
    off?.()
    clearTimeout(wait)
    window.removeEventListener('paste', paste)
  })

  return reactive({ kind, fields, form, withLog, parts, check, trouble, busy, log, ready, fill, slice, drop, write, picture, attach })
}

export type Model = ReturnType<typeof useDraft>
