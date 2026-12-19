//! Не задыхается ли компьютер: новую сессию на перегруженном не запускают.

use std::path::Path;
use std::thread;
use std::time::Duration;

use crate::proc::{self, Cmd};

/// Нагрузка на ядро, с которой компьютер перегружен: тесты нескольких агентов дают 1–2.
const LOAD_PER_CPU: f64 = 4.0;

/// `kern.memorystatus_vm_pressure_level`: 1 — норма, 2 — тесно, 4 — память кончилась.
const MEMORY_CRITICAL: f64 = 4.0;

/// Не узнать нагрузку — не повод стоять: `false`.
pub fn overloaded() -> bool {
    let cmd = Cmd {
        program: "sysctl".into(),
        args: ["-n", "vm.loadavg", "kern.memorystatus_vm_pressure_level"].map(String::from).to_vec(),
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
    use super::too_much;

    #[test]
    fn reads_load_and_memory() {
        assert!(!too_much("{ 3.10 2.90 2.80 }\n1\n", 8));
        assert!(too_much("{ 32.00 9.00 8.00 }\n1\n", 8));
        assert!(too_much("{ 3.10 2.90 2.80 }\n4\n", 8));
        assert!(too_much("{ 32,00 9,00 8,00 }\n1\n", 8), "запятая в дробях");
        assert!(!too_much("", 8), "нагрузка неизвестна");
    }
}
