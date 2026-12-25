//! The interface's drawing: small translucent cards (what plays, the bar of
//! controls, the panel of all of them, a note), each a premultiplied RGBA8
//! bitmap the GPU lays over the picture; src/controls.rs says what is on them. The text is Lato (SIL OFL 1.1), baked by tools/ui_font.py at the
//! sizes it is drawn at; the boxes and icons are drawn here, antialiased.

use std::sync::OnceLock;

type Rgba = [f32; 4];
const fn rgb(r: u8, g: u8, b: u8, a: f32) -> Rgba {
    [r as f32 / 255.0, g as f32 / 255.0, b as f32 / 255.0, a]
}
const PANEL: Rgba = rgb(13, 15, 22, 0.74);
/// under small controls: darker, so that they read over a bright flame
const PANEL_DARK: Rgba = rgb(13, 15, 22, 0.84);
const EDGE: Rgba = rgb(255, 255, 255, 0.10);
pub const BRIGHT: Rgba = rgb(244, 246, 252, 1.0);
pub const SOFT: Rgba = rgb(186, 193, 208, 1.0);
pub const FAINT: Rgba = rgb(160, 168, 185, 1.0);
pub const RED: Rgba = rgb(255, 92, 84, 1.0);
const LIT: Rgba = rgb(255, 205, 130, 1.0);

// ---- the font ----

struct Face {
    px: u32,
    bold: bool,
    /// advance (1/64 px), left, top above the baseline, width, height, offset
    glyphs: [(u16, i8, i8, u8, u8, u32); 96],
}

struct Font {
    faces: Vec<Face>,
    bits: &'static [u8],
}

fn font() -> &'static Font {
    static FONT: OnceLock<Font> = OnceLock::new();
    FONT.get_or_init(|| {
        let d: &'static [u8] = include_bytes!("../assets/ui-font.bin");
        let n = d[0] as usize;
        let faces = (0..n)
            .map(|f| {
                let o = 1 + f * (2 + 96 * 10);
                let glyphs = std::array::from_fn(|i| {
                    let g = &d[o + 2 + i * 10..][..10];
                    let at = u32::from_le_bytes([g[6], g[7], g[8], g[9]]);
                    (u16::from_le_bytes([g[0], g[1]]), g[2] as i8, g[3] as i8, g[4], g[5], at)
                });
                Face { px: d[o] as u32, bold: d[o + 1] != 0, glyphs }
            })
            .collect();
        Font { faces, bits: &d[1 + n * (2 + 96 * 10)..] }
    })
}

/// A size and weight of the font.
#[derive(Clone, Copy)]
pub struct Type(&'static Face);

impl Type {
    /// The baked size nearest to `px`.
    pub fn new(px: f32, bold: bool) -> Type {
        let near = |f: &&Face| ((f.px as f32 - px).abs() * 100.0) as u32;
        Type(font().faces.iter().filter(|f| f.bold == bold).min_by_key(near).unwrap())
    }

    /// The characters of `s` as glyphs (a middle dot is the 96th; what the
    /// font lacks shows as a question mark).
    fn glyphs(s: &str) -> impl Iterator<Item = usize> + '_ {
        s.chars().map(|c| match c {
            ' '..='~' => c as usize - 32,
            '\u{b7}' => 95,
            _ => '?' as usize - 32,
        })
    }

    pub fn width(&self, s: &str) -> f32 {
        Type::glyphs(s).map(|g| self.0.glyphs[g].0 as f32 / 64.0).sum()
    }

    /// `s` cut to `max` pixels, with dots where it was.
    fn cut(&self, s: &str, max: f32) -> String {
        if self.width(s) <= max {
            return s.into();
        }
        let mut t: String = s.into();
        while !t.is_empty() && self.width(&t) + self.width("...") > max {
            t.pop();
        }
        t.trim_end().to_string() + "..."
    }
}

// ---- drawing ----

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Icon {
    Previous,
    Next,
    Play,
    Pause,
    Record,
    Stop,
    Up,
    Down,
    Music,
    Another,
    Speaker,
    Muted,
    Camera,
    Full,
    Leave,
    Sliders,
    Check,
}

/// How far (`x`, `y`) is from the line between two points.
fn from_line(x: f32, y: f32, [ax, ay, bx, by]: [f32; 4]) -> f32 {
    let (dx, dy) = (bx - ax, by - ay);
    let t = (((x - ax) * dx + (y - ay) * dy) / (dx * dx + dy * dy)).clamp(0.0, 1.0);
    (x - ax - t * dx).hypot(y - ay - t * dy)
}

