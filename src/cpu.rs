//! The CPU side of the chaos game: one worker per core, eight points per
//! AVX2 lane group, plotting into a histogram the GPU reads directly.
//!
//! Lanes pick their xforms independently, so per-xform values are looked up
//! per lane (two vpermps over the 16 xforms). The variations are evaluated
//! once per variation the flame uses, for all eight lanes, weighted by each
//! lane's xform's weight for it (zero for xforms without it).
//!
//! A table that uses the Apophysis plugins, or needs the 3D chaos game (a 3D
//! camera, 3D or direct-colour variations), runs another instance of the
//! loop, chosen once per batch: flam3's flames keep a loop of their own.

use crate::cpuvar::{self, V3, VarIn};
use crate::fmath::Rng8;
use crate::sample::{MAXX, NV, PICKN, Sample};
use crate::simd::{F8, I8, M8};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering::*};
use std::sync::{Arc, Condvar, Mutex, RwLock};
use std::thread::JoinHandle;

/// Sixteen per-xform values as two vectors.
#[derive(Clone, Copy)]
struct Lanes([F8; 2]);

impl Lanes {
    fn new(v: [f32; 16]) -> Lanes {
        let mut lo = [0.0; 8];
        let mut hi = [0.0; 8];
        lo.copy_from_slice(&v[..8]);
        hi.copy_from_slice(&v[8..]);
        Lanes([F8::from_array(lo), F8::from_array(hi)])
    }
    #[inline(always)]
    fn at(&self, k: I8, high: M8) -> F8 {
        F8::select(high, self.0[1].permute(k), self.0[0].permute(k))
    }
}

struct Slot {
    id: i32,
    w: Lanes,
    p: [Lanes; 8],
    /// parameters this variation reads (the rest stay zero)
    np: usize,
}

struct FinalXf {
    c: [F8; 6],
    post: Option<[F8; 6]>,
    vars: Vec<(i32, F8, [F8; 8])>,
    color: F8,
    speed: F8,
}

/// Which loop a table runs (a const parameter): flam3's variations alone,
/// with the Apophysis plugins too, or the 3D chaos game (walker z, direct
/// colour, the 3D camera).
const FLAM3: u8 = 0;
const PLUGINS: u8 = 1;
const D3: u8 = 2;

/// One time sample, laid out for the lanes.
pub struct Table {
    c: [Lanes; 6],
    color: Lanes,
    speed: Lanes,
    opacity: Lanes,
    any_opacity: bool,
    post: Option<[Lanes; 6]>,
    /// pre_blur's weight per xform, if any xform has it
    preblur: Option<Lanes>,
    slots: Vec<Slot>,
    fin: Option<FinalXf>,
    pick: Vec<u8>,
    xaos: bool,
    /// FLAM3, PLUGINS or D3
    path: u8,
    /// Sample::proj splatted, if the camera projects
    proj: Option<[F8; 16]>,
    cam: [f32; 6],
    pal: [u32; 256],
    /// colour index -> RGBA8 in 1/16 steps between entries (palette_mode linear)
    pal_fine: Option<Vec<u32>>,
}

