//! Four new looks for the dashboard, on trial. Each is a picture made of
//! Braille dots, and everything that moves in it is a real reading.
use std::{collections::HashMap, env};

type Rgb = [f32; 3];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Look {
    Braziers,
    Vesuvius,
    Aqueduct,
    Circus,
}

impl Look {
    pub const ALL: [Look; 4] = [Look::Braziers, Look::Vesuvius, Look::Aqueduct, Look::Circus];

    pub fn chosen() -> Option<Self> {
        let name = env::var("AHENO_LOOK").ok()?;
        Self::ALL.into_iter().find(|l| format!("{l:?}").eq_ignore_ascii_case(&name))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pace {
    Full,
    Slowed,
    Paused,
    Waiting,
}

pub struct Job {
    pub id: i32,
    pub name: String,
    /// Percent of the whole Mac.
    pub cpu: f32,
    pub pace: Pace,
    pub value: String,
    /// Fades in and out, from 0 to 1.
    pub light: f32,
}

pub struct Scene {
    pub jobs: Vec<Job>,
    pub cpu: f32,
    pub heat: u64,
    /// What is going on, in one sentence.
    pub says: String,
    pub facts: String,
    pub hint: String,
}

const WHITE: Rgb = [240.0, 236.0, 226.0];
const GREY: Rgb = [140.0, 136.0, 130.0];
const FAINT: Rgb = [84.0, 81.0, 78.0];
const AMBER: Rgb = [255.0, 184.0, 84.0];
const RED: Rgb = [255.0, 92.0, 82.0];
const ICE: Rgb = [122.0, 182.0, 255.0];

fn mix(a: Rgb, b: Rgb, t: f32) -> Rgb {
    let t = t.clamp(0.0, 1.0);
    [0, 1, 2].map(|i| a[i] + (b[i] - a[i]) * t)
}
fn dim(c: Rgb, by: f32) -> Rgb {
    c.map(|v| v * by)
}
/// A colour between evenly spaced stops, `t` from 0 to 1.
fn ramp(stops: &[Rgb], t: f32) -> Rgb {
    let at = t.clamp(0.0, 1.0) * (stops.len() - 1) as f32;
    let i = (at as usize).min(stops.len() - 2);
    mix(stops[i], stops[i + 1], at - i as f32)
}
const FIRE: [Rgb; 5] =
    [[120.0, 20.0, 16.0], [214.0, 52.0, 28.0], [250.0, 122.0, 34.0], [255.0, 200.0, 84.0], [255.0, 246.0, 214.0]];
const COLD: [Rgb; 5] =
    [[24.0, 44.0, 110.0], [38.0, 88.0, 200.0], [72.0, 148.0, 248.0], [140.0, 210.0, 255.0], [236.0, 250.0, 255.0]];
const WATER: [Rgb; 4] = [[22.0, 74.0, 150.0], [42.0, 124.0, 214.0], [96.0, 186.0, 250.0], [226.0, 246.0, 255.0]];

/// The same numbers give the same answer, from 0 to 1.
fn hash(x: i32, y: i32) -> f32 {
    let mut n = (x as u32).wrapping_mul(0x9E37_79B1) ^ (y as u32).wrapping_mul(0x85EB_CA77);
    n = (n ^ (n >> 15)).wrapping_mul(0x2C1B_3C6D);
    n = (n ^ (n >> 12)).wrapping_mul(0x297A_2D39);
    ((n ^ (n >> 15)) & 0xFFFF) as f32 / 65535.0
}
/// Smooth, cloudy randomness.
fn noise(x: f32, y: f32) -> f32 {
    let (i, j) = (x.floor(), y.floor());
    let soft = |t: f32| t * t * (3.0 - 2.0 * t);
    let (u, v) = (soft(x - i), soft(y - j));
    let at = |a: i32, b: i32| hash(i as i32 + a, j as i32 + b);
    let (top, low) = (at(0, 0) + (at(1, 0) - at(0, 0)) * u, at(0, 1) + (at(1, 1) - at(0, 1)) * u);
    top + (low - top) * v
}
/// Spreads dots evenly, so fewer dots look like a darker shade.
fn sparse(x: i32, y: i32, amount: f32) -> bool {
    const ORDER: [[u8; 4]; 4] = [[0, 8, 2, 10], [12, 4, 14, 6], [3, 11, 1, 9], [15, 7, 13, 5]];
    (ORDER[y.rem_euclid(4) as usize][x.rem_euclid(4) as usize] as f32 + 0.5) / 16.0 < amount
}

/// Two by four dots in every character.
struct Canvas {
    wide: usize,
    high: usize,
    dots: Vec<Option<Rgb>>,
    text: Vec<Option<(char, Rgb)>>,
}

impl Canvas {
    fn new(wide: usize, high: usize) -> Self {
        Self { wide, high, dots: vec![None; wide * high * 8], text: vec![None; wide * high] }
    }
    fn place(&self, x: i32, y: i32) -> Option<usize> {
        let (w, h) = (self.wide as i32 * 2, self.high as i32 * 4);
        ((0..w).contains(&x) && (0..h).contains(&y)).then_some((y * w + x) as usize)
    }
    fn dot(&mut self, x: i32, y: i32, c: Rgb) {
        if let Some(i) = self.place(x, y) {
            self.dots[i] = Some(c);
        }
    }
    fn clear(&mut self, x: i32, y: i32) {
        if let Some(i) = self.place(x, y) {
            self.dots[i] = None;
        }
    }
    fn line(&mut self, a: (f32, f32), b: (f32, f32), thick: f32, c: Rgb) {
        let far = (b.0 - a.0).abs().max((b.1 - a.1).abs()).ceil().max(1.0) * 2.0;
        for i in 0..=far as i32 {
            let t = i as f32 / far;
            self.disc((a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t), (thick, thick), c);
        }
    }
    fn disc(&mut self, at: (f32, f32), r: (f32, f32), c: Rgb) {
        for y in (at.1 - r.1).floor() as i32..=(at.1 + r.1).ceil() as i32 {
            for x in (at.0 - r.0).floor() as i32..=(at.0 + r.0).ceil() as i32 {
                let (dx, dy) = ((x as f32 - at.0) / r.0.max(0.5), (y as f32 - at.1) / r.1.max(0.5));
                if dx * dx + dy * dy <= 1.0 {
                    self.dot(x, y, c);
                }
            }
        }
    }
    /// Puts a picture on top. Its characters replace those below, as one
    /// character cannot hold two colours.
    fn cover(&mut self, top: &Canvas) {
        for i in 0..self.wide * self.high {
            let first = (i / self.wide * 4) * self.wide * 2 + i % self.wide * 2;
            let dots = (0..8).map(|d| first + d / 2 * self.wide * 2 + d % 2);
            if dots.clone().any(|d| top.dots[d].is_some()) {
                dots.for_each(|d| self.dots[d] = top.dots[d]);
            }
        }
    }
    fn say(&mut self, x: usize, y: usize, text: &str, c: Rgb) {
        for (i, ch) in text.chars().enumerate().filter(|(i, _)| x + i < self.wide && y < self.high) {
            self.text[y * self.wide + x + i] = Some((ch, c));
        }
    }
    fn middle(&mut self, x: usize, y: usize, text: &str, c: Rgb) {
        self.say(x.saturating_sub(text.chars().count() / 2), y, text, c);
    }
    fn lines(&self, full: bool) -> Vec<String> {
        const BITS: [[u32; 2]; 4] = [[1, 8], [2, 16], [4, 32], [64, 128]];
        let one = |x: usize, y: usize| {
            if let Some(t) = self.text[y * self.wide + x] {
                return t;
            }
            let (mut bits, mut sum, mut n) = (0, [0.0; 3], 0.0);
            for (dy, row) in BITS.iter().enumerate() {
                for (dx, bit) in row.iter().enumerate() {
                    if let Some(c) = self.dots[(y * 4 + dy) * self.wide * 2 + x * 2 + dx] {
                        bits |= bit;
                        // One colour for eight dots, so let the bright ones win.
                        let strong = (c[0].max(c[1]).max(c[2]) / 255.0).powi(4) + 0.01;
                        sum = [0, 1, 2].map(|i| sum[i] + c[i] * strong);
                        n += strong;
                    }
                }
            }
            match char::from_u32(0x2800 + bits) {
                Some(ch) if bits > 0 => (ch, sum.map(|v: f32| v / n)),
                _ => (' ', [0.0; 3]),
            }
        };
        let line = |y| {
            let (mut out, mut last) = (String::new(), String::new());
            for x in 0..self.wide {
                let (ch, c) = one(x, y);
                let code = if ch == ' ' { last.clone() } else { code(c, full) };
                if code != last {
                    out += &code;
                    last = code;
                }
                out.push(ch);
            }
            out.trim_end().to_string() + "\x1b[0m"
        };
        (0..self.high).map(line).collect()
    }
}

/// Steps of eight are too small to see, and make far less to send.
fn code(c: Rgb, full: bool) -> String {
    if full {
        let [r, g, b] = c.map(|v| ((v / 8.0).round() * 8.0).clamp(0.0, 255.0) as u8);
        return format!("\x1b[38;2;{r};{g};{b}m");
    }
    let [r, g, b] = c.map(|v| if v < 48.0 { 0 } else { (((v - 35.0) / 40.0) as u8).min(5) });
    format!("\x1b[38;5;{}m", 16 + 36 * r + 6 * g + b)
}

/// Remembers what was on screen, so that nothing jumps.
pub struct Stage {
    pub look: Look,
    full: bool,
    /// For each job: how much of it runs, how cold it is, and the way it has come.
    jobs: HashMap<i32, [f32; 3]>,
    glow: f32,
}

const SLOTS: usize = 5;
const COLUMN: usize = 14;

impl Stage {
    pub fn new(look: Look) -> Self {
        let full = env::var("COLORTERM").is_ok_and(|c| c.contains("truecolor") || c.contains("24bit"));
        Self { look, full, jobs: HashMap::new(), glow: 0.0 }
    }

    /// `t`: seconds since the start. `size`: lines and columns.
    pub fn draw(&mut self, s: &Scene, t: f32, step: f32, size: (usize, usize)) -> Vec<String> {
        let ease = (step * 3.5).min(1.0);
        for j in &s.jobs {
            let (run, cold) = match j.pace {
                Pace::Full => ((j.cpu / 45.0).clamp(0.12, 1.0).sqrt(), 0.0),
                Pace::Slowed => ((j.cpu / 45.0).clamp(0.08, 0.3).sqrt(), 1.0),
                Pace::Paused | Pace::Waiting => (0.0, 1.0),
            };
            let m = self.jobs.entry(j.id).or_insert([0.0, cold, 0.0]);
            m[0] += (run * j.light - m[0]) * ease;
            m[1] += (cold - m[1]) * ease;
            m[2] += m[0] * step;
        }
        self.jobs.retain(|id, _| s.jobs.iter().any(|j| j.id == *id));
        self.glow += ((s.cpu / 100.0 + s.heat as f32 * 0.15).min(1.0) - self.glow) * ease;

        let high = match self.look {
            Look::Braziers => 17,
            Look::Vesuvius => 20,
            Look::Aqueduct => 17,
            Look::Circus => 4 + 5 * s.jobs.len().clamp(1, 4),
        };
        let mut c = Canvas::new(size.1.clamp(20, SLOTS * COLUMN + 7), high);
        let foot = high - 3;
        match self.look {
            Look::Braziers => self.braziers(&mut c, s, t),
            Look::Vesuvius => self.vesuvius(&mut c, s, t),
            Look::Aqueduct => self.aqueduct(&mut c, s, t),
            Look::Circus => self.circus(&mut c, s, t),
        }
        let shown = if self.look == Look::Circus { 4 } else { SLOTS };
        let more = s.jobs.len().saturating_sub(shown);
        let says = if more > 0 { format!("{}   + {more} more", s.says) } else { s.says.clone() };
        c.say(2, foot, &says, WHITE);
        c.say(2, foot + 1, &s.facts, GREY);
        c.say(2, foot + 2, &s.hint, FAINT);
        let mut lines = c.lines(self.full);
        // The words matter most, so a short window loses the sky first.
        lines.drain(..lines.len().saturating_sub(size.0));
        lines
    }

    fn of(&self, j: &Job) -> [f32; 3] {
        self.jobs.get(&j.id).copied().unwrap_or([0.0; 3])
    }

    /// Name and value under each column.
    fn labels(&self, c: &mut Canvas, s: &Scene, y: usize) {
        for (i, j) in s.jobs.iter().take(SLOTS).enumerate() {
            let x = 2 + i * COLUMN + COLUMN / 2;
            let name: String = j.name.chars().take(COLUMN - 1).collect();
            c.middle(x, y, &name, dim(WHITE, j.light));
            c.middle(x, y + 1, &j.value, dim(tint(j.pace), j.light));
        }
    }

    /// Every job is a fire. More CPU, taller flame. Slowed ones burn low and blue.
    fn braziers(&self, c: &mut Canvas, s: &Scene, t: f32) {
        let floor = 9 * 4;
        for (i, j) in s.jobs.iter().take(SLOTS).enumerate() {
            let [run, cold, _] = self.of(j);
            let x0 = ((2 + i * COLUMN + COLUMN / 2) * 2) as f32;
            let (seed, t) = (i as f32 * 17.3, t + i as f32 * 3.1);
            let top = 30.0 * run;
            if run > 0.05 {
                let fat = 3.2 + 6.3 * run;
                for y in 0..(top * 1.25) as i32 {
                    let u = y as f32 / top;
                    let body = if u < 0.22 { 0.62 + u * 1.7 } else { (1.0 - (u - 0.22) / 0.98).max(0.0).powf(0.8) };
                    let sway = (noise(seed + u * 1.6, t * 1.7 - u * 2.0) - 0.5) * u * 11.0;
                    for x in -14..=14 {
                        let lick = noise(seed + x as f32 * 0.24, y as f32 * 0.15 - t * 6.0);
                        let w = fat * body * (0.55 + 0.9 * lick);
                        let near = 1.0 - (x as f32 - sway).abs() / w.max(0.1);
                        if near > 0.0 {
                            let hot = (near * 1.15 + 0.35 - u * 0.62 + (lick - 0.5) * 0.25).clamp(0.0, 1.0);
                            let color = mix(ramp(&FIRE, hot), ramp(&COLD, hot), cold);
                            c.dot(x0 as i32 + x, floor - 2 - y, dim(color, j.light));
                        }
                    }
                }
                // Sparks let go at the tip and drift away.
                for k in 0..(6.0 * run) as i32 {
                    let life = (t * 0.55 + hash(k, i as i32) * 7.0).fract();
                    let side = (noise(k as f32 * 9.1, t * 0.8 + seed) - 0.5) * 18.0 * life;
                    let y = floor as f32 - top * 0.7 - life * 20.0;
                    if sparse(k, (t * 9.0) as i32, 1.0 - life * 0.8) {
                        c.dot((x0 + side) as i32, y as i32, mix(ramp(&FIRE, 0.75 - life * 0.6), ramp(&COLD, 0.6), cold));
                    }
                }
            }
            if j.pace == Pace::Paused {
                // Smoke, and embers that still glow: it will burn again.
                for y in 0..26 {
                    let u = y as f32 / 26.0;
                    let bend = (u * 7.0 - t * 1.5 + seed).sin() * 3.0 * u + (noise(t * 0.5, u * 3.0) - 0.5) * 5.0 * u;
                    for x in 0..=1 {
                        if sparse(x + y / 2, y, (1.0 - u) * 0.95) {
                            c.dot((x0 + bend) as i32 + x, floor - 4 - y, dim(GREY, 0.95 - u * 0.6));
                        }
                    }
                }
                for x in -6i32..=6 {
                    let glow = noise(x as f32 * 0.7 + seed, t * 0.9);
                    c.dot(
                        x0 as i32 + x,
                        floor - 1 - (glow * 2.4 - x.abs() as f32 * 0.15).max(0.0) as i32,
                        ramp(&FIRE, glow * 0.8),
                    );
                }
            }
            // A bronze bowl on three legs, lit by its own fire.
            let lit = 0.5 + 0.5 * run * (0.8 + 0.2 * noise(t * 5.0, seed));
            for y in 0..5 {
                let half: i32 = [9, 8, 7, 5, 3][y as usize];
                for x in -half..=half {
                    let shine = lit * (1.0 - x.abs() as f32 / 22.0) * [1.0, 0.62, 0.72, 0.6, 0.5][y as usize];
                    c.dot(
                        x0 as i32 + x,
                        floor + y,
                        dim(mix([222.0, 150.0, 82.0], [120.0, 160.0, 210.0], cold * 0.5), shine * j.light),
                    );
                }
            }
            for y in 0..3 {
                for x in [-4 - y, 4 + y] {
                    c.dot(x0 as i32 + x, floor + 5 + y, dim([190.0, 128.0, 74.0], lit * 0.62 * j.light));
                }
            }
        }
        self.labels(c, s, 11);
    }

    /// Your Mac is the mountain. Every job is a stream of lava.
    fn vesuvius(&self, c: &mut Canvas, s: &Scene, t: f32) {
        let (wide, sea) = (c.wide as i32 * 2, 40);
        let peak = wide as f32 * 0.5;
        let glow = self.glow;
        for k in 0..70 {
            let (x, y) = (hash(k, 1) * wide as f32, hash(k, 2) * 28.0);
            let blink = 0.35 + 0.65 * noise(t * 0.9 + k as f32 * 5.0, 0.5);
            c.dot(x as i32, y as i32, dim([150.0, 150.0, 172.0], blink));
        }
        // Smoke leans with the wind, and is red where the fire lights it.
        for y in 0..18 {
            let u = y as f32 / 18.0;
            let mid = peak + u * u * 30.0 + (noise(u * 2.5 - t * 0.5, 3.0) - 0.5) * 9.0 * u;
            let half = 3.5 + u * 15.0;
            for x in (mid - half) as i32..=(mid + half) as i32 {
                let puff = noise(x as f32 * 0.16 - t * 0.35, y as f32 * 0.24 + t * 1.3);
                let edge = 1.0 - ((x as f32 - mid) / half).powi(2);
                let thick = (puff * 1.7 - 0.2) * edge * (0.3 + glow * 1.3) * (1.2 - u * 0.45);
                if sparse(x, y, thick) {
                    let lit = (1.0 - u * 1.9).max(0.0) * glow;
                    c.dot(x, 17 - y, mix(dim([150.0, 144.0, 146.0], 0.45 + puff * 0.5), ramp(&FIRE, 0.3 + lit * 0.5), lit * 1.3));
                }
            }
        }
        let crater = 18.0;
        let slope = |x: i32| {
            let d = (x as f32 - peak).abs();
            let rough = (noise(x as f32 * 0.16, 7.0) - 0.5) * 3.0 * (d / 20.0).min(1.0);
            let y = sea as f32 - 31.0 * (-(d - 7.0).max(0.0) / 21.0).exp() + rough;
            let y = y.max(crater) + if d < 6.0 { 1.6 } else { 0.0 };
            y.min(sea as f32 - 1.0)
        };
        for x in 0..wide {
            let (top, side) = (slope(x), x as f32 - peak);
            for y in top as i32..sea {
                let deep = (y as f32 - top) / 22.0;
                let fold = noise(x as f32 * 0.19 + y as f32 * 0.07 * side.signum(), y as f32 * 0.10 + 20.0);
                let light = 0.56 - 0.17 * ((side + (fold - 0.5) * 16.0) / 5.0).tanh() + (fold - 0.5) * 0.6 - deep * 0.18;
                let rim = if y == top as i32 { 0.3 } else { 0.0 };
                if sparse(x, y, 0.5 + light * 0.75 + rim) {
                    let near = (1.0 - side.abs() / 26.0).max(0.0) * (1.0 - (y as f32 - crater) / 18.0).max(0.0);
                    let rock = mix([44.0, 40.0, 58.0], [142.0, 128.0, 150.0], light + rim);
                    c.dot(x, y, mix(rock, [220.0, 70.0, 36.0], near * glow * 0.65));
                } else {
                    c.clear(x, y);
                }
            }
        }
        // The jobs run down the mountain. The busier, the longer the way.
        let count = s.jobs.len().clamp(1, SLOTS);
        let mut lava = Canvas::new(c.wide, c.high);
        for (i, j) in s.jobs.iter().take(SLOTS).enumerate() {
            let [run, cold, way] = self.of(j);
            let lean = if count == 1 { -0.15 } else { i as f32 / (count - 1) as f32 * 2.0 - 1.0 };
            let long = match j.pace {
                Pace::Waiting => 0.0,
                Pace::Paused => 10.0,
                _ => 6.0 + 17.0 * run,
            };
            for y in 0..long as i32 {
                let u = y as f32;
                let wind = (noise(u * 0.22, i as f32 * 9.0) - 0.5) * 6.0 * (u / 8.0).min(1.0);
                let x = peak + lean * (5.0 + u * 0.8 + u * u * 0.07) + wind;
                let end = ((long - u) / 5.0).min(1.0);
                let half = (0.3 + 1.1 * run) * (0.6 + end * 0.5);
                for dx in -(half.round() as i32)..=half.round() as i32 {
                    let flow = noise(i as f32 * 5.0 + dx as f32 * 0.6, u * 0.5 - way * 9.0);
                    let hot = 0.42 + flow * 0.62 - dx.abs() as f32 * 0.1 - u * 0.009;
                    let stone = dim([104.0, 92.0, 98.0], 0.7 + flow * 0.4);
                    let color = match j.pace {
                        Pace::Paused if flow > 0.72 => ramp(&FIRE, 0.25),
                        Pace::Paused => stone,
                        _ => mix(ramp(&FIRE, hot), ramp(&FIRE, hot * 0.38), cold),
                    };
                    lava.dot(x as i32 + dx, crater as i32 + 1 + y, color);
                }
            }
        }
        c.cover(&lava);
        // Rocks fly when macOS says it is warm.
        for k in 0..(s.heat as i32 * 9) {
            let life = (t * 0.6 + hash(k, 40)).fract();
            let (vx, vy) = ((hash(k, 41) - 0.5) * 62.0, 26.0 + hash(k, 42) * 18.0);
            let y = crater - vy * life + 42.0 * life * life;
            let color = ramp(&FIRE, 1.0 - life * 0.9);
            c.dot((peak + vx * life) as i32, y as i32, color);
            c.dot((peak + vx * (life - 0.025)) as i32, (y + 1.0) as i32, dim(color, 0.6));
        }
        for y in sea..sea + 12 {
            let u = (y - sea) as f32 / 12.0;
            for x in 0..wide {
                let wave = noise(x as f32 * 0.13 + t * 0.5, y as f32 * 0.9 - t * 0.25);
                let mirror = (1.0 - (x as f32 - peak).abs() / (11.0 + u * 14.0)).max(0.0) * glow;
                if sparse(x + (t * 1.5) as i32, y, 0.95 - u * 0.75 + (wave - 0.5) * 1.1) {
                    let water = mix([26.0, 50.0, 96.0], [92.0, 150.0, 206.0], wave * 1.25 - 0.3);
                    c.dot(x, y, mix(water, ramp(&FIRE, 0.35 + wave * 0.4), mirror * wave * 2.0));
                } else {
                    c.clear(x, y);
                }
            }
        }
        for y in 10..13 {
            c.text[y * c.wide..(y + 1) * c.wide].fill(None);
        }
        self.labels(c, s, 14);
    }

    /// CPU is water. aheno decides how much runs through every arch.
    fn aqueduct(&self, c: &mut Canvas, s: &Scene, t: f32) {
        let (wide, base) = ((c.wide as i32 - 3) * 2, 44);
        let stone = |x: i32, y: i32| {
            let joint = (y - 7) % 4 == 3 || (x + (y - 7) / 4 * 4).rem_euclid(8) == 7;
            let grain = 0.72 + hash(x / 4, y / 4) * 0.3;
            dim([204.0, 182.0, 150.0], if joint { 0.42 } else { grain })
        };
        let (span, pier) = (COLUMN as i32 * 2, 5);
        let count = s.jobs.len().clamp(3, SLOTS) as i32;
        let wide = wide.min(span * count + pier);
        for x in 0..wide {
            // The canal on top, always running.
            let crest = 2.0 + (x as f32 * 0.22 - t * 4.0).sin() * 0.7 + (noise(x as f32 * 0.12 - t * 2.2, 1.0) - 0.5) * 2.0;
            for y in crest as i32..6 {
                let flow = noise(x as f32 * 0.17 - t * 3.4, y as f32 * 0.8);
                let foam = if y == crest as i32 { 0.35 } else { 0.0 };
                c.dot(4 + x, y, ramp(&WATER, flow * 0.75 + foam));
            }
            let d = (x % span - pier) as f32 - (span - pier) as f32 / 2.0 + 0.5;
            let half = (span - pier) as f32 / 2.0;
            let open = if d.abs() < half { 13.0 + half - (half * half - d * d).sqrt() } else { 99.0 };
            for y in 6..base {
                if (y as f32) < open {
                    let edge = y as f32 > open - 1.7 && y > 12 || y == 6 || y == 11;
                    let shade = if open > 90.0 && x % span >= 3 { 0.66 } else { 1.0 };
                    c.dot(
                        4 + x,
                        y,
                        dim(if edge { [238.0, 218.0, 186.0] } else { stone(x, y) }, shade * (1.05 - y as f32 * 0.008)),
                    );
                }
            }
        }
        for (i, j) in s.jobs.iter().take(SLOTS).enumerate() {
            let [run, cold, way] = self.of(j);
            let mid = 4 + pier + i as i32 * span + (span - pier) / 2;
            let pool = base - 6;
            let half = if run > 0.05 { 0.4 + 7.2 * run * run } else { -1.0 };
            for y in 9..pool {
                let h = half * (1.0 + 0.12 * ((y - 10) as f32 / 26.0))
                    + (noise(y as f32 * 0.3 - way * 14.0, i as f32) - 0.5) * 1.3 * run;
                for dx in -(h.round() as i32)..=h.round() as i32 {
                    let flow = noise(dx as f32 * 0.9 + i as f32 * 8.0, y as f32 * 0.085 - way * 8.0);
                    if half >= 0.0 && (flow > 0.16 || sparse(dx, y, 0.5)) {
                        c.dot(mid + dx, y, dim(ramp(&WATER, flow * 1.05), (1.0 - cold * 0.2) * j.light));
                    }
                }
            }
            if matches!(j.pace, Pace::Paused | Pace::Waiting) {
                // The gate is down. Only a drop now and then.
                let color = if j.pace == Pace::Paused { RED } else { GREY };
                for (x, y) in (-6..=6).flat_map(|x| (13..17).map(move |y| (x, y))) {
                    c.dot(mid + x, y, dim(color, if (x + 6) % 3 == 2 { 0.5 } else { 0.95 } * j.light));
                }
                let fall = (t * 0.6 + i as f32 * 0.37).fract();
                c.dot(mid, 18 + (fall * fall * 24.0) as i32, ramp(&WATER, 0.6));
            }
            for x in -11i32..=11 {
                let ring = (x.abs() as f32 * 0.9 - t * 7.0).sin() * run * 1.1;
                let top = pool as f32 + 1.0 + ring * (1.0 - x.abs() as f32 / 14.0);
                for y in top as i32..base {
                    let flow = noise(x as f32 * 0.3 - t * 0.8, y as f32 * 0.6 + i as f32);
                    let foam = (1.0 - (x.abs() as f32 - half).max(0.0) / 5.0).max(0.0) * run * (1.0 - (y - pool) as f32 / 6.0);
                    let calm = if j.pace == Pace::Full { 1.0 } else { 0.72 };
                    c.dot(mid + x, y, dim(ramp(&WATER, flow * 0.5 + foam * 0.8), calm));
                }
            }
            for k in 0..(14.0 * run) as i32 {
                let life = (t * 1.5 + hash(k, i as i32 + 60)).fract();
                let x = (hash(k, 61) - 0.5) * (half * 2.0 + 16.0 * life);
                let y = pool as f32 - life * (7.0 + hash(k, 62) * 9.0) + 13.0 * life * life;
                if x.abs() < 11.0 {
                    c.dot(mid + x as i32, y as i32, ramp(&WATER, 1.0 - life * 0.4));
                }
            }
        }
        self.labels(c, s, 11);
    }

    /// Every job is a chariot, in the colours of the teams of Rome.
    fn circus(&self, c: &mut Canvas, s: &Scene, t: f32) {
        const TEAMS: [Rgb; 4] = [[236.0, 62.0, 54.0], [74.0, 144.0, 255.0], [64.0, 200.0, 104.0], [250.0, 196.0, 62.0]];
        const COATS: [Rgb; 4] = [[238.0, 232.0, 220.0], [184.0, 112.0, 62.0], [156.0, 152.0, 158.0], [214.0, 164.0, 104.0]];
        let track = ((c.wide.saturating_sub(22)) * 2) as i32;
        for (i, j) in s.jobs.iter().take(4).enumerate() {
            let [run, _, way] = self.of(j);
            let ground = (i * 20 + 17) as f32;
            let still = matches!(j.pace, Pace::Paused | Pace::Waiting);
            let fade = j.light * if still { 0.55 } else { 1.0 };
            let (team, coat) = (dim(TEAMS[i], fade), dim(COATS[i], fade));
            let shade = dim(coat, 0.62);
            let dash = (way * 46.0) as i32;
            for x in 0..track {
                let gap = (x + dash).rem_euclid(13) > 9;
                if still || !gap {
                    c.dot(4 + x, ground as i32 + 1, dim(FAINT, 0.9));
                }
                if !still && hash((x + dash) / 2, i as i32) > 0.93 {
                    c.dot(4 + x, ground as i32 + 2, dim(FAINT, 0.7));
                }
            }
            let beat = way * 15.0;
            let lift = if still { 0.0 } else { beat.sin() * 0.9 * run };
            let hx = 42.0 + run * track as f32 * 0.27 + (noise(t * 0.4, i as f32 * 3.0) - 0.5) * 8.0 * run;
            let hy = ground - 8.2 + lift;
            // Dust first, so that everything else covers it.
            for k in 0..(26.0 * run) as i32 {
                let life = (t * 1.1 + hash(k, i as i32 + 9)).fract();
                let x = hx - 22.0 - life * 30.0 * run + hash(k, 3) * 5.0;
                let y = ground - life * (2.0 + hash(k, 5) * 7.0);
                if x > 4.0 {
                    c.dot(x as i32, y as i32, dim([206.0, 176.0, 130.0], (1.0 - life * 0.75) * fade));
                }
            }
            // Far legs, body, near legs.
            let mut leg = |at: f32, phase: f32, color: Rgb| {
                let (swing, bend) = if still { (0.0, 0.0) } else { ((beat + phase).sin(), (beat + phase + 1.3).sin().max(0.0)) };
                let reach = 0.35 + 0.75 * run;
                let (a, hip) = (swing * reach, (hx + at, hy + 2.0));
                let knee = (hip.0 + a.sin() * 3.6, hip.1 + a.cos() * 3.4);
                let back = a - bend * (0.5 + run * 1.1);
                let hoof = (knee.0 + back.sin() * 3.6, (knee.1 + back.cos() * 3.4).min(ground));
                c.line(hip, knee, 0.8, color);
                c.line(knee, hoof, 0.5, color);
            };
            leg(-5.0, 0.9, shade);
            leg(6.5, 3.6, shade);
            leg(-6.5, 0.0, coat);
            leg(5.0, 2.7, coat);
            let wag = if still { 0.3 } else { (beat * 0.5).sin() };
            c.line((hx - 7.5, hy - 1.5), (hx - 11.5, hy - 1.0 + wag), 0.7, shade);
            c.line((hx - 11.5, hy - 1.0 + wag), (hx - 14.0 + 1.5 * (1.0 - run), hy + 1.6 + wag), 0.5, shade);
            c.disc((hx - 4.5, hy), (4.4, 3.2), coat);
            c.disc((hx, hy + 0.2), (6.0, 2.6), coat);
            c.disc((hx + 4.5, hy - 0.2), (3.8, 3.2), coat);
            let nod = if still { 1.2 } else { (beat + 1.0).sin() * 0.7 };
            let head = (hx + 11.5 + run, hy - 6.2 + nod);
            c.line((hx + 5.5, hy - 1.4), (head.0 - 1.0, head.1), 1.6, coat);
            c.line(head, (head.0 + 4.0, head.1 + 2.0), 1.1, coat);
            c.dot(head.0 as i32, (head.1 - 2.2) as i32, coat);
            c.line((hx + 4.0, hy - 4.0), (head.0 - 2.4, head.1 - 1.6), 0.6, team);
            c.line((hx - 0.5, hy - 2.4), (hx + 0.5, hy + 2.4), 0.5, team);
            // Chariot: a wheel that turns with the work, a shield and the driver.
            let (wx, wy) = (hx - 22.0, ground - 3.6);
            c.line((wx + 2.0, wy - 1.0), (hx - 2.0, hy + 1.2), 0.4, dim([170.0, 120.0, 74.0], fade));
            for y in 0..6 {
                let yy = wy - 1.0 - y as f32;
                c.line(
                    (wx - 4.5 + y as f32 * 0.25, yy),
                    (wx + 4.0 + y as f32 * 0.35, yy),
                    0.4,
                    if y == 5 { dim(AMBER, fade) } else { team },
                );
            }
            c.disc((wx, wy), (4.4, 4.0), dim([30.0, 28.0, 26.0], 1.0));
            for (x, y) in (-5..=5).flat_map(|x| (-5..=5).map(move |y| (x, y))) {
                let at = (wx as i32 + x, wy as i32 + y);
                let far = ((x * x + y * y) as f32).sqrt();
                if far < 4.4 {
                    c.clear(at.0, at.1);
                }
                let spoke = ((y as f32).atan2(x as f32) - way * 9.0).rem_euclid(1.571) < 0.42;
                if (3.2..4.4).contains(&far) || far < 1.0 || far < 3.2 && spoke {
                    c.dot(at.0, at.1, dim([232.0, 190.0, 120.0], fade * if far < 3.2 { 0.7 } else { 1.0 }));
                }
            }
            let (dx, dy) = (wx - 0.5 - run * 0.8, wy - 6.4 + lift * 0.5);
            let flap = (t * 11.0).sin() * 1.1 * run;
            for k in 0..8 {
                let u = k as f32 / 8.0;
                let y = dy - 1.0 + u * (4.0 - 3.0 * run) + flap * u;
                c.line((dx - u * (2.0 + 8.0 * run), y), (dx - u * (2.0 + 8.0 * run), y + 1.8), 0.4, dim(team, 1.0 - u * 0.35));
            }
            c.line((dx, dy + 2.0), (dx + 0.6, dy - 2.0), 1.2, dim(WHITE, fade));
            c.disc((dx + 1.2, dy - 4.2), (1.5, 1.5), dim([226.0, 168.0, 122.0], fade));
            c.line((dx - 0.6, dy - 5.8), (dx + 1.6, dy - 5.8), 0.4, team);
            c.line((dx + 1.0, dy - 1.0), (dx + 5.0, dy - 1.2), 0.6, dim([226.0, 168.0, 122.0], fade));
            c.line((dx + 5.0, dy - 1.2), (hx + 7.0, hy - 3.4), 0.3, dim(FAINT, 1.1));
            if j.pace == Pace::Waiting {
                // Still behind the starting gate.
                let gate = hx as i32 + 21;
                for y in 1..17 {
                    for x in 0..9 {
                        if x % 4 == 0 || y == 1 || y == 9 {
                            c.dot(gate + x, (i * 20) as i32 + y, dim([190.0, 150.0, 96.0], 0.85));
                        }
                    }
                }
            }
            let name: String = j.name.chars().take(16).collect();
            let x = c.wide.saturating_sub(18);
            c.say(x, i * 5 + 1, &name, dim(WHITE, j.light));
            c.say(x, i * 5 + 2, &j.value, dim(tint(j.pace), j.light));
        }
    }
}

fn tint(p: Pace) -> Rgb {
    match p {
        Pace::Full => GREY,
        Pace::Slowed => ICE,
        Pace::Paused => RED,
        Pace::Waiting => FAINT,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_look_fits_every_window_and_state() {
        let job = |id, pace| Job { id, name: "a-very-long-name-é".into(), cpu: 40.0, pace, value: "40%".into(), light: 1.0 };
        let paces = [Pace::Full, Pace::Slowed, Pace::Paused, Pace::Waiting, Pace::Full, Pace::Full];
        for look in Look::ALL {
            for many in 0..=paces.len() {
                let jobs = (0..many).map(|i| job(i as i32, paces[i])).collect();
                let s = Scene { jobs, cpu: 100.0, heat: 4, says: "says".into(), facts: "facts".into(), hint: "q".into() };
                let mut stage = Stage::new(look);
                for size in [(1, 1), (10, 30), (24, 80), (60, 200)] {
                    for frame in 0..20 {
                        let lines = stage.draw(&s, frame as f32 * 0.05, 0.05, size);
                        assert!(lines.len() <= size.0, "{look:?} {size:?}");
                    }
                }
            }
        }
    }
}