/// Whether (`x`, `y`) is inside the outline.
fn within(x: f32, y: f32, p: &[(f32, f32)]) -> bool {
    let mut inside = false;
    for i in 0..p.len() {
        let ((ax, ay), (bx, by)) = (p[i], p[(i + 1) % p.len()]);
        if (ay > y) != (by > y) && x < ax + (y - ay) / (by - ay) * (bx - ax) {
            inside = !inside;
        }
    }
    inside
}

impl Icon {
    /// Whether the icon covers (`x`, `y`), in units of half its size, y down.
    fn covers(self, x: f32, y: f32) -> bool {
        let tri = |x: f32, y: f32| (-0.75..=0.9).contains(&x) && y.abs() <= (0.9 - x) * 0.58;
        let oval = |x: f32, y: f32, rx: f32, ry: f32| (x / rx).powi(2) + (y / ry).powi(2) <= 1.0;
        let hand = [(-0.42, -0.02), (-0.02, -0.9), (0.2, -0.92), (0.34, -0.7), (0.24, -0.18), (0.8, -0.18), (0.94, 0.02), (0.76, 0.72), (0.56, 0.86), (-0.42, 0.86)];
        let speaker = |x: f32, y: f32| (-0.95..=-0.05).contains(&x) && y.abs() <= 0.26 + (x + 0.55).max(0.0) * 1.0;
        match self {
            Icon::Play => tri(x, y),
            Icon::Pause => (0.2..=0.7).contains(&x.abs()) && y.abs() <= 0.85,
            Icon::Record => x * x + y * y <= 0.72,
            Icon::Stop => x.abs().max(y.abs()) <= 0.68,
            Icon::Next => tri(x + 0.15, y) || ((0.65..=0.95).contains(&x) && y.abs() <= 0.9),
            Icon::Previous => Icon::Next.covers(-x, y),
            Icon::Up => ((-0.95..=-0.58).contains(&x) && (-0.05..=0.86).contains(&y)) || within(x, y, &hand),
            Icon::Down => Icon::Up.covers(x, -y),
            // two quavers under a beam
            Icon::Music => {
                oval(x + 0.55, y - 0.66, 0.36, 0.27)
                    || oval(x - 0.55, y - 0.46, 0.36, 0.27)
                    || ((-0.36..=-0.19).contains(&x) && (-0.6..=0.66).contains(&y))
                    || ((0.74..=0.91).contains(&x) && (-0.8..=0.46).contains(&y))
                    || ((-0.36..=0.91).contains(&x) && (-0.74..=-0.4).contains(&(y + (x + 0.36) * 0.16)))
            }
            // a quaver, and on
            Icon::Another => {
                oval(x + 0.62, y - 0.62, 0.34, 0.26)
                    || ((-0.44..=-0.28).contains(&x) && (-0.85..=0.62).contains(&y))
                    || from_line(x, y, [-0.36, -0.77, -0.02, -0.42]) <= 0.1
                    || ((0.2..=0.95).contains(&x) && (y - 0.2).abs() <= (0.95 - x) * 0.62)
            }
            Icon::Speaker => speaker(x, y) || (x > 0.0 && y.abs() < x * 1.15 && [0.38, 0.78].iter().any(|r| (x.hypot(y) - r).abs() <= 0.085)),
            Icon::Muted => speaker(x, y) || [[0.28, -0.32, 0.88, 0.32], [0.28, 0.32, 0.88, -0.32]].iter().any(|&l| from_line(x, y, l) <= 0.09),
            Icon::Camera => {
                let body = (x.abs() <= 0.95 && (-0.45..=0.75).contains(&y)) || (x.abs() <= 0.38 && (-0.75..=-0.4).contains(&y));
                body && !(0.26..=0.42).contains(&x.hypot(y - 0.14))
            }
            // four corners, outwards and inwards
            Icon::Full => (0.6..=0.84).contains(&x.abs().max(y.abs())) && x.abs().min(y.abs()) >= 0.28,
            Icon::Leave => {
                let (a, b) = (x.abs(), y.abs());
                (0.22..=0.88).contains(&a.max(b)) && (0.22..=0.46).contains(&a.min(b))
            }
            Icon::Sliders => {
                [(-0.62, 0.38), (0.0, -0.38), (0.62, 0.2)].iter().any(|&(at, knob)| ((y - at).abs() <= 0.08 && x.abs() <= 0.92) || oval(x - knob, y - at, 0.25, 0.25))
            }
            Icon::Check => from_line(x, y, [-0.68, 0.06, -0.2, 0.56]).min(from_line(x, y, [-0.2, 0.56, 0.72, -0.56])) <= 0.15,
        }
    }
}

