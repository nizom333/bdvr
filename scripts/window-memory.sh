#!/bin/sh
# Сколько памяти занимает окно вместе с процессами встроенного браузера: сам он виден в системе
# отдельными процессами. Открывает окно, ждёт, меряет и закрывает. Больше предела — код 1.
# Предел 200 МБ: пустое окно 25.12.2026 заняло 81 МБ, остальное — запас на экраны и терминал.
limit=${LIMIT:-200}
wait=${WAIT:-6}
bin=${1:-target/debug/bdvr-window}
[ -x "$bin" ] || { echo "нет $bin: сначала make window"; exit 2; }
web() { pgrep -f 'com.apple.WebKit.(GPU|WebContent|Networking)' | sort; }
before=$(web)
"$bin" &
pid=$!
trap 'kill $pid 2>/dev/null' EXIT INT TERM
sleep "$wait"
kill -0 $pid 2>/dev/null || { echo "окно закрылось само"; exit 1; }
# Новые процессы браузера считаем своими: пока идёт замер, других программ с WebKit не открывайте.
own=$(web | while read -r p; do echo "$before" | grep -qx "$p" || echo "$p"; done)
total=0
for p in $pid $own; do
  kb=$(footprint "$p" 2>/dev/null | awk 'tolower($0) ~ /footprint:/ { for (i = 1; i < NF; i++) if ($(i+1) ~ /^(KB|MB|GB)$/) { m = $(i+1) == "GB" ? 1048576 : $(i+1) == "MB" ? 1024 : 1; print int($i * m); exit } }')
  total=$((total + ${kb:-0}))
done
[ "$total" -gt 0 ] || { echo "память не измерить"; exit 2; }
echo "память окна: $((total / 1024)) МБ, предел $limit МБ"
[ $((total / 1024)) -le "$limit" ]
