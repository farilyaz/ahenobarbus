//! `aheno volcano`: every agent that works is a stream of lava, and heat makes
//! the mountain erupt. All of it is text: Braille letters, two by four dots each.
use std::env;

type Rgb = [f32; 3];

/// Dark terminals get a night, light ones a print on paper.
const CREAM: Rgb = [241.0, 233.0, 223.0];
const DIM: Rgb = [142.0, 136.0, 142.0];
const FAINT: Rgb = [84.0, 80.0, 88.0];
const FIRE: &[Rgb] = &[
    [96.0, 16.0, 24.0],
    [186.0, 34.0, 34.0],
    [236.0, 74.0, 54.0],
    [255.0, 138.0, 116.0],
    [255.0, 214.0, 204.0],
    [255.0, 244.0, 240.0],
];
const INK: Rgb = [30.0, 34.0, 48.0];
const RED: Rgb = [200.0, 48.0, 36.0];
const INDIGO: Rgb = [44.0, 74.0, 122.0];

/// Where each stream runs, from left to right, and how strong it gets.
struct Stream {
    color: Rgb,
    lean: f32,
    most: f32,
}
const fn stream(color: Rgb, lean: f32, most: f32) -> Stream {
    Stream { color, lean, most }
}
const STREAMS: [Stream; 8] = [
    stream([240.0, 122.0, 82.0], -0.95, 0.95),
    stream([62.0, 206.0, 146.0], 0.12, 0.8),
    stream([255.0, 84.0, 72.0], 0.9, 0.9),
    stream([78.0, 146.0, 255.0], -0.42, 0.62),
    stream([244.0, 128.0, 176.0], 0.5, 0.74),
    stream([226.0, 214.0, 214.0], -0.1, 0.5),
    stream([176.0, 140.0, 250.0], -0.7, 0.6),
    stream([110.0, 210.0, 226.0], 0.7, 0.55),
];

/// What the picture needs to know.
pub struct Scene {
    /// Agents that work right now, and all of them.
    pub busy: usize,
    pub agents: usize,
    /// Percent of the whole Mac.
    pub cpu: f32,
    /// 0 is cool, 4 the most.
    pub heat: u64,
    /// Top right.
    pub says: String,
}

