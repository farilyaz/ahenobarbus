//! New looks for the dashboard, on trial. Each shows which app uses how much of
//! your Mac, drawn with Braille dots.
use std::{collections::HashMap, env};

type Rgb = [f32; 3];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Look {
    /// The dashboard as it is today, to compare.
    Today,
    Volcano,
    Aqueduct,
    Panels,
    Layers,
    Rings,
    Ridges,
}

impl Look {
    pub const ALL: [Look; 7] =
        [Look::Today, Look::Volcano, Look::Aqueduct, Look::Panels, Look::Layers, Look::Rings, Look::Ridges];

    pub fn chosen() -> Option<Self> {
        let name = env::var("AHENO_LOOK").ok()?;
        Self::ALL.into_iter().find(|l| format!("{l:?}").eq_ignore_ascii_case(&name))
    }
}

/// An app with agents in it, such as Claude or Codex, with everything they started.
#[derive(Clone)]
pub struct Agents {
    pub name: String,
    pub all: usize,
    pub busy: usize,
    /// Percent of the whole Mac.
    pub cpu: f32,
}

pub struct Scene {
    pub apps: Vec<Agents>,
    pub cpu: f32,
    pub memory: f32,
    pub heat: u64,
    /// What is going on, in a few words.
    pub says: String,
    pub hint: String,
}

const WHITE: Rgb = [240.0, 236.0, 226.0];
const GREY: Rgb = [140.0, 136.0, 130.0];
const FAINT: Rgb = [84.0, 81.0, 78.0];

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

/// From calm to busy.
const LOAD: [Rgb; 5] =
    [[70.0, 120.0, 232.0], [86.0, 186.0, 226.0], [128.0, 214.0, 150.0], [250.0, 204.0, 92.0], [248.0, 92.0, 76.0]];
/// For apps that have no colour of their own.
const OTHERS: [Rgb; 4] = [[196.0, 140.0, 255.0], [255.0, 138.0, 178.0], [120.0, 208.0, 226.0], [236.0, 210.0, 120.0]];
const REST: Rgb = [138.0, 136.0, 150.0];

fn color_of(name: &str, n: usize) -> Rgb {
    match name {
        "Claude app" => [226.0, 126.0, 92.0],
        "Codex app" | "Codex" => [92.0, 202.0, 158.0],
        _ if name.starts_with("Claude Code") => [248.0, 190.0, 96.0],
        _ if name.starts_with("Cursor") => [118.0, 168.0, 255.0],
        _ => OTHERS[n % OTHERS.len()],
    }
}

/// Apps and then everything else, so that it always adds up to the whole.
struct Part {
    name: String,
    /// Such as "2 of 3 working".
    about: String,
    all: usize,
    busy: usize,
    cpu: f32,
    color: Rgb,
}

/// Percent for each app, of the whole CPU, and of the memory.
type Reading = (Vec<(String, f32)>, f32, f32);

/// Remembers what was on screen, so that nothing jumps.
pub struct Stage {
    pub look: Look,
    full: bool,
    /// How far each part has moved, which depends on how busy it was.
    ways: HashMap<String, f32>,
    glow: f32,
    /// Twice a second. The newest is last.
    past: Vec<Reading>,
    clock: f32,
}

/// Dots a second in every chart.
pub const RATE: f32 = 2.0;
const KEEP: usize = 260;
const MOST: usize = 5;

impl Stage {
    pub fn new(look: Look) -> Self {
        let full = env::var("COLORTERM").is_ok_and(|c| c.contains("truecolor") || c.contains("24bit"));
        Self { look, full, ways: HashMap::new(), glow: 0.0, past: vec![], clock: 0.0 }
    }

    pub fn remember(&mut self, s: &Scene) {
        self.past.push((s.apps.iter().map(|a| (a.name.clone(), a.cpu)).collect(), s.cpu, s.memory));
        self.past.drain(..self.past.len().saturating_sub(KEEP));
    }

    fn parts(s: &Scene) -> Vec<Part> {
        let mut out: Vec<Part> = s
            .apps
            .iter()
            .take(MOST)
            .enumerate()
            .map(|(n, a)| Part {
                name: a.name.clone(),
                about: match (a.busy, a.all) {
                    (0, n) => format!("{n} idle"),
                    (busy, n) if busy == n => format!("{n} working"),
                    (busy, n) => format!("{busy} of {n} working"),
                },
                all: a.all,
                busy: a.busy,
                cpu: a.cpu,
                color: color_of(&a.name, n),
            })
            .collect();
        let rest = (s.cpu - s.apps.iter().take(MOST).map(|a| a.cpu).sum::<f32>()).max(0.0);
        out.push(Part { name: "everything else".into(), about: String::new(), all: 0, busy: 0, cpu: rest, color: REST });
        out
    }

    /// What this part used, `ago` readings back. Softened a little, so curves have no steps.
    fn before(&self, part: &Part, ago: usize) -> Option<f32> {
        let now = self.reading(part, ago)?;
        let near = [ago.saturating_sub(1), ago + 1].map(|n| self.reading(part, n).unwrap_or(now));
        Some((near[0] + now * 2.0 + near[1]) / 4.0)
    }

