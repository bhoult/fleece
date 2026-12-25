//! What the interface offers and where its cards go: the bar of everyday
//! controls, the panel of all the others (/), the genres, what each control
//! says it does, and the places of the cards on the window. All of it is made
//! from a `State`, so the tests can lay out any window without one.

use crate::app::{Fx, LOADS};
use crate::hud::{self, Icon, Item, Line, button_code};
use crate::music::GENRES;

/// The interface's cards: what plays, how it runs, the bar, what the control
/// under the mouse does, a note, the recording, the panel over the bar (the
/// other controls, or the genres), the sheep shown lately.
pub const TITLE: usize = 0;
pub const STATS: usize = 1;
pub const BAR: usize = 2;
pub const TIP: usize = 3;
pub const NOTE: usize = 4;
pub const REC: usize = 5;
pub const PANEL: usize = 6;
pub const STRIP: usize = 7;
pub const CARDS: usize = 8;

/// The key that shows all the controls, and puts them away.
pub const MORE: char = '/';

/// The picture's size as it was chosen.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Size {
    Auto,
    Es,
    Lines(u32),
    Other,
}

/// What the controls show.
#[derive(Clone, Debug)]
pub struct State {
    pub paused: bool,
    pub speed: f64,
    /// the votes the sheep on screen has
    pub rating: i32,
    pub mutating: bool,
    pub recording: bool,
    pub fullscreen: bool,
    pub pinned: bool,
    /// the panel of all controls is up
    pub more: bool,
    pub fx: Fx,
    pub classic: bool,
    /// the genre playing (or about to), and the one drumming for it
    pub music: Option<usize>,
    pub drummer: Option<usize>,
    /// the music's volume (None: muted)
    pub volume: Option<f32>,
    pub size: Size,
    pub supersample: u32,
    pub supersample_auto: bool,
    pub blur: bool,
    pub gpu: bool,
    pub cpu: bool,
    pub credit: bool,
    pub load: u8,
    pub optimizing: bool,
    pub hz: f64,
}

/// A genre as the interface writes it.
pub fn genre(g: usize) -> String {
    let s = GENRES[g];
    s[..1].to_string() + &s[1..].to_lowercase()
}

/// The everyday controls, in groups. An action's label is what a click does.
pub fn bar(s: &State) -> Vec<Vec<Item>> {
    let (play, record, full) = (
        if s.paused { ("Play", Icon::Play) } else { ("Pause", Icon::Pause) },
        if s.recording { ("Stop recording", Icon::Stop) } else { ("Record", Icon::Record) },
        if s.fullscreen { ("Leave fullscreen", Icon::Leave) } else { ("Fullscreen", Icon::Full) },
    );
    let mut sound = vec![match s.music {
        Some(g) => Item::new("Music", 'n').set(true, genre(g)).icon(Icon::Music).main(),
        None => Item::new("Play music", 'n').icon(Icon::Music).main(),
    }];
    if s.music.is_some() {
        sound.push(Item::new("Next song", 'y').icon(Icon::Another));
        sound.push(match s.volume {
            Some(v) => Item::new("Volume", hud::VOLUME).value(format!("{:.0}%", v * 100.0)).icon(Icon::Speaker),
            None => Item::new("Volume", hud::VOLUME).value("muted").icon(Icon::Muted),
        });
    }
    let voted = |up: bool| if (s.rating > 0) == up && s.rating != 0 { format!("{:+}", s.rating) } else { String::new() };
    vec![
        vec![
            Item::new("Previous", '<').icon(Icon::Previous).bare(),
            Item::new(play.0, 'p').icon(play.1).lit(s.paused),
            Item::new("Next", '>').icon(Icon::Next),
        ],
        vec![
            Item::new("Like", '^').icon(Icon::Up).value(voted(true)).lit(s.rating > 0),
            Item::new("Dislike", '_').icon(Icon::Down).value(voted(false)).lit(s.rating < 0),
        ],
        sound,
        vec![
            Item::new("Save picture", 's').icon(Icon::Camera),
            Item::new(record.0, 'r').icon(record.1).lit(s.recording),
            Item::new(full.0, 'f').icon(full.1),
        ],
        vec![Item::new("All controls", MORE).icon(Icon::Sliders).lit(s.more)],
    ]
}

