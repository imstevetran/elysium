//! glTF 2.0 models for `game.model` (decision 35): a `.gltf` file (JSON,
//! with its buffers as `data:` addresses or files beside it) or a `.glb`
//! (the JSON and its buffer in one file), the formats Blender and most 3D
//! tools export.
//!
//! What's read: the default scene's nodes with their transforms (a matrix,
//! or translation, rotation and scale), each mesh's triangles (positions,
//! `NORMAL` for smooth lighting, `TEXCOORD_0`, indices), and each
//! primitive's material: its base colour and its base colour picture (a
//! file beside the model, or one inside it), and its skins and animations
//! (translation, rotation and scale; linear, step and cubic spline), which
//! `Model::pose` plays: each corner follows its joints by their weights.
//! Morph targets (blend shapes) too: each target moves the corners (and
//! turns their directions) by its weight, from the mesh's or node's
//! `weights` or an animation of them, before the joints move them.
//! Not read: cameras, lights, and the other material maps.

use crate::game3d::Tri;
use crate::modules::json_parse;
use crate::value::*;
use base64::Engine as _;

type V3 = [f32; 3];
type M4 = [[f32; 4]; 4];

/// Where a part's picture is: a file in the assets, or bytes in the model.
#[derive(Clone, Debug, PartialEq)]
pub enum Picture {
    File(String),
    Bytes { key: String, bytes: Vec<u8> },
}

/// One primitive of the model, placed in the model's space.
#[derive(Clone)]
pub struct Part {
    pub tris: Vec<Tri>,
    pub color: [f32; 4],
    pub picture: Option<Picture>,
}

fn get(v: &V, k: &str) -> V {
    match v {
        V::Rec(r) => r.borrow().iter().find(|(n, _)| n.as_ref() == k).map(|(_, x)| x.clone()).unwrap_or(V::Nil),
        _ => V::Nil,
    }
}

fn items(v: &V) -> Vec<V> {
    match v {
        V::List(l) => l.borrow().clone(),
        _ => Vec::new(),
    }
}

fn num(v: &V) -> Option<f64> {
    match v {
        V::Int(i) => Some(*i as f64),
        V::Float(f) => Some(*f),
        _ => None,
    }
}

fn int(v: &V) -> Option<usize> {
    num(v).filter(|n| *n >= 0.0).map(|n| n as usize)
}

fn text(v: &V) -> Option<String> {
    match v {
        V::Str(s) => Some(s.to_string()),
        _ => None,
    }
}

fn nums(v: &V) -> Vec<f32> {
    items(v).iter().filter_map(num).map(|n| n as f32).collect()
}

fn mul(a: &M4, b: &M4) -> M4 {
    let mut m = [[0.0; 4]; 4];
    for (r, row) in m.iter_mut().enumerate() {
        for (c, cell) in row.iter_mut().enumerate() {
            *cell = (0..4).map(|k| a[r][k] * b[k][c]).sum();
        }
    }
    m
}

const IDENTITY: M4 = [[1.0, 0.0, 0.0, 0.0], [0.0, 1.0, 0.0, 0.0], [0.0, 0.0, 1.0, 0.0], [0.0, 0.0, 0.0, 1.0]];

fn apply(m: &M4, p: V3) -> V3 {
    let f = |r: usize| m[r][0] * p[0] + m[r][1] * p[1] + m[r][2] * p[2] + m[r][3];
    [f(0), f(1), f(2)]
}

/// The JSON and the GLB's own buffer, from a `.glb` file.
fn split_glb(bytes: &[u8]) -> Result<(String, Option<Vec<u8>>), String> {
    let u32_at = |i: usize| -> Option<u32> { Some(u32::from_le_bytes(bytes.get(i..i + 4)?.try_into().ok()?)) };
    if bytes.len() < 20 || &bytes[0..4] != b"glTF" {
        return Err("it isn't a GLB file".into());
    }
    let mut at = 12;
    let (mut json, mut bin) = (None, None);
    while at + 8 <= bytes.len() {
        let len = u32_at(at).ok_or("a broken chunk")? as usize;
        let kind = u32_at(at + 4).ok_or("a broken chunk")?;
        let body = bytes.get(at + 8..at + 8 + len).ok_or("a chunk longer than the file")?;
        match kind {
            0x4E4F534A => json = Some(String::from_utf8_lossy(body).into_owned()),
            0x004E4942 => bin = Some(body.to_vec()),
            _ => {}
        }
        at += 8 + len;
    }
    Ok((json.ok_or("no JSON chunk")?, bin))
}

/// A data address's bytes (`data:...;base64,...`).
fn data_uri(uri: &str) -> Option<Vec<u8>> {
    let (_, b64) = uri.strip_prefix("data:")?.split_once(";base64,")?;
    base64::engine::general_purpose::STANDARD.decode(b64.trim()).ok()
}