fn unit(x: f32) -> f32 {
    x.clamp(0.0, 1.0)
}
fn mix(a: Rgb, b: Rgb, t: f32) -> Rgb {
    let t = unit(t);
    [0, 1, 2].map(|i| a[i] + (b[i] - a[i]) * t)
}
fn dim(c: Rgb, by: f32) -> Rgb {
    c.map(|v| v * by)
}
/// A colour between evenly spaced stops, `t` from 0 to 1.
fn ramp(stops: &[Rgb], t: f32) -> Rgb {
    let at = unit(t) * (stops.len() - 1) as f32;
    let i = (at as usize).min(stops.len() - 2);
    mix(stops[i], stops[i + 1], at - i as f32)
}
/// The same numbers give the same answer, from 0 to 1.
fn hash(x: i32, y: i32) -> f32 {
    let n = x.wrapping_mul(374_761_393).wrapping_add(y.wrapping_mul(668_265_263)) as u32;
    let n = (n ^ (n >> 13)).wrapping_mul(1_274_126_177);
    (n ^ (n >> 16)) as f32 / u32::MAX as f32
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
fn order(x: i32, y: i32) -> f32 {
    const ORDER: [u8; 16] = [0, 8, 2, 10, 12, 4, 14, 6, 3, 11, 1, 9, 15, 7, 13, 5];
    (ORDER[((y & 3) * 4 + (x & 3)) as usize] as f32 + 0.5) / 16.0
}

/// How many colours the terminal knows.
#[derive(Clone, Copy, PartialEq)]
enum Colors {
    None,
    Few,
    All,
}

impl Colors {
    fn code(self, c: Rgb) -> String {
        match self {
            Colors::None => String::new(),
            // Small steps nobody sees would only make more text.
            Colors::All => {
                let [r, g, b] = c.map(|v| ((v / 6.0).round() * 6.0) as u8);
                format!("\x1b[38;2;{r};{g};{b}m")
            }
            Colors::Few => {
                let step = |v: f32| if v < 48.0 { 0 } else { (((v - 35.0) / 40.0) as i32).min(5) };
                let light = |n: i32| if n == 0 { 0.0 } else { (55 + n * 40) as f32 };
                let far = |d: Rgb| (0..3).map(|i| (c[i] - d[i]).powi(2)).sum::<f32>();
                let s = c.map(step);
                let grey = (((c[0] + c[1] + c[2]) / 3.0 - 8.0) / 10.0).round().clamp(0.0, 23.0) as i32;
                let cube = 16 + 36 * s[0] + 6 * s[1] + s[2];
                let n = if far([(8 + grey * 10) as f32; 3]) < far(s.map(light)) { 232 + grey } else { cube };
                format!("\x1b[38;5;{n}m")
            }
        }
    }
}

/// A dot. One letter has one colour, so its bright dots decide, and lava always does.
#[derive(Clone, Copy)]
struct Dot {
    color: Rgb,
    first: bool,
}

struct Canvas {
    w: i32,
    h: i32,
    dots: Vec<Option<Dot>>,
}

impl Canvas {
    fn new(columns: usize, rows: usize) -> Self {
        Self { w: columns as i32 * 2, h: rows as i32 * 4, dots: vec![None; columns * rows * 8] }
    }
    fn set(&mut self, x: i32, y: i32, dot: Option<Dot>) {
        if (0..self.w).contains(&x) && (0..self.h).contains(&y) {
            self.dots[(y * self.w + x) as usize] = dot;
        }
    }
    fn dot(&mut self, x: i32, y: i32, color: Rgb) {
        self.set(x, y, Some(Dot { color, first: false }));
    }
    fn clear(&mut self, x: i32, y: i32) {
        self.set(x, y, None);
    }
    /// The letter with these dots, and its colour.
    fn letter(&self, column: usize, row: usize) -> Option<(char, Rgb)> {
        const BITS: [u32; 8] = [0x01, 0x08, 0x02, 0x10, 0x04, 0x20, 0x40, 0x80];
        let all = BITS.iter().enumerate().filter_map(|(i, bit)| {
            let at = (row * 4 + i / 2) * self.w as usize + column * 2 + i % 2;
            self.dots[at].map(|d| (d, *bit, d.color[0] * 0.3 + d.color[1] * 0.59 + d.color[2] * 0.11))
        });
        let (mut bits, mut first, mut top) = (0, false, 0f32);
        for (d, bit, light) in all.clone() {
            bits |= bit;
            first |= d.first;
            top = top.max(light);
        }
        let (mut sum, mut n) = ([0.0; 3], 0.0);
        for (d, _, light) in all {
            if if first { d.first } else { light >= top * 0.62 } {
                sum = [0, 1, 2].map(|i| sum[i] + d.color[i]);
                n += 1.0;
            }
        }
        (bits > 0).then(|| (char::from_u32(0x2800 + bits).unwrap_or(' '), sum.map(|v| v / n)))
    }
}

/// Where everything is, in dots. The mountain keeps its shape, and a wide window shows more sea.
#[derive(Clone, Copy)]
struct Land {
    w: f32,
    h: f32,
    /// 1 when the mountain is as big as in a window of 96 by 36.
    k: f32,
    /// As wide as the mountain and what belongs to it.
    span: f32,
    sea: f32,
    peak: f32,
    crater: f32,
    tall: f32,
}

impl Land {
    fn new(w: i32, h: i32) -> Self {
        let (w, h) = (w as f32, h as f32);
        let k = (w / 192.0).min(h / 120.0).max(0.2);
        let (sea, crater) = ((h * 0.81).round(), h * 0.38);
        Self { w, h, k, span: k * 192.0, sea, peak: w * 0.5, crater, tall: sea - crater }
    }
    fn ridge(&self, x: f32) -> f32 {
        let (k, d) = (self.k, (x - self.peak).abs());
        let rough = (noise((x - self.peak) / k * 0.15 + 90.0, 7.0) - 0.5) * 3.6 * k * (d / (22.0 * k)).min(1.0);
        let side = self.sea + 2.0 - (self.tall + 2.0) * (-(d - 6.0 * k).max(0.0) / (self.span * 0.142)).exp();
        (side + rough).max(self.crater) + if d < 5.0 * k { 1.6 * k } else { 0.0 }
    }
    /// The shore far away.
    fn shore(&self, x: f32) -> f32 {
        let x = (x - self.peak) / self.k + 96.0;
        self.sea - self.k * (3.0 + 11.0 * noise(x * 0.03 + 2.0, 1.0) + 2.0 * noise(x * 0.16, 5.0))
    }
}

/// Nothing, or a dot and how much the fire lights it.
type Cover = Option<(Rgb, f32)>;

/// The mountain and the shore never move, so they are only worked out once.
struct Still {
    land: Land,
    /// What covers the sky.
    dots: Vec<(i32, i32, Cover)>,
}

impl Still {
    fn new(w: i32, h: i32, day: bool) -> Self {
        let land = Land::new(w, h);
        let Land { k, span, sea, peak, crater, tall, .. } = land;
        let mut dots = vec![];
        for x in 0..w {
            let (fx, far) = (x as f32, land.shore(x as f32));
            for y in (far.round() as i32).max(0)..sea as i32 {
                let u = (y as f32 - far) / (11.0 * k);
                let (amount, color) = match day {
                    true => (0.62 - u * 0.47, [120.0, 146.0, 172.0]),
                    false => (0.86, mix([50.0, 60.0, 100.0], [28.0, 32.0, 56.0], u)),
                };
                dots.push((x, y, (amount > order(x, y)).then_some((color, 0.0))));
            }
            let (top, side) = (land.ridge(fx), fx - peak);
            for y in (top.round() as i32).max(0)..sea as i32 {
                let fy = y as f32;
                let down = (fy - crater) / tall;
                let fan = side / (5.0 * k + down * span * 0.2);
                let grain = noise((fx - peak) / k * 0.23 + 60.0, fy / k * 0.2);
                let dot = if day {
                    let fold = noise(fan * 6.5 + 40.0, down * 1.6) * 0.75 + grain * 0.25;
                    let snow = down < 0.24 + 0.13 * noise(fan * 9.0, 4.0);
                    let edge = fy - top < 1.1 * k;
                    let shade = match snow {
                        true if fold > 0.66 => 0.8,
                        true => 0.04,
                        false => unit(0.6 + 0.28 * (fan * 1.5).tanh() + (fold - 0.5) * 1.5),
                    };
                    let color = if edge { INK } else { mix([52.0, 66.0, 96.0], INK, down) };
                    (edge || shade > order(x, y)).then_some((color, 0.0))
                } else {
                    let fold = noise(fan * 5.5 + 40.0, down * 2.2) * 0.66 + grain * 0.34;
                    let rim = if fy - top < 1.2 * k && side.abs() < 9.0 * k { 0.38 } else { 0.0 };
                    let light = 0.6 - 0.24 * (fan * 1.6).tanh() + (fold - 0.5) * 1.25 - down * 0.26;
                    let rock = ramp(&[[34.0, 30.0, 50.0], [84.0, 74.0, 106.0], [178.0, 160.0, 180.0]], light + rim);
                    let near = unit(1.0 - side.abs() / (span * 0.17)) * unit(1.0 - down * 1.35);
                    (0.5 + light * 0.62 + rim > order(x, y)).then_some((rock, near))
                };
                dots.push((x, y, dot));
            }
        }
        Self { land, dots }
    }
}

pub struct Volcano {
    colors: Colors,
    /// The terminal has a light background.
    day: bool,
    still: Option<Still>,
    size: (usize, usize),
    /// How far each stream has come, from 0 to 1.
    runs: [f32; STREAMS.len()],
    glow: f32,
    /// The lines on the screen now.
    shown: Vec<String>,
}

impl Volcano {
    pub fn new(color: bool, day: bool) -> Self {
        let full = env::var("COLORTERM").is_ok_and(|c| c.contains("truecolor") || c.contains("24bit"));
        let colors = match (color, full) {
            (false, _) => Colors::None,
            (_, true) => Colors::All,
            _ => Colors::Few,
        };
        Self { colors, day, still: None, size: (0, 0), runs: [0.0; STREAMS.len()], glow: 0.07, shown: vec![] }
    }

    /// Draw everything again, as the screen was used for something else.
    pub fn forget(&mut self) {
        self.shown.clear();
    }

    /// What to write to show this moment: only the lines that changed. `size` is lines and columns.
    pub fn draw(&mut self, s: &Scene, time: f32, passed: f32, size: (usize, usize)) -> String {
        self.flow(s, passed);
        let mut out = String::new();
        if size != self.size {
            (self.size, self.still) = (size, None);
            self.shown.clear();
            out += "\x1b[0m\x1b[2J";
        }
        let lines = self.lines(s, time);
        for (n, line) in lines.iter().enumerate() {
            if self.shown.get(n) != Some(line) {
                out += &format!("\x1b[{};1H{line}\x1b[0m\x1b[K", n + 1);
            }
        }
        self.shown = lines;
        out
    }

    /// Lava runs down and dries up slowly, and so does the fire.
    fn flow(&mut self, s: &Scene, passed: f32) {
        let busy = s.busy.min(STREAMS.len());
        for (n, run) in self.runs.iter_mut().enumerate() {
            let want = if n < busy { 1.0 } else { 0.0 };
            *run += (want - *run) * (1.0 - (-passed / 1.1).exp());
        }
        let work = match busy {
            0 => 0.0,
            n => 0.62 * (n as f32 / 6.0).min(1.0) + 0.31 * unit(s.cpu / 100.0),
        };
        let heat = [0.0, 0.5, 0.8, 1.0, 1.0][s.heat.min(4) as usize];
        let want = (0.07 + work).max(heat);
        self.glow += (want - self.glow) * (1.0 - (-passed / 1.4).exp());
    }

    fn lines(&mut self, s: &Scene, time: f32) -> Vec<String> {
        let (rows, columns) = self.size;
        let mut c = Canvas::new(columns, rows);
        let still = self.still.take().unwrap_or_else(|| Still::new(c.w, c.h, self.day));
        self.paint(&mut c, &still, time + 3.0);
        self.still = Some(still);

        let words = self.words(s, columns);
        (0..rows)
            .map(|row| {
                let (mut line, mut last) = (String::new(), String::new());
                for column in 0..columns {
                    let word = words.get(column).copied().flatten().filter(|_| row == 1);
                    let Some((letter, color)) = word.or_else(|| c.letter(column, row)) else {
                        line.push(' ');
                        continue;
                    };
                    let code = self.colors.code(color);
                    if code != last {
                        line += &code;
                        last = code;
                    }
                    line.push(letter);
                }
                line.truncate(line.trim_end().len());
                line
            })
            .collect()
    }

    /// The second line: a square for every agent, lit while it works.
    fn words(&self, s: &Scene, columns: usize) -> Vec<Option<(char, Rgb)>> {
        let (bright, soft, faint) = if self.day { (INK, [96.0; 3], [170.0; 3]) } else { (CREAM, DIM, FAINT) };
        let mut out = vec![None; columns];
        let mut say = |at: usize, text: &str, color: Rgb| {
            for (n, letter) in text.chars().enumerate().filter(|(n, _)| at + n < columns) {
                out[at + n] = Some((letter, color));
            }
        };
        let squares = s.agents.min(STREAMS.len());
        for (n, stream) in STREAMS.iter().enumerate().take(squares) {
            say(3 + n * 2, "■ ", if n < s.busy { stream.color } else { faint });
        }
        let text = match (s.busy, s.agents) {
            (0, 0) => "asleep".into(),
            (0, 1) => "asleep, 1 agent idle".into(),
            (0, n) => format!("asleep, {n} agents idle"),
            (1, _) => "1 agent".into(),
            (n, _) => format!("{n} agents"),
        };
        let at = 3 + squares * 2;
        say(at, &format!("{text} "), if s.busy > 0 { bright } else { soft });
        // Only if there is room for both.
        let (end, wide) = (at + text.chars().count() + 3, s.says.chars().count() + 3);
        if end + wide <= columns {
            say(columns - wide, &s.says, soft);
        }
        out
    }

    fn paint(&self, c: &mut Canvas, still: &Still, t: f32) {
        let (land, glow) = (still.land, self.glow);
        if self.day {
            Self::dawn(c, land);
        } else {
            Self::stars(c, land, t);
        }
        self.smoke(c, land, t);
        for (x, y, dot) in &still.dots {
            match dot {
                Some((color, near)) => c.dot(*x, *y, mix(*color, [228.0, 62.0, 44.0], near * glow * 0.85)),
                None => c.clear(*x, *y),
            }
        }
        self.lava(c, land, t);
        self.sparks(c, land, t);
        self.sea(c, land, t);
        self.boat(c, land, t);
    }

    fn stars(c: &mut Canvas, land: Land, t: f32) {
        let Land { w, sea, k, peak, span, h, .. } = land;
        for i in 0..(w * sea / 70.0 / k.max(1.0)) as i32 {
            if hash(i, 3) < 0.72 {
                let light = 0.22 + 0.75 * noise(t * 0.9 + i as f32 * 5.0, 0.5) * hash(i, 4);
                let color = mix([150.0, 164.0, 220.0], [236.0, 206.0, 206.0], hash(i, 5));
                c.dot((hash(i, 1) * w) as i32, (hash(i, 2) * sea) as i32, dim(color, light));
            }
        }
        let (mx, my, r) = (peak - span * 0.35, h * 0.21, 9.5 * k);
        disc(r, |x, y, u, v| {
            let spot = if noise(u * 2.4 + 4.0, v * 2.4 + 9.0) > 0.6 { 0.76 } else { 1.0 };
            let light = unit(0.97 - u * 0.42 + v * 0.1) * spot;
            c.dot(mx as i32 + x, my as i32 + y, dim([240.0, 236.0, 232.0], light));
        });
    }

    /// For light terminals: a red sun and a band of blue, as on a woodblock print.
    fn dawn(c: &mut Canvas, land: Land) {
        for y in 0..(land.h * 0.16) as i32 {
            let u = y as f32 / (land.h * 0.15);
            (0..c.w).filter(|x| 0.95 - u > order(*x, y)).for_each(|x| c.dot(x, y, mix(INDIGO, [120.0, 150.0, 186.0], u)));
        }
        let (sx, sy) = ((land.peak - land.span * 0.27) as i32, (land.h * 0.32) as i32);
        disc(16.0 * land.k, |x, y, _, _| c.dot(sx + x, sy + y, RED));
    }

    fn smoke(&self, c: &mut Canvas, land: Land, t: f32) {
        let Land { k, span, peak, crater, .. } = land;
        let glow = self.glow;
        for y in 0..(crater + 2.0 * k) as i32 {
            let u = y as f32 / crater;
            let middle = peak + u * u * span * 0.27 + (noise(u * 2.5 - t * 0.4, 3.0) - 0.5) * 12.0 * k * u;
            let half = (4.0 + glow * 3.0) * k + u * span * (0.1 + glow * 0.09);
            let at = (crater + 1.0) as i32 - y;
            for x in ((middle - half) as i32).max(0)..((middle + half * 1.35) as i32).min(c.w) {
                let (fx, fy, side) = ((x as f32 - peak) / k + 96.0, y as f32 / k, x as f32 - middle);
                let edge = 1.0 - (side / half / if side > 0.0 { 1.35 } else { 1.0 }).powi(2);
                let puff = 0.55 * noise(fx * 0.075 - t * 0.3, fy * 0.11 - t * 0.8)
                    + 0.3 * noise(fx * 0.17 - t * 0.4, fy * 0.24 - t * 1.3)
                    + 0.15 * noise(fx * 0.4 - t * 0.5, fy * 0.5 - t * 1.7);
                let thick = (puff * 2.5 - 0.62) * edge.max(0.0).sqrt() * (0.62 + glow * 0.6);
                if self.day {
                    if thick > 0.1 {
                        let line = (thick - 0.24).abs() < 0.11 || puff % 0.16 < 0.035;
                        let hot = u < 0.34 * glow && puff > 0.42;
                        match line {
                            true => c.dot(x, at, if hot { RED } else { INK }),
                            false if u < 0.3 * glow && order(x, at) < 0.45 => c.dot(x, at, [220.0, 110.0, 92.0]),
                            false => c.clear(x, at),
                        }
                    }
                } else if thick > order(x, at) {
                    let lit = unit(1.15 - u * (2.1 - glow * 0.9)) * glow;
                    let grey = mix([66.0, 64.0, 84.0], [196.0, 188.0, 198.0], puff * 2.0 - 0.5);
                    c.dot(x, at, mix(grey, ramp(FIRE, 0.22 + puff * 0.72), lit * 1.3));
                }
            }
        }
    }

    fn lava(&self, c: &mut Canvas, land: Land, t: f32) {
        let Land { k, span, peak, crater, tall, .. } = land;
        for (n, (stream, run)) in STREAMS.iter().zip(self.runs).enumerate().filter(|(_, (_, run))| *run > 0.02) {
            let run = run * stream.most;
            let long = unit(0.1 + 1.02 * run) * tall;
            for y in 0..long.min(tall - 1.0 - 2.0 * k).max(0.0) as i32 {
                let fy = y as f32;
                let u = fy / tall;
                let wind = (noise(u * 4.5, n as f32 * 9.0 + 2.0) - 0.5) * 13.0 * k * unit(u * 3.0);
                let x = peak + stream.lean * (3.0 * k + u * span * 0.05 + u * u * span * 0.19) + wind;
                let half = (0.35 + 1.5 * run) * (0.7 + u * 0.8) * unit((long - fy) / 5.0) * k;
                let reach = half.round() as i32;
                for dx in -reach..=reach {
                    let flow = noise(n as f32 * 5.0 + dx as f32 * 0.5 / k, fy / k * 0.34 - t * (1.6 + run * 2.2));
                    let color = if self.day {
                        if flow > 0.3 {
                            RED
                        } else {
                            [232.0, 128.0, 108.0]
                        }
                    } else {
                        let core = 1.0 - dx.abs() as f32 / (half + 1.0) * 0.4;
                        let hot = mix(stream.color, [255.0, 246.0, 242.0], 0.55);
                        dim(mix(dim(stream.color, 0.74), hot, flow * 1.5 - 0.4), core)
                    };
                    let at = (x + dx as f32).round() as i32;
                    c.set(at, (crater + 2.0 * k) as i32 + y, Some(Dot { color, first: true }));
                }
            }
        }
    }

    fn sparks(&self, c: &mut Canvas, land: Land, t: f32) {
        let Land { k, peak, crater, sea, .. } = land;
        let force = 0.45 + self.glow * 0.62;
        for i in 0..(self.glow * self.glow * 150.0) as i32 {
            let life = (t * (0.42 + hash(i, 44) * 0.3) + hash(i, 40)) % 1.0;
            let (vx, vy) = ((hash(i, 41) - 0.5) * 92.0 * force * k, (38.0 + hash(i, 42) * 46.0) * force * k);
            for (tail, light) in [1.0, 0.66, 0.4].into_iter().enumerate() {
                let l = life - tail as f32 * 0.014;
                let (x, y) = (peak + vx * l, crater - vy * l + 80.0 * k * force * l * l);
                if l >= 0.0 && y < sea {
                    let color = if self.day { RED } else { dim(ramp(FIRE, 1.05 - l * 0.85), light) };
                    c.dot(x.round() as i32, y.round() as i32, color);
                }
            }
        }
    }

    fn sea(&self, c: &mut Canvas, land: Land, t: f32) {
        let Land { k, span, peak, sea, h, .. } = land;
        let (glow, moon) = (self.glow, peak - span * 0.35);
        for y in sea as i32..c.h {
            let (fy, u) = (y as f32, (y as f32 - sea) / (h - sea));
            for x in 0..c.w {
                let (fx, across) = (x as f32, (x as f32 - peak) / k + 96.0);
                let mirror = |width: f32| unit(1.0 - (fx - peak).abs() / (span * width)) * glow;
                c.clear(x, y);
                if self.day {
                    let bend =
                        (across * (0.12 - u * 0.04) + t * 0.9).sin() * 1.5 + noise(across * 0.05, fy / k * 0.3 - t * 0.2) * 4.0;
                    let wave = ((fy - sea) / k * (1.5 - u * 0.7) + bend).sin();
                    if wave > 0.25 - u * 0.1 {
                        let red = mirror(0.06 + u * 0.12) * noise(across * 0.3 + t, fy * 0.9) > 0.22;
                        c.dot(x, y, if red { RED } else { mix(INDIGO, [112.0, 146.0, 184.0], u * 0.9) });
                    }
                    continue;
                }
                let wave = noise(across * (0.15 - u * 0.07) + t * 0.5, fy / k * 0.9 - t * 0.3);
                if 1.0 - u * 0.3 + (wave - 0.5) * 1.25 > order(x, y) {
                    let water = ramp(&[[14.0, 26.0, 62.0], [34.0, 70.0, 132.0], [106.0, 158.0, 212.0]], wave * 1.35 - 0.22);
                    let shine = unit(1.0 - (fx - moon).abs() / ((5.0 + u * 9.0) * k)) * unit(wave * 2.4 - 0.6);
                    let fire = mirror(0.07 + 0.05 * glow + u * 0.13) * unit(wave * 2.4 - 0.2);
                    c.dot(x, y, mix(mix(water, [240.0, 236.0, 230.0], shine), ramp(FIRE, 0.25 + wave * 0.6), fire));
                }
            }
        }
    }

    /// Sails by, and does not mind.
    fn boat(&self, c: &mut Canvas, land: Land, t: f32) {
        let k = (land.k.round() as i32).max(1);
        let way = land.w + 40.0 * land.k;
        let bx = ((land.peak + land.span * 0.26 + t * 0.5 * land.k) % way) as i32;
        let by = (land.sea + (land.h - land.sea) * 0.52 + (t * 1.3).sin() * 0.5 * k as f32).round() as i32;
        let (sail, hull) = if self.day { (INK, INK) } else { ([236.0, 222.0, 212.0], [104.0, 70.0, 64.0]) };
        let slope = |high: i32, j: i32| ((high - j) as f32 * 0.62) as i32;
        for j in -1..13 * k {
            (-k..=slope(12 * k, j) + k).for_each(|i| c.clear(bx + i, by - k - j));
        }
        for j in -k..3 * k {
            (-4 * k..9 * k).for_each(|i| c.clear(bx + i, by + j));
        }
        for j in 0..11 * k {
            (0..=slope(11 * k, j)).for_each(|i| c.dot(bx + i, by - 2 * k - j, sail));
        }
        for j in 0..2 * k {
            (-3 * k + j..8 * k - j).for_each(|i| c.dot(bx + i, by + j, hull));
        }
    }
}

/// Every dot of a disc, also as parts of its radius.
fn disc(r: f32, mut dot: impl FnMut(i32, i32, f32, f32)) {
    let most = r.ceil() as i32;
    for y in -most..=most {
        for x in -most..=most {
            // A little less than the radius, or single dots stick out at the sides.
            if ((x * x + y * y) as f32) <= r * r - r * 0.55 {
                dot(x, y, x as f32 / r, y as f32 / r);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scene(busy: usize, heat: u64) -> Scene {
        Scene { busy, agents: busy + 1, cpu: 50.0, heat, says: "50% cpu".into() }
    }
    fn plain(day: bool) -> Volcano {
        Volcano { colors: Colors::None, day, still: None, size: (0, 0), runs: [0.0; 8], glow: 0.07, shown: vec![] }
    }

    #[test]
    fn it_fits_every_window() {
        for day in [false, true] {
            for size in [(1, 1), (2, 7), (5, 20), (24, 80), (12, 300), (70, 30)] {
                let mut v = plain(day);
                v.draw(&scene(3, 1), 1.0, 9.0, size);
                assert_eq!(v.shown.len(), size.0);
                assert!(v.shown.iter().all(|l| l.chars().count() <= size.1), "{size:?}");
            }
        }
    }
    #[test]
    fn more_agents_make_a_bigger_eruption() {
        let mut v = plain(false);
        let mut glow = |s: &Scene| {
            v.flow(s, 60.0);
            (v.glow, v.runs.iter().filter(|r| **r > 0.5).count())
        };
        let (calm, one, six) = (glow(&scene(0, 0)), glow(&scene(1, 0)), glow(&scene(6, 0)));
        assert!(calm.0 < one.0 && one.0 < six.0);
        assert_eq!((calm.1, one.1, six.1), (0, 1, 6));
        // It can be hot without any agent, and goes back to sleep.
        assert!(glow(&scene(0, 3)).0 > six.0);
        assert!(glow(&scene(0, 0)).0 < one.0);
    }
    #[test]
    fn only_changed_lines_are_written() {
        let mut v = plain(false);
        assert!(v.draw(&scene(2, 0), 1.0, 1.0, (24, 80)).contains("2 agents"));
        assert!(v.draw(&scene(2, 0), 1.0, 0.0, (24, 80)).is_empty());
        v.forget();
        assert!(!v.draw(&scene(2, 0), 1.0, 0.0, (24, 80)).is_empty());
    }
}
