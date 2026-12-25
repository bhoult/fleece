//! Morphing one genome into another as flam3 does for Electric Sheep's
//! edges (interpolation.c): pad both to the same xforms (flam3_align, with
//! its special padding for spherical-like and fan / rings variations),
//! interpolate each affine column in log-polar form (angles unwrapped, and
//! kept turning the same way when one side is a symmetry xform), palettes in
//! HSV with the hue taking the short way round, everything else linearly.

use std::sync::atomic::Ordering::Relaxed;
use crate::genome::{Affine, Genome, IDENTITY, VarUse, Xform, hsv2rgb, rgb2hsv};
use crate::var;
use core::f32::consts::PI;

const EPS: f32 = 1e-10;

/// A padding xform (initialize_xforms) shaped after its non-padding partner.
fn pad_for(other: &Xform, index: usize) -> Xform {
    let mut x = Xform::new();
    x.weight = 0.0;
    x.color = (index & 1) as f32;
    x.padding = true;
    x.vars.clear();
    let has = |id: i32| other.vars.iter().any(|v| v.id == id && v.w > 0.0);
    // spherical-like: a 180-degree turned identity with linear weight -1
    if [2, 38, 32, 33, 5, 79, 78].iter().any(|&id| has(id)) {
        x.vars.push(VarUse { id: 0, w: -1.0, p: [0.0; crate::genome::NP] });
        x.c = [[-1.0, 0.0], [0.0, -1.0], [0.0, 0.0]];
        return x;
    }
    let mut found = 0;
    for (id, p) in [
        (40, [0.0; 8]),
        (26, [0.0; 8]),
        (25, [0.0; 8]),
        (23, [1.0, 1.0, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0]),
        (30, [0.0, other.var(30).map_or(0.0, |v| v.p[1]), 0.0, 0.0, 0.0, 0.0, 0.0, 0.0]),
        (39, [0.0; 8]),
        // super_shape: n1 = n2 = n3 = 2, rnd = holes = 0, m kept
        (50, [0.0, other.var(50).map_or(0.0, |v| v.p[1]), 2.0, 2.0, 2.0, 0.0, 0.0, 0.0]),
    ] {
        if has(id) {
            x.vars.push(VarUse { id, w: 1.0, p });
            found += 1;
        }
    }
    if found == 0 {
        for id in [22, 21] {
            if has(id) {
                x.vars.push(VarUse { id, w: 1.0, p: [0.0; crate::genome::NP] });
                found += 1;
            }
        }
        if found > 0 {
            x.c = [[0.0, 1.0], [1.0, 0.0], [0.0, 0.0]];
        }
    }
    if found == 0 {
        x.vars.push(VarUse { id: 0, w: 1.0, p: [0.0; crate::genome::NP] });
    } else {
        let n = x.vars.len() as f32;
        for v in x.vars.iter_mut() {
            v.w /= n;
        }
    }
    x
}

fn pad_final() -> Xform {
    let mut x = Xform::new();
    x.weight = 0.0;
    x.animate = false;
    x.speed = 0.0;
    x.padding = true;
    x
}

/// Both genomes with the same xforms (and both with or without a final).
pub fn align(a: &Genome, b: &Genome) -> (Genome, Genome) {
    let (mut a, mut b) = (a.clone(), b.clone());
    let n = a.xforms.len().max(b.xforms.len());
    for i in a.xforms.len()..n {
        let x = pad_for(&b.xforms[i], i);
        a.xforms.push(x);
    }
    for i in b.xforms.len()..n {
        let x = pad_for(&a.xforms[i], i);
        b.xforms.push(x);
    }
    if a.fin.is_some() || b.fin.is_some() {
        a.fin.get_or_insert_with(pad_final);
        b.fin.get_or_insert_with(pad_final);
    }
    (a, b)
}

