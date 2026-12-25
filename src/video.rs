//! Where `--video` frames go: a file encoded by ffmpeg (MP4, MKV, WebM, MOV,
//! GIF..., chosen by the extension), a YUV4MPEG2 file written here with no
//! encoder at all (`.y4m`), or raw RGB24 on stdout (`-`).

use std::fs::File;
use std::io::{BufWriter, Seek, SeekFrom, Write};
use std::os::unix::process::CommandExt;

trait EndsWithUs {
    fn ends_with_us(&mut self) -> &mut Self;
}

impl EndsWithUs for Command {
    /// The child is stopped should fleece die without stopping it (it writes
    /// to a file, so it would run on until the disk is full).
    fn ends_with_us(&mut self) -> &mut Command {
        unsafe extern "C" {
            fn prctl(option: std::ffi::c_int, ...) -> std::ffi::c_int;
        }
        const PR_SET_PDEATHSIG: std::ffi::c_int = 1;
        const SIGTERM: std::ffi::c_ulong = 15;
        // (between fork and exec: one system call, which is allowed there)
        unsafe {
            self.pre_exec(|| {
                prctl(PR_SET_PDEATHSIG, SIGTERM);
                Ok(())
            })
        }
    }
}
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::Arc;
use std::sync::mpsc::{SyncSender, sync_channel};
use std::thread::JoinHandle;
use std::time::Instant;

pub enum Sink {
    Raw(BufWriter<std::io::Stdout>),
    Y4m { out: BufWriter<File>, w: usize, h: usize, frame: Vec<u8> },
    Ffmpeg { child: Child, stdin: BufWriter<ChildStdin> },
}

impl Sink {
    /// Opens `path` for `w` x `h` frames at `fps`.
    /// `preset`: x264's speed / size trade ("slow" for --video, faster for
    /// recording the live show).
    /// `live`: a recording, written so that an MP4 cut off anywhere (a crash, a
    /// full disk) still plays; finishing it makes it an ordinary one.
    /// `audio`: a soundtrack to put in the file with the frames (ffmpeg only),
    /// through ffmpeg's audio filter `afilter` if given (its fades).
    pub fn open(path: &str, w: u32, h: u32, fps: f64, crf: u32, preset: &str, live: bool, audio: Option<&str>, afilter: Option<&str>) -> Result<Sink, String> {
        if path == "-" {
            return Ok(Sink::Raw(BufWriter::with_capacity(1 << 22, std::io::stdout())));
        }
        let ext = extension(path);
        if let Some(dir) = std::path::Path::new(path).parent().filter(|d| !d.as_os_str().is_empty()) {
            std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
        }
        if ext == "y4m" {
            if !w.is_multiple_of(2) || !h.is_multiple_of(2) {
                return Err("a .y4m video needs an even width and height".into());
            }
            let mut out = BufWriter::with_capacity(1 << 22, File::create(path).map_err(|e| format!("{path}: {e}"))?);
            let (num, den) = rational(fps);
            writeln!(out, "YUV4MPEG2 W{w} H{h} F{num}:{den} Ip A1:1 C420jpeg XYSCSS=420JPEG").map_err(|e| e.to_string())?;
            return Ok(Sink::Y4m { out, w: w as usize, h: h as usize, frame: Vec::new() });
        }
        // everything else: ffmpeg, picked by the extension
        let mut args: Vec<String> = ["-loglevel", "error", "-y", "-f", "rawvideo", "-pix_fmt", "rgb24"].map(String::from).to_vec();
        args.extend(["-s".into(), format!("{w}x{h}"), "-r".into(), format!("{fps}"), "-i".into(), "-".into()]);
        if let Some(a) = audio.filter(|_| ext != "gif") {
            args.extend(["-i", a, "-map", "0:v", "-map", "1:a", "-shortest"].map(String::from));
            if let Some(f) = afilter {
                args.extend(["-af".into(), f.to_string()]);
            }
            let codec = if ext == "webm" { ["-c:a", "libopus", "-b:a", "160k"] } else { ["-c:a", "aac", "-b:a", "192k"] };
            args.extend(codec.map(String::from));
        }
        if !w.is_multiple_of(2) || !h.is_multiple_of(2) {
            args.extend(["-vf".into(), "pad=ceil(iw/2)*2:ceil(ih/2)*2".into()]);
        }
        match ext.as_str() {
            "webm" => args.extend(
                ["-c:v", "libvpx-vp9", "-b:v", "0", "-crf", &(crf + 13).to_string(), "-row-mt", "1", "-pix_fmt", "yuv420p"]
                    .map(String::from),
            ),
            "gif" => {}
            _ => {
                args.extend(["-c:v", "libx264", "-preset", preset, "-crf", &crf.to_string(), "-pix_fmt", "yuv420p"].map(String::from));
                if ext == "mp4" || ext == "mov" || ext == "m4v" {
                    let how = if live { "+frag_keyframe+empty_moov" } else { "+faststart" };
                    args.extend(["-movflags", how].map(String::from));
                    if live {
                        // a fragment a second: what a cut may cost
                        args.extend(["-g".into(), format!("{:.0}", fps.max(1.0))]);
                    }
                }
            }
        }
        args.push(path.to_string());
        let mut cmd = Command::new("ffmpeg");
        if live {
            // Ctrl-C in the terminal is for fleece, which then ends the recording
            cmd.process_group(0);
        }
        let mut child = cmd
            .args(&args)
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .spawn()
            .map_err(|e| format!("ffmpeg: {e} (install ffmpeg, or write a .y4m file, which needs no encoder)"))?;
        // small, so that frames go straight to the encoder, and its end is noticed
        let stdin = BufWriter::with_capacity(1 << 12, child.stdin.take().unwrap());
        Ok(Sink::Ffmpeg { child, stdin })
    }