impl Table {
    pub fn new(s: &Sample) -> Table {
        let nx = (s.info[0] as usize).clamp(1, MAXX);
        let col = |f: &dyn Fn(usize) -> f32| {
            let mut v = [0.0; 16];
            for (k, x) in v.iter_mut().enumerate().take(nx) {
                *x = f(k);
            }
            Lanes::new(v)
        };
        let c = [0, 1, 2, 3, 4, 5].map(|j| col(&|k| s.xf[k].c[j]));
        let any_post = (0..nx).any(|k| s.xf[k].post[7] != 0.0);
        let post = any_post.then(|| {
            [0, 1, 2, 3, 4, 5].map(|j| col(&|k| if s.xf[k].post[7] != 0.0 { s.xf[k].post[j] } else { [1.0, 0.0, 0.0, 1.0, 0.0, 0.0][j] }))
        });
        // the union of the variations, each with its weight per xform
        let mut slots: Vec<Slot> = Vec::new();
        let mut ids: Vec<i32> = Vec::new();
        for k in 0..nx {
            for j in 0..NV {
                let id = s.xf[k].vid[j];
                if id >= 0 && !ids.contains(&id) {
                    ids.push(id);
                }
            }
        }
        ids.sort();
        let preblur = ids.contains(&67).then(|| col(&|k| (0..NV).filter(|&j| s.xf[k].vid[j] == 67).map(|j| s.xf[k].vw[j]).sum()));
        ids.retain(|&id| id != 67);
        for id in ids {
            let find = |k: usize| (0..NV).find(|&j| s.xf[k].vid[j] == id);
            // a variation listed twice counts twice (with the first one's parameters)
            let w = col(&|k| (0..NV).filter(|&j| s.xf[k].vid[j] == id).map(|j| s.xf[k].vw[j]).sum());
            let p = std::array::from_fn(|i| col(&|k| find(k).map_or(0.0, |j| s.xf[k].vp[j][i])));
            slots.push(Slot { id, w, p, np: crate::var::gpu_param_count(id) });
        }
        let fin = (s.info[1] != 0).then(|| {
            let f = &s.xf[MAXX];
            FinalXf {
                c: [0, 1, 2, 3, 4, 5].map(|j| F8::splat(f.c[j])),
                post: (f.post[7] != 0.0).then(|| [0, 1, 2, 3, 4, 5].map(|j| F8::splat(f.post[j]))),
                vars: (0..NV)
                    .filter(|&j| f.vid[j] >= 0)
                    .map(|j| (f.vid[j], F8::splat(f.vw[j]), f.vp[j].map(F8::splat)))
                    .collect(),
                color: F8::splat(f.c[6]),
                speed: F8::splat(f.c[7]),
            }
        });
        let mut pick = s.pick.to_vec();
        pick.extend_from_slice(&[0; 4]);
        // the new variations are numbered from 99 (THREE_D among the ids too)
        let all = crate::sample::variation_ids(core::slice::from_ref(s));
        let path = if all.contains(&crate::sample::THREE_D) {
            D3
        } else if all.iter().any(|&id| id >= 99) {
            PLUGINS
        } else {
            FLAM3
        };
        Table {
            c,
            color: col(&|k| s.xf[k].c[6]),
            speed: col(&|k| s.xf[k].c[7]),
            opacity: col(&|k| s.xf[k].post[6]),
            any_opacity: (0..nx).any(|k| s.xf[k].post[6] < 1.0),
            post,
            preblur,
            slots,
            fin,
            pick,
            xaos: s.info[2] != 0,
            path,
            proj: (s.proj[13] != 0.0).then(|| s.proj.map(F8::splat)),
            cam: [s.cam[0], s.cam[1], s.cam[2], s.cam[4], s.cam[5], s.cam[6]],
            pal: s.pal,
            pal_fine: (s.info[3] != 0).then(|| {
                let ch = |c: u32, k: u32| ((c >> (8 * k)) & 255) as f32;
                (0..256 * 16)
                    .map(|j| {
                        let (i0, fr) = if j / 16 >= 255 { (254, 1.0) } else { (j / 16, (j % 16) as f32 / 16.0) };
                        let (a, b) = (s.pal[i0], s.pal[i0 + 1]);
                        (0..3).fold(255 << 24, |acc, k| acc | (((ch(a, k) * (1.0 - fr) + ch(b, k) * fr + 0.5) as u32) << (8 * k)))
                    })
                    .collect()
            }),
        }
    }
}

/// Eight walkers.
#[derive(Clone, Copy)]
struct Walk {
    x: F8,
    y: F8,
    c: F8,
    prev: I8,
    fuse: I8,
    /// the 3D chaos game's only
    z: F8,
}

const FUSE: i32 = 20;
const GROUPS: usize = 4;

impl Walk {
    fn scatter(rng: &mut Rng8) -> Walk {
        Walk {
            x: rng.f01() * 2.0 - 1.0,
            y: rng.f01() * 2.0 - 1.0,
            c: rng.f01(),
            prev: I8::zero(),
            fuse: I8::splat(FUSE),
            z: F8::zero(),
        }
    }
}

/// A histogram as merge.comp reads it: per bucket the low 16 bits of its r,
/// g, b and count sums in one u64; then per 16 x 16 tile whether it was
/// touched, then whether anything in it carried (a u32 each); then per bucket
/// the carries, laid out as the sums. The GPU copies all but the carries,
/// which it reads only in tiles that have some.
#[derive(Clone)]
pub struct Hist {
    pub ptr: *mut u32,
    pub w: u32,
    pub h: u32,
    /// held as long as anyone may write through `ptr`: a job has it, and a
    /// worker keeps its job till it is out of the batch. The memory's owner
    /// frees it only once it alone is left holding this
    pub _hold: Arc<()>,
}