    fn reading(&self, part: &Part, ago: usize) -> Option<f32> {
        let (apps, all, _) = self.past.get(self.past.len().checked_sub(ago + 1)?)?;
        Some(match part.all {
            0 => (all - apps.iter().map(|a| a.1).sum::<f32>()).max(0.0),
            _ => apps.iter().find(|(n, _)| *n == part.name).map_or(0.0, |(_, v)| *v),
        })
    }

    /// `t`: seconds since the start. `size`: lines and columns.
    pub fn draw(&mut self, s: &Scene, t: f32, step: f32, size: (usize, usize)) -> Vec<String> {
        let parts = Self::parts(s);
        for p in &parts {
            *self.ways.entry(p.name.clone()).or_default() += (p.cpu / 50.0).clamp(0.0, 1.0).sqrt() * step;
        }
        self.glow += ((s.cpu / 100.0 + s.heat as f32 * 0.15).min(1.0) - self.glow) * (step * 3.5).min(1.0);
        self.clock += step * RATE;
        while self.clock >= 1.0 {
            self.clock -= 1.0;
            self.remember(s);
        }
        // Fills the window, but a huge one would only spread things out.
        let mut c = Canvas::new(size.1.clamp(40, 110), size.0.clamp(18, 34));
        match self.look {
            Look::Volcano => self.volcano(&mut c, s, &parts, t),
            Look::Aqueduct => self.aqueduct(&mut c, &parts, t),
            Look::Panels => self.panels(&mut c, s, &parts),
            Look::Layers => self.layers(&mut c, &parts),
            Look::Rings => self.rings(&mut c, s, &parts, t),
            Look::Ridges => self.ridges(&mut c, &parts),
            Look::Today => {}
        }
        let (w, h) = (c.wide, c.high);
        let facts = format!("cpu {:.0}%   memory {:.0}%   heat {}", s.cpu, s.memory, crate::ui::heat(s.heat));
        c.say(2, h - 2, &s.says, WHITE);
        if s.says.chars().count() + facts.len() + 7 < w {
            c.say(w - 2 - facts.len(), h - 2, &facts, GREY);
        }
        c.say(2, h - 1, &s.hint, FAINT);
        let mut lines = c.lines(self.full);
        lines.drain(..lines.len().saturating_sub(size.0));
        lines
    }

    /// One line for each part: who, how many agents, and its share of the Mac.
    fn table(&self, c: &mut Canvas, x: usize, y: usize, wide: usize, parts: &[Part]) {
        for (i, p) in parts.iter().enumerate() {
            let y = y + i;
            let name: String = p.name.chars().take(20).collect();
            c.say(x, y, &name, if p.busy > 0 { WHITE } else { GREY });
            let squares = 8.min(p.all);
            for k in 0..squares {
                c.say(x + 17 + k * 2, y, "■", if k < p.busy { p.color } else { dim(p.color, 0.32) });
            }
            let from = x + 17 + 2 * 8;
            let room = wide.saturating_sub(17 + 16 + 6);
            let end = p.cpu / 100.0 * room as f32 * 2.0;
            for d in 0..room as i32 * 2 {
                let lit = (d as f32) < end;
                for dy in if lit { 1..3 } else { 2..3 } {
                    let along = d as f32 / end.max(1.0);
                    c.dot(
                        from as i32 * 2 + d,
                        y as i32 * 4 + dy,
                        if lit { dim(p.color, 0.62 + 0.38 * along) } else { dim(FAINT, 0.5) },
                    );
                }
            }
            let value = format!("{:>3.0}%", p.cpu);
            c.say(x + wide - 4, y, &value, if p.cpu >= 0.5 { WHITE } else { FAINT });
        }
    }

