//! The GPU side: the chaos game in a compute shader (iterate.comp), adding
//! the CPU's histogram in (merge.comp), the log density with density
//! estimation per bucket (de.comp), flam3's spatial filter down to pixels
//! and its gamma (finish.comp), glow (glow.comp) and the window blit
//! (present.*). The histogram can be supersampled: `os` x `os` buckets a
//! pixel, as flam3's supersample.
//!
//! The CPU's histograms live in two persistent, coherent, client-storage
//! buffers: cached system memory the worker threads write straight into and
//! the merge pass reads over the bus, so nothing is copied per frame.

use crate::gl::*;
use crate::sample::{MAX_SAMPLES, MAXX, NV, PICKN, Sample, THREE_D};
use std::ffi::c_void;

/// Chaos-game walkers on the GPU (256 per work group).
pub const WALKERS: u32 = 1 << 18;
const GROUP: u32 = 256;
/// Iterations each walker runs per dispatch.
pub const ITERS: u32 = 64;
/// Iterations after a (re)start before a walker plots (flam3's fuse).
pub const FUSE: u32 = 20;
const QUERY_RING: usize = 4;
/// The timestamps of a frame's passes besides iterate: before merge, after
/// merge, density estimation, finish and glow, and round present.
const STAMPS: usize = 7;
const PASSES: [&str; STAMPS] = ["", "merge", "de", "finish", "glow", "", "present"];

/// The tone map's settings for one frame (flam3's names and defaults).
#[derive(Clone, Copy, Debug)]
pub struct Tone {
    pub brightness: f32,
    pub gamma: f32,
    pub gamma_threshold: f32,
    pub vibrancy: f32,
    pub highlight: f32,
    pub background: [f32; 3],
    /// density estimation: estimator radius (9; 0 = off), minimum (0) and
    /// curve (0.4)
    pub de_radius: f32,
    pub de_min: f32,
    pub de_curve: f32,
    /// pixels per unit squared over the iterations behind the histogram:
    /// hits times this is the density in world units (flam3's A k2)
    pub density: f32,
    /// flam3's spatial filter radius in pixels (0.5 by default)
    pub filter: f32,
    /// a brightness multiplier (auto-exposure; 1 = the genome's own)
    pub exposure: f32,
}

/// The last few measurements of a time: their median, as one long frame is
/// often another program's doing.
#[derive(Clone, Copy, Default)]
pub struct Recent {
    v: [f32; 5],
    n: usize,
}

impl Recent {
    fn add(&mut self, x: f32) {
        self.v[self.n % 5] = x;
        self.n += 1;
    }

    pub fn median(&self) -> Option<f32> {
        let k = self.n.min(5);
        let mut v = self.v;
        v[..k].sort_by(f32::total_cmp);
        (k > 0).then(|| v[k / 2])
    }
}

/// The least of a round a frame gets: past that the picture is all grain.
pub const LEAST_ROUND: f32 = 0.25;

/// The rounds of iterate for the next frame, `now` being the last one's: what
/// `budget` ms leave beside the other passes' `rest`, at `per` ms a round.
/// The measurements are a few frames old: up a third of the way, down (a
/// frame about to be missed) faster.
pub fn next_rounds(now: f32, per: f32, rest: f32, budget: f32, most: f32) -> f32 {
    let want = ((budget - rest) / per).clamp(LEAST_ROUND, most);
    now + (want - now) * if want < now { 0.7 } else { 0.33 }
}

/// What finish.comp counted in a frame: lit pixels' luma in 64 bins, and
/// how many pixels were lit and saturated, of `pixels`.
#[derive(Clone, Debug)]
pub struct FrameStats {
    pub bins: [u32; 64],
    pub lit: u32,
    pub saturated: u32,
    pub pixels: u32,
}

impl Default for FrameStats {
    fn default() -> FrameStats {
        FrameStats { bins: [0; 64], lit: 0, saturated: 0, pixels: 0 }
    }
}

impl FrameStats {
    /// The luma (0..1) below which a share `q` of the lit pixels are.
    pub fn quantile(&self, q: f32) -> f32 {
        let want = (self.lit as f32 * q).max(1.0);
        let mut n = 0.0;
        for (i, &b) in self.bins.iter().enumerate() {
            n += b as f32;
            if n >= want {
                return (i as f32 + 0.5) / 64.0;
            }
        }
        1.0
    }
}

/// The luma where the glow starts.
const GLOW_THRESHOLD: f32 = 0.18;
/// Levels of the glow's blur chain (each half the size of the last).
const GLOW_LEVELS: usize = 6;
const STATS_RING: usize = 3;
/// Levels of the backdrop's blur (a 32nd of the picture's size at the last).
const BLUR_LEVELS: usize = 5;

/// The grids of spread.comp, each with cells twice the last one's size.
const GRIDS: usize = 4;
/// The squares it looks at: 4, 8, 16 and 32 buckets wide.
const SQUARES: usize = 4;

/// What spread.comp works in: the hits' variances over squares of each size
/// (raw, then smoothed), and per grid the kernels' sums, their widths and
/// numbers, and what they come to spread: the picture and the kernels alone
/// (the finest grid's goes to Gpu's `dens`).
#[derive(Default)]
struct Spread {
    raw: [GLuint; SQUARES],
    var: [GLuint; SQUARES],
    val: [GLuint; GRIDS],
    wid: [GLuint; GRIDS],
    dens: [GLuint; GRIDS],
    sum: [GLuint; GRIDS],
}

/// A texture with one level, clamped at its edges.
fn texture(gl: &Gl, fmt: GLenum, w: u32, h: u32, filter: GLint) -> GLuint {
    let mut t = 0;
    // SAFETY: plain calls on a current context; `t` outlives the call that fills it
    unsafe {
        gl.glCreateTextures(GL_TEXTURE_2D, 1, &mut t);
        gl.glTextureStorage2D(t, 1, fmt, w as i32, h as i32);
        gl.glTextureParameteri(t, GL_TEXTURE_MIN_FILTER, filter);
        gl.glTextureParameteri(t, GL_TEXTURE_MAG_FILTER, filter);
        gl.glTextureParameteri(t, GL_TEXTURE_WRAP_S, GL_CLAMP_TO_EDGE);
        gl.glTextureParameteri(t, GL_TEXTURE_WRAP_T, GL_CLAMP_TO_EDGE);
    }
    t
}

/// One of the interface's cards on the GPU.
struct Card {
    tex: GLuint,
    x: i32,
    y: i32,
    w: u32,
    h: u32,
}

/// An iterate program and its uniforms.
#[derive(Clone, Copy)]
struct IterProg {
    prog: GLuint,
    sample0: GLint,
    nsamples: GLint,
    iters: GLint,
    size: GLint,
}

enum Prog {
    /// compiling on the driver's threads (program, shader)
    Pending(GLuint, GLuint),
    Ready(IterProg),
    Failed,
}

impl IterProg {
    fn of(gl: &Gl, prog: GLuint) -> IterProg {
        IterProg {
            prog,
            sample0: gl.uniform(prog, "u_sample0"),
            nsamples: gl.uniform(prog, "u_nsamples"),
            iters: gl.uniform(prog, "u_iters"),
            size: gl.uniform(prog, "u_size"),
        }
    }
}

/// variations.glsl with only the cases for `ids` (all of them for None): a
/// small switch compiles to far fewer registers.
fn specialize(src: &str, ids: Option<&[i32]>) -> String {
    let Some(ids) = ids else { return src.to_string() };
    let open = "    switch (id) {\n";
    let close = "    }\n    return vec2(0.0);\n}";
    let (Some(a), Some(b)) = (src.find(open), src.rfind(close)) else { return src.to_string() };
    let body = &src[a + open.len()..b];
    let mut out = String::from(&src[..a + open.len()]);
    let mut keep = false;
    for line in body.lines() {
        if let Some(rest) = line.strip_prefix("    case ") {
            let id: i32 = rest.split(':').next().unwrap_or("").trim().parse().unwrap_or(-1);
            keep = ids.contains(&id);
        }
        if keep {
            out.push_str(line);
            out.push('\n');
        }
    }
    out.push_str(&src[b..]);
    out
}

struct Locs {
    rs_seed: GLint,
    mg_cpu: GLint,
    mg_decay: GLint,
    mg_size: GLint,
    de: [[GLint; 3]; 2],
    /// spread.comp's steps: u_size, u_k, u_de, u_last
    sp: [[GLint; 4]; 5],
    fi: [GLint; 12],
    gl: [GLint; 7],
    /// u_rect, u_mode, u_alpha, u_dither, u_out, u_pic
    pr: [GLint; 6],
}

