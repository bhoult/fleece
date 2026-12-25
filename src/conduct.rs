//! The show moving with fleece's own music: when a morph starts so that it
//! arrives with a section or a phrase, and the form's accents on what the
//! music moves. Only arithmetic, on the bars of the music's score
//! (music::score) in seconds from now; `Show::conducted` and the frame loop
//! do as it says.

use crate::music::score::{BREAK, BUILD, INTRO, MAIN, PHRASE, SECTION, ScoreBar};
use crate::show::LOOP_SECS;

/// A sheep stays (between two morphs) this long, in seconds at 1x speed: at
/// best, at least and at most, and at least when nothing else offers.
const STAY: f64 = 15.0;
const STAY_MIN: f64 = 11.0;
const STAY_MAX: f64 = 30.0;
const STAY_LEAST: f64 = 8.5;
/// A morph runs at most this much slower or faster than Electric Sheep's to
/// arrive on time.
const STRETCH: f64 = 1.6;
/// The show's own speed is averaged over this long (seconds) to tell how long
/// a morph will take: loud music hurries it, and moment to moment.
const RATE_TAU: f64 = 3.0;

/// Times the morphs. `age` runs with music or without, so that music starting
/// mid-loop finds it right.
pub struct Conductor {
    /// seconds the sheep has stayed since it arrived
    age: f64,
    /// show seconds a real one, averaged
    rate: Option<f64>,
    /// the bar the morph on its way is to arrive with
    aim: Option<(u32, u16, u16)>,
    /// how the last sheep to arrive came: whether timed to the music, and
    /// how long the one before it had stayed (seconds)
    pub last: (bool, f64),
    stayed: f64,
}

impl Conductor {
    pub fn new() -> Conductor {
        Conductor { age: 0.0, rate: None, aim: None, last: (false, 0.0), stayed: 0.0 }
    }

    /// `dt` real seconds passed in which the show ran `dt_show`.
    pub fn tick(&mut self, dt: f64, dt_show: f64) {
        if dt <= 0.0 {
            return;
        }
        self.age += dt;
        let r = self.rate.get_or_insert(dt_show / dt);
        *r += (dt_show / dt - *r) * (dt / RATE_TAU).min(1.0);
    }

    /// A morph began (one of the conductor's own is given its aim after).
    pub fn left(&mut self) {
        self.stayed = self.age;
        self.aim = None;
    }

    /// A sheep arrived.
    pub fn arrived(&mut self) {
        self.last = (self.aim.is_some(), self.stayed);
        self.age = 0.0;
        self.aim = None;
    }

    pub fn set_aim(&mut self, bar: &ScoreBar) {
        self.aim = Some(bar.key());
    }

    /// The bar to arrive with, if the morph to it is to start now. `speed`:
    /// the speed keys', which the stay goes by.
    pub fn due<'a>(&self, score: &'a [ScoreBar], speed: f64) -> Option<&'a ScoreBar> {
        let morph = LOOP_SECS / self.rate?.max(1e-3);
        // how long the sheep will have stayed for a morph to arrive with `b`
        let stay = |b: &ScoreBar| (self.age + b.at - morph) * speed;
        let cost = |b: &ScoreBar| {
            let s = stay(b);
            let part = match b.grade {
                SECTION => 0.0,
                PHRASE => 0.75,
                0 => 1.2,
                _ => 0.5,
            };
            // (a stay of 24 s, or 9, costs what a phrase of eight does over a section)
            let far = (STAY_MIN - s).max(s - STAY_MAX).max(0.0);
            (s / STAY).ln().abs() + part + far
        };
        let near = score.iter().filter(|b| b.at >= morph / STRETCH && stay(b) >= STAY_LEAST);
        // bars alone only where phrases are too long for the speed
        let best = |least: u8, most: f64| {
            near.clone().filter(|b| b.grade >= least && stay(b) <= most).min_by(|a, b| cost(a).total_cmp(&cost(b)))
        };
        let b = best(PHRASE, STAY_MAX).or_else(|| best(0, STAY_MAX)).or_else(|| best(0, f64::INFINITY))?;
        (b.at <= morph).then_some(b)
    }

    /// How far a morph with `left` show seconds to go runs in this frame, of
    /// `dt` real and `dt_show` show seconds up to now: to arrive with its aim,
    /// else at the show's pace.
    pub fn morph(&self, score: &[ScoreBar], left: f64, dt: f64, dt_show: f64) -> f64 {
        let to = self.aim.and_then(|k| score.iter().find(|b| b.key() == k)).map(|b| b.at + dt);
        match to {
            Some(to) if dt > 0.0 => {
                let step = if to <= dt { left } else { left * dt / to };
                step.clamp(dt_show / STRETCH, dt_show * STRETCH)
            }
            _ => dt_show,
        }
    }
}