    /// One frame, RGB8, top row first.
    pub fn write(&mut self, rgb: &[u8]) -> std::io::Result<()> {
        match self {
            Sink::Raw(out) => out.write_all(rgb),
            Sink::Ffmpeg { stdin, .. } => stdin.write_all(rgb),
            Sink::Y4m { out, w, h, frame } => {
                to_yuv420(rgb, *w, *h, frame);
                out.write_all(b"FRAME\n")?;
                out.write_all(frame)
            }
        }
    }

    /// After a failed write: whatever is left of the encoder ended.
    fn abandon(self) {
        if let Sink::Ffmpeg { mut child, .. } = self {
            let _ = child.kill();
            let _ = child.wait();
        }
    }

    /// Flushes and, for ffmpeg, waits for the encoder.
    pub fn finish(self) -> Result<(), String> {
        match self {
            Sink::Raw(mut out) => out.flush().map_err(|e| e.to_string()),
            Sink::Y4m { mut out, .. } => out.flush().map_err(|e| e.to_string()),
            Sink::Ffmpeg { mut child, stdin } => {
                drop(stdin.into_inner().map_err(|e| e.to_string())?);
                let st = child.wait().map_err(|e| e.to_string())?;
                if st.success() { Ok(()) } else { Err(format!("ffmpeg failed ({st})")) }
            }
        }
    }
}

fn rational(fps: f64) -> (u64, u64) {
    let den = if (fps - fps.round()).abs() < 1e-6 { 1 } else { 1000 };
    ((fps * den as f64).round() as u64, den)
}

/// BT.601 studio-range Y'CbCr, 4:2:0 (2 x 2 chroma averages).
fn to_yuv420(rgb: &[u8], w: usize, h: usize, out: &mut Vec<u8>) {
    out.clear();
    out.resize(w * h + 2 * (w / 2) * (h / 2), 0);
    let (yp, rest) = out.split_at_mut(w * h);
    let (up, vp) = rest.split_at_mut((w / 2) * (h / 2));
    for (i, px) in rgb.chunks_exact(3).enumerate().take(w * h) {
        let (r, g, b) = (px[0] as f32, px[1] as f32, px[2] as f32);
        yp[i] = (16.0 + (65.481 * r + 128.553 * g + 24.966 * b) / 255.0).round().clamp(16.0, 235.0) as u8;
    }
    for cy in 0..h / 2 {
        for cx in 0..w / 2 {
            let (mut r, mut g, mut b) = (0.0f32, 0.0f32, 0.0f32);
            for (dx, dy) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                let o = ((cy * 2 + dy) * w + cx * 2 + dx) * 3;
                r += rgb[o] as f32;
                g += rgb[o + 1] as f32;
                b += rgb[o + 2] as f32;
            }
            let (r, g, b) = (r / 4.0, g / 4.0, b / 4.0);
            let i = cy * (w / 2) + cx;
            up[i] = (128.0 + (-37.797 * r - 74.203 * g + 112.0 * b) / 255.0).round().clamp(16.0, 240.0) as u8;
            vp[i] = (128.0 + (112.0 * r - 93.786 * g - 18.214 * b) / 255.0).round().clamp(16.0, 240.0) as u8;
        }
    }
}

/// The sheep that appear in a video, for its credits: (name, designer,
/// non-commercial).
#[derive(Default)]
pub struct Credits {
    pub sheep: Vec<(String, String, bool)>,
}

impl Credits {
    pub fn add(&mut self, name: &str, nick: &str, nc: bool) {
        if !self.sheep.iter().any(|(n, k, c)| n == name && k == nick && *c == nc) {
            self.sheep.push((name.to_string(), nick.to_string(), nc));
        }
    }

    fn es(&self) -> bool {
        self.sheep.iter().any(|(n, ..)| n.contains("electricsheep."))
    }

    /// One line per sheep, with its licence (Electric Sheep's reuse policy:
    /// evolved sheep CC BY-NC 3.0 US, designed ones CC BY 3.0 US).
    fn sheep_lines(&self) -> Vec<String> {
        self.sheep
            .iter()
            .map(|(n, nick, nc)| {
                let lic = if *nc { "CC BY-NC 3.0 US" } else { "CC BY 3.0 US" };
                if !n.contains("electricsheep.") {
                    let by = if nick.is_empty() { String::new() } else { format!(", from designs by {nick}") };
                    format!("{n}: bred by fleece (flam3 algorithms){by}")
                } else if nick.is_empty() {
                    format!("{n}: {lic}")
                } else {
                    format!("{n}, designed by {nick}: {lic}")
                }
            })
            .collect()
    }

