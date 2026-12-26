//! 3D in the `game` module (decision 35), in the same immediate mode as
//! 2D: each frame sets a camera and a light, then draws shapes and models;
//! 2D drawing (scores, menus) goes on top.
//!
//! - `game.camera(x, y, z, lookX, lookY, lookZ, fov?)`: where the eye is,
//!   what it looks at (y is up), and the field of view in degrees (60).
//! - `game.light(x, y, z, ambient?)`: the direction light comes from, and
//!   how much light reaches faces turned away (0–1, 0.35).
//! - `game.cube(x, y, z, size, color, spin?)`, `game.box(x, y, z, w, h, d,
//!   color, spin?)`, `game.sphere(x, y, z, r, color)`, `game.plane(x, y, z,
//!   w, d, color)` (flat, facing up), and `game.model(name, x, y, z,
//!   scale?, spin?, color?)` for `assets/<name>`: Wavefront OBJ, or glTF
//!   (`.gltf`, `.glb`; see gltf.rs) with its own colours and pictures unless
//!   the call gives a colour. `spin` turns a shape around its up axis, in
//!   radians.
//! - In place of a colour, an image in the assets (`"crate.png"`) covers
//!   the shape: each face of a cube or box, the plane, the sphere around,
//!   or a model by its own texture coordinates (`vt`).
//! - `game.pose(model, animation, seconds)`: from then on `game.model`
//!   draws that model (glTF, with a skeleton or moving parts) at `seconds`
//!   into its animation (by name, or number), round and round; `nil` puts
//!   it back at rest. `game.animations(model)` lists their names.
//! - `game.shadows(on)`: shapes and models cast shadows from then on. The
//!   main light's fall on every surface by the GPU's shadow map (see
//!   `sun_view`; the shader works the sun out at each pixel); the other
//!   lights' and lamps' soft shadows fall on the planes, worked out here.
//!
//! Each shape is lit and put through the camera here, on the CPU: the GPU
//! gets triangles in clip space (x, y, z, w) with a picture position and a
//! colour at each corner, and draws them with a depth buffer. The other
//! targets do the same sums. A textured face is cut into a grid, so targets
//! that map pictures without perspective (the canvas, Flutter) bend little.

use crate::game::{color, STATE, STRIDE3};
use crate::value::*;
use std::cell::RefCell;
use std::collections::HashMap;

type V3 = [f32; 3];
type UV = [f32; 2];

/// A triangle: its corners, and where each is on the picture.
#[derive(Clone)]
pub struct Tri {
    pub p: [V3; 3],
    pub uv: [UV; 3],
    /// The surface's direction at each corner, for a rounded shape (a
    /// sphere, a model with normals): lit per corner, so it looks smooth.
    pub n: Option<[V3; 3]>,
}

/// How many pieces a textured face is cut into, each way.
const GRID: usize = 4;
/// Pieces a side for a plane while a lamp is on.
const LAMP_GRID: usize = 16;
/// Pieces a side for a plane with shadows from other lights (and no lamp).
const SOFT_GRID: usize = 8;

/// The pieces a side its shadows are worked out in, for a plane drawn in
/// `g`: at most SOFT_GRID, since more pieces make many more shadow
/// triangles for a canvas to fill (a lamp's plane is drawn in 16).
fn shadow_grid(g: usize) -> usize {
    g.clamp(1, SOFT_GRID)
}

struct Scene {
    eye: V3,
    look: V3,
    fov: f32,
    light: V3,
    ambient: f32,
    /// More lights (`game.addLight`): a direction and a strength each. They
    /// light faces as the main light does; their shadows are soft (`Vis`).
    lights: Vec<(V3, f32, [f32; 3])>,
    /// The main light's colour (white unless game.light gives one).
    tint: [f32; 3],
    /// Lamps (`game.lamp`): lights at a point, each with how far it reaches
    /// and its colour. Their shadows are soft, as the added lights'.
    /// Lamps and spots: place, reach, colour, and where a spot points
    /// (its aim, then the cosine of half its cone; a lamp's is below -1).
    lamps: Vec<(V3, f32, [f32; 3], [f32; 4])>,
    /// Models loaded so far: at rest, in parts (an OBJ file is one), and a
    /// glTF model as read, to pose.
    models: HashMap<String, Option<Loaded>>,
    /// Each model's animation (as the program named it) and time.
    poses: HashMap<String, (String, f32)>,
    shadows: bool,
    /// This frame's planes, and the triangles that cast shadows on them.
    planes: Vec<Plane>,
    casters: Vec<[V3; 3]>,
    /// Last frame's casters, kept for the GPU's shadow map (drawn from the
    /// sun after the frame), and the sun's view that map is drawn in.
    sun_casters: Vec<[V3; 3]>,
    sun_view: Option<([[f32; 4]; 4], f32)>,
    /// Sharper shadow maps near the eye (cascades): each one's view and
    /// bias, and the ball (centre, radius) it covers.
    cascades: Vec<(([[f32; 4]; 4], f32), V3, f32)>,
    /// Where the sun's shadow map is spent (`game.shadowArea`): a ball's
    /// middle and radius, or everything that casts.
    shadow_area: Option<(V3, f32)>,
    /// Fog (`game.fog`): its colour, and the distances from the eye where it
    /// starts and where it hides everything.
    fog: Option<([f32; 3], f32, f32)>,
    /// Volumetric fog's thickness (game.volumetric): how much of the light
    /// a metre of air takes in; 0 when it's off.
    volumetric: f32,
    /// A material bends what's behind it (game.material's "transmission"):
    /// the 3D goes through the picture of high range, which glass reads.
    transmission: bool,
    /// A reflection probe (game.probe): shiny surfaces reflect the scene
    /// as seen from here, and it lights them, in place of the sky.
    probe: Option<V3>,
    /// Soft corners (`game.occlusion`): how strongly creases darken, and
    /// how far (in metres) a surface hides the light from another.
    occlusion: (f32, f32),
    /// Bounced light: its strength and how far it reaches (game.bounce).
    bounce: (f32, f32),
    /// The light from the sky above and off the ground below
    /// (`game.skyLight`), in place of the even ambient: their colours and
    /// how strong it is.
    sky_light: Option<([f32; 3], [f32; 3], f32)>,
    /// After the 3D is drawn: how strongly bright light spills into a glow
    /// (`game.bloom`, 0 none), how light is fitted to the screen
    /// (`game.tonemap`: 0 none, 1 ACES, 2 AgX, 3 Reinhard) and the exposure
    /// in stops (`game.exposure`).
    bloom: f32,
    /// Smooth edges (game.antialias): FXAA as the 3D goes on the screen.
    antialias: bool,
    /// Colour grading (game.grade): saturation, contrast, warmth, tint,
    /// gamma; nothing when it's off.
    grade: Option<[f32; 5]>,
    /// Pictures read smoothly and anisotropically (game.filtering("smooth")).
    smooth: bool,
    /// A picture of the sky all round (game.sky), or -1.
    sky: i32,
    /// A sky painted in code (game.sky("day") or "sunset"): its style and
    /// the light it was painted for (painted again when the light moves).
    sky_painted: Option<(u8, V3)>,
    /// This frame's decals (game.decal): picture, centre, the surface's
    /// facing, its picture's across and up (each as long as the decal is wide).
    decals: Vec<(i32, V3, V3, V3, V3)>,
    tonemap: u8,
    exposure: f32,
    /// Every triangle, to block the other lights and lamps (when there are
    /// any): each shape's, with a ball around them.
    blockers: Vec<Blocker>,
    /// Materials by name (`game.material`): kept from frame to frame.
    materials: HashMap<String, Material>,
    /// Counts changes to the materials (a shape's cached corners name it).
    materials_version: u64,
}

/// What a surface is made of (`game.material(name, {...})`), used by name
/// where a colour goes.
#[derive(Clone, Debug)]
pub struct Material {
    /// Its colour (multiplied with its picture), with how see-through it is.
    pub color: [f32; 4],
    /// A picture from the assets over it.
    pub picture: Option<String>,
    /// The picture repeats every `repeat` metres (0: stretched once over the shape).
    pub repeat: f32,
    /// 0 is a mirror-smooth surface with a sharp shine, 1 is matte.
    pub roughness: f32,
    /// 0 is paint, wood or stone; 1 is metal (its shine takes its colour).
    pub metalness: f32,
    /// A normal map from the assets (relief: grout, brick, grain), and how deep.
    pub normal: Option<String>,
    pub relief: f32,
    /// Light of its own, in red, green and blue (a share of full light),
    /// whatever lights reach it: a bulb, a screen, a flame.
    pub emissive: [f32; 3],
}

/// What a shape is painted with: its colour, its picture (-1: none), how
/// often the picture repeats (0: once), and its surface.
#[derive(Clone, Copy, Debug)]
pub struct Paint {
    pub c: [f32; 4],
    pub image: i32,
    pub repeat: f32,
    pub roughness: f32,
    pub metalness: f32,
    /// Lamps lit at the corners (a plane shadows fall on), not per pixel.
    pub lamps_done: bool,
    /// Its normal map (-1: none), and how deep its relief is.
    pub normal: i32,
    pub relief: f32,
    /// Light of its own (`Material::emissive`).
    pub emissive: [f32; 3],
}

impl Paint {
    fn plain(c: [f32; 4], image: i32) -> Paint {
        Paint { c, image, repeat: 0.0, roughness: 1.0, metalness: 0.0, lamps_done: false, normal: -1, relief: 1.0, emissive: [0.0; 3] }
    }
}

/// A corner's flags: lamps are already in its light (worked out at the
/// corners, where shadows from them fall); the sun doesn't reach it (in its
/// shadow); a flat face, lit from either side.
pub const LAMPS_DONE: f32 = 1.0;
pub const NO_SUN: f32 = 2.0;
pub const TWO_SIDED: f32 = 4.0;
/// It has a normal map; it is a piece of the ground drawn over its plane (a shadow).
pub const BUMPY: f32 = 8.0;
pub const GROUND: f32 = 16.0;

/// The scene's lights for the GPU, which works out lamps and shine at each
/// pixel: the sky (rgb, ambient), the eye, the sun (direction, then
/// colour), how many lights and lamps, then up to 8 lights (direction,
/// colour times strength) and 8 lamps (place and reach, colour).
/// The sun's shadow map: its view (16 floats) and whether there is one.
/// Then the fog: its colour (and whether there is any), where it starts and ends.
/// Then the sky's light and the ground's, then each lamp's aim (spots).
pub const UNIFORM: usize = 5 * 4 + 16 * 4 + 16 * 4 + 16 + 4 + 8 + 8 + 32 + 44;
/// Where the sun's view and its shadow settings are in `uniform`.
pub const SUN_AT: usize = 5 * 4 + 16 * 4 + 16 * 4;
/// Where the fog is in `uniform`.
const FOG_AT: usize = SUN_AT + 20;
/// Where the sky's and the ground's light are in `uniform`.
const SKY_AT: usize = FOG_AT + 8;
/// Where the lamps' aims are in `uniform`.
const AIM_AT: usize = SKY_AT + 8;
/// The sun's near cascades: two views, the balls they cover, their biases
/// and how many there are.
const CASCADE_AT: usize = AIM_AT + 32;
/// How far each near cascade reaches from the eye, in metres.
const CASCADES: [f32; 2] = [6.0, 20.0];
/// A point lamp's "aim": light all round.
const ALL_ROUND: [f32; 4] = [0.0, -1.0, 0.0, -2.0];

