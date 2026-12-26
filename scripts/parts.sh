#!/bin/sh
# Какие тесты касаются изменённых файлов: пути — со стандартного ввода, по одному в строке.
# Печатает параметры cargo test, `all` — нужны все, `none` — ни одного (только тексты).
# Модуль проверяют те части tests/, что называют его сами; чего они не заметят, найдёт полный
# прогон в конце эпика. Настоящую программу проверяют две части: cli — тесты с очередью, они
# долгие, и cli_short — команды без очереди.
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
while IFS= read -r file || [ -n "$file" ]; do
  [ -n "$file" ] || continue
  seen=1
  case "$file" in
  # Новые строки `mod` никого, кроме самих модулей, не касаются, а те названы своими файлами.
  src/lib.rs)
    diff=
    [ -z "$BDV_INTO" ] ||
      diff=$(git diff --no-ext-diff --no-textconv -U0 "$BDV_INTO" HEAD -- src/lib.rs | sed -n '/^@@/,$p' | grep -v '^@@')
    [ -n "$diff" ] || { echo all; exit; }
    ! printf '%s\n' "$diff" | grep -qvE '^\+(pub )?mod [a-z_0-9]+;$' || { echo all; exit; }
    add --lib ;;
  # Программа. Раньше src/*.rs: там имя файла — это модуль ядра.
  src/app/queue.rs) add --bins; add --test=cli ;;
  src/app/commands.rs) add --bins; add --test=cli_short ;;
  src/main.rs | src/ui.rs | src/app/*) add --bins; both ;;
  src/*.rs)
    # Файл из папки модуля — тот же модуль: `src/words/spend.rs` — это `words`.
    name=${file#src/}
    name=${name%%/*}
    name=${name%.rs}
    # Модуля больше нет — кого это касается, по имени не узнать.
    [ -e "$file" ] || { echo all; exit; }
    add --lib
    names=$name
    # Закрытый модуль tests/ назвать не может: его проверяют через тех, кто им пользуется.
    if grep -qx "mod $name;" src/lib.rs; then
      users=$(awk -v n="$name" 'BEGIN { RS = ";" }
        $0 ~ "crate::([{]([^;]*[^a-z_0-9])?)?" n "([^a-z_0-9]|$)" { print FILENAME }' src/*.rs src/*/*.rs 2>/dev/null |
        sed 's|^src/||; s|/.*||; s|\.rs$||' | sort -u)
      names=${users:-$name}
    fi
    for name in $names; do
      # По операторам, а не по строкам: `use bdvr::{a, b}` может занимать несколько.
      own=$(awk -v n="$name" 'BEGIN { RS = ";" }
        $0 ~ "bdvr::([{]([^;]*[^a-z_0-9])?)?" n "([^a-z_0-9]|$)" { print FILENAME }' tests/*.rs)
      for t in $own; do add "--test=$(basename "$t" .rs)"; done
      # Кого ещё касается модуль из этих двух списков, по именам в tests/ не узнать.
      case "$name" in
      driver | engine | finish | ending | work | claude | remote) add --test=cli ;;
      config | settings | prefs | accept | check | group | merge | split | flow | release) add --test=cli_short ;;
      *) [ -n "$own" ] || both ;;
      esac
    done ;;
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