    fn comment(&self) -> String {
        let mut s = if self.es() {
            "Artwork by Scott Draves and the Electric Sheep (electricsheep.org), shared under Creative Commons licences. Sheep: ".to_string()
        } else {
            "Sheep: ".to_string()
        };
        s += &self.sheep_lines().join("; ");
        s += ". Rendered by fleece (GPL v3) with the flam3 algorithms by Scott Draves.";
        s
    }

    fn artist(&self) -> String {
        let mut designers: Vec<&str> = self.sheep.iter().flat_map(|(_, k, _)| crate::breed::designers(k)).collect();
        designers.sort();
        designers.dedup();
        let base = if self.es() { "Scott Draves and the Electric Sheep" } else { "fleece (flam3 by Scott Draves)" };
        if designers.is_empty() { base.to_string() } else { format!("{base}; designs by {}", designers.join(", ")) }
    }

    /// Writes `<video>.credits.txt` and, for files ffmpeg can tag, puts the
    /// credits into the file's metadata (a stream-copy remux, no re-encode).
    pub fn embed(&self, path: &str) -> Result<(), String> {
        if path == "-" || self.sheep.is_empty() {
            return Ok(());
        }
        self.write_text(path)?;
        let ext = extension(path);
        if ext == "y4m" || ext == "gif" {
            return Ok(());
        }
        remux(path, None, &self.tags()).map_err(|e| format!("{e} (the credits are in the .credits.txt)"))
    }

    /// `<video>.credits.txt`.
    fn write_text(&self, path: &str) -> Result<(), String> {
        let mut txt = String::new();
        if self.es() {
            txt += "Artwork by Scott Draves and the Electric Sheep - electricsheep.org\n";
            txt += "Evolved sheep: CC BY-NC 3.0 US; sheep designed by people: CC BY 3.0 US (credited by name).\n";
            txt += "Commercial use needs a licence from Spotworks (info@spotworks.com).\n\n";
        }
        txt += "Sheep in this video, in order of appearance:\n";
        for l in self.sheep_lines() {
            txt += &format!("  {l}\n");
        }
        txt += "\nRendered by fleece (GPL v3), using the flam3 algorithms by Scott Draves.\n";
        std::fs::write(format!("{path}.credits.txt"), txt).map_err(|e| format!("{path}.credits.txt: {e}"))
    }

    /// ffmpeg's arguments for the file's metadata.
    fn tags(&self) -> Vec<String> {
        let title = if self.es() { "Electric Sheep, rendered live by fleece" } else { "fleece" };
        [
            ("title", title.to_string()),
            ("artist", self.artist()),
            ("comment", self.comment()),
            ("description", self.comment()),
            ("copyright", if self.es() { "Electric Sheep artwork under Creative Commons; see comment".to_string() } else { String::new() }),
        ]
        .into_iter()
        .filter(|(_, v)| !v.is_empty())
        // (no argument of a program may be longer than 128 KB)
        .map(|(k, v)| (k, if v.len() > MAX_TAG { cut_tag(&v) } else { v }))
        .flat_map(|(k, v)| ["-metadata".to_string(), format!("{k}={v}")])
        .collect()
    }
}

/// The longest a tag may be, in bytes.
const MAX_TAG: usize = 100_000;

/// A tag too long for ffmpeg's command line, cut after a whole entry.
fn cut_tag(v: &str) -> String {
    let mut n = MAX_TAG;
    while !v.is_char_boundary(n) {
        n -= 1;
    }
    let n = v[..n].rfind([';', ',']).unwrap_or(n);
    format!("{}; and more, all in the .credits.txt file", &v[..n])
}

fn extension(path: &str) -> String {
    std::path::Path::new(path).extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default()
}

/// Sound to go into a finished video: a file of raw 16-bit stereo, its rate,
/// and the second of the video it starts at.
struct Raw<'a> {
    path: &'a str,
    rate: u32,
    at: f64,
}

/// Writes the video at `path` again with `tags` and `sound`, its picture as it
/// is (no re-encode). The file is only replaced by a whole one.
fn remux(path: &str, sound: Option<&Raw>, tags: &[String]) -> Result<(), String> {
    let ext = extension(path);
    let tmp = format!("{path}.finishing.{ext}");
    let mut args: Vec<String> = ["-loglevel", "error", "-y", "-i", path].map(String::from).to_vec();
    match sound {
        Some(s) => {
            args.extend(["-itsoffset".into(), format!("{:.4}", s.at), "-f".into(), "s16le".into(), "-ar".into(), s.rate.to_string()]);
            args.extend(["-ac", "2", "-i", s.path, "-map", "0:v", "-map", "1:a", "-c:v", "copy"].map(String::from));
            args.extend(if ext == "webm" { ["-c:a", "libopus", "-b:a", "160k"] } else { ["-c:a", "aac", "-b:a", "192k"] }.map(String::from));
        }
        None => args.extend(["-map", "0", "-c", "copy"].map(String::from)),
    }
    if matches!(ext.as_str(), "mp4" | "mov" | "m4v") {
        args.extend(["-movflags", "+faststart"].map(String::from));
    }
    args.extend(tags.iter().cloned());
    args.push(tmp.clone());
    // (in a group of its own: Ctrl-C while it works does not cut it short)
    let st = Command::new("ffmpeg").args(&args).stdin(Stdio::null()).process_group(0).status().map_err(|e| format!("ffmpeg: {e}"))?;
    if !st.success() {
        let _ = std::fs::remove_file(&tmp);
        return Err(format!("ffmpeg could not finish {path}"));
    }
    std::fs::rename(&tmp, path).map_err(|e| format!("{path}: {e}"))
}