/// The angle and length of each linear column, with flam3's zero-length rule.
fn polar(c: &Affine) -> ([f32; 2], [f32; 2]) {
    let mut ang = [0.0; 2];
    let mut mag = [0.0; 2];
    for col in 0..2 {
        ang[col] = c[col][1].atan2(c[col][0]);
        mag[col] = (c[col][0] * c[col][0] + c[col][1] * c[col][1]).sqrt();
    }
    if mag[0] == 0.0 && mag[1] != 0.0 {
        ang[0] = ang[1];
    } else if mag[1] == 0.0 && mag[0] != 0.0 {
        ang[1] = ang[0];
    }
    (ang, mag)
}

/// flam3's log interpolation of one affine between `a` (weight 1 - t) and `b`.
/// `wind`: how each column's angle goes from one to the other.
fn interp_affine(a: &Affine, b: &Affine, t: f32, wind: [Wind; 2]) -> Affine {
    let (mut aa, am) = polar(a);
    let (mut ba, bm) = polar(b);
    for col in 0..2 {
        match wind[col] {
            Wind::Plain(None) => ba[col] = short(aa[col], ba[col]),
            Wind::Plain(Some(w)) => {
                let refang = w - 2.0 * PI;
                (aa[col], ba[col]) = (settle(aa[col], refang), settle(ba[col], refang));
            }
            Wind::Angles(x, y) => (aa[col], ba[col]) = (x, y),
            Wind::Ref { w, still_a, rel } => {
                let refang = w - 2.0 * PI;
                (aa[col], ba[col]) = (settle(aa[col], refang), settle(ba[col], refang));
                let still = if still_a { &mut aa[col] } else { &mut ba[col] };
                *still = agree(*still, refang + rel);
            }
            Wind::Short(way) => {
                ba[col] = short(aa[col], ba[col]);
                ba[col] = agree(ba[col], aa[col] + way);
            }
        }
    }
    let mut out = [[0.0; 2]; 3];
    for col in 0..2 {
        let ang = aa[col] * (1.0 - t) + ba[col] * t;
        let lin = am[col].ln() < -10.0 || bm[col].ln() < -10.0;
        let mag = if lin { am[col] * (1.0 - t) + bm[col] * t } else { (am[col].ln() * (1.0 - t) + bm[col].ln() * t).exp() };
        out[col] = [mag * ang.cos(), mag * ang.sin()];
        out[2][col] = a[2][col] * (1.0 - t) + b[2][col] * t;
    }
    out
}

/// How a column's angle goes from one side's to the other's. What there is
/// to choose is settled once an edge, on the pair as it stands unturned and
/// unmoved: chosen anew each instant, the rounding (between opposite columns)
/// or a motion element could take it round the other way midway, and the
/// blend would snap.
#[derive(Clone, Copy)]
enum Wind {
    /// flam3's own, afresh each instant (classic): the short way, or both
    /// within 2 pi below the reference
    Plain(Option<f32>),
    /// the short way, which is this far
    Short(f32),
    /// flam3's asymmetric reference angle: both within 2 pi below `w`, the
    /// side that does not turn `rel` above its lower end
    Ref { w: f32, still_a: bool, rel: f32 },
    /// from and to these
    Angles(f32, f32),
}

/// `b` moved by a turn if that is nearer to `a` (exactly opposite: by rounding).
fn short(a: f32, b: f32) -> f32 {
    let d = b - a;
    if d > PI + EPS {
        b - 2.0 * PI
    } else if d < -(PI - EPS) {
        b + 2.0 * PI
    } else {
        b
    }
}

/// `v` within a turn above `refang`.
fn settle(mut v: f32, refang: f32) -> f32 {
    while v < refang {
        v += 2.0 * PI;
    }
    while v > refang + 2.0 * PI {
        v -= 2.0 * PI;
    }
    v
}

