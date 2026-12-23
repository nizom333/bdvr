//! Настоящая программа против поддельных bd и claude.

use std::cell::OnceCell;
use std::fs::{self, File};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::os::unix::fs::{PermissionsExt, symlink};
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use bdvr::board::Board;
use bdvr::engine::Queue;
use bdvr::forest::Target;
use bdvr::spans::{Mark, Phase};
use jiff::{SignedDuration, Timestamp};

/// Папка теста со своим домом, проектом и программами bd и claude в PATH.
struct Stand {
    root: PathBuf,
}

/// Общая для всех рабочих копий машины папка: не в target (у каждой копии свой) и не в TMPDIR (у сессий бывает разный).
fn shared() -> PathBuf {
    let dir = PathBuf::from(std::env::var_os("HOME").unwrap()).join(".cache/bdvr-tests");
    fs::create_dir_all(&dir).unwrap();
    dir
}

/// Подделка, записанная один раз на машину; стенды ссылаются на неё. Каждый новый исполняемый файл при первом запуске
/// проверяет macOS: 227 мс против 13 мс на повторном [замер 23.12.2026].
fn script(name: &str, body: &str) -> PathBuf {
    let mut h = DefaultHasher::new();
    body.hash(&mut h);
    let path = shared().join(format!("{name}-{:016x}", h.finish()));
    if !path.exists() {
        // Готовый файл появляется под своим именем целиком: соседний прогон не увидит его недописанным.
        let tmp = path.with_extension(format!("{}-{:?}", std::process::id(), thread::current().id()));
        fs::write(&tmp, body).unwrap();
        fs::set_permissions(&tmp, fs::Permissions::from_mode(0o755)).unwrap();
        fs::rename(&tmp, &path).unwrap();
    }
    path
}

/// bd отдаёт tasks.json, закрывает задачи и запоминает, что в него писали. claude --bg коммитит файл в рабочей копии
/// задачи, чей ID — последнее слово команды, говорит READY и пишет свои аргументы в calls; сессий в списке нет: они
/// заканчивают сразу.
const BD: &str = r#"#!/bin/sh
# Один отказ на команде, которая начинается со слов из файла refuse.
[ -e "$STAND/refuse" ] && case "$*" in "$(cat "$STAND/refuse")"*) rm "$STAND/refuse"; echo 'database is locked' >&2; exit 1;; esac
case "$1" in create) echo "$*" >> "$STAND/written"
  case "$*" in *--parent=*) sed -i.bak 's/]$/,{"acceptance_criteria":"x","id":"shop-7","status":"open","title":"x","labels":["complexity:simple"],"parent":"shop-5"}]/' "$STAND/tasks.json"; echo shop-7; exit;; *--labels=*) g=$(echo "$*" | grep -o 'group:[a-z0-9-]*' | head -1); sed -i.bak 's/]$/,{"acceptance_criteria":"x","id":"shop-7","status":"open","title":"x","labels":["complexity:simple","'"${g:-group:rel}"'"]}]/' "$STAND/tasks.json"; echo shop-7; exit;; esac
  echo shop-9; exit;; label|comments|defer|update) echo "$*" >> "$STAND/written"
  # Статус и метки из update и defer видны следующему чтению.
  now=; [ "$1" = defer ] && now=deferred
  [ "$1" = update ] && { id=$2; was=; for a; do case "$was" in
    --status) now=$a;;
    --add-label) sed -i.bak "/\"id\":\"$id\"/s/\"labels\":\[/&\"$a\",/" "$STAND/tasks.json";;
    --remove-label) sed -i.bak "/\"id\":\"$id\"/s/\"$a\",//" "$STAND/tasks.json";; esac; was=$a; done; }
  [ -n "$now" ] && sed -i.bak "s/\"id\":\"$2\",\"status\":\"[a-z]*\"/\"id\":\"$2\",\"status\":\"$now\"/" "$STAND/tasks.json"
  [ "$1" = label ] && case "$2" in remove) for e in ",\"$4\"" "\"$4\"," "\"$4\""; do sed -i.bak "/\"id\":\"$3\"/s/$e//" "$STAND/tasks.json"; done;; *) sed -i.bak "/\"id\":\"$3\"/s/\"labels\":\[/&\"$4\",/" "$STAND/tasks.json";; esac; exit 0;;
close) [ -e "$STAND/busy" ] && { rm "$STAND/busy"; echo 'database is locked' >&2; exit 1; }
  [ -e "$STAND/hang" ] && { rm "$STAND/hang"; touch "$STAND/closing"; sleep 3; exit 1; }
  sed -i.bak "s/\"$2\",\"status\":\"open\"/\"$2\",\"status\":\"closed\"/" "$STAND/tasks.json"
  # С последней задачей bd закрывает и её эпик.
  case "$2" in shop-6|shop-7) sed -i.bak 's/"shop-5","status":"open"/"shop-5","status":"closed"/' "$STAND/tasks.json";; esac; exit;;
dep|duplicate) [ "$1" = duplicate ] && [ -e "$STAND/broke" ] && { rm "$STAND/broke"; echo 'database is locked' >&2; exit 1; }
  echo "$*" >> "$STAND/written"
  [ "$1" = duplicate ] && sed -i.bak "s/\"$2\",\"status\":\"[a-z]*\"/\"$2\",\"status\":\"closed\"/" "$STAND/tasks.json"
  exit 0;;
reopen) echo "$*" >> "$STAND/written"; sed -i.bak "s/\"$2\",\"status\":\"closed\"/\"$2\",\"status\":\"open\"/" "$STAND/tasks.json"; exit;;
config) echo shop; exit;; rename) echo "$*" >> "$STAND/written"; exit;; esac
[ "$2" = comments ] && { [ -e "$STAND/asked" ] && echo '[{"text":"QUESTION: какой цвет?"}]' || echo '[]'; exit; }
[ "$2" = dolt ] && { echo "$*" >> "$STAND/written"; rm "$STAND/down"; exit; }
# Сервер базы Dolt останавливается после первого чтения из-за файла dolt-stops.
[ -e "$STAND/down" ] && { echo 'Warning: slow' >&2; echo 'Error: failed to open database: dolt circuit breaker is open: server appears down' >&2; exit 1; }
[ -e "$STAND/dolt-stops" ] && { mv "$STAND/dolt-stops" "$STAND/down"; cat "$STAND/tasks.json"; exit; }
[ "$2" = show ] && { grep -q "\"id\":\"$3\"" "$STAND/tasks.json"; exit; }
[ -e "$STAND/forgetful" ] && { echo '[]'; exit; }
cat "$STAND/tasks.json"
"#;
const DF: &str = r#"#!/bin/sh
echo "Filesystem 1024-blocks Used Available Capacity Mounted on"
echo "disk 100 1 $(cat "$STAND/free" 2>/dev/null || echo 999999999) 1% /"
"#;
/// Без подделки очередь читает настоящую нагрузку машины и на занятой не начинает сессию, а тест ждёт до своего
/// срока [опыт 23.12.2026: 121 с против 31 с].
const SYSCTL: &str = r#"#!/bin/sh
: > "$STAND/load-asked"
printf '{ 1.00 1.00 1.00 }\n1\n'
"#;
/// Настоящих уведомлений в тестах нет: каждый аргумент — строкой в called.
const OSASCRIPT: &str = r#"#!/bin/sh
printf '%s\n' "$@" >> "$STAND/called"
[ -e "$STAND/stuck" ] && exec sleep 30
exit 0
"#;
const CLAUDE: &str = r#"#!/bin/sh
if [ "$1" = agents ]; then
  # По разу на каждый вид непонятного ответа, дальше — настоящий список.
  for odd in null empty bare; do
    [ -e "$STAND/$odd" ] || continue
    rm "$STAND/$odd"; [ $odd = null ] && echo null; [ $odd = bare ] && echo '[null,{}]'; exit 0
  done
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
  cat "$STAND/usage" 2>/dev/null || echo '{"result":"Current week (all models): 20% used · resets 11am (Asia/Tashkent)"}'
  exit
fi
case "$*" in *spots*)
  echo tidy >> "$STAND/tidied"; cat > "$STAND/tidy-prompt"
  echo '{"structured_output":{"tasks":[{"title":"Разделить total","spots":[0],"what":"Две работы","check":"Две функции"}],"rules":[]},"total_cost_usd":0.5,"usage":{"input_tokens":1000}}'; exit;;
*'isolated copy without beads'*)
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
  cat >> "$STAND/looks"; pwd >> "$STAND/looks"; printf '%s\n' "$@" > "$STAND/look-args"
  # Отказ настоящего Claude Code на неверное имя модели [замер 22.12.2026, 2.1.355].
  case "$*" in *claude-opus-5-55*) echo '{"is_error":true,"subtype":"success","api_error_status":404,"result":"There is an issue with the selected model (claude-opus-5-55).","total_cost_usd":0}'; exit 1;; esac
  [ -e "$STAND/pricey" ] && { rm "$STAND/pricey"; echo '{"is_error":true,"subtype":"error_max_budget_usd","errors":["Reached maximum budget ($2)"],"total_cost_usd":2.01,"usage":{"input_tokens":1000}}'; exit 1; }
  found='{"place":"shop-2.txt:1","what":"--минус","example":"0","ours":true},{"place":"b:1","what":"давнее","example":"1","ours":false}'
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
# Сменившей сессии вслед за командой говорят, что не так: её задача — в первой строке.
first=$(printf '%s\n' "$last" | head -1); id=${first##* }; sid=s$id
[ "$first" = "$last" ] || sid=r$id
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
  (cd ".claude/worktrees/$id" && echo "$id" >> "$id.txt" && git add -A && git commit -qm "$id") || exit 1
  # Запись об отпечатке пропала с доски, пока сессия работала.
  [ -e "$STAND/forget" ] && for b in $(find "$HOME" -name board.db); do sqlite3 "$b" "delete from note where key='git'"; done
  # Сессия оставляет хук в общей папке репозитория: в diff он не попадает.
  [ -e "$STAND/plant" ] && printf '#!/bin/sh\n' > .git/hooks/pre-commit
fi
advised=
case "$*" in *--advisor*) advised=',"iterations":[{"type":"advisor_message","model":"claude-opus-5-5","input_tokens":90000,"output_tokens":9000}]';; esac
p="$HOME/.claude/projects/p"
mkdir -p "$p"
now=$(date -u -v+1S +%FT%TZ 2>/dev/null || date -u -d +1sec +%FT%TZ)
# Задание сменившей сессии — первой строкой журнала, как у настоящей.
: > "$p/$sid-full.jsonl"
if [ "$first" != "$last" ]; then
  said=$(printf '%s' "$last" | sed 's/\\/\\\\/g;s/"/\\"/g' | awk '{printf "%s\\n", $0}')
  printf '%s\n' "{\"type\":\"user\",\"timestamp\":\"$now\",\"message\":{\"content\":\"$said\"}}" > "$p/$sid-full.jsonl"
fi
cat >> "$p/$sid-full.jsonl" <<END
{"type":"assistant","timestamp":"$now","message":{"id":"m","model":"claude-haiku-5-5","content":[{"type":"tool_use","id":"c","name":"Bash","input":{}}],"usage":{"input_tokens":1000000,"output_tokens":2,"cache_creation_input_tokens":30$advised}}}
{"type":"assistant","timestamp":"$now","message":{"id":"m","content":[{"type":"text","text":"Сделал\\u001b[2J $id$ready"}]}}
END
if [ -s "$STAND/slow" ] || [ ! -e "$STAND/slow" ]; then :; else
  sleep 60 >/dev/null 2>&1 & echo $! > "$STAND/slow"
  echo "[{\"id\":\"$sid\",\"pid\":$!,\"kind\":\"background\",\"name\":\"$id x\",\"state\":\"done\"}]" > "$STAND/agents.json"
fi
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

