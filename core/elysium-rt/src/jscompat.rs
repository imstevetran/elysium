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
        "sub" => V::Float(number(&v(0)) - number(&v(1))),
        "mul" => V::Float(number(&v(0)) * number(&v(1))),
        // `<` and friends: text by UTF-16 units, anything else as numbers (NaN: false).
        "compare" => V::Bool({
            let (x, op, y) = (v(0), to_str(&v(1)), v(2));
            let order = match (&x, &y) {
                (V::Str(p), V::Str(q)) => Some(p.encode_utf16().cmp(q.encode_utf16())),
                _ => number(&x).partial_cmp(&number(&y)),
            };
            match (order, op.as_str()) {
                (None, _) => false,
                (Some(o), "<") => o.is_lt(),
                (Some(o), ">") => o.is_gt(),
                (Some(o), "<=") => o.is_le(),
                (Some(o), ">=") => o.is_ge(),
                _ => return Some(panic(format!("no comparison `{}`", op))),
            }
        }),
        "mod" => V::Float(number(&v(0)) % number(&v(1))),
        "parseFloat" => V::Float(parse_float(&to_str(&v(0)))),
        "isFinite" => V::Bool(number(&v(0)).is_finite()),
        "isNaN" => V::Bool(number(&v(0)).is_nan()),
        "round" => V::Float((number(&v(0)) + 0.5).floor()),
        "exec" => return Some(exec(&to_str(&v(0)), &to_str(&v(1)), &to_str(&v(2)))),
        // A regular expression with `g` or `y` remembers where it got to.
        // `f(a, b)` for a function kept as a value: missing arguments are
        // nil, extra ones left out, as in JavaScript.
        "invoke" => {
            let args = match v(1) {
                V::List(l) => l.borrow().clone(),
                _ => Vec::new(),
            };
            return Some(match v(0) {
                f @ V::Fun(_) => crate::value::call(&f, args),
                other => panic(format!("TypeError: {} is not a function", to_str(&other))),
            });
        }
        "regexState" => rec(vec![("lastIndex", V::Float(0.0)), ("index", V::Float(0.0))]),
        "execFrom" => return Some(exec_from(&v(0), &to_str(&v(1)), &to_str(&v(2)), &to_str(&v(3)))),
        "replace" => return Some(replace(&to_str(&v(0)), &to_str(&v(1)), &to_str(&v(2)), &to_str(&v(3)))),
        "nullValue" => null(),
        "get" => return Some(get(&v(0), &v(1))),
        "set" => return Some(set(&v(0), &v(1), v(2))),
        "isArray" => V::Bool(matches!(v(0), V::List(_))),
        // `new Array(n)`: n empty places.
        "array" => list(vec![V::Nil; number(&v(0)).max(0.0) as usize]),
        "setLength" => match v(0) {
            V::List(items) => {
                let n = number(&v(1)).max(0.0) as usize;
                items.borrow_mut().resize(n, V::Nil);
                v(1)
            }
            other => return Some(panic(format!("can't set the length of {}", type_of(&other)))),
        },
        "keys" => match v(0) {
            V::Rec(r) => list(r.borrow().iter().filter(|(k, _)| &**k != "__class").map(|(k, _)| s(k)).collect()),
            V::List(items) => list((0..items.borrow().len()).map(|i| string(i.to_string())).collect()),
            V::Str(t) => list((0..t.encode_utf16().count()).map(|i| string(i.to_string())).collect()),
            other => return Some(panic(format!("Object.keys needs an object, got {}", type_of(&other)))),
        },
        "filter" | "every" | "some" | "forEach" => return Some(each(name, &v(0), &v(1))),
        "sort" => return Some(sort(&v(0), &v(1))),
        "push" => match v(0) {
            V::List(items) => {
                items.borrow_mut().extend(a.iter().skip(1).cloned());
                V::Float(items.borrow().len() as f64)
            }
            other => return Some(panic(format!("push needs a list, got {}", type_of(&other)))),
        },
        "indexOf" => V::Float(index_of(&v(0), &v(1), &v(2))),
        "lastIndexOf" => V::Float(last_index_of(&v(0), &v(1), &v(2))),
        "extname" => V::Str(extname(&to_str(&v(0))).into()),
        "substr" => {
            let units: Vec<u16> = to_str(&v(0)).encode_utf16().collect();
            let n = units.len() as f64;
            let start = integer(&v(1));
            let start = if start < 0.0 { (n + start).max(0.0) } else { start.min(n) };
            let len = if matches!(v(2), V::Nil) { n } else { integer(&v(2)).max(0.0) };
            let end = (start + len).min(n);
            string(if end <= start { String::new() } else { String::from_utf16_lossy(&units[start as usize..end as usize]) })
        }
        "slice" => {
            let bounds = |n: usize| -> (usize, usize) {
                let n = n as f64;
                let at = |x: &V, d: f64| -> f64 {
                    if matches!(x, V::Nil) {
                        return d;
                    }
                    let i = integer(x);
                    if i < 0.0 { (n + i).max(0.0) } else { i.min(n) }
                };
                let (a, b) = (at(&v(1), 0.0), at(&v(2), n));
                (a as usize, b.max(a) as usize)
            };
            match v(0) {
                V::List(items) => {
                    let items = items.borrow();
                    let (a, b) = bounds(items.len());
                    list(items[a..b].to_vec())
                }
                other => {
                    let units: Vec<u16> = to_str(&other).encode_utf16().collect();
                    let (a, b) = bounds(units.len());
                    string(String::from_utf16_lossy(&units[a..b]))
                }
            }
        }
        "instanceOf" => V::Bool(match v(0) {
            V::Rec(r) => r.borrow().iter().any(|(k, x)| &**k == "__class" && matches!(x, V::Str(t) if **t == *to_str(&v(1)))),
            _ => false,
        }),
        "bit" => {
            let (x, y) = (int32(&v(0)), int32(&v(2)));
            V::Float(match &*to_str(&v(1)) {
                "|" => (x | y) as f64,
                "&" => (x & y) as f64,
                "^" => (x ^ y) as f64,
                "<<" => x.wrapping_shl(y as u32 & 31) as f64,
                ">>" => x.wrapping_shr(y as u32 & 31) as f64,
                ">>>" => ((x as u32) >> (y as u32 & 31)) as f64,
                other => return Some(panic(format!("no bit operator `{}`", other))),
            })
        }
        "nullish" => V::Bool(empty(&v(0))),
        "toFixed" => string(to_fixed(number(&v(0)), number(&v(1)))),
        // Text is UTF-16 code units in JavaScript.
        "charCodeAt" => {
            let units: Vec<u16> = to_str(&v(0)).encode_utf16().collect();
            let i = number(&v(1));
            let i = if i.is_nan() { 0.0 } else { i.trunc() };
            V::Float(if i < 0.0 || i >= units.len() as f64 { f64::NAN } else { units[i as usize] as f64 })
        }
        "substring" => {
            let units: Vec<u16> = to_str(&v(0)).encode_utf16().collect();
            let clamp = |x: &V, default: usize| -> usize {
                if matches!(x, V::Nil) {
                    return default;
                }
                let n = number(x);
                if n.is_nan() { 0 } else { n.trunc().clamp(0.0, units.len() as f64) as usize }
            };
            let (a, b) = (clamp(&v(1), 0), clamp(&v(2), units.len()));
            let (a, b) = if a > b { (b, a) } else { (a, b) };
            string(String::from_utf16_lossy(&units[a..b]))
        }
        "search" => {
            let text = to_str(&v(0));
            let r = match regex(&to_str(&v(1)), &to_str(&v(2))) {
                Ok(r) => r,
                Err(e) => return Some(Err(e)),
            };
            V::Float(match r.find(&text) {
                Ok(Some(m)) => text[..m.start()].encode_utf16().count() as f64,
                Ok(None) => -1.0,
                Err(e) => return Some(panic(format!("the regular expression failed: {}", e))),
            })
        }
        "parseInt" => V::Float(parse_int(&to_str(&v(0)), &v(1))),
        "numberIsFinite" => V::Bool(matches!(v(0), V::Int(_)) || matches!(v(0), V::Float(x) if x.is_finite())),
        "join" => match v(0) {
            V::List(items) => {
                let sep = if matches!(v(1), V::Nil) { ",".to_string() } else { to_str(&v(1)) };
                string(items.borrow().iter().map(|x| if empty(x) { String::new() } else { to_str(x) }).collect::<Vec<_>>().join(&sep))
            }
            other => return Some(panic(format!("join needs a list, got {}", type_of(&other)))),
        },
        "split" => {
            let (text, sep) = (to_str(&v(0)), to_str(&v(1)));
            if sep.is_empty() {
                list(text.chars().map(|c| string(c.to_string())).collect())
            } else {
                list(text.split(sep.as_str()).map(s).collect())
            }
        }
        "map" => {
            let V::List(items) = v(0) else { return Some(panic(format!("map needs a list, got {}", type_of(&v(0))))) };
            let items: Vec<V> = items.borrow().clone();
            let mut out = Vec::with_capacity(items.len());
            for (i, x) in items.iter().enumerate() {
                match crate::value::call(&v(1), vec![x.clone(), V::Int(i as i64), v(0)]) {
                    Ok(r) => out.push(r),
                    Err(e) => return Some(Err(e)),
                }
            }
            list(out)
        }
        _ => return None,
    }))
}

