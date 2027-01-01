//! Изменения задачи или эпика перед слиянием: что прочесть самому, что уже проверено программой, и
//! файл в редакторе человека.

use std::collections::{BTreeSet, HashMap};
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use bdvr::board::Board;
use bdvr::how::{self, How};
use bdvr::review::Place;
use bdvr::{config, digest, ending, places, rate, rules, settings, work};
use serde::Serialize;

use crate::act::{self, Refusal, Result};

/// Запись доски: что человек прочёл. Ключ — содержимое файла до и после: изменился код — читать снова.
const READ: &str = "read";
/// Дальше строку и файл не читают глазами, а страница от них встаёт.
const WIDE: usize = 2000;
const LONG: usize = 20_000;

#[derive(Debug, Serialize)]
pub struct Review {
    /// Сначала те, что читать самому.
    pub files: Vec<File>,
    /// Коммит, что показан: согласие дают на него.
    pub tip: String,
    pub editor: Option<&'static str>,
}

#[derive(Debug, Serialize)]
pub struct File {
    pub path: String,
    pub kind: Kind,
    pub added: u32,
    pub removed: u32,
    pub place: Option<Mark>,
    pub read: bool,
    pub key: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    Changed,
    New,
    Deleted,
    Binary,
}

/// Почему файл читать самому: `advised` — совет ревью своими словами, остальное называет страница.
#[derive(Debug, PartialEq, Eq, Serialize)]
pub struct Mark {
    pub rule: Rule,
    pub why: Option<String>,
    pub lines: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Rule {
    Advised,
    Risky,
    High,
}

#[derive(Debug, PartialEq, Eq, Serialize)]
pub struct Line {
    pub old: Option<u32>,
    pub new: Option<u32>,
    /// `@` — начало куска.
    pub sign: char,
    pub text: String,
}

#[derive(Debug, Serialize)]
pub struct Lines {
    pub lines: Vec<Line>,
    pub cut: bool,
    /// Коммит, с которого сняты строки: ветка могла уйти после ревью.
    pub tip: String,
}

/// Что сравнивать.
pub struct Scope {
    from: String,
    pub tip: String,
    /// Ветка, где лежит показанный код.
    pub branch: String,
    advised: Vec<Place>,
    high: bool,
}

pub fn commit(project: &Path, name: &str) -> Option<String> {
    places::git(project, &["rev-parse", "--verify", "-q", &format!("{name}^{{commit}}")]).into_iter().next()
}

/// `issue` — эпик или группа, что ждёт слияния, иначе задача со своей веткой.
pub fn scope(home: &Path, project: &Path, board: &Board, issue: &str) -> Result<Scope> {
    let gone = || Refusal::Changed { issue: issue.to_owned() };
    let queue = board.queue()?.ok_or(Refusal::NoQueue)?;
    let how = board.note::<How>(how::KEY)?.ok_or(Refusal::NoQueue)?;
    let into = rules::into_branch(&how, &queue.target).ok_or_else(gone)?;
    if let Some(held) = digest::landing(board)?.filter(|held| held.name == issue) {
        let (from, stopped) = held.range;
        // Человек мог докоммитить в общую ветку после остановки: согласие дают на то, что в ней сейчас.
        // Убранную ветку показывает запись: что с ней стало, разберёт очередь.
        let tip = commit(project, &format!("refs/heads/{into}")).unwrap_or(stopped);
        let advised = digest::advised(board, issue)?;
        return Ok(Scope { from, tip, branch: into, advised, high: false });
    }
    let branch = rules::task_branch(issue);
    let head = |name: &str| commit(project, &format!("refs/heads/{name}")).ok_or_else(gone);
    let all = act::tasks(home, project, board)?.list()?;
    let high = all.iter().any(|is| is.id == issue && rate::risky(is));
    Ok(Scope { from: head(&into)?, tip: head(&branch)?, branch, advised: Vec::new(), high })
}

fn diff(project: &Path, scope: &Scope, how: &[&str], path: Option<&str>) -> Vec<String> {
    let range = format!("{}...{}", scope.from, scope.tip);
    let path = path.map(|path| format!(":(literal){path}"));
    // Настройки проекта не должны запускать свои программы ради показа.
    let mut args = vec!["-c", "core.quotepath=false", "diff", "--no-renames", "--no-ext-diff", "--no-textconv"];
    args.extend_from_slice(how);
    args.push(&range);
    if let Some(path) = &path {
        args.extend(["--", path.as_str()]);
    }
    places::git(project, &args)
}

fn files(project: &Path, scope: &Scope, read: &BTreeSet<String>) -> Vec<File> {
    let out = diff(project, scope, &["--raw", "--numstat", "--no-abbrev", "-z"], None).join("\n");
    let mut fields = out.split('\0');
    let mut files: Vec<File> = Vec::new();
    let mut at = HashMap::new();
    while let Some(field) = fields.next() {
        if let Some(meta) = field.strip_prefix(':') {
            let cols: Vec<&str> = meta.split(' ').collect();
            let (Some(path), [_, _, old, new, status]) = (fields.next(), cols.as_slice()) else { continue };
            let kind = match *status {
                "A" => Kind::New,
                "D" => Kind::Deleted,
                _ => Kind::Changed,
            };
            let key = format!("{old} {new} {path}");
            at.insert(path.to_owned(), files.len());
            let read = read.contains(&key);
            files.push(File { path: path.to_owned(), kind, added: 0, removed: 0, place: None, read, key });
        } else if let [added, removed, path] = field.splitn(3, '\t').collect::<Vec<_>>()[..]
            && let Some(file) = at.get(path).and_then(|i| files.get_mut(*i))
        {
            // У двоичного файла вместо чисел «-».
            if added == "-" {
                file.kind = Kind::Binary;
            }
            (file.added, file.removed) = (added.parse().unwrap_or(0), removed.parse().unwrap_or(0));
        }
    }
    files
}

/// Файл места так, как его называет git: ревью пишет и `./путь`, и путь целиком.
fn named<'a>(place: &'a str, project: &Path) -> &'a str {
    let file = ending::file(place.trim());
    let inside = project.to_str().and_then(|root| file.strip_prefix(root)?.strip_prefix('/'));
    inside.unwrap_or(file).trim_start_matches("./")
}

