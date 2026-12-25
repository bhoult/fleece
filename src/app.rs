//! The live show: a window (or the offscreen driver for tests and video),
//! the frame loop that keeps the GPU's iteration budget filling the frame,
//! the HUD and the keys.

use crate::gpu::{self, Gpu};
use crate::hud::{self, Icon, Item, Line};
use crate::render::{Renderer, Stats};
use crate::sample::Sample;
use crate::sdl::{self, Window};
use crate::show::{self, Look, Show};
use crate::{Opts, genome, png, tone_of};
use std::sync::atomic::Ordering::Relaxed;
use std::time::{Duration, Instant};

/// Time samples per frame (motion blur) and the shutter in Electric Sheep frames.
const BLUR_SAMPLES: usize = 64;
const SHUTTER_FRAMES: f64 = 1.0;
/// Animation speeds (Left / Right).
const SPEEDS: [f64; 9] = [0.0625, 0.125, 0.25, 0.5, 1.0, 1.5, 2.0, 3.0, 4.0];

/// fleece's own additions to the show (v2). `CLASSIC` is Electric Sheep's
/// show as it was; `V2` the recommended set.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Fx {
    /// glow: 0 off, 1 subtle, 2 soft, 3 strong
    pub glow: u8,
    /// frames blended over time: 0 off, 1 short (a smoother picture), 2 long (trails)
    pub trails: u8,
    /// auto-exposure
    pub levels: bool,
    /// camera drift, palette drift, motion for every sheep
    pub drift: bool,
    pub hue: bool,
    pub wobble: bool,
    /// the picture carried on, out of focus, beside it in a window of another shape
    pub backdrop: bool,
    /// 3D camera: 0 flat, 1 tilted, 2 tilted with depth of field
    pub tilt: u8,
    /// how strongly the music drives the show: 0 off, 1 low, 2 medium, 3 high
    pub audio: u8,
}

impl Fx {
    pub const CLASSIC: Fx = Fx { glow: 0, trails: 0, levels: false, drift: false, hue: false, wobble: false, backdrop: false, tilt: 0, audio: 0 };
    /// Electric Sheep's show, whatever is beside the picture.
    pub fn classic(&self) -> bool {
        Fx { backdrop: false, ..*self } == Fx::CLASSIC
    }
    pub const V2: Fx = Fx { glow: 2, trails: 1, levels: true, drift: true, hue: false, wobble: true, backdrop: true, tilt: 0, audio: 0 };
}

/// Z: steps through cheaper settings until the show keeps up with the
/// display's rate, measuring each for OPT_SETTLE seconds and keeping it only
/// if it helped.
struct Optimize {
    /// the step being measured (None: things as they were)
    step: Option<usize>,
    /// the settings before it, and the frame rate they gave
    before: Settings,
    fps_before: f64,
    frame0: u64,
    t0: Instant,
    kept: Vec<&'static str>,
}

/// What the optimizer changes.
#[derive(Clone, Copy)]
struct Settings {
    budget: f32,
    supersample: u32,
    use_cpu: bool,
    fixed: Option<(u32, u32)>,
    auto_size: bool,
    lines: u32,
    scale: f32,
    rw: u32,
    rh: u32,
}

const OPT_SETTLE: f64 = 1.5;
/// The optimizer's steps, the least visible first: fewer samples per frame
/// (trails hide the extra noise), no supersampling, fewer still, a smaller
/// picture (1080 lines, or Electric Sheep's frame), the GPU alone (when waiting on the CPU costs more than its share).
const OPT_STEPS: [&str; 6] = ["70% iterations", "supersampling 1x", "55% iterations", "a smaller picture", "CPU off", "40% iterations"];

/// The load settings: the share of a display frame the GPU's iterations get.
const LOADS: [(&str, f32); 3] = [("full", 0.85), ("half", 0.42), ("light", 0.16)];

/// The interface's cards on the GPU: what plays, how it runs, the controls,
/// what the control under the mouse does, a note, the recording.
const TITLE: usize = 0;
const STATS: usize = 1;
const CONTROLS: usize = 2;
const TIP: usize = 3;
const NOTE: usize = 4;
const REC: usize = 5;
/// the genres to pick from, and the sheep shown lately
const PICK: usize = 6;
const STRIP: usize = 7;
const CARDS: usize = 8;
/// Seconds the interface stays after the mouse last moved, the title card
/// after a sheep comes up, a note, and the time cards take to fade.
const STAY: f32 = 3.5;
const TITLE_STAY: f32 = 7.0;
const NOTE_STAY: f32 = 2.2;
const FADE: f32 = 0.25;

/// How strongly the music moves the picture (A: off, low, medium, high): a
/// factor on every response to it.
const AUDIO_STRENGTH: [f64; 4] = [0.0, 0.5, 1.0, 1.8];
/// How long the audio analysis takes to see a beat (seconds): its parec's
/// 20 ms chunks and the onset showing in its 2048-sample window. With a frame
/// of rendering, the picture of a recording ran 1-3 frames behind its sound.
const ANALYSIS_LAG: f64 = 0.04;
/// Frame blending's time constants (animation seconds) for short and long trails.
const TRAILS: [f64; 3] = [0.0, 0.06, 0.35];
/// Glow (subtle, soft, strong): its strength, and the most light it adds,
/// so a bright region keeps its detail instead of going white.
const GLOW: [(f32, f32); 4] = [(0.0, 0.0), (0.6, 0.3), (1.2, 0.6), (2.4, 1.2)];
/// Auto-exposure aims the 90th percentile of the lit pixels' luma at the
/// real sheep's median (80 genebank sheep: 0.56, quartiles 0.43 and 0.70),
/// leaves alone sheep within 15 % of it, and pulls down those saturating
/// more than a tenth of their lit pixels (the top quarter).
const LEVEL_TARGET: f64 = 0.56;
const LEVEL_DEADBAND: f64 = 0.15;
const LEVEL_MAX_SATURATED: f64 = 0.10;
/// Supersampling choices (X cycles them; 0 is automatic: 2x while the
/// histogram stays small enough to sit in the GPU's cache, else 1x).
const SUPERSAMPLES: [u32; 4] = [0, 1, 2, 4];

pub struct App {
    // (dropped in this order: the workers write to the histograms of the
    // window's GL context until the renderer has joined them)
    pub r: Renderer,
    pub win: Window,
    pub show: Show,
    samples: Vec<Sample>,
    /// GPU rounds per frame (adapted to the frame time)
    dispatches: f32,
    max_dispatches: f32,
    /// the share of a display frame the GPU's iterations get (Z may lower it)
    budget: f32,
    /// Z: the optimizer at work, and what it last reported (and when)
    opt: Option<Optimize>,
    opt_note: Option<(String, Instant)>,
    /// the recorded instruments loading for the music (a note when they are in)
    samples_wait: bool,
    /// music asked for while they load (its id, and when): begun once they
    /// are in, so its first piece plays them
    music_pending: Option<(usize, Instant)>,
    speed: usize,
    paused: bool,
    blur: bool,
    /// the interface: shown at all (H), and whether it stays (Tab) or fades
    /// once the mouse rests
    hud: bool,
    pinned: bool,
    ui_until: Instant,
    title_until: Instant,
    /// how far each card has faded in, and when that was
    fades: [f32; CARDS],
    faded_at: Instant,
    /// what each card's bitmap was drawn from (drawn again when it changes)
    drawn: [String; CARDS],
    /// the boxes with buttons (the genres, the sheep, the controls: drawable
    /// pixels: left, top, width, height) and the buttons on each
    boxes: [([f64; 4], Vec<hud::Button>); 3],
    /// the genres are up for the music ('n') or its drummer ('j')
    pick: Option<char>,
    /// pictures of the sheep shown lately, by id, and the one asked for
    /// (until the show can go there)
    thumbs: Vec<(u32, hud::Thumb)>,
    go_to: Option<u32>,
    /// the strip of them is up
    strip_up: bool,
    /// how much of the machine the show takes: full, half, light
    load: u8,
    /// the CPU was on before the light load took it off
    cpu_before: bool,
    /// the music's volume, and what muting put away
    volume: f32,
    muted: Option<f32>,
    /// minimised: nothing to draw
    away: bool,
    /// a passing note, and until when
    note: Option<(String, Instant)>,
    hud_at: Instant,
    /// the HUD wants redrawing now (a key, the mouse over another button)
    hud_dirty: bool,
    /// the mouse (drawable pixels), the button
    /// under the mouse, and until when the pointer shows in fullscreen
    /// after the mouse moved
    mouse: Option<(f64, f64)>,
    hover: Option<char>,
    pointer_until: Option<Instant>,
    cursor: bool,
    /// the display's frame time, seconds
    period: f64,
    /// per-second rates for the HUD
    rate_gpu: f64,
    rate_cpu: f64,
    fps: f64,
    quality: f64,
    scale: f32,
    /// a fixed render size (Electric Sheep's), scaled to the window
    fixed: Option<(u32, u32)>,
    /// `fixed` follows the window (`auto_size`), and is to be looked at again
    /// (it stays as it is while a recording runs)
    auto_size: bool,
    refit: bool,
    /// a picture so many lines tall in the window's shape (1, 2, 4; 0: `scale`)
    lines: u32,
    /// --fresh: nothing saved but the flock (last time's kept beside it)
    fresh: bool,
    put_aside: bool,
    /// what the look was when the picture was last drawn, and whether a paused
    /// picture starts over with the next frame (its look changed)
    drawn_look: [u8; 7],
    start_over: bool,
    /// samples per pixel every frame (--quality), else as many as 30 fps allows
    target_q: Option<f32>,
    rw: u32,
    rh: u32,
    frame: u64,
    headless: bool,
    /// the sheep the window title names
    titled: u32,
    /// recording the show (R)
    rec: Option<crate::video::Recorder>,
    /// recordings ended whose files are being finished
    /// the window's size out of fullscreen, for next time
    window: (u32, u32),
    finishing: Vec<std::thread::JoinHandle<Result<String, String>>>,
    /// burn the credit into recorded frames (--credit off / K: metadata only)
    burn_credit: bool,
    /// seconds the burned-in credit shows at the start of a recording
    credit_secs: f64,
    /// milliseconds spent building the frame's samples (smoothed)
    pub build_ms: f64,
    /// v2's effects, and the set V brings back after classic
    pub fx: Fx,
    fx_saved: Fx,
    /// in classic (V), whatever is switched on in it
    in_classic: bool,
    look: Look,
    /// supersampling: 0 automatic, else buckets per pixel on each axis
    supersample: u32,
    /// auto-exposure: ln of the brightness multiplier, and whether it has
    /// yet to be set (the first measure sets it outright: no fade-in)
    exposure: f64,
    exposure_unset: bool,
    /// the music's own exposure (natural log, like `exposure`), this frame and
    /// the last (whose picture the next brightness counts come from)
    audio_ev: [f64; 2],
    /// a fixed delay for a recording's sound (--sound-delay), else measured
    sound_delay: Option<f64>,
    /// when the optimizer starts by itself (the window, once warmed up)
    auto_optimize: Option<Instant>,
    /// the music's lead on the camera drift and the hues (show::Look)
    drift_lead: f64,
    hue_lead: f64,
    /// what the speakers play (while audio is on), or a soundtrack's levels
    /// every hop (a video made to music) and the time in it
    audio: Option<crate::audio::Audio>,
    track: Option<(Vec<crate::audio::Levels>, f64)>,
    track_t: f64,
    /// music fleece makes and plays (N), its seed, and the secondary genre
    /// (J) drumming for the primary one
    music: Option<crate::music::Player>,
    music_seed: u64,
    music_with: Option<usize>,
}

