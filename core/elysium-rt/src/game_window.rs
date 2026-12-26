//! The window and the GPU for `game.run` (the `gpu` feature): winit opens
//! the window and delivers input; wgpu draws each frame's triangles. On
//! this computer that's a window and Metal, Vulkan or DirectX; in a browser
//! (the `webgpu` feature) a canvas on the page and WebGPU.

use crate::game::{STATE, STRIDE, STRIDE3};
use crate::value::*;
use std::sync::Arc;
use winit::application::ApplicationHandler;
use winit::dpi::LogicalSize;
use winit::event::{ElementState, MouseButton, MouseScrollDelta, TouchPhase, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::keyboard::PhysicalKey;
use winit::window::{Window, WindowId};

const SHADER: &str = r#"
struct Out { @builtin(position) pos: vec4<f32>, @location(0) uv: vec2<f32>, @location(1) color: vec4<f32> };
@group(0) @binding(0) var pic: texture_2d<f32>;
@group(0) @binding(1) var pick: sampler;
@vertex fn vs(@location(0) pos: vec2<f32>, @location(1) uv: vec2<f32>, @location(2) color: vec4<f32>) -> Out {
    var o: Out;
    o.pos = vec4<f32>(pos, 0.0, 1.0);
    o.uv = uv;
    o.color = color;
    return o;
}
@fragment fn fs(i: Out) -> @location(0) vec4<f32> { return textureSample(pic, pick, i.uv) * i.color; }
"#;

/// 3D corners come already in clip space (game3d), with a place on their
/// picture (white for a plain colour), their colour, the light the sun and
/// other lights give them (worked out at the corners, with their shadows),
/// and their place, direction and surface. Each pixel adds the lamps'
/// light and the shine of every light, and a smooth surface reflects the
/// sky (`game3d::uniform` has the scene's lights).
const SHADER3: &str = r#"
@group(0) @binding(0) var pic: texture_2d<f32>;
@group(0) @binding(1) var pick: sampler;
struct Scene { sky: vec4<f32>, eye: vec4<f32>, sun: vec4<f32>, sunColor: vec4<f32>, counts: vec4<f32>, lights: array<vec4<f32>, 16>, lamps: array<vec4<f32>, 16>, sunView: mat4x4<f32>, shadow: vec4<f32>, fog: vec4<f32>, fogRange: vec4<f32>, skyLight: vec4<f32>, groundLight: vec4<f32>, aims: array<vec4<f32>, 8>, cascades: array<mat4x4<f32>, 2>, balls: array<vec4<f32>, 2>, cascade: vec4<f32> };
@group(1) @binding(0) var<uniform> scene: Scene;
@group(1) @binding(1) var sunMap: texture_depth_2d_array;
@group(1) @binding(2) var sunPick: sampler_comparison;
// Soft corners: how much of the sky's and the lamps' light reaches each
// pixel (1 everywhere when they're off).
@group(1) @binding(3) var hiddenMap: texture_2d<f32>;
// Bounced light: what reaches each pixel from the lit surfaces around it,
// at half size (black when it's off, and on the pass it's gathered from).
@group(1) @binding(4) var bounceMap: texture_2d<f32>;
// The sky picture (game.sky), reflected: blank when there's none.
@group(1) @binding(5) var skyMap: texture_2d<f32>;
@group(1) @binding(6) var skyPick: sampler;
// The lamps' shadows: how many cast, each one's six views, their depths.
struct LampShadows { count: vec4<f32>, views: array<mat4x4<f32>, 24> };
@group(1) @binding(7) var<uniform> lampShadows: LampShadows;
@group(1) @binding(8) var lampMap: texture_depth_2d_array;
// The added lights' shadows: how many cast and their biases, their views,
// their depths.
struct LightShadows { k: vec4<f32>, views: array<mat4x4<f32>, 2> };
@group(1) @binding(9) var<uniform> lightShadows: LightShadows;
@group(1) @binding(10) var lightMap: texture_depth_2d_array;
// What's behind see-through glass: the solid 3D drawn so far.
@group(1) @binding(11) var behind: texture_2d<f32>;
@group(1) @binding(12) var behindPick: sampler;
@group(2) @binding(0) var bumps: texture_2d<f32>;
@group(2) @binding(1) var bumpsPick: sampler;
// The run's camera matrix: world to clip space.
// The run's camera, and for a reflection probe's face where the probe is
// (w 1; 0 for the eye's camera).
struct Camera { m: mat4x4<f32>, probe: vec4<f32> };
@group(3) @binding(0) var<uniform> camera: Camera;
struct Out {
    @builtin(position) pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) color: vec4<f32>,
    @location(2) lit: vec3<f32>,
    @location(3) world: vec3<f32>,
    @location(4) normal: vec3<f32>,
    @location(5) surface: vec3<f32>,
    @location(6) tangent: vec4<f32>,
};
@vertex fn vs(@location(0) pos: vec4<f32>, @location(1) uv: vec2<f32>, @location(2) color: vec4<f32>, @location(3) lit: vec3<f32>, @location(4) world: vec3<f32>, @location(5) normal: vec3<f32>, @location(6) surface: vec3<f32>, @location(7) tangent: vec4<f32>) -> Out {
    var o: Out;
    o.pos = camera.m * vec4<f32>(world, 1.0);
    o.uv = uv;
    o.color = color;
    o.lit = lit;
    o.world = world;
    o.normal = normal;
    o.surface = surface;
    o.tangent = tangent;
    return o;
}
fn lin(c: vec3<f32>) -> vec3<f32> {
    if scene.counts.z > 0.5 { return pow(max(c, vec3<f32>(0.0)), vec3<f32>(2.2)); }
    return c;
}
// A shape's colour (sRGB) made linear for an sRGB target, by the exact
// curve (the GPU's sRGB pictures are already linear).
fn srgb(c: vec3<f32>) -> vec3<f32> {
    if scene.counts.z < 0.5 { return c; }
    return select(pow((c + 0.055) / 1.055, vec3<f32>(2.4)), c / 12.92, c <= vec3<f32>(0.04045));
}
// How much of lamp k's light goes towards `l` (the way to it): all for a
// lamp; for a spot, all in its cone, fading over its outer part.
fn cone(k: u32, l: vec3<f32>) -> f32 {
    let aim = scene.aims[k];
    if aim.w < -1.5 { return 1.0; }
    let t = clamp((dot(-l, aim.xyz) - aim.w) / max((1.0 - aim.w) * 0.3, 1e-4), 0.0, 1.0);
    return t * t * (3.0 - 2.0 * t);
}
// How much of the sun reaches `world` (0 in shadow, 1 in the sun): its
// depth from the sun against the shadow map's, at nine points around it
// for a soft edge (percentage-closer filtering, as in Bevy's
// shadow_sampling). `geo` moves the point off its surface a little, so a
// surface doesn't shade itself.
fn sunlight(world: vec3<f32>, geo: vec3<f32>) -> f32 {
    if scene.shadow.x < 0.5 { return 1.0; }
    let texel = scene.shadow.y;
    let lifted = world + geo * 0.01;
    // Near the eye, the sharper map whose ball it's in (cascades); else
    // the one over everything.
    var view = scene.sunView;
    var bias = scene.shadow.z;
    var layer = 0;
    if scene.cascade.z > 0.5 && length(lifted - scene.balls[0].xyz) < scene.balls[0].w {
        view = scene.cascades[0];
        bias = scene.cascade.x;
        layer = 1;
    } else if scene.cascade.z > 1.5 && length(lifted - scene.balls[1].xyz) < scene.balls[1].w {
        view = scene.cascades[1];
        bias = scene.cascade.y;
        layer = 2;
    }
    let p = view * vec4<f32>(lifted, 1.0);
    let uv = vec2<f32>(p.x * 0.5 + 0.5, 0.5 - p.y * 0.5);
    if uv.x < 0.0 || uv.x > 1.0 || uv.y < 0.0 || uv.y > 1.0 || p.z > 1.0 { return 1.0; }
    var seen = 0.0;
    for (var y = -1; y <= 1; y++) {
        for (var x = -1; x <= 1; x++) {
            seen += textureSampleCompareLevel(sunMap, sunPick, uv + vec2<f32>(f32(x), f32(y)) * texel * 1.5, layer, p.z - bias);
        }
    }
    return seen / 9.0;
}
// How much of lamp `k` reaches `world` (0 in its shadow): its depth from
// the lamp, in the face of the cube around it that it's in, against that
// face's map (as Bevy's point light shadows). `geo` lifts the point off its
// surface a little.
fn lamplight(k: u32, world: vec3<f32>, geo: vec3<f32>) -> f32 {
    if f32(k) >= lampShadows.count.x { return 1.0; }
    let lifted = world + geo * 0.02;
    let d = lifted - scene.lamps[k * 2u].xyz;
    let a = abs(d);
    var face = select(5u, 4u, d.z > 0.0);
    if a.x >= a.y && a.x >= a.z { face = select(1u, 0u, d.x > 0.0); }
    else if a.y >= a.z { face = select(3u, 2u, d.y > 0.0); }
    let layer = k * 6u + face;
    let p = lampShadows.views[layer] * vec4<f32>(lifted, 1.0);
    let q = p.xyz / p.w;
    if q.z > 1.0 || q.z < 0.0 { return 1.0; }
    let uv = vec2<f32>(q.x * 0.5 + 0.5, 0.5 - q.y * 0.5);
    return textureSampleCompareLevel(lampMap, sunPick, uv, i32(layer), q.z - 0.0002);
}
// Whether the sun reaches `p` (one look at its shadow map, the sharpest
// that covers it): for volumetric fog.
fn sun_once(p: vec3<f32>) -> f32 {
    if scene.shadow.x < 0.5 { return 1.0; }
    var view = scene.sunView;
    var bias = scene.shadow.z;
    var layer = 0;
    if scene.cascade.z > 0.5 && length(p - scene.balls[0].xyz) < scene.balls[0].w {
        view = scene.cascades[0];
        bias = scene.cascade.x;
        layer = 1;
    } else if scene.cascade.z > 1.5 && length(p - scene.balls[1].xyz) < scene.balls[1].w {
        view = scene.cascades[1];
        bias = scene.cascade.y;
        layer = 2;
    }
    let q = view * vec4<f32>(p, 1.0);
    let uv = vec2<f32>(q.x * 0.5 + 0.5, 0.5 - q.y * 0.5);
    if uv.x < 0.0 || uv.x > 1.0 || uv.y < 0.0 || uv.y > 1.0 || q.z > 1.0 || q.z < 0.0 { return 1.0; }
    return textureSampleCompareLevel(sunMap, sunPick, uv, layer, q.z - bias);
}
// How much of added light `k` reaches `world`: as the sun's, from its own
// shadow map, at nine points around for a soft edge.
fn lightlight(k: u32, world: vec3<f32>, geo: vec3<f32>) -> f32 {
    if f32(k) >= lightShadows.k.x { return 1.0; }
    let p = lightShadows.views[k] * vec4<f32>(world + geo * 0.01, 1.0);
    let uv = vec2<f32>(p.x * 0.5 + 0.5, 0.5 - p.y * 0.5);
    if uv.x < 0.0 || uv.x > 1.0 || uv.y < 0.0 || uv.y > 1.0 || p.z > 1.0 { return 1.0; }
    let bias = select(lightShadows.k.z, lightShadows.k.y, k == 0u);
    var seen = 0.0;
    for (var y = -1; y <= 1; y++) {
        for (var x = -1; x <= 1; x++) {
            seen += textureSampleCompareLevel(lightMap, sunPick, uv + vec2<f32>(f32(x), f32(y)) * scene.shadow.y * 1.5, i32(k), p.z - bias);
        }
    }
    return seen / 9.0;
}
// Physically based shine, after Bevy's bevy_pbr (MIT or Apache-2.0), which
// follows Filament: GGX highlights, Smith visibility, Schlick's Fresnel.
const PI: f32 = 3.14159265;
fn D_GGX(a: f32, nh: f32) -> f32 {
    let k = a / (1.0 - nh * nh + nh * nh * a * a);
    return k * k / PI;
}
fn V_SmithGGXCorrelated(a: f32, nv: f32, nl: f32) -> f32 {
    let a2 = a * a;
    let lv = nl * sqrt((nv - a2 * nv) * nv + a2);
    let ll = nv * sqrt((nl - a2 * nl) * nl + a2);
    return 0.5 / (lv + ll);
}
fn F_Schlick(f0: vec3<f32>, f90: f32, vh: f32) -> vec3<f32> {
    return f0 + (f90 - f0) * pow(1.0 - vh, 5.0);
}
// How much of a light from `l` shines back to the eye, in the units of
// the diffuse light (a white surface facing a light of strength 1 is 1).
fn shine(n: vec3<f32>, v: vec3<f32>, l: vec3<f32>, a: f32, f0: vec3<f32>) -> vec3<f32> {
    let h = normalize(l + v);
    let nl = max(dot(n, l), 0.0);
    let nv = max(dot(n, v), 1e-4);
    let f90 = clamp(dot(f0, vec3<f32>(50.0 * 0.33)), 0.0, 1.0);
    return PI * D_GGX(a, max(dot(n, h), 0.0)) * V_SmithGGXCorrelated(a, nv, nl) * F_Schlick(f0, f90, max(dot(l, h), 0.0)) * nl;
}
// The share of the surroundings a surface reflects (Karis's fit, as in
// Bevy's F_AB and EnvBRDFApprox).
fn env_brdf(f0: vec3<f32>, rough: f32, nv: f32) -> vec3<f32> {
    let c0 = vec4<f32>(-1.0, -0.0275, -0.572, 0.022);
    let c1 = vec4<f32>(1.0, 0.0425, 1.04, -0.04);
    let r = rough * c0 + c1;
    let a004 = min(r.x * r.x, exp2(-9.28 * nv)) * r.x + r.y;
    let ab = max(vec2<f32>(-1.04, 1.04) * a004 + r.zw, vec2<f32>(0.00005));
    return f0 * ab.x + ab.y;
}
fn bounce_at(p: vec2<i32>, size: vec2<i32>) -> vec3<f32> {
    return textureLoad(bounceMap, clamp(p, vec2<i32>(0), size - 1), 0).rgb;
}
@fragment fn fs(i: Out) -> @location(0) vec4<f32> {
    let flags = u32(i.surface.z + 0.5);
    let lamps_done = (flags & 1u) != 0u;
    let no_sun = (flags & 2u) != 0u;
    let two_sided = (flags & 4u) != 0u;
    let bumpy = (flags & 8u) != 0u;
    let ground = (flags & 16u) != 0u;
    let v = normalize(scene.eye.xyz - i.world);
    let geo = normalize(i.normal);
    // A normal map tilts the surface at each pixel: its red across the
    // picture, its green up the picture, its blue straight out.
    var bent = geo;
    // Sampled outside the `if`: WebGPU samples only in uniform control flow
    // (a surface with no normal map has the flat one).
    let bump = textureSample(bumps, bumpsPick, i.uv).rgb;
    let tex = textureSample(pic, pick, i.uv);
    if bumpy {
        var m = bump;
        if scene.counts.z > 0.5 { m = pow(m, vec3<f32>(1.0 / 2.2)); }
        let t = normalize(i.tangent.xyz - geo * dot(geo, i.tangent.xyz));
        let up = cross(geo, t) * i.tangent.w;
        // The tangent's length is how deep the relief is (a material's "relief").
        let k = length(i.tangent.xyz);
        let d = (m * 2.0 - 1.0) * vec3<f32>(k, k, 1.0);
        bent = normalize(t * d.x + up * d.y + geo * max(d.z, 0.05));
    }
    var n = bent;
    if two_sided && dot(geo, v) < 0.0 { n = -n; }
    // Diffuse, as the corners work it out: the lamps here, at each pixel.
    var sum = i.lit;
    // The sun, at each pixel, where its shadow map says it reaches (a flat
    // face is lit from either side, as the corners light it).
    let sun_by = select(max(dot(n, scene.sun.xyz), 0.0), max(dot(bent, scene.sun.xyz) * sign(dot(geo, scene.sun.xyz)), 0.0), two_sided);
    let sun = select(sunlight(i.world, geo * select(1.0, sign(dot(geo, scene.sun.xyz)), two_sided)), 0.0, no_sun);
    let sun_part = sun_by * sun * scene.sunColor.xyz;
    // The other lights, at each pixel (the ground's pieces, where their
    // shadows fall, have them at the corners).
    if !ground {
        for (var k = 0u; k < u32(scene.counts.x); k++) {
            let l = scene.lights[k * 2u].xyz;
            sum += max(dot(bent, l) * select(1.0, sign(dot(geo, l)), two_sided), 0.0) * lightlight(k, i.world, geo * select(1.0, sign(dot(geo, l)), two_sided)) * scene.lights[k * 2u + 1u].xyz;
        }
    }
    let lamps = u32(scene.counts.y);
    if !lamps_done {
        for (var k = 0u; k < lamps; k++) {
            let to = scene.lamps[k * 2u].xyz - i.world;
            let fade = max(1.0 - length(to) / scene.lamps[k * 2u].w, 0.0);
            let l = normalize(to);
            let by = select(max(dot(n, l), 0.0), max(dot(bent, l) * sign(dot(geo, l)), 0.0), two_sided);
            sum += fade * fade * by * cone(k, l) * lamplight(k, i.world, geo) * scene.lamps[k * 2u + 1u].xyz;
        }
    }
    let ambient = scene.sky.w;
    // Soft corners darken all the light but the sun's (which the shadow map has).
    let here = min(vec2<i32>(i.pos.xy), vec2<i32>(textureDimensions(hiddenMap)) - 1);
    let open = textureLoad(hiddenMap, here, 0).r;
    let hdr = scene.counts.w > 0.5;
    let other = select(min(sum, vec3<f32>(1.0)), max(sum, vec3<f32>(0.0)), hdr);
    let all = select(min(sum + sun_part, vec3<f32>(1.0)), max(sum + sun_part, vec3<f32>(0.0)), hdr);
    // The light from all around: even, or the sky's from above and the
    // ground's from below (game.skyLight).
    var around = select(vec3<f32>(ambient), mix(scene.groundLight.rgb, scene.skyLight.rgb, n.y * 0.5 + 0.5) * ambient, scene.skyLight.w > 0.5);
    // With a sky picture, its light from where the surface faces: the
    // picture's copy of four by two pixels, evened over half the world.
    if scene.fogRange.z > 0.5 && scene.fogRange.z < 1.5 {
        let levels = f32(textureNumLevels(skyMap));
        let nuv = vec2<f32>(atan2(n.x, -n.z) / 6.2831853 + 0.5, acos(clamp(n.y, -1.0, 1.0)) / PI);
        let c = textureSampleLevel(skyMap, skyPick, nuv, max(levels - 3.0, 0.0)).rgb;
        around = select(c, pow(max(c, vec3<f32>(0.0)), vec3<f32>(1.0 / 2.2)), scene.counts.z > 0.5) * ambient;
    }
    let light = (around + (1.0 - ambient) * other) * open + (1.0 - ambient) * (all - other);
    let base = tex.rgb * srgb(i.color.rgb);
    let rough = clamp(i.surface.x, 0.0, 1.0);
    let metal = clamp(i.surface.y, 0.0, 1.0);
    // Glass that bends what's behind it (a metalness below 0).
    let through = clamp(-i.surface.y, 0.0, 1.0);
    // Metal has no diffuse colour of its own: its colour is in its shine.
    var out = base * lin(light) * (1.0 - metal);
    // Shine: highlights from each light and the sky reflected, both by
    // how rough (blurred, weaker highlights) and how metal (tinted) it is.
    let a = max(rough, 0.089) * max(rough, 0.089);
    let f0 = mix(vec3<f32>(0.04), base, metal);
    var spec = vec3<f32>(0.0);
    spec += shine(n, v, scene.sun.xyz, a, f0) * scene.sunColor.xyz * sun;
    let lights = u32(scene.counts.x);
    for (var k = 0u; k < lights; k++) {
        spec += shine(n, v, scene.lights[k * 2u].xyz, a, f0) * lightlight(k, i.world, geo) * scene.lights[k * 2u + 1u].xyz;
    }
    for (var k = 0u; k < lamps; k++) {
        let to = scene.lamps[k * 2u].xyz - i.world;
        let fade = max(1.0 - length(to) / scene.lamps[k * 2u].w, 0.0);
        spec += shine(n, v, normalize(to), a, f0) * fade * fade * cone(k, normalize(to)) * select(lamplight(k, i.world, geo), 1.0, lamps_done) * scene.lamps[k * 2u + 1u].xyz;
    }
    // The sky in it: from the clear colour, darker below the horizon, and
    // evened out (blurred) as the surface roughens.
    let r = reflect(-v, n);
    let clear = lin(scene.sky.rgb);
    let sky = mix(vec3<f32>(dot(clear, vec3<f32>(0.3, 0.59, 0.11))), clear, 0.45) * 1.15;
    let sharp = mix(sky * vec3<f32>(0.35, 0.32, 0.3), sky, smoothstep(-0.25, 0.35, r.y));
    var env = mix(sharp, sky * 0.7, rough * rough);
    // With a sky picture, the picture itself, from its smaller copies as
    // the surface roughens (so a rough surface's reflection blurs).
    if scene.fogRange.z > 0.5 {
        let levels = f32(textureNumLevels(skyMap));
        let ruv = vec2<f32>(atan2(r.x, -r.z) / 6.2831853 + 0.5, acos(clamp(r.y, -1.0, 1.0)) / PI);
        env = textureSampleLevel(skyMap, skyPick, ruv, rough * (levels - 1.0)).rgb;
    }
    out += spec + env * env_brdf(f0, rough, max(dot(n, v), 1e-4)) * open;
    // Bounced light, on what isn't metal (as the rest of its diffuse light).
    // Blended from its four nearest half-size pixels, so it doesn't step.
    let bsize = vec2<i32>(textureDimensions(bounceMap));
    let bp = i.pos.xy * 0.5 - 0.5;
    let b0 = vec2<i32>(floor(bp));
    let bf = bp - floor(bp);
    let bounced = mix(mix(bounce_at(b0, bsize), bounce_at(b0 + vec2<i32>(1, 0), bsize), bf.x), mix(bounce_at(b0 + vec2<i32>(0, 1), bsize), bounce_at(b0 + vec2<i32>(1, 1), bsize), bf.x), bf.y);
    out += base * (1.0 - metal) * bounced;
    // Transmission: what's behind, seen along the ray bent into the glass
    // (as glass bends it, index 1.5), where it's 40 cm in, tinted by the
    // glass's colour; its shine on top.
    if through > 0.0 && scene.counts.w > 0.5 {
        let bent_ray = refract(-v, n, 1.0 / 1.5);
        let c = camera.m * vec4<f32>(i.world + bent_ray * 0.4, 1.0);
        let uv = clamp(vec2<f32>(c.x / c.w * 0.5 + 0.5, 0.5 - c.y / c.w * 0.5), vec2<f32>(0.0), vec2<f32>(1.0));
        let seen = textureSampleLevel(behind, behindPick, uv, 0.0).rgb;
        out = out * (1.0 - through) + (seen * base + spec) * through;
    }
    // Fog: from clear at its start to all fog at its end, by the distance from the eye.
    if scene.fog.w > 0.5 {
        let far = clamp((length(scene.eye.xyz - i.world) - scene.fogRange.x) / max(scene.fogRange.y - scene.fogRange.x, 1e-3), 0.0, 1.0);
        out = mix(out, lin(scene.fog.rgb), far);
    }
    // Volumetric fog (game.volumetric): the air between the eye and here
    // takes in light where the sun reaches it (its shadow map, at 32 points
    // along the way, each pixel's points shifted a little so the steps don't
    // show) and the ambient everywhere, and hides what's behind by its
    // thickness: shadows cut dark shafts through it, as in Bevy's and Godot's.
    let density = scene.fogRange.w;
    if density > 0.0 {
        let to = i.world - scene.eye.xyz;
        let far = length(to);
        let jitter = fract(52.9829189 * fract(dot(i.pos.xy, vec2<f32>(0.06711056, 0.00583715))));
        var lit = 0.0;
        for (var k = 0; k < 32; k++) {
            lit += sun_once(scene.eye.xyz + to * ((f32(k) + jitter) / 32.0));
        }
        lit = lit / 32.0;
        let kept = exp(-density * far);
        let air = select(vec3<f32>(1.0), lin(scene.fog.rgb), scene.fog.w > 0.5);
        let glow = air * (lin(vec3<f32>(scene.sky.w)) + scene.sunColor.xyz * lit * 0.7);
        out = out * kept + glow * (1.0 - kept);
    }
    // A reflection probe doesn't see the inside of a shape around it (the
    // chrome ball it sits in): faces turned away from it are left out.
    if camera.probe.w > 0.5 && !two_sided && dot(geo, camera.probe.xyz - i.world) < 0.0 {
        discard;
    }
    return vec4<f32>(out, tex.a * i.color.a);
}
"#;

