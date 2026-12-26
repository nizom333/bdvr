#!/bin/sh
#   sh scripts/window-cost.sh [программа [её флаги]]
# Чего окно стоит в покое: память и процессор вместе с процессами встроенного браузера — в системе
# они видны отдельно от окна. Открывает окно, ждёт, меряет и закрывает. Больше предела — код 1.
# Память: пустое окно 25.12.2026 заняло 84 МБ, остальное до 200 — запас на экраны и терминал.
# Процессор: доска не меняется, значит, и работы у окна нет. На занятом компьютере запуск тянется дольше,
# поэтому покоя ждём до 30 секунд: окно, которое тратит процессор всё время, его не дождётся.
memory=${MEMORY:-200}
cpu=${CPU:-2}
bin=${1:-target/debug/bdvr-window}
[ -x "$bin" ] || { echo "нет $bin: сначала make window"; exit 2; }
[ $# -gt 0 ] && shift

web() { pgrep -f 'com.apple.WebKit.(GPU|WebContent|Networking)' | sort; }

# Сотые доли секунды процессора, потраченные процессом с его начала.
ticks() { ps -o time= -p "$1" | awk -F'[:.]' '{ s = 0; for (i = 1; i < NF; i++) s = s * 60 + $i; print s * 100 + $NF }'; }

kilobytes() {
  footprint "$1" 2>/dev/null | awk 'tolower($0) ~ /footprint:/ {
    for (i = 1; i < NF; i++) if ($(i+1) ~ /^(KB|MB|GB)$/) {
      print int($i * ($(i+1) == "GB" ? 1048576 : $(i+1) == "MB" ? 1024 : 1)); exit
    } }'
}

sum() {
  total=0
  for p in $own; do
    one=$("$1" "$p")
    total=$((total + ${one:-0}))
  done
  echo "$total"
}

before=$(web)
"$bin" "$@" &
pid=$!
trap 'kill $pid 2>/dev/null' EXIT INT TERM
sleep 3
kill -0 $pid 2>/dev/null || { echo "окно закрылось само"; exit 1; }
# Новые процессы браузера считаем своими: пока идёт замер, других программ с WebKit не открывайте.
own="$pid $(web | while read -r p; do echo "$before" | grep -qx "$p" || echo "$p"; done)"

for try in 1 2 3 4 5 6; do
  start=$(sum ticks)
  sleep 5
  # Сотые доли секунды за 5 секунд: разделить на 5 — проценты одного ядра.
  tenths=$((($(sum ticks) - start) * 2))
  [ "$tenths" -gt $((cpu * 10)) ] || break
done
used=$(($(sum kilobytes) / 1024))
[ "$used" -gt 0 ] || { echo "память не измерить"; exit 2; }
echo "окно в покое: память $used МБ из $memory, процессор $((tenths / 10)).$((tenths % 10))% из $cpu%"
[ "$used" -le "$memory" ] && [ "$tenths" -le $((cpu * 10)) ]
