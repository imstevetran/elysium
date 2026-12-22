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

struct Scene {
    eye: V3,
    look: V3,
    fov: f32,
    light: V3,
    ambient: f32,
    /// Models loaded so far, in parts (an OBJ file is one).
    models: HashMap<String, Option<Vec<crate::gltf::Part>>>,
}

thread_local! {
    static SCENE: RefCell<Scene> = RefCell::new(Scene {
        eye: [0.0, 2.0, 6.0],
        look: [0.0, 0.0, 0.0],
        fov: 60.0,
        light: norm([0.5, 1.0, 0.3]),
        ambient: 0.35,
        models: HashMap::new(),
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
fn norm(a: V3) -> V3 {
    let l = dot(a, a).sqrt();
    if l == 0.0 { [0.0, 1.0, 0.0] } else { [a[0] / l, a[1] / l, a[2] / l] }
}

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
    let (near, far) = (0.1f32, 1000.0f32);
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
fn emit(tris: &[Tri], c: [f32; 4], image: i32, closed: Option<V3>) {
    let (m, light, ambient, eye) = SCENE.with(|s| {
        let s = s.borrow();
        let size = STATE.with(|st| st.borrow().size);
        let aspect = if size.1 > 0.0 { (size.0 / size.1) as f32 } else { 1.0 };
        (camera_matrix(s.eye, s.look, s.fov, aspect), s.light, s.ambient, s.eye)
    });
    STATE.with(|st| {
        let mut st = st.borrow_mut();
        st.using3(image);
        let out = &mut st.verts3;
        for tri in tris {
            let t = &tri.p;
            let n = norm(cross(sub(t[1], t[0]), sub(t[2], t[0])));
            if let Some(mid) = closed {
                let centre = [(t[0][0] + t[1][0] + t[2][0]) / 3.0, (t[0][1] + t[1][1] + t[2][1]) / 3.0, (t[0][2] + t[1][2] + t[2][2]) / 3.0];
                let out = if dot(n, sub(centre, mid)) < 0.0 { [-n[0], -n[1], -n[2]] } else { n };
                if dot(out, sub(eye, centre)) <= 0.0 {
                    continue;
                }
            }
            // Flat faces are lit from either side, so a shape's winding
            // doesn't matter; a rounded one by its corners' directions.
            let flat = ambient + (1.0 - ambient) * dot(n, light).abs();
            let lit = |k: usize| match &tri.n {
                Some(ns) => ambient + (1.0 - ambient) * dot(ns[k], light).max(0.0),
                None => flat,
            };
            for (k, (p, uv)) in t.iter().zip(&tri.uv).enumerate() {
                let l = lit(k);
                let col = [c[0] * l, c[1] * l, c[2] * l, c[3]];
                for row in &m {
                    out.push(row[0] * p[0] + row[1] * p[1] + row[2] * p[2] + row[3]);
                }
                out.extend_from_slice(uv);
                out.extend_from_slice(&col);
            }
        }
        debug_assert!(out.len() % STRIDE3 == 0);
    });
}

/// A four-cornered face (a, b along the bottom, then c, d along the top),
/// cut into `g` by `g` pieces; the picture's top is along d to c.
fn quad(a: V3, b: V3, c: V3, d: V3, g: usize, out: &mut Vec<Tri>) {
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
            let (t00, t10, t11, t01) = ([u0, 1.0 - v0], [u1, 1.0 - v0], [u1, 1.0 - v1], [u0, 1.0 - v1]);
            out.push(Tri { p: [p00, p10, p11], uv: [t00, t10, t11], n: None });
            out.push(Tri { p: [p00, p11, p01], uv: [t00, t11, t01], n: None });
        }
    }
}

/// A box's triangles: w by h by d around (x, y, z), turned `spin` around
/// y, each face cut `g` by `g`.
fn box_tris(at: V3, size: V3, spin: f32, g: usize) -> Vec<Tri> {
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
        quad(c[f[0]], c[f[1]], c[f[2]], c[f[3]], g, &mut out);
    }
    out
}

