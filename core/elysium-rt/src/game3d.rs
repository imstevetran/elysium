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
//!   scale?, spin?, color?)` for `assets/<name>` (Wavefront OBJ). `spin` turns a
//!   shape around its up axis, in radians.
//!
//! Each shape is lit and put through the camera here, on the CPU: the GPU
//! gets triangles in clip space (x, y, z, w) with a colour at each corner,
//! and draws them with a depth buffer. The other targets do the same sums.

use crate::game::{color, STATE};
use crate::value::*;
use std::cell::RefCell;
use std::collections::HashMap;

type V3 = [f32; 3];

struct Scene {
    eye: V3,
    look: V3,
    fov: f32,
    light: V3,
    ambient: f32,
    /// Models loaded so far: triangles as corners and a normal per face.
    models: HashMap<String, Option<Vec<[V3; 3]>>>,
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

/// Draw `tris` (world space): lit flat, a face at a time, through the
/// camera. A closed shape gives its middle: faces turned away from the eye
/// are left out (targets without a depth buffer would show them).
fn emit(tris: &[[V3; 3]], c: [f32; 4], closed: Option<V3>) {
    let (m, light, ambient, eye) = SCENE.with(|s| {
        let s = s.borrow();
        let size = STATE.with(|st| st.borrow().size);
        let aspect = if size.1 > 0.0 { (size.0 / size.1) as f32 } else { 1.0 };
        (camera_matrix(s.eye, s.look, s.fov, aspect), s.light, s.ambient, s.eye)
    });
    STATE.with(|st| {
        let mut st = st.borrow_mut();
        let out = &mut st.verts3;
        for t in tris {
            let n = norm(cross(sub(t[1], t[0]), sub(t[2], t[0])));
            if let Some(mid) = closed {
                let centre = [(t[0][0] + t[1][0] + t[2][0]) / 3.0, (t[0][1] + t[1][1] + t[2][1]) / 3.0, (t[0][2] + t[1][2] + t[2][2]) / 3.0];
                let out = if dot(n, sub(centre, mid)) < 0.0 { [-n[0], -n[1], -n[2]] } else { n };
                if dot(out, sub(eye, centre)) <= 0.0 {
                    continue;
                }
            }
            // Faces lit from either side, so a shape's winding doesn't matter.
            let lit = ambient + (1.0 - ambient) * dot(n, light).abs();
            let col = [c[0] * lit, c[1] * lit, c[2] * lit, c[3]];
            for p in t {
                for row in &m {
                    out.push(row[0] * p[0] + row[1] * p[1] + row[2] * p[2] + row[3]);
                }
                out.extend_from_slice(&col);
            }
        }
    });
}

/// A box's triangles: w by h by d around (x, y, z), turned `spin` around y.
fn box_tris(at: V3, size: V3, spin: f32) -> Vec<[V3; 3]> {
    let (hx, hy, hz) = (size[0] / 2.0, size[1] / 2.0, size[2] / 2.0);
    let (sn, cs) = spin.sin_cos();
    let p = |x: f32, y: f32, z: f32| -> V3 { [at[0] + x * cs + z * sn, at[1] + y, at[2] - x * sn + z * cs] };
    let c = [
        p(-hx, -hy, -hz), p(hx, -hy, -hz), p(hx, hy, -hz), p(-hx, hy, -hz),
        p(-hx, -hy, hz), p(hx, -hy, hz), p(hx, hy, hz), p(-hx, hy, hz),
    ];
    let faces = [[4, 5, 6, 7], [1, 0, 3, 2], [5, 1, 2, 6], [0, 4, 7, 3], [7, 6, 2, 3], [0, 1, 5, 4]];
    let mut out = Vec::with_capacity(12);
    for f in faces {
        out.push([c[f[0]], c[f[1]], c[f[2]]]);
        out.push([c[f[0]], c[f[2]], c[f[3]]]);
    }
    out
}

fn sphere_tris(at: V3, r: f32) -> Vec<[V3; 3]> {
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
            if i > 0 {
                out.push([a, b, d]);
            }
            if i < rings - 1 {
                out.push([b, c, d]);
            }
        }
    }
    out
}

