//! Не задыхается ли компьютер: новую сессию на перегруженном не запускают.

use std::path::Path;
use std::thread;
use std::time::Duration;

use crate::proc::{self, Cmd};

/// Нагрузка на ядро, с которой компьютер перегружен: тесты нескольких агентов дают 1–2.
const LOAD_PER_CPU: f64 = 4.0;

/// `kern.memorystatus_vm_pressure_level`: 1 — норма, 2 — тесно, 4 — память кончилась.
const MEMORY_CRITICAL: f64 = 4.0;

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

/// Не узнать нагрузку — не повод стоять: `false`.
pub fn overloaded() -> bool {
    let cmd = Cmd {
        program: "sysctl".into(),
        args: ["-n", "vm.loadavg", "kern.memorystatus_vm_pressure_level"].map(String::from).to_vec(),
        only: None,
        env: Vec::new(),
        dir: Path::new("/").to_owned(),
        timeout: Duration::from_secs(5),
    };
    let cpus = thread::available_parallelism().map_or(1, usize::from);
    proc::run(&cmd).is_ok_and(|out| too_much(&out, cpus))
}

/// Ответ sysctl: «{ 3.10 2.90 2.80 }» и уровень памяти на следующей строке.
fn too_much(out: &str, cpus: usize) -> bool {
    let numbers: Vec<f64> = out.split_whitespace().filter_map(|w| w.replace(',', ".").parse().ok()).collect();
    let load = numbers.first().copied().unwrap_or_default();
    let memory = numbers.get(3).copied().unwrap_or_default();
    #[allow(clippy::cast_precision_loss)]
    let limit = LOAD_PER_CPU * cpus as f64;
    load >= limit || memory >= MEMORY_CRITICAL
}

#[cfg(test)]
mod tests {
    use super::{available, too_much};

    #[test]
    fn reads_free_space() {
        let head = "Filesystem 1024-blocks Used Available Capacity Mounted on\n";
        let df = |line: &str| available(&format!("{head}{line}\n"));
        assert_eq!(df("/dev/disk3s5 482797652 400000000 2048 90% /System/Volumes/Data"), Some(2 * 1024 * 1024));
        assert_eq!(df("map auto_home 0 0 10 100% /home"), Some(10 * 1024), "пробел в названии");
        assert_eq!(df(""), None);
    }

    #[test]
    fn reads_load_and_memory() {
        assert!(!too_much("{ 3.10 2.90 2.80 }\n1\n", 8));
        assert!(too_much("{ 32.00 9.00 8.00 }\n1\n", 8));
        assert!(too_much("{ 3.10 2.90 2.80 }\n4\n", 8));
        assert!(too_much("{ 32,00 9,00 8,00 }\n1\n", 8), "запятая в дробях");
        assert!(!too_much("", 8), "нагрузка неизвестна");
    }
}
