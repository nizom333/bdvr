#!/bin/sh
# Сходство окна с макетом: страница на данных макета снимается в Chrome и сравнивается с образцом.
#   sh scripts/window-look.sh [Экран…] [--dark] [--width 1185]
# Без имени — все экраны из window/ui/demo/shop.ts. Итог — target/look/<Экран>.png.
# Образцы лежат в docs/private основной папки: в git их нет, в рабочих копиях тоже.
cd "$(dirname "$0")/.." || exit 1
CHROME=${CHROME:-/Applications/Google Chrome.app/Contents/MacOS/Google Chrome}
SHOTS=${SHOTS:-$(dirname "$(git rev-parse --path-format=absolute --git-common-dir)")/docs/private/window/shots}
[ -x "$CHROME" ] || { echo "нет Chrome: $CHROME"; exit 2; }
[ -d "$SHOTS" ] || { echo "нет папки образцов: $SHOTS"; exit 2; }
[ -d window/node_modules ] || { echo "нет window/node_modules: один раз с интернетом выполните npm --prefix window ci --ignore-scripts"; exit 2; }
CHROME=$CHROME SHOTS=$SHOTS exec node window/look.mjs "$@"