    /// Your Mac is the mountain, and every app is a stream of lava. The rest is smoke.
    fn volcano(&self, c: &mut Canvas, s: &Scene, parts: &[Part], t: f32) {
        let art = c.high - 3 - parts.len() - 1;
        let (wide, deep) = (c.wide as i32 * 2, art as i32 * 4);
        let (w, glow) = (wide as f32, self.glow);
        let sea = (deep as f32 * 0.79) as i32;
        let tall = sea as f32 * 0.66;
        let (peak, crater) = (w * 0.47, sea as f32 - tall);
        for k in 0..wide * sea / 55 {
            let (x, y) = (hash(k, 1) * w, hash(k, 2) * sea as f32);
            // Denser along a band, like the Milky Way.
            let band = 1.0 - ((y - sea as f32 * 0.75 + x * 0.16) / 13.0).abs();
            if hash(k, 3) < 0.35 + band.max(0.0) * 0.65 {
                let blink = 0.3 + 0.7 * noise(t * 0.9 + k as f32 * 5.0, 0.5) * hash(k, 4);
                c.dot(x as i32, y as i32, dim(mix([170.0, 176.0, 220.0], [240.0, 214.0, 190.0], hash(k, 5)), blink));
            }
        }
        // The moon, with a soft shade and its seas.
        let (mx, my, mr) = (w * 0.13, sea as f32 * 0.25, (deep as f32 * 0.115).clamp(4.0, 8.0));
        for y in -9i32..=9 {
            for x in -9i32..=9 {
                let (u, v) = (x as f32 / mr, y as f32 / mr);
                if u * u + v * v <= 1.0 {
                    let round = (0.95 - u * 0.42 + v * 0.1).min(1.0);
                    let spot = if noise(u * 2.4 + 4.0, v * 2.4 + 9.0) > 0.6 { 0.76 } else { 1.0 };
                    c.dot(mx as i32 + x, my as i32 + y, dim([244.0, 238.0, 214.0], round * spot));
                }
            }
        }
        // Everything that is not an agent goes up in smoke.
        let rest = parts.last().map_or(0.0, |p| p.cpu);
        let thick = 0.42 + (rest / 45.0).min(1.0) * 0.5 + glow * 0.25;
        for y in 0..crater as i32 + 2 {
            let u = y as f32 / crater;
            let mid = peak + u * u * w * 0.25 + (noise(u * 2.5 - t * 0.45, 3.0) - 0.5) * 9.0 * u;
            let half = 3.0 + u * w * 0.12;
            for x in (mid - half) as i32..=(mid + half * 1.35) as i32 {
                let (fx, fy) = (x as f32, y as f32);
                let puff = 0.65 * noise(fx * 0.11 - t * 0.35, fy * 0.17 - t * 1.0)
                    + 0.35 * noise(fx * 0.3 - t * 0.5, fy * 0.4 - t * 1.6);
                let edge = 1.0 - ((fx - mid) / half / if fx > mid { 1.35 } else { 1.0 }).powi(2);
                if sparse(x, y, (puff * 2.1 - 0.45) * edge.sqrt() * thick * 1.25) {
                    let lit = (1.0 - u * 1.7).max(0.0) * glow;
                    let grey = mix([82.0, 78.0, 96.0], [196.0, 186.0, 192.0], puff * 1.7 - 0.45);
                    c.dot(x, crater as i32 + 1 - y, mix(grey, ramp(&FIRE, 0.25 + puff * 0.6), lit * 1.25));
                }
            }
        }
        // Hills far behind, then the mountain itself.
        for x in 0..wide {
            let far = sea as f32 - 2.0 - 9.0 * noise(x as f32 * 0.035 + 2.0, 1.0) - 2.0 * noise(x as f32 * 0.16, 5.0);
            for y in far as i32..sea {
                c.clear(x, y);
                if sparse(x, y, 0.9) {
                    c.dot(x, y, mix([52.0, 58.0, 92.0], [34.0, 36.0, 58.0], (y as f32 - far) / 9.0));
                }
            }
        }
        for x in 0..wide {
            let side = x as f32 - peak;
            let d = side.abs();
            let rough = (noise(x as f32 * 0.16, 7.0) - 0.5) * 3.4 * (d / 20.0).min(1.0);
            let top = sea as f32 + 2.0 - (tall + 2.0) * (-(d - 6.0).max(0.0) / (w * 0.135)).exp() + rough;
            let top = top.max(crater) + if d < 5.0 { 1.6 } else { 0.0 };
            for y in top as i32..sea {
                let down = (y as f32 - crater) / tall;
                // Gullies fan out from the top.
                let fan = side / (5.0 + down * w * 0.2);
                let fold = noise(fan * 5.5 + 40.0, down * 2.2) * 0.7 + noise(x as f32 * 0.23, y as f32 * 0.2) * 0.3;
                let light = 0.64 - 0.2 * (fan * 1.6).tanh() + (fold - 0.5) * 1.1 - down * 0.26;
                let rim = if y == top as i32 && side < 8.0 { 0.35 } else { 0.0 };
                c.clear(x, y);
                if sparse(x, y, 0.62 + light * 0.55 + rim) {
                    let rock = ramp(&[[40.0, 34.0, 56.0], [92.0, 78.0, 108.0], [176.0, 152.0, 166.0]], light + rim);
                    let near = (1.0 - d / (w * 0.15)).max(0.0) * (1.0 - down * 1.5).max(0.0);
                    c.dot(x, y, mix(rock, [236.0, 84.0, 40.0], near * glow * 0.8));
                }
            }
        }
        let apps = &parts[..parts.len() - 1];
        let mut lava = Canvas::new(c.wide, c.high);
        for (i, p) in apps.iter().enumerate() {
            let way = self.ways.get(&p.name).copied().unwrap_or(0.0);
            let lean = if apps.len() == 1 { -0.3 } else { i as f32 / (apps.len() - 1) as f32 * 2.0 - 1.0 };
            let run = (p.cpu / 50.0).clamp(0.0, 1.0).sqrt();
            let long = (0.16 + 0.95 * run) * tall;
            for y in 0..(long as i32).min(sea - crater as i32 - 1) {
                let u = y as f32 / tall;
                let wind = (noise(u * 4.5, i as f32 * 9.0 + 2.0) - 0.5) * 9.0 * (u * 3.0).min(1.0);
                let x = peak + lean * (3.0 + u * w * 0.05 + u * u * w * 0.15) + wind;
                let half = (0.2 + 1.5 * run) * (0.75 + u * 0.6) * ((long - y as f32) / 4.0).min(1.0);
                for dx in -(half.round() as i32)..=half.round() as i32 {
                    let flow = noise(i as f32 * 5.0 + dx as f32 * 0.5, y as f32 * 0.4 - way * 8.0);
                    let core = 1.0 - dx.abs() as f32 * 0.16;
                    let hot = mix(dim(p.color, 0.72), mix(p.color, [255.0, 244.0, 190.0], 0.6), flow * 1.3 - 0.3);
                    lava.dot(x as i32 + dx, crater as i32 + 2 + y, dim(hot, core * if p.busy == 0 { 0.5 } else { 1.0 }));
                }
            }
        }
        c.cover(&lava);
        // The fountain grows with the CPU, and rocks fly when macOS says it is warm.
        for k in 0..(glow * 26.0) as i32 + s.heat as i32 * 10 {
            let life = (t * (0.5 + hash(k, 44) * 0.3) + hash(k, 40)).fract();
            let force = 0.5 + glow * 0.6 + s.heat as f32 * 0.16;
            let (vx, vy) = ((hash(k, 41) - 0.5) * 46.0 * force, (20.0 + hash(k, 42) * 22.0) * force);
            let y = crater - vy * life + 44.0 * life * life;
            let color = ramp(&FIRE, 1.05 - life * 0.9);
            c.dot((peak + vx * life) as i32, y as i32, color);
            c.dot((peak + vx * (life - 0.025)) as i32, (y + 1.0) as i32, dim(color, 0.6));
        }
        for y in sea..deep {
            let u = (y - sea) as f32 / (deep - sea) as f32;
            for x in 0..wide {
                let fx = x as f32;
                let wave = noise(fx * (0.16 - u * 0.07) + t * 0.5, y as f32 * 0.95 - t * 0.3);
                let fire = (1.0 - (fx - peak).abs() / (w * (0.08 + u * 0.1))).max(0.0) * glow;
                let moon = (1.0 - (fx - mx).abs() / (4.0 + u * 7.0)).max(0.0);
                c.clear(x, y);
                if sparse(x, y, 1.0 - u * 0.35 + (wave - 0.5) * 1.1) {
                    let water = ramp(&[[18.0, 32.0, 74.0], [38.0, 76.0, 138.0], [104.0, 158.0, 208.0]], wave * 1.3 - 0.2);
                    let water = mix(water, [238.0, 234.0, 214.0], moon * (wave * 2.4 - 0.6).clamp(0.0, 1.0));
                    c.dot(x, y, mix(water, ramp(&FIRE, 0.3 + wave * 0.5), fire * (wave * 2.2 - 0.2).clamp(0.0, 1.0)));
                }
            }
        }
        // A small boat crosses the bay, and a stone pine stands on the near shore.
        let mut front = Canvas::new(c.wide, c.high);
        let bx = (w * 0.72 + t * 1.2).rem_euclid(w + 20.0) - 10.0;
        let by = (sea + (deep - sea) / 2) as f32 + (t * 1.3).sin() * 0.5;
        for k in 0..7 {
            front.line((bx, by - 1.0 - k as f32), (bx + (6 - k) as f32 * 0.75, by - 1.0 - k as f32), 0.3, [232.0, 214.0, 190.0]);
        }
        front.line((bx - 3.0, by), (bx + 5.0, by), 0.3, [150.0, 104.0, 76.0]);
        front.line((bx - 2.0, by + 1.0), (bx + 4.0, by + 1.0), 0.3, [110.0, 76.0, 60.0]);
        let (px, ground) = (w * 0.915, deep as f32 - 1.0);
        let crown = sea as f32 * 0.66;
        front.line((px + 3.0, ground), (px, crown), 0.9, [104.0, 74.0, 66.0]);
        front.line((px + 1.0, crown + 7.0), (px + 8.0, crown + 1.0), 0.5, [96.0, 68.0, 62.0]);
        front.line((px + 1.0, crown + 8.0), (px - 7.0, crown + 2.0), 0.5, [96.0, 68.0, 62.0]);
        for (dx, dy, rx, ry) in [(-6.0, 0.0, 8.0, 3.2), (7.0, -0.5, 8.5, 3.4), (0.5, -2.8, 9.0, 3.4)] {
            for y in -4i32..=4 {
                for x in -10i32..=10 {
                    let (u, v) = (x as f32 / rx, y as f32 / ry);
                    let leaf = noise((dx + x as f32) * 0.5, (dy + y as f32) * 0.7 + 3.0);
                    if u * u + v * v < 0.8 + leaf * 0.4 {
                        let light = (0.5 - v * 0.4 - u * 0.25 + (leaf - 0.5) * 0.7).clamp(0.0, 1.0);
                        front.dot(
                            (px + dx) as i32 + x,
                            (crown + dy) as i32 + y,
                            mix([22.0, 46.0, 44.0], [104.0, 142.0, 98.0], light),
                        );
                    }
                }
            }
        }
        for x in (w * 0.80) as i32..wide {
            let u = (x as f32 / w - 0.80) / 0.2;
            let top = deep as f32 - (u * 5.5).min(4.5) - noise(x as f32 * 0.2, 2.0) * 1.5;
            for y in top as i32..deep {
                front.dot(x, y, mix([72.0, 84.0, 62.0], [36.0, 44.0, 44.0], (y as f32 - top) / 4.0));
            }
        }
        c.cover(&front);
        self.table(c, 2, art + 1, c.wide - 4, parts);
    }