impl App {
    pub fn new(o: &Opts, headless: bool) -> App {
        let win = Window::open("fleece", o.w, o.h, headless, o.fullscreen).unwrap_or_else(|e| {
            eprintln!("fleece: {e}");
            std::process::exit(1)
        });
        if o.fit_screen && !headless && !o.fullscreen {
            win.shrink_to_screen();
        }
        let g = crate::gl::Gl::load(Window::proc_address).unwrap_or_else(|e| {
            eprintln!("fleece: {e}");
            std::process::exit(1)
        });
        let (dw, dh) = if headless { (o.w, o.h) } else { win.drawable_size() };
        let auto = o.auto_size && !headless;
        let fixed = if auto && !o.classic && !o.fx.classic() && (o.load_level as usize) < LOADS.len() - 1 { Some(auto_size(dw, dh)) } else { o.render };
        let (rw, rh) = fixed.unwrap_or_else(|| render_size(dw, dh, o.scale));
        let mut gpu = Gpu::new(g, rw, rh).unwrap_or_else(|e| {
            eprintln!("fleece: shader: {e}");
            std::process::exit(1)
        });
        let supersample = o.supersample.unwrap_or(0);
        fit_histogram(&mut gpu, rw, rh, supersample);
        let vsync = !headless && win.set_vsync(true);
        let period = if headless { 1.0 / o.fps } else { 1.0 / win.refresh_hz().unwrap_or(60.0) };
        let mut r = Renderer::new(gpu, o.workers);
        r.use_gpu = o.gpu;
        let t0 = Instant::now();
        // the window keeps its flock between runs; tests and videos don't touch it
        let saved = if headless || o.fresh {
            Vec::new()
        } else {
            crate::flam3::load(&crate::flock_path()).map(|x| crate::flam3::parse(&x).0).unwrap_or_default()
        };
        if !saved.is_empty() {
            eprintln!("fleece: {} sheep in the flock from {}", saved.len(), crate::flock_path());
        }
        let genebank = crate::load_genebank();
        if !genebank.0.is_empty() {
            eprintln!("fleece: {} real sheep in the genebank ({})", genebank.0.len(), crate::genebank_source());
        }
        genome::FIRST_ONLY.store(o.fx.classic(), Relaxed);
        let show = Show::new(o.seed, saved, crate::load_files(&o.load), genebank);
        {
            let mut f = show.flock.lock().unwrap();
            f.use_taste = o.taste;
            f.new_variations = !o.fx.classic();
            // the window's taste carries on from last time; tests start from the prior
            if !headless && !o.fresh {
                f.taste = crate::taste::Taste::load(&crate::taste_path());
            }
        }
        // stderr: stdout carries the frames in --video
        eprintln!(
            "fleece: {} driver, {}x{} render ({:.0} Hz{}), {} MB video memory free, {} CPU workers, first sheep in {:.2} s: {}",
            win.driver(),
            rw,
            rh,
            1.0 / period,
            if vsync { ", vsync" } else { "" },
            r.gpu.free_vram_mb().map_or("?".into(), |m| m.to_string()),
            r.workers(),
            t0.elapsed().as_secs_f64(),
            show.cur.genome.name
        );
        App {
            win,
            r,
            show,
            samples: Vec::new(),
            dispatches: 2.0,
            max_dispatches: 256.0,
            budget: LOADS[0].1,
            opt: None,
            opt_note: None,
            samples_wait: false,
            music_pending: None,
            speed: 4,
            paused: false,
            blur: true,
            hud: o.hud,
            // a run without a window shows everything all the time
            pinned: headless || o.stay,
            ui_until: Instant::now() + Duration::from_secs(6),
            title_until: Instant::now(),
            fades: [0.0; CARDS],
            faded_at: Instant::now(),
            drawn: Default::default(),
            boxes: Default::default(),
            pick: None,
            thumbs: Vec::new(),
            go_to: None,
            strip_up: false,
            load: 0,
            cpu_before: false,
            volume: o.volume,
            muted: None,
            away: false,
            note: None,
            hud_at: Instant::now(),
            hud_dirty: true,
            mouse: None,
            hover: None,
            pointer_until: None,
            cursor: !o.fullscreen,
            period,
            rate_gpu: 0.0,
            rate_cpu: 0.0,
            fps: 0.0,
            quality: 0.0,
            scale: o.scale,
            fixed,
            auto_size: auto,
            refit: false,
            lines: 0,
            fresh: o.fresh,
            put_aside: false,
            drawn_look: [0; 7],
            start_over: false,
            target_q: o.live_quality,
            rw,
            rh,
            frame: 0,
            headless,
            titled: 0,
            rec: None,
            window: (o.w, o.h),
            finishing: Vec::new(),
            burn_credit: o.credit,
            credit_secs: o.credit_secs,
            build_ms: 0.0,
            fx: o.fx,
            fx_saved: if o.fx_v2.classic() { Fx::V2 } else { o.fx_v2 },
            in_classic: o.classic,
            look: Look::default(),
            supersample,
            exposure: 0.0,
            exposure_unset: true,
            audio_ev: [0.0; 2],
            sound_delay: o.sound_delay,
            auto_optimize: None,
            drift_lead: 0.0,
            hue_lead: 0.0,
            audio: None,
            track: None,
            track_t: 0.0,
            music: None,
            music_seed: o.seed as u64,
            music_with: None,
        }
    }

    /// One frame: advance the show by `dt` real seconds, start the GPU and the
    /// CPU on it, finish (tone-map) the previous one. Fixed `dispatches`
    /// overrides the adaptive budget (video).
    pub fn frame(&mut self, dt: f64, fixed: Option<u32>) -> Option<Stats> {
        let heard = self.audio_levels();
        // (a paused picture holds still while it refines)
        let audio = if self.paused { self.look.audio } else { heard };
        // a recording takes the sound from when audio or music is on (music
        // whose instruments are still loading: from when it begins, or the
        // recording would settle on what the speakers play)
        let sound = (self.fx.audio > 0 || self.music.is_some()) && self.music_pending.is_none() && self.track.is_none();
        self.record_sound(sound);
        let k = AUDIO_STRENGTH[self.fx.audio as usize % 4];
        let [loud, _, _, _, high, beat] = audio.map(|v| v as f64 * k);
        // loud music turns the sheep faster
        let dt_show = if self.paused { 0.0 } else { dt * SPEEDS[self.speed] * (1.0 + 0.6 * loud) };
        if !self.paused {
            self.show.advance(dt_show);
        }
        if self.go_to.is_some_and(|i| self.show.go_to(i)) {
            self.go_to = None;
        }
        // the music runs the drift ahead when loud, and turns the hues with
        // its highs and a step on each beat (~0.03 of a turn)
        self.drift_lead += dt_show * 3.0 * loud;
        self.hue_lead += dt_show * (6.0 * high + 58.0 * beat);
        self.look = Look {
            drift: self.fx.drift,
            hue: self.fx.hue,
            wobble: self.fx.wobble,
            tilt: self.fx.tilt,
            audio,
            react: k as f32,
            drift_lead: self.drift_lead,
            hue_lead: self.hue_lead,
        };
        let tau = TRAILS[self.fx.trails as usize % 3];
        self.r.decay = if tau > 0.0 { (-dt_show / tau).exp() as f32 } else { 0.0 };
        let (mut glow, mut cap) = GLOW[self.fx.glow as usize % 4];
        if glow > 0.0 {
            // the glow swells with the music and flares on the beats
            glow *= (1.0 + 0.6 * loud - 0.3 * k + 0.8 * beat) as f32;
            cap *= (1.0 + 0.6 * beat) as f32;
        }
        (self.r.gpu.glow, self.r.gpu.glow_cap) = (glow, cap);
        // paused, the picture gathers all it is given: with another look it
        // starts over, once the frame of the old one under way is in
        let keep = self.paused && !self.start_over;
        if std::mem::take(&mut self.start_over) {
            self.r.decay = 0.0;
        }
        let f = &self.fx;
        let look = [f.tilt, f.audio, f.drift as u8, f.hue as u8, f.wobble as u8, self.blur as u8, self.in_classic as u8];
        self.start_over = self.paused && look != self.drawn_look;
        self.drawn_look = look;
        let n = if self.blur { BLUR_SAMPLES } else { 1 };
        let shutter = SHUTTER_FRAMES / show::ES_FPS;
        let t_build = Instant::now();
        let (bw, bh) = (self.r.gpu.bw, self.r.gpu.bh);
        let mid = self.show.samples(n, shutter, bw, bh, &self.look, &mut self.samples);
        self.build_ms += (t_build.elapsed().as_secs_f64() * 1000.0 - self.build_ms) * 0.1;
        self.r.gpu.dither = !self.fx.classic();
        genome::FIRST_ONLY.store(self.fx.classic(), Relaxed);
        let mut tone = tone_of(&mid);
        // the music's brightness, on top of auto-levels (which leaves it out
        // of what it steers): louder is brighter, each beat a flash; the
        // picture moves as exposure^(1 / gamma), hence the gamma
        let g = mid.gamma.max(1.0) as f64;
        let ev = g * (0.25 * (loud - 0.5 * k) + 0.25 * beat);
        self.audio_ev = [ev, self.audio_ev[0]];
        let levels = if self.fx.levels { self.exposure } else { 0.0 };
        tone.exposure = (levels + self.audio_ev[0]).exp() as f32;
        let ppu = mid.scale * bw as f32;
        // a shader with just this frame's variations (once compiled), and
        // the ones coming up compiling in the background
        let ids = crate::sample::variation_ids(&self.samples);
        self.r.gpu.use_variations(&ids, fixed.is_some());
        if self.frame.is_multiple_of(15) {
            for mut set in self.show.upcoming() {
                // the look's 3D camera tilts every sheep
                if self.fx.tilt > 0 {
                    set.push(crate::sample::THREE_D);
                }
                self.r.gpu.prepare(&set);
            }
        }
        let per_round = gpu::WALKERS as f32 * gpu::ITERS as f32;
        let d = fixed
            .map(|d| d as f32)
            .or(self.target_q.map(|q| ((q * self.rw as f32 * self.rh as f32) / per_round).ceil().clamp(1.0, 4096.0)))
            .unwrap_or(self.dispatches);
        self.r.in_parts = !self.fx.classic() && !self.paused && (fixed.is_some() || self.target_q.is_some());
        let st = self.r.step(&self.samples, tone, ppu * ppu, d, keep, false);
        if fixed.is_none() && self.target_q.is_none() {
            self.adapt();
        }
        self.levels(dt, mid.gamma);
        self.frame += 1;
        // the window optimizes itself once the first sheep's own shader runs
        // (or 5 s later at the latest)
        let now = Instant::now();
        if self.auto_optimize.is_some_and(|t| now >= t && (self.r.gpu.specialised() || now >= t + std::time::Duration::from_secs(5))) {
            self.auto_optimize = None;
            if self.opt.is_none() {
                self.optimize();
            }
        }
        self.optimize_tick();
        // the window changed during a recording: the picture's size follows now
        if self.refit && self.rec.is_none() {
            self.fit();
        }
        // (moved to another display, perhaps)
        if !self.headless && self.frame.is_multiple_of(64) {
            self.see_display();
        }
        // music waiting for the recorded instruments: begun once they are in,
        // or after 3 s with the synthesiser (and they from the next piece)
        if let Some((g, t0)) = self.music_pending
            && (crate::samples::settled() || t0.elapsed() > std::time::Duration::from_secs(3))
        {
            self.music_pending = None;
            self.samples_wait = !crate::samples::settled();
            self.begin_music(g);
        }
        // the recorded instruments in: a note (pieces from the next one play them)
        if self.samples_wait && crate::samples::settled() {
            self.samples_wait = false;
            if crate::samples::ready() {
                self.opt_note = Some(("Recorded instruments loaded, from the next piece on".into(), Instant::now()));
            }
        }
        if let Some(s) = st {
            let k = 0.1;
            let secs = s.secs.max(1e-4);
            self.rate_gpu += (s.gpu_iters as f64 / secs - self.rate_gpu) * k;
            self.rate_cpu += (s.cpu_iters as f64 / secs - self.rate_cpu) * k;
            self.fps += (1.0 / secs - self.fps) * k;
            self.quality = self.r.total_iters() / (self.rw as f64 * self.rh as f64);
        }
        st
    }

    /// Auto-exposure: moves the brightness so the lit pixels' 90th
    /// percentile comes near LEVEL_TARGET, without saturating more than
    /// LEVEL_MAX_SATURATED of them, settling over a second or two.
    fn levels(&mut self, dt: f64, gamma: f32) {
        let Some(st) = self.r.gpu.frame_stats.take() else { return };
        if !self.fx.levels {
            self.exposure = 0.0;
            return;
        }
        // a nearly black frame (an edge through darkness) says little
        if st.lit < st.pixels / 500 {
            return;
        }
        let p90 = st.quantile(0.9).max(0.02) as f64;
        let sat = st.saturated as f64 / st.lit as f64;
        // brightness b moves the picture about as b^(1 / gamma): the sheep's
        // own level, without the exposure, and the exposure that would take
        // it to the target (none inside the dead band)
        let g = gamma.max(1.0) as f64;
        let own = p90 * (-(self.exposure + self.audio_ev[1]) / g).exp();
        let e = (LEVEL_TARGET / own).ln();
        let mut want = g * e.signum() * (e.abs() - LEVEL_DEADBAND).max(0.0);
        if sat > LEVEL_MAX_SATURATED {
            want = want.min(self.exposure - g * 0.5 * (sat / LEVEL_MAX_SATURATED).ln());
        }
        let step = if self.exposure_unset { want - self.exposure } else { ((want - self.exposure) * dt * 2.0).clamp(-0.3, 0.3) };
        self.exposure_unset = false;
        self.exposure = (self.exposure + step).clamp(-(8f64.ln()), 16f64.ln());
    }