/// The sun's shadow map: the depth of what casts, seen from the sun.
const SHADOW_SHADER: &str = r#"
@group(0) @binding(0) var<uniform> sunView: mat4x4<f32>;
@vertex fn vs(@location(0) world: vec3<f32>) -> @builtin(position) vec4<f32> {
    return sunView * vec4<f32>(world, 1.0);
}
"#;

/// Soft corners, after Bevy's screen-space ambient occlusion (MIT or
/// Apache-2.0): from the depth of the 3D drawn first, each pixel's place in
/// the world and its surface's normal; samples in the half ball over it
/// that land behind something nearer hide the light. Then a 4 by 4 blur that
/// doesn't cross edges evens out the pattern the samples are turned by.
const AO_SHADER: &str = r#"
struct Ao { m: mat4x4<f32>, inv: mat4x4<f32>, eye: vec4<f32>, k: vec4<f32> };
@group(0) @binding(0) var depth: texture_depth_2d;
@group(0) @binding(1) var<uniform> ao: Ao;
@group(0) @binding(2) var raw: texture_2d<f32>;
struct V { @builtin(position) pos: vec4<f32> };
@vertex fn full(@builtin(vertex_index) i: u32) -> V {
    let p = vec2<f32>(f32((i << 1u) & 2u), f32(i & 2u));
    var o: V;
    o.pos = vec4<f32>(p * 2.0 - 1.0, 0.0, 1.0);
    return o;
}
fn size() -> vec2<i32> { return vec2<i32>(textureDimensions(depth)); }
fn depth_at(p: vec2<i32>) -> f32 { return textureLoad(depth, clamp(p, vec2<i32>(0), size() - 1), 0); }
// The world's point drawn at pixel `p` (its middle) with depth `d`.
fn world(p: vec2<i32>, d: f32) -> vec3<f32> {
    let uv = (vec2<f32>(p) + 0.5) / vec2<f32>(size());
    let w = ao.inv * vec4<f32>(uv.x * 2.0 - 1.0, 1.0 - uv.y * 2.0, d, 1.0);
    return w.xyz / w.w;
}
// Distance along the view from depth (the camera's near and far cuts).
fn far(d: f32) -> f32 { return ao.k.w / (d + ao.k.z); }
// The surface's normal at pixel `p` (at `at`), turned to the eye: its
// slope from the nearer of each pair of neighbours, so an edge doesn't bend it.
fn normal_at(p: vec2<i32>, at: vec3<f32>) -> vec3<f32> {
    let r = world(p + vec2<i32>(1, 0), depth_at(p + vec2<i32>(1, 0))) - at;
    let l = at - world(p - vec2<i32>(1, 0), depth_at(p - vec2<i32>(1, 0)));
    let u = world(p + vec2<i32>(0, 1), depth_at(p + vec2<i32>(0, 1))) - at;
    let b = at - world(p - vec2<i32>(0, 1), depth_at(p - vec2<i32>(0, 1)));
    let dx = select(l, r, dot(r, r) < dot(l, l));
    let dy = select(b, u, dot(u, u) < dot(b, b));
    var n = normalize(cross(dx, dy));
    if dot(n, ao.eye.xyz - at) < 0.0 { n = -n; }
    return n;
}
// Two directions across the surface, turned by the pixel's place in a 4
// by 4 square (each pixel samples its own way; the blur evens them out).
fn across(p: vec2<i32>, n: vec3<f32>) -> mat2x3<f32> {
    let turn = (f32((p.x & 3) * 4 + (p.y & 3)) + 0.5) / 16.0 * 6.2831853;
    let pick = select(vec3<f32>(1.0, 0.0, 0.0), vec3<f32>(0.0, 1.0, 0.0), abs(n.x) > 0.9);
    let side = normalize(pick - n * dot(n, pick));
    let t = side * cos(turn) + cross(n, side) * sin(turn);
    return mat2x3<f32>(t, cross(n, t));
}
@fragment fn occlude(i: V) -> @location(0) vec4<f32> {
    let p = vec2<i32>(i.pos.xy);
    let d = depth_at(p);
    if d >= 1.0 { return vec4<f32>(1.0); }
    let at = world(p, d);
    let n = normal_at(p, at);
    let tb = across(p, n);
    let t = tb[0];
    let bt = tb[1];
    let reach = ao.k.y;
    let start = at + n * reach * 0.04;
    var hidden = 0.0;
    let count = 12u;
    for (var k = 0u; k < count; k++) {
        let f = (f32(k) + 0.5) / f32(count);
        let up = sqrt(f);
        let round = sqrt(1.0 - f);
        let a = f32(k) * 2.3999632;
        let dir = t * cos(a) * round + bt * sin(a) * round + n * up;
        let s = start + dir * reach * mix(0.15, 1.0, f * f);
        let c = ao.m * vec4<f32>(s, 1.0);
        if c.w <= 0.0 { continue; }
        let uv = (c.xy / c.w) * vec2<f32>(0.5, -0.5) + 0.5;
        if any(uv < vec2<f32>(0.0)) || any(uv > vec2<f32>(1.0)) { continue; }
        let q = vec2<i32>(uv * vec2<f32>(size()));
        let there = world(q, depth_at(q));
        // Something nearer the eye than the sample, and close enough to this
        // surface to hide it.
        if length(ao.eye.xyz - there) < length(ao.eye.xyz - s) - reach * 0.03 {
            hidden += smoothstep(0.0, 1.0, reach / max(length(there - at), 1e-4));
        }
    }
    let open = clamp(1.0 - ao.k.x * hidden / f32(count), 0.0, 1.0);
    return vec4<f32>(open, open, open, 1.0);
}
@fragment fn soften(i: V) -> @location(0) vec4<f32> {
    let p = vec2<i32>(i.pos.xy);
    let here = far(depth_at(p));
    var sum = 0.0;
    var weight = 0.0;
    for (var y = -2; y < 2; y++) {
        for (var x = -2; x < 2; x++) {
            let q = clamp(p + vec2<i32>(x, y), vec2<i32>(0), size() - 1);
            let w = max(1.0 - abs(far(depth_at(q)) - here) / (here * 0.05 + 0.02), 0.0);
            sum += textureLoad(raw, q, 0).r * w;
            weight += w;
        }
    }
    let open = select(1.0, sum / weight, weight > 0.0);
    return vec4<f32>(open, open, open, 1.0);
}
// Bounced light, after Godot's screen-space indirect lighting (MIT): at
// half size, from each pixel's place and normal, samples in the half ball
// over it (more of them straight out, as light falls on a surface) find the
// surfaces drawn there; those within reach, above it and facing it, give it
// the light they show in the lit picture (`raw`). What's nearer the eye
// hides what's behind it, so light doesn't come through walls.
@fragment fn gather(i: V) -> @location(0) vec4<f32> {
    let p = vec2<i32>(i.pos.xy) * 2;
    let d = depth_at(p);
    if d >= 1.0 { return vec4<f32>(0.0, 0.0, 0.0, 1.0); }
    let at = world(p, d);
    let n = normal_at(p, at);
    let tb = across(vec2<i32>(i.pos.xy), n);
    let reach = ao.k.y;
    let start = at + n * reach * 0.02;
    // Interleaved gradient noise (Jimenez): different at each pixel, even overall.
    let fp = vec2<f32>(i.pos.xy);
    let jitter = fract(52.9829189 * fract(dot(fp, vec2<f32>(0.06711056, 0.00583715))));
    var sum = vec3<f32>(0.0);
    let count = 16u;
    for (var k = 0u; k < count; k++) {
        let f = (f32(k) + 0.5) / f32(count);
        let up = sqrt(f);
        let round = sqrt(1.0 - f);
        let a = f32(k) * 2.3999632;
        let dir = tb[0] * cos(a) * round + tb[1] * sin(a) * round + n * up;
        // Near and far by turns, so each direction looks both close and
        // away, offset by the pixel's own noise so neighbours don't find the
        // same few spots (which the blur would leave as streaks).
        let far_k = fract(f32(k) * 0.618034 + jitter);
        let s = start + dir * reach * mix(0.08, 1.0, far_k * far_k);
        let c = ao.m * vec4<f32>(s, 1.0);
        if c.w <= 0.0 { continue; }
        let uv = (c.xy / c.w) * vec2<f32>(0.5, -0.5) + 0.5;
        if any(uv < vec2<f32>(0.0)) || any(uv > vec2<f32>(1.0)) { continue; }
        let q = min(vec2<i32>(uv * vec2<f32>(size())), size() - 1);
        let dq = depth_at(q);
        if dq >= 1.0 { continue; }
        let there = world(q, dq);
        let to = there - at;
        let len = length(to);
        if len < reach * 0.01 || len > reach * 1.5 { continue; }
        let l = to / len;
        // Above this surface, and the other one turned to it.
        let cos_here = dot(n, l);
        let cos_there = dot(normal_at(q, there), -l);
        if cos_here <= 0.02 || cos_there <= 0.0 { continue; }
        // Fading out at the edge of the reach.
        let fade = 1.0 - smoothstep(reach * 0.7, reach * 1.5, len);
        // A very bright sample (a lamp's bulb) is held down, so a few of
        // them don't become blotches.
        var shown = textureLoad(raw, q, 0).rgb;
        shown = shown / (1.0 + max(max(shown.r, shown.g), shown.b) * 0.5);
        sum += shown * min(cos_there * 1.5, 1.0) * fade;
    }
    // The samples lean to the normal as light does, so their mean is the light.
    return vec4<f32>(sum / f32(count) * ao.k.x, 1.0);
}
// The bounced light evened out over 4 by 4 (half-size) pixels, not across
// edges; then again with every other pixel, over 8 by 8.
@fragment fn spread(i: V) -> @location(0) vec4<f32> { return spread_by(vec2<i32>(i.pos.xy), 1); }
@fragment fn spread_wide(i: V) -> @location(0) vec4<f32> { return spread_by(vec2<i32>(i.pos.xy), 2); }
fn spread_by(p: vec2<i32>, stride: i32) -> vec4<f32> {
    let half = vec2<i32>(textureDimensions(raw));
    let here = far(depth_at(p * 2));
    var sum = vec3<f32>(0.0);
    var weight = 0.0;
    for (var y = -2; y < 2; y++) {
        for (var x = -2; x < 2; x++) {
            let q = clamp(p + vec2<i32>(x, y) * stride, vec2<i32>(0), half - 1);
            let w = max(1.0 - abs(far(depth_at(q * 2)) - here) / (here * 0.05 + 0.02), 0.0);
            sum += textureLoad(raw, q, 0).rgb * w;
            weight += w;
        }
    }
    return vec4<f32>(select(vec3<f32>(0.0), sum / weight, weight > 0.0), 1.0);
}
"#;

/// A panorama sky (game.sky): each pixel's direction from the eye, through
/// the camera's inverse, picks its place in the picture (across: all the
/// way round; down: from straight up to straight down).
const SKY_SHADER: &str = r#"
struct View { m: mat4x4<f32>, inv: mat4x4<f32>, eye: vec4<f32>, k: vec4<f32> };
@group(0) @binding(0) var pic: texture_2d<f32>;
@group(0) @binding(1) var pick: sampler;
@group(0) @binding(2) var<uniform> view: View;
struct V { @builtin(position) pos: vec4<f32>, @location(0) ndc: vec2<f32> };
@vertex fn full(@builtin(vertex_index) i: u32) -> V {
    let p = vec2<f32>(f32((i << 1u) & 2u), f32(i & 2u));
    var o: V;
    o.pos = vec4<f32>(p * 2.0 - 1.0, 0.0, 1.0);
    o.ndc = p * 2.0 - 1.0;
    return o;
}
@fragment fn sky(i: V) -> @location(0) vec4<f32> {
    let w = view.inv * vec4<f32>(i.ndc, 0.5, 1.0);
    let dir = normalize(w.xyz / w.w - view.eye.xyz);
    let uv = vec2<f32>(atan2(dir.x, -dir.z) / 6.2831853 + 0.5, acos(clamp(dir.y, -1.0, 1.0)) / 3.14159265);
    return vec4<f32>(textureSampleLevel(pic, pick, uv, 0.0).rgb, 1.0);
}
"#;

/// A reflection probe's six faces unwrapped into a panorama, as the sky
/// picture is laid out (shiny surfaces read it in its place).
const PROBE_SHADER: &str = r#"
struct Probe { views: array<mat4x4<f32>, 6>, at: vec4<f32> };
@group(0) @binding(0) var faces: texture_2d_array<f32>;
@group(0) @binding(1) var pick: sampler;
@group(0) @binding(2) var<uniform> probe: Probe;
struct V { @builtin(position) pos: vec4<f32>, @location(0) ndc: vec2<f32> };
@vertex fn full(@builtin(vertex_index) i: u32) -> V {
    let p = vec2<f32>(f32((i << 1u) & 2u), f32(i & 2u));
    var o: V;
    o.pos = vec4<f32>(p * 2.0 - 1.0, 0.0, 1.0);
    o.ndc = p * 2.0 - 1.0;
    return o;
}
@fragment fn unwrap(i: V) -> @location(0) vec4<f32> {
    let phi = i.ndc.x * 3.14159265;
    let theta = (0.5 - i.ndc.y * 0.5) * 3.14159265;
    let dir = vec3<f32>(sin(phi) * sin(theta), cos(theta), -cos(phi) * sin(theta));
    let a = abs(dir);
    var f = 0;
    if a.x >= a.y && a.x >= a.z {
        f = select(1, 0, dir.x > 0.0);
    } else if a.y >= a.z {
        f = select(3, 2, dir.y > 0.0);
    } else {
        f = select(5, 4, dir.z > 0.0);
    }
    let p = probe.views[f] * vec4<f32>(probe.at.xyz + dir, 1.0);
    let uv = clamp(vec2<f32>(p.x / p.w * 0.5 + 0.5, 0.5 - p.y / p.w * 0.5), vec2<f32>(0.0), vec2<f32>(1.0));
    return vec4<f32>(textureSampleLevel(faces, pick, uv, f, 0.0).rgb, 1.0);
}
"#;

/// A reflection probe's faces (128 pixels square), the size of its panorama.
const PROBE_FACE: u32 = 128;
const PROBE_MAP: (u32, u32) = (256, 128);

/// What a reflection probe draws into: its six faces and their depth, its
/// panorama and that one's smaller copies, its cameras and settings.
struct Probe {
    faces: Vec<wgpu::TextureView>,
    depth: wgpu::TextureView,
    map: wgpu::Texture,
    levels: Vec<wgpu::TextureView>,
    cameras: wgpu::Buffer,
    camera_group: wgpu::BindGroup,
    settings: wgpu::Buffer,
    unwrap_group: wgpu::BindGroup,
}

/// What soft corners draw into: how open each pixel is, then evened out.
struct Ao {
    size: (u32, u32),
    raw: wgpu::TextureView,
    soft: wgpu::TextureView,
}

const AO: wgpu::TextureFormat = wgpu::TextureFormat::R8Unorm;