/// A card's bitmap, premultiplied.
pub struct Card {
    pub w: u32,
    pub h: u32,
    pub px: Vec<u8>,
    /// the buttons on it (its own pixels)
    pub buttons: Vec<Button>,
}

/// A button's box, and the key it stands for.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Button {
    pub x0: i32,
    pub y0: i32,
    pub x1: i32,
    pub y1: i32,
    pub action: char,
}

impl Card {
    fn new(w: f32, h: f32) -> Card {
        let (w, h) = (w.ceil().max(1.0) as u32, h.ceil().max(1.0) as u32);
        Card { w, h, px: vec![0; (w * h * 4) as usize], buttons: Vec::new() }
    }

    /// `c` over the pixel, `cover` of it.
    fn blend(&mut self, x: i32, y: i32, c: Rgba, cover: f32) {
        if x < 0 || y < 0 || x >= self.w as i32 || y >= self.h as i32 || cover <= 0.0 {
            return;
        }
        let o = ((y as u32 * self.w + x as u32) * 4) as usize;
        let a = c[3] * cover.min(1.0);
        for (k, p) in self.px[o..o + 4].iter_mut().enumerate() {
            let s = if k < 3 { c[k] * a } else { a };
            *p = (s * 255.0 + *p as f32 * (1.0 - a)).round().min(255.0) as u8;
        }
    }

    /// A rounded box, filled, then its hairline edge.
    fn rounded(&mut self, [x, y, w, h]: [f32; 4], r: f32, fill: Rgba, edge: Rgba, line: f32) {
        let (cx, cy) = (x + w / 2.0, y + h / 2.0);
        for py in y.floor() as i32..(y + h).ceil() as i32 {
            for px in x.floor() as i32..(x + w).ceil() as i32 {
                // the distance outside the box's outline
                let qx = (px as f32 + 0.5 - cx).abs() - (w / 2.0 - r);
                let qy = (py as f32 + 0.5 - cy).abs() - (h / 2.0 - r);
                let d = qx.max(0.0).hypot(qy.max(0.0)) + qx.max(qy).min(0.0) - r;
                let inside = (0.5 - d).clamp(0.0, 1.0);
                self.blend(px, py, fill, inside);
                if edge[3] > 0.0 {
                    self.blend(px, py, edge, inside * (d + line + 0.5).clamp(0.0, 1.0));
                }
            }
        }
    }

    /// `s` from `x` on the baseline `y`; where it ends.
    fn text(&mut self, x: f32, y: f32, t: Type, s: &str, c: Rgba) -> f32 {
        let bits = font().bits;
        let mut at = x;
        for g in Type::glyphs(s) {
            let (adv, left, top, w, h, o) = t.0.glyphs[g];
            let (gx, gy) = (at.round() as i32 + left as i32, y.round() as i32 - top as i32);
            for row in 0..h as i32 {
                for col in 0..w as i32 {
                    let v = bits[o as usize + (row * w as i32 + col) as usize];
                    self.blend(gx + col, gy + row, c, v as f32 / 255.0);
                }
            }
            at += adv as f32 / 64.0;
        }
        at
    }

    /// An icon centred on (`cx`, `cy`), about `s` across.
    fn icon(&mut self, i: Icon, cx: f32, cy: f32, s: f32, c: Rgba) {
        let r = (s / 2.0).ceil() as i32 + 1;
        for py in cy as i32 - r..=cy as i32 + r {
            for px in cx as i32 - r..=cx as i32 + r {
                let n = (0..16)
                    .filter(|k| {
                        let x = px as f32 + (k % 4) as f32 / 4.0 + 0.125 - cx;
                        let y = py as f32 + (k / 4) as f32 / 4.0 + 0.125 - cy;
                        i.covers(x * 2.0 / s, y * 2.0 / s)
                    })
                    .count();
                self.blend(px, py, c, n as f32 / 16.0);
            }
        }
    }
}

// ---- cards of text ----