/// A node: its own transform (a matrix, or translation, rotation and
/// scale, which animations change), its children, mesh and skin.
#[derive(Clone)]
struct Node {
    matrix: Option<M4>,
    t: V3,
    r: [f32; 4],
    s: V3,
    children: Vec<usize>,
    mesh: Option<usize>,
    skin: Option<usize>,
    /// Its morph targets' weights, over the mesh's own.
    weights: Option<Vec<f32>>,
}

/// One primitive as read: its corners (and their joints and weights, for a
/// skinned mesh), its triangles' corner numbers, and its material.
#[derive(Clone)]
struct Prim {
    pos: Vec<f32>,
    normals: Option<Vec<f32>>,
    uv: Option<Vec<f32>>,
    joints: Option<Vec<f32>>,
    weights: Option<Vec<f32>>,
    order: Vec<usize>,
    color: [f32; 4],
    picture: Option<Picture>,
    /// Morph targets: how far each corner moves (and its direction turns) at weight 1.
    targets: Vec<(Vec<f32>, Option<Vec<f32>>)>,
}

#[derive(Clone)]
struct Skin {
    joints: Vec<usize>,
    inverse: Vec<M4>,
}

#[derive(Clone, Copy, PartialEq)]
enum Path {
    Translation,
    Rotation,
    Scale,
    /// Morph target weights.
    Weights,
}

#[derive(Clone, Copy, PartialEq)]
enum Interp {
    Linear,
    Step,
    Cubic,
}

#[derive(Clone)]
struct Channel {
    node: usize,
    path: Path,
    times: Vec<f32>,
    values: Vec<f32>,
    interp: Interp,
}

/// An animation: its name (or its number, when it has none) and how long
/// it lasts, in seconds.
#[derive(Clone)]
pub struct Animation {
    pub name: String,
    channels: Vec<Channel>,
    pub length: f32,
}

/// A glTF model as read: posed at rest, or at a moment of an animation.
#[derive(Clone)]
pub struct Model {
    nodes: Vec<Node>,
    roots: Vec<usize>,
    meshes: Vec<Vec<Prim>>,
    /// Each mesh's morph target weights (its `weights`, or none).
    mesh_weights: Vec<Vec<f32>>,
    skins: Vec<Skin>,
    pub animations: Vec<Animation>,
}

fn quat_matrix(t: V3, r: [f32; 4], s: V3) -> M4 {
    let (x, y, z, w) = (r[0], r[1], r[2], r[3]);
    let rot = [
        [1.0 - 2.0 * (y * y + z * z), 2.0 * (x * y - z * w), 2.0 * (x * z + y * w)],
        [2.0 * (x * y + z * w), 1.0 - 2.0 * (x * x + z * z), 2.0 * (y * z - x * w)],
        [2.0 * (x * z - y * w), 2.0 * (y * z + x * w), 1.0 - 2.0 * (x * x + y * y)],
    ];
    let mut out = IDENTITY;
    for row in 0..3 {
        for c in 0..3 {
            out[row][c] = rot[row][c] * s[c];
        }
        out[row][3] = t[row];
    }
    out
}

/// A matrix from glTF's 16 numbers, which go column by column.
fn columns(m: &[f32]) -> M4 {
    let mut out = [[0.0; 4]; 4];
    for (c, col) in m.chunks(4).enumerate().take(4) {
        for r in 0..4 {
            out[r][c] = col[r];
        }
    }
    out
}

/// The animated value of `ch` at `t` seconds: `w` numbers (3, 4 for a
/// rotation, one a morph target for weights).
fn sample(ch: &Channel, t: f32, w: usize) -> Option<Vec<f32>> {
    let turn = ch.path == Path::Rotation;
    let n = ch.times.len();
    let per = if ch.interp == Interp::Cubic { 3 * w } else { w };
    if n == 0 || ch.values.len() < n * per {
        return None;
    }
    // A cubic spline keeps (in-tangent, value, out-tangent) for each key.
    let value = |k: usize| -> &[f32] {
        let at = k * per + if ch.interp == Interp::Cubic { w } else { 0 };
        &ch.values[at..at + w]
    };
    if t <= ch.times[0] {
        return Some(value(0).to_vec());
    }
    if t >= ch.times[n - 1] {
        return Some(value(n - 1).to_vec());
    }
    let k = ch.times.partition_point(|&x| x <= t).saturating_sub(1).min(n - 2);
    let (t0, t1) = (ch.times[k], ch.times[k + 1]);
    let dt = (t1 - t0).max(1e-6);
    let u = ((t - t0) / dt).clamp(0.0, 1.0);
    let (a, b) = (value(k), value(k + 1));
    let mut out: Vec<f32> = match ch.interp {
        Interp::Step => a.to_vec(),
        Interp::Linear if turn => {
            // Rotations: the shorter way round, at an even speed.
            let mut d: f32 = (0..4).map(|i| a[i] * b[i]).sum();
            let b: Vec<f32> = if d < 0.0 {
                d = -d;
                b.iter().map(|x| -x).collect()
            } else {
                b.to_vec()
            };
            if d > 0.9995 {
                (0..4).map(|i| a[i] + (b[i] - a[i]) * u).collect()
            } else {
                let th = d.acos();
                let (sa, sb) = (((1.0 - u) * th).sin() / th.sin(), (u * th).sin() / th.sin());
                (0..4).map(|i| a[i] * sa + b[i] * sb).collect()
            }
        }
        Interp::Linear => (0..w).map(|i| a[i] + (b[i] - a[i]) * u).collect(),
        Interp::Cubic => {
            let out_t = &ch.values[k * per + 2 * w..k * per + 3 * w];
            let in_t = &ch.values[(k + 1) * per..(k + 1) * per + w];
            let (u2, u3) = (u * u, u * u * u);
            (0..w)
                .map(|i| (2.0 * u3 - 3.0 * u2 + 1.0) * a[i] + (u3 - 2.0 * u2 + u) * dt * out_t[i] + (-2.0 * u3 + 3.0 * u2) * b[i] + (u3 - u2) * dt * in_t[i])
                .collect()
        }
    };
    if turn {
        let l = out.iter().map(|x| x * x).sum::<f32>().sqrt();
        if l > 0.0 {
            out.iter_mut().for_each(|x| *x /= l);
        }
    }
    Some(out)
}