/// How much of a lamp's light goes towards `l` (the way from a point to
/// the lamp): all of it for a lamp; for a spot, all inside its cone, fading
/// out over its outer part, none outside.
pub fn cone(aim: [f32; 4], l: V3) -> f32 {
    if aim[3] < -1.5 {
        return 1.0;
    }
    let cd = -dot(l, [aim[0], aim[1], aim[2]]);
    let t = ((cd - aim[3]) / ((1.0 - aim[3]) * 0.3).max(1e-4)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}
/// The shadow map's size, in pixels each way.
pub const SHADOW_MAP: u32 = 2048;

pub fn uniform(srgb: bool) -> [f32; UNIFORM] {
    let mut u = [0.0; UNIFORM];
    let sky = STATE.with(|st| st.borrow().clear);
    SCENE.with(|s| {
        let s = s.borrow();
        u[0..4].copy_from_slice(&[sky[0], sky[1], sky[2], s.ambient]);
        u[4..7].copy_from_slice(&s.eye);
        u[8..11].copy_from_slice(&s.light);
        u[12..15].copy_from_slice(&s.tint);
        u[16] = s.lights.len().min(8) as f32;
        u[17] = s.lamps.len().min(8) as f32;
        u[18] = if srgb { 1.0 } else { 0.0 };
        // Drawn into a picture of high range (bloom, a tonemap): light isn't
        // cut at full, so what's brighter than white can glow.
        u[19] = if s.bloom > 0.0 || s.tonemap > 0 || s.exposure != 0.0 || s.bounce.0 > 0.0 || s.transmission { 1.0 } else { 0.0 };
        for (k, (d, strength, c)) in s.lights.iter().take(8).enumerate() {
            let at = 20 + k * 8;
            u[at..at + 3].copy_from_slice(d);
            u[at + 4..at + 7].copy_from_slice(&[c[0] * strength, c[1] * strength, c[2] * strength]);
        }
        for (k, (p, reach, c, aim)) in s.lamps.iter().take(8).enumerate() {
            let at = 20 + 64 + k * 8;
            u[at..at + 3].copy_from_slice(p);
            u[at + 3] = *reach;
            u[at + 4..at + 7].copy_from_slice(c);
            u[AIM_AT + k * 4..AIM_AT + k * 4 + 4].copy_from_slice(aim);
        }
        if let Some((m, bias)) = s.sun_view {
            // Column after column, as WGSL reads a mat4x4.
            for (col, row) in (0..4).flat_map(|c| (0..4).map(move |r| (c, r))) {
                u[SUN_AT + col * 4 + row] = m[row][col];
            }
            u[SUN_AT + 16] = 1.0;
            u[SUN_AT + 17] = 1.0 / SHADOW_MAP as f32;
            u[SUN_AT + 18] = bias;
        }
        for (k, ((m, bias), c, radius)) in s.cascades.iter().take(2).enumerate() {
            for (col, row) in (0..4).flat_map(|c| (0..4).map(move |r| (c, r))) {
                u[CASCADE_AT + k * 16 + col * 4 + row] = m[row][col];
            }
            u[CASCADE_AT + 32 + k * 4..CASCADE_AT + 32 + k * 4 + 3].copy_from_slice(c);
            // Switched to a little inside its edge.
            u[CASCADE_AT + 32 + k * 4 + 3] = radius * 0.9;
            u[CASCADE_AT + 40 + k] = *bias;
        }
        u[CASCADE_AT + 42] = s.cascades.len().min(2) as f32;
        if let Some((sky, ground, strength)) = s.sky_light {
            u[3] = strength;
            u[SKY_AT..SKY_AT + 3].copy_from_slice(&sky);
            u[SKY_AT + 3] = 1.0;
            u[SKY_AT + 4..SKY_AT + 7].copy_from_slice(&ground);
        }
        // A sky picture to reflect (the GPU reads it from the scene's group).
        // A reflection probe's panorama is there to reflect, not to light
        // (2): the even ambient stays, as it stands in for the sky.
        if s.probe.is_some() {
            u[FOG_AT + 6] = 2.0;
        } else if s.sky >= 0 {
            u[FOG_AT + 6] = 1.0;
        }
        u[FOG_AT + 7] = s.volumetric;
        if let Some((c, start, end)) = s.fog {
            u[FOG_AT..FOG_AT + 3].copy_from_slice(&c);
            u[FOG_AT + 3] = 1.0;
            u[FOG_AT + 4] = start;
            u[FOG_AT + 5] = end;
        }
    });
    u
}

/// How far (in metres along the light) a point may be behind the depth in
/// the shadow map and still count as lit: enough that a surface doesn't
/// shade itself, little enough that light doesn't leak under a slab.
const SHADOW_BIAS: f32 = 0.025;

/// The sun's view for a shadow map of `casters`: looking along the light,
/// just wide enough for them (or for `area`, a ball, when the program set
/// one), and deep enough for the ground behind them. Rows of a matrix that
/// takes world points to x, y in -1..1 and depth in 0..1, and the bias in
/// that depth.
fn sun_view(casters: &[[V3; 3]], light: V3, area: Option<(V3, f32)>) -> Option<([[f32; 4]; 4], f32)> {
    if casters.is_empty() {
        return None;
    }
    let f = norm([-light[0], -light[1], -light[2]]);
    let up = if f[1].abs() > 0.99 { [0.0, 0.0, 1.0] } else { [0.0, 1.0, 0.0] };
    let r = norm(cross(f, up));
    let u = cross(r, f);
    let (mut lo, mut hi) = ([f32::MAX; 3], [f32::MIN; 3]);
    for p in casters.iter().flatten() {
        let q = [dot(*p, r), dot(*p, u), dot(*p, f)];
        for k in 0..3 {
            lo[k] = lo[k].min(q[k]);
            hi[k] = hi[k].max(q[k]);
        }
    }
    // Only the area the program spends the map on, when it set one.
    if let Some((c, radius)) = area {
        let q = [dot(c, r), dot(c, u)];
        for k in 0..2 {
            lo[k] = lo[k].max(q[k] - radius);
            hi[k] = hi[k].min(q[k] + radius);
        }
        if lo[0] >= hi[0] || lo[1] >= hi[1] {
            return None;
        }
    }
    // A margin around them, and room behind for the ground they shade (as
    // deep again as they are wide, at least 20 m).
    let wide = (hi[0] - lo[0]).max(hi[1] - lo[1]);
    let pad = (wide * 0.02).max(0.05);
    let (x0, x1, y0, y1) = (lo[0] - pad, hi[0] + pad, lo[1] - pad, hi[1] + pad);
    let (z0, z1) = (lo[2] - pad, hi[2] + wide.max(20.0));
    let (sx, sy, sz) = (2.0 / (x1 - x0), 2.0 / (y1 - y0), 1.0 / (z1 - z0));
    Some((
        [
            [r[0] * sx, r[1] * sx, r[2] * sx, -(x0 + x1) / (x1 - x0)],
            [u[0] * sy, u[1] * sy, u[2] * sy, -(y0 + y1) / (y1 - y0)],
            [f[0] * sz, f[1] * sz, f[2] * sz, -z0 * sz],
            [0.0, 0.0, 0.0, 1.0],
        ],
        SHADOW_BIAS * sz,
    ))
}

/// What's done to the 3D after it's drawn: bloom's strength, the tonemap
/// (0 none), the exposure in stops, and whether any of it is on (else the
/// 3D is drawn straight to the screen, as before).
pub fn post() -> ([f32; 4], bool) {
    SCENE.with(|s| {
        let s = s.borrow();
        // Bounced light is gathered from the picture of high range too.
        // Smooth edges are made as the picture goes on the screen too.
        ([s.bloom, s.tonemap as f32, s.exposure, if s.antialias { 1.0 } else { 0.0 }], s.bloom > 0.0 || s.tonemap > 0 || s.exposure != 0.0 || s.bounce.0 > 0.0 || s.antialias || s.grade.is_some() || s.transmission)
    })
}

/// Whether a material bends what's behind it (so glass reads the picture
/// drawn so far).
pub fn transmission() -> bool {
    SCENE.with(|s| s.borrow().transmission)
}

/// Whether 3D pictures are read smoothly (game.filtering("smooth")).
pub fn smooth_filtering() -> bool {
    SCENE.with(|s| s.borrow().smooth)
}

/// Colour grading's settings: saturation, contrast, warmth, tint, gamma
/// (as they leave the picture when it's off).
pub fn grade() -> [f32; 5] {
    SCENE.with(|s| s.borrow().grade.unwrap_or([1.0, 1.0, 0.0, 0.0, 1.0]))
}

/// Soft corners' settings for the GPU, or nothing when they're off: the
/// camera's matrix (world to clip space) and its inverse, each column after
/// column as WGSL reads a mat4x4; the eye; then the strength, the reach in
/// metres and the two numbers that turn depth into distance from the eye.
pub fn occlusion() -> Option<[f32; 44]> {
    SCENE.with(|s| s.borrow().occlusion).pipe(screen_settings)
}

/// Lays each decal on the frame's solid triangles: those facing it within
/// its box, cut to the box, drawn again with its picture (placed by where
/// each corner is in the box), just off the surface and see-through, so
/// they go last and blend over it.
fn lay_decals(st: &mut crate::game::State, decals: &[(i32, V3, V3, V3, V3)]) {
    use crate::game::STRIDE3;
    const W: usize = STRIDE3 + 3;
    let n = st.verts3.len() / STRIDE3;
    let mut add: Vec<f32> = Vec::new();
    let mut runs = Vec::new();
    let mut mats = Vec::new();
    let base = n;
    for &(id, centre, f, u, v) in decals {
        let (uu, vv) = (dot(u, u), dot(v, v));
        let depth = uu.sqrt() * 0.5;
        for (r, run) in st.runs3.iter().enumerate() {
            let end = st.runs3.get(r + 1).map_or(n, |x| x.0);
            let start = base + add.len() / STRIDE3;
            for t in run.0 / 3..end / 3 {
                let corner = |k: usize| &st.verts3[(t * 3 + k) * STRIDE3..(t * 3 + k + 1) * STRIDE3];
                if (0..3).any(|k| corner(k)[9] < 0.999) {
                    continue;
                }
                let d = [corner(0)[16], corner(0)[17], corner(0)[18]];
                if dot(d, f) < 0.2 {
                    continue;
                }
                // Each corner with where it is in the box: across, up, out (-1 to 1).
                let mut poly: Vec<[f32; W]> = (0..3).map(|k| {
                    let c = corner(k);
                    let p = sub([c[13], c[14], c[15]], centre);
                    let mut o = [0.0; W];
                    o[..STRIDE3].copy_from_slice(c);
                    o[STRIDE3] = dot(p, u) / uu * 2.0;
                    o[STRIDE3 + 1] = dot(p, v) / vv * 2.0;
                    o[STRIDE3 + 2] = dot(p, f) / depth;
                    o
                }).collect();
                // Cut to each side of the box (Sutherland–Hodgman).
                for axis in 0..3 {
                    for side in [1.0f32, -1.0] {
                        if poly.is_empty() {
                            break;
                        }
                        let inside = |q: &[f32; W]| q[STRIDE3 + axis] * side <= 1.0;
                        let mut next = Vec::with_capacity(poly.len() + 2);
                        for i in 0..poly.len() {
                            let (a, b) = (&poly[i], &poly[(i + 1) % poly.len()]);
                            if inside(a) {
                                next.push(*a);
                            }
                            if inside(a) != inside(b) {
                                let (da, db) = (a[STRIDE3 + axis] * side - 1.0, b[STRIDE3 + axis] * side - 1.0);
                                let k = da / (da - db);
                                let mut m = [0.0; W];
                                for j in 0..W {
                                    m[j] = a[j] + (b[j] - a[j]) * k;
                                }
                                next.push(m);
                            }
                        }
                        poly = next;
                    }
                }
                for i in 1..poly.len().saturating_sub(1) {
                    for q in [&poly[0], &poly[i], &poly[i + 1]] {
                        let mut c = [0.0f32; STRIDE3];
                        c.copy_from_slice(&q[..STRIDE3]);
                        c[4] = q[STRIDE3] * 0.5 + 0.5;
                        c[5] = 0.5 - q[STRIDE3 + 1] * 0.5;
                        c[6..10].copy_from_slice(&[1.0, 1.0, 1.0, 0.998]);
                        for j in 0..3 {
                            c[13 + j] += f[j] * 0.004;
                        }
                        add.extend_from_slice(&c);
                    }
                }
            }
            if base + add.len() / STRIDE3 > start {
                runs.push((start, id, run.2, -1));
                mats.push(st.mats3[r]);
            }
        }
    }
    st.verts3.extend_from_slice(&add);
    st.runs3.extend(runs);
    st.mats3.extend(mats);
}

/// A painted sky's size: twice as wide as high, all the way round.
const SKY_W: u32 = 512;
const SKY_H: u32 = 256;

/// Paints a sky all round (as a panorama: across is all the way round,
/// down from straight up to straight down) for the sun towards `light`:
/// "day" (0) deep blue overhead fading to a pale hazy horizon, or "sunset"
/// (1) dusky blue over orange; the sun's disc and its glow; the ground
/// below, hazier near the horizon.
fn paint_sky(style: u8, light: V3) -> Vec<u8> {
    let (zenith, horizon, ground, haze, glow) = if style == 1 {
        ([0.17, 0.24, 0.45], [0.95, 0.65, 0.35], [0.23, 0.19, 0.16], [0.55, 0.42, 0.33], [1.0, 0.6, 0.3])
    } else {
        ([0.23, 0.44, 0.82], [0.81, 0.89, 0.96], [0.42, 0.35, 0.25], [0.66, 0.65, 0.62], [1.0, 0.95, 0.85])
    };
    let mix = |a: [f32; 3], b: [f32; 3], t: f32| [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t, a[2] + (b[2] - a[2]) * t];
    let mut out = Vec::with_capacity((SKY_W * SKY_H * 4) as usize);
    for py in 0..SKY_H {
        let theta = (py as f32 + 0.5) / SKY_H as f32 * std::f32::consts::PI;
        for px in 0..SKY_W {
            let phi = ((px as f32 + 0.5) / SKY_W as f32 - 0.5) * std::f32::consts::TAU;
            let d = [theta.sin() * phi.sin(), theta.cos(), -theta.sin() * phi.cos()];
            let mut c = if d[1] >= 0.0 {
                mix(zenith, horizon, (1.0 - d[1]).powi(4))
            } else {
                mix(haze, ground, (-d[1]).sqrt().min(1.0))
            };
            if d[1] > -0.02 {
                let k = (d[0] * light[0] + d[1] * light[1] + d[2] * light[2]).max(0.0);
                let shine = if k > 0.9993 { 1.0 } else { k.powi(256) * 0.6 + k.powi(12) * 0.25 };
                c = mix(c, glow, shine.min(1.0));
            }
            out.extend_from_slice(&[(c[0].clamp(0.0, 1.0) * 255.0) as u8, (c[1].clamp(0.0, 1.0) * 255.0) as u8, (c[2].clamp(0.0, 1.0) * 255.0) as u8, 255]);
        }
    }
    out
}

/// The sky's picture and the camera's settings (as soft corners'), or
/// nothing when there's no sky picture.
pub fn sky() -> Option<(usize, [f32; 44])> {
    let id = SCENE.with(|s| s.borrow().sky);
    if id < 0 {
        return None;
    }
    screen_settings((1.0, 0.0)).map(|u| (id as usize, u))
}

/// Bounced light's settings for the GPU, as soft corners' (its strength
/// and reach in their place), or nothing when it's off.
pub fn bounce() -> Option<[f32; 44]> {
    SCENE.with(|s| s.borrow().bounce).pipe(screen_settings)
}

trait Pipe: Sized {
    fn pipe<T>(self, f: impl FnOnce(Self) -> T) -> T {
        f(self)
    }
}
impl<T> Pipe for T {}

/// A screen pass's settings: the camera's matrix and its inverse, the eye,
/// then `k` (strength, reach) and the numbers that turn depth into distance.
fn screen_settings(k: (f32, f32)) -> Option<[f32; 44]> {
    SCENE.with(|s| {
        let s = s.borrow();
        if k.0 <= 0.0 {
            return None;
        }
        let (size, vp) = STATE.with(|st| {
            let st = st.borrow();
            (st.size, st.viewport)
        });
        let m = in_viewport(s.eye, s.look, s.fov, (size.0 as f32, size.1 as f32), vp);
        let inv = invert(m)?;
        let mut u = [0.0; 44];
        for (col, row) in (0..4).flat_map(|c| (0..4).map(move |r| (c, r))) {
            u[col * 4 + row] = m[row][col];
            u[16 + col * 4 + row] = inv[row][col];
        }
        u[32..35].copy_from_slice(&s.eye);
        let (near, far) = (NEAR_CUT, FAR_CUT);
        u[36..40].copy_from_slice(&[k.0, k.1, far / (near - far), near * far / (near - far)]);
        Some(u)
    })
}

/// A 4 by 4 matrix's inverse (rows), by Gauss-Jordan elimination; nothing
/// when it has none.
fn invert(m: [[f32; 4]; 4]) -> Option<[[f32; 4]; 4]> {
    let mut a = [[0.0f64; 8]; 4];
    for r in 0..4 {
        for c in 0..4 {
            a[r][c] = m[r][c] as f64;
        }
        a[r][4 + r] = 1.0;
    }
    for c in 0..4 {
        let p = (c..4).max_by(|&x, &y| a[x][c].abs().total_cmp(&a[y][c].abs()))?;
        if a[p][c].abs() < 1e-12 {
            return None;
        }
        a.swap(c, p);
        let d = a[c][c];
        for v in a[c].iter_mut() {
            *v /= d;
        }
        for r in 0..4 {
            if r != c {
                let k = a[r][c];
                let row = a[c];
                for (v, w) in a[r].iter_mut().zip(row.iter()) {
                    *v -= k * w;
                }
            }
        }
    }
    let mut out = [[0.0f32; 4]; 4];
    for r in 0..4 {
        for c in 0..4 {
            out[r][c] = a[r][4 + c] as f32;
        }
    }
    Some(out)
}

/// The corners (x, y, z in the world) of the triangles that cast the sun's
/// shadows this frame, for the GPU's shadow map: empty without shadows.
/// How many added lights (game.addLight) cast shadows on every surface.
pub const LIGHT_SHADOWS: usize = 2;

/// The shadow-casting added lights' views (fitted to what casts, as the
/// sun's): world to clip space, column after column, and each one's bias.
/// Empty when shadows are off or nothing casts.
pub fn light_views() -> Vec<([f32; 16], f32)> {
    SCENE.with(|s| {
        let s = s.borrow();
        if !s.shadows || s.sun_casters.is_empty() {
            return Vec::new();
        }
        s.lights
            .iter()
            .take(LIGHT_SHADOWS)
            .filter_map(|(d, _, _)| sun_view(&s.sun_casters, *d, None))
            .map(|(m, bias)| {
                let mut o = [0.0f32; 16];
                for (col, row) in (0..4).flat_map(|c| (0..4).map(move |r| (c, r))) {
                    o[col * 4 + row] = m[row][col];
                }
                (o, bias)
            })
            .collect()
    })
}

/// How many lamps cast shadows (the first ones), each into six faces of a
/// cube around it.
pub const LAMP_SHADOWS: usize = 4;
/// Each face's size in pixels.
pub const LAMP_MAP: u32 = 512;

/// The shadow-casting lamps' views, six for each (along +x, -x, +y, -y,
/// +z, -z, each 90 degrees wide, out to the lamp's reach): world to clip
/// space, column after column. Empty when shadows are off or nothing casts.
pub fn lamp_views() -> Vec<[f32; 16]> {
    SCENE.with(|s| {
        let s = s.borrow();
        if !s.shadows || s.sun_casters.is_empty() {
            return Vec::new();
        }
        let mut out = Vec::new();
        for &(at, reach, _, _) in s.lamps.iter().take(LAMP_SHADOWS) {
            out.extend(cube_views(at, 0.1, reach.max(0.2)));
        }
        out
    })
}

/// The six views from `at` along +x, -x, +y, -y, +z and -z (90 degrees
/// each, depth 0 to 1 from `near` to `far`): world to clip space, column
/// after column.
pub fn cube_views(at: V3, near: f32, far: f32) -> Vec<[f32; 16]> {
    {
        {
            let mut out = Vec::new();
            for (d, up) in [([1.0, 0.0, 0.0], [0.0, 1.0, 0.0]), ([-1.0, 0.0, 0.0], [0.0, 1.0, 0.0]), ([0.0, 1.0, 0.0], [0.0, 0.0, 1.0]), ([0.0, -1.0, 0.0], [0.0, 0.0, 1.0]), ([0.0, 0.0, 1.0], [0.0, 1.0, 0.0]), ([0.0, 0.0, -1.0], [0.0, 1.0, 0.0])] {
                let f: V3 = d;
                let side = norm(cross(f, up));
                let u = cross(side, f);
                // The view's rows, then the projection (90 degrees, depth 0 to 1).
                let view = [
                    [side[0], side[1], side[2], -dot(side, at)],
                    [u[0], u[1], u[2], -dot(u, at)],
                    [-f[0], -f[1], -f[2], dot(f, at)],
                    [0.0, 0.0, 0.0, 1.0],
                ];
                let (a, b) = (far / (near - far), near * far / (near - far));
                let proj = [[1.0, 0.0, 0.0, 0.0], [0.0, 1.0, 0.0, 0.0], [0.0, 0.0, a, b], [0.0, 0.0, -1.0, 0.0]];
                let mut m = [0.0f32; 16];
                for col in 0..4 {
                    for row in 0..4 {
                        m[col * 4 + row] = (0..4).map(|k| proj[row][k] * view[k][col]).sum();
                    }
                }
                out.push(m);
            }
            out
        }
    }
}

/// Where the reflection probe is (game.probe), if there's one.
pub fn probe() -> Option<V3> {
    SCENE.with(|s| s.borrow().probe)
}

/// The sun's views for its shadow maps: the whole one, then each near
/// cascade (world to clip space, column after column).
pub fn sun_views() -> Vec<[f32; 16]> {
    SCENE.with(|s| {
        let s = s.borrow();
        let cols = |m: &[[f32; 4]; 4]| {
            let mut o = [0.0f32; 16];
            for (col, row) in (0..4).flat_map(|c| (0..4).map(move |r| (c, r))) {
                o[col * 4 + row] = m[row][col];
            }
            o
        };
        s.sun_view.iter().map(|(m, _)| cols(m)).chain(s.cascades.iter().map(|((m, _), _, _)| cols(m))).collect()
    })
}

pub fn sun_casters() -> Vec<f32> {
    SCENE.with(|s| s.borrow().sun_casters.iter().flatten().flatten().copied().collect())
}

/// How many times a picture goes across `len` metres, for a paint that
/// repeats every `repeat` (1: once, when it doesn't repeat).
fn times(len: f32, repeat: f32) -> f32 {
    if repeat > 0.0 { len / repeat } else { 1.0 }
}

/// A plane as drawn: its middle, half its width and depth, how many pieces
/// it's cut into each way, and its paint.
#[derive(Clone)]
struct Plane {
    at: V3,
    half: [f32; 2],
    g: usize,
    /// How many times its picture goes across and along it.
    rk: [f32; 2],
    paint: Paint,
}

/// How far above its plane a shadow is drawn, so the depth test keeps it.
const LIFT: f32 = 0.01;

thread_local! {
    static SCENE: RefCell<Scene> = RefCell::new(Scene {
        eye: [0.0, 2.0, 6.0],
        look: [0.0, 0.0, 0.0],
        fov: 60.0,
        light: norm([0.5, 1.0, 0.3]),
        ambient: 0.35,
        lights: Vec::new(),
        tint: [1.0; 3],
        lamps: Vec::new(),
        models: HashMap::new(),
        poses: HashMap::new(),
        shadows: false,
        planes: Vec::new(),
        casters: Vec::new(),
        sun_casters: Vec::new(),
        sun_view: None,
        shadow_area: None,
        cascades: Vec::new(),
        volumetric: 0.0,
        transmission: false,
        probe: None,
        fog: None,
        occlusion: (0.0, 0.5),
        bounce: (0.0, 2.0),
        sky_light: None,
        bloom: 0.0,
        antialias: false,
        grade: None,
        smooth: false,
        sky: -1,
        sky_painted: None,
        decals: Vec::new(),
        tonemap: 0,
        exposure: 0.0,
        blockers: Vec::new(),
        materials: HashMap::new(),
        materials_version: 0,
    });
}

fn sub(a: V3, b: V3) -> V3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
fn cross(a: V3, b: V3) -> V3 {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}
fn dot(a: V3, b: V3) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
/// A light's colour: white unless one is given.
fn tint(c: Option<&V>) -> [f32; 3] {
    match c {
        Some(v @ V::Str(_)) => {
            let [r, g, b, _] = crate::game::color(v);
            [r, g, b]
        }
        _ => [1.0; 3],
    }
}

fn norm(a: V3) -> V3 {
    let l = dot(a, a).sqrt();
    if l == 0.0 { [0.0, 1.0, 0.0] } else { [a[0] / l, a[1] / l, a[2] / l] }
}

/// The camera's matrix for a game `size` across with 3D in `vp` (x, y, w, h
/// in game pixels; w 0 for all of it): the view has the viewport's shape,
/// and its clip space is moved and scaled onto that part of the screen.
fn in_viewport(eye: V3, look: V3, fov: f32, size: (f32, f32), vp: [f32; 4]) -> [[f32; 4]; 4] {
    if vp[2] <= 0.0 || size.0 <= 0.0 || size.1 <= 0.0 {
        let aspect = if size.1 > 0.0 { size.0 / size.1 } else { 1.0 };
        return camera_matrix(eye, look, fov, aspect);
    }
    let mut m = camera_matrix(eye, look, fov, vp[2] / vp[3]);
    // x across [-1, 1] lands on [x, x + w]; y (up) on the rows from y down.
    let (sx, tx) = (vp[2] / size.0, (2.0 * vp[0] + vp[2]) / size.0 - 1.0);
    let (sy, ty) = (vp[3] / size.1, 1.0 - (2.0 * vp[1] + vp[3]) / size.1);
    for k in 0..4 {
        m[0][k] = sx * m[0][k] + tx * m[3][k];
        m[1][k] = sy * m[1][k] + ty * m[3][k];
    }
    m
}

/// How near and how far from the eye the camera sees, in metres.
const NEAR_CUT: f32 = 0.1;
const FAR_CUT: f32 = 1000.0;

/// The camera's matrix, world to clip space (rows), for a view `aspect` wide.
fn camera_matrix(eye: V3, look: V3, fov: f32, aspect: f32) -> [[f32; 4]; 4] {
    let f = norm(sub(look, eye));
    let up = if f[0].abs() < 1e-4 && f[2].abs() < 1e-4 { [0.0, 0.0, -1.0] } else { [0.0, 1.0, 0.0] };
    let s = norm(cross(f, up));
    let u = cross(s, f);
    let view = [
        [s[0], s[1], s[2], -dot(s, eye)],
        [u[0], u[1], u[2], -dot(u, eye)],
        [-f[0], -f[1], -f[2], dot(f, eye)],
        [0.0, 0.0, 0.0, 1.0],
    ];
    let (near, far) = (NEAR_CUT, FAR_CUT);
    let t = 1.0 / (fov.to_radians() / 2.0).tan();
    // Depth 0 (near) to 1 (far), as WebGPU, Metal and DirectX keep it.
    let proj = [
        [t / aspect, 0.0, 0.0, 0.0],
        [0.0, t, 0.0, 0.0],
        [0.0, 0.0, far / (near - far), near * far / (near - far)],
        [0.0, 0.0, -1.0, 0.0],
    ];
    let mut m = [[0.0; 4]; 4];
    for (r, row) in m.iter_mut().enumerate() {
        for (c, cell) in row.iter_mut().enumerate() {
            *cell = (0..4).map(|k| proj[r][k] * view[k][c]).sum();
        }
    }
    m
}

/// Draw `tris` (world space) with colour `c` and image `image` (-1: none):
/// lit flat, a face at a time, through the camera. A closed shape gives its
/// middle: faces turned away from the eye are left out (targets without a
/// depth buffer would show them).
fn emit(tris: &[Tri], p: Paint, closed: Option<V3>) {
    // Moved, turned and sized by game.translate, game.rotate and game.scaleBy.
    let moved;
    let (tris, closed) = if turned() {
        moved = tris.iter().map(placed).collect::<Vec<_>>();
        (&moved[..], closed.map(at_now))
    } else {
        (tris, closed)
    };
    RECORD.with(|r| {
        if let Some(parts) = r.borrow_mut().as_mut() {
            parts.push((tris.to_vec(), p, closed));
        }
    });
    cast(tris);
    emit_lit(tris, p, closed, None);
}

/// A shape drawn the same way two frames running is kept: its triangles,
/// each one's outward direction and middle (to leave out those turned
/// away), its corners ready for the GPU, and what blocks other lights.
struct Kept {
    parts: Vec<KeptPart>,
    used: u64,
}

struct KeptPart {
    tris: Vec<Tri>,
    paint: Paint,
    closed: Option<V3>,
    faces: Vec<(V3, V3)>,
    corners: Vec<f32>,
    blocker: Blocker,
}

/// The most shapes kept, so a world of many still shapes doesn't grow
/// without end.
const KEEP_MOST: usize = 20_000;

thread_local! {
    /// The parts a shape's call emits, while it's being kept.
    static RECORD: RefCell<Option<Vec<(Vec<Tri>, Paint, Option<V3>)>>> = const { RefCell::new(None) };
    /// Kept shapes by their call; the calls made once last frame (kept if
    /// they come again), those made this frame, and the frame's number.
    static KEPT: RefCell<(HashMap<u64, Kept>, std::collections::HashSet<u64>, std::collections::HashSet<u64>, u64)> = RefCell::new(Default::default());
}

/// A shape call's key: its name and arguments, the materials' version and
/// (for a model) its pose; nothing for an argument that can't be keyed.
fn shape_key(name: &str, a: &[V]) -> Option<u64> {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    name.hash(&mut h);
    // Where game.translate, game.rotate and game.scaleBy put it.
    XFORM.with(|x| x.borrow().0.iter().for_each(|f| f.to_bits().hash(&mut h)));
    for v in a {
        match v {
            V::Nil => 0u8.hash(&mut h),
            V::Bool(b) => (1u8, *b).hash(&mut h),
            V::Int(i) => (2u8, *i).hash(&mut h),
            V::Float(f) => (3u8, f.to_bits()).hash(&mut h),
            V::Str(s) => (4u8, &s[..]).hash(&mut h),
            _ => return None,
        }
    }
    SCENE.with(|s| {
        let s = s.borrow();
        s.materials_version.hash(&mut h);
        // Other lights and lamps can light a shape at its corners.
        (s.lights.is_empty(), s.lamps.is_empty(), s.shadows).hash(&mut h);
        if name == "model" {
            if let Some((which, secs)) = a.first().and_then(|m| s.poses.get(&show(m))) {
                (which, secs.to_bits()).hash(&mut h);
            }
        }
    });
    Some(h.finish())
}

/// Draw a still shape from what's kept, or keep it if it was drawn the
/// same way last frame; `draw` draws it the long way.
/// game.push, game.translate, game.rotate, game.scaleBy and game.pop: where the
/// shapes drawn next go. A 3-by-4 matrix (rows: x, y, z; the last column is
/// the move), and the ones game.push kept.
type Xform = [f32; 12];
const SAME: Xform = [1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0];
thread_local! {
    static XFORM: RefCell<(Xform, Vec<Xform>)> = const { RefCell::new((SAME, Vec::new())) };
}

/// `m` then `by` (by's change happens first, to the shape).
fn then(m: &Xform, by: &Xform) -> Xform {
    let mut o = [0.0; 12];
    for r in 0..3 {
        for c in 0..4 {
            let mut v = if c == 3 { m[r * 4 + 3] } else { 0.0 };
            for k in 0..3 {
                v += m[r * 4 + k] * by[k * 4 + c];
            }
            o[r * 4 + c] = v;
        }
    }
    o
}

fn turned() -> bool {
    XFORM.with(|x| x.borrow().0 != SAME)
}

fn at_now(p: V3) -> V3 {
    XFORM.with(|x| {
        let m = x.borrow().0;
        [0, 1, 2].map(|r| m[r * 4] * p[0] + m[r * 4 + 1] * p[1] + m[r * 4 + 2] * p[2] + m[r * 4 + 3])
    })
}

/// A triangle where the transform puts it; its normals turn with it (by the
/// inverse transpose, so a shape stretched one way stays lit rightly).
fn placed(t: &Tri) -> Tri {
    let m = XFORM.with(|x| x.borrow().0);
    let at = |p: V3| [0, 1, 2].map(|r| m[r * 4] * p[0] + m[r * 4 + 1] * p[1] + m[r * 4 + 2] * p[2] + m[r * 4 + 3]);
    let e = |r: usize, c: usize| m[r * 4 + c];
    // The cofactors: the inverse transpose, up to its size.
    let co = [
        [e(1, 1) * e(2, 2) - e(1, 2) * e(2, 1), e(1, 2) * e(2, 0) - e(1, 0) * e(2, 2), e(1, 0) * e(2, 1) - e(1, 1) * e(2, 0)],
        [e(0, 2) * e(2, 1) - e(0, 1) * e(2, 2), e(0, 0) * e(2, 2) - e(0, 2) * e(2, 0), e(0, 1) * e(2, 0) - e(0, 0) * e(2, 1)],
        [e(0, 1) * e(1, 2) - e(0, 2) * e(1, 1), e(0, 2) * e(1, 0) - e(0, 0) * e(1, 2), e(0, 0) * e(1, 1) - e(0, 1) * e(1, 0)],
    ];
    let det = e(0, 0) * co[0][0] + e(0, 1) * co[0][1] + e(0, 2) * co[0][2];
    let turn = |v: V3| norm([0, 1, 2].map(|r| (co[r][0] * v[0] + co[r][1] * v[1] + co[r][2] * v[2]) * det.signum()));
    // A mirror (a negative scale) turns the faces inside out: keep their order outward.
    let mut p = t.p.map(at);
    let mut uv = t.uv;
    let mut n = t.n.map(|n| n.map(turn));
    if det < 0.0 {
        p.swap(1, 2);
        uv.swap(1, 2);
        if let Some(n) = &mut n {
            n.swap(1, 2);
        }
    }
    Tri { p, uv, n }
}

/// game.push and the rest; true when `name` is one of them.
fn transform(name: &str, a: &[V]) -> bool {
    let by: Xform = match name {
        "push" => {
            XFORM.with(|x| {
                let mut x = x.borrow_mut();
                let now = x.0;
                x.1.push(now);
            });
            return true;
        }
        "pop" => {
            XFORM.with(|x| {
                let mut x = x.borrow_mut();
                x.0 = x.1.pop().unwrap_or(SAME);
            });
            return true;
        }
        "translate" => [1.0, 0.0, 0.0, n(a, 0, 0.0), 0.0, 1.0, 0.0, n(a, 1, 0.0), 0.0, 0.0, 1.0, n(a, 2, 0.0)],
        "scaleBy" => {
            let x = n(a, 0, 1.0);
            let (y, z) = (if a.len() > 1 { n(a, 1, 1.0) } else { x }, if a.len() > 2 { n(a, 2, 1.0) } else { x });
            [x, 0.0, 0.0, 0.0, 0.0, y, 0.0, 0.0, 0.0, 0.0, z, 0.0]
        }
        "rotate" => {
            // Turned about x, then y, then z (radians); y as a shape's spin turns it.
            let ((sx, cx), (sy, cy), (sz, cz)) = (n(a, 0, 0.0).sin_cos(), n(a, 1, 0.0).sin_cos(), n(a, 2, 0.0).sin_cos());
            let rx: Xform = [1.0, 0.0, 0.0, 0.0, 0.0, cx, -sx, 0.0, 0.0, sx, cx, 0.0];
            let ry: Xform = [cy, 0.0, sy, 0.0, 0.0, 1.0, 0.0, 0.0, -sy, 0.0, cy, 0.0];
            let rz: Xform = [cz, -sz, 0.0, 0.0, sz, cz, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0];
            then(&rz, &then(&ry, &rx))
        }
        _ => return false,
    };
    XFORM.with(|x| {
        let mut x = x.borrow_mut();
        x.0 = then(&x.0, &by);
    });
    true
}

/// Each frame starts where nothing is moved.
fn unmoved() {
    XFORM.with(|x| *x.borrow_mut() = (SAME, Vec::new()));
}

fn keep(name: &str, a: &[V], draw: impl FnOnce() -> R) -> R {
    // ELYSIUM_NO_KEEP=1 draws every shape the long way (to compare).
    thread_local! {
        static OFF: bool = std::env::var_os("ELYSIUM_NO_KEEP").is_some();
    }
    if OFF.with(|o| *o) {
        return draw();
    }
    let Some(key) = shape_key(name, a) else { return draw() };
    let hit = KEPT.with(|k| {
        let mut k = k.borrow_mut();
        let frame = k.3;
        k.2.insert(key);
        k.0.get_mut(&key).map(|e| {
            e.used = frame;
        }).is_some()
    });
    if hit {
        KEPT.with(|k| {
            let k = k.borrow();
            for part in &k.0[&key].parts {
                draw_kept(part);
            }
        });
        return Ok(V::Nil);
    }
    let again = KEPT.with(|k| {
        let k = k.borrow();
        k.1.contains(&key) && k.0.len() < KEEP_MOST
    });
    if !again {
        return draw();
    }
    RECORD.with(|r| *r.borrow_mut() = Some(Vec::new()));
    let out = draw();
    let parts = RECORD.with(|r| r.borrow_mut().take()).unwrap_or_default();
    if out.is_ok() {
        let parts = parts.into_iter().map(|(tris, paint, closed)| keep_part(tris, paint, closed)).collect();
        KEPT.with(|k| {
            let mut k = k.borrow_mut();
            let used = k.3;
            k.0.insert(key, Kept { parts, used });
        });
    }
    out
}

/// A shape part's corners (all its triangles, lit only by its own glow:
/// the rest of the light is the GPU's), each triangle's outward direction
/// and middle, and what blocks other lights.
fn keep_part(tris: Vec<Tri>, paint: Paint, closed: Option<V3>) -> KeptPart {
    let faces = tris
        .iter()
        .map(|tri| {
            let t = &tri.p;
            let n = norm(cross(sub(t[1], t[0]), sub(t[2], t[0])));
            let centre = [(t[0][0] + t[1][0] + t[2][0]) / 3.0, (t[0][1] + t[1][1] + t[2][1]) / 3.0, (t[0][2] + t[1][2] + t[2][2]) / 3.0];
            let out = match closed {
                Some(mid) if dot(n, sub(centre, mid)) < 0.0 => [-n[0], -n[1], -n[2]],
                _ => n,
            };
            (out, centre)
        })
        .collect();
    let mut corners = Vec::with_capacity(tris.len() * 3 * STRIDE3);
    lit_corners(&tris, paint, closed, None, true, &mut corners);
    let blocker = Blocker::new(tris.iter().map(|t| t.p).collect());
    KeptPart { tris, paint, closed, faces, corners, blocker }
}

/// A kept part this frame: its casters and blockers, then its corners
/// turned towards the eye (or the long way, when other lights are worked
/// out at its corners).
fn draw_kept(part: &KeptPart) {
    let (shadows, eye, others, lamps) = SCENE.with(|s| {
        let s = s.borrow();
        (s.shadows, s.eye, !s.lights.is_empty(), !s.lamps.is_empty())
    });
    if shadows {
        SCENE.with(|s| {
            let mut s = s.borrow_mut();
            if others || lamps {
                s.blockers.push(part.blocker.clone());
            }
            // Every side casts: the lamps' shadows go all round.
            for tri in part.tris.iter() {
                s.casters.push(tri.p);
            }
        });
    }
    // Lamps lit at the corners (where their shadows fall) change with them.
    let _ = others;
    if lamps && part.paint.lamps_done {
        emit_lit(&part.tris, part.paint, part.closed, None);
        return;
    }
    let cols = camera_cols();
    STATE.with(|st| {
        let mut st = st.borrow_mut();
        st.using3(part.paint.image, part.paint.normal, cols);
        let out = &mut st.verts3;
        out.reserve(part.corners.len());
        let each = 3 * STRIDE3;
        for (k, (o, centre)) in part.faces.iter().enumerate() {
            if part.closed.is_some() && dot(*o, sub(eye, *centre)) <= 0.0 {
                continue;
            }
            out.extend_from_slice(&part.corners[k * each..(k + 1) * each]);
        }
    });
}

/// The camera's matrix now (with the viewport), column after column.
fn camera_cols() -> [f32; 16] {
    let m = SCENE.with(|s| {
        let s = s.borrow();
        let (size, vp) = STATE.with(|st| {
            let st = st.borrow();
            (st.size, st.viewport)
        });
        in_viewport(s.eye, s.look, s.fov, (size.0 as f32, size.1 as f32), vp)
    });
    let mut cols = [0.0f32; 16];
    for (col, row) in (0..4).flat_map(|c| (0..4).map(move |r| (c, r))) {
        cols[col * 4 + row] = m[row][col];
    }
    cols
}

/// A new frame for kept shapes (once a frame: a clear doesn't start one):
/// calls made once last frame are the ones
/// this frame made, and shapes unused for a second are let go.
pub fn keep_frame() {
    KEPT.with(|k| {
        let mut k = k.borrow_mut();
        k.3 += 1;
        let this = std::mem::take(&mut k.2);
        k.1 = this;
        let frame = k.3;
        if frame % 60 == 0 {
            k.0.retain(|_, e| frame - e.used < 60);
        }
    });
}

/// With shadows on, keep the triangles of `tris` to cast this frame (every
/// side: the lamps' shadows go all round).
fn cast(tris: &[Tri]) {
    SCENE.with(|s| {
        let mut s = s.borrow_mut();
        if !s.shadows {
            return;
        }
        // Other lights and lamps shade the ground through any face, so
        // with them every triangle blocks them.
        if (!s.lights.is_empty() || !s.lamps.is_empty()) && !tris.is_empty() {
            s.blockers.push(Blocker::new(tris.iter().map(|t| t.p).collect()));
        }
        // Every side casts: the lamps' shadows go all round.
        for tri in tris {
            s.casters.push(tri.p);
        }
    });
}

/// Forget the frame's planes and shadow casters (a new frame, or a clear).
pub fn forget_frame() {
    SCENE.with(|s| {
        let mut s = s.borrow_mut();
        s.planes.clear();
        s.casters.clear();
        s.blockers.clear();
        s.sun_casters.clear();
        s.sun_view = None;
    });
}

/// Draw the frame's shadows (before its triangles go to the GPU).
pub fn finish_frame() {
    unmoved();
    finish_planes();
    let decals = SCENE.with(|s| std::mem::take(&mut s.borrow_mut().decals));
    if !decals.is_empty() {
        crate::game::STATE.with(|s| lay_decals(&mut s.borrow_mut(), &decals));
    }
    // A painted sky follows the sun.
    let repaint = SCENE.with(|s| {
        let s = s.borrow();
        s.sky_painted.filter(|&(_, at)| at != s.light).map(|(style, _)| (style, s.light))
    });
    if let Some((style, light)) = repaint {
        crate::game::put_pixels("sky:painted", SKY_W, SKY_H, paint_sky(style, light));
        SCENE.with(|s| s.borrow_mut().sky_painted = Some((style, light)));
    }
    crate::game::STATE.with(|s| s.borrow_mut().see_through_last());
}

/// The sun's view, and other lights' soft shadows on the planes.
fn finish_planes() {
    let (planes, blockers, lights, lamps) = SCENE.with(|s| {
        let mut s = s.borrow_mut();
        let casters = std::mem::take(&mut s.casters);
        // The sun's shadows fall on every surface by the GPU's shadow map.
        s.sun_view = sun_view(&casters, s.light, s.shadow_area);
        // Near the eye, sharper maps on balls along the view (unless the
        // program chose where the map is spent).
        s.cascades = if s.shadow_area.is_none() && s.sun_view.is_some() {
            let f = norm(sub(s.look, s.eye));
            CASCADES
                .iter()
                .filter_map(|&d| {
                    let c = [s.eye[0] + f[0] * d * 0.6, s.eye[1] + f[1] * d * 0.6, s.eye[2] + f[2] * d * 0.6];
                    sun_view(&casters, s.light, Some((c, d))).map(|v| (v, c, d))
                })
                .collect()
        } else {
            Vec::new()
        };
        s.sun_casters = casters;
        (std::mem::take(&mut s.planes), std::mem::take(&mut s.blockers), s.lights.clone(), s.lamps.clone())
    });
    if planes.is_empty() || blockers.is_empty() {
        return;
    }
    // Other lights and lamps: soft shadows. Which of them reach each
    // corner of a plane's pieces; each piece with a corner one of them
    // can't reach is drawn again, just above, lit at each corner by the
    // ones that do.
    let vis: Vec<Option<Vis>> = planes
        .iter()
        .map(|pl| {
            if blockers.is_empty() {
                return None;
            }
            let g = shadow_grid(pl.g);
            let (w, d) = (pl.half[0] * 2.0, pl.half[1] * 2.0);
            let (left, near) = (pl.at[0] - pl.half[0], pl.at[2] + pl.half[1]);
            let h = pl.at[1] + LIFT / 2.0;
            let mut seen = Vec::with_capacity((lights.len() + lamps.len()) * (g + 1) * (g + 1));
            for to in lights.iter().map(|l| Err(l.0)).chain(lamps.iter().map(|l| Ok(l.0))) {
                for i in 0..=g {
                    for j in 0..=g {
                        let at = [left + w * i as f32 / g as f32, h, near - d * j as f32 / g as f32];
                        // A light's direction goes on and on; the way to a lamp stops at it.
                        let (way, upto) = match to {
                            Err(dir) => (dir, f32::INFINITY),
                            Ok(lamp) => (sub(lamp, at), 1.0),
                        };
                        seen.push(if blocked(at, way, upto, &blockers) { 0.0 } else { 1.0 });
                    }
                }
            }
            Some(Vis { left, near, w, d, g, seen })
        })
        .collect();
    let others = lights.len() + lamps.len();
    for (pl, v) in planes.iter().zip(&vis) {
        let Some(v) = v else { continue };
        // Drawn in the plane's own pieces (a lamp's are finer than the grid
        // the shadows are worked out in), so the lamp's light matches.
        let g = pl.g.max(1);
        let h = pl.at[1] + LIFT / 2.0;
        let point = |i: usize, j: usize| -> (V3, UV) {
            let (x, z) = (v.left + v.w * i as f32 / g as f32, v.near - v.d * j as f32 / g as f32);
            ([x, h, z], [(x - v.left) / v.w * pl.rk[0], (1.0 - (v.near - z) / v.d) * pl.rk[1]])
        };
        let dark = |i: usize, j: usize| {
            let at = point(i, j).0;
            (0..others).any(|k| v.at(at, k) < 1.0)
        };
        let mut tris = Vec::new();
        for i in 0..g {
            for j in 0..g {
                if !(dark(i, j) || dark(i + 1, j) || dark(i + 1, j + 1) || dark(i, j + 1)) {
                    continue;
                }
                let (p00, p10, p11, p01) = (point(i, j), point(i + 1, j), point(i + 1, j + 1), point(i, j + 1));
                tris.push(Tri { p: [p00.0, p10.0, p11.0], uv: [p00.1, p10.1, p11.1], n: None });
                tris.push(Tri { p: [p00.0, p11.0, p01.0], uv: [p00.1, p11.1, p01.1], n: None });
            }
        }
        if !tris.is_empty() {
            emit_lit(&tris, pl.paint, None, Some(Ground { main: true, vis: Some(v) }));
        }
    }
}

/// How the ground is lit where shadows fall: with the main light or
/// without it (inside its shadow), and which other lights reach it.
#[derive(Clone, Copy)]
struct Ground<'a> {
    main: bool,
    vis: Option<&'a Vis>,
}