impl Hist {
    /// The bytes before the carries.
    pub fn sums(w: u32, h: u32) -> usize {
        w as usize * h as usize * 8 + w.div_ceil(16) as usize * h.div_ceil(16) as usize * 8
    }

    /// The bytes it takes.
    pub fn bytes(w: u32, h: u32) -> usize {
        Hist::sums(w, h) + w as usize * h as usize * 8
    }
}
unsafe impl Send for Hist {}
unsafe impl Sync for Hist {}

/// One chaos-game step of eight walkers. Returns the points to plot (after
/// the final xform), their z (in the 3D chaos game), their colour indices,
/// and which lanes plot.
#[inline(always)]
fn step<const P: u8>(t: &Table, w: &mut Walk, rng: &mut Rng8) -> (F8, F8, F8, F8, M8) {
    // pick: the table row of the previous xform (with xaos), a random column
    let r = rng.next();
    let mut e = r.shr::<22>();
    if t.xaos {
        e = e + w.prev.mul_lo(I8::splat(PICKN as i32));
    }
    let k = gather_u8(&t.pick, e);
    let hi = k.gt(I8::splat(7));
    let (c00, c01, c10, c11, c20, c21) =
        (t.c[0].at(k, hi), t.c[1].at(k, hi), t.c[2].at(k, hi), t.c[3].at(k, hi), t.c[4].at(k, hi), t.c[5].at(k, hi));
    let mut tx = c00.mul_add(w.x, c10.mul_add(w.y, c20));
    let mut ty = c01.mul_add(w.x, c11.mul_add(w.y, c21));
    // the affine passes z on
    let mut tz = w.z;
    if let Some(pb) = &t.preblur {
        let pw = pb.at(k, hi);
        if !pw.eq(F8::zero()).all() {
            (tx, ty) = cpuvar::pre_blur(tx, ty, pw, rng);
            if P == D3 {
                // Fractorium's pre_blur is its pre_gaussian_blur, which sums w z into z
                tz = pw.mul_add(tz, tz);
            }
        }
    }
    let sumsq = tx.mul_add(tx, ty * ty);
    let sq = sumsq.sqrt();
    let mut px = F8::zero();
    let mut py = F8::zero();
    let mut pz = F8::zero();
    let mut e3 = V3 { tz, sx: F8::zero(), sy: F8::zero(), col: F8::zero(), c00, c01 };
    if P == D3 {
        e3.col = (t.color.at(k, hi) - w.c).mul_add(t.speed.at(k, hi), w.c);
    }
    for sl in &t.slots {
        let wt = sl.w.at(k, hi);
        let used = wt.ne(F8::zero());
        if used.none() {
            continue;
        }
        let v = VarIn {
            tx,
            ty,
            sumsq,
            sq,
            w: wt,
            p: std::array::from_fn(|i| if i < sl.np { sl.p[i].at(k, hi) } else { F8::zero() }),
            c10,
            c11,
            c20,
            c21,
        };
        if P == D3 {
            (e3.sx, e3.sy) = (px, py);
            let col = e3.col;
            let (dx, dy, dz) = cpuvar::eval3(sl.id, &v, &mut e3, rng);
            e3.col = F8::select(used, e3.col, col);
            pz += dz.and(used);
            px += dx.and(used);
            py += dy.and(used);
        } else {
            let (dx, dy) = if P == PLUGINS { cpuvar::eval_ext(sl.id, &v, rng) } else { cpuvar::eval(sl.id, &v, rng) };
            px += dx.and(used);
            py += dy.and(used);
        }
    }
    // the post transform: x and y only
    if let Some(p) = &t.post {
        let (a, b) = (px, py);
        px = p[0].at(k, hi).mul_add(a, p[2].at(k, hi).mul_add(b, p[4].at(k, hi)));
        py = p[1].at(k, hi).mul_add(a, p[3].at(k, hi).mul_add(b, p[5].at(k, hi)));
    }
    // D3: the colour a dc_ variation set, else the blend (Fractorium's blend
    // + direct_color (1) (set - blend), a NaN as 0); a bad z restarts the
    // walker too (Fractorium tests x and y only, but a NaN z would stay)
    let (c, bad) = if P == D3 {
        (F8::select(e3.col.is_nan(), F8::zero(), e3.col), px.bad() | py.bad() | pz.bad())
    } else {
        ((t.color.at(k, hi) - w.c).mul_add(t.speed.at(k, hi), w.c), px.bad() | py.bad())
    };
    // bad lanes restart from a random point (Fractorium's with z = 0) and fuse again
    let fuse_on = w.fuse.gt(I8::zero());
    w.x = F8::select(bad, rng.f01() * 2.0 - 1.0, px);
    w.y = F8::select(bad, rng.f01() * 2.0 - 1.0, py);
    if P == D3 {
        w.z = F8::select(bad, F8::zero(), pz);
    }
    w.c = c;
    w.prev = I8::select(bad, w.prev, k);
    w.fuse = I8::select(bad, I8::splat(FUSE), I8::select(fuse_on, w.fuse - 1, w.fuse));
    let mut plot = !(bad | fuse_on);
    if plot.none() {
        return (w.x, w.y, w.z, w.c, plot);
    }
    let (mut fx, mut fy, mut fz, mut fc) = (w.x, w.y, w.z, w.c);
    if let Some(f) = &t.fin {
        let mut tx = f.c[0].mul_add(fx, f.c[2].mul_add(fy, f.c[4]));
        let mut ty = f.c[1].mul_add(fx, f.c[3].mul_add(fy, f.c[5]));
        let mut tz = fz;
        for &(id, wt, _) in &f.vars {
            if id == 67 {
                (tx, ty) = cpuvar::pre_blur(tx, ty, wt, rng);
                if P == D3 {
                    tz = wt.mul_add(tz, tz);
                }
            }
        }
        let sumsq = tx.mul_add(tx, ty * ty);
        let sq = sumsq.sqrt();
        let (mut ox, mut oy, mut oz) = (F8::zero(), F8::zero(), F8::zero());
        let mut e3 = V3 { tz, sx: F8::zero(), sy: F8::zero(), col: F8::zero(), c00: f.c[0], c01: f.c[1] };
        if P == D3 {
            e3.col = (f.color - fc).mul_add(f.speed, fc);
        }
        for &(id, wt, p) in &f.vars {
            let v = VarIn { tx, ty, sumsq, sq, w: wt, p, c10: f.c[2], c11: f.c[3], c20: f.c[4], c21: f.c[5] };
            if P == D3 {
                (e3.sx, e3.sy) = (ox, oy);
                let (dx, dy, dz) = cpuvar::eval3(id, &v, &mut e3, rng);
                ox += dx;
                oy += dy;
                oz += dz;
            } else {
                let (dx, dy) = if P == PLUGINS { cpuvar::eval_ext(id, &v, rng) } else { cpuvar::eval(id, &v, rng) };
                ox += dx;
                oy += dy;
            }
        }
        if let Some(p) = &f.post {
            let (a, b) = (ox, oy);
            ox = p[0].mul_add(a, p[2].mul_add(b, p[4]));
            oy = p[1].mul_add(a, p[3].mul_add(b, p[5]));
        }
        if P == D3 {
            fc = F8::select(e3.col.is_nan(), F8::zero(), e3.col);
            plot &= !(ox.bad() | oy.bad() | oz.bad());
        } else {
            fc = (f.color - fc).mul_add(f.speed, fc);
            plot &= !(ox.bad() | oy.bad());
        }
        fx = ox;
        fy = oy;
        fz = oz;
    }
    if t.any_opacity {
        plot &= rng.f01().lt(t.opacity.at(k, hi));
    }
    (fx, fy, fz, fc, plot)
}

