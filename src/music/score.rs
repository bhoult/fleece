//! The score: where the bars, the phrases and the sections of the music lie,
//! for the show to move with. `Engine` tells the bar it plays and what it has
//! planned after it, `Maker` publishes that (`Sheet`) without locking, waiting
//! or allocating, and `Player::score` reads it with the time as heard. A
//! rendered soundtrack keeps every bar as it was played instead (`Made`).

use super::*;

pub const INTRO: u8 = super::INTRO;
pub const BUILD: u8 = super::BUILD;
pub const MAIN: u8 = super::MAIN;
pub const BREAK: u8 = super::BREAK;
pub const OUTRO: u8 = super::OUTRO;

/// What a bar begins: nothing but itself, a phrase of four, a phrase of
/// eight, a section.
pub const PHRASE: u8 = 1;
pub const SECTION: u8 = 3;

/// A bar of the score.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ScoreBar {
    /// when it starts, how long it is and how long a beat of it (seconds)
    pub at: f64,
    pub len: f32,
    pub beat: f32,
    /// the piece (a skip or a genre switch counts as one too), the section in
    /// it and the bar in that
    pub piece: u32,
    pub sec: u16,
    pub bar: u16,
    /// the section's kind (INTRO to OUTRO), its bars and its energy (0 to 1)
    pub kind: u8,
    pub bars: u16,
    pub energy: f32,
    /// what starts here (0, PHRASE, 2, SECTION)
    pub grade: u8,
}

impl ScoreBar {
    /// Which bar it is, whatever time it is forecast for.
    pub fn key(&self) -> (u32, u16, u16) {
        (self.piece, self.sec, self.bar)
    }

    fn pack(&self) -> [u64; WORDS] {
        [
            self.at.to_bits(),
            (self.len.to_bits() as u64) << 32 | self.beat.to_bits() as u64,
            (self.piece as u64) << 32 | (self.sec as u64) << 16 | self.bar as u64,
            (self.energy.to_bits() as u64) << 32 | (self.bars as u64) << 16 | (self.kind as u64) << 8 | self.grade as u64,
        ]
    }

    fn unpack(w: [u64; WORDS]) -> ScoreBar {
        ScoreBar {
            at: f64::from_bits(w[0]),
            len: f32::from_bits((w[1] >> 32) as u32),
            beat: f32::from_bits(w[1] as u32),
            piece: (w[2] >> 32) as u32,
            sec: (w[2] >> 16) as u16,
            bar: w[2] as u16,
            energy: f32::from_bits((w[3] >> 32) as u32),
            bars: (w[3] >> 16) as u16,
            kind: (w[3] >> 8) as u8,
            grade: w[3] as u8,
        }
    }
}

/// What bar `k` of a section of `bars` begins. (A phrase of a bar or so
/// left over before the next section is none.)
fn grade(k: u32, bars: u32) -> u8 {
    match k {
        0 => SECTION,
        _ if !k.is_multiple_of(4) || k + 2 > bars => 0,
        _ if k.is_multiple_of(8) => 2,
        _ => PHRASE,
    }
}

const WORDS: usize = 4;
/// Bars a sheet holds: a minute of a fast polka's, two of most music.
pub(super) const SHEET: usize = 64;
/// Those of them already begun (what is heard is behind what is made).
const PAST: usize = 4;

/// The score as the maker publishes it: a seqlock of atomics, one writer (the
/// maker), any reader trying again if a write came between.
pub(super) struct Sheet {
    /// odd while it is written
    seq: AtomicU64,
    n: AtomicUsize,
    bars: [[AtomicU64; WORDS]; SHEET],
    /// when the maker's first sample was asked for, going by the latest
    /// buffers (nanoseconds after the tap's `born`; below 0: before it)
    zero: std::sync::atomic::AtomicI64,
}

impl Sheet {
    pub(super) fn new() -> Sheet {
        Sheet {
            seq: AtomicU64::new(0),
            n: AtomicUsize::new(0),
            bars: std::array::from_fn(|_| std::array::from_fn(|_| AtomicU64::new(0))),
            zero: std::sync::atomic::AtomicI64::new(0),
        }
    }

