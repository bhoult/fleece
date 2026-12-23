//! Each genre's and style's own loudness, and the gain that brings them
//! together. The leveller takes out half of a level's error and knows nothing
//! of how loud a sound is heard (a bass and a flute at one RMS are not one
//! loudness), so by itself it left the genres 6 LU apart.

use super::*;

/// Integrated loudness (LUFS, EBU R128) of the first 90 s as the leveller
/// leaves it, by genre and style (the end of the piece's name in the log;
/// "": any other): the mean of a style's pieces among 14 seeds a genre, on the
/// recorded instruments. Pieces of one style lie within about a LU of it.
const LEVELS: &[(usize, &str, f32)] = &[
    (AMBIENT, "", -12.6),
    (TECHNO, "", -13.3),
    (SYNTHWAVE, "", -13.3),
    (LOFI, "", -13.8),
    (POLKA, "", -12.2),
    (TAVERN, "slip jig", -12.7),
    (TAVERN, "ballad", -12.0),
    (TAVERN, "reel", -11.9),
    (TAVERN, "3/4", -11.5),
    (TAVERN, "jig", -11.1),
    (TAVERN, "", -11.7),
    (SKA, "third wave", -10.5),
    (SKA, "first wave", -11.9),
    (SKA, "2-tone", -11.7),
    (SKA, "", -10.9),
    (MARIACHI, "ranchera polkeada", -11.9),
    (MARIACHI, "son jalisciense", -11.3),
    (MARIACHI, "bolero ranchero", -12.3),
    (MARIACHI, "huapango", -11.5),
    (MARIACHI, "", -11.7),
    (INDONESIAN, "gong kebyar", -11.2),
    (INDONESIAN, "ketawang", -12.5),
    (INDONESIAN, "lancaran", -11.9),
    (INDONESIAN, "ladrang", -13.1),
    (INDONESIAN, "", -11.9),
    (STARCONFLICT, "dark march", -14.4),
    (STARCONFLICT, "battle", -12.5),
    (STARCONFLICT, "march", -14.8),
    (STARCONFLICT, "", -13.9),
    (CELTIC, "slow air", -13.9),
    (CELTIC, "hornpipe", -12.6),
    (CELTIC, "polka", -11.1),
    (CELTIC, "slide", -11.3),
    (CELTIC, "reel", -11.8),
    (CELTIC, "jig", -10.8),
    (CELTIC, "", -11.8),
    (WESTERN, "gallop", -12.1),
    (WESTERN, "lament", -16.1),
    (WESTERN, "duel", -13.3),
    (WESTERN, "", -13.2),
    (CLASSICAL, "baroque", -14.5),
    (CLASSICAL, "minuet", -14.7),
    (CLASSICAL, "sonata", -14.8),
    (CLASSICAL, "", -14.7),
    (ORCHESTRA, "symphony", -15.3),
    (ORCHESTRA, "adagio", -15.2),
    (ORCHESTRA, "waltz", -16.5),
    (ORCHESTRA, "", -15.8),
    (ROCK, "hard rock", -14.0),
    (ROCK, "anthem", -14.1),
    (ROCK, "blues", -13.8),
    (ROCK, "", -14.0),
    (SIXTIES, "beat", -12.9),
    (SIXTIES, "surf", -12.6),
    (SIXTIES, "soul", -13.2),
    (SIXTIES, "", -12.9),
    (SEVENTIES, "soft rock", -14.6),
    (SEVENTIES, "disco", -12.9),
    (SEVENTIES, "funk", -12.3),
    (SEVENTIES, "", -13.1),
    (EIGHTIES, "power ballad", -14.9),
    (EIGHTIES, "synth-pop", -13.8),
    (EIGHTIES, "new wave", -12.4),
    (EIGHTIES, "", -14.1),
    (NINETIES, "eurodance", -11.9),
    (NINETIES, "slow jam", -12.7),
    (NINETIES, "grunge", -15.2),
    (NINETIES, "", -14.2),
    (NOUGHTIES, "electro-pop", -12.5),
    (NOUGHTIES, "pop-punk", -14.0),
    (NOUGHTIES, "r&b", -11.7),
    (NOUGHTIES, "", -12.5),
    (TENS, "tropical house", -14.2),
    (TENS, "folk stomp", -12.8),
    (TENS, "big room", -12.0),
    (TENS, "trap-pop", -12.0),
    (TENS, "", -13.0),
    (TWENTIES, "afrobeats", -12.4),
    (TWENTIES, "amapiano", -13.2),
    (TWENTIES, "nu-disco", -14.0),
    (TWENTIES, "", -13.3),
    (KENYAN, "nyatiti", -12.5),
    (KENYAN, "benga", -13.5),
    (KENYAN, "rumba", -12.6),
    (KENYAN, "", -12.9),
    (YOGA, "meditation", -16.0),
    (YOGA, "kirtan", -13.3),
    (YOGA, "flow", -14.7),
    (YOGA, "", -15.2),
    (ELEVATOR, "bossa nova", -14.3),
    (ELEVATOR, "smooth", -15.1),
    (ELEVATOR, "lounge", -16.6),
    (ELEVATOR, "", -15.0),
    (CORPORATE, "uplifting", -13.5),
    (CORPORATE, "acoustic", -14.9),
    (CORPORATE, "tech", -11.8),
    (CORPORATE, "", -13.2),
    (WORSHIP, "worship anthem", -14.1),
    (WORSHIP, "worship ballad", -15.6),
    (WORSHIP, "hymn", -14.8),
    (WORSHIP, "", -14.7),
    (PRAISE, "gospel", -13.3),
    (PRAISE, "praise", -13.3),
    (PRAISE, "", -13.3),
];

/// Where they are brought (LUFS).
const LOUD: f32 = -14.0;

/// The gain for a piece of `genre` called `style` in the log: a loud one all
/// the way down to `LOUD`; a quiet one four fifths of the way up, 2 dB at the
/// most (it keeps a little of its quiet, and its peaks stay off the limiter).
pub(super) fn out_gain(genre: usize, style: &str) -> f32 {
    let at = LEVELS.iter().find(|l| l.0 == genre && style.ends_with(l.1)).map_or(LOUD, |l| l.2);
    let db = LOUD - at;
    10f32.powf(if db > 0.0 { (0.8 * db).min(2.0) } else { db } / 20.0)
}
