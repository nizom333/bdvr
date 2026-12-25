/** Часы стоят на времени образца — 14:21, у `Stopped` 14:30: иначе прошлое и прогноз на шкале уезжают. Подключается раньше всего, что читает время. */
const time = new URLSearchParams(location.search).get('screen') === 'Stopped' ? '14:30' : '14:21'
const shot = Date.parse(`2026-12-24T${time}:00+05:00`)
Date.now = () => shot