pub struct Gpu {
    pub gl: Gl,
    /// the picture's size
    pub w: u32,
    pub h: u32,
    /// buckets per pixel on each axis, and the histogram's size (w, h times os)
    pub os: u32,
    pub bw: u32,
    pub bh: u32,
    /// the widest density estimation kernel's reach, in buckets
    de_reach: u32,
    p_iter: IterProg,
    /// the general program's 3D variant (every variation), compiled in the
    /// background: what a 3D flame uses until its own program is ready
    p_iter3: Prog,
    /// iterate programs specialised to a set of variations
    progs: std::collections::HashMap<Vec<i32>, Prog>,
    parallel: bool,
    iter_src: String,
    /// the program for the samples uploaded last
    cur: IterProg,
    pub compile_ms: f32,
    p_reset: GLuint,
    p_merge: GLuint,
    /// flam3's, and v2's (de.comp)
    p_de: [GLuint; 2],
    p_spread: [GLuint; 5],
    p_finish: GLuint,
    p_glow: GLuint,
    p_present: GLuint,
    loc: Locs,
    samples: GLuint,
    walk: GLuint,
    aux: GLuint,
    hist: GLuint,
    cpu: [GLuint; 2],
    cpu_ptr: [*mut u32; 2],
    /// the CPU histogram's sums copied to video memory
    cpu_got: GLuint,
    fence: [GLsync; 2],
    acc: GLuint,
    /// the fewest hits of a lit bucket per 16 x 16 tile of acc
    tiles: GLuint,
    /// per bucket after density estimation: rgb * t, t
    dens: GLuint,
    spread: Spread,
    /// no video memory for it: flam3's instead, until the next resize
    no_spread: bool,
    out: GLuint,
    /// the picture with glow
    glowed: GLuint,
    glow_levels: Vec<(GLuint, u32, u32)>,
    /// the picture at eight bits a channel, for read_rgb
    out8: GLuint,
    /// the picture blurred wide for the window's backdrop: halves of halves
    blur_levels: Vec<(GLuint, u32, u32)>,
    /// v2's picture: dither what is shown and read back (off: rounded, as
    /// flam3 does), and no darker towards the edges
    pub dither: bool,
    /// glow strength (0: none)
    pub glow: f32,
    /// the most light the glow adds (luma, approached softly; 0: no limit)
    pub glow_cap: f32,
    /// the brightness counts as finish.comp makes them (video memory), and
    /// the copies read back
    counts: GLuint,
    stats: [GLuint; STATS_RING],
    stats_ptr: [*const u32; STATS_RING],
    stats_fence: [GLsync; STATS_RING],
    stats_frame: usize,
    /// the brightness counts of a frame or two ago
    pub frame_stats: Option<FrameStats>,
    /// a frame has been finished since the last resize (until then there is nothing to show)
    pub has_frame: bool,
    knorm: GLuint,
    /// the interface's cards: texture, size, and where (drawable pixels)
    cards: Vec<Card>,
    vao: GLuint,
    queries: [[GLuint; 2]; QUERY_RING],
    query_frame: usize,
    /// GPU milliseconds of the last measured iterate batch, and its rounds
    pub last_ms: Option<(f32, f32)>,
    query_rounds: [f32; QUERY_RING],
    /// the other passes' timestamps, and which of them each frame made
    stamps: [[GLuint; STAMPS]; QUERY_RING],
    stamped: [u32; QUERY_RING],
    stamp_frame: usize,
    /// GPU milliseconds of a frame's passes besides iterate, and of one
    /// round of iterate
    pub rest_ms: Recent,
    pub round_ms: Recent,
    /// FLEECE_PROF: each frame's passes to stderr
    prof: bool,
    nsamples: u32,
    sample_cursor: u32,
}

const ITERATE: &str = include_str!("shaders/iterate.comp");
const VARIATIONS: &str = include_str!("shaders/variations.glsl");
const RESET: &str = include_str!("shaders/reset.comp");
const MERGE: &str = include_str!("shaders/merge.comp");
const DE: &str = include_str!("shaders/de.comp");
const SPREAD: &str = include_str!("shaders/spread.comp");
const FINISH: &str = include_str!("shaders/finish.comp");
const GLOW: &str = include_str!("shaders/glow.comp");
const PRESENT_VS: &str = include_str!("shaders/present.vert");
const PRESENT_FS: &str = include_str!("shaders/present.frag");

fn header() -> String {
    format!(
        "#version 460\n#define MAXX {MAXX}\n#define NV {NV}\n#define PICKN {PICKN}\n#define WALKERS {WALKERS}u\n#define FUSE {FUSE}u\n#define ITERS_MAX 4096\n"
    )
}