/// Which of the other lights, then the lamps, reach each corner of a
/// plane's pieces (1 or 0), corner (i, j) at `i * (g + 1) + j`.
struct Vis {
    left: f32,
    near: f32,
    w: f32,
    d: f32,
    g: usize,
    seen: Vec<f32>,
}

impl Vis {
    /// How much of light `k` reaches `at` on the plane: its piece's
    /// corners, blended (so shadows from these lights are soft).
    fn at(&self, at: V3, k: usize) -> f32 {
        let g = self.g;
        let corner = (g + 1) * (g + 1);
        let Some(s) = self.seen.get(k * corner..(k + 1) * corner) else { return 1.0 };
        let u = ((at[0] - self.left) / self.w * g as f32).clamp(0.0, g as f32);
        let v = ((self.near - at[2]) / self.d * g as f32).clamp(0.0, g as f32);
        let (i, j) = ((u as usize).min(g - 1), (v as usize).min(g - 1));
        let (fu, fv) = (u - i as f32, v - j as f32);
        let c = |a: usize, b: usize| s[a * (g + 1) + b];
        c(i, j) * (1.0 - fu) * (1.0 - fv) + c(i + 1, j) * fu * (1.0 - fv) + c(i + 1, j + 1) * fu * fv + c(i, j + 1) * (1.0 - fu) * fv
    }
}