/// The model `name` from its bytes, at rest (as `load`, then `pose`).
pub fn parse(name: &str, bytes: &[u8], beside: &dyn Fn(&str) -> Option<Vec<u8>>) -> Result<Vec<Part>, String> {
    Ok(load(name, bytes, beside)?.pose(None))
}

/// The model `name` from its bytes; `beside` reads a file next to it (by its
/// name in the assets).
pub fn load(name: &str, bytes: &[u8], beside: &dyn Fn(&str) -> Option<Vec<u8>>) -> Result<Model, String> {
    let (json, glb_bin) = if bytes.starts_with(b"glTF") { split_glb(bytes)? } else { (String::from_utf8_lossy(bytes).into_owned(), None) };
    let doc = json_parse(&json);
    if !matches!(doc, V::Rec(_)) {
        return Err("its JSON can't be read".into());
    }
    let dir = match name.rfind('/') {
        Some(i) => &name[..=i],
        None => "",
    };
    let decode_uri = |u: &str| -> String { u.replace("%20", " ") };
    let mut buffers: Vec<Vec<u8>> = Vec::new();
    for (i, b) in items(&get(&doc, "buffers")).iter().enumerate() {
        let data = match text(&get(b, "uri")) {
            Some(u) if u.starts_with("data:") => data_uri(&u).ok_or(format!("buffer {} has a broken data address", i))?,
            Some(u) => beside(&format!("{}{}", dir, decode_uri(&u))).ok_or(format!("its buffer {} isn't in the assets", u))?,
            None if i == 0 => glb_bin.clone().ok_or("buffer 0 has no data")?,
            None => return Err(format!("buffer {} has no data", i)),
        };
        buffers.push(data);
    }
    let views = items(&get(&doc, "bufferViews"));
    let accessors = items(&get(&doc, "accessors"));
    let view_bytes = |vi: usize| -> Option<(&[u8], usize)> {
        let v = views.get(vi)?;
        let buf = buffers.get(int(&get(v, "buffer"))?)?;
        let off = int(&get(v, "byteOffset")).unwrap_or(0);
        let len = int(&get(v, "byteLength"))?;
        Some((buf.get(off..off + len)?, int(&get(v, "byteStride")).unwrap_or(0)))
    };
    // An accessor's numbers, `width` to an element (VEC3: 3).
    let read = |ai: usize| -> Option<(Vec<f32>, usize)> {
        let a = accessors.get(ai)?;
        let count = int(&get(a, "count"))?;
        let width = match text(&get(a, "type"))?.as_str() {
            "SCALAR" => 1,
            "VEC2" => 2,
            "VEC3" => 3,
            "VEC4" => 4,
            "MAT4" => 16,
            _ => return None,
        };
        let kind = int(&get(a, "componentType"))?;
        let size = match kind {
            5120 | 5121 => 1,
            5122 | 5123 => 2,
            5125 | 5126 => 4,
            _ => return None,
        };
        let normalized = matches!(get(a, "normalized"), V::Bool(true));
        let (bytes, stride) = view_bytes(int(&get(a, "bufferView"))?)?;
        let off = int(&get(a, "byteOffset")).unwrap_or(0);
        let stride = if stride == 0 { size * width } else { stride };
        let mut out = Vec::with_capacity(count * width);
        for e in 0..count {
            for k in 0..width {
                let i = off + e * stride + k * size;
                let b = bytes.get(i..i + size)?;
                let x = match kind {
                    5126 => f32::from_le_bytes(b.try_into().ok()?),
                    5125 => u32::from_le_bytes(b.try_into().ok()?) as f32,
                    5123 => {
                        let n = u16::from_le_bytes(b.try_into().ok()?) as f32;
                        if normalized { n / 65535.0 } else { n }
                    }
                    5122 => {
                        let n = i16::from_le_bytes(b.try_into().ok()?) as f32;
                        if normalized { (n / 32767.0).max(-1.0) } else { n }
                    }
                    5121 => {
                        if normalized { b[0] as f32 / 255.0 } else { b[0] as f32 }
                    }
                    _ => {
                        let n = b[0] as i8 as f32;
                        if normalized { (n / 127.0).max(-1.0) } else { n }
                    }
                };
                out.push(x);
            }
        }
        Some((out, width))
    };
    let images = items(&get(&doc, "images"));
    let textures = items(&get(&doc, "textures"));
    let materials = items(&get(&doc, "materials"));
    let picture = |ti: usize| -> Option<Picture> {
        let ii = int(&get(textures.get(ti)?, "source"))?;
        let img = images.get(ii)?;
        if let Some(u) = text(&get(img, "uri")) {
            if u.starts_with("data:") {
                return Some(Picture::Bytes { key: format!("{}#image{}", name, ii), bytes: data_uri(&u)? });
            }
            return Some(Picture::File(format!("{}{}", dir, decode_uri(&u))));
        }
        let (bytes, _) = view_bytes(int(&get(img, "bufferView"))?)?;
        Some(Picture::Bytes { key: format!("{}#image{}", name, ii), bytes: bytes.to_vec() })
    };
    let nodes_v = items(&get(&doc, "nodes"));
    let nodes: Vec<Node> = nodes_v
        .iter()
        .map(|node| {
            let m = nums(&get(node, "matrix"));
            let t = nums(&get(node, "translation"));
            let r = nums(&get(node, "rotation"));
            let s = nums(&get(node, "scale"));
            Node {
                matrix: (m.len() == 16).then(|| columns(&m)),
                t: if t.len() == 3 { [t[0], t[1], t[2]] } else { [0.0; 3] },
                r: if r.len() == 4 { [r[0], r[1], r[2], r[3]] } else { [0.0, 0.0, 0.0, 1.0] },
                s: if s.len() == 3 { [s[0], s[1], s[2]] } else { [1.0; 3] },
                children: items(&get(node, "children")).iter().filter_map(int).collect(),
                mesh: int(&get(node, "mesh")),
                skin: int(&get(node, "skin")),
                weights: Some(nums(&get(node, "weights"))).filter(|w| !w.is_empty()),
            }
        })
        .collect();
    let scenes = items(&get(&doc, "scenes"));
    let roots: Vec<usize> = match scenes.get(int(&get(&doc, "scene")).unwrap_or(0)) {
        Some(s) => items(&get(s, "nodes")).iter().filter_map(int).collect(),
        // No scene: every node that isn't another's child.
        None => (0..nodes.len()).filter(|n| !nodes.iter().any(|m| m.children.contains(n))).collect(),
    };
    let mut meshes = Vec::new();
    let mut mesh_weights = Vec::new();
    for mesh in items(&get(&doc, "meshes")) {
        mesh_weights.push(nums(&get(&mesh, "weights")));
        let mut prims = Vec::new();
        for prim in items(&get(&mesh, "primitives")) {
            if int(&get(&prim, "mode")).unwrap_or(4) != 4 {
                continue;
            }
            let attrs = get(&prim, "attributes");
            let Some((pos, 3)) = int(&get(&attrs, "POSITION")).and_then(read) else { continue };
            let corners = pos.len() / 3;
            let uv = int(&get(&attrs, "TEXCOORD_0")).and_then(read).filter(|(_, w)| *w == 2).map(|(u, _)| u);
            let normals = int(&get(&attrs, "NORMAL")).and_then(read).filter(|(n, w)| *w == 3 && n.len() == pos.len()).map(|(n, _)| n);
            let joints = int(&get(&attrs, "JOINTS_0")).and_then(read).filter(|(j, w)| *w == 4 && j.len() == corners * 4).map(|(j, _)| j);
            let weights = int(&get(&attrs, "WEIGHTS_0")).and_then(read).filter(|(j, w)| *w == 4 && j.len() == corners * 4).map(|(j, _)| j);
            let order: Vec<usize> = match int(&get(&prim, "indices")).and_then(read) {
                Some((ix, 1)) => ix.iter().map(|&i| i as usize).collect(),
                _ => (0..corners).collect(),
            };
            let mat = int(&get(&prim, "material")).and_then(|i| materials.get(i).cloned()).unwrap_or(V::Nil);
            let pbr = get(&mat, "pbrMetallicRoughness");
            let f = nums(&get(&pbr, "baseColorFactor"));
            let color = if f.len() == 4 { [f[0], f[1], f[2], f[3]] } else { [1.0, 1.0, 1.0, 1.0] };
            let picture = int(&get(&get(&pbr, "baseColorTexture"), "index")).and_then(picture);
            let targets = items(&get(&prim, "targets"))
                .iter()
                .map(|t| {
                    let moves = int(&get(t, "POSITION")).and_then(read).filter(|(d, w)| *w == 3 && d.len() == pos.len()).map(|(d, _)| d).unwrap_or_else(|| vec![0.0; pos.len()]);
                    let turns = int(&get(t, "NORMAL")).and_then(read).filter(|(d, w)| *w == 3 && d.len() == pos.len()).map(|(d, _)| d);
                    (moves, turns)
                })
                .collect();
            prims.push(Prim { pos, normals, uv, joints, weights, order, color, picture, targets });
        }
        meshes.push(prims);
    }
    let skins = items(&get(&doc, "skins"))
        .iter()
        .map(|s| {
            let joints: Vec<usize> = items(&get(s, "joints")).iter().filter_map(int).collect();
            let inverse = match int(&get(s, "inverseBindMatrices")).and_then(read) {
                Some((m, 16)) => m.chunks_exact(16).map(columns).collect(),
                _ => vec![IDENTITY; joints.len()],
            };
            Skin { joints, inverse }
        })
        .collect();
    let mut animations = Vec::new();
    for (i, a) in items(&get(&doc, "animations")).iter().enumerate() {
        let samplers = items(&get(a, "samplers"));
        let mut channels = Vec::new();
        let mut length = 0.0f32;
        for c in items(&get(a, "channels")) {
            let target = get(&c, "target");
            let Some(node) = int(&get(&target, "node")) else { continue };
            let path = match text(&get(&target, "path")).as_deref() {
                Some("translation") => Path::Translation,
                Some("rotation") => Path::Rotation,
                Some("scale") => Path::Scale,
                Some("weights") => Path::Weights,
                _ => continue,
            };
            let Some(sm) = int(&get(&c, "sampler")).and_then(|k| samplers.get(k)) else { continue };
            let Some((times, 1)) = int(&get(sm, "input")).and_then(read) else { continue };
            let Some((values, _)) = int(&get(sm, "output")).and_then(read) else { continue };
            let interp = match text(&get(sm, "interpolation")).as_deref() {
                Some("STEP") => Interp::Step,
                Some("CUBICSPLINE") => Interp::Cubic,
                _ => Interp::Linear,
            };
            length = length.max(times.last().copied().unwrap_or(0.0));
            channels.push(Channel { node, path, times, values, interp });
        }
        let name = text(&get(a, "name")).filter(|n| !n.is_empty()).unwrap_or_else(|| i.to_string());
        animations.push(Animation { name, channels, length });
    }
    Ok(Model { nodes, roots, meshes, mesh_weights, skins, animations })
}