    /// The music's levels for the look (zeros unless audio is on): the
    /// soundtrack's at this point of the video, else what the speakers play
    /// (parec runs only while audio is on).
    fn audio_levels(&mut self) -> [f32; 6] {
        if self.fx.audio == 0 {
            self.audio = None;
            return [0.0; 6];
        }
        let l = match &self.track {
            Some((tl, hop)) => tl.get((self.track_t / hop) as usize).copied().unwrap_or_default(),
            None => {
                if self.audio.is_none() {
                    match crate::audio::Audio::start() {
                        Ok(a) => self.audio = Some(a),
                        Err(e) => {
                            eprintln!("fleece: no audio: {e}");
                            self.fx.audio = 0;
                            return [0.0; 6];
                        }
                    }
                }
                self.audio.as_ref().unwrap().levels()
            }
        };
        [l.rms, l.bands[0], l.bands[1], l.bands[2], l.bands[3], l.beat]
    }

    /// Keeps the GPU's work on a frame at `budget` of the display's frame
    /// time: the iterations get what the frame's other passes leave (half a
    /// round at the least).
    fn adapt(&mut self) {
        let Some(per) = self.r.gpu.round_ms.median().filter(|&ms| ms > 0.0) else { return };
        let rest = self.r.gpu.rest_ms.median().unwrap_or(1.5);
        self.dispatches = gpu::next_rounds(self.dispatches, per, rest, (self.period * 1000.0) as f32 * self.budget, self.max_dispatches);
    }

    pub fn present(&mut self) {
        // right after a resize nothing is finished yet: the screen keeps the last picture
        if !self.r.gpu.has_frame {
            return;
        }
        let (dw, dh) = self.screen();
        if !self.headless && self.show.cur.id != self.titled {
            self.titled = self.show.cur.id;
            self.title_until = Instant::now() + Duration::from_secs_f32(TITLE_STAY);
            self.win.set_title(&format!("fleece: sheep {} ({})", self.show.cur.id, self.show.cur.genome.name));
        }
        self.take_thumb();
        let cards = self.interface(dw, dh);
        // full screen hides the mouse pointer until the mouse moves
        let cursor = !self.win.is_fullscreen() || self.pointer_until.is_some_and(|t| Instant::now() < t);
        if !self.headless && cursor != self.cursor {
            self.win.show_cursor(cursor);
            self.cursor = cursor;
        }
        self.record_frame();
        // the picture's shape kept, as Electric Sheep's player shows its 800x592
        // videos: black bars beside it, or v2's backdrop
        let (ar, aw) = (self.rw as f32 / self.rh as f32, dw as f32 / dh as f32);
        let (w, h) = if ar > aw { (2.0, 2.0 * aw / ar) } else { (2.0 * ar / aw, 2.0) };
        self.r.gpu.present(dw, dh, [-w / 2.0, -h / 2.0, w, h], self.fx.backdrop, &cards);
        if !self.headless {
            self.win.swap();
        }
    }

    /// One line about the sheep, for a headless run's log.
    fn status_line(&self) -> String {
        let st = self.show.status();
        format!("sheep {}  {}  {}", st.id, st.name, self.phase(&st).join("  "))
    }

    /// Where the show is, how the sheep is rated, and how much it looks like
    /// a real one.
    fn phase(&self, st: &show::Status) -> Vec<String> {
        let mut v = vec![match st.edge {
            Some(e) => format!("morphing in, {:.0}%", e * 100.0),
            None => format!("loop {} of {}", st.loop_no.min(show::LOOPS), show::LOOPS),
        }];
        if st.rating != 0 {
            v.push(format!("rated {:+}", st.rating));
        }
        if let Some(t) = st.taste {
            v.push(format!("taste {:.0}%", t * 100.0));
        }
        if self.show.mutating() {
            v.push("breeding a mutation".into());
        }
        v
    }

    /// A note over the picture for `secs` seconds.
    fn tell(&mut self, text: String, secs: f32) {
        self.note = Some((text, Instant::now() + Duration::from_secs_f32(secs)));
    }

    /// Says what key `c` just did, while the controls that would show it are away.
    fn say(&mut self, c: char) {
        let c = if c == '=' { '+' } else { c };
        let text = match c {
            'h' if self.hud => "Controls: shown".to_string(),
            'h' => "Controls hidden: H brings them back".into(),
            '\t' if self.pinned => "Controls: stay".into(),
            '\t' => "Controls: fade when the mouse rests".into(),
            _ if !self.hud || self.fades[CONTROLS] > 0.5 => return,
            '^' => "Liked".into(),
            '_' => "Disliked".into(),
            'm' => "Breeding a mutation".into(),
            '[' | ']' => format!("Volume: {:.0}%", self.volume * 100.0),
            '-' | '+' => format!("Speed: {}x", SPEEDS[self.speed]),
            'p' => (if self.paused { "Paused: the picture refines" } else { "Playing" }).into(),
            // these say so themselves, or show
            's' | 'r' | 'f' | 'z' | '<' | '>' | ' ' | 'y' => return,
            c => {
                let rows = self.control_rows();
                let Some(it) = rows.iter().flat_map(|r| &r.1).find(|it| it.action == c) else { return };
                if it.value.is_empty() { format!("{}: {}", it.label, if it.on { "on" } else { "off" }) } else { it.say() }
            }
        };
        self.tell(text, NOTE_STAY);
    }

    /// The button at drawable pixel `p`: the genres lie over the rest.
    fn button_at(&self, p: (f64, f64)) -> Option<char> {
        let up = [self.pick.is_some(), self.strip_up, true];
        self.boxes.iter().zip(up).filter(|b| b.1 && self.hud).find_map(|(b, _)| hud::hit(&b.1, p.0, p.1))
    }

    /// Whether the mouse is over the controls.
    fn over_controls(&self) -> bool {
        let Some((mx, my)) = self.mouse else { return false };
        let up = [self.pick.is_some(), self.strip_up, true];
        self.boxes.iter().zip(up).any(|(([x, y, w, h], _), up)| up && mx >= *x && mx < x + w && my >= *y && my < y + h)
    }

    /// Draws again those of the interface's cards that changed, and says which
    /// to lay over the picture and how far each has faded in.
    fn interface(&mut self, dw: u32, dh: u32) -> Vec<(usize, f32)> {
        let now = Instant::now();
        let step = if self.headless { 1.0 } else { (now - self.faded_at).as_secs_f32() / FADE };
        self.faded_at = now;
        let up = self.hud && (self.pinned || self.paused || now < self.ui_until || self.over_controls());
        let mut want = [false; CARDS];
        want[TITLE] = up || (self.hud && now < self.title_until);
        want[STATS] = up;
        want[CONTROLS] = up;
        want[TIP] = up && self.pick.is_none() && self.hover.is_some_and(|c| !about(c).is_empty());
        if !up {
            self.pick = None;
        }
        want[PICK] = self.pick.is_some();
        // the sheep, where there is room for them and more than one
        // (and not over the genres)
        want[STRIP] = up && self.pick.is_none() && self.show.place().1 > 1 && dw as f32 >= 1000.0 * (dh as f32 / 1080.0).max(0.9) && dh >= 600;
        self.strip_up = want[STRIP];
        // whatever was said last, else (unless hidden) the optimizer's progress or result
        let told = self
            .note
            .as_ref()
            .filter(|n| now < n.1)
            .map(|n| n.0.clone())
            .or(self.opt.as_ref().filter(|_| self.hud).map(|o| {
                let fps = (self.frame - o.frame0) as f64 / o.t0.elapsed().as_secs_f64().max(0.1);
                let what = o.step.map_or("measuring".to_string(), |i| format!("trying {}", OPT_STEPS[i]));
                format!("Optimizing for {:.0} fps: {what}, {fps:.0} fps", 1.0 / self.period)
            }))
            .or(self.opt_note.as_ref().filter(|n| self.hud && n.1.elapsed().as_secs() < 6).map(|n| n.0.clone()));
        want[NOTE] = told.is_some();
        want[REC] = self.rec.is_some();
        for (f, w) in self.fades.iter_mut().zip(want) {
            *f = (*f + if w { step } else { -step }).clamp(0.0, 1.0);
        }
        // numbers move four times a second, a press or the mouse shows at once
        let fresh = self.hud_dirty || self.hud_at.elapsed().as_secs_f64() > 0.25;
        if fresh {
            self.hud_at = now;
            self.hud_dirty = false;
        }
        let (w, h) = (dw as f32, dh as f32);
        let u = (h / 1080.0).min(w / 1400.0).max(0.9);
        let m = (18.0 * u).round();
        let narrow = w < 1000.0 * u;
        let size = format!("{dw} {dh} ");
        if fresh && want[TITLE] {
            let st = self.show.status();
            let mut lines = vec![Line::new(19.0, true, &st.name, hud::BRIGHT)];
            // the credit whole, on two lines where it is narrow
            let parts = credit_parts(&st.name, &st.nick, st.nc);
            let parts = if narrow { parts } else { vec![parts.join("  \u{b7}  ")] };
            let room = if narrow { w - 2.0 * m } else { 0.62 * w };
            for p in parts {
                lines.extend(hud::wrap(&p, 12.5, u, room).into_iter().map(|l| Line::new(12.5, false, l, hud::SOFT)));
            }
            lines.push(Line::new(12.5, false, self.phase(&st).join("  \u{b7}  "), hud::FAINT));
            self.lay(TITLE, &size, &lines, u, if narrow { w - 2.0 * m } else { 0.62 * w }, None, |_| (m, m));
        }
        // no room beside the title: the first line alone, under it
        if fresh && want[STATS] && narrow {
            let line = self.stats_lines().swap_remove(0);
            self.lay(STATS, &size, &[line], u, w - 2.0 * m, None, |_| (m, m + 108.0 * u));
        } else if fresh && want[STATS] {
            let lines = self.stats_lines();
            self.lay(STATS, &size, &lines, u, 0.34 * w, None, |c| (w - m - c.0, m));
        }
        if fresh && want[CONTROLS] {
            let rows = self.control_rows();
            let mut key = format!("{size}{:?}", self.hover);
            for it in rows.iter().flat_map(|r| &r.1) {
                key += &format!("|{}{}{}{:?}", it.action, it.say(), it.on, it.icon);
            }
            if key != self.drawn[CONTROLS] {
                let card = hud::controls(&rows, u, w - 2.0 * m, self.hover);
                let (x, y) = (((w - card.w as f32) / 2.0).round() as i32, (h - m) as i32 - card.h as i32);
                self.set_box(2, CONTROLS, card, x, y);
                self.drawn[CONTROLS] = key;
            }
        }
        if fresh && want[PICK] {
            self.lay_genres(&size, u, w - 2.0 * m, m);
        }
        if fresh && want[STRIP] {
            self.lay_strip(&size, u, w, m);
        }
        // the tip over its button, a note above the controls (or where they were)
        let top = if self.pick.is_some() { self.boxes[0].0[1] } else { self.boxes[2].0[1] };
        let above = if up { top as f32 } else { h } - m * 0.6;
        if let (true, Some(b)) = (want[TIP], self.hover.and_then(|c| self.boxes.iter().flat_map(|b| &b.1).find(|b| b.action == c)).copied()) {
            let line = Line::new(12.5, true, format!("{}  ", hud::key_name(b.action)), hud::BRIGHT).and(about(b.action), hud::SOFT);
            let mid = (b.x0 + b.x1) as f32 / 2.0;
            self.lay(TIP, &format!("{size}{mid}"), &[line], u, w - 2.0 * m, None, |c| {
                ((mid - c.0 / 2.0).clamp(m, (w - m - c.0).max(m)), above - c.1)
            });
        }
        if let Some(text) = told {
            let lift = if self.fades[TIP] > 0.0 { 44.0 * u } else { 0.0 };
            let line = Line::new(15.0, false, text, hud::BRIGHT);
            self.lay(NOTE, &format!("{size}{above}{lift}"), &[line], u, w - 2.0 * m, None, |c| ((w - c.0) / 2.0, above - lift - c.1));
        }
        if let Some(r) = &self.rec {
            let s = r.seconds() as u64;
            let line = Line::new(14.0, true, format!("{}:{:02}", s / 60, s % 60), hud::BRIGHT);
            let line = line.and(if r.wants_own() { if self.music.is_some() { "   with the music" } else { "   the music is off" } } else if r.has_sound() { "   with sound" } else if self.music_pending.is_some() { "   the music is loading" } else { "   no sound" }, hud::SOFT);
            let line = line.and(if self.burn_credit { "   R stops" } else { "   credit in metadata only   R stops" }, hud::FAINT);
            // between the other two cards where it fits, else below them
            let y = if w >= 1500.0 * u { m } else if narrow { m + 152.0 * u } else { m + 92.0 * u };
            self.lay(REC, &format!("{size}{y}"), &[line], u, w - 2.0 * m, Some(Icon::Record), |c| ((w - c.0) / 2.0, y));
        }
        (0..CARDS).filter(|&i| self.fades[i] > 0.0).map(|i| (i, self.fades[i] * self.fades[i] * (3.0 - 2.0 * self.fades[i]))).collect()
    }

