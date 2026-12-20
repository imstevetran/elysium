//! The `js` module: JavaScript's meaning for code ported from JavaScript
//! (`elysium port-js`). A port keeps the library's behaviour exactly, so
//! where Elysium and JavaScript differ (`+` on text and numbers, `/`,
//! truthiness, how numbers print) the port calls these. Every target
//! implements the same functions with the same results.

use crate::value::*;

/// `js.name(args)`, or None for a name the module doesn't have.
pub fn call(name: &str, a: &[V]) -> Option<R> {
    let v = |i: usize| a.get(i).cloned().unwrap_or(V::Nil);
    Some(Ok(match name {
        "typeof" => s(type_of(&v(0))),
        "truthy" => V::Bool(truthy(&v(0))),
        "str" => string(to_str(&v(0))),
        "number" => V::Float(number(&v(0))),
        "add" => add(&v(0), &v(1)),
        "div" => V::Float(number(&v(0)) / number(&v(1))),
        "mod" => V::Float(number(&v(0)) % number(&v(1))),
        "parseFloat" => V::Float(parse_float(&to_str(&v(0)))),
        "isFinite" => V::Bool(number(&v(0)).is_finite()),
        "isNaN" => V::Bool(number(&v(0)).is_nan()),
        "round" => V::Float((number(&v(0)) + 0.5).floor()),
        "exec" => return Some(exec(&to_str(&v(0)), &to_str(&v(1)), &to_str(&v(2)))),
        _ => return None,
    }))
}

/// `typeof v`.
pub fn type_of(v: &V) -> &'static str {
    match v {
        V::Nil => "undefined",
        V::Bool(_) => "boolean",
        V::Int(_) | V::Float(_) => "number",
        V::Str(_) => "string",
        V::Fun(_) => "function",
        _ => "object",
    }
}

/// Is `v` true in an `if` (JavaScript's rule)?
pub fn truthy(v: &V) -> bool {
    match v {
        V::Nil => false,
        V::Bool(b) => *b,
        V::Int(n) => *n != 0,
        V::Float(x) => *x != 0.0 && !x.is_nan(),
        V::Str(t) => !t.is_empty(),
        _ => true,
    }
}

/// `Number(v)`.
pub fn number(v: &V) -> f64 {
    match v {
        V::Int(n) => *n as f64,
        V::Float(x) => *x,
        V::Bool(b) => *b as i64 as f64,
        V::Nil => f64::NAN,
        V::Str(t) => {
            let t = t.trim();
            match t {
                "" => 0.0,
                "Infinity" | "+Infinity" => f64::INFINITY,
                "-Infinity" => f64::NEG_INFINITY,
                // Rust also reads `inf` and `nan`, which JavaScript doesn't.
                _ if t.contains(|c: char| c.is_alphabetic() && c != 'e' && c != 'E') => f64::NAN,
                _ => t.parse().unwrap_or(f64::NAN),
            }
        }
        V::List(items) => {
            let items = items.borrow();
            match items.len() {
                0 => 0.0,
                1 => number(&V::Str(to_str(&items[0]).into())),
                _ => f64::NAN,
            }
        }
        _ => f64::NAN,
    }
}

/// A number as JavaScript writes it: `100`, `1.5`, `1e+21`, `NaN`.
pub fn show_number(x: f64) -> String {
    if x.is_nan() {
        return "NaN".into();
    }
    if x.is_infinite() {
        return if x > 0.0 { "Infinity" } else { "-Infinity" }.into();
    }
    if x == 0.0 {
        return "0".into();
    }
    let a = x.abs();
    if a >= 1e21 || a < 1e-6 {
        // Rust writes `1e21` and `1.5e-7`; JavaScript `1e+21` and `1.5e-7`.
        let t = format!("{:e}", x);
        return match t.split_once('e') {
            Some((m, e)) if !e.starts_with('-') => format!("{}e+{}", m, e),
            _ => t,
        };
    }
    format!("{}", x)
}

/// `String(v)`.
pub fn to_str(v: &V) -> String {
    match v {
        V::Nil => "undefined".into(),
        V::Bool(b) => b.to_string(),
        V::Int(n) => n.to_string(),
        V::Float(x) => show_number(*x),
        V::Str(t) => t.to_string(),
        V::List(items) => items
            .borrow()
            .iter()
            .map(|x| if matches!(x, V::Nil) { String::new() } else { to_str(x) })
            .collect::<Vec<_>>()
            .join(","),
        V::Rec(_) | V::Obj(_) => "[object Object]".into(),
        other => show(other),
    }
}