/// After the 3D is drawn into a picture of high range: bloom, after Bevy's
/// bevy_core_pipeline (MIT or Apache-2.0), which follows Jimenez's (Call of
/// Duty) 13-tap downsampling with Karis's average against fireflies and a
/// tent upsampling; then the tonemap and exposure, onto the screen.
const POST_SHADER: &str = r#"
struct Post { k: vec4<f32>, flags: vec4<f32>, grade: vec4<f32> };
@group(0) @binding(0) var src: texture_2d<f32>;
@group(0) @binding(1) var pick: sampler;
@group(0) @binding(2) var glow: texture_2d<f32>;
@group(0) @binding(3) var<uniform> post: Post;
struct V { @builtin(position) pos: vec4<f32>, @location(0) uv: vec2<f32> };
// One triangle over the whole picture.
@vertex fn full(@builtin(vertex_index) i: u32) -> V {
    let p = vec2<f32>(f32((i << 1u) & 2u), f32(i & 2u));
    var o: V;
    o.pos = vec4<f32>(p * 2.0 - 1.0, 0.0, 1.0);
    o.uv = vec2<f32>(p.x, 1.0 - p.y);
    return o;
}
fn tap(uv: vec2<f32>, o: vec2<f32>) -> vec3<f32> {
    return textureSampleLevel(src, pick, uv + o / vec2<f32>(textureDimensions(src)), 0.0).rgb;
}
fn luma(c: vec3<f32>) -> f32 { return dot(c, vec3<f32>(0.2126, 0.7152, 0.0722)); }
// A group of four, weighed down by how bright it is (Karis), so one
// bright pixel doesn't flicker into a large glow.
fn karis(a: vec3<f32>, b: vec3<f32>, c: vec3<f32>, d: vec3<f32>) -> vec4<f32> {
    let m = (a + b + c + d) * 0.25;
    let w = 1.0 / (1.0 + luma(m) * 0.25);
    return vec4<f32>(m * w, w);
}
@fragment fn down_first(i: V) -> @location(0) vec4<f32> {
    let a = tap(i.uv, vec2<f32>(-2.0, 2.0)); let b = tap(i.uv, vec2<f32>(0.0, 2.0)); let c = tap(i.uv, vec2<f32>(2.0, 2.0));
    let d = tap(i.uv, vec2<f32>(-2.0, 0.0)); let e = tap(i.uv, vec2<f32>(0.0, 0.0)); let f = tap(i.uv, vec2<f32>(2.0, 0.0));
    let g = tap(i.uv, vec2<f32>(-2.0, -2.0)); let h = tap(i.uv, vec2<f32>(0.0, -2.0)); let k = tap(i.uv, vec2<f32>(2.0, -2.0));
    let j = tap(i.uv, vec2<f32>(-1.0, 1.0)); let l = tap(i.uv, vec2<f32>(1.0, 1.0));
    let m = tap(i.uv, vec2<f32>(-1.0, -1.0)); let n = tap(i.uv, vec2<f32>(1.0, -1.0));
    let s = karis(j, l, m, n) * 0.5 + (karis(a, b, d, e) + karis(b, c, e, f) + karis(d, e, g, h) + karis(e, f, h, k)) * 0.125;
    return vec4<f32>(s.rgb / s.w, 1.0);
}
@fragment fn down(i: V) -> @location(0) vec4<f32> {
    let a = tap(i.uv, vec2<f32>(-2.0, 2.0)); let b = tap(i.uv, vec2<f32>(0.0, 2.0)); let c = tap(i.uv, vec2<f32>(2.0, 2.0));
    let d = tap(i.uv, vec2<f32>(-2.0, 0.0)); let e = tap(i.uv, vec2<f32>(0.0, 0.0)); let f = tap(i.uv, vec2<f32>(2.0, 0.0));
    let g = tap(i.uv, vec2<f32>(-2.0, -2.0)); let h = tap(i.uv, vec2<f32>(0.0, -2.0)); let k = tap(i.uv, vec2<f32>(2.0, -2.0));
    let j = tap(i.uv, vec2<f32>(-1.0, 1.0)); let l = tap(i.uv, vec2<f32>(1.0, 1.0));
    let m = tap(i.uv, vec2<f32>(-1.0, -1.0)); let n = tap(i.uv, vec2<f32>(1.0, -1.0));
    let s = e * 0.125 + (a + c + g + k) * 0.03125 + (b + d + f + h) * 0.0625 + (j + l + m + n) * 0.125;
    return vec4<f32>(s, 1.0);
}
// Added onto the larger picture above it (a 3 by 3 tent).
@fragment fn up(i: V) -> @location(0) vec4<f32> {
    let s = tap(i.uv, vec2<f32>(0.0, 0.0)) * 4.0
        + (tap(i.uv, vec2<f32>(0.0, 1.0)) + tap(i.uv, vec2<f32>(-1.0, 0.0)) + tap(i.uv, vec2<f32>(1.0, 0.0)) + tap(i.uv, vec2<f32>(0.0, -1.0))) * 2.0
        + tap(i.uv, vec2<f32>(-1.0, 1.0)) + tap(i.uv, vec2<f32>(1.0, 1.0)) + tap(i.uv, vec2<f32>(-1.0, -1.0)) + tap(i.uv, vec2<f32>(1.0, -1.0));
    return vec4<f32>(s / 16.0, 1.0);
}
// ACES, fitted by Stephen Hill (as Bevy's AcesFitted).
fn aces(c: vec3<f32>) -> vec3<f32> {
    let i = mat3x3<f32>(vec3<f32>(0.59719, 0.07600, 0.02840), vec3<f32>(0.35458, 0.90834, 0.13383), vec3<f32>(0.04823, 0.01566, 0.83777));
    let o = mat3x3<f32>(vec3<f32>(1.60475, -0.10208, -0.00327), vec3<f32>(-0.53108, 1.10813, -0.07276), vec3<f32>(-0.07367, -0.00605, 1.07602));
    let v = i * c;
    let a = v * (v + 0.0245786) - 0.000090537;
    let b = v * (0.983729 * v + 0.4329510) + 0.238081;
    return clamp(o * (a / b), vec3<f32>(0.0), vec3<f32>(1.0));
}
// AgX (Troy Sobotka's), with Benjamin Wrensch's fitted curve.
fn agx(c: vec3<f32>) -> vec3<f32> {
    let i = mat3x3<f32>(vec3<f32>(0.842479062253094, 0.0423282422610123, 0.0423756549057051), vec3<f32>(0.0784335999999992, 0.878468636469772, 0.0784336), vec3<f32>(0.0792237451477643, 0.0791661274605434, 0.879142973793104));
    let o = mat3x3<f32>(vec3<f32>(1.19687900512017, -0.0528968517574562, -0.0529716355144438), vec3<f32>(-0.0980208811401368, 1.15190312990417, -0.0980434501171241), vec3<f32>(-0.0990297440797205, -0.0989611768448433, 1.15107367264116));
    var v = clamp((log2(max(i * c, vec3<f32>(1e-10))) + 12.47393) / 16.5, vec3<f32>(0.0), vec3<f32>(1.0));
    let v2 = v * v;
    let v4 = v2 * v2;
    v = 15.5 * v4 * v2 - 40.14 * v4 * v + 31.96 * v4 - 6.868 * v2 * v + 0.4298 * v2 + 0.1191 * v - 0.00232;
    return pow(max(o * v, vec3<f32>(0.0)), vec3<f32>(2.2));
}
// Smooth edges: FXAA (Timothy Lottes's, the short form). Where the light
// changes sharply, blend along the edge it finds, not across it.
fn fxaa(uv: vec2<f32>) -> vec3<f32> {
    let w = vec3<f32>(0.299, 0.587, 0.114);
    let m = tap(uv, vec2<f32>(0.0, 0.0));
    let nw = dot(min(tap(uv, vec2<f32>(-1.0, -1.0)), vec3<f32>(1.0)), w);
    let ne = dot(min(tap(uv, vec2<f32>(1.0, -1.0)), vec3<f32>(1.0)), w);
    let sw = dot(min(tap(uv, vec2<f32>(-1.0, 1.0)), vec3<f32>(1.0)), w);
    let se = dot(min(tap(uv, vec2<f32>(1.0, 1.0)), vec3<f32>(1.0)), w);
    let lm = dot(min(m, vec3<f32>(1.0)), w);
    let lo = min(lm, min(min(nw, ne), min(sw, se)));
    let hi = max(lm, max(max(nw, ne), max(sw, se)));
    var dir = vec2<f32>(-((nw + ne) - (sw + se)), (nw + sw) - (ne + se));
    let reduce = max((nw + ne + sw + se) * 0.25 * 0.125, 1.0 / 128.0);
    let k = 1.0 / (min(abs(dir.x), abs(dir.y)) + reduce);
    dir = clamp(dir * k, vec2<f32>(-8.0), vec2<f32>(8.0));
    let a = 0.5 * (tap(uv, dir * (1.0 / 3.0 - 0.5)) + tap(uv, dir * (2.0 / 3.0 - 0.5)));
    let b = a * 0.5 + 0.25 * (tap(uv, dir * -0.5) + tap(uv, dir * 0.5));
    let lb = dot(min(b, vec3<f32>(1.0)), w);
    return select(b, a, lb < lo || lb > hi);
}
// Colour grading (game.grade), after Bevy's: white balance (warmer is
// redder and less blue, tint is greener or more magenta, the brightness
// kept), saturation around each colour's own grey, contrast around middle
// grey in stops (so it doesn't clip), then gamma.
fn graded(c: vec3<f32>) -> vec3<f32> {
    let k = post.grade;
    var rgb = max(c, vec3<f32>(0.0));
    let before = luma(rgb);
    rgb = rgb * vec3<f32>(1.0 + 0.3 * k.z, 1.0 - 0.3 * k.w, 1.0 - 0.3 * k.z);
    rgb = rgb * (before / max(luma(rgb), 1e-5));
    let l = luma(rgb);
    rgb = max(vec3<f32>(l) + (rgb - vec3<f32>(l)) * k.x, vec3<f32>(0.0));
    rgb = 0.18 * pow(rgb / 0.18 + 1e-6, vec3<f32>(k.y));
    return pow(rgb, vec3<f32>(1.0 / post.flags.z));
}
@fragment fn show(i: V) -> @location(0) vec4<f32> {
    let c = textureSampleLevel(src, pick, i.uv, 0.0);
    let srgb = post.flags.x > 0.5;
    var rgb = c.rgb;
    if post.flags.y > 0.5 { rgb = fxaa(i.uv); }
    if !srgb { rgb = pow(max(rgb, vec3<f32>(0.0)), vec3<f32>(2.2)); }
    // The glow: the blurred levels added up, mixed in (Bevy's energy-conserving bloom).
    var g = textureSampleLevel(glow, pick, i.uv, 0.0).rgb / max(post.k.w, 1.0);
    if !srgb { g = pow(max(g, vec3<f32>(0.0)), vec3<f32>(2.2)); }
    rgb = mix(rgb, g, post.k.x);
    rgb = rgb * exp2(post.k.z);
    let mode = u32(post.k.y + 0.5);
    if mode == 1u { rgb = aces(rgb); }
    else if mode == 2u { rgb = agx(rgb); }
    else if mode == 3u { let l = luma(rgb); rgb = rgb / (1.0 + l); }
    rgb = graded(rgb);
    if !srgb { rgb = pow(max(rgb, vec3<f32>(0.0)), vec3<f32>(1.0 / 2.2)); }
    return vec4<f32>(rgb, c.a);
}
"#;

/// The picture of high range the 3D is drawn into, and bloom's.
const HDR: wgpu::TextureFormat = wgpu::TextureFormat::Rgba16Float;

/// What's drawn for bloom and the tonemap: the 3D's picture, the levels of
/// its glow (half its size, then halves), each level's view.
struct Hdr {
    size: (u32, u32),
    texture: wgpu::Texture,
    view: wgpu::TextureView,
    levels: Vec<wgpu::TextureView>,
}

const DEPTH: wgpu::TextureFormat = wgpu::TextureFormat::Depth32Float;

/// The pipeline and the pictures on the GPU: each run of triangles is drawn
/// with its image, and shapes with a white one.
struct Painter {
    pipeline: wgpu::RenderPipeline,
    /// For 3D: depth-tested, drawn before the 2D triangles.
    pipeline3: wgpu::RenderPipeline,
    /// The depth buffer, made again when the picture's size changes.
    depth: Option<((u32, u32), wgpu::TextureView)>,
    layout: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
    /// For 3D: pictures repeat (a material's `repeat`).
    sampler3: wgpu::Sampler,
    /// Whether it's the smooth one (game.filtering("smooth")).
    smooth3: bool,
    white: wgpu::BindGroup,
    /// Each image's bind group, texture and the version on the GPU (a
    /// video's picture changes: it is sent again when its version does),
    /// then its bind group for 3D.
    images: Vec<(wgpu::BindGroup, wgpu::Texture, u32, wgpu::BindGroup)>,
    /// Upload images as sRGB, so the GPU samples them linear.
    srgb: bool,
    /// The scene's lights (`game3d::uniform`), written each frame.
    scene: wgpu::Buffer,
    scene_group: wgpu::BindGroup,
    /// A normal map that leaves the surface as it is (straight out).
    flat: wgpu::BindGroup,
    /// The sun's shadow map, the pipeline that draws it, its view of the
    /// sun (a uniform) and the casters' corners.
    sun_map: wgpu::TextureView,
    sun_pipeline: wgpu::RenderPipeline,
    sun_view: wgpu::Buffer,
    /// Each layer of the sun's map (to draw into), each one's view's group,
    /// and how many layers this frame draws.
    sun_layers: Vec<wgpu::TextureView>,
    sun_groups: Vec<wgpu::BindGroup>,
    sun_count: usize,
    casters: Option<wgpu::Buffer>,
    /// Bloom and the tonemap: the 3D drawn in high range, the passes after
    /// it, their layouts, a smooth sampler and their settings (a uniform).
    pipeline3_hdr: wgpu::RenderPipeline,
    /// The same for see-through triangles: depth tested, not written.
    glass3: wgpu::RenderPipeline,
    glass3_hdr: wgpu::RenderPipeline,
    hdr: Option<Hdr>,
    post_layout: wgpu::BindGroupLayout,
    bloom_layout: wgpu::BindGroupLayout,
    down_first: wgpu::RenderPipeline,
    down: wgpu::RenderPipeline,
    up: wgpu::RenderPipeline,
    show: wgpu::RenderPipeline,
    smooth: wgpu::Sampler,
    post: wgpu::Buffer,
    /// A 1 by 1 picture for the glow when bloom is off.
    no_glow: wgpu::TextureView,
    /// Soft corners: the scene's layout and shadow sampler (its bind group is
    /// made again when they turn on or off or the size changes), the depth
    /// drawn first, the two passes, their layout and settings, and a white 1
    /// by 1 picture for when they're off.
    scene_layout: wgpu::BindGroupLayout,
    sun_pick: wgpu::Sampler,
    prepass3: wgpu::RenderPipeline,
    ao: Option<Ao>,
    ao_layout: wgpu::BindGroupLayout,
    ao_settings: wgpu::Buffer,
    occlude: wgpu::RenderPipeline,
    soften: wgpu::RenderPipeline,
    no_ao: wgpu::TextureView,
    /// The sizes of the occlusion and the bounced light the scene's bind
    /// groups read (nothing: white, black), once they're made.
    scene_reads: Option<(Option<(u32, u32)>, Option<(u32, u32)>, Option<usize>, Option<(u32, u32)>)>,
    /// Each 3D run's camera matrix, 256 bytes apart (read at its offset).
    cameras_layout: wgpu::BindGroupLayout,
    cameras: Option<(wgpu::Buffer, wgpu::BindGroup)>,
    /// Bounced light: what it's gathered into and evened out in (half size),
    /// its settings, its passes, and the scene's bind group that reads it.
    bounce: Option<Ao>,
    bounce_settings: wgpu::Buffer,
    gather: wgpu::RenderPipeline,
    spread: wgpu::RenderPipeline,
    spread_wide: wgpu::RenderPipeline,
    scene_bounce: Option<wgpu::BindGroup>,
    /// The panorama sky: its layout, its passes (to the screen, to the
    /// picture of high range), its settings, sampler, and this frame's group.
    sky_layout: wgpu::BindGroupLayout,
    sky_pipeline: wgpu::RenderPipeline,
    sky_pipeline_hdr: wgpu::RenderPipeline,
    sky_settings: wgpu::Buffer,
    sky_pick: wgpu::Sampler,
    sky_group: Option<wgpu::BindGroup>,
    /// The sky picture the scene groups reflect, by its image.
    sky_view: Option<(usize, wgpu::TextureView)>,
    /// The lamps' shadows: all their faces (to read), each face (to draw
    /// into), the shader's settings, each face's view and its group, and
    /// how many faces this frame draws.
    lamp_map: wgpu::TextureView,
    lamp_faces: Vec<wgpu::TextureView>,
    lamp_settings: wgpu::Buffer,
    lamp_views: wgpu::Buffer,
    lamp_groups: Vec<wgpu::BindGroup>,
    lamp_count: usize,
    /// The added lights' shadows, as the lamps'.
    light_map: wgpu::TextureView,
    light_layers: Vec<wgpu::TextureView>,
    light_settings: wgpu::Buffer,
    light_views: wgpu::Buffer,
    light_groups: Vec<wgpu::BindGroup>,
    light_count: usize,
    /// What's behind glass: its size, the copy of the solid 3D, its view.
    behind: Option<((u32, u32), wgpu::Texture, wgpu::TextureView)>,
    /// The runs a pass draws (from, to), when it's split around the copy.
    only: std::cell::Cell<(usize, usize)>,
    /// The reflection probe (made when one is first placed), the face a
    /// pass draws (its camera in place of the runs'), its passes.
    probe: Option<Probe>,
    probe_face: std::cell::Cell<Option<u32>>,
    probe_layout: wgpu::BindGroupLayout,
    probe_pipeline: wgpu::RenderPipeline,
}

/// Put `rgba` into all of `texture`, and its smaller copies (mipmaps) into
/// its other levels.
fn write(queue: &wgpu::Queue, texture: &wgpu::Texture, w: u32, h: u32, rgba: &[u8]) {
    let srgb = texture.format() == wgpu::TextureFormat::Rgba8UnormSrgb;
    let mut level = std::borrow::Cow::Borrowed(rgba);
    let (mut lw, mut lh) = (w, h);
    for mip in 0..texture.mip_level_count() {
        queue.write_texture(
            wgpu::TexelCopyTextureInfo { texture, mip_level: mip, origin: wgpu::Origin3d::ZERO, aspect: wgpu::TextureAspect::All },
            &level,
            wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(lw * 4), rows_per_image: Some(lh) },
            wgpu::Extent3d { width: lw, height: lh, depth_or_array_layers: 1 },
        );
        if mip + 1 < texture.mip_level_count() {
            let (next, nw, nh) = halve(&level, lw, lh, srgb);
            level = std::borrow::Cow::Owned(next);
            (lw, lh) = (nw, nh);
        }
    }
}

/// How many levels a 3D picture's mipmaps have: down to one pixel.
fn mip_levels(w: u32, h: u32) -> u32 {
    32 - w.max(h).max(1).leading_zeros()
}

/// A picture at half its size (each side at least one pixel): each pixel the
/// mean of the two by two under it, in linear light for an sRGB picture, its
/// colours weighed by how opaque they are, so a cut-out's edge doesn't darken.
fn halve(rgba: &[u8], w: u32, h: u32, srgb: bool) -> (Vec<u8>, u32, u32) {
    let (nw, nh) = ((w / 2).max(1), (h / 2).max(1));
    let to_lin = |c: u8| {
        let c = c as f32 / 255.0;
        if !srgb { c } else if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) }
    };
    let to_byte = |c: f32| {
        let c = c.clamp(0.0, 1.0);
        let c = if !srgb { c } else if c <= 0.0031308 { c * 12.92 } else { 1.055 * c.powf(1.0 / 2.4) - 0.055 };
        (c * 255.0 + 0.5) as u8
    };
    let mut out = vec![0u8; (nw * nh * 4) as usize];
    for y in 0..nh {
        for x in 0..nw {
            let mut sum = [0.0f32; 3];
            let mut alpha = 0.0f32;
            let mut n = 0.0f32;
            for (dx, dy) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                let (sx, sy) = ((x * 2 + dx).min(w - 1), (y * 2 + dy).min(h - 1));
                let i = ((sy * w + sx) * 4) as usize;
                let a = rgba[i + 3] as f32 / 255.0;
                for ch in 0..3 {
                    sum[ch] += to_lin(rgba[i + ch]) * a;
                }
                alpha += a;
                n += 1.0;
            }
            let o = ((y * nw + x) * 4) as usize;
            for ch in 0..3 {
                out[o + ch] = to_byte(if alpha > 0.0 { sum[ch] / alpha } else { 0.0 });
            }
            out[o + 3] = (alpha / n * 255.0 + 0.5) as u8;
        }
    }
    (out, nw, nh)
}

