//! The `game` module (decision 26): an immediate-mode 2D game.
//!
//! `game.run(title, width, height, frame)` opens a window and calls `frame`
//! with the seconds since the last frame; the frame draws with `clear`,
//! `rect`, `circle`, `line` and `text`, and reads the keys and the mouse.
//!
//! Drawing becomes triangles with a colour at each corner, drawn by wgpu in
//! one pass (the `game` feature: wgpu for the GPU, winit for the window).
//! Without the feature the module still works for specs: input reads as
//! idle, drawing is collected and dropped, and only `run` stops with an error.

use crate::value::*;
use std::cell::RefCell;
use std::collections::HashSet;

/// What the frame drew and what the player is doing.
#[derive(Default)]
pub(crate) struct State {
    /// Screen pixels per game pixel (0 until the window has drawn).
    pub ratio: f32,
    /// x, y, u, v, r, g, b, a for each corner of each triangle, in game
    /// pixels; u, v say where in the image the corner is (shapes use a
    /// white image).
    pub verts: Vec<f32>,
    /// Where each run of triangles starts (a corner index) and the image
    /// it's drawn with (-1: none, for shapes).
    pub runs: Vec<(usize, i32)>,
    /// 3D triangles (game3d): x, y, z, w in clip space and r, g, b, a for
    /// each corner, drawn with a depth buffer before the 2D ones.
    pub verts3: Vec<f32>,
    /// Where each image's 3D triangles start in `verts3` (corners), as `runs`.
    /// Each run of 3D corners: where it starts, its image, the viewport
    /// (x, y, w, h in game pixels; w 0 for the whole game) it's cut to, and
    /// its normal map (-1: none; a material's "normal").
    pub runs3: Vec<(usize, i32, [f32; 4], i32)>,
    /// Each 3D run's camera matrix (world to clip space), column after
    /// column: the GPU projects the corners with it.
    pub mats3: Vec<[f32; 16]>,
    /// The first run of see-through triangles (drawn last, farthest first,
    /// without writing depth), or nothing when all are solid.
    pub glass_from: Option<usize>,
    /// Where 3D is drawn (`game.viewport`), in game pixels; w 0 for the whole game.
    pub viewport: [f32; 4],
    /// The images loaded so far, by id; `image_ids` finds them by name.
    pub images: Vec<Image>,
    pub image_ids: std::collections::HashMap<String, usize>,
    pub clear: [f32; 4],
    pub down: HashSet<String>,
    pub pressed: HashSet<String>,
    pub mouse: (f64, f64),
    pub mouse_down: bool,
    pub mouse_pressed: bool,
    /// Each mouse button held (0 left, 1 middle, 2 right, 3 back, 4 forward), and those pressed in this frame.
    pub buttons: HashSet<u8>,
    pub buttons_pressed: HashSet<u8>,
    /// The frames drawn so far.
    pub frame: i64,
    /// The game controllers and joysticks, read at the start of each frame.
    pub pads: Vec<Pad>,
    /// Their buttons a frame before (for padPressed).
    pub pads_before: Vec<Vec<f64>>,
    /// How far the mouse wheel turned this frame, in lines (down is positive).
    pub wheel: f64,
    /// Files dropped on the window from the computer this frame: their
    /// paths and where (in game pixels).
    pub drops: Vec<(String, (f64, f64))>,
    /// How many files are being held over the window (0 when none).
    pub files_over: i64,
    /// What was typed this frame, for a TextField ('\u{8}' for Backspace, '\n' for Enter).
    pub typed: String,
    /// Fingers on a touch screen: id and where, in the order they touched.
    pub touches: Vec<(u64, (f64, f64))>,
    pub size: (f64, f64),
    /// A game that fills its window: `game.run(title, 0, 0, frame)`.
    pub fill: bool,
    /// The smallest size a filling game is (`game.minSize`): it's drawn
    /// smaller than one game pixel per point to be at least this.
    pub min: (f64, f64),
    /// Points (CSS pixels) per game pixel, as shown (0 before the first frame: 1).
    pub scale: f64,
    /// The cursor the game asked for with `game.cursor`.
    pub cursor: Cursor,
    /// The cursor a menu wants this frame ("pointer" over a button, "text"
    /// over a text field), or "" for the game's own.
    pub cursor_ui: &'static str,
    pub time: f64,
}

/// The mouse pointer a game shows: a CSS cursor name ("default",
/// "pointer", "grab", "text", "crosshair", "none"...), or pictures from its
/// assets with the hot spot (the pixel that points) and frames a second.
#[derive(Default, Clone, PartialEq, Debug)]
pub struct Cursor {
    pub name: String,
    pub pictures: Vec<String>,
    pub hot: (f64, f64),
    pub fps: f64,
}

impl Cursor {
    /// What shows at `time` seconds: a name ("n:pointer") or a picture ("p:arrow.png").
    pub fn at(&self, time: f64) -> String {
        if self.pictures.is_empty() {
            let n = if self.name.is_empty() { "default" } else { self.name.as_str() };
            return format!("n:{}", n);
        }
        let i = if self.fps > 0.0 { (time * self.fps).floor().max(0.0) as usize % self.pictures.len() } else { 0 };
        format!("p:{}", self.pictures[i])
    }
}

/// `game.cursor(name)`, `game.cursor(picture, hotX, hotY)` or
/// `game.cursor([pictures], hotX, hotY, fps)`.
fn set_cursor(a: &[V]) -> R {
    let hot = (num_at(a, 1) as f64, num_at(a, 2) as f64);
    let c = match a.first() {
        Some(V::List(l)) => {
            let pictures: Vec<String> = l.borrow().iter().map(show).collect();
            let fps = if a.len() > 3 { num_at(a, 3) as f64 } else { 10.0 };
            Cursor { name: String::new(), pictures, hot, fps }
        }
        Some(v) => {
            let t = show(v);
            if t.contains('.') {
                Cursor { name: String::new(), pictures: vec![t], hot, fps: 0.0 }
            } else {
                Cursor { name: t.trim().to_lowercase(), ..Default::default() }
            }
        }
        None => Cursor::default(),
    };
    STATE.with(|s| s.borrow_mut().cursor = c);
    Ok(V::Nil)
}

/// The picture `assets/<name>` as RGBA bytes, width and height (None while
/// it loads, or if it can't be read).
pub(crate) fn image_rgba(name: &str) -> Option<(Vec<u8>, u32, u32)> {
    let id = load(name).ok()??;
    STATE.with(|s| s.borrow().images.get(id).map(|i| (i.rgba.clone(), i.width, i.height)))
}

/// A colour lighter (k > 0, toward white) or darker (k < 0, toward black).
pub(crate) fn shade(c: [f32; 4], k: f32) -> [f32; 4] {
    let t = if k > 0.0 { 1.0 } else { 0.0 };
    let k = k.abs();
    [c[0] + (t - c[0]) * k, c[1] + (t - c[1]) * k, c[2] + (t - c[2]) * k, c[3]]
}

/// A filling game's size in game pixels, and points per game pixel, for a
/// window `w` × `h` points: one game pixel a point, or smaller to be at
/// least the smallest size, never larger.
pub(crate) fn fill_size(w: f64, h: f64, min: (f64, f64)) -> ((f64, f64), f64) {
    let mut scale: f64 = 1.0;
    if min.0 > 0.0 && w > 0.0 {
        scale = scale.min(w / min.0);
    }
    if min.1 > 0.0 && h > 0.0 {
        scale = scale.min(h / min.1);
    }
    let scale = scale.max(0.05);
    (((w / scale).round(), (h / scale).round()), scale)
}

/// A picture from the game's assets, as RGBA bytes.
pub(crate) struct Image {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
    /// Goes up when the pixels change (a video's picture).
    pub version: u32,
}

/// Floats per corner.
pub(crate) const STRIDE: usize = 8;
/// A 3D corner: clip-space x, y, z, w, the picture's u, v, and rgba.
/// A 3D corner: its place on screen (clip space, 4), on its picture (2),
/// its colour (4), the light it gets from the sun and other lights (3,
/// before the ambient), its place in the world (3), its direction (3),
/// roughness, metalness and flags (`game3d::LAMPS_DONE` and the others),
/// then the way its picture goes across (a tangent, with the side its
/// picture's up is on), for a normal map.
pub(crate) const STRIDE3: usize = 26;

impl State {
    /// Start a frame: nothing drawn yet.
    pub fn reset(&mut self) {
        crate::game3d::forget_frame();
        self.verts.clear();
        self.runs.clear();
        self.verts3.clear();
        self.runs3.clear();
        self.mats3.clear();
        self.cursor_ui = "";
    }

    /// The 3D triangles that follow are drawn with image `id` and normal
    /// map `normal` (-1: none).
    pub(crate) fn using3(&mut self, id: i32, normal: i32, m: [f32; 16]) {
        let vp = self.viewport;
        if self.runs3.last().map(|r| (r.1, r.2, r.3)) != Some((id, vp, normal)) || self.mats3.last() != Some(&m) {
            self.runs3.push((self.verts3.len() / STRIDE3, id, vp, normal));
            self.mats3.push(m);
        }
    }

    /// See-through triangles (a corner's alpha under 1) go last, the
    /// farthest from the camera first, so each blends over what's behind
    /// it; the solid ones keep their order. Each run is split in two.
    pub(crate) fn see_through_last(&mut self) {
        self.glass_from = None;
        let v3 = &self.verts3;
        let n = v3.len() / STRIDE3;
        let see = |t: usize| (0..3).any(|c| v3[(t * 3 + c) * STRIDE3 + 9] < 0.999);
        if !(0..n / 3).any(see) {
            return;
        }
        let mut verts = Vec::with_capacity(v3.len());
        let mut runs = Vec::with_capacity(self.runs3.len() * 2);
        let mut mats = Vec::with_capacity(self.runs3.len() * 2);
        // How far each see-through triangle is: its corners' w in clip space.
        let mut glass: Vec<(f32, usize, usize)> = Vec::new();
        for (r, run) in self.runs3.iter().enumerate() {
            let end = self.runs3.get(r + 1).map_or(n, |x| x.0);
            let start = verts.len() / STRIDE3;
            for t in run.0 / 3..end / 3 {
                if see(t) {
                    let m = &self.mats3[r];
                    let w: f32 = (0..3).map(|c| {
                        let v = &v3[(t * 3 + c) * STRIDE3..];
                        m[3] * v[13] + m[7] * v[14] + m[11] * v[15] + m[15]
                    }).sum();
                    glass.push((w, r, t));
                } else {
                    verts.extend_from_slice(&v3[t * 3 * STRIDE3..(t * 3 + 3) * STRIDE3]);
                }
            }
            if verts.len() / STRIDE3 > start {
                runs.push((start, run.1, run.2, run.3));
                mats.push(self.mats3[r]);
            }
        }
        glass.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap_or(std::cmp::Ordering::Equal));
        self.glass_from = Some(runs.len());
        let mut last = None;
        for (_, r, t) in glass {
            if last != Some(r) {
                let run = self.runs3[r];
                runs.push((verts.len() / STRIDE3, run.1, run.2, run.3));
                mats.push(self.mats3[r]);
                last = Some(r);
            }
            verts.extend_from_slice(&v3[t * 3 * STRIDE3..(t * 3 + 3) * STRIDE3]);
        }
        self.verts3 = verts;
        self.runs3 = runs;
        self.mats3 = mats;
    }

    /// The triangles that follow are drawn with image `id` (-1: none).
    fn using(&mut self, id: i32) {
        if self.runs.last().map(|r| r.1) != Some(id) {
            self.runs.push((self.verts.len() / STRIDE, id));
        }
    }
}