fn sphere_tris(at: V3, r: f32) -> Vec<Tri> {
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

/// The colour and the image (-1: none) argument `i` asks for.
fn paint(a: &[V], i: usize) -> Result<([f32; 4], i32), Ctl> {
    Ok(match a.get(i) {
        None | Some(V::Nil) => ([0.8, 0.8, 0.8, 1.0], -1),
        Some(V::Str(name)) if is_image(name) => match crate::game::load(name)? {
            Some(id) => ([1.0, 1.0, 1.0, 1.0], id as i32),
            None => ([0.8, 0.8, 0.8, 1.0], -1),
        },
        Some(v) => (color(v), -1),
    })
}

/// A model from the assets, in parts; None when it can't be read (said once).
fn load_model(name: &str) -> Option<Vec<crate::gltf::Part>> {
    if crate::gltf::is_gltf(name) {
        let bytes = crate::game::asset_bytes(name)?;
        match crate::gltf::parse(name, &bytes, &|f| crate::game::asset_bytes(f)) {
            Ok(parts) => Some(parts),
            Err(e) => {
                write_err(&format!("can't read the model assets/{}: {}\n", name, e));
                None
            }
        }
    } else {
        let tris = parse_obj(&crate::game::asset_text(name)?);
        Some(vec![crate::gltf::Part { tris, color: [0.8, 0.8, 0.8, 1.0], picture: None }])
    }
}

pub fn call(name: &str, a: &[V]) -> Option<R> {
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
            });
            Ok(V::Nil)
        }
        "cube" => {
            let s = n(a, 3, 1.0);
            let at = [n(a, 0, 0.0), n(a, 1, 0.0), n(a, 2, 0.0)];
            let (c, image) = match paint(a, 4) { Ok(p) => p, Err(e) => return Some(Err(e)) };
            emit(&box_tris(at, [s, s, s], n(a, 5, 0.0), if image >= 0 { GRID } else { 1 }), c, image, Some(at));
            Ok(V::Nil)
        }
        "box" => {
            let at = [n(a, 0, 0.0), n(a, 1, 0.0), n(a, 2, 0.0)];
            let (c, image) = match paint(a, 6) { Ok(p) => p, Err(e) => return Some(Err(e)) };
            emit(&box_tris(at, [n(a, 3, 1.0), n(a, 4, 1.0), n(a, 5, 1.0)], n(a, 7, 0.0), if image >= 0 { GRID } else { 1 }), c, image, Some(at));
            Ok(V::Nil)
        }
        "sphere" => {
            let at = [n(a, 0, 0.0), n(a, 1, 0.0), n(a, 2, 0.0)];
            let (c, image) = match paint(a, 4) { Ok(p) => p, Err(e) => return Some(Err(e)) };
            emit(&sphere_tris(at, n(a, 3, 1.0)), c, image, Some(at));
            Ok(V::Nil)
        }
        "plane" => {
            let (x, y, z, hw, hd) = (n(a, 0, 0.0), n(a, 1, 0.0), n(a, 2, 0.0), n(a, 3, 10.0) / 2.0, n(a, 4, 10.0) / 2.0);
            let (c, image) = match paint(a, 5) { Ok(p) => p, Err(e) => return Some(Err(e)) };
            // The picture's top is the far side (towards -z).
            let mut tris = Vec::new();
            quad([x - hw, y, z + hd], [x + hw, y, z + hd], [x + hw, y, z - hd], [x - hw, y, z - hd], if image >= 0 { GRID } else { 1 }, &mut tris);
            emit(&tris, c, image, None);
            Ok(V::Nil)
        }
        "model" => {
            let name = a.first().map(show).unwrap_or_default();
            let parts = SCENE.with(|s| {
                let mut s = s.borrow_mut();
                s.models.entry(name.clone()).or_insert_with(|| load_model(&name)).clone()
            });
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
                    let (c, image) = match given {
                        Some(g) => g,
                        None => {
                            let id = match &part.picture {
                                Some(crate::gltf::Picture::File(f)) => match crate::game::load(f) { Ok(id) => id, Err(e) => return Some(Err(e)) },
                                Some(crate::gltf::Picture::Bytes { key, bytes }) => crate::game::load_bytes(key, bytes),
                                None => None,
                            };
                            (part.color, id.map_or(-1, |i| i as i32))
                        }
                    };
                    emit(&moved, c, image, None);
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
    fn obj_faces_become_triangles() {
        let t = parse_obj("v 0 0 0\nv 1 0 0\nv 1 1 0\nv 0 1 0\nvt 0 0\nvt 1 1\nf 1 2 3 4\nf 1/1/1 -3/2 -2\n");
        assert_eq!(t.len(), 3);
        assert_eq!(t[0].p[2], [1.0, 1.0, 0.0]);
        // vt 1 1 is the picture's top right.
        assert_eq!(t[2].uv, [[0.0, 1.0], [1.0, 0.0], [0.0, 0.0]]);
        assert_eq!(box_tris([0.0; 3], [1.0; 3], 0.0, 1).len(), 12);
        assert_eq!(box_tris([0.0; 3], [1.0; 3], 0.0, 4).len(), 192);
        assert!(is_image("Crate.PNG") && !is_image("#fff") && !is_image("red"));
    }
}