impl Painter {
    fn new(device: &wgpu::Device, queue: &wgpu::Queue, format: wgpu::TextureFormat, srgb: bool) -> Painter {
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("elysium game"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });
        // Nearest: pixel art stays crisp when scaled, on every target (and
        // the full picture, not its smaller copies).
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor { lod_max_clamp: 0.0, ..Default::default() });
        let sampler3 = sampler3(device, false);
        let scene_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("elysium scene"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: false, min_binding_size: None },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture { sample_type: wgpu::TextureSampleType::Depth, view_dimension: wgpu::TextureViewDimension::D2Array, multisampled: false },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Comparison),
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 3,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture { sample_type: wgpu::TextureSampleType::Float { filterable: false }, view_dimension: wgpu::TextureViewDimension::D2, multisampled: false },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 4,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture { sample_type: wgpu::TextureSampleType::Float { filterable: false }, view_dimension: wgpu::TextureViewDimension::D2, multisampled: false },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 5,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture { sample_type: wgpu::TextureSampleType::Float { filterable: true }, view_dimension: wgpu::TextureViewDimension::D2, multisampled: false },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry { binding: 6, visibility: wgpu::ShaderStages::FRAGMENT, ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering), count: None },
                wgpu::BindGroupLayoutEntry { binding: 7, visibility: wgpu::ShaderStages::FRAGMENT, ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: false, min_binding_size: None }, count: None },
                wgpu::BindGroupLayoutEntry { binding: 8, visibility: wgpu::ShaderStages::FRAGMENT, ty: wgpu::BindingType::Texture { sample_type: wgpu::TextureSampleType::Depth, view_dimension: wgpu::TextureViewDimension::D2Array, multisampled: false }, count: None },
                wgpu::BindGroupLayoutEntry { binding: 9, visibility: wgpu::ShaderStages::FRAGMENT, ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: false, min_binding_size: None }, count: None },
                wgpu::BindGroupLayoutEntry { binding: 10, visibility: wgpu::ShaderStages::FRAGMENT, ty: wgpu::BindingType::Texture { sample_type: wgpu::TextureSampleType::Depth, view_dimension: wgpu::TextureViewDimension::D2Array, multisampled: false }, count: None },
                wgpu::BindGroupLayoutEntry { binding: 11, visibility: wgpu::ShaderStages::FRAGMENT, ty: wgpu::BindingType::Texture { sample_type: wgpu::TextureSampleType::Float { filterable: true }, view_dimension: wgpu::TextureViewDimension::D2, multisampled: false }, count: None },
                wgpu::BindGroupLayoutEntry { binding: 12, visibility: wgpu::ShaderStages::FRAGMENT, ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering), count: None },
            ],
        });
        let map = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("elysium sun shadows"),
            size: wgpu::Extent3d { width: crate::game3d::SHADOW_MAP, height: crate::game3d::SHADOW_MAP, depth_or_array_layers: 3 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: DEPTH,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
            texture_binding_view_dimension: None,
        });
        // Three layers: the map over everything, then the near cascades.
        let sun_map = map.create_view(&wgpu::TextureViewDescriptor { dimension: Some(wgpu::TextureViewDimension::D2Array), ..Default::default() });
        let sun_layers: Vec<wgpu::TextureView> = (0..3)
            .map(|i| map.create_view(&wgpu::TextureViewDescriptor { dimension: Some(wgpu::TextureViewDimension::D2), base_array_layer: i, array_layer_count: Some(1), ..Default::default() }))
            .collect();
        // Compared in the shader: a point is lit where it's no deeper than the map.
        let sun_pick = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("elysium sun shadows"),
            compare: Some(wgpu::CompareFunction::LessEqual),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let sun_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("elysium sun"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX,
                ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: false, min_binding_size: None },
                count: None,
            }],
        });
        let sun_view = device.create_buffer(&wgpu::BufferDescriptor { label: Some("elysium sun"), size: 3 * 256, usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false });
        let sun_groups: Vec<wgpu::BindGroup> = (0..3u64)
            .map(|i| device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("elysium sun"),
                layout: &sun_layout,
                entries: &[wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding { buffer: &sun_view, offset: i * 256, size: wgpu::BufferSize::new(64) }) }],
            }))
            .collect();
        let sun_pipeline = shadow_pipeline(device, &sun_layout);
        let tex = |binding: u32| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Texture { sample_type: wgpu::TextureSampleType::Float { filterable: true }, view_dimension: wgpu::TextureViewDimension::D2, multisampled: false },
            count: None,
        };
        let pick = wgpu::BindGroupLayoutEntry { binding: 1, visibility: wgpu::ShaderStages::FRAGMENT, ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering), count: None };
        let bloom_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor { label: Some("elysium bloom"), entries: &[tex(0), pick] });
        let post_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("elysium post"),
            entries: &[
                tex(0),
                pick,
                tex(2),
                wgpu::BindGroupLayoutEntry {
                    binding: 3,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: false, min_binding_size: None },
                    count: None,
                },
            ],
        });
        let post_module = device.create_shader_module(wgpu::ShaderModuleDescriptor { label: Some("elysium post"), source: wgpu::ShaderSource::Wgsl(POST_SHADER.into()) });
        let down_first = post_pipeline(device, &post_module, &bloom_layout, "down_first", HDR, None, false);
        let down = post_pipeline(device, &post_module, &bloom_layout, "down", HDR, None, false);
        let add = wgpu::BlendState { color: wgpu::BlendComponent { src_factor: wgpu::BlendFactor::One, dst_factor: wgpu::BlendFactor::One, operation: wgpu::BlendOperation::Add }, alpha: wgpu::BlendComponent::REPLACE };
        let up = post_pipeline(device, &post_module, &bloom_layout, "up", HDR, Some(add), false);
        let show = post_pipeline(device, &post_module, &post_layout, "show", format, None, true);
        let smooth = device.create_sampler(&wgpu::SamplerDescriptor { label: Some("elysium post"), mag_filter: wgpu::FilterMode::Linear, min_filter: wgpu::FilterMode::Linear, ..Default::default() });
        let post = device.create_buffer(&wgpu::BufferDescriptor { label: Some("elysium post"), size: 48, usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false });
        let no_glow = device
            .create_texture(&wgpu::TextureDescriptor {
                label: Some("elysium no glow"),
                size: wgpu::Extent3d { width: 1, height: 1, depth_or_array_layers: 1 },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: HDR,
                usage: wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
                texture_binding_view_dimension: None,
            })
            .create_view(&wgpu::TextureViewDescriptor::default());
        let scene = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("elysium scene"),
            size: (crate::game3d::UNIFORM * 4) as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let one = |format: wgpu::TextureFormat| {
            device.create_texture(&wgpu::TextureDescriptor {
                label: Some("elysium no occlusion"),
                size: wgpu::Extent3d { width: 1, height: 1, depth_or_array_layers: 1 },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format,
                usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                view_formats: &[],
                texture_binding_view_dimension: None,
            })
        };
        let white_ao = one(AO);
        queue.write_texture(
            wgpu::TexelCopyTextureInfo { texture: &white_ao, mip_level: 0, origin: wgpu::Origin3d::ZERO, aspect: wgpu::TextureAspect::All },
            &[255],
            wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(1), rows_per_image: Some(1) },
            wgpu::Extent3d { width: 1, height: 1, depth_or_array_layers: 1 },
        );
        let no_ao = white_ao.create_view(&wgpu::TextureViewDescriptor::default());
        // Smooth, all the way round, not past straight up or down; its
        // smaller copies blur a rough surface's reflection.
        let sky_pick = device.create_sampler(&wgpu::SamplerDescriptor { label: Some("elysium sky"), address_mode_u: wgpu::AddressMode::Repeat, mag_filter: wgpu::FilterMode::Linear, min_filter: wgpu::FilterMode::Linear, mipmap_filter: wgpu::MipmapFilterMode::Linear, ..Default::default() });
        // The lamps' shadow maps: six faces for each, as layers of one picture.
        let lamp_maps = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("elysium lamp shadows"),
            size: wgpu::Extent3d { width: crate::game3d::LAMP_MAP, height: crate::game3d::LAMP_MAP, depth_or_array_layers: (crate::game3d::LAMP_SHADOWS * 6) as u32 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: DEPTH,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
            texture_binding_view_dimension: None,
        });
        let lamp_map = lamp_maps.create_view(&wgpu::TextureViewDescriptor { dimension: Some(wgpu::TextureViewDimension::D2Array), ..Default::default() });
        let lamp_faces: Vec<wgpu::TextureView> = (0..crate::game3d::LAMP_SHADOWS as u32 * 6)
            .map(|i| lamp_maps.create_view(&wgpu::TextureViewDescriptor { dimension: Some(wgpu::TextureViewDimension::D2), base_array_layer: i, array_layer_count: Some(1), ..Default::default() }))
            .collect();
        let lamp_settings = device.create_buffer(&wgpu::BufferDescriptor { label: Some("elysium lamp shadows"), size: 16 + 24 * 64, usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false });
        let lamp_views = device.create_buffer(&wgpu::BufferDescriptor { label: Some("elysium lamp views"), size: 24 * 256, usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false });
        let lamp_groups: Vec<wgpu::BindGroup> = (0..24u64)
            .map(|i| device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("elysium lamp view"),
                layout: &sun_layout,
                entries: &[wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding { buffer: &lamp_views, offset: i * 256, size: wgpu::BufferSize::new(64) }) }],
            }))
            .collect();
        // The added lights' shadow maps, as layers of one picture.
        let light_maps = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("elysium light shadows"),
            size: wgpu::Extent3d { width: crate::game3d::SHADOW_MAP, height: crate::game3d::SHADOW_MAP, depth_or_array_layers: crate::game3d::LIGHT_SHADOWS as u32 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: DEPTH,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
            texture_binding_view_dimension: None,
        });
        let light_map = light_maps.create_view(&wgpu::TextureViewDescriptor { dimension: Some(wgpu::TextureViewDimension::D2Array), ..Default::default() });
        let light_layers: Vec<wgpu::TextureView> = (0..crate::game3d::LIGHT_SHADOWS as u32)
            .map(|i| light_maps.create_view(&wgpu::TextureViewDescriptor { dimension: Some(wgpu::TextureViewDimension::D2), base_array_layer: i, array_layer_count: Some(1), ..Default::default() }))
            .collect();
        let light_settings = device.create_buffer(&wgpu::BufferDescriptor { label: Some("elysium light shadows"), size: 16 + 2 * 64, usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false });
        let light_views = device.create_buffer(&wgpu::BufferDescriptor { label: Some("elysium light views"), size: 2 * 256, usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false });
        let light_groups: Vec<wgpu::BindGroup> = (0..2u64)
            .map(|i| device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("elysium light view"),
                layout: &sun_layout,
                entries: &[wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding { buffer: &light_views, offset: i * 256, size: wgpu::BufferSize::new(64) }) }],
            }))
            .collect();
        let scene_group = scene_bind(device, &scene_layout, &scene, &sun_map, &sun_pick, &no_ao, &no_glow, (&no_glow, &sky_pick), (&lamp_settings, &lamp_map), (&light_settings, &light_map), (&no_glow, &sky_pick));
        let ao_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("elysium occlusion"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture { sample_type: wgpu::TextureSampleType::Depth, view_dimension: wgpu::TextureViewDimension::D2, multisampled: false },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: false, min_binding_size: None },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture { sample_type: wgpu::TextureSampleType::Float { filterable: false }, view_dimension: wgpu::TextureViewDimension::D2, multisampled: false },
                    count: None,
                },
            ],
        });
        let ao_module = device.create_shader_module(wgpu::ShaderModuleDescriptor { label: Some("elysium occlusion"), source: wgpu::ShaderSource::Wgsl(AO_SHADER.into()) });
        let occlude = post_pipeline(device, &ao_module, &ao_layout, "occlude", AO, None, false);
        let soften = post_pipeline(device, &ao_module, &ao_layout, "soften", AO, None, false);
        let gather = post_pipeline(device, &ao_module, &ao_layout, "gather", HDR, None, false);
        let spread = post_pipeline(device, &ao_module, &ao_layout, "spread", HDR, None, false);
        let spread_wide = post_pipeline(device, &ao_module, &ao_layout, "spread_wide", HDR, None, false);
        let sky_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("elysium sky"),
            entries: &[
                wgpu::BindGroupLayoutEntry { binding: 0, visibility: wgpu::ShaderStages::FRAGMENT, ty: wgpu::BindingType::Texture { sample_type: wgpu::TextureSampleType::Float { filterable: true }, view_dimension: wgpu::TextureViewDimension::D2, multisampled: false }, count: None },
                wgpu::BindGroupLayoutEntry { binding: 1, visibility: wgpu::ShaderStages::FRAGMENT, ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering), count: None },
                wgpu::BindGroupLayoutEntry { binding: 2, visibility: wgpu::ShaderStages::FRAGMENT, ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: false, min_binding_size: None }, count: None },
            ],
        });
        let probe_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("elysium probe"),
            entries: &[
                wgpu::BindGroupLayoutEntry { binding: 0, visibility: wgpu::ShaderStages::FRAGMENT, ty: wgpu::BindingType::Texture { sample_type: wgpu::TextureSampleType::Float { filterable: true }, view_dimension: wgpu::TextureViewDimension::D2Array, multisampled: false }, count: None },
                wgpu::BindGroupLayoutEntry { binding: 1, visibility: wgpu::ShaderStages::FRAGMENT, ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering), count: None },
                wgpu::BindGroupLayoutEntry { binding: 2, visibility: wgpu::ShaderStages::FRAGMENT, ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: false, min_binding_size: None }, count: None },
            ],
        });
        let probe_module = device.create_shader_module(wgpu::ShaderModuleDescriptor { label: Some("elysium probe"), source: wgpu::ShaderSource::Wgsl(PROBE_SHADER.into()) });
        let probe_pipeline = post_pipeline(device, &probe_module, &probe_layout, "unwrap", HDR, None, false);
        let sky_module = device.create_shader_module(wgpu::ShaderModuleDescriptor { label: Some("elysium sky"), source: wgpu::ShaderSource::Wgsl(SKY_SHADER.into()) });
        let sky_pipeline = post_pipeline(device, &sky_module, &sky_layout, "sky", format, None, true);
        let sky_pipeline_hdr = post_pipeline(device, &sky_module, &sky_layout, "sky", HDR, None, true);
        let sky_settings = device.create_buffer(&wgpu::BufferDescriptor { label: Some("elysium sky"), size: 44 * 4, usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false });
        let bounce_settings = device.create_buffer(&wgpu::BufferDescriptor { label: Some("elysium bounce"), size: 44 * 4, usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false });
        let ao_settings = device.create_buffer(&wgpu::BufferDescriptor { label: Some("elysium occlusion"), size: 44 * 4, usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false });
        let cameras_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("elysium cameras"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: true, min_binding_size: std::num::NonZeroU64::new(80) },
                count: None,
            }],
        });
        let prepass3 = depth_pipeline3(device, &cameras_layout);
        let mut p = Painter { pipeline: pipeline(device, format, &layout), pipeline3: pipeline3(device, format, &layout, &scene_layout, &cameras_layout, false), pipeline3_hdr: pipeline3(device, HDR, &layout, &scene_layout, &cameras_layout, false), glass3: pipeline3(device, format, &layout, &scene_layout, &cameras_layout, true), glass3_hdr: pipeline3(device, HDR, &layout, &scene_layout, &cameras_layout, true), depth: None, white: dummy(device, &layout, &sampler), flat: dummy(device, &layout, &sampler), layout, sampler, sampler3, smooth3: false, images: Vec::new(), srgb, scene, scene_group, sun_map, sun_pipeline, sun_view, sun_layers, sun_groups, sun_count: 0, casters: None, hdr: None, post_layout, bloom_layout, down_first, down, up, show, smooth, post, no_glow, scene_layout, sun_pick, prepass3, ao: None, ao_layout, ao_settings, occlude, soften, no_ao, scene_reads: None, cameras_layout, cameras: None, bounce: None, bounce_settings, gather, spread, spread_wide, scene_bounce: None, sky_layout, sky_pipeline, sky_pipeline_hdr, sky_settings, sky_pick, sky_group: None, sky_view: None, lamp_map, lamp_faces, lamp_settings, lamp_views, lamp_groups, lamp_count: 0, light_map, light_layers, light_settings, light_views, light_groups, light_count: 0, behind: None, only: std::cell::Cell::new((0, usize::MAX)), probe: None, probe_face: std::cell::Cell::new(None), probe_layout, probe_pipeline };
        p.white = p.upload(device, queue, 1, 1, &[255, 255, 255, 255]).0;
        p.flat = p.upload(device, queue, 1, 1, &[128, 128, 255, 255]).2;
        p
    }

    fn upload(&self, device: &wgpu::Device, queue: &wgpu::Queue, w: u32, h: u32, rgba: &[u8]) -> (wgpu::BindGroup, wgpu::Texture, wgpu::BindGroup) {
        let size = wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 };
        // A browser video's picture is copied in by the GPU (`fill`).
        let external = rgba.is_empty();
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("elysium image"),
            size,
            // A video's picture has one level (the GPU copies it in each frame).
            mip_level_count: if external { 1 } else { mip_levels(w, h) },
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: if self.srgb { wgpu::TextureFormat::Rgba8UnormSrgb } else { wgpu::TextureFormat::Rgba8Unorm },
            usage: if external {
                wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST | wgpu::TextureUsages::RENDER_ATTACHMENT
            } else {
                wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST
            },
            view_formats: &[],
            texture_binding_view_dimension: None,
        });
        if !external {
            write(queue, &texture, w, h, rgba);
        }
        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        (group(device, &self.layout, &view, &self.sampler), texture, group(device, &self.layout, &view, &self.sampler3))
    }

    /// Put the images loaded since last time on the GPU, and this frame's lights.
    fn sync(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, size: (u32, u32)) -> u32 {
        let u = crate::game3d::uniform(self.srgb);
        queue.write_buffer(&self.scene, 0, as_bytes(&u));
        // Bloom and the tonemap's settings, with how many levels the glow has.
        let (k, _) = crate::game3d::post();
        let g = crate::game3d::grade();
        let post = [k[0], k[1], k[2], bloom_levels(size) as f32, if self.srgb { 1.0 } else { 0.0 }, k[3], g[4], 0.0, g[0], g[1], g[2], g[3]];
        queue.write_buffer(&self.post, 0, as_bytes(&post));
        // The sun's shadow map: its view, and the corners that cast.
        let casters = crate::game3d::sun_casters();
        let views = crate::game3d::sun_views();
        self.sun_count = views.len().min(3);
        if !casters.is_empty() {
            for (i, m) in views.iter().take(3).enumerate() {
                queue.write_buffer(&self.sun_view, (i * 256) as u64, as_bytes(m));
            }
            let bytes = as_bytes(&casters);
            if self.casters.as_ref().map_or(true, |b| b.size() < bytes.len() as u64) {
                self.casters = Some(device.create_buffer(&wgpu::BufferDescriptor {
                    label: Some("elysium casters"),
                    size: (bytes.len() as u64).next_power_of_two(),
                    usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                    mapped_at_creation: false,
                }));
            }
            queue.write_buffer(self.casters.as_ref().unwrap(), 0, bytes);
        }
        // The lamps' shadow views (none when shadows are off).
        let views = crate::game3d::lamp_views();
        let mut settings = vec![0.0f32; 4 + 24 * 16];
        settings[0] = (views.len() / 6) as f32;
        for (i, m) in views.iter().enumerate() {
            settings[4 + i * 16..4 + i * 16 + 16].copy_from_slice(m);
            queue.write_buffer(&self.lamp_views, (i * 256) as u64, as_bytes(m));
        }
        queue.write_buffer(&self.lamp_settings, 0, as_bytes(&settings));
        self.lamp_count = views.len();
        // The added lights' shadow views.
        let views = crate::game3d::light_views();
        let mut settings = [0.0f32; 4 + 2 * 16];
        settings[0] = views.len() as f32;
        for (i, (m, bias)) in views.iter().enumerate() {
            settings[1 + i] = *bias;
            settings[4 + i * 16..4 + i * 16 + 16].copy_from_slice(m);
            queue.write_buffer(&self.light_views, (i * 256) as u64, as_bytes(m));
        }
        queue.write_buffer(&self.light_settings, 0, as_bytes(&settings));
        self.light_count = views.len();
        if let Some(k) = crate::game3d::occlusion() {
            queue.write_buffer(&self.ao_settings, 0, as_bytes(&k));
        }
        if let Some(k) = crate::game3d::bounce() {
            queue.write_buffer(&self.bounce_settings, 0, as_bytes(&k));
        }
        // Each 3D run's camera matrix, 256 bytes apart (as dynamic offsets need).
        let mats: Vec<[f32; 16]> = STATE.with(|s| s.borrow().mats3.clone());
        if !mats.is_empty() {
            let mut data = vec![0.0f32; mats.len() * 64];
            for (k, m) in mats.iter().enumerate() {
                data[k * 64..k * 64 + 16].copy_from_slice(m);
            }
            let need = (data.len() * 4) as u64;
            if self.cameras.as_ref().map_or(true, |(b, _)| b.size() < need) {
                let buffer = device.create_buffer(&wgpu::BufferDescriptor { label: Some("elysium cameras"), size: need.next_power_of_two().max(256), usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false });
                let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some("elysium cameras"),
                    layout: &self.cameras_layout,
                    entries: &[wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding { buffer: &buffer, offset: 0, size: std::num::NonZeroU64::new(80) }) }],
                });
                self.cameras = Some((buffer, group));
            }
            queue.write_buffer(&self.cameras.as_ref().unwrap().0, 0, as_bytes(&data));
        }
        let corners = (casters.len() / 3) as u32;
        STATE.with(|s| {
            let s = s.borrow();
            for (id, (on_gpu, image)) in self.images.iter_mut().zip(s.images.iter()).enumerate() {
                if on_gpu.2 != image.version {
                    fill(queue, &on_gpu.1, id, image);
                    on_gpu.2 = image.version;
                }
            }
            for id in self.images.len()..s.images.len() {
                let image = &s.images[id];
                let (g, t, g3) = self.upload(device, queue, image.width, image.height, &image.rgba);
                if image.rgba.is_empty() {
                    fill(queue, &t, id, image);
                }
                self.images.push((g, t, image.version, g3));
            }
        });
        // Smooth pictures in 3D (game.filtering): a new sampler, and each
        // picture's 3D group made again with it.
        let smooth = crate::game3d::smooth_filtering();
        if smooth != self.smooth3 {
            self.sampler3 = sampler3(device, smooth);
            for (_, texture, _, g3) in self.images.iter_mut() {
                let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
                *g3 = group(device, &self.layout, &view, &self.sampler3);
            }
            self.smooth3 = smooth;
        }
        // The scene groups reflect the sky picture (made again when it changes).
        let sky_id = crate::game3d::sky().map(|(id, _)| id).filter(|&id| id < self.images.len());
        // A reflection probe's panorama goes in the sky picture's place.
        let probe_at = crate::game3d::probe();
        if probe_at.is_some() && self.probe.is_none() {
            self.probe = Some(self.make_probe(device));
        }
        let sky_id = if probe_at.is_some() { Some(usize::MAX) } else { sky_id };
        if self.sky_view.as_ref().map(|s| s.0) != sky_id {
            self.sky_view = sky_id.map(|id| {
                let t = if id == usize::MAX { &self.probe.as_ref().unwrap().map } else { &self.images[id].1 };
                (id, t.create_view(&wgpu::TextureViewDescriptor::default()))
            });
        }
        if let (Some(at), Some(probe)) = (probe_at, self.probe.as_ref()) {
            let views = crate::game3d::cube_views(at, 0.05, 200.0);
            let mut cams = vec![0.0f32; 6 * 64];
            let mut settings = vec![0.0f32; 6 * 16 + 4];
            for (k, m) in views.iter().enumerate() {
                cams[k * 64..k * 64 + 16].copy_from_slice(m);
                cams[k * 64 + 16..k * 64 + 19].copy_from_slice(&at);
                cams[k * 64 + 19] = 1.0;
                settings[k * 16..k * 16 + 16].copy_from_slice(m);
            }
            settings[96..99].copy_from_slice(&at);
            queue.write_buffer(&probe.cameras, 0, as_bytes(&cams));
            queue.write_buffer(&probe.settings, 0, as_bytes(&settings));
        }
        self.sky_group = crate::game3d::sky().and_then(|(id, k)| {
            let (_, texture, _, _) = self.images.get(id)?;
            queue.write_buffer(&self.sky_settings, 0, as_bytes(&k));
            let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
            Some(device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("elysium sky"),
                layout: &self.sky_layout,
                entries: &[
                    wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&view) },
                    wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(&self.sky_pick) },
                    wgpu::BindGroupEntry { binding: 2, resource: self.sky_settings.as_entire_binding() },
                ],
            }))
        });
        corners
    }

    /// The 3D runs (each with its picture, normal map and viewport) into `pass`.
    #[allow(clippy::too_many_arguments)]
    /// A reflection probe's faces, panorama and cameras.
    fn make_probe(&self, device: &wgpu::Device) -> Probe {
        let texture = |label: &str, w: u32, h: u32, layers: u32, mips: u32, format: wgpu::TextureFormat, array: bool| {
            device.create_texture(&wgpu::TextureDescriptor {
                label: Some(label),
                size: wgpu::Extent3d { width: w, height: h, depth_or_array_layers: layers },
                mip_level_count: mips,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
                // Six layers would be read as a cube otherwise (compatibility mode).
                texture_binding_view_dimension: if array { Some(wgpu::TextureViewDimension::D2Array) } else { None },
            })
        };
        let faces_tex = texture("elysium probe faces", PROBE_FACE, PROBE_FACE, 6, 1, HDR, true);
        let faces = (0..6).map(|k| faces_tex.create_view(&wgpu::TextureViewDescriptor { dimension: Some(wgpu::TextureViewDimension::D2), base_array_layer: k, array_layer_count: Some(1), ..Default::default() })).collect();
        let all_faces = faces_tex.create_view(&wgpu::TextureViewDescriptor { dimension: Some(wgpu::TextureViewDimension::D2Array), ..Default::default() });
        let depth = texture("elysium probe depth", PROBE_FACE, PROBE_FACE, 1, 1, DEPTH, false).create_view(&wgpu::TextureViewDescriptor::default());
        let n = mip_levels(PROBE_MAP.0, PROBE_MAP.1);
        let map = texture("elysium probe", PROBE_MAP.0, PROBE_MAP.1, 1, n, HDR, false);
        let levels = (0..n).map(|k| map.create_view(&wgpu::TextureViewDescriptor { base_mip_level: k, mip_level_count: Some(1), ..Default::default() })).collect();
        let cameras = device.create_buffer(&wgpu::BufferDescriptor { label: Some("elysium probe cameras"), size: 6 * 256, usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false });
        let camera_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("elysium probe cameras"),
            layout: &self.cameras_layout,
            entries: &[wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding { buffer: &cameras, offset: 0, size: std::num::NonZeroU64::new(80) }) }],
        });
        let settings = device.create_buffer(&wgpu::BufferDescriptor { label: Some("elysium probe"), size: (6 * 16 + 4) * 4, usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false });
        let unwrap_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("elysium probe"),
            layout: &self.probe_layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&all_faces) },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(&self.smooth) },
                wgpu::BindGroupEntry { binding: 2, resource: settings.as_entire_binding() },
            ],
        });
        Probe { faces, depth, map, levels, cameras, camera_group, settings, unwrap_group }
    }

    /// The reflection probe: the solid 3D seen from it into its six faces
    /// (lit by its panorama from the frame before, so light bounces in
    /// over a few frames), unwrapped into its panorama, then that halved
    /// level by level for rough surfaces.
    #[allow(clippy::too_many_arguments)]
    fn probe_passes(&self, device: &wgpu::Device, encoder: &mut wgpu::CommandEncoder, buffer: &wgpu::Buffer, runs3: &[(usize, i32, [f32; 4], i32)], count: usize, count3: usize, clear: wgpu::Color) {
        let Some(probe) = self.probe.as_ref() else { return };
        if count3 == 0 || crate::game3d::probe().is_none() {
            return;
        }
        let last = probe.map.create_view(&wgpu::TextureViewDescriptor::default());
        let group = scene_bind(device, &self.scene_layout, &self.scene, &self.sun_map, &self.sun_pick, &self.no_ao, &self.no_glow, (&last, &self.sky_pick), (&self.lamp_settings, &self.lamp_map), (&self.light_settings, &self.light_map), (&self.no_glow, &self.sky_pick));
        let solid = STATE.with(|s| s.borrow().glass_from).unwrap_or(usize::MAX);
        self.only.set((0, solid));
        for face in 0..6u32 {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("elysium probe face"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment { view: &probe.faces[face as usize], depth_slice: None, resolve_target: None, ops: wgpu::Operations { load: wgpu::LoadOp::Clear(clear), store: wgpu::StoreOp::Store } })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment { view: &probe.depth, depth_ops: Some(wgpu::Operations { load: wgpu::LoadOp::Clear(1.0), store: wgpu::StoreOp::Discard }), stencil_ops: None }),
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            self.probe_face.set(Some(face));
            self.runs3(&mut pass, &self.pipeline3_hdr, Some(&group), buffer, runs3, count, count3, (PROBE_FACE, PROBE_FACE), (0.0, 0.0));
        }
        self.probe_face.set(None);
        self.only.set((0, usize::MAX));
        let over = |encoder: &mut wgpu::CommandEncoder, pipeline: &wgpu::RenderPipeline, group: &wgpu::BindGroup, to: &wgpu::TextureView| {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("elysium probe"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment { view: to, depth_slice: None, resolve_target: None, ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::BLACK), store: wgpu::StoreOp::Store } })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            pass.set_pipeline(pipeline);
            pass.set_bind_group(0, group, &[]);
            pass.draw(0..3, 0..1);
        };
        over(encoder, &self.probe_pipeline, &probe.unwrap_group, &probe.levels[0]);
        for k in 1..probe.levels.len() {
            let g = device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("elysium probe level"),
                layout: &self.bloom_layout,
                entries: &[wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&probe.levels[k - 1]) }, wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(&self.smooth) }],
            });
            over(encoder, &self.down, &g, &probe.levels[k]);
        }
    }

    fn draw3(&self, pass: &mut wgpu::RenderPass<'_>, pipeline: &wgpu::RenderPipeline, buffer: &wgpu::Buffer, runs3: &[(usize, i32, [f32; 4], i32)], count: usize, count3: usize, size: (u32, u32), game: (f64, f64)) {
        self.runs3(pass, pipeline, Some(&self.scene_group), buffer, runs3, count, count3, size, game);
    }

    /// The 3D runs into `pass`, with their pictures and the scene's lights
    /// in `lit` (or only their depth, for soft corners).
    #[allow(clippy::too_many_arguments)]
    fn runs3(&self, pass: &mut wgpu::RenderPass<'_>, pipeline: &wgpu::RenderPipeline, lit: Option<&wgpu::BindGroup>, buffer: &wgpu::Buffer, runs3: &[(usize, i32, [f32; 4], i32)], count: usize, count3: usize, size: (u32, u32), game: (f64, f64)) {
        if count3 > 0 {
            // The 3D corners follow the 2D ones, with their own size.
            pass.set_vertex_buffer(0, buffer.slice((count * STRIDE * 4) as u64..));
            pass.set_pipeline(pipeline);
            if let Some(scene) = lit {
                pass.set_bind_group(1, scene, &[]);
            }
            let glass_from = STATE.with(|s| s.borrow().glass_from).unwrap_or(usize::MAX);
            let (from, to) = self.only.get();
            for (i, &(start, id, vp, normal)) in runs3.iter().enumerate() {
                if i < from || i >= to {
                    continue;
                }
                let end = runs3.get(i + 1).map_or(count3, |r| r.0);
                // See-through runs come last: blended, not hiding what's
                // behind them (and left out of the depth for soft corners).
                let pipe = if i < glass_from {
                    pipeline
                } else if std::ptr::eq(pipeline, &self.pipeline3) {
                    &self.glass3
                } else if std::ptr::eq(pipeline, &self.pipeline3_hdr) {
                    &self.glass3_hdr
                } else {
                    break;
                };
                if i == glass_from || i == from {
                    pass.set_pipeline(pipe);
                }
                let g = if id < 0 { &self.white } else { &self.images[id as usize].3 };
                let face = self.probe_face.get();
                // Cut to its viewport (the picture's pixels per game pixel across).
                let (x, y, w, h) = if face.is_none() && vp[2] > 0.0 && game.0 > 0.0 && game.1 > 0.0 {
                    let (kx, ky) = (size.0 as f64 / game.0, size.1 as f64 / game.1);
                    let x0 = ((vp[0] as f64 * kx).round().max(0.0) as u32).min(size.0);
                    let y0 = ((vp[1] as f64 * ky).round().max(0.0) as u32).min(size.1);
                    let x1 = (((vp[0] + vp[2]) as f64 * kx).round().max(0.0) as u32).min(size.0);
                    let y1 = (((vp[1] + vp[3]) as f64 * ky).round().max(0.0) as u32).min(size.1);
                    (x0, y0, x1.saturating_sub(x0), y1.saturating_sub(y0))
                } else {
                    (0, 0, size.0, size.1)
                };
                if w == 0 || h == 0 {
                    continue;
                }
                pass.set_scissor_rect(x, y, w, h);
                // The sky first, behind everything (in the first run's viewport).
                if let (0, Some(scene), Some(sky), None) = (i, lit, self.sky_group.as_ref(), face) {
                    pass.set_pipeline(if std::ptr::eq(pipeline, &self.pipeline3_hdr) { &self.sky_pipeline_hdr } else { &self.sky_pipeline });
                    pass.set_bind_group(0, sky, &[]);
                    pass.draw(0..3, 0..1);
                    pass.set_pipeline(pipe);
                    pass.set_bind_group(1, scene, &[]);
                }
                if let (Some(f), Some(probe)) = (face, self.probe.as_ref()) {
                    pass.set_bind_group(3, &probe.camera_group, &[f * 256]);
                } else if let Some((_, cameras)) = &self.cameras {
                    pass.set_bind_group(3, cameras, &[(i * 256) as u32]);
                }
                if lit.is_some() {
                    pass.set_bind_group(0, g, &[]);
                    pass.set_bind_group(2, if normal < 0 { &self.flat } else { &self.images[normal as usize].3 }, &[]);
                }
                pass.draw(start as u32..end as u32, 0..1);
            }
            pass.set_scissor_rect(0, 0, size.0.max(1), size.1.max(1));
        }
    }

    /// Soft corners: the 3D's depth first, then how open each pixel is from
    /// it, evened out; the scene's bind group reads the result (or white
    /// when they're off).
    #[allow(clippy::too_many_arguments)]
    fn occlusion_passes(&mut self, device: &wgpu::Device, encoder: &mut wgpu::CommandEncoder, size: (u32, u32), buffer: &wgpu::Buffer, runs3: &[(usize, i32, [f32; 4], i32)], count: usize, count3: usize, game: (f64, f64)) {
        let on = count3 > 0 && crate::game3d::occlusion().is_some();
        let wanted = if on { Some(size) } else { None };
        if on && self.ao.as_ref().map(|a| a.size) != Some(size) {
            let make = || {
                device
                    .create_texture(&wgpu::TextureDescriptor {
                        label: Some("elysium occlusion"),
                        size: wgpu::Extent3d { width: size.0.max(1), height: size.1.max(1), depth_or_array_layers: 1 },
                        mip_level_count: 1,
                        sample_count: 1,
                        dimension: wgpu::TextureDimension::D2,
                        format: AO,
                        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
                        view_formats: &[],
                        texture_binding_view_dimension: None,
                    })
                    .create_view(&wgpu::TextureViewDescriptor::default())
            };
            self.ao = Some(Ao { size, raw: make(), soft: make() });
            self.scene_reads = None;
        }
        // Bounced light, at half size.
        let bounce_on = count3 > 0 && crate::game3d::bounce().is_some();
        let half = ((size.0 / 2).max(1), (size.1 / 2).max(1));
        if bounce_on && self.bounce.as_ref().map(|b| b.size) != Some(half) {
            let make = || {
                device
                    .create_texture(&wgpu::TextureDescriptor {
                        label: Some("elysium bounce"),
                        size: wgpu::Extent3d { width: half.0, height: half.1, depth_or_array_layers: 1 },
                        mip_level_count: 1,
                        sample_count: 1,
                        dimension: wgpu::TextureDimension::D2,
                        format: HDR,
                        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
                        view_formats: &[],
                        texture_binding_view_dimension: None,
                    })
                    .create_view(&wgpu::TextureViewDescriptor::default())
            };
            self.bounce = Some(Ao { size: half, raw: make(), soft: make() });
            // The scene groups read the new pictures.
            self.scene_reads = None;
        }
        // What's behind glass: a copy of the solid 3D, the screen's size.
        let behind_on = count3 > 0 && crate::game3d::transmission();
        if behind_on && self.behind.as_ref().map(|b| b.0) != Some(size) {
            let t = device.create_texture(&wgpu::TextureDescriptor {
                label: Some("elysium behind glass"),
                size: wgpu::Extent3d { width: size.0.max(1), height: size.1.max(1), depth_or_array_layers: 1 },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: HDR,
                usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                view_formats: &[],
                texture_binding_view_dimension: None,
            });
            let v = t.create_view(&wgpu::TextureViewDescriptor::default());
            self.behind = Some((size, t, v));
        }
        let reads = (wanted, if bounce_on { Some(half) } else { None }, self.sky_view.as_ref().map(|s| s.0), self.behind.as_ref().map(|b| b.0));
        if self.scene_reads != Some(reads) {
            let open = if on { &self.ao.as_ref().unwrap().soft } else { &self.no_ao };
            let sky = (self.sky_view.as_ref().map_or(&self.no_glow, |s| &s.1), &self.sky_pick);
            let lamps = (&self.lamp_settings, &self.lamp_map);
            let lights = (&self.light_settings, &self.light_map);
            let behind = (self.behind.as_ref().map_or(&self.no_glow, |b| &b.2), &self.sky_pick);
            self.scene_group = scene_bind(device, &self.scene_layout, &self.scene, &self.sun_map, &self.sun_pick, open, &self.no_glow, sky, lamps, lights, behind);
            self.scene_bounce = if bounce_on { Some(scene_bind(device, &self.scene_layout, &self.scene, &self.sun_map, &self.sun_pick, open, &self.bounce.as_ref().unwrap().raw, sky, lamps, lights, behind)) } else { None };
            self.scene_reads = Some(reads);
        }
        if !on {
            return;
        }
        let depth = &self.depth.as_ref().unwrap().1;
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("elysium 3d depth"),
                color_attachments: &[],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment { view: depth, depth_ops: Some(wgpu::Operations { load: wgpu::LoadOp::Clear(1.0), store: wgpu::StoreOp::Store }), stencil_ops: None }),
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            self.runs3(&mut pass, &self.prepass3, None, buffer, runs3, count, count3, size, game);
        }
        let ao = self.ao.as_ref().unwrap();
        for (pipeline, from, to) in [(&self.occlude, &ao.soft, &ao.raw), (&self.soften, &ao.raw, &ao.soft)] {
            let g = device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("elysium occlusion"),
                layout: &self.ao_layout,
                entries: &[
                    wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(depth) },
                    wgpu::BindGroupEntry { binding: 1, resource: self.ao_settings.as_entire_binding() },
                    wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::TextureView(from) },
                ],
            });
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("elysium occlusion"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment { view: to, depth_slice: None, resolve_target: None, ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::WHITE), store: wgpu::StoreOp::Store } })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            pass.set_pipeline(pipeline);
            pass.set_bind_group(0, &g, &[]);
            pass.draw(0..3, 0..1);
        }
    }

    /// Bloom and the tonemap: the 3D into a picture of high range, then its
    /// glow, halved level by level and added back up (`show` puts it on
    /// the screen in the 2D's pass).
    #[allow(clippy::too_many_arguments)]
    fn post_passes(&mut self, device: &wgpu::Device, encoder: &mut wgpu::CommandEncoder, size: (u32, u32), buffer: &wgpu::Buffer, runs3: &[(usize, i32, [f32; 4], i32)], count: usize, count3: usize, clear: wgpu::Color, game: (f64, f64), settings: [f32; 4]) {
        if self.hdr.as_ref().map(|h| h.size) != Some(size) {
            let make = |w: u32, h: u32, mips: u32| {
                device.create_texture(&wgpu::TextureDescriptor {
                    label: Some("elysium hdr"),
                    size: wgpu::Extent3d { width: w.max(1), height: h.max(1), depth_or_array_layers: 1 },
                    mip_level_count: mips,
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D2,
                    format: HDR,
                    usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_SRC,
                    view_formats: &[],
                    texture_binding_view_dimension: None,
                })
            };
            let texture = make(size.0, size.1, 1);
            let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
            let (w, h) = ((size.0 / 2).max(1), (size.1 / 2).max(1));
            let n = bloom_levels(size);
            let chain = make(w, h, n);
            let levels = (0..n)
                .map(|k| chain.create_view(&wgpu::TextureViewDescriptor { base_mip_level: k, mip_level_count: Some(1), ..Default::default() }))
                .collect();
            self.hdr = Some(Hdr { size, texture, view, levels });
        }
        let depth = &self.depth.as_ref().unwrap().1;
        let hdr = self.hdr.as_ref().unwrap();
        // Glass that bends what's behind it reads a copy of the solid 3D:
        // the solid runs, the copy, then the see-through runs over them.
        let split = match (self.behind.as_ref(), STATE.with(|s| s.borrow().glass_from)) {
            (Some(b), Some(g)) if crate::game3d::transmission() && b.0 == size && g < runs3.len() => Some((g, &b.1)),
            _ => None,
        };
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("elysium 3d hdr"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment { view: &hdr.view, depth_slice: None, resolve_target: None, ops: wgpu::Operations { load: wgpu::LoadOp::Clear(clear), store: wgpu::StoreOp::Store } })],
                // Kept when bounced light is gathered from it, or glass is drawn after.
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment { view: depth, depth_ops: Some(wgpu::Operations { load: wgpu::LoadOp::Clear(1.0), store: if self.scene_bounce.is_some() || split.is_some() { wgpu::StoreOp::Store } else { wgpu::StoreOp::Discard } }), stencil_ops: None }),
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            if let Some((g, _)) = split {
                self.only.set((0, g));
            }
            self.draw3(&mut pass, &self.pipeline3_hdr, buffer, runs3, count, count3, size, game);
        }
        if let Some((g, behind)) = split {
            encoder.copy_texture_to_texture(hdr.texture.as_image_copy(), behind.as_image_copy(), wgpu::Extent3d { width: size.0.max(1), height: size.1.max(1), depth_or_array_layers: 1 });
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("elysium 3d glass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment { view: &hdr.view, depth_slice: None, resolve_target: None, ops: wgpu::Operations { load: wgpu::LoadOp::Load, store: wgpu::StoreOp::Store } })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment { view: depth, depth_ops: Some(wgpu::Operations { load: wgpu::LoadOp::Load, store: if self.scene_bounce.is_some() { wgpu::StoreOp::Store } else { wgpu::StoreOp::Discard } }), stencil_ops: None }),
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            self.only.set((g, usize::MAX));
            self.draw3(&mut pass, &self.pipeline3_hdr, buffer, runs3, count, count3, size, game);
        }
        self.only.set((0, usize::MAX));
        if let (Some(scene), Some(bounce)) = (self.scene_bounce.as_ref(), self.bounce.as_ref()) {
            // Bounced light: gathered from the lit picture, evened out, then
            // the 3D drawn again with it.
            // Gathered into raw, evened out into soft, then wider back into
            // raw, which the scene reads.
            for (pipeline, from, to) in [(&self.gather, &hdr.view, &bounce.raw), (&self.spread, &bounce.raw, &bounce.soft), (&self.spread_wide, &bounce.soft, &bounce.raw)] {
                let g = device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some("elysium bounce"),
                    layout: &self.ao_layout,
                    entries: &[
                        wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(depth) },
                        wgpu::BindGroupEntry { binding: 1, resource: self.bounce_settings.as_entire_binding() },
                        wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::TextureView(from) },
                    ],
                });
                let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("elysium bounce"),
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment { view: to, depth_slice: None, resolve_target: None, ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::BLACK), store: wgpu::StoreOp::Store } })],
                    depth_stencil_attachment: None,
                    timestamp_writes: None,
                    occlusion_query_set: None,
                    multiview_mask: None,
                });
                pass.set_pipeline(pipeline);
                pass.set_bind_group(0, &g, &[]);
                pass.draw(0..3, 0..1);
            }
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("elysium 3d hdr bounced"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment { view: &hdr.view, depth_slice: None, resolve_target: None, ops: wgpu::Operations { load: wgpu::LoadOp::Clear(clear), store: wgpu::StoreOp::Store } })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment { view: depth, depth_ops: Some(wgpu::Operations { load: wgpu::LoadOp::Clear(1.0), store: wgpu::StoreOp::Discard }), stencil_ops: None }),
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            self.runs3(&mut pass, &self.pipeline3_hdr, Some(scene), buffer, runs3, count, count3, size, game);
        }
        let levels = hdr.levels.len();
        if settings[0] > 0.0 {
            let pass_over = |encoder: &mut wgpu::CommandEncoder, pipeline: &wgpu::RenderPipeline, from: &wgpu::TextureView, to: &wgpu::TextureView, load: wgpu::LoadOp<wgpu::Color>| {
                let g = device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some("elysium bloom"),
                    layout: &self.bloom_layout,
                    entries: &[wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(from) }, wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(&self.smooth) }],
                });
                let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("elysium bloom"),
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment { view: to, depth_slice: None, resolve_target: None, ops: wgpu::Operations { load, store: wgpu::StoreOp::Store } })],
                    depth_stencil_attachment: None,
                    timestamp_writes: None,
                    occlusion_query_set: None,
                    multiview_mask: None,
                });
                pass.set_pipeline(pipeline);
                pass.set_bind_group(0, &g, &[]);
                pass.draw(0..3, 0..1);
            };
            let black = wgpu::LoadOp::Clear(wgpu::Color::BLACK);
            pass_over(encoder, &self.down_first, &hdr.view, &hdr.levels[0], black);
            for k in 1..levels {
                pass_over(encoder, &self.down, &hdr.levels[k - 1], &hdr.levels[k], black);
            }
            for k in (1..levels).rev() {
                pass_over(encoder, &self.up, &hdr.levels[k], &hdr.levels[k - 1], wgpu::LoadOp::Load);
            }
        }
        let _ = levels;
    }

    /// One frame into `encoder` (a `size` picture): clear to `clear`, the 3D
    /// triangles (`count3` corners after the 2D ones, in `runs3` by image),
    /// then each 2D run.
    #[allow(clippy::too_many_arguments)]
    fn encode(&mut self, device: &wgpu::Device, encoder: &mut wgpu::CommandEncoder, view: &wgpu::TextureView, size: (u32, u32), buffer: &wgpu::Buffer, runs: &[(usize, i32)], runs3: &[(usize, i32, [f32; 4], i32)], count: usize, count3: usize, clear: wgpu::Color, game: (f64, f64), corners: u32) {
        if self.depth.as_ref().map(|d| d.0) != Some(size) {
            let t = device.create_texture(&wgpu::TextureDescriptor {
                label: Some("elysium depth"),
                size: wgpu::Extent3d { width: size.0.max(1), height: size.1.max(1), depth_or_array_layers: 1 },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: DEPTH,
                // Read by soft corners.
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
                texture_binding_view_dimension: None,
            });
            self.depth = Some((size, t.create_view(&wgpu::TextureViewDescriptor::default())));
        }
        // The sun's shadow maps, drawn first (cleared when nothing casts, so
        // last frame's shadows don't stay): over everything, then near the eye.
        for layer in 0..self.sun_count.max(1) {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("elysium sun shadows"),
                color_attachments: &[],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &self.sun_layers[layer],
                    depth_ops: Some(wgpu::Operations { load: wgpu::LoadOp::Clear(1.0), store: wgpu::StoreOp::Store }),
                    stencil_ops: None,
                }),
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            if let (Some(buffer), true) = (self.casters.as_ref(), corners > 0) {
                pass.set_pipeline(&self.sun_pipeline);
                pass.set_bind_group(0, &self.sun_groups[layer], &[]);
                pass.set_vertex_buffer(0, buffer.slice(..));
                pass.draw(0..corners, 0..1);
            }
        }
        // Each shadow-casting added light's map.
        if let (Some(casters), true) = (self.casters.as_ref(), corners > 0) {
            for layer in 0..self.light_count {
                let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("elysium light shadows"),
                    color_attachments: &[],
                    depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                        view: &self.light_layers[layer],
                        depth_ops: Some(wgpu::Operations { load: wgpu::LoadOp::Clear(1.0), store: wgpu::StoreOp::Store }),
                        stencil_ops: None,
                    }),
                    timestamp_writes: None,
                    occlusion_query_set: None,
                    multiview_mask: None,
                });
                pass.set_pipeline(&self.sun_pipeline);
                pass.set_bind_group(0, &self.light_groups[layer], &[]);
                pass.set_vertex_buffer(0, casters.slice(..));
                pass.draw(0..corners, 0..1);
            }
        }
        // Each shadow-casting lamp's six faces.
        if let (Some(casters), true) = (self.casters.as_ref(), corners > 0) {
            for face in 0..self.lamp_count {
                let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("elysium lamp shadows"),
                    color_attachments: &[],
                    depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                        view: &self.lamp_faces[face],
                        depth_ops: Some(wgpu::Operations { load: wgpu::LoadOp::Clear(1.0), store: wgpu::StoreOp::Store }),
                        stencil_ops: None,
                    }),
                    timestamp_writes: None,
                    occlusion_query_set: None,
                    multiview_mask: None,
                });
                pass.set_pipeline(&self.sun_pipeline);
                pass.set_bind_group(0, &self.lamp_groups[face], &[]);
                pass.set_vertex_buffer(0, casters.slice(..));
                pass.draw(0..corners, 0..1);
            }
        }
        self.probe_passes(device, encoder, buffer, runs3, count, count3, clear);
        self.occlusion_passes(device, encoder, size, buffer, runs3, count, count3, game);
        let (settings, post_on) = crate::game3d::post();
        let post_on = post_on && count3 > 0;
        if post_on {
            self.post_passes(device, encoder, size, buffer, runs3, count, count3, clear, game, settings);
        }
        let depth = &self.depth.as_ref().unwrap().1;
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("elysium game"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations { load: wgpu::LoadOp::Clear(clear), store: wgpu::StoreOp::Store },
            })],
            depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                view: depth,
                depth_ops: Some(wgpu::Operations { load: wgpu::LoadOp::Clear(1.0), store: wgpu::StoreOp::Discard }),
                stencil_ops: None,
            }),
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });
        if post_on {
            // The 3D, with its glow and tonemap, from its picture of high range.
            let hdr = self.hdr.as_ref().unwrap();
            let glow = if settings[0] > 0.0 { &hdr.levels[0] } else { &self.no_glow };
            let g = device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("elysium post"),
                layout: &self.post_layout,
                entries: &[
                    wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&hdr.view) },
                    wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(&self.smooth) },
                    wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::TextureView(glow) },
                    wgpu::BindGroupEntry { binding: 3, resource: self.post.as_entire_binding() },
                ],
            });
            pass.set_pipeline(&self.show);
            pass.set_bind_group(0, &g, &[]);
            pass.draw(0..3, 0..1);
        } else {
            self.draw3(&mut pass, &self.pipeline3, buffer, runs3, count, count3, size, game);
        }
        pass.set_vertex_buffer(0, buffer.slice(..));
        pass.set_pipeline(&self.pipeline);
        for (i, &(start, id)) in runs.iter().enumerate() {
            let end = runs.get(i + 1).map_or(count, |r| r.0);
            let g = if id < 0 { &self.white } else { &self.images[id as usize].0 };
            pass.set_bind_group(0, g, &[]);
            pass.draw(start as u32..end as u32, 0..1);
        }
    }
}