impl Model {
    /// Its parts, placed in the model's space: at rest, or at `seconds` into
    /// animation `which` (round and round).
    pub fn pose(&self, at: Option<(usize, f32)>) -> Vec<Part> {
        let mut trs: Vec<(Option<M4>, V3, [f32; 4], V3)> = self.nodes.iter().map(|n| (n.matrix, n.t, n.r, n.s)).collect();
        // Each node's morph target weights: animated, its own, or its mesh's.
        let mut morph: Vec<Vec<f32>> = self
            .nodes
            .iter()
            .map(|n| n.weights.clone().or_else(|| n.mesh.and_then(|m| self.mesh_weights.get(m).cloned())).unwrap_or_default())
            .collect();
        if let Some(anim) = at.and_then(|(k, _)| self.animations.get(k)) {
            let secs = at.map_or(0.0, |a| a.1);
            let t = if anim.length > 0.0 { secs.rem_euclid(anim.length) } else { 0.0 };
            for ch in &anim.channels {
                if ch.path == Path::Weights {
                    // One weight per target of the node's mesh.
                    let w = self.nodes.get(ch.node).and_then(|n| n.mesh).and_then(|m| self.meshes.get(m)).map_or(0, |ps| ps.iter().map(|p| p.targets.len()).max().unwrap_or(0));
                    if let (true, Some(v)) = (w > 0, sample(ch, t, w)) {
                        morph[ch.node] = v;
                    }
                    continue;
                }
                let Some(n) = trs.get_mut(ch.node) else { continue };
                // An animated node is moved by its parts, not a matrix.
                n.0 = None;
                match ch.path {
                    Path::Translation => {
                        if let Some(v) = sample(ch, t, 3) {
                            n.1 = [v[0], v[1], v[2]];
                        }
                    }
                    Path::Rotation => {
                        if let Some(v) = sample(ch, t, 4) {
                            n.2 = [v[0], v[1], v[2], v[3]];
                        }
                    }
                    Path::Scale => {
                        if let Some(v) = sample(ch, t, 3) {
                            n.3 = [v[0], v[1], v[2]];
                        }
                    }
                    Path::Weights => {}
                }
            }
        }
        // Each node's place in the model, from the roots down.
        let mut world: Vec<Option<M4>> = vec![None; self.nodes.len()];
        let mut walk: Vec<(usize, M4)> = self.roots.iter().map(|&r| (r, IDENTITY)).collect();
        let mut seen = 0;
        let mut order = Vec::new();
        while let Some((ni, parent)) = walk.pop() {
            seen += 1;
            if seen > 100_000 || ni >= self.nodes.len() {
                break;
            }
            let (m, t, r, s) = trs[ni];
            let here = mul(&parent, &m.unwrap_or_else(|| quat_matrix(t, r, s)));
            world[ni] = Some(here);
            order.push(ni);
            for &c in &self.nodes[ni].children {
                walk.push((c, here));
            }
        }
        let mut parts = Vec::new();
        for ni in order {
            let node = &self.nodes[ni];
            let Some(prims) = node.mesh.and_then(|m| self.meshes.get(m)) else { continue };
            let place = world[ni].unwrap_or(IDENTITY);
            // A skinned mesh follows its joints (its own node's place doesn't count).
            let joints: Option<Vec<M4>> = node.skin.and_then(|k| self.skins.get(k)).map(|sk| {
                sk.joints.iter().zip(sk.inverse.iter().chain(std::iter::repeat(&IDENTITY))).map(|(&j, inv)| mul(&world.get(j).copied().flatten().unwrap_or(IDENTITY), inv)).collect()
            });
            for prim in prims {
                // The corners (and directions) moved by the morph targets.
                let owned;
                let prim = if prim.targets.is_empty() {
                    prim
                } else {
                    let (pos, normals) = morphed(prim, &morph[ni]);
                    owned = Prim { pos, normals, ..prim.clone() };
                    &owned
                };
                let corners = prim.pos.len() / 3;
                // Each corner's matrix: the node's, or its joints' by their weights.
                let mats: Vec<M4> = match (&joints, &prim.joints, &prim.weights) {
                    (Some(js), Some(jn), Some(wt)) => (0..corners)
                        .map(|i| {
                            let mut m = [[0.0; 4]; 4];
                            let mut total = 0.0;
                            for k in 0..4 {
                                let w = wt[i * 4 + k];
                                let Some(jm) = js.get(jn[i * 4 + k] as usize) else { continue };
                                if w == 0.0 {
                                    continue;
                                }
                                total += w;
                                for r in 0..4 {
                                    for c in 0..4 {
                                        m[r][c] += jm[r][c] * w;
                                    }
                                }
                            }
                            if total == 0.0 { place } else { m }
                        })
                        .collect(),
                    _ => vec![place; corners],
                };
                let mut tris = Vec::with_capacity(prim.order.len() / 3);
                for t in prim.order.chunks_exact(3) {
                    if t.iter().any(|&i| i >= corners) {
                        continue;
                    }
                    let p = |i: usize| apply(&mats[i], [prim.pos[i * 3], prim.pos[i * 3 + 1], prim.pos[i * 3 + 2]]);
                    let q = |i: usize| match &prim.uv {
                        Some(u) if u.len() >= i * 2 + 2 => [u[i * 2], u[i * 2 + 1]],
                        _ => [0.0, 0.0],
                    };
                    // A direction turns with its corner, but doesn't move.
                    let d = |i: usize, ns: &Vec<f32>| -> V3 {
                        let (m, v) = (&mats[i], [ns[i * 3], ns[i * 3 + 1], ns[i * 3 + 2]]);
                        let r = [0, 1, 2].map(|k| m[k][0] * v[0] + m[k][1] * v[1] + m[k][2] * v[2]);
                        let l = (r[0] * r[0] + r[1] * r[1] + r[2] * r[2]).sqrt();
                        if l == 0.0 { [0.0, 1.0, 0.0] } else { [r[0] / l, r[1] / l, r[2] / l] }
                    };
                    let n = prim.normals.as_ref().map(|ns| [d(t[0], ns), d(t[1], ns), d(t[2], ns)]);
                    tris.push(Tri { p: [p(t[0]), p(t[1]), p(t[2])], uv: [q(t[0]), q(t[1]), q(t[2])], n });
                }
                parts.push(Part { tris, color: prim.color, picture: prim.picture.clone() });
            }
        }
        parts
    }