impl Gpu {
    pub fn new(gl: Gl, w: u32, h: u32) -> Result<Gpu, String> {
        // the density estimation tile (16 + 2 reach)^2 x 20 bytes must fit in shared memory
        let mut shared = 0;
        unsafe { gl.glGetIntegerv(GL_MAX_COMPUTE_SHARED_MEMORY_SIZE, &mut shared) };
        let de_reach = (12..=24u32).rev().find(|r| (16 + 2 * r).pow(2) * 20 + 16 <= shared.max(0) as u32).unwrap_or(12);
        let hd = header();
        // 64-bit atomics (NVIDIA): one a point instead of four (iterate.comp)
        let ext = if std::env::var_os("FLEECE_NO_INT64").is_none()
            && gl.has_extension("GL_NV_shader_atomic_int64")
            && gl.has_extension("GL_NV_gpu_shader5")
        {
            "#extension GL_NV_gpu_shader5 : require\n#extension GL_NV_shader_atomic_int64 : require\n#define HIST64 1\n"
        } else {
            ""
        };
        // FLEECE_EXP=noplot,linear,warpxf,randaddr,oneatomic: measurement
        // switches for --bench (see iterate.comp); they break the picture
        let exp: String = std::env::var("FLEECE_EXP")
            .unwrap_or_default()
            .split(',')
            .filter(|e| !e.is_empty())
            .map(|e| format!("#define EXP_{}\n#extension GL_KHR_shader_subgroup_ballot : enable\n", e.to_uppercase()))
            .collect();
        let iter_src = format!("{hd}{ext}{exp}{ITERATE}");
        let p_iter = Gpu::iter_prog(&gl, &iter_src, None)?;
        let p_reset = gl.program("reset.comp", &[(GL_COMPUTE_SHADER, &format!("{hd}{RESET}"))])?;
        let p_merge = gl.program("merge.comp", &[(GL_COMPUTE_SHADER, &format!("{hd}{ext}{MERGE}"))])?;
        let de = |v2: &str| gl.program("de.comp", &[(GL_COMPUTE_SHADER, &format!("{hd}#define DE_R {de_reach}\n{v2}{DE}"))]);
        let p_de = [de("")?, de("#define V2\n")?];
        let sp = |step: u32| {
            let src = format!("{hd}#define STEP {step}\n{SPREAD}");
            gl.program("spread.comp", &[(GL_COMPUTE_SHADER, &src)])
        };
        let p_spread = [sp(0)?, sp(1)?, sp(2)?, sp(3)?, sp(4)?];
        let p_finish = gl.program("finish.comp", &[(GL_COMPUTE_SHADER, &format!("{hd}{FINISH}"))])?;
        let p_glow = gl.program("glow.comp", &[(GL_COMPUTE_SHADER, &format!("{hd}{GLOW}"))])?;
        let p_present = gl.program(
            "present",
            &[(GL_VERTEX_SHADER, &format!("{hd}{PRESENT_VS}")), (GL_FRAGMENT_SHADER, &format!("{hd}{PRESENT_FS}"))],
        )?;
        let fi_names = [
            "u_size", "u_bsize", "u_os", "u_fw", "u_filt", "u_gamma", "u_vib", "u_bg", "u_highlight", "u_lin", "u_exposure", "u_mirror",
        ];
        let loc = Locs {
            rs_seed: gl.uniform(p_reset, "u_seed"),
            mg_cpu: gl.uniform(p_merge, "u_cpu"),
            mg_decay: gl.uniform(p_merge, "u_decay"),
            mg_size: gl.uniform(p_merge, "u_size"),
            de: p_de.map(|p| ["u_size", "u_k", "u_de"].map(|n| gl.uniform(p, n))),
            sp: p_spread.map(|p| ["u_size", "u_k", "u_de", "u_last"].map(|n| gl.uniform(p, n))),
            fi: fi_names.map(|n| gl.uniform(p_finish, n)),
            gl: ["u_mode", "u_size", "u_texel", "u_thresh", "u_strength", "u_cap", "u_dither"].map(|n| gl.uniform(p_glow, n)),
            pr: ["u_rect", "u_mode", "u_alpha", "u_dither", "u_out", "u_pic"].map(|n| gl.uniform(p_present, n)),
        };
        let mut g = Gpu {
            gl,
            w: 0,
            h: 0,
            os: 1,
            bw: 0,
            bh: 0,
            de_reach,
            p_iter,
            p_iter3: Prog::Failed,
            progs: std::collections::HashMap::new(),
            parallel: false,
            iter_src,
            cur: p_iter,
            compile_ms: 0.0,
            p_reset,
            p_merge,
            p_de,
            p_spread,
            p_finish,
            p_glow,
            p_present,
            loc,
            samples: 0,
            walk: 0,
            aux: 0,
            hist: 0,
            cpu: [0; 2],
            cpu_ptr: [std::ptr::null_mut(); 2],
            cpu_got: 0,
            fence: [std::ptr::null(); 2],
            acc: 0,
            tiles: 0,
            dens: 0,
            spread: Spread::default(),
            no_spread: false,
            out: 0,
            glowed: 0,
            glow_levels: Vec::new(),
            out8: 0,
            blur_levels: Vec::new(),
            dither: false,
            glow: 0.0,
            glow_cap: 0.0,
            counts: 0,
            stats: [0; STATS_RING],
            stats_ptr: [std::ptr::null(); STATS_RING],
            stats_fence: [std::ptr::null(); STATS_RING],
            stats_frame: 0,
            frame_stats: None,
            has_frame: false,
            knorm: 0,
            cards: Vec::new(),
            vao: 0,
            queries: [[0; 2]; QUERY_RING],
            query_frame: 0,
            last_ms: None,
            query_rounds: [0.0; QUERY_RING],
            stamps: [[0; STAMPS]; QUERY_RING],
            stamped: [0; QUERY_RING],
            stamp_frame: 0,
            rest_ms: Recent::default(),
            round_ms: Recent::default(),
            prof: std::env::var_os("FLEECE_PROF").is_some(),
            nsamples: 1,
            sample_cursor: 0,
        };
        unsafe {
            let gl = &g.gl;
            gl.glCreateBuffers(1, &mut g.samples);
            gl.glNamedBufferStorage(
                g.samples,
                (MAX_SAMPLES * size_of::<Sample>()) as isize,
                std::ptr::null(),
                GL_DYNAMIC_STORAGE_BIT,
            );
            gl.glCreateBuffers(1, &mut g.walk);
            gl.glNamedBufferStorage(g.walk, WALKERS as isize * 16, std::ptr::null(), 0);
            gl.glCreateBuffers(1, &mut g.aux);
            // prev | fuse << 8, and z
            gl.glNamedBufferStorage(g.aux, WALKERS as isize * 8, std::ptr::null(), 0);
            gl.glCreateVertexArrays(1, &mut g.vao);
            // density estimation kernels: the sum of gauss(1.5 d / h) over the
            // buckets within h (and within ceil(h) - 1 on each axis), h = i / 16
            let r = de_reach as i32;
            let norm: Vec<f32> = (0..1024)
                .map(|i| {
                    let h = (i as f32 / 16.0).max(1e-3);
                    let reach = h.ceil() as i32 - 1;
                    let mut s = 0.0f32;
                    for dy in -r..=r {
                        for dx in -r..=r {
                            let d2 = (dx * dx + dy * dy) as f32;
                            if d2 <= h * h && dx.abs().max(dy.abs()) <= reach {
                                s += (-4.5 * d2 / (h * h)).exp();
                            }
                        }
                    }
                    s.max(1e-6)
                })
                .collect();
            gl.glCreateBuffers(1, &mut g.knorm);
            gl.glNamedBufferStorage(g.knorm, 1024 * 4, norm.as_ptr() as *const c_void, 0);
            // the brightness counts, read back a couple of frames late
            let flags = GL_MAP_READ_BIT | GL_MAP_PERSISTENT_BIT | GL_MAP_COHERENT_BIT;
            gl.glCreateBuffers(1, &mut g.counts);
            gl.glNamedBufferStorage(g.counts, 66 * 4, std::ptr::null(), 0);
            gl.glCreateBuffers(STATS_RING as i32, g.stats.as_mut_ptr());
            for i in 0..STATS_RING {
                gl.glNamedBufferStorage(g.stats[i], 66 * 4, std::ptr::null(), flags | GL_CLIENT_STORAGE_BIT | GL_DYNAMIC_STORAGE_BIT);
                g.stats_ptr[i] = gl.glMapNamedBufferRange(g.stats[i], 0, 66 * 4, flags) as *const u32;
            }
            for q in g.queries.iter_mut() {
                gl.glCreateQueries(GL_TIMESTAMP, 2, q.as_mut_ptr());
            }
            for q in g.stamps.iter_mut() {
                gl.glCreateQueries(GL_TIMESTAMP, STAMPS as i32, q.as_mut_ptr());
            }
            gl.check("GPU setup");
        }
        g.reset_walkers(0x5eed);
        g.resize(w, h, 1)?;
        if g.gl.has_extension("GL_KHR_parallel_shader_compile") {
            unsafe { g.gl.glMaxShaderCompilerThreadsKHR(4) };
            g.parallel = true;
            let src = g.iter_src.replace("#include \"variations.glsl\"", VARIATIONS);
            let src = src.replacen('\n', &format!("\n{}", crate::var::three_d_glsl()), 1);
            let (p, s) = g.gl.program_async(&src);
            g.p_iter3 = Prog::Pending(p, s);
        }
        Ok(g)
    }

    fn iter_source(&self, ids: Option<&[i32]>) -> String {
        let src = self.iter_src.replace("#include \"variations.glsl\"", &specialize(VARIATIONS, ids));
        // the 3D variant (walker z, the 3D camera, direct colour)
        match ids {
            Some(k) if k.contains(&THREE_D) => src.replacen('\n', &format!("\n{}", crate::var::three_d_glsl()), 1),
            _ => src,
        }
    }

    fn iter_prog(gl: &Gl, src: &str, ids: Option<&[i32]>) -> Result<IterProg, String> {
        let src = src.replace("#include \"variations.glsl\"", &specialize(VARIATIONS, ids));
        let prog = gl.program("iterate.comp", &[(GL_COMPUTE_SHADER, &src)])?;
        Ok(IterProg::of(gl, prog))
    }

    fn key(ids: &[i32]) -> Vec<i32> {
        let mut key = ids.to_vec();
        // 3D and dc_ variations need the 3D variant (a 3D camera alone is
        // marked by sample::variation_ids)
        if ids.iter().any(|&id| crate::var::needs_3d(id)) {
            key.push(THREE_D);
        }
        key.sort();
        key.dedup();
        key
    }

    /// Starts compiling the program for these variations (if it isn't).
    pub fn prepare(&mut self, ids: &[i32]) {
        let key = Gpu::key(ids);
        if self.progs.contains_key(&key) {
            return;
        }
        if self.progs.len() >= 48 {
            // forget the programs not in use
            let cur = self.cur.prog;
            let gl = &self.gl;
            self.progs.retain(|_, p| match p {
                Prog::Ready(ip) if ip.prog != cur => {
                    unsafe { gl.glDeleteProgram(ip.prog) };
                    false
                }
                _ => true,
            });
        }
        let src = self.iter_source(Some(&key));
        let (p, s) = self.gl.program_async(&src);
        self.progs.insert(key, Prog::Pending(p, s));
    }

    /// Uses the program for exactly these variations once it is compiled,
    /// the general one until then. With `wait`, compiles it now.
    pub fn use_variations(&mut self, ids: &[i32], wait: bool) {
        let key = Gpu::key(ids);
        if !self.progs.contains_key(&key) {
            self.prepare(&key);
        }
        // the general program is flat: a 3D flame uses the general 3D one
        // meanwhile, or waits for its own if that isn't ready either
        let fallback = !key.contains(&THREE_D) || self.general3_ready();
        let entry = self.progs.get_mut(&key).unwrap();
        if let Prog::Pending(p, s) = *entry {
            if wait || !fallback || !self.parallel || self.gl.ready(p) {
                let t = std::time::Instant::now();
                *entry = match self.gl.finish_program(p, s) {
                    Ok(p) => Prog::Ready(IterProg::of(&self.gl, p)),
                    Err(e) => {
                        eprintln!("fleece: specialised shader failed, using the general one: {e}");
                        Prog::Failed
                    }
                };
                self.compile_ms = t.elapsed().as_secs_f32() * 1000.0;
            }
        }
        self.cur = match (&self.progs[&key], &self.p_iter3) {
            (Prog::Ready(p), _) => *p,
            (_, Prog::Ready(p3)) if key.contains(&THREE_D) => *p3,
            _ => self.p_iter,
        };
    }

