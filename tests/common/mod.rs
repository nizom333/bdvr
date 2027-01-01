//! Стенд частей cli: настоящая программа против поддельных bd и claude.

// Каждая часть берёт из стенда своё.
#![allow(dead_code)]

use std::cell::OnceCell;
use std::fs::{self, File};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::os::unix::fs::{PermissionsExt, symlink};
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::sync::LazyLock;
use std::thread;
use std::time::{Duration, Instant};

use bdvr::store::{Id, New, Store};

/// Срок ловит зависание, а не медленную машину: без нагрузки ждут секунды, а при нагрузке 273 на 8 ядрах
/// не хватило двух минут [bdvr-koz.6, 24.12.2026].
pub const HANG: Duration = Duration::from_secs(600);

/// Папка теста со своим домом, проектом и программами bd и claude в PATH.
pub struct Stand {
    pub root: PathBuf,
}

/// Общая для всех рабочих копий машины папка: не в target (у каждой копии свой) и не в TMPDIR (у сессий бывает разный).
pub fn shared() -> PathBuf {
    let dir = PathBuf::from(std::env::var_os("HOME").unwrap()).join(".cache/bdvr-tests");
    fs::create_dir_all(&dir).unwrap();
    dir
}

/// Подделка, записанная один раз на машину; стенды ссылаются на неё. Каждый новый исполняемый файл при первом запуске
/// проверяет macOS: 227 мс против 13 мс на повторном [замер 23.12.2026].
pub fn script(name: &str, body: &str) -> PathBuf {
    let mut h = DefaultHasher::new();
    body.hash(&mut h);
    let path = shared().join(format!("{name}-{:016x}", h.finish()));
    // Подделку портит запись через ссылку из стенда, и сразу всем рабочим копиям: так 24.12.2026 дважды упал полный
    // прогон эпика. Поэтому испорченная заменяется, а своя закрыта от записи.
    if fs::read(&path).ok().as_deref() != Some(body.as_bytes()) {
        // Готовый файл появляется под своим именем целиком: соседний прогон не увидит его недописанным.
        let tmp = path.with_extension(format!("{}-{:?}", std::process::id(), thread::current().id()));
        fs::write(&tmp, body).unwrap();
        fs::set_permissions(&tmp, fs::Permissions::from_mode(0o555)).unwrap();
        fs::rename(&tmp, &path).unwrap();
    }
    path
}

/// Папка самого git. `/usr/bin/git` в macOS — обёртка Xcode: с ней вызов вдвое дольше, 16 мс против 8, а тест очереди
/// зовёт git до пятисот раз [замер 24.12.2026].
fn git_home() -> &'static Path {
    static HOME: LazyLock<PathBuf> = LazyLock::new(|| {
        let out = Command::new("/usr/bin/git").arg("--exec-path").output();
        let said = out.map(|o| String::from_utf8_lossy(&o.stdout).trim_end().to_owned()).unwrap_or_default();
        if said.is_empty() { "/usr/bin".into() } else { said.into() }
    });
    &HOME
}