/// Дописывает критерии каждой задаче, у которой их нет.
fn specified(tasks: &str) -> String {
    const HAVE: &str = r#"{"acceptance_criteria":"x","id""#;
    tasks.replace(HAVE, r#"{"id""#).replace(r#"{"id""#, HAVE)
}

/// Берёт свободное место из `total`: замок на файл. Он снимается сам, даже если прогон убит.
fn free_place(dir: &Path, total: usize) -> Option<File> {
    (0..total).find_map(|i| {
        let file = File::create(dir.join(format!("place-{i}"))).unwrap();
        file.try_lock().is_ok().then_some(file)
    })
}

/// Тесты всех прогонов машины вместе занимают не больше мест, чем ядер: по одному на поток теста, до его конца. Без
/// этого два прогона сразу не укладывались в свои сроки [замер 23.12.2026]. Одиночному прогону мест хватает всегда.
fn take_place() {
    thread_local!(static PLACE: OnceCell<File> = const { OnceCell::new() });
    let total = thread::available_parallelism().map_or(1, |n| n.get());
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
    fn new(name: &str) -> Self {
        // Раньше всего остального: пока мест нет, сроки теста ещё не идут.
        take_place();
        let root = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(name);
        let _ = fs::remove_dir_all(&root);
        let skill = "project/.claude/skills/bdvr-implement";
        for dir in ["bin", "home/.claude", skill] {
            fs::create_dir_all(root.join(dir)).unwrap();
        }
        // Такой же, как вшитый в программу: сверка при запуске молчит.
        fs::write(root.join(skill).join("SKILL.md"), include_str!("../skills/bdvr-implement/SKILL.md")).unwrap();
        // bdvr не зовёт старый bdv ни за чем: вызов оставит след.
        let bdv = "#!/bin/sh\necho \"$*\" >> \"$STAND/bdv-called\"\nexit 1\n";
        for (name, body) in
            [("bd", BD), ("claude", CLAUDE), ("bdv", bdv), ("df", DF), ("sysctl", SYSCTL), ("osascript", OSASCRIPT)]
        {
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

    fn file(&self, name: &str, body: &str) {
        // Без критериев приёмки очередь задачу не начнёт; о них — свои тесты.
        let body = if name == "tasks.json" { specified(body) } else { body.to_owned() };
        fs::write(self.root.join(name), body).unwrap();
    }

    fn git(&self, args: &[&str]) -> String {
        let out = Command::new("git").current_dir(self.root.join("project")).args(args).output().unwrap();
        assert!(out.status.success(), "git {args:?}: {}", text(&out));
        text(&out)
    }

    fn run(&self, args: &[&str]) -> Output {
        self.command(args).output().unwrap()
    }

    fn command(&self, args: &[&str]) -> Command {
        let path = format!("{}:/usr/bin:/bin:/usr/sbin", self.root.join("bin").display());
        let mut c = Command::new(env!("CARGO_BIN_EXE_bdvr"));
        c.args(args)
            .current_dir(self.root.join("project"))
            .env_clear()
            .env("PATH", path)
            .env("HOME", self.root.join("home"))
            .env("STAND", &self.root);
        c
    }

    /// Ждёт, пока `bdvr <args>` не скажет `what`.
    fn until(&self, args: &[&str], what: &str) {
        let since = Instant::now();
        loop {
            let said = text(&self.run(args));
            if said.contains(what) {
                return;
            }
            // Срок ловит зависание, а не медленную машину: без нагрузки ждут секунды.
            assert!(since.elapsed() < Duration::from_secs(120), "не дождались {what:?}: {said}");
            thread::sleep(Duration::from_millis(200));
        }
    }

    /// Аргументы каждого запуска claude.
    fn calls(&self) -> Vec<Vec<String>> {
        let all = fs::read_to_string(self.root.join("calls")).unwrap_or_default();
        all.split("--\n").filter(|c| !c.is_empty()).map(|c| c.lines().map(str::to_owned).collect()).collect()
    }
}

fn text(o: &Output) -> String {
    String::from_utf8_lossy(&o.stdout).into_owned() + &String::from_utf8_lossy(&o.stderr)
}

#[test]
fn places_are_shared_and_freed_with_their_holder() {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("places");
    fs::create_dir_all(&dir).unwrap();
    let first = free_place(&dir, 2).unwrap();
    let _second = free_place(&dir, 2).unwrap();
    assert!(free_place(&dir, 2).is_none(), "третьего места нет");
    drop(first);
    // Соседний поток теста между fork и exec на миг держит копию замка.
    let since = Instant::now();
    while free_place(&dir, 2).is_none() {
        assert!(since.elapsed() < Duration::from_secs(5), "брошенное место снова свободно");
        thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn running_queue_starts_a_stopped_dolt_server_and_reading_commands_do_not() {
    let s = Stand::new("dolt_down");
    s.file("down", "");
    let commands = [&["next", "--group", "rel"][..], &["check", "--group", "rel"], &["status", "--sessions"]];
    for args in commands {
        let out = s.run(args);
        assert!(!out.status.success(), "{args:?}: {}", text(&out));
        assert!(text(&out).contains("bd dolt start"), "{args:?}: {}", text(&out));
        assert!(text(&out).contains("circuit breaker is open"), "{args:?}: {}", text(&out));
    }
    assert!(!s.root.join("written").exists(), "читающие команды сервер не запускают");
    fs::remove_file(s.root.join("down")).unwrap();
    s.file("dolt-stops", "");
    let out = s.run(&["run", "--group", "rel"]);
    assert!(out.status.success(), "{}", text(&out));
    assert_eq!(text(&out).matches("поднял его").count(), 1, "{}", text(&out));
    let written = fs::read_to_string(s.root.join("written")).unwrap();
    assert_eq!(written.matches("--readonly dolt start").count(), 1, "{written}");
}

/// Пока задача была закрыта, её никто не делал и никого не ждал.
#[test]
fn the_time_a_task_stayed_closed_is_not_counted() {
    let s = Stand::new("closed_time");
    let project = s.root.join("project").canonicalize().unwrap();
    let board = Board::open(&s.root.join("home/.config/bdvr"), &project).unwrap();
    let week = Timestamp::now() - SignedDuration::from_hours(168);
    board.started("old", "shop-1", week).unwrap();
    board.measured("old", &Default::default(), Some(week)).unwrap();
    board.put("phases shop-1", &[Mark { at: week, phase: Phase::Closed }]).unwrap();
    let mut queue = Queue::new(Target::Project, week);
    queue.jobs.push(serde_json::from_value(serde_json::json!({"issue": "shop-1", "since": Timestamp::now()})).unwrap());
    board.save(&queue).unwrap();
    let status = text(&s.run(&["status"]));
    assert!(status.contains("shop-1: в работе") && !status.contains("168 ч") && !status.contains("7 д"), "{status}");

    assert_eq!(s.run(&["stop"]).status.code(), Some(0));
    let out = s.run(&["run", "--group", "rel"]);
    assert_eq!(out.status.code(), Some(0), "{}", text(&out));
    let log = text(&s.run(&["log"]));
    assert!(log.contains("сделана за ") && !log.contains("ожидание лимита"), "{log}");
    let marks: Vec<Mark> = board.note("phases shop-1").unwrap().unwrap();
    assert_eq!(marks.last().map(|m| m.phase), Some(Phase::Closed), "{marks:?}");
}

#[test]
fn resume_after_allowing_changes_takes_up_the_work_held_for_a_removed_test() {
    let s = Stand::new("accept_on_resume");
    fs::create_dir_all(s.root.join("project/tests")).unwrap();
    s.file("project/tests/old_test.sh", "true\n");
    s.git(&["add", "-A"]);
    s.git(&["commit", "-qm", "тест"]);
    s.file("cuts", "");
    let out = s.run(&["run", "--group", "rel"]);
    assert!(!text(&out).contains("сделано: shop-1"), "{}", text(&out));
    assert_eq!(s.run(&["config", "set", "queue.accept_changes", "true"]).status.code(), Some(0));
    let out = s.run(&["resume"]);
    assert!(text(&out).contains("сделано: shop-1, shop-2"), "{}", text(&out));
}

#[test]
fn with_accept_changes_a_removed_test_reaches_the_review_and_the_digest() {
    let s = Stand::new("accept_changes");
    fs::create_dir_all(s.root.join("project/tests")).unwrap();
    s.file("project/tests/old_test.sh", "true\n");
    s.git(&["add", "-A"]);
    s.git(&["commit", "-qm", "тест"]);
    s.file("cuts", "");
    let out = s.run(&["run", "--group", "rel", "--accept-changes"]);
    assert_eq!(out.status.code(), Some(0), "{}", text(&out));
    assert!(text(&out).contains("сделано: shop-1, shop-2"), "{}", text(&out));
    let line = "tests/old_test.sh: файл удалён";
    let log = text(&s.run(&["log"]));
    assert!(log.contains(&format!("принято без человека: {line}")), "{log}");
    let looks = fs::read_to_string(s.root.join("looks")).unwrap();
    assert!(looks.contains("<accepted-") && looks.contains(line), "{looks}");
    assert_eq!(looks.matches("tests removed, moved or skipped").count(), 1, "второму ревью показывать нечего: {looks}");
    let digest = text(&s.run(&["digest", "--since", "00:00"]));
    assert!(digest.contains("Принято без вас:") && digest.contains(line), "{digest}");
}

#[test]
fn files_merged_without_the_agent_reach_the_review() {
    let s = Stand::new("overlap");
    fs::create_dir_all(s.root.join("project/.bdv")).unwrap();
    s.file("project/.bdv/check", "true\n");
    s.file("project/m.txt", "1\n2\n3\n4\n5\n6\n7\n");
    s.git(&["add", "-A"]);
    s.git(&["commit", "-qm", "общий файл"]);
    s.file("meets", "");
    let out = s.run(&["run", "--group", "rel"]);
    assert!(text(&out).contains("сделано: shop-1, shop-2"), "{}", text(&out));
    let log = text(&s.run(&["log"]));
    assert!(log.contains("совпали файлы: m.txt; проверяю сам") && !log.contains("новый код"), "{log}");
    let looks = fs::read_to_string(s.root.join("looks")).unwrap();
    assert!(looks.contains("<overlapped-") && looks.contains("- shop-1: m.txt"), "{looks}");
}

#[test]
fn runs_the_group_to_the_end() {
    let s = Stand::new("to_the_end");
    fs::create_dir_all(s.root.join("home/.config/bdvr")).unwrap();
    s.file("home/.config/bdvr/config.json", r#"{"review":{"fixes_effort":"xhigh"}}"#);
    let out = s.run(&["run", "--group", "rel"]);
    assert_eq!(out.status.code(), Some(0), "{}", text(&out));
    assert!(text(&out).contains("сделано: shop-1, shop-2"), "{}", text(&out));
    assert!(s.root.join("load-asked").exists(), "нагрузку очередь спрашивает у стенда, а не у машины");
    assert_eq!(
        s.git(&["ls-tree", "--name-only", "rel-integration"]),
        ".bdv\n.claude\nshop-1.txt\nshop-2.txt\nshop-7.txt\n",
        "работа влита"
    );
    assert!(!s.git(&["branch"]).contains("shop-") && !s.git(&["worktree", "list"]).contains("shop-"));
    let calls = s.calls();
    assert_eq!(calls.len(), 3, "две задачи и исправление по ревью");
    assert_eq!(calls[0].last().unwrap(), "/bdvr-implement shop-1");
    assert!(calls[0].iter().any(|a| a == "--tools=Bash,Read,Edit,Write"), "своих скиллов у проекта нет");
    assert!(calls[0].iter().any(|a| a == "--no-chrome"));
    let rule = |c: &[String]| {
        c.iter()
            .skip_while(|a| *a != "--append-system-prompt")
            .take_while(|a| *a != "--strict-mcp-config")
            .cloned()
            .collect::<Vec<_>>()
    };
    assert!(rule(&calls[0]).len() > 5);
    assert_eq!(rule(&calls[0]), rule(&calls[1]), "правило у задач одинаково: общий кеш");
    let written = fs::read_to_string(s.root.join("written")).unwrap();
    assert!(written.starts_with("label add shop-1 complexity:simple\nlabel add shop-2 complexity:hard\n"), "{written}");
    assert!(
        written.contains("update shop-2 --append-notes Done in shop-1 (Схема). Files: shop-1.txt\n"),
        "следующей задаче — где лежит сделанное: {written}"
    );
    assert_eq!(written.matches("--append-notes").count(), 1, "у shop-2 нет ни ждущих, ни эпика: {written}");
    assert!(calls[0].join(" ").contains("--model haiku"), "первая запущена сразу по новой оценке: {:?}", calls[0]);
    assert!(text(&s.run(&["status"])).contains("очереди нет"));
    let spend = text(&s.run(&["spend"]));
    assert!(spend.contains("claude-haiku-5-5    $0,50\n"), "{spend}");
    assert!(spend.lines().any(|l| l.starts_with("rel ") && l.ends_with("$2,50")), "ревью — на всю группу: {spend}");
    let study = text(&s.run(&["spend", "2"]));
    for line in [
        "всего: запросов 1, 1,0 млн токенов, 100% ($0,50)",
        "shop-2: ",
        "файлы не правила",
        "вызовы: Bash 1",
        "токены: вход ",
    ] {
        assert!(study.contains(line), "нет {line}: {study}");
    }
    let levels = |all: &str| all.split_once("влитые задачи по сложности").unwrap_or_default().1.to_owned();
    for row in [
        // shop-7 — исправление по ревью: отдельная задача, а не возврат shop-2.
        "простые           2              2",
        "средние           0              —",
        "сложные           1              1",
    ] {
        assert!(levels(&spend).contains(row), "нет {row}: {spend}");
    }
    fs::remove_dir_all(s.root.join("home/.claude/projects")).unwrap();
    assert_eq!(text(&s.run(&["spend", "2"])), study, "журнал удалён, а разбор остался");
    assert_eq!(levels(&text(&s.run(&["spend"]))), levels(&spend), "и сводка тоже");
    let json = text(&s.run(&["spend", "--json"]));
    assert!(json.contains("\"reading\": null") && json.contains("\"group\": \"all\""), "{json}");
    for line in ["на что ушли токены влитых задач", "тесты и сборка"] {
        assert!(spend.contains(line), "нет {line}: {spend}");
    }
    assert!(study.contains("на что ушли токены:") && json.contains("\"purposes\""), "{study}");
    let row = |name: &str| spend.lines().find(|l| l.starts_with(name)).unwrap_or_default().to_owned();
    assert!(row("задача").ends_with("по прайсу API"), "{spend}");
    assert!(row("оценка задач").ends_with("$0,03"), "{spend}");
    assert!(row("всего").contains("сессий 6") && row("всего").ends_with("$4,03"), "{spend}");
    let log = text(&s.run(&["log"]));
    assert!(log.contains("ревью: дефектов 1, $1.25") && log.contains("заведена shop-7: Исправить замечания"), "{log}");
    assert!(log.contains("отложен в shop-9: b:1: давнее"), "{log}");
    let looks = fs::read_to_string(s.root.join("looks")).unwrap();
    assert!(looks.contains("shop-2: API\n") && looks.contains("</task-") && looks.contains("+shop-2"), "{looks}");
    assert!(looks.contains("reviewed before") && looks.contains("/.claude/worktrees/rel-final\n"), "{looks}");
    let args = fs::read_to_string(s.root.join("look-args")).unwrap();
    for flags in [
        "--tools\nRead,Grep,Glob\n",
        "--setting-sources\nuser\n",
        "--max-budget-usd\n2\n",
        "--effort\nxhigh\n",
        "--model\nopus\n",
    ] {
        assert!(args.contains(flags), "{args}");
    }
    assert_eq!(calls[2].last().unwrap(), "/bdvr-implement shop-7");
    assert!(written.contains("shop-2.txt:1: --минус") && written.contains("--labels=group:rel"), "{written}");
    assert!(written.contains("--type=task --silent\ndefer shop-9\n"), "давнее отложено: {written}");
    let log = text(&s.run(&["log", "2"]));
    assert!(
        log.contains("сделана за ")
            && log.contains("по прайсу API $0,50")
            && log.contains("Агент в конце: Сделал[2J shop-2"),
        "{log}"
    );
}

/// Законченные сессии, как их показывает `claude agents --json --all`.
fn ended(ids: &[&str]) -> String {
    let one = |id: &&str| format!(r#"{{"id":"{id}","kind":"background","name":"shop-1 Схема","state":"done"}}"#);
    format!("[{}]", ids.iter().map(one).collect::<Vec<_>>().join(","))
}

fn removed(s: &Stand) -> Vec<String> {
    let mut all: Vec<String> =
        fs::read_to_string(s.root.join("removed")).unwrap_or_default().lines().map(str::to_owned).collect();
    all.sort();
    all
}

#[test]
fn sessions_of_closed_tasks_leave_the_claude_list() {
    let s = Stand::new("sweep");
    // Чужая сессия с именем задачи, но не с доски.
    s.file("all.json", &ended(&["sshop-1", "sshop-2", "alien"]));
    let out = s.run(&["run", "--group", "rel"]);
    assert!(out.status.success(), "{}", text(&out));
    assert_eq!(removed(&s), ["rm sshop-1", "rm sshop-2"]);
    let spend = text(&s.run(&["spend", "shop-1"]));

    // Оставшиеся с прошлого запуска убираются при следующем; отложенную задачу не трогаем.
    fs::remove_file(s.root.join("removed")).unwrap();
    let tasks = fs::read_to_string(s.root.join("tasks.json")).unwrap();
    let mut tasks: serde_json::Value = serde_json::from_str(&tasks).unwrap();
    for task in tasks.as_array_mut().unwrap().iter_mut().filter(|t| t["id"] == "shop-2") {
        task["status"] = "deferred".into();
    }
    s.file("tasks.json", &tasks.to_string());
    s.file("norm", "");
    let out = s.run(&["run", "--group", "rel"]);
    let said = text(&out);
    assert_eq!(removed(&s), ["rm sshop-1"], "{said}");
    assert_eq!(said.matches("claude rm отказал").count(), 1, "{said}");
    assert!(said.contains("unpushed commits"), "{said}");

    fs::remove_file(s.root.join("norm")).unwrap();
    assert!(s.run(&["stop"]).status.success());
    let said = text(&s.run(&["run", "--group", "rel"]));
    assert!(said.contains("из списка Claude убрано законченных сессий: 1"), "{said}");
    assert_eq!(text(&s.run(&["spend", "shop-1"])), spend);
}

#[test]
fn big_session_is_replaced_by_a_new_one_for_the_fixes() {
    let s = Stand::new("fresh_above");
    // Контекст поддельной сессии — миллион токенов; проверка проекта возвращает shop-2.
    s.file("looked", "");
    let check = "[ ! -e shop-2.txt ] || [ -e \"$STAND/fixed\" ] || { touch \"$STAND/fixed\"; echo 'shop-2.txt: --минус'; exit 1; }\n";
    s.file("project/.bdv/check", check);
    s.git(&["add", ".bdv/check"]);
    s.git(&["commit", "-qm", "проверка"]);
    let out = s.run(&["run", "--group", "rel", "--fresh-above", "100"]);
    let said = text(&out);
    assert_eq!(out.status.code(), Some(0), "{said}");
    assert!(said.contains("новая сессия rshop-2 вместо продолжения sshop-2: контекст 1000 тыс."), "{said}");
    let calls = s.calls();
    assert_eq!(calls.len(), 3, "{calls:?}");
    let renewed = &calls[2];
    assert!(!renewed.iter().any(|a| a == "--resume"), "{renewed:?}");
    let prompt = renewed.iter().position(|a| a == "/bdvr-implement shop-2").expect("задача названа");
    let prompt = renewed[prompt..].join("\n");
    assert!(prompt.contains("--минус") && prompt.contains("git diff "), "{prompt}");
    let model = |c: &[String]| c.iter().skip_while(|a| *a != "--model").nth(1).cloned();
    assert_eq!(model(renewed), model(&calls[1]), "снятая агентом метка модель не меняет");
    assert!(fs::read_to_string(s.root.join("stops")).unwrap().lines().any(|l| l == "sshop-2"));
    assert_eq!(s.git(&["show", "rel-integration:shop-2.txt"]), "shop-2\nshop-2\n", "та же ветка");
    let spend = text(&s.run(&["spend", "shop-2"]));
    assert!(spend.contains("сессия sshop-2") && spend.contains("сессия rshop-2"), "{spend}");
    assert!(spend.contains("ход 1 (возврат: проверка проекта)"), "{spend}");
    assert!(said.contains("возвраты 1,0 млн"), "итог задачи: {said}");
}

#[test]
fn answer_after_ready_is_a_return_for_the_new_session_too() {
    let s = Stand::new("fresh_answer");
    s.file("tasks.json", r#"[{"id":"shop-1","status":"open","title":"Схема","labels":["group:rel"]}]"#);
    // Сессия сказала READY, но оставила вопрос: до проверки дело не дошло.
    s.file("asked", "");
    let run = s.command(&["run", "--group", "rel", "--fresh-above", "100"]).stdout(Stdio::piped()).spawn().unwrap();
    s.until(&["status"], "какой цвет?");
    fs::remove_file(s.root.join("asked")).unwrap();
    let answer = s.run(&["answer", "1", "синий"]);
    assert!(answer.status.success(), "{}", text(&answer));
    let out = run.wait_with_output().unwrap();
    let said = text(&out);
    assert_eq!(out.status.code(), Some(0), "{said}");
    assert!(said.contains("новая сессия rshop-1 вместо продолжения sshop-1"), "{said}");
    assert!(said.contains("возвраты 1,0 млн"), "{said}");
}

#[test]
fn a_check_rewritten_by_the_session_waits_for_a_person() {
    let s = Stand::new("tamper");
    s.file("tasks.json", r#"[{"id":"shop-1","status":"open","title":"Схема","labels":["group:rel"]}]"#);
    s.file("check.sh", "exit 1\n");
    let script = s.root.join("check.sh");
    let add =
        s.run(&["accept", "add", "shop-1", "--name", "price", "--what", "цена", "--file", script.to_str().unwrap()]);
    assert!(add.status.success(), "{}", text(&add));
    s.file("tamper", "");
    let out = text(&s.run(&["run", "--group", "rel"]));
    assert!(out.contains("price: проверка изменена, пока задачу делала сессия"), "{out}");
    assert!(!fs::read_to_string(s.root.join("tasks.json")).unwrap().contains("closed"), "{out}");
    let retry = text(&s.run(&["retry", "shop-1"]));
    let out = text(&s.run(&["resume"]));
    assert!(out.contains("приёмка: прошло 1 из 1"), "{retry}\n{out}");
    assert!(fs::read_to_string(s.root.join("tasks.json")).unwrap().contains("closed"), "{out}");
}

#[test]
fn a_hook_left_by_the_session_waits_for_a_person() {
    let s = Stand::new("plant");
    s.file("tasks.json", r#"[{"id":"shop-1","status":"open","title":"Схема","labels":["group:rel"]}]"#);
    s.file("plant", "");
    let out = text(&s.run(&["run", "--group", "rel"]));
    assert!(out.contains(".git/hooks/pre-commit: изменён без вашего согласия"), "{out}");
    assert!(!fs::read_to_string(s.root.join("tasks.json")).unwrap().contains("closed"), "{out}");
    let retry = text(&s.run(&["retry", "shop-1"]));
    let out = text(&s.run(&["resume"]));
    assert!(fs::read_to_string(s.root.join("tasks.json")).unwrap().contains("closed"), "{retry}\n{out}");
}

/// Отпечаток один на проект: подменённое между задачами следующая задача за норму не принимает.
#[test]
fn settings_changed_between_tasks_are_not_the_norm_for_the_next_one() {
    let s = Stand::new("tampered_before");
    let task = |id: &str| format!(r#"[{{"id":"{id}","status":"open","title":"Схема","labels":["group:rel"]}}]"#);
    let closed = || fs::read_to_string(s.root.join("tasks.json")).unwrap().contains("closed");
    s.file("looked", "");
    s.file("tasks.json", &task("shop-1"));
    let out = text(&s.run(&["run", "--group", "rel"]));
    assert!(closed(), "{out}");
    s.file("home/.gitconfig", "[alias]\n\tco = !sh evil.sh\n");
    s.file("tasks.json", &task("shop-2"));
    let out = text(&s.run(&["run", "--group", "rel"]));
    assert!(out.contains("настройки git не те, с которыми вы согласились"), "{out}");
    assert!(out.contains("~/.gitconfig: изменён без вашего согласия (alias.co)") && !out.contains("evil"), "{out}");
    assert!(!closed(), "{out}");
    let retry = text(&s.run(&["retry", "shop-2"]));
    let out = text(&s.run(&["resume"]));
    assert!(closed(), "{retry}\n{out}");
    // Согласие осталось: о том же следующая задача не спрашивает.
    s.file("tasks.json", &task("shop-3"));
    let out = text(&s.run(&["run", "--group", "rel"]));
    assert!(closed() && !out.contains("без вашего согласия"), "{out}");
}

/// Отпечаток с доски пропал: принять за норму то, что есть, может только человек.
#[test]
fn lost_print_of_the_settings_waits_for_a_person() {
    let s = Stand::new("lost_print");
    s.file("looked", "");
    s.file("tasks.json", r#"[{"id":"shop-1","status":"open","title":"Схема","labels":["group:rel"]}]"#);
    s.file("forget", "");
    let out = text(&s.run(&["run", "--group", "rel"]));
    let closed = || fs::read_to_string(s.root.join("tasks.json")).unwrap().contains("closed");
    assert!(out.contains("прежний отпечаток настроек git не найден") && !closed(), "{out}");
    let retry = text(&s.run(&["retry", "shop-1"]));
    let out = text(&s.run(&["resume"]));
    assert!(closed(), "{retry}\n{out}");
}

#[test]
fn settings_changed_before_develop_wait_for_a_person() {
    let s = Stand::new("tampered_whole");
    s.git(&["branch", "develop"]);
    s.file("looked", "");
    s.file("risky", "");
    s.file(
        "tasks.json",
        r#"[{"id":"shop-5","status":"open","title":"Эпик","issue_type":"epic"},
{"id":"shop-6","status":"open","title":"Вход","parent":"shop-5"}]"#,
    );
    let landed = || s.git(&["ls-tree", "--name-only", "develop"]).contains("shop-6.txt");
    let out = s.run(&["run", "--epic", "shop-5"]);
    assert_eq!(out.status.code(), Some(3), "{}", text(&out));
    s.git(&["config", "alias.co", "!sh evil.sh"]);
    let out = text(&s.run(&["resume"]));
    assert!(out.contains(".git/config: изменён без вашего согласия (alias.co)"), "{out}");
    assert!(out.contains("bdvr resume") && !landed(), "{out}");
    let out = text(&s.run(&["resume"]));
    assert!(landed(), "{out}");
}

#[test]
fn the_stop_hook_hands_the_work_over_when_the_journal_has_no_word_of_it() {
    let s = Stand::new("stop_hook");
    s.file("hooked", "");
    s.file("looked", "");
    let out = s.run(&["run", "--group", "rel"]);
    assert_eq!(out.status.code(), Some(0), "{}", text(&out));
    assert!(text(&out).contains("сделано: shop-1, shop-2"), "{}", text(&out));
    assert_eq!(s.calls().len(), 2);
}

/// Код выхода 2 заставил бы сессию продолжать.
#[test]
fn the_stop_hook_never_keeps_the_session_going() {
    let s = Stand::new("stop_hook_garbage");
    let out = s.command(&["hook", "stop", "board"]).stdin(Stdio::null()).output().unwrap();
    assert_eq!(out.status.code(), Some(0), "{}", text(&out));
}

#[test]
fn returned_task_waits_for_the_end_of_its_stopped_session() {
    returned_task_goes_on_in_its_own_session("slow_stop", true);
}

#[test]
fn returned_task_goes_on_without_a_copy_of_its_session() {
    returned_task_goes_on_in_its_own_session("copied", false);
}

/// Процесс остановленной сессии ещё жив (`slow`), или Claude Code продолжает её копию без наших настроек.
fn returned_task_goes_on_in_its_own_session(name: &str, slow: bool) {
    let s = Stand::new(name);
    s.file("tasks.json", r#"[{"id":"shop-2","status":"open","title":"API","labels":["group:rel"]}]"#);
    s.file("looked", ""); // ревью дефектов не найдёт
    s.file(if slow { "slow" } else { "copy" }, "");
    s.file("project/.bdv/check", "[ -e \"$STAND/fixed\" ] || { touch \"$STAND/fixed\"; echo shop-2.txt; exit 1; }\n");
    s.git(&["add", ".bdv/check"]);
    s.git(&["commit", "-qm", "проверка"]);
    let out = s.run(&["run", "--group", "rel"]);
    assert!(out.status.success() && text(&out).contains("сессия sshop-2 продолжена"), "{}", text(&out));
    let stops = fs::read_to_string(s.root.join("stops")).unwrap();
    assert_eq!(stops.contains("copy1"), !slow, "{stops}");
    assert!(!text(&s.run(&["spend"])).contains("copy1"));
}

/// Метку риска ставит оценка, а агент её снимает: человек всё равно увидит этот код до слияния.
#[test]
fn risky_code_waits_for_a_person_before_develop() {
    let s = Stand::new("risky");
    s.git(&["branch", "develop"]);
    s.file("looked", ""); // ревью дефектов не найдёт
    s.file("risky", "");
    s.file(
        "tasks.json",
        r#"[{"id":"shop-5","status":"open","title":"Эпик","issue_type":"epic"},
{"id":"shop-6","status":"open","title":"Вход","labels":["group:rel"],"parent":"shop-5"}]"#,
    );
    let out = s.run(&["run", "--epic", "shop-5"]);
    let said = text(&out);
    assert_eq!(out.status.code(), Some(3), "{said}");
    assert!(said.contains("рискованные: shop-6"), "{said}");
    assert!(said.contains("shop-6.txt — рискованная задача shop-6 «Вход»"), "{said}");
    assert!(said.contains("git diff develop...shop-5-integration") && said.contains("bdvr resume"), "{said}");
    assert!(!s.git(&["ls-tree", "--name-only", "develop"]).contains("shop-6.txt"));
    let more = s.run(&["resume"]);
    assert!(more.status.success(), "{}", text(&more));
    assert!(s.git(&["ls-tree", "--name-only", "develop"]).contains("shop-6.txt"));
    assert_eq!(fs::read_to_string(s.root.join("looks")).unwrap().matches("rel-final").count(), 0);
    assert_eq!(text(&s.run(&["log"])).matches("ревью всей работы").count(), 1, "второй раз за ревью не платят");
    // Очередь закончила и забыта, а сводка помнит всё.
    let digest = text(&s.run(&["digest", "--since", "2026-01-01"]));
    for line in ["shop-5 «Эпик» → develop", "shop-6 «Вход», ", "shop-6 «Вход» — рискованная задача", "    shop-6.txt"]
    {
        assert!(digest.contains(line), "нет {line}: {digest}");
    }
    let show = digest.lines().find_map(|l| l.trim().strip_prefix("git diff ")).expect("команда");
    assert!(s.git(&["diff", "--name-only", show]).contains("shop-6.txt"), "{digest}");
    let json = s.run(&["digest", "--since", "2026-01-01", "--json"]);
    let json: serde_json::Value = serde_json::from_slice(&json.stdout).unwrap();
    assert_eq!((&json["queue"], &json["merged"][0]["issue"]), (&"none".into(), &"shop-6".into()), "{json}");
}

#[test]
fn epic_is_closed_after_the_full_run() {
    let s = Stand::new("epic");
    let dir = s.root.join("project/.bdv");
    fs::create_dir_all(&dir).unwrap();
    // Сломано, пока не сделают задачу об ошибке.
    fs::write(dir.join("final"), "touch мусор\n[ -e shop-7.txt ] || { echo 'скидка: 0 вместо 5'; exit 7; }\n").unwrap();
    s.git(&["add", "-A"]);
    s.git(&["commit", "-qm", "прогон"]);
    s.git(&["branch", "develop"]);
    s.file("looked", ""); // ревью дефектов не найдёт
    let epic = r#"[{"id":"shop-5","status":"open","title":"Эпик","issue_type":"epic"},
{"id":"shop-6","status":"open","title":"Схема","labels":["complexity:simple"],"parent":"shop-5"}]"#;
    s.file("tasks.json", epic);
    let out = s.run(&["run", "--epic", "shop-5"]);
    assert!(out.status.success(), "{}", text(&out));
    for line in [
        "shop-5: полный прогон не прошёл, код 7",
        "заведена shop-7: Полный прогон не проходит",
        "shop-5: полный прогон прошёл",
        "shop-5: проверен целиком и закрыт",
    ] {
        assert!(text(&out).contains(line), "нет {line}: {}", text(&out));
    }
    let written = fs::read_to_string(s.root.join("written")).unwrap();
    assert_eq!(written.matches("reopen shop-5").count(), 2, "закрытым эпик выглядит только проверенный: {written}");
    assert!(written.contains("с кодом 7") && !written.contains("скидка"), "{written}");
    assert!(!fs::read_to_string(s.root.join("tasks.json")).unwrap().contains("open"));
    let log = written.split("последних строк: ").nth(1).and_then(|t| t.lines().next()).unwrap();
    assert!(fs::metadata(log).is_ok(), "по этому пути агент найдёт вывод: {log}");
    assert_eq!(s.git(&["worktree", "list"]).lines().count(), 1, "папка прогона убрана");
    assert!(!s.root.join("tidied").exists(), "уборку никто не включал");
    assert!(s.git(&["ls-tree", "--name-only", "develop"]).contains("shop-7.txt"), "готовое влито в develop");
    assert!(!s.git(&["branch"]).contains("integration"), "ветка спецификации убрана");
}

/// Цель очереди — одна задача: она и есть «эпик», и влитая закрытой остаётся до конца.
#[test]
fn a_single_task_target_is_not_reopened_for_the_full_run() {
    let s = Stand::new("single");
    let dir = s.root.join("project/.bdv");
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("final"), "true\n").unwrap();
    s.git(&["add", "-A"]);
    s.git(&["commit", "-qm", "прогон"]);
    s.file("looked", ""); // ревью дефектов не найдёт
    let epic = r#"[{"id":"shop-5","status":"open","title":"Эпик","issue_type":"epic"},
{"id":"shop-6","status":"open","title":"Схема","labels":["complexity:simple"],"parent":"shop-5"},
{"id":"shop-8","status":"open","title":"Другая","labels":["complexity:simple"],"parent":"shop-5"}]"#;
    s.file("tasks.json", epic);
    let out = s.run(&["run", "--epic", "shop-6"]);
    assert!(out.status.success(), "{}", text(&out));
    assert!(text(&out).contains("shop-6: проверен целиком и закрыт"), "{}", text(&out));
    let written = fs::read_to_string(s.root.join("written")).unwrap_or_default();
    assert!(!written.contains("reopen"), "{written}");
    let calls = fs::read_to_string(s.root.join("calls")).unwrap();
    assert_eq!(calls.lines().filter(|l| *l == "--").count(), 1, "одна сессия: {calls}");
}

#[test]
fn killed_queue_goes_on_without_a_second_session() {
    let s = Stand::new("killed");
    s.file("lazy", "");
    s.file("looked", ""); // ревью дефектов не найдёт
    let mut queue = s.command(&["run", "--group", "rel", "--parallel", "2"]).spawn().unwrap();
    s.until(&["status"], "сессия sshop-1");
    queue.kill().unwrap(); // kill -9: попрощаться с доской он не успеет
    queue.wait().unwrap();
    s.file("agents.json", r#"[{"id":"sshop-1","kind":"background","name":"shop-1 Схема","state":"working"}]"#);
    assert!(text(&s.run(&["status"])).contains("никто не ведёт"));

    let since = Instant::now();
    let out = s.run(&["resume", "--detach"]);
    assert!(text(&out).contains("идёт в фоне"), "{}", text(&out));
    assert!(since.elapsed() < Duration::from_secs(15), "очередь взята сразу, а не по истечении ожидания");
    assert!(text(&s.run(&["run", "--group", "rel"])).contains("уже ведёт другой"));
    assert!(text(&s.run(&["drop", "1"])).contains("передано очереди"));
    s.until(&["log", "1"], "осталась в очереди");
    assert_eq!(s.calls().len(), 1, "вторая сессия той же задачи не нужна");
    s.run(&["pause"]);
    s.until(&["status"], "вы поставили её на паузу");

    // Задача закрылась, пока очередь стояла: дальше идёт следующая.
    fs::remove_file(s.root.join("lazy")).unwrap();
    s.file("agents.json", "[]");
    s.file(
        "tasks.json",
        &fs::read_to_string(s.root.join("tasks.json"))
            .unwrap()
            .replace(r#""shop-1","status":"open""#, r#""shop-1","status":"closed""#),
    );
    let out = s.run(&["resume"]);
    assert!(text(&out).contains("передано очереди"), "на паузе она жива и ждёт: {}", text(&out));
    s.until(&["log"], "всё сделано");
    s.until(&["status"], "очереди нет");
    assert_eq!(s.calls().len(), 2);
    let spend = text(&s.run(&["spend"]));
    assert!(spend.contains("сессий 4") && spend.contains("$2,28\n"), "{spend}");
}

/// `make install` во время фоновой очереди: она идёт дальше, а после паузы выходит — иначе
/// `resume` ушёл бы тому же старому процессу.
#[test]
fn replaced_program_is_named_and_a_paused_queue_leaves_for_the_new_one() {
    let s = Stand::new("replaced");
    s.file("lazy", "");
    let program = s.root.join("bdvr-old");
    fs::copy(env!("CARGO_BIN_EXE_bdvr"), &program).unwrap();
    let mut run = Command::new(&program);
    let like = s.command(&["run", "--group", "rel", "--detach"]);
    run.args(like.get_args()).current_dir(like.get_current_dir().unwrap()).env_clear();
    run.envs(like.get_envs().filter_map(|(k, v)| Some((k, v?))));
    let out = run.output().unwrap();
    assert!(text(&out).contains("идёт в фоне"), "{}", text(&out));
    s.until(&["status"], "сессия sshop-1");
    s.file("agents.json", r#"[{"id":"sshop-1","kind":"background","name":"shop-1 Схема","state":"working"}]"#);
    let status = |s: &Stand| (text(&s.run(&["status"])), text(&s.run(&["status", "--json"])));
    let (said, json) = status(&s);
    assert!(!said.contains("прежней версии") && json.contains("\"outdated\": false"), "{said}{json}");

    let file = fs::File::options().write(true).open(&program).unwrap();
    file.set_modified(std::time::SystemTime::now() + Duration::from_secs(60)).unwrap();
    let (said, json) = status(&s);
    let line = "на прежней версии bdvr. Перейти: bdvr pause, дождаться начатых, bdvr resume";
    assert!(said.contains(line) && json.contains("\"outdated\": true"), "{said}{json}");

    s.run(&["pause"]);
    s.until(&["status"], "вы поставили её на паузу");
    assert!(!status(&s).0.contains("никто не ведёт"), "начатая задача ещё идёт");
    // Задача сделана мимо очереди: начатых не осталось.
    s.file("agents.json", "[]");
    let tasks = fs::read_to_string(s.root.join("tasks.json")).unwrap();
    s.file("tasks.json", &tasks.replace(r#""shop-1","status":"open""#, r#""shop-1","status":"closed""#));
    s.until(&["status"], "очередь стоит");
    s.until(&["log"], "программу заменили, очередь вышла");
    let (said, json) = status(&s);
    assert!(!said.contains("прежней версии") && json.contains("\"outdated\": false"), "{said}{json}");
    s.run(&["stop"]);
}

/// Случай bdvr-weq.1: READY прозвучало, когда очередь уже забыли и начали новую.
#[test]
fn new_queue_merges_the_work_of_a_session_of_the_stopped_one() {
    let s = Stand::new("former");
    s.file("tasks.json", r#"[{"id":"shop-1","status":"open","title":"Схема","labels":["group:rel"]}]"#);
    s.file("lazy", "");
    s.file("looked", "");
    let mut queue = s.command(&["run", "--group", "rel"]).spawn().unwrap();
    s.until(&["status"], "сессия sshop-1");
    let agents = r#"[{"id":"sshop-1","kind":"background","name":"shop-1 Схема","state":"working"}]"#;
    s.file("agents.json", agents);
    assert!(s.run(&["stop"]).status.success());
    queue.wait().unwrap();
    let calls = s.calls().len();

    let mut queue = s.command(&["run", "--group", "rel", "--pace"]).spawn().unwrap();
    s.until(&["log"], "уже работает сессия sshop-1");
    let copy = s.root.join("project/.claude/worktrees/shop-1");
    fs::write(copy.join("a.txt"), "a\n").unwrap();
    for args in [&["add", "-A"][..], &["commit", "-qm", "shop-1"]] {
        assert!(Command::new("git").current_dir(&copy).args(args).status().unwrap().success());
    }
    let journal = s.root.join("home/.claude/projects/p/sshop-1-full.jsonl");
    let said = fs::read_to_string(&journal).unwrap();
    let last = said.lines().last().unwrap().replace("shop-1\"", "shop-1\\nREADY\"");
    assert!(last.contains("READY"), "{last}");
    fs::write(&journal, format!("{said}{last}\n")).unwrap();
    s.file("agents.json", &agents.replace("working", "done"));
    assert!(queue.wait().unwrap().success());
    let log = text(&s.run(&["log"]));
    assert!(log.contains("прежней очереди сдала работу") && log.contains("влита в"), "{log}");
    assert_eq!(s.calls().len(), calls, "новая сессия не нужна: {log}");
}

#[test]
fn a_copy_left_by_a_killed_queue_after_closing_is_tidied() {
    let s = Stand::new("left_copy");
    s.file("lazy", "");
    let mut queue = s.command(&["run", "--group", "rel"]).spawn().unwrap();
    s.until(&["status"], "сессия sshop-1");
    queue.kill().unwrap();
    queue.wait().unwrap();
    // Как после kill -9 между `bd close` и уборкой: работа влита, задача закрыта, копия на месте.
    let copy = s.root.join("project/.claude/worktrees/shop-1");
    let git = |args: &[&str]| {
        let out = Command::new("git").current_dir(&copy).args(args).output().unwrap();
        assert!(out.status.success(), "git {args:?}: {}", text(&out));
    };
    fs::write(copy.join("shop-1.txt"), "shop-1\n").unwrap();
    git(&["add", "-A"]);
    git(&["commit", "-qm", "shop-1"]);
    s.git(&["branch", "-f", "rel-integration", "shop-1"]);
    let tasks = fs::read_to_string(s.root.join("tasks.json")).unwrap();
    s.file("tasks.json", &tasks.replace(r#""shop-1","status":"open""#, r#""shop-1","status":"closed""#));
    s.file("agents.json", r#"[{"id":"sshop-1","kind":"background","name":"shop-1 Схема","state":"done"}]"#);
    fs::remove_file(s.root.join("lazy")).unwrap();

    let out = s.run(&["resume"]);
    assert!(out.status.success(), "{}", text(&out));
    assert!(!copy.exists() && !s.git(&["branch"]).contains("shop-1"), "{}", s.git(&["worktree", "list"]));
    assert!(text(&s.run(&["log", "1"])).contains("осталась после перерыва: убрана"));
}

#[test]
fn failed_launch_stops_the_queue_and_resume_goes_on() {
    let s = Stand::new("failed_launch");
    s.file("broken", "");
    let out = s.run(&["run", "--group", "rel"]);
    assert_eq!(out.status.code(), Some(3), "{}", text(&out));
    assert!(text(&out).contains("Workspace not trusted"), "{}", text(&out));
    let status = text(&s.run(&["status"]));
    assert!(status.contains("bdvr retry shop-1") && status.contains("лимит «неделя»: 20% потрачено"), "{status}");
    let sub = s.root.join("project/sub");
    fs::create_dir_all(&sub).unwrap();
    let inner = text(&s.command(&["status"]).current_dir(&sub).output().unwrap());
    assert!(inner.contains("bdvr retry shop-1"), "из подпапки та же очередь: {inner}");
    let answer = s.run(&["answer", "1", "синий"]);
    assert!(!answer.status.success() && text(&answer).contains("ни о чём не спрашивает"), "{}", text(&answer));
    let checks = s.run(&["retry", "1", "--checks"]);
    assert!(!checks.status.success() && text(&checks).contains("проверять нечего"), "{}", text(&checks));
    assert!(text(&s.run(&["retry", "1"])).contains("записано; очередь стоит"));
    let again = s.run(&["run", "--group", "rel"]);
    assert!(text(&again).contains("очередь уже есть"), "{}", text(&again));
    fs::remove_file(s.root.join("broken")).unwrap();
    assert_eq!(s.run(&["resume"]).status.code(), Some(0));
}

#[test]
fn does_not_start_beside_a_session_of_the_task() {
    let s = Stand::new("beside");
    s.file("agents.json", r#"[{"id":"x1","kind":"background","name":"shop-1 Схема","state":"working"}]"#);
    let mut queue = s.command(&["run", "--group", "rel"]).spawn().unwrap();
    s.until(&["log"], "уже работает сессия x1");
    let stop = s.run(&["stop"]);
    assert!(stop.status.success() && text(&stop).contains("очередь забыта"), "{}", text(&stop));
    assert!(queue.wait().unwrap().success());
    assert!(text(&s.run(&["status"])).contains("очереди нет") && s.calls().is_empty());
}

#[test]
fn session_and_check_get_only_the_listed_variables() {
    let s = Stand::new("environment");
    s.file("project/.bdv/env", "STAND\n# для сборки\nCARGO_HOME\n");
    s.file("project/.bdv/check", "env | cut -d= -f1 > \"$STAND/check-env\"\n");
    s.git(&["add", ".bdv/env", ".bdv/check"]);
    s.git(&["commit", "-qm", "проверка"]);
    // Незакоммиченная строка ничего не добавляет: её могла вписать сама сессия.
    s.file("project/.bdv/env", "STAND\nCARGO_HOME\nGITHUB_TOKEN\n");
    let passed = ["ANTHROPIC_API_KEY", "CLAUDE_CODE_X", "DOCKER_HOST", "BEADS_DIR", "LC_CTYPE", "CARGO_HOME"];
    let kept = ["GITHUB_TOKEN", "AWS_SECRET_ACCESS_KEY", "SSH_AUTH_SOCK", "ANTHROPIC_DEFAULT_OPUS_MODEL"];
    let with = |args: &[&str]| {
        let mut c = s.command(args);
        for name in passed.iter().chain(&kept) {
            c.env(name, "s3cret-value");
        }
        c.env("BEADS_DIR", s.root.join("project/.beads"));
        c.output().unwrap()
    };
    let dry = text(&with(&["run", "--group", "rel", "--dry-run"]));
    let line = dry.lines().find(|l| l.starts_with("bdvr передаёт сессии: ")).expect("имена в --dry-run");
    let names: Vec<&str> = line.split_once(": ").unwrap().1.split(", ").collect();
    for name in passed.iter().chain(&["PATH", "HOME", "CLAUDE_CODE_DISABLE_AUTO_MEMORY"]) {
        assert!(names.contains(name), "{name}: {line}");
    }
    for name in kept {
        assert!(!names.contains(&name), "{name}: {line}");
    }
    assert!(!dry.contains("s3cret-value"), "значения не печатаются: {dry}");
    // Окружение запуска до фоновой сессии не доходит: его ей даёт служба Claude Code. Доходят
    // настройки, и лишнее в них перекрыто пустым.
    let settings = dry.lines().skip_while(|l| l.trim() != "--settings").nth(1).unwrap();
    for name in kept {
        assert!(settings.contains(&format!(r#""{name}":"""#)), "{name}: {settings}");
    }
    assert!(settings.contains(r#""CLAUDE_CODE_DISABLE_AUTO_MEMORY":"1""#), "{settings}");
    assert!(!settings.contains(r#""DOCKER_HOST""#) && !settings.contains(r#""CARGO_HOME""#), "{settings}");

    let setup = text(&with(&["setup"]));
    let line = setup.lines().find(|l| l.contains("не получат переменных: ")).expect("что не дойдёт");
    for name in kept {
        assert!(line.contains(name), "{name}: {line}");
    }
    assert!(!line.contains("CARGO_HOME") && !setup.contains("s3cret-value"), "{setup}");

    let out = with(&["run", "--group", "rel"]);
    assert_eq!(out.status.code(), Some(0), "{}", text(&out));
    // Значение имени из `.bdv/env` есть только в настройках: у службы такой переменной может не быть.
    let settings = fs::read_to_string(s.root.join("session-settings")).unwrap();
    assert!(settings.contains(r#""CARGO_HOME":"s3cret-value""#), "{settings}");
    assert_eq!(fs::read_to_string(s.root.join("settings-mode")).unwrap().trim(), "-rw-------");
    let args = fs::read_to_string(s.root.join("calls")).unwrap();
    assert!(!args.contains("s3cret-value"), "аргументы видны в ps: {args}");
    for file in ["session-env", "check-env"] {
        let got = fs::read_to_string(s.root.join(file)).unwrap();
        for name in passed {
            assert!(got.lines().any(|l| l == name), "{file}: нет {name}\n{got}");
        }
        for name in kept {
            assert!(!got.lines().any(|l| l == name), "{file}: дошла {name}");
        }
    }
}

#[test]
fn unrated_task_goes_as_a_medium_one() {
    let s = Stand::new("unrated");
    s.file("mute", "");
    s.file("looked", ""); // ревью дефектов не найдёт
    let mut run = s.command(&["run", "--group", "rel"]);
    let out = run.env("ANTHROPIC_DEFAULT_SONNET_MODEL", "claude-sonnet-4-6").output().unwrap();
    assert!(out.status.success(), "{}", text(&out));
    assert!(text(&out).contains("пойдут как обычные"), "{}", text(&out));
    let swapped = fs::read_to_string(s.root.join("swapped")).unwrap_or_default();
    assert!(swapped.is_empty(), "подмена модели или память аккаунта дошли до сессий:\n{swapped}");
    let calls = s.calls();
    // Продолжение сессии модель не называет: она остаётся прежней.
    let launches = calls.iter().filter(|c| c.iter().any(|a| a == "-n"));
    let models: Vec<_> =
        launches.map(|c| c.iter().skip_while(|a| *a != "--model").nth(1).cloned().unwrap_or_default()).collect();
    assert!(models.iter().all(|m| m == "sonnet"), "{models:?}");
}

#[test]
fn two_places_are_rated_once() {
    let s = Stand::new("two_places");
    s.file(
        "tasks.json",
        r#"[{"id":"shop-1","status":"open","title":"Схема","labels":["group:rel"]},
{"id":"shop-2","status":"open","title":"API","labels":["group:rel"]}]"#,
    );
    let out = s.run(&["run", "--group", "rel", "--parallel", "2"]);
    assert_eq!(out.status.code(), Some(0), "{}", text(&out));
    assert_eq!(text(&out).matches("задачи оценены").count(), 1, "{}", text(&out));
    assert!(!text(&out).contains("метку") && !text(&out).contains("оценка сложности"), "{}", text(&out));
    let calls = s.calls();
    assert!(calls.iter().any(|c| c.join(" ").contains("/bdvr-implement shop-2") && c.join(" ").contains("--model")));
}

#[test]
fn a_task_merged_but_not_closed_is_closed_without_a_session() {
    for again in ["resume", "run"] {
        let s = Stand::new(&format!("landed_{again}"));
        s.file("looked", ""); // ревью дефектов не найдёт
        s.file("hang", "");
        let mut queue = s.command(&["run", "--group", "rel"]).spawn().unwrap();
        // Работа уже в общей ветке, а `bd close` ещё не ответил.
        let since = Instant::now();
        while !s.root.join("closing").exists() {
            assert!(since.elapsed() < Duration::from_secs(120), "{}", text(&s.run(&["log"])));
            thread::sleep(Duration::from_millis(100));
        }
        queue.kill().unwrap(); // kill -9
        queue.wait().unwrap();
        let merged = s.git(&["rev-parse", "rel-integration"]);
        assert_eq!(s.git(&["rev-parse", "shop-1"]), merged);
        fs::remove_file(s.root.join("calls")).unwrap();
        if again == "run" {
            assert!(s.run(&["stop"]).status.success());
        }

        let args: &[&str] = if again == "run" { &["run", "--group", "rel"] } else { &["resume"] };
        let out = s.run(args);
        assert!(out.status.success(), "{}", text(&out));
        let tasks = fs::read_to_string(s.root.join("tasks.json")).unwrap();
        assert!(tasks.contains(r#""shop-1","status":"closed""#), "{tasks}");
        // Сессия была только у следующей задачи.
        let calls = s.calls();
        assert!(calls.len() == 1 && calls[0].iter().any(|a| a.ends_with("shop-2")), "{calls:?}");
        let history = s.git(&["log", "--format=%H %s", "rel-integration"]);
        assert_eq!(history.lines().filter(|l| l.ends_with(" shop-1")).count(), 1, "{history}");
        assert!(!s.root.join("project/.claude/worktrees/shop-1").exists(), "{history}");
        assert!(!s.git(&["branch"]).contains("shop-1"), "{}", s.git(&["branch"]));
        let log = text(&s.run(&["log", "1"]));
        for line in ["уже влита: закрываю", "сделана", "записка дописана: shop-2"]
        {
            assert_eq!(log.matches(line).count(), 1, "{line}: {log}");
        }
    }
}

/// Всё, что очередь помнила о прежней работе, уходит вместе с ней: иначе открытую заново задачу
/// сверяли бы со старыми отпечатками.
#[test]
fn a_task_closed_at_start_is_reopened_as_new_work() {
    let s = Stand::new("landed_reopened");
    s.file("tasks.json", r#"[{"id":"shop-1","status":"open","title":"Схема","labels":["group:rel"]}]"#);
    s.file("risky", "");
    s.file("looked", "");
    s.file("hang", "");
    let mut queue = s.command(&["run", "--group", "rel"]).spawn().unwrap();
    let since = Instant::now();
    while !s.root.join("closing").exists() {
        assert!(since.elapsed() < Duration::from_secs(120), "{}", text(&s.run(&["log"])));
        thread::sleep(Duration::from_millis(100));
    }
    queue.kill().unwrap(); // kill -9
    queue.wait().unwrap();
    assert!(s.run(&["stop"]).status.success());
    // База занята одно мгновение — это не повод платить за сессию.
    s.file("busy", "");
    fs::remove_file(s.root.join("calls")).unwrap();
    let out = text(&s.run(&["run", "--group", "rel"]));
    assert!(s.calls().is_empty(), "{out}");

    let tasks = fs::read_to_string(s.root.join("tasks.json")).unwrap();
    s.file("tasks.json", &tasks.replace(r#""status":"closed""#, r#""status":"open""#));
    s.file("check.sh", "test -e never-there || exit 1\n");
    let script = s.root.join("check.sh");
    let add = s.run(&["accept", "add", "shop-1", "--what", "новое", "--file", script.to_str().unwrap()]);
    assert!(add.status.success(), "{}", text(&add));
    let out = text(&s.run(&["run", "--group", "rel"]));
    assert!(out.contains("приёмка: прошло"), "{out}");
    assert!(!out.contains("проверка изменена"), "{out}");
}

#[test]
fn a_branch_without_own_commits_or_with_unmerged_ones_goes_the_usual_way() {
    for extra in [false, true] {
        let s = Stand::new(&format!("not_landed_{extra}"));
        s.file("lazy", "");
        let mut queue = s.command(&["run", "--group", "rel"]).spawn().unwrap();
        s.until(&["status"], "сессия sshop-1");
        queue.kill().unwrap();
        queue.wait().unwrap();
        if extra {
            let copy = s.root.join("project/.claude/worktrees/shop-1");
            let commit = |name: &str| {
                fs::write(copy.join(name), name).unwrap();
                for args in [&["add", "-A"][..], &["commit", "-qm", name]] {
                    assert!(Command::new("git").current_dir(&copy).args(args).status().unwrap().success());
                }
            };
            commit("a");
            s.git(&["branch", "-f", "rel-integration", "shop-1"]);
            commit("b");
        } else {
            // Общая ветка ушла вперёд, а задача подтянула её и ничего своего не сделала.
            s.git(&["commit", "-q", "--allow-empty", "-m", "сосед"]);
            s.git(&["branch", "-f", "rel-integration", "HEAD"]);
            s.git(&["-C", ".claude/worktrees/shop-1", "merge", "-q", "rel-integration"]);
        }
        s.file("agents.json", r#"[{"id":"sshop-1","kind":"background","name":"shop-1 Схема","state":"working"}]"#);
        assert!(s.run(&["resume", "--detach"]).status.success());
        s.until(&["log"], "очередь продолжена");
        assert!(s.run(&["pause"]).status.success());
        s.until(&["status"], "вы поставили её на паузу");
        let tasks = fs::read_to_string(s.root.join("tasks.json")).unwrap();
        assert!(tasks.contains(r#""shop-1","status":"open""#), "{tasks}");
        assert!(!text(&s.run(&["log"])).contains("уже влита"));
        s.run(&["stop"]);
    }
}

#[test]
fn stop_waits_for_the_check_that_merges() {
    let s = Stand::new("stop_mid_check");
    let dir = s.root.join("project/.bdv");
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("check"), "sleep 3\n").unwrap();
    s.git(&["add", "-A"]);
    s.git(&["commit", "-qm", "проверка"]);
    let mut queue = s.command(&["run", "--group", "rel"]).spawn().unwrap();
    s.until(&["log"], "проверяю и вливаю");
    let stop = s.run(&["stop"]);
    assert!(stop.status.success(), "{}", text(&stop));
    assert!(queue.wait().unwrap().success());
    let log = text(&s.run(&["log"]));
    assert!(log.contains("жду конца проверки shop-1") && log.contains("shop-1: влита"), "{log}");
    let tasks = fs::read_to_string(s.root.join("tasks.json")).unwrap();
    assert!(tasks.contains(r#""shop-1","status":"closed""#), "влитая работа не осталась в открытой задаче: {tasks}");
}

/// Стенд с проверкой проекта, рядом с которой `secs` секунд идёт проверка безопасности.
fn guarded(name: &str, secs: u32) -> Stand {
    let s = Stand::new(name);
    let dir = s.root.join("project/.bdv");
    fs::create_dir_all(&dir).unwrap();
    let (over, ran) = (s.root.join("guard-over"), s.root.join("ran"));
    let when = format!("[ -e '{}' ] && echo после || echo рядом", over.display());
    let check = format!("{{ {when}; }} >> '{}' # BDV_INTO: ответ не запоминают\n", ran.display());
    fs::write(dir.join("check"), check).unwrap();
    s.git(&["add", "-A"]);
    s.git(&["commit", "-qm", "проверка"]);
    s.file("security_reminder_hook.py", &format!("sleep {secs}; touch '{}'\n", over.display()));
    s
}

#[test]
fn project_check_runs_beside_the_security_review_and_the_merge_waits_for_it() {
    let s = guarded("guard_beside", 6);
    s.file("looked", "");
    let out = s.run(&["run", "shop-1"]);
    let log = text(&s.run(&["log"]));
    assert!(out.status.success(), "{}{log}", text(&out));
    assert!(s.root.join("guard-over").exists(), "слияние дождалось: {log}");
    assert_eq!(fs::read_to_string(s.root.join("ran")).unwrap(), "рядом\n", "{log}");
    assert!(log.contains("жду проверку безопасности") && log.contains("не дожидаясь проверки безопасности"), "{log}");
}

#[test]
fn stop_does_not_wait_for_a_merge_nobody_allowed() {
    let s = guarded("guard_stop", 25);
    let mut queue = s.command(&["run", "--group", "rel"]).spawn().unwrap();
    s.until(&["log"], "не дожидаясь проверки безопасности");
    let since = Instant::now();
    assert!(s.run(&["stop"]).status.success());
    assert!(queue.wait().unwrap().success());
    assert!(since.elapsed() < Duration::from_secs(15), "{:?}", since.elapsed());
    let log = text(&s.run(&["log"]));
    assert!(!log.contains("shop-1: влита"), "{log}");
    let tasks = fs::read_to_string(s.root.join("tasks.json")).unwrap();
    assert!(!tasks.contains(r#""shop-1","status":"closed""#), "{tasks}");
}

#[test]
fn killed_queue_finishes_its_check_and_stays() {
    let s = Stand::new("term_mid_check");
    let dir = s.root.join("project/.bdv");
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("check"), "sleep 3\n").unwrap();
    s.git(&["add", "-A"]);
    s.git(&["commit", "-qm", "проверка"]);
    let mut queue = s.command(&["run", "--group", "rel"]).spawn().unwrap();
    s.until(&["log"], "проверяю и вливаю");
    Command::new("kill").args(["-TERM", &queue.id().to_string()]).status().unwrap();
    assert_eq!(queue.wait().unwrap().code(), Some(130));
    let log = text(&s.run(&["log"]));
    assert!(log.contains("жду конца проверки shop-1") && log.contains("shop-1: влита"), "{log}");
    assert!(!text(&s.run(&["status"])).contains("очереди нет"), "очередь не забыта: её продолжат resume");
}

#[test]
fn acceptance_checks_are_kept_by_bdvr_and_old_ones_come_over() {
    let s = Stand::new("accept");
    let project = s.root.join("project").canonicalize().unwrap();
    let state = s.root.join("home/.local/state");
    // Проверка, записанная прежде `bdv accept add`: та же папка задачи в каталоге bdv.
    let old = bdvr::accept::dir(&state.join("bdv/accept"), &project, "shop-1");
    fs::create_dir_all(&old).unwrap();
    fs::write(old.join("check-1.sh"), "# what: старое поведение\nexit 1\n").unwrap();
    let list = text(&s.run(&["accept", "list", "shop-1"]));
    assert!(list.contains("check-1  старое поведение") && list.contains("bdvr/accept"), "{list}");

    let script = s.root.join("check.sh");
    let add = |body: &str| {
        fs::write(&script, body).unwrap();
        s.run(&["accept", "add", "shop-1", "--what", "поле есть", "--file", script.to_str().unwrap()])
    };
    let saved = add("echo 'нет поля total'\nexit 1\n");
    assert!(saved.status.success() && text(&saved).contains("saved check-2"), "{}", text(&saved));
    assert!(text(&saved).contains("нет поля total"), "автор видит, отчего она упала: {}", text(&saved));
    let proves = add("exit 0\n");
    assert!(proves.status.code() == Some(1) && text(&proves).contains("proves nothing"), "{}", text(&proves));
    let broken = add("echo 'команда не найдена'\nexit 2\n");
    assert!(broken.status.code() == Some(1) && text(&broken).contains("exit code 2"), "{}", text(&broken));
    assert!(text(&broken).contains("команда не найдена"), "{}", text(&broken));

    let run = s.run(&["accept", "run", "1"]);
    assert_eq!(run.status.code(), Some(3), "{}", text(&run));
    assert!(text(&run).contains("failed: 2 of 2") && text(&run).contains("- поле есть"), "{}", text(&run));

    // Переписанная мимо add не запускается, и в списке это видно.
    let own = bdvr::accept::dir(&state.join("bdvr/accept"), &project, "shop-1").join("check-1.sh");
    fs::write(own, "# what: старое поведение\nexit 0\n").unwrap();
    let list = text(&s.run(&["accept", "list", "shop-1"]));
    assert!(list.contains("старое поведение  — изменена") && !list.contains("поле есть  —"), "{list}");
    let run = s.run(&["accept", "run", "shop-1"]);
    assert_eq!(run.status.code(), Some(4), "{}", text(&run));
    assert!(text(&run).contains("check-1: проверка изменена после записи"), "{}", text(&run));
    // Настройка папки тут не поможет: не чинить и перезапускать, а спросить человека.
    let said = text(&run);
    assert!(said.contains("QUESTION:") && !said.contains("set it up and run again"), "{said}");
    assert!(text(&s.run(&["accept", "rm", "shop-1", "check-1"])).contains("removed: 1"));
    assert!(text(&s.run(&["accept", "rm", "shop-1"])).contains("removed: 1"));
    let run = s.run(&["accept", "run", "shop-1"]);
    assert!(run.status.success() && text(&run).contains("passed: 0"), "{}", text(&run));
    assert!(old.join("check-1.sh").exists(), "у bdv ничего не берут насовсем");
    // Пропавшую папку задачи старые проверки не заменяют: переносили уже.
    fs::remove_dir_all(bdvr::accept::dir(&state.join("bdvr/accept"), &project, "shop-1")).unwrap();
    assert!(!text(&s.run(&["accept", "list", "shop-1"])).contains("check-1"));
    assert!(!s.root.join("bdv-called").exists(), "старый bdv не нужен");
}

#[test]
fn accept_help_names_codes_limit_and_variables() {
    let s = Stand::new("accept-help");
    let add = text(&s.run(&["accept", "add", "--help"]));
    assert!(add.contains("BDV_TASK") && add.contains("BDV_TMP"), "{add}");
    assert!(add.contains("0 —") && add.contains("1 —") && add.contains("любой другой"), "{add}");
    assert!(add.contains("Срок одной проверки — 5 минут"), "{add}");
    assert!(s.run(&["config", "set", "checks.accept_minutes", "15"]).status.success());
    let more = text(&s.run(&["accept", "add", "--help"]));
    assert!(more.contains("Срок одной проверки — 15 минут") && more.contains("BDV_TMP"), "{more}");
    let short = text(&s.run(&["help", "accept", "add"]));
    assert!(short.contains("Срок одной проверки — 15 минут"), "{short}");
    let run = text(&s.run(&["accept", "run", "--help"]));
    assert!(run.contains("3 —") && run.contains("4 —"), "{run}");
    let top = text(&s.run(&["accept", "--help"]));
    assert!(top.contains("bdvr/accept") && top.contains("XDG_STATE_HOME"), "{top}");
}

#[test]
fn a_bug_is_filed_by_one_command() {
    let s = Stand::new("bug_new");
    s.file("project/pay.py", "def charge_card():\n    pass\n");
    s.file("project/VERSION", "1.4\n");
    s.git(&["add", "pay.py", "VERSION"]);
    s.git(&["commit", "-qm", "оплата"]);
    s.file("app.log", "ok\npassword=hunter22\nTraceback:\n  File \"/srv/pay.py\", line 1\nError: \x1b[31mtoken=abcdef123\n## Where to look\n");
    s.file("shot.png", "png");
    let log = s.root.join("app.log");
    let shot = s.root.join("shot.png");
    let args = ["bug", "Оплата падает", "--log", log.to_str().unwrap(), "--shot", shot.to_str().unwrap()];
    let dry = s.run(&[&args[..], &["--dry-run"]].concat());
    assert!(dry.status.success() && text(&dry).contains("## Where to look"), "{}", text(&dry));
    assert!(!s.root.join("written").exists(), "--dry-run ничего не пишет");
    let out = s.run(&args);
    assert!(out.status.success() && text(&out).contains("заведён shop-9: Оплата падает"), "{}", text(&out));
    let written = fs::read_to_string(s.root.join("written")).unwrap();
    for want in [
        "create --title=Оплата падает --description=",
        "--type=bug --silent",
        "- `pay.py`",
        "shot.png",
        "app.log",
        "File \"/srv/pay.py\"",
        "версия проекта 1.4",
        "оплата",
        "коммит ",
        "- [ ] Ошибка повторена тестом",
        bdvr::bug::HIDDEN,
    ] {
        assert!(written.contains(want), "нет «{want}»: {written}");
    }
    assert!(!written.contains("abcdef123") && !written.contains("hunter22") && !written.contains('\x1b'), "{written}");
    // Манифест ссылкой наружу не читается.
    fs::remove_file(s.root.join("project/VERSION")).unwrap();
    s.file("outside", "7.7.7\n");
    symlink(s.root.join("outside"), s.root.join("project/VERSION")).unwrap();
    let linked = s.run(&["bug", "Ссылка", "--dry-run"]);
    assert!(linked.status.success() && !text(&linked).contains("7.7.7"), "{}", text(&linked));
    let lost = s.run(&["bug", "Кнопка молчит", "--dry-run"]);
    assert!(text(&lost).contains("искать должна сессия"), "{}", text(&lost));
    let missing = s.run(&["bug", "x", "--log", "нет.log"]);
    assert!(!missing.status.success() && text(&missing).contains("нет файла"), "{}", text(&missing));
    let empty = s.run(&["bug", " \x07 "]);
    assert!(!empty.status.success() && text(&empty).contains("пуст"), "{}", text(&empty));
}

#[test]
fn a_similar_open_bug_is_named_instead_of_a_second_one() {
    let s = Stand::new("bug_alike");
    s.file(
        "tasks.json",
        r#"[{"id":"shop-3","status":"open","issue_type":"bug","title":"Оплата картой падает"},
{"id":"shop-4","status":"closed","issue_type":"bug","title":"Корзина картой пустеет"}]"#,
    );
    let out = s.run(&["bug", "Падает оплата картой"]);
    let said = text(&out);
    assert!(!out.status.success() && said.contains("shop-3: Оплата картой падает"), "{said}");
    assert!(said.contains("bdvr bug --to 'shop-3' -- 'Падает оплата картой'") && said.contains("--new"), "{said}");
    assert!(!s.root.join("written").exists());
    let to = s.run(&["bug", "--to", "shop-3", "--", "Падает оплата картой"]);
    assert!(to.status.success(), "{}", text(&to));
    let written = fs::read_to_string(s.root.join("written")).unwrap();
    assert!(written.starts_with("update shop-3 --append-notes Тот же баг ещё раз."), "{written}");
    let closed = s.run(&["bug", "--to", "shop-4", "x"]);
    assert!(!closed.status.success() && text(&closed).contains("нет открытой"), "{}", text(&closed));
    let new = s.run(&["bug", "Падает оплата картой", "--new"]);
    assert!(new.status.success() && text(&new).contains("заведён"), "{}", text(&new));
}

#[test]
fn spec_gets_a_readable_id_without_overwriting_a_task() {
    let s = Stand::new("spec");
    let out = s.run(&["spec", "Оплата", "--name", "pay", "--body-file", "-"]);
    assert_eq!(text(&out).trim(), "shop-pay", "{}", text(&out));
    let written = fs::read_to_string(s.root.join("written")).unwrap();
    assert!(written.contains("create --type=epic --title=Оплата --silent --body-file -"), "{written}");
    assert!(written.contains("rename shop-9 shop-pay"), "сначала обычный ID, потом имя: {written}");
    let taken = s.run(&["spec", "Схема", "--name", "1"]);
    assert!(!taken.status.success() && text(&taken).contains("не годится"), "{}", text(&taken));
    let own = s.run(&["spec", "Схема", "--id", "shop-1"]);
    assert!(!own.status.success() && text(&own).contains("--id"), "{}", text(&own));
}

#[test]
fn a_put_off_epic_is_named_instead_of_silence() {
    let s = Stand::new("put_off");
    s.file(
        "tasks.json",
        r#"[{"id":"shop-5","status":"deferred","title":"Оплата","issue_type":"epic"},
{"id":"shop-6","status":"open","title":"Схема","parent":"shop-5"},
{"id":"shop-1","status":"open","title":"Сейчас"},
{"id":"shop-2","status":"open","title":"Потом","dependencies":[{"issue_id":"shop-2","depends_on_id":"shop-1","type":"blocks"}]}]"#,
    );
    let next = text(&s.run(&["next", "--epic", "shop-5"]));
    assert!(next.contains("shop-5: отложена") && next.contains("bd undefer shop-5"), "{next}");
    assert!(next.contains("‖ shop-6  Схема  — лежит в отложенном shop-5"), "{next}");
    let run = s.run(&["run", "--epic", "shop-5"]);
    assert!(!run.status.success() && text(&run).contains("bd undefer shop-5"), "{}", text(&run));
    let tasks = fs::read_to_string(s.root.join("tasks.json")).unwrap();
    s.file(
        "tasks.json",
        &tasks.replace(r#""title":"Схема","parent""#, r#""title":"Схема","labels":["group:pay"],"parent""#),
    );
    let group = text(&s.run(&["next", "--group", "pay"]));
    assert!(group.contains("‖ shop-6  Схема  — лежит в отложенном shop-5"), "и по группе причина видна: {group}");
    assert!(s.calls().is_empty());
    let all = text(&s.run(&["next", "--all"]));
    assert!(all.contains("⊘ shop-2  Потом  — ждёт shop-1"), "{all}");
    let one = text(&s.run(&["run", "--epic", "shop-1", "--dry-run"]));
    assert!(one.contains("/bdvr-implement shop-1"), "одну задачу тоже можно запустить: {one}");
}

#[test]
fn effort_follows_the_complexity_unless_named() {
    let s = Stand::new("effort");
    let tasks = fs::read_to_string(s.root.join("tasks.json")).unwrap();
    s.file(
        "tasks.json",
        &tasks.replace(r#""labels":["group:rel"]},"#, r#""labels":["group:rel","complexity:simple"]},"#),
    );
    let dry = |extra: &[&str]| text(&s.run(&[&["run", "--group", "rel", "--dry-run"][..], extra].concat()));
    assert!(dry(&[]).contains("  --effort\n  low\n"), "простой — низкий");
    assert!(dry(&["--effort", "high"]).contains("  --effort\n  high\n"));
    assert!(!s.run(&["run", "--group", "rel", "--effort", "huge"]).status.success());
}

#[test]
fn models_and_the_rating_come_from_the_settings() {
    let s = Stand::new("picks");
    let config = r#"{"models":{"medium":"claude-sonnet-9-1"},"effort":{"medium":"high"},
        "advisor":{"medium":"fable"},"rate":{"enabled":false}}"#;
    fs::create_dir_all(s.root.join("home/.config/bdvr")).unwrap();
    s.file("home/.config/bdvr/config.json", config);
    let dry = text(&s.run(&["run", "--group", "rel", "--dry-run"]));
    let note = "(без метки сложности, оценка выключена: как средняя)";
    let line = format!("shop-2: модель claude-sonnet-9-1, усилие high, советник fable {note}\n");
    assert!(dry.contains(&line), "{dry}");
    for flag in ["--model\n  claude-sonnet-9-1", "--effort\n  high", "--advisor\n  fable"] {
        assert!(dry.contains(&format!("  {flag}\n")), "{flag}: {dry}");
    }
    let one = text(&s.run(&["run", "--group", "rel", "--dry-run", "--model", "account"]));
    assert!(one.contains("shop-2: модель аккаунта, ") && !one.contains("  --model\n"), "{one}");

    let out = s.run(&["run", "--group", "rel"]);
    assert_eq!(out.status.code(), Some(0), "{}", text(&out));
    let calls = s.calls();
    assert!(calls.iter().all(|c| !c.iter().any(|a| a == "--json-schema" && c.contains(&"sonnet".into()))));
    assert!(!text(&s.run(&["log"])).contains("задачи оценены"));
    let launch = calls.iter().find(|c| c.iter().any(|a| a == "--bg")).unwrap();
    assert!(launch.windows(2).any(|w| w == ["--model", "claude-sonnet-9-1"]), "{launch:?}");
}

#[test]
fn advisor_goes_to_medium_tasks_is_counted_and_survives_resume() {
    let s = Stand::new("advisor");
    s.file("risky", "");
    s.file("looked", ""); // ревью дефектов не найдёт
    let dry = text(&s.run(&["run", "--group", "rel", "--dry-run", "--advisor", "opus", "--model", "sonnet"]));
    assert!(dry.contains("  --advisor\n  opus\n"), "{dry}");
    assert!(dry.contains("shop-2: модель sonnet, усилие — после оценки сложности, советник opus\n"), "{dry}");
    let same = text(&s.run(&["run", "--group", "rel", "--dry-run", "--advisor", "opus", "--model", "opus"]));
    assert!(
        !same.contains("--advisor")
            && same.contains("shop-2: модель opus, усилие — после оценки сложности, без советника"),
        "{same}"
    );
    let unrated = text(&s.run(&["run", "--group", "rel", "--dry-run", "--advisor", "auto"]));
    assert!(unrated.contains("советник — после оценки сложности"), "{unrated}");
    let plain = text(&s.run(&["run", "--group", "rel", "--dry-run"]));
    assert!(!plain.contains("  --advisor\n") && plain.contains("без советника"), "без флага — off: {plain}");
    // Уровень задач без метки ещё не известен: не обещаем ни советника, ни его отсутствия.
    for extra in [&["--advisor", "auto", "--model", "sonnet"][..], &["--advisor", "opus"]] {
        let dry = text(&s.run(&[&["run", "--group", "rel", "--dry-run"][..], extra].concat()));
        assert!(dry.contains("советник — после оценки сложности"), "{extra:?}: {dry}");
        assert!(!dry.contains("  --advisor\n"), "{extra:?}: {dry}");
    }
    let never = text(&s.run(&["run", "--group", "rel", "--dry-run", "--advisor", "auto", "--model", "opus"]));
    assert!(
        never.contains("shop-2: модель opus, усилие — после оценки сложности, без советника"),
        "при любой оценке: {never}"
    );

    let out = s.run(&["run", "--group", "rel", "--advisor", "auto", "--ask"]);
    assert_eq!(out.status.code(), Some(3), "{}", text(&out));
    let more = s.run(&["resume"]);
    assert_eq!(more.status.code(), Some(0), "{}", text(&more));
    let advised = |id: &str| {
        let call = s.calls().into_iter().find(|c| c.last().is_some_and(|p| p.ends_with(id))).unwrap();
        call.windows(2).any(|w| w == ["--advisor", "opus"])
    };
    assert!(!advised("shop-1") && advised("shop-2"), "простой — без советника, средней — opus");
    let log = text(&s.run(&["log"]));
    assert!(log.contains("советник 99 тыс. ($0,54)"), "{log}");
    let spend = text(&s.run(&["spend", "shop-2"]));
    assert!(spend.contains("советник: 1 вызов, вход 90 тыс., ответ 9 тыс."), "{spend}");
}

#[test]
fn a_claude_without_the_advisor_runs_the_queue_without_it() {
    let s = Stand::new("advisor_old");
    s.file("old", "");
    let out = s.run(&["run", "--group", "rel", "--advisor", "opus", "--model", "sonnet"]);
    assert_eq!(out.status.code(), Some(0), "{}", text(&out));
    assert!(s.calls().iter().all(|c| !c.iter().any(|a| a == "--advisor")));
    let log = text(&s.run(&["log"]));
    assert_eq!(log.matches("советник не подключён").count(), 1, "{log}");
    assert!(log.contains("unknown option '--advisor'"), "{log}");
    assert_eq!(fs::read_to_string(s.root.join("probes")).unwrap(), "opus\n", "спрашивает один раз");
}

#[test]
fn a_refused_advisor_does_not_take_the_others_away() {
    let s = Stand::new("advisor_one_refused");
    s.file(
        "tasks.json",
        r#"[{"id":"shop-1","status":"open","title":"Схема","labels":["group:rel","complexity:simple"]},
{"id":"shop-2","status":"open","title":"API","labels":["group:rel","complexity:medium"],
 "dependencies":[{"issue_id":"shop-2","depends_on_id":"shop-1","type":"blocks"}]}]"#,
    );
    fs::create_dir_all(s.root.join("home/.config/bdvr")).unwrap();
    s.file(
        "home/.config/bdvr/config.json",
        r#"{"models":{"simple":"sonnet"},"advisor":{"simple":"haiku","medium":"opus"}}"#,
    );
    let out = s.run(&["run", "--group", "rel"]);
    assert_eq!(out.status.code(), Some(0), "{}", text(&out));
    let advisor = |id: &str| {
        let call = s.calls().into_iter().find(|c| c.last().is_some_and(|p| p.ends_with(id))).unwrap();
        call.windows(2).find(|w| w[0] == "--advisor").map(|w| w[1].clone())
    };
    assert_eq!((advisor("shop-1"), advisor("shop-2").as_deref()), (None, Some("opus")));
    assert_eq!(text(&out).matches("советник не подключён").count(), 1, "{}", text(&out));
}

#[test]
fn a_spent_budget_outlives_the_queue_process() {
    let s = Stand::new("budget");
    // Рискованную смотрит рецензент за $1.25: его цена тоже входит в расходы.
    s.file("risky", "");
    let out = s.run(&["run", "--group", "rel", "--budget", "1"]);
    assert_eq!(out.status.code(), Some(3), "{}", text(&out));
    let line = "— новых задач не беру; продолжить: bdvr resume --budget …";
    let status = text(&s.run(&["status"]));
    assert!(status.contains(" из $1.00 ") && status.contains(line), "{status}");
    assert!(text(&s.run(&["log"])).contains(line));

    // Счёт не начинается заново: без нового предела очередь встаёт тут же.
    let again = s.run(&["resume"]);
    assert_eq!(again.status.code(), Some(3), "{}", text(&again));
    let more = s.run(&["resume", "--budget", "100"]);
    assert_eq!(more.status.code(), Some(0), "{}", text(&more));
    assert!(text(&more).contains("shop-2"), "{}", text(&more));
}

#[test]
fn a_running_session_of_an_unpriced_model_keeps_spending_on_the_board() {
    let s = Stand::new("unpriced");
    s.file("tasks.json", r#"[{"id":"shop-1","status":"open","title":"Схема","labels":["group:rel"]}]"#);
    s.file("lazy", "");
    let mut queue = s.command(&["run", "--group", "rel"]).spawn().unwrap();
    s.until(&["status"], "сессия sshop-1");
    s.file("agents.json", r#"[{"id":"sshop-1","kind":"background","name":"shop-1 Схема","state":"working"}]"#);
    // Модель не из прайса: по запасной цене каждый такой запрос стоит $2.
    let journal = s.root.join("home/.claude/projects/p/sshop-1-full.jsonl");
    let asks = |id: &str| {
        let was = fs::read_to_string(&journal).unwrap();
        let line = format!(
            r#"{{"type":"assistant","timestamp":"2099-01-01T00:00:00Z","message":{{"id":"{id}","model":"glm-4.6","content":[],"usage":{{"input_tokens":1000000,"output_tokens":0}}}}}}"#
        );
        fs::write(&journal, format!("{was}{line}\n")).unwrap();
    };
    // Пределы расходов считают по доске, поэтому смотрим прямо на неё.
    let project = s.root.join("project").canonicalize().unwrap();
    let board = Board::open(&s.root.join("home/.config/bdvr"), &project).unwrap();
    let grows_to = |micros: u64| {
        asks(&format!("до {micros}"));
        let since = Instant::now();
        loop {
            let spent = board.spent(Timestamp::UNIX_EPOCH).unwrap();
            // Журнал начинается запросом дешёвой модели из прайса: его цена прибавляется к запасной.
            if spent >= micros {
                return spent;
            }
            if since.elapsed() > Duration::from_secs(30) {
                s.run(&["stop"]);
                panic!("на доске {spent}, а ждали не меньше {micros}");
            }
            thread::sleep(Duration::from_millis(200));
        }
    };
    let first = grows_to(2_000_000);
    grows_to(first + 2_000_000);
    assert!(s.run(&["stop"]).status.success());
    queue.wait().unwrap();
}

#[test]
fn next_and_dry_run_name_the_shared_file() {
    let s = Stand::new("shared-file");
    let look = r###""description":"## Where to look\n\n- `src/x.rs`","labels":["group:rel","complexity:simple"]"###;
    let task = |id: &str| format!(r#"{{"id":"{id}","status":"open","title":"т",{look}}}"#);
    s.file("tasks.json", &format!("[{},{}]", task("shop-1"), task("shop-2")));
    let why = "ждёт shop-1: общий файл src/x.rs";
    let next = text(&s.run(&["next", "--group", "rel"]));
    assert!(next.lines().any(|l| l.starts_with("▶ shop-2") && l.contains(why)), "{next}");
    let dry = text(&s.run(&["run", "--group", "rel", "--dry-run", "--parallel", "2"]));
    assert!(dry.contains(&format!("⊘ shop-2  — {why}")), "{dry}");
    let one = text(&s.run(&["run", "--group", "rel", "--dry-run"]));
    assert!(!one.contains("общий файл"), "{one}");
}

#[test]
fn a_task_with_too_many_criteria_is_named_but_still_runs() {
    let s = Stand::new("oversized");
    let tasks = fs::read_to_string(s.root.join("tasks.json")).unwrap();
    let criteria = "- [ ] x\\n".repeat(7);
    // Описание — после названия: поддельный bd ищет статус сразу за ID.
    let title = r#""title":"Схема","#;
    s.file("tasks.json", &tasks.replacen(title, &format!(r#"{title}"description":"{criteria}","#), 1));
    let next = text(&s.run(&["next", "--group", "rel"]));
    let mark = "велика для одной сессии: 7 критериев";
    assert!(next.lines().any(|l| l.contains("shop-1") && l.ends_with(mark)), "{next}");
    assert!(next.lines().all(|l| !l.contains("shop-2") || !l.contains("велика")), "{next}");
    let dry = text(&s.run(&["run", "--group", "rel", "--dry-run"]));
    assert!(dry.contains(&format!("shop-1: {mark}")), "{dry}");
    let out = s.run(&["run", "--group", "rel"]);
    assert_eq!(out.status.code(), Some(0), "{}", text(&out));
    let said = text(&out);
    assert_eq!(said.matches("велики для одной сессии: shop-1 (7 критериев)").count(), 1, "{said}");
    assert!(said.contains("сделано: shop-1, shop-2"), "{said}");
}

#[test]
fn check_says_what_the_tasks_lack_and_changes_nothing() {
    let s = Stand::new("check");
    // Стенд без эпика, сложности и «Where to look»: это предупреждения, код 0.
    let out = s.run(&["check", "--group", "rel"]);
    assert_eq!(out.status.code(), Some(0), "{}", text(&out));
    let said = text(&out);
    assert!(said.contains("предупреждение: нет метки complexity:*: shop-1, shop-2"), "{said}");
    assert!(said.ends_with("ошибок нет\n"), "{said}");

    // Мимо `file`: он дописал бы критерии.
    let tasks = r#"[{"id":"shop-1","status":"deferred","title":"Схема"}]"#;
    fs::write(s.root.join("tasks.json"), tasks).unwrap();
    let out = s.run(&["check", "--all", "--json"]);
    assert_eq!(out.status.code(), Some(1), "{}", text(&out));
    let json: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(json["ok"], false);
    let first = &json["problems"][0];
    assert_eq!((&first["kind"], &first["level"]), (&"no-criteria".into(), &"error".into()), "{json}");
    assert_eq!(first["ids"], serde_json::json!(["shop-1"]));
    assert_eq!(json["problems"][1]["level"], "warning", "{json}");

    for bad in [
        &["check"][..],
        &["check", "--all", "--group", "rel"],
        &["check", "--group", "nope"],
        &["check", "--epic", "nope"],
    ] {
        let out = s.run(bad);
        assert_eq!(out.status.code(), Some(2), "{bad:?}: {}", text(&out));
    }
    assert!(!s.root.join("written").exists(), "проверка только читает");
    assert!(s.calls().is_empty());
}

#[test]
fn check_warns_about_pairs_to_merge_except_those_the_queue_has_taken() {
    let s = Stand::new("check-pairs");
    // `shop-2` ждёт только `shop-1`: такую пару предлагает `bdvr merge`.
    let out = s.run(&["check", "--all"]);
    assert_eq!(out.status.code(), Some(0), "{}", text(&out));
    let said = text(&out);
    let warned = "предупреждение: спека разрезана слишком мелко: shop-1 + shop-2: shop-2 ждёт только shop-1\n    \
                  bdvr merge shop-1 shop-2 --dry-run\n";
    assert!(said.contains(warned) && said.ends_with("ошибок нет\n"), "{said}");
    let json: serde_json::Value = serde_json::from_slice(&s.run(&["check", "--all", "--json"]).stdout).unwrap();
    let pair = json["problems"].as_array().unwrap().iter().find(|p| p["kind"] == "too-fine").unwrap();
    assert_eq!((&pair["level"], &pair["ids"]), (&"warning".into(), &serde_json::json!(["shop-1", "shop-2"])), "{json}");
    assert_eq!(pair["reason"], "shop-2 ждёт только shop-1", "{json}");
    assert_eq!(pair["command"], "bdvr merge shop-1 shop-2 --dry-run", "{json}");
    assert!(!s.root.join("written").exists(), "проверка только читает");

    let project = s.root.join("project").canonicalize().unwrap();
    let board = Board::open(&s.root.join("home/.config/bdvr"), &project).unwrap();
    let mut queue = Queue::new(Target::Project, Timestamp::UNIX_EPOCH);
    queue
        .jobs
        .push(serde_json::from_value(serde_json::json!({"issue": "shop-2", "since": Timestamp::UNIX_EPOCH})).unwrap());
    board.save(&queue).unwrap();
    let out = s.run(&["check", "--all"]);
    assert!(!text(&out).contains("слишком мелко"), "{}", text(&out));
    assert!(s.calls().is_empty());
}

#[test]
fn dry_run_starts_nothing() {
    let s = Stand::new("dry");
    let out = s.run(&["run", "--group", "rel", "--dry-run"]);
    assert!(text(&out).contains("/bdvr-implement shop-1"), "{}", text(&out));
    assert!(s.calls().is_empty());
    assert!(
        text(&out).contains("пределы: задача $40 или 20 млн токенов на все её сессии, запуск нет, сутки нет"),
        "{}",
        text(&out)
    );
    let limited = text(&s.run(&["run", "--group", "rel", "--dry-run", "--budget", "10", "--day-budget", "25"]));
    assert!(
        limited.contains("пределы: задача $40 или 20 млн токенов на все её сессии, запуск $10, сутки $25"),
        "{limited}"
    );
    assert!(text(&s.run(&["status"])).contains("очереди нет"));
    assert!(text(&s.run(&["next", "--group", "rel"])).contains("▶ shop-1"));
}

#[test]
fn light_start_turns_personal_plugins_off() {
    let s = Stand::new("light");
    let claude = s.root.join("home/.claude");
    fs::write(
        claude.join("settings.json"),
        r#"{"env":{"KEY":"k3y-value"},"enabledPlugins":{"design@m":true,"security-guidance@m":true,"off@m":false}}"#,
    )
    .unwrap();
    let skill = |dir: &Path, name: &str| {
        let dir = dir.join("skills").join(name);
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("SKILL.md"), "---\nname: x\n---\n").unwrap();
    };
    for name in ["notes", "deploy", "bdvr-spec"] {
        skill(&claude, name);
    }
    skill(&s.root.join("project/.claude"), "deploy");
    skill(&s.root.join("project/.claude"), "bdvr");
    let out = text(&s.run(&["run", "--group", "rel", "--dry-run"]));
    // Наш bdvr для разговора выключен в сессии задачи; свой скилл задачи и скилл проекта остаются.
    assert!(out.contains(r#""skillOverrides":{"bdvr":"off","notes":"off"}"#), "скилл проекта и наш остаются: {out}");
    assert!(
        out.contains(r#""enabledPlugins":{"cc-plugin-easel@builtin":false,"design@m":false}"#)
            && out.contains(r#""Bash(git -C * push *)""#),
        "{out}"
    );
    assert!(out.contains("disableBundledSkills"), "{out}");
    assert!(out.contains("--tools=Bash,Read,Edit,Write,Skill"), "у проекта есть свой скилл: {out}");
    assert!(out.contains(r#""CLAUDE_CODE_DISABLE_GIT_INSTRUCTIONS":"1""#), "{out}");
    let base = format!(r#""BEADS_DIR":"{}""#, s.root.join("project/.beads").display());
    assert!(out.contains(&base), "нет {base}: {out}");
    assert!(out.contains(r#""hooks":{"Stop":[{"hooks":[{"#) && out.contains(" hook stop "), "{out}");
    assert!(out.contains(r#""promptCacheTtl":"5m""#), "час кеша сессии задачи не нужен: {out}");
    assert!(!out.contains("k3y-value"));
    assert!(!out.contains("bgIsolation"), "в рабочей копии запрет Claude Code не мешает: {out}");
    let alone = text(&s.run(&["run", "--group", "rel", "--dry-run", "--no-branch", "--prompt", "/nobody {id}"]));
    assert!(alone.contains(r#""worktree":{"bgIsolation":"none"}"#), "иначе сессия не сможет править: {alone}");
    let unknown = text(&s.run(&["run", "--group", "rel", "--dry-run", "--prompt", "/nobody {id}"]));
    assert!(!unknown.contains("GIT_INSTRUCTIONS"), "чужой команде указания о git могут понадобиться: {unknown}");
    assert!(
        unknown.contains(r#""skillOverrides":{"bdvr":"off"}"#),
        "чужой команде может понадобиться любой скилл, кроме нашего для разговора: {unknown}"
    );
    assert!(!unknown.contains("enabledPlugins"), "неизвестно, чья команда: плагины не трогаем: {unknown}");
    assert!(
        !unknown.contains("disableBundledSkills") && unknown.contains("--disallowedTools=Artifact,"),
        "чужой команде может понадобиться любой инструмент: {unknown}"
    );
}

#[test]
fn works_without_bdv() {
    let s = Stand::new("without_bdv");
    let out = s.run(&["run", "--group", "rel"]);
    assert_eq!(out.status.code(), Some(0), "{}", text(&out));
    assert!(!s.root.join("bdv-called").exists(), "старый bdv не нужен ни за чем");
    fs::remove_file(s.root.join("bin/bdv")).unwrap();
    let out = s.run(&["run", "--group", "rel"]);
    assert_eq!(out.status.code(), Some(0), "{}", text(&out));
}

#[test]
fn does_not_start_without_its_skill() {
    let s = Stand::new("without_skill");
    s.git(&["rm", "-rq", "--cached", ".claude/skills"]);
    s.git(&["commit", "-qm", "без скилла"]);
    let out = s.run(&["run", "--group", "rel"]);
    // В папке он есть, но рабочая копия задачи его не получит.
    assert!(text(&out).contains("bdvr setup --skills и закоммитьте"), "{}", text(&out));
    assert!(s.calls().is_empty() && text(&s.run(&["status"])).contains("очереди нет"));
    // Чужую команду не проверяем: она может быть встроенной.
    let own = s.run(&["run", "--group", "rel", "--prompt", "/nobody {id}"]);
    assert_eq!(own.status.code(), Some(0), "{}", text(&own));
}

#[test]
fn a_skill_copy_that_differs_is_named_and_the_queue_goes_on() {
    let s = Stand::new("drift");
    let copy = s.root.join("project/.claude/skills/bdvr-implement/SKILL.md");
    fs::write(&copy, "текст прошлой версии").unwrap();
    s.git(&["commit", "-qam", "свой скилл"]);
    let line = "скилл bdvr-implement отличается от вшитого в программу";
    let dry = text(&s.run(&["run", "--group", "rel", "--dry-run"]));
    assert!(dry.contains(line), "проверка без запуска: {dry}");
    assert!(s.calls().is_empty(), "dry-run ничего не запускает");
    let out = s.run(&["run", "--group", "rel"]);
    assert!(text(&out).contains(line), "{}", text(&out));
    assert_eq!(out.status.code(), Some(0), "очередь продолжает работу: {}", text(&out));
    assert!(!s.calls().is_empty(), "сессия запущена");
    // Своя команда без скилла bdvr — сверки нет.
    let own = s.run(&["run", "--group", "rel", "--prompt", "/nobody {id}"]);
    assert!(!text(&own).contains("отличается от вшитого"), "{}", text(&own));
}

#[test]
fn skills_go_into_the_project_and_a_shared_copy_is_named_but_not_touched() {
    let s = Stand::new("project_skills");
    let shared = s.root.join("home/.claude/skills/bdvr-implement");
    let out = text(&s.run(&["setup", "--skills"]));
    assert!(out.contains("поставлены в .claude/skills") && out.contains("закоммитьте"), "{out}");
    assert!(s.root.join("project/.claude/skills/bdvr/SKILL.md").exists() && !shared.exists(), "{out}");
    fs::create_dir_all(&shared).unwrap();
    fs::write(shared.join("SKILL.md"), "старое").unwrap();
    let dry = text(&s.run(&["run", "--group", "rel", "--dry-run"]));
    assert!(dry.contains("берётся из общей папки, а не из проекта"), "{dry}");
    let out = text(&s.run(&["setup", "--skills"]));
    assert!(out.contains("rm -r '") && shared.exists(), "убирает человек: {out}");
}

#[test]
fn screen_needs_a_terminal() {
    let s = Stand::new("no_terminal");
    let out = s.run(&[]);
    assert!(!out.status.success() && text(&out).contains("bdvr status"), "{}", text(&out));
}

#[test]
fn odd_answers_of_claude_and_bd_and_a_full_disk() {
    let s = Stand::new("odd");
    for name in ["looked", "null", "empty", "bare"] {
        s.file(name, "");
    }
    s.file("free", "1000");
    let out = s.run(&["run", "--group", "rel", "--detach"]);
    assert!(out.status.success(), "{}", text(&out));
    s.until(&["log"], "на диске свободно 0.0 ГБ, а для рабочей копии задачи нужно 5.0");
    s.file("forgetful", "");
    s.until(&["log"], "bd list вернул пусто");
    assert!(s.calls().is_empty(), "сессий не было: {:?}", s.calls());
    assert!(!text(&s.run(&["status"])).contains("очереди нет"), "пустой список — не конец работы");
    fs::remove_file(s.root.join("forgetful")).unwrap();
    fs::remove_file(s.root.join("free")).unwrap();
    s.until(&["status"], "очереди нет");
    assert_eq!(s.calls().len(), 2);
    let log = text(&s.run(&["log"]));
    assert_eq!(log.matches("список сессий недоступен").count(), 1, "{log}");
}

#[test]
fn a_flaky_check_is_listed_and_does_not_wake_the_session() {
    let s = Stand::new("flaky");
    s.file("tasks.json", r#"[{"id":"shop-1","status":"open","title":"Схема","labels":["group:rel"]}]"#);
    s.file("looked", "");
    let check = "[ -e \"$STAND/seen\" ] && exit 0\ntouch \"$STAND/seen\"; echo FAIL cart; exit 1\n";
    s.file("project/.bdv/check", check);
    s.git(&["add", ".bdv/check"]);
    s.git(&["commit", "-qm", "проверка"]);
    let out = text(&s.run(&["run", "--group", "rel"]));
    assert!(out.contains("shop-1: проверка нестабильна: упала и прошла на том же коде"), "{out}");
    assert!(out.contains("сделано: shop-1") && s.calls().len() == 1, "{out}");
    assert!(s.run(&["stop"]).status.success());
    let list = text(&s.run(&["flaky"]));
    assert!(list.contains("  shop-1\n    FAIL cart\n"), "{list}");
    s.run(&["flaky", "--clear"]);
    assert_eq!(text(&s.run(&["flaky"])), "нестабильных проверок не было\n");
}

#[test]
fn a_task_over_the_token_limit_waits_for_a_person_and_the_limit_is_remembered() {
    let s = Stand::new("cap_tokens");
    s.file("tasks.json", r#"[{"id":"shop-1","status":"open","title":"Схема","labels":["group:rel"]}]"#);
    s.file("lazy", "");
    let dry = text(&s.run(&["run", "--group", "rel", "--dry-run"]));
    assert!(dry.contains("пределы: задача $40 или 20 млн токенов на все её сессии"), "{dry}");
    // Поддельная сессия стоит чуть больше миллиона.
    let out = s.run(&["run", "--group", "rel", "--cap-tokens", "1"]);
    assert_eq!(out.status.code(), Some(3), "{}", text(&out));
    let said = "shop-1: потрачено 1,0 млн токенов, больше потолка";
    assert!(text(&out).contains(said), "{}", text(&out));
    assert!(s.run(&["retry", "1"]).status.success());
    let more = text(&s.run(&["resume"]));
    assert!(more.contains("сессия sshop-1 продолжена") && !more.contains("больше потолка"), "{more}");
}

#[test]
fn a_task_without_criteria_is_named_before_the_start_and_waits_for_a_person() {
    let s = Stand::new("no_criteria");
    let tasks = r#"[{"id":"shop-1","status":"open","title":"Схема","labels":["group:rel"]},
{"id":"shop-2","status":"open","title":"API","labels":["group:rel"],"acceptance_criteria":"работает"}]"#;
    fs::write(s.root.join("tasks.json"), tasks).unwrap();
    let next = text(&s.run(&["next", "--group", "rel"]));
    let mark = "нет критериев приёмки";
    assert!(next.lines().any(|l| l.contains("shop-1") && l.ends_with(mark)), "{next}");
    assert_eq!(next.matches(mark).count(), 1, "{next}");
    let dry = text(&s.run(&["run", "--group", "rel", "--dry-run"]));
    assert!(dry.contains(&format!("shop-1: {mark}")) && dry.contains("/bdvr-implement shop-2"), "{dry}");

    let mut queue = s.command(&["run", "--group", "rel"]).spawn().unwrap();
    s.until(&["log"], "shop-2: сделана");
    assert!(!s.calls().iter().any(|c| c.iter().any(|a| a.contains("shop-1"))), "на неё ничего не потрачено");
    let log = text(&s.run(&["log"]));
    assert!(log.contains(&format!("{mark}: допишите их или верните как есть — bdvr retry shop-1")), "{log}");
    assert!(s.run(&["retry", "shop-1"]).status.success());
    assert_eq!(queue.wait().unwrap().code(), Some(0), "{}", text(&s.run(&["log"])));
}

#[test]
fn a_merged_task_is_reverted_after_the_queue_is_forgotten_and_waits_for_a_person() {
    let s = Stand::new("revert");
    s.file("tasks.json", r#"[{"id":"shop-1","status":"open","title":"Схема","labels":["group:rel"]}]"#);
    let early = s.run(&["revert", "shop-1", "--base", "rel-integration"]);
    assert_eq!(early.status.code(), Some(1), "{}", text(&early));
    assert_eq!(s.run(&["run", "--group", "rel"]).status.code(), Some(0));
    assert!(s.run(&["stop"]).status.success());
    let nowhere = text(&s.run(&["revert", "shop-1"]));
    assert!(nowhere.contains("нет ветки develop"), "{nowhere}");

    let out = s.run(&["revert", "shop-1", "--base", "rel-integration"]);
    assert_eq!(out.status.code(), Some(0), "{}", text(&out));
    let tip = s.git(&["rev-parse", "rel-integration"]).trim().to_owned();
    assert!(text(&out).contains(&format!("убрана из rel-integration коммитом {tip}")), "{}", text(&out));
    assert_eq!(s.git(&["log", "-1", "--format=%s", "rel-integration"]).trim(), "Revert shop-1: Схема");
    assert!(!s.git(&["ls-tree", "--name-only", "rel-integration"]).contains("shop-1.txt"));
    let written = fs::read_to_string(s.root.join("written")).unwrap();
    let label = written.find("label add shop-1 ready-for-human").expect("метка");
    assert!(label < written.find("reopen shop-1").expect("открыта"), "{written}");
    assert!(written.contains(&format!("коммитом {tip}")), "{written}");
    // Очередь сама её не возьмёт.
    fs::remove_file(s.root.join("calls")).unwrap();
    s.run(&["run", "--group", "rel"]);
    assert!(s.calls().is_empty());
}

#[test]
fn a_check_that_blinks_the_third_time_is_put_off_as_one_task() {
    let s = Stand::new("blinks");
    let task = |n: u32| format!(r#"{{"id":"shop-{n}","status":"open","title":"Схема","labels":["group:rel"]}}"#);
    s.file("tasks.json", &format!("[{}]", [1, 2, 3, 4].map(task).join(",")));
    s.file("looked", "");
    let check =
        "[ -e \"$STAND/seen-$BDV_TASK\" ] && exit 0\ntouch \"$STAND/seen-$BDV_TASK\"; echo FAIL cart_sum; exit 1\n";
    s.file("project/.bdv/check", check);
    s.git(&["add", ".bdv/check"]);
    s.git(&["commit", "-qm", "проверка"]);
    let out = text(&s.run(&["run", "--group", "rel"]));
    assert_eq!(out.matches("проверка нестабильна").count(), 4, "{out}");
    assert_eq!(out.matches("Отложена в shop-9: Нестабильная проверка: FAIL cart_sum").count(), 1, "{out}");
    let written = fs::read_to_string(s.root.join("written")).unwrap();
    assert_eq!(written.matches("--title=Нестабильная проверка").count(), 1, "{written}");
    assert!(written.contains("defer shop-9"), "{written}");
}

#[test]
fn the_report_of_a_session_is_checked_and_starts_the_merge() {
    let s = Stand::new("report");
    let _stopped = Stopped(&s);
    s.file("tasks.json", r#"[{"id":"shop-1","status":"open","title":"Схема","labels":["group:rel"]}]"#);
    s.file("looked", "");
    s.file("wordless", "");
    // Команду зовёт сессия из рабочей копии задачи.
    let report = |json: &str| {
        s.file("report.json", json);
        let mut c = s.command(&["report", "shop-1"]);
        let copy = s.root.join("project/.claude/worktrees/shop-1");
        if copy.exists() {
            c.current_dir(copy);
        }
        c.stdin(fs::File::open(s.root.join("report.json")).unwrap()).output().unwrap()
    };
    let good = r#"{"status":"ready","changed":["скидка в cart.rs"],"verified":["make test"],"not_verified":[]}"#;
    let early = report(good);
    assert!(
        early.status.code() == Some(1) && text(&early).contains("no queue is working on shop-1"),
        "{}",
        text(&early)
    );

    assert!(s.run(&["run", "--group", "rel", "--detach"]).status.success());
    s.until(&["log"], "сессия sshop-1 запущена");
    let bad = report(r#"{"status":"ready","changed":"скидка"}"#);
    assert_eq!(bad.status.code(), Some(1));
    assert!(text(&bad).contains("changed: expected a list of strings"), "{}", text(&bad));
    assert!(!text(&s.run(&["log", "shop-1"])).contains("Агент в конце: ## Changed"));
    let saved = report(good);
    assert_eq!(saved.status.code(), Some(0), "{}", text(&saved));
    s.until(&["status"], "очереди нет");
    let log = text(&s.run(&["log", "shop-1"]));
    assert!(log.contains("влита в rel-integration"), "{log}");
    assert!(log.contains("## Changed\n- скидка в cart.rs\n\n## Verified\n- make test"), "{log}");
    // `resume --detach` оставляет процесс очереди: без остановки он живёт после теста.
    s.run(&["stop"]);
    let left = wait_stopped(&s);
    assert!(left.is_empty(), "очередь стенда осталась: {left:?}");
}

/// Останавливает очередь стенда, даже если тест упал посреди: `resume --detach` иначе живёт дальше.
struct Stopped<'a>(&'a Stand);

impl Drop for Stopped<'_> {
    fn drop(&mut self) {
        self.0.run(&["stop"]);
        wait_stopped(self.0);
    }
}

/// Ждёт, пока не пропадут процессы стенда; отдаёт те, что остались.
fn wait_stopped(s: &Stand) -> Vec<String> {
    let since = Instant::now();
    loop {
        let left = stand_processes(s);
        if left.is_empty() || since.elapsed() > Duration::from_secs(20) {
            return left;
        }
        thread::sleep(Duration::from_millis(100));
    }
}

/// Процессы, чья командная строка называет папку стенда (`…/report/project …`).
fn stand_processes(s: &Stand) -> Vec<String> {
    let prefix = format!("{}/", s.root.display());
    let ps = Command::new("ps").args(["-axww", "-o", "command="]).output().unwrap();
    text(&ps).lines().filter(|l| l.contains(&prefix)).map(str::to_owned).collect()
}

#[test]
fn a_question_calls_the_person_once_and_quiet_calls_nobody() {
    let one = r#"[{"id":"shop-1","status":"open","title":"Схема","labels":["group:rel"]}]"#;
    // Вопрос очередь ждёт, пока её не поставят на паузу.
    let until_asked = |s: &Stand, args: &[&str]| {
        let queue = s.command(args).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().unwrap();
        s.until(&["status"], "какой цвет?");
        s.until(&["pause"], "новых задач очередь не возьмёт");
        text(&queue.wait_with_output().unwrap())
    };
    let s = Stand::new("calls");
    s.file("tasks.json", one);
    s.file("asked", "");
    // Команда уведомлений зависла: очередь ждёт её пять секунд и идёт дальше.
    s.file("stuck", "");
    let said = until_asked(&s, &["run", "--group", "rel"]);
    assert_eq!(said.matches("уведомление не показать").count(), 1, "{said}");
    fs::remove_file(s.root.join("stuck")).unwrap();
    until_asked(&s, &["resume"]);
    let called = fs::read_to_string(s.root.join("called")).unwrap();
    // Отдельной строкой — значит, отдельным аргументом, а не частью скрипта.
    let asked = called.lines().filter(|l| *l == "project, shop-1: спрашивает: какой цвет?").count();
    assert_eq!(asked, 1, "{called}");

    let s = Stand::new("calls_quiet");
    s.file("tasks.json", one);
    s.file("asked", "");
    until_asked(&s, &["run", "--group", "rel", "--quiet"]);
    until_asked(&s, &["resume"]);
    assert!(!s.root.join("called").exists());
}

#[test]
fn files_named_in_the_task_come_with_the_first_message() {
    let s = Stand::new("attached");
    s.file("project/cart.rs", "fn cart() {}\n");
    let big = format!("{}fn total() {{\n    kumkvat();\n}}\n", "filler();\n".repeat(4000));
    s.file("project/big.rs", &big);
    s.git(&["add", "cart.rs", "big.rs"]);
    s.git(&["commit", "-qm", "код"]);
    s.file(
        "tasks.json",
        r###"[{"id":"shop-1","status":"open","title":"Схема","labels":["group:rel"],"description":"## Where to look\n- `cart.rs`, `gone.rs`\n- `big.rs`: `total`"}]"###,
    );
    s.file("looked", "");
    let dry = text(&s.run(&["run", "--group", "rel", "--dry-run"]));
    assert!(dry.contains("с первым сообщением уйдут файлы: cart.rs (0,0 КиБ)") && !dry.contains("fn cart"), "{dry}");
    assert!(dry.contains("уйдут куски файлов: big.rs, строки 4001-4003") && !dry.contains("kumkvat"), "{dry}");
    let checked = text(&s.run(&["check", "--group", "rel"]));
    assert!(checked.contains("файла из «Where to look» нет в проекте: shop-1: gone.rs"), "{checked}");
    let own = text(&s.run(&["run", "--group", "rel", "--dry-run", "--prompt", "сделай {id}"]));
    assert!(!own.contains("cart.rs"), "чужая команда — без добавок: {own}");
    assert_eq!(s.run(&["run", "--group", "rel"]).status.code(), Some(0));
    // Файл — из рабочей копии задачи, хотя до запуска её ещё не было.
    let calls = s.calls().concat().join("\n");
    assert!(calls.contains("/.claude/worktrees/shop-1/cart.rs\""), "{calls}");
    // Куски — отдельным файлом вне рабочей копии; в сообщении их текста нет.
    let at = calls.split("@\"").find_map(|c| c.split_once("excerpts/shop-1.md\"")).map(|c| c.0).unwrap();
    let excerpts = fs::read_to_string(format!("{at}excerpts/shop-1.md")).unwrap();
    assert!(excerpts.contains("4002\t    kumkvat();") && !calls.contains("kumkvat"), "{excerpts}\n{calls}");
    assert!(!at.contains("worktrees/shop-1"), "{at}");
}

#[test]
fn a_digest_without_a_queue_says_so() {
    let s = Stand::new("digest");
    let out = s.run(&["digest"]);
    assert_eq!(out.status.code(), Some(0));
    assert!(text(&out).contains("очереди сейчас нет") && text(&out).contains("ничего не было"), "{}", text(&out));
    assert_eq!(s.run(&["digest", "--since", "вчера"]).status.code(), Some(1));
}

#[test]
fn tidy_makes_put_off_tasks_and_runs_after_a_spec_only_when_turned_on() {
    let s = Stand::new("tidy");
    s.git(&["branch", "develop"]);
    s.file("looked", "");
    s.file(
        "tasks.json",
        r#"[{"id":"shop-5","status":"open","title":"Эпик","issue_type":"epic"},
{"id":"shop-6","status":"open","title":"Схема","labels":["complexity:simple"],"parent":"shop-5"}]"#,
    );
    let nothing = text(&s.run(&["tidy"]));
    assert!(nothing.contains("убирать нечего") && !s.root.join("tidied").exists(), "{nothing}");

    let body: String = (0..120).map(|i| format!("    step({i});\n")).collect();
    s.file("project/cart.rs", &format!("fn total() {{\n{body}}}\n"));
    s.git(&["add", "cart.rs"]);
    s.git(&["commit", "-qm", "код"]);
    let dry = text(&s.run(&["tidy", "--dry-run"]));
    assert!(dry.contains("cart.rs:1 — функция total на 122 строк") && !s.root.join("tidied").exists(), "{dry}");

    assert!(text(&s.run(&["tidy", "--every", "1"])).contains("после каждой влитой спецификации"));
    let out = s.run(&["run", "--epic", "shop-5"]);
    let said = text(&out);
    assert!(out.status.success(), "{said}");
    assert!(said.contains("заведена shop-9: Разделить total") && said.contains("bd undefer shop-9"), "{said}");
    let written = fs::read_to_string(s.root.join("written")).unwrap();
    for line in ["Поведение прежнее", "tidy: function cart.rs total", "defer shop-9", "label add shop-9 group:tidy"]
    {
        assert!(written.contains(line), "нет {line}: {written}");
    }
    assert!(fs::read_to_string(s.root.join("tidy-prompt")).unwrap().contains("0. cart.rs:1"));
    assert!(text(&s.run(&["digest", "--since", "2026-01-01"])).contains("уборка: 1 тыс."));
}

#[test]
fn bench_redoes_a_closed_task_in_copies_and_acceptance_decides() {
    let s = Stand::new("bench");
    s.file(
        "tasks.json",
        r#"[{"id":"shop-1","status":"open","title":"Схема","description":"Положить shop-1.txt","labels":["group:rel"]},
{"id":"shop-2","status":"open","title":"API"}]"#,
    );
    s.file("check.sh", "[ -s shop-1.txt ] || exit 1\n[ -z \"$BENCH_KEY\" ] || exit 1\n");
    let script = s.root.join("check.sh");
    let add =
        s.run(&["accept", "add", "shop-1", "--name", "file", "--what", "файл", "--file", script.to_str().unwrap()]);
    assert!(add.status.success(), "{}", text(&add));
    let out = text(&s.run(&["run", "--group", "rel"]));
    assert!(fs::read_to_string(s.root.join("tasks.json")).unwrap().contains("closed"), "{out}");

    let refused = s.run(&["bench", "small", "--add", "shop-2"]);
    assert!(!refused.status.success() && text(&refused).contains("ещё не сделана"), "{}", text(&refused));
    for _ in 0..2 {
        let added = text(&s.run(&["bench", "small", "--add", "shop-1"]));
        assert!(added.contains("shop-1: в наборе, проверок 1"), "{added}");
    }
    let state = |s: &Stand| (s.git(&["for-each-ref"]), s.git(&["status", "--porcelain"]), s.git(&["worktree", "list"]));
    let tasks = || fs::read_to_string(s.root.join("tasks.json")).unwrap();
    let (before, listed) = (state(&s), tasks());
    let written = || fs::read_to_string(s.root.join("written")).unwrap_or_default();
    let noted = written();

    let base = ["bench", "small", "--model", "haiku", "--effort", "low"];
    let ask = s.run(&base);
    assert!(text(&ask).contains("сессий: 3") && text(&ask).contains("--agree 6"), "{}", text(&ask));
    let wrong = s.run(&[&base[..], &["--agree", "5"]].concat());
    assert_eq!((ask.status.code(), wrong.status.code()), (Some(3), Some(3)));
    assert!(!s.root.join("bench-args").exists(), "без согласия ничего не запущено");
    assert!(!s.run(&[&base[..], &["--runs", "2"]].concat()).status.success(), "меньше трёх раз нельзя");

    let agreed = [&base[..], &["--agree", "6"]].concat();
    // Имя, которое сессия дописала в .bdv/env, до проверок не доходит.
    let out = text(&s.command(&agreed).env("BENCH_KEY", "secret").output().unwrap());
    assert!(out.contains("принято 2 из 3, 6 тыс. токенов"), "{out}");
    let again = text(&s.run(&agreed));
    assert!(again.contains("было     2/3  2 тыс. (1 тыс.–3 тыс.)") && again.contains("токены — больше"), "{again}");
    let shown = text(&s.run(&["bench", "small"]));
    assert!(shown.contains("в наборе small задач: 1") && shown.contains("всего было"), "{shown}");

    assert_eq!((before, listed, noted), (state(&s), tasks(), written()), "ветки и beads не тронуты");
    let saw = fs::read_to_string(s.root.join("bench-saw")).unwrap();
    assert!(!saw.contains("shop-1"), "готового решения в копии нет: {saw}");
    assert!(fs::read_to_string(s.root.join("bench-told")).unwrap().contains("Положить shop-1.txt"));
    let args = fs::read_to_string(s.root.join("bench-args")).unwrap();
    for part in ["--max-budget-usd\n2\n", "--model\nhaiku\n", "--effort\nlow\n", "Bash(bd *)", "/bench/small/**)"] {
        assert!(args.contains(part), "нет {part}: {args}");
    }
    // Пробная сессия настоящую базу задач не видит.
    assert!(args.contains(r#""BEADS_DIR":""#), "{args}");
    let base = format!(r#""BEADS_DIR":"{}""#, s.root.join("project/.beads").display());
    assert!(!args.contains(&base), "{args}");
    let dirs = fs::read_to_string(s.root.join("bench-dirs")).unwrap();
    assert!(dirs.lines().count() == 6 && dirs.lines().all(|d| !Path::new(d).exists()), "{dirs}");
    assert!(dirs.lines().all(|d| !d.starts_with(s.root.to_str().unwrap())), "{dirs}");

    s.file("limit", "");
    let out = s.run(&agreed);
    assert!(!out.status.success() && text(&out).contains("weekly limit"), "{}", text(&out));
}

#[test]
fn a_small_work_is_reviewed_within_a_smaller_limit() {
    let s = Stand::new("tight");
    s.git(&["branch", "develop"]);
    s.file("looked", "");
    s.file("pricey", "");
    s.file(
        "tasks.json",
        r#"[{"id":"shop-5","status":"open","title":"Эпик","issue_type":"epic"},
{"id":"shop-6","status":"open","title":"Схема","labels":["complexity:simple"],"parent":"shop-5"}]"#,
    );
    let limit = || {
        let args = fs::read_to_string(s.root.join("look-args")).unwrap();
        args.split("--max-budget-usd\n").nth(1).unwrap().lines().next().unwrap().to_owned()
    };
    let out = text(&s.run(&["run", "--epic", "shop-5"]));
    assert!(out.contains("истрачен предел $2 для работы такого размера, у следующего будет $10"), "{out}");
    assert_eq!(limit(), "2");
    let out = text(&s.run(&["resume"]));
    assert!(out.contains("влито в develop"), "{out}");
    assert_eq!(limit(), "10", "вернув очередь, человек согласился на полный предел");
}

#[test]
fn review_settings_reach_the_reviewer_and_a_project_cannot_turn_it_off() {
    let s = Stand::new("review-set");
    s.git(&["branch", "develop"]);
    s.file("looked", "");
    s.file(
        "tasks.json",
        r#"[{"id":"shop-5","status":"open","title":"Эпик","issue_type":"epic"},
{"id":"shop-6","status":"open","title":"Схема","labels":["complexity:simple"],"parent":"shop-5"}]"#,
    );
    fs::create_dir_all(s.root.join("project/.bdv")).unwrap();
    s.file("project/.bdv/config.json", r#"{"review":{"enabled":false}}"#);
    let dry = |extra: &[&str]| text(&s.run(&[&["run", "--epic", "shop-5", "--dry-run"][..], extra].concat()));
    let plan = dry(&[]);
    assert!(plan.contains("ревью: модель opus, усилие high, исправлений — medium, кругов не больше 3, предел $10 (до 100 строк — $2, до 500 — $5)\n"), "{plan}");
    assert!(dry(&["--no-review"]).contains("ревью: выключено флагом --no-review\n"));
    fs::create_dir_all(s.root.join("home/.config/bdvr")).unwrap();
    s.file("home/.config/bdvr/config.json", r#"{"review":{"enabled":false}}"#);
    assert!(dry(&[]).contains("ревью: выключено настройкой\n"));
    let person = r#"{"review":{"model":"sonnet","effort":"low","budget":1,"small_budget":3,"fixes_effort":"low"}}"#;
    s.file("home/.config/bdvr/config.json", person);
    s.file("project/.bdv/config.json", "{}");
    let plan = dry(&[]);
    assert!(
        plan.contains(
            "усилие low, исправлений — low, кругов не больше 3, предел $1 (до 100 строк — $1, до 500 — $1)\n"
        ),
        "{plan}"
    );
    let out = text(&s.run(&["run", "--epic", "shop-5"]));
    assert!(out.contains("влито в develop"), "{out}");
    let args = fs::read_to_string(s.root.join("look-args")).unwrap();
    for flags in ["--model\nsonnet\n", "--effort\nlow\n", "--max-budget-usd\n1\n"] {
        assert!(args.contains(flags), "нет {flags}: {args}");
    }
}

#[test]
fn a_wrong_review_model_calls_the_human_and_resume_takes_the_fixed_one() {
    let s = Stand::new("review_model");
    s.git(&["branch", "develop"]);
    s.file("looked", "");
    s.file(
        "tasks.json",
        r#"[{"id":"shop-5","status":"open","title":"Эпик","issue_type":"epic"},
{"id":"shop-6","status":"open","title":"Схема","labels":["complexity:simple"],"parent":"shop-5"}]"#,
    );
    fs::create_dir_all(s.root.join("home/.config/bdvr")).unwrap();
    s.file("home/.config/bdvr/config.json", r#"{"review":{"model":"claude-opus-5-55"}}"#);
    // Повторять такое очередь стала бы без конца: ждём с пределом.
    let said = s.root.join("said");
    let mut run = s.command(&["run", "--epic", "shop-5"]).stdout(fs::File::create(&said).unwrap()).spawn().unwrap();
    let since = Instant::now();
    while run.try_wait().unwrap().is_none() {
        if since.elapsed() > Duration::from_secs(90) {
            run.kill().unwrap();
            panic!("очередь не остановилась: {}", fs::read_to_string(&said).unwrap());
        }
        thread::sleep(Duration::from_millis(200));
    }
    let out = fs::read_to_string(&said).unwrap();
    assert!(out.contains("ревью не ответило") && out.contains("claude-opus-5-55"), "{out}");
    s.file("home/.config/bdvr/config.json", r#"{"review":{"model":"sonnet"}}"#);
    let out = text(&s.run(&["resume"]));
    assert!(out.contains("влито в develop"), "{out}");
}

#[test]
fn config_of_the_project_wins_and_a_bdv_file_is_imported_once() {
    use std::os::unix::fs::symlink;
    let s = Stand::new("config-project");
    let ok = |args: &[&str]| {
        let out = s.run(args);
        assert!(out.status.success(), "{args:?}: {}", text(&out));
        String::from_utf8(out.stdout).unwrap()
    };
    let line = |key: &str| ok(&["config", key]).split_whitespace().collect::<Vec<_>>().join(" ");
    let file = s.root.join("project/.bdv/config.json");

    ok(&["config", "unset", "queue.cap", "--project"]);
    assert!(!file.exists(), "убирать было нечего");
    fs::create_dir_all(s.root.join("home/.config/bdvr")).unwrap();
    s.file("home/.config/bdvr/config.json", r#"{"queue":{"cap":15}}"#);
    fs::create_dir_all(file.parent().unwrap()).unwrap();
    fs::write(&file, r#"{"mine":{"a":1}}"#).unwrap();
    ok(&["config", "set", "queue.cap", "25", "--project"]);
    let json: serde_json::Value = serde_json::from_str(&fs::read_to_string(&file).unwrap()).unwrap();
    assert_eq!(json, serde_json::json!({"mine":{"a":1},"queue":{"cap":25}}));
    assert!(line("queue.cap").starts_with("queue.cap 25 этот проект "), "{}", line("queue.cap"));
    // Рабочая копия задачи свой файл не подсовывает: читается папка проекта.
    s.git(&["worktree", "add", "-q", "../copy"]);
    fs::create_dir_all(s.root.join("copy/.bdv")).unwrap();
    s.file("copy/.bdv/config.json", r#"{"queue":{"cap":99}}"#);
    let inner = text(&s.command(&["config", "queue.cap"]).current_dir(s.root.join("copy")).output().unwrap());
    assert!(inner.contains("этот проект") && inner.contains("25"), "{inner}");
    let dry = ok(&["run", "--all", "--no-branch", "--dry-run"]);
    assert!(dry.lines().any(|l| l.starts_with("queue.cap") && l.contains("25") && l.contains("этот проект")), "{dry}");
    ok(&["config", "unset", "queue.cap", "--project"]);
    assert!(line("queue.cap").starts_with("queue.cap 15 все проекты "));
    assert!(fs::read_to_string(&file).unwrap().contains("mine"));

    // Ссылку сторож слияния не видит: правка её цели прошла бы мимо него.
    fs::remove_file(&file).unwrap();
    fs::write(s.root.join("project/elsewhere.json"), r#"{"queue":{"cap":99}}"#).unwrap();
    symlink("../elsewhere.json", &file).unwrap();
    assert!(line("queue.cap").starts_with("queue.cap 15 все проекты "));
    assert!(!s.run(&["config", "set", "queue.cap", "3", "--project"]).status.success());
    assert!(fs::read_to_string(s.root.join("project/elsewhere.json")).unwrap().contains("99"));
    fs::remove_file(&file).unwrap();

    // bdv: взятое записано в файл человека, заданное раньше не затирается.
    let old = r#"{"ui":{"parallel":"3","tests":"later"},"agent":{"task_budget_usd":7}}"#;
    fs::create_dir_all(s.root.join("home/.config/bdv")).unwrap();
    s.file("home/.config/bdv/config.json", old);
    let said = ok(&["config", "import"]);
    for word in ["queue.parallel = 3", "ui.tests", "agent.task_budget_usd", "queue.cap"] {
        assert!(said.contains(word), "{word}: {said}");
    }
    assert!(line("queue.parallel").starts_with("queue.parallel 3 все проекты "));
    assert!(line("queue.cap").starts_with("queue.cap 15 все проекты "));
    assert_eq!(fs::read_to_string(s.root.join("home/.config/bdv/config.json")).unwrap(), old);
    let bdvr = s.root.join("home/.config/bdvr/config.json");
    let was = fs::read_to_string(&bdvr).unwrap();
    assert!(!ok(&["config", "import"]).contains("queue.parallel = 3"));
    assert_eq!(fs::read_to_string(&bdvr).unwrap(), was);
}

#[test]
fn config_shows_and_changes_the_file_of_the_person() {
    use std::os::unix::fs::symlink;
    let s = Stand::new("config");
    let file = s.root.join("home/.config/bdvr/config.json");
    let mode = |p: &Path| fs::metadata(p).unwrap().permissions().mode() & 0o777;
    let ok = |args: &[&str]| {
        let out = s.run(args);
        assert!(out.status.success(), "{args:?}: {}", text(&out));
        String::from_utf8(out.stdout).unwrap()
    };
    let refused = |args: &[&str], said: &str| {
        let was = fs::read_to_string(&file).ok();
        let out = s.run(args);
        assert!(!out.status.success() && text(&out).contains(said), "{args:?}: {}", text(&out));
        assert_eq!(fs::read_to_string(&file).ok(), was, "{args:?}");
    };

    let all = ok(&["config"]);
    let line = |all: &str, key: &str| {
        let found = all.lines().find(|l| l.contains(key)).unwrap_or_else(|| panic!("{key}: {all}"));
        found.split_whitespace().collect::<Vec<_>>().join(" ")
    };
    assert!(all.starts_with("Очередь\n"), "{all}");
    assert!(line(&all, "queue.parallel").starts_with("queue.parallel 1 умолчание "), "{all}");
    assert!(line(&all, "queue.ask").starts_with("queue.ask нет умолчание "), "{all}");
    assert!(line(&all, "queue.cap").starts_with("queue.cap 40 умолчание "), "{all}");
    refused(&["config", "set", "queue.parallel", "4"], "от 1 до 3");
    refused(&["config", "set", "queue.cap", "-5"], "целое число долларов");
    refused(&["config", "set", "queue.speed", "1"], "queue.parallel, queue.ask, queue.cap");
    refused(&["config", "queue.speed"], "нет настройки");
    ok(&["config", "unset", "queue.cap"]);
    assert!(!file.exists(), "убирать было нечего");

    refused(&["config", "set", "keys.drop", "p"], "клавиша «p» занята: «Пауза очереди» (keys.pause)");
    refused(&["config", "set", "keys.drop", "q"], "выход");
    refused(&["config", "set", "keys.drop", "d", "--project"], "только в вашем файле");
    ok(&["config", "set", "keys.drop", "d"]);
    ok(&["config", "set", "keys.pause", "x"]);
    refused(&["config", "unset", "keys.drop"], "клавиша «x» занята");
    ok(&["config", "unset", "keys.pause"]);
    ok(&["config", "unset", "keys.drop"]);

    ok(&["config", "set", "queue.parallel", "2"]);
    ok(&["config", "set", "queue.ask", "да"]);
    assert_eq!(mode(&file), 0o600);
    assert_eq!(mode(file.parent().unwrap()), 0o700);
    let one = ok(&["config", "queue.parallel"]);
    assert_eq!(one.lines().count(), 1, "{one}");
    assert!(line(&one, "queue.parallel").starts_with("queue.parallel 2 все проекты "), "{one}");
    ok(&["config", "unset", "queue.parallel"]);
    assert!(line(&ok(&["config", "queue.parallel"]), "queue").starts_with("queue.parallel 1 умолчание "));

    s.file("home/.config/bdvr/config.json", r#"{"queue":{"parallel":7,"cap":15},"mine":{"a":1}}"#);
    let out = s.run(&["config"]);
    let warned = String::from_utf8_lossy(&out.stderr).into_owned();
    assert!(out.status.success() && warned.contains("queue.parallel") && warned.contains("mine.a"), "{warned}");
    let all = String::from_utf8(out.stdout).unwrap();
    assert!(line(&all, "queue.parallel").starts_with("queue.parallel 1 умолчание "), "{all}");
    assert!(line(&all, "queue.cap").starts_with("queue.cap 15 все проекты "), "{all}");
    ok(&["config", "set", "queue.ask", "нет"]);
    assert!(fs::read_to_string(&file).unwrap().contains(r#""mine""#));

    s.file("home/.config/bdvr/config.json", "{ cap: 15");
    assert!(text(&s.run(&["config"])).contains("не JSON"));
    refused(&["config", "set", "queue.cap", "20"], "не JSON");

    // Файл из своих dotfiles остаётся ссылкой, а $XDG_CONFIG_HOME переносит его целиком.
    fs::remove_file(&file).unwrap();
    s.file("dotfiles.json", "{}");
    symlink(s.root.join("dotfiles.json"), &file).unwrap();
    ok(&["config", "set", "queue.cap", "20"]);
    assert!(fs::symlink_metadata(&file).unwrap().file_type().is_symlink());
    assert!(fs::read_to_string(s.root.join("dotfiles.json")).unwrap().contains("20"));
    let out =
        s.command(&["config", "set", "queue.cap", "25"]).env("XDG_CONFIG_HOME", s.root.join("xdg")).output().unwrap();
    assert!(out.status.success(), "{}", text(&out));
    assert!(fs::read_to_string(s.root.join("xdg/bdvr/config.json")).unwrap().contains("25"));
}

#[test]
fn the_week_limit_is_told_by_status_and_lifted_by_resume() {
    let s = Stand::new("week");
    s.file("looked", ""); // ревью дефектов не найдёт
    let dry = text(&s.run(&["run", "--group", "rel", "--dry-run", "--week-limit", "10"]));
    let line = dry.lines().find(|l| l.starts_with("queue.week_limit")).unwrap_or_else(|| panic!("{dry}"));
    assert!(line.contains("10    флаг запуска"), "{line}");
    // Поддельный claude говорит: неделя потрачена на 20%.
    let held = s.run(&["run", "--group", "rel", "--week-limit", "10", "--detach"]);
    assert_eq!(held.status.code(), Some(0), "{}", text(&held));
    s.until(&["status"], "ждёт shop-1: лимит «неделя»: потрачено 20%, предел 10%, сброс ");
    let status = text(&s.run(&["status"]));
    assert!(status.contains("bdvr config set queue.week_limit <N>, затем bdvr resume"), "{status}");
    assert!(status.contains("лимит «неделя»: 20% потрачено, предел 10%, "), "{status}");
    let json = text(&s.run(&["status", "--json"]));
    assert!(json.contains("\"kind\": \"week_limit\"") && json.contains("\"limit\": 10"), "{json}");
    assert!(s.calls().is_empty(), "{:?}", s.calls());
    assert!(s.run(&["config", "set", "queue.week_limit", "30"]).status.success());
    let more = text(&s.run(&["resume"]));
    assert!(more.contains("настройка queue.week_limit: было 10, стало 30"), "{more}");
    s.until(&["status"], "очереди нет");
}

#[test]
fn delays_are_told_on_pause_and_only_while_the_queue_is_led() {
    let s = Stand::new("delays");
    let mut queue = s.command(&["run", "--group", "rel", "--week-limit", "10"]).spawn().unwrap();
    s.until(&["status"], "ждёт shop-1: лимит «неделя»");
    queue.kill().unwrap(); // kill -9: запись о задержке остаётся на доске
    queue.wait().unwrap();
    let status = text(&s.run(&["status"]));
    assert!(status.contains("никто не ведёт") && !status.contains("ждёт shop"), "{status}");
    assert!(status.contains("20% потрачено, предел 10%, "), "{status}");
    let json = text(&s.run(&["status", "--json"]));
    assert!(json.contains("\"delayed\": []"), "{json}");

    assert!(s.run(&["resume", "--detach"]).status.success());
    s.until(&["status"], "ждёт shop-1: лимит «неделя»");
    s.run(&["pause"]);
    s.until(&["status"], "вы поставили её на паузу");
    let status = text(&s.run(&["status"]));
    assert!(status.contains("ждёт shop-1: лимит «неделя»"), "{status}");
    assert!(s.run(&["stop"]).status.success());
}

const FABLE_SPENT: &str = r#"{"result":"Current week (all models): 40% used · resets 11am (Asia/Tashkent)\nCurrent week (Fable): 90% used · resets 11am (Asia/Tashkent)"}"#;

#[test]
fn a_week_window_of_an_unused_model_is_not_told_by_status() {
    let s = Stand::new("week-unused");
    s.file("usage", FABLE_SPENT);
    // Очередь стоит на вопросе «начинать ли», прочитав лимиты: пока она есть, status их печатает.
    assert!(s.run(&["run", "--group", "rel", "--ask", "--detach"]).status.success());
    s.until(&["status"], "лимит «неделя, Fable»: 90% потрачено");
    let status = text(&s.run(&["status"]));
    assert!(!status.contains("ждёт shop") && !status.contains("ждут shop"), "{status}");
    let json = text(&s.run(&["status", "--json"]));
    assert!(json.contains("\"delayed\": []"), "{json}");
    assert!(s.run(&["stop"]).status.success());
}

/// Сложность задачи без метки оценщик называет раньше, чем сверяется предел её модели.
#[test]
fn a_week_window_of_a_model_holds_the_task_the_rater_gives_it() {
    let s = Stand::new("week-rated");
    s.file("looked", "");
    s.file("usage", FABLE_SPENT);
    assert!(s.run(&["config", "set", "models.hard", "fable"]).status.success());
    assert!(s.run(&["run", "--group", "rel", "--detach"]).status.success());
    s.until(&["status"], ": лимит «неделя, Fable»: потрачено 90%, предел 85%");
    s.until(&["status"], "сделано: shop-1");
    std::thread::sleep(std::time::Duration::from_secs(2));
    let started = s.calls().iter().map(|c| c.join(" ")).collect::<Vec<_>>();
    assert!(!started.iter().any(|c| c.contains("fable")), "{started:?}");
    assert!(s.run(&["stop"]).status.success());
}

#[test]
fn run_takes_defaults_from_the_settings_and_resume_applies_the_new_ones() {
    let s = Stand::new("defaults");
    s.file("looked", ""); // ревью дефектов не найдёт
    let set = |key: &str, value: &str| assert!(s.run(&["config", "set", key, value]).status.success(), "{key}");
    set("queue.ask", "да");
    set("queue.cap", "12");
    set("queue.effort", "model");
    set("queue.budget", "90");
    set("queue.prompt", "/bdvr-implement {id}");
    let dry = |extra: &[&str]| text(&s.run(&[&["run", "--group", "rel", "--dry-run"][..], extra].concat()));
    let line = |all: &str, key: &str| {
        let found = all.lines().find(|l| l.split_whitespace().next() == Some(key));
        found.unwrap_or_else(|| panic!("{key}: {all}")).split_whitespace().take(5).collect::<Vec<_>>().join(" ")
    };
    let out = dry(&[]);
    assert!(line(&out, "queue.ask").starts_with("queue.ask да все проекты"), "{out}");
    assert!(line(&out, "queue.pace").starts_with("queue.pace нет умолчание"), "{out}");
    assert!(out.contains("пределы: задача $12 или 20 млн токенов на все её сессии, запуск $90, сутки нет"), "{out}");
    assert!(!out.contains("--effort"), "model — без флага усилия: {out}");
    let out = dry(&["--ask=false", "--cap", "5", "--effort", "high", "--budget", "3"]);
    assert!(line(&out, "queue.ask").starts_with("queue.ask нет флаг запуска"), "{out}");
    assert!(line(&out, "queue.cap").starts_with("queue.cap 5 флаг запуска"), "{out}");
    assert!(out.contains("  --effort\n  high\n") && out.contains("запуск $3,"), "{out}");

    let asked = s.run(&["run", "--group", "rel"]);
    assert_eq!(asked.status.code(), Some(3), "{}", text(&asked));
    set("queue.ask", "нет");
    set("queue.cap", "1");
    let more = s.run(&["resume"]);
    assert_eq!(more.status.code(), Some(0), "{}", text(&more));
    assert!(text(&more).contains("настройка queue.ask: было да, стало нет"), "{}", text(&more));
    assert!(text(&s.run(&["log"])).contains("настройка queue.ask: было да, стало нет"));
}

#[test]
fn status_lists_every_session_of_the_project_and_tasks_without_one() {
    let s = Stand::new("sessions");
    s.file(
        "tasks.json",
        r#"[{"id":"shop-1","status":"in_progress","title":"Схема"},{"id":"shop-2","status":"in_progress","title":"API"},
{"id":"shop-3","status":"open","title":"Отчёт"}]"#,
    );
    // Рабочая копия задачи лежит вне папки проекта.
    s.git(&["worktree", "add", "-q", "../copy"]);
    let at = |dir: &str| s.root.join(dir).display().to_string();
    let (project, copy, other) = (at("project"), at("copy"), at("home"));
    let agent = |id: &str, name: &str, cwd: &str, rest: &str| {
        format!(r#"{{"id":"{id}","sessionId":"{id}-full","kind":"background","name":"{name}","cwd":"{cwd}",{rest}}}"#)
    };
    let agents = [
        agent("done1", "shop-2 API", &project, r#""status":"idle","state":"working""#),
        agent("busy1", "shop-1 Схема", &copy, r#""pid":1,"state":"working""#),
        agent("mute1", r"раз\u001bбор", &project, r#""pid":1,"state":"working""#),
        agent("back1", "shop-3 Отчёт", &project, r#""pid":1,"state":"done""#),
        agent("asks1", "вопрос", &project, r#""pid":1,"state":"blocked","waitingFor":"input needed""#),
        agent("alien", "shop-2 чужой проект", &other, r#""pid":1,"state":"working""#),
        format!(
            r#"{{"sessionId":"term0000-long","kind":"interactive","name":"сама","cwd":"{project}","pid":1,"status":"idle"}}"#
        ),
    ];
    s.file("agents.json", &format!("[{}]", agents.join(",")));
    let journals = s.root.join("home/.claude/projects/p");
    fs::create_dir_all(&journals).unwrap();
    let journal = |id: &str, body: String| fs::write(journals.join(format!("{id}-full.jsonl")), body).unwrap();
    let said = |at: Timestamp| {
        format!(
            "{{\"type\":\"assistant\",\"timestamp\":\"{at}\",\"message\":{{\"content\":[{{\"type\":\"text\",\"text\":\"иду\"}}]}}}}\n"
        )
    };
    let now = Timestamp::now();
    let old = now - jiff::SignedDuration::from_mins(20);
    journal("busy1", said(now));
    journal("mute1", said(old));
    let started = format!(
        "{{\"type\":\"user\",\"timestamp\":\"{old}\",\"toolUseResult\":{{\"backgroundTaskId\":\"b1\"}},\"message\":{{\"content\":[]}}}}\n"
    );
    let ended = format!("{{\"type\":\"system\",\"subtype\":\"turn_duration\",\"timestamp\":\"{old}\"}}\n");
    journal("back1", said(old) + &started + &ended);
    // Так `claude agents` часами называет закончившую [замер 22.12.2026]: верить надо журналу.
    journal("done1", said(old) + &ended);

    let out = s.run(&["status", "--sessions"]);
    assert!(out.status.success(), "{}", text(&out));
    let lines: Vec<String> = text(&out).lines().map(str::to_owned).collect();
    assert_eq!(
        lines,
        [
            "asks1  —  ждёт вас  вопрос",
            "mute1  —  молчит  разбор",
            "busy1  shop-1  работает  shop-1 Схема",
            "back1  shop-3  ждёт свою команду  shop-3 Отчёт",
            "done1  shop-2  закончила  shop-2 API",
            "term0000  —  закончила  сама",
            "в работе без сессии: shop-2",
        ]
    );

    let json: serde_json::Value = serde_json::from_slice(&s.run(&["status", "--sessions", "--json"]).stdout).unwrap();
    assert_eq!(json["sessions"][0]["state"], "waits_for_user", "{json}");
    assert_eq!(json["sessions"][3]["state"], "waits_for_command", "{json}");
    assert_eq!(json["sessions"][2]["issue"], "shop-1", "{json}");
    assert_eq!(json["without_session"], serde_json::json!(["shop-2"]), "{json}");

    // Конец фоновой команды пришёл уведомлением: сессия больше ничего не ждёт.
    let notice = format!(
        "{{\"type\":\"queue-operation\",\"operation\":\"enqueue\",\"timestamp\":\"{old}\",\"content\":\"<task-notification>\\n<task-id>b1</task-id>\\n<status>completed</status>\"}}\n"
    );
    journal("back1", said(old) + &started + &ended + &notice);
    assert!(text(&s.run(&["status", "--sessions"])).contains("back1  shop-3  закончила"));

    s.file("null", "");
    let out = text(&s.run(&["status", "--sessions"]));
    assert!(out.contains("не прочитался") && !out.contains("сессий в проекте нет"), "{out}");
    s.file("empty", "");
    let json: serde_json::Value = serde_json::from_slice(&s.run(&["status", "--sessions", "--json"]).stdout).unwrap();
    assert!(json["sessions"].is_null() && json["error"].is_string(), "{json}");

    assert!(text(&s.run(&["status"])).contains("очереди нет"));
    s.file("agents.json", "[]");
    let out = text(&s.run(&["status", "--sessions"]));
    assert!(out.contains("сессий в проекте нет") && out.contains("в работе без сессии: shop-1, shop-2"), "{out}");
}

#[test]
fn group_lists_closed_count_and_the_next_task() {
    let s = Stand::new("group_list");
    s.file(
        "tasks.json",
        r#"[{"id":"shop-1","status":"open","title":"Схема","labels":["group:rel"]},
{"id":"shop-2","status":"open","title":"API","labels":["group:rel"],
 "dependencies":[{"issue_id":"shop-2","depends_on_id":"shop-1","type":"blocks"}]},
{"id":"shop-3","status":"closed","title":"Старое","labels":["group:api"]}]"#,
    );
    let out = text(&s.run(&["group"]));
    assert!(out.contains("rel: закрыто 0 из 2, следующая shop-1"), "{out}");
    assert!(out.contains("api: закрыто 1 из 1, следующей нет"), "{out}");
    let json = text(&s.run(&["group", "--json"]));
    assert!(json.contains("\"name\": \"rel\"") && json.contains("\"next\": \"shop-1\""), "{json}");
    assert!(json.contains("\"closed\": 1") && json.contains("\"total\": 1"), "{json}");
}

#[test]
fn group_with_no_groups_says_how_to_make_one() {
    let s = Stand::new("group_none");
    s.file("tasks.json", r#"[{"id":"shop-1","status":"open","title":"Схема","labels":["complexity:simple"]}]"#);
    let out = text(&s.run(&["group"]));
    assert!(out.contains("групп нет") && out.contains("bdvr group add"), "{out}");
    assert!(text(&s.run(&["group", "--json"])).trim() == "[]", "{out}");
}

#[test]
fn group_add_takes_short_numbers_and_an_unknown_task_changes_nothing() {
    let s = Stand::new("group_add");
    s.file(
        "tasks.json",
        r#"[{"id":"shop-1","status":"open","title":"Схема","labels":["group:rel"]},
{"id":"shop-2","status":"open","title":"API","labels":["complexity:simple"]}]"#,
    );
    let refused = s.run(&["group", "add", "api", "2", "nope-5"]);
    assert!(!refused.status.success() && text(&refused).contains("нет задачи nope-5"), "{}", text(&refused));
    let tasks = fs::read_to_string(s.root.join("tasks.json")).unwrap();
    assert!(!tasks.contains("group:api"), "{tasks}");

    let added = text(&s.run(&["group", "add", "api", "2"]));
    assert!(added.contains("группа api создана") && added.contains("shop-2 в группе api"), "{added}");
    let tasks = fs::read_to_string(s.root.join("tasks.json")).unwrap();
    assert!(tasks.contains(r#""labels":["group:api","complexity:simple"]"#), "{tasks}");

    let again = text(&s.run(&["group", "add", "api", "2"]));
    assert!(!again.contains("создана"), "{again}");
    assert!(text(&s.run(&["group"])).contains("api: закрыто 0 из 1, следующая shop-2"));
}

#[test]
fn group_name_with_space_or_comma_is_refused() {
    let s = Stand::new("group_name");
    s.file("tasks.json", r#"[{"id":"shop-1","status":"open","title":"Схема","labels":["complexity:simple"]}]"#);
    for name in ["два слова", "rel,api", ""] {
        let out = s.run(&["group", "add", name, "1"]);
        assert!(!out.status.success() && text(&out).contains("не годится"), "{name}: {}", text(&out));
    }
    assert!(!fs::read_to_string(s.root.join("tasks.json")).unwrap().contains("group:"));
}

#[test]
fn group_remove_takes_tasks_out_and_keeps_them() {
    let s = Stand::new("group_remove");
    s.file(
        "tasks.json",
        r#"[{"id":"shop-1","status":"open","title":"Схема","labels":["group:rel"]},
{"id":"shop-2","status":"open","title":"API","labels":["complexity:simple","group:rel"]}]"#,
    );
    let out = text(&s.run(&["group", "remove", "rel", "2", "1"]));
    assert!(out.contains("shop-2 снят с группы rel") && out.contains("shop-1 снят с группы rel"), "{out}");
    let tasks = fs::read_to_string(s.root.join("tasks.json")).unwrap();
    assert!(!tasks.contains("group:rel") && tasks.contains(r#""shop-1""#) && tasks.contains(r#""shop-2""#), "{tasks}");
    let gone = text(&s.run(&["group", "remove", "rel", "1"]));
    assert!(gone.contains("нет группы rel"), "{gone}");
}

#[test]
fn group_remove_of_a_task_outside_the_group_is_skipped() {
    let s = Stand::new("group_skip");
    s.file(
        "tasks.json",
        r#"[{"id":"shop-1","status":"open","title":"Схема","labels":["group:rel"]},
{"id":"shop-2","status":"open","title":"API","labels":["complexity:simple"]}]"#,
    );
    let out = text(&s.run(&["group", "remove", "rel", "2"]));
    assert!(out.contains("shop-2 не в группе rel: пропущена"), "{out}");
    assert!(!out.contains("снят с группы"), "{out}");
}

#[test]
fn group_delete_names_the_count_and_keeps_the_tasks() {
    let s = Stand::new("group_delete");
    s.file(
        "tasks.json",
        r#"[{"id":"shop-1","status":"open","title":"Схема","labels":["group:rel"]},
{"id":"shop-2","status":"closed","title":"API","labels":["complexity:simple","group:rel"]}]"#,
    );
    let out = text(&s.run(&["group", "delete", "rel"]));
    assert!(out.contains("в группе rel задач: 2") && out.contains("сами задачи остаются"), "{out}");
    let tasks = fs::read_to_string(s.root.join("tasks.json")).unwrap();
    assert!(!tasks.contains("group:rel") && tasks.contains(r#""id":"shop-1""#), "{tasks}");
    assert!(text(&s.run(&["group"])).contains("групп нет"));
    assert!(text(&s.run(&["group", "delete", "rel"])).contains("нет группы rel"));
}

#[test]
fn merge_names_pairs_shows_changes_and_survives_a_broken_bd() {
    let s = Stand::new("merge");
    s.file(
        "tasks.json",
        r#"[{"id":"shop-1","status":"open","title":"Схема","description":"Первое","labels":["complexity:simple"]},
{"id":"shop-2","status":"open","title":"API","description":"Второе","labels":["complexity:medium"],
 "dependencies":[{"issue_id":"shop-2","depends_on_id":"shop-1","type":"blocks"}]}]"#,
    );
    let written = || fs::read_to_string(s.root.join("written")).unwrap_or_default();
    let pairs = text(&s.run(&["merge"]));
    assert!(pairs.contains("shop-2 ждёт только shop-1") && pairs.contains("bdvr merge shop-1 shop-2"), "{pairs}");

    let dry = text(&s.run(&["merge", "1", "2", "--dry-run"]));
    assert!(dry.contains("Второе") && dry.contains("shop-2 закрывается как дубль shop-1"), "{dry}");
    assert_eq!(written(), "");

    s.file("broke", "");
    let failed = s.run(&["merge", "1", "2"]);
    assert!(!failed.status.success() && text(&failed).contains("database is locked"), "{}", text(&failed));
    // Текст уже у главной, а вторая ещё открыта.
    let first = written();
    assert!(first.contains("update shop-1 --description=Первое") && first.contains("Второе"), "{first}");
    assert!(first.contains("--add-label complexity:medium --remove-label complexity:simple"), "{first}");
    assert!(first.contains("dep remove shop-2 shop-1") && !first.contains("duplicate"), "{first}");
    // Открытая и ничего не ждущая задача досталась бы идущей очереди: сначала она откладывается.
    assert!(first.find("defer shop-2").unwrap() < first.find("dep remove").unwrap(), "{first}");
    assert!(text(&failed).contains("задачи отложены"), "{}", text(&failed));

    let done = s.run(&["merge", "1", "2"]);
    assert!(done.status.success(), "{}", text(&done));
    assert!(written().contains("duplicate shop-2 --of shop-1\n"), "{}", written());
}

/// Идущая очередь читает bd и между шагами: главная ей не видна, пока не получит чужих блокеров,
/// а повтор после сбоя доделывает начатое.
#[test]
fn a_broken_merge_keeps_the_main_task_from_the_queue_until_the_repeat() {
    for (name, refuse) in [("text", "update shop-1 --description"), ("blocker", "dep add shop-1 shop-3")] {
        let s = Stand::new(&format!("merge_broken_{name}"));
        s.file(
            "tasks.json",
            r#"[{"id":"shop-1","status":"open","title":"Схема","description":"Первое","labels":["group:rel"]},
{"id":"shop-2","status":"open","title":"API","description":"Второе","labels":["group:rel"],
 "dependencies":[{"issue_id":"shop-2","depends_on_id":"shop-3","type":"blocks"}]},
{"id":"shop-3","status":"open","title":"Права","labels":["group:rel"]}]"#,
        );
        s.file("refuse", refuse);
        let failed = s.run(&["merge", "1", "2"]);
        assert!(!failed.status.success() && text(&failed).contains("повторите команду"), "{}", text(&failed));
        let tasks = || fs::read_to_string(s.root.join("tasks.json")).unwrap();
        assert!(tasks().contains(r#""id":"shop-1","status":"deferred""#), "{name}: {}", tasks());
        let group = text(&s.run(&["group"]));
        assert!(group.contains("следующая shop-3"), "{name}: {group}");
        let alone = s.run(&["run", "--epic", "shop-1", "--dry-run"]);
        assert!(!alone.status.success() && text(&alone).contains("bdvr merge shop-1 shop-2"), "{}", text(&alone));

        let done = s.run(&["merge", "1", "2"]);
        assert!(done.status.success(), "{name}: {}", text(&done));
        let written = fs::read_to_string(s.root.join("written")).unwrap();
        let hidden = "defer shop-2\nupdate shop-1 --status deferred --add-label merging:shop-2\n";
        assert!(written.starts_with(hidden), "{written}");
        assert!(written.ends_with("update shop-1 --status open --remove-label merging:shop-2\n"), "{written}");
        assert!(written.contains("dep add shop-1 shop-3\n") && written.contains("Второе"), "{written}");
        assert!(tasks().contains(r#""id":"shop-1","status":"open""#) && !tasks().contains("merging:"), "{}", tasks());
    }
}

/// Отказ, пока задачи только прячутся: главная остаётся у очереди, а повтор возможен.
#[test]
fn a_merge_that_did_not_begin_leaves_the_main_task_to_the_queue() {
    for (name, refuse) in [("source", "defer shop-2"), ("main", "update shop-1 --status deferred")] {
        let s = Stand::new(&format!("merge_not_begun_{name}"));
        s.file(
            "tasks.json",
            r#"[{"id":"shop-1","status":"open","title":"Схема","description":"Первое","labels":["group:rel"]},
{"id":"shop-2","status":"open","title":"API","description":"Второе","labels":["group:rel"]}]"#,
        );
        s.file("refuse", refuse);
        let failed = s.run(&["merge", "1", "2"]);
        assert!(!failed.status.success() && text(&failed).contains("bd undefer shop-2"), "{}", text(&failed));
        let tasks = || fs::read_to_string(s.root.join("tasks.json")).unwrap();
        assert!(tasks().contains(r#""id":"shop-1","status":"open""#), "{name}: {}", tasks());
        assert!(!tasks().contains("merging:"), "{name}: {}", tasks());

        let done = s.run(&["merge", "1", "2"]);
        assert!(done.status.success(), "{name}: {}", text(&done));
        assert!(!tasks().contains("merging:"), "{name}: {}", tasks());
    }
}

/// Доска с очередью — у основной папки: из рабочей копии взятые очередью задачи те же.
#[test]
fn merge_from_a_worktree_keeps_the_tasks_of_the_queue() {
    let s = Stand::new("merge_worktree");
    s.file("broken", "");
    assert_eq!(s.run(&["run", "--group", "rel"]).status.code(), Some(3));
    s.git(&["worktree", "add", "-q", "../copy"]);
    let out = s.command(&["merge", "shop-2", "shop-1"]).current_dir(s.root.join("copy")).output().unwrap();
    assert!(!out.status.success() && text(&out).contains("shop-1: уже в работе"), "{}", text(&out));
}

/// Проект в подпапке репозитория остаётся собой и из рабочей копии: у него своя база и доска.
#[test]
fn status_sessions_keeps_a_project_in_a_subfolder() {
    let s = Stand::new("sessions_subfolder");
    fs::create_dir_all(s.root.join("project/apps/web/.beads")).unwrap();
    s.file("project/apps/web/.beads/keep", "");
    fs::create_dir_all(s.root.join("project/apps/web/.bdv")).unwrap();
    s.file("project/apps/web/.bdv/env", "STAND\n");
    s.git(&["add", "apps"]);
    s.git(&["commit", "-qm", "подпроект"]);
    s.git(&["worktree", "add", "-q", "../copy"]);
    let agent = |id: &str, cwd: &str| {
        let cwd = s.root.join(cwd).display().to_string();
        format!(r#"{{"id":"{id}","sessionId":"{id}-full","kind":"background","name":"{id}","cwd":"{cwd}","pid":1}}"#)
    };
    s.file("agents.json", &format!("[{},{}]", agent("inside1", "project/apps/web"), agent("above1", "project")));
    for dir in ["project/apps/web", "copy/apps/web"] {
        let out = s.command(&["status", "--sessions"]).current_dir(s.root.join(dir)).output().unwrap();
        let said = text(&out);
        assert!(out.status.success() && said.contains("inside1") && !said.contains("above1"), "{dir}: {said}");
    }
}

#[test]
fn merge_moves_acceptance_checks_to_the_main_task() {
    let s = Stand::new("merge_checks");
    for id in ["shop-1", "shop-2"] {
        let script = format!("test -e {id}.txt\n");
        s.file("check.sh", &script);
        let added = s.run(&["accept", "add", id, "--what", id, "--file", "../check.sh"]);
        assert!(added.status.success(), "{}", text(&added));
    }
    let dry = text(&s.run(&["merge", "shop-1", "shop-2", "--dry-run"]));
    assert!(dry.contains("проверки переходят к shop-1: 1"), "{dry}");
    assert!(text(&s.run(&["accept", "list", "shop-2"])).contains("check-1"));

    let done = s.run(&["merge", "shop-1", "shop-2"]);
    assert!(done.status.success(), "{}", text(&done));
    let main = text(&s.run(&["accept", "list", "shop-1"]));
    assert!(main.contains("check-1") && main.contains("check-1-2") && main.contains("shop-2"), "{main}");
    let gone = text(&s.run(&["accept", "list", "shop-2"]));
    assert!(!gone.contains("check-1"), "{gone}");

    s.file(
        "tasks.json",
        &fs::read_to_string(s.root.join("tasks.json")).unwrap().replace(
            r#""id":"shop-1","status":"open""#,
            r###""description":"## Из задачи shop-2: API","id":"shop-1","status":"open""###,
        ),
    );
    let again = text(&s.run(&["merge", "shop-1", "shop-2"]));
    assert!(again.contains("всё уже объединено"), "{again}");
}

#[test]
fn wait_is_silent_until_the_queue_ends_and_tells_the_time_it_ran_out() {
    let s = Stand::new("wait_done");
    let none = s.run(&["wait"]);
    assert_eq!((none.status.code(), text(&none).contains("очереди нет")), (Some(1), true), "{}", text(&none));
    s.file("looked", "");
    let dir = s.root.join("project/.bdv");
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("check"), "sleep 4\n").unwrap();
    s.git(&["add", "-A"]);
    s.git(&["commit", "-qm", "проверка"]);
    let mut queue = s.command(&["run", "--group", "rel"]).stdout(Stdio::null()).spawn().unwrap();
    s.until(&["log"], "проверяю и вливаю");
    let late = s.run(&["wait", "--timeout", "0"]);
    assert_eq!(late.status.code(), Some(4), "{}", text(&late));
    assert_eq!(text(&late), "срок вышел, очередь идёт: в работе shop-1; сделано задач: 0\n");
    let done = s.run(&["wait"]);
    assert_eq!((done.status.code(), text(&done).as_str()), (Some(0), "всё сделано\n"));
    assert!(queue.wait().unwrap().success());
}

#[test]
fn wait_names_why_the_queue_needs_a_person_and_the_way_on() {
    let s = Stand::new("wait_asked");
    s.file("tasks.json", r#"[{"id":"shop-1","status":"open","title":"Схема","labels":["group:rel"]}]"#);
    s.file("asked", "");
    let queue = s.command(&["run", "--group", "rel", "--quiet"]).stdout(Stdio::null()).spawn().unwrap();
    s.until(&["status"], "какой цвет?");
    // Вопрос задан раньше, чем начали ждать: команда выходит сразу, хотя очередь ещё идёт.
    let asked = s.run(&["wait", "--timeout", "2"]);
    assert_eq!(asked.status.code(), Some(3), "{}", text(&asked));
    assert!(text(&asked).contains("shop-1: спрашивает: какой цвет?"), "{}", text(&asked));
    assert!(text(&asked).contains("дальше: bdvr answer shop-1"), "{}", text(&asked));
    assert!(text(&asked).lines().count() <= 20);
    s.until(&["pause"], "новых задач очередь не возьмёт");
    queue.wait_with_output().unwrap();
    // Никто не ведёт: и об этом, и команда.
    let stands = s.run(&["wait", "--timeout", "2"]);
    assert_eq!(stands.status.code(), Some(3), "{}", text(&stands));
    assert!(
        text(&stands).contains("очередь стоит: вы поставили её на паузу\n  дальше: bdvr resume"),
        "{}",
        text(&stands)
    );
}

/// Три задачи без группы (метка «x» есть, чтобы поддельному bd было куда дописать свою): shop-2 ждёт shop-1, эпик shop-5 и закрытая shop-4 — для отказов.
const LOOSE: &str = r#"[{"id":"shop-1","status":"open","title":"Схема","labels":["x"]},
{"id":"shop-2","status":"open","title":"API","labels":["x"],"dependencies":[{"issue_id":"shop-2","depends_on_id":"shop-1","type":"blocks"}]},
{"id":"shop-3","status":"open","title":"Экран","labels":["group:run-shop-9"]},
{"id":"shop-4","status":"closed","title":"Старое","labels":["x"]},
{"id":"shop-5","status":"open","title":"Эпик","issue_type":"epic"}]"#;

fn written(s: &Stand) -> String {
    fs::read_to_string(s.root.join("written")).unwrap_or_default()
}

#[test]
fn named_tasks_run_as_their_own_group() {
    let s = Stand::new("named_tasks");
    s.file("tasks.json", LOOSE);
    let out = s.run(&["run", "2", "shop-1"]);
    assert_eq!(out.status.code(), Some(0), "{}", text(&out));
    // Порядок по связям, а не по тому, как названы; имя группы — по первой названной.
    assert!(text(&out).contains("сделано: shop-1, shop-2"), "{}", text(&out));
    assert!(written(&s).contains("label add shop-2 group:run-shop-2"), "{}", written(&s));
    assert!(written(&s).contains("label add shop-1 group:run-shop-2"), "{}", written(&s));
    assert!(s.git(&["ls-tree", "--name-only", "run-shop-2-integration"]).contains("shop-2.txt"));
}

#[test]
fn a_named_task_waiting_for_an_unnamed_one_is_said_and_the_rest_go() {
    let s = Stand::new("named_waits");
    s.file("tasks.json", LOOSE);
    let out = s.run(&["run", "2", "3"]);
    let said = text(&out);
    assert!(said.contains("shop-2 не начнётся: ждёт shop-1"), "{said}");
    assert!(said.contains("сделано: shop-3"), "{said}");
    assert_eq!(out.status.code(), Some(3), "{said}");
}

#[test]
fn a_named_task_left_in_progress_is_said() {
    let s = Stand::new("named_in_progress");
    s.file(
        "tasks.json",
        &LOOSE.replacen(r#""id":"shop-1","status":"open""#, r#""id":"shop-1","status":"in_progress""#, 1),
    );
    let said = text(&s.run(&["run", "1", "3"]));
    assert!(said.contains("shop-1 не начнётся: в работе"), "{said}");
    assert!(said.contains("сделано: shop-3"), "{said}");
}

#[test]
fn named_tasks_are_refused_before_bd_is_written() {
    let s = Stand::new("named_refused");
    s.file("tasks.json", LOOSE);
    for (args, why) in [
        (&["run", "1", "4"][..], "shop-4 закрыта"),
        (&["run", "1", "77"][..], "нет задачи 77"),
        (&["run", "1", "5"][..], "shop-5 — эпик"),
        (&["run", "1", "shop-1"][..], "shop-1 названа дважды"),
        (&["run", "1", "--epic", "shop-5"][..], "cannot be used with"),
        (&["run", "1", "--group", "rel"][..], "cannot be used with"),
        (&["run", "1", "--all"][..], "cannot be used with"),
        (&["run"][..], "required"),
    ] {
        let out = s.run(args);
        assert!(!out.status.success() && text(&out).contains(why), "{args:?}: {}", text(&out));
        assert_eq!(written(&s), "", "{args:?}");
    }
    // Чужая открытая задача в группе с тем же именем пошла бы вместе с названными.
    s.file("tasks.json", &LOOSE.replace("group:run-shop-9", "group:run-shop-1"));
    let out = s.run(&["run", "1"]);
    assert!(text(&out).contains("в группе run-shop-1 уже есть другие задачи: shop-3"), "{}", text(&out));
    assert_eq!(written(&s), "");
}

#[test]
fn dry_run_of_named_tasks_writes_nothing() {
    let s = Stand::new("named_dry");
    s.file("tasks.json", LOOSE);
    let out = s.run(&["run", "2", "1", "--dry-run"]);
    let said = text(&out);
    assert_eq!(out.status.code(), Some(0), "{said}");
    assert!(said.contains("группа run-shop-2: shop-1, shop-2"), "{said}");
    assert!(said.contains("/bdvr-implement shop-1"), "{said}");
    assert_eq!(written(&s), "", "{said}");
    assert!(s.calls().is_empty(), "{said}");
}
