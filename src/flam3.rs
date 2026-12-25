//! Reading flam3 XML: the <flame> elements of a .flam3 file (Electric Sheep,
//! flam3-genome, Apophysis, Fractorium, or this program's own flock file).
//! A small tolerant parser for the attributes flam3 writes; unknown
//! variations are dropped with a note. Files come from anywhere: what a
//! damaged or hostile one could do (numbers that are none or past all use,
//! work without end) is cut off here, far above what real files hold.

use crate::genome::{Affine, Genome, IDENTITY, Motion, VarUse, Xform};
use crate::var;

/// The largest file read, in bytes, and the most flames taken from one.
const MAX_FILE: u64 = 64 << 20;
const MAX_FLAMES: usize = 10_000;
/// How deep flames may lie in <flames>, <pick> and the like.
const MAX_DEPTH: usize = 32;
/// Attributes an element may have (a real xform has at most a few dozen).
const MAX_ATTRS: usize = 1024;
/// Elements side by side (a flame's 256 colours, a flock's flames).
const MAX_ELEMENTS: usize = 100_000;
/// Variations of an xform or motion, repeats and all; motions of an xform.
const MAX_VARS: usize = 256;
const MAX_MOTIONS: usize = 64;
/// Numbers in a chaos list.
const MAX_XAOS: usize = 256;
/// Unknown attributes told of, and how much of each.
const MAX_UNKNOWN: usize = 64;
/// Designers in a nick, and letters of each.
const MAX_NICKS: usize = 1024;
const NICK_LEN: usize = 32;
/// The largest number taken (some real sheep have coefficients near 1e16);
/// its square is still a number.
const BIG: f32 = 1e18;

/// What a file holds, and what of it was left out.
#[derive(Default)]
pub struct Read {
    /// the flames with their flock ratings (fleece_rating, 0 if none)
    pub flames: Vec<(Genome, i32)>,
    /// attributes it did not understand
    pub unknown: Vec<String>,
    /// the caps that cut something
    pub capped: Vec<String>,
    /// flames of more xforms than are kept: name and number
    pub cut: Vec<(String, usize)>,
}

impl Read {
    fn cap(&mut self, what: String) {
        if !self.capped.contains(&what) {
            self.capped.push(what);
        }
    }

    fn unknown(&mut self, k: &str) {
        if self.unknown.len() > MAX_UNKNOWN {
            return;
        }
        let k: String = k.chars().filter(|c| !c.is_control()).take(40).collect();
        if !self.unknown.contains(&k) {
            self.unknown.push(if self.unknown.len() < MAX_UNKNOWN { k } else { "and more".into() });
        }
    }

    /// The first MAX_ATTRS attributes.
    fn attrs<'a>(&mut self, s: &'a str) -> Vec<(&'a str, &'a str)> {
        let mut a = attrs(s);
        if a.len() > MAX_ATTRS {
            a.truncate(MAX_ATTRS);
            self.cap(format!("the first {MAX_ATTRS} attributes of an element"));
        }
        a
    }

    /// The first MAX_ELEMENTS elements at the top level of `xml`.
    fn elements<'a>(&mut self, xml: &'a str) -> Vec<(&'a str, &'a str, Option<&'a str>)> {
        let mut e = elements(xml);
        if e.len() > MAX_ELEMENTS {
            e.truncate(MAX_ELEMENTS);
            self.cap(format!("the first {MAX_ELEMENTS} elements side by side"));
        }
        e
    }
}

/// `v` if it is a number, within plus or minus BIG; else `or`.
fn sane(v: f32, or: f32) -> f32 {
    if v.is_finite() { v.clamp(-BIG, BIG) } else { or }
}

/// An attribute's number, `or` if it is none.
fn num(v: &str, or: f32) -> f32 {
    v.trim().parse().map_or(or, |v| sane(v, or))
}

/// The attributes of the element starting at `s` (just after its name); at
/// most one more than MAX_ATTRS.
fn attrs(s: &str) -> Vec<(&str, &str)> {
    let mut out = Vec::new();
    let mut rest = s;
    while let Some(eq) = rest.find('=').filter(|_| out.len() <= MAX_ATTRS) {
        let name = rest[..eq].trim();
        let after = rest[eq + 1..].trim_start();
        let Some(q) = after.chars().next().filter(|c| *c == '"' || *c == '\'') else { break };
        let body = &after[1..];
        let Some(end) = body.find(q) else { break };
        out.push((name.rsplit(char::is_whitespace).next().unwrap_or(name), &body[..end]));
        rest = &body[end + 1..];
    }
    out
}