/// `v`, or a turn or more from it if that is where `to` is (left to the bit
/// if it is already there).
fn agree(v: f32, to: f32) -> f32 {
    let turns = ((to - v) / (2.0 * PI)).round();
    if turns == 0.0 { v } else { v + turns * 2.0 * PI }
}

/// An edge's pair (aligned) as it stands without motion elements, and, for an
/// edge that did not begin at a turn's start, the angle it began at and how
/// far it has turned since (radians, not wrapped).
pub struct Base<'a> {
    pub a: &'a Genome,
    pub b: &'a Genome,
    pub spin: Option<(f32, f32)>,
}

/// The winds of an aligned pair of xforms, `a` and `b` now (moved, unturned),
/// `a0` and `b0` without motion. When exactly one side doesn't turn (a
/// symmetry xform), flam3 keeps both within a turn above the turning side's
/// own angle, where its edges begin. An edge begun elsewhere in the turn has
/// the reference where it began, and the turning side's angle runs on from
/// there: wrapped, it would drop by a turn midway.
fn winds(a: &Xform, b: &Xform, a0: &Xform, b0: &Xform, spin: Option<(f32, f32)>) -> [Wind; 2] {
    let [aa, ba, aa0, ba0] = [a, b, a0, b0].map(|x| polar(&x.c).0);
    std::array::from_fn(|col| {
        let (aa, ba, aa0, ba0) = (aa[col], ba[col], aa0[col], ba0[col]);
        if a.animate == b.animate {
            return Wind::Short(short(aa0, ba0) - aa0);
        }
        // the side that turns (as it is, and unmoved) and the one that doesn't
        let still_a = b.animate;
        let (turning, turning0, still, still0) = if still_a { (ba, ba0, aa, aa0) } else { (aa, aa0, ba, ba0) };
        match spin {
            None => {
                let ref_of = |aa: f32, ba: f32| if still_a { short(aa, ba) } else { aa };
                let (w, w0) = (ref_of(aa, ba) + 2.0 * PI, ref_of(aa0, ba0) + 2.0 * PI);
                Wind::Ref { w, still_a, rel: settle(still0, w0 - 2.0 * PI) - (w0 - 2.0 * PI) }
            }
            Some((start, turned)) => {
                let from = turning0 + start;
                let x = agree(turning, turning0) + start + turned;
                let y = agree(still, from + (still0 - from).rem_euclid(2.0 * PI));
                if still_a { Wind::Angles(y, x) } else { Wind::Angles(x, y) }
            }
        }
    })
}

/// flam3's winds of `a` and `b` as they stand, for classic.
fn plain_winds(a: &Xform, b: &Xform) -> [Wind; 2] {
    let (aa, ba) = (polar(&a.c).0, polar(&b.c).0);
    std::array::from_fn(|col| {
        Wind::Plain(match (a.animate, b.animate) {
            (true, false) => Some(aa[col] + 2.0 * PI),
            (false, true) => Some(short(aa[col], ba[col]) + 2.0 * PI),
            _ => None,
        })
    })
}

/// Both columns the short way, from `a` to `b` as they stand.
fn shorts(a: &Affine, b: &Affine) -> [Wind; 2] {
    let (aa, ba) = (polar(a).0, polar(b).0);
    std::array::from_fn(|col| Wind::Short(short(aa[col], ba[col]) - aa[col]))
}

fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