/// One shape's triangles, and a ball around them: a ray that misses the
/// ball misses them all.
#[derive(Clone)]
struct Blocker {
    tris: Vec<[V3; 3]>,
    centre: V3,
    radius: f32,
}

impl Blocker {
    fn new(tris: Vec<[V3; 3]>) -> Blocker {
        let (mut lo, mut hi) = ([f32::MAX; 3], [f32::MIN; 3]);
        for p in tris.iter().flatten() {
            for k in 0..3 {
                lo[k] = lo[k].min(p[k]);
                hi[k] = hi[k].max(p[k]);
            }
        }
        let centre = [(lo[0] + hi[0]) / 2.0, (lo[1] + hi[1]) / 2.0, (lo[2] + hi[2]) / 2.0];
        let radius = tris.iter().flatten().map(|p| dot(sub(*p, centre), sub(*p, centre))).fold(0.0f32, f32::max).sqrt() + 1e-3;
        Blocker { tris, centre, radius }
    }
}

/// Whether a triangle of `blockers` is in the way from `at` along `to`, up
/// to `upto` times `to` (a light's direction, on and on; the way to a lamp, 1).
fn blocked(at: V3, to: V3, upto: f32, blockers: &[Blocker]) -> bool {
    blockers.iter().any(|b| {
        // The nearest the ray comes to the ball's centre.
        let oc = sub(b.centre, at);
        let k = (dot(oc, to) / dot(to, to).max(1e-12)).max(0.0);
        let near = sub(oc, [to[0] * k, to[1] * k, to[2] * k]);
        dot(near, near) <= b.radius * b.radius && hits(at, to, upto, &b.tris)
    })
}