/// Fractorium's 3D camera (Ember::ProjectPitchYawDepthBlur; its other
/// Project* functions are this with terms left out) with Sample::proj,
/// turned about the view's centre: the projected points, and which are in
/// front of the camera (where Fractorium's divisor is > 0). Fleece has no
/// blur curve, so the depth blur's scale is 1.
#[inline(always)]
fn project(p: &[F8; 16], x: F8, y: F8, z: F8, rng: &mut Rng8) -> (F8, F8, M8) {
    let (x, y, z) = (x - p[2], y - p[3], z - p[7]);
    let mut px = p[0].mul_add(x, p[1] * y);
    let mut py = p[4].mul_add(x, p[5].mul_add(y, p[6] * z));
    let pz = p[8].mul_add(x, p[9].mul_add(y, p[10] * z));
    let zr = p[11].neg_mul_add(pz, F8::one());
    if p[12].lane(0) != 0.0 {
        let (sn, cs) = (rng.f01() * (2.0 * core::f32::consts::PI)).sin_cos();
        let dr = rng.f01() * p[12] * pz;
        px = dr.mul_add(cs, px);
        py = dr.mul_add(sn, py);
    }
    (px / zr + p[2], py / zr + p[3], zr.gt(F8::zero()))
}

/// The points `step` returns through the 3D camera, if there is one: what
/// the 2D camera takes.
#[inline(always)]
fn view<const P: u8>(t: &Table, x: F8, y: F8, z: F8, plot: M8, rng: &mut Rng8) -> (F8, F8, M8) {
    match &t.proj {
        Some(p) if P == D3 => {
            let (x, y, front) = project(p, x, y, z, rng);
            (x, y, plot & front)
        }
        _ => (x, y, plot),
    }
}

