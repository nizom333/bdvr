//! Не задыхается ли компьютер: новую сессию на перегруженном не запускают.

use std::path::Path;
use std::sync::{Mutex, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use crate::proc::{self, Cmd};

/// Нагрузка на ядро, с которой компьютер перегружен: тесты нескольких агентов дают 1–2.
const LOAD_PER_CPU: f64 = 4.0;

/// `kern.memorystatus_vm_pressure_level`: 1 — норма, 2 — тесно, 4 — память кончилась.
const MEMORY_CRITICAL: f64 = 4.0;

/// Сколько действует ответ о нагрузке: сама система обновляет её раз в столько же [замер `vm.loadavg`, macOS 27,
/// 24.12.2026].
const LOAD_LASTS: Duration = Duration::from_secs(5);

/// Чего не хватает компьютеру.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Strain {
    Load,
    Memory,
}

/// Свободные байты на диске папки `dir`; `None` — узнать не вышло, а это не повод стоять.
pub fn free(dir: &Path) -> Option<u64> {
    let cmd = Cmd {
        program: "df".into(),
        args: ["-Pk".into(), dir.display().to_string()].to_vec(),
        only: None,
        env: Vec::new(),
        dir: Path::new("/").to_owned(),
        timeout: Duration::from_secs(5),
    };
    available(&proc::run(&cmd).ok()?)
}

/// Ответ `df -Pk`: свободные килобайты стоят перед процентом занятого. Отсчёт от него, а не от
/// начала: в названии диска бывают пробелы.
fn available(out: &str) -> Option<u64> {
    let words: Vec<&str> = out.lines().nth(1)?.split_whitespace().collect();
    let used = words.iter().position(|w| w.ends_with('%'))?;
    words.get(used.checked_sub(1)?)?.parse::<u64>().ok().map(|kb| kb * 1024)
}

/// Не узнать нагрузку — не повод стоять: `None`. Очередь спрашивает о ней по нескольку раз за оборот, а меряем
/// раз в `LOAD_LASTS`.
pub fn overloaded() -> Option<Strain> {
    static LAST: Mutex<Option<(Instant, Option<Strain>)>> = Mutex::new(None);
    let mut last = LAST.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some((_, strain)) = last.filter(|(at, _)| at.elapsed() < LOAD_LASTS) {
        return strain;
    }
    let strain = measured();
    *last = Some((Instant::now(), strain));
    strain
}

/// Работает ли компьютер от батареи; `None` — не узнать: `pmset` есть только у Mac. Очередь спрашивает на каждом
/// обороте, а меряем не чаще, чем нагрузку.
pub fn on_battery() -> Option<bool> {
    static LAST: Mutex<Option<(Instant, Option<bool>)>> = Mutex::new(None);
    let mut last = LAST.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some((_, battery)) = last.filter(|(at, _)| at.elapsed() < LOAD_LASTS) {
        return battery;
    }
    let cmd = Cmd {
        program: "pmset".into(),
        args: ["-g", "batt"].map(String::from).to_vec(),
        only: None,
        env: Vec::new(),
        dir: Path::new("/").to_owned(),
        timeout: Duration::from_secs(5),
    };
    let battery = proc::run(&cmd).ok().and_then(|out| drawn_from_battery(&out));
    *last = Some((Instant::now(), battery));
    battery
}

/// Первая строка `pmset -g batt`: «Now drawing from 'AC Power'», у батареи и ИБП — их названия.
fn drawn_from_battery(out: &str) -> Option<bool> {
    match out.split('\'').nth(1)? {
        "AC Power" => Some(false),
        "Battery Power" | "UPS Power" => Some(true),
        _ => None,
    }
}

fn measured() -> Option<Strain> {
    let cmd = Cmd {
        program: "sysctl".into(),
        args: ["-n", "vm.loadavg", "kern.memorystatus_vm_pressure_level"].map(String::from).to_vec(),
        only: None,
        env: Vec::new(),
        dir: Path::new("/").to_owned(),
        timeout: Duration::from_secs(5),
    };
    let cpus = thread::available_parallelism().map_or(1, usize::from);
    proc::run(&cmd).ok().and_then(|out| too_much(&out, cpus))
}

/// Ответ sysctl: «{ 3.10 2.90 2.80 }» и уровень памяти на следующей строке. Память называется первой:
/// без неё растёт и нагрузка.
fn too_much(out: &str, cpus: usize) -> Option<Strain> {
    let numbers: Vec<f64> = out.split_whitespace().filter_map(|w| w.replace(',', ".").parse().ok()).collect();
    let load = numbers.first().copied().unwrap_or_default();
    let memory = numbers.get(3).copied().unwrap_or_default();
    #[allow(clippy::cast_precision_loss)]
    let limit = LOAD_PER_CPU * cpus as f64;
    if memory >= MEMORY_CRITICAL { Some(Strain::Memory) } else { (load >= limit).then_some(Strain::Load) }
}

#[cfg(test)]
mod tests {
    use super::{Strain, available, drawn_from_battery, too_much};

    #[test]
    fn reads_free_space() {
        let head = "Filesystem 1024-blocks Used Available Capacity Mounted on\n";
        let df = |line: &str| available(&format!("{head}{line}\n"));
        assert_eq!(df("/dev/disk3s5 482797652 400000000 2048 90% /System/Volumes/Data"), Some(2 * 1024 * 1024));
        assert_eq!(df("map auto_home 0 0 10 100% /home"), Some(10 * 1024), "пробел в названии");
        assert_eq!(df(""), None);
    }

    #[test]
    fn reads_where_the_power_comes_from() {
        let pmset = |from: &str| drawn_from_battery(&format!("Now drawing from '{from}'\n -InternalBattery-0 80%;\n"));
        assert_eq!(pmset("AC Power"), Some(false));
        assert_eq!(pmset("Battery Power"), Some(true));
        assert_eq!(pmset("UPS Power"), Some(true), "ток в розетке пропал");
        assert_eq!((pmset("что-то ещё"), drawn_from_battery("")), (None, None));
    }

    #[test]
    fn reads_load_and_memory() {
        assert_eq!(too_much("{ 3.10 2.90 2.80 }\n1\n", 8), None);
        assert_eq!(too_much("{ 32.00 9.00 8.00 }\n1\n", 8), Some(Strain::Load));
        assert_eq!(too_much("{ 3.10 2.90 2.80 }\n4\n", 8), Some(Strain::Memory));
        assert_eq!(too_much("{ 90.00 9.00 8.00 }\n4\n", 8), Some(Strain::Memory), "причина — память");
        assert_eq!(too_much("{ 32,00 9,00 8,00 }\n1\n", 8), Some(Strain::Load), "запятая в дробях");
        assert_eq!(too_much("", 8), None, "нагрузка неизвестна");
    }
}