/// Whether the ray from `at` along `to` crosses one of `tris` before `upto`.
fn hits(at: V3, to: V3, upto: f32, tris: &[[V3; 3]]) -> bool {
    // Möller–Trumbore: where the ray crosses each triangle's plane, and
    // whether that's inside it.
    tris.iter().any(|t| {
        let (e1, e2) = (sub(t[1], t[0]), sub(t[2], t[0]));
        let p = cross(to, e2);
        let det = dot(e1, p);
        if det.abs() < 1e-9 {
            return false;
        }
        let s = sub(at, t[0]);
        let u = dot(s, p) / det;
        if !(0.0..=1.0).contains(&u) {
            return false;
        }
        let q = cross(s, e1);
        let v = dot(to, q) / det;
        if v < 0.0 || u + v > 1.0 {
            return false;
        }
        let k = dot(e2, q) / det;
        k > 1e-4 && k < upto
    })
}

/// `emit`, or for `ground` (shadows on a plane): without the main light
/// where it's in the way, and only the other lights that reach each corner.
fn emit_lit(tris: &[Tri], paint: Paint, closed: Option<V3>, ground: Option<Ground>) {
    let cols = camera_cols();
    let mut out = STATE.with(|st| {
        let mut st = st.borrow_mut();
        st.using3(paint.image, paint.normal, cols);
        std::mem::take(&mut st.verts3)
    });
    lit_corners(tris, paint, closed, ground, false, &mut out);
    STATE.with(|st| st.borrow_mut().verts3 = out);
}

/// The corners of `tris` for the GPU into `out`: those of a closed shape
/// turned away from the eye left out unless `all`.
fn lit_corners(tris: &[Tri], paint: Paint, closed: Option<V3>, ground: Option<Ground>, all: bool, out: &mut Vec<f32>) {
    let c = paint.c;
    let (light, ambient, eye, lights, tint, lamps) = SCENE.with(|s| {
        let s = s.borrow();
        let (size, vp) = STATE.with(|st| {
            let st = st.borrow();
            (st.size, st.viewport)
        });
        let _ = (size, vp);
        (s.light, s.ambient, s.eye, s.lights.clone(), s.tint, s.lamps.clone())
    });
    // The light a face (or a corner) facing `d` gets, in red, green and
    // blue: the ambient (white), and each light in its colour by how
    // squarely it falls, up to full. A flat face is lit from either side.
    // A lamp's light at `at`: from the lamp's direction, fading with the
    // square of the way to the edge of its reach.
    // Lamps are worked out at each pixel by the GPU, except where their
    // shadows fall (the ground's pieces), which are worked out here.
    let lamps_here = ground.is_some() || paint.lamps_done;
    // A surface (not a shadow over the ground) has the sun and the other
    // lights worked out at each pixel by the GPU: its corners carry the rest.
    let by_pixel = ground.is_none();
    // With no other lights to add here (the usual case: the sun and the
    // lamps are worked out at each pixel by the GPU), a corner's light is
    // only its own glow.
    let nothing_here = (lights.is_empty() || by_pixel) && (lamps.is_empty() || !lamps_here);
    let shine = |d: V3, flat: bool, at: V3| -> [f32; 3] {
        let mut out = paint.emissive;
        if nothing_here {
            return out;
        }
        let by = |l: V3| if flat { dot(d, l).abs() } else { dot(d, l).max(0.0) };
        // On the ground: how much of other light (or lamp) k reaches `at`.
        let reaches = |k: usize| ground.and_then(|g| g.vis).map_or(1.0, |v| v.at(at, k));
        // The sun is worked out at each pixel by the GPU (with its shadow map).
        if !by_pixel {
            for (k, (l, s, c)) in lights.iter().enumerate() {
                let b = by(*l) * reaches(k) * s;
                for ch in 0..3 {
                    out[ch] += b * c[ch];
                }
            }
        }
        if lamps_here {
            for (k, (p, reach, c, aim)) in lamps.iter().enumerate() {
                let to = sub(*p, at);
                let fade = (1.0 - dot(to, to).sqrt() / reach).max(0.0);
                if fade > 0.0 {
                    let l = norm(to);
                    let b = fade * fade * by(l) * cone(*aim, l) * reaches(lights.len() + k);
                    for ch in 0..3 {
                        out[ch] += b * c[ch];
                    }
                }
            }
        }
        out
    };
    let flags = if lamps_here { LAMPS_DONE } else { 0.0 }
        + if ground.is_some_and(|g| !g.main) { NO_SUN } else { 0.0 }
        + if paint.normal >= 0 { BUMPY } else { 0.0 }
        + if ground.is_some() { GROUND } else { 0.0 };
    let _ = (ambient, tint, light);
    {
        out.reserve(tris.len() * 3 * STRIDE3);
        for tri in tris {
            let t = &tri.p;
            let n = norm(cross(sub(t[1], t[0]), sub(t[2], t[0])));
            // A closed shape's face (a box's): which way is out of it.
            let outward = closed.map(|mid| {
                let centre = [(t[0][0] + t[1][0] + t[2][0]) / 3.0, (t[0][1] + t[1][1] + t[2][1]) / 3.0, (t[0][2] + t[1][2] + t[2][2]) / 3.0];
                (if dot(n, sub(centre, mid)) < 0.0 { [-n[0], -n[1], -n[2]] } else { n }, centre)
            });
            if let (Some((out, centre)), false) = (outward, all) {
                if dot(out, sub(eye, centre)) <= 0.0 {
                    continue;
                }
            }
            // Flat faces are lit from either side, so a shape's winding
            // doesn't matter; a rounded one by its corners' directions. A
            // closed shape's faces only from outside: the sun on the far side
            // of a box doesn't light its near face (and its shadow map, which
            // shades that face, then agrees, edges and all).
            // Each corner is lit where it is (it matters for lamps), a flat
            // face by its own direction and a rounded one by its corner's.
            let facing = |k: usize| match &tri.n {
                Some(ns) if ground.is_none() => (ns[k], false),
                _ => match (outward, ground.is_none()) {
                    (Some((out, _)), true) => (out, false),
                    _ => (n, true),
                },
            };
            // The way the picture goes across, in the world (for a normal
            // map), with the side its up is on; its length is the relief.
            let tangent = {
                let (e1, e2) = (sub(t[1], t[0]), sub(t[2], t[0]));
                let (du1, dv1, du2, dv2) = (tri.uv[1][0] - tri.uv[0][0], tri.uv[1][1] - tri.uv[0][1], tri.uv[2][0] - tri.uv[0][0], tri.uv[2][1] - tri.uv[0][1]);
                let det = du1 * dv2 - du2 * dv1;
                if paint.normal < 0 || det.abs() < 1e-12 {
                    [1.0, 0.0, 0.0, 1.0]
                } else {
                    let r = 1.0 / det;
                    let tg = norm([(e1[0] * dv2 - e2[0] * dv1) * r, (e1[1] * dv2 - e2[1] * dv1) * r, (e1[2] * dv2 - e2[2] * dv1) * r]);
                    // Down the picture (v grows down it); its up is the other way.
                    let down = [(e2[0] * du1 - e1[0] * du2) * r, (e2[1] * du1 - e1[1] * du2) * r, (e2[2] * du1 - e1[2] * du2) * r];
                    let side = if dot(cross(n, tg), down) > 0.0 { -1.0 } else { 1.0 };
                    let k = paint.relief.max(1e-3);
                    [tg[0] * k, tg[1] * k, tg[2] * k, side]
                }
            };
            for (k, (p, uv)) in t.iter().zip(&tri.uv).enumerate() {
                let (d, flat) = facing(k);
                let l = shine(d, flat, *p);
                // The GPU projects the corner (with the run's matrix).
                out.extend_from_slice(&[0.0; 4]);
                out.extend_from_slice(uv);
                out.extend_from_slice(&c);
                out.extend_from_slice(&l);
                out.extend_from_slice(p);
                out.extend_from_slice(&d);
                out.extend_from_slice(&[paint.roughness, paint.metalness, flags + if flat { TWO_SIDED } else { 0.0 }]);
                out.extend_from_slice(&tangent);
            }
        }
        debug_assert!(out.len() % STRIDE3 == 0);
    }
}