    /// CPU is water, and every app has an arch. The wider the fall, the more it gets.
    fn aqueduct(&self, c: &mut Canvas, parts: &[Part], t: f32) {
        let art = c.high - 7;
        let (wide, base) = ((c.wide as i32 - 4) * 2, art as i32 * 4);
        let (n, pier) = (parts.len() as i32, 6);
        let span = (wide - pier) / n;
        let wide = span * n + pier;
        let stone = |x: i32, y: i32| {
            let joint = (y - 7) % 4 == 3 || (x + (y - 7) / 4 * 4).rem_euclid(8) == 7;
            let grain = 0.72 + hash(x / 4, y / 4) * 0.3;
            dim([204.0, 182.0, 150.0], if joint { 0.42 } else { grain })
        };
        let (half, rise) = ((span - pier) as f32 / 2.0, ((span - pier) as f32 / 2.0).min(base as f32 * 0.34));
        for x in 0..wide {
            let crest = 2.0 + (x as f32 * 0.22 - t * 4.0).sin() * 0.7 + (noise(x as f32 * 0.12 - t * 2.2, 1.0) - 0.5) * 2.0;
            for y in crest as i32..6 {
                let flow = noise(x as f32 * 0.17 - t * 3.4, y as f32 * 0.8);
                c.dot(4 + x, y, ramp(&WATER, flow * 0.75 + if y == crest as i32 { 0.35 } else { 0.0 }));
            }
            let d = (x % span - pier) as f32 - half + 0.5;
            let inside = x % span >= pier && x < span * n;
            let open = if inside { 14.0 + rise * (1.0 - (1.0 - (d / half).powi(2)).max(0.0).sqrt()) } else { 999.0 };
            for y in 6..base {
                if (y as f32) < open {
                    let edge = y as f32 > open - 1.7 || y == 6 || y == 11;
                    let shade = if !inside && x % span >= 4 { 0.66 } else { 1.0 };
                    let color = if edge { [238.0, 218.0, 186.0] } else { stone(x, y) };
                    c.dot(4 + x, y, dim(color, shade * (1.05 - y as f32 / base as f32 * 0.35)));
                }
            }
        }
        for (i, p) in parts.iter().enumerate() {
            let way = self.ways.get(&p.name).copied().unwrap_or(0.0);
            let run = (p.cpu / 50.0).clamp(0.0, 1.0);
            let mid = 4 + pier + i as i32 * span + (span - pier) / 2;
            let pool = base - 6;
            // Exactly as wide as its share, so two falls can be compared.
            let fall = if p.cpu >= 0.5 { (half - 3.0) * run } else { -1.0 };
            let tone = |v: f32| mix(ramp(&WATER, v), dim(p.color, 0.45 + v * 0.75), 0.1);
            for y in 9..pool {
                let h = fall + (noise(y as f32 * 0.3 - way * 14.0, i as f32) - 0.5) * 1.6 * run.sqrt();
                for dx in -(h.round() as i32)..=h.round() as i32 {
                    let flow = noise(dx as f32 * 0.9 + i as f32 * 8.0, y as f32 * 0.085 - way * 8.0);
                    if fall >= 0.0 && (flow > 0.16 || sparse(dx, y, 0.5)) {
                        c.dot(mid + dx, y, tone(flow * 1.05));
                    }
                }
            }
            for x in -(half as i32)..=half as i32 {
                let ring = (x.abs() as f32 * 0.9 - t * 7.0).sin() * run.sqrt() * 1.1;
                let top = pool as f32 + 1.0 + ring * (1.0 - x.abs() as f32 / (half + 3.0));
                for y in top as i32..base {
                    let flow = noise(x as f32 * 0.3 - t * 0.8, y as f32 * 0.6 + i as f32);
                    let foam =
                        (1.0 - (x.abs() as f32 - fall).max(0.0) / 5.0).max(0.0) * run.sqrt() * (1.0 - (y - pool) as f32 / 6.0);
                    c.dot(mid + x, y, tone(flow * 0.5 + foam * 0.8));
                }
            }
            for k in 0..(22.0 * run.sqrt()) as i32 {
                let life = (t * 1.5 + hash(k, i as i32 + 60)).fract();
                let x = (hash(k, 61) - 0.5) * (fall * 2.0 + 16.0 * life);
                let y = pool as f32 - life * (7.0 + hash(k, 62) * 9.0) + 13.0 * life * life;
                if x.abs() < half {
                    c.dot(mid + x as i32, y as i32, tone(1.0 - life * 0.4));
                }
            }
            let x = (mid / 2) as usize;
            let name: String = p.name.chars().take((span / 2 - 1) as usize).collect();
            c.middle(x, art, &name, p.color);
            c.middle(x, art + 1, &format!("{:.0}%", p.cpu), WHITE);
            c.middle(x, art + 2, &p.about.chars().take((span / 2 - 1) as usize).collect::<String>(), GREY);
        }
    }