/// All the other controls, in rows.
pub fn rows(s: &State) -> Vec<(&'static str, Vec<Item>)> {
    let f = &s.fx;
    let toggle = |label: &str, c: char, on: bool| Item::new(label, c).set(on, if on { "on" } else { "off" });
    let size = |label: &str, c: char, z: Size| Item::new(label, c).pick(s.size == z);
    vec![
        (
            "Show",
            vec![
                Item::new("Slower", '-'),
                Item::new("Faster", '+').value(format!("{}x", s.speed)),
                Item::new("Breed a mutation", 'm').lit(s.mutating),
                toggle("Keep controls up", '\t', s.pinned),
                Item::new("Hide controls", 'h'),
                Item::new("Quit", 'q'),
            ],
        ),
        (
            "Look",
            vec![
                Item::new("Style", 'v').set(!s.classic, if s.classic { "classic" } else { "fleece" }),
                Item::new("Glow", 'o').set(f.glow > 0, ["off", "subtle", "soft", "strong"][f.glow as usize % 4]),
                Item::new("Trails", 't').set(f.trails > 0, ["off", "short", "long"][f.trails as usize % 3]),
                toggle("Motion blur", 'b', s.blur),
                Item::new("3D", '3').set(f.tilt > 0, ["off", "tilted", "tilted, with focus"][f.tilt as usize % 3]),
                toggle("Camera drift", 'd', f.drift),
                toggle("Wobble", 'w', f.wobble),
                toggle("Turning colours", 'u', f.hue),
                toggle("Even brightness", 'l', f.levels),
                toggle("Backdrop", 'i', f.backdrop),
            ],
        ),
        (
            "Sound",
            vec![
                Item::new("Drummer", 'j').set(s.drummer.is_some(), s.drummer.map_or("its own".into(), genre)),
                Item::new("Follow the sound", 'a').set(f.audio > 0, ["off", "low", "medium", "high"][f.audio as usize % 4]),
            ],
        ),
        (
            "Size",
            vec![
                size("To suit the window", '0', Size::Auto),
                size("800x592", 'e', Size::Es),
                size("1080p", '1', Size::Lines(1080)),
                size("2K", '2', Size::Lines(1440)),
                size("4K", '4', Size::Lines(2160)),
            ],
        ),
        (
            "Render",
            vec![
                Item::new("Fine lines", 'x').set(s.supersample > 1, format!("{}x{}", s.supersample, if s.supersample_auto { " auto" } else { "" })),
                toggle("Graphics card", 'g', s.gpu),
                toggle("Processor", 'c', s.cpu),
                Item::new("Load", '5').set(s.load == 0, LOADS[s.load as usize].0),
                Item::new("Optimize", 'z').value(format!("for {:.0} fps", s.hz)).lit(s.optimizing),
                toggle("Credit in recordings", 'k', s.credit),
            ],
        ),
    ]
}

/// The genres by kind (any that is in none comes last, by itself).
const KINDS: [(&str, &[&str]); 5] = [
    ("Calm", &["AMBIENT", "LO-FI", "YOGA", "ELEVATOR", "WORSHIP"]),
    ("Folk", &["CELTIC", "TAVERN", "POLKA", "MARIACHI", "GAMELAN", "KENYAN"]),
    ("Score", &["CLASSICAL", "ORCHESTRA", "STARCONFLICT", "WESTERN"]),
    ("Modern", &["TECHNO", "SYNTHWAVE", "ROCK", "SKA", "PRAISE", "CORPORATE"]),
    ("Decade", &["60S", "70S", "80S", "90S", "2000S", "2010S", "2020S"]),
];

