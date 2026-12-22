#!/bin/sh
# Учебный проект для проверки bdvr: git, beads и эпик из трёх независимых задач.
# Запуск: sh scripts/stand.sh [папка]. Печатает две строки: папку и ID эпика.
# Настоящий запуск сессий в нём требует, чтобы человек один раз открыл папку в claude
# и подтвердил доверие: без этого Claude Code фоновые сессии не начинает.
set -eu
# В сессии задачи переменная указывает на настоящую базу: стенду нужна своя.
unset BEADS_DIR

dir=${1:-$(mktemp -d)/bdvr-stand}
[ -e "$dir/.beads" ] && { echo "в $dir уже есть стенд" >&2; exit 2; }
mkdir -p "$dir" && cd "$dir"

git init -q -b main
printf '# Стенд bdvr\n\nТри файла, в каждом одна строка.\n' > README.md
for f in a b c; do echo one > "$f.txt"; done
mkdir -p .bdv && printf '#!/bin/sh\necho ok\n' > .bdv/check && chmod +x .bdv/check
git add -A && git commit -qm "стенд"
bd init --prefix live > /dev/null 2>&1
git add -A && git commit -qm "bd init" > /dev/null 2>&1 || true

id() { python3 -I -c 'import json,sys; o=json.load(sys.stdin); print((o[0] if isinstance(o,list) else o)["id"])'; }
epic=$(bd create "Числа в файлах" -t epic --json 2>/dev/null | id)
for f in a b c; do
    bd create "Добавить строку two в $f.txt" -t task -p 2 --parent "$epic" -l complexity:simple --json --description "## What to build
Append the line \`two\` to the end of \`$f.txt\`.

## Acceptance criteria
- [ ] \`tail -n 1 $f.txt\` prints \`two\`

## Where to look
- Start with: \`$f.txt\` in the project root. Nothing else changes." > /dev/null 2>&1
done
echo "$dir"
echo "$epic"