/// How the form colours what the music moves.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Accent {
    /// -1 (a break) to 1 (a main section): brighter and livelier
    pub lift: f64,
    /// factors on the beat: for what it moves, and for its flash
    pub push: f64,
    pub flash: f64,
}

impl Accent {
    pub const NONE: Accent = Accent { lift: 0.0, push: 1.0, flash: 1.0 };
}

/// At most this many flashes a second: the least time between two (s).
const FLASH_GAP: f64 = 0.34;
/// The lift takes this long over most of a change (s).
const LIFT_TAU: f64 = 1.5;

pub struct Accents {
    now: Accent,
    beat: f64,
    /// since the last flash let through
    since: f64,
}

impl Accents {
    pub fn new() -> Accents {
        Accents { now: Accent::NONE, beat: 0.0, since: FLASH_GAP }
    }

    /// The accent now, `dt` seconds on (without a score, back to none); `beat`: the beat impulse heard. The
    /// first beat of a bar counts a little more than the others, and flashes
    /// come no closer than `FLASH_GAP` (the first beat's before others').
    pub fn next(&mut self, score: &[ScoreBar], dt: f64, beat: f64) -> Accent {
        let bar = score.iter().rfind(|b| b.at <= 0.0);
        let want = bar.map_or(0.0, |b| {
            let e = (b.energy as f64 - 0.7).clamp(-0.3, 0.3);
            match b.kind {
                MAIN => 0.8 + e * 0.67,
                BREAK => -1.0,
                BUILD => -0.2 + 0.8 * (b.bar as f64 + 1.0) / b.bars.max(1) as f64,
                INTRO => -0.4,
                _ => -0.5,
            }
        });
        self.now.lift += (want - self.now.lift) * (1.0 - (-dt / LIFT_TAU).exp());
        self.since += dt;
        // each beat takes its factors as it sets in, and keeps them
        if beat > self.beat + 0.1 {
            let first = |b: &ScoreBar| -b.at > -0.07 && -b.at < 0.35 * b.beat as f64;
            let one = score.iter().any(first);
            // (none just before the next first beat)
            let soon = score.iter().any(|b| b.at >= 0.07 && b.at < FLASH_GAP);
            let shows = self.since >= FLASH_GAP && (one || !soon);
            self.now.push = if one { 1.2 } else { 0.85 };
            self.now.flash = match (shows, one) {
                (false, _) => 0.0,
                (_, true) => 1.0,
                _ => 0.7,
            };
            if shows {
                self.since = 0.0;
            }
        }
        if score.is_empty() {
            (self.now.push, self.now.flash) = (1.0, 1.0);
            if self.now.lift.abs() < 1e-3 {
                self.now.lift = 0.0;
            }
        }
        self.beat = beat;
        self.now
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::breed::Flock;
    use crate::music::score::composed;
    use crate::sample::{MAXX, PICKN, Sample};
    use crate::show::{Look, Show};

    /// A show with sheep enough queued that the breeder rests.
    fn show(n: usize) -> Show {
        let mut f = Flock::new(5);
        let some: Vec<_> = (0..6).map(|_| f.conceive()).collect();
        Show::new(1, Vec::new(), (0..n).map(|k| some[k % 6].clone()).collect(), (Vec::new(), Vec::new()))
    }

    /// The bars around `t` as the app gets them: of all as played (a video),
    /// or what the player had told `behind` seconds before (live).
    fn around(bars: &[ScoreBar], told: Option<&[Vec<ScoreBar>]>, t: f64) -> Vec<ScoreBar> {
        let made = if told.is_some() { t + 0.1 } else { t };
        let i = bars.partition_point(|b| b.at <= made).saturating_sub(1);
        let from = i.saturating_sub(3);
        let mut v: Vec<ScoreBar> = match told {
            Some(told) => bars[from..=i].iter().chain(&told[i]).copied().collect(),
            None => bars[from..].iter().take(128).copied().collect(),
        };
        v.iter_mut().for_each(|b| b.at -= t);
        v
    }

    /// Something like the show's hurry with the loudness: slow swells, faster
    /// ones and beats.
    fn hurry(t: f64) -> f64 {
        1.0 + 0.6 * (0.5 + 0.25 * (t / 9.0).sin() + 0.15 * (t * 2.1).sin() + 0.1 * (t * 13.0).sin())
    }

    struct Seen {
        /// arrivals: how far off a section or a phrase (s), its grade, how
        /// long the one before stayed, timed or not
        came: Vec<(f64, u8, f64, bool)>,
    }

    fn play(id: usize, seed: u64, secs: f64, live: bool, speed: f64, show: &mut Show) -> Seen {
        let (bars, told) = composed(id, seed, secs + 200.0);
        let (mut t, mut k, mut came) = (0.0, 0u32, Vec::new());
        while t < secs {
            // frames of 1/30 s, now and then one of twice that
            let dt = if k % 97 == 0 { 2.0 / 30.0 } else { 1.0 / 30.0 };
            (t, k) = (t + dt, k + 1);
            let score = around(&bars, live.then_some(&told), t);
            let shown = show.shown;
            show.advance(dt * hurry(t) * speed, dt, speed, &score);
            if show.shown != shown {
                let least = if speed > 1.0 { 0 } else { PHRASE };
                let b = score.iter().filter(|b| b.grade >= least).min_by(|a, b| a.at.abs().total_cmp(&b.at.abs())).expect("bars");
                let (aimed, stayed) = show.arrival();
                came.push((b.at, b.grade, stayed, aimed));
            }
        }
        Seen { came }
    }

    /// The bar set for the conductor: every genre, three seeds, as a video
    /// has the score and as the live show does; no stay under 8 s or over 40.
    #[test]
    fn morphs_arrive_with_the_form() {
        for live in [false, true] {
            let (mut on, mut all, mut sections, mut short, mut long) = (0, 0, 0, 99.0f64, 0.0f64);
            let mut stays = Vec::new();
            for id in 0..crate::music::GENRES.len() {
                let (mut g_on, mut g_all) = (0, 0);
                for seed in 1..=3 {
                    let mut s = show(60);
                    let seen = play(id, seed, 420.0, live, 1.0, &mut s);
                    assert!(seen.came.len() >= 12, "{id} {seed}: only {} sheep", seen.came.len());
                    for &(off, grade, stayed, aimed) in &seen.came {
                        assert!(aimed && (8.0..40.0).contains(&stayed), "genre {id} seed {seed}: stayed {stayed}");
                        g_all += 1;
                        g_on += (off.abs() < 0.1) as u32;
                        sections += (off.abs() < 0.1 && grade == SECTION) as u32;
                        (short, long) = (short.min(stayed), long.max(stayed));
                        stays.push(stayed);
                    }
                }
                println!("live {live} {:12} {g_on} of {g_all}", crate::music::GENRES[id]);
                assert!(g_on as f32 >= 0.9 * g_all as f32, "genre {id}: {g_on} of {g_all}");
                (on, all) = (on + g_on, all + g_all);
            }
            stays.sort_by(f64::total_cmp);
            println!("live {live}: {on} of {all} on time, {sections} with a section; stays {short:.1} to {long:.1} s, median {:.1}", stays[stays.len() / 2]);
        }
    }

    /// The speed keys: still on time (at more than 1x with a bar at least),
    /// and the stays go by the speed.
    #[test]
    fn speeds_arrive_on_time() {
        for speed in [0.5, 2.0, 4.0] {
            let (mut on, mut all) = (0, 0);
            for id in [0, 1, 4, 9, 14, 23] {
                let mut s = show(300);
                for &(off, _, stayed, _) in &play(id, 2, 400.0, true, speed, &mut s).came {
                    all += 1;
                    on += (off.abs() < 0.1) as u32;
                    assert!((8.0..42.0).contains(&(stayed * speed)), "{speed}x genre {id}: stayed {stayed}");
                }
            }
            println!("{speed}x: {on} of {all}");
            assert!(on as f32 >= 0.9 * all as f32, "{speed}x: {on} of {all}");
        }
    }

    /// How far apart two frames' flames are: the coefficients of the xforms
    /// (by their share of the picks), the shares, the camera and the palette.
    fn apart(a: &Sample, b: &Sample) -> f32 {
        let share = |s: &Sample| {
            let mut n = [0.0f32; MAXX];
            s.pick[..PICKN].iter().for_each(|&k| n[k as usize] += 1.0 / PICKN as f32);
            n
        };
        let (na, nb) = (share(a), share(b));
        let mut d = 0.0f32;
        for k in 0..MAXX {
            let c = (0..6).map(|i| (a.xf[k].c[i] - b.xf[k].c[i]).abs()).fold(0.0, f32::max);
            d = d.max((na[k] - nb[k]).abs()).max(na[k].min(nb[k]) * c);
        }
        let cam = (0..7).map(|i| (a.cam[i] - b.cam[i]).abs() / (a.cam[0].abs() + a.cam[1].abs()).max(1.0)).fold(0.0, f32::max);
        let pal = a.pal.iter().zip(&b.pal).map(|(x, y)| (0..3).map(|c| ((x >> (8 * c) & 255) as f32 - (y >> (8 * c) & 255) as f32).abs()).sum::<f32>() / 765.0);
        d.max(cam).max(pal.sum::<f32>() / 256.0)
    }

    /// The largest step between two frames over a show, its morphs' starts
    /// and ends among them; `form`: the frames with a score.
    fn roughest(mut form: impl FnMut(f64, &mut Show) -> Vec<ScoreBar>) -> (f32, u32) {
        let mut s = show(40);
        let (mut last, mut worst) = (None::<Vec<Sample>>, 0.0f32);
        for k in 1..=30 * 180 {
            let t = k as f64 / 30.0;
            let score = form(t, &mut s);
            s.advance(1.0 / 30.0, 1.0 / 30.0, 1.0, &score);
            let mut v = Vec::new();
            s.samples(1, 0.0, 320, 180, &Look::default(), &mut v);
            if let Some(l) = &last {
                worst = worst.max(apart(&l[0], &v[0]));
            }
            last = Some(v);
        }
        (worst, s.shown)
    }

    /// No jump in the motion: with the score, with the music starting and
    /// stopping mid-loop and mid-morph, a frame's step stays about the
    /// largest the show makes on its own clock (a morph a little faster).
    #[test]
    fn motion_has_no_jump() {
        let (plain, n) = roughest(|_, _| Vec::new());
        // (a sheep begins to morph wherever its turn is: as a skip has it)
        let (skips, _) = roughest(|t, s| {
            if (t * 30.0) as u32 % 487 == 0 {
                s.skip();
            }
            Vec::new()
        });
        let (bars, told) = composed(1, 1, 400.0);
        let (with, m) = roughest(|t, _| around(&bars, Some(&told), t));
        let (on_off, _) = roughest(|t, _| if t % 14.6 < 9.1 { around(&bars, None, t) } else { Vec::new() });
        println!("largest step: plain {plain:.4} ({n} sheep), skips {skips:.4}, conducted {with:.4} ({m} sheep), on and off {on_off:.4}");
        let limit = plain * STRETCH as f32 * 1.1;
        assert!(with < limit && on_off < limit);
    }

    /// Asked for, a sheep changes at once whatever the music; the breeder
    /// with nothing ready, the show loops on and takes the next chance; a
    /// piece that breaks off mid-morph lets the morph end at its own pace.
    #[test]
    fn asks_and_gaps() {
        let (bars, _) = composed(1, 1, 400.0);
        let mut s = show(8);
        let run = |s: &mut Show, t0: f64, secs: f64, score: bool| {
            for k in 1..=(secs * 30.0) as u32 {
                let t = t0 + k as f64 / 30.0;
                let v = if score { around(&bars, None, t) } else { Vec::new() };
                s.advance(1.0 / 30.0, 1.0 / 30.0, 1.0, &v);
            }
        };
        run(&mut s, 0.0, 3.0, true);
        s.skip();
        assert!(s.status().edge.is_some());
        run(&mut s, 3.0, LOOP_SECS + 0.05, true);
        assert!(s.shown == 2 && s.arrival().0 == false);
        s.back();
        assert!(s.status().edge.is_some());
        run(&mut s, 9.0, LOOP_SECS + 0.05, true);
        assert_eq!((s.shown, s.place()), (3, (1, 2)));
        // forward again by itself, timed, through the history
        run(&mut s, 15.0, 50.0, true);
        assert!(s.arrival().0 && s.shown >= 4);
        // the music gone mid-morph
        let mut t = 65.0;
        while s.status().edge.is_none() {
            run(&mut s, t, 0.034, true);
            t += 1.0 / 30.0;
        }
        let n = s.shown;
        run(&mut s, t, LOOP_SECS + 0.05, false);
        assert_eq!(s.shown, n + 1);
        // and the fixed clock from there: two loops, a morph
        run(&mut s, t, 3.0 * LOOP_SECS + 0.1, false);
        assert_eq!(s.shown, n + 2);
        // nothing ready: a due morph that cannot start leaves the loop running
        let mut c = Conductor::new();
        let turn = 1.0 / 30.0;
        let mut started = Vec::new();
        for k in 1..3000 {
            let t = k as f64 * turn;
            c.tick(turn, turn);
            if c.due(&around(&bars, None, t), 1.0).is_some() {
                started.push(t);
            }
        }
        assert!(started.len() > 2 && started.last().is_some_and(|&t| t > 60.0));
    }

    /// The accents: flashes never closer than FLASH_GAP nor stronger than
    /// the beats heard, the first beat's stronger than the others', the lift
    /// slow; none without a score.
    #[test]
    fn accents_are_small_and_never_flicker() {
        for id in 0..crate::music::GENRES.len() {
            let (bars, _) = composed(id, 1, 200.0);
            let mut a = Accents::new();
            let (mut last, mut before, mut lift) = (-1.0, 0.0, 0.0);
            let (mut one, mut others) = (0, 0);
            for k in 0..6000 {
                let t = k as f64 / 30.0;
                // a beat heard on every eighth, some 30 ms late
                let i = bars.partition_point(|b| b.at <= t - 0.03).saturating_sub(1);
                let since = ((t - 0.03 - bars[i].at) % (bars[i].beat as f64 / 2.0)).max(0.0);
                let beat = (-since / 0.05).exp();
                let x = a.next(&around(&bars, None, t), 1.0 / 30.0, beat);
                assert!((0.0..=1.0).contains(&x.flash) && (0.8..=1.25).contains(&x.push));
                assert!((x.lift - lift).abs() < 0.05, "genre {id}: a step of {}", x.lift - lift);
                lift = x.lift;
                if beat > before + 0.1 && x.flash > 0.0 {
                    assert!(t - last >= FLASH_GAP - 1e-6, "genre {id}: flashes {} s apart", t - last);
                    last = t;
                    if x.push > 1.0 { one += 1 } else { others += 1 }
                }
                before = beat;
            }
            assert!(one > 20 && (others > 0 || bars[0].len < 1.5), "genre {id}: {one} {others}");
        }
        let mut a = Accents::new();
        for k in 0..100 {
            assert_eq!(a.next(&[], 0.03, (k % 10) as f64 / 10.0), Accent { lift: 0.0, push: 1.0, flash: 1.0 });
        }
    }
}