/// The genres to pick from: the music's, or (`drummer`) its drummer's, where
/// the genre playing is left out, as none drums for itself.
pub fn genres(s: &State, drummer: bool) -> Vec<(&'static str, Vec<Item>)> {
    let (name, none, base, at) = if drummer { ("Drummer", "Its own", hud::DRUMMER, s.drummer) } else { ("Music", "Off", hud::GENRE, s.music) };
    let item = |g: usize| Item::new(genre(g), button_code(base, g + 1)).pick(at == Some(g));
    let there = |g: &usize| !drummer || s.music != Some(*g);
    let mut out = vec![(name, vec![Item::new(none, button_code(base, 0)).pick(at.is_none())])];
    for (kind, names) in KINDS {
        out.push((kind, names.iter().filter_map(|n| GENRES.iter().position(|g| g == n)).filter(there).map(item).collect()));
    }
    let rest: Vec<Item> = (0..GENRES.len()).filter(|&g| !KINDS.iter().any(|k| k.1.contains(&GENRES[g]))).filter(there).map(item).collect();
    if !rest.is_empty() {
        out.push(("More", rest));
    }
    out
}

/// What a control does, for the tip over it.
pub fn about(action: char) -> &'static str {
    match action {
        '<' => "goes back to the sheep before",
        '>' => "goes on to the next sheep",
        '^' => "more sheep like this one",
        '_' => "fewer sheep like this one, and on to the next",
        'm' => "breeds a changed copy of this sheep and goes on to it",
        'p' => "holds the sheep still while its picture gets finer; again, it moves on",
        '-' => "slows the show down (so does the wheel)",
        '+' => "speeds the show up (so does the wheel)",
        'r' => "records the show, without the controls, to the Videos folder; again, it stops",
        's' => "saves this picture and its recipe to Pictures/fleece",
        'f' => "fills the screen, or leaves it, as a double click does",
        '\t' => "the controls stay up instead of fading when the mouse rests",
        'h' => "puts the controls away until H is pressed",
        'q' => "keeps the flock and closes fleece",
        'v' => "fleece's own effects, or the classic Electric Sheep show without them",
        'o' => "light spilling from the bright parts",
        't' => "blends each frame with the ones before",
        'l' => "brings dim and glaring sheep to an even brightness",
        'd' => "moves the camera slowly",
        'u' => "turns the colours slowly through the rainbow",
        'w' => "gives every sheep a little motion of its own",
        '3' => "leans the flame back in perspective; again, near and far go out of focus",
        'i' => "carries the picture on, out of focus, where black bars would be",
        'n' => "fleece makes up music as it plays, and the flame moves to it; a click shows the genres",
        'j' => "a second genre drums for the first and lends it instruments",
        'y' => "starts a new piece of the same music",
        'a' => "how strongly the flame moves to what the speakers play",
        '0' => "makes the picture as sharp as suits the window",
        'e' => "makes the picture at Electric Sheep's own size, enlarged to the window",
        '1' | '2' | '4' => "makes the picture this large, in the window's shape",
        'x' => "works finer than the pixels: smoother lines, slower",
        'b' => "blurs what moves, as a camera does",
        'g' => "works on the graphics card",
        'c' => "works on the processor",
        'k' => "writes the artists' credit into the picture of recordings",
        '5' => "how much of the graphics card and processor the show takes",
        'z' => "finds the settings that keep up with the display",
        MORE => "shows the look, the sound, the picture's size and the rest, or puts them away",
        hud::VOLUME => "mutes the music; the wheel here makes it louder or softer",
        _ => "",
    }
}

/// What the panel says at its foot: about the control under the mouse, or
/// else about itself. Name, key, and what it does.
pub fn foot(s: &State, pick: Option<char>, hover: Option<char>) -> (String, String, String) {
    let over = hover.filter(|&c| !about(c).is_empty()).and_then(|c| find(s, c));
    match (over, pick) {
        (Some(it), _) => (it.label, hud::key_name(it.action), about(it.action).into()),
        (None, Some('j')) => (String::new(), String::new(), "The drummer's genre also lends the music half its instruments".into()),
        (None, Some(_)) => (String::new(), String::new(), "Made up as it plays: every piece is new, and the flame moves to it".into()),
        (None, None) => (String::new(), String::new(), "Rest the mouse on a control to see what it does".into()),
    }
}