/// `typeof v`.
/// JavaScript's `null`: the record `{"__js": "null"}` (nil is `undefined`).
pub fn null() -> V {
    crate::value::rec(vec![("__js", s("null"))])
}

pub fn is_null(v: &V) -> bool {
    match v {
        V::Rec(r) => {
            let r = r.borrow();
            r.len() == 1 && &*r[0].0 == "__js" && matches!(&r[0].1, V::Str(t) if &**t == "null")
        }
        _ => false,
    }
}

/// `undefined` or `null`, as `x == null` asks.
fn empty(v: &V) -> bool {
    matches!(v, V::Nil) || is_null(v)
}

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
    if is_null(v) {
        return false;
    }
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
    if is_null(v) {
        return 0.0;
    }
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
    if is_null(v) {
        return "null".into();
    }
    match v {
        V::Nil => "undefined".into(),
        V::Bool(b) => b.to_string(),
        V::Int(n) => n.to_string(),
        V::Float(x) => show_number(*x),
        V::Str(t) => t.to_string(),
        V::List(items) => items
            .borrow()
            .iter()
            .map(|x| if empty(x) { String::new() } else { to_str(x) })
            .collect::<Vec<_>>()
            .join(","),
        V::Rec(_) | V::Obj(_) => "[object Object]".into(),
        other => show(other),
    }
}