/// A four-cornered face (a, b along the bottom, then c, d along the top),
/// cut into `g` by `g` pieces; the picture's top is along d to c.
/// A picture that repeats every `repeat` metres goes across it that many times.
fn quad(a: V3, b: V3, c: V3, d: V3, g: usize, repeat: f32, out: &mut Vec<Tri>) {
    let len = |p: V3, q: V3| dot(sub(q, p), sub(q, p)).sqrt();
    let (su, sv) = (times(len(a, b), repeat), times(len(a, d), repeat));
    let at = |u: f32, v: f32| -> V3 {
        let mut p = [0.0; 3];
        for k in 0..3 {
            p[k] = a[k] * (1.0 - u) * (1.0 - v) + b[k] * u * (1.0 - v) + c[k] * u * v + d[k] * (1.0 - u) * v;
        }
        p
    };
    let g = g.max(1);
    for i in 0..g {
        for j in 0..g {
            let (u0, u1, v0, v1) = (i as f32 / g as f32, (i + 1) as f32 / g as f32, j as f32 / g as f32, (j + 1) as f32 / g as f32);
            let (p00, p10, p11, p01) = (at(u0, v0), at(u1, v0), at(u1, v1), at(u0, v1));
            let (t00, t10, t11, t01) = ([u0 * su, (1.0 - v0) * sv], [u1 * su, (1.0 - v0) * sv], [u1 * su, (1.0 - v1) * sv], [u0 * su, (1.0 - v1) * sv]);
            out.push(Tri { p: [p00, p10, p11], uv: [t00, t10, t11], n: None });
            out.push(Tri { p: [p00, p11, p01], uv: [t00, t11, t01], n: None });
        }
    }
}

/// A box's triangles: w by h by d around (x, y, z), turned `spin` around
/// y, each face cut `g` by `g`.
fn box_tris(at: V3, size: V3, spin: f32, g: usize, repeat: f32) -> Vec<Tri> {
    let (hx, hy, hz) = (size[0] / 2.0, size[1] / 2.0, size[2] / 2.0);
    let (sn, cs) = spin.sin_cos();
    let p = |x: f32, y: f32, z: f32| -> V3 { [at[0] + x * cs + z * sn, at[1] + y, at[2] - x * sn + z * cs] };
    let c = [
        p(-hx, -hy, -hz), p(hx, -hy, -hz), p(hx, hy, -hz), p(-hx, hy, -hz),
        p(-hx, -hy, hz), p(hx, -hy, hz), p(hx, hy, hz), p(-hx, hy, hz),
    ];
    let faces = [[4, 5, 6, 7], [1, 0, 3, 2], [5, 1, 2, 6], [0, 4, 7, 3], [7, 6, 2, 3], [0, 1, 5, 4]];
    let mut out = Vec::with_capacity(12 * g * g);
    for f in faces {
        quad(c[f[0]], c[f[1]], c[f[2]], c[f[3]], g, repeat, &mut out);
    }
    out
}

fn sphere_tris(at: V3, r: f32) -> Vec<Tri> {
    // A ball of radius 1 at the middle, made once; each ball is it moved
    // and sized (the sines and cosines were most of a ball's cost).
    thread_local! {
        static UNIT: Vec<Tri> = unit_sphere();
    }
    UNIT.with(|unit| {
        unit.iter()
            .map(|t| {
                let at_ = |q: V3| [at[0] + r * q[0], at[1] + r * q[1], at[2] + r * q[2]];
                Tri { p: [at_(t.p[0]), at_(t.p[1]), at_(t.p[2])], uv: t.uv, n: t.n }
            })
            .collect()
    })
}

fn unit_sphere() -> Vec<Tri> {
    let (at, r) = ([0.0f32; 3], 1.0f32);
    let (rings, segs) = (12, 24);
    let p = |i: usize, j: usize| -> V3 {
        let th = i as f32 / rings as f32 * std::f32::consts::PI;
        let ph = j as f32 / segs as f32 * std::f32::consts::TAU;
        [at[0] + r * th.sin() * ph.cos(), at[1] + r * th.cos(), at[2] + r * th.sin() * ph.sin()]
    };
    let mut out = Vec::with_capacity(rings * segs * 2);
    for i in 0..rings {
        for j in 0..segs {
            let (a, b, c, d) = (p(i, j), p(i + 1, j), p(i + 1, j + 1), p(i, j + 1));
            // Around the sphere left to right, top to bottom on the picture.
            let uv = |i: usize, j: usize| -> UV { [1.0 - j as f32 / segs as f32, i as f32 / rings as f32] };
            let (ta, tb, tc, td) = (uv(i, j), uv(i + 1, j), uv(i + 1, j + 1), uv(i, j + 1));
            // On a sphere the surface faces straight out from the middle.
            let out_of = |q: V3| norm(sub(q, at));
            let (na, nb, nc, nd) = (out_of(a), out_of(b), out_of(c), out_of(d));
            if i > 0 {
                out.push(Tri { p: [a, b, d], uv: [ta, tb, td], n: Some([na, nb, nd]) });
            }
            if i < rings - 1 {
                out.push(Tri { p: [b, c, d], uv: [tb, tc, td], n: Some([nb, nc, nd]) });
            }
        }
    }
    out
}

/// A Wavefront OBJ file's faces, as triangles (fans for bigger faces), with
/// their texture coordinates (`vt`, the picture's bottom at 0) where given.
pub fn parse_obj(text: &str) -> Vec<Tri> {
    let mut vs: Vec<V3> = Vec::new();
    let mut ts: Vec<UV> = Vec::new();
    let mut ns: Vec<V3> = Vec::new();
    let mut out = Vec::new();
    let index = |x: &str, len: usize| -> Option<usize> {
        let i = x.parse::<i64>().ok()?;
        let i = if i < 0 { len.checked_sub((-i) as usize)? } else { (i as usize).checked_sub(1)? };
        (i < len).then_some(i)
    };
    for line in text.lines() {
        let mut it = line.split_whitespace();
        match it.next() {
            Some("v") => {
                let n: Vec<f32> = it.take(3).map(|x| x.parse().unwrap_or(0.0)).collect();
                if n.len() == 3 {
                    vs.push([n[0], n[1], n[2]]);
                }
            }
            Some("vn") => {
                let n: Vec<f32> = it.take(3).map(|x| x.parse().unwrap_or(0.0)).collect();
                if n.len() == 3 {
                    ns.push(norm([n[0], n[1], n[2]]));
                }
            }
            Some("vt") => {
                let n: Vec<f32> = it.take(2).map(|x| x.parse().unwrap_or(0.0)).collect();
                ts.push([n.first().copied().unwrap_or(0.0), 1.0 - n.get(1).copied().unwrap_or(0.0)]);
            }
            Some("f") => {
                let corners: Vec<(V3, UV, Option<V3>)> = it
                    .filter_map(|x| {
                        let mut parts = x.split('/');
                        let v = index(parts.next()?, vs.len())?;
                        let t = parts.next().and_then(|t| index(t, ts.len())).map(|t| ts[t]).unwrap_or([0.0, 0.0]);
                        let n = parts.next().and_then(|n| index(n, ns.len())).map(|n| ns[n]);
                        Some((vs[v], t, n))
                    })
                    .collect();
                for k in 1..corners.len().saturating_sub(1) {
                    let (a, b, c) = (corners[0], corners[k], corners[k + 1]);
                    let n = match (a.2, b.2, c.2) {
                        (Some(x), Some(y), Some(z)) => Some([x, y, z]),
                        _ => None,
                    };
                    out.push(Tri { p: [a.0, b.0, c.0], uv: [a.1, b.1, c.1], n });
                }
            }
            _ => {}
        }
    }
    out
}

fn n(a: &[V], i: usize, default: f32) -> f32 {
    match a.get(i) {
        Some(V::Int(x)) => *x as f32,
        Some(V::Float(x)) => *x as f32,
        _ => default,
    }
}

/// Whether a colour argument names a picture (`"crate.png"`).
pub fn is_image(name: &str) -> bool {
    let l = name.to_ascii_lowercase();
    [".png", ".jpg", ".jpeg", ".bmp", ".gif", ".webp"].iter().any(|e| l.ends_with(e))
}

/// What argument `i` paints with: a colour, a picture, or a material's name.
fn paint(a: &[V], i: usize) -> Result<Paint, Ctl> {
    Ok(match a.get(i) {
        None | Some(V::Nil) => Paint::plain([0.8, 0.8, 0.8, 1.0], -1),
        Some(V::Str(name)) if is_image(name) => match crate::game::load(name)? {
            Some(id) => Paint::plain([1.0, 1.0, 1.0, 1.0], id as i32),
            None => Paint::plain([0.8, 0.8, 0.8, 1.0], -1),
        },
        Some(V::Str(name)) if SCENE.with(|s| s.borrow().materials.contains_key(name.as_ref() as &str)) => {
            let m = SCENE.with(|s| s.borrow().materials[name.as_ref() as &str].clone());
            let image = match &m.picture {
                Some(p) => crate::game::load(p)?.map_or(-1, |id| id as i32),
                None => -1,
            };
            let normal = match &m.normal {
                Some(p) => crate::game::load(p)?.map_or(-1, |id| id as i32),
                None => -1,
            };
            Paint { c: m.color, image, repeat: m.repeat, roughness: m.roughness, metalness: m.metalness, lamps_done: false, normal, relief: m.relief, emissive: m.emissive }
        }
        Some(v) => Paint::plain(color(v), -1),
    })
}

/// `game.material(name, {...})`: a material made (or changed) from a record:
/// "color", "picture", "repeat" (metres), "roughness", "metalness", "opacity",
/// "normal" (a normal map), "relief" (how deep it is, 1) and "emissive".
fn material(a: &[V]) -> R {
    let name = a.first().map(show).unwrap_or_default();
    let field = |k: &str| match a.get(1) {
        Some(V::Rec(r)) => r.borrow().iter().find(|(n, _)| n.as_ref() as &str == k).map(|(_, v)| v.clone()),
        _ => None,
    };
    let num = |k: &str, d: f32| match field(k) {
        Some(V::Int(i)) => i as f32,
        Some(V::Float(f)) => f as f32,
        _ => d,
    };
    let picture = match field("picture") {
        Some(V::Str(p)) if !p.is_empty() => Some(p.to_string()),
        _ => None,
    };
    let mut c = match field("color") {
        Some(v @ V::Str(_)) => color(&v),
        _ if picture.is_some() => [1.0, 1.0, 1.0, 1.0],
        _ => [0.8, 0.8, 0.8, 1.0],
    };
    c[3] *= num("opacity", 1.0).clamp(0.0, 1.0);
    let normal = match field("normal") {
        Some(V::Str(p)) if !p.is_empty() => Some(p.to_string()),
        _ => None,
    };
    // "emissive": a strength (its own colour glows that much), or the colour it glows.
    let emissive = match field("emissive") {
        Some(V::Int(i)) => [(i as f32).max(0.0); 3],
        Some(V::Float(f)) => [(f as f32).max(0.0); 3],
        Some(v @ V::Str(_)) => {
            let e = color(&v);
            [0, 1, 2].map(|k| if c[k] > 0.02 { (e[k] / c[k]).min(4.0) } else { e[k] })
        }
        _ => [0.0; 3],
    };
    // Glass that bends what's behind it ("transmission", 0 to 1): carried
    // as a metalness below 0 (glass isn't metal), see-through so it's drawn
    // after what it shows.
    let transmission = num("transmission", 0.0).clamp(0.0, 1.0);
    let metalness = if transmission > 0.0 {
        c[3] = c[3].min(0.998);
        SCENE.with(|s| s.borrow_mut().transmission = true);
        -transmission
    } else {
        num("metalness", 0.0).clamp(0.0, 1.0)
    };
    let m = Material { color: c, picture, repeat: num("repeat", 0.0).max(0.0), roughness: num("roughness", 0.5).clamp(0.0, 1.0), metalness, normal, relief: num("relief", 1.0).clamp(0.0, 4.0), emissive };
    SCENE.with(|s| {
        let mut s = s.borrow_mut();
        s.materials.insert(name, m);
        s.materials_version += 1;
    });
    Ok(V::Nil)
}