/// The control for `action`, in the bar or the panel.
pub fn find(s: &State, action: char) -> Option<Item> {
    bar(s).into_iter().flatten().chain(rows(s).into_iter().flat_map(|r| r.1)).find(|it| it.action == action)
}

/// The panel over the bar: all the other controls, or the genres (`pick`).
pub fn panel(s: &State, pick: Option<char>, desk: &Desk, hover: Option<char>) -> hud::Card {
    let rows = pick.map_or_else(|| rows(s), |p| genres(s, p == 'j'));
    hud::panel(&rows, &foot(s, pick, hover), desk.u, desk.w - 2.0 * desk.m, hover)
}

/// The bar, across the bottom.
pub fn bar_card(s: &State, desk: &Desk, hover: Option<char>) -> hud::Card {
    hud::bar(&bar(s), desk.u, desk.w - 2.0 * desk.m, hover)
}

/// The line a first launch shows.
pub const HINT: &str =
    "Try Play music (N): fleece makes it up as it goes, and the flame moves to it.  Space brings the next sheep, Up likes this one, F fills the screen.";

/// The sheep's name and its whole credit (`parts`), and `phase` when all
/// controls are up.
pub fn title_lines(name: &str, parts: Vec<String>, phase: Option<String>, desk: &Desk) -> Vec<Line> {
    let mut lines = vec![Line::new(19.0, true, name, hud::BRIGHT)];
    // the credit on two lines where it is narrow
    let parts = if desk.narrow { parts } else { vec![parts.join("  \u{b7}  ")] };
    for p in parts {
        lines.extend(hud::wrap(&p, 13.5, desk.u, desk.title_room()).into_iter().map(|l| Line::new(13.5, false, l, hud::SOFT)));
    }
    if let Some(p) = phase {
        lines.push(Line::new(12.5, false, p, hud::FAINT));
    }
    lines
}

/// A window and the cards on it: its scale, margin, and where each card is.
#[derive(Clone, Debug, Default)]
pub struct Desk {
    pub w: f32,
    pub h: f32,
    /// the interface's scale, its margin, and whether the title takes the
    /// whole width
    pub u: f32,
    pub m: f32,
    pub narrow: bool,
    /// the cards wanted now, and where each is: left, top, width, height
    pub up: [bool; CARDS],
    pub at: [[f32; 4]; CARDS],
}

impl Desk {
    pub fn resize(&mut self, w: u32, h: u32) {
        (self.w, self.h) = (w as f32, h as f32);
        self.u = (self.h / 1080.0).min(self.w / 1400.0).max(0.9);
        self.m = (18.0 * self.u).min(self.h * 0.03).round();
        self.narrow = self.w < 1000.0 * self.u;
    }

    pub fn title_room(&self) -> f32 {
        if self.narrow { self.w - 2.0 * self.m } else { 0.6 * self.w }
    }

    /// The width a card at the top right may take.
    pub fn side_room(&self) -> f32 {
        if self.narrow { self.w - 2.0 * self.m } else { 0.36 * self.w }
    }

    /// The end of card `i`, with the gap after it (`or`: it is not up).
    fn below(&self, i: usize, or: f32) -> f32 {
        if self.up[i] { self.at[i][1] + self.at[i][3] + 0.45 * self.m } else { or }
    }

    /// Where the cards at the top right begin, after card `REC` or the title.
    pub fn side_top(&self, i: usize) -> f32 {
        let top = if self.narrow { self.below(TITLE, self.m) } else { self.m };
        if i == REC { top } else { self.below(REC, top) }
    }

    /// The top of the lowest cards: the panel, the bar, or the window's end.
    pub fn floor(&self) -> f32 {
        let i = if self.up[PANEL] { PANEL } else { BAR };
        if self.up[i] { self.at[i][1] } else { self.h }
    }