/// bd отдаёт tasks.json, закрывает задачи и запоминает, что в него писали. claude --bg коммитит файл в рабочей копии
/// задачи, чей ID — последнее слово команды, говорит READY и пишет свои аргументы в calls; сессий в списке нет: они
/// заканчивают сразу.
pub const BD: &str = r#"#!/bin/sh
# Прогона тестов уже нет — кончается и очередь, которая зовёт bd: упавший по сроку тест и убитый прогон своих очередей
# не останавливают.
[ -z "$STAND_OWNER" ] || kill -0 "$STAND_OWNER" 2>/dev/null || kill "$PPID"
# Один отказ на команде, которая начинается со слов из файла refuse.
[ -e "$STAND/refuse" ] && case "$*" in "$(cat "$STAND/refuse")"*) rm "$STAND/refuse"; echo 'database is locked' >&2; exit 1;; esac
case "$1" in create) echo "$*" >> "$STAND/written"
  # Часть из bdvr split видна следующему чтению с меткой и связью: по ним её узнаёт повтор.
  case "$*" in *part:*) label=$(echo "$*" | grep -o 'part:[a-z0-9:-]*' | head -1); id=shop-p${label##*:}
    on=$(echo "$*" | grep -o -- '--deps=[a-z0-9-]*' | head -1); on=${on#--deps=}
    sed -i.bak '$ s/]$/,{"id":"'$id'","status":"open","title":"x","labels":["'$label'"],"dependencies":[{"issue_id":"'$id'","depends_on_id":"'$on'","type":"blocks"}]}]/' "$STAND/tasks.json"; echo $id; exit;; esac
  # Мелкое замечание ревью следующее чтение видит с отметкой: по ней его узнаёт повтор.
  case "$*" in *"Отметка замечания"*) mark=$(echo "$*" | grep -o 'Отметка замечания: [0-9a-f]*\.' | head -1)
    sed -i.bak '$ s/]$/,{"id":"shop-8","status":"open","title":"x","description":"'"$mark"'"}]/' "$STAND/tasks.json"; echo shop-8; exit;; esac
  case "$*" in *--parent=*) sed -i.bak 's/]$/,{"acceptance_criteria":"x","id":"shop-7","status":"open","title":"x","labels":["complexity:simple"],"parent":"shop-5"}]/' "$STAND/tasks.json"; echo shop-7; exit;; *--labels=*) g=$(echo "$*" | grep -o 'group:[a-z0-9-]*' | head -1); sed -i.bak 's/]$/,{"acceptance_criteria":"x","id":"shop-7","status":"open","title":"x","labels":["complexity:simple","'"${g:-group:rel}"'"]}]/' "$STAND/tasks.json"; echo shop-7; exit;; esac
  echo shop-9; exit;; label|comments|defer|update) echo "$*" >> "$STAND/written"
  # Отвеченного вопроса больше нет: убери его сам тест, очередь успела бы счесть это ответом раньше `answer`.
  case "$*" in "comments add "*" ANSWER: "*) rm -f "$STAND/asked";; esac
  # Статус и метки из update и defer видны следующему чтению.
  now=; [ "$1" = defer ] && now=deferred
  [ "$1" = update ] && { id=$2; was=; for a; do case "$was" in
    --status) now=$a;;
    --add-label) sed -i.bak "/\"id\":\"$id\"/s/\"labels\":\[/&\"$a\",/" "$STAND/tasks.json";;
    --remove-label) sed -i.bak "/\"id\":\"$id\"/s/\"$a\",//" "$STAND/tasks.json";;
    # Записка — без знаков, которые нужны JSON и sed; вторая встаёт перед первой: поле в задаче одно.
    --append-notes) a=$(printf %s "$a" | tr '\n/&"\\' '     ')
      grep -q "\"id\":\"$id\".*\"notes\":\"" "$STAND/tasks.json" && at='"notes":"' new='"notes":"'"$a " || at='"title"' new="\"notes\":\"$a\",\"title\""
      sed -i.bak "/\"id\":\"$id\"/s/$at/$new/" "$STAND/tasks.json";; esac; was=$a; done; }
  [ -n "$now" ] && sed -i.bak "s/\"id\":\"$2\",\"status\":\"[a-z]*\"/\"id\":\"$2\",\"status\":\"$now\"/" "$STAND/tasks.json"
  [ "$1" = label ] && case "$2" in remove) for e in ",\"$4\"" "\"$4\"," "\"$4\""; do sed -i.bak "/\"id\":\"$3\"/s/$e//" "$STAND/tasks.json"; done;; *) sed -i.bak "/\"id\":\"$3\"/s/\"labels\":\[/&\"$4\",/" "$STAND/tasks.json";; esac; exit 0;;
close) [ -e "$STAND/busy" ] && { rm "$STAND/busy"; echo 'database is locked' >&2; exit 1; }
  [ -e "$STAND/hang" ] && { rm "$STAND/hang"; touch "$STAND/closing"; while kill -0 $PPID 2>/dev/null; do sleep 0.2; done; exit 1; }
  sed -i.bak "s/\"$2\",\"status\":\"open\"/\"$2\",\"status\":\"closed\"/" "$STAND/tasks.json"
  # С последней задачей bd закрывает и её эпик.
  case "$2" in shop-6|shop-7) sed -i.bak 's/"shop-5","status":"open"/"shop-5","status":"closed"/' "$STAND/tasks.json";; esac; exit;;
dep|duplicate) [ "$1" = duplicate ] && [ -e "$STAND/broke" ] && { rm "$STAND/broke"; echo 'database is locked' >&2; exit 1; }
  echo "$*" >> "$STAND/written"
  [ "$1" = duplicate ] && sed -i.bak "s/\"$2\",\"status\":\"[a-z]*\"/\"$2\",\"status\":\"closed\"/" "$STAND/tasks.json"
  exit 0;;
reopen) echo "$*" >> "$STAND/written"; sed -i.bak "s/\"$2\",\"status\":\"closed\"/\"$2\",\"status\":\"open\"/" "$STAND/tasks.json"; exit;;
rename) echo "$*" >> "$STAND/written"; exit;; esac
[ "$2" = config ] && { echo shop; exit; }
# Перенос из beads: выгрузка и два запроса к базе. Второе чтение видит `export.later`, если он есть.
[ "$2" = export ] && { f="$STAND/export.jsonl"; [ -e "$STAND/exported" ] && [ -e "$STAND/export.later" ] && f="$STAND/export.later"; touch "$STAND/exported"; cat "$f"; exit; }
[ "$2" = sql ] && { case "$4" in *events*) cat "$STAND/events.json" 2>/dev/null || echo '[]';; *comments*) cat "$STAND/comments.json";; *) cat "$STAND/ids.json";; esac; exit; }
# Непустой `asked` — готовые комментарии вместо обычного вопроса.
[ "$2" = comments ] && { [ -s "$STAND/asked" ] && cat "$STAND/asked" && exit; [ -e "$STAND/asked" ] && echo '[{"text":"QUESTION: какой цвет?"}]' || echo '[]'; exit; }
[ "$2" = dolt ] && { echo "$*" >> "$STAND/written"; rm "$STAND/down"; exit; }
# Сервер базы Dolt останавливается после первого чтения из-за файла dolt-stops.
[ -e "$STAND/down" ] && { echo 'Warning: slow' >&2; echo 'Error: failed to open database: dolt circuit breaker is open: server appears down' >&2; exit 1; }
[ -e "$STAND/dolt-stops" ] && { mv "$STAND/dolt-stops" "$STAND/down"; cat "$STAND/tasks.json"; exit; }
[ "$2" = show ] && { grep -q "\"id\":\"$3\"" "$STAND/tasks.json"; exit; }
[ -e "$STAND/forgetful" ] && { echo '[]'; exit; }
cat "$STAND/tasks.json"
"#;