/// The xform between aligned `a` and `b`; the affines are given already turned.
/// (`wind`), their post transforms the short way of `post`.
fn interp_xform(a: &Xform, b: &Xform, ac: &Affine, bc: &Affine, t: f32, wind: [Wind; 2], post: [Wind; 2]) -> Xform {
    let mut x = Xform::new();
    x.weight = lerp(a.weight, b.weight, t).max(0.0);
    x.color = lerp(a.color, b.color, t).clamp(0.0, 1.0);
    x.speed = lerp(a.speed, b.speed, t).clamp(0.0, 1.0);
    x.opacity = lerp(a.opacity, b.opacity, t);
    x.animate = if t < 0.5 { a.animate } else { b.animate };
    x.turning = Some(lerp(a.animate as u8 as f32, b.animate as u8 as f32, t));
    x.c = interp_affine(ac, bc, t, wind);
    x.post = if a.post == IDENTITY && b.post == IDENTITY {
        IDENTITY
    } else {
        interp_affine(&a.post, &b.post, t, post)
    };
    // the union of the variations; a side without one has weight 0 and the
    // other side's parameters
    let mut ids: Vec<i32> = a.vars.iter().chain(b.vars.iter()).map(|v| v.id).collect();
    ids.sort();
    ids.dedup();
    x.vars = ids
        .into_iter()
        .filter_map(|id| {
            let va = a.var(id);
            let vb = b.var(id);
            let (wa, pa) = va.map_or((0.0, None), |v| (v.w, Some(v.p)));
            let (wb, pb) = vb.map_or((0.0, None), |v| (v.w, Some(v.p)));
            let pa = pa.or(pb).unwrap_or(var::defaults(id));
            let pb = pb.unwrap_or(pa);
            let w = lerp(wa, wb, t);
            (w != 0.0).then(|| VarUse { id, w, p: std::array::from_fn(|i| lerp(pa[i], pb[i], t)) })
        })
        .collect();
    let n = a.xaos.len().max(b.xaos.len());
    if n > 0 {
        x.xaos = (0..n)
            .map(|j| lerp(a.xaos.get(j).copied().unwrap_or(1.0), b.xaos.get(j).copied().unwrap_or(1.0), t).max(0.0))
            .collect();
    }
    x
}

/// The palette between `a` and `b`: HSV, hue the short way round.
pub fn interp_palette(a: &[[f32; 3]], b: &[[f32; 3]], t: f32) -> Vec<[f32; 3]> {
    a.iter()
        .zip(b.iter())
        .map(|(ca, cb)| {
            let mut ha = rgb2hsv(*ca);
            let hb = rgb2hsv(*cb);
            if hb[0] - ha[0] > 3.0 {
                ha[0] += 6.0;
            } else if ha[0] - hb[0] > 3.0 {
                ha[0] -= 6.0;
            }
            let h = [lerp(ha[0], hb[0], t), lerp(ha[1], hb[1], t), lerp(ha[2], hb[2], t)];
            let c = hsv2rgb(h);
            [c[0].clamp(0.0, 1.0), c[1].clamp(0.0, 1.0), c[2].clamp(0.0, 1.0)]
        })
        .collect()
}

/// sheep_edge: `a` and `b` (aligned) both turned by `angle`, blended at `t`
/// (already eased). The result is flattened with angle 0.
pub fn edge(a: &Genome, b: &Genome, angle: f32, t: f32) -> Genome {
    edge_from(a, b, angle, t, &Base { a, b, spin: None })
}