/// A line of a card: pieces of text one after another.
pub struct Line {
    pub size: f32,
    pub bold: bool,
    pub parts: Vec<(String, Rgba)>,
}

impl Line {
    pub fn new(size: f32, bold: bool, text: impl Into<String>, c: Rgba) -> Line {
        Line { size, bold, parts: vec![(text.into(), c)] }
    }
    pub fn and(mut self, text: impl Into<String>, c: Rgba) -> Line {
        self.parts.push((text.into(), c));
        self
    }
}

/// `text` in lines that fit whole on a card `max_w` wide (see text_card), at
/// `size` and scale `u`.
pub fn wrap(text: &str, size: f32, u: f32, max_w: f32) -> Vec<String> {
    let t = Type::new(size * u, false);
    let room = max_w - 28.0 * u;
    let mut out: Vec<String> = Vec::new();
    for word in text.split_whitespace() {
        match out.last_mut() {
            Some(l) if t.width(l) + t.width(" ") + t.width(word) <= room => {
                l.push(' ');
                l.push_str(word);
            }
            _ => out.push(word.into()),
        }
    }
    out
}

/// A card of lines at scale `u`, no wider than `max_w`; `icon` before the
/// first line (the red dot of a recording).
pub fn text_card(lines: &[Line], u: f32, max_w: f32, icon: Option<Icon>) -> Card {
    let (px, py) = (14.0 * u, 10.0 * u);
    let lead = if icon.is_some() { 17.0 * u } else { 0.0 };
    let room = (max_w - 2.0 * px - lead).max(40.0);
    let types: Vec<Type> = lines.iter().map(|l| Type::new(l.size * u, l.bold)).collect();
    let mut w = 0.0f32;
    let mut h = 2.0 * py;
    for (l, t) in lines.iter().zip(&types) {
        w = w.max(l.parts.iter().map(|p| t.width(&p.0)).sum::<f32>().min(room));
        h += t.0.px as f32 * 1.4;
    }
    let mut c = Card::new(w + 2.0 * px + lead + 1.0, h);
    let (cw, ch) = (c.w as f32, c.h as f32);
    c.rounded([0.0, 0.0, cw, ch], (11.0 * u).min(ch / 2.0), PANEL, EDGE, u.max(1.0));
    let mut y = py;
    for (i, (l, t)) in lines.iter().zip(&types).enumerate() {
        let s = t.0.px as f32;
        let mut x = px + lead;
        if let (0, Some(k)) = (i, icon) {
            c.icon(k, px + 5.0 * u, y + s * 0.72, 12.0 * u, RED);
        }
        for (text, col) in &l.parts {
            let left = px + lead + room - x;
            if left > 0.0 {
                x = c.text(x, y + s * 1.06, *t, &t.cut(text, left + 1.0), *col);
            }
        }
        y += s * 1.4;
    }
    c
}

// ---- the controls ----

/// A control: a button doing what the key `action` does. An action's label
/// says what a click does; a setting's, with `value` what it is set to.
#[derive(Clone, Debug)]
pub struct Item {
    pub icon: Option<Icon>,
    pub label: String,
    pub value: String,
    pub action: char,
    /// a setting that is on, a choice taken, an action under way
    pub on: bool,
    /// a setting or a choice: bare while off
    setting: bool,
    /// its label shows only in its tip
    bare: bool,
    /// it keeps its words where others are down to their icons
    main: bool,
}

impl Item {
    pub fn new(label: impl Into<String>, action: char) -> Item {
        Item { icon: None, label: label.into(), value: String::new(), action, on: false, setting: false, bare: false, main: false }
    }
    pub fn value(mut self, v: impl Into<String>) -> Item {
        self.value = v.into();
        self
    }
    /// An action under way.
    pub fn lit(mut self, on: bool) -> Item {
        self.on = on;
        self
    }
    /// A setting: on or not, and what it is set to, in words.
    pub fn set(mut self, on: bool, v: impl Into<String>) -> Item {
        (self.on, self.setting, self.value) = (on, true, v.into());
        self
    }
    /// One of several to choose from: a tick marks the one taken.
    pub fn pick(mut self, on: bool) -> Item {
        (self.on, self.setting) = (on, true);
        self.icon = on.then_some(Icon::Check);
        self
    }
    pub fn icon(mut self, i: Icon) -> Item {
        self.icon = Some(i);
        self
    }
    pub fn bare(mut self) -> Item {
        self.bare = true;
        self
    }
    pub fn main(mut self) -> Item {
        self.main = true;
        self
    }
    /// Its label and setting as a note says them.
    pub fn say(&self) -> String {
        if self.value.is_empty() { self.label.clone() } else { format!("{}: {}", self.label, self.value) }
    }
}