    /// Whether the general 3D program is compiled (finishing it if it just was).
    fn general3_ready(&mut self) -> bool {
        if let Prog::Pending(p, s) = self.p_iter3 {
            if self.gl.ready(p) {
                self.p_iter3 = match self.gl.finish_program(p, s) {
                    Ok(p) => Prog::Ready(IterProg::of(&self.gl, p)),
                    Err(e) => {
                        eprintln!("fleece: the general 3D shader failed: {e}");
                        Prog::Failed
                    }
                };
            }
        }
        matches!(self.p_iter3, Prog::Ready(_))
    }

    /// Whether the specialised program is the one in use.
    pub fn specialised(&self) -> bool {
        self.cur.prog != self.p_iter.prog
    }

    /// Back to the program with every variation.
    pub fn use_all_variations(&mut self) {
        self.cur = self.p_iter;
    }

    /// (Re)allocates everything sized by the picture (`w` x `h`) and the
    /// histogram (`os` x `os` buckets a pixel). Fails (with nothing
    /// allocated) if the video memory runs out.
    pub fn resize(&mut self, w: u32, h: u32, os: u32) -> Result<(), String> {
        if (w, h, os) == (self.w, self.h, self.os) && self.hist != 0 {
            return Ok(());
        }
        self.free_sized();
        let (bw, bh) = (w * os, h * os);
        let gl = &self.gl;
        unsafe {
            gl.glGetError();
            let n = bw as isize * bh as isize * 16;
            gl.glCreateBuffers(1, &mut self.hist);
            gl.glNamedBufferStorage(self.hist, n, std::ptr::null(), GL_DYNAMIC_STORAGE_BIT);
            gl.glCreateBuffers(1, &mut self.tiles);
            let t = bw.div_ceil(16) as isize * bh.div_ceil(16) as isize * 4;
            gl.glNamedBufferStorage(self.tiles, t, std::ptr::null(), 0);
            let flags = GL_MAP_READ_BIT | GL_MAP_WRITE_BIT | GL_MAP_PERSISTENT_BIT | GL_MAP_COHERENT_BIT;
            let cn = crate::cpu::Hist::bytes(bw, bh) as isize;
            gl.glCreateBuffers(1, &mut self.cpu_got);
            gl.glNamedBufferStorage(self.cpu_got, crate::cpu::Hist::sums(bw, bh) as isize, std::ptr::null(), 0);
            gl.glCreateBuffers(2, self.cpu.as_mut_ptr());
            for i in 0..2 {
                gl.glNamedBufferStorage(self.cpu[i], cn, std::ptr::null(), flags | GL_CLIENT_STORAGE_BIT);
                self.cpu_ptr[i] = gl.glMapNamedBufferRange(self.cpu[i], 0, cn, flags) as *mut u32;
            }
            let tex = |fmt: GLenum, w: u32, h: u32, filter: GLint| texture(gl, fmt, w, h, filter);
            self.acc = tex(GL_RGBA32F, bw, bh, GL_NEAREST);
            self.dens = tex(GL_RGBA32F, bw, bh, GL_NEAREST);
            self.out = tex(GL_RGBA16F, w, h, GL_LINEAR);
            self.glowed = tex(GL_RGBA16F, w, h, GL_LINEAR);
            self.out8 = tex(GL_RGBA8, w, h, GL_NEAREST);
            let (mut lw, mut lh) = (w, h);
            for _ in 0..GLOW_LEVELS {
                lw = lw.div_ceil(2).max(1);
                lh = lh.div_ceil(2).max(1);
                self.glow_levels.push((tex(GL_RGBA16F, lw, lh, GL_LINEAR), lw, lh));
                if self.blur_levels.len() < BLUR_LEVELS {
                    self.blur_levels.push((tex(GL_RGBA16F, lw, lh, GL_LINEAR), lw, lh));
                }
            }
            let e = gl.glGetError();
            if e != 0 || self.cpu_ptr.iter().any(|p| p.is_null()) {
                self.free_sized();
                return Err(if e == GL_OUT_OF_MEMORY {
                    format!("not enough video memory for a {bw}x{bh} histogram")
                } else {
                    format!("OpenGL error 0x{e:04x} allocating a {bw}x{bh} histogram")
                });
            }
            for i in 0..2 {
                std::ptr::write_bytes(self.cpu_ptr[i] as *mut u8, 0, cn as usize);
            }
            // new storage holds whatever the memory held (a frame blend reads
            // acc from the start, and a NaN in it would stay for good)
            for t in [self.acc, self.dens, self.out, self.glowed, self.out8] {
                gl.glClearTexImage(t, 0, GL_RGBA, GL_FLOAT, std::ptr::null());
            }
        }
        (self.w, self.h, self.os, self.bw, self.bh) = (w, h, os, bw, bh);
        self.has_frame = false;
        // the passes' times were another size's
        self.stamped = [0; QUERY_RING];
        self.query_rounds = [0.0; QUERY_RING];
        (self.rest_ms, self.round_ms) = Default::default();
        self.clear_hist();
        Ok(())
    }

    /// Frees what `resize` allocated.
    fn free_sized(&mut self) {
        let gl = &self.gl;
        unsafe {
            gl.glFinish();
            if self.hist != 0 {
                gl.glDeleteBuffers(1, &self.hist);
                gl.glDeleteBuffers(1, &self.tiles);
                gl.glDeleteBuffers(1, &self.cpu_got);
                gl.glDeleteBuffers(2, self.cpu.as_ptr());
                for t in [self.acc, self.dens, self.out, self.glowed, self.out8] {
                    gl.glDeleteTextures(1, &t);
                }
                for (t, ..) in self.glow_levels.iter().chain(&self.blur_levels) {
                    gl.glDeleteTextures(1, t);
                }
                for f in self.fence.iter_mut() {
                    if !f.is_null() {
                        gl.glDeleteSync(*f);
                        *f = std::ptr::null();
                    }
                }
            }
        }
        self.free_spread();
        self.glow_levels.clear();
        self.blur_levels.clear();
        (self.hist, self.cpu, self.cpu_ptr, self.acc, self.dens, self.out, self.glowed, self.out8) =
            (0, [0; 2], [std::ptr::null_mut(); 2], 0, 0, 0, 0, 0);
        (self.w, self.h, self.bw, self.bh) = (0, 0, 0, 0);
    }

    /// The CPU histogram `i` for the workers.
    pub fn cpu_hist(&self, i: usize) -> crate::cpu::Hist {
        crate::cpu::Hist { ptr: self.cpu_ptr[i], w: self.bw, h: self.bh }
    }

    /// Blocks until the GPU has finished reading and clearing CPU histogram `i`.
    pub fn wait_cpu_hist(&mut self, i: usize) {
        let f = std::mem::replace(&mut self.fence[i], std::ptr::null());
        if !f.is_null() {
            unsafe {
                self.gl.glClientWaitSync(f, GL_SYNC_FLUSH_COMMANDS_BIT, 1_000_000_000);
                self.gl.glDeleteSync(f);
            }
        }
    }

    /// New walker positions everywhere (a cut to an unrelated flame).
    pub fn reset_walkers(&mut self, seed: u32) {
        let gl = &self.gl;
        unsafe {
            gl.glUseProgram(self.p_reset);
            gl.glProgramUniform1ui(self.p_reset, self.loc.rs_seed, seed);
            gl.glBindBufferBase(GL_SHADER_STORAGE_BUFFER, 1, self.walk);
            gl.glBindBufferBase(GL_SHADER_STORAGE_BUFFER, 2, self.aux);
            gl.glDispatchCompute(WALKERS / GROUP, 1, 1);
            gl.glMemoryBarrier(GL_SHADER_STORAGE_BARRIER_BIT);
        }
    }

    pub fn upload(&mut self, samples: &[Sample]) {
        let n = samples.len().min(MAX_SAMPLES);
        let b = Sample::as_bytes(&samples[..n]);
        unsafe { self.gl.glNamedBufferSubData(self.samples, 0, b.len() as isize, b.as_ptr() as *const c_void) };
        self.nsamples = n as u32;
    }

    pub fn clear_hist(&mut self) {
        let zero = 0u32;
        unsafe {
            self.gl.glClearNamedBufferData(self.hist, GL_R32UI, GL_RED_INTEGER, GL_UNSIGNED_INT, &zero as *const u32 as _)
        };
    }