/// One game controller or joystick: its name, its buttons (0 to 1, in the
/// standard layout's order: A, B, X, Y, LB, RB, LT, RT, Back, Start, LS, RS,
/// Up, Down, Left, Right, Home) and its axes (-1 to 1: LX, LY, RX, RY, down
/// positive, as on the web).
#[derive(Default, Clone)]
pub struct Pad {
    pub name: String,
    pub buttons: Vec<f64>,
    pub axes: Vec<f64>,
}

thread_local! {
    pub(crate) static STATE: RefCell<State> = RefCell::new(State { clear: [0.0, 0.0, 0.0, 1.0], ..Default::default() });
}

fn num_at(a: &[V], i: usize) -> f32 {
    match a.get(i) {
        Some(V::Int(n)) => *n as f32,
        Some(V::Float(f)) => *f as f32,
        _ => 0.0,
    }
}

/// `"red"`, `"#f5b041"`, `"#fff"` or `"#rrggbbaa"` as red, green, blue, alpha (0–1).
pub fn color(c: &V) -> [f32; 4] {
    let s = match c {
        V::Str(s) => s.to_string(),
        _ => return [1.0, 1.0, 1.0, 1.0],
    };
    // `"surface/50"`: a colour or role at 50% opacity.
    if let Some((base, pct)) = crate::theme::opacity(&s) {
        let mut c = color(&V::Str(base.into()));
        c[3] *= pct;
        return c;
    }
    // A role of the app's theme (`"primary"`, `"surface"`).
    let s = crate::theme::role(&s).unwrap_or(s);
    let hex = match s.to_lowercase().as_str() {
        "red" => "e53935".to_string(),
        "green" => "43a047".into(),
        "blue" => "1e88e5".into(),
        "black" => "000000".into(),
        "white" => "ffffff".into(),
        "grey" | "gray" => "9e9e9e".into(),
        "orange" => "fb8c00".into(),
        "yellow" => "fdd835".into(),
        "purple" => "8e24aa".into(),
        "pink" => "d81b60".into(),
        "teal" => "00897b".into(),
        "transparent" => "00000000".into(),
        other => other.trim_start_matches('#').to_string(),
    };
    if !matches!(hex.len(), 3 | 4 | 6 | 8) || !hex.chars().all(|c| c.is_ascii_hexdigit()) {
        crate::theme::unknown_colour(&s);
        return [1.0, 1.0, 1.0, 1.0];
    }
    let hex = if hex.len() == 3 || hex.len() == 4 { hex.chars().flat_map(|c| [c, c]).collect() } else { hex };
    let byte = |i: usize| u8::from_str_radix(hex.get(i..i + 2).unwrap_or("ff"), 16).unwrap_or(255) as f32 / 255.0;
    [byte(0), byte(2), byte(4), if hex.len() >= 8 { byte(6) } else { 1.0 }]
}

fn tri(v: &mut Vec<f32>, p: [(f32, f32); 3], c: [f32; 4]) {
    for (x, y) in p {
        v.extend_from_slice(&[x, y, 0.0, 0.0, c[0], c[1], c[2], c[3]]);
    }
}

fn quad(v: &mut Vec<f32>, x: f32, y: f32, w: f32, h: f32, c: [f32; 4]) {
    tri(v, [(x, y), (x + w, y), (x, y + h)], c);
    tri(v, [(x + w, y), (x + w, y + h), (x, y + h)], c);
}

fn draw(f: impl FnOnce(&mut Vec<f32>)) -> R {
    STATE.with(|s| {
        let mut s = s.borrow_mut();
        s.using(-1);
        f(&mut s.verts)
    });
    Ok(V::Nil)
}

// What game.ui draws with.

/// A filled rectangle.
pub(crate) fn fill(x: f32, y: f32, w: f32, h: f32, c: [f32; 4]) {
    let _ = draw(|v| quad(v, x, y, w, h, c));
}

/// The edge of a rectangle with corners rounded by `r`, going round.
fn rounded_edge(x: f32, y: f32, w: f32, h: f32, r: f32, steps: usize) -> Vec<(f32, f32)> {
    let r = r.min(w / 2.0).min(h / 2.0).max(0.0);
    let mut out = Vec::new();
    for (cx, cy, from) in [(x + w - r, y + r, -90.0f32), (x + w - r, y + h - r, 0.0), (x + r, y + h - r, 90.0), (x + r, y + r, 180.0)] {
        for i in 0..=steps {
            let t = (from + 90.0 * i as f32 / steps as f32).to_radians();
            out.push((cx + r * t.cos(), cy + r * t.sin()));
        }
    }
    out
}

/// How many pieces a corner of radius `r` is drawn in.
fn corner_steps(r: f32) -> usize {
    ((r * 0.5) as usize).clamp(2, 16)
}

/// A rectangle with rounded corners, filled.
pub(crate) fn fill_rounded(x: f32, y: f32, w: f32, h: f32, r: f32, c: [f32; 4]) {
    if r <= 0.0 {
        return fill(x, y, w, h, c);
    }
    let edge = rounded_edge(x, y, w, h, r, corner_steps(r));
    let mid = (x + w / 2.0, y + h / 2.0);
    let _ = draw(|v| {
        for i in 0..edge.len() {
            tri(v, [mid, edge[i], edge[(i + 1) % edge.len()]], c);
        }
    });
}

/// The line around a rectangle with rounded corners, `width` wide, inside it.
pub(crate) fn stroke_rounded(x: f32, y: f32, w: f32, h: f32, r: f32, width: f32, c: [f32; 4]) {
    let steps = corner_steps(r);
    let outer = rounded_edge(x, y, w, h, r, steps);
    let inner = rounded_edge(x + width, y + width, w - 2.0 * width, h - 2.0 * width, (r - width).max(0.0), steps);
    let n = outer.len();
    let _ = draw(|v| {
        for i in 0..n {
            let j = (i + 1) % n;
            tri(v, [outer[i], outer[j], inner[i]], c);
            tri(v, [outer[j], inner[j], inner[i]], c);
        }
    });
}

/// Text in the game font, `size` tall.
pub(crate) fn write(t: &str, x: f32, y: f32, size: f32, c: [f32; 4]) {
    let _ = write_text(t, x, y, size, c);
}

/// The size of the picture `assets/<name>` (None without a window, or if it can't be read).
pub(crate) fn image_size(name: &str) -> Option<(f32, f32)> {
    let id = load(name).ok()??;
    STATE.with(|s| s.borrow().images.get(id).map(|i| (i.width as f32, i.height as f32)))
}

/// The picture `assets/<name>` over x, y, w, h (nothing if it can't be read).
pub(crate) fn draw_image(name: &str, x: f32, y: f32, w: f32, h: f32) {
    if let Ok(Some(id)) = load(name) {
        STATE.with(|s| picture(&mut s.borrow_mut(), id, x, y, w, h));
    }
}

/// `game.image(name, x, y, w?, h?)`: the picture `assets/<name>`, at its
/// own size unless `w` and `h` are given.
fn image(a: &[V]) -> R {
    let name = show(a.first().unwrap_or(&V::Nil));
    let Some(id) = load(&name)? else { return Ok(V::Nil) };
    STATE.with(|s| {
        let mut s = s.borrow_mut();
        let (iw, ih) = (s.images[id].width as f32, s.images[id].height as f32);
        let given = |i: usize, own: f32| if a.len() > i && !matches!(a[i], V::Nil) { num_at(a, i) } else { own };
        let (x, y, w, h) = (num_at(a, 1), num_at(a, 2), given(3, iw), given(4, ih));
        picture(&mut s, id, x, y, w, h);
    });
    Ok(V::Nil)
}

/// `game.sprite(name, sx, sy, sw, sh, x, y, w, h)`: the part of the image
/// `assets/<name>` from (sx, sy), sw by sh pixels (a frame of a sprite
/// sheet), drawn at x, y; w and h stretch it (its own size if left out).
fn sprite(a: &[V]) -> R {
    let name = show(a.first().unwrap_or(&V::Nil));
    let Some(id) = load(&name)? else { return Ok(V::Nil) };
    let given = |i: usize, own: f32| if a.len() > i && !matches!(a[i], V::Nil) { num_at(a, i) } else { own };
    let (sx, sy, sw, sh) = (num_at(a, 1), num_at(a, 2), num_at(a, 3), num_at(a, 4));
    let (x, y, w, h) = (num_at(a, 5), num_at(a, 6), given(7, sw), given(8, sh));
    STATE.with(|s| sprite_part(&mut s.borrow_mut(), id, [sx, sy, sw, sh], [x, y, w, h]));
    Ok(V::Nil)
}

/// The `part` (x, y, w, h in the image's pixels) of image `id` over `to`.
fn sprite_part(s: &mut State, id: usize, part: [f32; 4], to: [f32; 4]) {
    let (iw, ih) = (s.images[id].width.max(1) as f32, s.images[id].height.max(1) as f32);
    let [sx, sy, sw, sh] = part;
    textured(s, id, to, [sx / iw, sy / ih, (sx + sw) / iw, (sy + sh) / ih]);
}

/// Image `id` stretched over x, y, w, h.
fn picture(s: &mut State, id: usize, x: f32, y: f32, w: f32, h: f32) {
    textured(s, id, [x, y, w, h], [0.0, 0.0, 1.0, 1.0]);
}

/// Image `id`'s part between `uv` (u0, v0, u1, v1, as fractions) over `to`.
fn textured(s: &mut State, id: usize, to: [f32; 4], uv: [f32; 4]) {
    let [x, y, w, h] = to;
    let [u0, v0, u1, v1] = uv;
    s.using(id as i32);
    for (px, py, u, v) in [(x, y, u0, v0), (x + w, y, u1, v0), (x, y + h, u0, v1), (x + w, y, u1, v0), (x + w, y + h, u1, v1), (x, y + h, u0, v1)] {
        s.verts.extend_from_slice(&[px, py, u, v, 1.0, 1.0, 1.0, 1.0]);
    }
}

/// A video being played: its picture is image `id`; it started at game
/// time `start`.
#[cfg(feature = "game")]
struct Playing {
    movie: crate::video::Movie,
    id: usize,
    start: f64,
}

#[cfg(feature = "game")]
thread_local! {
    static VIDEOS: RefCell<std::collections::HashMap<String, Playing>> = RefCell::new(Default::default());
}