/// Recording the live show. Without sound every frame goes to the file: the
/// show steps exactly one frame of time per frame while recording, and a busy
/// encoder makes the display wait rather than lose frames. With sound the
/// frames keep to the clock.
pub struct Recorder {
    tx: Option<SyncSender<Arc<Vec<u8>>>>,
    thread: Option<JoinHandle<Result<(), String>>>,
    pub path: String,
    pub fps: f64,
    /// a frame of the video for every so many of the display's
    every: u64,
    shown: u64,
    pub frames: u64,
    pub credits: Credits,
    sound: Option<Sound>,
    sound_tried: bool,
    /// how far the picture runs behind the sound it follows (seconds): the
    /// sound goes that much later into the file, so the two line up again
    pub sound_delay: f64,
}

/// The sound of a recording, going into a raw file.
struct Sound {
    from: Source,
    path: String,
    rate: u32,
    /// the video frame it starts at, and when that was
    frame: u64,
    t0: Instant,
}

enum Source {
    /// what the speakers play (the default output's monitor), through parec
    Speakers(Child),
    /// fleece's own music, as it goes to the sound device: the
    /// stereo frames so far, when the first of the player they are from was
    /// heard, and how many of its were lost
    Own { out: BufWriter<File>, frames: u64, player: Option<Instant>, lost: u64, failed: bool },
}

const SOUND_RATE: u32 = 48000;
/// A display faster than this is recorded at a half, a third... of its rate.
const MAX_FPS: f64 = 61.0;

impl Recorder {
    /// Records `w` x `h` frames off a display showing `hz` of them a second.
    pub fn start(path: &str, w: u32, h: u32, hz: f64) -> Result<Recorder, String> {
        let every = (hz / MAX_FPS).ceil().max(1.0);
        let fps = hz / every;
        let mut sink = Sink::open(path, w, h, fps, 18, "veryfast", true, None, None)?;
        let (tx, rx) = sync_channel::<Arc<Vec<u8>>>(16);
        let thread = std::thread::Builder::new()
            .name("recorder".into())
            .spawn(move || {
                for f in rx {
                    if let Err(e) = sink.write(&f) {
                        sink.abandon();
                        return Err(format!("the encoder stopped: {e}"));
                    }
                }
                sink.finish()
            })
            .map_err(|e| e.to_string())?;
        Ok(Recorder {
            tx: Some(tx),
            thread: Some(thread),
            path: path.to_string(),
            fps,
            every: every as u64,
            shown: 0,
            frames: 0,
            credits: Credits::default(),
            sound: None,
            sound_tried: false,
            sound_delay: 0.0,
        })
    }

    /// Starts recording the sound too, from the next frame on (once: an error
    /// is not retried): fleece's own music (`own`: its rate), given to
    /// `own_sound` as it plays, or what the speakers play. From then on the
    /// frames keep to the clock, so the picture stays with the sound.
    pub fn capture_sound(&mut self, own: Option<u32>) -> Result<(), String> {
        if self.sound_tried {
            return Ok(());
        }
        self.sound_tried = true;
        let dir = std::env::var("HOME").map(|h| format!("{h}/.cache/fleece")).unwrap_or_else(|_| ".".into());
        std::fs::create_dir_all(&dir).map_err(|e| format!("{dir}: {e}"))?;
        let name = std::path::Path::new(&self.path).file_stem().unwrap_or_default().to_string_lossy();
        let path = format!("{dir}/sound-{}-{name}.raw", std::process::id());
        let file = File::create(&path).map_err(|e| format!("{path}: {e}"))?;
        let from = match own {
            Some(_) => Source::Own { out: BufWriter::with_capacity(1 << 16, file), frames: 0, player: None, lost: 0, failed: false },
            None => Source::Speakers(
                Command::new("parec")
                    .args(["-d", "@DEFAULT_MONITOR@", "--raw", "--format=s16le", "--channels=2", "--latency-msec=20"])
                    .arg(format!("--rate={SOUND_RATE}"))
                    .stdin(Stdio::null())
                    .stdout(file)
                    .stderr(Stdio::null())
                    .ends_with_us()
                    .spawn()
                    .map_err(|e| {
                        let _ = std::fs::remove_file(&path);
                        format!("parec: {e}")
                    })?,
            ),
        };
        self.sound = Some(Sound { from, path, rate: own.unwrap_or(SOUND_RATE), frame: self.frames, t0: Instant::now() });
        Ok(())
    }

