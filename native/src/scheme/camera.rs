//! Камера «Схемы»: куда смотрит человек и где на экране точка пространства.
use super::place::{DEEP, Floor, PITCH, PITCHES, Point, Spot, YAW, YAWS, ZOOMS};

/// Куда смотрит человек: поворот, наклон, приближение и сдвиг в точках экрана.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Look {
    pub yaw: f32,
    pub pitch: f32,
    pub zoom: f32,
    pub pan: Point,
}

impl Default for Look {
    fn default() -> Self {
        Self { yaw: YAW, pitch: PITCH, zoom: 1., pan: (0., 0.) }
    }
}

impl Look {
    pub fn turned(self, yaw: f32, pitch: f32) -> Self {
        Self {
            yaw: (self.yaw + yaw).clamp(YAWS.0, YAWS.1),
            pitch: (self.pitch + pitch).clamp(PITCHES.0, PITCHES.1),
            ..self
        }
    }

    /// Приближает к точке экрана: под указателем остаётся то же место.
    pub fn zoomed(self, by: f32, to: Point) -> Self {
        let zoom = (self.zoom * by).clamp(ZOOMS.0, ZOOMS.1);
        let k = zoom / self.zoom;
        Self { zoom, pan: (to.0 - (to.0 - self.pan.0) * k, to.1 - (to.1 - self.pan.1) * k), ..self }
    }

    pub fn moved(self, by: Point) -> Self {
        Self { pan: (self.pan.0 + by.0, self.pan.1 + by.1), ..self }
    }

    /// Долю пути `t` к цели; у самой цели — цель.
    pub fn toward(self, to: Self, t: f32) -> Self {
        let mix = |a: f32, b: f32| if (b - a).abs() < 0.002 { b } else { a + (b - a) * t };
        Self {
            yaw: mix(self.yaw, to.yaw),
            pitch: mix(self.pitch, to.pitch),
            zoom: mix(self.zoom, to.zoom),
            pan: (mix(self.pan.0, to.pan.0), mix(self.pan.1, to.pan.1)),
        }
    }
}

#[derive(Clone, Copy)]
pub struct Camera {
    pub k: f32,
    o: Spot,
    c: Point,
    ca: f32,
    sa: f32,
    cb: f32,
    sb: f32,
}

impl Camera {
    /// При `Look::default` видна вся схема; слева место под названия веток, сверху под подписи.
    pub fn new(floors: &[Floor], (width, height): Point, look: Look) -> Self {
        let (a, b) = (look.pitch.to_radians(), look.yaw.to_radians());
        let left = floors.iter().map(|f| f.x).fold(f32::MAX, f32::min);
        let right = floors.iter().map(|f| f.x + f.w).fold(f32::MIN, f32::max);
        let top = floors.iter().map(|f| f.z).fold(0., f32::max);
        let mut at = Self {
            k: 1.,
            o: ((left + right) / 2., 0., top / 2.),
            c: (0., 0.),
            ca: a.cos(),
            sa: a.sin(),
            cb: b.cos(),
            sb: b.sin(),
        };
        let (mut l, mut r, mut t, mut low) = (f32::MAX, f32::MIN, f32::MAX, f32::MIN);
        for f in floors {
            for x in [f.x, f.x + f.w] {
                for y in [-DEEP / 2., DEEP / 2.] {
                    let p = at.project((x, y, f.z));
                    (l, r, t, low) = (l.min(p.0), r.max(p.0), t.min(p.1), low.max(p.1));
                }
            }
        }
        let low_window = height < 380.;
        let (pl, pr) = (if width < 560. { 114. } else { 128. }, 26.);
        let (pt, pb) = if low_window { (52., 20.) } else { (66., 30.) };
        let k = ((width - pl - pr) / (r - l)).min((height - pt - pb) / (low - t)).clamp(0.12, 1.7);
        let c = ((width + pl - pr) / 2. - k * (l + r) / 2., (height + pt - pb) / 2. - k * (t + low) / 2.);
        at.k = k * look.zoom;
        at.c = (c.0 * look.zoom + look.pan.0, c.1 * look.zoom + look.pan.1);
        at
    }

