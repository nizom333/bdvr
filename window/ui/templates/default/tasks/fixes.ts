/** «Поправить до очереди»: находки и то, что с ними делают. Живёт, пока открыто окно: за критерии уже заплачено. */
import { computed, ref, shallowRef, watch } from 'vue'
import type { Core, Demand, Fix, View } from '../../../core'
import { refused, type Words } from '../../../words'

export const keyOf = (fix: Fix) => (fix.fix === 'merge' ? `merge ${fix.keep} ${fix.other}` : fix.fix === 'path' ? `path ${fix.id} ${fix.from}` : `criteria ${fix.id}`)

/** `open` — раздел с панелью на экране: закрытому проверять незачем. */
export function useFixes(core: Core, words: Words, path: () => string, view: () => View | undefined, open: () => boolean) {
  const found = shallowRef<Fix[]>()
  const proposed = shallowRef(new Map<string, string[]>())
  const busy = ref('')
  const trouble = ref('')

  let asked = 0
  async function check() {
    const mine = ++asked
    try {
      const fresh = await core.fixes(path())
      if (mine === asked) found.value = fresh
    } catch (e) {
      if (mine === asked) trouble.value = refused(words, e)
    }
  }
  watch(path, () => ((found.value = undefined), (proposed.value = new Map()), (trouble.value = '')))
  // Строка, а не объект: снимок приходит каждые две секунды, а проверка нужна только на перемену.
  const due = computed(() => (open() && view() && !view()!.reading ? `${path()} ${view()!.edited}` : ''))
  watch(due, (now) => now && void check(), { immediate: true })

  async function run(key: string, what: () => Promise<void>) {
    if (busy.value) return
    busy.value = key
    trouble.value = ''
    try {
      await what()
    } catch (e) {
      trouble.value = refused(words, e)
    } finally {
      busy.value = ''
    }
  }

  const keep = (id: string, criteria: string[] | null) => {
    const next = new Map(proposed.value)
    if (criteria) next.set(id, criteria)
    else next.delete(id)
    proposed.value = next
  }
  const propose = async (id: string) => keep(id, await core.propose(path(), id))
  const write = async (what: Demand) => (await core.act(path(), what), await check())
  const apply = (fix: Fix) =>
    fix.fix === 'criteria' ? propose(fix.id) : write(fix.fix === 'merge' ? { do: 'merge', issues: [fix.keep, fix.other] } : { do: 'path', issue: fix.id, from: fix.from })

  return {
    found,
    proposed,
    busy,
    trouble,
    drop: (id: string) => keep(id, null),
    fix: (fix: Fix) => run(keyOf(fix), () => apply(fix)),
    save: (id: string) => run(`criteria ${id}`, async () => (await write({ do: 'criteria', issue: id, criteria: proposed.value.get(id)! }), keep(id, null))),
    /** Критерии только предлагаются: записать их человек жмёт сам, увидев текст. */
    all: () =>
      run('all', async () => {
        for (const fix of [...(found.value ?? [])]) if (fix.fix !== 'criteria' || !proposed.value.has(fix.id)) await apply(fix)
      }),
  }
}

export type Fixing = ReturnType<typeof useFixes>