fn mark(project: &Path, path: &str, advised: &[Place]) -> Option<Mark> {
    match advised.iter().find(|p| named(&p.place, project) == path) {
        Some(p) => {
            let lines = p.place.trim().strip_prefix(ending::file(p.place.trim())).and_then(|l| l.strip_prefix(':'));
            Some(Mark { rule: Rule::Advised, why: Some(p.why.clone()), lines: lines.map(str::to_owned) })
        }
        None => work::is_risky(path).then_some(Mark { rule: Rule::Risky, why: None, lines: None }),
    }
}

/// Совет о месте, которого в разнице нет, не теряется: тогда читать всё, с этим советом.
fn unmatched(project: &Path, files: &mut [File], advised: &[Place]) {
    let lost = advised.iter().find(|p| files.iter().all(|f| f.path != named(&p.place, project)));
    let Some(lost) = lost else { return };
    for file in files.iter_mut().filter(|f| f.place.is_none()) {
        let why = format!("{}: {}", lost.place, lost.why);
        file.place = Some(Mark { rule: Rule::Advised, why: Some(why), lines: None });
    }
}

pub fn review(home: &Path, project: &Path, issue: &str) -> Result<Review> {
    let board = act::board(home, project)?;
    let scope = scope(home, project, &board, issue)?;
    let mut files = files(project, &scope, &read(&board)?);
    for file in &mut files {
        file.place = mark(project, &file.path, &scope.advised);
    }
    unmatched(project, &mut files, &scope.advised);
    // Задача помечена рискованной, а мест никто не назвал: читать всё.
    if scope.high && files.iter().all(|f| f.place.is_none()) {
        for file in &mut files {
            file.place = Some(Mark { rule: Rule::High, why: None, lines: None });
        }
    }
    files.sort_by_key(|f| (f.place.is_none(), std::cmp::Reverse(u64::from(f.added) + u64::from(f.removed))));
    let editor = editor(&apps(home), wanted(home, project).as_deref()).map(|(editor, _)| editor.name);
    Ok(Review { files, tip: scope.tip, editor })
}

