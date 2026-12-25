//! One frame on both processors. The CPU workers and the GPU run the chaos
//! game on the same time samples at once; at the next frame's start the
//! workers move to the new samples (and the other CPU histogram), and the
//! finished frame's two histograms are merged, tone-mapped and shown while
//! the GPU starts on the new one. The picture is one frame behind.

use crate::cpu::{self, Job, Pool};
use crate::gpu::{Gpu, ITERS, Tone, WALKERS};
use crate::sample::Sample;
use std::time::{Duration, Instant};

/// What went into a finished frame.
#[derive(Clone, Copy, Debug, Default)]
pub struct Stats {
    pub gpu_iters: u64,
    pub cpu_iters: u64,
    /// seconds the frame was being iterated (both sides)
    pub secs: f64,
    /// GPU milliseconds for its iterations (from timer queries, a few frames old)
    pub gpu_ms: f32,
}

struct Pending {
    tone: Tone,
    /// pixels per unit squared, for the density scale
    ppu2: f32,
    gpu_iters: u64,
    /// merged already, with the frame's earlier parts
    cpu_iters: u64,
    /// a frame merged in parts: how much of the ones before it kept
    begun: Option<f32>,
    started: Instant,
    /// the first frame after a cut: it replaces what was there
    reset: bool,
}

/// The most rounds between two merges for this sample in a `w` x `h`
/// histogram. A bucket's colour sums hold 16.8 million points at full colour,
/// just over a round's. How many of them the fullest bucket gets differs a
/// thousandfold between sheep (at 1280x720 half of them put under 0.1 % there,
/// one in a hundred over 12 %), so a few points are thrown to see; half of
/// what would then fit is taken.
fn safe_rounds(s: &Sample, w: u32, h: u32) -> f32 {
    const N: usize = 1 << 15;
    let mut pts = Vec::with_capacity(N);
    cpu::sample_points(s, N, 0x5afe, &mut pts);
    let c = &s.cam;
    let mut at: Vec<u32> = pts
        .iter()
        .map(|p| (c[0] * p[0] + c[1] * p[1] + c[2], c[4] * p[0] + c[5] * p[1] + c[6]))
        .filter(|&(x, y)| x >= 0.0 && y >= 0.0 && x < w as f32 && y < h as f32)
        .map(|(x, y)| y as u32 * w + x as u32)
        .collect();
    at.sort_unstable();
    let most = at.chunk_by(|a, b| a == b).map(<[u32]>::len).max().unwrap_or(1);
    let round = WALKERS as f32 * ITERS as f32;
    let fits = (u32::MAX / 255) as f32 / round;
    // (all of a round's points fit one bucket)
    (0.5 * fits * N as f32 / most as f32).floor().max(1.0)
}

pub struct Renderer {
    pub gpu: Gpu,
    pub pool: Option<Pool>,
    epoch: u64,
    /// the CPU histogram the workers fill, and whether they have since it was
    /// last merged
    cur: usize,
    filled: bool,
    /// the other one, waiting to be merged, and the epoch every worker must
    /// have moved on to first: on a loaded machine one can be descheduled in
    /// the middle of a batch. Merging under it could split a point's sum from
    /// its carry; till it is out the others go on filling `cur`
    held: Option<(usize, u64)>,
    /// iterations in each, not merged yet
    owed: [u64; 2],
    /// Gpu::sized when these were last looked at: histograms made since then
    /// owe nothing
    sized: u32,
    /// a cut whose frame had nothing to show: the next one replaces the picture
    cut_due: bool,
    pending: Option<Pending>,
    /// accumulated iterations behind the acc texture (progressive mode)
    total: f64,
    pub use_gpu: bool,
    pub use_cpu: bool,
    pub last: Stats,
    /// frame blending: how much of the frames before stays in this one (0:
    /// none; a cut always starts afresh, a refining still keeps all)
    pub decay: f32,
    /// merge a frame of more than `safe_rounds` in parts (not while a still
    /// refines: whether a frame joins the ones before it shows only at the
    /// next step)
    pub in_parts: bool,
}