/// Buttons without a key of their own, as private characters: a genre (0:
/// none) for the music and for its drummer, a sheep of the history, the volume.
pub const GENRE: u32 = 0xE000;
pub const DRUMMER: u32 = 0xE100;
pub const SHEEP: u32 = 0xE200;
pub const VOLUME: char = '\u{E800}';
pub fn button_code(base: u32, i: usize) -> char {
    char::from_u32(base + i as u32).unwrap_or(' ')
}

/// The key a control stands for, as its tooltip names it.
pub fn key_name(action: char) -> String {
    match action {
        VOLUME => "[ ]".into(),
        c if (GENRE..VOLUME as u32).contains(&(c as u32)) => String::new(),
        '<' => "Left".into(),
        '>' => "Space".into(),
        '^' => "Up".into(),
        '_' => "Down".into(),
        // (Esc first puts the panel away)
        'q' => "Q".into(),
        '\t' => "Tab".into(),
        c => c.to_ascii_uppercase().to_string(),
    }
}

/// How buttons are drawn: their height and type sizes, and how much of each
/// is written out: its key too, its words, or (2) its icon alone.
#[derive(Clone, Copy)]
struct Style {
    height: f32,
    inner: f32,
    icon: f32,
    text: Type,
    key: Type,
    brief: u8,
    /// buttons without a box of their own until the mouse is on them
    flat: bool,
    u: f32,
}

impl Style {
    /// What is written of a button: its label, its value, its key.
    fn words<'a>(&self, it: &'a Item) -> (&'a str, &'a str, String) {
        let short = self.brief >= 2 && it.icon.is_some();
        let label = if it.bare || (short && !(it.main && it.value.is_empty())) { "" } else { it.label.as_str() };
        let value = if short && !it.main { "" } else { it.value.as_str() };
        (label, value, if self.brief == 0 { key_name(it.action) } else { String::new() })
    }

    fn width(&self, it: &Item) -> f32 {
        let (label, value, key) = self.words(it);
        let words = [(label, &self.text), (value, &self.text), (key.as_str(), &self.key)];
        let words: Vec<f32> = words.iter().filter(|w| !w.0.is_empty()).map(|w| w.1.width(w.0)).collect();
        let parts = words.len() + it.icon.is_some() as usize;
        let icon = if it.icon.is_some() { self.icon } else { 0.0 };
        (2.0 * self.inner + icon + words.iter().sum::<f32>() + parts.saturating_sub(1) as f32 * 6.0 * self.u).ceil()
    }

    fn draw(&self, c: &mut Card, x: f32, y: f32, it: &Item, hover: Option<char>) {
        let (w, bh, u) = (self.width(it), self.height, self.u);
        let over = hover == Some(it.action);
        // an action has a soft box, a setting that is on a warm one with an
        // edge, one that is off an edge alone
        let none = rgb(0, 0, 0, 0.0);
        let (fill, edge) = match (it.on, it.setting, over) {
            (true, true, false) => (rgb(255, 178, 84, 0.12), rgb(255, 190, 110, 0.24)),
            (true, false, false) => (rgb(255, 178, 84, 0.18), rgb(255, 190, 110, 0.36)),
            (true, _, true) => (rgb(255, 178, 84, 0.32), rgb(255, 200, 130, 0.75)),
            (false, _, true) => (rgb(255, 255, 255, 0.17), rgb(255, 255, 255, 0.30)),
            (false, ..) if self.flat => (none, none),
            (false, true, false) => (none, rgb(255, 255, 255, 0.10)),
            (false, false, false) => (rgb(255, 255, 255, 0.085), none),
        };
        c.rounded([x, y, w, bh], (bh * 0.3).round(), fill, edge, u.max(1.0));
        let ink = if it.on || over || (self.flat && !it.setting) { BRIGHT } else { SOFT };
        let base = |t: Type| y + bh / 2.0 + t.0.px as f32 * 0.36;
        let gap = 6.0 * u;
        let mut tx = x + self.inner;
        if let Some(i) = it.icon {
            let c1 = if matches!(i, Icon::Record | Icon::Stop) { RED } else if i == Icon::Check { LIT } else { ink };
            c.icon(i, tx + self.icon / 2.0, y + bh / 2.0, self.icon, c1);
            tx += self.icon + gap;
        }
        let (label, value, key) = self.words(it);
        if !label.is_empty() {
            tx = c.text(tx, base(self.text), self.text, label, ink) + gap;
        }
        if !value.is_empty() {
            tx = c.text(tx, base(self.text), self.text, value, if it.on { LIT } else { FAINT }) + gap;
        }
        if !key.is_empty() {
            c.text(tx, base(self.key), self.key, &key, FAINT);
        }
        c.buttons.push(Button { x0: x as i32, y0: y as i32, x1: (x + w) as i32, y1: (y + bh) as i32, action: it.action });
    }
}