    /// Places card `i`, `w` by `h` (a tip: over `mid`), and says where. The
    /// bar goes first, then the panel, the title, the recording, the rest.
    pub fn put(&mut self, i: usize, (w, h): (u32, u32), mid: f32) -> (i32, i32) {
        let (w, h) = (w as f32, h as f32);
        let gap = 0.45 * self.m;
        let centre = (self.w - w) / 2.0;
        let (x, y) = match i {
            TITLE => (self.m, self.m),
            BAR => (centre, self.h - self.m - h),
            PANEL => (centre, self.at[BAR][1] - gap - h),
            TIP => ((mid - w / 2.0).clamp(self.m, (self.w - self.m - w).max(self.m)), self.floor() - gap - h),
            NOTE => (centre, (if self.up[TIP] { self.at[TIP][1] } else { self.floor() }) - gap - h),
            _ => (if self.narrow { self.m } else { self.w - self.m - w }, self.side_top(i)),
        };
        let (x, y) = (x.round().max(0.0), y.round().max(0.0));
        self.at[i] = [x, y, w, h];
        (x as i32, y as i32)
    }
}

/// The recording's clock: `secs`, where its sound comes from, its credit.
pub fn rec_line(secs: u64, sound: &str, credit: bool) -> Line {
    let line = Line::new(14.0, true, format!("{}:{:02}", secs / 60, secs % 60), hud::BRIGHT);
    line.and(format!("   {sound}{}", if credit { "" } else { ", credit in the file only" }), hud::SOFT).and("   R stops", hud::FAINT)
}

/// A control's name, key and what it does, in one line.
pub fn tip_line((name, key, text): &(String, String, String)) -> Line {
    Line::new(13.5, true, format!("{name}   "), hud::BRIGHT).and(format!("{key}   "), hud::FAINT).and(text.as_str(), hud::SOFT)
}

/// A note, on as many lines as it needs.
pub fn note_lines(text: &str, desk: &Desk) -> Vec<Line> {
    hud::wrap(text, 15.0, desk.u, desk.w - 2.0 * desk.m).into_iter().map(|l| Line::new(15.0, false, l, hud::BRIGHT)).collect()
}