/// Image `id`'s pixels into its texture: its bytes, or in a browser the
/// current picture of its video.
fn fill(queue: &wgpu::Queue, texture: &wgpu::Texture, id: usize, image: &crate::game::Image) {
    if !image.rgba.is_empty() {
        write(queue, texture, image.width, image.height, &image.rgba);
        return;
    }
    #[cfg(target_arch = "wasm32")]
    if let Some(element) = crate::game::video_element(id) {
        queue.copy_external_image_to_texture(
            &wgpu::CopyExternalImageSourceInfo {
                source: wgpu::ExternalImageSource::HTMLVideoElement(element),
                origin: wgpu::Origin2d::ZERO,
                flip_y: false,
            },
            wgpu::CopyExternalImageDestInfo {
                texture,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
                color_space: wgpu::PredefinedColorSpace::Srgb,
                premultiplied_alpha: false,
            },
            wgpu::Extent3d { width: image.width, height: image.height, depth_or_array_layers: 1 },
        );
    }
    let _ = id;
}

fn group(device: &wgpu::Device, layout: &wgpu::BindGroupLayout, view: &wgpu::TextureView, sampler: &wgpu::Sampler) -> wgpu::BindGroup {
    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("elysium image"),
        layout,
        entries: &[
            wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(view) },
            wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(sampler) },
        ],
    })
}