fn read(board: &Board) -> Result<BTreeSet<String>> {
    Ok(board.note(READ)?.unwrap_or_default())
}

/// «Прочитал»: ключ — тот, что был на странице, поэтому сменившийся код отметку не получит.
pub fn mark_read(board: &Board, key: String) -> Result<()> {
    let mut all = read(board)?;
    all.insert(key);
    Ok(board.put(READ, &all)?)
}

pub fn lines(home: &Path, project: &Path, issue: &str, path: &str) -> Result<Lines> {
    let board = act::board(home, project)?;
    let scope = scope(home, project, &board, issue)?;
    let known = files(project, &scope, &BTreeSet::new()).iter().any(|f| f.path == path);
    if !known {
        return Err(Refusal::NoFile);
    }
    // Ни `.gitattributes`, ни настройки git не прячут и не красят содержимое.
    let out = diff(project, &scope, &["-U3", "--text", "--no-color"], Some(path));
    Ok(Lines { tip: scope.tip, ..parse(out) })
}

fn parse(out: Vec<String>) -> Lines {
    let mut lines = Vec::new();
    let (mut old, mut new) = (0, 0);
    let mut cut = false;
    for row in out.into_iter().skip_while(|row| !row.starts_with("@@")) {
        if lines.len() == LONG {
            cut = true;
            break;
        }
        let mut chars = row.chars();
        let sign = chars.next().unwrap_or(' ');
        let rest = chars.as_str();
        let line = match sign {
            '@' => {
                let side = |sign| {
                    let word = rest.split(' ').find_map(|w| w.strip_prefix(sign));
                    word.and_then(|w| w.split(',').next()?.parse().ok()).unwrap_or(0)
                };
                (old, new) = (side('-'), side('+'));
                let context = rest.split_once("@@").map_or("", |(_, c)| c.trim_start());
                Line { old: None, new: None, sign, text: context.chars().take(WIDE).collect() }
            }
            '+' | '-' | ' ' => {
                let text = rest.chars().take(WIDE).collect();
                cut |= rest.chars().nth(WIDE).is_some();
                let line = Line { old: (sign != '+').then_some(old), new: (sign != '-').then_some(new), sign, text };
                old += u32::from(sign != '+');
                new += u32::from(sign != '-');
                line
            }
            // «\ No newline at end of file».
            _ => continue,
        };
        lines.push(line);
    }
    Lines { lines, cut, tip: String::new() }
}

#[derive(Debug, Clone, Copy)]
enum Style {
    Jetbrains,
    Code,
    Zed,
}

struct Editor {
    /// Слово настройки `window.editor`.
    key: &'static str,
    name: &'static str,
    /// Программа внутри пакета, что открывает файл на строке.
    bin: &'static str,
    style: Style,
}

const fn app(key: &'static str, name: &'static str, bin: &'static str, style: Style) -> Editor {
    Editor { key, name, bin, style }
}

