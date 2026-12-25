# fleece

Made by Claude Opus 5.5, instigated by [Brandon Hoult](https://hoult.co).

A live fractal flame animator in the manner of [Electric Sheep](https://electricsheep.org). The flames are rendered in real time on the GPU and on every CPU core at once. It is written in Rust with no crates: the window and OpenGL 4.6 context come from libSDL2, and every GL call is looked up at run time.

<p align="center">
  <a href="https://drive.google.com/file/d/1vLBH4VHJcQslgLdFYgJigdtVDVO1Qebe/view"><img src="docs/fleece.webp" width="720" alt="A sheep like an eight-petalled flower turns and morphs into one of glowing orange and blue rings"></a>
  <br>
  <sub>Eleven seconds of <a href="https://drive.google.com/file/d/1vLBH4VHJcQslgLdFYgJigdtVDVO1Qebe/view">ten minutes of the show</a> (1080p, no sound, on Google Drive): one sheep morphing into the next. More <a href="#videos">videos</a> below, with music.</sub>
</p>

```
cargo build --release
target/release/fleece                 # Electric Sheep's frame, as sharp as suits the window, 30 fps
target/release/fleece --fullscreen    # the same, filling the screen (or press F)
target/release/fleece --quality 2000  # Electric Sheep's own quality every frame, at whatever frame rate that takes
target/release/fleece 2k              # render at a size instead: 1080p, 2k (2560x1440), 4k (3840x2160), WxH
```

By default fleece renders Electric Sheep's standard frame and scales it to the window (with Catmull-Rom, which keeps it crisp; plain bilinear in classic), as the Electric Sheep player shows its 800x592 videos. In a small window that is 800x592; where the window would enlarge it much, the same framing is rendered with more pixels: 1200x888 once the picture stands 800 pixels tall in the window. Lines are thinner and textures finer there for the same work on the GPU, and flat dark areas a touch grainier. `E` or `--es` keeps it at 800x592, `0` goes back to choosing; classic, the light load, a fixed `--quality` and videos stay at 800x592, and a recording keeps the size it began with. Where the window's shape leaves room beside the picture, a dim, blurred glow of the picture's edge fills it; `I` or `--backdrop off` brings back black bars. At 800x592 this machine gets roughly 700–2,500 samples per pixel per frame at 30 fps without supersampling, and about 60 % of that at the automatic 2x; the server renders each frame at 2,000. `--quality N` holds every frame at N samples per pixel (2,000 runs at about 14–20 fps here). `--es-hd` renders the HD flock's 1280x720, `--render WxH` any fixed size, and `--native` the window's own size (at most 1080 lines).

<p align="center">
  <img src="docs/window.jpg" width="880" alt="fleece's window: a sheep of glowing orange, green and blue wheels, its name and credit at the top left, small pictures of the sheep before it down the right, and one bar of buttons at the bottom">
  <br>
  <sub>The window at 1280x720, its controls up. The card at the top left names the sheep and credits it (artwork by Scott Draves and the Electric Sheep, CC BY, with the designer's name). The bar has the everyday controls; its last button shows all the others (see "Mouse" below). It all fades out when the mouse rests.</sub>
</p>

## Videos

Each picture opens its video in Google Drive's player. All 23 are in [one Drive folder](https://drive.google.com/drive/folders/1x27nHd_QSMpPuzrSOHq7Nw5AajnYotQr), and the page at [fleece.hoult.co](https://fleece.hoult.co/) plays them in place and lists every sheep in each (each file's metadata lists them too).

The one-minute videos are 1080p at 30 fps with stereo sound, made with `--video` and `--music`: one piece of fleece's music (the genre and seed under each), composed first, and the show following it, every frame at 2,000 samples a pixel. Each piece winds down to its ending as the picture fades out. (They were made before the music's engine changed on 2026-12-23: a genre and seed now write another piece than the one heard here.) [Ten minutes of the show](https://drive.google.com/file/d/1vLBH4VHJcQslgLdFYgJigdtVDVO1Qebe/view), the one the clip at the top comes from, has no music.

### Twelve genres

<table>
<tr>
<td width="33%" valign="top"><a href="https://drive.google.com/file/d/1ITvyBgOZM7MdmTsmQC7MjXXvLjcPnUwV/view"><img src="docs/videos/01.jpg" width="100%" alt="Play Ambient"></a><br><b><a href="https://drive.google.com/file/d/1ITvyBgOZM7MdmTsmQC7MjXXvLjcPnUwV/view">Ambient</a></b><br>seed 1<br><sub>Slow pads and choirs, bells, celesta, kalimba and harp over a drone, with wind or rain drifting through.</sub></td>
<td width="33%" valign="top"><a href="https://drive.google.com/file/d/10AsWE8GWQdt2ilwkLiFh-0Z0jOp6Lgor/view"><img src="docs/videos/02.jpg" width="100%" alt="Play Techno"></a><br><b><a href="https://drive.google.com/file/d/10AsWE8GWQdt2ilwkLiFh-0Z0jOp6Lgor/view">Techno</a></b><br>seed 2<br><sub>A kick on every beat, claps, an acid bassline, a rumble under the kick and the sidechain pumping.</sub></td>
<td width="33%" valign="top"><a href="https://drive.google.com/file/d/1BAzUDqGuskJrTPy-0EOM3oHukl-MO-D3/view"><img src="docs/videos/03.jpg" width="100%" alt="Play Synthwave"></a><br><b><a href="https://drive.google.com/file/d/1BAzUDqGuskJrTPy-0EOM3oHukl-MO-D3/view">Synthwave</a></b><br>seed 3<br><sub>Arpeggios and pads, a synth lead, and a drum machine with the kick on one and three.</sub></td>
</tr>
<tr>
<td width="33%" valign="top"><a href="https://drive.google.com/file/d/1eMb4fyarO23Lgo6cKmdvu6GmMVx6leR8/view"><img src="docs/videos/04.jpg" width="100%" alt="Play Lo-fi"></a><br><b><a href="https://drive.google.com/file/d/1eMb4fyarO23Lgo6cKmdvu6GmMVx6leR8/view">Lo-fi</a></b><br>seed 4<br><sub>A boom-bap beat under electric piano and a lazy lead, with vinyl crackle and tape wow.</sub></td>
<td width="33%" valign="top"><a href="https://drive.google.com/file/d/1yIJUQ2DcSfLARpgwmCelLhBDa2Pfct7Q/view"><img src="docs/videos/05.jpg" width="100%" alt="Play Polka"></a><br><b><a href="https://drive.google.com/file/d/1yIJUQ2DcSfLARpgwmCelLhBDa2Pfct7Q/view">Polka</a></b><br>seed 5<br><sub>Oom on the beat and pah off it, with tuba and accordion.</sub></td>
<td width="33%" valign="top"><a href="https://drive.google.com/file/d/1kp9Q-bDK2pSXpzfrRxP1NxCvv0TZivg9/view"><img src="docs/videos/06.jpg" width="100%" alt="Play Tavern"></a><br><b><a href="https://drive.google.com/file/d/1kp9Q-bDK2pSXpzfrRxP1NxCvv0TZivg9/view">Tavern</a></b><br>seed 6<br><sub>Medieval jigs, reels and dances on lute, fiddle, whistle, hurdy-gurdy and frame drum.</sub></td>
</tr>
<tr>
<td width="33%" valign="top"><a href="https://drive.google.com/file/d/1KBC8FSAwA1LC8huBX2dhNyQmrsK3Qyzu/view"><img src="docs/videos/07.jpg" width="100%" alt="Play Ska"></a><br><b><a href="https://drive.google.com/file/d/1KBC8FSAwA1LC8huBX2dhNyQmrsK3Qyzu/view">Ska</a></b><br>seed 7<br><sub>Third-wave ska-punk in a minor key: the guitar chopping every off-beat, horns in close harmony, choruses of distorted power chords.</sub></td>
<td width="33%" valign="top"><a href="https://drive.google.com/file/d/1jhTjVaBxN7i2sthb_Z2EE0DxjvbePpLE/view"><img src="docs/videos/08.jpg" width="100%" alt="Play Mariachi"></a><br><b><a href="https://drive.google.com/file/d/1jhTjVaBxN7i2sthb_Z2EE0DxjvbePpLE/view">Mariachi</a></b><br>seed 8<br><sub>A son jalisciense, 6/8 against 3/4: violins and trumpets trading the tune in thirds and sixths over vihuela, guitar, guitarrón and harp.</sub></td>
<td width="33%" valign="top"><a href="https://drive.google.com/file/d/1BE6ojn5wKk4an2T6I_ujzmhfbm53tq1p/view"><img src="docs/videos/09.jpg" width="100%" alt="Play Indonesian"></a><br><b><a href="https://drive.google.com/file/d/1BE6ojn5wKk4an2T6I_ujzmhfbm53tq1p/view">Indonesian</a></b><br>seed 9<br><sub>Gamelan, in tunings of its own rather than the piano&#x27;s: bronze bars and gongs, each gong cycle marked off by the great gong.</sub></td>
</tr>
<tr>
<td width="33%" valign="top"><a href="https://drive.google.com/file/d/1oLoQ5j2zRJ79rdlebpjZE894ysDjW43z/view"><img src="docs/videos/10.jpg" width="100%" alt="Play Starconflict"></a><br><b><a href="https://drive.google.com/file/d/1oLoQ5j2zRJ79rdlebpjZE894ysDjW43z/view">Starconflict</a></b><br>seed 10<br><sub>A space-opera film score in John Williams&#x27;s manner, its themes fleece&#x27;s own: brass fanfares, marches and battles over strings and timpani.</sub></td>
<td width="33%" valign="top"><a href="https://drive.google.com/file/d/19UB-L9B-XhjKkIfku5qmQbjRGs1rfpeD/view"><img src="docs/videos/11.jpg" width="100%" alt="Play Celtic"></a><br><b><a href="https://drive.google.com/file/d/19UB-L9B-XhjKkIfku5qmQbjRGs1rfpeD/view">Celtic</a></b><br>seed 11<br><sub>The Irish and Scottish session: reels, jigs and hornpipes on fiddle, flute or whistle and accordion, a DADGAD guitar and the bodhrán.</sub></td>
<td width="33%" valign="top"><a href="https://drive.google.com/file/d/1FN_7sXxWzktNNp-W_rnDGxcKY9BWQhq2/view"><img src="docs/videos/12.jpg" width="100%" alt="Play Western"></a><br><b><a href="https://drive.google.com/file/d/1FN_7sXxWzktNNp-W_rnDGxcKY9BWQhq2/view">Western</a></b><br>seed 12<br><sub>A spaghetti-western score in Ennio Morricone&#x27;s manner, its tunes fleece&#x27;s own: whistle, twangy guitar, choir, trumpet and bells.</sub></td>
</tr>
</table>

### Ska and mariachi, three more ways each

Each genre has styles of its own, and a piece picks one.

<table>
<tr>
<td width="33%" valign="top"><a href="https://drive.google.com/file/d/1RQgBgNn2RDEWV4jBEfDlydq_J1UjWOEk/view"><img src="docs/videos/13.jpg" width="100%" alt="Play Ska, first wave"></a><br><b><a href="https://drive.google.com/file/d/1RQgBgNn2RDEWV4jBEfDlydq_J1UjWOEk/view">Ska, first wave</a></b><br>ska · seed 20<br><sub>Jamaica in the early sixties: a shuffle, a jazz band&#x27;s horns, piano and Hammond. A♭ major, 129 bpm.</sub></td>
<td width="33%" valign="top"><a href="https://drive.google.com/file/d/1ORQ1dD6c-C2_stV88pTBgPzEqC8cjxCW/view"><img src="docs/videos/14.jpg" width="100%" alt="Play Ska, 2-tone"></a><br><b><a href="https://drive.google.com/file/d/1ORQ1dD6c-C2_stV88pTBgPzEqC8cjxCW/view">Ska, 2-tone</a></b><br>ska · seed 17<br><sub>Britain in the late seventies: faster and nearly straight, with an organ bubbling and a picked bass. A harmonic minor, 140 bpm.</sub></td>
<td width="33%" valign="top"><a href="https://drive.google.com/file/d/1rFxUA1eE2z1QE7e8SdSCguhW0yg_F5PE/view"><img src="docs/videos/15.jpg" width="100%" alt="Play Ska, third wave in a major key"></a><br><b><a href="https://drive.google.com/file/d/1rFxUA1eE2z1QE7e8SdSCguhW0yg_F5PE/view">Ska, third wave in a major key</a></b><br>ska · seed 27<br><sub>Ska-punk again, this time in G major: skanking verses that break into driving choruses under four horns.</sub></td>
</tr>
<tr>
<td width="33%" valign="top"><a href="https://drive.google.com/file/d/1BGZ-vztZk-I2-kdNCkht0HJQDyIIM31w/view"><img src="docs/videos/16.jpg" width="100%" alt="Play Mariachi, huapango"></a><br><b><a href="https://drive.google.com/file/d/1BGZ-vztZk-I2-kdNCkht0HJQDyIIM31w/view">Mariachi, huapango</a></b><br>mariachi · seed 14<br><sub>A huapango in 6/8: the strum syncopated, the tune leaping up to long high notes.</sub></td>
<td width="33%" valign="top"><a href="https://drive.google.com/file/d/1n9faZxeC3X02xOBrguA7K9WgM2uchffi/view"><img src="docs/videos/17.jpg" width="100%" alt="Play Mariachi, ranchera valseada"></a><br><b><a href="https://drive.google.com/file/d/1n9faZxeC3X02xOBrguA7K9WgM2uchffi/view">Mariachi, ranchera valseada</a></b><br>mariachi · seed 22<br><sub>A ranchera in waltz time, 3/4, the violins and trumpets taking turns with the tune.</sub></td>
<td width="33%" valign="top"><a href="https://drive.google.com/file/d/1168VCbbmkEBHAcXMoGGvpSa2mMXTI7q0/view"><img src="docs/videos/18.jpg" width="100%" alt="Play Mariachi, bolero ranchero"></a><br><b><a href="https://drive.google.com/file/d/1168VCbbmkEBHAcXMoGGvpSa2mMXTI7q0/view">Mariachi, bolero ranchero</a></b><br>mariachi · seed 47<br><sub>The slow one: a bolero ranchero in 4/4.</sub></td>
</tr>
</table>

### Mixes

The first genre writes the music (its form, meter, chords and tunes), the second drums for it, and every part gets an instrument from each.

<table>
<tr>
<td width="50%" valign="top"><a href="https://drive.google.com/file/d/1TR9cBAELB22Is2C24aKcBVmWAyxoLcpm/view"><img src="docs/videos/19.jpg" width="100%" alt="Play Ska with mariachi"></a><br><b><a href="https://drive.google.com/file/d/1TR9cBAELB22Is2C24aKcBVmWAyxoLcpm/view">Ska with mariachi</a></b><br>ska + mariachi · seed 48<br><sub>Ska writes the music, 2-tone this time, and mariachi drums it; every part pairs an instrument from each band.</sub></td>
<td width="50%" valign="top"><a href="https://drive.google.com/file/d/1A63OgH4ucF5TF3BxUHX5VdijIVSGzMXB/view"><img src="docs/videos/20.jpg" width="100%" alt="Play Mariachi with ska"></a><br><b><a href="https://drive.google.com/file/d/1A63OgH4ucF5TF3BxUHX5VdijIVSGzMXB/view">Mariachi with ska</a></b><br>mariachi + ska · seed 49<br><sub>The other way round: a ranchera polkeada in 2/4 with ska&#x27;s drums under it.</sub></td>
</tr>
<tr>
<td width="50%" valign="top"><a href="https://drive.google.com/file/d/1sYvz_i3qCrXk--yj-8FvXbjc90_-hqzz/view"><img src="docs/videos/21.jpg" width="100%" alt="Play Techno with ska"></a><br><b><a href="https://drive.google.com/file/d/1sYvz_i3qCrXk--yj-8FvXbjc90_-hqzz/view">Techno with ska</a></b><br>techno + ska · seed 50<br><sub>Techno writes the music and ska drums it; every part pairs an instrument from each.</sub></td>
<td width="50%" valign="top"><a href="https://drive.google.com/file/d/1HgIvFiUvFErUTz4_UUZ0tRm4-6M_Znsx/view"><img src="docs/videos/22.jpg" width="100%" alt="Play Techno with mariachi"></a><br><b><a href="https://drive.google.com/file/d/1HgIvFiUvFErUTz4_UUZ0tRm4-6M_Znsx/view">Techno with mariachi</a></b><br>techno + mariachi · seed 51<br><sub>Techno writes the music and mariachi drums it; every part pairs an instrument from each.</sub></td>
</tr>
</table>

## Version 2

v2 adds eleven things to the show. Electric Sheep's show as it was is still there: `V` switches between the two, and `--classic` starts without them.

<table>
  <tr>
    <td width="50%"><img src="docs/classic.jpg" width="100%" alt="A sheep as Electric Sheep showed it: crisp, grainy blue-green lattices round a bright star"></td>
    <td width="50%"><img src="docs/v2.jpg" width="100%" alt="The same sheep with v2's effects: softer and glowing, the camera moved in"></td>
  </tr>
  <tr>
    <td><sub><code>--classic</code>: Electric Sheep's show as it was</sub></td>
    <td><sub>v2's defaults: glow, short trails, levels, drift and wobble</sub></td>
  </tr>
</table>

<sub>The same sheep eight seconds in, at 1280x720: electricsheep.244.01326, designed by brood (artwork by Scott Draves and the Electric Sheep, CC BY).</sub>

| | key | flag | default | what it does |
| --- | --- | --- | --- | --- |
| Supersampling | X | `--supersample N` | automatic | The histogram holds 2x2 or 4x4 buckets a pixel, and flam3's gaussian spatial filter brings them down to pixels, as the Electric Sheep server rendered (its sheep say `supersample="4" filter="1"`). Thin lines come out smooth instead of stair-stepped. Automatic means 2x while the histogram fits the GPU's cache (800x592 does) and 1x above that, where the scattered atomics slow to memory speed. Stills (`--shot`) use the sheep's own setting. |
| Glow | O | `--glow 0-3` | soft | The bright parts blurred wide, through six half-size levels, and added back with a screen blend, like light scattering in a lens. The light it adds is softly limited, so bright regions keep their detail instead of going white. Off, subtle, soft or strong (`--glow 2` is soft; before the subtle step it was `--glow 1`). |
| Trails | T | `--trails 0-2` | short | Frame blending: each frame keeps a fading share of the ones before. Short trails (60 ms) mostly smooth the picture; long ones (350 ms) smear the motion into streaks. A paused picture still refines forever, and a cut starts afresh. |
| Levels | L | `--levels on/off` | on | Auto-exposure. The GPU counts each frame's lit pixels by brightness. A dim or blown-out sheep is moved towards the real sheep's typical level, measured on 80 genebank sheep. Sheep near it are left alone, and only the most saturated are pulled down. |
| Drift | D | `--drift on/off` | on | A slow camera move: zoom in by up to a third, pan a tenth of the frame and turn a few degrees, on periods of 29 to 61 seconds that never line up. |
| Hue | U | `--hue on/off` | off | Palette drift: the palette's hues turn once every 96 seconds. |
| Wobble | W | `--wobble on/off` | on | Motion for every sheep. Each new sheep, real or bred, gets one or two of fleece's own `<motion>` elements: a variation's weight, an xform's size, position or colour swinging one or two times a loop, so the loop still closes. They are tested at four phases of the loop like any new sheep, and dropped if they make it go dark. They are saved with the flock (marked `fleece_extra`) and play only while wobble is on. |
| Backdrop | I | `--backdrop on/off` | on | The picture's edge glowing, dim and out of focus, beside it in a window of another shape, in place of black bars. Only in the window: recordings, videos and stills are the picture alone. |
| 3D | 3 | `--tilt 0-2` | off | A 3D camera: the flame tilted back in perspective, swaying slowly, and with depth of field at 2. See "3D" below. |
| Audio | A | `--audio [MUSIC]`, `--audio-strength 0-3` | off | The music drives the show (see below): off, low, medium (what `--audio` gives) or high. |
| Music | N, J, Y | `--music GENRE[+GENRE]` | off | Experimental: music fleece makes up as it plays, which the show then follows (see below); J adds a secondary genre that drums for the primary, and Y skips to the next song. |
| Recorded instruments | | `--samples DIR`, `--no-samples` | on once fetched | Every genre plays real recordings, fetched by `tools/get-samples.sh` (see below); without them, the synthesiser. |
| Taste | | `--taste on/off` | on | New sheep are the best of three candidates by a taste score (see below). |
| New variations | | | on | Half of the random new sheep ("random+") draw from 31 more variations: 3D, direct-colour and Apophysis plugins (see "3D" below). Classic breeds from flam3's 99 alone. |

**3D.** fleece reads the 3D camera of Apophysis 7X and Fractorium: `cam_pitch` and `cam_yaw` (radians), `cam_perspective`, `cam_zpos`, `cam_dof`.
- **Points carry a z.** The affine passes it on. flam3's variations keep it or drop it as Fractorium's do.
- **13 3D variations** shape the z: linear3D, Spherical3D, julia3D, julia3Dz, hemisphere, zcone, zblur, ztranslate, zscale, blur3D, curl3D, pie3D and sinusoidal3D.
- **The projection** follows Fractorium. After the final xform, each point is tilted and turned about the centre of the view and seen in perspective. Points behind the camera are dropped, and each point is blurred with its distance from the focal plane.
- **14 Apophysis plugins**, as Fractorium implements them: eclipse, epispiral, circlize, glynnia, SphericalN, xheart, petal, squirrel, hole, flipcircle, flipy, bMod, bSwirl and collideoscope.
- **Direct colour:** dc_linear, dc_bubble, dc_carpet and dc_cylinder colour a point by where it lands. dc_ztransl lifts it by its colour.
- **The 3 key** tilts any sheep: it leans back about 43°, swaying, with the same lean whatever the sheep's own zoom. Pressed again, it adds depth of field: the middle of the plane stays sharp while the near and far edges blur.
- **Speed:** a flat flame without these runs exactly the chaos game it always did. 3D is a separate variant of the GPU shader and of the CPU loop. A general 3D shader is compiled in the background at start, so the first tilted frame doesn't wait for a compile.
- `--varcheck` covers the new variations with a tilted camera, and one case with depth of field.

<table>
  <tr>
    <td width="50%"><img src="docs/flat.jpg" width="100%" alt="A sheep of four glowing discs, green, cyan, pink and red, seen flat"></td>
    <td width="50%"><img src="docs/3d.jpg" width="100%" alt="The same sheep tilted back in perspective, its near and far edges blurred"></td>
  </tr>
  <tr>
    <td><sub>Flat</sub></td>
    <td><sub><code>--tilt 2</code> (3 pressed twice): tilted back, with depth of field</sub></td>
  </tr>
</table>

<sub>electricsheep.248.24674, designed by fractalapple (artwork by Scott Draves and the Electric Sheep, CC BY).</sub>

**Taste.** Each candidate is measured on a small render of its first frame: colourfulness (Hasler and Süsstrunk), coverage, brightness entropy, detail, symmetry, distinct colours, mean brightness and streaks. Streaks measures how much the picture's colour gradients point one way. A linear score of those says how much it looks like a real Electric Sheep. `fleece --tastefit` fitted the score to 3,000 genebank sheep against 3,000 random sheep that pass flam3's tests, with a cross-validated correlation of 0.58. Real sheep are more colourful and more detailed and use more distinct colours. A fixed penalty applies past the streaks of 99% of real sheep. Without it, a direct-colour flame painting stripes across the frame would win on colourfulness. With all the controls up, the card at the top left shows each sheep's score. Every Up or Down vote nudges the score towards what you like, and the window keeps it in `~/.local/share/fleece/taste.txt`. (Fitted to the genebank's own Electric Sheep ratings instead, `--tastefit --breed 1`, the same measures predict little: r 0.12. Those sheep had all survived the flock already.)

**Audio.** `A` (or `--audio`) listens to what the speakers play: PulseAudio or PipeWire's monitor of the default output, through `parec`, which runs only while audio is on. No microphone is used. Each hop of 512 samples (about 94 a second) gives the loudness, four bands (bass, low mid, mid, high, each with its own automatic gain) and beats (onsets from spectral flux). Bass and beats push the camera in. Each band swells some of the xforms. Loudness turns the sheep faster, and the mid band shifts the hues. How strongly is A's setting (`--audio-strength`): low is half of medium, high nearly twice, on everything the music moves. The music also drives the other effects: the picture brightens with loudness and flashes on each beat (on top of auto-levels, which leaves the music out of what it steers); the glow, when on, swells with the music and flares on beats; the camera drift, when on, runs faster and swings wider in loud passages; and the palette drift, when on, turns with the highs and steps on each beat. `--audio MUSIC` on a video makes a music video. The track (any format ffmpeg reads) is analysed ahead, the frames follow it exactly, it goes into the file, and the video runs as long as the music unless `--seconds` says otherwise:

```
target/release/fleece --video dance.mp4 --audio song.mp3
target/release/fleece --audiocheck song.wav      # the analysis as text meters (no file: live, for --seconds)
```

**Following the form.** To its own music the show moves with the piece, not only with its loudness: fleece wrote it and knows where the sections and phrases lie. A sheep stays some 11 to 30 seconds (at 1x), and the morph to the next starts early enough, and runs a little faster or slower, to arrive as a section begins, or in a long section a phrase of four or eight bars. Skips, votes, mutations and steps back still act at once, and with nothing bred yet the sheep plays on to the next chance. The form colours what the music moves too: a bar's first beat pushes the picture a little more than the others, main sections are slightly brighter and livelier than breaks, and beats flash at most three times a second. How strongly is A's setting, as for the rest; with audio off, or to any other music, the show keeps its own time. A video made with `--music` follows its soundtrack's form the same way, so one made before this comes out with its morphs at other moments.

**Music (experimental).** `N` plays music fleece makes up as it goes, and turns audio on so the show follows it: off, then ambient, techno, synthwave, lo-fi, polka, tavern (medieval: jigs, reels and dances on lute, fiddle, whistle, hurdy-gurdy and frame drum), ska (Jamaican first wave, with a shuffle, a jazz band's horns, Hammond and piano; faster, straighter 2-tone with a bubbling Farfisa or Vox; or third-wave ska-punk, its ska verses breaking into choruses of distorted power chords under four horns in close harmony: the guitar's chop on every off-beat over a walking bass, a horn head in unison or harmony with stabs answering it, solos over the changes with riffs behind them, and a tag ending on a final hit), mariachi (Jalisco: each piece a son jalisciense, huapango, ranchera valseada or polkeada, or bolero ranchero; violins and trumpets trade the tune in thirds and sixths over the strummed vihuela and guitar, the guitarrón and a harp, with a trumpet fanfare to open and between verses, the odd zapateado, and a V7-I flourish to close), gamelan (in tunings of its own: Javanese court gamelan or Balinese gong kebyar), starconflict (a space-opera film score in John Williams's manner, its themes fleece's own: a heroic march, a dark march or a battle), celtic (the Irish and Scottish session: sets of reels, jigs and hornpipes, a pipe set, or a slow air on the harp) and western (the spaghetti western's score in Ennio Morricone's manner, its tunes fleece's own: the duel, the ride or the lament), then the sixteen later genres (classical, orchestra, rock, 60s, 70s, 80s, 90s, 2000s, 2010s, 2020s, kenyan, yoga, elevator, corporate, worship and praise) in turn, then off; gamelan to western and the later ones are described below. That is the primary genre. `J` picks a secondary one: none at first, then each genre but the primary in turn (when N lands on the secondary, the secondary clears); a change starts a new piece at the next bar. With a secondary the primary writes the music (its form, meter, chords and tunes) and the secondary plays the drums (its beat, fitted to the primary's meter, with its kits and effects, a tempo 60 % of the way to its own, and drums wherever either genre's arrangement has them), and each part has an instrument from each genre. So polka with techno might pass its tune between an accordion and a hoover and its oom-pah between a tuba and a 303, over a four-on-the-floor kick with claps, rumble and sidechain; tavern with lo-fi might give its jigs and reels to a fiddle and a sax, a lute and a Rhodes, over a boom-bap beat with vinyl crackle and tape wow. Any of the 756 pairs plays. A composer writes pieces of about two minutes (50-190 bpm), each with its own key, mode, tempo, chord progressions (chords every bar or two, borrowed chords and secondary dominants, the odd key change), drum patterns, bassline, a 16-bar melody and a second voice answering it, laid out in sections with something changing every four bars; within a piece the bass mutates at phrase ends, the melody comes back varied, and filters drift; the next piece usually moves to a neighbouring key. A piece also draws its beat, its players, how its bass and chords go and the turns of its form from more than its style's own, and a tune that comes back over other chords is fitted to them. Each genre has a few dozen instruments and kit pieces; a piece picks two for each part and swaps them between sections. It never loops, though each genre keeps its style. Recordings of real instruments play it (see below), or without them a small synthesiser (band-limited oscillators, resonant filters, FM bells and electric piano, synthesised drums), through reverb, delay, sidechain and a limiter, at well under 1 % of one core. It is made in SDL's audio callback, which runs on a real-time thread (round robin, through PulseAudio's or PipeWire's server; `pacat` if SDL cannot open a device), and the chaos-game workers run in Linux's idle scheduling class (any other thread that wakes takes their core at once), so a busy machine does not make it stutter, even where the sound server itself is not real-time. A genre switch waits for the next bar and crossfades, and so does `Y` (the NEXT SONG button, there while music plays), which skips to a new piece of the same music. Recordings carry it like any other sound. `--music` takes a genre's name or number (`starconflict`, `celtic` or `keltic`, `western` or `spaghetti-western`, `gamelan` or `indonesian`, `80s` or `eighties`), or two names, primary first (`polka+techno`: polka drummed by techno). On a video, `--music GENRE` (or two, `--music polka+techno`) is the soundtrack: rendered first (the same genre and `--seed` always give the same music), followed like `--audio MUSIC`, and put in the file. It winds down to an ending of its own: as the video's `--seconds` run out, the piece goes to its outro at the next turn of a phrase (or on to a main section first if the outro would come too early) and slows over its last bars to land a few seconds before the end, its last chord ringing out while the picture fades to black. `--ending fade` fades it over the last 4 s instead, `--ending cut` stops it where the video does, and a time too short for an outro fades it too. The picture fades in from black and out to black over `--fade SECS` (2 s; 0 for none), and the music fades in over half of that; a recording given with `--audio` fades the same way, and out over its last 4 s when the video ends before it. `--musicwav` takes `--ending` and `--fade` too (it cuts by default). `--musicwav GENRE SECONDS OUT.wav` writes it to a file alone.

```
target/release/fleece --music ambient
target/release/fleece --video dance.mp4 --music techno --seconds 60
target/release/fleece --video tavern.mp4 --music "tavern+techno" --seconds 90 --fade 3
target/release/fleece --music starconflict
target/release/fleece --video ride.mp4 --music "western+celtic" --seconds 120
```

**Gamelan** (`indonesian` too) is in tunings of its own, not equal-tempered: each piece its own set of slendro (five tones, about 240 cents apart) or pelog (seven, unevenly spaced), each tone a few cents off, the octave a little stretched. Javanese court gamelan plays a lancaran, ketawang or ladrang opened by the bonang's or rebab's buka, its gongan marked off by the gong ageng, kenong, kempul, ketuk and kempyang, the balungan on the saron, demung and slenthem with the peking and bonang elaborating it, the kendang slowing it into irama II where the gender, gambang and rebab or suling come in, and a suwuk slowing into the last gong. Balinese gong kebyar opens on explosive unison byar strokes and sudden stops, then plays gong cycles of interlocking kotekan on the gangsa, the reyong's norot, the kendang pair and cengceng, angsel breaks and a suling interlude, each bronze pair tuned a few Hz apart for the ombak's shimmer. In a mix the gongs stay gongs and the other genre's tunes keep their own tuning.

**Starconflict** is a space-opera film score in John Williams's manner, its tunes, fanfares and progressions fleece's own. A heroic march in a major key opens on a brass fanfare in fourths or fifths over the timpani; the theme follows on the trumpets with its triplet pickups over the strings' triplet ostinato and a march snare, then a lyrical second theme on the violins with a horn and a woodwind answering over the harp; a mystery on the choir and celesta, a build of rising chords under a snare roll and a cymbal swell, and the last statement a step up in octaves with the brass harmonising it, ending on a flat-six, flat-seven cadence and a held tutti chord. In a minor key it is a dark march (the theme on trombones and horns over the cellos' ostinato, the timpani, the choir and a gong, its last statement a half step up) or a battle cue (4/4 or 6/8: a driving low-string ostinato, brass stabs on 3+3+2, a rising sequence, a bar of 3/4 or 9/8 now and then).

**Celtic** is the Irish and Scottish traditions as played now, apart from tavern's medieval dances: a session's set of two or three reels, jigs, hornpipes, polkas or slides, each AABB and the key changing between them, the fiddle with flute or whistle and accordion, concertina or banjo on the tune, each with its own cuts, rolls and trebles, over a DADGAD guitar or bouzouki and the bodhrán's rolling triplets; a pipe set of march, strathspey and reel on the Highland pipes, their drones and the side drums' rolls; or a slow air or O'Carolan planxty on the harp.

**Western** is the spaghetti western's score in Ennio Morricone's manner, its tunes fleece's own. The duel builds in a slow 3/4: a lonely whistle over the strings' open fifths and a bell, the theme over a Spanish guitar's fingerpicking and a twangy electric guitar's low-string riff (clean, with tremolo and a spring's reverb), the choir and castanets, the strings' tremolo and the timpani's roll, and a climax with a trumpet's solo in the mariachi way, quickening as it goes. The ride gallops in 2/4 (the bass and the field drum's eighth and two 16ths, the bass drum, a tambourine, an anvil off the beat, a whip crack closing each phrase) under the guitar's riff, the jaw harp, the choir's grunts and the trumpets; the lament is a slow 3/4 ballad on the Spanish guitar with a harmonica, ocarina or whistle, the strings and a church bell. Minor keys mostly, with Andalusian and Phrygian cadences, each piece ending on the tonic held.

**The sixteen later genres** are each two to four styles, and one composer plays them: a style is a table (`src/music/styles.rs`) of its meter, tempo, swing and modes, its chords, form and drum lines, how its bass, chords, arpeggio, tune and second voice go, and its instruments.

| Genre | Styles |
|---|---|
| classical | a piano sonata's allegro, a string quartet's minuet, a baroque trio sonata |
| orchestra | a Romantic symphony's movement, a Viennese waltz, a strings' adagio |
| rock | riff-driven hard rock, an arena anthem, a 12/8 blues shuffle |
| 60s | Motown-style soul, surf, beat music |
| 70s | disco, funk, soft rock |
| 80s | synth-pop, the power ballad, new wave |
| 90s | eurodance, grunge, the R&B slow jam |
| 2000s | pop-punk, R&B, electro-pop |
| 2010s | big-room EDM, tropical house, trap-pop, the folk stomp |
| 2020s | nu-disco, amapiano, afrobeats |
| kenyan | benga, Kenyan rumba, the Luo nyatiti lyre with the orutu fiddle |
| yoga | a meditation (tanpura, bansuri, singing bowls), a flow (hand drums, kalimba), a kirtan |
| elevator | bossa nova, lounge swing, smooth jazz |
| corporate | uplifting, tech, acoustic |
| worship | a ballad that builds from piano and pad to the band, a 6/8 hymn, an anthem |
| praise | gospel, a 12/8 shuffle, contemporary praise |

**The mixes** were set against real records in musicbox, fleece's music as a program of its own ([github.com/bhoult/musicbox](https://github.com/bhoult/musicbox)), and brought back from there: the band styles balanced a channel at a time, rhythm guitars double-tracked, basses darker, synthesisers through a chorus. Ambient, ska and starconflict play an optimiser's settings, found against recordings of their genres. Every genre and style is brought to about the same loudness, -14 LUFS (`src/music/levels.rs`; the genres' averages were almost 6 LU apart), by a fixed gain ahead of the limiter, so a piece keeps its own dynamics. A new piece's mix glides in under what the last one leaves ringing, and a drum hit past its channel's places fades the oldest out, so neither clicks.

**Recorded instruments.** Every genre plays real recordings once `tools/get-samples.sh` has fetched them: about 1.3 GB into `~/.local/share/fleece/samples`, plus about 6 GB of git clones and zips in `~/.cache/fleece/samples-src` that can be deleted afterwards (it needs git, curl, ffmpeg and python3). A bank musicbox fetched (`~/.local/share/musicbox/samples`) is the same one, and is played when fleece's own is missing or has fewer of the recorded band's instruments (one fetched before 2026-12-23 has none). The acoustic instruments are recordings of themselves: grand and honky-tonk pianos, electric pianos and organs; vibraphone, marimba, glockenspiel, celesta, kalimba, music box, dulcimer and tubular bells; guitars, lute, mandolin, banjo, harp and psaltery; violins, fiddle, cello and contrabass, bowed and plucked; flute, piccolo, recorder, ocarina, saxes, clarinet and bagpipes; trumpets, muted trumpet, trombone, horn and tuba; accordions, bandoneon and harmonica; choirs; and drum kits, brushes, frame drum, tambourine, shakers, congas, castanets, claps, guiro and cajón. The electronic genres play the SoundFont's synthesisers and drum machines (saw and square leads, synth basses, pads, the 808 and an electronic kit), each through its patch's own filter, drive and envelope, so the plucks and stabs still die away. Where nothing was recorded, the nearest recorded instrument stands in: an accordion for the Farfisa, a reed organ for the Vox, a harmonica for the melodica, an FM electric piano for the Wurlitzer, a fiddle through a nasal filter for the hurdy-gurdy, a clarinet through a resonant filter for the crumhorn, and a cajón for the zapateado. Starconflict and western add the viola and cello sections, the violins' tremolo, the bowed contrabass, oboe and bassoon, a concert snare and a field drum, bass drum, clash cymbals, a suspended cymbal's swells, gong, triangle, anvil, a whip (an orchestra's slapstick), vibraslap and bell tree, and the SoundFont's string tremolo, timpani and church bell. The gamelan has no recordings of its own, so each part takes the nearest: the saron, peking and gangsa are VCSL's glockenspiel played a fifth to two octaves down (steel bars, with a bronze bar's partials, ringing longer the lower they play), the slenthem, gender, calung and jegogan its vibraphone (bars over tubes), the gong ageng, kempul, kenong, bonang and reyong all one bossed gong (VCSL's Gong 1, retuned to C4) played at each one's pitch, the gambang VCSL's balafon, the suling the SoundFont's shakuhachi, the rebab the solo violin through a nasal filter, the kendang VCSL's congas and bongos, the cengceng its hi-hat and clash cymbals, the ketuk and kempyang its agogo bells. Celtic plays the solo violin, flute, VCSL's folk harp and frame drum (the bodhrán), and the SoundFont's whistle, accordion, bandoneon (a concertina), banjo, mandolin, steel-string and twelve-string guitars (DADGAD and the bouzouki), bagpipe (the Highland pipes, their drones, and low-passed the uilleann pipes) and drum kit. The drum kit, the electric and upright basses, and the clean, muted, distorted, steel- and nylon-strung guitars are recordings of their own (Karoryfer's and FreePats'), each brought to the level of the SoundFont's instrument it stands in for, layer by layer and for the guitars and the upright bass note by note; synthwave keeps the SoundFont's kick and snare. The SoundFont's recordings that hold a note on a loop of a few cycles are kept alive: their pitch wanders a little, and a pluck's highs die before its body. Only the sub-bass (the SoundFont's sine wave is the same sine), the noise textures (risers, wind, vinyl crackle, hiss), a gamelan's gong in another genre's drums, western's whistle and jaw harp, and the later genres' tanpura, singing bowl, log drum and 808 stay synthesised (no recording of a jaw harp exists here, and the SoundFont's whistle is one sample, two octaves from where it plays). A sampler plays them: the SoundFont's zones, loops and envelopes, and multisampled recordings with velocity layers and round robins, short notes on staccato recordings and long ones on sustained ones with vibrato. Each is levelled to the synthesised instrument it replaces and goes through the same mix, and other genres borrow them in mixes. The orchestral recordings' notes and velocity layers are evened to their instrument's level as they are prepared (they were up to 36 dB apart across a flute's range), so a tune keeps its level from note to note and soft notes are as soft as the synthesiser's. In the window they load in the background when music first starts and play from the next piece on; `--musicwav` and a video's soundtrack load them first, so a seed still gives the same music. They take about 1.3 GB of memory. `--no-samples` keeps everything synthesised, as does a missing directory; `--samples DIR` reads another directory, and `--samples-list` prints what loads. The recordings come from MuseScore General 0.2 (MIT: FluidR3 by Frank Wen, FluidR3Mono by Michael Cowgill, adapted by S. Christian Collins) and from Versilian Studios' VS Chamber Orchestra 2: Community Edition and Versilian Community Sample Library, Karoryfer Samples' Big Rusty Drums, Black And Blue Basses, Black And Green Guitars, Meatbass and Shinyguitar, and FreePats' Spanish Classical Guitar and Electric Guitar FSBS (all CC0); `SOURCES.md` and `licenses/` in the samples directory list everything taken.

```
tools/get-samples.sh                                  # fetch and prepare the recordings (once)
target/release/fleece --music mariachi --no-samples   # the synthesiser alone
```

**Faithfulness.** With supersampling, fleece's renders of real sheep match flam3-render's at 37–40 dB PSNR (v1: 20–28). At the server's own settings (4x, quality 2,000) a frame takes 0.8–0.9 s against flam3's 4.7–8.6 s. Both were timed while another program kept the GPU busy and the machine loaded. 4x is the slow case: its histogram no longer fits in the GPU's cache. The density estimation gathers up to 16 buckets away, the most the GPU's shared memory allows. flam3's kernels at 4x reach further, so the faintest haze is a little noisier than flam3's.

## What Electric Sheep does, and what fleece does

Electric Sheep's pictures are ordinary flam3 renders: the chaos game, log-density tone mapping and density estimation. What makes it Electric Sheep is everything around the renders. fleece follows flam3 and the Electric Sheep sources (scottdraves/flam3 and scottdraves/electricsheep, plus the 2005 server code) for each part.

**Sheep and loops**
- A sheep is a loop: every animated xform's linear part turns 360° over 128 frames at 23 fps, about 5.6 s (`flam3_rotate`, `sheep_loop`).
- Each loop plays twice.

**Edges**
- An edge is a 128-frame morph into the next sheep (`sheep_edge`).
- Both sheep are padded to the same xforms with flam3's padding rules. Spherical-like variations get a turned identity of weight -1; fan and rings get a swapped one.
- Each affine column is interpolated in log-polar form, with flam3's wind angles when one side is a symmetry xform.
- Palettes are blended in HSV with the hue taking the short way round.
- Everything else is linear. The blend is eased with flam3's `3t² - 2t³` while both sheep keep turning, so loop, edge and loop join smoothly.

**Motion blur**
- Each frame is 64 time samples spread over one Electric Sheep frame. flam3 used 1,000 temporal samples.

**The flock and evolution**
- New sheep come from the flock as on the server:
  - 70% are descendants: a third flam3 mutations (seven kinds, flam3's odds), the rest crossovers (union, blend or alternating xforms, and a palette splice 40% of the time);
  - the rest are flam3-genome random genomes;
  - 20% get a symmetry "singularity".
- Parents are picked by rating.
- Every candidate, mutations from the M key included, goes through:
  - flam3-genome's 128×128 test render (mean channel ≥ 20, at least 1% black pixels, at most 5% white);
  - its bounding-box framing;
  - a check of the framed view at four turns of the loop. The mean channel must stay at 8 or more; that is fleece's own rule.
- flam3's test looks at [-1, 1]² at one angle only. About one sheep in ten that passes it, and one untested mutation in five, goes nearly black on screen somewhere in its loop. With the view check, none did in 300 of each (`--mutcheck`).
- Each candidate gets up to ten tries and keeps the best. Mutations are bred on the breeder thread too; the title card says "breeding a mutation" until it morphs in.
- Votes: Up likes the sheep on screen, Down dislikes it and moves on. The 32-sheep flock and its ratings are saved to `~/.local/share/fleece/flock.flam3` and carry over to the next run (`--fresh` starts over, and keeps the last ones beside the new as `flock-before-fresh-DATE.flam3` and `taste-before-fresh-DATE.txt`). A like brings a sheep back that had to leave a full flock; flames from `--load` join it, but never push a liked sheep out.

**Real sheep (the genebank)**
- Every `.flam3` file in `~/.local/share/fleece/genebank/` is a real sheep the show draws on, as the server drew on its genebank. Real sheep are shown as designed (their own framing and colours) or crossed with each other and with sheep you like. They are picked in proportion to the square root of their Electric Sheep rating.
- The repository's `sheep/` directory holds 5,925 of them (with `sheep/README.md` on their licence); fleece uses it when `~/.local/share/fleece/genebank/` is empty. The genebank installed here holds 5,923 sheep. They come from generations 165–248 of the live server (v3d0.sheepserver.net still serves generations 247 and 248), the Wayback Machine, and GitHub copies, including Scott Draves' own genebank file. 4,945 of them have ratings.
- fleece reads what real genomes use:
  - per-sheep brightness, gamma, highlight power, vibrancy, density estimation and the linear palette mode;
  - the older `symmetry` attribute (colour speed and a non-turning xform) and `<symmetry kind=N/>`;
  - xaos (`chaos`) and opacity;
  - `<motion>` elements: values that swing over each loop (sin, triangle or hill, applied before the turn, as flam3's sheep_loop does). A motion sheep checked against flam3-genome's loop frames lines up: PSNR 26.8 dB at the same phase, 18 dB a quarter loop apart.
- Not done: the server's 4x supersampling. Each sheep's own `size` is not used either; the show renders every sheep into the same frame, framed by width.

**Rendering**
- All 99 of flam3's variations, numbered and named as in flam3, with flam3's random parameter ranges.
- flam3's 701 palettes, hue-turned one time in eight.
- flam3's tone curve: brightness, gamma 4 with the linear range, vibrancy, highlight power, background.
- Density estimation: radius 9, curve 0.4, and each pixel's kernel narrowing with its hit count. It runs as a shared-memory gather on the GPU.

**Checked against the real thing**
- flam3 3.1.1 (built from the source) rendered six of fleece's genomes. fleece's frames match them in structure, colour and brightness; flam3's are grainier at equal quality.
- `--varcheck` renders a flame made of each variation on the CPU alone and on the GPU alone and compares where the points land.
  - Over three seeds, every variation agrees (L1 distance under 0.15, mostly under 0.03) except rings2 at a tiny ring width, where points sit on a `trunc()` boundary and the GPU's faster division rounds some the other way.
  - The one exception is a "sin" flame that sends 99.99% of its points off to infinity, leaving a few thousand on screen.
  - Flames with no points on screen on either side are skipped.

Electric Sheep's client plays pre-rendered videos. fleece renders every frame live instead, and it has no server: breeding happens in a background thread.

## CPU and GPU

Both run the chaos game on the same frame and add into one picture.

- **GPU:** an OpenGL compute shader runs 262,144 walkers, 64 iterations a dispatch.
  - Each work group caches its time sample's xforms, palette and xform-choice table in shared memory.
  - Points are added with one 64-bit atomic each instead of four 32-bit ones (NVIDIA): it holds the low 16 bits of a bucket's r, g, b and count, and the value it returns shows the rare carries, which go to a second word. The sums stay exact. The atomics are what limits most sheep, so this gives 1.4-1.8x the points of two atomics.
  - For every sheep (and every edge) a shader with only the variations it uses is compiled in the background (KHR_parallel_shader_compile). It is up to about 2x faster than the general one. The card at the top right says "tuned shader" once it is in use.
  - The number of dispatches per frame adapts to keep the GPU busy for about 85% of the display's frame time.
- **CPU:** one worker per core except one, at nice 5, so the desktop and the render thread come first.
  - The workers use AVX2: eight walkers per vector, each picking its own xform. Per-xform values are looked up with vpermps, and sin, cos, atan2, ln, exp and pow are eight-lane polynomials accurate to about 1 ulp.
  - They write into a persistent, coherent, client-storage GL buffer. That is cached system memory, which the GPU's merge pass reads directly, so nothing is copied per frame. Two such buffers alternate between frames.
- **Merging:** at the next frame's start the workers move to the new frame's samples. The finished frame's GPU and CPU histograms are merged, density-estimated and tone-mapped while the GPU starts the next frame, so the picture is one frame behind.

Measured here while another program kept the GPU at 100% and about 14 cores busy (load average 40-60):

| | iterations / s |
| --- | --- |
| GPU (RTX 5080), specialised shader | about 5-10 G, depending on the flame and the other load |
| CPU (Ultra 9 285K, 23 workers) | about 0.6-1.0 G |

At 1280x720 and 30 Hz that is about 150-350 samples per pixel per frame. Electric Sheep used 500, with 2x oversampling; density estimation hides the difference.

`C` and `G` turn either side off, so you can see what each one adds.

## Keys

| key | |
| --- | --- |
| Left / Right | previous / next sheep: a morph back through the sheep already shown (up to 500), or forward; past the newest, a new sheep |
| Space | next sheep (as Right) |
| Up | like this sheep (its rating +1: it breeds more often) |
| Down | dislike it (rating -1, skip; at a negative rating it leaves the flock) |
| M | morph into a (tested) mutation of the sheep on screen |
| P | pause: the picture keeps refining until P again |
| - / +, mouse wheel | animation speed, 1/16x to 4x |
| B | motion blur on / off |
| C / G | the CPU's / the GPU's share on / off |
| E | render Electric Sheep's 800x592 frame, scaled to the window |
| 0 | let the window choose the picture's size (the default) |
| 1 / 2 / 4 | render 1080 / 1440 (2K) / 2160 (4K) lines, at the window's shape |
| S | save the frame (PNG) and its genome (flam3 XML) to ~/Pictures/fleece |
| R | start / stop recording the show to ~/Videos (see below) |
| K | the credit burned into recordings on / off (it is in the file's metadata either way) |
| V | v2's effects off (classic Electric Sheep) / back on |
| O / T | glow (off, subtle, soft, strong) / trails (off, short, long) |
| X | supersampling: automatic, 1x, 2x, 4x |
| L / D / U / W | auto levels / camera drift / palette (hue) drift / wobble (motion for every sheep) |
| I | backdrop: the picture's glow beside it, or black bars |
| 3 | 3D camera: flat, tilted, tilted with depth of field |
| A | audio: the music drives the show, off / low / medium / high |
| N | music: fleece's own, off / ambient / techno / synthwave / lo-fi / polka / tavern / ska / mariachi / gamelan / starconflict / celtic / western / classical / orchestra / rock / 60s / 70s / 80s / 90s / 2000s / 2010s / 2020s / kenyan / yoga / elevator / corporate / worship / praise (the primary genre) |
| J | music's secondary genre (drums and half the instruments): none, then each genre but the primary |
| Y | next song: a new piece of the music playing, crossfaded at the next bar |
| [ ] | the music's volume, down / up in steps of 5 % |
| 5 | load: full, half or light, how much of the graphics card the show takes (light also leaves the processor alone, and renders 800x592 when the window chooses the size); no effect on a fixed `--quality`, and none but the size with `--cpu-only` |
| Z | optimize: find settings that keep up with the display's refresh rate (below) |
| / | all the controls: the panel of settings over the bar, up / away |
| H | put the interface away / back (a recording's clock stays) |
| Tab | the interface stays up / fades when the mouse rests |
| F, F11, double click | fullscreen |
| Esc | put the genres or the panel of settings away; else quit |
| Q | quit |

**Optimize (Z).** The GPU's work on a frame is held to a share of the display's frame time (85 %, or less with a lighter load: key 5): every pass is timed, and the iterations get what the others leave, half a round (8 million iterations) at the least. Where that and the other passes are already too much, as at 4K, or the GPU has other work, a frame can still miss the display's refresh. Z measures the frame rate for a second and a half and, while it is below the display's rate, tries cheaper settings one at a time, least visible first: fewer samples per frame (70 %, then 55 %, then 40 % of the frame time; trails hide the extra noise), no supersampling, a smaller picture (at most 1080 lines, or Electric Sheep's 800x592), the GPU alone. Each is measured for a second and a half and kept only if the frame rate rose; a note shows what it is trying, and then what it kept. Z again stops it. The window does this by itself a few seconds after it opens, once the first sheep's own shader runs, and says so only if it changed something (`--optimize off` leaves the settings alone).

**Mouse.** Moving the mouse brings up the interface: the sheep and its credit at the top left, and at the bottom a bar with the everyday controls: the sheep before, pause and the next one; like and dislike; the music (while it plays, also the next song and the volume); save the picture, record, fullscreen. Clicking a button does what its key does, and resting the mouse on it says what that is. In a smaller window the bar leaves out its keys, then its words.

The bar's last button, **All controls** (or the / key), puts a panel over it with a button for every other key above, in rows: the show, how it looks, the sound, the picture's size, and how it is rendered. Each setting says in words what it is set to, the size in use has a tick, and the panel's last line says what the control under the mouse does. While it is up, the top right shows how the renderer is doing and, while music plays, its key and tempo. The same button, / or Esc puts it away.

A click on Music (or on Drummer, in the panel) shows all the genres to pick from, by kind (another click, or Esc, puts them away), and the wheel over either goes through them both ways (a right click goes back one). The wheel over Volume changes it and a click mutes; anywhere else the wheel changes the show's speed. Down the right side are small pictures of the sheep shown lately, in a window with room for them: a click on one goes back to it.

Three and a half seconds after the mouse stops, unless it is over the controls or the show is paused, all of it fades out; Tab keeps it up. Each new sheep's name and credit come up for seven seconds by themselves, and a key pressed while its button is out of sight answers with a short note. H puts everything away until H is pressed again. In fullscreen the pointer shows only while the mouse moves. The first launches show a line on what to try; it goes at the first key, and for good after three launches or once music has played (`--hint 0`-`3`: how many are left).

In a headless run, a capital letter in `--keys` clicks that key's button (`--keys "30:N"` clicks Music; for one in the panel, `"30:O"` for Glow, it clicks All controls first and leaves the panel up), which tests the buttons without a display. `--fresh` shows the first launch's line there.

**Settings.** The window starts with the size, the effects, the volume, the load, Tab's choice and the first launches' line it was left with (`--window WxH` sets the size; a render size on the command line comes before both); they are kept in `~/.local/share/fleece/settings.txt`, and what the command line gives comes first. Classic (V, `--classic`) is not kept: the window starts with the v2 effects as they were. Music, listening to the speakers and leaving the credit out of recordings always start off. `--fresh` starts with the defaults and saves no settings. Minimised, fleece stops drawing (unless it records) and the music plays on.

A size given on the command line (`1080p`, `2k`, `4k`, `WxH`) is rendered at full resolution, and so is fullscreen started from it. With `--native`, the window and fullscreen are rendered at most 1080 lines tall: a 4K screen gets a 2x upscale and four times the samples per pixel. `--scale F` sets the render size relative to the window, for example `4k --fullscreen --scale 0.5`.

## Other modes

```
target/release/fleece --load sheep.flam3            # show these flames first (flam3, Electric Sheep, Apophysis, Fractorium XML)
target/release/fleece --shot out.png --seed 7 --quality 500 1080p   # one still (also writes out.flam3)
target/release/fleece --frames 300 --out DIR --every 30 --keys "100: ,200:m"   # headless run, PNGs, key presses
target/release/fleece --bench                       # chaos-game rate of each side alone
target/release/fleece --varcheck                    # CPU against GPU for every variation
target/release/fleece --mutcheck                    # how often mutations go dark, untested and tested
target/release/fleece --tastefit                    # refit the taste score (real sheep against random ones)
target/release/fleece --audiocheck [song.wav]       # the audio analysis as text meters
target/release/fleece --video sheep.mp4 --seconds 60 --credit   # a video file (headless): ES frame and quality
target/release/fleece --video sheep.webm 1080p --quality 500     # any size / quality; the format follows the extension
target/release/fleece --video sheep.y4m --seconds 10             # .y4m: uncompressed, written without ffmpeg
tools/video.sh -s 30 -l 1080                                     # the same through a script: ~/Videos/fleece-demo.mp4
```

**Recording the live show (R).**
- The file is named by the date and the time (`~/Videos/fleece-2026-12-24-133502.mp4`): H.264, at the render size (the window's choice by default: 800x592 or 1200x888), at the display's frame rate, or on a display faster than 61 Hz at a half or a third of it.
- It is finished in the background while the show goes on, and a note says when it is ready. It is written so that what is there plays, should the encoder or the computer stop in the middle; if the encoder stops, a note says so at once.
- Without sound, every frame goes into the file. While recording, the show steps exactly one display frame of animation per frame, and a busy encoder makes the display wait rather than drop a frame. The video plays at true speed with nothing skipped or repeated. If the machine cannot keep up live, the live view slows down instead of the video.
- With fleece's own music playing (N), the recording has that music and nothing else: it is taken from the player itself, at full level whatever the volume is set to, so no other program's sound gets in and a muted show still records it. The card says "with the music". Turn the music off and the recording is silent until it is on again. Music turned on while a recording already takes the speakers goes in through them. With audio on (A) and no music, it has what the speakers play, any other program's sound alike, captured from the default output's monitor with `parec`; the card says "with sound". The sound is added to the file when recording stops. If none comes, the card says "no sound" and the video goes on without it. If it cannot be added (a full disk), it is kept beside the video and a note says where. Turning audio on during a recording starts the sound from that point. From then on the video keeps to the clock, as the sound does: a frame the renderer was late with is shown again rather than the video drifting off the sound. Live, the picture follows the sound a little late (a frame of rendering, about 40 ms of analysis: 1-3 frames on a 30 Hz display), which a recording makes up: its sound goes into the file that much later, so picture and sound line up. `--sound-delay MS` sets that delay by hand.
- It holds the picture without the controls, with the sheep's credit burned into its first 10 seconds (K turns that on or off; `--credit off` starts with it off).
- Changing the render size by hand (E, 1, 2 or 4; with one of those last three also the window's size and fullscreen) ends the recording. So does quitting: the window goes at once and the file is finished behind it.

Videos get v2's look by default, like the window: automatic supersampling, glow, short trails, levels, drift and wobble. `--classic` renders the show as Electric Sheep's server did, and `--classic --supersample 4` matches its renders most closely.

`--video FILE` renders frames at a fixed quality, `--quality` samples per pixel (default 2,000, Electric Sheep's), at `--fps` (30) for `--seconds` (60) or `--frames`, at Electric Sheep's 800x592 unless a size is given.
- ffmpeg encodes the file, chosen by its extension: H.264 for .mp4/.mkv/.mov (`--crf`, default 17), VP9 for .webm. `.y4m` is written directly and `-` streams raw RGB24 to stdout.
- Credits:
  - The sheep's name and credit are burned into the bottom left of the first 10 seconds of each video and recording, wrapped to fit, then fade out over a second (`--credit-secs N` changes the 10). `--credit off` leaves the frames clean.
  - Either way, every video and recording carries the credits for every sheep that appeared: in the file's metadata (title, artist, comment, description, copyright; a stream-copy remux after encoding) and in `FILE.credits.txt` next to it.
  - Licences follow the sheep: designed sheep are CC BY, evolved ones CC BY-NC, and anything bred from an evolved sheep stays CC BY-NC.
- The card at the top left shows the credit, whenever the interface is up and for seven seconds as each new sheep appears (H turns that off too): "artwork by Scott Draves and the Electric Sheep", the licence (CC BY-NC for evolved sheep, CC BY for designed ones) and the designer. For fleece's own random sheep it credits flam3 instead.

The headless modes use SDL's offscreen driver, so the context is made on the GPU through EGL and no display is needed. They never touch the saved flock.

## Files

| file | contents |
| --- | --- |
| `src/app.rs` | the window, frame loop, adaptive GPU budget, HUD, keys, headless and video modes |
| `src/show.rs` | the playback: loops, edges, motion-blur samples, the breeder thread |
| `src/conduct.rs` | the show moving with the form of fleece's own music: when a morph starts to arrive with a section, the accents |
| `src/breed.rs` | the flock, mutation, crossover, framing, the fitness test, wobble |
| `src/taste.rs` | the taste measures and score |
| `src/audio.rs` | listening (parec), the FFT bands and beats, soundtracks |
| `src/music.rs`, `src/music/` | generated music (experimental): the composer, the synthesiser, the player; the later genres, and the score the show follows (`score.rs`), in files of their own |
| `src/genome.rs` | genomes, flam3_random, symmetry, rotation, the flattening for the chaos game, XML output |
| `src/interp.rs` | edges: padding, log-polar affines, HSV palettes |
| `src/var.rs` | the variation table (flam3's 99, then fleece's 3D, plugin and direct-colour ones), random parameters, precalcs |
| `src/flam3.rs` | reading flam3 XML; the flock file |
| `src/render.rs` | one frame on both sides: publish, merge, tone |
| `src/gpu.rs`, `src/shaders/` | buffers, specialised shaders, the passes (iterate, merge with frame blending, de: log density and density estimation per bucket, finish: flam3's spatial filter, gamma and the brightness counts, glow, present) |
| `src/cpu.rs`, `src/cpuvar.rs` | the AVX2 chaos game, the worker pool, the variations in eight lanes |
| `src/fmath.rs`, `src/simd.rs` | eight-lane math (simd.rs from FRAKTAL256's Rust port) |
| `src/gl.rs`, `src/sdl.rs` | the OpenGL loader and the SDL2 calls |
| `src/controls.rs` | what the interface offers (the bar, the panel, the genres), what each control says, where the cards go |
| `src/hud.rs`, `src/png.rs` | the interface's cards, buttons, icons and text as bitmaps; a PNG writer |
| `assets/ui-font.bin` | the interface's font: Lato Medium and Bold (© Łukasz Dziedzic, SIL Open Font License 1.1, `assets/ui-font-LICENSE.txt`) as bitmaps, baked by `tools/ui_font.py` |
| `assets/flam3-palettes.bin` | flam3's 701 palettes (from flam3-palettes.xml) |
| `docs/` | the README's pictures: the screenshots (headless runs at 1280x720, `--frames 241 --every 80 --out DIR --seed N`, frame 240; seeds 99, 21 and 11), the clip (ten minutes of the show, 9:25 to 9:36) and the videos' thumbnails |

## Requirements and licence

- An x86-64 CPU with AVX2 and FMA.
- An OpenGL 4.6 GPU. The 64-bit atomics and the parallel shader compiles are used when the driver has them (NVIDIA does).
- libSDL2 (`SDLLIB=/path/to/libSDL2-2.0.so.0` at build time if it is elsewhere).

The palettes and the algorithms (variations, tone mapping, density estimation, interpolation, mutation, crossover) come from flam3, which is GPL v3 or later (© Spotworks LLC / Scott Draves). Anything distributed from this tree therefore falls under the GPL v3 too. `src/simd.rs` comes from FRAKTAL256's Rust port.

The genomes in `sheep/` are not covered by the GPL. They are Electric Sheep artwork under Creative Commons (see `sheep/README.md`), and the Electric Sheep reuse policy applies to them and to anything rendered from them:
- sheep evolved by the algorithm are CC Attribution-NonCommercial;
- sheep designed by people are CC Attribution and carry the designer's name;
- credit "artwork by Scott Draves and the Electric Sheep" (and the sheep's generation and number);
- commercial use needs a licence from Spotworks.