    /// How much of the show each of the display's frames is, in a recording
    /// without sound (seconds): the file's own rate, whatever the display's
    /// is by now.
    pub fn frame_time(&self) -> f64 {
        1.0 / (self.fps * self.every as f64)
    }

    /// Whether the sound is fleece's own music (which `own_sound` takes).
    pub fn wants_own(&self) -> bool {
        matches!(&self.sound, Some(Sound { from: Source::Own { .. }, .. }))
    }

    /// What the music has made since the last call (interleaved stereo),
    /// `heard` when the first of its player's was, and `dropped` how many
    /// frames of that player's were lost by now, after these. The music off
    /// for a while, or lost, is silence in the file (skipped over: it takes
    /// no writing), so what follows stays where it was heard.
    pub fn own_sound(&mut self, pcm: &[f32], heard: Option<Instant>, dropped: u64) {
        let Some(Sound { from: Source::Own { out, frames, player, lost, failed }, rate, t0, .. }) = &mut self.sound else { return };
        if let (Some(b), true) = (heard, heard != *player) {
            let at = (b.saturating_duration_since(*t0).as_secs_f64() * *rate as f64) as u64;
            let gap = at.saturating_sub(*frames);
            *failed |= silence_of(out, frames, gap);
            (*player, *lost) = (heard, 0);
        }
        let bytes: Vec<u8> = pcm.iter().flat_map(|v| ((v.clamp(-1.0, 1.0) * 32767.0).round() as i16).to_le_bytes()).collect();
        *failed |= out.write_all(&bytes).is_err();
        *frames += pcm.len() as u64 / 2;
        *failed |= silence_of(out, frames, dropped.saturating_sub(*lost));
        *lost = (*lost).max(dropped);
    }

    pub fn has_sound(&self) -> bool {
        self.sound.is_some()
    }

    /// The speakers' sound gone (no sound server, or it went away): dropped,
    /// and true, once. What came before it is lost with it only if it was
    /// nothing.
    pub fn sound_lost(&mut self) -> bool {
        let Some(Sound { from: Source::Speakers(child), path, .. }) = &mut self.sound else { return false };
        if !matches!(child.try_wait(), Ok(Some(_))) || std::fs::metadata(&*path).is_ok_and(|m| m.len() > 0) {
            return false;
        }
        let _ = std::fs::remove_file(&*path);
        self.sound = None;
        true
    }

    /// The encoder ended before it was asked to (a full disk, killed).
    pub fn broken(&self) -> bool {
        self.thread.as_ref().is_some_and(|t| t.is_finished())
    }

    /// How many times to write the frame now on the display: once (every few
    /// on a fast one), or with sound as many times as keep the video with the
    /// clock (0 when ahead, more when the rendering fell behind).
    pub fn due(&mut self) -> u64 {
        self.shown += 1;
        match &self.sound {
            None => (self.shown - 1).is_multiple_of(self.every) as u64,
            Some(s) => (s.frame + (s.t0.elapsed().as_secs_f64() * self.fps).round() as u64 + 1).saturating_sub(self.frames),
        }
    }

    /// The next frame, `n` times (waits while the encoder is busy; never drops).
    pub fn offer(&mut self, rgb: Vec<u8>, n: u64) {
        let rgb = Arc::new(rgb);
        for _ in 0..n {
            if self.tx.as_ref().is_some_and(|tx| tx.send(rgb.clone()).is_ok()) {
                self.frames += 1;
            }
        }
    }

    /// Seconds of video so far.
    pub fn seconds(&self) -> f64 {
        self.frames as f64 / self.fps
    }

    /// Ends the recording. The rest (the encoder's last frames, the sound and
    /// the credits put in) goes on in a thread, which returns what to say.
    pub fn stop(mut self) -> JoinHandle<Result<String, String>> {
        drop(self.tx.take());
        if let Some(Sound { from: Source::Speakers(child), .. }) = &mut self.sound {
            let _ = child.kill();
            let _ = child.wait();
        }
        std::thread::spawn(move || self.finish())
    }