fn nums(v: &str) -> Vec<f32> {
    v.split(|c: char| c.is_whitespace() || c == ',').filter(|t| !t.is_empty()).filter_map(|t| t.parse().ok()).collect()
}

/// Six coefficients; `or` for those that are no numbers, or for all if there
/// are fewer.
fn affine(v: &str, or: Affine) -> Affine {
    let n = nums(v);
    if n.len() < 6 {
        return or;
    }
    std::array::from_fn(|i| std::array::from_fn(|j| sane(n[2 * i + j], or[i][j])))
}

/// Elements (name, attribute text, inner text up to the matching close or
/// None for self-closing) at the top level of `xml`, in order; at most one
/// more than MAX_ELEMENTS.
fn elements(xml: &str) -> Vec<(&str, &str, Option<&str>)> {
    let mut out = Vec::new();
    let mut i = 0;
    let b = xml.as_bytes();
    while let Some(lt) = xml[i..].find('<').filter(|_| out.len() <= MAX_ELEMENTS) {
        let start = i + lt;
        if xml[start..].starts_with("<!--") {
            i = xml[start..].find("-->").map_or(xml.len(), |e| start + e + 3);
            continue;
        }
        if b.get(start + 1).is_some_and(|c| *c == b'/' || *c == b'?' || *c == b'!') {
            i = xml[start..].find('>').map_or(xml.len(), |e| start + e + 1);
            continue;
        }
        let Some(gt) = xml[start..].find('>') else { break };
        let tag = &xml[start + 1..start + gt];
        let self_closing = tag.ends_with('/');
        let tag = tag.trim_end_matches('/');
        let name_end = tag.find(char::is_whitespace).unwrap_or(tag.len());
        let name = &tag[..name_end];
        let attr = &tag[name_end..];
        i = start + gt + 1;
        if self_closing {
            out.push((name, attr, None));
        } else {
            let close = format!("</{name}>");
            let end = xml[i..].find(&close).map_or(xml.len(), |e| i + e);
            out.push((name, attr, Some(&xml[i..end])));
            i = (end + close.len()).min(xml.len());
        }
    }
    out
}

fn xform(attr: &str, fin: bool, r: &mut Read) -> Xform {
    let mut x = Xform::new();
    x.vars.clear();
    x.weight = if fin { 0.0 } else { 0.5 };
    x.animate = !fin;
    let mut params: Vec<(&str, f32)> = Vec::new();
    let mut symmetry = None;
    for (k, v) in r.attrs(attr) {
        let f = v.trim().parse::<f32>().ok();
        match k {
            // (one that is no number is never picked)
            "weight" => x.weight = f.map_or(0.5, |f| sane(f, 0.0)),
            // a walker's colour is its last one mixed with this: outside 0..1
            // it runs away, and one NaN stays with the walker for good
            "color" => x.color = sane(nums(v).first().copied().unwrap_or(0.0), 0.0).clamp(0.0, 1.0),
            "color_speed" => x.speed = num(v, 0.5).clamp(0.0, 1.0),
            "symmetry" => symmetry = f.map(|f| sane(f, 0.0)),
            "animate" => x.animate = f.unwrap_or(1.0) != 0.0,
            "opacity" => x.opacity = num(v, 1.0),
            "coefs" => x.c = affine(v, IDENTITY),
            "post" => x.post = affine(v, IDENTITY),
            "chaos" => {
                x.xaos = nums(v);
                if x.xaos.len() > MAX_XAOS {
                    x.xaos.truncate(MAX_XAOS);
                    r.cap(format!("the first {MAX_XAOS} numbers of a chaos list"));
                }
                for v in x.xaos.iter_mut() {
                    *v = sane(*v, 1.0);
                }
            }
            "var_color" | "name" | "plotmode" => {}
            _ => {
                if let Some(vi) = var::VARS.iter().find(|vi| vi.name == k) {
                    if x.vars.len() >= MAX_VARS {
                        r.cap(format!("the first {MAX_VARS} variations of an xform"));
                    } else if let Some(w) = f.filter(|w| !w.is_nan()) {
                        x.vars.push(VarUse { id: vi.id, w: sane(w, 0.0), p: var::defaults(vi.id) });
                    }
                } else if let (true, Some(f)) = (k.contains('_'), f) {
                    // given twice, the last one counts
                    match params.iter_mut().find(|p| p.0 == k) {
                        Some(p) => p.1 = f,
                        None => params.push((k, f)),
                    }
                } else if f.is_some() {
                    r.unknown(k);
                }
            }
        }
    }
    // older genomes (parser.c): symmetry s means colour speed (1 - s) / 2,
    // and a symmetric xform (s > 0) does not turn with the loop
    if let Some(s) = symmetry {
        x.speed = ((1.0 - s) / 2.0).clamp(0.0, 1.0);
        x.animate = s <= 0.0;
    }
    for (k, v) in params {
        let mut found = false;
        for u in x.vars.iter_mut() {
            if let Some(i) = var::info(u.id).params.iter().position(|p| *p == k) {
                u.p[i] = sane(v, u.p[i]);
                found = true;
            }
        }
        if !found && !var::VARS.iter().any(|vi| vi.params.contains(&k)) {
            r.unknown(k);
        }
    }
    if x.vars.is_empty() {
        x.vars.push(VarUse { id: 0, w: 1.0, p: [0.0; crate::genome::NP] });
    }
    x
}