impl Renderer {
    pub fn new(gpu: Gpu, workers: usize) -> Renderer {
        let pool = (workers > 0).then(|| Pool::new(workers));
        Renderer {
            sized: gpu.sized,
            gpu,
            use_cpu: pool.is_some(),
            pool,
            epoch: 0,
            cur: 0,
            filled: false,
            held: None,
            owed: [0; 2],
            cut_due: false,
            pending: None,
            total: 0.0,
            use_gpu: true,
            last: Stats::default(),
            decay: 0.0,
            in_parts: false,
        }
    }

    pub fn workers(&self) -> usize {
        self.pool.as_ref().map_or(0, |p| p.workers)
    }

    /// Starts frame n+1 on `samples` and finishes frame n into the output
    /// texture: `rounds` of iterate on the GPU, and `keep` adds frame n to what
    /// is already there (a still that refines). `reset` scatters every walker
    /// (a cut, not a morph).
    /// Returns the finished frame's stats, if there was one.
    pub fn step(&mut self, samples: &[Sample], tone: Tone, ppu2: f32, rounds: f32, keep: bool, reset: bool) -> Option<Stats> {
        if self.sized != self.gpu.sized {
            self.sized = self.gpu.sized;
            (self.held, self.filled, self.owed) = (None, false, [0; 2]);
        }
        // 1. the workers move to the new samples and the other histogram
        let ready = self.turn(samples, self.pending.is_some(), reset);
        // 2. finish the previous frame
        let done = self.close(ready, keep);
        if done.is_none() {
            // a fresh start (or after a resize): nothing behind acc yet
            self.gpu.clear_hist();
            self.total = 0.0;
        }
        // 3. the GPU starts the new frame
        if reset {
            self.gpu.reset_walkers(self.epoch as u32 ^ 0x5eed_1234);
        }
        self.gpu.upload(samples);
        let mut p = Pending { tone, ppu2, gpu_iters: 0, cpu_iters: 0, begun: None, started: Instant::now(), reset };
        if self.use_gpu && rounds > 0.0 {
            // more than a bucket's sums may hold: all but the last of it is
            // merged as it goes, the CPU's share with it
            let mut left = rounds;
            let safe = if self.in_parts && rounds > 1.0 { safe_rounds(&samples[samples.len() / 2], self.gpu.bw, self.gpu.bh) } else { rounds };
            while left > safe {
                p.gpu_iters += self.gpu.iterate(safe);
                left -= safe;
                self.gpu.finish();
                let cpu = self.turn(samples, true, false);
                p.cpu_iters += cpu.map_or(0, |h| std::mem::take(&mut self.owed[h]));
                let decay = match p.begun {
                    Some(_) => 1.0,
                    None => {
                        let cut = std::mem::take(&mut self.cut_due) || reset;
                        *p.begun.insert(if cut { 0.0 } else { self.decay })
                    }
                };
                self.gpu.merge(cpu, decay);
            }
            p.gpu_iters += self.gpu.iterate(left);
        }
        self.pending = Some(p);
        done
    }

    /// Hands the workers `samples`, and with `swap` the other histogram;
    /// returns the one they have all left, if there is one to merge.
    fn turn(&mut self, samples: &[Sample], swap: bool, reset: bool) -> Option<usize> {
        self.epoch += 1;
        let pool = self.pool.as_ref()?;
        let before = self.cur;
        if self.held.is_none() && self.filled && swap {
            self.held = Some((self.cur, self.epoch));
            self.cur ^= 1;
            self.filled = false;
        }
        if self.use_cpu {
            self.gpu.wait_cpu_hist(self.cur);
            let job = Job {
                epoch: self.epoch,
                tables: samples.iter().map(cpu::Table::new).collect(),
                hist: self.gpu.cpu_hist(self.cur),
                reset,
            };
            pool.publish(Some(job));
            self.filled = true;
        } else {
            pool.publish(None);
        }
        self.owed[before] += pool.switched(self.epoch);
        match self.held {
            Some((h, epoch)) if swap && pool.passed(epoch) => {
                self.held = None;
                Some(h)
            }
            _ => None,
        }
    }