#[derive(Clone)]
struct Loaded {
    rest: Vec<crate::gltf::Part>,
    model: Option<std::rc::Rc<crate::gltf::Model>>,
}

/// A model from the assets; None when it can't be read (said once).
/// Whether the model (OBJ, glTF) or picture `name` of the assets has loaded,
/// loading it now if it hasn't.
pub fn ready(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    if lower.ends_with(".obj") || crate::gltf::is_gltf(name) {
        return model_named(name).is_some();
    }
    matches!(crate::game::load(name), Ok(Some(_)))
}

fn load_model(name: &str) -> Option<Loaded> {
    if crate::gltf::is_gltf(name) {
        let bytes = crate::game::asset_bytes(name)?;
        match crate::gltf::load(name, &bytes, &|f| crate::game::asset_bytes(f)) {
            Ok(model) => Some(Loaded { rest: model.pose(None), model: Some(std::rc::Rc::new(model)) }),
            Err(e) => {
                write_err(&format!("can't read the model assets/{}: {}\n", name, e));
                None
            }
        }
    } else {
        let tris = parse_obj(&crate::game::asset_text(name)?);
        Some(Loaded { rest: vec![crate::gltf::Part { tris, color: [0.8, 0.8, 0.8, 1.0], picture: None }], model: None })
    }
}

/// The model `name`, loaded the first time it's asked for.
fn model_named(name: &str) -> Option<Loaded> {
    SCENE.with(|s| {
        let mut s = s.borrow_mut();
        s.models.entry(name.to_string()).or_insert_with(|| load_model(name)).clone()
    })
}

/// The parts of `name` as posed (`game.pose`), or at rest.
fn posed(name: &str, loaded: &Loaded) -> Result<Vec<crate::gltf::Part>, Ctl> {
    let Some((which, secs)) = SCENE.with(|s| s.borrow().poses.get(name).cloned()) else { return Ok(loaded.rest.clone()) };
    let Some(model) = &loaded.model else {
        return Err(Ctl::Panic(format!("the model {} has no animations (a glTF model can have them; an OBJ file can't)", name)));
    };
    match model.animation(&which) {
        Some(k) => Ok(model.pose(Some((k, secs)))),
        None => {
            let names: Vec<&str> = model.animations.iter().map(|a| a.name.as_str()).collect();
            Err(Ctl::Panic(if names.is_empty() {
                format!("the model {} has no animations", name)
            } else {
                format!("the model {} has no animation `{}` (it has {})", name, which, names.join(", "))
            }))
        }
    }
}

pub fn call(name: &str, a: &[V]) -> Option<R> {
    if transform(name, a) {
        return Some(Ok(V::Nil));
    }
    // A plane is kept too while there are no shadows (with them, it takes
    // the shadows of whatever moves above it).
    let still = matches!(name, "box" | "cube" | "sphere" | "model") || (name == "plane" && !SCENE.with(|s| s.borrow().shadows));
    if still && RECORD.with(|r| r.borrow().is_none()) {
        return Some(keep(name, a, || shape(name, a).unwrap_or(Ok(V::Nil))));
    }
    shape(name, a)
}

