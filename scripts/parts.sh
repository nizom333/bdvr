#!/bin/sh
# Какие тесты касаются изменённых файлов: пути — со стандартного ввода, по одному в строке.
# Печатает параметры cargo test, `all` — нужны все, `none` — ни одного (только тексты).
# Модуль проверяют те части tests/, что называют его сами; чего они не заметят, найдёт полный
# прогон в конце эпика.
cd "$(dirname "$0")/.." || exit 1
parts=""
seen=""
add() {
  case " $parts " in
  *" $1 "*) ;;
  *) parts="$parts $1" ;;
  esac
}
while IFS= read -r file || [ -n "$file" ]; do
  [ -n "$file" ] || continue
  seen=1
  case "$file" in
  src/lib.rs) echo all; exit ;;
  # Программа. Раньше src/*.rs: там имя файла — это модуль ядра.
  src/main.rs | src/ui.rs | src/app/*) add --bins; add --test=cli ;;
  src/*.rs)
    name=$(basename "$file" .rs)
    # Модуля больше нет — кого это касается, по имени не узнать.
    [ -e "$file" ] || { echo all; exit; }
    add --lib
    own=$(grep -lwE "bdvr::$name" tests/*.rs)
    [ -n "$own" ] || own=tests/cli.rs
    for t in $own; do add "--test=$(basename "$t" .rs)"; done ;;
  src/*.md | skills/*) add --lib; add --test=setup; add --test=cli ;;
  tests/*.rs)
    [ -e "$file" ] || { echo all; exit; }
    add "--test=$(basename "$file" .rs)" ;;
  scripts/stand.sh) add --test=stand ;;
  docs/* | README.md | CLAUDE.md | AGENTS.md | .claude/skills/*) ;;
  # Cargo, Makefile, скрипты проверок и всё незнакомое.
  *) echo all; exit ;;
  esac
done
[ -n "$seen" ] || { echo all; exit; }
echo "${parts:-none}" | sed 's/^ //'