/// `game.video(name, x, y, w, h)`: the current picture of the video
/// `assets/<name>`, which starts (with its sound) the first time it's drawn.
/// When it ends its last picture stays.
#[cfg(feature = "game")]
fn video(a: &[V]) -> R {
    let name = show(a.first().unwrap_or(&V::Nil));
    let now = STATE.with(|s| s.borrow().time);
    let opened = VIDEOS.with(|v| v.borrow().contains_key(&name));
    if !opened {
        let path = assets().join(&name);
        let fail = |e: String| Ctl::Panic(format!("can't play the video {}: {}", path.display(), e));
        let bytes = std::fs::read(&path).map_err(|e| fail(e.to_string()))?;
        let movie = crate::video::Movie::open(bytes).map_err(fail)?;
        let id = STATE.with(|s| {
            let mut s = s.borrow_mut();
            let (w, h) = (movie.width, movie.height);
            s.images.push(Image { width: w, height: h, rgba: [0, 0, 0, 255].repeat((w * h) as usize), version: 0 });
            s.images.len() - 1
        });
        if let Some((samples, rate)) = &movie.sound {
            if std::env::var("ELYSIUM_GAME_CAPTURE").is_err() {
                let clip = crate::game_window::Clip { samples: std::sync::Arc::new(samples.clone()), rate: *rate };
                crate::game_window::play(&clip, 1.0);
            }
        }
        VIDEOS.with(|v| v.borrow_mut().insert(name.clone(), Playing { movie, id, start: now }));
    }
    VIDEOS.with(|v| -> R {
        let mut v = v.borrow_mut();
        let p = v.get_mut(&name).expect("opened above");
        STATE.with(|s| -> R {
            let mut s = s.borrow_mut();
            let image = &mut s.images[p.id];
            if p.movie.advance(now - p.start, &mut image.rgba).map_err(|e| Ctl::Panic(format!("can't play the video {}: {}", name, e)))? {
                image.version += 1;
            }
            let (iw, ih) = (image.width as f32, image.height as f32);
            let given = |i: usize, own: f32| if a.len() > i && !matches!(a[i], V::Nil) { num_at(a, i) } else { own };
            let (x, y, w, h) = (num_at(a, 1), num_at(a, 2), given(3, iw), given(4, ih));
            picture(&mut s, p.id, x, y, w, h);
            Ok(V::Nil)
        })
    })
}

/// Seconds the video has played (0 before it's drawn), and whether it ended.
#[cfg(feature = "game")]
fn video_clock(a: &[V]) -> (f64, bool) {
    let name = show(a.first().unwrap_or(&V::Nil));
    let now = STATE.with(|s| s.borrow().time);
    VIDEOS.with(|v| match v.borrow().get(&name) {
        Some(p) => {
            let t = now - p.start;
            (t.min(p.movie.duration), t >= p.movie.duration)
        }
        None => (0.0, false),
    })
}

#[cfg(not(feature = "gpu"))]
fn video(_: &[V]) -> R {
    Ok(V::Nil)
}

/// In a browser a video is a `<video>` (the browser's own decoder): its
/// image has no pixels of its own (`rgba` is empty) and the painter copies
/// the element's current picture to the GPU when it changes.
#[cfg(all(feature = "webgpu", target_arch = "wasm32"))]
mod web_video {
    use super::*;
    use wasm_bindgen::JsCast;

    pub(crate) struct Playing {
        pub element: web_sys::HtmlVideoElement,
        /// Its image, once the browser knows its size.
        pub id: Option<usize>,
        /// The time of the picture on the GPU.
        pub shown: f64,
        /// Started without sound (the browser wanted a key press first).
        pub muted: bool,
    }

    thread_local! {
        pub(crate) static PLAYING: RefCell<std::collections::HashMap<String, std::rc::Rc<RefCell<Playing>>>> = RefCell::new(Default::default());
    }

    fn open(name: &str) -> Result<std::rc::Rc<RefCell<Playing>>, Ctl> {
        if let Some(p) = PLAYING.with(|v| v.borrow().get(name).cloned()) {
            return Ok(p);
        }
        let fail = |e: wasm_bindgen::JsValue| Ctl::Panic(format!("can't play the video {}: {:?}", name, e));
        let doc = web_sys::window().and_then(|w| w.document()).ok_or_else(|| Ctl::Panic("no page to play a video on".into()))?;
        let element: web_sys::HtmlVideoElement = doc.create_element("video").map_err(fail)?.unchecked_into();
        element.set_src(&format!("assets/{}", name));
        element.set_preload("auto");
        let _ = element.set_attribute("playsinline", "");
        let playing = std::rc::Rc::new(RefCell::new(Playing { element: element.clone(), id: None, shown: -1.0, muted: false }));
        // With sound if the browser lets it, else muted until a key press.
        if let Ok(started) = element.play() {
            let p = playing.clone();
            wasm_bindgen_futures::spawn_local(async move {
                if wasm_bindgen_futures::JsFuture::from(started).await.is_err() {
                    let mut p = p.borrow_mut();
                    p.muted = true;
                    p.element.set_muted(true);
                    let _ = p.element.play();
                }
            });
        }
        PLAYING.with(|v| v.borrow_mut().insert(name.to_string(), playing.clone()));
        Ok(playing)
    }

    pub fn video(a: &[V]) -> R {
        let name = show(a.first().unwrap_or(&V::Nil));
        let playing = open(&name)?;
        let mut p = playing.borrow_mut();
        let (w, h) = (p.element.video_width(), p.element.video_height());
        // Nothing to show until the first picture is in.
        if w == 0 || p.element.ready_state() < 2 {
            return Ok(V::Nil);
        }
        STATE.with(|s| {
            let mut s = s.borrow_mut();
            let id = *p.id.get_or_insert_with(|| {
                s.images.push(Image { width: w, height: h, rgba: Vec::new(), version: 0 });
                s.images.len() - 1
            });
            let now = p.element.current_time();
            if now != p.shown {
                p.shown = now;
                s.images[id].version += 1;
            }
            let given = |i: usize, own: f32| if a.len() > i && !matches!(a[i], V::Nil) { num_at(a, i) } else { own };
            let (x, y, dw, dh) = (num_at(a, 1), num_at(a, 2), given(3, w as f32), given(4, h as f32));
            picture(&mut s, id, x, y, dw, dh);
        });
        Ok(V::Nil)
    }

    pub fn video_clock(a: &[V]) -> (f64, bool) {
        let name = show(a.first().unwrap_or(&V::Nil));
        PLAYING.with(|v| match v.borrow().get(&name) {
            Some(p) => {
                let p = p.borrow();
                (p.element.current_time(), p.element.ended())
            }
            None => (0.0, false),
        })
    }

    /// The element showing image `id`, if it's a video's.
    pub(crate) fn element(id: usize) -> Option<web_sys::HtmlVideoElement> {
        PLAYING.with(|v| v.borrow().values().find(|p| p.borrow().id == Some(id)).map(|p| p.borrow().element.clone()))
    }

    /// The player pressed something: videos that started muted get their sound.
    pub(crate) fn unmute() {
        PLAYING.with(|v| {
            for p in v.borrow().values() {
                let mut p = p.borrow_mut();
                if p.muted {
                    p.muted = false;
                    p.element.set_muted(false);
                }
            }
        });
    }
}

#[cfg(all(feature = "webgpu", target_arch = "wasm32"))]
pub(crate) use web_video::{element as video_element, unmute as unmute_videos};

#[cfg(all(feature = "webgpu", target_arch = "wasm32"))]
fn video(a: &[V]) -> R {
    web_video::video(a)
}

#[cfg(not(feature = "gpu"))]
fn video_clock(_: &[V]) -> (f64, bool) {
    (0.0, false)
}

#[cfg(all(feature = "webgpu", target_arch = "wasm32"))]
fn video_clock(a: &[V]) -> (f64, bool) {
    web_video::video_clock(a)
}

/// The text of `assets/<name>` (a model), None without a window or if it can't be read.
/// The bytes of `assets/<name>` (a model's buffers). None without a window.
pub(crate) fn asset_bytes(name: &str) -> Option<Vec<u8>> {
    #[cfg(feature = "gpu")]
    {
        return read_asset(name).ok();
    }
    #[allow(unreachable_code)]
    {
        let _ = name;
        None
    }
}

/// The id of a picture given as bytes (one inside a model), kept as `name`.
/// None without a window, or when the bytes aren't a picture.
/// An image made in code (rgba, 4 bytes a pixel), under `name`: a new one,
/// or new pixels for the one already there (the GPU takes them again).
pub(crate) fn put_pixels(name: &str, width: u32, height: u32, rgba: Vec<u8>) -> usize {
    STATE.with(|s| {
        let mut s = s.borrow_mut();
        if let Some(&id) = s.image_ids.get(name) {
            let image = &mut s.images[id];
            image.width = width;
            image.height = height;
            image.rgba = rgba;
            image.version += 1;
            return id;
        }
        s.images.push(Image { width, height, rgba, version: 0 });
        let id = s.images.len() - 1;
        s.image_ids.insert(name.to_string(), id);
        id
    })
}

pub(crate) fn load_bytes(name: &str, bytes: &[u8]) -> Option<usize> {
    #[cfg(feature = "gpu")]
    {
        if let Some(id) = STATE.with(|s| s.borrow().image_ids.get(name).copied()) {
            return Some(id);
        }
        let image = decode(bytes).ok()?;
        return Some(STATE.with(|s| {
            let mut s = s.borrow_mut();
            s.images.push(image);
            let id = s.images.len() - 1;
            s.image_ids.insert(name.to_string(), id);
            id
        }));
    }
    #[allow(unreachable_code)]
    {
        let _ = (name, bytes);
        None
    }
}

pub(crate) fn asset_text(name: &str) -> Option<String> {
    #[cfg(feature = "gpu")]
    {
        return read_asset(name).ok().map(|b| String::from_utf8_lossy(&b).into_owned());
    }
    #[allow(unreachable_code)]
    {
        let _ = name;
        None
    }
}

/// The bytes of `assets/<name>`.
#[cfg(all(feature = "gpu", not(target_arch = "wasm32")))]
fn read_asset(name: &str) -> Result<Vec<u8>, String> {
    std::fs::read(assets().join(name)).map_err(|e| e.to_string())
}

#[cfg(all(feature = "gpu", target_arch = "wasm32"))]
thread_local! {
    /// The assets the page fetched before the game started.
    static ASSETS: RefCell<std::collections::HashMap<String, Vec<u8>>> = RefCell::new(Default::default());
}

/// The page hands over each file of the assets folder before `main` runs.
#[cfg(all(feature = "webgpu", target_arch = "wasm32"))]
#[wasm_bindgen::prelude::wasm_bindgen]
pub fn ely_asset(name: String, bytes: Vec<u8>) {
    ASSETS.with(|a| a.borrow_mut().insert(name, bytes));
}

#[cfg(all(feature = "gpu", target_arch = "wasm32"))]
fn read_asset(name: &str) -> Result<Vec<u8>, String> {
    ASSETS.with(|a| a.borrow().get(name).cloned()).ok_or_else(|| "it isn't in the assets folder".to_string())
}

/// Where the game's pictures are: `ELYSIUM_ASSETS` (set by `elysium run`),
/// else the `assets` folder beside the program.
#[cfg(feature = "gpu")]
fn assets() -> std::path::PathBuf {
    match std::env::var("ELYSIUM_ASSETS") {
        Ok(dir) => dir.into(),
        Err(_) => std::env::current_exe().ok().and_then(|p| p.parent().map(|d| d.join("assets"))).unwrap_or_else(|| "assets".into()),
    }
}

