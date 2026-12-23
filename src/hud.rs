//! The interface: small translucent cards (what plays, how it runs, the
//! controls, a note), each a premultiplied RGBA8 bitmap the GPU lays over the
//! picture. The text is Lato (SIL OFL 1.1), baked by tools/ui_font.py at the
//! sizes it is drawn at; the boxes and icons are drawn here, antialiased.

use std::sync::OnceLock;

type Rgba = [f32; 4];
const fn rgb(r: u8, g: u8, b: u8, a: f32) -> Rgba {
    [r as f32 / 255.0, g as f32 / 255.0, b as f32 / 255.0, a]
}
const PANEL: Rgba = rgb(13, 15, 22, 0.74);
const EDGE: Rgba = rgb(255, 255, 255, 0.10);
pub const BRIGHT: Rgba = rgb(244, 246, 252, 1.0);
pub const SOFT: Rgba = rgb(186, 193, 208, 1.0);
pub const FAINT: Rgba = rgb(138, 146, 164, 1.0);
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
        // inside, in units of half the size
        let tri = |x: f32, y: f32| (-0.75..=0.9).contains(&x) && y.abs() <= (0.9 - x) * 0.58;
        let hit = |x: f32, y: f32| match i {
            Icon::Play => tri(x, y),
            Icon::Pause => (0.2..=0.7).contains(&x.abs()) && y.abs() <= 0.85,
            Icon::Record => x * x + y * y <= 0.72,
            Icon::Next | Icon::Previous => {
                let x = if i == Icon::Next { x } else { -x };
                tri(x + 0.15, y) || ((0.65..=0.95).contains(&x) && y.abs() <= 0.9)
            }
        };
        let r = (s / 2.0).ceil() as i32 + 1;
        for py in cy as i32 - r..=cy as i32 + r {
            for px in cx as i32 - r..=cx as i32 + r {
                let n = (0..16)
                    .filter(|k| {
                        let x = px as f32 + (k % 4) as f32 / 4.0 + 0.125 - cx;
                        let y = py as f32 + (k / 4) as f32 / 4.0 + 0.125 - cy;
                        hit(x * 2.0 / s, y * 2.0 / s)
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

/// A control: a button doing what the key `action` does.
pub struct Item {
    pub icon: Option<Icon>,
    pub label: String,
    /// what it is set to, after its label
    pub value: String,
    pub action: char,
    pub on: bool,
}

impl Item {
    pub fn new(label: impl Into<String>, action: char, on: bool) -> Item {
        Item { icon: None, label: label.into(), value: String::new(), action, on }
    }
    pub fn value(mut self, v: impl Into<String>) -> Item {
        self.value = v.into();
        self
    }
    pub fn icon(mut self, i: Icon) -> Item {
        self.icon = Some(i);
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
        '>' => "Right or Space".into(),
        '^' => "Up".into(),
        '_' => "Down".into(),
        'q' => "Esc".into(),
        '\t' => "Tab".into(),
        c => c.to_ascii_uppercase().to_string(),
    }
}

/// The controls: rows of buttons, each row named at its left, wrapped at
/// `max_w`; the one `hover` stands for lit. The key each one answers to is
/// the small letter after its label.
pub fn controls(rows: &[(&str, Vec<Item>)], u: f32, max_w: f32, hover: Option<char>) -> Card {
    let (t, key, name) = (Type::new(13.0 * u, false), Type::new(10.5 * u, true), Type::new(11.0 * u, true));
    let (pad, gap, bh) = ((14.0 * u).round(), (6.0 * u).round(), (27.0 * u).round());
    let inner = 10.0 * u;
    let left = pad + rows.iter().map(|r| name.width(r.0)).fold(0.0, f32::max).ceil() + (14.0 * u).round();
    let hint = |it: &Item| match it.action {
        '<' | '>' | '^' | '_' => String::new(),
        c => key_name(c),
    };
    let width = |it: &Item| {
        let mut w = 2.0 * inner + t.width(&it.label);
        if it.icon.is_some() {
            w += if it.label.is_empty() { 14.0 * u } else { 18.0 * u };
        }
        if !it.value.is_empty() {
            w += 5.0 * u + t.width(&it.value);
        }
        let k = hint(it);
        if !k.is_empty() {
            w += 7.0 * u + key.width(&k);
        }
        w.ceil()
    };
    // where each goes, then a card just large enough
    let mut placed = Vec::new();
    let (mut y, mut wide) = (pad, 0.0f32);
    for (_, row) in rows {
        let mut x = left;
        for it in row {
            let w = width(it);
            if x > left && x + w + pad > max_w {
                x = left;
                y += bh + gap;
            }
            placed.push((x, y, w, it));
            x += w + gap;
            wide = wide.max(x - gap);
        }
        y += bh + gap;
    }
    let mut c = Card::new(wide + pad, y - gap + pad);
    let (cw, ch) = (c.w as f32, c.h as f32);
    c.rounded([0.0, 0.0, cw, ch], 14.0 * u, PANEL, EDGE, u.max(1.0));
    let mid = |y: f32, t: Type| y + bh / 2.0 + t.0.px as f32 * 0.36;
    let mut at = 0;
    for (label, row) in rows {
        if let Some(p) = placed.get(at) {
            c.text(pad, mid(p.1, name), name, label, FAINT);
        }
        at += row.len();
    }
    for (x, y, w, it) in placed {
        let over = hover == Some(it.action);
        let (fill, edge) = match (it.on, over) {
            (true, false) => (rgb(255, 178, 84, 0.20), rgb(255, 190, 110, 0.42)),
            (true, true) => (rgb(255, 178, 84, 0.34), rgb(255, 200, 130, 0.75)),
            (false, false) => (rgb(255, 255, 255, 0.055), rgb(255, 255, 255, 0.05)),
            (false, true) => (rgb(255, 255, 255, 0.17), rgb(255, 255, 255, 0.30)),
        };
        c.rounded([x, y, w, bh], 8.0 * u, fill, edge, u.max(1.0));
        let ink = if it.on || over { BRIGHT } else { SOFT };
        let base = mid(y, t);
        let mut tx = x + inner;
        if let Some(i) = it.icon {
            c.icon(i, tx + 7.0 * u, y + bh / 2.0, 13.0 * u, if i == Icon::Record { RED } else { ink });
            tx += if it.label.is_empty() { 14.0 * u } else { 18.0 * u };
        }
        tx = c.text(tx, base, t, &it.label, ink);
        if !it.value.is_empty() {
            tx = c.text(tx + 5.0 * u, base, t, &it.value, if it.on { LIT } else { FAINT });
        }
        let k = hint(it);
        if !k.is_empty() {
            c.text(tx + 7.0 * u, base, key, &k, FAINT);
        }
        c.buttons.push(Button { x0: x as i32, y0: y as i32, x1: (x + w) as i32, y1: (y + bh) as i32, action: it.action });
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
    /// `rgb` (`w` x `h`) averaged down to at most `to` pixels wide.
    pub fn shrink(rgb: &[u8], w: usize, h: usize, to: usize) -> Thumb {
        let tw = to.min(w).max(1);
        let th = (h * tw / w.max(1)).max(1);
        let mut out = Vec::with_capacity(tw * th * 3);
        for y in 0..th {
            let (y0, y1) = (y * h / th, ((y + 1) * h / th).max(y * h / th + 1));
            for x in 0..tw {
                let (x0, x1) = (x * w / tw, ((x + 1) * w / tw).max(x * w / tw + 1));
                let mut s = [0usize; 3];
                for sy in y0..y1 {
                    for px in rgb[(sy * w + x0) * 3..(sy * w + x1) * 3].chunks_exact(3) {
                        for k in 0..3 {
                            s[k] += px[k] as usize;
                        }
                    }
                }
                out.extend(s.map(|v| (v / ((y1 - y0) * (x1 - x0))) as u8));
            }
        }
        Thumb { w: tw, h: th, rgb: out }
    }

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

    fn rows() -> Vec<(&'static str, Vec<Item>)> {
        vec![
            ("Show", vec![Item::new("", '<', false).icon(Icon::Previous), Item::new("Pause", 'p', false).icon(Icon::Pause)]),
            ("Look", vec![Item::new("Glow", 'o', true).value("soft"), Item::new("Drift", 'd', false)]),
        ]
    }

    #[test]
    fn buttons_hit_where_drawn() {
        for u in [0.9, 1.0, 1.5, 2.0] {
            let c = controls(&rows(), u, 4000.0, None);
            assert_eq!(c.buttons.len(), 4);
            for b in &c.buttons {
                assert_eq!(hit(&c.buttons, (b.x0 + b.x1) as f64 / 2.0, (b.y0 + b.y1) as f64 / 2.0), Some(b.action));
                assert!(b.x0 >= 0 && b.y0 >= 0 && b.x1 <= c.w as i32 && b.y1 <= c.h as i32);
            }
            // the gaps and outside hit nothing
            assert_eq!(hit(&c.buttons, c.buttons[0].x1 as f64 + 2.0, c.buttons[0].y0 as f64 + 4.0), None);
            assert_eq!(hit(&c.buttons, -3.0, 5.0), None);
        }
    }

    #[test]
    fn a_narrow_window_wraps_the_controls() {
        let c = controls(&rows(), 1.0, 190.0, None);
        assert!(c.buttons[3].y0 > c.buttons[2].y0);
        assert!(c.w <= 200);
    }

    #[test]
    fn the_strip_shows_and_hits_each_sheep() {
        let t = Thumb::shrink(&[200; 80 * 60 * 3], 80, 60, 24);
        assert_eq!((t.w, t.h, t.rgb.len()), (24, 18, 24 * 18 * 3));
        assert!(t.rgb.iter().all(|&v| v == 200));
        // taller, wider and smaller pictures than the box, and none
        let odd = Thumb::shrink(&[90; 7 * 300 * 3], 7, 300, 24);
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