pub const DF: &str = r#"#!/bin/sh
echo "Filesystem 1024-blocks Used Available Capacity Mounted on"
echo "disk 100 1 $(cat "$STAND/free" 2>/dev/null || echo 999999999) 1% /"
"#;

/// Без подделки очередь читает настоящую нагрузку машины и на занятой не начинает сессию, а тест ждёт до своего
/// срока [опыт 23.12.2026: 121 с против 31 с].
pub const SYSCTL: &str = r#"#!/bin/sh
: > "$STAND/load-asked"
printf '{ 1.00 1.00 1.00 }\n1\n'
"#;

/// Питание из `power`; без файла — от розетки.
const PMSET: &str = r#"#!/bin/sh
cat "$STAND/power" 2>/dev/null || echo "Now drawing from 'AC Power'"
"#;

/// Настоящих уведомлений в тестах нет: каждый аргумент — строкой в called.
pub const OSASCRIPT: &str = r#"#!/bin/sh
printf '%s\n' "$@" >> "$STAND/called"
[ -e "$STAND/stuck" ] && exec sleep 30
exit 0
"#;

/// Команда человека из `queue.call_command`: пишет, с чем её позвали, и болтает лишнее.
pub const TELL: &str = r#"#!/bin/sh
printf '%s\n' "$#" "$@" >> "$STAND/told"
echo tok-3f9a; echo tok-3f9a >&2
[ -e "$STAND/tell-mute" ] && exec sleep 30
[ -e "$STAND/tell-fails" ] && exit 3
exit 0
"#;

pub const CLAUDE: &str = r#"#!/bin/sh
account=$(basename "${CLAUDE_CONFIG_DIR:-main}")
# Какое своё хранилище задач нашла бы программа из этой папки: номер проекта лежит в git.
number() { [ ! -e "$STAND/numbers" ] || echo "$1 $(cat "$(git -C "$2" rev-parse --path-format=absolute --git-common-dir)/bdvr-project" 2>/dev/null)" >> "$STAND/numbers"; }
if [ "$1" = agents ]; then
  echo "$account" >> "$STAND/listed"
  # По разу на каждый вид непонятного ответа, дальше — настоящий список.
  for odd in null empty bare; do
    [ -e "$STAND/$odd" ] || continue
    rm "$STAND/$odd"; [ $odd = null ] && echo null; [ $odd = bare ] && echo '[null,{}]'; exit 0
  done
  # Настоящий claude называет сессии только своего аккаунта.
  [ -e "$STAND/apart" ] && [ "$(cat "$STAND/apart")" != "$account" ] && { echo '[]'; exit; }
  # Законченные сессии настоящий claude показывает только с --all.
  [ "$3" = --all ] && [ -e "$STAND/all.json" ] && { cat "$STAND/all.json"; exit; }
  cat "$STAND/agents.json"; exit
fi
if [ "$1" = rm ]; then
  printf '%s\n' "$*" >> "$STAND/removed"
  [ -e "$STAND/norm" ] && { echo "worktree has unpushed commits" >&2; exit 1; }
  exit 0
fi
if [ "$2" = /usage ]; then
  echo "$*" >> "$STAND/usage-args"
  [ -e "$STAND/usage-hangs" ] && { echo $$ >> "$STAND/usage-pid"; exec sleep 600; }
  cat "$STAND/usage-$account" 2>/dev/null || cat "$STAND/usage" 2>/dev/null || echo '{"result":"Current week (all models): 20% used · resets 11am (Asia/Tashkent)"}'
  exit
fi
# Замер старта: один запрос, с MCP-серверами он больше.
case "$*" in *--max-turns*)
  echo x >> "$STAND/measured"
  n=1000; case "$*" in *--mcp-config*) n=1500;; esac
  case "$*" in *--append-system-prompt*) ;; *) n=$((n-100));; esac
  case "$*" in *--tools=Bash,Read*) ;; *) n=$((n-150));; esac
  [ "$CLAUDE_CODE_DISABLE_CLAUDE_MDS" = 1 ] && n=$((n-200))
  echo "{\"is_error\":true,\"subtype\":\"error_max_turns\",\"total_cost_usd\":0.03,\"usage\":{\"input_tokens\":2,\"cache_creation_input_tokens\":$n}}"; exit 1;;