/// A Wavefront OBJ file's faces, as triangles (fans for bigger faces).
pub fn parse_obj(text: &str) -> Vec<[V3; 3]> {
    let mut vs: Vec<V3> = Vec::new();
    let mut out = Vec::new();
    for line in text.lines() {
        let mut it = line.split_whitespace();
        match it.next() {
            Some("v") => {
                let n: Vec<f32> = it.take(3).map(|x| x.parse().unwrap_or(0.0)).collect();
                if n.len() == 3 {
                    vs.push([n[0], n[1], n[2]]);
                }
            }
            Some("f") => {
                let idx: Vec<usize> = it
                    .filter_map(|x| x.split('/').next()?.parse::<i64>().ok())
                    .filter_map(|i| if i < 0 { vs.len().checked_sub((-i) as usize) } else { (i as usize).checked_sub(1) })
                    .filter(|&i| i < vs.len())
                    .collect();
                for k in 1..idx.len().saturating_sub(1) {
                    out.push([vs[idx[0]], vs[idx[k]], vs[idx[k + 1]]]);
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

fn col(a: &[V], i: usize) -> [f32; 4] {
    match a.get(i) {
        None | Some(V::Nil) => [0.8, 0.8, 0.8, 1.0],
        Some(v) => color(v),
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
            emit(&box_tris(at, [s, s, s], n(a, 5, 0.0)), col(a, 4), Some(at));
            Ok(V::Nil)
        }
        "box" => {
            let at = [n(a, 0, 0.0), n(a, 1, 0.0), n(a, 2, 0.0)];
            emit(&box_tris(at, [n(a, 3, 1.0), n(a, 4, 1.0), n(a, 5, 1.0)], n(a, 7, 0.0)), col(a, 6), Some(at));
            Ok(V::Nil)
        }
        "sphere" => {
            let at = [n(a, 0, 0.0), n(a, 1, 0.0), n(a, 2, 0.0)];
            emit(&sphere_tris(at, n(a, 3, 1.0)), col(a, 4), Some(at));
            Ok(V::Nil)
        }
        "plane" => {
            let (x, y, z, hw, hd) = (n(a, 0, 0.0), n(a, 1, 0.0), n(a, 2, 0.0), n(a, 3, 10.0) / 2.0, n(a, 4, 10.0) / 2.0);
            let c = [[x - hw, y, z - hd], [x + hw, y, z - hd], [x + hw, y, z + hd], [x - hw, y, z + hd]];
            emit(&[[c[0], c[1], c[2]], [c[0], c[2], c[3]]], col(a, 5), None);
            Ok(V::Nil)
        }
        "model" => {
            let name = a.first().map(show).unwrap_or_default();
            let tris = SCENE.with(|s| {
                let mut s = s.borrow_mut();
                s.models.entry(name.clone()).or_insert_with(|| crate::game::asset_text(&name).map(|t| parse_obj(&t))).clone()
            });
            if let Some(tris) = tris {
                let (at, scale, spin) = ([n(a, 1, 0.0), n(a, 2, 0.0), n(a, 3, 0.0)], n(a, 4, 1.0), n(a, 5, 0.0));
                let (sn, cs) = spin.sin_cos();
                let place = |p: V3| -> V3 {
                    let (x, y, z) = (p[0] * scale, p[1] * scale, p[2] * scale);
                    [at[0] + x * cs + z * sn, at[1] + y, at[2] - x * sn + z * cs]
                };
                let moved: Vec<[V3; 3]> = tris.iter().map(|t| [place(t[0]), place(t[1]), place(t[2])]).collect();
                emit(&moved, col(a, 6), None);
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
        let t = parse_obj("v 0 0 0\nv 1 0 0\nv 1 1 0\nv 0 1 0\nf 1 2 3 4\nf 1/1/1 -3/2 -2\n");
        assert_eq!(t.len(), 3);
        assert_eq!(t[0][2], [1.0, 1.0, 0.0]);
        assert_eq!(box_tris([0.0; 3], [1.0; 3], 0.0).len(), 12);
    }
}