    /// Puts a card with buttons at (`x`, `y`), as box `b`.
    fn set_box(&mut self, b: usize, i: usize, mut card: hud::Card, x: i32, y: i32) {
        self.r.gpu.set_card(i, x, y, card.w, card.h, &card.px);
        for k in &mut card.buttons {
            (k.x0, k.x1, k.y0, k.y1) = (k.x0 + x, k.x1 + x, k.y0 + y, k.y1 + y);
        }
        self.boxes[b] = ([x as f64, y as f64, card.w as f64, card.h as f64], card.buttons);
    }

    /// The genres, over the controls.
    fn lay_genres(&mut self, size: &str, u: f32, max_w: f32, m: f32) {
        use crate::music::{GENRES, parts};
        let drummer = self.pick == Some('j');
        let primary = self.music_id().map(|id| parts(id).0);
        let (name, base, none, at) = if drummer { ("DRUMMER", hud::DRUMMER, "its own", self.music_with) } else { ("MUSIC", hud::GENRE, "off", primary) };
        let key = format!("{size}{drummer}{at:?}{primary:?}{:?}", self.hover);
        if key == self.drawn[PICK] {
            return;
        }
        let mut items = vec![Item::new(none, hud::button_code(base, 0), at.is_none())];
        // a genre does not drum for itself
        items.extend(GENRES.iter().enumerate().filter(|g| !drummer || Some(g.0) != primary).map(|(i, g)| Item::new(g.to_lowercase(), hud::button_code(base, i + 1), at == Some(i))));
        let card = hud::controls(&[(name, items)], u, max_w.min(980.0 * u), self.hover);
        let [dx, dy, dw, _] = self.boxes[2].0;
        let x = (dx + (dw - card.w as f64) / 2.0).round() as i32;
        let y = (dy - 0.5 * m as f64 - card.h as f64).round() as i32;
        self.set_box(0, PICK, card, x, y);
        self.drawn[PICK] = key;
    }

    /// The sheep shown lately, down the right side.
    fn lay_strip(&mut self, size: &str, u: f32, w: f32, m: f32) {
        let top = m + 114.0 * u;
        let room = self.boxes[2].0[1] as f32 - top - m;
        let (_, th, gap) = hud::STRIP;
        let n = (((room / u - gap) / (th + gap)) as usize).min(6);
        let here = self.show.place().0 - 1;
        let sheep = self.show.around(n);
        let key = format!("{size}{here}{:?}{:?}", self.hover, sheep.iter().map(|s| (s.1, self.thumbs.iter().any(|t| t.0 == s.1))).collect::<Vec<_>>());
        if key == self.drawn[STRIP] {
            return;
        }
        let items: Vec<_> = sheep
            .iter()
            .map(|s| (self.thumbs.iter().find(|t| t.0 == s.1).map(|t| &t.1), hud::button_code(hud::SHEEP, s.0), s.0 == here))
            .collect();
        if items.is_empty() {
            // no room: nothing to see or press
            self.r.gpu.set_card(STRIP, 0, 0, 1, 1, &[0; 4]);
            self.boxes[1] = Default::default();
        } else {
            let card = hud::strip(&items, u, self.hover);
            let x = (w - m) as i32 - card.w as i32;
            self.set_box(1, STRIP, card, x, top as i32);
        }
        self.drawn[STRIP] = key;
    }

    /// A small picture of the sheep on screen, once it has come up, for the strip.
    fn take_thumb(&mut self) {
        let id = self.show.cur.id;
        if !self.hud || !self.show.settled() || !self.r.gpu.has_frame || self.thumbs.iter().any(|t| t.0 == id) {
            return;
        }
        let (w, h, rgb) = self.r.gpu.read_small(240);
        self.thumbs.push((id, hud::Thumb { w: w as usize, h: h as usize, rgb }));
        if self.thumbs.len() > 24 {
            self.thumbs.remove(0);
        }
        self.hud_dirty = true;
    }

    /// Draws card `i` of `lines` (unless it is as it was), placed by its size.
    #[allow(clippy::too_many_arguments)]
    fn lay(&mut self, i: usize, key: &str, lines: &[Line], u: f32, max_w: f32, icon: Option<Icon>, at: impl Fn((f32, f32)) -> (f32, f32)) {
        let mut key = key.to_string();
        for p in lines.iter().flat_map(|l| &l.parts) {
            key.push('|');
            key += &p.0;
        }
        if key == self.drawn[i] {
            return;
        }
        let c = hud::text_card(lines, u, max_w, icon);
        let (x, y) = at((c.w as f32, c.h as f32));
        self.r.gpu.set_card(i, x.round() as i32, y.round() as i32, c.w, c.h, &c.px);
        self.drawn[i] = key;
    }

    /// How the renderer is doing.
    fn stats_lines(&self) -> Vec<Line> {
        let st = self.show.status();
        let g = |v: f64| if v >= 1e9 { format!("{:.1} G/s", v / 1e9) } else { format!("{:.0} M/s", v / 1e6) };
        let place = self.show.place();
        let dot = "  \u{b7}  ";
        let mut lines = vec![
            Line::new(19.0, true, format!("{:.0} fps", self.fps), hud::BRIGHT)
                .and(format!("   {:.0} samples a pixel{}", self.quality, if self.target_q.is_some() { ", fixed" } else { "" }), hud::SOFT),
            Line::new(
                12.5,
                false,
                format!(
                    "{}x{}{dot}GPU {}{dot}CPU {}",
                    self.rw,
                    self.rh,
                    if self.r.use_gpu { g(self.rate_gpu) } else { "off".into() },
                    if self.r.use_cpu { format!("{}, {} threads", g(self.rate_cpu), self.r.workers()) } else { "off".into() },
                ),
                hud::SOFT,
            ),
            Line::new(
                12.5,
                false,
                format!(
                    "sheep {} of {}{dot}flock {}{dot}{} bred, {} rejected{dot}{} shader",
                    place.0,
                    place.1,
                    st.flock,
                    st.tested - st.rejected,
                    st.rejected,
                    if self.r.gpu.specialised() { "tuned" } else { "general" },
                ),
                hud::FAINT,
            ),
        ];
        // the song: its key, tempo and beat
        if let Some(now) = self.music.as_ref().map(|p| p.now()).filter(|s| !s.is_empty()) {
            let now = now.replace(" ionian", " major").replace(" aeolian", " minor");
            lines.push(Line::new(12.5, false, now, hud::SOFT));
        }
        lines
    }

    /// The controls, in rows: the show, how it looks, the sound, the
    /// renderer. Each is lit when its setting is on.
    fn control_rows(&self) -> Vec<(&'static str, Vec<Item>)> {
        use crate::music::GENRES;
        let f = &self.fx;
        let classic = self.in_classic || f.classic();
        let lines = |n: u32| self.fixed.is_none() && self.rh == n;
        let genre = |g: usize| GENRES[g].to_lowercase();
        let mut sound = vec![
            Item::new("Music", 'n', self.music_id().is_some()).value(self.music_id().map_or("off".into(), |id| genre(crate::music::parts(id).0))),
            Item::new("Drummer", 'j', self.music_with.is_some()).value(self.music_with.map_or("its own".into(), genre)),
        ];
        if self.music.is_some() {
            sound.push(Item::new("Next song", 'y', false));
            let v = if self.muted.is_some() { "muted".into() } else { format!("{:.0}%", self.volume * 100.0) };
            sound.push(Item::new("Volume", hud::VOLUME, self.muted.is_none()).value(v));
        }
        sound.push(Item::new("Follow the sound", 'a', f.audio > 0).value(["off", "low", "medium", "high"][f.audio as usize % 4]));
        let mut look = vec![
            Item::new("Style", 'v', !classic).value(if classic { "classic" } else { "v2" }),
            Item::new("Glow", 'o', f.glow > 0).value(["off", "subtle", "soft", "strong"][f.glow as usize % 4]),
            Item::new("Trails", 't', f.trails > 0).value(["off", "short", "long"][f.trails as usize % 3]),
            Item::new("Levels", 'l', f.levels),
            Item::new("Drift", 'd', f.drift),
            Item::new("Hue", 'u', f.hue),
            Item::new("Wobble", 'w', f.wobble),
            Item::new("3D", '3', f.tilt > 0).value(["off", "tilt", "tilt, focus"][f.tilt as usize % 3]),
            Item::new("Backdrop", 'i', f.backdrop),
        ];
        if f.levels {
            look[3].value = format!("{:+.1}", self.exposure / 2f64.ln()).replace("-0.0", "+0.0");
        }
        vec![
            (
                "SHOW",
                vec![
                    Item::new("", '<', false).icon(Icon::Previous),
                    Item::new(if self.paused { "Play" } else { "Pause" }, 'p', self.paused).icon(if self.paused { Icon::Play } else { Icon::Pause }),
                    Item::new("", '>', false).icon(Icon::Next),
                    Item::new("Like", '^', false),
                    Item::new("Dislike", '_', false),
                    Item::new("Mutate", 'm', self.show.mutating()),
                    Item::new("Slower", '-', false),
                    Item::new("Faster", '+', false).value(format!("{}x", SPEEDS[self.speed])),
                    Item::new("Record", 'r', self.rec.is_some()).icon(Icon::Record),
                    Item::new("Save", 's', false),
                    Item::new("Fullscreen", 'f', !self.headless && self.win.is_fullscreen()),
                    Item::new("Stay", '\t', self.pinned),
                    Item::new("Hide", 'h', false),
                    Item::new("Quit", 'q', false),
                ],
            ),
            ("LOOK", look),
            ("SOUND", sound),
            (
                "RENDER",
                vec![
                    Item::new("Auto size", '0', self.auto_size),
                    Item::new("800x592", 'e', !self.auto_size && self.fixed == Some(crate::ES_SIZE)),
                    Item::new("1080p", '1', lines(1080)),
                    Item::new("2K", '2', lines(1440)),
                    Item::new("4K", '4', lines(2160)),
                    Item::new("Supersample", 'x', self.r.gpu.os > 1).value(format!("{}x{}", self.r.gpu.os, if self.supersample == 0 { " auto" } else { "" })),
                    Item::new("Motion blur", 'b', self.blur),
                    Item::new("GPU", 'g', self.r.use_gpu),
                    Item::new("CPU", 'c', self.r.use_cpu && self.r.workers() > 0),
                    Item::new("Credit in recordings", 'k', self.burn_credit),
                    Item::new("Load", '5', self.load == 0).value(LOADS[self.load as usize].0),
                    Item::new("Optimize", 'z', self.opt.is_some()).value(format!("{:.0} fps", 1.0 / self.period)),
                ],
            ),
        ]
    }

    /// The window's mouse coordinates in drawable pixels.
    fn to_drawable(&self, (x, y): (i32, i32)) -> (f64, f64) {
        let ((dw, dh), (ww, wh)) = (self.win.drawable_size(), self.win.window_size());
        (x as f64 * dw as f64 / ww as f64, y as f64 * dh as f64 / wh as f64)
    }

    /// The mouse moved to drawable pixel `p`: the interface comes up (and the
    /// pointer, in fullscreen) for a while, and the button under it lights.
    fn mouse_moved(&mut self, p: (f64, f64)) {
        self.mouse = Some(p);
        let now = Instant::now();
        self.pointer_until = Some(now + Duration::from_secs(3));
        self.ui_until = self.ui_until.max(now + Duration::from_secs_f32(STAY));
        let over = self.button_at(p);
        if over != self.hover {
            self.hover = over;
            self.hud_dirty = true;
        }
    }

