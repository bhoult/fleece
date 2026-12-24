//! Each genre's and style's own loudness, and the gain that brings them
//! together. The leveller takes out half of a level's error and knows nothing
//! of how loud a sound is heard (a bass and a flute at one RMS are not one
//! loudness), so by itself it left the genres 6 LU apart.

use super::*;

/// Integrated loudness (LUFS, EBU R128) of the first 90 s as the leveller
/// leaves it, by genre and style (the end of the piece's name in the log;
/// "": any other): the mean of a style's pieces among 22 seeds a genre, on the
/// recorded instruments. Pieces of one style lie within about a LU of it.
const LEVELS: &[(usize, &str, f32)] = &[
    (AMBIENT, "", -12.7),
    (TECHNO, "", -13.3),
    (SYNTHWAVE, "", -13.2),
    (LOFI, "", -13.8),
    (POLKA, "", -12.1),
    (TAVERN, "slip jig", -12.2),
    (TAVERN, "ballad", -12.0),
    (TAVERN, "reel", -11.9),
    (TAVERN, "3/4", -11.5),
    (TAVERN, "jig", -11.5),
    (TAVERN, "", -11.8),
    (SKA, "third wave", -10.4),
    (SKA, "first wave", -11.9),
    (SKA, "2-tone", -11.7),
    (SKA, "", -11.1),
    (MARIACHI, "ranchera polkeada", -11.8),
    (MARIACHI, "ranchera valseada", -11.4),
    (MARIACHI, "son jalisciense", -11.3),
    (MARIACHI, "bolero ranchero", -12.3),
    (MARIACHI, "huapango", -11.4),
    (MARIACHI, "", -11.6),
    (INDONESIAN, "gong kebyar", -11.1),
    (INDONESIAN, "ketawang", -12.4),
    (INDONESIAN, "lancaran", -11.8),
    (INDONESIAN, "ladrang", -13.1),
    (INDONESIAN, "", -11.8),
    (STARCONFLICT, "dark march", -14.5),
    (STARCONFLICT, "battle", -12.5),
    (STARCONFLICT, "march", -14.9),
    (STARCONFLICT, "", -14.2),
    (CELTIC, "slow air", -13.9),
    (CELTIC, "hornpipe", -12.6),
    (CELTIC, "planxty", -12.5),
    (CELTIC, "polka", -11.1),
    (CELTIC, "slide", -11.2),
    (CELTIC, "reel", -11.7),
    (CELTIC, "jig", -10.7),
    (CELTIC, "", -11.8),
    (WESTERN, "gallop", -12.1),
    (WESTERN, "lament", -16.5),
    (WESTERN, "duel", -13.4),
    (WESTERN, "", -13.8),
    (CLASSICAL, "baroque", -14.3),
    (CLASSICAL, "minuet", -14.6),
    (CLASSICAL, "sonata", -14.9),
    (CLASSICAL, "", -14.6),
    (ORCHESTRA, "symphony", -15.2),
    (ORCHESTRA, "adagio", -15.4),
    (ORCHESTRA, "waltz", -16.5),
    (ORCHESTRA, "", -15.6),
    (ROCK, "hard rock", -14.1),
    (ROCK, "anthem", -14.0),
    (ROCK, "blues", -13.6),
    (ROCK, "", -13.9),
    (SIXTIES, "beat", -12.9),
    (SIXTIES, "surf", -12.7),
    (SIXTIES, "soul", -13.3),
    (SIXTIES, "", -13.0),
    (SEVENTIES, "soft rock", -14.3),
    (SEVENTIES, "disco", -12.8),
    (SEVENTIES, "funk", -12.3),
    (SEVENTIES, "", -12.9),
    (EIGHTIES, "power ballad", -14.9),
    (EIGHTIES, "synth-pop", -13.7),
    (EIGHTIES, "new wave", -12.2),
    (EIGHTIES, "", -13.8),
    (NINETIES, "eurodance", -12.0),
    (NINETIES, "slow jam", -12.6),
    (NINETIES, "grunge", -15.1),
    (NINETIES, "", -14.0),
    (NOUGHTIES, "electro-pop", -12.5),
    (NOUGHTIES, "pop-punk", -13.8),
    (NOUGHTIES, "r&b", -11.8),
    (NOUGHTIES, "", -12.8),
    (TENS, "tropical house", -14.2),
    (TENS, "folk stomp", -13.1),
    (TENS, "big room", -12.0),
    (TENS, "trap-pop", -11.9),
    (TENS, "", -12.9),
    (TWENTIES, "afrobeats", -12.4),
    (TWENTIES, "amapiano", -13.2),
    (TWENTIES, "nu-disco", -13.7),
    (TWENTIES, "", -13.3),
    (KENYAN, "nyatiti", -12.5),
    (KENYAN, "benga", -13.6),
    (KENYAN, "rumba", -12.6),
    (KENYAN, "", -12.9),
    (YOGA, "meditation", -15.6),
    (YOGA, "kirtan", -13.3),
    (YOGA, "flow", -14.7),
    (YOGA, "", -14.9),
    (ELEVATOR, "bossa nova", -14.4),
    (ELEVATOR, "smooth", -15.1),
    (ELEVATOR, "lounge", -16.5),
    (ELEVATOR, "", -15.4),
    (CORPORATE, "uplifting", -13.4),
    (CORPORATE, "acoustic", -14.8),
    (CORPORATE, "tech", -11.5),
    (CORPORATE, "", -13.0),
    (WORSHIP, "worship anthem", -14.2),
    (WORSHIP, "worship ballad", -15.6),
    (WORSHIP, "hymn", -14.8),
    (WORSHIP, "", -14.9),
    (PRAISE, "gospel", -13.3),
    (PRAISE, "praise", -13.4),
    (PRAISE, "", -13.4),
];

