/** Открыта ли сессия в окне и каким видом, и клавиши к ней. */
import { onBeforeUnmount, onMounted, provide, reactive, ref, type Ref } from 'vue'
import { Answered, OpenSession } from './inject'

export type Mode = 'split' | 'full'

export function useSession(start: Mode | undefined, selected: Ref<string>, select: (id: string) => void, popout: () => void) {
  const mode = ref<Mode | null>(start ?? null)
  const open = (issue: string) => {
    if (selected.value !== issue) select(issue)
    mode.value ??= 'split'
  }
  const close = () => void (mode.value = null)
  const full = (on: boolean) => (mode.value = on ? 'full' : 'split')
  provide(OpenSession, open)
  provide(Answered, reactive(new Set<string>()))

  // На спуске: сочетания окна отбираются раньше, чем клавишу получит терминал.
  function key(e: KeyboardEvent) {
    const cmd = e.metaKey && !e.ctrlKey && !e.altKey
    if (cmd && e.code === 'KeyT' && selected.value) {
      if (e.shiftKey) popout()
      else if (mode.value) close()
      else open(selected.value)
    } else if (cmd && e.shiftKey && e.key === 'Enter' && mode.value) full(mode.value !== 'full')
    // Рядом со списком Esc в самом терминале — программе: так агента прерывают.
    else if (e.key === 'Escape' && mode.value === 'full') full(false)
    else if (e.key === 'Escape' && mode.value && !(e.target instanceof Element && e.target.closest('.tty'))) close()
    else return
    e.preventDefault()
    e.stopPropagation()
  }
  onMounted(() => window.addEventListener('keydown', key, true))
  onBeforeUnmount(() => window.removeEventListener('keydown', key, true))
  return { mode, open, close, full }
}