/// Выбранный настройкой, а без неё или когда его нет — первый найденный.
const EDITORS: [Editor; 9] = [
    app("phpstorm", "PhpStorm", "PhpStorm.app/Contents/MacOS/phpstorm", Style::Jetbrains),
    app("webstorm", "WebStorm", "WebStorm.app/Contents/MacOS/webstorm", Style::Jetbrains),
    app("rustrover", "RustRover", "RustRover.app/Contents/MacOS/rustrover", Style::Jetbrains),
    app("pycharm", "PyCharm", "PyCharm.app/Contents/MacOS/pycharm", Style::Jetbrains),
    app("goland", "GoLand", "GoLand.app/Contents/MacOS/goland", Style::Jetbrains),
    app("idea", "IntelliJ IDEA", "IntelliJ IDEA.app/Contents/MacOS/idea", Style::Jetbrains),
    app("cursor", "Cursor", "Cursor.app/Contents/Resources/app/bin/cursor", Style::Code),
    app("vscode", "VS Code", "Visual Studio Code.app/Contents/Resources/app/bin/code", Style::Code),
    app("zed", "Zed", "Zed.app/Contents/MacOS/cli", Style::Zed),
];

fn apps(home: &Path) -> [PathBuf; 2] {
    [PathBuf::from("/Applications"), home.join("Applications")]
}

fn editor(apps: &[PathBuf], wanted: Option<&str>) -> Option<(&'static Editor, PathBuf)> {
    let found =
        |e: &'static Editor| apps.iter().map(|dir| dir.join(e.bin)).find(|bin| bin.is_file()).map(|bin| (e, bin));
    let chosen = EDITORS.iter().find(|e| Some(e.key) == wanted).and_then(found);
    chosen.or_else(|| EDITORS.iter().find_map(found))
}

fn wanted(home: &Path, project: &Path) -> Option<String> {
    let entry = settings::find("window.editor").ok()?;
    settings::resolve(entry, &config::layers(home, project).0).0.text().map(str::to_owned)
}

/// Каким редактором откроется файл: ключ настройки, как его показать в «Окне».
pub fn installed(home: &Path, project: &Path) -> Option<&'static str> {
    editor(&apps(home), wanted(home, project).as_deref()).map(|(e, _)| e.key)
}

/// Рабочая копия ветки, а без неё — папка проекта.
fn folder(project: &Path, branch: &str) -> PathBuf {
    let wanted = format!("branch refs/heads/{branch}");
    let mut at = None;
    for row in places::git(project, &["worktree", "list", "--porcelain"]) {
        if let Some(path) = row.strip_prefix("worktree ") {
            at = Some(PathBuf::from(path));
        } else if row == wanted
            && let Some(path) = at.take()
        {
            return path;
        }
    }
    project.to_owned()
}

/// Чем и с чем открыть `path` на строке `line`. Файл обязан лежать внутри копии: имя пришло из ветки.
fn opening(
    apps: &[PathBuf],
    wanted: Option<&str>,
    folder: &Path,
    path: &str,
    line: u32,
) -> Result<(PathBuf, Vec<OsString>)> {
    let (editor, bin) = editor(apps, wanted).ok_or(Refusal::NoEditor)?;
    let inside = folder.canonicalize().ok().zip(folder.join(path).canonicalize().ok());
    let file = inside.filter(|(root, file)| file.starts_with(root) && file.is_file()).ok_or(Refusal::NoFile)?.1;
    let line = line.max(1);
    let mut at = file.clone().into_os_string();
    at.push(format!(":{line}"));
    let args = match editor.style {
        Style::Jetbrains => vec!["--line".into(), line.to_string().into(), file.into()],
        Style::Code => vec!["-g".into(), at],
        Style::Zed => vec![at],
    };
    Ok((bin, args))
}

/// Открывает копию задачи в редакторе целиком.
pub fn open_folder(home: &Path, project: &Path, issue: &str) -> Result<()> {
    let scope = scope(home, project, &act::board(home, project)?, issue)?;
    let (_, bin) = editor(&apps(home), wanted(home, project).as_deref()).ok_or(Refusal::NoEditor)?;
    start(bin, [folder(project, &scope.branch).into_os_string()])
}

/// Редактор, запущенный отсюда, живёт долго: ждём в стороне, чтобы не остался мёртвый процесс.
fn start(bin: PathBuf, args: impl IntoIterator<Item = OsString>) -> Result<()> {
    let mut child = Command::new(bin)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(anyhow::Error::from)?;
    std::thread::spawn(move || child.wait());
    Ok(())
}