/// The id of image `name`, loading it the first time. None without a window.
#[cfg(feature = "gpu")]
pub(crate) fn load(name: &str) -> Result<Option<usize>, Ctl> {
    if let Some(id) = STATE.with(|s| s.borrow().image_ids.get(name).copied()) {
        return Ok(Some(id));
    }
    let path = assets().join(name);
    let image = read_asset(name)
        .and_then(|b| decode(&b))
        .map_err(|e| Ctl::Panic(format!("can't load the image {}: {}", path.display(), e)))?;
    Ok(Some(STATE.with(|s| {
        let mut s = s.borrow_mut();
        s.images.push(image);
        let id = s.images.len() - 1;
        s.image_ids.insert(name.to_string(), id);
        id
    })))
}

#[cfg(not(feature = "gpu"))]
pub(crate) fn load(_: &str) -> Result<Option<usize>, Ctl> {
    Ok(None)
}

thread_local! {
    /// The functions waiting for the picture of this frame (game.snapshot).
    static SNAPSHOTS: RefCell<Vec<V>> = const { RefCell::new(Vec::new()) };
}

/// The functions that asked for this frame's picture (none left after).
pub(crate) fn take_snapshots() -> Vec<V> {
    SNAPSHOTS.with(|s| std::mem::take(&mut *s.borrow_mut()))
}

/// Whether a function waits for this frame's picture.
pub(crate) fn snapshot_wanted() -> bool {
    SNAPSHOTS.with(|s| !s.borrow().is_empty())
}

/// RGBA pixels, w by h, as the bytes of a PNG file.
#[cfg(feature = "gpu")]
pub(crate) fn png_of(rgba: &[u8], w: u32, h: u32) -> Vec<u8> {
    let mut out = Vec::new();
    {
        let mut enc = png::Encoder::new(&mut out, w, h);
        enc.set_color(png::ColorType::Rgba);
        enc.set_depth(png::BitDepth::Eight);
        if let Ok(mut wr) = enc.write_header() {
            let _ = wr.write_image_data(rgba);
        }
    }
    out
}

/// Hand PNG bytes to the functions that asked for them.
pub(crate) fn give_snapshot(fs: Vec<V>, png: &[u8]) -> Result<(), Ctl> {
    for f in fs {
        let bytes = list(png.iter().map(|&b| V::Int(b as i64)).collect());
        crate::value::call(&f, vec![bytes])?;
    }
    Ok(())
}

/// A PNG file as RGBA bytes.
#[cfg(feature = "gpu")]
fn decode(bytes: &[u8]) -> Result<Image, String> {
    let mut decoder = png::Decoder::new(std::io::Cursor::new(bytes));
    decoder.set_transformations(png::Transformations::normalize_to_color8());
    let mut reader = decoder.read_info().map_err(|e| e.to_string())?;
    let mut buf = vec![0; reader.output_buffer_size().ok_or("the image is too big")?];
    let info = reader.next_frame(&mut buf).map_err(|e| e.to_string())?;
    let pixels = &buf[..info.line_size * info.height as usize];
    let rgba: Vec<u8> = match info.color_type {
        png::ColorType::Rgba => pixels.to_vec(),
        png::ColorType::Rgb => pixels.chunks_exact(3).flat_map(|p| [p[0], p[1], p[2], 255]).collect(),
        png::ColorType::GrayscaleAlpha => pixels.chunks_exact(2).flat_map(|p| [p[0], p[0], p[0], p[1]]).collect(),
        png::ColorType::Grayscale => pixels.iter().flat_map(|&g| [g, g, g, 255]).collect(),
        other => return Err(format!("unsupported colours ({:?})", other)),
    };
    Ok(Image { width: info.width, height: info.height, rgba, version: 0 })
}

pub fn call(name: &str, a: &[V]) -> Option<R> {
    Some(match name {
        "run" => run(a),
        "clear" => {
            let c = color(&a.first().cloned().unwrap_or(V::Nil));
            STATE.with(|s| {
                let mut s = s.borrow_mut();
                s.clear = c;
                s.reset();
            });
            Ok(V::Nil)
        }
        // A debug build's top-level values, for the inspector (Alt+Shift+D).
        "inspect" => {
            INSPECTOR.with(|i| i.borrow_mut().values = a.first().cloned());
            Ok(V::Nil)
        }
        "rect" => {
            let c = color(a.get(4).unwrap_or(&V::Nil));
            draw(|v| quad(v, num_at(a, 0), num_at(a, 1), num_at(a, 2), num_at(a, 3), c))
        }
        "circle" => {
            let (x, y, r) = (num_at(a, 0), num_at(a, 1), num_at(a, 2));
            let c = color(a.get(3).unwrap_or(&V::Nil));
            // Enough sides that the edge looks round at this size.
            let n = ((r * 1.5) as usize).clamp(12, 96);
            draw(|v| {
                for i in 0..n {
                    let t0 = i as f32 / n as f32 * std::f32::consts::TAU;
                    let t1 = (i + 1) as f32 / n as f32 * std::f32::consts::TAU;
                    tri(v, [(x, y), (x + r * t0.cos(), y + r * t0.sin()), (x + r * t1.cos(), y + r * t1.sin())], c);
                }
            })
        }
        "line" => {
            let (x1, y1, x2, y2) = (num_at(a, 0), num_at(a, 1), num_at(a, 2), num_at(a, 3));
            let c = color(a.get(4).unwrap_or(&V::Nil));
            let w = if a.len() > 5 && !matches!(a[5], V::Nil) { num_at(a, 5) } else { 2.0 };
            let len = ((x2 - x1).powi(2) + (y2 - y1).powi(2)).sqrt().max(0.0001);
            let (nx, ny) = (-(y2 - y1) / len * w / 2.0, (x2 - x1) / len * w / 2.0);
            draw(|v| {
                tri(v, [(x1 + nx, y1 + ny), (x2 + nx, y2 + ny), (x1 - nx, y1 - ny)], c);
                tri(v, [(x2 + nx, y2 + ny), (x2 - nx, y2 - ny), (x1 - nx, y1 - ny)], c);
            })
        }
        "font" => {
            let name = match a.first() {
                Some(V::Str(t)) => t.to_string(),
                _ => String::new(),
            };
            let weight = if a.len() > 1 && !matches!(a[1], V::Nil) { Some(num_at(a, 1)) } else { None };
            set_font(&name, weight);
            Ok(V::Nil)
        }
        "textWidth" => Ok(V::Float(text_width(&show(a.first().unwrap_or(&V::Nil)), num_at(a, 1)) as f64)),
        "text" => {
            let t = show(a.first().unwrap_or(&V::Nil));
            let (x, y, size) = (num_at(a, 1), num_at(a, 2), num_at(a, 3));
            let c = color(a.get(4).unwrap_or(&V::Nil));
            write_text(&t, x, y, size, c)
        }
        "image" => image(a),
        "sprite" => sprite(a),
        "sound" => {
            let volume = if a.len() > 1 && !matches!(a[1], V::Nil) { num_at(a, 1).clamp(0.0, 1.0) } else { 1.0 };
            sound(&show(a.first().unwrap_or(&V::Nil)), volume)
        }
        "tone" => {
            let freq = num_at(a, 0).max(1.0);
            let secs = num_at(a, 1).max(0.0);
            let volume = if a.len() > 2 && !matches!(a[2], V::Nil) { num_at(a, 2).clamp(0.0, 1.0) } else { 0.3 };
            tone(freq, secs, volume);
            Ok(V::Nil)
        }
        "keyDown" => Ok(V::Bool(STATE.with(|s| s.borrow().down.contains(&show(a.first().unwrap_or(&V::Nil)))))),
        "keyPressed" => Ok(V::Bool(STATE.with(|s| s.borrow().pressed.contains(&show(a.first().unwrap_or(&V::Nil)))))),
        "mouseX" => Ok(V::Float(STATE.with(|s| s.borrow().mouse.0))),
        "mouseY" => Ok(V::Float(STATE.with(|s| s.borrow().mouse.1))),
        "mouseDown" => Ok(V::Bool(STATE.with(|s| s.borrow().mouse_down))),
        "mousePressed" => Ok(V::Bool(STATE.with(|s| s.borrow().mouse_pressed))),
        "mouseButton" => Ok(V::Bool(STATE.with(|s| s.borrow().buttons.contains(&(num_at(a, 0) as u8))))),
        "mouseButtonPressed" => Ok(V::Bool(STATE.with(|s| s.borrow().buttons_pressed.contains(&(num_at(a, 0) as u8))))),
        "keysDown" | "keysPressed" => {
            let mut keys: Vec<String> = STATE.with(|s| {
                let s = s.borrow();
                if name == "keysDown" { s.down.iter().cloned().collect() } else { s.pressed.iter().cloned().collect() }
            });
            keys.sort();
            Ok(crate::value::list(keys.into_iter().map(crate::value::string).collect()))
        }
        "frame" => Ok(V::Int(STATE.with(|s| s.borrow().frame))),
        "pads" => Ok(V::Int(STATE.with(|s| s.borrow().pads.len()) as i64)),
        "padName" => Ok(crate::value::string(STATE.with(|s| s.borrow().pads.get(num_at(a, 0) as usize).map(|p| p.name.clone()).unwrap_or_default()))),
        "padButton" | "padAxis" | "padPressed" => {
            let (i, k) = (num_at(a, 0) as usize, num_at(a, 1) as usize);
            STATE.with(|s| {
                let s = s.borrow();
                let pad = s.pads.get(i);
                Ok(match name {
                    "padButton" => V::Float(pad.and_then(|p| p.buttons.get(k).copied()).unwrap_or(0.0)),
                    "padAxis" => V::Float(pad.and_then(|p| p.axes.get(k).copied()).unwrap_or(0.0)),
                    _ => {
                        let now = pad.and_then(|p| p.buttons.get(k).copied()).unwrap_or(0.0);
                        let before = s.pads_before.get(i).and_then(|b| b.get(k).copied()).unwrap_or(0.0);
                        V::Bool(now > 0.5 && before <= 0.5)
                    }
                })
            })
        }
        "wheel" => Ok(V::Float(STATE.with(|s| s.borrow().wheel))),
        // Files dropped on the window this frame: name, path, size in bytes, where.
        // game.loaded(name): whether a model or picture of the assets is
        // ready (asking starts loading it); game.preload(names) starts them.
        // Here the files are read at once, so they're ready when they exist.
        "loaded" => Ok(V::Bool(crate::game3d::ready(&a.first().map(show).unwrap_or_default()))),
        "preload" => {
            if let Some(V::List(l)) = a.first() {
                for name in l.borrow().iter() {
                    crate::game3d::ready(&show(name));
                }
            }
            Ok(V::Nil)
        }
        "drops" => Ok(crate::value::list(
            STATE
                .with(|s| s.borrow().drops.clone())
                .into_iter()
                .map(|(path, (x, y))| {
                    let p = std::path::Path::new(&path);
                    let name = p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| path.clone());
                    let size = std::fs::metadata(p).map(|m| m.len() as i64).unwrap_or(0);
                    crate::value::rec(vec![
                        ("name", crate::value::string(name)),
                        ("path", crate::value::string(path)),
                        ("size", V::Int(size)),
                        ("x", V::Float(x)),
                        ("y", V::Float(y)),
                    ])
                })
                .collect(),
        )),
        "filesOver" => Ok(V::Int(STATE.with(|s| s.borrow().files_over))),
        "touches" => Ok(V::Int(STATE.with(|s| s.borrow().touches.len()) as i64)),
        "touchX" | "touchY" => {
            let i = num_at(a, 0) as usize;
            let p = STATE.with(|s| s.borrow().touches.get(i).map(|t| t.1));
            Ok(V::Float(p.map_or(0.0, |(x, y)| if name == "touchX" { x } else { y })))
        }
        "cursor" => set_cursor(a),
        // `game.snapshot((png) -> ...)`: the picture of this frame, once it's
        // drawn, as the bytes of a PNG file.
        "snapshot" => {
            if let Some(f) = a.first() {
                SNAPSHOTS.with(|s| s.borrow_mut().push(f.clone()));
            }
            Ok(V::Nil)
        }
        // `game.viewport(x, y, w, h)`: 3D goes in that rectangle, with its
        // shape; no size (or `game.viewport()`) is the whole game again.
        "viewport" => {
            let r = [num_at(a, 0), num_at(a, 1), num_at(a, 2), num_at(a, 3)];
            STATE.with(|s| s.borrow_mut().viewport = if r[2] > 0.0 && r[3] > 0.0 { r } else { [0.0; 4] });
            Ok(V::Nil)
        }
        "minSize" => {
            let (w, h) = (num_at(a, 0) as f64, num_at(a, 1) as f64);
            STATE.with(|s| s.borrow_mut().min = (w.max(0.0), h.max(0.0)));
            Ok(V::Nil)
        }
        "scale" => Ok(V::Float(STATE.with(|s| {
            let k = s.borrow().scale;
            if k > 0.0 { k } else { 1.0 }
        }))),
        "width" => Ok(V::Float(STATE.with(|s| s.borrow().size.0))),
        // The 3D is drawn by the GPU here (natively, and on WebGPU, which is
        // this runtime too): fog, soft corners, bloom and the rest at each pixel.
        "gpu" => Ok(V::Bool(true)),
        "height" => Ok(V::Float(STATE.with(|s| s.borrow().size.1))),
        "time" => Ok(V::Float(STATE.with(|s| s.borrow().time))),
        "video" => video(a),
        "camera" | "light" | "addLight" | "lamp" | "spot" | "shadows" | "shadowArea" | "fog" | "occlusion" | "bounce" | "skyLight" | "antialias" | "decal" | "filtering" | "grade" | "volumetric" | "probe" | "sky" | "bloom" | "tonemap" | "exposure" | "pose" | "animations" | "material" | "cube" | "box" | "sphere" | "plane" | "model" | "mesh" | "push" | "pop" | "translate" | "rotate" | "scaleBy" => return crate::game3d::call(name, a),
        "ui" => crate::game_ui::ui(a),
        "uiLayout" => crate::game_ui::ui_layout(a),
        "videoTime" => Ok(V::Float(video_clock(a).0)),
        "videoDone" => Ok(V::Bool(video_clock(a).1)),
        _ => return None,
    })
}