    fn finish(mut self) -> Result<String, String> {
        let video = match self.thread.take().map(|t| t.join()) {
            Some(Ok(r)) => r,
            _ => Err("the recorder thread failed".into()),
        };
        if self.frames == 0 {
            // stopped before there was a picture: no file, rather than an empty one
            let _ = std::fs::remove_file(&self.path);
            if let Some(s) = &self.sound {
                let _ = std::fs::remove_file(&s.path);
            }
            return match video {
                Ok(()) => Ok("Nothing recorded: it was stopped before the first frame".into()),
                Err(e) => Err(format!("The recording failed: {e}")),
            };
        }
        // what the encoder left is a video whatever became of the encoder:
        // the sound and the credits go into it all the same
        let text = self.credits.write_text(&self.path);
        let mut sound = Ok(());
        if let Some(Sound { from: Source::Own { out, failed, .. }, .. }) = &mut self.sound {
            if out.flush().is_err() || *failed {
                sound = Err("its sound could not be written whole".to_string());
            }
        }
        let tags = self.credits.tags();
        let mut done = Err(String::new());
        let mut kept = None;
        if let Some(s) = &self.sound {
            let raw = Raw { path: &s.path, rate: s.rate, at: s.frame as f64 / self.fps + self.sound_delay };
            if std::fs::metadata(&s.path).is_ok_and(|m| m.len() > 0) {
                done = remux(&self.path, Some(&raw), &tags);
                if done.is_ok() {
                    let _ = std::fs::remove_file(&s.path);
                } else {
                    // kept beside the video, to be put in by hand (the disk full, say)
                    let to = format!("{}.sound-s16le-{}-stereo.raw", self.path, s.rate);
                    let at = if std::fs::rename(&s.path, &to).is_ok() { to } else { s.path.clone() };
                    sound = Err(format!("its sound could not be put in: it is in {}", home(&at)));
                    kept = Some(at);
                }
            } else {
                let _ = std::fs::remove_file(&s.path);
                sound = Err("it has no sound: none came".into());
            }
        }
        if done.is_err() {
            done = remux(&self.path, None, &tags);
        }
        let what = format!("{:.0} s to {}", self.seconds(), home(&self.path));
        match (video, done) {
            (Ok(()), Ok(())) => {
                text?;
                match sound {
                    Ok(()) => Ok(format!("Recorded {what}")),
                    Err(e) => Ok(format!("Recorded {what}, but {e}")),
                }
            }
            (Err(e), Ok(())) => {
                let but = sound.err().map(|s| format!(", but {s}")).unwrap_or_default();
                Err(format!("The recording ended early ({e}): up to {what} kept{but}"))
            }
            (Err(e), Err(_)) => {
                // a file's header alone, from an encoder gone at once, is no video
                if std::fs::metadata(&self.path).map_or(0, |m| m.len()) < 1024 {
                    let _ = std::fs::remove_file(&self.path);
                    let _ = std::fs::remove_file(format!("{}.credits.txt", self.path));
                    // nor is its sound of use alone
                    if let Some(at) = kept {
                        let _ = std::fs::remove_file(at);
                    }
                    return Err(format!("The recording failed: {e}"));
                }
                let but = sound.err().map(|s| format!("; {s}")).unwrap_or_default();
                Err(format!("The recording failed: {e}{but}"))
            }
            // the video as the encoder left it, whole
            (Ok(()), Err(e)) => {
                let but = sound.err().unwrap_or(e);
                Err(format!("Recorded {what}, but it could not be finished: {but}"))
            }
        }
    }
}

/// Leaves `n` frames of silence in a raw sound file; whether that failed.
fn silence_of(out: &mut BufWriter<File>, frames: &mut u64, n: u64) -> bool {
    *frames += n;
    n > 0 && out.seek(SeekFrom::Current(n as i64 * 4)).is_err()
}

/// `path` with the home directory as ~, to be read.
pub fn home(path: &str) -> String {
    match std::env::var("HOME") {
        Ok(h) if !h.is_empty() && path.starts_with(&h) => format!("~{}", &path[h.len()..]),
        _ => path.to_string(),
    }
}

/// A file name in `dir` from the local time ("fleece-2026-12-24-133502.mp4"),
/// one not taken: the file is made here, empty, so nobody else gets the name
/// (a second recording in the same second, another fleece).
pub fn dated(dir: &str, what: &str, ext: &str) -> String {
    #[repr(C)]
    #[derive(Default)]
    struct Tm {
        sec: i32,
        min: i32,
        hour: i32,
        mday: i32,
        mon: i32,
        year: i32,
        // the day of the week and year, summer time, the zone (glibc's 56 bytes)
        rest: [i32; 8],
    }
    unsafe extern "C" {
        fn localtime_r(t: *const i64, tm: *mut Tm) -> *mut Tm;
    }
    let t = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64);
    let mut tm = Tm::default();
    // SAFETY: both point at values of the C library's own layout
    unsafe { localtime_r(&t, &mut tm) };
    let base = format!("{dir}/{what}-{:04}-{:02}-{:02}-{:02}{:02}{:02}", tm.year + 1900, tm.mon + 1, tm.mday, tm.hour, tm.min, tm.sec);
    let _ = std::fs::create_dir_all(dir);
    let mut path = format!("{base}.{ext}");
    for i in 2.. {
        match File::create_new(&path) {
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => path = format!("{base}-{i}.{ext}"),
            // (or it cannot be written there, as whoever writes it will say)
            _ => break,
        }
    }
    path
}

#[cfg(test)]
mod tests {
    use super::*;

    fn probe(path: &str, what: &str) -> String {
        let o = Command::new("ffprobe").args(["-v", "error", "-count_frames", "-show_entries", what, "-of", "csv=p=0", path]).output().unwrap();
        String::from_utf8_lossy(&o.stdout).trim().replace('\n', " ")
    }