    /// `rounds` of the chaos game: WALKERS x ITERS iterations each, the last
    /// one cut short for a part of one. Returns the iterations.
    pub fn iterate(&mut self, rounds: f32) -> u64 {
        let iters = (rounds * ITERS as f32).round() as u32;
        let gl = &self.gl;
        let q = self.query_frame % QUERY_RING;
        unsafe {
            gl.glQueryCounter(self.queries[q][0], GL_TIMESTAMP);
            let p = self.cur;
            gl.glUseProgram(p.prog);
            gl.glProgramUniform1i(p.prog, p.nsamples, self.nsamples as i32);
            gl.glProgramUniform2i(p.prog, p.size, self.bw as i32, self.bh as i32);
            gl.glBindBufferBase(GL_SHADER_STORAGE_BUFFER, 0, self.samples);
            gl.glBindBufferBase(GL_SHADER_STORAGE_BUFFER, 1, self.walk);
            gl.glBindBufferBase(GL_SHADER_STORAGE_BUFFER, 2, self.aux);
            gl.glBindBufferBase(GL_SHADER_STORAGE_BUFFER, 3, self.hist);
            for done in (0..iters).step_by(ITERS as usize) {
                gl.glProgramUniform1i(p.prog, p.iters, (iters - done).min(ITERS) as i32);
                gl.glProgramUniform1i(p.prog, p.sample0, self.sample_cursor as i32);
                self.sample_cursor = self.sample_cursor.wrapping_add(7);
                gl.glDispatchCompute(WALKERS / GROUP, 1, 1);
                gl.glMemoryBarrier(GL_SHADER_STORAGE_BARRIER_BIT);
            }
            gl.glQueryCounter(self.queries[q][1], GL_TIMESTAMP);
        }
        self.query_rounds[q] = iters as f32 / ITERS as f32;
        self.query_frame += 1;
        // the oldest query in the ring is (almost always) ready by now
        if self.query_frame >= QUERY_RING {
            let old = self.query_frame % QUERY_RING;
            let mut ready = 0;
            unsafe { gl.glGetQueryObjectiv(self.queries[old][1], GL_QUERY_RESULT_AVAILABLE, &mut ready) };
            if ready != 0 && self.query_rounds[old] > 0.0 {
                let (mut t0, mut t1) = (0u64, 0u64);
                unsafe {
                    gl.glGetQueryObjectui64v(self.queries[old][0], GL_QUERY_RESULT, &mut t0);
                    gl.glGetQueryObjectui64v(self.queries[old][1], GL_QUERY_RESULT, &mut t1);
                }
                let (ms, d) = (t1.saturating_sub(t0) as f32 * 1e-6, self.query_rounds[old]);
                self.last_ms = Some((ms, d));
                self.round_ms.add(ms / d);
            }
        }
        iters as u64 * WALKERS as u64
    }

    /// Marks this point of the frame's passes on the GPU's clock.
    fn stamp(&mut self, i: usize) {
        let f = self.stamp_frame % QUERY_RING;
        unsafe { self.gl.glQueryCounter(self.stamps[f][i], GL_TIMESTAMP) };
        self.stamped[f] |= 1 << i;
    }

    /// A new frame's passes: reads the oldest frame's timestamps in the ring
    /// (if they are in: it never waits) and starts this one's.
    fn stamp_start(&mut self) {
        self.stamp_frame += 1;
        let f = self.stamp_frame % QUERY_RING;
        let made = std::mem::take(&mut self.stamped[f]);
        if made != 0 {
            let last = 31 - made.leading_zeros() as usize;
            let mut ready = 0;
            unsafe { self.gl.glGetQueryObjectiv(self.stamps[f][last], GL_QUERY_RESULT_AVAILABLE, &mut ready) };
            if ready != 0 {
                let mut t = [0u64; STAMPS];
                for (i, t) in t.iter_mut().enumerate().filter(|(i, _)| made >> i & 1 != 0) {
                    unsafe { self.gl.glGetQueryObjectui64v(self.stamps[f][i], GL_QUERY_RESULT, t) };
                }
                let mut ms = 0.0;
                let mut line = String::new();
                for i in 1..STAMPS {
                    // (a frame without glow has no stamp for it)
                    if made >> (i - 1) & 3 == 3 && !PASSES[i].is_empty() {
                        let d = t[i].saturating_sub(t[i - 1]) as f32 * 1e-6;
                        ms += d;
                        if self.prof {
                            line += &format!("{}={d:.3} ", PASSES[i]);
                        }
                    }
                }
                if self.prof {
                    let (it, n) = self.last_ms.unwrap_or_default();
                    eprintln!("{line}rest={ms:.3} iterate={it:.3}/{n}");
                }
                self.rest_ms.add(ms);
            }
        }
        self.stamp(0);
    }

    /// acc = acc * decay + GPU histogram + CPU histogram `cpu` (decay 1
    /// keeps adding, 0 starts afresh); then the CPU histogram is cleared for
    /// reuse and the GPU's for the next frame.
    pub fn merge(&mut self, cpu: Option<usize>, decay: f32) {
        self.stamp_start();
        let gl = &self.gl;
        unsafe {
            if let Some(i) = cpu {
                // read by the shader, each bucket would be a request of its
                // own over the bus: several times slower than one copy
                gl.glCopyNamedBufferSubData(self.cpu[i], self.cpu_got, 0, 0, crate::cpu::Hist::sums(self.bw, self.bh) as isize);
            }
            gl.glUseProgram(self.p_merge);
            gl.glBindBufferBase(GL_SHADER_STORAGE_BUFFER, 8, self.cpu_got);
            gl.glProgramUniform1i(self.p_merge, self.loc.mg_cpu, cpu.is_some() as i32);
            gl.glProgramUniform1f(self.p_merge, self.loc.mg_decay, decay);
            gl.glProgramUniform2i(self.p_merge, self.loc.mg_size, self.bw as i32, self.bh as i32);
            gl.glBindBufferBase(GL_SHADER_STORAGE_BUFFER, 3, self.hist);
            gl.glBindBufferBase(GL_SHADER_STORAGE_BUFFER, 4, self.cpu[cpu.unwrap_or(0)]);
            gl.glBindBufferBase(GL_SHADER_STORAGE_BUFFER, 7, self.tiles);
            gl.glBindImageTexture(0, self.acc, 0, 0, 0, GL_READ_WRITE, GL_RGBA32F);
            gl.glDispatchCompute(self.bw.div_ceil(16), self.bh.div_ceil(16), 1);
            gl.glMemoryBarrier(GL_ALL_BARRIER_BITS);
            let zero = 0u32;
            gl.glClearNamedBufferData(self.hist, GL_R32UI, GL_RED_INTEGER, GL_UNSIGNED_INT, &zero as *const u32 as _);
            if let Some(i) = cpu {
                // the CPU's sums from the zeros just made, in one piece as they
                // came (merge.comp cleared the carries it read)
                gl.glCopyNamedBufferSubData(self.hist, self.cpu[i], 0, 0, crate::cpu::Hist::sums(self.bw, self.bh) as isize);
                if !self.fence[i].is_null() {
                    gl.glDeleteSync(self.fence[i]);
                }
                self.fence[i] = gl.glFenceSync(GL_SYNC_GPU_COMMANDS_COMPLETE, 0);
            }
        }
        self.stamp(1);
    }

    /// flam3's density estimation, from acc into dens.
    fn run_de(&self, t: &Tone) {
        let gl = &self.gl;
        let os = self.os as f32;
        unsafe {
            let v2 = self.dither as usize;
            let (p, l) = (self.p_de[v2], &self.loc.de[v2]);
            gl.glUseProgram(p);
            gl.glProgramUniform2i(p, l[0], self.bw as i32, self.bh as i32);
            gl.glProgramUniform2f(p, l[1], t.brightness * 268.0 / 256.0, t.density);
            // flam3 scales the kernels by the supersampling; the gather reaches de_reach
            let cmax = if t.de_radius > 0.0 { (t.de_radius * os + 1.0).min(self.de_reach as f32 + 1.0) } else { 0.0 };
            gl.glProgramUniform4f(p, l[2], cmax, t.de_min * os + 1.0, t.de_curve.max(0.01), 0.0);
            gl.glBindTextureUnit(0, self.acc);
            gl.glBindBufferBase(GL_SHADER_STORAGE_BUFFER, 5, self.knorm);
            gl.glBindBufferBase(GL_SHADER_STORAGE_BUFFER, 7, self.tiles);
            gl.glBindImageTexture(1, self.dens, 0, 0, 0, GL_WRITE_ONLY, GL_RGBA32F);
            gl.glDispatchCompute(self.bw.div_ceil(16), self.bh.div_ceil(16), 1);
            gl.glMemoryBarrier(GL_ALL_BARRIER_BITS);
        }
    }