/// A square wave of `freq` Hz for `secs` seconds at `volume`, faded in and
/// out over 5 ms so it doesn't click: every target plays the same wave.
pub fn square(freq: f32, secs: f32, volume: f32, rate: u32) -> Vec<f32> {
    let n = (secs * rate as f32) as usize;
    let fade = (rate as f32 * 0.005).max(1.0);
    (0..n)
        .map(|i| {
            let phase = (i as f32 * freq / rate as f32) % 1.0;
            let env = (i as f32 / fade).min((n - i) as f32 / fade).min(1.0);
            (if phase < 0.5 { 0.5 } else { -0.5 }) * volume * env
        })
        .collect()
}

#[cfg(feature = "gpu")]
fn tone(freq: f32, secs: f32, volume: f32) {
    if std::env::var("ELYSIUM_GAME_CAPTURE").is_err() {
        let clip = crate::game_window::Clip { samples: std::sync::Arc::new(square(freq, secs, 1.0, 48000)), rate: 48000 };
        crate::game_window::play(&clip, volume);
    }
}

#[cfg(not(feature = "gpu"))]
fn tone(_: f32, _: f32, _: f32) {}

/// `game.sound(name, volume?)`: play the WAV file `assets/<name>` once.
/// It's read the first time; a missing or unreadable file stops the game.
#[cfg(feature = "gpu")]
fn sound(name: &str, volume: f32) -> R {
    thread_local! {
        static CLIPS: RefCell<std::collections::HashMap<String, crate::game_window::Clip>> = RefCell::new(Default::default());
    }
    let clip = match CLIPS.with(|c| c.borrow().get(name).cloned()) {
        Some(c) => c,
        None => {
            let path = assets().join(name);
            let fail = |e: String| Ctl::Panic(format!("can't play the sound {}: {}", path.display(), e));
            let bytes = read_asset(name).map_err(fail)?;
            let (samples, rate) = wav(&bytes).map_err(fail)?;
            let clip = crate::game_window::Clip { samples: std::sync::Arc::new(samples), rate };
            CLIPS.with(|c| c.borrow_mut().insert(name.to_string(), clip.clone()));
            clip
        }
    };
    if std::env::var("ELYSIUM_GAME_CAPTURE").is_err() {
        crate::game_window::play(&clip, volume);
    }
    Ok(V::Nil)
}

#[cfg(not(feature = "gpu"))]
fn sound(_: &str, _: f32) -> R {
    Ok(V::Nil)
}

/// A WAV file as mono samples (-1..1) and their rate: 8, 16, 24 or 32-bit
/// PCM, or 32-bit float, with any number of channels (averaged).
pub fn wav(bytes: &[u8]) -> Result<(Vec<f32>, u32), String> {
    if bytes.len() < 12 || &bytes[0..4] != b"RIFF" || &bytes[8..12] != b"WAVE" {
        return Err("not a WAV file".into());
    }
    let u16_at = |i: usize| u16::from_le_bytes([bytes[i], bytes[i + 1]]);
    let u32_at = |i: usize| u32::from_le_bytes([bytes[i], bytes[i + 1], bytes[i + 2], bytes[i + 3]]);
    let (mut format, mut channels, mut rate, mut bits) = (0u16, 0usize, 0u32, 0u16);
    let mut i = 12;
    while i + 8 <= bytes.len() {
        let (id, len) = (&bytes[i..i + 4], u32_at(i + 4) as usize);
        let body = i + 8;
        let end = (body + len).min(bytes.len());
        if id == b"fmt " && len >= 16 {
            format = u16_at(body);
            channels = u16_at(body + 2).max(1) as usize;
            rate = u32_at(body + 4);
            bits = u16_at(body + 14);
            // WAVE_FORMAT_EXTENSIBLE: the real format starts the sub-format.
            if format == 0xFFFE && len >= 26 {
                format = u16_at(body + 24);
            }
        } else if id == b"data" {
            if rate == 0 {
                return Err("the file has no format before its data".into());
            }
            let data = &bytes[body..end];
            let size = (bits / 8) as usize;
            let read = |c: &[u8]| -> f32 {
                match (format, bits) {
                    (1, 8) => (c[0] as f32 - 128.0) / 128.0,
                    (1, 16) => i16::from_le_bytes([c[0], c[1]]) as f32 / 32768.0,
                    (1, 24) => (i32::from_le_bytes([0, c[0], c[1], c[2]]) >> 8) as f32 / 8388608.0,
                    (1, 32) => i32::from_le_bytes([c[0], c[1], c[2], c[3]]) as f32 / 2147483648.0,
                    (3, 32) => f32::from_le_bytes([c[0], c[1], c[2], c[3]]),
                    _ => 0.0,
                }
            };
            if !matches!((format, bits), (1, 8) | (1, 16) | (1, 24) | (1, 32) | (3, 32)) {
                return Err(format!("unsupported sample format ({} with {} bits)", format, bits));
            }
            let frame = size * channels;
            let samples = data
                .chunks_exact(frame)
                .map(|f| f.chunks_exact(size).map(read).sum::<f32>() / channels as f32)
                .collect();
            return Ok((samples, rate));
        }
        i = body + len + (len & 1);
    }
    Err("the file has no sound data".into())
}

#[cfg(not(feature = "gpu"))]
fn run(_: &[V]) -> R {
    panic("this program was built without a window (the runtime's `game` feature); build it with `elysium run`")
}

#[cfg(feature = "gpu")]
fn run(a: &[V]) -> R {
    let title = show(a.first().unwrap_or(&V::Nil));
    let (w, h) = (num_at(a, 1) as f64, num_at(a, 2) as f64);
    let frame = a.get(3).cloned().unwrap_or(V::Nil);
    // No size: the game fills its window, starting at 960 × 640 points.
    let fill = w <= 0.0 && h <= 0.0;
    let (w, h) = if fill {
        let min = STATE.with(|s| s.borrow().min);
        fill_size(960.0, 640.0, min).0
    } else {
        (w, h)
    };
    STATE.with(|s| {
        let mut s = s.borrow_mut();
        s.size = (w, h);
        s.fill = fill;
    });
    crate::game_window::run(title, w, h, frame)
}

// ---------- text ----------

/// `game.font(name, weight)`: what game.text and game.ui draw with from now
/// on: a family ("Georgia"), a font file of the assets ("fonts/Geist.ttf"),
/// or the theme's "heading" or "body" font. "" goes back to the default,
/// bold monospace with each letter 0.6 of the size across.
pub(crate) fn set_font(name: &str, weight: Option<f32>) {
    let name = match name {
        "heading" => theme_text("headingFont").or_else(|| theme_text("font")).unwrap_or_default(),
        "body" => theme_text("font").unwrap_or_default(),
        n => n.to_string(),
    };
    let choice = (!name.trim().is_empty()).then(|| (name.trim().to_string(), weight.unwrap_or(400.0).clamp(1.0, 1000.0)));
    FONT.with(|f| *f.borrow_mut() = choice);
}

fn theme_text(key: &str) -> Option<String> {
    match crate::theme::value(key)? {
        V::Str(t) if !t.is_empty() => Some(t.to_string()),
        _ => None,
    }
}

thread_local! {
    /// The font game.text draws with (its name and weight); None: the default.
    static FONT: RefCell<Option<(String, f32)>> = const { RefCell::new(None) };
}

pub(crate) fn font_choice() -> Option<(String, f32)> {
    FONT.with(|f| f.borrow().clone())
}

/// How wide `t` is at `size`, in game pixels: measured in the chosen font,
/// or 0.6 of the size a letter in the default one.
pub fn text_width(t: &str, size: f32) -> f32 {
    #[cfg(feature = "gpu")]
    {
        if let Some(w) = font_atlas::width(t, size) {
            return w;
        }
    }
    t.chars().count() as f32 * size * 0.6
}

/// Text `size` tall at x, y. In a browser the letters come from its own
/// fonts (every alphabet, ², ₫, Vietnamese), as on the canvas target, and a
/// window with the system's monospace font; without one, the 5×7 font below. Each letter is 0.6 of `size`
/// across, on every target.
/// The inspector a debug build's game window has: shown with Alt+Shift+D,
/// as on a debug web page.
#[derive(Default)]
struct Inspector {
    /// `() -> {name: value, ...}`: the program's top-level values.
    values: Option<V>,
    shown: bool,
    fps: f64,
}

thread_local! {
    static INSPECTOR: RefCell<Inspector> = RefCell::new(Inspector::default());
}