    /// A thin box with its name and value in the border.
    fn frame(c: &mut Canvas, at: (usize, usize), size: (usize, usize), name: &str, value: &str) {
        let ((x, y), (w, h)) = (at, size);
        let line = dim(FAINT, 0.95);
        c.say(x, y, &format!("╭{}╮", "─".repeat(w - 2)), line);
        for k in 1..h - 1 {
            c.say(x, y + k, "│", line);
            c.say(x + w - 1, y + k, "│", line);
        }
        c.say(x, y + h - 1, &format!("╰{}╯", "─".repeat(w - 2)), line);
        c.say(x + 2, y, &format!(" {name} "), GREY);
        c.say((x + w).saturating_sub(value.chars().count() + 4), y, &format!(" {value} "), WHITE);
    }

    /// A filled curve over time. `color` gets the height, from 0 to 1.
    fn curve(c: &mut Canvas, at: (i32, i32), size: (i32, i32), value: impl Fn(usize) -> Option<f32>, color: impl Fn(f32) -> Rgb) {
        for x in 0..size.0 {
            let back = (size.0 - 1 - x) as usize;
            let Some(v) = value(back) else {
                if x % 2 == 0 {
                    c.dot(at.0 + x, at.1 + size.1 - 1, dim(FAINT, 0.8));
                }
                continue;
            };
            let high = (v / 100.0 * size.1 as f32).clamp(1.0, size.1 as f32);
            let old = 0.5 + 0.5 * x as f32 / size.0 as f32;
            for y in 0..high.round() as i32 {
                let u = y as f32 / size.1 as f32;
                // Solid at the top, and looser further down.
                if high - y as f32 <= 2.0 || sparse(x, y, 0.55 + 0.45 * y as f32 / high) {
                    c.dot(at.0 + x, at.1 + size.1 - 1 - y, dim(color(u), old));
                }
            }
        }
    }