/// Adds a point of colour `col` (r, g, b a byte each) to a bucket's sums and,
/// when one passes 16 bits (at the 257th point or later), to its carries; true
/// if it did. Exact while no colour's sum passes 32 bits: 16.8 million points
/// at full colour in one bucket in one frame. The add is a locked one, so no
/// worker's point is lost.
///
/// # Safety
/// Both pointers must be valid.
#[inline(always)]
unsafe fn add_point(sums: *const AtomicU64, carries: *const AtomicU64, col: u32) -> bool {
    let col = col as u64;
    let add = (col & 0xff) | (col & 0xff00) << 8 | (col & 0xff_0000) << 16 | 1 << 48;
    let old = unsafe { (*sums).fetch_add(add, Relaxed) };
    let new = old.wrapping_add(add);
    // what went over into bits 16, 32, 48 and past the top
    let carry = ((old ^ add ^ new) >> 16 & 0x1_0001_0001) | ((new < old) as u64) << 48;
    if carry != 0 {
        unsafe { (*carries).fetch_add(carry, Relaxed) };
    }
    carry != 0
}

/// `n` steps of the walkers in `wk` with table `t`, plotting into `h`.
#[inline(never)]
fn run<const P: u8>(t: &Table, wk: &mut [Walk; GROUPS], rng: &mut Rng8, h: &Hist, n: usize) {
    let buckets = h.w as usize * h.h as usize;
    let tiles = h.w.div_ceil(16) as usize * h.h.div_ceil(16) as usize;
    let hist = h.ptr as *const AtomicU64;
    let touched = unsafe { hist.add(buckets) } as *const AtomicU32;
    let carries = unsafe { hist.add(buckets + tiles) };
    let (wf, hf) = (F8::splat(h.w as f32), F8::splat(h.h as f32));
    let cam = t.cam.map(F8::splat);
    for _ in 0..n {
        for w in wk.iter_mut() {
            let (fx, fy, fz, fc, plot) = step::<P>(t, w, rng);
            if plot.none() {
                continue;
            }
            let (fx, fy, plot) = view::<P>(t, fx, fy, fz, plot, rng);
            let sx = cam[0].mul_add(fx, cam[1].mul_add(fy, cam[2]));
            let sy = cam[3].mul_add(fx, cam[4].mul_add(fy, cam[5]));
            let inside = plot & sx.ge(F8::zero()) & sy.ge(F8::zero()) & sx.lt(wf) & sy.lt(hf);
            let mut bits = inside.bits();
            if bits == 0 {
                continue;
            }
            let (px, py) = (sx.to_i8(), sy.to_i8());
            let idx = (py.mul_lo(I8::splat(h.w as i32)) + px).to_array();
            let tile = (py.shr::<4>().mul_lo(I8::splat(h.w.div_ceil(16) as i32)) + px.shr::<4>()).to_array();
            // the buckets are scattered: fetched together, not one add after another
            for (l, &i) in idx.iter().enumerate() {
                if bits >> l & 1 != 0 {
                    unsafe { std::arch::x86_64::_mm_prefetch::<{ std::arch::x86_64::_MM_HINT_T0 }>(hist.add(i as usize) as *const i8) };
                }
            }
            let ci = match &t.pal_fine {
                Some(_) => (fc * 4096.0).to_i8().max(I8::zero()).min(I8::splat(4095)).to_array(),
                None => (fc * 256.0).to_i8().max(I8::zero()).min(I8::splat(255)).to_array(),
            };
            while bits != 0 {
                let l = bits.trailing_zeros() as usize;
                bits &= bits - 1;
                let col = match &t.pal_fine {
                    Some(f) => f[ci[l] as usize],
                    None => t.pal[ci[l] as usize],
                };
                let i = idx[l] as usize;
                unsafe {
                    let t = &*touched.add(tile[l] as usize);
                    if t.load(Relaxed) == 0 {
                        t.store(1, Relaxed);
                    }
                    if add_point(hist.add(i), carries.add(i), col) {
                        (*touched.add(tiles + tile[l] as usize)).store(1, Relaxed);
                    }
                }
            }
        }
    }
}