    fn write(&self, bars: &[ScoreBar]) {
        use std::sync::atomic::fence;
        let s = self.seq.load(Ordering::Relaxed);
        self.seq.store(s + 1, Ordering::Relaxed);
        fence(Ordering::Release);
        for (to, b) in self.bars.iter().zip(bars) {
            for (w, x) in to.iter().zip(b.pack()) {
                w.store(x, Ordering::Relaxed);
            }
        }
        self.n.store(bars.len().min(SHEET), Ordering::Relaxed);
        self.seq.store(s + 2, Ordering::Release);
    }

    /// The bars, or None: nothing yet (or written over and over just now).
    fn read(&self, out: &mut Vec<ScoreBar>) -> bool {
        use std::sync::atomic::fence;
        for _ in 0..8 {
            out.clear();
            let s = self.seq.load(Ordering::Acquire);
            if s == 0 {
                return false;
            }
            if s % 2 == 0 {
                let n = self.n.load(Ordering::Relaxed).min(SHEET);
                out.extend(self.bars[..n].iter().map(|b| ScoreBar::unpack(std::array::from_fn(|k| b[k].load(Ordering::Relaxed)))));
                fence(Ordering::Acquire);
                if self.seq.load(Ordering::Relaxed) == s {
                    return true;
                }
            }
            std::hint::spin_loop();
        }
        false
    }
}

impl Song {
    /// The tempo and the 16ths of bar `k` of section `sec`, this one or one
    /// to come, as planned; `bpm`: the tempo of the bar before it.
    fn ahead(&self, sec: usize, k: u32, bpm: f64) -> (f64, u32) {
        let here = sec == self.sec;
        match self.genre {
            INDONESIAN => (self.idn_ahead(sec, k, bpm), self.bar_steps_at(k)),
            CELTIC if !here => self.celtic_ahead(sec, bpm),
            WESTERN if !here => self.western_ahead(sec, k),
            STARCONFLICT if !here => (bpm, self.starconflict_ahead(sec, k)),
            _ => (bpm, self.bar_steps_at(k)),
        }
    }
}

impl Engine {
    /// The bar playing, as a bar of piece `piece` (counted on from there),
    /// in seconds of the engine's own.
    fn bar_now(&self, piece: u32) -> ScoreBar {
        let s = &self.song;
        let sec = s.plan[s.sec];
        let k = s.sec_bar.saturating_sub(1);
        let (at, len) = (self.cur.0 / SR as f64, (self.cur.1 / SR as f64) as f32);
        ScoreBar {
            at,
            len,
            beat: len * s.beat_steps() as f32 / s.bar_steps_at(k) as f32,
            piece: piece + s.piece - 1,
            sec: s.sec as u16,
            bar: k as u16,
            kind: sec.kind,
            bars: sec.bars as u16,
            energy: sec.energy,
            grade: grade(k, sec.bars),
        }
    }

    /// The bars planned after the one playing, into `out`: to the end of the
    /// piece and the start of the next, or as far as there is room. How many.
    /// The section's own are certain; a later one's may still change as it is
    /// written (starconflict's odd bars).
    fn forecast(&self, piece: u32, out: &mut [ScoreBar]) -> usize {
        let s = &self.song;
        let mut b = self.bar_now(piece);
        b.at += self.cur.1 / SR as f64;
        // (a gamelan bar leaves the next one's tempo behind it)
        let mut bpm = s.bpm;
        let (mut sec, mut k, mut n) = (s.sec, s.sec_bar, 0);
        while n < out.len() {
            let Some(x) = s.plan.get(sec).copied() else {
                // the next piece: not written yet but for where it starts
                out[n] = ScoreBar { piece: b.piece + 1, sec: 0, bar: 0, kind: INTRO, grade: SECTION, ..b };
                return n + 1;
            };
            if k >= x.bars {
                (sec, k) = (sec + 1, 0);
                continue;
            }
            let steps;
            (bpm, steps) = s.ahead(sec, k, bpm);
            b.beat = (60.0 / bpm) as f32;
            let len = 60.0 / bpm * steps as f64 / s.beat_steps_ahead(sec) as f64;
            (b.sec, b.bar, b.kind, b.bars, b.energy) = (sec as u16, k as u16, x.kind, x.bars as u16, x.energy);
            (b.len, b.grade) = (len as f32, grade(k, x.bars));
            out[n] = b;
            n += 1;
            b.at += len;
            k += 1;
        }
        n
    }
}