    /// A left click at drawable pixel `p` (`clicks` 2: a double click): a
    /// button does what its key does (none while the controls are away: the
    /// click only brings them back), a double click elsewhere toggles
    /// fullscreen. False to quit.
    pub fn click(&mut self, p: (f64, f64), clicks: u8) -> bool {
        self.mouse_moved(p);
        if self.hud && self.fades[CONTROLS] > 0.5 {
            if let Some(c) = self.button_at(p) {
                self.hud_dirty = true;
                match c {
                    // the genres to pick from, or away again
                    'n' | 'j' => self.pick = if self.pick == Some(c) { None } else { Some(c) },
                    c => return self.key(c),
                }
                return true;
            }
            // a click beside the genres puts them away
            if self.pick.is_some() {
                (self.pick, self.hud_dirty) = (None, true);
                return true;
            }
            // between two buttons
            if self.over_controls() {
                return true;
            }
        }
        if clicks == 2 {
            self.toggle_fullscreen();
        }
        true
    }

    /// The wheel over the music's buttons goes through the genres, up being
    /// back; false when the mouse is on neither.
    fn wheel_genre(&mut self, back: bool) -> bool {
        match self.hover.filter(|_| self.hud && self.fades[CONTROLS] > 0.5) {
            Some('n') => self.cycle_music(back),
            Some('j') => self.cycle_secondary(back),
            Some(hud::VOLUME) => _ = self.key(if back { ']' } else { '[' }),
            _ => return false,
        }
        self.hud_dirty = true;
        true
    }

    /// Where the button for key `c` is (drawable pixels), for testing clicks.
    pub fn button_centre(&self, c: char) -> Option<(f64, f64)> {
        let b = self.boxes.iter().flat_map(|b| &b.1).find(|b| b.action == c)?;
        Some(((b.x0 + b.x1) as f64 / 2.0, (b.y0 + b.y1) as f64 / 2.0))
    }

    /// Handles the window's events; false to quit.
    pub fn events(&mut self) -> bool {
        while let Some(ev) = self.win.poll() {
            match ev.kind {
                sdl::SDL_QUIT => return false,
                sdl::SDL_WINDOWEVENT if ev.window_event() == sdl::SDL_WINDOWEVENT_SIZE_CHANGED => self.fit(),
                sdl::SDL_WINDOWEVENT if matches!(ev.window_event(), sdl::SDL_WINDOWEVENT_MINIMIZED | sdl::SDL_WINDOWEVENT_HIDDEN) => self.away = true,
                sdl::SDL_WINDOWEVENT
                    if matches!(ev.window_event(), sdl::SDL_WINDOWEVENT_RESTORED | sdl::SDL_WINDOWEVENT_SHOWN | sdl::SDL_WINDOWEVENT_MAXIMIZED) =>
                {
                    self.away = false;
                }
                // the pointer out of the window rests on nothing
                sdl::SDL_WINDOWEVENT if ev.window_event() == sdl::SDL_WINDOWEVENT_LEAVE => {
                    (self.mouse, self.hover, self.hud_dirty) = (None, None, true);
                }
                sdl::SDL_MOUSEMOTION => {
                    let p = self.to_drawable(ev.mouse_xy());
                    self.mouse_moved(p);
                }
                sdl::SDL_MOUSEBUTTONDOWN => {
                    let (button, clicks) = ev.button();
                    if button == sdl::SDL_BUTTON_RIGHT {
                        self.mouse_moved(self.to_drawable(ev.mouse_xy()));
                        self.wheel_genre(true);
                    }
                    if button == sdl::SDL_BUTTON_LEFT && !self.click(self.to_drawable(ev.mouse_xy()), clicks) {
                        return false;
                    }
                }
                sdl::SDL_MOUSEWHEEL => {
                    let y = ev.wheel_y();
                    if y != 0 && !self.wheel_genre(y > 0) {
                        self.key(if y > 0 { '+' } else { '-' });
                    }
                }
                sdl::SDL_KEYDOWN => {
                    let k = ev.key();
                    if ev.repeat() && !matches!(k, sdl::K_KP_MINUS | sdl::K_KP_PLUS) && k != b'-' as i32 && k != b'=' as i32 && k != b'[' as i32 && k != b']' as i32 {
                        continue;
                    }
                    match k {
                        // first the genres away, then out
                        sdl::K_ESCAPE if self.pick.is_some() => (self.pick, self.hud_dirty) = (None, true),
                        sdl::K_ESCAPE => return false,
                        // these always have a key() that goes on
                        sdl::K_UP => _ = self.key('^'),
                        sdl::K_DOWN => _ = self.key('_'),
                        sdl::K_LEFT => _ = self.key('<'),
                        sdl::K_RIGHT => _ = self.key('>'),
                        sdl::K_KP_MINUS => _ = self.key('-'),
                        sdl::K_KP_PLUS => _ = self.key('+'),
                        sdl::K_TAB => _ = self.key('\t'),
                        sdl::K_F11 => self.toggle_fullscreen(),
                        // letters, digits and the rest arrive as their ASCII codes
                        k if (32..127).contains(&k) => {
                            if !self.key(k as u8 as char) {
                                return false;
                            }
                        }
                        _ => {}
                    }
                }
                _ => {}
            }
        }
        true
    }

    fn toggle_fullscreen(&mut self) {
        if !self.win.toggle_fullscreen() {
            self.tell("The display would not change to or from fullscreen".into(), 5.0);
        }
        self.cursor = !self.win.is_fullscreen();
        self.fit();
    }

    /// Matches the render size to the window (unless it is fixed).
    fn fit(&mut self) {
        // what the optimizer was trying was for the window as it was
        let optimizing = self.settle();
        let (dw, dh) = self.win.drawable_size();
        if !self.win.is_fullscreen() && !self.win.is_maximized() {
            self.window = self.win.window_size();
        }
        // a video keeps one frame size: the picture's waits for its end
        self.refit = self.auto_size && self.rec.is_some();
        if self.auto_size {
            if self.refit {
                self.fixed = Some((self.rw, self.rh));
            } else {
                let small = self.in_classic || self.fx.classic() || self.load as usize == LOADS.len() - 1;
                self.fixed = Some(if small { crate::ES_SIZE } else { auto_size(dw, dh) });
            }
        }
        if self.lines > 0 {
            self.scale = self.lines as f32 / dh.max(1) as f32;
        }
        let (rw, rh) = self.fixed.unwrap_or_else(|| render_size(dw, dh, self.scale));
        self.set_render(rw, rh);
        self.hud_dirty = true;
        self.see_display();
        if optimizing {
            self.optimize();
        }
    }

    /// The frame time of the display the window is on.
    fn see_display(&mut self) {
        if let Some(hz) = self.win.refresh_hz() {
            self.period = 1.0 / hz;
        }
    }

    /// The drawable's size (headless: the hidden window's, or the picture's).
    fn screen(&self) -> (u32, u32) {
        if self.headless {
            let (w, h) = self.win.drawable_size();
            if w > 1 && h > 1 { (w, h) } else { (self.rw, self.rh) }
        } else {
            self.win.drawable_size()
        }
    }

    /// Renders `lines` tall at the window's shape (1080p, 2K, 4K), whatever the
    /// window's own size: smaller windows get a sharper picture, larger
    /// ones an upscaled one.
    pub fn render_lines(&mut self, lines: u32) {
        self.fixed = None;
        self.auto_size = false;
        self.lines = lines;
        let (dw, dh) = if self.headless { (self.rw, self.rh) } else { self.win.drawable_size() };
        self.scale = lines as f32 / dh.max(1) as f32;
        let (rw, rh) = render_size(dw, dh, self.scale);
        self.set_render(rw, rh);
    }

    /// Renders Electric Sheep's own frame, whatever the window.
    fn render_es(&mut self) {
        self.auto_size = false;
        self.fixed = Some(crate::ES_SIZE);
        self.set_render(crate::ES_SIZE.0, crate::ES_SIZE.1);
    }

    /// The GPU's buffers for a `rw` x `rh` picture. No memory for them even
    /// without supersampling: fleece ends, its recordings finished first.
    fn fit_buffers(&mut self, rw: u32, rh: u32) {
        if let Err(e) = try_histogram(&mut self.r.gpu, rw, rh, self.supersample) {
            eprintln!("fleece: {e}");
            self.stop_recording();
            self.save_flock();
            self.save_settings();
            self.finished(true);
            std::process::exit(1)
        }
    }

    fn set_render(&mut self, rw: u32, rh: u32) {
        if (rw, rh) != (self.rw, self.rh) {
            // a video keeps one frame size: a new size ends the recording
            if self.rec.is_some() {
                self.stop_recording();
            }
            // no worker may still be writing into the histograms being freed
            self.r.quiesce();
            self.fit_buffers(rw, rh);
            self.rw = rw;
            self.rh = rh;
        }
    }

    /// Z: starts the optimizer (or stops it).
    fn optimize(&mut self) {
        if self.settle() {
            self.opt_note = Some(("Optimizing stopped".into(), Instant::now()));
            return;
        }
        let before = self.settings();
        self.opt = Some(Optimize { step: None, before, fps_before: 0.0, frame0: self.frame, t0: Instant::now(), kept: Vec::new() });
        self.opt_note = None;
    }

    /// Stops the optimizer, what it was trying undone (what it has kept
    /// stays): before anything else changes the settings it works on. True
    /// if it was at work.
    fn settle(&mut self) -> bool {
        let Some(o) = self.opt.take() else { return false };
        if o.step.is_some() {
            self.restore(o.before);
        }
        true
    }

    /// The optimizer's frame rate goal: the display's (a little under, as
    /// measured rates wobble).
    fn opt_target(&self) -> f64 {
        0.97 / self.period
    }

    fn settings(&self) -> Settings {
        Settings {
            budget: self.budget,
            supersample: self.supersample,
            use_cpu: self.r.use_cpu,
            fixed: self.fixed,
            auto_size: self.auto_size,
            lines: self.lines,
            scale: self.scale,
            rw: self.rw,
            rh: self.rh,
        }
    }

    fn restore(&mut self, s: Settings) {
        self.budget = s.budget;
        self.r.use_cpu = s.use_cpu;
        if (s.supersample, s.rw, s.rh) != (self.supersample, self.rw, self.rh) {
            (self.fixed, self.auto_size, self.lines, self.scale, self.supersample) = (s.fixed, s.auto_size, s.lines, s.scale, s.supersample);
            // (a recording begun while the optimizer tried another size)
            if (s.rw, s.rh) != (self.rw, self.rh) {
                self.stop_recording();
            }
            self.r.quiesce();
            self.fit_buffers(s.rw, s.rh);
            (self.rw, self.rh) = (s.rw, s.rh);
        }
    }

    /// Applies optimizer step `i` if it can change anything.
    fn apply_step(&mut self, i: usize) -> bool {
        let mut budget = |b: f32| {
            let lower = self.budget > b + 0.01;
            if lower {
                self.budget = b;
            }
            lower
        };
        match i {
            0 => budget(0.70),
            1 if self.r.gpu.os > 1 => {
                self.supersample = 1;
                self.r.quiesce();
                self.fit_buffers(self.rw, self.rh);
                true
            }
            2 => budget(0.55),
            // a new size would end a recording
            3 if self.rec.is_none() && self.fixed.is_none() && self.rh > 1080 => {
                self.render_lines(1080);
                true
            }
            3 if self.rec.is_none() && self.auto_size && self.rh > crate::ES_SIZE.1 => {
                self.render_es();
                true
            }
            4 if self.r.use_cpu && self.r.use_gpu && self.r.workers() > 0 => {
                self.r.use_cpu = false;
                true
            }
            5 => budget(0.40),
            _ => false,
        }
    }

    /// Once a step has run OPT_SETTLE seconds: keeps it if the frame rate
    /// rose (or reached the goal), else undoes it; then the next step, until
    /// the goal or the last step.
    fn optimize_tick(&mut self) {
        let Some(o) = &self.opt else { return };
        let secs = o.t0.elapsed().as_secs_f64();
        if secs < OPT_SETTLE {
            return;
        }
        let fps = (self.frame - o.frame0) as f64 / secs;
        let target = self.opt_target();
        let mut o = self.opt.take().unwrap();
        match o.step {
            Some(i) if fps >= o.fps_before + 1.0 || fps >= target => {
                o.kept.push(OPT_STEPS[i]);
                o.fps_before = fps;
            }
            Some(_) => self.restore(o.before),
            None => o.fps_before = fps,
        }
        let mut next = o.step.map_or(0, |i| i + 1);
        while o.fps_before < target && next < OPT_STEPS.len() {
            o.before = self.settings();
            if self.apply_step(next) {
                (o.step, o.frame0, o.t0) = (Some(next), self.frame, Instant::now());
                self.opt = Some(o);
                return;
            }
            next += 1;
        }
        let what = if o.kept.is_empty() { "nothing changed".to_string() } else { o.kept.join(", ") };
        let note = if o.fps_before >= target {
            format!("Optimized: {:.0} fps ({what})", o.fps_before)
        } else {
            format!("Optimized as far as it goes: {:.0} fps ({what})", o.fps_before)
        };
        println!("fleece: {}", note.to_lowercase());
        self.opt_note = Some((note, Instant::now()));
    }