/// The <motion> children of an xform: deltas over the loop.
fn motions(inner: &str, r: &mut Read) -> Vec<Motion> {
    let mut out = Vec::new();
    for (name, attr, _) in r.elements(inner) {
        if name != "motion" {
            continue;
        }
        if out.len() >= MAX_MOTIONS {
            r.cap(format!("the first {MAX_MOTIONS} motions of an xform"));
            break;
        }
        let mut m = Motion { freq: 1.0, c: [[0.0; 2]; 3], post: [[0.0; 2]; 3], ..Default::default() };
        let mut params: Vec<(&str, f32)> = Vec::new();
        for (k, v) in r.attrs(attr) {
            let f = v.trim().parse::<f32>().ok().map(|f| sane(f, 0.0));
            match k {
                "motion_frequency" => m.freq = num(v, 1.0),
                "fleece_extra" => m.extra = v.trim() == "1",
                "motion_function" => {
                    m.func = match v.trim() {
                        "triangle" => 1,
                        "hill" => 2,
                        _ => 0,
                    }
                }
                "weight" => m.weight = f.unwrap_or(0.0),
                "color" => m.color = sane(nums(v).first().copied().unwrap_or(0.0), 0.0),
                "color_speed" => m.speed = f.unwrap_or(0.0),
                "opacity" => m.opacity = f.unwrap_or(0.0),
                "coefs" => m.c = affine(v, [[0.0; 2]; 3]),
                "post" => m.post = affine(v, [[0.0; 2]; 3]),
                _ => {
                    if let Some(vi) = var::VARS.iter().find(|vi| vi.name == k) {
                        if m.vars.len() < MAX_VARS {
                            m.vars.push(VarUse { id: vi.id, w: f.unwrap_or(0.0), p: [0.0; crate::genome::NP] });
                        } else {
                            r.cap(format!("the first {MAX_VARS} variations of a motion"));
                        }
                    } else if let Some(f) = f {
                        params.push((k, f));
                    }
                }
            }
        }
        // parameter deltas go to their variation (added with weight 0 if absent)
        for (k, f) in params {
            if let Some(vi) = var::VARS.iter().find(|vi| vi.params.contains(&k)) {
                let i = vi.params.iter().position(|p| *p == k).unwrap();
                match m.vars.iter_mut().find(|u| u.id == vi.id) {
                    Some(u) => u.p[i] = sane(u.p[i] + f, 0.0),
                    None => {
                        let mut p = [0.0; crate::genome::NP];
                        p[i] = f;
                        m.vars.push(VarUse { id: vi.id, w: 0.0, p });
                    }
                }
            }
        }
        out.push(m);
    }
    out
}

/// The flames in `xml` with their flock ratings (fleece_rating, 0 if none),
/// and the attribute names it did not understand.
pub fn parse(xml: &str) -> (Vec<(Genome, i32)>, Vec<String>) {
    let r = read(xml);
    for c in &r.capped {
        eprintln!("fleece: a flame file past all bounds: only {c}");
    }
    (r.flames, r.unknown)
}

/// The text of a flame file, if it is not too large to be one.
pub fn load(path: &str) -> std::io::Result<String> {
    use std::io::Read;
    let mut s = String::new();
    std::fs::File::open(path)?.take(MAX_FILE + 1).read_to_string(&mut s)?;
    if s.len() as u64 > MAX_FILE {
        return Err(std::io::Error::other(format!("over {} MB, too large for a flame file", MAX_FILE >> 20)));
    }
    Ok(s)
}