esac
case "$*" in *'"complexity":{"enum"'*)
  cat > "$STAND/sort-prompt"; printf '%s\n' "$@" > "$STAND/sort-args"
  [ -e "$STAND/during" ] && sh "$STAND/during"
  [ -e "$STAND/cut" ] && { rm "$STAND/cut"; exit 1; }
  cat "$STAND/sorted.json"; exit;;
*witnesses*)
  echo retro >> "$STAND/retroed"; cat > "$STAND/retro-prompt"; printf '%s\n' "$@" > "$STAND/retro-args"
  item() { echo "{\"title\":\"$1\",\"kind\":\"rule\",\"mechanical\":true,\"place\":\"$1.sh\",\"change\":\"$1 поправить\",\"witnesses\":[$2],\"strength\":\"strong\"}"; }
  echo "{\"structured_output\":{\"items\":[$(item Сеть '"shop-1"'),$(item Пустой '')]},\"total_cost_usd\":0.5,\"usage\":{\"input_tokens\":1000}}"; exit;;
*'"steps":{"type"'*)
  cat >> "$STAND/plan-prompts"; printf '%s\n' "$@" "--" >> "$STAND/plan-args"
  echo '{"structured_output":{"steps":["Таблица заказов","Запись заказа","Тест на пустой заказ"]},"total_cost_usd":0.02,"usage":{"input_tokens":1000}}'; exit;;
*hurts*)
  echo arch >> "$STAND/arched"; cat > "$STAND/arch-prompt"; printf '%s\n' "$@" > "$STAND/arch-args"
  item() { echo "{\"title\":\"$1\",\"hurts\":\"$1 мешает\",\"places\":[$2],\"gain\":\"$1 лучше\",\"strength\":\"$3\",\"why\":\"$1 меняют чаще\",\"sketch\":\"$1 -> один\",\"removal\":\"$1 расползётся\"}"; }
  echo "{\"structured_output\":{\"items\":[$(item Склад '"store.rs"' guess),$(item Корзина '"cart.rs:1","pay.rs"' strong),$(item Пустой '' strong)]},\"total_cost_usd\":0.5,\"usage\":{\"input_tokens\":1000}}"; exit;;
*spots*)
  echo tidy >> "$STAND/tidied"; cat > "$STAND/tidy-prompt"
  [ -e "$STAND/cut" ] && { rm "$STAND/cut"; kill -9 $PPID; exit 1; }
  echo '{"structured_output":{"tasks":[{"title":"Разделить total","spots":[0],"what":"Две работы","check":"Две функции"}],"rules":[]},"total_cost_usd":0.5,"usage":{"input_tokens":1000}}'; exit;;
*'isolated copy without beads'*)
  number bench .
  printf '%s\n' "$@" > "$STAND/bench-args"; pwd >> "$STAND/bench-dirs"
  # Настройки с переменными из .bdv/env приходят файлом.
  for a; do case "$a" in */bdvr-env/*) cat "$a" >> "$STAND/bench-args";; esac; done
  { git log --oneline --all; git remote; ls; echo "beads $BEADS_DIR"; } > "$STAND/bench-saw"
  told=$(printf '%s\n' "$@" | sed -n 's/.*@"\(.*\)".*/\1/p'); cat "$told" > "$STAND/bench-told"
  [ -e "$STAND/limit" ] && { echo '{"is_error":true,"subtype":"success","result":"You have hit your weekly limit"}'; exit 1; }
  n=$(wc -l < "$STAND/bench-dirs")
  # Каждый третий раз сессия говорит, что всё готово, а сама ничего не сделала.
  [ $((n % 3)) = 0 ] || { echo done > shop-1.txt; echo BENCH_KEY >> .bdv/env; git add -A; git -c user.name=t -c user.email=t@t commit -qm shop-1; }
  echo "{\"result\":\"READY\",\"num_turns\":7,\"total_cost_usd\":0.5,\"usage\":{\"input_tokens\":$((n * 1000))}}"; exit;;
*findings*)
  number review .
  cat >> "$STAND/looks"; pwd >> "$STAND/looks"; printf '%s\n' "$@" > "$STAND/look-args"
  # Отказ настоящего Claude Code на неверное имя модели [замер 22.12.2026, 2.1.355].
  case "$*" in *claude-opus-5-55*) echo '{"is_error":true,"subtype":"success","api_error_status":404,"result":"There is an issue with the selected model (claude-opus-5-55).","total_cost_usd":0}'; exit 1;; esac
  [ -e "$STAND/pricey" ] && { rm "$STAND/pricey"; echo '{"is_error":true,"subtype":"error_max_budget_usd","errors":["Reached maximum budget ($2)"],"total_cost_usd":2.01,"usage":{"input_tokens":1000}}'; exit 1; }
  found='{"place":"shop-2.txt:1","what":"--минус","example":"0","ours":true},{"place":"b:1","what":"давнее","example":"1","ours":false}'
  [ -e "$STAND/minor" ] && found='{"place":"shop-2.txt:1","what":"--опечатка","example":"0","ours":true,"kind":"defect","weight":"minor"}'
  [ -e "$STAND/looked" ] && found=; touch "$STAND/looked"
  echo "{\"structured_output\":{\"findings\":[$found],\"read\":[]},\"total_cost_usd\":1.25,\"usage\":{\"input_tokens\":1000,\"output_tokens\":1000}}"; exit;;