    /// N, or the wheel over its button: the primary genre, a step on or back:
    /// music off, then each genre in turn, then off. The secondary steps
    /// aside when the primary becomes it.
    fn cycle_music(&mut self, back: bool) {
        use crate::music::{GENRES, parts};
        let next = step(self.music_id().map(|id| parts(id).0), GENRES.len(), back);
        self.set_primary(next);
    }

    /// The primary genre, or no music.
    fn set_primary(&mut self, genre: Option<usize>) {
        use crate::music::mix_id;
        let Some(g) = genre else {
            self.music = None;
            self.music_pending = None;
            return;
        };
        if self.music_with == Some(g) {
            self.music_with = None;
        }
        if self.music_id().is_some() {
            self.set_music_id(mix_id(g, self.music_with));
        } else {
            self.start_music(mix_id(g, self.music_with));
        }
    }

    /// The music playing, or waiting for the recorded instruments (an id).
    fn music_id(&self) -> Option<usize> {
        self.music.as_ref().map(|p| p.genre()).or(self.music_pending.map(|(id, _)| id))
    }

    /// Switches the music playing, or the music waiting to begin.
    fn set_music_id(&mut self, id: usize) {
        if let Some(p) = &self.music {
            p.set_genre(id);
        } else if let Some((g, _)) = &mut self.music_pending {
            *g = id;
        }
    }

    /// J: the secondary genre, which drums for the primary and lends it half
    /// its instruments: none, then each genre but the primary in turn, then
    /// none. A change starts a new piece (crossfading at the next bar).
    fn cycle_secondary(&mut self, back: bool) {
        use crate::music::{GENRES, parts};
        let primary = self.music_id().map(|id| parts(id).0);
        let mut g = step(self.music_with, GENRES.len(), back);
        if g.is_some() && g == primary {
            g = step(g, GENRES.len(), back);
        }
        self.set_drummer(g);
    }

    /// The secondary genre, or none.
    fn set_drummer(&mut self, g: Option<usize>) {
        use crate::music::{mix_id, parts};
        self.music_with = g;
        if let Some(primary) = self.music_id().map(|id| parts(id).0) {
            self.set_music_id(mix_id(primary, self.music_with));
        }
    }

    /// Plays generated music `genre` (an id: a genre, or a primary and a
    /// secondary), and turns audio on so the show follows it.
    pub fn start_music(&mut self, genre: usize) {
        self.music_with = crate::music::parts(genre).1;
        if self.headless {
            // never sound from a run without a window
            eprintln!("fleece: no music without a window (a video takes --music as its soundtrack)");
            return;
        }
        // the recorded instruments, on a thread of their own (a quarter of a
        // second or so): the music waits for them, so its first piece plays them
        if !crate::samples::ready() {
            crate::samples::load_in_background();
            if !crate::samples::settled() {
                self.music_pending = Some((genre, Instant::now()));
                return;
            }
        }
        self.begin_music(genre);
    }

    /// Starts the music player on `genre` (an id), and turns audio on.
    fn begin_music(&mut self, genre: usize) {
        let volume = if self.muted.is_some() { 0.0 } else { self.volume };
        match crate::music::Player::start_at(genre, self.music_seed, volume) {
            Ok(p) => {
                self.music = Some(p);
                if self.fx.audio == 0 {
                    self.fx.audio = 2;
                }
            }
            Err(e) => eprintln!("fleece: no music: {e}"),
        }
    }

    /// X: the next supersampling setting (automatic, 1x, 2x, 4x).
    fn cycle_supersample(&mut self) {
        let i = SUPERSAMPLES.iter().position(|&s| s == self.supersample).unwrap_or(0);
        self.supersample = SUPERSAMPLES[(i + 1) % SUPERSAMPLES.len()];
        self.r.quiesce();
        self.fit_buffers(self.rw, self.rh);
    }

    /// A key, in the window or from --keys: false to quit.
    pub fn key(&mut self, c: char) -> bool {
        let before = self.note.as_ref().map(|n| n.1);
        let go = self.act(c);
        // unless the key had something of its own to tell (a recording ended)
        if go && self.note.as_ref().map(|n| n.1) == before {
            self.say(c);
        }
        go
    }

    /// How much of the machine to take (an index of LOADS).
    fn set_load(&mut self, load: u8) {
        // what the optimizer was trying no longer holds
        self.settle();
        let light = LOADS.len() as u8 - 1;
        if load == light && self.load != light && self.r.use_gpu {
            self.cpu_before = self.r.use_cpu;
            self.r.use_cpu = false;
        } else if load != light && self.load == light {
            self.r.use_cpu |= self.cpu_before && self.r.workers() > 0;
        }
        self.load = load;
        self.budget = LOADS[load as usize].1;
    }

    fn send_volume(&self) {
        if let Some(p) = &self.music {
            p.set_volume(if self.muted.is_some() { 0.0 } else { self.volume });
        }
    }

    fn act(&mut self, c: char) -> bool {
        let next = |v: u8, n: u8| (v + 1) % n;
        self.hud_dirty = true;
        // settings chosen by hand, or a recording begun: not in the middle of a trial
        if "e124xcgr".contains(c) && self.settle() && c == 'r' {
            self.auto_optimize = Some(Instant::now() + Duration::from_secs(1));
        }
        match c {
            'q' => return false,
            ' ' | '>' => self.show.skip(),
            '<' => self.show.back(),
            // the HUD's like and dislike buttons (the arrow keys in the window)
            '^' | '_' => {
                self.show.vote(if c == '^' { 1 } else { -1 });
                self.save_flock();
            }
            '-' => self.speed = self.speed.saturating_sub(1),
            '=' | '+' => self.speed = (self.speed + 1).min(SPEEDS.len() - 1),
            'f' => self.toggle_fullscreen(),
            'm' => self.show.mutate_next(),
            'p' => self.paused = !self.paused,
            'b' => self.blur = !self.blur,
            'h' => {
                self.hud = !self.hud;
                self.ui_until = Instant::now() + Duration::from_secs_f32(STAY);
            }
            // from hidden, up to stay
            '\t' => {
                self.pinned = !self.pinned || !self.hud;
                self.hud = true;
            }
            'c' => {
                if self.r.workers() > 0 {
                    self.r.use_cpu = !self.r.use_cpu || !self.r.use_gpu;
                }
            }
            'g' => self.r.use_gpu = !self.r.use_gpu || (!self.r.use_cpu || self.r.workers() == 0),
            's' => self.save(),
            'r' => self.toggle_recording(),
            'k' => self.burn_credit = !self.burn_credit,
            '1' => self.render_lines(1080),
            '2' => self.render_lines(1440),
            '4' => self.render_lines(2160),
            'e' => self.render_es(),
            '0' => {
                self.auto_size = true;
                self.fit();
            }
            // v2's effects
            'v' => {
                let audio = self.fx.audio;
                if self.in_classic || self.fx.classic() {
                    self.fx = self.fx_saved;
                    if audio > 0 {
                        self.fx.audio = audio;
                    }
                    self.in_classic = false;
                } else {
                    self.in_classic = true;
                    self.fx_saved = self.fx;
                    self.fx = Fx::CLASSIC;
                }
                if self.auto_size {
                    self.fit();
                }
                // classic breeds from flam3's variations alone
                self.show.flock.lock().unwrap().new_variations = !self.fx.classic();
            }
            'o' => self.fx.glow = next(self.fx.glow, 4),
            't' => self.fx.trails = next(self.fx.trails, 3),
            'x' => self.cycle_supersample(),
            'l' => self.fx.levels = !self.fx.levels,
            'd' => self.fx.drift = !self.fx.drift,
            'u' => self.fx.hue = !self.fx.hue,
            'w' => self.fx.wobble = !self.fx.wobble,
            'i' => self.fx.backdrop = !self.fx.backdrop,
            '3' => self.fx.tilt = next(self.fx.tilt, 3),
            'a' => self.fx.audio = next(self.fx.audio, 4),
            // a lighter show: a smaller share of the GPU, at the lightest
            // none of the CPU's cores
            '5' => {
                self.set_load((self.load + 1) % LOADS.len() as u8);
                if self.auto_size {
                    self.fit();
                }
            }
            '[' | ']' => {
                let v = self.muted.take().unwrap_or(self.volume);
                self.volume = ((v * 20.0).round() / 20.0 + if c == ']' { 0.05 } else { -0.05 }).clamp(0.0, 1.0);
                self.send_volume();
            }
            hud::VOLUME => {
                self.muted = if self.muted.is_some() { None } else { Some(self.volume) };
                self.send_volume();
            }
            c if (hud::GENRE..hud::DRUMMER).contains(&(c as u32)) => self.set_primary((c as usize - hud::GENRE as usize).checked_sub(1)),
            c if (hud::DRUMMER..hud::SHEEP).contains(&(c as u32)) => self.set_drummer((c as usize - hud::DRUMMER as usize).checked_sub(1)),
            c if (hud::SHEEP..hud::VOLUME as u32).contains(&(c as u32)) => self.go_to = self.show.id_at(c as usize - hud::SHEEP as usize),
            'z' => self.optimize(),
            'n' => self.cycle_music(false),
            'j' => self.cycle_secondary(false),
            'y' => {
                if let Some(p) = &self.music {
                    p.skip();
                }
            }
            _ => {}
        }
        true
    }

    /// R: starts recording the show (the picture without the controls, with
    /// the sheep's credit) to ~/Videos, or stops and finishes the file.
    pub fn toggle_recording(&mut self) {
        if self.rec.is_some() {
            self.stop_recording();
            return;
        }
        let dir = std::env::var("HOME").map(|h| format!("{h}/Videos")).unwrap_or_else(|_| ".".into());
        let path = crate::video::dated(&dir, "fleece", "mp4");
        // the video runs at the display's rate (or a part of a fast one's)
        let hz = (1.0 / self.period).round().max(1.0);
        match crate::video::Recorder::start(&path, self.rw, self.rh, hz) {
            Ok(r) => {
                println!("recording to {path}");
                self.rec = Some(r);
            }
            Err(e) => {
                // (the name's own empty file)
                if std::fs::metadata(&path).is_ok_and(|m| m.len() == 0) {
                    let _ = std::fs::remove_file(&path);
                }
                eprintln!("fleece: cannot record: {e}");
                self.tell(format!("Cannot record: {e}"), 5.0);
            }
        }
    }

    /// Ends the recording; the file is finished in the background.
    pub fn stop_recording(&mut self) {
        self.record_sound(false);
        if let Some(mut r) = self.rec.take() {
            if let Some(m) = &self.music {
                m.untap();
            }
            // the picture follows the sound a frame late (a frame is shown
            // once the next has started) plus the analysis' own lag
            r.sound_delay = self.sound_delay.unwrap_or(1.0 / self.fps.max(1.0) + ANALYSIS_LAG);
            println!("recorded {:.1} s, {} frames at {} fps; finishing {}", r.seconds(), r.frames, r.fps, r.path);
            self.tell("Finishing the recording".into(), 60.0);
            self.finishing.push(r.stop());
        }
    }

    /// Says how the recordings being finished went (`wait`: all of them).
    fn finished(&mut self, wait: bool) {
        while let Some(i) = self.finishing.iter().position(|t| wait || t.is_finished()) {
            match self.finishing.remove(i).join().unwrap_or_else(|_| Err("The recording could not be finished".into())) {
                Ok(s) => {
                    println!("{s}");
                    self.tell(s, 6.0);
                }
                Err(e) => {
                    eprintln!("fleece: {e}");
                    self.tell(e, 10.0);
                }
            }
        }
    }

    /// The sound of a recording: begun once there is any (`sound`): fleece's
    /// own music as it is made, so that nothing else the PC plays gets in and
    /// the volume does not matter, or else what the speakers play.
    fn record_sound(&mut self, sound: bool) {
        let Some(rec) = &mut self.rec else { return };
        let mut lost = rec.sound_lost();
        if sound && !rec.has_sound() {
            if let Err(e) = rec.capture_sound(self.music.as_ref().map(|_| crate::music::TAP_RATE)) {
                eprintln!("fleece: {e}");
                lost = true;
            }
        }
        if let (true, Some(m)) = (rec.wants_own(), &self.music) {
            // (a player begun since the last frame has no tap yet)
            m.tap();
            let pcm = m.take_tap();
            rec.own_sound(&pcm, m.tap_heard(), m.tap_dropped());
        }
        if lost {
            eprintln!("fleece: recording without sound");
            self.tell("Recording without sound: what the speakers play could not be taken".into(), 6.0);
        }
    }

