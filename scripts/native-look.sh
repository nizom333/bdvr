#!/bin/sh
# Сходство окна на GPUI с макетом: рисует экраны на данных макета без окна на экране и сравнивает с образцами.
#   sh scripts/native-look.sh [Экран…] [--dark] [--width 1185] [--height 700]
# Без имени — все экраны из native/demo. Итог — target/native-look/<Экран>.png: образец, наше, разница.
# Образцы лежат в docs/private основной папки: в git их нет, в рабочих копиях тоже.
cd "$(dirname "$0")/.." || exit 1
SHOTS=${SHOTS:-$(dirname "$(git rev-parse --path-format=absolute --git-common-dir)")/docs/private/window/shots}
[ -d "$SHOTS" ] || { echo "нет папки образцов: $SHOTS"; exit 2; }
SHOTS=$SHOTS exec cargo run -q --offline -p bdvr-native --example look -- "$@"