/// A value as the inspector shows it: on one line, cut to 40 characters.
fn inspected(v: &V) -> String {
    let t: String = show(v).chars().map(|c| if c == '\n' { ' ' } else { c }).collect();
    if t.chars().count() > 40 { t.chars().take(39).collect::<String>() + "…" } else { t }
}

/// After a frame: Alt+Shift+D shows or hides the inspector, which is drawn
/// over the game with its own drawing: frames a second, then each
/// top-level value. Only a debug build gives it values to show.
pub fn draw_inspector(dt: f64) -> Result<(), Ctl> {
    let Some(values) = INSPECTOR.with(|i| i.borrow().values.clone()) else { return Ok(()) };
    let toggle = STATE.with(|s| {
        let s = s.borrow();
        let held = |a: &str, b: &str| s.down.contains(a) || s.down.contains(b);
        s.pressed.contains("KeyD") && held("AltLeft", "AltRight") && held("ShiftLeft", "ShiftRight")
    });
    let shown = INSPECTOR.with(|i| {
        let mut i = i.borrow_mut();
        if toggle {
            i.shown = !i.shown;
        }
        if dt > 0.0 {
            // Smoothed, so the number can be read.
            let now = 1.0 / dt;
            i.fps = if i.fps == 0.0 { now } else { i.fps * 0.9 + now * 0.1 };
        }
        i.shown
    });
    if !shown {
        return Ok(());
    }
    let fps = INSPECTOR.with(|i| i.borrow().fps);
    let mut lines = vec![format!("{:.0} frames a second", fps)];
    if let V::Rec(r) = crate::value::call(&values, vec![])? {
        for (k, v) in r.borrow().iter() {
            lines.push(format!("{} = {}", k, inspected(v)));
        }
    }
    let (size, line) = (13.0f32, 18.0f32);
    let h = 14.0 + line * lines.len() as f32;
    draw(|v| quad(v, 8.0, 8.0, 300.0, h, [0.11, 0.11, 0.13, 0.88]))?;
    for (n, t) in lines.iter().enumerate() {
        let c = if n == 0 { [0.82, 0.74, 1.0, 1.0] } else { [0.93, 0.93, 0.95, 1.0] };
        write_text(t, 16.0, 15.0 + line * n as f32, size, c)?;
    }
    Ok(())
}

fn write_text(t: &str, x: f32, y: f32, size: f32, c: [f32; 4]) -> R {
    #[cfg(feature = "gpu")]
    {
        if font_atlas::write(t, x, y, size, c) {
            return Ok(V::Nil);
        }
    }
    draw(|v| text(v, t, x, y, size, c))
}

/// Letters drawn once each (white, at the screen's own pixel size) into
/// one picture, a glyph atlas, and then tinted. A browser draws them with
/// its fonts; a window with the system's monospace font (Menlo, DejaVu Sans
/// Mono, Consolas: the browser's list).
#[cfg(feature = "gpu")]
mod font_atlas {
    use super::*;

    const SIDE: u32 = 1024;

    struct Atlas {
        id: usize,
        /// Where the next letter goes: x, y, and the height of the row.
        at: (u32, u32, u32),
        /// Each letter of a face at a pixel size: its place in the atlas (x, y, w, h).
        cells: std::collections::HashMap<(usize, char, u32), (u32, u32, u32, u32)>,
    }

    thread_local! {
        static ATLAS: RefCell<Option<Atlas>> = const { RefCell::new(None) };
        /// The fonts game.font chose: face 1 is the first (0 is the default).
        static FACES: RefCell<Vec<Face>> = const { RefCell::new(Vec::new()) };
    }

    /// A font game.font chose: its file read (a font of the assets, or the
    /// system's for a family), or, in a browser, a family its canvas draws.
    struct Face {
        key: (String, u32),
        font: Option<ab_glyph::FontVec>,
        #[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
        css: String,
    }

    /// The chosen font's face number (0: the default).
    fn face() -> usize {
        let Some((name, weight)) = font_choice() else { return 0 };
        let key = (name.clone(), weight.round() as u32);
        FACES.with(|f| {
            let mut faces = f.borrow_mut();
            if let Some(i) = faces.iter().position(|x| x.key == key) {
                return i + 1;
            }
            let font = open_font(&name, weight);
            let generic = ["serif", "sans-serif", "monospace", "system-ui", "cursive"];
            let family = if generic.contains(&name.as_str()) { name.clone() } else { format!("\"{}\"", name.replace('"', "")) };
            faces.push(Face { key, font, css: format!("{} {{}}px {}, system-ui, sans-serif", weight.round(), family) });
            faces.len()
        })
    }

    /// A font file of the assets ("fonts/Geist.ttf", or "assets/fonts/..."),
    /// or a family installed on this computer, at `weight` (a variable
    /// font's wght axis).
    fn open_font(name: &str, weight: f32) -> Option<ab_glyph::FontVec> {
        let lower = name.to_ascii_lowercase();
        let bytes = if [".ttf", ".otf", ".ttc"].iter().any(|e| lower.ends_with(e)) {
            let rel = name.strip_prefix("assets/").unwrap_or(name);
            super::asset_bytes(rel).or_else(|| std::fs::read(name).ok())?
        } else {
            #[cfg(not(target_arch = "wasm32"))]
            {
                std::fs::read(system_font(name, weight)?).ok()?
            }
            #[cfg(target_arch = "wasm32")]
            {
                return None;
            }
        };
        let mut f = ab_glyph::FontVec::try_from_vec(bytes).ok()?;
        ab_glyph::VariableFont::set_variation(&mut f, b"wght", weight);
        Some(f)
    }

    /// Where this computer keeps a family's file: one named for it (bold
    /// for a weight of 600 and up, if there's one), in the system's font
    /// folders. serif, sans-serif and system-ui are the system's own.
    #[cfg(not(target_arch = "wasm32"))]
    fn system_font(family: &str, weight: f32) -> Option<std::path::PathBuf> {
        let family = match family {
            "serif" => "Georgia",
            "sans-serif" | "system-ui" => "Helvetica",
            f => f,
        };
        let mut dirs: Vec<std::path::PathBuf> = ["/System/Library/Fonts", "/System/Library/Fonts/Supplemental", "/Library/Fonts", "/usr/share/fonts", "/usr/local/share/fonts", "C:\\Windows\\Fonts"].iter().map(Into::into).collect();
        if let Some(home) = std::env::var_os("HOME") {
            dirs.push(std::path::Path::new(&home).join("Library/Fonts"));
            dirs.push(std::path::Path::new(&home).join(".local/share/fonts"));
        }
        let squash = |s: &str| s.chars().filter(|c| c.is_alphanumeric()).collect::<String>().to_ascii_lowercase();
        let want = squash(family);
        let mut found: Vec<std::path::PathBuf> = Vec::new();
        fn walk(dir: &std::path::Path, depth: u32, out: &mut Vec<std::path::PathBuf>) {
            let Ok(entries) = std::fs::read_dir(dir) else { return };
            for e in entries.flatten() {
                let p = e.path();
                if p.is_dir() && depth < 3 {
                    walk(&p, depth + 1, out);
                } else if p.extension().and_then(|x| x.to_str()).is_some_and(|x| ["ttf", "otf"].contains(&x.to_ascii_lowercase().as_str())) {
                    out.push(p);
                }
            }
        }
        for d in &dirs {
            walk(d, 0, &mut found);
        }
        let stem = |p: &std::path::PathBuf| squash(p.file_stem().and_then(|s| s.to_str()).unwrap_or(""));
        let bold = [format!("{}bold", want), format!("{}bd", want), format!("{}b", want)];
        let plain = [want.clone(), format!("{}regular", want), format!("{}variable", want)];
        let pick = |names: &[String]| found.iter().find(|p| names.contains(&stem(p))).cloned();
        if weight >= 600.0 {
            if let Some(p) = pick(&bold) {
                return Some(p);
            }
        }
        pick(&plain).or_else(|| found.iter().find(|p| stem(p).starts_with(&want)).cloned())
    }

    /// The width of `t` at `size` in the chosen font (None: the default font).
    pub(crate) fn width(t: &str, size: f32) -> Option<f32> {
        let f = face();
        if f == 0 {
            return None;
        }
        Some(t.chars().map(|ch| advance(f, ch, size)).sum())
    }

    /// How far a letter of face `f` moves the next one, `size` tall.
    fn advance(f: usize, ch: char, size: f32) -> f32 {
        use ab_glyph::{Font, ScaleFont};
        let from_font = FACES.with(|faces| {
            let faces = faces.borrow();
            let font = faces.get(f - 1)?.font.as_ref()?;
            let (ascent, descent) = (font.ascent_unscaled(), font.descent_unscaled());
            let em = font.units_per_em().unwrap_or(ascent - descent);
            let scale = ab_glyph::PxScale::from(size * (ascent - descent) / em);
            Some(font.as_scaled(scale).h_advance(font.glyph_id(ch)))
        });
        if let Some(a) = from_font {
            return a;
        }
        #[cfg(target_arch = "wasm32")]
        {
            if let Some(a) = canvas_advance(f, ch, size) {
                return a;
            }
        }
        size * 0.6
    }

    /// Room above a letter for stacked marks (Ế, Ấ).
    fn pad_of(px: u32) -> u32 {
        (px as f64 * 0.35).ceil() as u32
    }

    /// The letter's picture (w, h, rgba), white with its edges see-through:
    /// its top `pad` + 1 pixels down, `px` tall, at 1 pixel from the left.
    #[cfg(target_arch = "wasm32")]
    fn raster_default(ch: char, px: u32, pad: u32) -> Option<(u32, u32, Vec<u8>)> {
        canvas_letter(&format!("bold {}px ui-monospace, Menlo, Consolas, monospace", px), ch, px, pad, true)
    }

    /// A letter of a family the browser has, face `f`'s.
    #[cfg(target_arch = "wasm32")]
    fn canvas_raster(f: usize, ch: char, px: u32, pad: u32) -> Option<(u32, u32, Vec<u8>)> {
        let css = FACES.with(|faces| faces.borrow().get(f - 1).map(|x| x.css.replacen("{}", &px.to_string(), 1)))?;
        canvas_letter(&css, ch, px, pad, false)
    }

    /// How far a letter of face `f` moves the next one, measured by the browser.
    #[cfg(target_arch = "wasm32")]
    fn canvas_advance(f: usize, ch: char, size: f32) -> Option<f32> {
        let css = FACES.with(|faces| faces.borrow().get(f - 1).map(|x| x.css.replacen("{}", "100", 1)))?;
        CTX.with(|ctx| {
            let ctx = ctx.as_ref()?;
            ctx.set_font(&css);
            ctx.measure_text(&ch.to_string()).ok().map(|m| m.width() as f32 * size / 100.0)
        })
    }

    #[cfg(target_arch = "wasm32")]
    thread_local! {
        static CTX: Option<web_sys::CanvasRenderingContext2d> = (|| {
            use wasm_bindgen::JsCast;
            let doc = web_sys::window()?.document()?;
            let canvas: web_sys::HtmlCanvasElement = doc.create_element("canvas").ok()?.dyn_into().ok()?;
            canvas.set_width(256);
            canvas.set_height(256);
            canvas.get_context("2d").ok()??.dyn_into().ok()
        })();
    }