    /// Boxes and curves, like btop, with only what matters.
    fn panels(&self, c: &mut Canvas, s: &Scene, parts: &[Part]) {
        let (w, rows) = (c.wide - 2, parts.len());
        let side = (w * 3 / 10).max(18);
        let low = (rows * 2 + 2).clamp(8, c.high / 2);
        let top = c.high - 3 - low;
        Self::frame(c, (1, 0), (w, top), "cpu", &format!("{:.0}%", s.cpu));
        let area = ((w as i32 - 4) * 2, (top as i32 - 2) * 4);
        let all = |ago: usize| self.past.len().checked_sub(ago + 1).map(|i| self.past[i].1);
        Self::curve(c, (6, 4), area, all, |u| ramp(&LOAD, u * 1.05));
        let left = w - side - 1;
        let agents: usize = parts.iter().map(|p| p.all).sum();
        Self::frame(c, (1, top), (left, low), "who uses it", &format!("{agents} agents"));
        let each = ((low - 2) / rows).max(1);
        for (i, p) in parts.iter().enumerate().take((low - 2) / each) {
            let y = top + 1 + i * each;
            c.say(3, y, &p.name, if p.busy > 0 { p.color } else { GREY });
            if each > 1 {
                c.say(3, y + 1, &p.about, FAINT);
            }
            let (x, room) = (20, left as i32 - 27);
            let high = each as i32 * 4 - 1;
            // Small shares must be seen, so this is taller than the big chart.
            let value = |ago: usize| self.before(p, ago).map(|v| (v / 100.0).sqrt() * 100.0);
            Self::curve(c, (x * 2, y as i32 * 4), (room * 2, high), value, |u| mix(dim(p.color, 0.7), p.color, u * 2.0));
            c.say(left - 5, y, &format!("{:>3.0}%", p.cpu), WHITE);
        }
        let (x, high) = (left + 2, low / 2);
        Self::frame(c, (x, top), (side, high), "memory", &format!("{:.0}%", s.memory));
        let memory = |ago: usize| self.past.len().checked_sub(ago + 1).map(|i| self.past[i].2);
        let inner = ((side as i32 - 4) * 2, (high as i32 - 2) * 4);
        Self::curve(c, (x as i32 * 2 + 4, top as i32 * 4 + 4), inner, memory, |u| {
            mix([140.0, 108.0, 232.0], [236.0, 150.0, 214.0], u * 1.3)
        });
        let y = top + high;
        Self::frame(c, (x, y), (side, low - high), "heat", crate::ui::heat(s.heat));
        for d in 0..inner.0 {
            let (u, tall) = (d as f32 / inner.0 as f32, (low - high - 2) as i32 * 4);
            let lit = u < (s.heat as f32 + 0.6) / 4.6;
            for k in (1..tall - 1).filter(|_| d % 4 < 3) {
                c.dot(x as i32 * 2 + 4 + d, y as i32 * 4 + 4 + k, if lit { ramp(&LOAD, 0.3 + u) } else { dim(FAINT, 0.7) });
            }
        }
    }

