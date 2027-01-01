#!/bin/sh
# Какие тесты касаются изменённых файлов: пути — со стандартного ввода, по одному в строке.
# Печатает параметры cargo test, `all` — нужны все, `none` — ни одного (только тексты).
# Модуль проверяют те части tests/, что называют его сами; чего они не заметят, найдёт полный
# прогон в конце эпика. Тексты (`words`) и закрытые модули зовут почти все, поэтому у них — только свои
# тесты и части, что задача изменила сама. Настоящую программу проверяют две части: cli — тесты с очередью, они
# долгие, и cli_short — команды без очереди.
# Со словом `native` — части нового окна: параметры `cargo test -p bdvr-native`.
cd "$(dirname "$0")/.." || exit 1
parts=""
seen=""
add() {
  case " $parts " in
  *" $1 "*) ;;
  *) parts="$parts $1" ;;
  esac
}
both() {
  add --test=cli
  add --test=cli_short
}
all() {
  echo all
  exit
}
# Имя файла теста уходит в команду `make`: с пробелом или знаками оболочки части по нему не называют.
plain() {
  case "$1" in
  tests/*[!A-Za-z0-9_./-]* | native/tests/*[!A-Za-z0-9_./-]*) all ;;
  esac
}
# В `src/lib.rs` только новые строки `mod`: они никого, кроме самих модулей, не касаются, а те названы
# своими файлами.
only_new_mods() {
  [ -n "$BDV_INTO" ] || return 1
  diff=$(git diff --no-ext-diff --no-textconv -U0 "$BDV_INTO" HEAD -- src/lib.rs | sed -n '/^@@/,$p' | grep -v '^@@')
  [ -n "$diff" ] && ! printf '%s\n' "$diff" | grep -qvE '^\+(pub )?mod [a-z_0-9]+;$'
}
# Какие из файлов $3… называют модуль $2 крейта $1. По операторам, а не по строкам: `use bdvr::{a, b}`
# может занимать несколько.
naming() {
  crate=$1 mod=$2
  shift 2
  awk -v c="$crate" -v n="$mod" 'BEGIN { RS = ";" }
    $0 ~ c "::([{]([^;]*[^a-z_0-9])?)?" n "([^a-z_0-9]|$)" { print FILENAME }' "$@"
}
# Имя модуля по пути внутри src: файл из папки модуля — тот же модуль, `words/spend.rs` — это `words`.
module() {
  name=${1%%/*}
  name=${name%.rs}
}

if [ "$1" = native ]; then
  while IFS= read -r file || [ -n "$file" ]; do
    [ -n "$file" ] || continue
    seen=1
    plain "$file"
    case "$file" in
    # Общее для экранов.
    native/src/lib.rs | native/src/main.rs | native/src/app.rs | native/src/app/* | native/src/state.rs | \
      native/src/state/* | native/src/parts/* | native/src/theme.rs | native/src/words.rs | native/src/keys/*) all ;;
    native/src/*)
      [ -e "$file" ] || all
      module "${file#native/src/}"
      own=$(
        ls "native/tests/$name.rs" "native/tests/${name}_"*.rs 2>/dev/null
        naming bdvr_native "$name" native/tests/*.rs
        naming common "$name" native/tests/*.rs
      )
      [ -n "$own" ] || all
      add --lib
      for t in $own; do add "--test=$(basename "$t" .rs)"; done ;;
    native/tests/*/*) all ;;
    native/tests/*.rs)
      [ -e "$file" ] || all
      add "--test=$(basename "$file" .rs)" ;;
    native/examples/* | native/icon/*) ;;
    src/lib.rs) only_new_mods || all ;;
    # Окно стоит на библиотеке, а не на программе.
    src/main.rs | src/ui.rs | src/app/* | src/*.md) ;;
    src/*.rs)
      [ -e "$file" ] || all
      module "${file#src/}"
      for t in $(naming bdvr "$name" native/tests/*.rs); do add "--test=$(basename "$t" .rs)"; done ;;
    docs/* | README.md | CLAUDE.md | AGENTS.md | skills/* | .claude/skills/* | tests/*) ;;
    scripts/stand.sh | scripts/native-look.sh | scripts/window-cost.sh | scripts/window-look.sh) ;;
    window/src/*) all ;;
    window/*) ;;
    *) all ;;
    esac
  done
  [ -n "$seen" ] || all
  echo "${parts:-none}" | sed 's/^ //'
  exit
fi

while IFS= read -r file || [ -n "$file" ]; do
  [ -n "$file" ] || continue
  seen=1
  plain "$file"
  case "$file" in
  src/lib.rs)
    only_new_mods || all
    add --lib ;;
  # Программа. Раньше src/*.rs: там имя файла — это модуль ядра.
  src/app/queue.rs) add --bins; add --test=cli ;;
  src/app/commands.rs) add --bins; add --test=cli_short ;;
  src/main.rs | src/ui.rs | src/app/*) add --bins; both ;;
  src/*.rs)
    module "${file#src/}"
    # Модуля больше нет — кого это касается, по имени не узнать.
    [ -e "$file" ] || all
    add --lib
    if [ "$name" = words ] || grep -qx "mod $name;" src/lib.rs; then
      [ ! -e "tests/$name.rs" ] || add "--test=$name"
      continue
    fi
    own=$(naming bdvr "$name" tests/*.rs)
    for t in $own; do add "--test=$(basename "$t" .rs)"; done
    # Кого ещё касается модуль из этих двух списков, по именам в tests/ не узнать.
    case "$name" in
    driver | engine | finish | ending | work | claude | remote) add --test=cli ;;
    config | settings | prefs | accept | check | group | merge | split | flow | release) add --test=cli_short ;;
    *) [ -n "$own" ] || both ;;
    esac ;;
  src/*.md | skills/*) add --lib; add --test=setup; add --test=cli ;;
  tests/common/*) both ;;
  tests/*/*) echo all; exit ;;
  tests/*.rs)
    [ -e "$file" ] || { echo all; exit; }
    add "--test=$(basename "$file" .rs)" ;;
  scripts/stand.sh) add --test=stand ;;
  # Окна проверяют make native и make window: .bdvr/check зовёт их сам.
  native/* | desk/* | scripts/native-look.sh | window/* | scripts/window-cost.sh | scripts/window-look.sh) ;;
  # Ссылки между документами и длина обзора: одна дешёвая часть.
  docs/* | README.md | CLAUDE.md) add --test=docs ;;
  AGENTS.md | .claude/skills/*) ;;
  # Cargo, Makefile, скрипты проверок и всё незнакомое.
  *) echo all; exit ;;
  esac
done
[ -n "$seen" ] || { echo all; exit; }
echo "${parts:-none}" | sed 's/^ //'