/// Bytes `t[e]` per lane (the table has 4 bytes of padding at the end).
#[inline(always)]
fn gather_u8(t: &[u8], e: I8) -> I8 {
    use core::arch::x86_64::*;
    unsafe { I8(_mm256_i32gather_epi32::<1>(t.as_ptr() as *const i32, e.0)) & 0xff }
}

/// What the workers do this frame.
pub struct Job {
    pub epoch: u64,
    pub tables: Vec<Table>,
    pub hist: Hist,
    /// scatter the walkers first (a cut to an unrelated flame)
    pub reset: bool,
}

struct Shared {
    job: RwLock<Option<Arc<Job>>>,
    /// per worker: the epoch of the job it holds (u64::MAX: none). Written
    /// while `job` is locked, so once a new job is in, no worker can hold an
    /// older one that this does not tell of
    seen: Vec<AtomicU64>,
    /// per worker: (epoch, iterations) of the last epoch it finished
    done: Vec<(AtomicU64, AtomicU64)>,
    quit: AtomicBool,
    idle: Mutex<bool>,
    wake: Condvar,
    /// microseconds each worker dawdles with its job in hand, before the batch
    #[cfg(test)]
    dawdle: AtomicU64,
}

pub struct Pool {
    shared: Arc<Shared>,
    threads: Vec<JoinHandle<()>>,
    pub workers: usize,
    /// microseconds `switched` waits for stragglers
    pub patience: AtomicU64,
}

/// Steps per batch: each batch re-reads the job (about 0.1-0.3 ms of work).
const BATCH: usize = 256;

impl Pool {
    pub fn new(workers: usize) -> Pool {
        let shared = Arc::new(Shared {
            job: RwLock::new(None),
            seen: (0..workers).map(|_| AtomicU64::new(0)).collect(),
            done: (0..workers).map(|_| (AtomicU64::new(0), AtomicU64::new(0))).collect(),
            quit: AtomicBool::new(false),
            idle: Mutex::new(true),
            wake: Condvar::new(),
            #[cfg(test)]
            dawdle: AtomicU64::new(0),
        });
        let threads = (0..workers)
            .map(|id| {
                let sh = shared.clone();
                std::thread::Builder::new()
                    .name(format!("chaos{id}"))
                    .spawn(move || worker(id, sh))
                    .expect("spawning a worker")
            })
            .collect();
        Pool { shared, threads, workers, patience: AtomicU64::new(2000) }
    }

    /// Hands out the next job (or none: the workers sleep). Returns at once.
    pub fn publish(&self, job: Option<Job>) {
        let idle = job.is_none();
        *self.shared.job.write().unwrap() = job.map(Arc::new);
        let mut g = self.shared.idle.lock().unwrap();
        *g = idle;
        self.shared.wake.notify_all();
    }

    /// Whether every worker has moved on to `epoch` or later (or sleeps): none
    /// writes to an earlier job's histogram any more.
    pub fn passed(&self, epoch: u64) -> bool {
        self.shared.seen.iter().all(|s| s.load(Acquire) >= epoch)
    }

    /// Waits (at most 2 ms) for the workers to move on to `epoch`; returns
    /// the iterations reported for `epoch - 1`. On a loaded machine a worker
    /// can be descheduled for tens of milliseconds; the frame does not wait
    /// for it: the histogram it is still in is merged once it is out
    /// (`passed`), and the count of its batch is dropped.
    pub fn switched(&self, epoch: u64) -> u64 {
        let sh = &self.shared;
        let t0 = std::time::Instant::now();
        let limit = self.patience.load(Relaxed);
        while !self.passed(epoch) && (t0.elapsed().as_micros() as u64) < limit {
            std::hint::spin_loop();
            std::thread::yield_now();
        }
        sh.done.iter().filter(|(e, _)| e.load(Acquire) == epoch - 1).map(|(_, n)| n.load(Acquire)).sum()
    }
}