    /// Allocates what spread.comp works in (classic and stills do without it).
    /// False: no video memory for it.
    fn make_spread(&mut self) -> bool {
        if self.spread.dens[1] != 0 || self.no_spread {
            return !self.no_spread;
        }
        let (gl, bw, bh) = (&self.gl, self.bw, self.bh);
        let mut s = Spread::default();
        // SAFETY: plain calls on a current context
        let e = unsafe {
            gl.glGetError();
            for i in 0..SQUARES {
                // (whole tiles of 32 buckets)
                let (vw, vh) = (bw.div_ceil(32) * (8 >> i), bh.div_ceil(32) * (8 >> i));
                s.raw[i] = texture(gl, GL_RG32F, vw, vh, GL_LINEAR);
                s.var[i] = texture(gl, GL_RG32F, vw, vh, GL_LINEAR);
            }
            for g in 0..GRIDS {
                let (gw, gh) = (bw.div_ceil(1 << g), bh.div_ceil(1 << g));
                s.val[g] = texture(gl, GL_RGBA16F, gw, gh, GL_NEAREST);
                s.wid[g] = texture(gl, GL_RG16F, gw, gh, GL_NEAREST);
                if g > 0 {
                    s.dens[g] = texture(gl, GL_RGBA16F, gw, gh, GL_LINEAR);
                    s.sum[g] = texture(gl, GL_R16F, gw, gh, GL_LINEAR);
                }
            }
            gl.glGetError()
        };
        self.spread = s;
        if e != 0 {
            self.free_spread();
            self.no_spread = true;
        }
        e == 0
    }

    fn free_spread(&mut self) {
        let s = std::mem::take(&mut self.spread);
        for t in s.raw.iter().chain(&s.var).chain(&s.val).chain(&s.wid).chain(&s.dens).chain(&s.sum) {
            // SAFETY: names made by make_spread, or 0 (which GL ignores)
            unsafe { self.gl.glDeleteTextures(1, t) };
        }
        self.no_spread = false;
    }

    /// v2's density estimation (spread.comp), from acc into dens.
    fn run_spread(&self, t: &Tone) {
        let (gl, s, os) = (&self.gl, &self.spread, self.os as f32);
        let size = |g: usize| (self.bw.div_ceil(1 << g), self.bh.div_ceil(1 << g));
        unsafe {
            let image = |i: usize, t: GLuint, fmt: GLenum| gl.glBindImageTexture(i as u32, t, 0, 0, 0, GL_WRITE_ONLY, fmt);
            let (p, l) = (self.p_spread[0], &self.loc.sp[0]);
            gl.glUseProgram(p);
            gl.glProgramUniform2i(p, l[0], self.bw as i32, self.bh as i32);
            gl.glBindTextureUnit(0, self.acc);
            for i in 0..SQUARES {
                image(i, s.raw[i], GL_RG32F);
            }
            gl.glDispatchCompute(self.bw.div_ceil(32), self.bh.div_ceil(32), 1);
            gl.glMemoryBarrier(GL_ALL_BARRIER_BITS);
            let (p, l) = (self.p_spread[1], &self.loc.sp[1]);
            gl.glUseProgram(p);
            for i in 0..SQUARES {
                let (vw, vh) = (self.bw.div_ceil(32) * (8 >> i), self.bh.div_ceil(32) * (8 >> i));
                gl.glProgramUniform2i(p, l[0], vw as i32, vh as i32);
                gl.glBindTextureUnit(0, s.raw[i]);
                image(0, s.var[i], GL_RG32F);
                gl.glDispatchCompute(vw.div_ceil(16), vh.div_ceil(16), 1);
            }
            gl.glMemoryBarrier(GL_ALL_BARRIER_BITS);
            let (p, l) = (self.p_spread[2], &self.loc.sp[2]);
            gl.glUseProgram(p);
            gl.glProgramUniform2i(p, l[0], self.bw as i32, self.bh as i32);
            gl.glProgramUniform2f(p, l[1], t.brightness * 268.0 / 256.0, t.density);
            let cmax = (t.de_radius * os + 1.0).min(self.de_reach as f32 + 1.0);
            gl.glProgramUniform4f(p, l[2], cmax, t.de_min * os + 1.0, t.de_curve.max(0.01), 0.0);
            gl.glBindTextureUnit(0, self.acc);
            for i in 0..SQUARES {
                gl.glBindTextureUnit(1 + i as u32, s.var[i]);
            }
            for g in 0..GRIDS {
                image(g, s.val[g], GL_RGBA16F);
                image(GRIDS + g, s.wid[g], GL_RG16F);
            }
            gl.glDispatchCompute(self.bw.div_ceil(16), self.bh.div_ceil(16), 1);
            gl.glMemoryBarrier(GL_ALL_BARRIER_BITS);
            gl.glBindBufferBase(GL_SHADER_STORAGE_BUFFER, 5, self.knorm);
            // from the coarsest grid up to the buckets
            for g in (0..GRIDS).rev() {
                let i = if g > 0 { 3 } else { 4 };
                let (p, l, (w, h)) = (self.p_spread[i], &self.loc.sp[i], size(g));
                gl.glUseProgram(p);
                gl.glProgramUniform2i(p, l[0], w as i32, h as i32);
                gl.glProgramUniform1i(p, l[3], (g == GRIDS - 1) as i32);
                gl.glBindTextureUnit(1, s.val[g]);
                gl.glBindTextureUnit(2, s.wid[g]);
                if g < GRIDS - 1 {
                    gl.glBindTextureUnit(3, s.dens[g + 1]);
                    gl.glBindTextureUnit(4, s.sum[g + 1]);
                }
                if g > 0 {
                    image(0, s.dens[g], GL_RGBA16F);
                    image(1, s.sum[g], GL_R16F);
                } else {
                    image(0, self.dens, GL_RGBA32F);
                }
                gl.glDispatchCompute(w.div_ceil(16), h.div_ceil(16), 1);
                gl.glMemoryBarrier(GL_ALL_BARRIER_BITS);
            }
        }
    }

    /// The finished frame: density estimation per bucket, flam3's spatial
    /// filter down to pixels and its gamma (into `out`), then glow if on.
    pub fn tone(&mut self, t: &Tone) {
        if self.dither && t.de_radius > 0.0 && self.make_spread() {
            self.run_spread(t);
        } else {
            self.run_de(t);
        }
        self.stamp(2);
        let gl = &self.gl;
        unsafe {
            let (fw, filt) = spatial_filter(self.os, t.filter);
            let si = self.stats_frame % STATS_RING;
            let zero = 0u32;
            gl.glClearNamedBufferData(self.counts, GL_R32UI, GL_RED_INTEGER, GL_UNSIGNED_INT, &zero as *const u32 as _);
            gl.glUseProgram(self.p_finish);
            let (p, l) = (self.p_finish, &self.loc.fi);
            gl.glProgramUniform2i(p, l[0], self.w as i32, self.h as i32);
            gl.glProgramUniform2i(p, l[1], self.bw as i32, self.bh as i32);
            gl.glProgramUniform1i(p, l[2], self.os as i32);
            gl.glProgramUniform1i(p, l[3], fw as i32);
            gl.glProgramUniform1fv(p, l[4], filt.len() as i32, filt.as_ptr());
            gl.glProgramUniform1f(p, l[5], 1.0 / t.gamma.max(0.1));
            gl.glProgramUniform1f(p, l[6], t.vibrancy);
            gl.glProgramUniform4f(p, l[7], t.background[0], t.background[1], t.background[2], 0.0);
            gl.glProgramUniform1f(p, l[8], t.highlight);
            gl.glProgramUniform1f(p, l[9], t.gamma_threshold);
            gl.glProgramUniform1f(p, l[10], t.exposure);
            gl.glProgramUniform1i(p, l[11], self.dither as i32);
            gl.glBindTextureUnit(0, self.dens);
            gl.glBindImageTexture(1, self.out, 0, 0, 0, GL_WRITE_ONLY, GL_RGBA16F);
            gl.glBindBufferBase(GL_SHADER_STORAGE_BUFFER, 6, self.counts);
            gl.glDispatchCompute(self.w.div_ceil(16), self.h.div_ceil(16), 1);
            gl.glMemoryBarrier(GL_ALL_BARRIER_BITS);
            // atomics over the bus are slow: counted in video memory, then copied
            gl.glCopyNamedBufferSubData(self.counts, self.stats[si], 0, 0, 66 * 4);
            if !self.stats_fence[si].is_null() {
                gl.glDeleteSync(self.stats_fence[si]);
            }
            self.stats_fence[si] = gl.glFenceSync(GL_SYNC_GPU_COMMANDS_COMPLETE, 0);
        }
        self.stamp(3);
        self.stats_frame += 1;
        self.has_frame = true;
        self.read_stats();
        if self.glow > 0.0 {
            self.run_glow();
            self.stamp(4);
        }
    }

