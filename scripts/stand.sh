#!/bin/sh
# Учебный проект для проверки bdvr: git, beads и эпик из трёх независимых задач.
# Запуск: sh scripts/stand.sh [папка]. Печатает две строки: папку и ID эпика.
# После работы: sh scripts/stand.sh --stop <папка> — остановить сервер базы. Папка остаётся.
# Настоящий запуск сессий в нём требует, чтобы человек один раз открыл папку в claude
# и подтвердил доверие: без этого Claude Code фоновые сессии не начинает.
set -eu
# В сессии задачи переменная указывает на настоящую базу: стенду нужна своя.
unset BEADS_DIR
# Первая строка README стенда: по ней --stop узнаёт свою папку.
TITLE='# Стенд bdvr'
# Что скрипт создал и что убирать при ошибке: папка (или временная, если её не назвали), файлы вывода bd.
made= dir= out= err=
# Сервер в $dir — от этого запуска: чужой при отказе не останавливаем.
ours=
# Ошибка: сервер базы стенда останавливается, созданная скриптом папка уходит. Папку, названную человеком, оставляем.
tidy() {
    [ -z "$out" ] || rm -f -- "$out"
    [ -z "$err" ] || rm -f -- "$err"
    [ "$1" -eq 0 ] && return 0
    if [ -n "$ours" ] && [ -d "$dir/.beads" ] && ! (stop "$dir"); then
        echo "сервер базы в $dir не остановлен: папку не трогаю, остановите его через --stop" >&2
        return 0
    fi
    [ -z "$made" ] || rm -rf -- "$made"
}
trap 'code=$?; tidy "$code"; exit "$code"' EXIT

usage() {
    echo "Использование: sh scripts/stand.sh [папка] | --stop <папка>"
    echo "Делает в папке учебный проект bdvr и печатает две строки: папку и ID эпика."
    echo "Без папки стенд идёт во временную. Папка должна быть пустой или не существовать и не лежать внутри другого репозитория git."
}
fail() { echo "$*" >&2; exit 2; }

# Рабочая папка процесса: в Linux — из /proc, в macOS её называет только lsof.
folder_of() {
    readlink "/proc/$1/cwd" 2>/dev/null ||
        PATH="$PATH:/usr/sbin" LC_ALL='' LC_CTYPE=en_US.UTF-8 lsof -a -p "$1" -d cwd -Fn 2>/dev/null | sed -n 's/^n//p'
}

# Сам сервер не остановится: если папку стенда удалить, сторож простоя bd выходит, а сервер работает
# без срока [проба 23.12.2026]. Так на машине накопилось 35 серверов.
stop() {
    dir=$(cd "$1" 2>/dev/null && pwd -P) || fail "нет папки $1"
    [ "$(head -n 1 "$dir/README.md" 2>/dev/null)" = "$TITLE" ] && [ -d "$dir/.beads" ] ||
        fail "$dir не похожа на стенд bdvr: не трогаю"
    # После перезагрузки номер из файла мог достаться серверу другого проекта, а `bd dolt stop` верит
    # номеру и останавливает и его [проба 23.12.2026].
    pid=$(cat "$dir/.beads/dolt-server.pid" 2>/dev/null) || pid=
    case "${pid:+$(folder_of "$pid")}" in
        "$dir"/*) ;;
        *) echo "сервер базы стенда уже не работает"; return ;;
    esac
    said=$(cd "$dir" && bd dolt stop 2>&1) || case $said in
        *"not running"*) ;;
        *) fail "сервер базы стенда не остановлен: $said" ;;
    esac
    echo "сервер базы стенда остановлен"
}

# Аргумент-флаг не может быть папкой: без проверки `--help` создал бы репозиторий в рабочей копии.
case "${1:-}" in
    -h | --help) usage; exit 0 ;;
    --stop) [ $# -eq 2 ] || { usage >&2; fail "нужна папка стенда"; }; stop "$2"; exit 0 ;;
    -*) usage >&2; fail "неизвестный аргумент: $1" ;;
esac
[ $# -le 1 ] || { usage >&2; fail "нужна одна папка или ничего"; }

# Всё, что может отказать, проверяется до первой записи на диск.
skills=$(cd "$(dirname "$0")/../skills" && pwd)
if [ $# -eq 1 ]; then dir=$1; else made=$(mktemp -d); dir=$made/bdvr-stand; fi
# После `cd` в стенд уборка должна найти ту же папку.
case $dir in /* | '') ;; *) here=$(pwd -P); dir=$here/$dir; [ -z "$made" ] || made=$here/$made ;; esac
if [ -e "$dir" ]; then
    [ -d "$dir" ] || fail "$dir уже есть и это не папка"
    [ -z "$(ls -A "$dir")" ] || fail "в $dir уже есть файлы: стенд нужен в пустой папке"
else
    made=${made:-$dir}
fi
# Ближайшая существующая папка выше: по ней видно, не лежит ли стенд внутри чужого репозитория.
probe=$dir
while [ ! -d "$probe" ]; do probe=$(dirname "$probe"); done
top=$(git -C "$probe" rev-parse --show-toplevel 2>/dev/null) || top=
[ -z "$top" ] || fail "$dir лежит внутри репозитория git $top: возьмите другую папку"
mkdir -p "$dir" || fail "не удалось создать папку $dir"
out=$(mktemp) err=$(mktemp)
cd "$dir" || fail "не удалось войти в папку $dir"

git init -q -b main
printf '%s\n\nТри файла, в каждом одна строка.\n' "$TITLE" > README.md
for f in a b c; do echo one > "$f.txt"; done
mkdir -p .bdvr && printf '#!/bin/sh\necho ok\n' > .bdvr/check && chmod +x .bdvr/check
# Без закоммиченных скиллов очередь не начинает; эти же файлы вшиты в программу.
mkdir .claude && cp -R "$skills" .claude/skills
git add -A && git commit -qm "стенд"
# Последняя непустая строка ошибки bd: её и печатаем.
bd_failed() {
    echo "$(cat "$err" "$out" | awk 'NF' | tail -n 1)" >&2
    exit 1
}
# bd create после bd init может не найти базу, которую сервер ещё заводит: повторяем до 10 с, ответ — в $out.
create() {
    deadline=$(($(date +%s) + 10))
    until bd create "$@" --json >"$out" 2>"$err"; do
        [ "$(date +%s)" -lt "$deadline" ] || bd_failed
        sleep 0.2
    done
}
ours=1
bd init --prefix live >"$out" 2>"$err" || bd_failed
git add -A && git commit -qm "bd init" > /dev/null 2>&1 || true
id() { python3 -I -c 'import json,sys; o=json.load(sys.stdin); print((o[0] if isinstance(o,list) else o)["id"])'; }
create "Числа в файлах" -t epic
epic=$(id < "$out")
for f in a b c; do
    create "Добавить строку two в $f.txt" -t task -p 2 --parent "$epic" -l complexity:simple --description "## What to build
Append the line \`two\` to the end of \`$f.txt\`.

## Acceptance criteria
- [ ] \`tail -n 1 $f.txt\` prints \`two\`

## Where to look
- Start with: \`$f.txt\` in the project root. Nothing else changes."
done
echo "$dir"
echo "$epic"