/// A placeholder until the white image is uploaded.
fn dummy(device: &wgpu::Device, layout: &wgpu::BindGroupLayout, sampler: &wgpu::Sampler) -> wgpu::BindGroup {
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: None,
        size: wgpu::Extent3d { width: 1, height: 1, depth_or_array_layers: 1 },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8Unorm,
        usage: wgpu::TextureUsages::TEXTURE_BINDING,
        view_formats: &[],
        texture_binding_view_dimension: None,
    });
    group(device, layout, &texture.create_view(&wgpu::TextureViewDescriptor::default()), sampler)
}

struct Gpu {
    window: Arc<Window>,
    surface: wgpu::Surface<'static>,
    device: wgpu::Device,
    queue: wgpu::Queue,
    config: wgpu::SurfaceConfiguration,
    painter: Painter,
    buffer: Option<wgpu::Buffer>,
    /// The surface stores sRGB: colours are made linear before drawing.
    srgb: bool,
}

struct App {
    title: String,
    size: (f64, f64),
    frame: V,
    gpu: Option<Gpu>,
    /// In a browser the GPU answers later: it lands here, then in `gpu`.
    #[cfg(target_arch = "wasm32")]
    pending: std::rc::Rc<std::cell::RefCell<Option<Result<Gpu, String>>>>,
    start: f64,
    last: f64,
    error: Option<Ctl>,
    /// The cursor on show ("n:pointer", "p:arrow.png"), and pictures made into cursors.
    shown: String,
    cursors: std::collections::HashMap<String, winit::window::CustomCursor>,
}

/// Seconds on a steady clock.
fn seconds() -> f64 {
    #[cfg(target_arch = "wasm32")]
    {
        web_sys::window().and_then(|w| w.performance()).map_or(0.0, |p| p.now()) / 1000.0
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        thread_local! { static START: std::time::Instant = std::time::Instant::now(); }
        START.with(|s| s.elapsed().as_secs_f64())
    }
}

impl App {
    fn new(title: String, size: (f64, f64), frame: V) -> App {
        let now = seconds();
        App {
            title,
            size,
            frame,
            gpu: None,
            #[cfg(target_arch = "wasm32")]
            pending: Default::default(),
            start: now,
            last: now,
            error: None,
            shown: String::new(),
            cursors: Default::default(),
        }
    }
}

/// Open the window and run frames until it's closed (or the frame fails).
#[cfg(not(target_arch = "wasm32"))]
pub fn run(title: String, w: f64, h: f64, frame: V) -> R {
    if let Ok(path) = std::env::var("ELYSIUM_GAME_CAPTURE") {
        let frames = std::env::var("ELYSIUM_GAME_FRAMES").ok().and_then(|n| n.parse().ok()).unwrap_or(60);
        return capture(&path, frames, w, h, &frame);
    }
    let event_loop = EventLoop::new().map_err(|e| Ctl::Panic(format!("can't open a window: {}", e)))?;
    event_loop.set_control_flow(ControlFlow::Poll);
    let mut app = App::new(title, (w, h), frame);
    event_loop.run_app(&mut app).map_err(|e| Ctl::Panic(format!("the window failed: {}", e)))?;
    match app.error.take() {
        Some(e) => Err(e),
        None => Ok(V::Nil),
    }
}

/// In a browser: put a canvas on the page and run frames on its clock.
/// `main` returns at once; the frames go on until the page closes.
#[cfg(target_arch = "wasm32")]
pub fn run(title: String, w: f64, h: f64, frame: V) -> R {
    use winit::platform::web::EventLoopExtWebSys;
    let event_loop = EventLoop::new().map_err(|e| Ctl::Panic(format!("can't make a canvas: {}", e)))?;
    event_loop.set_control_flow(ControlFlow::Poll);
    if let Some(doc) = web_sys::window().and_then(|w| w.document()) {
        doc.set_title(&title);
    }
    event_loop.spawn_app(App::new(title, (w, h), frame));
    Ok(V::Nil)
}

/// Pixels copied from a texture (rows padded to `row` bytes) as tight RGBA
/// rows; `bgr` swaps blue and red.
fn rows_rgba(pixels: &[u8], w: u32, h: u32, row: u32, bgr: bool) -> Vec<u8> {
    let mut out = Vec::with_capacity((w * h * 4) as usize);
    for y in 0..h {
        let line = &pixels[(y * row) as usize..(y * row + w * 4) as usize];
        if bgr {
            for p in line.chunks_exact(4) {
                out.extend_from_slice(&[p[2], p[1], p[0], 255]);
            }
        } else {
            for p in line.chunks_exact(4) {
                out.extend_from_slice(&[p[0], p[1], p[2], 255]);
            }
        }
    }
    out
}

/// The picture a page's canvas shows, as PNG bytes.
#[cfg(target_arch = "wasm32")]
fn canvas_png(window: &Window) -> Option<Vec<u8>> {
    use winit::platform::web::WindowExtWebSys;
    let url = window.canvas()?.to_data_url_with_type("image/png").ok()?;
    let b64 = url.split_once(',')?.1;
    let bin = web_sys::window()?.atob(b64).ok()?;
    Some(bin.chars().map(|c| c as u32 as u8).collect())
}

fn linear(c: f32) -> f32 {
    if c <= 0.04045 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

impl Gpu {
    async fn new(window: Arc<Window>) -> Result<Gpu, String> {
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle_from_env());
        let surface = instance.create_surface(window.clone()).map_err(|e| e.to_string())?;
        let adapter = instance
            .request_adapter(&wgpu::RequestAdapterOptions {
                power_preference: wgpu::PowerPreference::LowPower,
                compatible_surface: Some(&surface),
                force_fallback_adapter: false,
                apply_limit_buckets: false,
            })
            .await
            .map_err(|_| "this browser or computer has no GPU that WebGPU can use".to_string())?;
        let (device, queue) = adapter.request_device(&wgpu::DeviceDescriptor::default()).await.map_err(|e| e.to_string())?;
        let size = window.inner_size();
        let mut config = surface
            .get_default_config(&adapter, size.width.max(1), size.height.max(1))
            .ok_or("the GPU can't draw to this window")?;
        // Wait for the display: about 60 frames a second, no tearing.
        config.present_mode = wgpu::PresentMode::AutoVsync;
        // A frame can be copied, for game.snapshot (natively; a page asks
        // its canvas).
        #[cfg(not(target_arch = "wasm32"))]
        if surface.get_capabilities(&adapter).usages.contains(wgpu::TextureUsages::COPY_SRC) {
            config.usage |= wgpu::TextureUsages::COPY_SRC;
        }
        surface.configure(&device, &config);
        let srgb = config.format.remove_srgb_suffix() != config.format;
        let painter = Painter::new(&device, &queue, config.format, srgb);
        Ok(Gpu { window, surface, device, queue, config, painter, buffer: None, srgb })
    }

    fn resize(&mut self, w: u32, h: u32) {
        if w > 0 && h > 0 {
            self.config.width = w;
            self.config.height = h;
            self.surface.configure(&self.device, &self.config);
        }
    }

    /// Draw the triangles (in game pixels, `size` across) over `clear`;
    /// with `copy`, also the frame's RGBA pixels and size (natively).
    fn draw(&mut self, verts: &[f32], verts3: &[f32], runs: &[(usize, i32)], runs3: &[(usize, i32, [f32; 4], i32)], clear: [f32; 4], size: (f64, f64), copy: bool) -> Option<(Vec<u8>, u32, u32)> {
        let texture = match self.surface.get_current_texture() {
            wgpu::CurrentSurfaceTexture::Success(t) | wgpu::CurrentSurfaceTexture::Suboptimal(t) => t,
            wgpu::CurrentSurfaceTexture::Outdated | wgpu::CurrentSurfaceTexture::Lost => {
                self.surface.configure(&self.device, &self.config);
                return None;
            }
            _ => return None,
        };
        let data = vertex_data(verts, verts3, size, self.srgb);
        let bytes = as_bytes(&data);
        let need = (bytes.len() as u64).max(STRIDE as u64 * 4);
        let corners = self.painter.sync(&self.device, &self.queue, (self.config.width, self.config.height));
        if self.buffer.as_ref().map_or(true, |b| b.size() < need) {
            self.buffer = Some(self.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("elysium game"),
                size: need.next_power_of_two(),
                usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            }));
        }
        let buffer = self.buffer.as_ref().unwrap();
        if !bytes.is_empty() {
            self.queue.write_buffer(buffer, 0, bytes);
        }
        let view = texture.texture.create_view(&wgpu::TextureViewDescriptor::default());
        let mut encoder = self.device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
        let fix = |c: f32| if self.srgb { linear(c) } else { c };
        let clear = wgpu::Color { r: fix(clear[0]) as f64, g: fix(clear[1]) as f64, b: fix(clear[2]) as f64, a: clear[3] as f64 };
        let picture = (self.config.width, self.config.height);
        self.painter.encode(&self.device, &mut encoder, &view, picture, buffer, runs, runs3, verts.len() / STRIDE, verts3.len() / STRIDE3, clear, size, corners);
        let (pw, ph) = picture;
        let row = (pw * 4).div_ceil(256) * 256;
        let read = (copy && self.config.usage.contains(wgpu::TextureUsages::COPY_SRC)).then(|| {
            let read = self.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("elysium snapshot"),
                size: (row * ph) as u64,
                usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
                mapped_at_creation: false,
            });
            encoder.copy_texture_to_buffer(
                wgpu::TexelCopyTextureInfo { texture: &texture.texture, mip_level: 0, origin: wgpu::Origin3d::ZERO, aspect: wgpu::TextureAspect::All },
                wgpu::TexelCopyBufferInfo { buffer: &read, layout: wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(row), rows_per_image: Some(ph) } },
                wgpu::Extent3d { width: pw, height: ph, depth_or_array_layers: 1 },
            );
            read
        });
        self.queue.submit([encoder.finish()]);
        self.window.pre_present_notify();
        self.queue.present(texture);
        let read = read?;
        let slice = read.slice(..);
        slice.map_async(wgpu::MapMode::Read, |_| {});
        self.device.poll(wgpu::PollType::wait_indefinitely()).ok()?;
        let pixels = slice.get_mapped_range().ok()?;
        let bgr = matches!(self.config.format.remove_srgb_suffix(), wgpu::TextureFormat::Bgra8Unorm);
        Some((rows_rgba(&pixels, pw, ph, row, bgr), pw, ph))
    }
}