    /// The oldest brightness counts in the ring, if the GPU is done with them.
    fn read_stats(&mut self) {
        let i = self.stats_frame % STATS_RING;
        let f = self.stats_fence[i];
        if f.is_null() {
            return;
        }
        let r = unsafe { self.gl.glClientWaitSync(f, 0, 0) };
        if r == GL_TIMEOUT_EXPIRED || r == GL_WAIT_FAILED {
            return;
        }
        let v = unsafe { std::slice::from_raw_parts(self.stats_ptr[i], 66) };
        let mut st = FrameStats { lit: v[64], saturated: v[65], pixels: self.w * self.h, ..Default::default() };
        st.bins.copy_from_slice(&v[..64]);
        self.frame_stats = Some(st);
    }

    /// Glow: the blur chain down from `out`, back up, and added to the picture in `glowed`.
    fn run_glow(&mut self) {
        let gl = &self.gl;
        let (p, l) = (self.p_glow, &self.loc.gl);
        let n = self.glow_levels.len();
        unsafe {
            gl.glUseProgram(p);
            gl.glProgramUniform1f(p, l[3], GLOW_THRESHOLD);
            // the chain sums every level: share the strength among them
            gl.glProgramUniform1f(p, l[4], self.glow * 1.5 / n as f32);
            gl.glProgramUniform1f(p, l[5], self.glow_cap);
            let (mut src, mut sw, mut sh) = (self.out, self.w, self.h);
            for (i, &(t, w, h)) in self.glow_levels.iter().enumerate() {
                gl.glProgramUniform1i(p, l[0], if i == 0 { 0 } else { 1 });
                gl.glProgramUniform2i(p, l[1], w as i32, h as i32);
                gl.glProgramUniform2f(p, l[2], 1.0 / sw as f32, 1.0 / sh as f32);
                gl.glBindTextureUnit(0, src);
                gl.glBindImageTexture(0, t, 0, 0, 0, GL_READ_WRITE, GL_RGBA16F);
                gl.glDispatchCompute(w.div_ceil(16), h.div_ceil(16), 1);
                gl.glMemoryBarrier(GL_ALL_BARRIER_BITS);
                (src, sw, sh) = (t, w, h);
            }
            gl.glProgramUniform1i(p, l[0], 2);
            for i in (0..n - 1).rev() {
                let (t, w, h) = self.glow_levels[i];
                let (s, ssw, ssh) = self.glow_levels[i + 1];
                gl.glProgramUniform2i(p, l[1], w as i32, h as i32);
                gl.glProgramUniform2f(p, l[2], 1.0 / ssw as f32, 1.0 / ssh as f32);
                gl.glBindTextureUnit(0, s);
                gl.glBindImageTexture(0, t, 0, 0, 0, GL_READ_WRITE, GL_RGBA16F);
                gl.glDispatchCompute(w.div_ceil(16), h.div_ceil(16), 1);
                gl.glMemoryBarrier(GL_ALL_BARRIER_BITS);
            }
            gl.glProgramUniform1i(p, l[0], 3);
            gl.glProgramUniform2i(p, l[1], self.w as i32, self.h as i32);
            gl.glBindTextureUnit(0, self.glow_levels[0].0);
            gl.glBindTextureUnit(1, self.out);
            gl.glBindImageTexture(1, self.glowed, 0, 0, 0, GL_WRITE_ONLY, GL_RGBA16F);
            gl.glDispatchCompute(self.w.div_ceil(16), self.h.div_ceil(16), 1);
            gl.glMemoryBarrier(GL_ALL_BARRIER_BITS);
        }
    }

    /// The picture as shown: with glow, or the plain one.
    fn shown(&self) -> GLuint {
        if self.glow > 0.0 { self.glowed } else { self.out }
    }

    /// Card `i` of the interface: premultiplied RGBA8, its top left at (`x`,
    /// `y`) of the drawable.
    pub fn set_card(&mut self, i: usize, x: i32, y: i32, w: u32, h: u32, rgba: &[u8]) {
        while self.cards.len() <= i {
            self.cards.push(Card { tex: 0, x: 0, y: 0, w: 0, h: 0 });
        }
        let gl = &self.gl;
        let c = &mut self.cards[i];
        unsafe {
            if (c.w, c.h) != (w, h) {
                if c.tex != 0 {
                    gl.glDeleteTextures(1, &c.tex);
                }
                gl.glCreateTextures(GL_TEXTURE_2D, 1, &mut c.tex);
                gl.glTextureStorage2D(c.tex, 1, GL_RGBA8, w as i32, h as i32);
                gl.glTextureParameteri(c.tex, GL_TEXTURE_MIN_FILTER, GL_NEAREST);
                gl.glTextureParameteri(c.tex, GL_TEXTURE_MAG_FILTER, GL_NEAREST);
            }
            gl.glTextureSubImage2D(c.tex, 0, 0, 0, w as i32, h as i32, GL_RGBA, GL_UNSIGNED_BYTE, rgba.as_ptr() as _);
        }
        (c.x, c.y, c.w, c.h) = (x, y, w, h);
    }

    /// Blurs the picture for the backdrop: down the chain, and back up to a quarter.
    fn run_blur(&self) {
        let gl = &self.gl;
        let (p, l) = (self.p_glow, &self.loc.gl);
        unsafe {
            gl.glUseProgram(p);
            let pass = |mode: i32, (src, sw, sh): (GLuint, u32, u32), (t, w, h): (GLuint, u32, u32)| {
                gl.glProgramUniform1i(p, l[0], mode);
                gl.glProgramUniform2i(p, l[1], w as i32, h as i32);
                gl.glProgramUniform2f(p, l[2], 1.0 / sw as f32, 1.0 / sh as f32);
                gl.glBindTextureUnit(0, src);
                gl.glBindImageTexture(0, t, 0, 0, 0, GL_READ_WRITE, GL_RGBA16F);
                gl.glDispatchCompute(w.div_ceil(16), h.div_ceil(16), 1);
                gl.glMemoryBarrier(GL_ALL_BARRIER_BITS);
            };
            let mut from = (self.shown(), self.w, self.h);
            for &to in &self.blur_levels {
                pass(1, from, to);
                from = to;
            }
            for i in (1..self.blur_levels.len() - 1).rev() {
                pass(4, self.blur_levels[i + 1], self.blur_levels[i]);
            }
        }
    }

    /// Draws the frame into `rect` (x, y, w, h in clip space) of the drawable
    /// (`dw` x `dh`), what is left beside it black or (`backdrop`) the picture
    /// carried on out of focus, and the interface's `cards` (each a card's
    /// index and how far it has faded in).
    pub fn present(&mut self, dw: u32, dh: u32, rect: [f32; 4], backdrop: bool, cards: &[(usize, f32)]) {
        self.stamp(5);
        let beside = rect[2] < 1.999 || rect[3] < 1.999;
        if backdrop && beside {
            self.run_blur();
        }
        let gl = &self.gl;
        let (p, l) = (self.p_present, &self.loc.pr);
        unsafe {
            gl.glViewport(0, 0, dw as i32, dh as i32);
            gl.glClearColor(0.0, 0.0, 0.0, 1.0);
            gl.glClear(GL_COLOR_BUFFER_BIT);
            gl.glUseProgram(p);
            gl.glBindVertexArray(self.vao);
            gl.glProgramUniform1f(p, l[3], self.dither as i32 as f32);
            gl.glBindTextureUnit(0, self.shown());
            if backdrop && beside {
                gl.glBindTextureUnit(1, self.blur_levels[1].0);
                gl.glProgramUniform1i(p, l[1], 2);
                gl.glProgramUniform4f(p, l[0], -1.0, -1.0, 2.0, 2.0);
                let (w, h) = (rect[2] / 2.0, rect[3] / 2.0);
                gl.glProgramUniform4f(p, l[5], (1.0 - w) / 2.0, (1.0 - h) / 2.0, w, h);
                gl.glDrawArrays(GL_TRIANGLES, 0, 6);
            }
            gl.glProgramUniform1i(p, l[1], 0);
            gl.glProgramUniform2f(p, l[4], rect[2] / 2.0 * dw as f32, rect[3] / 2.0 * dh as f32);
            gl.glProgramUniform4f(p, l[0], rect[0], rect[1], rect[2], rect[3]);
            gl.glDrawArrays(GL_TRIANGLES, 0, 6);
            gl.glEnable(GL_BLEND);
            gl.glBlendFunc(GL_ONE, GL_ONE_MINUS_SRC_ALPHA);
            gl.glProgramUniform1i(p, l[1], 1);
            for &(i, alpha) in cards {
                let Some(c) = self.cards.get(i).filter(|c| c.tex != 0 && alpha > 0.0) else { continue };
                gl.glBindTextureUnit(0, c.tex);
                gl.glProgramUniform1f(p, l[2], alpha.min(1.0));
                let (sx, sy) = (2.0 / dw as f32, 2.0 / dh as f32);
                let (w, h) = (c.w as f32 * sx, c.h as f32 * sy);
                gl.glProgramUniform4f(p, l[0], -1.0 + c.x as f32 * sx, 1.0 - c.y as f32 * sy - h, w, h);
                gl.glDrawArrays(GL_TRIANGLES, 0, 6);
            }
            gl.glDisable(GL_BLEND);
        }
        self.stamp(6);
    }