    /// The number of the animation `which` names (its name, or its number).
    pub fn animation(&self, which: &str) -> Option<usize> {
        self.animations.iter().position(|a| a.name == which).or_else(|| which.parse::<usize>().ok().filter(|&i| i < self.animations.len()))
    }
}

/// A primitive's corners and directions with its morph targets added by
/// their weights (as they are, with no weights).
fn morphed(prim: &Prim, weights: &[f32]) -> (Vec<f32>, Option<Vec<f32>>) {
    let mut pos = prim.pos.clone();
    let mut normals = prim.normals.clone();
    for ((moves, turns), &w) in prim.targets.iter().zip(weights) {
        if w == 0.0 {
            continue;
        }
        for (p, d) in pos.iter_mut().zip(moves) {
            *p += w * d;
        }
        if let (Some(ns), Some(ts)) = (normals.as_mut(), turns) {
            for (n, d) in ns.iter_mut().zip(ts) {
                *n += w * d;
            }
        }
    }
    (pos, normals)
}

/// Whether `name` is a glTF model.
pub fn is_gltf(name: &str) -> bool {
    let l = name.to_ascii_lowercase();
    l.ends_with(".gltf") || l.ends_with(".glb")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A triangle and a square (two parts), the square moved up by its node.
    fn sample() -> String {
        let mut bin: Vec<u8> = Vec::new();
        for f in [0.0f32, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0] {
            bin.extend_from_slice(&f.to_le_bytes());
        }
        for f in [0.0f32, 0.0, 1.0, 0.0, 0.0, 1.0] {
            bin.extend_from_slice(&f.to_le_bytes());
        }
        for i in [0u16, 1, 2] {
            bin.extend_from_slice(&i.to_le_bytes());
        }
        let b64 = base64::engine::general_purpose::STANDARD.encode(&bin);
        format!(
            r#"{{"asset":{{"version":"2.0"}},"scene":0,"scenes":[{{"nodes":[0]}}],
            "nodes":[{{"mesh":0,"children":[1]}},{{"mesh":0,"translation":[0,5,0],"scale":[2,2,2]}}],
            "meshes":[{{"primitives":[{{"attributes":{{"POSITION":0,"TEXCOORD_0":1}},"indices":2,"material":0}}]}}],
            "materials":[{{"pbrMetallicRoughness":{{"baseColorFactor":[1,0,0,1],"baseColorTexture":{{"index":0}}}}}}],
            "textures":[{{"source":0}}],"images":[{{"uri":"wood.png"}}],
            "buffers":[{{"byteLength":{},"uri":"data:application/octet-stream;base64,{}"}}],
            "bufferViews":[{{"buffer":0,"byteOffset":0,"byteLength":36}},{{"buffer":0,"byteOffset":36,"byteLength":24}},{{"buffer":0,"byteOffset":60,"byteLength":6}}],
            "accessors":[{{"bufferView":0,"componentType":5126,"count":3,"type":"VEC3"}},{{"bufferView":1,"componentType":5126,"count":3,"type":"VEC2"}},{{"bufferView":2,"componentType":5123,"count":3,"type":"SCALAR"}}]}}"#,
            bin.len(),
            b64
        )
    }

    #[test]
    fn reads_meshes_nodes_and_materials() {
        let parts = parse("things/tri.gltf", sample().as_bytes(), &|_| None).unwrap();
        assert_eq!(parts.len(), 2);
        assert_eq!(parts[0].color, [1.0, 0.0, 0.0, 1.0]);
        assert_eq!(parts[0].picture, Some(Picture::File("things/wood.png".into())));
        // One part is the triangle as it is, the other moved up 5 and doubled.
        let mut tops: Vec<f32> = parts.iter().map(|p| p.tris[0].p[2][1]).collect();
        tops.sort_by(|a, b| a.partial_cmp(b).unwrap());
        assert_eq!(tops, vec![1.0, 7.0]);
        assert_eq!(parts[0].tris[0].uv, [[0.0, 0.0], [1.0, 0.0], [0.0, 1.0]]);
    }

    /// The middle of the arm's top (its last four corners, the cap).
    fn tip(parts: &[Part]) -> V3 {
        let top: Vec<V3> = parts[0].tris.iter().rev().take(2).flat_map(|t| t.p).collect();
        let n = top.len() as f32;
        [0, 1, 2].map(|k| top.iter().map(|p| p[k]).sum::<f32>() / n)
    }

    #[test]
    fn a_skinned_arm_follows_its_joints() {
        let bytes = std::fs::read(concat!(env!("CARGO_MANIFEST_DIR"), "/../examples/game3d/assets/arm.glb")).unwrap();
        let model = load("arm.glb", &bytes, &|_| None).unwrap();
        let names: Vec<&str> = model.animations.iter().map(|a| a.name.as_str()).collect();
        assert_eq!(names, ["Wave", "Nod"]);
        assert_eq!(model.animation("Nod"), Some(1));
        assert_eq!(model.animation("1"), Some(1));
        assert_eq!(model.animation("Run"), None);
        assert_eq!(model.animations[0].length, 2.0);
        // At rest it stands straight, 3 tall.
        let rest = tip(&model.pose(None));
        assert!(rest[0].abs() < 1e-4 && (rest[1] - 3.0).abs() < 1e-4, "{:?}", rest);
        // Half a second into Wave the elbow and the wrist have each turned
        // 0.6 radians (round z): the tip swings left.
        let at = tip(&model.pose(Some((0, 0.5))));
        let want = [-(0.6f32.sin() + 1.2f32.sin()), 1.0 + 0.6f32.cos() + 1.2f32.cos()];
        assert!((at[0] - want[0]).abs() < 1e-3 && (at[1] - want[1]).abs() < 1e-3, "{:?} {:?}", at, want);
        // It goes round: 2.5 s is 0.5 s.
        let again = tip(&model.pose(Some((0, 2.5))));
        assert!((again[0] - at[0]).abs() < 1e-4);
        // Nod steps: still at 0.4 s, tipped forward (round x) from 0.5 s.
        let still = tip(&model.pose(Some((1, 0.4))));
        assert!(still[2].abs() < 1e-4, "{:?}", still);
        let tipped = tip(&model.pose(Some((1, 0.6))));
        assert!((tipped[2] - 3.0 * 0.5f32.sin()).abs() < 1e-3, "{:?}", tipped);
        // The base doesn't move with the upper joints.
        let base = model.pose(Some((0, 0.5)))[0].tris[0].p[0];
        assert!(base[1].abs() < 1e-4 && (base[0].abs() - 0.2).abs() < 1e-4, "{:?}", base);
    }

    #[test]
    fn a_cubic_spline_follows_its_tangents() {
        // From 0 to 1 in a second, leaving at speed 1 and arriving at rest:
        // halfway it's ahead of a straight line by an eighth.
        let ch = Channel {
            node: 0,
            path: Path::Translation,
            times: vec![0.0, 1.0],
            values: vec![0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0],
            interp: Interp::Cubic,
        };
        let v = super::sample(&ch, 0.5, 3).unwrap();
        assert!((v[0] - 0.625).abs() < 1e-5, "{:?}", v);
        assert_eq!(super::sample(&ch, 5.0, 3).unwrap(), vec![1.0, 0.0, 0.0]);
        let step = Channel { interp: Interp::Step, values: vec![0.0, 0.0, 0.0, 1.0, 1.0, 1.0], ..ch };
        assert_eq!(super::sample(&step, 0.99, 3).unwrap(), vec![0.0, 0.0, 0.0]);
    }

    /// examples/game3d/assets/morph.gltf: a box (y 0 to 1) with targets
    /// "Tall" (the top up 1.5) and "Lean" (the top right 0.8); "Stretch"
    /// goes rest, tall (1 s), lean (2 s). Its second node keeps weights [1, 0].
    #[test]
    fn morph_targets_move_the_corners_by_their_weights() {
        let bytes = include_bytes!("../../examples/game3d/assets/morph.gltf");
        let model = load("morph.gltf", bytes, &|_| None).unwrap();
        let top = |parts: &[Part], k: usize| parts[k].tris.iter().flat_map(|t| t.p).fold(f32::MIN, |m, p| m.max(p[1]));
        let right = |parts: &[Part], k: usize| parts[k].tris.iter().flat_map(|t| t.p).fold(f32::MIN, |m, p| m.max(p[0]));
        // The parts come out last node first: the tall box, then the stretching one.
        let rest = model.pose(None);
        assert_eq!((top(&rest, 1), top(&rest, 0)), (1.0, 2.5));
        let tall = model.pose(Some((0, 1.0)));
        assert!((top(&tall, 0) - 2.5).abs() < 1e-5 && (top(&tall, 0) - 2.5).abs() < 1e-5);
        let half = model.pose(Some((0, 0.5)));
        assert!((top(&half, 1) - 1.75).abs() < 1e-5);
        // Most of the way to "Lean": the top slides right, and is back down.
        let lean = model.pose(Some((0, 1.9)));
        assert!((right(&lean, 1) - (-1.2 + 0.5 + 0.8 * 0.9)).abs() < 1e-4, "{}", right(&lean, 1));
        assert!((top(&lean, 1) - (1.0 + 1.5 * 0.1)).abs() < 1e-4);
    }

    #[test]
    fn reads_a_glb() {
        let json = sample();
        let mut glb = Vec::new();
        let pad = (4 - json.len() % 4) % 4;
        let json = format!("{}{}", json, " ".repeat(pad));
        glb.extend_from_slice(b"glTF");
        glb.extend_from_slice(&2u32.to_le_bytes());
        glb.extend_from_slice(&((12 + 8 + json.len()) as u32).to_le_bytes());
        glb.extend_from_slice(&(json.len() as u32).to_le_bytes());
        glb.extend_from_slice(&0x4E4F534Au32.to_le_bytes());
        glb.extend_from_slice(json.as_bytes());
        assert_eq!(parse("tri.glb", &glb, &|_| None).unwrap().len(), 2);
        assert!(parse("x.glb", b"glTF\x02\0\0\0", &|_| None).is_err());
        assert!(is_gltf("Ship.GLB") && is_gltf("a.gltf") && !is_gltf("a.obj"));
    }
}