impl App {
    /// Run one frame of the game and draw it.
    fn frame(&mut self, event_loop: &ActiveEventLoop) {
        if self.error.is_some() {
            return;
        }
        crate::modules::run_due();
        #[cfg(target_arch = "wasm32")]
        self.fit_canvas();
        self.follow_window();
        let now = seconds();
        let dt = (now - self.last).min(0.1);
        self.last = now;
        // Screen pixels per game pixel (text is drawn at the screen's size).
        let ratio = self.gpu.as_ref().map_or(0.0, |g| g.config.width as f32 / self.size.0.max(1.0) as f32);
        STATE.with(|s| {
            let mut s = s.borrow_mut();
            s.time = now - self.start;
            s.ratio = ratio;
            s.reset();
        });
        crate::game3d::keep_frame();
        crate::pads::read();
        if let Err(e) = call(&self.frame, vec![V::Float(dt)]) {
            self.fail(event_loop, e);
            return;
        }
        if let Err(e) = crate::game::draw_inspector(dt) {
            self.fail(event_loop, e);
            return;
        }
        crate::game3d::finish_frame();
        crate::game_ui::frame_done();
        // On a page: no TextField has the typing, so the keyboard goes away.
        #[cfg(target_arch = "wasm32")]
        if !crate::game_ui::typing() {
            typist_blur();
        }
        let (verts, verts3, runs, runs3, clear) = STATE.with(|s| {
            let mut s = s.borrow_mut();
            s.pressed.clear();
            s.mouse_pressed = false;
            s.buttons_pressed.clear();
            s.frame += 1;
            s.wheel = 0.0;
            s.drops.clear();
            s.typed.clear();
            (std::mem::take(&mut s.verts), std::mem::take(&mut s.verts3), std::mem::take(&mut s.runs), std::mem::take(&mut s.runs3), s.clear)
        });
        let wanted = crate::game::take_snapshots();
        if let Some(gpu) = self.gpu.as_mut() {
            let shot = gpu.draw(&verts, &verts3, &runs, &runs3, clear, self.size, !wanted.is_empty());
            gpu.window.request_redraw();
            if !wanted.is_empty() {
                #[cfg(not(target_arch = "wasm32"))]
                let png = shot.map(|(px, w, h)| crate::game::png_of(&px, w, h));
                // A page's canvas keeps the frame it just showed.
                #[cfg(target_arch = "wasm32")]
                let png = {
                    let _ = shot;
                    canvas_png(&gpu.window)
                };
                if let Err(e) = crate::game::give_snapshot(wanted, &png.unwrap_or_default()) {
                    self.fail(event_loop, e);
                    return;
                }
            }
        }
        self.show_cursor(event_loop, now - self.start);
    }

    /// Show the cursor a menu wants this frame, else the one the game chose.
    fn show_cursor(&mut self, event_loop: &ActiveEventLoop, time: f64) {
        let Some(gpu) = self.gpu.as_ref() else { return };
        let (want, hot) = STATE.with(|s| {
            let s = s.borrow();
            if s.cursor_ui.is_empty() { (s.cursor.at(time), s.cursor.hot) } else { (format!("n:{}", s.cursor_ui), (0.0, 0.0)) }
        });
        if want == self.shown {
            return;
        }
        let window = &gpu.window;
        if let Some(name) = want.strip_prefix("n:") {
            if name == "none" {
                window.set_cursor_visible(false);
            } else {
                window.set_cursor_visible(true);
                window.set_cursor(name.parse::<winit::window::CursorIcon>().unwrap_or_default());
            }
        } else if let Some(file) = want.strip_prefix("p:") {
            if !self.cursors.contains_key(file) {
                // Not loaded yet (a page fetches it): try again next frame.
                let Some((rgba, w, h)) = crate::game::image_rgba(file) else { return };
                let (w, h) = (w.min(u16::MAX as u32) as u16, h.min(u16::MAX as u32) as u16);
                let (hx, hy) = ((hot.0.max(0.0) as u16).min(w.saturating_sub(1)), (hot.1.max(0.0) as u16).min(h.saturating_sub(1)));
                match winit::window::CustomCursor::from_rgba(rgba, w, h, hx, hy) {
                    Ok(src) => {
                        self.cursors.insert(file.to_string(), event_loop.create_custom_cursor(src));
                    }
                    Err(e) => {
                        eprintln!("can't use assets/{} as a cursor: {}", file, e);
                        self.cursors.clear();
                        self.shown = want;
                        return;
                    }
                }
            }
            window.set_cursor_visible(true);
            window.set_cursor(self.cursors[file].clone());
        }
        self.shown = want;
    }
}

impl App {
    /// The game stopped: on this computer `run` returns the error; in a
    /// browser it goes to the console and the picture stays.
    fn fail(&mut self, event_loop: &ActiveEventLoop, e: Ctl) {
        #[cfg(target_arch = "wasm32")]
        {
            report(e);
            let _ = event_loop;
            // No more frames.
            self.error = Some(Ctl::Panic("stopped".into()));
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            self.error = Some(e);
            event_loop.exit();
        }
    }

    /// In a browser: take the GPU once it has answered.
    #[cfg(target_arch = "wasm32")]
    fn arrived(&mut self, event_loop: &ActiveEventLoop) {
        let answer = self.pending.borrow_mut().take();
        match answer {
            Some(Ok(gpu)) => self.gpu = Some(gpu),
            Some(Err(e)) => self.fail(event_loop, Ctl::Panic(format!("can't draw with the GPU: {}", e))),
            None => {}
        }
    }
}

/// In a browser: the canvas's size on the page (CSS pixels) and the
/// screen's pixels per CSS pixel (3 on many phones).
#[cfg(target_arch = "wasm32")]
fn canvas_css(window: &Window) -> Option<(f64, f64, f64)> {
    use winit::platform::web::WindowExtWebSys;
    let c = window.canvas()?;
    let dpr = web_sys::window()?.device_pixel_ratio();
    Some((c.client_width() as f64, c.client_height() as f64, dpr.max(1.0)))
}

impl App {
    /// The window's size in points (CSS pixels in a page).
    fn points(&self) -> Option<(f64, f64)> {
        let gpu = self.gpu.as_ref()?;
        #[cfg(target_arch = "wasm32")]
        {
            return canvas_css(&gpu.window).map(|(w, h, _)| (w, h)).filter(|(w, h)| *w > 0.0 && *h > 0.0);
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            let inner = gpu.window.inner_size();
            let sf = gpu.window.scale_factor().max(0.1);
            let (w, h) = (inner.width as f64 / sf, inner.height as f64 / sf);
            (w > 0.0 && h > 0.0).then_some((w, h))
        }
    }

    /// A game that fills its window takes the window's size each frame (it
    /// turned, or was resized); every game knows its points per game pixel.
    fn follow_window(&mut self) {
        let Some((w, h)) = self.points() else { return };
        let (fill, min) = STATE.with(|s| {
            let s = s.borrow();
            (s.fill, s.min)
        });
        if fill {
            let (size, scale) = crate::game::fill_size(w, h, min);
            self.size = size;
            STATE.with(|s| {
                let mut s = s.borrow_mut();
                s.size = size;
                s.scale = scale;
            });
        } else {
            let scale = (w / self.size.0.max(1.0)).min(h / self.size.1.max(1.0));
            STATE.with(|s| s.borrow_mut().scale = scale);
        }
    }

    /// A pointer's place on the window, in game pixels.
    fn game_point(&self, gpu: &Gpu, x: f64, y: f64) -> (f64, f64) {
        let (gw, gh) = self.size;
        // The browser gives places in the screen's pixels; the canvas is
        // measured in CSS pixels.
        #[cfg(target_arch = "wasm32")]
        if let Some((w, h, _)) = canvas_css(&gpu.window) {
            let sf = gpu.window.scale_factor();
            if w > 0.0 && h > 0.0 {
                return (x / sf / w * gw, y / sf / h * gh);
            }
        }
        let inner = gpu.window.inner_size();
        (x / inner.width.max(1) as f64 * gw, y / inner.height.max(1) as f64 * gh)
    }

    /// In a browser the canvas holds as many pixels as the screen shows it
    /// with (its CSS size times the screen's density), so it's sharp on a
    /// phone, and follows the page as it's resized or turned.
    #[cfg(target_arch = "wasm32")]
    fn fit_canvas(&mut self) {
        use winit::platform::web::WindowExtWebSys;
        let Some(gpu) = self.gpu.as_mut() else { return };
        let Some((w, h, dpr)) = canvas_css(&gpu.window) else { return };
        let (pw, ph) = ((w * dpr).round() as u32, (h * dpr).round() as u32);
        if pw == 0 || ph == 0 {
            return;
        }
        if let Some(c) = gpu.window.canvas() {
            if c.width() != pw || c.height() != ph {
                c.set_width(pw);
                c.set_height(ph);
            }
        }
        if gpu.config.width != pw || gpu.config.height != ph {
            gpu.resize(pw, ph);
        }
    }
}

impl ApplicationHandler for App {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.gpu.is_some() {
            return;
        }
        let attrs = Window::default_attributes()
            .with_title(self.title.clone())
            .with_inner_size(LogicalSize::new(self.size.0, self.size.1));
        // A canvas added to the page, the game's size, taking the keys.
        #[cfg(target_arch = "wasm32")]
        let attrs = {
            use winit::platform::web::WindowAttributesExtWebSys;
            attrs.with_append(true).with_focusable(true)
        };
        let window = match event_loop.create_window(attrs) {
            Ok(w) => Arc::new(w),
            Err(e) => {
                self.fail(event_loop, Ctl::Panic(format!("can't open a window: {}", e)));
                return;
            }
        };
        #[cfg(not(target_arch = "wasm32"))]
        match pollster::block_on(Gpu::new(window)) {
            Ok(gpu) => {
                gpu.window.request_redraw();
                self.gpu = Some(gpu);
            }
            Err(e) => self.fail(event_loop, Ctl::Panic(format!("can't draw with the GPU: {}", e))),
        }
        // The game fits the page: as large as it is, or smaller to fit the
        // window (same shape), as on the canvas target.
        #[cfg(target_arch = "wasm32")]
        {
            use winit::platform::web::WindowExtWebSys;
            let (w, h) = self.size;
            let fill = STATE.with(|s| s.borrow().fill);
            if let Some(canvas) = window.canvas() {
                // A filling game takes the whole page, as it turns too.
                let css = if fill {
                    "width:100vw;height:100dvh;display:block;touch-action:none;outline:none".to_string()
                } else {
                    format!("width:min({w}px, 100vw, calc(100vh * {w} / {h}));height:auto;aspect-ratio:{w} / {h};display:block;margin:auto;touch-action:none;outline:none")
                };
                let _ = canvas.style().set_css_text(&css);
            }
            if let Some(body) = web_sys::window().and_then(|win| win.document()).and_then(|d| d.body()) {
                let _ = body.style().set_css_text("margin:0;background:#000;display:grid;place-items:center;min-height:100vh;overflow:hidden");
            }
        }
        #[cfg(target_arch = "wasm32")]
        {
            let pending = self.pending.clone();
            wasm_bindgen_futures::spawn_local(async move {
                let redraw = window.clone();
                *pending.borrow_mut() = Some(Gpu::new(window).await);
                redraw.request_redraw();
            });
        }
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, _: WindowId, event: WindowEvent) {
        #[cfg(target_arch = "wasm32")]
        self.arrived(event_loop);
        // A browser plays sound only after the player presses something.
        #[cfg(target_arch = "wasm32")]
        if matches!(event, WindowEvent::KeyboardInput { .. } | WindowEvent::MouseInput { .. } | WindowEvent::Touch(_)) {
            wake_audio();
        }
        // A tap on a TextField: the keyboard comes up (a phone shows it only
        // for a focus made during the tap); elsewhere it goes away.
        #[cfg(target_arch = "wasm32")]
        {
            let tap = match &event {
                WindowEvent::MouseInput { state: ElementState::Released, button: MouseButton::Left, .. } => Some(STATE.with(|s| s.borrow().mouse)),
                WindowEvent::Touch(t) if t.phase == TouchPhase::Ended => self.gpu.as_ref().map(|gpu| self.game_point(gpu, t.location.x, t.location.y)),
                _ => None,
            };
            if let Some((x, y)) = tap {
                if crate::game_ui::field_at(x, y) {
                    typist_focus();
                } else {
                    typist_blur();
                }
            }
        }
        match event {
            WindowEvent::CloseRequested => event_loop.exit(),
            WindowEvent::Resized(size) => {
                #[cfg(target_arch = "wasm32")]
                let _ = size;
                #[cfg(not(target_arch = "wasm32"))]
                if let Some(gpu) = self.gpu.as_mut() {
                    gpu.resize(size.width, size.height);
                }
            }
            WindowEvent::RedrawRequested => self.frame(event_loop),
            // Keys go by where they are on the keyboard, named as on the
            // web: "ArrowLeft", "Space", "KeyA", "Digit1", "Enter".
            WindowEvent::KeyboardInput { event, .. } => {
                if event.state == ElementState::Pressed {
                    // Ctrl (or Cmd) held, not as AltGr: a shortcut, not a letter.
                    let held = |a: &str, b: &str| STATE.with(|s| s.borrow().down.contains(a) || s.borrow().down.contains(b));
                    let command = (held("ControlLeft", "ControlRight") || held("SuperLeft", "SuperRight")) && !held("AltLeft", "AltRight");
                    let typed = match event.physical_key {
                        PhysicalKey::Code(winit::keyboard::KeyCode::Backspace) => Some("\u{8}".to_string()),
                        PhysicalKey::Code(winit::keyboard::KeyCode::Enter | winit::keyboard::KeyCode::NumpadEnter) => Some("\n".to_string()),
                        // A paste (on a page the hidden text box takes it).
                        #[cfg(not(target_arch = "wasm32"))]
                        PhysicalKey::Code(winit::keyboard::KeyCode::KeyV) if command && crate::game_ui::typing() => crate::share::paste_text().map(|t| crate::share::one_line(&t)),
                        _ if command => None,
                        _ => event.text.as_ref().map(|t| t.chars().filter(|c| !c.is_control()).collect()),
                    };
                    if let Some(t) = typed {
                        STATE.with(|s| s.borrow_mut().typed.push_str(&t));
                    }
                }
                if let PhysicalKey::Code(code) = event.physical_key {
                    let name = format!("{:?}", code);
                    STATE.with(|s| {
                        let mut s = s.borrow_mut();
                        if event.state == ElementState::Pressed {
                            if !event.repeat {
                                s.pressed.insert(name.clone());
                            }
                            s.down.insert(name);
                        } else {
                            s.down.remove(&name);
                        }
                    });
                }
            }
            WindowEvent::CursorMoved { position, .. } => {
                if let Some(gpu) = self.gpu.as_ref() {
                    let p = self.game_point(gpu, position.x, position.y);
                    STATE.with(|s| s.borrow_mut().mouse = p);
                }
            }
            WindowEvent::Touch(t) => {
                if let Some(gpu) = self.gpu.as_ref() {
                    let p = self.game_point(gpu, t.location.x, t.location.y);
                    STATE.with(|s| {
                        let mut s = s.borrow_mut();
                        let first = s.touches.first().map_or(true, |f| f.0 == t.id);
                        match t.phase {
                            TouchPhase::Started => s.touches.push((t.id, p)),
                            TouchPhase::Moved => {
                                if let Some(f) = s.touches.iter_mut().find(|f| f.0 == t.id) {
                                    f.1 = p;
                                }
                            }
                            TouchPhase::Ended | TouchPhase::Cancelled => s.touches.retain(|f| f.0 != t.id),
                        }
                        // The mouse follows the first finger.
                        if first {
                            s.mouse = p;
                            match t.phase {
                                TouchPhase::Started => {
                                    s.mouse_down = true;
                                    s.mouse_pressed = true;
                                }
                                TouchPhase::Ended | TouchPhase::Cancelled => s.mouse_down = false,
                                TouchPhase::Moved => {}
                            }
                        }
                    });
                }
            }
            // Files from the computer, held over the window and dropped on it
            // (where the mouse last was: a drag doesn't move it here).
            WindowEvent::HoveredFile(_) => STATE.with(|s| s.borrow_mut().files_over += 1),
            WindowEvent::HoveredFileCancelled => STATE.with(|s| s.borrow_mut().files_over = 0),
            WindowEvent::DroppedFile(path) => STATE.with(|s| {
                let mut s = s.borrow_mut();
                let at = s.mouse;
                s.drops.push((path.to_string_lossy().to_string(), at));
                s.files_over = (s.files_over - 1).max(0);
            }),
            // Lines; a touchpad's pixels at about 20 a line. Down is positive.
            WindowEvent::MouseWheel { delta, .. } => STATE.with(|s| {
                s.borrow_mut().wheel += match delta {
                    MouseScrollDelta::LineDelta(_, y) => -y as f64,
                    MouseScrollDelta::PixelDelta(p) => -p.y / 20.0,
                }
            }),
            WindowEvent::MouseInput { state, button, .. } if button != MouseButton::Left => STATE.with(|s| {
                let mut s = s.borrow_mut();
                let b = match button {
                    MouseButton::Middle => 1,
                    MouseButton::Right => 2,
                    MouseButton::Back => 3,
                    MouseButton::Forward => 4,
                    MouseButton::Other(n) => n.min(250) as u8 + 5,
                    MouseButton::Left => 0,
                };
                if state == ElementState::Pressed {
                    if s.buttons.insert(b) {
                        s.buttons_pressed.insert(b);
                    }
                } else {
                    s.buttons.remove(&b);
                }
            }),
            WindowEvent::MouseInput { state, button: MouseButton::Left, .. } => STATE.with(|s| {
                let mut s = s.borrow_mut();
                s.mouse_down = state == ElementState::Pressed;
                if s.mouse_down {
                    s.mouse_pressed = true;
                    if s.buttons.insert(0) {
                        s.buttons_pressed.insert(0);
                    }
                } else {
                    s.buttons.remove(&0);
                }
            }),
            _ => {}
        }
    }
}

/// The one pipeline: triangles with a colour at each corner, blended over what's there.
fn pipeline(device: &wgpu::Device, format: wgpu::TextureFormat, group: &wgpu::BindGroupLayout) -> wgpu::RenderPipeline {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("elysium game"),
            source: wgpu::ShaderSource::Wgsl(SHADER.into()),
        });
        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("elysium game"),
            bind_group_layouts: &[Some(group)],
            immediate_size: 0,
        });
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("elysium game"),
            layout: Some(&layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs"),
                compilation_options: Default::default(),
                buffers: &[Some(wgpu::VertexBufferLayout {
                    array_stride: (STRIDE * 4) as u64,
                    step_mode: wgpu::VertexStepMode::Vertex,
                    attributes: &wgpu::vertex_attr_array![0 => Float32x2, 1 => Float32x2, 2 => Float32x4],
                })],
            },
            primitive: wgpu::PrimitiveState::default(),
            // 2D goes over the 3D: it doesn't test or write depth.
            depth_stencil: Some(wgpu::DepthStencilState {
                format: DEPTH,
                depth_write_enabled: Some(false),
                depth_compare: Some(wgpu::CompareFunction::Always),
                stencil: wgpu::StencilState::default(),
                bias: wgpu::DepthBiasState::default(),
            }),
            multisample: wgpu::MultisampleState::default(),
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            multiview_mask: None,
            cache: None,
        })
}

/// The scene's bind group: its lights, the sun's shadow map and its
/// sampler, how open each pixel is (soft corners) and the bounced light.
#[allow(clippy::too_many_arguments)]
fn scene_bind(device: &wgpu::Device, layout: &wgpu::BindGroupLayout, scene: &wgpu::Buffer, sun_map: &wgpu::TextureView, sun_pick: &wgpu::Sampler, open: &wgpu::TextureView, bounce: &wgpu::TextureView, sky: (&wgpu::TextureView, &wgpu::Sampler), lamps: (&wgpu::Buffer, &wgpu::TextureView), lights: (&wgpu::Buffer, &wgpu::TextureView), behind: (&wgpu::TextureView, &wgpu::Sampler)) -> wgpu::BindGroup {
    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("elysium scene"),
        layout,
        entries: &[
            wgpu::BindGroupEntry { binding: 0, resource: scene.as_entire_binding() },
            wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(sun_map) },
            wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::Sampler(sun_pick) },
            wgpu::BindGroupEntry { binding: 3, resource: wgpu::BindingResource::TextureView(open) },
            wgpu::BindGroupEntry { binding: 4, resource: wgpu::BindingResource::TextureView(bounce) },
            wgpu::BindGroupEntry { binding: 5, resource: wgpu::BindingResource::TextureView(sky.0) },
            wgpu::BindGroupEntry { binding: 6, resource: wgpu::BindingResource::Sampler(sky.1) },
            wgpu::BindGroupEntry { binding: 7, resource: lamps.0.as_entire_binding() },
            wgpu::BindGroupEntry { binding: 8, resource: wgpu::BindingResource::TextureView(lamps.1) },
            wgpu::BindGroupEntry { binding: 9, resource: lights.0.as_entire_binding() },
            wgpu::BindGroupEntry { binding: 10, resource: wgpu::BindingResource::TextureView(lights.1) },
            wgpu::BindGroupEntry { binding: 11, resource: wgpu::BindingResource::TextureView(behind.0) },
            wgpu::BindGroupEntry { binding: 12, resource: wgpu::BindingResource::Sampler(behind.1) },
        ],
    })
}

