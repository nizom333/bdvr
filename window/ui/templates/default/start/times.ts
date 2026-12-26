/** Ближайшее «час:минута» после `now`. */
export function own(now: number, time: string): string {
  const [hours, minutes] = time.split(':').map(Number)
  const at = new Date(now)
  at.setHours(hours!, minutes!, 0, 0)
  if (at.getTime() <= now) at.setDate(at.getDate() + 1)
  return at.toISOString()
}

export const night = (now: number) => own(now, '23:00')

/** Завтра утром — всегда следующий день, даже если сейчас ещё нет девяти. */
export function tomorrow(now: number): string {
  const at = new Date(now)
  at.setDate(at.getDate() + 1)
  at.setHours(9, 0, 0, 0)
  return at.toISOString()
}