/// The same of the mixes (their leveller is more thorough, and another
/// genre drums): by the genre that writes, over a dozen drummers each (342
/// pieces). Of the drummers only two are far from the rest.
const MIXED: [f32; NG] = [
    -12.6, // AMBIENT
    -13.6, // TECHNO
    -13.4, // SYNTHWAVE
    -12.8, // LOFI
    -12.4, // POLKA
    -11.4, // TAVERN
    -11.8, // SKA
    -11.1, // MARIACHI
    -11.6, // INDONESIAN
    -14.2, // STARCONFLICT
    -11.2, // CELTIC
    -14.0, // WESTERN
    -13.0, // CLASSICAL
    -13.4, // ORCHESTRA
    -13.0, // ROCK
    -12.6, // SIXTIES
    -12.4, // SEVENTIES
    -13.0, // EIGHTIES
    -13.1, // NINETIES
    -12.5, // NOUGHTIES
    -12.5, // TENS
    -12.9, // TWENTIES
    -12.7, // KENYAN
    -12.9, // YOGA
    -13.7, // ELEVATOR
    -13.2, // CORPORATE
    -13.0, // WORSHIP
    -12.7, // PRAISE
];

/// Where they are brought (LUFS).
const LOUD: f32 = -14.0;

/// The gain for a piece of `genre` called `style` in the log, drummed by
/// `guest` if a mix: a loud one all the way down to `LOUD`; a quiet one four
/// fifths of the way up, 2 dB at the most (it keeps a little of its quiet, and
/// its peaks stay off the limiter).
pub(super) fn out_gain(genre: usize, guest: Option<usize>, style: &str) -> f32 {
    let at = match guest {
        Some(LOFI) => MIXED[genre] - 1.5,
        Some(CELTIC) => MIXED[genre] - 0.7,
        Some(_) => MIXED[genre],
        None => LEVELS.iter().find(|l| l.0 == genre && style.ends_with(l.1)).map_or(LOUD, |l| l.2),
    };
    let db = LOUD - at;
    10f32.powf(if db > 0.0 { (0.8 * db).min(2.0) } else { db } / 20.0)
}

/// Where the leveller's gain settles, by genre (the mean from 25 s to two
/// minutes of 6 seeds). Started at 1 it left western 3.6 dB loud and an
/// orchestra 4.6 dB quiet for the first ten seconds, after each switch and
/// skip too.
const SETTLED: [f32; NG] = [
    0.91, 1.08, 1.04, 1.01, 1.17, 1.21, 0.94, 1.16, 1.24, 0.82, 1.11, 0.66, 1.47, 1.69, //
    1.24, 1.13, 1.22, 1.18, 1.11, 1.18, 1.13, 1.06, 1.15, 1.34, 1.31, 1.15, 1.42, 1.18,
];
/// The same of the mixes, by the genre that writes and, on top, the one that
/// drums (every mix once: within 1.1 dB of it, against 2.8 dB from 1).
const SETTLED_MIXED: [f32; NG] = [
    0.78, 1.74, 1.41, 1.12, 1.23, 1.15, 0.97, 1.14, 1.07, 0.74, 1.07, 0.61, 1.25, 1.68, //
    1.31, 1.18, 1.27, 1.29, 1.10, 1.08, 1.07, 1.13, 1.26, 1.16, 1.46, 1.08, 1.44, 1.22,
];
const SETTLED_DRUMMED: [f32; NG] = [
    1.12, 0.62, 0.79, 0.77, 1.09, 1.02, 0.93, 1.11, 0.90, 1.18, 1.10, 1.16, 1.16, 1.15, //
    1.10, 0.96, 1.01, 0.99, 0.89, 1.00, 0.95, 1.03, 0.99, 1.13, 1.01, 1.02, 1.07, 1.03,
];

/// The gain the leveller is to start at for `genre`, drummed by `guest` if a mix.
pub(super) fn settled(genre: usize, guest: Option<usize>) -> f32 {
    guest.map_or(SETTLED[genre], |g| SETTLED_MIXED[genre] * SETTLED_DRUMMED[g])
}
