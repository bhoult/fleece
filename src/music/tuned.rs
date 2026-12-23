//! Some genres' mixes as an optimiser turned them from the music as written,
//! to sound more like the genre's real recordings (`Opts::tuned`).
//!
//! From musicbox (tools/tune, 2026-10-31): CMA-ES against music taggers, each
//! setting kept only where whole songs held out of the search came closer to
//! the recordings and the other judges held. That was before the recorded kit,
//! basses and guitars. Measured again with them (six seeds each, 150 s),
//! ambient's, ska's and starconflict's still bring the balance of low and high
//! toward the recordings' (ska's loudness and starconflict's width too).
//! Techno's and lo-fi's now come out darker than
//! as written, away from them, and gamelan's no nearer (and swung, which
//! gamelan is not): those three play as written.
//!
//! A genre's settings, in order: the level of each channel (dB: kick, snare,
//! hat, perc, cym, bass, pad, arp, lead, bell, keys, drone, fx); the master's
//! low and high shelves (dB, added to the genre's own); the reverb's send
//! (times); the tempo (times); the swing (16ths, added); how late hits come
//! (times); how wide each channel's stereo is spread (times).

pub const NKNOBS: usize = 20;
pub const K_TILT_LO: usize = 13;
pub const K_TILT_HI: usize = 14;
pub const K_REVERB: usize = 15;
pub const K_TEMPO: usize = 16;
pub const K_SWING: usize = 17;
pub const K_HUMAN: usize = 18;
pub const K_SPREAD: usize = 19;

/// Each genre's settings, by its number (None: as written).
pub const TUNED: [Option<[f32; NKNOBS]>; 12] = [
    // ambient
    Some([
        2.16, 0.00, -3.56, -0.84, 0.00, 0.56, 2.18, -4.06, 0.49, -2.64, 0.00, -2.44, 2.70, 1.64, -0.07, 1.16, 1.03,
        0.00, 0.70, 1.29,
    ]),
    None, // techno
    None, // synthwave
    None, // lo-fi
    None, // polka
    None, // tavern
    // ska
    Some([
        -0.76, -1.81, 0.18, 1.45, 0.25, 3.88, 0.30, 0.61, 1.88, 2.81, -2.97, 6.00, 1.93, 2.24, 1.64, 1.00, 1.09, 0.02,
        0.49, 0.65,
    ]),
    None, // mariachi
    None, // gamelan
    // starconflict
    Some([
        -2.39, 0.47, 1.73, 0.00, 2.62, -2.74, 6.00, -0.14, -3.51, -0.66, -0.18, -0.04, 0.00, -0.61, -0.62, 1.17, 0.97,
        0.00, 1.02, 1.38,
    ]),
    None, // celtic
    None, // western
];
