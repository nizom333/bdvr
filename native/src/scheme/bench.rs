//! Замер плавности (`--bench`): столько кадров схема вращается сама, потом программа печатает итог и выходит.

pub struct Bench {
    left: u32,
    paint: Vec<f32>,
    gaps: Vec<f32>,
}

impl Bench {
    pub fn new(left: u32) -> Self {
        Self { left, paint: Vec::new(), gaps: Vec::new() }
    }

    /// Очередной кадр через `gap` секунд; возвращает, куда повернуть схему, от -1 до 1.
    pub fn frame(&mut self, gap: f32) -> f32 {
        self.gaps.push(gap * 1000.);
        self.left = self.left.saturating_sub(1);
        (self.left as f32 / 30.).sin()
    }

    /// Записывает расчёт кадра; `true` — замер кончен и напечатан.
    pub fn painted(&mut self, paint: f32, cubes: usize) -> bool {
        self.paint.push(paint);
        if self.left > 0 {
            return false;
        }
        let say = |name: &str, all: &mut Vec<f32>| {
            let mut all = all.split_off(10.min(all.len()));
            all.sort_by(f32::total_cmp);
            let at = |share: f32| all.get((all.len() as f32 * share) as usize).copied().unwrap_or(0.);
            println!(
                "{name}: обычно {:.1} мс, 99% кадров до {:.1} мс, самый долгий {:.1} мс",
                at(0.5),
                at(0.99),
                all.last().unwrap_or(&0.)
            );
        };
        println!("кубиков {cubes}");
        say("между кадрами", &mut self.gaps);
        say("расчёт кадра", &mut self.paint);
        true
    }
}