    /// All of the CPU over time, one layer for each app.
    fn layers(&self, c: &mut Canvas, parts: &[Part]) {
        let art = c.high - 4 - parts.len();
        let (wide, high) = ((c.wide as i32 - 4) * 2, art as i32 * 4 - 2);
        for line in 0..=4 {
            let y = 1 + line * (high - 1) / 4;
            (0..wide).filter(|x| x % 6 == 0).for_each(|x| c.dot(4 + x, y, dim(FAINT, 0.85)));
        }
        for x in 0..wide {
            let ago = (wide - 1 - x) as usize;
            let mut from = 0.0;
            // The quiet rest is at the bottom, and the apps stand on it.
            for p in parts.iter().rev() {
                let Some(v) = self.before(p, ago) else { continue };
                let up = v / 100.0 * high as f32;
                let (a, b) = (from as i32, ((from + up) as i32).min(high));
                for y in a..b {
                    let u = (y - a) as f32 / (b - a) as f32;
                    if b - y == 2 && b - a > 5 {
                        continue;
                    }
                    let light = if b - y == 1 { 1.1 } else { 0.4 + u * 0.45 };
                    c.dot(4 + x, high - y, dim(p.color, light * (0.6 + 0.4 * x as f32 / wide as f32)));
                }
                from += up;
            }
        }
        self.table(c, 2, art + 1, c.wide - 4, parts);
    }

    /// The outer ring is the CPU and who uses it, then memory, then heat.
    fn rings(&self, c: &mut Canvas, s: &Scene, parts: &[Part], t: f32) {
        let high = (c.high as i32 - 3) * 4;
        let r = (high as f32 / 2.0 - 1.0).min(c.wide as f32 * 0.42);
        let (cx, cy) = (r + 5.0, high as f32 / 2.0);
        let turn = std::f32::consts::TAU;
        for y in 0..high {
            for x in 0..(cx + r + 2.0) as i32 {
                let (dx, dy) = (x as f32 - cx, y as f32 - cy);
                let far = (dx * dx + dy * dy).sqrt() / r;
                let at = dx.atan2(-dy).rem_euclid(turn) / turn;
                let sweep = 1.0 - ((at - t * 0.22).rem_euclid(1.0) * 5.0).min(1.0);
                let shine = |color: Rgb, rim: f32| mix(dim(color, 0.74 + rim * 0.26), [255.0, 250.0, 240.0], sweep * 0.22);
                let empty = dim(FAINT, 0.8);
                let color = match far {
                    f if (0.74..1.0).contains(&f) => {
                        let mut from = 0.0;
                        let mut color = None;
                        for p in parts {
                            let to = from + p.cpu / 100.0;
                            // A thin gap between two apps.
                            if at >= from && at < to - 0.006 {
                                color = Some(shine(p.color, 1.0 - ((f - 0.87) / 0.13).abs()));
                            }
                            from = to;
                        }
                        match color {
                            Some(color) => color,
                            None if sparse(x, y, 0.3) => empty,
                            None => continue,
                        }
                    }
                    f if (0.58..0.67).contains(&f) => {
                        if at < s.memory / 100.0 {
                            shine([170.0, 132.0, 240.0], at)
                        } else if sparse(x, y, 0.3) {
                            empty
                        } else {
                            continue;
                        }
                    }
                    f if (0.44..0.51).contains(&f) => {
                        let heat = (s.heat as f32 + 0.6) / 4.6;
                        if at < heat {
                            ramp(&LOAD, 0.3 + at)
                        } else if sparse(x, y, 0.3) {
                            empty
                        } else {
                            continue;
                        }
                    }
                    _ => continue,
                };
                c.dot(x, y, color);
            }
        }
        let (mx, my) = ((cx / 2.0) as usize, (cy / 4.0) as usize);
        c.middle(mx, my.saturating_sub(1), &format!("{:.0}%", s.cpu), WHITE);
        c.middle(mx, my, "cpu", GREY);
        // To the right: each app with its last minute.
        let x = ((cx + r) / 2.0) as usize + 4;
        let rows = (c.high - 4) / parts.len();
        let first = (c.high - 3 - (rows * parts.len()).min(c.high - 3)) / 2;
        for (i, p) in parts.iter().enumerate() {
            let y = first + i * rows;
            c.say(x, y, &p.name, if p.all == 0 { GREY } else { p.color });
            c.say(c.wide - 6, y, &format!("{:>3.0}%", p.cpu), WHITE);
            if rows > 2 {
                c.say(x + p.name.chars().count() + 2, y, &p.about, FAINT);
            }
            if rows > 1 {
                let lines = (rows as i32 - 2).clamp(1, 4);
                let value = |ago: usize| self.before(p, ago).map(|v| (v * 1.6).min(100.0));
                let size = ((c.wide as i32 - 2 - x as i32) * 2, lines * 4 - 1);
                Self::curve(c, (x as i32 * 2, (y as i32 + 1) * 4 + 1), size, value, |u| mix(dim(p.color, 0.6), p.color, u * 2.0));
            }
        }
    }