impl Desk {
    /// How many sheep the strip has room for.
    pub fn strip_len(&self) -> usize {
        let (_, h, gap) = hud::STRIP;
        let room = self.floor() - 0.45 * self.m - self.side_top(STRIP);
        (((room / self.u - gap) / (h + gap)).max(0.0) as usize).min(6)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The user's screen, the README's picture, the window it opens with, a small one.
    const SIZES: [(u32, u32); 4] = [(4096, 2160), (1280, 720), (973, 720), (640, 474)];

    fn state(music: bool, more: bool) -> State {
        State {
            paused: false,
            speed: 0.0625,
            rating: if music { 12 } else { 0 },
            mutating: false,
            recording: music,
            fullscreen: music,
            pinned: false,
            more,
            fx: Fx { tilt: if music { 2 } else { 0 }, ..Fx::V2 },
            classic: false,
            // the longest name
            music: music.then(|| GENRES.iter().position(|g| *g == "STARCONFLICT").unwrap()),
            drummer: music.then_some(2),
            volume: Some(1.0),
            size: Size::Auto,
            supersample: 2,
            supersample_auto: true,
            blur: true,
            gpu: true,
            cpu: true,
            credit: true,
            load: 0,
            optimizing: false,
            hz: 30.0,
        }
    }

    /// Every card of a window, laid as the app lays them.
    fn lay((w, h): (u32, u32), s: &State, pick: Option<char>, hover: Option<char>, rec: bool, note: Option<&str>) -> (Desk, Vec<hud::Button>) {
        let mut d = Desk::default();
        d.resize(w, h);
        let panel_up = s.more || pick.is_some();
        d.up = [true, s.more && pick.is_none(), true, hover.is_some() && !panel_up, note.is_some(), rec, panel_up, !panel_up && !d.narrow && h >= 600];
        let full = d.w - 2.0 * d.m;
        let mut buttons = Vec::new();
        let mut keep = |c: hud::Card, (x, y): (i32, i32)| {
            for b in &c.buttons {
                assert!(b.x0 >= 0 && b.y0 >= 0 && b.x1 <= c.w as i32 && b.y1 <= c.h as i32, "{b:?} leaves its card, {}x{}", c.w, c.h);
                buttons.push(hud::Button { x0: b.x0 + x, x1: b.x1 + x, y0: b.y0 + y, y1: b.y1 + y, action: b.action });
            }
        };
        let c = bar_card(s, &d, hover);
        let at = d.put(BAR, (c.w, c.h), 0.0);
        keep(c, at);
        if panel_up {
            let c = panel(s, pick, &d, hover);
            let at = d.put(PANEL, (c.w, c.h), 0.0);
            keep(c, at);
        }
        let credit = vec!["Artwork by Scott Draves and the Electric Sheep".into(), "electricsheep.org  \u{b7}  CC BY-NC  \u{b7}  design by somebody with a name".into()];
        let phase = d.up[STATS].then(|| "loop 1 of 2  \u{b7}  rated +12  \u{b7}  taste 92%".to_string());
        let lines = title_lines("electricsheep.243.15098", credit, phase, &d);
        let text = |d: &mut Desk, i: usize, lines: &[Line], room: f32, icon, mid| {
            let c = hud::text_card(lines, d.u, room, icon);
            d.put(i, (c.w, c.h), mid);
        };
        let room = d.title_room();
        text(&mut d, TITLE, &lines, room, None, 0.0);
        let side = d.side_room();
        if rec {
            text(&mut d, REC, &[rec_line(4000, "the music is loading", false)], side, Some(Icon::Record), 0.0);
        }
        if d.up[STATS] {
            let n = if d.narrow { 1 } else { 4 };
            let lines: Vec<Line> = (0..n).map(|i| Line::new(if i == 0 { 19.0 } else { 12.5 }, i == 0, "30 fps   1917 samples a pixel and more", hud::SOFT)).collect();
            text(&mut d, STATS, &lines, side, None, 0.0);
            if d.at[STATS][1] + d.at[STATS][3] > d.floor() {
                d.up[STATS] = false;
            }
        }
        if d.up[STRIP] {
            let items: Vec<_> = (0..d.strip_len()).map(|i| (None, button_code(hud::SHEEP, i), i == 0)).collect();
            assert!(items.len() >= 2, "{w}x{h}: {} sheep", items.len());
            let c = hud::strip(&items, d.u, None);
            d.put(STRIP, (c.w, c.h), 0.0);
        }
        if let (true, Some(h)) = (d.up[TIP], hover) {
            let b = *buttons.iter().find(|b| b.action == h).unwrap();
            text(&mut d, TIP, &[tip_line(&foot(s, None, hover))], full, None, (b.x0 + b.x1) as f32 / 2.0);
        }
        if let Some(n) = note {
            let lines = note_lines(n, &d);
            text(&mut d, NOTE, &lines, full, None, 0.0);
        }
        (d, buttons)
    }

    #[test]
    fn nothing_overlaps_or_leaves_the_window() {
        for z in SIZES {
            for (music, more, pick, rec) in [(false, false, None, false), (true, false, None, true), (false, true, None, false), (true, true, None, true), (true, false, Some('n'), true), (true, true, Some('j'), false)] {
                for hover in [None, Some('n'), Some(MORE), Some('<')] {
                    for note in [None, Some("Volume: 100%"), Some(HINT)] {
                        // (what a first launch shows, it shows over the bar alone)
                        if note == Some(HINT) && (more || pick.is_some() || rec) {
                            continue;
                        }
                        let s = state(music, more);
                        let (d, buttons) = lay(z, &s, pick, hover, rec, note);
                        let what = format!("{z:?} music {music} more {more} pick {pick:?} rec {rec} hover {hover:?} note {note:?}");
                        let up: Vec<usize> = (0..CARDS).filter(|&i| d.up[i]).collect();
                        for &i in &up {
                            let [x, y, w, h] = d.at[i];
                            assert!(x >= 0.0 && y >= 0.0 && x + w <= d.w && y + h <= d.h, "{what}: card {i} at {:?}", d.at[i]);
                            for &j in up.iter().filter(|&&j| j > i) {
                                let [a, b, c, e] = d.at[j];
                                // a passing note may lie over the text at the top of a low window
                                if j == NOTE && i < BAR && z.1 < 500 || i == NOTE && j == REC && z.1 < 500 {
                                    continue;
                                }
                                assert!(x + w <= a || a + c <= x || y + h <= b || b + e <= y, "{what}: cards {i} {:?} and {j} {:?}", d.at[i], d.at[j]);
                            }
                        }
                        for (i, a) in buttons.iter().enumerate() {
                            for b in &buttons[i + 1..] {
                                assert!(a.x1 <= b.x0 || b.x1 <= a.x0 || a.y1 <= b.y0 || b.y1 <= a.y0, "{what}: {a:?} {b:?}");
                            }
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn every_action_has_one_button_and_says_what_it_does() {
        let s = state(true, true);
        let (_, buttons) = lay(SIZES[0], &s, None, None, false, None);
        // every key the window acts on (space is the next sheep's other key,
        // [ and ] are the wheel over the volume, which its button says)
        for c in ('a'..='z').chain("012345<>^_-+\t/".chars()).chain([hud::VOLUME]) {
            assert_eq!(buttons.iter().filter(|b| b.action == c).count(), 1, "{c:?}");
            assert!(!about(c).is_empty(), "{c:?}");
            assert!(find(&s, c).is_some_and(|it| !it.label.is_empty()), "{c:?}");
        }
        assert_eq!(buttons.len(), 26 + 6 + 8 + 1);
        // without music, all but the next song and the volume
        let quiet = state(false, true);
        assert_eq!(lay(SIZES[3], &quiet, None, None, false, None).1.len(), buttons.len() - 2);
    }

    #[test]
    fn every_genre_can_be_picked() {
        let s = state(true, false);
        for (drummer, base, n) in [(false, hud::GENRE, GENRES.len()), (true, hud::DRUMMER, GENRES.len() - 1)] {
            let mut codes: Vec<char> = genres(&s, drummer).into_iter().flat_map(|r| r.1).map(|it| it.action).collect();
            codes.sort();
            codes.dedup();
            assert_eq!(codes.len(), n + 1);
            assert!(codes.iter().all(|&c| (base..=base + GENRES.len() as u32).contains(&(c as u32))));
        }
    }

    #[test]
    fn settings_say_their_state_in_words() {
        for on in [false, true] {
            let mut s = state(on, true);
            (s.gpu, s.cpu, s.blur, s.pinned, s.credit) = (on, on, on, on, on);
            for it in rows(&s).into_iter().flat_map(|r| r.1).filter(|it| "gcb\tk".contains(it.action)) {
                assert_eq!((it.value.as_str(), it.on), (if on { "on" } else { "off" }, on));
            }
        }
        // one size is ticked
        assert_eq!(rows(&state(false, true)).iter().flat_map(|r| &r.1).filter(|it| it.icon == Some(Icon::Check)).count(), 1);
    }

    #[test]
    fn what_a_control_does_fits_the_panel_and_the_window() {
        for z in SIZES {
            let mut d = Desk::default();
            d.resize(z.0, z.1);
            for s in [state(true, true), state(false, true)] {
                let w = panel(&s, None, &d, None).w as f32;
                for c in bar(&s).into_iter().flatten().chain(rows(&s).into_iter().flat_map(|r| r.1)) {
                    let (name, key, text) = foot(&s, None, Some(c.action));
                    let bold = hud::Type::new(13.5 * d.u, true);
                    let room = w - 32.0 * d.u - 20.0 * d.u;
                    let need = bold.width(&name) + bold.width(&key) + hud::Type::new(13.5 * d.u, false).width(&text);
                    assert!(need <= room, "{z:?}: {name}: {need:.0} of {room:.0}");
                }
            }
        }
    }
}