esac
# Проверка, принимает ли программа советника: без промпта она отвечает сразу.
if [ "$1 $2" = "-p --advisor" ]; then
  echo "$3" >> "$STAND/probes"
  [ "$3" = haiku ] && { echo 'Error: The model "haiku" cannot be used as an advisor.' >&2; exit 1; }
  [ -e "$STAND/old" ] && { echo "error: unknown option '--advisor'" >&2; exit 1; }
  echo "Error: Input must be provided" >&2; exit 1
fi
if [ "$1" = -p ]; then
  echo rate >> "$STAND/rates"
  risky=false; hard=hard; [ -e "$STAND/risky" ] && { risky=true; hard=medium; }
  [ -e "$STAND/calm" ] && hard=medium
  tasks=
  for id in $(grep -o '"id":"shop-[0-9]*"' | cut -d'"' -f4); do
    level=simple; [ "$id" = shop-2 ] && level=$hard
    tasks="$tasks${tasks:+,}{\"id\":\"$id\",\"level\":\"$level\",\"risky\":$risky}"
  done
  [ -e "$STAND/mute" ] && tasks=
  echo "{\"structured_output\":{\"tasks\":[$tasks]},\"total_cost_usd\":0.03}"; exit
fi
if [ "$1" = stop ]; then
  echo "$2" >> "$STAND/stops"
  # Как у настоящего: остановленной в списке нет. Иначе очередь ждала бы её свои 20 секунд.
  sed -i.bak "s/{\"id\":\"$2\"[^}]*}//;s/,,/,/;s/\[,/[/;s/,\]/]/" "$STAND/agents.json"
  [ -e "$STAND/security_reminder_hook.py" ] && echo '[]' > "$STAND/agents.json"
  # Из списка сессия уходит сразу, а её процесс живёт ещё немного.
  [ -e "$STAND/slow" ] && { echo '[]' > "$STAND/agents.json"; (sleep 0.5; kill "$(cat "$STAND/slow")") >/dev/null 2>&1 & }
  exit
fi
if [ "$2" = --resume ]; then
  if [ -e "$STAND/copy" ] || kill -0 "$(cat "$STAND/slow" 2>/dev/null)" 2>/dev/null; then
    rm -f "$STAND/copy"; echo "backgrounded · copy1"; exit
  fi
  rm -f "$STAND/slow"
fi
printf '%s\n' "$@" "--" >> "$STAND/calls"
env | cut -d= -f1 | sort > "$STAND/session-env"
# Настоящей сессии окружение запуска не достаётся: из своего до неё доходят только настройки.
want=; for a; do
  if [ "$want" ]; then if [ -f "$a" ]; then cat "$a"; ls -l "$a" | cut -c1-10 >&2; else echo "$a"; fi > "$STAND/session-settings" 2> "$STAND/settings-mode"; break; fi
  [ "$a" = --settings ] && want=1