/// The everyday controls: one line of large buttons in groups, their keys and
/// then their words left out where the window (`max_w`) has no room; groups
/// go on a second line where even the icons are too many.
pub fn bar(groups: &[Vec<Item>], u: f32, max_w: f32, hover: Option<char>) -> Card {
    let (pad, gap) = ((8.0 * u).round(), (3.0 * u).round());
    let apart = |s: &Style| ((if s.brief == 0 { 19.0 } else { 13.0 }) * u).round();
    let style = |brief| Style {
        height: (42.0 * u).round(),
        inner: [12.0, 10.0, 11.0][brief as usize] * u,
        icon: 17.0 * u,
        text: Type::new(16.0 * u, false),
        key: Type::new(11.5 * u, true),
        brief,
        flat: true,
        u,
    };
    let group = |s: &Style, g: &[Item]| g.iter().map(|it| s.width(it) + gap).sum::<f32>() - gap;
    let line = |s: &Style| groups.iter().map(|g| group(s, g) + apart(s)).sum::<f32>() - apart(s) + 2.0 * pad;
    let s = (0..2).map(style).find(|s| line(s) <= max_w).unwrap_or(style(2));
    let apart = apart(&s);
    // where each group goes, then a card just large enough
    let (mut x, mut y, mut wide) = (pad, pad, 0.0f32);
    let mut placed = Vec::new();
    for g in groups {
        let w = group(&s, g);
        if x > pad && x + w + pad > max_w {
            (x, y) = (pad, y + s.height + gap);
        }
        placed.push((x, y));
        wide = wide.max(x + w);
        x += w + apart;
    }
    let mut c = Card::new(wide + pad, y + s.height + pad);
    let (cw, ch) = (c.w as f32, c.h as f32);
    c.rounded([0.0, 0.0, cw, ch], (18.0 * u).round(), PANEL_DARK, EDGE, u.max(1.0));
    for (g, (mut x, y)) in groups.iter().zip(placed) {
        if x > pad {
            // a hairline between groups
            let lw = u.round().max(1.0);
            c.rounded([(x - (apart + lw) / 2.0).round(), y + 0.24 * s.height, lw, 0.52 * s.height], 0.0, rgb(255, 255, 255, 0.16), rgb(0, 0, 0, 0.0), 1.0);
        }
        for it in g {
            s.draw(&mut c, x, y, it, hover);
            x += s.width(it) + gap;
        }
    }
    c
}