/// `edge` of a pair whose motion elements have been applied, or which began
/// anywhere in the turn (`base`).
pub fn edge_from(a: &Genome, b: &Genome, angle: f32, t: f32, base: &Base) -> Genome {
    let classic = crate::genome::CLASSIC.load(Relaxed);
    let (s, c) = angle.sin_cos();
    let turn = |x: &Xform| if x.animate { crate::genome::rotate_linear(&x.c, s, c) } else { x.c };
    let mut g = a.clone();
    g.xforms = a
        .xforms
        .iter()
        .zip(b.xforms.iter())
        .zip(base.a.xforms.iter().zip(base.b.xforms.iter()))
        .map(|((xa, xb), (a0, b0))| {
            if classic {
                return interp_xform(xa, xb, &turn(xa), &turn(xb), t, plain_winds(xa, xb), [Wind::Plain(None); 2]);
            }
            interp_xform(xa, xb, &turn(xa), &turn(xb), t, winds(xa, xb, a0, b0, base.spin), shorts(&a0.post, &b0.post))
        })
        .collect();
    for x in g.xforms.iter_mut() {
        // already turned
        x.animate = false;
        if classic {
            x.turning = None;
        }
    }
    g.fin = match (&a.fin, &b.fin) {
        (Some(fa), Some(fb)) if classic => Some(interp_xform(fa, fb, &fa.c, &fb.c, t, [Wind::Plain(None); 2], [Wind::Plain(None); 2])),
        (Some(fa), Some(fb)) => {
            let (a0, b0) = (base.a.fin.as_ref().unwrap_or(fa), base.b.fin.as_ref().unwrap_or(fb));
            Some(interp_xform(fa, fb, &fa.c, &fb.c, t, shorts(&a0.c, &b0.c), shorts(&a0.post, &b0.post)))
        }
        _ => None,
    };
    g.palette = interp_palette(&a.palette, &b.palette, t);
    g.center = [lerp(a.center[0], b.center[0], t), lerp(a.center[1], b.center[1], t)];
    g.scale = lerp(a.scale, b.scale, t);
    g.rotate = lerp(a.rotate, b.rotate, t);
    g.brightness = lerp(a.brightness, b.brightness, t);
    g.gamma = lerp(a.gamma, b.gamma, t);
    g.gamma_threshold = lerp(a.gamma_threshold, b.gamma_threshold, t);
    g.vibrancy = lerp(a.vibrancy, b.vibrancy, t);
    g.highlight = lerp(a.highlight, b.highlight, t);
    for i in 0..3 {
        g.background[i] = lerp(a.background[i], b.background[i], t);
        g.de[i] = lerp(a.de[i], b.de[i], t);
    }
    g.filter = lerp(a.filter, b.filter, t);
    g.supersample = if t < 0.5 { a.supersample } else { b.supersample };
    g.cam = crate::genome::Cam3 {
        pitch: lerp(a.cam.pitch, b.cam.pitch, t),
        yaw: lerp(a.cam.yaw, b.cam.yaw, t),
        persp: lerp(a.cam.persp, b.cam.persp, t),
        zpos: lerp(a.cam.zpos, b.cam.zpos, t),
        dof: lerp(a.cam.dof, b.cam.dof, t),
    };
    g.name = if t < 0.5 { a.name.clone() } else { b.name.clone() };
    g
}