impl Pool {
    /// Stops every worker and waits (up to `most`) until none is mid-batch;
    /// false if one still is (on a busy machine it can be off the CPU for
    /// seconds, and it will finish its batch when it is back).
    pub fn drain(&self, most: std::time::Duration) -> bool {
        self.publish(None);
        let t0 = std::time::Instant::now();
        while !self.passed(u64::MAX) {
            if t0.elapsed() >= most {
                return false;
            }
            std::thread::sleep(std::time::Duration::from_micros(200));
        }
        true
    }

    /// Makes every worker wait this long before each batch.
    #[cfg(test)]
    pub fn dawdle(&self, us: u64) {
        self.shared.dawdle.store(us, Relaxed);
    }
}

impl Drop for Pool {
    fn drop(&mut self) {
        self.shared.quit.store(true, Release);
        self.publish(None);
        for t in self.threads.drain(..) {
            let _ = t.join();
        }
    }
}

fn worker(id: usize, sh: Arc<Shared>) {
    lower_priority();
    let mut rng = Rng8::new(0x1234_5678 ^ (id as u32).wrapping_mul(0x9E37_79B9));
    let mut wk = [Walk::scatter(&mut rng); GROUPS];
    for w in wk.iter_mut() {
        *w = Walk::scatter(&mut rng);
    }
    let mut epoch = 0u64;
    let mut count = 0u64;
    let mut batch = id;
    while !sh.quit.load(Acquire) {
        let job = {
            let slot = sh.job.read().unwrap();
            let next = slot.as_ref().map_or(u64::MAX, |j| j.epoch);
            // the epoch before is finished: its count, before `seen` says so
            if next != epoch && count > 0 {
                sh.done[id].1.store(count, Release);
                sh.done[id].0.store(epoch, Release);
                count = 0;
            }
            sh.seen[id].store(next, Release);
            slot.clone()
        };
        let Some(job) = job else {
            let g = sh.idle.lock().unwrap();
            let _g = sh.wake.wait_while(g, |idle| *idle && !sh.quit.load(Acquire)).unwrap();
            continue;
        };
        if job.epoch != epoch {
            epoch = job.epoch;
            if job.reset {
                for w in wk.iter_mut() {
                    *w = Walk::scatter(&mut rng);
                }
            }
        }
        #[cfg(test)]
        std::thread::sleep(std::time::Duration::from_micros(sh.dawdle.load(Relaxed)));
        if job.tables.is_empty() {
            std::thread::yield_now();
            continue;
        }
        let t = &job.tables[batch % job.tables.len()];
        batch = batch.wrapping_add(1);
        match t.path {
            D3 => run::<D3>(t, &mut wk, &mut rng, &job.hist, BATCH),
            PLUGINS => run::<PLUGINS>(t, &mut wk, &mut rng, &job.hist, BATCH),
            _ => run::<FLAM3>(t, &mut wk, &mut rng, &job.hist, BATCH),
        }
        count += (BATCH * GROUPS * 8) as u64;
    }
}

/// SCHED_IDLE (else nice 10): the workers take every idle cycle but yield to
/// the render thread, the sound and the desktop. Nice 10 was not enough: with
/// every core busy, a sound server that is not real-time (PipeWire without
/// RTKit) waited a slice behind a worker at each of its threads' wake-ups and
/// missed its 10 ms cycles, and the music dropped out for 5-350 ms a few
/// times a minute. A thread waking preempts an idle-class one at once, and a
/// core running only idle-class threads counts as free for it.
fn lower_priority() {
    #[repr(C)]
    struct SchedParam {
        priority: i32,
    }
    const SCHED_IDLE: i32 = 5;
    unsafe extern "C" {
        fn setpriority(which: i32, who: u32, prio: i32) -> i32;
        fn gettid() -> i32;
        fn sched_setscheduler(pid: i32, policy: i32, param: *const SchedParam) -> i32;
    }
    unsafe {
        setpriority(0, gettid() as u32, 10);
        sched_setscheduler(0, SCHED_IDLE, &SchedParam { priority: 0 });
    }
}

/// Runs the chaos game on this thread alone: `n` iterations of `s`, the
/// plotted points (after the final xform and the 3D camera, before the 2D
/// one) into `out` with their colour indices (genome tests and framing).
pub fn sample_points(s: &Sample, n: usize, seed: u32, out: &mut Vec<[f32; 3]>) {
    let t = Table::new(s);
    match t.path {
        D3 => points::<D3>(&t, n, seed, out),
        PLUGINS => points::<PLUGINS>(&t, n, seed, out),
        _ => points::<FLAM3>(&t, n, seed, out),
    }
}