    /// Every frame while recording: the picture, the credit burned in
    /// unless turned off, the sheep noted for the file's credits.
    fn record_frame(&mut self) {
        self.finished(false);
        // the encoder gone: said now, not when R is pressed
        if self.rec.as_ref().is_some_and(|r| r.broken()) {
            self.stop_recording();
        }
        let Some(rec) = &mut self.rec else { return };
        let n = rec.due();
        if n == 0 {
            return;
        }
        let mut rgb = self.r.gpu.read_rgb();
        let st = self.show.status();
        if self.burn_credit {
            let t = self.rec.as_ref().map_or(0.0, |r| r.seconds());
            let fade = credit_fade(t, self.credit_secs);
            stamp_credit(&mut rgb, self.rw as usize, self.rh as usize, &st.name, &st.nick, st.nc, fade);
        }
        if let Some(rec) = self.rec.as_mut() {
            rec.credits.add(&st.name, &st.nick, st.nc);
            rec.offer(rgb, n);
        }
    }

    /// The animation time a frame advances: the wall clock, or exactly one
    /// display frame while recording without sound (so the video has every
    /// frame; with sound it keeps to the clock, as the sound does).
    pub fn step_time(&self, wall: f64) -> f64 {
        match &self.rec {
            Some(r) if !r.has_sound() => r.frame_time(),
            _ => wall,
        }
    }

    /// The settings, for next time (main.rs reads them as arguments). Music
    /// and listening to the speakers always start off.
    fn save_settings(&self) {
        if self.headless || self.fresh {
            return;
        }
        let on = |b: bool| if b { "on" } else { "off" };
        // in classic, v2's set as V would bring it back
        let f = if self.in_classic { &self.fx_saved } else { &self.fx };
        let text = format!(
            "--glow {}\n--trails {}\n--tilt {}\n--levels {}\n--drift {}\n--hue {}\n--wobble {}\n--backdrop {}\n--volume {:.0}\n--load-level {}\n--stay {}\n--window {}x{}\n",
            f.glow,
            f.trails,
            f.tilt,
            on(f.levels),
            on(f.drift),
            on(f.hue),
            on(f.wobble),
            on(f.backdrop),
            self.volume * 100.0,
            LOADS[self.load as usize].0,
            on(self.pinned),
            self.window.0,
            self.window.1,
        );
        if let Err(e) = crate::flam3::replace(&crate::settings_path(), &text) {
            eprintln!("fleece: could not save the settings: {e}");
        }
    }

    /// The flock and its ratings, for next time (the window only).
    pub fn save_flock(&mut self) {
        if self.headless {
            return;
        }
        // --fresh starts over: last time's flock and taste are put aside, once
        if self.fresh && !std::mem::replace(&mut self.put_aside, true) {
            for f in [crate::flock_path(), crate::taste_path()] {
                let (base, ext) = f.rsplit_once('.').unwrap_or((&f, ""));
                let (dir, name) = base.rsplit_once('/').unwrap_or((".", base));
                if std::fs::metadata(&f).is_ok() {
                    let to = crate::video::dated(dir, &format!("{name}-before-fresh"), ext);
                    if let Err(e) = std::fs::rename(&f, &to) {
                        eprintln!("fleece: {f}: {e}");
                    } else {
                        println!("the last flock kept: {to}");
                    }
                }
            }
        }
        let (snap, taste) = {
            let f = self.show.flock.lock().unwrap();
            (f.snapshot(), f.taste.clone())
        };
        if let Err(e) = crate::flam3::write_flock(&crate::flock_path(), &snap) {
            eprintln!("fleece: could not save the flock: {e}");
        }
        if let Err(e) = taste.save(&crate::taste_path()) {
            eprintln!("fleece: could not save the taste: {e}");
        }
    }

    /// The frame on screen as a PNG and its genome as flam3 XML, in ~/Pictures/fleece.
    pub fn save(&mut self) {
        let dir = std::env::var("HOME").map(|h| format!("{h}/Pictures/fleece")).unwrap_or_else(|_| ".".into());
        let _ = std::fs::create_dir_all(&dir);
        let path = crate::video::dated(&dir, "sheep", "png");
        let base = path.trim_end_matches(".png");
        let rgb = self.r.gpu.read_rgb();
        let ok = std::fs::write(format!("{base}.png"), png::encode(self.rw, self.rh, &rgb)).is_ok()
            && std::fs::write(format!("{base}.flam3"), self.show.current(&self.look).to_flam3(self.rw, self.rh)).is_ok();
        println!("{} {base}.png / .flam3", if ok { "saved" } else { "could not save" });
        self.tell(if ok { "Saved to Pictures/fleece".into() } else { format!("Could not save {base}.png") }, 3.0);
    }
}

/// The choice after (or before) `at` among none and `n` others, going round.
fn step(at: Option<usize>, n: usize, back: bool) -> Option<usize> {
    match (at, back) {
        (None, false) => Some(0),
        (None, true) => n.checked_sub(1),
        (Some(i), false) => Some(i + 1).filter(|&i| i < n),
        (Some(i), true) => i.checked_sub(1),
    }
}

/// What a control does, for the tip over it.
fn about(action: char) -> &'static str {
    match action {
        '<' => "the sheep before",
        '>' => "the next sheep, morphing in",
        '^' => "more sheep like this one",
        '_' => "fewer sheep like this one",
        'm' => "breeds a mutation of this sheep and morphs into it",
        'p' => "holds the sheep still while its picture refines",
        '-' => "turns the show slower",
        '+' => "turns the show faster",
        'r' => "records the show to ~/Videos, without the controls",
        's' => "saves the picture and its genome to ~/Pictures/fleece",
        'f' => "fills the screen, as a double click does",
        '\t' => "keeps the controls up instead of fading them",
        'h' => "puts the controls away until H is pressed again",
        'q' => "saves the flock and closes",
        'v' => "Electric Sheep's show as it was, or with fleece's effects",
        'o' => "light spilling from the bright parts",
        't' => "each frame blended with the ones before",
        'l' => "brings dim and glaring sheep to an even brightness",
        'd' => "a slow camera move",
        'u' => "the palette's hues turning slowly",
        'w' => "a little motion of its own for every sheep",
        '3' => "the flame tilted back in perspective, then with depth of field",
        'i' => "the picture carried on, out of focus, where black bars would be",
        'n' => "music made up as it plays: a click shows the genres, the wheel or N goes through them",
        'j' => "a second genre that drums for the first and lends it instruments",
        'y' => "a new piece of the same music",
        'a' => "the show moves to what the speakers play",
        '0' => "as sharp a picture as suits the window, in Electric Sheep's shape",
        'e' => "Electric Sheep's own frame, scaled to the window",
        '1' | '2' | '4' => "renders at this many lines, in the window's shape",
        'x' => "finer buckets than pixels: smoother lines, slower",
        'b' => "blurs along the motion within each frame",
        'g' => "iterates on the graphics card",
        'c' => "iterates on the processor's cores",
        'k' => "writes the artists' credit into the picture of recordings",
        '5' => "how much of the graphics card and processor the show takes",
        hud::VOLUME => "mutes the music; the wheel here, or [ and ], changes how loud it is",
        'z' => "finds the settings that keep up with the display",
        _ => "",
    }
}

/// The histogram size for a `dw` x `dh` drawable: `scale` times it, or with
/// scale 0 the drawable capped at 1080 lines (a 4K screen gets a 2x upscale
/// and four times the samples per pixel).
/// The credit for a sheep, in parts. Electric Sheep's reuse policy: "artwork
/// by Scott Draves and the Electric Sheep", the licence (evolved sheep CC
/// BY-NC, designed ones CC BY) and the designer; fleece's own sheep credit flam3.
pub fn credit_parts(name: &str, nick: &str, nc: bool) -> Vec<String> {
    if name.contains("electricsheep.") {
        let lic = if nc { "CC BY-NC" } else { "CC BY" };
        let by = if nick.is_empty() { String::new() } else { format!("  ·  design by {}", crate::breed::few_designers(nick)) };
        vec!["Artwork by Scott Draves and the Electric Sheep".into(), format!("electricsheep.org  ·  {lic}{by}")]
    } else {
        // (bred from a designed sheep, its own name lost on the way)
        let by = if nick.is_empty() { String::new() } else { format!("  ·  from designs by {}", crate::breed::few_designers(nick)) };
        vec!["Fractal flames: flam3 by Scott Draves (GPL)".into(), format!("New sheep bred by fleece{by}")]
    }
}

/// The credit burned into a video frame: the sheep's name (its generation and
/// number, which the policy asks for), then the credit, wrapped to the frame.
/// How strongly the burned-in credit shows `t` seconds into a video: fully
/// for the first `secs`, then fading out over one second.
pub fn credit_fade(t: f64, secs: f64) -> f32 {
    (1.0 - (t - secs)).clamp(0.0, 1.0) as f32
}

fn stamp_credit(rgb: &mut [u8], w: usize, h: usize, name: &str, nick: &str, nc: bool, fade: f32) {
    if fade <= 0.0 {
        return;
    }
    let u = (h as f32 / 900.0).max(0.8);
    let mut lines = Vec::new();
    if name.contains("electricsheep.") {
        lines.push(Line::new(15.0, true, name, hud::BRIGHT));
    }
    // every word of it: wrapped to the frame, never cut
    let room = w as f32 - 24.0 * u;
    for p in credit_parts(name, nick, nc) {
        lines.extend(hud::wrap(&p, 12.5, u, room).into_iter().map(|l| Line::new(12.5, false, l, hud::SOFT)));
    }
    let card = hud::text_card(&lines, u, room, None);
    // at the bottom left
    let m = (12.0 * u) as usize;
    let (x0, y0) = (m, h.saturating_sub(card.h as usize + m));
    for y in 0..(card.h as usize).min(h - y0) {
        for x in 0..(card.w as usize).min(w.saturating_sub(x0)) {
            let src = &card.px[(y * card.w as usize + x) * 4..][..4];
            let d = &mut rgb[((y0 + y) * w + x0 + x) * 3..][..3];
            for k in 0..3 {
                d[k] = (src[k] as f32 * fade + d[k] as f32 * (1.0 - src[3] as f32 / 255.0 * fade)).round() as u8;
            }
        }
    }
}

/// Sizes the histogram for a `rw` x `rh` picture at supersampling `ss` (0:
/// automatic), stepping down when the video memory runs short.
pub fn fit_histogram(gpu: &mut Gpu, rw: u32, rh: u32, ss: u32) {
    if let Err(e) = try_histogram(gpu, rw, rh, ss) {
        eprintln!("fleece: {e}");
        std::process::exit(1)
    }
}

fn try_histogram(gpu: &mut Gpu, rw: u32, rh: u32, ss: u32) -> Result<(), String> {
    let mut os = match ss {
        // 2x while the histogram (16 bytes a bucket) fits the GPU's cache;
        // past that the scattered atomics slow to memory speed
        0 if (rw * 2) as u64 * (rh * 2) as u64 * 16 <= 40 << 20 => 2,
        0 => 1,
        s => s.clamp(1, 4),
    };
    loop {
        match gpu.resize(rw, rh, os) {
            Ok(()) => return Ok(()),
            Err(e) if os > 1 => {
                eprintln!("fleece: {e}; trying {}x supersampling", os / 2);
                os /= 2;
            }
            Err(e) => return Err(e),
        }
    }
}

/// The picture's size for a `dw` x `dh` window when none was asked for: Electric
/// Sheep's frame, or the same shape with more pixels where the window would
/// enlarge it much. Two sizes only, so that dragging the window's edge rarely
/// starts the picture over. The larger one's histogram holds one bucket a
/// pixel, fewer than the small one's 2x2, for the same work a frame: thinner
/// lines for hardly more grain (at 1480x1096 the grain showed on a 4K screen).
fn auto_size(dw: u32, dh: u32) -> (u32, u32) {
    let (w, h) = crate::ES_SIZE;
    // how tall the picture stands in the window
    let tall = (dh as f32).min(dw as f32 * h as f32 / w as f32);
    if tall >= 800.0 { (w * 3 / 2, h * 3 / 2) } else { (w, h) }
}

fn render_size(dw: u32, dh: u32, scale: f32) -> (u32, u32) {
    let s = if scale > 0.0 { scale } else { (1080.0 / dh as f32).min(1.0) };
    (((dw as f32 * s).round() as u32).max(64), ((dh as f32 * s).round() as u32).max(36))
}