impl Song {
    fn beat_steps_ahead(&self, sec: usize) -> u32 {
        if self.genre == CELTIC { self.celtic_beat_ahead(sec) } else { self.beat_steps() }
    }
}

/// The maker's side: what it last told, and its clock.
pub(super) struct Scribe {
    /// the engine and bar last told, and whether a switch was waiting
    told: (u64, u64, bool),
    sheet: [ScoreBar; SHEET],
    /// how many of the sheet's first bars had begun
    past: usize,
    /// frames made, the clock's estimate (seconds), and how many buffers in
    /// a row have been well off it
    made: u64,
    zero: Option<f64>,
    off: u32,
}

/// How far off the clock's estimate three buffers in a row have to be (s) for
/// it to jump there (the sound dropped out), and the start in which it only
/// goes back (the device filling its buffers).
const CLOCK_OFF: f64 = 0.1;
const CLOCK_START: f64 = 2.0;

impl Scribe {
    pub(super) fn new() -> Scribe {
        Scribe { told: (0, 0, false), sheet: [ScoreBar::default(); SHEET], past: 0, made: 0, zero: None, off: 0 }
    }

    /// After `mix` has made `frames` more, asked for `t` seconds after the
    /// maker's `born`: the clock, and the sheet anew when a bar has begun (or
    /// a switch is coming).
    pub(super) fn note(&mut self, mix: &Mix, frames: usize, t: f64, sheet: &Sheet) {
        let seen = t - self.made as f64 / SR as f64;
        let zero = self.zero.get_or_insert(seen);
        let e = seen - *zero;
        if self.made as f64 / (SR as f64) < CLOCK_START {
            *zero = zero.min(seen);
        } else if e.abs() > CLOCK_OFF {
            self.off += 1;
            if self.off >= 3 {
                *zero = seen;
                self.off = 0;
            }
        } else {
            self.off = 0;
            *zero += 0.02 * e;
        }
        sheet.zero.store((*zero * 1e9) as i64, Ordering::Relaxed);
        self.made += frames as u64;

        let e = mix.next.as_ref().unwrap_or(&mix.cur);
        let told = (mix.switches, e.bars, mix.at.is_some());
        if told == self.told || e.bars == 0 {
            return;
        }
        // the engine's seconds to the maker's
        let zero = (self.made as f64 - e.t as f64) / SR as f64;
        let piece = (mix.switches as u32) << 12;
        let mut now = e.bar_now(piece);
        now.at += zero;
        // the last few bars begun stay (they may not have been heard yet)
        if self.past == 0 || self.sheet[self.past - 1].key() != now.key() {
            if self.past == PAST {
                self.sheet.copy_within(1..PAST, 0);
                self.past -= 1;
            }
            self.past += 1;
        }
        self.sheet[self.past - 1] = now;
        let p = self.past;
        let mut n = p + e.forecast(piece, &mut self.sheet[p..]);
        for b in &mut self.sheet[p..n] {
            b.at += zero;
        }
        if let Some(at) = mix.at {
            // a skip or a genre switch waiting: the next piece starts there
            let at = at as f64 / SR as f64 + zero;
            n = p + self.sheet[p..n].iter().take_while(|b| b.at < at - 1e-3).count();
            if n < SHEET {
                self.sheet[n] = ScoreBar { at, piece: ((mix.switches as u32) + 1) << 12, sec: 0, bar: 0, kind: INTRO, grade: SECTION, ..now };
                n += 1;
            }
        }
        sheet.write(&self.sheet[..n]);
        self.told = told;
    }
}

impl Player {
    /// The score of the music playing: the last bars begun, the one playing
    /// and those planned, into `out`, their times seconds from now as HEARD
    /// (below 0: past; the latency is `tap_heard`'s). False (and `out`
    /// empty) before the first buffer is made.
    pub fn score(&self, out: &mut Vec<ScoreBar>) -> bool {
        let sheet = &self.asks.sheet;
        if !sheet.read(out) {
            out.clear();
            return false;
        }
        let zero = sheet.zero.load(Ordering::Relaxed) as f64 * 1e-9 + self.latency().as_secs_f64();
        let now = self.asks.tap.born.elapsed().as_secs_f64() - zero;
        for b in out.iter_mut() {
            b.at -= now;
        }
        true
    }
}