    /// The tone-mapped frame, RGB8, top row first.
    pub fn read_rgb(&self) -> Vec<u8> {
        let (w, h) = (self.w as usize, self.h as usize);
        let mut rgba = vec![0u8; w * h * 4];
        unsafe {
            let (gl, p, l) = (&self.gl, self.p_glow, &self.loc.gl);
            gl.glUseProgram(p);
            gl.glProgramUniform1i(p, l[0], 5);
            gl.glProgramUniform2i(p, l[1], self.w as i32, self.h as i32);
            gl.glProgramUniform1f(p, l[6], self.dither as i32 as f32);
            gl.glBindTextureUnit(0, self.shown());
            gl.glBindImageTexture(2, self.out8, 0, 0, 0, GL_WRITE_ONLY, GL_RGBA8);
            gl.glDispatchCompute(self.w.div_ceil(16), self.h.div_ceil(16), 1);
            gl.glMemoryBarrier(GL_ALL_BARRIER_BITS);
            gl.glGetTextureImage(self.out8, 0, GL_RGBA, GL_UNSIGNED_BYTE, rgba.len() as i32, rgba.as_mut_ptr() as _)
        };
        let mut rgb = Vec::with_capacity(w * h * 3);
        for row in 0..h {
            for px in rgba[row * w * 4..(row + 1) * w * 4].chunks_exact(4) {
                rgb.extend_from_slice(&px[..3]);
            }
        }
        rgb
    }

    /// The finished picture shrunk to `w` pixels wide (no more than it has):
    /// width, height, RGB8. Only the small picture comes over the bus.
    pub fn read_small(&self, w: u32) -> (u32, u32, Vec<u8>) {
        let w = w.clamp(1, self.w);
        let h = (self.h * w / self.w).max(1);
        let mut rgba = vec![0u8; (w * h * 4) as usize];
        // SAFETY: out8 is the picture's size, so at least w x h; the buffer
        // holds the w x h RGBA8 pixels asked for
        unsafe {
            let (gl, p, l) = (&self.gl, self.p_glow, &self.loc.gl);
            gl.glUseProgram(p);
            gl.glProgramUniform1i(p, l[0], 6);
            gl.glProgramUniform2i(p, l[1], w as i32, h as i32);
            gl.glBindTextureUnit(0, self.shown());
            gl.glBindImageTexture(2, self.out8, 0, 0, 0, GL_WRITE_ONLY, GL_RGBA8);
            gl.glDispatchCompute(w.div_ceil(16), h.div_ceil(16), 1);
            gl.glMemoryBarrier(GL_ALL_BARRIER_BITS);
            gl.glGetTextureSubImage(self.out8, 0, 0, 0, 0, w as i32, h as i32, 1, GL_RGBA, GL_UNSIGNED_BYTE, rgba.len() as i32, rgba.as_mut_ptr() as _);
        }
        (w, h, rgba.chunks_exact(4).flat_map(|p| [p[0], p[1], p[2]]).collect())
    }

    /// What `present` drew (the default framebuffer), RGB8, top row first.
    pub fn read_screen(&self, w: u32, h: u32) -> Vec<u8> {
        let (w, h) = (w as usize, h as usize);
        let mut rgba = vec![0u8; w * h * 4];
        unsafe { self.gl.glReadPixels(0, 0, w as i32, h as i32, GL_RGBA, GL_UNSIGNED_BYTE, rgba.as_mut_ptr() as _) };
        let mut rgb = Vec::with_capacity(w * h * 3);
        for row in (0..h).rev() {
            for px in rgba[row * w * 4..(row + 1) * w * 4].chunks_exact(4) {
                rgb.extend_from_slice(&px[..3]);
            }
        }
        rgb
    }

    /// The raw summed histogram (r, g, b, count per bucket) for tests.
    pub fn read_acc(&self) -> Vec<f32> {
        let n = self.bw as usize * self.bh as usize * 4;
        let mut v = vec![0f32; n];
        unsafe { self.gl.glGetTextureImage(self.acc, 0, GL_RGBA, GL_FLOAT, (n * 4) as i32, v.as_mut_ptr() as _) };
        v
    }

    pub fn finish(&self) {
        unsafe { self.gl.glFinish() };
    }

    /// Free video memory in MB (NVIDIA only; None elsewhere).
    pub fn free_vram_mb(&self) -> Option<u32> {
        let mut kb = -1;
        unsafe {
            self.gl.glGetIntegerv(GL_GPU_MEMORY_INFO_CURRENT_AVAILABLE_VIDMEM_NVX, &mut kb);
            self.gl.glGetError();
        }
        (kb > 0).then_some(kb as u32 / 1024)
    }
}

/// flam3_create_spatial_filter's gaussian for `os` buckets a pixel and
/// filter radius `radius` (pixels), as one axis (the 2D filter is its
/// product with itself): its width in buckets and its weights, summing to 1.
pub fn spatial_filter(os: u32, radius: f32) -> (usize, [f32; 32]) {
    let support = 1.5f64;
    let fw = 2.0 * support * os as f64 * radius.max(0.0) as f64;
    let mut width = fw as usize + 1;
    // the kernel has the parity of os, so it centres on the pixel's buckets
    if (width ^ os as usize) & 1 == 1 {
        width += 1;
    }
    let width = width.min(32);
    let adjust = if fw > 0.0 { support * width as f64 / fw } else { 1.0 };
    let mut k = [0f32; 32];
    let mut sum = 0.0;
    for (i, v) in k.iter_mut().enumerate().take(width) {
        let x = ((2.0 * i as f64 + 1.0) / width as f64 - 1.0) * adjust;
        let g = (-2.0 * x * x).exp();
        *v = g as f32;
        sum += g;
    }
    for v in k.iter_mut().take(width) {
        *v = (*v as f64 / sum) as f32;
    }
    (width, k)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A frame loop against a pretend GPU: a round costs `cost(frame)` ms, a
    /// batch 0.05 ms more, and now and then another program takes its time.
    /// Times come three frames late, as from the query ring. Returns each
    /// frame's (rounds, ms of iterate and `rest`).
    fn run(frames: usize, budget: f32, rest: f32, cost: impl Fn(usize) -> f32) -> Vec<(f32, f32)> {
        let (mut per, mut others) = (Recent::default(), Recent::default());
        let (mut now, mut out, mut late) = (2.0, Vec::new(), std::collections::VecDeque::new());
        for f in 0..frames {
            let ms = 0.05 + cost(f) * now;
            out.push((now, ms + rest));
            late.push_back((ms * if f % 7 == 3 { 2.5 } else { 1.0 } / now, rest));
            if late.len() > 3 {
                let (p, r) = late.pop_front().unwrap();
                per.add(p);
                others.add(r);
                now = next_rounds(now, per.median().unwrap(), others.median().unwrap(), budget, 256.0);
            }
        }
        out
    }

    #[test]
    fn the_budget_settles_and_recovers_after_a_heavy_sheep() {
        for (budget, rest) in [(14.2, 1.5), (7.0, 1.5), (2.7, 1.5), (5.9, 1.0)] {
            // a sheep six times as heavy from frame 100 to 200
            let v = run(300, budget, rest, |f| if (100..200).contains(&f) { 3.0 } else { 0.5 });
            for (from, to) in [(25, 100), (112, 200), (225, 300)] {
                for (f, x) in v[from..to].iter().enumerate() {
                    assert!((x.1 - budget).abs() < 0.03 * budget, "budget {budget}: {:.2} ms at frame {}", x.1, from + f);
                }
            }
        }
        // no room at all: the least work, not none
        let v = run(60, 1.0, 1.5, |_| 0.5);
        assert!((v[59].0 - LEAST_ROUND).abs() < 1e-3);
    }
}