/// flam3's smoother: 3t^2 - 2t^3.
pub fn smoother(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::breed::{Flock, add_wobble};

    /// A few hundred pairs, aligned: of the genebank's and of the breeder's
    /// random ones, half of them with fleece's motion too (palettes cut to
    /// one colour: they are not in question).
    fn pairs() -> Vec<(Genome, Genome)> {
        let mut flock = Flock::new(3);
        let bank = crate::load_genebank().0;
        assert!(bank.len() > 50);
        let mut all: Vec<Genome> = (0..150).map(|k| bank[k * 7919 % bank.len()].clone()).collect();
        all.extend((0..150).map(|_| flock.conceive()));
        for (k, g) in all.iter_mut().enumerate() {
            if k % 2 == 0 {
                add_wobble(g, k as u32);
            }
            g.palette.truncate(1);
        }
        // neighbours of a kind, and across the kinds
        (0..300).map(|k| align(&all[k], &all[(k + 1 + 150 * (k % 3 / 2)) % 300])).collect()
    }

    /// What is seen of an xform: its affine as turned, its weight as the
    /// music would have it (0.6 up for those that turn), its colour.
    fn seen(x: &Xform, angle: f32) -> (Affine, f32, f32) {
        let (s, c) = angle.sin_cos();
        let share = x.turning.unwrap_or(x.animate as u8 as f32);
        (if x.animate { crate::genome::rotate_linear(&x.c, s, c) } else { x.c }, x.weight * (1.0 + 0.6 * share), x.color)
    }

    /// The largest step of an xform over the edge begun at `phase` (0 to 1 of
    /// a turn), from the loop before it to the one after, against the largest
    /// that turning and blending explain; `now`: the edge at (angle in this
    /// turn, eased time, radians turned).
    fn worst(a: &Genome, b: &Genome, phase: f64, now: impl Fn(&Genome, &Genome, f32, f32, f32) -> Genome) -> (f32, String) {
        const N: usize = 384;
        use std::f64::consts::TAU;
        let at = |i: i32| {
            let u = (i as f64 / N as f64).clamp(0.0, 1.0);
            let p = phase + i as f64 / N as f64;
            let blend = p.rem_euclid(1.0);
            let angle = (TAU * blend) as f32;
            let (ma, mb) = (a.moved(blend as f32, true), b.moved(blend as f32, true));
            let view = |g: &Genome, angle| g.xforms.iter().map(|x| seen(x, angle)).collect::<Vec<_>>();
            let v = match i {
                i if i < 0 => view(&ma, angle),
                i if i > N as i32 => view(&mb, angle),
                _ => view(&now(&ma, &mb, angle, smoother(u as f32), (TAU * u) as f32), 0.0),
            };
            (v, ma, mb)
        };
        let note = |most: &mut (f32, String), x: f32, what: String| {
            if x > most.0 {
                *most = (x, what);
            }
        };
        let len = |c: [f32; 2]| c[0].hypot(c[1]);
        let apart = |p: [f32; 2], q: [f32; 2]| len([p[0] - q[0], p[1] - q[1]]);
        let n = N as f32;
        let mut most = (0.0f32, String::new());
        let mut last = at(-1);
        for i in 0..=N as i32 + 1 {
            let new = at(i);
            for k in 0..new.0.len() {
                let ((c0, w0, h0), (c1, w1, h1)) = (last.0[k], new.0[k]);
                let sides = [(&last.1.xforms[k], &new.1.xforms[k]), (&last.2.xforms[k], &new.2.xforms[k])];
                // (what the motion elements moved)
                let own = |f: &dyn Fn(&Xform, &Xform) -> f32| sides.iter().map(|(x, y)| f(x, y)).sum::<f32>();
                for col in 0..2 {
                    let m = len(c0[col]).max(len(c1[col]));
                    let [p, q] = [&new.1, &new.2].map(|g| len(g.xforms[k].c[col]).max(1e-6));
                    let ratio = (p / q).ln().abs();
                    // a turn, at most two and a half blended away at up to
                    // 1.5 times the pace, and the lengths' ratio
                    let turns = (2.0 * PI + 1.5 * (5.0 * PI + ratio)) / n;
                    let own = own(&|x, y| apart(x.c[col], y.c[col]) / len(x.c[col]).min(len(y.c[col])).max(1e-6));
                    // (a column shorter than e^-10 is blended straight)
                    let short = if p.min(q) < 5e-5 { 1.5 * p.max(q) / n } else { 0.0 };
                    note(&mut most, (apart(c0[col], c1[col]) - short) / (m * (turns + 2.0 * own) + 1e-4), format!("column {col} of {k} at {i}: {:?} to {:?}", c0[col], c1[col]));
                }
                let (x, y) = (&new.1.xforms[k], &new.2.xforms[k]);
                let own_c = own(&|x, y| apart(x.c[2], y.c[2]));
                note(&mut most, apart(c0[2], c1[2]) / (1.6 * apart(x.c[2], y.c[2]) / n + own_c + 1e-4), format!("place of {k} at {i}"));
                let (wx, wy) = (x.weight.max(y.weight), own(&|x, y| (x.weight - y.weight).abs()));
                note(&mut most, (w0 - w1).abs() / (1.6 * 2.2 * wx / n + 2.0 * wy + 1e-4), format!("weight of {k} at {i}: {w0} to {w1}"));
                let own_h = own(&|x, y| (x.color - y.color).abs());
                note(&mut most, (h0 - h1).abs() / (1.6 / n + own_h + 1e-4), format!("colour of {k} at {i}: {h0} to {h1}"));
            }
            last = new;
        }
        most
    }

    /// No xform's affine, weight or colour steps over a morph more than
    /// smooth motion explains, wherever in the turn it begins; flam3's own
    /// winding, wrapping with the loop, does when begun elsewhere than at 0.
    #[test]
    fn edges_are_smooth_from_any_phase() {
        let phases = [0.0, 0.03, 0.21, 0.5, 0.68, 0.97];
        let (mut new, mut old, mut lopsided, mut bad) = (0.0f32, 0, 0, 0);
        for (k, (a, b)) in pairs().iter().enumerate() {
            lopsided += a.xforms.iter().zip(&b.xforms).any(|(x, y)| x.animate != y.animate) as u32;
            for phase in phases {
                let start = (phase * std::f64::consts::TAU) as f32;
                let w = worst(a, b, phase, |ma, mb, angle, t, turned| {
                    let spin = (phase != 0.0).then_some((start, turned));
                    edge_from(ma, mb, angle, t, &Base { a, b, spin })
                });
                if w.0 > 1.0 {
                    bad += 1;
                    println!("pair {k} from phase {phase}: a step {:.2} times the largest expected, {}", w.0, w.1);
                }
                new = new.max(w.0);
            }
            old += (worst(a, b, 0.5, |ma, mb, angle, t, _| edge(ma, mb, angle, t)).0 > 1.0) as u32;
        }
        println!("largest step {new:.2} of the bound; {lopsided} of 300 pairs lopsided; the old way steps in {old}");
        assert!(bad == 0 && old > 100, "{bad} steps");
    }

    /// Between exactly opposite columns that both turn the way round is
    /// chosen once; by the rounding of each instant it flips.
    #[test]
    fn opposite_columns_go_one_way() {
        let pairs = pairs();
        let (mut opposite, mut flips) = (0, 0);
        for (a, b) in &pairs {
            for (x, y) in a.xforms.iter().zip(&b.xforms).filter(|(x, y)| x.animate && y.animate && x.weight + y.weight > 0.0) {
                let (p, q) = (polar(&x.c).0, polar(&y.c).0);
                for col in (0..2).filter(|&c| ((q[c] - p[c]).abs() - PI).abs() < 1e-5) {
                    opposite += 1;
                    let way = |k: usize| {
                        let (s, c) = (2.0 * PI * k as f32 / 128.0).sin_cos();
                        let turn = |c0: &Affine| polar(&crate::genome::rotate_linear(c0, s, c)).0[col];
                        let (p, q) = (turn(&x.c), turn(&y.c));
                        short(p, q) > p
                    };
                    flips += (1..128).filter(|&k| way(k) != way(k - 1)).count();
                }
            }
        }
        println!("{opposite} opposite columns in {} pairs, the rounding changes the way {flips} times in their morphs", pairs.len());
        // a made one: a quarter turn of rounding tries
        let g = |c: Affine| Genome { xforms: vec![Xform { weight: 1.0, c, ..Xform::new() }], ..pairs[0].0.clone() };
        for k in 0..64 {
            let (s, c) = (k as f32 * 0.1).sin_cos();
            let (a, b) = (g([[c, s], [-s, c], [0.0; 2]]), g([[-c, -s], [s, -c], [0.0; 2]]));
            let mut last: Option<Affine> = None;
            for i in 0..=256 {
                let u = i as f32 / 256.0;
                let c = edge(&a, &b, 2.0 * PI * u, smoother(u)).xforms[0].c;
                if let Some(l) = last {
                    let step = (0..2).map(|j| (c[j][0] - l[j][0]).hypot(c[j][1] - l[j][1])).fold(0.0, f32::max);
                    assert!(step < 0.06, "try {k} at {u}: a step of {step}");
                }
                last = Some(c);
            }
        }
    }
}