    pub fn shifted(self, by: Point) -> Self {
        Self { c: (self.c.0 + by.0, self.c.1 + by.1), ..self }
    }

    pub fn project(&self, (x, y, z): Spot) -> Point {
        let (dx, dy) = self.along((x - self.o.0, y - self.o.1, z - self.o.2));
        (self.c.0 + dx, self.c.1 + dy)
    }

    /// Куда и насколько на экране уходит шаг `by` в мире.
    pub fn along(&self, (x, y, z): Spot) -> Point {
        (self.k * (x * self.cb - y * self.sb), self.k * ((x * self.sb + y * self.cb) * self.ca - z * self.sa))
    }

    /// Чем больше, тем ближе к зрителю.
    pub fn depth(&self, (x, y, z): Spot) -> f32 {
        ((x - self.o.0) * self.sb + (y - self.o.1) * self.cb) * self.sa + z * self.ca
    }

    /// Видимые грани бруска: верх, перед, бок.
    pub fn faces(&self, (x, y, z): Spot, (w, d, h): Spot) -> [[Point; 4]; 3] {
        let p = |dx: f32, dy: f32, dz: f32| self.project((x + dx * w / 2., y + dy * d / 2., z + dz * h));
        [
            [p(-1., -1., 1.), p(1., -1., 1.), p(1., 1., 1.), p(-1., 1., 1.)],
            [p(-1., 1., 1.), p(1., 1., 1.), p(1., 1., 0.), p(-1., 1., 0.)],
            [p(1., 1., 1.), p(1., -1., 1.), p(1., -1., 0.), p(1., 1., 0.)],
        ]
    }
}

/// Хоть кусок этажа всегда на виду: уехавшую схему сдвигает назад ровно настолько, чтобы он показался.
pub fn visible(floors: &[Floor], size: Point, look: Look) -> Look {
    /// Столько от края считается видимым.
    const EDGE: f32 = 40.;
    let camera = Camera::new(floors, size, look);
    let (right, low) = ((size.0 - EDGE).max(EDGE), (size.1 - EDGE).max(EDGE));
    let mut near: Option<Point> = None;
    for floor in floors {
        for i in 0..=12 {
            for j in 0..=4 {
                let p = camera.project((floor.x + floor.w * i as f32 / 12., DEEP * (j as f32 / 4. - 0.5), floor.z));
                let by = (p.0.clamp(EDGE, right) - p.0, p.1.clamp(EDGE, low) - p.1);
                if near.is_none_or(|n| by.0.hypot(by.1) < n.0.hypot(n.1)) {
                    near = Some(by);
                }
            }
        }
    }
    near.map_or(look, |by| look.moved(by))
}

/// Прямоугольник со скруглёнными углами, лежащий на высоте `z`.
pub fn rounded(camera: &Camera, (l, t): Point, (right, low): Point, r: f32, z: f32) -> Vec<Point> {
    let mut out = Vec::with_capacity(28);
    for (i, (x, y)) in
        [(right - r, t + r), (right - r, low - r), (l + r, low - r), (l + r, t + r)].into_iter().enumerate()
    {
        for step in 0..=6 {
            let a = (i as f32 * 90. - 90. + step as f32 * 15.).to_radians();
            out.push(camera.project((x + a.cos() * r, y + a.sin() * r, z)));
        }
    }
    out
}

pub fn inside(p: Point, shape: &[Point]) -> bool {
    let mut odd = false;
    for (i, a) in shape.iter().enumerate() {
        let b = shape[(i + 1) % shape.len()];
        if (a.1 > p.1) != (b.1 > p.1) && p.0 < (b.0 - a.0) * (p.1 - a.1) / (b.1 - a.1) + a.0 {
            odd = !odd;
        }
    }
    odd
}

/// Плита этажа: `grow` — шире краёв, `drop` — выше или ниже пола.
pub fn slab(camera: &Camera, floor: &Floor, grow: f32, drop: f32) -> Vec<Point> {
    let (from, to) = ((floor.x - grow, -DEEP / 2. - grow), (floor.x + floor.w + grow, DEEP / 2. + grow));
    rounded(camera, from, to, 13. + grow, floor.z + drop)
}