/// The flames in `xml`, and what was left out.
pub fn read(xml: &str) -> Read {
    let mut r = Read::default();
    let mut stack = vec![(xml, 0)];
    while let Some((text, depth)) = stack.pop() {
        for (name, attr, inner) in r.elements(text) {
            if name != "flame" {
                if let Some(inner) = inner {
                    // <flames>, <pick> and the like hold flames
                    if depth < MAX_DEPTH {
                        stack.push((inner, depth + 1));
                    } else {
                        r.cap(format!("the flames up to {MAX_DEPTH} elements deep"));
                    }
                }
                continue;
            }
            if r.flames.len() >= MAX_FLAMES {
                r.cap(format!("the first {MAX_FLAMES} flames"));
                return r;
            }
            let mut g = Genome::empty();
            g.palette = vec![[0.0; 3]; 256];
            let mut size = (1280.0, 720.0);
            let mut scale = None;
            let mut zoom = 0.0;
            let mut have_palette = false;
            let mut rating = 0;
            let mut symmetry_kind = None;
            for (k, v) in r.attrs(attr) {
                let n = nums(v);
                // (center and scale tell below what is no number)
                let f = n.first().map(|v| v.clamp(-BIG, BIG)).filter(|v| !v.is_nan() || k == "scale");
                match k {
                    "name" => g.name = v.to_string(),
                    "nick" => {
                        let all: String = v.chars().filter(|c| !c.is_control()).collect();
                        // a list since fleece crossed the flames of several
                        let names: Vec<String> = all.split(", ").take(MAX_NICKS).map(|n| n.chars().take(NICK_LEN).collect()).collect();
                        g.nick = names.join(", ");
                    }
                    "fleece_nc" => g.nc = v.trim() == "1",
                    "size" if n.len() >= 2 => size = (n[0], n[1]),
                    "center" if n.len() >= 2 => g.center = [n[0], n[1]],
                    "scale" => scale = f,
                    "zoom" => zoom = f.unwrap_or(0.0),
                    "rotate" => g.rotate = f.unwrap_or(0.0),
                    "brightness" => g.brightness = f.unwrap_or(4.0),
                    // (the picture is raised to 1 / gamma)
                    "gamma" => g.gamma = f.unwrap_or(4.0).max(0.01),
                    "gamma_threshold" => g.gamma_threshold = f.unwrap_or(0.01),
                    "vibrancy" => g.vibrancy = f.unwrap_or(1.0),
                    "highlight_power" => g.highlight = f.unwrap_or(-1.0),
                    "background" if n.len() >= 3 => g.background = [n[0], n[1], n[2]].map(|v| sane(v, 0.0)),
                    "symmetry" => g.symmetry = f.unwrap_or(0.0) as i32,
                    "hue" => g.hue = f.unwrap_or(0.0),
                    "fleece_rating" => rating = f.unwrap_or(0.0) as i32,
                    "estimator_radius" => g.de[0] = f.unwrap_or(9.0).clamp(0.0, 1000.0),
                    "estimator_minimum" => g.de[1] = f.unwrap_or(0.0).clamp(0.0, 1000.0),
                    "estimator_curve" => g.de[2] = f.unwrap_or(0.4).clamp(0.0, 10.0),
                    "palette_mode" => g.palette_linear = v.trim() == "linear",
                    "supersample" => g.supersample = f.unwrap_or(1.0).clamp(1.0, 4.0) as u32,
                    "filter" => g.filter = f.unwrap_or(0.5).clamp(0.0, 4.0),
                    "cam_pitch" => g.cam.pitch = f.unwrap_or(0.0),
                    "cam_yaw" => g.cam.yaw = f.unwrap_or(0.0),
                    "cam_perspective" => g.cam.persp = f.unwrap_or(0.0),
                    "cam_zpos" => g.cam.zpos = f.unwrap_or(0.0),
                    "cam_dof" => g.cam.dof = f.unwrap_or(0.0),
                    "palette" => {
                        g.palette_index = f.unwrap_or(0.0) as i32;
                        g.palette = crate::genome::palette(g.palette_index, 0.0);
                        have_palette = true;
                    }
                    _ => {}
                }
            }
            g.scale = scale.unwrap_or(size.0 / 4.0) * 2f32.powf(zoom) / size.0.max(1.0);
            // (kept so small a scale would be written as 0, so large a one as no number)
            if g.scale > 0.0 && g.scale.is_finite() {
                g.scale = g.scale.clamp(1e-8, 1e12);
            }
            let mut n_xforms = 0;
            let body = inner.unwrap_or("");
            for (en, ea, ei) in r.elements(body) {
                match en {
                    "xform" => {
                        n_xforms += 1;
                        // (one past those kept: symmetry sees there is no room)
                        if g.xforms.len() <= crate::sample::MAXX {
                            let mut x = xform(ea, false, &mut r);
                            x.motion = ei.map(|i| motions(i, &mut r)).unwrap_or_default();
                            g.xforms.push(x);
                        }
                    }
                    "finalxform" => {
                        let mut x = xform(ea, true, &mut r);
                        x.motion = ei.map(|i| motions(i, &mut r)).unwrap_or_default();
                        g.fin = Some(x);
                    }
                    // flam3 turns <symmetry kind="N"/> into symmetry xforms when it loads
                    "symmetry" => {
                        let kind = attrs(ea).iter().find(|(k, _)| *k == "kind").and_then(|(_, v)| v.trim().parse::<i32>().ok());
                        if let Some(k) = kind {
                            symmetry_kind = Some(k);
                        }
                    }
                    "color" => {
                        let a = attrs(ea);
                        let i = a.iter().find(|(k, _)| *k == "index").and_then(|(_, v)| v.trim().parse::<usize>().ok());
                        let c = a.iter().find(|(k, _)| *k == "rgb").map(|(_, v)| nums(v));
                        if let (Some(i), Some(c)) = (i, c) {
                            if i < 256 && c.len() >= 3 {
                                g.palette[i] = [c[0], c[1], c[2]].map(|v| sane(v / 255.0, 0.0));
                                have_palette = true;
                            }
                        }
                    }
                    "palette" | "colors" => {
                        // hex RRGGBB (or 00RRGGBB / RRGGBBAA by count) in the text or a data attribute
                        let data = attrs(ea).into_iter().find(|(k, _)| *k == "data").map(|(_, v)| v).or(ei).unwrap_or("");
                        let hex: String = data.chars().filter(|c| c.is_ascii_hexdigit()).collect();
                        let per = if hex.len() >= 256 * 8 { 8 } else { 6 };
                        for i in 0..256.min(hex.len() / per) {
                            let e = &hex[i * per + (per - 6)..i * per + per];
                            let b = |j: usize| u8::from_str_radix(&e[j..j + 2], 16).unwrap_or(0) as f32 / 255.0;
                            g.palette[i] = [b(0), b(2), b(4)];
                            have_palette = true;
                        }
                    }
                    _ => {}
                }
            }
            if g.xforms.is_empty() {
                continue;
            }
            // an evolved Electric Sheep (no designer) is CC BY-NC
            if g.name.contains("electricsheep.") && g.nick.is_empty() {
                g.nc = true;
            }
            if let Some(k) = symmetry_kind {
                g.add_symmetry(&mut crate::rng::Rng::new(1), k);
            }
            g.center = g.center.map(|v| v.clamp(-BIG, BIG));
            // a few server genomes have center="nan nan" or scale="nan"
            if !(g.center[0].is_finite() && g.center[1].is_finite() && g.scale.is_finite() && g.scale > 0.0) {
                continue;
            }
            if !have_palette {
                g.palette = crate::genome::palette(0, 0.0);
            }
            if g.hue != 0.0 {
                g.palette = g
                    .palette
                    .iter()
                    .map(|&c| {
                        let mut h = crate::genome::rgb2hsv(c);
                        h[0] = (h[0] + g.hue * 6.0).rem_euclid(6.0);
                        crate::genome::hsv2rgb(h)
                    })
                    .collect();
            }
            g.xforms.truncate(crate::sample::MAXX);
            if g.name.is_empty() {
                g.name = format!("flame {}", r.flames.len() + 1);
            } else {
                g.name = g.name.chars().filter(|c| !c.is_control()).take(40).collect();
            }
            if n_xforms > crate::sample::MAXX {
                r.cut.push((g.name.clone(), n_xforms));
            }
            r.flames.push((g, rating));
        }
    }
    r
}