    /// A letter drawn by the browser in the CSS font `css`.
    #[cfg(target_arch = "wasm32")]
    fn canvas_letter(css: &str, ch: char, px: u32, pad: u32, mono: bool) -> Option<(u32, u32, Vec<u8>)> {
        CTX.with(|ctx| {
            let ctx = ctx.as_ref()?;
            ctx.set_font(css);
            let text = ch.to_string();
            let wide = ctx.measure_text(&text).map(|m| m.width()).unwrap_or(px as f64 * 0.6);
            let (w, h) = cell_size(wide, if mono { px } else { 0 }, px, pad);
            ctx.clear_rect(0.0, 0.0, 256.0, 256.0);
            ctx.set_text_baseline("top");
            ctx.set_fill_style_str("#ffffff");
            let _ = ctx.fill_text(&text, 1.0, 1.0 + pad as f64 + px as f64 * 0.1);
            let data = ctx.get_image_data(0.0, 0.0, w as f64, h as f64).ok()?.data().0;
            Some((w, h, data))
        })
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn raster_default(ch: char, px: u32, pad: u32) -> Option<(u32, u32, Vec<u8>)> {
        thread_local! {
            static FONTS: Vec<ab_glyph::FontVec> = system_fonts();
        }
        FONTS.with(|fonts| {
            // The first font that has the letter, as a browser falls back.
            use ab_glyph::Font;
            let font = fonts.iter().find(|f| f.glyph_id(ch).0 != 0)?;
            Some(glyph(font, ch, px, pad, true))
        })
    }

    /// A letter of `font`, as `raster` gives it. `mono`: at least 0.6 of
    /// `px` wide (the default font's cells).
    fn glyph(font: &ab_glyph::FontVec, ch: char, px: u32, pad: u32, mono: bool) -> (u32, u32, Vec<u8>) {
        use ab_glyph::{Font, ScaleFont};
        let id = font.glyph_id(ch);
        // `px` is the em, as in a browser: the font's own height is more.
        let (ascent, descent) = (font.ascent_unscaled(), font.descent_unscaled());
        let em = font.units_per_em().unwrap_or(ascent - descent);
        let scale = ab_glyph::PxScale::from(px as f32 * (ascent - descent) / em);
        let wide = font.as_scaled(scale).h_advance(id) as f64;
        let outline = font.outline_glyph(id.with_scale_and_position(scale, ab_glyph::point(1.0, 0.0)));
        // Room for a letter that reaches past its advance (an italic f).
        let reach = outline.as_ref().map_or(0.0, |o| o.px_bounds().max.x as f64);
        let (w, h) = cell_size(if mono { wide } else { wide.max(reach) }, if mono { px } else { 0 }, px, pad);
        // A browser's "top" is the em's top: the baseline is the ascent's share of the em below it.
        let baseline = 1.0 + pad as f32 + px as f32 * 0.1 + px as f32 * ascent / (ascent - descent);
        let mut rgba = vec![0u8; (w * h * 4) as usize];
        if let Some(outline) = font.outline_glyph(id.with_scale_and_position(scale, ab_glyph::point(1.0, baseline))) {
            let b = outline.px_bounds();
            outline.draw(|x, y, cover| {
                let (x, y) = (b.min.x as i32 + x as i32, b.min.y as i32 + y as i32);
                if x >= 0 && y >= 0 && (x as u32) < w && (y as u32) < h {
                    let at = ((y as u32 * w + x as u32) * 4) as usize;
                    rgba[at..at + 4].copy_from_slice(&[255, 255, 255, (cover.min(1.0) * 255.0) as u8]);
                }
            });
        }
        (w, h, rgba)
    }

    /// Letter `ch` of face `f` (0: the default font), `px` tall.
    fn raster(f: usize, ch: char, px: u32, pad: u32) -> Option<(u32, u32, Vec<u8>)> {
        if f == 0 {
            return raster_default(ch, px, pad);
        }
        let from_font = FACES.with(|faces| {
            use ab_glyph::Font;
            let faces = faces.borrow();
            let font = faces.get(f - 1)?.font.as_ref()?;
            // A letter the font lacks comes from the default fonts.
            (font.glyph_id(ch).0 != 0).then(|| glyph(font, ch, px, pad, false))
        });
        if from_font.is_some() {
            return from_font;
        }
        #[cfg(target_arch = "wasm32")]
        {
            if let Some(r) = canvas_raster(f, ch, px, pad) {
                return Some(r);
            }
        }
        raster_default(ch, px, pad)
    }

    /// The bold monospace font the browser would pick, from where each
    /// system keeps it, then fonts for the letters it lacks (none: the 5×7
    /// font is used).
    #[cfg(not(target_arch = "wasm32"))]
    fn system_fonts() -> Vec<ab_glyph::FontVec> {
        const MONO: &[(&str, u32)] = &[
            ("/System/Library/Fonts/Menlo.ttc", 1),
            ("/System/Library/Fonts/SFNSMono.ttf", 0),
            ("/usr/share/fonts/truetype/dejavu/DejaVuSansMono-Bold.ttf", 0),
            ("/usr/share/fonts/dejavu/DejaVuSansMono-Bold.ttf", 0),
            ("/usr/share/fonts/TTF/DejaVuSansMono-Bold.ttf", 0),
            ("/usr/share/fonts/dejavu-sans-mono-fonts/DejaVuSansMono-Bold.ttf", 0),
            ("/usr/share/fonts/truetype/liberation/LiberationMono-Bold.ttf", 0),
            ("/usr/share/fonts/truetype/noto/NotoSansMono-Bold.ttf", 0),
            ("C:\\Windows\\Fonts\\consolab.ttf", 0),
            ("C:\\Windows\\Fonts\\courbd.ttf", 0),
        ];
        const MORE: &[(&str, u32)] = &[
            ("/System/Library/Fonts/SFNSMono.ttf", 0),
            ("/System/Library/Fonts/Supplemental/Courier New Bold.ttf", 0),
            ("/System/Library/Fonts/Supplemental/Arial Bold.ttf", 0),
            ("/System/Library/Fonts/Supplemental/Arial Unicode.ttf", 0),
            ("/usr/share/fonts/truetype/dejavu/DejaVuSans-Bold.ttf", 0),
            ("/usr/share/fonts/truetype/noto/NotoSans-Bold.ttf", 0),
            ("C:\\Windows\\Fonts\\arialbd.ttf", 0),
            ("C:\\Windows\\Fonts\\seguisb.ttf", 0),
        ];
        // A variable font (SF Mono) at its bold weight.
        let open = |&(path, index): &(&str, u32)| {
            let mut f = ab_glyph::FontVec::try_from_vec_and_index(std::fs::read(path).ok()?, index).ok()?;
            ab_glyph::VariableFont::set_variation(&mut f, b"wght", 700.0);
            Some(f)
        };
        let mut fonts: Vec<_> = MONO.iter().find_map(open).into_iter().collect();
        if !fonts.is_empty() {
            fonts.extend(MORE.iter().filter_map(open));
        }
        fonts
    }

    /// A cell `wide` across (at least 0.6 of `least`), for a letter `px` tall.
    fn cell_size(wide: f64, least: u32, px: u32, pad: u32) -> (u32, u32) {
        ((wide.max(least as f64 * 0.6).ceil() as u32 + 2).min(255), ((px as f64 * 1.3).ceil() as u32 + 2 + pad).min(255))
    }

    /// Letter `ch`, `px` tall, in the atlas (None when it can't be drawn).
    fn cell(a: &mut Atlas, f: usize, ch: char, px: u32) -> Option<(u32, u32, u32, u32)> {
        if let Some(c) = a.cells.get(&(f, ch, px)) {
            return Some(*c);
        }
        let (w, h, data) = raster(f, ch, px, pad_of(px))?;
        // A full atlas starts again: this frame's letters are drawn anew.
        if a.at.0 + w > SIDE {
            a.at = (0, a.at.1 + a.at.2, 0);
        }
        if a.at.1 + h > SIDE {
            a.cells.clear();
            a.at = (0, 0, 0);
        }
        let (x0, y0) = (a.at.0, a.at.1);
        STATE.with(|s| {
            let mut s = s.borrow_mut();
            let img = &mut s.images[a.id];
            for row in 0..h {
                let from = (row * w * 4) as usize;
                let to = (((y0 + row) * SIDE + x0) * 4) as usize;
                img.rgba[to..to + (w * 4) as usize].copy_from_slice(&data[from..from + (w * 4) as usize]);
            }
            img.version = img.version.wrapping_add(1);
        });
        a.at = (x0 + w, y0, a.at.2.max(h));
        a.cells.insert((f, ch, px), (x0, y0, w, h));
        Some((x0, y0, w, h))
    }

    /// Screen pixels per game pixel.
    fn ratio() -> f32 {
        let r = STATE.with(|s| s.borrow().ratio);
        if r > 0.0 {
            return r;
        }
        #[cfg(target_arch = "wasm32")]
        {
            return web_sys::window().map(|w| w.device_pixel_ratio() as f32).unwrap_or(1.0).max(1.0);
        }
        #[allow(unreachable_code)]
        1.0
    }

    /// Draws `t`; false when there are no letters to draw it with (no font):
    /// then the 5×7 font draws it.
    pub(crate) fn write(t: &str, x: f32, y: f32, size: f32, c: [f32; 4]) -> bool {
        #[cfg(not(target_arch = "wasm32"))]
        if raster_default('M', 8, 0).is_none() && face() == 0 {
            return false;
        }
        let ratio = ratio();
        let px = ((size * ratio).round() as u32).clamp(1, 190);
        let pad = pad_of(px);
        ATLAS.with(|atlas| {
            let mut atlas = atlas.borrow_mut();
            let a = atlas.get_or_insert_with(|| {
                let id = STATE.with(|s| {
                    let mut s = s.borrow_mut();
                    s.images.push(Image { width: SIDE, height: SIDE, rgba: vec![0; (SIDE * SIDE * 4) as usize], version: 0 });
                    s.images.len() - 1
                });
                Atlas { id, at: (0, 0, 0), cells: Default::default() }
            });
            let mut quads = Vec::new();
            // The default font's letters are 0.6 of the size apart; a chosen
            // font's, its own advances (measured at the screen's pixel size).
            let f = face();
            let mut left = x;
            for ch in t.chars() {
                let step = if f == 0 { size * 0.6 } else { advance(f, ch, px as f32) / ratio };
                if !ch.is_whitespace() {
                    if let Some(cell) = cell(a, f, ch, px) {
                        quads.push((left - 1.0 / ratio, y - (1 + pad) as f32 / ratio, cell));
                    }
                }
                left += step;
            }
            let side = SIDE as f32;
            STATE.with(|s| {
                let mut s = s.borrow_mut();
                s.using(a.id as i32);
                for (left, top, (cx, cy, w, h)) in quads {
                    let (qw, qh) = (w as f32 / ratio, h as f32 / ratio);
                    let (u0, v0, u1, v1) = (cx as f32 / side, cy as f32 / side, (cx + w) as f32 / side, (cy + h) as f32 / side);
                    for (px, py, u, v) in [(left, top, u0, v0), (left + qw, top, u1, v0), (left, top + qh, u0, v1), (left + qw, top, u1, v0), (left + qw, top + qh, u1, v1), (left, top + qh, u0, v1)] {
                        s.verts.extend_from_slice(&[px, py, u, v, c[0], c[1], c[2], c[3]]);
                    }
                }
            });
            true
        })
    }
}

// The window's font: 5×7 dots drawn as squares.

/// `size` is the line height; letters are 0.6 of it wide (like a
/// monospace font on the web), each dot `size / 10` across.
fn text(v: &mut Vec<f32>, t: &str, x: f32, y: f32, size: f32, c: [f32; 4]) {
    let dot = size / 10.0;
    let top = y + dot * 1.5;
    for (i, ch) in t.chars().enumerate() {
        let rows = glyph(ch);
        let left = x + i as f32 * dot * 6.0;
        for (r, bits) in rows.iter().enumerate() {
            for col in 0..5 {
                if bits & (0b10000 >> col) != 0 {
                    quad(v, left + col as f32 * dot, top + r as f32 * dot, dot, dot, c);
                }
            }
        }
    }
}

/// Seven rows of five dots (the high bit is the left dot). Lowercase letters
/// are drawn as capitals; a character without a glyph is a hollow box.
fn glyph(c: char) -> [u8; 7] {
    match c.to_ascii_uppercase() {
        ' ' => [0, 0, 0, 0, 0, 0, 0],
        'A' => [0b01110, 0b10001, 0b10001, 0b11111, 0b10001, 0b10001, 0b10001],
        'B' => [0b11110, 0b10001, 0b10001, 0b11110, 0b10001, 0b10001, 0b11110],
        'C' => [0b01110, 0b10001, 0b10000, 0b10000, 0b10000, 0b10001, 0b01110],
        'D' => [0b11110, 0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b11110],
        'E' => [0b11111, 0b10000, 0b10000, 0b11110, 0b10000, 0b10000, 0b11111],
        'F' => [0b11111, 0b10000, 0b10000, 0b11110, 0b10000, 0b10000, 0b10000],
        'G' => [0b01110, 0b10001, 0b10000, 0b10111, 0b10001, 0b10001, 0b01111],
        'H' => [0b10001, 0b10001, 0b10001, 0b11111, 0b10001, 0b10001, 0b10001],
        'I' => [0b01110, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100, 0b01110],
        'J' => [0b00111, 0b00010, 0b00010, 0b00010, 0b00010, 0b10010, 0b01100],
        'K' => [0b10001, 0b10010, 0b10100, 0b11000, 0b10100, 0b10010, 0b10001],
        'L' => [0b10000, 0b10000, 0b10000, 0b10000, 0b10000, 0b10000, 0b11111],
        'M' => [0b10001, 0b11011, 0b10101, 0b10101, 0b10001, 0b10001, 0b10001],
        'N' => [0b10001, 0b10001, 0b11001, 0b10101, 0b10011, 0b10001, 0b10001],
        'O' => [0b01110, 0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b01110],
        'P' => [0b11110, 0b10001, 0b10001, 0b11110, 0b10000, 0b10000, 0b10000],
        'Q' => [0b01110, 0b10001, 0b10001, 0b10001, 0b10101, 0b10010, 0b01101],
        'R' => [0b11110, 0b10001, 0b10001, 0b11110, 0b10100, 0b10010, 0b10001],
        'S' => [0b01111, 0b10000, 0b10000, 0b01110, 0b00001, 0b00001, 0b11110],
        'T' => [0b11111, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100],
        'U' => [0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b01110],
        'V' => [0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b01010, 0b00100],
        'W' => [0b10001, 0b10001, 0b10001, 0b10101, 0b10101, 0b10101, 0b01010],
        'X' => [0b10001, 0b10001, 0b01010, 0b00100, 0b01010, 0b10001, 0b10001],
        'Y' => [0b10001, 0b10001, 0b10001, 0b01010, 0b00100, 0b00100, 0b00100],
        'Z' => [0b11111, 0b00001, 0b00010, 0b00100, 0b01000, 0b10000, 0b11111],
        '0' => [0b01110, 0b10001, 0b10011, 0b10101, 0b11001, 0b10001, 0b01110],
        '1' => [0b00100, 0b01100, 0b00100, 0b00100, 0b00100, 0b00100, 0b01110],
        '2' => [0b01110, 0b10001, 0b00001, 0b00010, 0b00100, 0b01000, 0b11111],
        '3' => [0b11111, 0b00010, 0b00100, 0b00010, 0b00001, 0b10001, 0b01110],
        '4' => [0b00010, 0b00110, 0b01010, 0b10010, 0b11111, 0b00010, 0b00010],
        '5' => [0b11111, 0b10000, 0b11110, 0b00001, 0b00001, 0b10001, 0b01110],
        '6' => [0b00110, 0b01000, 0b10000, 0b11110, 0b10001, 0b10001, 0b01110],
        '7' => [0b11111, 0b00001, 0b00010, 0b00100, 0b01000, 0b01000, 0b01000],
        '8' => [0b01110, 0b10001, 0b10001, 0b01110, 0b10001, 0b10001, 0b01110],
        '9' => [0b01110, 0b10001, 0b10001, 0b01111, 0b00001, 0b00010, 0b01100],
        '.' => [0, 0, 0, 0, 0, 0b01100, 0b01100],
        ',' => [0, 0, 0, 0, 0b01100, 0b00100, 0b01000],
        ':' => [0, 0b01100, 0b01100, 0, 0b01100, 0b01100, 0],
        '!' => [0b00100, 0b00100, 0b00100, 0b00100, 0b00100, 0, 0b00100],
        '?' => [0b01110, 0b10001, 0b00001, 0b00010, 0b00100, 0, 0b00100],
        '-' => [0, 0, 0, 0b11111, 0, 0, 0],
        '+' => [0, 0b00100, 0b00100, 0b11111, 0b00100, 0b00100, 0],
        '=' => [0, 0, 0b11111, 0, 0b11111, 0, 0],
        '/' => [0, 0b00001, 0b00010, 0b00100, 0b01000, 0b10000, 0],
        '\'' => [0b01100, 0b00100, 0b01000, 0, 0, 0, 0],
        '"' => [0b01010, 0b01010, 0b01010, 0, 0, 0, 0],
        '(' => [0b00010, 0b00100, 0b01000, 0b01000, 0b01000, 0b00100, 0b00010],
        ')' => [0b01000, 0b00100, 0b00010, 0b00010, 0b00010, 0b00100, 0b01000],
        '%' => [0b11000, 0b11001, 0b00010, 0b00100, 0b01000, 0b10011, 0b00011],
        '<' => [0b00010, 0b00100, 0b01000, 0b10000, 0b01000, 0b00100, 0b00010],
        '>' => [0b01000, 0b00100, 0b00010, 0b00001, 0b00010, 0b00100, 0b01000],
        '#' => [0b01010, 0b01010, 0b11111, 0b01010, 0b11111, 0b01010, 0b01010],
        '*' => [0, 0b00100, 0b10101, 0b01110, 0b10101, 0b00100, 0],
        '_' => [0, 0, 0, 0, 0, 0, 0b11111],
        _ => [0b11111, 0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b11111],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_inspector_shows_with_alt_shift_d() {
        assert!(matches!(call("inspect", &[fun(|_| Ok(rec(vec![("score", V::Int(3))])))]), Some(Ok(V::Nil))));
        STATE.with(|s| s.borrow_mut().reset());
        draw_inspector(0.016).ok().unwrap();
        assert!(STATE.with(|s| s.borrow().verts.is_empty()), "hidden until asked for");
        STATE.with(|s| {
            let mut s = s.borrow_mut();
            s.pressed.insert("KeyD".into());
            s.down.extend(["KeyD".to_string(), "AltLeft".to_string(), "ShiftRight".to_string()]);
        });
        draw_inspector(0.016).ok().unwrap();
        assert!(!STATE.with(|s| s.borrow().verts.is_empty()), "Alt+Shift+D shows it");
        assert_eq!(inspected(&V::Str("a\nb".into())), "a b");
        assert_eq!(inspected(&V::Str("x".repeat(50).into())).chars().count(), 40);
    }

    #[test]
    fn reads_wav_files() {
        // A 16-bit stereo WAV at 8 kHz: two frames.
        let mut w = b"RIFF\0\0\0\0WAVEfmt ".to_vec();
        w.extend_from_slice(&16u32.to_le_bytes());
        for n in [1u16, 2] {
            w.extend_from_slice(&n.to_le_bytes());
        }
        w.extend_from_slice(&8000u32.to_le_bytes());
        w.extend_from_slice(&32000u32.to_le_bytes());
        w.extend_from_slice(&4u16.to_le_bytes());
        w.extend_from_slice(&16u16.to_le_bytes());
        w.extend_from_slice(b"data");
        w.extend_from_slice(&8u32.to_le_bytes());
        for s in [16384i16, 16384, -32768, 0] {
            w.extend_from_slice(&s.to_le_bytes());
        }
        let (samples, rate) = wav(&w).unwrap();
        assert_eq!(rate, 8000);
        assert_eq!(samples, vec![0.5, -0.5]);
        assert!(wav(b"not a wav").is_err());
    }

    #[test]
    fn tones_fade_in_and_out() {
        let t = square(1000.0, 0.01, 1.0, 1000 * 10);
        assert_eq!(t.len(), 100);
        assert_eq!(t[0], 0.0);
        assert_eq!(t[50].abs(), 0.5);
    }

    #[test]
    fn colors_from_names_and_hex() {
        assert_eq!(color(&V::Str("#ff0000".into())), [1.0, 0.0, 0.0, 1.0]);
        assert_eq!(color(&V::Str("#fff".into())), [1.0, 1.0, 1.0, 1.0]);
        assert_eq!(color(&V::Str("black".into())), [0.0, 0.0, 0.0, 1.0]);
    }

    #[test]
    fn drawing_makes_triangles_and_input_is_idle() {
        call("clear", &[V::Str("black".into())]);
        call("rect", &[V::Int(0), V::Int(0), V::Int(10), V::Int(10), V::Str("red".into())]);
        // Two triangles of three corners, eight numbers each.
        assert_eq!(STATE.with(|s| s.borrow().verts.len()), 48);
        assert!(matches!(call("keyDown", &[V::Str("Space".into())]), Some(Ok(V::Bool(false)))));
        call("text", &[V::Str("A".into()), V::Int(0), V::Int(0), V::Int(10), V::Str("red".into())]);
        // "A" has 18 dots.
        assert_eq!(STATE.with(|s| s.borrow().verts.len()), 48 + 18 * 48);
        // Shapes are one run, without an image.
        assert_eq!(STATE.with(|s| s.borrow().runs.clone()), vec![(0, -1)]);
    }

    #[test]
    fn a_sprite_is_part_of_its_image() {
        STATE.with(|s| {
            let mut s = s.borrow_mut();
            s.verts.clear();
            s.images.push(Image { width: 64, height: 32, rgba: vec![0; 64 * 32 * 4], version: 0 });
            let id = s.images.len() - 1;
            // The second 16 x 16 frame of the top row, drawn twice its size.
            sprite_part(&mut s, id, [16.0, 0.0, 16.0, 16.0], [100.0, 50.0, 32.0, 32.0]);
            let corner = |i: usize| (s.verts[i * 8], s.verts[i * 8 + 1], s.verts[i * 8 + 2], s.verts[i * 8 + 3]);
            assert_eq!(corner(0), (100.0, 50.0, 0.25, 0.0));
            assert_eq!(corner(4), (132.0, 82.0, 0.5, 0.5));
        });
    }
}