    /// Merges (with CPU histogram `cpu`, if one is ready) and tone-maps the
    /// pending frame.
    fn close(&mut self, cpu: Option<usize>, keep: bool) -> Option<Stats> {
        let p = self.pending.take()?;
        // nothing to show yet (the CPU alone, and a worker late): the picture stays
        if p.gpu_iters + p.cpu_iters == 0 && cpu.is_none() && self.held.is_some() {
            self.cut_due |= p.reset;
            return Some(self.last);
        }
        let cpu_iters = p.cpu_iters + cpu.map_or(0, |h| std::mem::take(&mut self.owed[h]));
        // (a frame merged in parts has settled this with its first)
        let decay = match p.begun {
            Some(d) => d,
            None if std::mem::take(&mut self.cut_due) || p.reset => 0.0,
            None if keep => 1.0,
            None => self.decay,
        };
        let iters = p.gpu_iters as f64 + cpu_iters as f64;
        // the iterations behind acc, for the density: they fade with it
        self.total = self.total * decay as f64 + iters;
        self.gpu.merge(cpu, if p.begun.is_some() { 1.0 } else { decay });
        let mut tone = p.tone;
        tone.density = (p.ppu2 as f64 / self.total.max(1.0)) as f32;
        self.gpu.tone(&tone);
        let s = Stats {
            gpu_iters: p.gpu_iters,
            cpu_iters,
            secs: p.started.elapsed().as_secs_f64(),
            gpu_ms: self.gpu.last_ms.map_or(0.0, |(ms, _)| ms),
        };
        self.last = s;
        Some(s)
    }

    /// Finishes the pending frame without starting another (the workers stop).
    pub fn finish(&mut self, keep: bool) -> Option<Stats> {
        self.finish_in(keep, Duration::from_secs(2))
    }

    /// The same, waiting at most this long for the workers.
    fn finish_in(&mut self, keep: bool, most: Duration) -> Option<Stats> {
        self.epoch += 1;
        let mut ready = None;
        if let Some(pool) = &self.pool {
            pool.drain(most);
            self.owed[self.cur] += pool.switched(self.epoch);
            if self.pending.is_some() && pool.passed(u64::MAX) {
                // one that waited goes first; `cur` then with the next frame
                ready = match self.held.take() {
                    Some((h, _)) => Some(h),
                    None if std::mem::take(&mut self.filled) => Some(self.cur),
                    None => None,
                };
            }
        }
        self.close(ready, keep)
    }

    /// Finishes the pending frame and stops the workers, before a resize. One
    /// that is off the CPU is not waited for: Gpu keeps the histogram it is in
    /// until it is out.
    pub fn quiesce(&mut self) {
        self.finish_in(false, Duration::from_millis(50));
    }

    /// Stops the workers (for good, or until the next `step`).
    pub fn idle(&mut self) {
        if let Some(p) = &self.pool {
            p.publish(None);
        }
    }

    pub fn total_iters(&self) -> f64 {
        self.total
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::genome::{Genome, Xform};

    #[test]
    fn the_fullest_bucket_sets_the_rounds() {
        // so many dots that each get the same share of the points
        let dots = |n: usize, opacity: f32| {
            let mut g = Genome::empty();
            g.xforms = (0..n).map(|k| Xform { weight: 1.0, opacity, c: [[0.0; 2], [0.0; 2], [k as f32 * 0.1 - 0.75, 0.0]], ..Xform::new() }).collect();
            let mut s = Box::new(Sample::default());
            g.sample(0.0, 320, 180, &mut s);
            safe_rounds(&s, 320, 180)
        };
        assert_eq!(dots(1, 1.0), 1.0);
        assert!((6.0..=8.0).contains(&dots(16, 1.0)), "{}", dots(16, 1.0));
        assert!((24.0..=34.0).contains(&dots(16, 0.25)), "{}", dots(16, 0.25));
        // nothing to see: no need of parts
        assert!(dots(16, 0.0) > 10_000.0);
    }
}
