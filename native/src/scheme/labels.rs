//! Расстановка надписей: чтобы подписи не закрывали друг друга и того, кто ждёт человека.
//! Перенос `placeLabels` и `keep` из `window/ui/scheme.ts`; всё в точках схемы.

#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct Rect {
    pub l: f32,
    pub t: f32,
    pub r: f32,
    pub b: f32,
}

impl Rect {
    pub fn new(x: f32, y: f32, w: f32, h: f32) -> Self {
        Self { l: x, t: y, r: x + w, b: y + h }
    }

    pub fn meets(&self, other: &Rect) -> bool {
        self.l < other.r && self.r > other.l && self.t < other.b && self.b > other.t
    }

    pub fn holds(&self, (x, y): (f32, f32)) -> bool {
        x >= self.l && x < self.r && y >= self.t && y < self.b
    }

    pub fn shifted(&self, (x, y): (f32, f32)) -> Self {
        Self { l: self.l + x, t: self.t + y, r: self.r + x, b: self.b + y }
    }
}

/// Что подписи не занимать: `hard` — никогда, остальное — по возможности. `owner` — свой кубик.
pub struct Wall {
    pub rect: Rect,
    pub owner: Option<String>,
    pub hard: bool,
}

pub struct Tag {
    pub id: String,
    /// Верх кубика, откуда идёт ножка.
    pub head: (f32, f32),
    pub w: f32,
    pub h: f32,
    /// Ждёт человека: встаёт выше уже расставленных.
    pub first: bool,
}

/// Подъём над кубиком и сдвиг вбок для каждой подписи; `None` — свободного места нет.
pub fn place_labels(tags: &[Tag], walls: &[Wall], width: f32) -> Vec<Option<(f32, f32)>> {
    let mut order: Vec<usize> = (0..tags.len()).collect();
    order.sort_by(|&a, &b| tags[a].first.cmp(&tags[b].first).then(tags[b].head.1.total_cmp(&tags[a].head.1)));
    let got = placed(tags, walls, width, &order);
    if tags.iter().zip(&got).all(|(tag, at)| !tag.first || at.is_some()) {
        return got;
    }
    // Над остальными ждущему не хватило высоты: в низком окне место сначала ему.
    order.sort_by_key(|&i| !tags[i].first);
    placed(tags, walls, width, &order)
}

fn placed(tags: &[Tag], walls: &[Wall], width: f32, order: &[usize]) -> Vec<Option<(f32, f32)>> {
    let mut got = vec![None; tags.len()];
    let mut done: Vec<Rect> = Vec::new();
    let mut stems: Vec<Rect> = Vec::new();
    let stem = |tag: &Tag, up: f32| Rect { l: tag.head.0 - 1., r: tag.head.0 + 1., t: tag.head.1 - up, b: tag.head.1 };
    // Над кубиком того, кто ждёт человека, место его подписи.
    let reserved: Vec<Rect> = tags.iter().filter(|t| t.first).map(|t| stem(t, 60.)).collect();
    for &i in order {
        let tag = &tags[i];
        let ceiling = if tag.first { done.iter().map(|d| d.t).fold(f32::INFINITY, f32::min) } else { f32::INFINITY };
        let side = (tag.w / 2. - 11.).floor().max(0.);
        let mut shifts = vec![0., side, -side];
        let mut d = 12.;
        while d < side {
            shifts.extend([d, -d]);
            d += 12.;
        }
        let mut best: Option<(f32, f32, Rect, f32)> = None;
        for up in (13..=163).step_by(5).map(|u| u as f32) {
            for &dx in &shifts {
                let (x, y) = tag.head;
                let rect = Rect {
                    l: x + dx - tag.w / 2. - 2.,
                    r: x + dx + tag.w / 2. + 2.,
                    t: y - up - tag.h - 2.,
                    b: y - up + 2.,
                };
                if rect.t < 0. || rect.l < 0. || rect.r > width || done.iter().any(|d| rect.meets(d)) {
                    continue;
                }
                let under: Vec<&Wall> = walls
                    .iter()
                    .filter(|w| w.owner.as_deref() != Some(tag.id.as_str()) && rect.meets(&w.rect))
                    .collect();
                if under.iter().any(|w| w.hard) {
                    continue;
                }
                // Ножка через чужую подпись путает, чья она: лучше отойти вбок.
                let leg = stem(tag, up);
                let crossed =
                    done.iter().filter(|d| leg.meets(d)).count() + stems.iter().filter(|s| rect.meets(s)).count();
                let taking = if tag.first { 0 } else { reserved.iter().filter(|s| rect.meets(s)).count() };
                let below = if rect.t > ceiling - 10. { 500. } else { 0. };
                let cost = up + dx.abs() * 0.3 + under.len() as f32 * 90. + (crossed + taking) as f32 * 100. + below;
                if best.is_none_or(|b| cost < b.3) {
                    best = Some((up, dx, rect, cost));
                }
            }
        }
        if let Some((up, dx, rect, _)) = best {
            done.push(rect);
            stems.push(stem(tag, up));
            got[i] = Some((up, dx));
        }
    }
    got
}

/// Какие из надписей на полу оставить: каждая следующая не должна налезать на оставленные.
pub fn keep(rects: &[Rect]) -> Vec<bool> {
    let mut kept: Vec<Rect> = Vec::new();
    rects
        .iter()
        .map(|rect| {
            let free = !kept.iter().any(|k| k.meets(rect));
            if free {
                kept.push(*rect);
            }
            free
        })
        .collect()
}