/// The 3D calls (shapes drawn the long way).
fn shape(name: &str, a: &[V]) -> Option<R> {
    Some(match name {
        "camera" => {
            SCENE.with(|s| {
                let mut s = s.borrow_mut();
                s.eye = [n(a, 0, 0.0), n(a, 1, 2.0), n(a, 2, 6.0)];
                s.look = [n(a, 3, 0.0), n(a, 4, 0.0), n(a, 5, 0.0)];
                s.fov = n(a, 6, 60.0).clamp(1.0, 170.0);
            });
            Ok(V::Nil)
        }
        "light" => {
            SCENE.with(|s| {
                let mut s = s.borrow_mut();
                s.light = norm([n(a, 0, 0.5), n(a, 1, 1.0), n(a, 2, 0.3)]);
                s.ambient = n(a, 3, 0.35).clamp(0.0, 1.0);
                s.tint = tint(a.get(4));
                s.lights.clear();
                s.lamps.clear();
            });
            Ok(V::Nil)
        }
        "spot" => {
            // A spot: a lamp at x, y, z that shines towards aimX, aimY, aimZ
            // in a cone `angle` degrees across (softening at its edge), as
            // far as `reach`.
            SCENE.with(|s| {
                let mut s = s.borrow_mut();
                let at = [n(a, 0, 0.0), n(a, 1, 3.0), n(a, 2, 0.0)];
                let towards = [n(a, 3, 0.0), n(a, 4, 0.0), n(a, 5, 0.0)];
                let d = sub(towards, at);
                let d = if dot(d, d) < 1e-8 { [0.0, -1.0, 0.0] } else { norm(d) };
                let angle = n(a, 6, 45.0).clamp(1.0, 179.0);
                let reach = n(a, 7, 8.0).max(0.01);
                if s.lamps.len() < 8 {
                    s.lamps.push((at, reach, tint(a.get(8)), [d[0], d[1], d[2], (angle.to_radians() / 2.0).cos()]));
                }
            });
            Ok(V::Nil)
        }
        "lamp" => {
            SCENE.with(|s| {
                let mut s = s.borrow_mut();
                let at = [n(a, 0, 0.0), n(a, 1, 1.0), n(a, 2, 0.0)];
                let reach = n(a, 3, 5.0).max(0.01);
                if s.lamps.len() < 8 {
                    s.lamps.push((at, reach, tint(a.get(4)), ALL_ROUND));
                }
            });
            Ok(V::Nil)
        }
        "addLight" => {
            SCENE.with(|s| {
                let mut s = s.borrow_mut();
                let d = norm([n(a, 0, 0.0), n(a, 1, 1.0), n(a, 2, 0.0)]);
                let strength = n(a, 3, 0.5).clamp(0.0, 1.0);
                // Eight are plenty; more are left out, so a frame that adds one each time can't grow without end.
                if s.lights.len() < 8 {
                    s.lights.push((d, strength, tint(a.get(4))));
                }
            });
            Ok(V::Nil)
        }
        "sky" => {
            // A panorama picture (as wide as twice its height, all the way
            // round) for the sky behind the 3D; "none" takes it away.
            let style = match a.first() {
                Some(V::Str(name)) if name.as_ref() as &str == "day" => Some(0u8),
                Some(V::Str(name)) if name.as_ref() as &str == "sunset" => Some(1u8),
                _ => None,
            };
            if let Some(style) = style {
                let light = SCENE.with(|s| s.borrow().light);
                let id = crate::game::put_pixels("sky:painted", SKY_W, SKY_H, paint_sky(style, light));
                SCENE.with(|s| {
                    let mut s = s.borrow_mut();
                    s.sky = id as i32;
                    s.sky_painted = Some((style, light));
                });
                return Some(Ok(V::Nil));
            }
            SCENE.with(|s| s.borrow_mut().sky_painted = None);
            let id = match a.first() {
                Some(V::Str(name)) if is_image(name) => match crate::game::load(name) {
                    Ok(id) => id.map_or(-1, |id| id as i32),
                    Err(e) => return Some(Err(e)),
                },
                _ => -1,
            };
            SCENE.with(|s| s.borrow_mut().sky = id);
            Ok(V::Nil)
        }
        "decal" => {
            // A picture laid on the surfaces at x, y, z (a box `size` wide,
            // half as deep), facing nx, ny, nz, turned `angle` degrees.
            let id = match a.first() {
                Some(V::Str(name)) if is_image(name) => match crate::game::load(name) {
                    Ok(Some(id)) => id as i32,
                    Ok(None) => return Some(Ok(V::Nil)),
                    Err(e) => return Some(Err(e)),
                },
                _ => return Some(Ok(V::Nil)),
            };
            let at = [n(a, 1, 0.0), n(a, 2, 0.0), n(a, 3, 0.0)];
            let size = n(a, 4, 1.0).max(1e-3);
            let f = norm([n(a, 5, 0.0), n(a, 6, 1.0), n(a, 7, 0.0)]);
            let turn = n(a, 8, 0.0).to_radians();
            let reference = if f[1].abs() < 0.9 { [0.0, 1.0, 0.0] } else { [0.0, 0.0, -1.0] };
            let u0 = norm(cross(reference, f));
            let v0 = cross(f, u0);
            let (s, c) = turn.sin_cos();
            let u = [(u0[0] * c + v0[0] * s) * size, (u0[1] * c + v0[1] * s) * size, (u0[2] * c + v0[2] * s) * size];
            let v = [(v0[0] * c - u0[0] * s) * size, (v0[1] * c - u0[1] * s) * size, (v0[2] * c - u0[2] * s) * size];
            SCENE.with(|sc| sc.borrow_mut().decals.push((id, at, f, u, v)));
            Ok(V::Nil)
        }
        "filtering" => {
            // "smooth" (blended up close, sharp at low angles) or "pixel"
            // (crisp up close, the default).
            let smooth = matches!(a.first(), Some(V::Str(m)) if m.as_ref() as &str == "smooth");
            SCENE.with(|s| s.borrow_mut().smooth = smooth);
            Ok(V::Nil)
        }
        "grade" => {
            // A record of "saturation", "contrast", "gamma" (1 leaves each
            // as it is), "warmth" and "tint" (0: as it is); nil turns it off.
            let field = |k: &str| match a.first() {
                Some(V::Rec(r)) => match r.borrow().iter().find(|(n, _)| n.as_ref() as &str == k).map(|(_, v)| v.clone()) {
                    Some(V::Int(i)) => Some(i as f32),
                    Some(V::Float(f)) => Some(f as f32),
                    _ => None,
                },
                _ => None,
            };
            let on = matches!(a.first(), Some(V::Rec(_)));
            let g = [
                field("saturation").unwrap_or(1.0).max(0.0),
                field("contrast").unwrap_or(1.0).max(0.0),
                field("warmth").unwrap_or(0.0).clamp(-1.0, 1.0),
                field("tint").unwrap_or(0.0).clamp(-1.0, 1.0),
                field("gamma").unwrap_or(1.0).max(0.01),
            ];
            SCENE.with(|s| s.borrow_mut().grade = if on && g != [1.0, 1.0, 0.0, 0.0, 1.0] { Some(g) } else { None });
            Ok(V::Nil)
        }
        "antialias" => {
            let on = !matches!(a.first(), Some(V::Bool(false)) | Some(V::Nil) | None);
            SCENE.with(|s| s.borrow_mut().antialias = on);
            Ok(V::Nil)
        }
        "bloom" => {
            let k = n(a, 0, 0.0).clamp(0.0, 1.0);
            SCENE.with(|s| s.borrow_mut().bloom = k);
            Ok(V::Nil)
        }
        "tonemap" => {
            let mode = match a.first() {
                Some(V::Str(m)) => match m.to_lowercase().as_str() {
                    "aces" => 1,
                    "agx" => 2,
                    "reinhard" => 3,
                    _ => 0,
                },
                _ => 0,
            };
            SCENE.with(|s| s.borrow_mut().tonemap = mode);
            Ok(V::Nil)
        }
        "exposure" => {
            let e = n(a, 0, 0.0).clamp(-16.0, 16.0);
            SCENE.with(|s| s.borrow_mut().exposure = e);
            Ok(V::Nil)
        }
        "skyLight" => {
            // The light from all around: `sky`'s colour on what faces up,
            // `ground`'s (the light the ground sends back) on what faces
            // down, between them on the sides; "none" for the even ambient.
            let rgb = |i: usize| match a.get(i) {
                Some(V::Str(c)) => {
                    let k = color(&V::Str(c.clone()));
                    Some([k[0], k[1], k[2]])
                }
                _ => None,
            };
            let light = match (rgb(0), rgb(1)) {
                (Some(sky), Some(ground)) if !matches!(a.first(), Some(V::Str(c)) if &c[..] == "none") => Some((sky, ground, n(a, 2, 0.35).clamp(0.0, 1.0))),
                _ => None,
            };
            SCENE.with(|s| s.borrow_mut().sky_light = light);
            Ok(V::Nil)
        }
        "bounce" => {
            // Bounced light: what's lit lights what's near it, by
            // `strength` (0 off, 1 full), from surfaces within `reach` metres.
            let strength = n(a, 0, 0.0).clamp(0.0, 4.0);
            let reach = n(a, 1, 2.0).clamp(0.1, 20.0);
            SCENE.with(|s| s.borrow_mut().bounce = (strength, reach));
            Ok(V::Nil)
        }
        "occlusion" => {
            // Soft corners: creases and the ground under things darken, by
            // `strength` (0 off, 1 full), where surfaces within `reach`
            // metres hide the sky's and the lamps' light.
            let strength = n(a, 0, 0.0).clamp(0.0, 2.0);
            let reach = n(a, 1, 0.5).clamp(0.02, 10.0);
            SCENE.with(|s| s.borrow_mut().occlusion = (strength, reach));
            Ok(V::Nil)
        }
        "probe" => {
            // A reflection probe at a point ("none" takes it away).
            let at = match a.first() {
                Some(V::Str(c)) if &c[..] == "none" => None,
                _ => Some([n(a, 0, 0.0), n(a, 1, 0.0), n(a, 2, 0.0)]),
            };
            SCENE.with(|s| s.borrow_mut().probe = at);
            Ok(V::Nil)
        }
        "volumetric" => {
            // Fog that light shines through (0 turns it off): its thickness, a
            // metre of air taking in that much (0.02 is a light haze, 0.1 thick).
            let k = n(a, 0, 0.0).clamp(0.0, 2.0);
            SCENE.with(|s| s.borrow_mut().volumetric = k);
            Ok(V::Nil)
        }
        "fog" => {
            // Fog of a colour, from `start` metres from the eye (clear) to `end`
            // (all fog); "none", or an end not past the start, takes it away.
            let (start, end) = (n(a, 1, 0.0).max(0.0), n(a, 2, 0.0));
            let fog = match a.first() {
                Some(V::Str(c)) if &c[..] != "none" && end > start => {
                    let rgba = color(&V::Str(c.clone()));
                    Some(([rgba[0], rgba[1], rgba[2]], start, end))
                }
                _ => None,
            };
            SCENE.with(|s| s.borrow_mut().fog = fog);
            Ok(V::Nil)
        }
        "shadowArea" => {
            // Spend the sun's shadow map on a ball (middle, radius): nothing
            // outside it is shaded by the sun. A radius of 0 or less: everything.
            let radius = n(a, 3, 0.0);
            let area = if radius > 0.0 { Some(([n(a, 0, 0.0), n(a, 1, 0.0), n(a, 2, 0.0)], radius)) } else { None };
            SCENE.with(|s| s.borrow_mut().shadow_area = area);
            Ok(V::Nil)
        }
        "shadows" => {
            let on = !matches!(a.first(), Some(V::Bool(false)) | Some(V::Nil));
            SCENE.with(|s| s.borrow_mut().shadows = on);
            if !on {
                forget_frame();
            }
            Ok(V::Nil)
        }
        "material" => material(a),
        "cube" => {
            let s = n(a, 3, 1.0);
            let at = [n(a, 0, 0.0), n(a, 1, 0.0), n(a, 2, 0.0)];
            let p = match paint(a, 4) { Ok(p) => p, Err(e) => return Some(Err(e)) };
            emit(&box_tris(at, [s, s, s], n(a, 5, 0.0), if p.image >= 0 { GRID } else { 1 }, p.repeat), p, Some(at));
            Ok(V::Nil)
        }
        "box" => {
            let at = [n(a, 0, 0.0), n(a, 1, 0.0), n(a, 2, 0.0)];
            let p = match paint(a, 6) { Ok(p) => p, Err(e) => return Some(Err(e)) };
            emit(&box_tris(at, [n(a, 3, 1.0), n(a, 4, 1.0), n(a, 5, 1.0)], n(a, 7, 0.0), if p.image >= 0 { GRID } else { 1 }, p.repeat), p, Some(at));
            Ok(V::Nil)
        }
        "sphere" => {
            let at = [n(a, 0, 0.0), n(a, 1, 0.0), n(a, 2, 0.0)];
            let p = match paint(a, 4) { Ok(p) => p, Err(e) => return Some(Err(e)) };
            let r = n(a, 3, 1.0);
            // A repeating picture goes round it by its circumference, and over it by half that.
            let (su, sv) = (times(std::f32::consts::TAU * r, p.repeat), times(std::f32::consts::PI * r, p.repeat));
            let tris: Vec<Tri> = sphere_tris(at, r).into_iter().map(|mut t| {
                for q in &mut t.uv {
                    q[0] *= su;
                    q[1] *= sv;
                }
                t
            }).collect();
            emit(&tris, p, Some(at));
            Ok(V::Nil)
        }
        "plane" => {
            let (x, y, z, hw, hd) = (n(a, 0, 0.0), n(a, 1, 0.0), n(a, 2, 0.0), n(a, 3, 10.0) / 2.0, n(a, 4, 10.0) / 2.0);
            let mut p = match paint(a, 5) { Ok(p) => p, Err(e) => return Some(Err(e)) };
            let image = p.image;
            // Shadows from lamps fall on it: its lamps are lit at the corners, as its shadows are.
            p.lamps_done = SCENE.with(|s| s.borrow().shadows);
            // The picture's top is the far side (towards -z).
            let mut tris = Vec::new();
            // A lamp's pool of light needs the plane in small pieces to show.
            // A lamp's pool of light, and soft shadows from other lights,
            // need the plane in small pieces to show.
            let (lamps, soft) = SCENE.with(|s| {
                let s = s.borrow();
                (!s.lamps.is_empty(), s.shadows && !s.lights.is_empty())
            });
            // Lamps are lit at each pixel, unless their shadows fall here.
            let g = if lamps && p.lamps_done { LAMP_GRID } else if soft { SOFT_GRID } else if image >= 0 { GRID } else { 1 };
            quad([x - hw, y, z + hd], [x + hw, y, z + hd], [x + hw, y, z - hd], [x - hw, y, z - hd], g, p.repeat, &mut tris);
            // Tilted or moved by game.rotate and the rest: a flat shape like
            // any other (it casts a shadow, and the ground's shadows skip it).
            if turned() {
                emit(&tris, p, None);
                return Some(Ok(V::Nil));
            }
            RECORD.with(|r| {
                if let Some(parts) = r.borrow_mut().as_mut() {
                    parts.push((tris.clone(), p, None));
                }
            });
            emit_lit(&tris, p, None, None);
            SCENE.with(|s| {
                let mut s = s.borrow_mut();
                if s.shadows && hw > 0.0 && hd > 0.0 {
                    s.planes.push(Plane { at: [x, y, z], half: [hw, hd], g, rk: [times(hw * 2.0, p.repeat), times(hd * 2.0, p.repeat)], paint: p });
                }
            });
            Ok(V::Nil)
        }
        "mesh" => {
            // game.mesh(points, triangles, colour): points are x, y, z after
            // each other; each three of triangles are the points of one,
            // counter-clockwise from the side it faces.
            let num = |v: &V| match v {
                V::Int(i) => *i as f32,
                V::Float(f) => *f as f32,
                _ => 0.0,
            };
            let list = |v: Option<&V>| match v {
                Some(V::List(l)) => l.borrow().iter().map(num).collect::<Vec<f32>>(),
                _ => Vec::new(),
            };
            let (pts, idx) = (list(a.first()), list(a.get(1)));
            let p = match paint(a, 2) { Ok(p) => p, Err(e) => return Some(Err(e)) };
            let corner = |i: f32| -> Option<V3> {
                let i = i as usize * 3;
                (i + 2 < pts.len()).then(|| [pts[i], pts[i + 1], pts[i + 2]])
            };
            let mut tris = Vec::new();
            for t in idx.chunks(3) {
                if let [a, b, c] = t {
                    if let (Some(a), Some(b), Some(c)) = (corner(*a), corner(*b), corner(*c)) {
                        // A picture is laid on it from above, a metre at a time.
                        let uv = |q: V3| [times(q[0], p.repeat), times(q[2], p.repeat)];
                        // Lit from the side it faces (its winding), as a box's faces are.
                        let n = norm(cross(sub(b, a), sub(c, a)));
                        tris.push(Tri { p: [a, b, c], uv: [uv(a), uv(b), uv(c)], n: Some([n, n, n]) });
                    }
                }
            }
            emit(&tris, p, None);
            Ok(V::Nil)
        }
        "pose" => {
            let name = a.first().map(show).unwrap_or_default();
            match a.get(1) {
                None | Some(V::Nil) => SCENE.with(|s| s.borrow_mut().poses.remove(&name)),
                Some(which) => {
                    let secs = n(a, 2, 0.0);
                    SCENE.with(|s| s.borrow_mut().poses.insert(name, (show(which), secs)))
                }
            };
            Ok(V::Nil)
        }
        "animations" => {
            let name = a.first().map(show).unwrap_or_default();
            let names = model_named(&name).and_then(|l| l.model).map(|m| m.animations.iter().map(|a| V::Str(a.name.as_str().into())).collect()).unwrap_or_default();
            Ok(list(names))
        }
        "model" => {
            let name = a.first().map(show).unwrap_or_default();
            let parts = match model_named(&name).map(|l| posed(&name, &l)) {
                Some(Ok(p)) => Some(p),
                Some(Err(e)) => return Some(Err(e)),
                None => None,
            };
            if let Some(parts) = parts {
                let (at, scale, spin) = ([n(a, 1, 0.0), n(a, 2, 0.0), n(a, 3, 0.0)], n(a, 4, 1.0), n(a, 5, 0.0));
                let (sn, cs) = spin.sin_cos();
                let place = |p: V3| -> V3 {
                    let (x, y, z) = (p[0] * scale, p[1] * scale, p[2] * scale);
                    [at[0] + x * cs + z * sn, at[1] + y, at[2] - x * sn + z * cs]
                };
                // A colour (or picture) in the call is the whole model's.
                let given = match a.get(6) {
                    None | Some(V::Nil) => None,
                    Some(_) => match paint(a, 6) { Ok(p) => Some(p), Err(e) => return Some(Err(e)) },
                };
                for part in &parts {
                    // Normals turn with the model (its scale is the same every way).
                    let turn = |v: V3| -> V3 { [v[0] * cs + v[2] * sn, v[1], -v[0] * sn + v[2] * cs] };
                    let moved: Vec<Tri> = part
                        .tris
                        .iter()
                        .map(|t| Tri { p: [place(t.p[0]), place(t.p[1]), place(t.p[2])], uv: t.uv, n: t.n.map(|n| [turn(n[0]), turn(n[1]), turn(n[2])]) })
                        .collect();
                    let p = match given {
                        Some(g) => g,
                        None => {
                            let id = match &part.picture {
                                Some(crate::gltf::Picture::File(f)) => match crate::game::load(f) { Ok(id) => id, Err(e) => return Some(Err(e)) },
                                Some(crate::gltf::Picture::Bytes { key, bytes }) => crate::game::load_bytes(key, bytes),
                                None => None,
                            };
                            Paint::plain(part.color, id.map_or(-1, |i| i as i32))
                        }
                    };
                    emit(&moved, p, None);
                }
            }
            Ok(V::Nil)
        }
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_camera_puts_what_it_looks_at_in_the_middle() {
        let m = camera_matrix([0.0, 2.0, 6.0], [0.0, 0.0, 0.0], 60.0, 1.5);
        let clip: Vec<f32> = m.iter().map(|r| r[0] * 0.0 + r[1] * 0.0 + r[2] * 0.0 + r[3]).collect();
        assert!((clip[0] / clip[3]).abs() < 1e-5 && (clip[1] / clip[3]).abs() < 1e-5);
        let depth = clip[2] / clip[3];
        assert!(depth > 0.0 && depth < 1.0, "{}", depth);
        // Further away is deeper.
        let far: Vec<f32> = m.iter().map(|r| r[2] * -10.0 + r[3]).collect();
        assert!(far[2] / far[3] > depth);
    }

    #[test]
    fn a_lamp_is_hidden_only_by_what_is_between() {
        // A small roof over (0, 0, 0) at height 1, and a lamp at height 2 or 0.5.
        let roof = Blocker::new(vec![[[-1.0, 1.0, -1.0], [1.0, 1.0, -1.0], [0.0, 1.0, 1.0]]]);
        let at = [0.0, 0.0, 0.0];
        assert!(blocked(at, sub([0.0, 2.0, 0.0], at), 1.0, std::slice::from_ref(&roof)));
        assert!(!blocked(at, sub([0.0, 0.5, 0.0], at), 1.0, std::slice::from_ref(&roof)));
        // A light from straight above is blocked; one from the side isn't.
        assert!(blocked(at, [0.0, 1.0, 0.0], f32::INFINITY, std::slice::from_ref(&roof)));
        assert!(!blocked(at, norm([1.0, 0.2, 0.0]), f32::INFINITY, std::slice::from_ref(&roof)));
    }

    #[test]
    fn the_suns_view_holds_its_casters() {
        // A unit cube's faces turned to a slanting sun: each corner lands in
        // the shadow map (x, y in -1..1, depth in 0..1), and the bias is a
        // couple of centimetres of that depth.
        let light = norm([0.4, 1.0, 0.3]);
        let cube = box_tris([0.0, 0.5, 0.0], [1.0; 3], 0.0, 1, 0.0);
        let casters: Vec<[V3; 3]> = cube.iter().map(|t| t.p).collect();
        let (m, bias) = sun_view(&casters, light, None).expect("a view");
        for p in casters.iter().flatten() {
            let q: Vec<f32> = m.iter().map(|r| r[0] * p[0] + r[1] * p[1] + r[2] * p[2] + r[3]).collect();
            assert!(q[0].abs() <= 1.0 && q[1].abs() <= 1.0 && (0.0..=1.0).contains(&q[2]), "{:?}", q);
        }
        let depth = (m[2][0] * m[2][0] + m[2][1] * m[2][1] + m[2][2] * m[2][2]).sqrt();
        assert!((bias / depth - SHADOW_BIAS).abs() < 1e-5, "{} {}", bias, depth);
        // game.shadowArea narrows it to a ball: far casters fall outside.
        let far: Vec<[V3; 3]> = box_tris([40.0, 0.5, 0.0], [1.0; 3], 0.0, 1, 0.0).iter().map(|t| t.p).chain(casters.iter().copied()).collect();
        let (wide, _) = sun_view(&far, light, None).unwrap();
        let (near, _) = sun_view(&far, light, Some(([0.0, 0.5, 0.0], 2.0))).unwrap();
        assert!(near[0][0].abs() > wide[0][0].abs() * 5.0, "the area's map is sharper");
        // Nothing to cast: no view.
        assert!(sun_view(&[], light, None).is_none());
    }

    #[test]
    fn obj_faces_become_triangles() {
        let t = parse_obj("v 0 0 0\nv 1 0 0\nv 1 1 0\nv 0 1 0\nvt 0 0\nvt 1 1\nf 1 2 3 4\nf 1/1/1 -3/2 -2\n");
        assert_eq!(t.len(), 3);
        assert_eq!(t[0].p[2], [1.0, 1.0, 0.0]);
        // vt 1 1 is the picture's top right.
        assert_eq!(t[2].uv, [[0.0, 1.0], [1.0, 0.0], [0.0, 0.0]]);
        assert_eq!(box_tris([0.0; 3], [1.0; 3], 0.0, 1, 0.0).len(), 12);
        assert_eq!(box_tris([0.0; 3], [1.0; 3], 0.0, 4, 0.0).len(), 192);
        assert!(is_image("Crate.PNG") && !is_image("#fff") && !is_image("red"));
    }
}
