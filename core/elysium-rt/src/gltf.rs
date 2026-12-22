//! glTF 2.0 models for `game.model` (decision 35): a `.gltf` file (JSON,
//! with its buffers as `data:` addresses or files beside it) or a `.glb`
//! (the JSON and its buffer in one file), the formats Blender and most 3D
//! tools export.
//!
//! What's read: the default scene's nodes with their transforms (a matrix,
//! or translation, rotation and scale), each mesh's triangles (positions,
//! `NORMAL` for smooth lighting, `TEXCOORD_0`, indices), and each
//! primitive's material: its base colour and its base colour picture (a
//! file beside the model, or one inside it). Not read: skins, animations,
//! cameras, lights, and the other material maps.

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

/// A node's own transform (rows): its matrix, or T * R * S.
fn local(node: &V) -> M4 {
    let m = nums(&get(node, "matrix"));
    if m.len() == 16 {
        // glTF lists the matrix by columns.
        let mut out = [[0.0; 4]; 4];
        for (c, col) in m.chunks(4).enumerate() {
            for r in 0..4 {
                out[r][c] = col[r];
            }
        }
        return out;
    }
    let t = nums(&get(node, "translation"));
    let r = nums(&get(node, "rotation"));
    let s = nums(&get(node, "scale"));
    let t = if t.len() == 3 { [t[0], t[1], t[2]] } else { [0.0; 3] };
    let (x, y, z, w) = if r.len() == 4 { (r[0], r[1], r[2], r[3]) } else { (0.0, 0.0, 0.0, 1.0) };
    let s = if s.len() == 3 { [s[0], s[1], s[2]] } else { [1.0; 3] };
    let rot = [
        [1.0 - 2.0 * (y * y + z * z), 2.0 * (x * y - z * w), 2.0 * (x * z + y * w)],
        [2.0 * (x * y + z * w), 1.0 - 2.0 * (x * x + z * z), 2.0 * (y * z - x * w)],
        [2.0 * (x * z - y * w), 2.0 * (y * z + x * w), 1.0 - 2.0 * (x * x + y * y)],
    ];
    let mut out = IDENTITY;
    for r in 0..3 {
        for c in 0..3 {
            out[r][c] = rot[r][c] * s[c];
        }
        out[r][3] = t[r];
    }
    out
}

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

/// The model `name` from its bytes; `beside` reads a file next to it (by its
/// name in the assets).
pub fn parse(name: &str, bytes: &[u8], beside: &dyn Fn(&str) -> Option<Vec<u8>>) -> Result<Vec<Part>, String> {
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
    let meshes = items(&get(&doc, "meshes"));
    let nodes = items(&get(&doc, "nodes"));
    let mut parts = Vec::new();
    let mut walk: Vec<(usize, M4)> = Vec::new();
    let scenes = items(&get(&doc, "scenes"));
    let scene = scenes.get(int(&get(&doc, "scene")).unwrap_or(0)).cloned();
    match scene {
        Some(s) => {
            for n in items(&get(&s, "nodes")).iter().filter_map(int) {
                walk.push((n, IDENTITY));
            }
        }
        None => {
            // No scene: every node that isn't another's child.
            let children: Vec<usize> = nodes.iter().flat_map(|n| items(&get(n, "children")).iter().filter_map(int).collect::<Vec<_>>()).collect();
            for n in 0..nodes.len() {
                if !children.contains(&n) {
                    walk.push((n, IDENTITY));
                }
            }
        }
    }
    let mut seen = 0;
    while let Some((ni, parent)) = walk.pop() {
        seen += 1;
        if seen > 100_000 {
            return Err("its nodes go round in a loop".into());
        }
        let Some(node) = nodes.get(ni) else { continue };
        let m = mul(&parent, &local(node));
        for c in items(&get(node, "children")).iter().filter_map(int) {
            walk.push((c, m));
        }
        let Some(mesh) = int(&get(node, "mesh")).and_then(|i| meshes.get(i)) else { continue };
        for prim in items(&get(mesh, "primitives")) {
            let mode = int(&get(&prim, "mode")).unwrap_or(4);
            if mode != 4 {
                continue;
            }
            let attrs = get(&prim, "attributes");
            let Some((pos, 3)) = int(&get(&attrs, "POSITION")).and_then(read) else { continue };
            let uv = int(&get(&attrs, "TEXCOORD_0")).and_then(read).filter(|(_, w)| *w == 2).map(|(u, _)| u);
            let normals = int(&get(&attrs, "NORMAL")).and_then(read).filter(|(n, w)| *w == 3 && n.len() == pos.len()).map(|(n, _)| n);
            let corners = pos.len() / 3;
            let order: Vec<usize> = match int(&get(&prim, "indices")).and_then(read) {
                Some((ix, 1)) => ix.iter().map(|&i| i as usize).collect(),
                _ => (0..corners).collect(),
            };
            let mut tris = Vec::with_capacity(order.len() / 3);
            for t in order.chunks_exact(3) {
                if t.iter().any(|&i| i >= corners) {
                    continue;
                }
                let p = |i: usize| apply(&m, [pos[i * 3], pos[i * 3 + 1], pos[i * 3 + 2]]);
                let q = |i: usize| match &uv {
                    Some(u) if u.len() >= i * 2 + 2 => [u[i * 2], u[i * 2 + 1]],
                    _ => [0.0, 0.0],
                };
                // A direction turns with the node, but doesn't move.
                let d = |i: usize, ns: &Vec<f32>| -> V3 {
                    let v = [ns[i * 3], ns[i * 3 + 1], ns[i * 3 + 2]];
                    let r = [0, 1, 2].map(|k| m[k][0] * v[0] + m[k][1] * v[1] + m[k][2] * v[2]);
                    let l = (r[0] * r[0] + r[1] * r[1] + r[2] * r[2]).sqrt();
                    if l == 0.0 { [0.0, 1.0, 0.0] } else { [r[0] / l, r[1] / l, r[2] / l] }
                };
                let n = normals.as_ref().map(|ns| [d(t[0], ns), d(t[1], ns), d(t[2], ns)]);
                tris.push(Tri { p: [p(t[0]), p(t[1]), p(t[2])], uv: [q(t[0]), q(t[1]), q(t[2])], n });
            }
            let mat = int(&get(&prim, "material")).and_then(|i| materials.get(i).cloned()).unwrap_or(V::Nil);
            let pbr = get(&mat, "pbrMetallicRoughness");
            let f = nums(&get(&pbr, "baseColorFactor"));
            let color = if f.len() == 4 { [f[0], f[1], f[2], f[3]] } else { [1.0, 1.0, 1.0, 1.0] };
            let picture = int(&get(&get(&pbr, "baseColorTexture"), "index")).and_then(picture);
            parts.push(Part { tris, color, picture });
        }
    }
    Ok(parts)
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