/// The flock file: every sheep as a <flame> with its rating.
pub fn write_flock(path: &str, sheep: &[(Genome, i32)]) -> std::io::Result<()> {
    let mut s = String::from("<flames name=\"fleece flock\">\n");
    for (g, r) in sheep {
        let x = g.to_flam3(1280, 720).replacen("<flame ", &format!("<flame fleece_rating=\"{r}\" "), 1);
        s.push_str(&x);
    }
    s.push_str("</flames>\n");
    replace(path, &s)
}

/// Writes a file whole or not at all (a full disk leaves the old one).
pub fn replace(path: &str, text: &str) -> std::io::Result<()> {
    if let Some(dir) = std::path::Path::new(path).parent() {
        std::fs::create_dir_all(dir)?;
    }
    let tmp = format!("{path}.new");
    std::fs::write(&tmp, text)?;
    std::fs::rename(tmp, path)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rng::Rng;
    use std::time::{Duration, Instant};

    fn bundled() -> Vec<String> {
        let mut f: Vec<_> = std::fs::read_dir(concat!(env!("CARGO_MANIFEST_DIR"), "/sheep"))
            .unwrap()
            .map(|e| e.unwrap().path())
            .filter(|p| p.extension().is_some_and(|x| x == "flam3"))
            .collect();
        f.sort();
        f.iter().map(|p| std::fs::read_to_string(p).unwrap()).collect()
    }

    /// Every number of a flame is one the renderer can live with.
    fn fit(g: &Genome) {
        let ok = |v: &f32| v.is_finite() && v.abs() <= BIG;
        let affine_ok = |a: &Affine| a.iter().flatten().all(ok);
        let vars_ok = |v: &[VarUse]| v.len() <= MAX_VARS && v.iter().all(|u| ok(&u.w) && u.p.iter().all(ok));
        assert!(!g.xforms.is_empty() && g.xforms.len() <= crate::sample::MAXX);
        for x in g.xforms.iter().chain(&g.fin) {
            assert!([x.weight, x.opacity].iter().all(ok), "{x:?}");
            assert!((0.0..=1.0).contains(&x.color) && (0.0..=1.0).contains(&x.speed), "{x:?}");
            assert!(affine_ok(&x.c) && affine_ok(&x.post) && vars_ok(&x.vars) && !x.vars.is_empty(), "{x:?}");
            assert!(x.xaos.len() <= MAX_XAOS && x.xaos.iter().all(ok) && x.motion.len() <= MAX_MOTIONS);
            for m in &x.motion {
                assert!([m.freq, m.weight, m.color, m.speed, m.opacity].iter().all(ok), "{m:?}");
                assert!(affine_ok(&m.c) && affine_ok(&m.post) && vars_ok(&m.vars), "{m:?}");
            }
        }
        assert!(g.palette.len() == 256 && g.palette.iter().flatten().all(ok));
        assert!(g.center.iter().chain(&g.background).chain(&g.de).all(ok));
        assert!([g.hue, g.rotate, g.brightness, g.gamma, g.gamma_threshold, g.vibrancy, g.highlight, g.filter].iter().all(ok));
        assert!([g.cam.pitch, g.cam.yaw, g.cam.persp, g.cam.zpos, g.cam.dof].iter().all(ok));
        assert!(g.scale > 0.0 && ok(&g.scale) && (1..=4).contains(&g.supersample));
    }

    /// What the chaos game is given, and what the CPU makes of it.
    fn runs(g: &Genome) {
        let mut s = Box::new(crate::sample::Sample::default());
        g.moved(0.3, true).sample(0.4, 640, 360, &mut s);
        assert!(s.cam.iter().chain(&s.proj).all(|v| v.is_finite()));
        for x in s.xf.iter() {
            assert!(x.c.iter().chain(&x.post).chain(&x.vw).chain(x.vp.iter().flatten()).all(|v| !v.is_nan()), "{x:?}");
        }
        let mut pts = Vec::new();
        crate::cpu::sample_points(&s, 2000, 1, &mut pts);
        if !crate::sample::variation_ids(std::slice::from_ref(&*s)).contains(&crate::sample::THREE_D) {
            assert!(pts.iter().all(|p| (0.0..=1.0).contains(&p[2])));
        }
    }

    #[test]
    fn the_bundled_sheep_are_within_all_bounds() {
        for x in bundled() {
            let r = read(&x);
            assert!(r.capped.is_empty(), "{:?}", r.capped);
            r.flames.iter().for_each(|(g, _)| fit(g));
        }
    }

    #[test]
    fn numbers_that_are_none_are_cleaned() {
        let flame = |x: &str| format!(r#"<flame name="a" size="100 100" scale="25" center="0 0">{x}</flame>"#);
        for bad in ["nan", "-nan", "inf", "-inf", "1e39", "-9e99", "3e38"] {
            let x = format!(
                r#"<xform weight="{bad}" color="{bad}" color_speed="{bad}" opacity="{bad}" julian="{bad}" julian_power="{bad}" linear="1" coefs="{bad} 0 0 1 {bad} 0" post="1 {bad} 0 1 0 0" chaos="{bad} 1"><motion motion_frequency="{bad}" color="{bad}" julian="{bad}" julian_dist="{bad}" coefs="{bad} 0 0 0 0 0"/></xform><xform weight="1" color="1" symmetry="{bad}" spherical="1"/><color index="3" rgb="{bad} 0 0"/>"#
            );
            let whole = format!(
                r#"<flame name="b" size="100 100" scale="25" center="0 0" rotate="{bad}" hue="{bad}" brightness="{bad}" gamma="{bad}" vibrancy="{bad}" filter="{bad}" supersample="{bad}" background="{bad} 0 0" estimator_radius="{bad}" cam_pitch="{bad}" cam_dof="{bad}">{x}</flame>"#
            );
            for (g, _) in [flame(&x), whole].iter().flat_map(|f| parse(f).0) {
                fit(&g);
                runs(&g);
                // and again from the flock file
                let (back, _) = parse(&g.to_flam3(1280, 720)).0.remove(0);
                fit(&back);
            }
        }
        // the colour alone is put right, the rest of the xform is as it was
        let (g, _) = parse(&flame(r#"<xform weight="2" color="nan" swirl="0.5" coefs="1 2 3 4 5 6"/>"#)).0.remove(0);
        let x = &g.xforms[0];
        assert_eq!((x.weight, x.color, x.vars[0].w, x.c), (2.0, 0.0, 0.5, [[1.0, 2.0], [3.0, 4.0], [5.0, 6.0]]));
    }

    #[test]
    fn no_file_is_work_without_end() {
        let flame = |x: &str| format!(r#"<flame name="a" size="100 100" scale="25" center="0 0">{x}</flame>"#);
        let many = |n: usize, f: &dyn Fn(usize) -> String| (0..n).map(f).collect::<String>();
        let xf = r#"<xform weight="1" linear="1"/>"#;
        let files = [
            ("unclosed tags", many(300_000, &|_| "<a>".into())),
            ("unclosed distinct tags", many(100_000, &|i| format!("<a{i}>"))),
            ("closed nested tags", many(50_000, &|i| format!("<a{i}>")) + &many(50_000, &|i| format!("</a{}>", 49_999 - i))),
            ("unknown attributes", flame(&format!("<xform weight=\"1\" {}/>", many(200_000, &|i| format!("x{i}=\"1\" "))))),
            ("unknown attributes in many xforms", flame(&many(16, &|j| format!("<xform weight=\"1\" {}/>", many(1000, &|i| format!("x_{j}_{i}=\"1\" ")))))),
            ("repeated variations", flame(&format!("<xform weight=\"1\" {}/>", many(100_000, &|_| "julian=\"1\" julian_power=\"2\" ".into())))),
            ("a motion's", flame(&format!("<xform weight=\"1\" linear=\"1\"><motion {}/></xform>", many(100_000, &|_| "julian=\"1\" julian_power=\"2\" ".into())))),
            ("motions", flame(&format!("<xform weight=\"1\" linear=\"1\">{}</xform>", many(100_000, &|_| "<motion linear=\"1\"/>".into())))),
            ("chaos", flame(&format!("<xform weight=\"1\" linear=\"1\" chaos=\"{}\"/>", many(500_000, &|_| "1 ".into())))),
            ("elements", many(1_000_000, &|_| "<a/>".into())),
            ("flames", many(30_000, &|_| flame(xf))),
        ];
        for (what, x) in files {
            let t = Instant::now();
            let r = read(&x);
            assert!(t.elapsed() < Duration::from_secs(5), "{what}: {:?}", t.elapsed());
            assert!(!r.capped.is_empty() || r.unknown.len() == MAX_UNKNOWN + 1, "{what}: nothing said");
            assert!(r.flames.len() <= MAX_FLAMES && r.unknown.len() <= MAX_UNKNOWN + 1);
            r.flames.iter().take(3).for_each(|(g, _)| fit(g));
        }
        for kind in ["2000000000", "-2000000000", "-2147483648", "2147483647"] {
            let t = Instant::now();
            let (g, _) = parse(&flame(&format!("{xf}<symmetry kind=\"{kind}\"/>"))).0.remove(0);
            assert!(t.elapsed() < Duration::from_millis(100) && g.xforms.len() == 16, "{kind}: {}", g.xforms.len());
        }
    }

    #[test]
    fn what_is_cut_is_told() {
        let x = r#"<xform weight="1" linear="1"/>"#;
        let f = |n: usize| format!(r#"<flame name="n{n}" size="9 9" scale="2" center="0 0">{}</flame>"#, x.repeat(n));
        let r = read(&(f(16) + &f(17) + &f(51)));
        assert_eq!(r.cut, [("n17".to_string(), 17), ("n51".to_string(), 51)]);
        assert!(r.flames.iter().all(|(g, _)| g.xforms.len() == 16) && r.capped.is_empty());
    }

    #[test]
    fn a_long_credit_survives_the_flock_file() {
        let names: Vec<String> = (0..40).map(|i| format!("designer number {i}")).collect();
        let mut g = Genome::random(1);
        g.nick = names.join(", ");
        let (back, _) = parse(&g.to_flam3(1280, 720)).0.remove(0);
        assert_eq!(back.nick, g.nick);
        // one name alone is cut where it was
        let (one, _) = parse(&g.to_flam3(1280, 720).replace(&g.nick, &"x".repeat(99))).0.remove(0);
        assert_eq!(one.nick, "x".repeat(32));
    }

    /// Real files damaged at random: read in good time, and fit to render.
    #[test]
    fn damaged_files_are_read_or_refused() {
        let files = bundled();
        let mut r = Rng::new(20261224);
        let words = [
            "nan", "inf", "-inf", "1e38", "-1e38", "1e-45", "0", "-1", "99999999999", "\"", "'", "<", ">", "/>", "=", "<flame ", "</flame>", "<xform ", "</xform>",
            "<motion ", "<symmetry kind=\"-2147483648\"/>", "<!--", "-->", " ", "\u{0}", "\u{e9}", "\u{1f411}", " color=\"nan\"", " chaos=\"inf 0\"", " julian=\"1e30\"", " cam_dof=\"9e9\"",
            " cam_perspective=\"nan\"",
        ];
        let (t, mut flames) = (Instant::now(), 0);
        for round in 0..12_000 {
            let mut c: Vec<char> = files[r.below(files.len() as u32) as usize].chars().collect();
            for _ in 0..1 + r.below(12) {
                let at = r.below(c.len().max(1) as u32) as usize;
                let end = (at + 1 + r.below(40) as usize).min(c.len());
                match r.below(5) {
                    // a word in the place of a number, or anywhere
                    0 | 1 => {
                        let w = r.pick(&words);
                        // (within the xforms more often than in the long palette)
                        let head = c.iter().collect::<String>().find("<color").map_or(c.len(), |b| b.min(c.len()));
                        let from = r.below(head.max(1) as u32) as usize;
                        let from = (from..c.len()).find(|&i| c[i].is_ascii_digit()).unwrap_or(at.min(c.len()));
                        let to = (from..c.len()).find(|&i| !(c[i].is_ascii_digit() || c[i] == '.')).unwrap_or(from);
                        c.splice(from..to, w.chars());
                    }
                    2 => drop(c.drain(at.min(end)..end)),
                    3 => {
                        let piece = c[at.min(end)..end].to_vec();
                        let to = r.below(c.len() as u32 + 1) as usize;
                        c.splice(to..to, piece);
                    }
                    _ => c.truncate(if r.below(8) == 0 { at } else { c.len() }),
                }
                if c.is_empty() {
                    break;
                }
            }
            let x: String = c.into_iter().collect();
            let one = Instant::now();
            let got = read(&x).flames;
            assert!(one.elapsed() < Duration::from_secs(1), "round {round}");
            for (g, _) in got.iter().take(4) {
                fit(g);
                runs(g);
                for (b, _) in parse(&g.to_flam3(1280, 720)).0 {
                    fit(&b);
                }
                flames += 1;
            }
        }
        assert!(flames > 4000, "{flames} flames");
        eprintln!("{flames} flames from damaged files in {:.1} s", t.elapsed().as_secs_f64());
    }
}