/// Keeps the bars a mix has played, in seconds from its first sample: for a
/// soundtrack made ahead, whose endings' turns and slowing are only known once
/// played.
pub(super) struct Keeper {
    told: (u64, u64),
    made: u64,
    pub(super) bars: Vec<ScoreBar>,
}

impl Keeper {
    pub(super) fn new() -> Keeper {
        Keeper { told: (0, 0), made: 0, bars: Vec::new() }
    }

    /// After `mix` has made `frames` more (at most a bar at a time).
    pub(super) fn note(&mut self, mix: &Mix, frames: usize) {
        self.made += frames as u64;
        let e = mix.next.as_ref().unwrap_or(&mix.cur);
        let told = (mix.switches, e.bars);
        // (past a natural ending's last bar there is only silence)
        if told == self.told || e.bars == 0 || e.song.end.is_some_and(|x| x.done.is_some()) {
            return;
        }
        self.told = told;
        let mut b = e.bar_now((mix.switches as u32) << 12);
        b.at += (self.made as f64 - e.t as f64) / SR as f64;
        self.bars.push(b);
    }
}

/// The composer alone for `secs` (tests): every bar as played and, at each,
/// what was forecast from there.
#[cfg(test)]
pub fn composed(id: usize, seed: u64, secs: f64) -> (Vec<ScoreBar>, Vec<Vec<ScoreBar>>) {
    let (bars, told, _) = tests::run(id, seed, secs);
    (bars, told)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `composed`, and the events.
    pub fn run(id: usize, seed: u64, secs: f64) -> (Vec<ScoreBar>, Vec<Vec<ScoreBar>>, Vec<(u64, Ev)>) {
        let mut e = Engine::new(id, seed);
        let (mut bars, mut told, mut all) = (Vec::new(), Vec::new(), Vec::new());
        while e.pos < secs * SR as f64 {
            let (at, mut ev) = (e.pos, Vec::new());
            let len = e.song.bar(&mut e.syn, at, &mut ev);
            all.extend(ev);
            e.cur = (at, len);
            e.pos += len;
            bars.push(e.bar_now(0));
            let mut f = [ScoreBar::default(); SHEET];
            let n = e.forecast(0, &mut f);
            told.push(f[..n].to_vec());
        }
        (bars, told, all)
    }

    /// The forecast against what was then played, every genre and some mixes:
    /// this section's bars and the next section's start to the millisecond,
    /// the rest of the piece too but for the genre that draws its bars late.
    #[test]
    fn forecast_comes_true() {
        for id in (0..NG).chain((0..NG).map(|g| mix_id(g, Some((g + 5) % NG)))) {
            for seed in 1..=3 {
                let (bars, told, _) = run(id, seed, 500.0);
                for (i, f) in told.iter().enumerate() {
                    for (k, b) in f.iter().enumerate() {
                        let Some(real) = bars.get(i + 1 + k) else { break };
                        let what = format!("{} seed {seed} bar {i}+{k}: {b:?} was {real:?}", name(id));
                        assert_eq!(b.key(), real.key(), "{what}");
                        assert_eq!((b.kind, b.grade), (real.kind, real.grade), "{what}");
                        // (this section's bars, and the start after its last)
                        let certain = k <= (bars[i].bars - 1 - bars[i].bar) as usize;
                        if certain || parts(id).0 != STARCONFLICT {
                            assert!((b.at - real.at).abs() < 1e-3, "{what}");
                            if k + 1 < f.len() {
                                assert!((b.len - real.len).abs() < 1e-3 && (b.beat - real.beat).abs() < 1e-3, "{what}");
                            }
                        }
                    }
                }
            }
        }
    }

    /// The score's times against the events: the bars that begin sections
    /// have notes or hits on their first beat, over all the genres nearly
    /// always (within the human lateness), far more than any other moment.
    #[test]
    fn sections_start_on_the_notes() {
        for id in 0..NG {
            let (mut on, mut all) = (0, 0);
            for seed in 1..=3 {
                let (bars, _, ev) = run(id, seed, 400.0);
                for b in bars.iter().filter(|b| b.grade > 0) {
                    all += 1;
                    on += ev.iter().any(|&(t, _)| (-0.03..0.06).contains(&(t as f64 / SR as f64 - b.at))) as u32;
                }
            }
            assert!(on as f32 >= 0.85 * all as f32, "{}: {on} of {all}", name(id));
        }
    }

    /// What the maker publishes, buffer by buffer: through a skip and a genre
    /// switch the bars where the sound has them (the maker's frames), the
    /// piece coming in announced; the clock steady under jitter.
    #[test]
    fn published_as_played() {
        let mut mix = Mix::new(TECHNO, 7);
        let (mut scribe, mut keeper, sheet) = (Scribe::new(), Keeper::new(), Sheet::new());
        let mut buf = vec![0.0f32; 2 * 4096];
        let mut out = Vec::new();
        assert!(!sheet.read(&mut out));
        let mut told: Vec<ScoreBar> = Vec::new();
        // a recording's tap begun on the way: heard by the same clock
        let tap = Tap::new();
        tap.ring.get_or_init(|| (0..TAP_LEN).map(|_| AtomicU32::new(0)).collect());
        for k in 0..700u64 {
            match k {
                200 => mix.skip += 1,
                400 => mix.want = SKA,
                _ => {}
            }
            // the device asks up to 8 ms late, and three buffers at once at first
            let t = 1.0 + k.saturating_sub(2) as f64 * 4096.0 / SR as f64 + (k * 7919 % 13) as f64 * 6e-4;
            mix.render(&mut buf);
            scribe.note(&mix, 4096, t, &sheet);
            keeper.note(&mix, 4096);
            if k == 300 {
                tap.asked.store(1, Ordering::Release);
            }
            tap.put(&buf, tap.born + Duration::from_secs_f64(t));
            let zero = sheet.zero.load(Ordering::Relaxed) as f64 * 1e-9;
            if k > 60 {
                assert!((zero - (1.0 - 2.0 * 4096.0 / SR as f64)).abs() < 0.01, "buffer {k}: {zero}");
            }
            assert!(sheet.read(&mut out) && out.len() > 1);
            assert!(out.windows(2).all(|w| w[0].at < w[1].at), "{out:?}");
            // what is next, as told now
            told.extend(out.iter().filter(|b| b.at > (k + 1) as f64 * 4096.0 / SR as f64).take(1));
        }
        assert_eq!(mix.switches, 2);
        // (the tap's first sample is the maker's 300 * 4096th)
        let by_tap = tap.at.load(Ordering::Relaxed) as f64 * 1e-9 - 300.0 * 4096.0 / SR as f64;
        let zero = sheet.zero.load(Ordering::Relaxed) as f64 * 1e-9;
        assert!(tap.begun() && (by_tap - zero).abs() < 0.01, "{by_tap} {zero}");
        assert!(keeper.bars.iter().filter(|b| b.key().1 == 0 && b.bar == 0).count() >= 3);
        // the last word on each bar before it began is where it began
        for b in &keeper.bars[1..] {
            let last = told.iter().rfind(|x| x.key() == b.key());
            assert!(last.is_some_and(|x| (x.at - b.at).abs() < 1e-3), "{b:?}: told {last:?}");
        }
    }

    /// A natural ending's score: bars without a gap, the outro last, the
    /// last bar's end where the music ends, slowing down included.
    #[test]
    fn kept_through_an_ending() {
        for id in [AMBIENT, SKA, WESTERN, CELTIC, INDONESIAN, ROCK] {
            let mut mix = Mix::new(id, 3);
            end_in(&mut mix.cur.song, id, 75.0);
            let mut keeper = Keeper::new();
            let mut f = vec![0.0f32; 2 * CHUNK];
            for _ in 0..(75.0 * SR) as usize / CHUNK {
                mix.render(&mut f);
                keeper.note(&mix, CHUNK);
            }
            let v = &keeper.bars;
            assert!(v.windows(2).all(|w| (w[0].at + w[0].len as f64 - w[1].at).abs() < 1e-3), "{}", name(id));
            let done = mix.cur.song.end.and_then(|e| e.done).expect("an ending") / SR as f64;
            let last = v.last().expect("bars");
            assert!(last.kind == OUTRO && (last.at + last.len as f64 - done).abs() < 1e-3, "{}: {last:?}, {done}", name(id));
        }
    }
}