pub fn open_file(home: &Path, project: &Path, issue: &str, path: &str, line: u32) -> Result<()> {
    let scope = scope(home, project, &act::board(home, project)?, issue)?;
    let (bin, args) =
        opening(&apps(home), wanted(home, project).as_deref(), &folder(project, &scope.branch), path, line)?;
    start(bin, args)
}

/// Файл самого проекта, а не копии задачи.
pub fn open_at(home: &Path, project: &Path, path: &str, line: u32) -> Result<()> {
    let (bin, args) = opening(&apps(home), wanted(home, project).as_deref(), project, path, line)?;
    start(bin, args)
}

#[cfg(test)]
pub(crate) mod tests {
    use bdvr::engine::{Parked, Pause, Queue, Why, Words};
    use bdvr::finish::Flaw;
    use bdvr::forest::Target;
    use bdvr::{config, settings};
    use jiff::Timestamp;

    use super::*;

    pub(crate) fn git(dir: &Path, args: &[&str]) -> String {
        let id = ["-c", "user.name=t", "-c", "user.email=t@t", "-c", "commit.gpgsign=false"];
        let out = Command::new("git").arg("-C").arg(dir).args(id).args(args).output().expect("git");
        assert!(out.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&out.stderr));
        String::from_utf8_lossy(&out.stdout).trim().to_owned()
    }

    fn write(project: &Path, path: &str, text: &str) {
        let at = project.join(path);
        std::fs::create_dir_all(at.parent().expect("папка")).expect("папка");
        std::fs::write(at, text).expect("файл");
    }

    pub(crate) fn commit_file(project: &Path, path: &str, text: &str) -> String {
        write(project, path, text);
        git(project, &["add", "-A"]);
        git(project, &["commit", "-qm", "правка"]);
        git(project, &["rev-parse", "HEAD"])
    }

    /// Проект с общей веткой эпика `shop` и веткой задачи `a`: в ней рискованный и простой файл.
    pub(crate) fn repo(name: &str) -> (PathBuf, PathBuf, Board) {
        let home = std::env::temp_dir().join(format!("bdvr-diff-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&home);
        let project = home.join("shop");
        std::fs::create_dir_all(&project).expect("папка проекта");
        std::fs::create_dir_all(home.join(".config/bdvr")).expect("настройки");
        std::fs::write(home.join(".config/bdvr/config.json"), r#"{"tasks":{"store":"own"}}"#).expect("настройки");
        git(&project, &["init", "-q", "-b", "develop"]);
        commit_file(&project, "src/total.rs", "one\ntwo\nthree\n");
        git(&project, &["switch", "-q", "-c", "shop-e-integration"]);
        git(&project, &["switch", "-q", "-c", "a"]);
        write(&project, "app/auth.rs", "<script>check()</script>\n");
        commit_file(&project, "src/total.rs", "one\n2\nthree\n");
        git(&project, &["switch", "-q", "develop"]);
        bdvr::store::Store::create(&home.join(".config/bdvr"), &project, "shop", "t").expect("хранилище");

        let board = Board::open(&home.join(".config/bdvr"), &project).expect("доска");
        let how = How::new(settings::Layer::flags([]), config::layers(&home, &project).0);
        board.put(how::KEY, &how).expect("настройки очереди");
        let mut queue = Queue::new(Target::Epic("shop-e".into()), Timestamp::UNIX_EPOCH);
        let mark = commit(&project, "a").expect("ветка");
        let why = Why::Check { flaw: Flaw::Held { mark, before: bdvr::kinds::Before::Merge }, repeated: false };
        let since = Timestamp::UNIX_EPOCH;
        queue.parked.push(Parked { issue: "a".into(), session: None, since, why, words: Words::GoOn });
        board.save(&queue).expect("очередь");
        (home, project, board)
    }

    /// Эпик проверен и ждёт слова: в общей ветке то, что было в задаче.
    pub(crate) fn whole(project: &Path, board: &Board, advised: &[(&str, &str)]) -> String {
        git(project, &["branch", "-f", "shop-e-integration", "a"]);
        let range = (git(project, &["rev-parse", "develop"]), git(project, &["rev-parse", "a"]));
        let tip = range.1.clone();
        let held = digest::Landing { name: "shop-e".into(), range, rule: digest::Rule::Ask, why: None };
        digest::set_landing(board, Some(&held)).expect("запись");
        let places = advised.iter().map(|(place, why)| Place { place: (*place).into(), why: (*why).into() }).collect();
        let look = digest::Look { at: Timestamp::UNIX_EPOCH, name: "shop-e".into(), places, range: Default::default() };
        digest::look(board, look).expect("совет");
        let mut queue = board.queue().expect("доска").expect("очередь");
        queue.parked.clear();
        queue.pause = Some(Pause::Whole { error: "ждёт".into() });
        board.save(&queue).expect("очередь");
        tip
    }

    fn names(review: &Review) -> Vec<(&str, Option<Rule>, bool)> {
        review.files.iter().map(|f| (f.path.as_str(), f.place.as_ref().map(|p| p.rule), f.read)).collect()
    }

    #[test]
    fn risky_places_come_first_and_the_read_mark_holds_only_while_the_code_stays() {
        let (home, project, board) = repo("read");
        let seen = review(&home, &project, "a").expect("разница");
        assert_eq!(names(&seen), [("app/auth.rs", Some(Rule::Risky), false), ("src/total.rs", None, false)]);
        assert_eq!((seen.files[0].kind, seen.files[0].added, seen.files[1].removed), (Kind::New, 1, 1));

        mark_read(&board, seen.files[0].key.clone()).expect("прочитал");
        assert!(review(&home, &project, "a").expect("разница").files[0].read);

        git(&project, &["switch", "-q", "a"]);
        commit_file(&project, "app/auth.rs", "deny()\n");
        assert!(!review(&home, &project, "a").expect("разница").files[0].read, "изменился код — читать снова");
    }

    #[test]
    fn an_epic_shows_the_advice_of_the_review_with_its_lines_and_a_risky_task_shows_everything() {
        let (home, project, board) = repo("advised");
        let door = act::tasks(&home, &project, &board).expect("задачи");
        let labels = vec![rate::RISK.to_owned()];
        let id = bdvr::store::Id::Named("b");
        door.create(&bdvr::store::New { id, title: "b", labels: &labels, ..Default::default() }).expect("задача");
        git(&project, &["switch", "-q", "-c", "shop-b", "shop-e-integration"]);
        commit_file(&project, "src/total.rs", "one\ntwo\n4\n");
        let all = review(&home, &project, "shop-b").expect("разница");
        assert_eq!(names(&all), [("src/total.rs", Some(Rule::High), false)]);

        whole(&project, &board, &[("src/total.rs:2-3", "считает деньги")]);
        let epic = review(&home, &project, "shop-e").expect("разница эпика");
        let mark = epic.files[0].place.as_ref().expect("место");
        assert_eq!((epic.files[0].path.as_str(), mark.why.as_deref()), ("src/total.rs", Some("считает деньги")));
        assert_eq!(mark.lines.as_deref(), Some("2-3"));
    }

    #[test]
    fn the_lines_are_text_with_numbers_of_both_sides_and_only_of_a_changed_file() {
        let (home, project, _board) = repo("lines");
        let got = lines(&home, &project, "a", "src/total.rs").expect("строки");
        let rows: Vec<_> = got.lines.iter().map(|l| (l.sign, l.old, l.new, l.text.as_str())).collect();
        let want = [
            ('@', None, None, ""),
            (' ', Some(1), Some(1), "one"),
            ('-', Some(2), None, "two"),
            ('+', None, Some(2), "2"),
            (' ', Some(3), Some(3), "three"),
        ];
        assert_eq!(rows, want);
        assert!(!got.cut);
        for foreign in ["../shop/src/total.rs", "src/*.rs", "нет"] {
            assert!(matches!(lines(&home, &project, "a", foreign), Err(Refusal::NoFile)), "{foreign}");
        }
    }

    #[test]
    fn advice_the_diff_has_no_file_for_and_git_settings_hide_nothing() {
        let (home, project, board) = repo("hidden");
        whole(&project, &board, &[("./src/total.rs:2", "сумма"), ("app/gone.rs:1", "проверь вход")]);
        let epic = review(&home, &project, "shop-e").expect("разница");
        assert!(epic.files.iter().all(|f| f.place.is_some()), "{:?}", names(&epic));
        let total = epic.files.iter().find(|f| f.path == "src/total.rs").expect("файл");
        assert_eq!(total.place.as_ref().and_then(|p| p.lines.as_deref()), Some("2"));

        write(&project, ".git/info/attributes", "*.rs -diff\n");
        git(&project, &["config", "color.diff", "always"]);
        let got = lines(&home, &project, "shop-e", "src/total.rs").expect("строки");
        assert!(got.lines.iter().any(|l| (l.sign, l.text.as_str()) == ('+', "2")), "{:?}", got.lines);
    }

    #[test]
    fn five_thousand_lines_open_in_under_a_second() {
        let (home, project, _board) = repo("long");
        git(&project, &["switch", "-q", "a"]);
        let text: String = (0..5000).map(|i| format!("let x{i} = {i};\n")).collect();
        commit_file(&project, "src/long.rs", &text);
        let begun = std::time::Instant::now();
        review(&home, &project, "a").expect("разница");
        let got = lines(&home, &project, "a", "src/long.rs").expect("строки");
        assert!(begun.elapsed().as_millis() < 1000, "{:?}", begun.elapsed());
        assert_eq!((got.lines.len(), got.cut), (5001, false));
    }

    #[test]
    fn the_chosen_editor_beats_the_first_found_and_a_missing_one_does_not_block() {
        let (home, _project, _board) = repo("chosen");
        let apps = [home.join("Apps")];
        write(&home, "Apps/PhpStorm.app/Contents/MacOS/phpstorm", "");
        write(&home, "Apps/Zed.app/Contents/MacOS/cli", "");
        let key = |wanted| editor(&apps, wanted).map(|(e, _)| e.key);
        assert_eq!(key(Some("zed")), Some("zed"));
        assert_eq!(key(Some("vscode")), Some("phpstorm"));
        assert_eq!(key(None), Some("phpstorm"));
    }

    #[test]
    fn a_file_opens_on_its_line_in_the_editor_found_and_never_outside_the_folder() {
        let (home, project, _board) = repo("editor");
        let apps = [home.join("Apps")];
        let open = |path: &str| opening(&apps, None, &folder(&project, "develop"), path, 7);
        assert!(matches!(open("src/total.rs"), Err(Refusal::NoEditor)));

        write(&home, "Apps/PhpStorm.app/Contents/MacOS/phpstorm", "");
        let (bin, args) = open("src/total.rs").expect("открыть");
        assert!(bin.ends_with("PhpStorm.app/Contents/MacOS/phpstorm"));
        let file = project.join("src/total.rs").canonicalize().expect("файл");
        assert_eq!(args, ["--line".into(), "7".into(), file.into_os_string()]);
        write(&home, "secret.txt", "чужое");
        for foreign in ["../secret.txt", "src", "нет"] {
            assert!(matches!(open(foreign), Err(Refusal::NoFile)), "{foreign}");
        }

        git(&project, &["worktree", "add", "-q", ".claude/worktrees/a", "a"]);
        assert!(folder(&project, "a").ends_with(".claude/worktrees/a"));
    }
}