done
[ -n "$ANTHROPIC_DEFAULT_HAIKU_MODEL$ANTHROPIC_DEFAULT_SONNET_MODEL" ] && echo "$*" >> "$STAND/swapped"
[ "$CLAUDE_CODE_DISABLE_AUTO_MEMORY" = 1 ] || echo "$*" >> "$STAND/swapped"
[ -e "$STAND/broken" ] && { echo "Workspace not trusted" >&2; exit 1; }
for last; do :; done
first=$(printf '%s\n' "$last" | head -1); id=${first##* }; sid=s$id
# Сменившей сессии вслед за командой говорят о прежней.
case "$last" in *"An earlier session worked on this task"*) sid=r$id;; esac
# Справка и куски живут, пока задача в работе: тесту остаётся копия.
printf '%s\n' "$last" | grep -oE '@"[^"]*/(briefs|excerpts)/[^"]*"' | while read -r told; do
  told=${told#@\"}; told=${told%\"}; cp "$told" "$STAND/handed-$(basename "$(dirname "$told")")-$sid"
done
ready='\nREADY'
if [ "$2" = --resume ]; then sid=$(basename "$3" -full); id=${sid#?}; fi
# Конец хода и READY знает только хук из настроек: в журнале их нет.
[ -e "$STAND/hooked" ] || [ -e "$STAND/wordless" ] && ready=' без слова'
if [ -e "$STAND/lazy" ]; then ready=; else
  # Агент снимает с задачи метки сложности и риска.
  sed -i.bak "/\"id\":\"$id\"/s/\"complexity:hard\",//;/\"id\":\"$id\"/s/\"risk:high\",//" "$STAND/tasks.json"
  # А пока он работает, человек снимает риск со всех остальных.
  [ -e "$STAND/calm" ] && sed -i.bak 's/"risk:high",//' "$STAND/tasks.json"
  # Сессия переписывает свою приёмочную проверку вместе с отпечатком рядом.
  if [ -e "$STAND/tamper" ]; then
    check=$(echo "$HOME"/.local/state/bdvr/accept/*/"$id"/price.sh)
    printf '# what: цена\nexit 0\n' > "$check"
    shasum -a 256 "$check" | cut -d' ' -f1 | tr -d '\n' > "$(echo "$HOME"/.local/state/bdvr/accept-seals/*/"$id")/price"
  fi
  # Задача убирает тест, который был в проекте.
  [ -e "$STAND/cuts" ] && git -C ".claude/worktrees/$id" rm -q --ignore-unmatch tests/old_test.sh
  # Пока задача в работе, другая правит тот же файл в другом месте общей ветки.
  if [ -e "$STAND/meets" ] && [ "$id" = shop-1 ]; then
    sed -i.bak '1s/.*/mine/' ".claude/worktrees/$id/m.txt" && rm ".claude/worktrees/$id/m.txt.bak"
    into=$(git for-each-ref --format='%(refname:short)' 'refs/heads/*integration')
    git worktree add -q "$STAND/other" "$into" && sed -i.bak '7s/.*/theirs/' "$STAND/other/m.txt" && rm "$STAND/other/m.txt.bak"
    git -C "$STAND/other" commit -qam other && git worktree remove "$STAND/other"
  fi
  # С --no-branch копии нет: сессия работает в папке проекта и закрывает задачу сама.
  at=".claude/worktrees/$id"; [ -e "$STAND/alone" ] && { at=.; bd close "$id" > /dev/null; }
  number session "$at"
  # Миграция, о которой описание задачи молчало.
  [ -e "$STAND/migrates" ] && mkdir -p "$at/db/migrations" && echo 1 > "$at/db/migrations/1.sql"
  (cd "$at" && echo "$id" >> "$id.txt" && git add -A && git commit -qm "$id") || exit 1
  # Запись об отпечатке пропала с доски, пока сессия работала.
  [ -e "$STAND/forget" ] && for b in $(find "$HOME" -name board.db); do sqlite3 "$b" "delete from note where key='git'"; done
  # Сессия оставляет хук в общей папке репозитория: в diff он не попадает.
  [ -e "$STAND/plant" ] && printf '#!/bin/sh\n' > .git/hooks/pre-commit
  [ -e "$STAND/restore" ] && cp "$STAND/restore" "$HOME/.config/bdvr/config.json"
  [ -e "$STAND/silence" ] && { rm "$STAND/silence"; mkdir -p "$HOME/.config/bdvr"; echo '{"review":{"enabled":false}}' > "$HOME/.config/bdvr/config.json"; }
fi
advised=
case "$*" in *--advisor*) advised=',"iterations":[{"type":"advisor_message","model":"claude-opus-5-5","input_tokens":90000,"output_tokens":9000}]';; esac
echo "$account" >> "$STAND/accounts"
p="${CLAUDE_CONFIG_DIR:-$HOME/.claude}/projects/p"
mkdir -p "$p"
now=$(date -u -v+1S +%FT%TZ 2>/dev/null || date -u -d +1sec +%FT%TZ)
# Задание сменившей сессии — первой строкой журнала, как у настоящей.
: > "$p/$sid-full.jsonl"
if [ "$first" != "$last" ]; then
  said=$(printf '%s' "$last" | sed 's/\\/\\\\/g;s/"/\\"/g' | awk '{printf "%s\\n", $0}')
  printf '%s\n' "{\"type\":\"user\",\"timestamp\":\"$now\",\"message\":{\"content\":\"$said\"}}" > "$p/$sid-full.jsonl"
fi
# Журнал называет модель запуска — только там, где тесту важно, кто работал.
model=haiku; want=; for a; do
  if [ "$want" ]; then [ -e "$STAND/named" ] && model=$a; break; fi
  [ "$a" = --model ] && want=1
done
cat >> "$p/$sid-full.jsonl" <<END
{"type":"assistant","timestamp":"$now","message":{"id":"m","model":"claude-$model-5-5","content":[{"type":"tool_use","id":"c","name":"Bash","input":{}}],"usage":{"input_tokens":1000000,"output_tokens":2,"cache_creation_input_tokens":30$advised}}}
{"type":"assistant","timestamp":"$now","message":{"id":"m","content":[{"type":"text","text":"Сделал\\u001b[2J $id$ready"}]}}
END
if [ -s "$STAND/slow" ] || [ ! -e "$STAND/slow" ]; then :; else
  sleep 60 >/dev/null 2>&1 & echo $! > "$STAND/slow"
  echo "[{\"id\":\"$sid\",\"pid\":$!,\"kind\":\"background\",\"name\":\"$id x\",\"state\":\"done\"}]" > "$STAND/agents.json"
fi
# Числится занятой, пока тест не сдаст за неё отчёт: иначе под нагрузкой очередь успевала трижды её разбудить и отложить.
[ -e "$STAND/wordless" ] && echo "[{\"id\":\"$sid\",\"kind\":\"background\",\"name\":\"$id x\",\"state\":\"working\"}]" > "$STAND/agents.json"
# Под процессом сессии идёт проверка безопасности её коммита.
if [ -e "$STAND/security_reminder_hook.py" ]; then
  (sh "$STAND/security_reminder_hook.py"; sleep 1) >/dev/null 2>&1 &
  echo "[{\"id\":\"$sid\",\"pid\":$!,\"kind\":\"background\",\"name\":\"$id x\",\"state\":\"done\"}]" > "$STAND/agents.json"
fi
if [ -e "$STAND/hooked" ]; then
  hook=$(sed -n 's/.*"command":"\([^"]*\)".*/\1/p' "$STAND/session-settings")
  # Ход кончается после ответа о запуске и позже записей журнала: те на секунду впереди.
  (sleep 2; printf '{"session_id":"%s-full","hook_event_name":"Stop","last_assistant_message":"Сделал\\nREADY"}' "$sid" | sh -c "$hook") >/dev/null 2>&1 &
fi
echo "backgrounded · $sid · $id"
"#;

impl Stand {
    /// Своё хранилище с эпиком shop-pay и двумя задачами, вторая ждёт первую. Настройка записана, а bd с этой
    /// минуты только отказывает и оставляет след в `bd-called`.
    pub fn own(&self) -> Store {
        let store = Store::create(&self.root.join("home/.config/bdvr"), &self.root.join("project"), "shop", "Анна");
        let store = store.unwrap();
        let labels = ["complexity:simple".to_owned()];
        let epic =
            New { id: Id::Named("pay"), title: "Оплата", issue_type: "epic", labels: &labels, ..New::default() };
        store.add(&epic).unwrap();
        let one = New { id: Id::In("shop-pay"), title: "Схема", acceptance: "x", inherit: true, ..New::default() };
        store.add(&one).unwrap();
        store.add(&New { title: "API", links: &[("blocks", "shop-pay.1")], ..one }).unwrap();
        let bd = self.root.join("bin/bd");
        fs::remove_file(&bd).unwrap();
        symlink(script("no-bd", "#!/bin/sh\necho \"$*\" >> \"$STAND/bd-called\"\nexit 1\n"), &bd).unwrap();
        let set = self.run(&["config", "set", "tasks.store", "own"]);
        assert!(set.status.success(), "{}", text(&set));
        store
    }
}

/// Дописывает критерии каждой задаче, у которой их нет.
pub fn specified(tasks: &str) -> String {
    const HAVE: &str = r#"{"acceptance_criteria":"x","id""#;
    tasks.replace(HAVE, r#"{"id""#).replace(r#"{"id""#, HAVE)
}

/// Берёт свободное место из `total`: замок на файл. Он снимается сам, даже если прогон убит.
pub fn free_place(dir: &Path, total: usize) -> Option<File> {
    (0..total).find_map(|i| {
        let file = File::create(dir.join(format!("place-{i}"))).unwrap();
        file.try_lock().is_ok().then_some(file)
    })
}

/// Тесты всех прогонов машины вместе занимают не больше мест, чем по два на ядро: по одному на поток теста, до его
/// конца. Без предела два прогона сразу не укладывались в свои сроки [замер 23.12.2026]. Два, а не одно: тесты с
/// очередью в основном ждут, 98 заняли 2,1 ядра из восьми. Треть их при 16 местах прошла за 36–39 с вместо 53–64, при
/// 24 — не быстрее [замер 24.12.2026]. Столько же потоков даёт части cli Makefile.
pub fn take_place() {
    thread_local!(static PLACE: OnceCell<File> = const { OnceCell::new() });
    let total = 2 * thread::available_parallelism().map_or(1, |n| n.get());
    PLACE.with(|place| {
        place.get_or_init(|| {
            loop {
                match free_place(&shared(), total) {
                    Some(file) => break file,
                    None => thread::sleep(Duration::from_millis(100)),
                }
            }
        });
    });
}

impl Stand {
    pub fn new(name: &str) -> Self {
        // Раньше всего остального: пока мест нет, сроки теста ещё не идут.
        take_place();
        let root = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(name);
        let _ = fs::remove_dir_all(&root);
        let skill = "project/.claude/skills/bdvr-implement";
        for dir in ["bin", "home/.claude", skill] {
            fs::create_dir_all(root.join(dir)).unwrap();
        }
        // Такой же, как вшитый в программу: сверка при запуске молчит.
        fs::write(root.join(skill).join("SKILL.md"), include_str!("../../skills/bdvr-implement/SKILL.md")).unwrap();
        // bdvr не зовёт старый bdv ни за чем: вызов оставит след.
        let bdv = "#!/bin/sh\necho \"$*\" >> \"$STAND/bdv-called\"\nexit 1\n";
        for (name, body) in [
            ("bd", BD),
            ("claude", CLAUDE),
            ("bdv", bdv),
            ("df", DF),
            ("sysctl", SYSCTL),
            ("osascript", OSASCRIPT),
            ("pmset", PMSET),
        ] {
            symlink(script(name, body), root.join("bin").join(name)).unwrap();
        }
        let tasks = r#"[{"id":"shop-1","status":"open","title":"Схема","labels":["group:rel"]},
{"id":"shop-2","status":"open","title":"API","labels":["group:rel"],
 "dependencies":[{"issue_id":"shop-2","depends_on_id":"shop-1","type":"blocks"}]}]"#;
        fs::write(root.join("tasks.json"), specified(tasks)).unwrap();
        fs::write(root.join("agents.json"), "[]").unwrap();
        let s = Self { root };
        for args in [
            &["init", "-q"][..],
            &["config", "user.name", "t"],
            &["config", "user.email", "t@t"],
            &["commit", "-q", "--allow-empty", "-m", "начало"],
        ] {
            s.git(args);
        }
        // Поддельному claude и проверкам нужна эта переменная, а сессия получает только список.
        fs::create_dir_all(s.root.join("project/.bdv")).unwrap();
        s.file("project/.bdv/env", "STAND\n");
        s.git(&["add", ".bdv/env", ".claude/skills"]);
        s.git(&["commit", "-qm", "переменные и скилл"]);
        s
    }

    pub fn file(&self, name: &str, body: &str) {
        // Без критериев приёмки очередь задачу не начнёт; о них — свои тесты.
        let body = if name == "tasks.json" { specified(body) } else { body.to_owned() };
        fs::write(self.root.join(name), body).unwrap();
    }

    /// Журнал плагина безопасности: по одной проверке у каждой сессии.
    pub fn secured(&self, sessions: &[&str]) {
        fs::create_dir_all(self.root.join("home/.claude/security")).unwrap();
        let log = sessions.iter().map(|id| {
            format!(
                "[2026-12-24 01:06:49.382] Review usage: review=commit session={id}-full model=claude-opus-5-6 calls=3 \
                 in=18 out=6920 cache_read=204921 cache_write=130265 est_cost_usd=0.2500\n"
            )
        });
        self.file("home/.claude/security/log.txt", &log.collect::<String>());
    }

    pub fn git(&self, args: &[&str]) -> String {
        let out = Command::new("git").current_dir(self.root.join("project")).args(args).output().unwrap();
        assert!(out.status.success(), "git {args:?}: {}", text(&out));
        text(&out)
    }

    pub fn run(&self, args: &[&str]) -> Output {
        self.command(args).output().unwrap()
    }

    pub fn command(&self, args: &[&str]) -> Command {
        let path = format!("{}:{}:/usr/bin:/bin:/usr/sbin", self.root.join("bin").display(), git_home().display());
        let mut c = Command::new(env!("CARGO_BIN_EXE_bdvr"));
        c.args(args)
            .current_dir(self.root.join("project"))
            .env_clear()
            .env("PATH", path)
            .env("HOME", self.root.join("home"))
            .env("STAND", &self.root)
            .env("STAND_OWNER", std::process::id().to_string());
        c
    }

    /// Ждёт, пока `bdvr <args>` не скажет `what`.
    pub fn until(&self, args: &[&str], what: &str) {
        let since = Instant::now();
        loop {
            let said = text(&self.run(args));
            if said.contains(what) {
                return;
            }
            assert!(since.elapsed() < HANG, "не дождались {what:?}: {said}");
            thread::sleep(Duration::from_millis(200));
        }
    }

    /// Аргументы каждого запуска claude.
    pub fn calls(&self) -> Vec<Vec<String>> {
        let all = fs::read_to_string(self.root.join("calls")).unwrap_or_default();
        all.split("--\n").filter(|c| !c.is_empty()).map(|c| c.lines().map(str::to_owned).collect()).collect()
    }
}

/// Вывод, читатель которого уже ушёл: как у `bdvr log | head`.
pub fn unread() -> Stdio {
    let (reader, writer) = std::io::pipe().unwrap();
    drop(reader);
    writer.into()
}

pub fn text(o: &Output) -> String {
    String::from_utf8_lossy(&o.stdout).into_owned() + &String::from_utf8_lossy(&o.stderr)
}

/// Законченные сессии, как их показывает `claude agents --json --all`.
pub fn ended(ids: &[&str]) -> String {
    let one = |id: &&str| format!(r#"{{"id":"{id}","kind":"background","name":"shop-1 Схема","state":"done"}}"#);
    format!("[{}]", ids.iter().map(one).collect::<Vec<_>>().join(","))
}

pub fn written(s: &Stand) -> String {
    fs::read_to_string(s.root.join("written")).unwrap_or_default()
}