/// The 3D's depth alone (for soft corners): the 3D shader's corners, no
/// colour.
fn depth_pipeline3(device: &wgpu::Device, cameras: &wgpu::BindGroupLayout) -> wgpu::RenderPipeline {
    let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor { label: Some("elysium 3d depth"), source: wgpu::ShaderSource::Wgsl(SHADER3.into()) });
    let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: Some("elysium 3d depth"), bind_group_layouts: &[None, None, None, Some(cameras)], immediate_size: 0 });
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("elysium 3d depth"),
        layout: Some(&layout),
        vertex: wgpu::VertexState {
            module: &shader,
            entry_point: Some("vs"),
            compilation_options: Default::default(),
            buffers: &[Some(wgpu::VertexBufferLayout {
                array_stride: (STRIDE3 * 4) as u64,
                step_mode: wgpu::VertexStepMode::Vertex,
                attributes: &wgpu::vertex_attr_array![0 => Float32x4, 1 => Float32x2, 2 => Float32x4, 3 => Float32x3, 4 => Float32x3, 5 => Float32x3, 6 => Float32x3, 7 => Float32x4],
            })],
        },
        primitive: wgpu::PrimitiveState::default(),
        depth_stencil: Some(wgpu::DepthStencilState {
            format: DEPTH,
            depth_write_enabled: Some(true),
            depth_compare: Some(wgpu::CompareFunction::Less),
            stencil: wgpu::StencilState::default(),
            bias: wgpu::DepthBiasState::default(),
        }),
        multisample: wgpu::MultisampleState::default(),
        fragment: None,
        multiview_mask: None,
        cache: None,
    })
}

/// How many levels a picture's glow has: from half its size, halving, down
/// to about 8 pixels, at most 6.
fn bloom_levels(size: (u32, u32)) -> u32 {
    let side = (size.0 / 2).max(1).min((size.1 / 2).max(1));
    let mut n = 1;
    while n < 6 && (side >> n) >= 8 {
        n += 1;
    }
    n
}

/// A pass over the whole picture (bloom's, or the last onto the screen,
/// which shares the 2D's pass and so its depth buffer).
fn post_pipeline(device: &wgpu::Device, module: &wgpu::ShaderModule, layout: &wgpu::BindGroupLayout, entry: &str, format: wgpu::TextureFormat, blend: Option<wgpu::BlendState>, depth: bool) -> wgpu::RenderPipeline {
    let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: Some("elysium post"), bind_group_layouts: &[Some(layout)], immediate_size: 0 });
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("elysium post"),
        layout: Some(&layout),
        vertex: wgpu::VertexState { module, entry_point: Some("full"), compilation_options: Default::default(), buffers: &[] },
        primitive: wgpu::PrimitiveState::default(),
        depth_stencil: depth.then(|| wgpu::DepthStencilState {
            format: DEPTH,
            depth_write_enabled: Some(false),
            depth_compare: Some(wgpu::CompareFunction::Always),
            stencil: wgpu::StencilState::default(),
            bias: wgpu::DepthBiasState::default(),
        }),
        multisample: wgpu::MultisampleState::default(),
        fragment: Some(wgpu::FragmentState { module, entry_point: Some(entry), compilation_options: Default::default(), targets: &[Some(wgpu::ColorTargetState { format, blend, write_mask: wgpu::ColorWrites::ALL })] }),
        multiview_mask: None,
        cache: None,
    })
}

/// Draws the sun's shadow map: depth only, from the casters' corners (x, y,
/// z), both sides of each triangle, pushed back a little by its slope so
/// a surface doesn't shade itself.
fn shadow_pipeline(device: &wgpu::Device, layout: &wgpu::BindGroupLayout) -> wgpu::RenderPipeline {
    let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor { label: Some("elysium sun shadows"), source: wgpu::ShaderSource::Wgsl(SHADOW_SHADER.into()) });
    let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: Some("elysium sun shadows"), bind_group_layouts: &[Some(layout)], immediate_size: 0 });
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("elysium sun shadows"),
        layout: Some(&layout),
        vertex: wgpu::VertexState {
            module: &shader,
            entry_point: Some("vs"),
            compilation_options: Default::default(),
            buffers: &[Some(wgpu::VertexBufferLayout { array_stride: 12, step_mode: wgpu::VertexStepMode::Vertex, attributes: &wgpu::vertex_attr_array![0 => Float32x3] })],
        },
        fragment: None,
        primitive: wgpu::PrimitiveState::default(),
        depth_stencil: Some(wgpu::DepthStencilState {
            format: DEPTH,
            depth_write_enabled: Some(true),
            depth_compare: Some(wgpu::CompareFunction::LessEqual),
            stencil: wgpu::StencilState::default(),
            bias: wgpu::DepthBiasState { constant: 2, slope_scale: 2.0, clamp: 0.0 },
        }),
        multisample: wgpu::MultisampleState::default(),
        multiview_mask: None,
        cache: None,
    })
}

/// How 3D pictures are read. Nearest up close, as in 2D and on the other
/// targets, so small pictures stay crisp; far off, the picture's smaller
/// copies, blended, so a repeated floor doesn't shimmer into noise.
/// `smooth` (game.filtering("smooth")): blended up close too, and 16 times
/// anisotropic, so a floor seen at a low angle stays sharp along the view.
fn sampler3(device: &wgpu::Device, smooth: bool) -> wgpu::Sampler {
    device.create_sampler(&wgpu::SamplerDescriptor {
        label: Some("elysium 3d"),
        address_mode_u: wgpu::AddressMode::Repeat,
        address_mode_v: wgpu::AddressMode::Repeat,
        mag_filter: if smooth { wgpu::FilterMode::Linear } else { wgpu::FilterMode::Nearest },
        min_filter: wgpu::FilterMode::Linear,
        mipmap_filter: wgpu::MipmapFilterMode::Linear,
        anisotropy_clamp: if smooth { 16 } else { 1 },
        ..Default::default()
    })
}

/// The 3D's pipeline: solid (writing depth), or see-through (`glass`:
/// tested against the depth, not writing it, so what's behind still shows).
fn pipeline3(device: &wgpu::Device, format: wgpu::TextureFormat, images: &wgpu::BindGroupLayout, scene: &wgpu::BindGroupLayout, cameras: &wgpu::BindGroupLayout, glass: bool) -> wgpu::RenderPipeline {
    let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor { label: Some("elysium 3d"), source: wgpu::ShaderSource::Wgsl(SHADER3.into()) });
    let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: Some("elysium 3d"), bind_group_layouts: &[Some(images), Some(scene), Some(images), Some(cameras)], immediate_size: 0 });
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("elysium 3d"),
        layout: Some(&layout),
        vertex: wgpu::VertexState {
            module: &shader,
            entry_point: Some("vs"),
            compilation_options: Default::default(),
            buffers: &[Some(wgpu::VertexBufferLayout {
                array_stride: (STRIDE3 * 4) as u64,
                step_mode: wgpu::VertexStepMode::Vertex,
                attributes: &wgpu::vertex_attr_array![0 => Float32x4, 1 => Float32x2, 2 => Float32x4, 3 => Float32x3, 4 => Float32x3, 5 => Float32x3, 6 => Float32x3, 7 => Float32x4],
            })],
        },
        primitive: wgpu::PrimitiveState::default(),
        depth_stencil: Some(wgpu::DepthStencilState {
            format: DEPTH,
            depth_write_enabled: Some(!glass),
            depth_compare: Some(wgpu::CompareFunction::Less),
            stencil: wgpu::StencilState::default(),
            bias: wgpu::DepthBiasState::default(),
        }),
        multisample: wgpu::MultisampleState::default(),
        fragment: Some(wgpu::FragmentState {
            module: &shader,
            entry_point: Some("fs"),
            compilation_options: Default::default(),
            targets: &[Some(wgpu::ColorTargetState { format, blend: Some(wgpu::BlendState::ALPHA_BLENDING), write_mask: wgpu::ColorWrites::ALL })],
        }),
        multiview_mask: None,
        cache: None,
    })
}

/// Game pixels (y down) to the GPU's -1..1 (y up), then the 3D corners
/// (already in clip space); colours made linear for an sRGB target.
fn vertex_data(verts: &[f32], verts3: &[f32], size: (f64, f64), srgb: bool) -> Vec<f32> {
    let fix = |c: f32| if srgb { linear(c) } else { c };
    let mut data: Vec<f32> = Vec::with_capacity(verts.len() + verts3.len());
    for v in verts.chunks_exact(STRIDE) {
        data.push(v[0] / size.0 as f32 * 2.0 - 1.0);
        data.push(1.0 - v[1] / size.1 as f32 * 2.0);
        data.extend_from_slice(&[v[2], v[3], fix(v[4]), fix(v[5]), fix(v[6]), v[7]]);
    }
    // The 3D corners go as they are: the GPU projects them and makes their
    // colours linear.
    data.extend_from_slice(verts3);
    data
}

fn as_bytes(data: &[f32]) -> &[u8] {
    // Plain f32s: any byte pattern is fine to read.
    unsafe { std::slice::from_raw_parts(data.as_ptr() as *const u8, data.len() * 4) }
}

/// `ELYSIUM_GAME_CAPTURE=shot.bmp`: run `frames` frames of 1/60 s with no
/// window and no input, draw the last one on the GPU, and save it. For
/// tests, and to see a game on a machine without a screen.
#[cfg(not(target_arch = "wasm32"))]
fn capture(path: &str, frames: u32, w: f64, h: f64, frame: &V) -> R {
    let start = std::time::Instant::now();
    for i in 0..frames.max(1) {
        STATE.with(|s| {
            let mut s = s.borrow_mut();
            s.time = i as f64 / 60.0;
            s.reset();
        });
        crate::game3d::keep_frame();
        call(frame, vec![V::Float(1.0 / 60.0)])?;
    }
    crate::game3d::finish_frame();
    let (verts, verts3, runs, runs3, clear) = STATE.with(|s| {
        let s = s.borrow();
        (s.verts.clone(), s.verts3.clone(), s.runs.clone(), s.runs3.clone(), s.clear)
    });
    let fail = |what: &str, e: String| Ctl::Panic(format!("can't draw the game without a window ({}): {}", what, e));
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle_from_env());
    let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions::default())).map_err(|e| fail("no GPU", e.to_string()))?;
    let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor::default())).map_err(|e| fail("no device", e.to_string()))?;
    let (pw, ph) = (w.round() as u32, h.round() as u32);
    let format = wgpu::TextureFormat::Rgba8Unorm;
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("elysium capture"),
        size: wgpu::Extent3d { width: pw, height: ph, depth_or_array_layers: 1 },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
        texture_binding_view_dimension: None,
    });
    let data = vertex_data(&verts, &verts3, (w, h), false);
    let buffer = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("elysium game"),
        size: (data.len() as u64 * 4).max(STRIDE as u64 * 4),
        usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    queue.write_buffer(&buffer, 0, as_bytes(&data));
    // Rows of a copy are padded to 256 bytes.
    let row = (pw * 4).div_ceil(256) * 256;
    let read = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("elysium capture"),
        size: (row * ph) as u64,
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
    let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
    let clear = wgpu::Color { r: clear[0] as f64, g: clear[1] as f64, b: clear[2] as f64, a: clear[3] as f64 };
    let mut painter = Painter::new(&device, &queue, format, false);
    let corners = painter.sync(&device, &queue, (pw, ph));
    painter.encode(&device, &mut encoder, &view, (pw, ph), &buffer, &runs, &runs3, verts.len() / STRIDE, verts3.len() / STRIDE3, clear, (w, h), corners);
    encoder.copy_texture_to_buffer(
        wgpu::TexelCopyTextureInfo { texture: &texture, mip_level: 0, origin: wgpu::Origin3d::ZERO, aspect: wgpu::TextureAspect::All },
        wgpu::TexelCopyBufferInfo { buffer: &read, layout: wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(row), rows_per_image: Some(ph) } },
        wgpu::Extent3d { width: pw, height: ph, depth_or_array_layers: 1 },
    );
    queue.submit([encoder.finish()]);
    let slice = read.slice(..);
    slice.map_async(wgpu::MapMode::Read, |_| {});
    device.poll(wgpu::PollType::wait_indefinitely()).map_err(|e| fail("reading it back", e.to_string()))?;
    let pixels = slice.get_mapped_range().map_err(|e| fail("reading it back", format!("{:?}", e)))?;
    let wanted = crate::game::take_snapshots();
    if !wanted.is_empty() {
        crate::game::give_snapshot(wanted, &crate::game::png_of(&rows_rgba(&pixels, pw, ph, row, false), pw, ph))?;
    }
    // A 32-bit BMP: rows bottom-up, blue-green-red-alpha.
    let mut bmp = Vec::with_capacity(54 + (pw * ph * 4) as usize);
    let size = 54 + pw * ph * 4;
    bmp.extend_from_slice(b"BM");
    for n in [size, 0, 54, 40, pw, ph] {
        bmp.extend_from_slice(&n.to_le_bytes());
    }
    bmp.extend_from_slice(&1u16.to_le_bytes());
    bmp.extend_from_slice(&32u16.to_le_bytes());
    for n in [0u32, pw * ph * 4, 2835, 2835, 0, 0] {
        bmp.extend_from_slice(&n.to_le_bytes());
    }
    for y in (0..ph).rev() {
        let line = &pixels[(y * row) as usize..(y * row + pw * 4) as usize];
        for p in line.chunks_exact(4) {
            bmp.extend_from_slice(&[p[2], p[1], p[0], p[3]]);
        }
    }
    std::fs::write(path, bmp).map_err(|e| fail("saving it", e.to_string()))?;
    crate::value::write_out(&format!("Saved frame {} of the game to {} ({} ms)\n", frames, path, start.elapsed().as_millis()));
    Ok(V::Nil)
}

// ---------- sound ----------

/// Something playing: mono samples at `rate`, read at `step` per output
/// sample (`rate` / the device's rate), so any file rate plays at its pitch.
struct Voice {
    samples: Arc<Vec<f32>>,
    pos: f64,
    step: f64,
    volume: f32,
}

type Voices = Arc<std::sync::Mutex<Vec<Voice>>>;

/// A sound file, read once: mono samples and their rate.
#[derive(Clone)]
pub struct Clip {
    pub samples: Arc<Vec<f32>>,
    pub rate: u32,
}

thread_local! {
    /// The output stream (opened on the first sound) and what it's playing.
    static AUDIO: std::cell::RefCell<Option<(cpal::Stream, Voices, f32)>> = const { std::cell::RefCell::new(None) };
}

fn open_audio() -> Option<(cpal::Stream, Voices, f32)> {
    use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
    let device = cpal::default_host().default_output_device()?;
    let supported = device.default_output_config().ok()?;
    if supported.sample_format() != cpal::SampleFormat::F32 {
        return None;
    }
    let config = supported.config();
    let rate = config.sample_rate as f32;
    let channels = config.channels as usize;
    let voices: Voices = Default::default();
    let mix = voices.clone();
    let stream = device
        .build_output_stream(
            config,
            move |out: &mut [f32], _: &cpal::OutputCallbackInfo| {
                let mut voices = mix.lock().unwrap();
                for frame in out.chunks_mut(channels) {
                    let mut sample = 0.0;
                    for v in voices.iter_mut() {
                        let i = v.pos as usize;
                        if i + 1 < v.samples.len() {
                            let t = (v.pos - i as f64) as f32;
                            sample += (v.samples[i] * (1.0 - t) + v.samples[i + 1] * t) * v.volume;
                        } else if i < v.samples.len() {
                            sample += v.samples[i] * v.volume;
                        }
                        v.pos += v.step;
                    }
                    frame.fill(sample.clamp(-1.0, 1.0));
                }
                voices.retain(|v| (v.pos as usize) < v.samples.len());
            },
            |e| eprintln!("sound: {}", e),
            None,
        )
        .ok()?;
    stream.play().ok()?;
    Some((stream, voices, rate))
}

#[cfg(target_arch = "wasm32")]
thread_local! {
    /// The hidden text box that has the keyboard while a TextField has the
    /// typing (made the first time one does).
    static TYPIST: std::cell::RefCell<Option<wasm_bindgen::JsValue>> = const { std::cell::RefCell::new(None) };
}

/// The hidden text box's code: what's typed in it (phone keyboards, IMEs,
/// a paste) goes to `sink`, as the game's typed text. It holds one space,
/// so a Backspace always has something to take away. Enter comes as a key.
#[cfg(target_arch = "wasm32")]
const TYPIST_JS: &str = r#"
const oneLine = (t) => String(t ?? "").replace(/\r\n|[\r\n\t]/g, " ").replace(/[\u0000-\u001f\u007f]/g, "");
const el = document.createElement("input");
el.type = "text"; el.autocomplete = "off"; el.spellcheck = false; el.tabIndex = -1;
el.setAttribute("autocapitalize", "off"); el.setAttribute("autocorrect", "off"); el.setAttribute("aria-hidden", "true");
el.style.cssText = "position:fixed;left:0;top:0;width:1px;height:1px;opacity:0;border:0;padding:0;margin:0;font-size:16px;pointer-events:none;";
el.value = " ";
let composing = false;
const take = () => {
  const v = el.value;
  if (v === "") sink("\b"); else if (v !== " ") sink(oneLine(v[0] === " " ? v.slice(1) : v));
  el.value = " "; el.setSelectionRange(1, 1);
};
el.addEventListener("compositionstart", () => { composing = true; });
el.addEventListener("compositionend", () => { composing = false; take(); });
el.addEventListener("input", () => { if (!composing) take(); });
el.addEventListener("paste", (e) => { e.preventDefault(); sink(oneLine(e.clipboardData && e.clipboardData.getData("text"))); });
el.addEventListener("keydown", (e) => { if (e.key === "Enter" && !e.isComposing) sink("\n"); });
document.body.appendChild(el);
return el;
"#;

/// The hidden text box takes the keyboard.
#[cfg(target_arch = "wasm32")]
fn typist_focus() {
    use wasm_bindgen::JsCast;
    TYPIST.with(|t| {
        let mut t = t.borrow_mut();
        if t.is_none() {
            let sink = wasm_bindgen::closure::Closure::<dyn FnMut(String)>::new(|text: String| STATE.with(|s| s.borrow_mut().typed.push_str(&text)));
            let make = js_sys::Function::new_with_args("sink", TYPIST_JS);
            *t = make.call1(&wasm_bindgen::JsValue::NULL, sink.as_ref()).ok();
            sink.forget();
        }
        if let Some(el) = t.as_ref().and_then(|e| e.dyn_ref::<web_sys::HtmlElement>()) {
            let _ = el.focus();
        }
    });
}

/// The hidden text box lets the keyboard go (a phone hides it).
#[cfg(target_arch = "wasm32")]
fn typist_blur() {
    use wasm_bindgen::JsCast;
    TYPIST.with(|t| {
        if let Some(el) = t.borrow().as_ref().and_then(|e| e.dyn_ref::<web_sys::HtmlElement>()) {
            let active = web_sys::window().and_then(|w| w.document()).and_then(|d| d.active_element());
            if active.as_ref().map(|a| a.is_same_node(Some(el))) == Some(true) {
                let _ = el.blur();
            }
        }
    });
}

/// In a browser the sound starts paused until the player presses something:
/// open it then (or start it again).
#[cfg(target_arch = "wasm32")]
fn wake_audio() {
    use cpal::traits::StreamTrait;
    crate::game::unmute_videos();
    AUDIO.with(|a| {
        let mut a = a.borrow_mut();
        match a.as_ref() {
            Some((stream, _, _)) => {
                let _ = stream.play();
            }
            None => *a = open_audio(),
        }
    });
}

/// Play `clip` once (the device opens on the first sound). Without a sound
/// device the game plays on in silence.
pub fn play(clip: &Clip, volume: f32) {
    AUDIO.with(|a| {
        let mut a = a.borrow_mut();
        if a.is_none() {
            *a = open_audio();
        }
        if let Some((_, voices, rate)) = a.as_ref() {
            let step = clip.rate as f64 / *rate as f64;
            voices.lock().unwrap().push(Voice { samples: clip.samples.clone(), pos: 0.0, step, volume });
        }
    });
}