/// `a + b`: text if either side is text (or a list or object), else a number.
pub fn add(a: &V, b: &V) -> V {
    let texty = |v: &V| matches!(v, V::Str(_) | V::List(_) | V::Rec(_) | V::Obj(_)) && !is_null(v);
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

thread_local! {
    static REGEXES: std::cell::RefCell<std::collections::HashMap<(String, String), std::rc::Rc<fancy_regex::Regex>>> = Default::default();
}

/// A JavaScript regular expression (lookaround included), compiled once.
fn regex(pattern: &str, flags: &str) -> Result<std::rc::Rc<fancy_regex::Regex>, Ctl> {
    let key = (pattern.to_string(), flags.to_string());
    if let Some(r) = REGEXES.with(|m| m.borrow().get(&key).cloned()) {
        return Ok(r);
    }
    let inline: String = ['i', 'm', 's'].into_iter().filter(|f| flags.contains(*f)).collect();
    let full = if inline.is_empty() { pattern.to_string() } else { format!("(?{}){}", inline, pattern) };
    match fancy_regex::Regex::new(&full) {
        Ok(r) => {
            let r = std::rc::Rc::new(r);
            REGEXES.with(|m| m.borrow_mut().insert(key, r.clone()));
            Ok(r)
        }
        Err(e) => panic(format!("this regular expression isn't supported: /{}/{} ({})", pattern, flags, e)),
    }
}

/// A number as an integer, JavaScript's way (NaN is 0).
fn integer(v: &V) -> f64 {
    let n = number(v);
    if n.is_nan() { 0.0 } else { n.trunc() }
}

/// JavaScript's ToInt32, for bit operators.
fn int32(v: &V) -> i32 {
    let n = number(v);
    if !n.is_finite() {
        return 0;
    }
    (n.trunc().rem_euclid(4294967296.0) as u64 as u32) as i32
}

/// A list index from a key (`"2"` too), if it is one.
fn index(key: &V) -> Option<usize> {
    let n = match key {
        V::Int(i) => *i as f64,
        V::Float(x) => *x,
        V::Str(t) => t.parse::<f64>().ok().filter(|_| !t.is_empty())?,
        _ => return None,
    };
    (n >= 0.0 && n.fract() == 0.0 && n < 4294967295.0).then_some(n as usize)
}

/// `obj[key]`: nil where JavaScript has `undefined`.
pub fn get(obj: &V, key: &V) -> R {
    Ok(match obj {
        V::List(items) => match index(key) {
            Some(i) => items.borrow().get(i).cloned().unwrap_or(V::Nil),
            None if to_str(key) == "length" => V::Float(items.borrow().len() as f64),
            None => V::Nil,
        },
        V::Str(t) => match index(key) {
            Some(i) => t.encode_utf16().nth(i).map(|u| string(String::from_utf16_lossy(&[u]))).unwrap_or(V::Nil),
            None if to_str(key) == "length" => V::Float(t.encode_utf16().count() as f64),
            None => V::Nil,
        },
        V::Rec(r) => {
            let k = to_str(key);
            r.borrow().iter().find(|(n, _)| **n == *k).map(|(_, x)| x.clone()).unwrap_or(V::Nil)
        }
        V::Nil => return panic(format!("Cannot read properties of undefined (reading '{}')", to_str(key))),
        other if is_null(other) => return panic(format!("Cannot read properties of null (reading '{}')", to_str(key))),
        _ => V::Nil,
    })
}

/// `obj[key] = value`: a list grows to take it.
pub fn set(obj: &V, key: &V, value: V) -> R {
    match obj {
        V::List(items) => match index(key) {
            Some(i) => {
                let mut items = items.borrow_mut();
                if i >= items.len() {
                    items.resize(i + 1, V::Nil);
                }
                items[i] = value.clone();
            }
            None => return panic(format!("can't set '{}' on a list", to_str(key))),
        },
        V::Rec(r) => {
            let k = to_str(key);
            let mut r = r.borrow_mut();
            match r.iter_mut().find(|(n, _)| **n == *k) {
                Some((_, x)) => *x = value.clone(),
                None => r.push((std::rc::Rc::from(k.as_str()), value.clone())),
            }
        }
        other => return panic(format!("Cannot set properties of {} (setting '{}')", type_of(other), to_str(key))),
    }
    Ok(value)
}

/// `list.filter(f)`, `every`, `some`, `forEach`: f gets (item, index, list).
fn each(name: &str, xs: &V, f: &V) -> R {
    let V::List(items) = xs else { return panic(format!("{} needs a list, got {}", name, type_of(xs))) };
    let items: Vec<V> = items.borrow().clone();
    let mut kept = Vec::new();
    for (i, x) in items.iter().enumerate() {
        let r = truthy(&crate::value::call(f, vec![x.clone(), V::Float(i as f64), xs.clone()])?);
        match name {
            "filter" if r => kept.push(x.clone()),
            "every" if !r => return Ok(V::Bool(false)),
            "some" if r => return Ok(V::Bool(true)),
            _ => {}
        }
    }
    Ok(match name {
        "filter" => list(kept),
        "every" => V::Bool(true),
        "some" => V::Bool(false),
        _ => V::Nil,
    })
}

/// `list.sort(compare)`: in place and stable, as JavaScript's is; without
/// `compare`, by the items as text.
fn sort(xs: &V, f: &V) -> R {
    let V::List(items) = xs else { return panic(format!("sort needs a list, got {}", type_of(xs))) };
    let mut v: Vec<V> = items.borrow().clone();
    // A merge sort, so a comparison that fails can stop it.
    fn merge(v: &mut Vec<V>, less: &mut dyn FnMut(&V, &V) -> Result<bool, Ctl>) -> Result<(), Ctl> {
        if v.len() < 2 {
            return Ok(());
        }
        let right = v.split_off(v.len() / 2);
        let mut left = std::mem::take(v);
        let mut right = right;
        merge(&mut left, less)?;
        merge(&mut right, less)?;
        let (mut i, mut j) = (0, 0);
        while i < left.len() && j < right.len() {
            // Take from the right only if it's strictly before: stable.
            if less(&right[j], &left[i])? {
                v.push(right[j].clone());
                j += 1;
            } else {
                v.push(left[i].clone());
                i += 1;
            }
        }
        v.extend_from_slice(&left[i..]);
        v.extend_from_slice(&right[j..]);
        Ok(())
    }
    let mut less = |a: &V, b: &V| -> Result<bool, Ctl> {
        // undefined goes last, uncompared.
        match (a, b) {
            (_, V::Nil) => return Ok(!matches!(a, V::Nil)),
            (V::Nil, _) => return Ok(false),
            _ => {}
        }
        if matches!(f, V::Nil) {
            return Ok(to_str(a).encode_utf16().lt(to_str(b).encode_utf16()));
        }
        Ok(number(&crate::value::call(f, vec![a.clone(), b.clone()])?) < 0.0)
    };
    merge(&mut v, &mut less)?;
    *items.borrow_mut() = v;
    Ok(xs.clone())
}

/// `text.indexOf(part, from)` or `list.indexOf(item, from)`.
/// Node's `path.extname(p)`: the last part's `.ext`, or "" (for `.bashrc`
/// too). Slashes at the end don't count.
fn extname(p: &str) -> String {
    let p = p.trim_end_matches('/');
    let base = p.rsplit('/').next().unwrap_or(p);
    match base.rfind('.') {
        Some(i) if i > 0 && base != ".." => base[i..].to_string(),
        _ => String::new(),
    }
}

/// `t.lastIndexOf(x, from)`: the last match at or before `from`.
fn last_index_of(target: &V, x: &V, from: &V) -> f64 {
    match target {
        V::List(items) => {
            let items = items.borrow();
            let n = items.len() as f64;
            let from = if matches!(from, V::Nil) { n - 1.0 } else { integer(from) };
            let start = if from < 0.0 { n + from } else { from.min(n - 1.0) };
            if start < 0.0 {
                return -1.0;
            }
            let same = |a: &V| match (a, x) {
                (V::Int(_) | V::Float(_), V::Int(_) | V::Float(_)) => number(a) == number(x),
                _ => crate::value::eq(a, x),
            };
            (0..=start as usize).rev().find(|&i| same(&items[i])).map_or(-1.0, |i| i as f64)
        }
        other => {
            let hay: Vec<u16> = to_str(other).encode_utf16().collect();
            let needle: Vec<u16> = to_str(x).encode_utf16().collect();
            // A missing or NaN position is the end.
            let at = if matches!(from, V::Nil) || number(from).is_nan() { f64::INFINITY } else { number(from).trunc() };
            if needle.len() > hay.len() {
                return -1.0;
            }
            let start = at.max(0.0).min((hay.len() - needle.len()) as f64) as usize;
            (0..=start).rev().find(|&i| hay[i..i + needle.len()] == needle[..]).map_or(-1.0, |i| i as f64)
        }
    }
}

fn index_of(target: &V, x: &V, from: &V) -> f64 {
    let from = if matches!(from, V::Nil) { 0.0 } else { integer(from) };
    match target {
        V::List(items) => {
            let items = items.borrow();
            let start = if from < 0.0 { (items.len() as f64 + from).max(0.0) } else { from } as usize;
            let same = |a: &V| match (a, x) {
                (V::Int(_) | V::Float(_), V::Int(_) | V::Float(_)) => number(a) == number(x),
                _ => crate::value::eq(a, x),
            };
            items.iter().enumerate().skip(start).find(|(_, a)| same(a)).map_or(-1.0, |(i, _)| i as f64)
        }
        other => {
            let hay: Vec<u16> = to_str(other).encode_utf16().collect();
            let needle: Vec<u16> = to_str(x).encode_utf16().collect();
            let start = (from.max(0.0) as usize).min(hay.len());
            if needle.is_empty() {
                return start as f64;
            }
            (start..hay.len().saturating_sub(needle.len() - 1)).find(|&i| hay[i..i + needle.len()] == needle[..]).map_or(-1.0, |i| i as f64)
        }
    }
}

/// `/pattern/flags.exec(text)`: the match and its groups (nil for a group
/// that took no part), or nil.
fn exec(pattern: &str, flags: &str, text: &str) -> R {
    let r = regex(pattern, flags)?;
    Ok(match r.captures(text) {
        Ok(Some(c)) => list(c.iter().map(|g| g.map(|m| s(m.as_str())).unwrap_or(V::Nil)).collect()),
        Ok(None) => V::Nil,
        Err(e) => return panic(format!("the regular expression /{}/ failed: {}", pattern, e)),
    })
}

/// `re.exec(text)` for a regular expression with `g` or `y`: from
/// `state.lastIndex` (in UTF-16 units, as JavaScript counts), which moves to
/// the match's end, or back to 0 when there's none; `state.index` is where
/// the match starts. With `y` the match must start right there.
fn exec_from(state: &V, pattern: &str, flags: &str, text: &str) -> R {
    let r = regex(pattern, flags)?;
    let last = integer(&get(state, &s("lastIndex"))?);
    let units = |b: usize| text[..b].encode_utf16().count() as f64;
    // The byte where UTF-16 unit `last` starts, if it's inside the text.
    let mut at = None;
    let mut count = 0.0;
    for (b, ch) in text.char_indices().chain(std::iter::once((text.len(), ' '))) {
        if count >= last {
            at = (count == last).then_some(b);
            break;
        }
        count += ch.len_utf16() as f64;
    }
    let found = match at {
        Some(at) if last >= 0.0 => match r.captures_from_pos(text, at) {
            Ok(Some(c)) if !flags.contains('y') || c.get(0).is_some_and(|m| m.start() == at) => Some(c),
            Ok(_) => None,
            Err(e) => return panic(format!("the regular expression /{}/ failed: {}", pattern, e)),
        },
        _ => None,
    };
    match found {
        Some(c) => {
            let m = c.get(0).expect("a match has group 0");
            set(state, &s("lastIndex"), V::Float(units(m.end())))?;
            set(state, &s("index"), V::Float(units(m.start())))?;
            Ok(list(c.iter().map(|g| g.map(|m| s(m.as_str())).unwrap_or(V::Nil)).collect()))
        }
        None => {
            set(state, &s("lastIndex"), V::Float(0.0))?;
            Ok(V::Nil)
        }
    }
}

/// `text.replace(/pattern/flags, replacement)`: the first match, or every
/// one with `g`; `$1`, `$&`, `$$`, `` $` `` and `$'` as in JavaScript.
fn replace(text: &str, pattern: &str, flags: &str, replacement: &str) -> R {
    let r = regex(pattern, flags)?;
    let mut out = String::new();
    let mut last = 0;
    let mut at = 0;
    while at <= text.len() {
        let c = match r.captures_from_pos(text, at) {
            Ok(Some(c)) => c,
            Ok(None) => break,
            Err(e) => return panic(format!("the regular expression /{}/ failed: {}", pattern, e)),
        };
        let m = c.get(0).expect("a match has group 0");
        out.push_str(&text[last..m.start()]);
        expand(replacement, &c, text, m.start(), m.end(), &mut out);
        last = m.end();
        if !flags.contains('g') {
            break;
        }
        // An empty match moves on by one character.
        at = if m.end() == m.start() { m.end() + text[m.end()..].chars().next().map_or(1, |ch| ch.len_utf8()) } else { m.end() };
    }
    out.push_str(&text[last.min(text.len())..]);
    Ok(string(out))
}

fn expand(t: &str, c: &fancy_regex::Captures<'_, str>, text: &str, start: usize, end: usize, out: &mut String) {
    let b: Vec<char> = t.chars().collect();
    let mut i = 0;
    while i < b.len() {
        if b[i] != '$' || i + 1 == b.len() {
            out.push(b[i]);
            i += 1;
            continue;
        }
        match b[i + 1] {
            '$' => out.push('$'),
            '&' => out.push_str(&text[start..end]),
            '`' => out.push_str(&text[..start]),
            '\'' => out.push_str(&text[end..]),
            d if d.is_ascii_digit() => {
                // Two digits if that's a group, else one.
                let one = d.to_digit(10).unwrap() as usize;
                let two = b.get(i + 2).and_then(|e| e.to_digit(10)).map(|e| one * 10 + e as usize);
                let (n, used) = match two {
                    Some(n) if n >= 1 && n < c.len() => (n, 3),
                    _ => (one, 2),
                };
                if n >= 1 && n < c.len() {
                    out.push_str(c.get(n).map(|m| m.as_str()).unwrap_or(""));
                    i += used;
                    continue;
                }
                out.push('$');
                out.push(d);
            }
            other => {
                out.push('$');
                out.push(other);
            }
        }
        i += 2;
    }
}

/// `x.toFixed(digits)`: rounded half away from zero on the exact value, as JavaScript does.
pub fn to_fixed(x: f64, digits: f64) -> String {
    let digits = if digits.is_nan() { 0 } else { digits.clamp(0.0, 100.0) as usize };
    if !x.is_finite() || x.abs() >= 1e21 {
        return show_number(x);
    }
    if x < 0.0 {
        let t = to_fixed(-x, digits as f64);
        return format!("-{}", t);
    }
    // Enough digits to see how to round: the digit after the last kept one.
    let long = format!("{:.*}", digits + 40, x);
    let (whole, frac) = long.split_once('.').unwrap_or((&long, ""));
    let mut kept: Vec<u8> = whole.bytes().chain(frac.bytes().take(digits)).collect();
    if frac.as_bytes().get(digits).is_some_and(|d| *d >= b'5') {
        let mut i = kept.len();
        loop {
            if i == 0 {
                kept.insert(0, b'1');
                break;
            }
            i -= 1;
            if kept[i] == b'9' {
                kept[i] = b'0';
            } else {
                kept[i] += 1;
                break;
            }
        }
    }
    let n = kept.len() - digits;
    let (w, f) = kept.split_at(n);
    let w = String::from_utf8_lossy(w).to_string();
    if digits == 0 {
        w
    } else {
        format!("{}.{}", w, String::from_utf8_lossy(f))
    }
}

/// `parseInt(text, radix)`.
pub fn parse_int(text: &str, radix: &V) -> f64 {
    let t = text.trim_start();
    let (neg, t) = match t.as_bytes().first() {
        Some(b'-') => (true, &t[1..]),
        Some(b'+') => (false, &t[1..]),
        _ => (false, t),
    };
    let mut r = match radix {
        V::Nil => 0,
        other => number(other) as i64,
    };
    let mut t = t;
    if (r == 0 || r == 16) && (t.starts_with("0x") || t.starts_with("0X")) {
        t = &t[2..];
        r = 16;
    }
    if r == 0 {
        r = 10;
    }
    if !(2..=36).contains(&r) {
        return f64::NAN;
    }
    let mut value = 0f64;
    let mut any = false;
    for c in t.chars() {
        match c.to_digit(r as u32) {
            Some(d) => {
                value = value * r as f64 + d as f64;
                any = true;
            }
            None => break,
        }
    }
    if !any {
        f64::NAN
    } else if neg {
        -value
    } else {
        value
    }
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
        let thousands = r"\B(?=(\d{3})+(?!\d))";
        let Ok(t) = replace("1234567.89", thousands, "g", ",") else { panic!() };
        assert_eq!(show(&t), "1,234,567.89");
        let Ok(t) = replace("1.50", r"(?:\.0*|(\.[^0]+)0+)$", "", "$1") else { panic!() };
        assert_eq!(show(&t), "1.5");
        let Ok(t) = replace("2.00", r"(?:\.0*|(\.[^0]+)0+)$", "", "$1") else { panic!() };
        assert_eq!(show(&t), "2");
    }

    #[test]
    fn to_fixed_and_parse_int() {
        assert_eq!(to_fixed(1.005, 2.0), "1.00");
        assert_eq!(to_fixed(0.5, 0.0), "1");
        assert_eq!(to_fixed(2.5, 0.0), "3");
        assert_eq!(to_fixed(-1.5, 0.0), "-2");
        assert_eq!(to_fixed(9.995, 2.0), "9.99");
        assert_eq!(to_fixed(99.995, 2.0), "100.00");
        assert_eq!(to_fixed(1024.0, 2.0), "1024.00");
        assert_eq!(parse_int(" 12px", &V::Int(10)), 12.0);
        assert!(parse_int("px", &V::Int(10)).is_nan());
        assert_eq!(parse_int("0x1f", &V::Nil), 31.0);
    }
}