/// The interactive window.
pub fn window(o: &Opts) {
    let mut app = App::new(o, false);
    app.set_load(o.load_level);
    if o.optimize {
        app.auto_optimize = Some(Instant::now() + std::time::Duration::from_secs(3));
    }
    if let Some(g) = o.music {
        app.start_music(g);
    }
    let mut last = Instant::now();
    while app.events() {
        // minimised (and not recording): the music plays on, nothing is drawn
        if app.away && app.rec.is_none() {
            app.r.idle();
            // what the optimizer measures starts over
            if let Some(o) = &mut app.opt {
                (o.frame0, o.t0) = (app.frame, Instant::now());
            }
            std::thread::sleep(Duration::from_millis(100));
            last = Instant::now();
            continue;
        }
        let now = Instant::now();
        let dt = (now - last).as_secs_f64().min(0.25);
        last = now;
        app.frame(app.step_time(dt), None);
        app.present();
    }
    // the music's sound device closes before the window takes SDL down
    app.music = None;
    app.r.idle();
    app.save_flock();
    app.save_settings();
    // the window gone at once, the recording finished behind it
    app.stop_recording();
    app.win.hide();
    app.finished(true);
}

/// The same loop with no display: `frames` frames at `o.fps`, stats on
/// stdout, every `o.every`-th frame saved as a PNG in `o.out`.
pub fn headless(o: &Opts) {
    let mut app = App::new(o, true);
    app.hud = o.hud;
    let dt = 1.0 / o.fps;
    let t0 = Instant::now();
    for f in 0..o.frames {
        for k in &o.keys {
            if k.0 == f {
                match k.1 {
                    ' ' | '>' => app.show.skip(),
                    '<' => app.show.back(),
                    'm' => app.show.mutate_next(),
                    '+' => app.show.vote(1),
                    '-' => app.show.vote(-1),
                    // a resize mid-run, as the window's F key does
                    'r' => {
                        let (w, h) = (app.rw, app.rh);
                        app.set_render(w * 3 / 4, h * 3 / 4);
                    }
                    'R' => app.toggle_recording(),
                    // other capitals click the HUD's button for that key
                    c if c.is_ascii_uppercase() => match app.button_centre(c.to_ascii_lowercase()) {
                        Some(p) => {
                            println!("click {c} at {:.0},{:.0}", p.0, p.1);
                            app.click(p, 1);
                        }
                        None => println!("click {c}: no button"),
                    },
                    c => {
                        app.key(c);
                    }
                }
            }
        }
        let st = app.frame(dt, None);
        app.present();
        app.r.gpu.finish();
        if let Some(s) = st {
            if f % 10 == 0 || f + 1 == o.frames {
                println!(
                    "frame {f:4}: gpu {:5.0} M ({:4.1} ms, {:5.2} rounds) cpu {:4.0} M  quality {:4.0}  build {:.1} ms  {}",
                    s.gpu_iters as f64 / 1e6,
                    s.gpu_ms,
                    app.dispatches,
                    s.cpu_iters as f64 / 1e6,
                    app.quality,
                    app.build_ms,
                    app.status_line()
                );
            }
        }
        if o.every > 0 && f % o.every == 0 && !o.out.is_empty() && app.r.gpu.has_frame {
            let (sw, sh) = app.screen();
            let (rgb, w, h) = if app.hud { (app.r.gpu.read_screen(sw, sh), sw, sh) } else { (app.r.gpu.read_rgb(), app.rw, app.rh) };
            let _ = std::fs::write(format!("{}/f{f:05}.png", o.out), png::encode(w, h, &rgb));
        }
    }
    app.stop_recording();
    app.finished(true);
    app.r.idle();
    println!("{} frames in {:.1} s", o.frames, t0.elapsed().as_secs_f64());
    if !o.out.is_empty() {
        // the flock, as the window would keep it (never the user's file)
        let snap = app.show.flock.lock().unwrap().snapshot();
        let ratings: Vec<i32> = snap.iter().map(|s| s.1).collect();
        let path = format!("{}/flock.flam3", o.out);
        match crate::flam3::write_flock(&path, &snap) {
            Ok(()) => println!("flock of {} written to {path}, ratings {ratings:?}", snap.len()),
            Err(e) => eprintln!("fleece: {path}: {e}"),
        }
    }
}

/// A video: `frames` frames at `o.fps`, each iterated to `o.quality`
/// samples per pixel, into `o.out` (any ffmpeg format by its extension,
/// `.y4m` without ffmpeg, `-` for raw RGB24 on stdout).
pub fn video(o: &Opts) {
    let mut app = App::new(o, true);
    app.hud = false;
    let dt = 1.0 / o.fps;
    let per_round = gpu::WALKERS as f64 * gpu::ITERS as f64;
    let rounds = ((o.quality as f64 * app.rw as f64 * app.rh as f64) / per_round).ceil().max(1.0) as u32;
    let mut frames = o.frames;
    use crate::music::{Ending, FADE_OUT};
    // the picture fades in and out over `fade`, the music in over half of it;
    // generated music winds down to an ending of its own unless told otherwise
    let fade = o.fade.unwrap_or(2.0);
    let ending = o.ending.unwrap_or(Ending::Natural);
    // generated music: rendered first (as long as the video, or a second
    // longer when cut), then made to like any soundtrack, and deleted once in
    // the file; a natural ending's last bar (seconds)
    let mut music_end = None;
    let made = match o.music.filter(|_| o.soundtrack.is_none()) {
        Some(g) => {
            let dir = std::env::var("HOME").map(|h| format!("{h}/.cache/fleece")).unwrap_or_else(|_| ".".into());
            let _ = std::fs::create_dir_all(&dir);
            let path = format!("{dir}/music-{}.wav", std::process::id());
            let secs = frames as f64 / o.fps;
            let secs = if ending == Ending::Cut { secs + 1.0 } else { secs };
            eprintln!("fleece: making {:.0} s of {} music", secs, crate::music::name(g).to_lowercase());
            // the recorded instruments first: a seed's music the same every time
            crate::samples::load_now();
            match crate::music::render_wav(g, o.seed as u64, secs, &path, ending, 0.5 * fade) {
                Ok(d) => music_end = d,
                Err(e) => {
                    eprintln!("fleece: music: {e}");
                    std::process::exit(1)
                }
            }
            match (ending, music_end) {
                (Ending::Natural, Some(d)) => eprintln!("fleece: the music ends at {d:.1} s, ringing out to {secs:.1} s"),
                (Ending::Natural, None) => eprintln!("fleece: too short a time for the music to end on its own: faded over the last {FADE_OUT} s"),
                _ => {}
            }
            Some(path)
        }
        None => None,
    };
    let soundtrack = o.soundtrack.clone().or(made.clone());
    // a recording given (--audio): faded in, and out when the video ends before it
    let mut afilter = None;
    if let Some(f) = &soundtrack {
        match crate::audio::timeline(f) {
            Ok((tl, hop)) => {
                let track = tl.len() as f64 * hop;
                if frames == 0 {
                    frames = (track * o.fps).round() as u64;
                }
                if o.soundtrack.is_some() {
                    let secs = frames as f64 / o.fps;
                    let mut fx = Vec::new();
                    if fade > 0.0 {
                        fx.push(format!("afade=t=in:d={:.3}", 0.5 * fade));
                    }
                    if ending != Ending::Cut && secs < track - 0.5 {
                        fx.push(format!("afade=t=out:st={:.3}:d={FADE_OUT}", (secs - FADE_OUT).max(0.0)));
                        music_end = Some((secs - FADE_OUT).max(0.0));
                    }
                    afilter = (!fx.is_empty()).then(|| fx.join(","));
                }
                eprintln!("fleece: made to {f} ({:.1} s)", tl.len() as f64 * hop);
                app.track = Some((tl, hop));
            }
            Err(e) => {
                eprintln!("fleece: {e}");
                if let Some(f) = &made {
                    let _ = std::fs::remove_file(f);
                }
                std::process::exit(1)
            }
        }
    }
    let mut sink = crate::video::Sink::open(&o.out, app.rw, app.rh, o.fps, o.crf, "slow", false, soundtrack.as_deref(), afilter.as_deref()).unwrap_or_else(|e| {
        eprintln!("fleece: {e}");
        if let Some(f) = &made {
            let _ = std::fs::remove_file(f);
        }
        std::process::exit(1)
    });
    eprintln!(
        "fleece: {} frames ({:.1} s at {} fps), {}x{}, {} samples per pixel, to {}",
        frames,
        frames as f64 / o.fps,
        o.fps,
        app.rw,
        app.rh,
        o.quality,
        if o.out == "-" { "stdout" } else { &o.out }
    );
    let t0 = Instant::now();
    let mut said = Instant::now();
    let mut credits = crate::video::Credits::default();
    // a few frames before the first, so auto-exposure has measured it (its
    // counts come two frames late) and trails have something to blend with
    for _ in 0..4 {
        app.track_t = 0.0;
        app.frame(0.0, Some(rounds));
        app.r.gpu.finish();
    }
    // one frame of latency: frame f is on screen after step f + 1
    for f in 0..=frames {
        for k in &o.keys {
            if k.0 == f {
                match k.1 {
                    ' ' | '>' => app.show.skip(),
                    '<' => app.show.back(),
                    'm' => app.show.mutate_next(),
                    // v2's effects (not sizes: the video keeps its frame)
                    c if "votldu3aw".contains(c) => {
                        app.key(c);
                    }
                    _ => {}
                }
            }
        }
        // the samples built now are the video's frame f, at f / fps
        app.track_t = f as f64 / o.fps;
        app.frame(if f == 0 { 0.0 } else { dt }, Some(rounds));
        app.r.gpu.finish();
        if f == 0 {
            continue;
        }
        app.present();
        let mut rgb = app.r.gpu.read_rgb();
        let st = app.show.status();
        credits.add(&st.name, &st.nick, st.nc);
        if o.credit {
            let fade = credit_fade((f - 1) as f64 / o.fps, o.credit_secs);
            stamp_credit(&mut rgb, app.rw as usize, app.rh as usize, &st.name, &st.nick, st.nc, fade);
        }
        // in from black, and out to black: from where the music ended (or
        // began its fade), else over `fade` at the end
        if fade > 0.0 {
            let (t, total) = ((f - 1) as f64 / o.fps, frames as f64 / o.fps);
            let out = music_end.map_or(total - fade, |d| d.min(total - fade)).max(0.0);
            let g = crate::music::smooth(t / fade).min(crate::music::smooth((total - 1.0 / o.fps - t) / (total - 1.0 / o.fps - out).max(1e-3)));
            if g < 1.0 {
                for px in rgb.iter_mut() {
                    *px = (*px as f32 * g).round() as u8;
                }
            }
        }
        if let Err(e) = sink.write(&rgb) {
            eprintln!("fleece: writing the video: {e}");
            break;
        }
        if said.elapsed().as_secs_f64() > 2.0 || f == frames {
            said = Instant::now();
            let el = t0.elapsed().as_secs_f64();
            let eta = el / f as f64 * (frames - f) as f64;
            eprint!("\rframe {f}/{}  {:.0} s elapsed, about {:.0} s to go  {}          ", frames, el, eta, app.show.cur.genome.name);
        }
    }
    eprintln!();
    app.r.idle();
    let done = sink.finish().and_then(|_| credits.embed(&o.out));
    if let Some(m) = &made {
        let _ = std::fs::remove_file(m);
    }
    match done {
        Ok(()) if o.out != "-" => eprintln!(
            "fleece: wrote {} in {:.0} s (credits in its metadata and {}.credits.txt)",
            o.out,
            t0.elapsed().as_secs_f64(),
            o.out
        ),
        Ok(()) => {}
        Err(e) => {
            eprintln!("fleece: {e}");
            std::process::exit(1)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_picture_is_sized_for_the_window() {
        let es = crate::ES_SIZE;
        // the window it opens with, and anything smaller
        assert_eq!(auto_size(973, 720), es);
        assert_eq!(auto_size(300, 200), es);
        // a wide or a tall window counts by what the picture can fill of it
        assert_eq!(auto_size(4096, 700), es);
        assert_eq!(auto_size(800, 3000), es);
        let mut last = 0;
        for h in (200..2400).step_by(7) {
            let (w, l) = auto_size(h * 2, h);
            assert!(l >= last, "{h}: {l} lines after {last}");
            // Electric Sheep's shape to a pixel or so, and hardly ever more than the window shows
            assert!((w as f32 - l as f32 * es.0 as f32 / es.1 as f32).abs() <= 1.5, "{w}x{l}");
            assert!(l == es.1 || l as f32 <= h as f32 * 1.12, "{h}: {l}");
            // no more buckets than the small picture's 2x2
            assert!(w * l <= es.0 * es.1 * 4);
            last = l;
        }
        assert!(auto_size(4096, 2160).1 > es.1);
    }
}