/// All the other controls: rows of buttons, each row named at its left,
/// wrapped at `max_w`, and at the foot a line about the one under the mouse
/// (its name, its key, what it does).
pub fn panel(rows: &[(&str, Vec<Item>)], foot: &(String, String, String), u: f32, max_w: f32, hover: Option<char>) -> Card {
    let max_w = max_w.min(1060.0 * u);
    let tight = max_w < 700.0 * u;
    let (pad, gap) = (((if tight { 10.0 } else { 16.0 }) * u).round(), ((if tight { 4.0 } else { 6.0 }) * u).round());
    let s = Style {
        height: ((if tight { 23.0 } else { 29.0 }) * u).round(),
        inner: if tight { 7.0 * u } else { 10.0 * u },
        icon: 12.0 * u,
        text: Type::new((if tight { 13.0 } else { 14.0 }) * u, false),
        key: Type::new(11.0 * u, true),
        brief: tight as u8,
        flat: false,
        u,
    };
    let left = pad + rows.iter().map(|r| s.text.width(r.0)).fold(0.0, f32::max).ceil() + if tight { 9.0 * u } else { 16.0 * u };
    let mut placed = Vec::new();
    let (mut y, mut wide) = (pad, 0.0f32);
    for (_, row) in rows {
        let mut x = left;
        for it in row {
            let w = s.width(it);
            if x > left && x + w + pad > max_w {
                x = left;
                y += s.height + gap;
            }
            placed.push((x, y, it));
            x += w + gap;
            wide = wide.max(x - gap);
        }
        y += s.height + gap;
    }
    let (bold, text) = (Type::new(13.5 * u, true), Type::new(13.5 * u, false));
    let foot_h = (22.0 * u).round();
    // the foot's line has room whatever it says
    let wide = wide.max((max_w - pad).min(620.0 * u));
    let mut c = Card::new(wide + pad, y - gap + pad * 0.6 + foot_h + pad * 0.5);
    let (cw, ch) = (c.w as f32, c.h as f32);
    c.rounded([0.0, 0.0, cw, ch], 14.0 * u, PANEL_DARK, EDGE, u.max(1.0));
    let mut at = 0;
    for (label, row) in rows {
        if let Some(p) = placed.get(at) {
            c.text(pad, p.1 + s.height / 2.0 + s.text.0.px as f32 * 0.36, s.text, label, FAINT);
        }
        at += row.len();
    }
    for (x, y, it) in placed {
        s.draw(&mut c, x, y, it, hover);
    }
    let base = ch - pad * 0.5 - foot_h / 2.0 + text.0.px as f32 * 0.36;
    let mut x = pad;
    for (t, words, ink) in [(bold, &foot.0, BRIGHT), (bold, &foot.1, FAINT), (text, &foot.2, SOFT)] {
        if !words.is_empty() {
            x = c.text(x, base, t, &t.cut(words, cw - pad - x), ink) + 10.0 * u;
        }
    }
    c
}

/// A picture in RGB8 for the strip.
pub struct Thumb {
    pub w: usize,
    pub h: usize,
    pub rgb: Vec<u8>,
}

impl Thumb {
    /// The colour at (`x`, `y`) of 0 to 1, between its pixels.
    fn at(&self, x: f32, y: f32) -> [f32; 3] {
        let (fx, fy) = ((x * self.w as f32 - 0.5).max(0.0), (y * self.h as f32 - 0.5).max(0.0));
        let (x0, y0) = ((fx as usize).min(self.w - 1), (fy as usize).min(self.h - 1));
        let (x1, y1) = ((x0 + 1).min(self.w - 1), (y0 + 1).min(self.h - 1));
        let (tx, ty) = (fx.fract(), fy.fract());
        std::array::from_fn(|k| {
            let p = |x: usize, y: usize| self.rgb[(y * self.w + x) * 3 + k] as f32 / 255.0;
            (p(x0, y0) * (1.0 - tx) + p(x1, y0) * tx) * (1.0 - ty) + (p(x0, y1) * (1.0 - tx) + p(x1, y1) * tx) * ty
        })
    }
}

/// A picture's size in the strip, and the room between, at scale `u`.
pub const STRIP: (f32, f32, f32) = (116.0, 72.0, 8.0);

/// The sheep shown lately, one above another: each its picture (None: not
/// taken yet), its button, and whether it is the one playing.
pub fn strip(items: &[(Option<&Thumb>, char, bool)], u: f32, hover: Option<char>) -> Card {
    let (w, h, gap) = ((STRIP.0 * u).round(), (STRIP.1 * u).round(), (STRIP.2 * u).round());
    let mut c = Card::new(w + 2.0 * gap, items.len() as f32 * (h + gap) + gap);
    let (cw, ch) = (c.w as f32, c.h as f32);
    c.rounded([0.0, 0.0, cw, ch], 13.0 * u, PANEL, EDGE, u.max(1.0));
    for (i, &(thumb, action, now)) in items.iter().enumerate() {
        let (x, y) = (gap, gap + i as f32 * (h + gap));
        let over = hover == Some(action);
        let r = 7.0 * u;
        if let Some(t) = thumb {
            // cropped to the box's shape, about its middle
            let (ta, ba) = (t.w as f32 / t.h as f32, w / h);
            let (sx, sy) = if ta > ba { (ba / ta, 1.0) } else { (1.0, ta / ba) };
            let lit = if now || over { 1.0 } else { 0.72 };
            for py in 0..h as i32 {
                for px in 0..w as i32 {
                    let (fx, fy) = (px as f32 + 0.5, py as f32 + 0.5);
                    let q = [(fx - w / 2.0).abs() - (w / 2.0 - r), (fy - h / 2.0).abs() - (h / 2.0 - r)];
                    let d = q[0].max(0.0).hypot(q[1].max(0.0)) + q[0].max(q[1]).min(0.0) - r;
                    let [cr, cg, cb] = t.at(0.5 + (fx / w - 0.5) * sx, 0.5 + (fy / h - 0.5) * sy);
                    c.blend(x as i32 + px, y as i32 + py, [cr * lit, cg * lit, cb * lit, 1.0], (0.5 - d).clamp(0.0, 1.0));
                }
            }
        } else {
            c.rounded([x, y, w, h], r, rgb(255, 255, 255, 0.05), EDGE, u.max(1.0));
        }
        if now || over {
            let edge = if now { rgb(255, 190, 110, 0.95) } else { rgb(255, 255, 255, 0.6) };
            c.rounded([x, y, w, h], r, rgb(0, 0, 0, 0.0), edge, (1.6 * u).max(1.0));
        }
        c.buttons.push(Button { x0: x as i32, y0: y as i32, x1: (x + w) as i32, y1: (y + h) as i32, action });
    }
    c
}