/// `a + b`: text if either side is text (or a list or object), else a number.
pub fn add(a: &V, b: &V) -> V {
    let texty = |v: &V| matches!(v, V::Str(_) | V::List(_) | V::Rec(_) | V::Obj(_));
    if texty(a) || texty(b) {
        return string(to_str(a) + &to_str(b));
    }
    if let (V::Int(x), V::Int(y)) = (a, b) {
        if let Some(n) = x.checked_add(*y) {
            return V::Int(n);
        }
    }
    V::Float(number(a) + number(b))
}

/// `parseFloat(text)`: the longest number at the start, or NaN.
pub fn parse_float(t: &str) -> f64 {
    let t = t.trim_start();
    let b = t.as_bytes();
    let mut i = 0;
    if i < b.len() && (b[i] == b'+' || b[i] == b'-') {
        i += 1;
    }
    if t[i..].starts_with("Infinity") {
        return if b.first() == Some(&b'-') { f64::NEG_INFINITY } else { f64::INFINITY };
    }
    let digits = |i: &mut usize| {
        let start = *i;
        while *i < b.len() && b[*i].is_ascii_digit() {
            *i += 1;
        }
        *i > start
    };
    let mut any = digits(&mut i);
    if i < b.len() && b[i] == b'.' {
        let mut j = i + 1;
        if digits(&mut j) || any {
            any = true;
            i = j;
        }
    }
    if !any {
        return f64::NAN;
    }
    if i < b.len() && (b[i] == b'e' || b[i] == b'E') {
        let mut j = i + 1;
        if j < b.len() && (b[j] == b'+' || b[j] == b'-') {
            j += 1;
        }
        if digits(&mut j) {
            i = j;
        }
    }
    t[..i].parse().unwrap_or(f64::NAN)
}

/// `/pattern/flags.exec(text)`: the match and its groups (nil for a group
/// that took no part), or nil.
fn exec(pattern: &str, flags: &str, text: &str) -> R {
    let mut inline = String::new();
    for (f, c) in [('i', 'i'), ('m', 'm'), ('s', 's')] {
        if flags.contains(f) {
            inline.push(c);
        }
    }
    let full = if inline.is_empty() { pattern.to_string() } else { format!("(?{}){}", inline, pattern) };
    let r = match regex::Regex::new(&full) {
        Ok(r) => r,
        Err(e) => return panic(format!("this regular expression isn't supported: /{}/{} ({})", pattern, flags, e)),
    };
    Ok(match r.captures(text) {
        Some(c) => list(c.iter().map(|g| g.map(|m| s(m.as_str())).unwrap_or(V::Nil)).collect()),
        None => V::Nil,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_print_and_parse_like_javascript() {
        assert_eq!(show_number(100.0), "100");
        assert_eq!(show_number(1.5), "1.5");
        assert_eq!(show_number(-0.0), "0");
        assert_eq!(show_number(1e21), "1e+21");
        assert_eq!(show_number(1.5e-7), "1.5e-7");
        assert_eq!(show_number(0.1 + 0.2), "0.30000000000000004");
        assert_eq!(parse_float("  -1.5e3ms"), -1500.0);
        assert_eq!(parse_float(".5"), 0.5);
        assert_eq!(parse_float("5."), 5.0);
        assert!(parse_float("ms").is_nan());
        assert_eq!(number(&s(" 12 ")), 12.0);
        assert!(number(&s("12px")).is_nan());
    }

    #[test]
    fn plus_and_exec() {
        assert_eq!(to_str(&add(&V::Int(3), &s("d"))), "3d");
        assert_eq!(to_str(&add(&V::Float(2.0), &s(" ms"))), "2 ms");
        assert!(matches!(add(&V::Int(2), &V::Int(3)), V::Int(5)));
        let Ok(m) = exec(r"^(\d+) *(ms|s)?$", "i", "10") else { panic!() };
        assert_eq!(show(&m), "[\"10\", \"10\", nil]");
    }
}