    /// Every app is a mountain. The front line is now, and the past moves away.
    fn ridges(&self, c: &mut Canvas, parts: &[Part]) {
        let (wide, high) = ((c.wide as i32 - 4) * 2, (c.high as i32 - 7) * 4);
        let count = (high / 4).max(4);
        let gap = high as f32 * 0.55 / count as f32;
        let slot = wide as f32 / parts.len() as f32;
        // Lines glide back between two readings.
        let slide = self.clock / 4.0 + (self.past.len() % 4) as f32 / 4.0;
        for k in (-1..count).rev() {
            let back = k as f32 + slide;
            let near = 1.0 - (back / count as f32).clamp(0.0, 1.0);
            let base = high as f32 - 2.0 - back.max(0.0) * gap;
            let values: Vec<f32> = parts
                .iter()
                .map(|p| {
                    let at = (back * 4.0).max(0.0);
                    let read = |n: usize| self.before(p, n).unwrap_or(0.0);
                    let (a, b) = (read(at as usize), read(at as usize + 1));
                    a + (b - a) * at.fract()
                })
                .collect();
            let mut last: Option<i32> = None;
            for x in 0..wide {
                let fx = x as f32;
                let (mut up, mut color, mut sum) = (0.0, [0.0; 3], 0.001);
                for (i, p) in parts.iter().enumerate() {
                    let d = (fx - (i as f32 + 0.5) * slot) / (slot * 0.24);
                    let bell = (-d * d).exp();
                    let wild = 0.72 + 0.56 * noise(fx * 0.22 + i as f32 * 30.0, (self.past.len() / 4) as f32 - k as f32);
                    up += values[i] / 60.0 * high as f32 * 0.5 * bell * wild;
                    color = [0, 1, 2].map(|n| color[n] + p.color[n] * (bell + 0.002));
                    sum += bell + 0.002;
                }
                up += noise(fx * 0.3, k as f32 * 7.0) * 0.9;
                let y = (base - up) as i32;
                // Nearer mountains hide those behind them.
                (y + 1..high).for_each(|y| c.clear(4 + x, y));
                let bright = (0.22 + 0.78 * near * near) * (0.5 + (up / 14.0).min(0.6));
                let color = mix([62.0, 61.0, 66.0], color.map(|v| v / sum), bright);
                let from = last.unwrap_or(y);
                for y in from.min(y)..=from.max(y) {
                    c.dot(4 + x, y, color);
                }
                last = Some(y);
            }
        }
        for (i, p) in parts.iter().enumerate() {
            let x = 2 + ((i as f32 + 0.5) * slot / 2.0) as usize;
            let y = high as usize / 4;
            let fit = |t: &str| t.chars().take((slot / 2.0) as usize - 1).collect::<String>();
            c.middle(x, y + 1, &fit(&p.name), p.color);
            c.middle(x, y + 2, &format!("{:.0}%", p.cpu), WHITE);
            c.middle(x, y + 3, &fit(&p.about), GREY);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_look_fits_every_window() {
        let app = |n: usize| Agents { name: format!("An app with a long name é {n}"), all: n * 3, busy: n, cpu: 20.0 };
        for look in Look::ALL {
            for many in 0..8 {
                let apps = (0..many).map(app).collect();
                let s = Scene { apps, cpu: 100.0, memory: 90.0, heat: 4, says: "says".into(), hint: "q".into() };
                let mut stage = Stage::new(look);
                for size in [(1, 1), (10, 30), (18, 40), (24, 80), (60, 200)] {
                    for frame in 0..20 {
                        let lines = stage.draw(&s, frame as f32 * 0.3, 0.3, size);
                        assert!(lines.len() <= size.0, "{look:?} {size:?}");
                    }
                }
            }
        }
    }
    #[test]
    fn the_parts_add_up_to_the_whole_mac() {
        let app = |cpu| Agents { name: "Codex".into(), all: 1, busy: 1, cpu };
        let s =
            Scene { apps: vec![app(20.0), app(5.0)], cpu: 60.0, memory: 1.0, heat: 0, says: String::new(), hint: String::new() };
        assert_eq!(Stage::parts(&s).iter().map(|p| p.cpu).sum::<f32>(), 60.0);
    }
}