fn points<const P: u8>(t: &Table, n: usize, seed: u32, out: &mut Vec<[f32; 3]>) {
    let mut rng = Rng8::new(seed);
    let mut w = Walk::scatter(&mut rng);
    for _ in 0..n / 8 {
        let (fx, fy, fz, fc, plot) = step::<P>(t, &mut w, &mut rng);
        if plot.none() {
            continue;
        }
        let (fx, fy, plot) = view::<P>(t, fx, fy, fz, plot, &mut rng);
        let mut bits = plot.bits();
        if bits == 0 {
            continue;
        }
        let (xs, ys, cs) = (fx.to_array(), fy.to_array(), fc.to_array());
        while bits != 0 {
            let l = bits.trailing_zeros() as usize;
            bits &= bits - 1;
            out.push([xs[l], ys[l], cs[l]]);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A worker slow to begin its batch (as one off the CPU is) holds the
    /// histogram it is to write to, and the pool never says it is out of it.
    #[test]
    fn a_late_worker_keeps_its_histogram() {
        let (w, h) = (64u32, 64u32);
        let words = Hist::bytes(w, h) / 8;
        let mut g = crate::genome::Genome::random(7);
        crate::breed::frame(&mut g, &mut crate::rng::Rng::new(7));
        let mut s = Box::new(Sample::default());
        g.sample(0.3, w, h, &mut s);
        let pool = Pool::new(3);
        pool.dawdle(3000);
        let (mut late, mut wrote) = (0, 0);
        for epoch in 1..120u64 {
            let mut mem = vec![0u64; words];
            let mut hold = Arc::new(());
            let hist = Hist { ptr: mem.as_mut_ptr() as *mut u32, w, h, _hold: hold.clone() };
            pool.publish(Some(Job { epoch, tables: vec![Table::new(&s)], hist, reset: false }));
            // somewhere in the workers' waking, dawdling and writing
            std::thread::sleep(std::time::Duration::from_micros(epoch * 97 % 5000));
            // (no time to wait for them: the resize goes on)
            let out = pool.drain(std::time::Duration::ZERO);
            let free = Arc::get_mut(&mut hold).is_some();
            assert!(free || !out, "epoch {epoch}: said to be out, one still holds it");
            late += !free as u32;
            // let go: nothing writes to it any more
            while Arc::get_mut(&mut hold).is_none() {
                std::thread::yield_now();
            }
            wrote += mem.iter().any(|&v| v != 0) as u32;
            mem.fill(0);
            std::thread::sleep(std::time::Duration::from_micros(200));
            assert!(unsafe { std::slice::from_raw_parts(std::hint::black_box(mem.as_ptr()), words) }.iter().all(|&v| v == 0), "epoch {epoch}");
        }
        assert!(late > 10 && wrote > 10, "{late} late, {wrote} written");
    }

    /// What merge.comp's `exact` makes of a bucket.
    fn exact(l: u64, h: u64) -> [u32; 4] {
        let at = |v: u64, i: u32| (v >> (16 * i)) as u32 & 0xffff;
        let mut v = [0; 4];
        for i in 0..4 {
            let below = if i == 0 { 0 } else { at(h, i - 1) };
            v[i as usize] = at(l, i).wrapping_add(at(h, i) << 16).wrapping_sub(below);
        }
        v
    }

    /// A bucket's packed sums stay exact far past 16 bits, up to where a
    /// colour's sum passes 32.
    #[test]
    fn packed_sums() {
        for cols in [[0xffffff, 0xffffff], [0xff00ff, 0x010203], [0x000000, 0x80ff01]] {
            let (l, h) = (AtomicU64::new(0), AtomicU64::new(0));
            let mut want = [0u32; 4];
            for n in 0..16_800_000 {
                let c = cols[n & 1];
                unsafe { add_point(&l, &h, c) };
                for (w, v) in want.iter_mut().zip([c & 255, c >> 8 & 255, c >> 16, 1]) {
                    *w += v;
                }
                if n % 99_991 == 0 {
                    assert_eq!(exact(l.load(Relaxed), h.load(Relaxed)), want, "after {n}");
                }
            }
            assert_eq!(exact(l.load(Relaxed), h.load(Relaxed)), want);
        }
    }
}