/// The key of the button at (`x`, `y`).
pub fn hit(buttons: &[Button], x: f64, y: f64) -> Option<char> {
    let (x, y) = (x.floor() as i32, y.floor() as i32);
    buttons.iter().find(|b| x >= b.x0 && x < b.x1 && y >= b.y0 && y < b.y1).map(|b| b.action)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_icon_is_a_shape_of_its_own() {
        use Icon::*;
        let all = [Previous, Next, Play, Pause, Record, Stop, Up, Down, Music, Another, Speaker, Muted, Camera, Full, Leave, Sliders, Check];
        let marks: Vec<Vec<bool>> = all.iter().map(|i| (0..400).map(|k| i.covers((k % 20) as f32 / 10.0 - 0.95, (k / 20) as f32 / 10.0 - 0.95)).collect()).collect();
        for (i, a) in marks.iter().enumerate() {
            let lit = a.iter().filter(|&&v| v).count();
            assert!((40..330).contains(&lit), "{:?} covers {lit} of 400", all[i]);
            for (j, b) in marks.iter().enumerate().skip(i + 1) {
                let apart = a.iter().zip(b).filter(|(x, y)| x != y).count();
                assert!(apart > 30, "{:?} and {:?} differ by {apart} of 400", all[i], all[j]);
            }
        }
    }

    #[test]
    fn the_strip_shows_and_hits_each_sheep() {
        let t = Thumb { w: 24, h: 18, rgb: vec![200; 24 * 18 * 3] };
        // taller, wider and smaller pictures than the box, and none
        let odd = Thumb { w: 7, h: 300, rgb: vec![90; 7 * 300 * 3] };
        let (a, b, c) = (button_code(SHEEP, 0), button_code(SHEEP, 1), button_code(SHEEP, 2));
        let card = strip(&[(Some(&t), a, false), (Some(&odd), b, true), (None, c, false)], 1.0, Some(a));
        assert_eq!(card.buttons.len(), 3);
        for k in &card.buttons {
            assert!(k.x1 <= card.w as i32 && k.y1 <= card.h as i32);
            assert_eq!(hit(&card.buttons, k.x0 as f64 + 3.0, k.y0 as f64 + 3.0), Some(k.action));
        }
        // buttons without keys have codes apart from each other's
        assert!(DRUMMER > button_code(GENRE, 64) as u32 && SHEEP + 600 < VOLUME as u32);
    }

    #[test]
    fn a_credit_wraps_whole() {
        let text = "Artwork by Scott Draves and the Electric Sheep \u{b7} CC BY \u{b7} design by someone";
        for w in [150.0, 216.0, 256.0, 800.0] {
            let lines = wrap(text, 12.5, 0.8, w);
            assert_eq!(lines.join(" "), text);
            let t = Type::new(10.0, false);
            assert!(lines.iter().all(|l| t.width(l) <= w - 22.0));
        }
    }

    #[test]
    fn text_is_cut_to_its_room_and_any_character_draws() {
        let c = text_card(&[Line::new(14.0, false, "a name far too long for this \u{b7} \u{1f411} card", BRIGHT)], 1.0, 120.0, None);
        assert!(c.w <= 122);
        // premultiplied: no channel above the alpha
        assert!(c.px.chunks_exact(4).all(|p| p[0].max(p[1]).max(p[2]) <= p[3]));
    }
}