    #[test]
    fn credits_name_every_designer() {
        let mut c = Credits::default();
        let many: Vec<String> = (0..40).map(|i| format!("designer{i}")).collect();
        c.add("electricsheep.1 x electricsheep.2 (cross)", &many.join(", "), false);
        c.add("electricsheep.3", "designer7", false);
        c.add("random 1 x random 2 (cross)", "Zoe", false);
        // another flame of the same name
        c.add("electricsheep.3", "Yan", false);
        let tags = c.tags().join("\n");
        let artist = c.artist();
        for n in many.iter().map(String::as_str).chain(["Yan", "Zoe"]) {
            assert!(c.comment().contains(n) && tags.contains(n), "{n}");
            assert_eq!(artist.split(", ").filter(|d| d.rsplit(' ').next() == Some(n)).count(), 1, "{n} in {artist}");
        }
        // more than a program's argument may hold
        for i in 0..5000 {
            c.add(&format!("electricsheep.244.{i:05}"), "\u{e9}\u{e9}\u{e9}", true);
        }
        assert!(c.tags().iter().all(|t| t.len() < 120_000));
        assert!(c.tags().iter().any(|t| t.ends_with(".credits.txt file")));
    }

    fn there(name: &str) -> String {
        let dir = std::env::temp_dir().join(format!("fleece-test-{}-{name}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        format!("{}/v.mp4", dir.display())
    }

    fn credited(r: &mut Recorder) {
        r.credits.add("electricsheep.243.1", "brood", false);
    }

    #[test]
    fn a_fast_display_is_recorded_at_a_part_of_its_rate() {
        for (hz, fps, every) in [(30.0, 30.0, 1), (60.0, 60.0, 1), (144.0, 48.0, 3), (120.0, 60.0, 2)] {
            let path = there(&format!("rate{hz}"));
            let mut r = Recorder::start(&path, 32, 32, hz).unwrap();
            assert_eq!((r.fps, r.every), (fps, every));
            let n: u64 = (0..12).map(|_| r.due()).sum();
            assert_eq!(n, 12 / every);
            drop(r);
            let _ = std::fs::remove_dir_all(std::path::Path::new(&path).parent().unwrap());
        }
    }

    #[test]
    fn a_recording_is_finished_with_its_credits() {
        let path = there("whole");
        let mut r = Recorder::start(&path, 64, 48, 30.0).unwrap();
        credited(&mut r);
        for i in 0..45u8 {
            r.offer(vec![i; 64 * 48 * 3], 1);
        }
        let said = r.stop().join().unwrap().unwrap();
        assert!(said.starts_with("Recorded 2 s to ") && !said.contains("but"), "{said}");
        assert_eq!(probe(&path, "stream=nb_read_frames"), "45");
        assert!(probe(&path, "format_tags=artist").contains("brood"));
        assert!(std::path::Path::new(&format!("{path}.credits.txt")).exists());
        let _ = std::fs::remove_dir_all(std::path::Path::new(&path).parent().unwrap());
    }

    /// The music's own samples in the file where they were heard: a second of
    /// a tone, the music off for a second, then another player's tone.
    #[test]
    fn a_recording_takes_the_music_itself() {
        let path = there("own");
        let mut r = Recorder::start(&path, 64, 48, 30.0).unwrap();
        credited(&mut r);
        r.capture_sound(Some(48000)).unwrap();
        assert!(r.wants_own() && !r.sound_lost());
        r.offer(vec![90; 64 * 48 * 3], 120);
        let tone: Vec<f32> = (0..96000).map(|i| ((i / 2) as f32 * 0.06).sin() * 0.5).collect();
        let t0 = r.sound.as_ref().unwrap().t0;
        r.own_sound(&tone, Some(t0), 0);
        r.own_sound(&[], None, 0);
        let second = Some(t0 + std::time::Duration::from_secs(2));
        r.own_sound(&tone[..48000], second, 0);
        r.own_sound(&tone[48000..], second, 0);
        let said = r.stop().join().unwrap().unwrap();
        assert!(!said.contains("but"), "{said}");
        let o = Command::new("ffmpeg").args(["-v", "error", "-i", &path, "-f", "s16le", "-ac", "1", "-ar", "8000", "-af", "aresample=async=1:first_pts=0", "-"]).output().unwrap();
        let pcm: Vec<i32> = o.stdout.chunks_exact(2).map(|b| i16::from_le_bytes([b[0], b[1]]) as i32).collect();
        // each tone from where it was heard, to within 10 ms
        let near = |i: usize, to: f64| (i as f64 / 8000.0 - to).abs() < 0.01;
        let loud = |v: &i32| v.abs() > 3000;
        let gap = 12000; // 1.5 s: in the silence
        let (first, end) = (pcm.iter().position(loud).unwrap(), pcm[..gap].iter().rposition(loud).unwrap());
        let next = gap + pcm[gap..].iter().position(loud).unwrap();
        assert!(near(first, 0.0) && near(end, 1.0) && near(next, 2.0), "{first} {end} {next}");
        let _ = std::fs::remove_dir_all(std::path::Path::new(&path).parent().unwrap());
    }

    /// Frames the tap lost are silence, not music come early.
    #[test]
    fn lost_music_keeps_its_place() {
        let path = there("lost");
        let mut r = Recorder::start(&path, 64, 48, 30.0).unwrap();
        r.capture_sound(Some(48000)).unwrap();
        let t0 = r.sound.as_ref().unwrap().t0;
        r.own_sound(&[0.5; 200], Some(t0), 0);
        r.own_sound(&[0.5; 200], Some(t0), 300);
        r.own_sound(&[0.5; 200], Some(t0), 300);
        let raw = r.sound.as_ref().unwrap().path.clone();
        let Some(Sound { from: Source::Own { out, frames, .. }, .. }) = &mut r.sound else { panic!() };
        out.flush().unwrap();
        assert_eq!(*frames, 600);
        let b = std::fs::read(&raw).unwrap();
        let on: Vec<bool> = b.chunks_exact(4).map(|f| f[1] != 0).collect();
        assert!(on.len() == 600 && on[..200].iter().all(|&x| x) && !on[200..500].contains(&true) && on[500..].iter().all(|&x| x));
        // and stopped with no picture, nothing is left
        let said = r.stop().join().unwrap().unwrap();
        assert!(said.starts_with("Nothing recorded"), "{said}");
        assert!(!std::path::Path::new(&path).exists() && !std::path::Path::new(&raw).exists());
        let _ = std::fs::remove_dir_all(std::path::Path::new(&path).parent().unwrap());
    }

    /// Names asked for in the same second differ, before anything is written.
    #[test]
    fn dated_names_are_never_shared() {
        let path = there("dated");
        let dir = std::path::Path::new(&path).parent().unwrap().to_str().unwrap().to_string();
        let mut names: Vec<String> = (0..120).map(|_| dated(&dir, "x", "mp4")).collect();
        names.sort();
        names.dedup();
        assert_eq!(names.len(), 120);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The sound that cannot be put in is kept, and said to be.
    #[test]
    fn sound_that_does_not_go_in_is_kept() {
        let path = there("kept");
        let mut r = Recorder::start(&path, 64, 48, 30.0).unwrap();
        credited(&mut r);
        r.capture_sound(Some(48000)).unwrap();
        let t0 = r.sound.as_ref().unwrap().t0;
        r.own_sound(&[0.5; 9600], Some(t0), 0);
        r.offer(vec![90; 64 * 48 * 3], 30);
        // where the finished file would be made, a directory stands
        std::fs::create_dir_all(format!("{path}.finishing.mp4/x")).unwrap();
        let said = r.stop().join().unwrap().unwrap_err();
        // beside the video, or where it was if that is another disk
        let kept = said.split("it is in ").nth(1).expect(&said).replacen('~', &std::env::var("HOME").unwrap_or_default(), 1);
        assert!(kept == format!("{path}.sound-s16le-48000-stereo.raw") || kept.contains("/.cache/fleece/sound-"), "{said}");
        assert_eq!(std::fs::metadata(&kept).unwrap().len(), 19200);
        assert_eq!(probe(&path, "stream=nb_read_frames"), "30");
        let _ = std::fs::remove_file(&kept);
        let _ = std::fs::remove_dir_all(std::path::Path::new(&path).parent().unwrap());
    }

    /// Killed under it, the encoder leaves a video that plays, and the
    /// recorder knows.
    #[test]
    fn a_dead_encoder_is_noticed_and_its_video_kept() {
        let path = there("killed");
        let mut r = Recorder::start(&path, 160, 120, 30.0).unwrap();
        credited(&mut r);
        let mut seed = 1u32;
        let mut noise = || (0..160 * 120 * 3).map(|_| { seed = seed.wrapping_mul(1664525).wrapping_add(1013904223); (seed >> 24) as u8 }).collect::<Vec<u8>>();
        // the encoder holds back a few dozen frames: enough for whole seconds, and for the pipe's buffer
        for _ in 0..300 {
            r.offer(noise(), 1);
        }
        let t = Instant::now();
        while std::fs::metadata(&path).map_or(0, |m| m.len()) < 100_000 && t.elapsed().as_secs() < 20 {
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        let me = std::process::id();
        let of = |pid: &str| std::fs::read_to_string(format!("/proc/{pid}/cmdline")).unwrap_or_default();
        let kids = Command::new("ps").args(["--ppid", &me.to_string(), "-o", "pid="]).output().unwrap();
        for pid in String::from_utf8_lossy(&kids.stdout).split_whitespace().filter(|p| of(p).contains(&path)) {
            Command::new("kill").args(["-9", pid]).status().unwrap();
        }
        while !r.broken() && t.elapsed().as_secs() < 30 {
            r.offer(noise(), 1);
        }
        assert!(r.broken());
        let said = r.stop().join().unwrap().unwrap_err();
        assert!(said.contains("ended early") && said.contains("kept"), "{said}");
        assert!(probe(&path, "stream=nb_read_frames").parse::<u32>().unwrap() >= 30);
        let _ = std::fs::remove_dir_all(std::path::Path::new(&path).parent().unwrap());
    }
}
