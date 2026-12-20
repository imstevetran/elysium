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
    /// x, y, r, g, b, a for each corner of each triangle, in game pixels.
    pub verts: Vec<f32>,
    pub clear: [f32; 4],
    pub down: HashSet<String>,
    pub pressed: HashSet<String>,
    pub mouse: (f64, f64),
    pub mouse_down: bool,
    pub mouse_pressed: bool,
    pub size: (f64, f64),
    pub time: f64,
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
    let hex = if hex.len() == 3 || hex.len() == 4 { hex.chars().flat_map(|c| [c, c]).collect() } else { hex };
    let byte = |i: usize| u8::from_str_radix(hex.get(i..i + 2).unwrap_or("ff"), 16).unwrap_or(255) as f32 / 255.0;
    [byte(0), byte(2), byte(4), if hex.len() >= 8 { byte(6) } else { 1.0 }]
}

fn tri(v: &mut Vec<f32>, p: [(f32, f32); 3], c: [f32; 4]) {
    for (x, y) in p {
        v.extend_from_slice(&[x, y, c[0], c[1], c[2], c[3]]);
    }
}

fn quad(v: &mut Vec<f32>, x: f32, y: f32, w: f32, h: f32, c: [f32; 4]) {
    tri(v, [(x, y), (x + w, y), (x, y + h)], c);
    tri(v, [(x + w, y), (x + w, y + h), (x, y + h)], c);
}

fn draw(f: impl FnOnce(&mut Vec<f32>)) -> R {
    STATE.with(|s| f(&mut s.borrow_mut().verts));
    Ok(V::Nil)
}

pub fn call(name: &str, a: &[V]) -> Option<R> {
    Some(match name {
        "run" => run(a),
        "clear" => {
            let c = color(&a.first().cloned().unwrap_or(V::Nil));
            STATE.with(|s| {
                let mut s = s.borrow_mut();
                s.clear = c;
                s.verts.clear();
            });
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
        "text" => {
            let t = show(a.first().unwrap_or(&V::Nil));
            let (x, y, size) = (num_at(a, 1), num_at(a, 2), num_at(a, 3));
            let c = color(a.get(4).unwrap_or(&V::Nil));
            draw(|v| text(v, &t, x, y, size, c))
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
        "width" => Ok(V::Float(STATE.with(|s| s.borrow().size.0))),
        "height" => Ok(V::Float(STATE.with(|s| s.borrow().size.1))),
        "time" => Ok(V::Float(STATE.with(|s| s.borrow().time))),
        _ => return None,
    })
}

/// A square wave of `freq` Hz for `secs` seconds, faded in and out over
/// 5 ms so it doesn't click. Every target plays the same wave.
#[cfg(feature = "game")]
fn tone(freq: f32, secs: f32, volume: f32) {
    if std::env::var("ELYSIUM_GAME_CAPTURE").is_err() {
        crate::game_window::tone(freq, secs, volume);
    }
}

#[cfg(not(feature = "game"))]
fn tone(_: f32, _: f32, _: f32) {}

#[cfg(not(feature = "game"))]
fn run(_: &[V]) -> R {
    panic("this program was built without a window (the runtime's `game` feature); build it with `elysium run`")
}

#[cfg(feature = "game")]
fn run(a: &[V]) -> R {
    let title = show(a.first().unwrap_or(&V::Nil));
    let (w, h) = (num_at(a, 1) as f64, num_at(a, 2) as f64);
    let frame = a.get(3).cloned().unwrap_or(V::Nil);
    STATE.with(|s| s.borrow_mut().size = (w, h));
    crate::game_window::run(title, w, h, frame)
}

// ---------- text: a 5×7 font drawn as squares ----------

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
    fn colors_from_names_and_hex() {
        assert_eq!(color(&V::Str("#ff0000".into())), [1.0, 0.0, 0.0, 1.0]);
        assert_eq!(color(&V::Str("#fff".into())), [1.0, 1.0, 1.0, 1.0]);
        assert_eq!(color(&V::Str("black".into())), [0.0, 0.0, 0.0, 1.0]);
    }

    #[test]
    fn drawing_makes_triangles_and_input_is_idle() {
        call("clear", &[V::Str("black".into())]);
        call("rect", &[V::Int(0), V::Int(0), V::Int(10), V::Int(10), V::Str("red".into())]);
        // Two triangles of three corners, six numbers each.
        assert_eq!(STATE.with(|s| s.borrow().verts.len()), 36);
        assert!(matches!(call("keyDown", &[V::Str("Space".into())]), Some(Ok(V::Bool(false)))));
        call("text", &[V::Str("A".into()), V::Int(0), V::Int(0), V::Int(10), V::Str("red".into())]);
        // "A" has 18 dots.
        assert_eq!(STATE.with(|s| s.borrow().verts.len()), 36 + 18 * 36);
    }
}
