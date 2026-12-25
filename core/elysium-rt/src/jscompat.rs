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
        // `v.toString()`: an object's own toString when it has one.
        "toString" => {
            let x = v(0);
            let own = match &x {
                V::Rec(r) => r.borrow().iter().find(|(k, f)| &**k == "toString" && matches!(f, V::Fun(_))).map(|(_, f)| f.clone()),
                _ => None,
            };
            return Some(match own {
                Some(f) => crate::value::call(&f, Vec::new()),
                None => Ok(string(to_str(&x))),
            });
        }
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
        "regex" => regex_value(&to_str(&v(0)), &if matches!(v(1), V::Nil) { String::new() } else { to_str(&v(1)).to_string() }),
        // `{...a, b: 1}`: the parts' keys in order (nothing from undefined or null).
        "merge" => {
            let out = rec(vec![]);
            let parts = match v(0) {
                V::List(xs) => xs.borrow().clone(),
                _ => vec![],
            };
            for p in parts {
                match &p {
                    V::Rec(r) => {
                        if is_null(&p) {
                            continue;
                        }
                        let fields: Vec<(Str, V)> = r.borrow().iter().filter(|(k, _)| &**k != "__class").map(|(k, v)| (k.clone(), v.clone())).collect();
                        for (k, v) in fields {
                            if let Err(e) = set(&out, &V::Str(k), v) {
                                return Some(Err(e));
                            }
                        }
                    }
                    V::List(items) => {
                        let items: Vec<V> = items.borrow().clone();
                        for (i, v) in items.into_iter().enumerate() {
                            if let Err(e) = set(&out, &string(i.to_string()), v) {
                                return Some(Err(e));
                            }
                        }
                    }
                    V::Str(t) => {
                        for (i, c) in t.encode_utf16().collect::<Vec<u16>>().chunks(1).enumerate() {
                            if let Err(e) = set(&out, &string(i.to_string()), string(String::from_utf16_lossy(c))) {
                                return Some(Err(e));
                            }
                        }
                    }
                    _ => {}
                }
            }
            out
        }
        // `key in object`, `object.hasOwnProperty(key)`.
        "hasKey" => {
            let k = to_str(&v(1));
            match v(0) {
                V::Rec(r) => V::Bool(k != "__class" && r.borrow().iter().any(|(n, _)| **n == *k)),
                V::List(items) => V::Bool(k == "length" || k.parse::<usize>().is_ok_and(|i| i < items.borrow().len() && i.to_string() == k)),
                other => return Some(panic(format!("TypeError: Cannot use 'in' operator to search for '{}' in {}", k, to_str(&other)))),
            }
        }
        // What `for ... of` goes through: a list's items, text's characters.
        "collection" => collection(&to_str(&v(0)), &v(1)),
        "fromCharCode" => match v(0) {
            V::List(xs) => {
                let units: Vec<u16> = xs.borrow().iter().map(|x| { let n = number(x); if n.is_finite() { (n as i64 & 0xFFFF) as u16 } else { 0 } }).collect();
                string(String::from_utf16_lossy(&units))
            }
            _ => string(String::new()),
        },
        "typedArray" => match v(0) {
            V::Float(f) => list(vec![V::Float(0.0); if f > 0.0 { f as usize } else { 0 }]),
            V::Int(n) => list(vec![V::Float(0.0); n.max(0) as usize]),
            V::List(xs) => list(xs.borrow().iter().map(|x| V::Float(number(x))).collect()),
            _ => list(vec![]),
        },
        "arrayFrom" => {
            let x = v(0);
            let items: Vec<V> = match &x {
                V::List(xs) => xs.borrow().clone(),
                V::Str(t) => t.chars().map(|c| string(c.to_string())).collect(),
                c if collection_of(c).is_some() => match call("iterate", std::slice::from_ref(c)) {
                    Some(Ok(V::List(xs))) => xs.borrow().clone(),
                    _ => vec![],
                },
                V::Rec(_) => {
                    let n = match get(&x, &string("length".into())) {
                        Ok(V::Float(f)) if f.is_finite() && f > 0.0 => f as usize,
                        Ok(V::Int(i)) if i > 0 => i as usize,
                        _ => 0,
                    };
                    (0..n).map(|i| get(&x, &V::Float(i as f64)).unwrap_or(V::Nil)).collect()
                }
                _ => vec![],
            };
            match v(1) {
                V::Nil => list(items),
                f => {
                    let mut out = Vec::new();
                    for (i, item) in items.into_iter().enumerate() {
                        match crate::value::call(&f, vec![item, V::Float(i as f64)]) {
                            Ok(r) => out.push(r),
                            Err(e) => return Some(Err(e)),
                        }
                    }
                    list(out)
                }
            }
        }
        "iterate" => match v(0) {
            ref c if collection_of(c).is_some() => {
                let (is_set, items) = collection_of(c).expect("checked");
                let items = items.borrow();
                list(if is_set { items.clone() } else { items.chunks(2).map(|p| list(p.to_vec())).collect() })
            }
            V::List(items) => list(items.borrow().clone()),
            V::Str(t) => list(t.chars().map(|c| string(c.to_string())).collect()),
            other => return Some(panic(format!("TypeError: {} is not iterable", to_str(&other)))),
        },
        "method" => {
            let args = match v(2) {
                V::List(xs) => xs.borrow().clone(),
                _ => vec![],
            };
            return Some(method(&v(0), &to_str(&v(1)), &args));
        }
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
            let units = utf16(&v(0));
            let i = number(&v(1));
            let i = if i.is_nan() { 0.0 } else { i.trunc() };
            V::Float(if i < 0.0 || i >= units.len() as f64 { f64::NAN } else { units[i as usize] as f64 })
        }
        "substring" => {
            let units = utf16(&v(0));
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
        "numberIsNaN" => V::Bool(matches!(v(0), V::Float(x) if x.is_nan())),
        "numberIsInteger" => V::Bool(matches!(v(0), V::Int(_)) || matches!(v(0), V::Float(x) if x.is_finite() && x == x.trunc())),
        "trunc" => V::Float(number(&v(0)).trunc()),
        "sign" => {
            let n = number(&v(0));
            V::Float(if n.is_nan() || n == 0.0 { n } else { n.signum() })
        }
        "typeTag" => {
            let t = match v(0) {
                V::Nil => "Null",
                V::Bool(_) => "Boolean",
                V::Int(_) | V::Float(_) => "Number",
                V::Str(_) => "String",
                V::List(_) => "Array",
                V::Fun(_) => "Function",
                ref r @ V::Rec(_) if regex_parts(r).is_some() => "RegExp",
                ref r @ V::Rec(_) if collection_of(r).is_some() => {
                    if collection_of(r).is_some_and(|(set, _)| set) { "Set" } else { "Map" }
                }
                _ => "Object",
            };
            string(format!("[object {}]", t))
        }
        "reduce" => return Some(reduce(&v(0), &v(1), &v(2), truthy(&v(3)))),
        // `v instanceof Array` and JavaScript's other own classes.
        "builtInstanceOf" => {
            let x = v(0);
            if matches!(x, V::Nil) || is_null(&x) {
                return Some(Ok(V::Bool(false)));
            }
            let name = to_str(&v(1));
            V::Bool(match &*name {
                "Array" => matches!(x, V::List(_)),
                "Object" => !matches!(x, V::Bool(_) | V::Int(_) | V::Float(_) | V::Str(_)),
                "Function" => matches!(x, V::Fun(_)),
                "Error" => matches!(x, V::Exc(_)),
                "TypeError" | "RangeError" | "SyntaxError" => matches!(&x, V::Exc(e) if e.message.starts_with(&format!("{}:", name))),
                "RegExp" => regex_parts(&x).is_some(),
                "Map" => collection_of(&x).is_some_and(|(set, _)| !set),
                "Set" => collection_of(&x).is_some_and(|(set, _)| set),
                _ => false,
            })
        }
        // Whether o has a function of its own under the key.
        "ownFunction" => {
            let key = to_str(&v(1));
            V::Bool(match v(0) {
                V::Rec(r) => r.borrow().iter().any(|(k, x)| **k == *key && matches!(x, V::Fun(_))),
                _ => false,
            })
        }
        // `Object.assign(target, a, b)`: their own fields onto target.
        "assign" => {
            let target = v(0);
            if let V::List(sources) = v(1) {
                for src in sources.borrow().iter() {
                    match src {
                        V::Rec(r) if !is_null(src) => {
                            let fields: Vec<(String, V)> = r.borrow().iter().filter(|(k, _)| &**k != "__class").map(|(k, x)| (k.to_string(), x.clone())).collect();
                            for (k, x) in fields {
                                if let Err(e) = set(&target, &string(k), x) {
                                    return Some(Err(e));
                                }
                            }
                        }
                        V::List(items) => {
                            let items: Vec<V> = items.borrow().clone();
                            for (i, x) in items.into_iter().enumerate() {
                                if let Err(e) = set(&target, &string(i.to_string()), x) {
                                    return Some(Err(e));
                                }
                            }
                        }
                        _ => {}
                    }
                }
            }
            target
        }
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
                // `0xff`, `0o17`, `0b101` (no sign, as JavaScript reads them).
                _ if t.len() > 2 && matches!(&t[..2], "0x" | "0X" | "0o" | "0O" | "0b" | "0B") => {
                    let radix = match &t[1..2] { "x" | "X" => 16, "o" | "O" => 8, _ => 2 };
                    u128::from_str_radix(&t[2..], radix).map(|n| n as f64).unwrap_or(f64::NAN)
                }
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
/// A locale (or the first of a list) whose dotted and dotless i differ: Turkish, Azerbaijani.
fn turkic(locale: &V) -> bool {
    let first = match locale {
        V::List(items) => items.borrow().first().cloned().unwrap_or(V::Nil),
        other => other.clone(),
    };
    if matches!(first, V::Nil) {
        return false;
    }
    let tag = to_str(&first).to_lowercase();
    let lang = tag.split(['-', '_']).next().unwrap_or("");
    lang == "tr" || lang == "az"
}

thread_local! {
    /// The last text read by position, as UTF-16: a port's loop over a long
    /// text (`s.charCodeAt(i)` for each i) reads the same text again and
    /// again. The text itself is kept, so its memory can't be reused.
    static UTF16: std::cell::RefCell<Option<(std::rc::Rc<str>, std::rc::Rc<Vec<u16>>)>> = const { std::cell::RefCell::new(None) };
}

/// A value's text as UTF-16 code units (JavaScript's positions).
fn utf16(v: &V) -> std::rc::Rc<Vec<u16>> {
    let V::Str(t) = v else {
        return std::rc::Rc::new(to_str(v).encode_utf16().collect());
    };
    UTF16.with(|c| {
        if let Some((s, units)) = &*c.borrow() {
            if std::rc::Rc::ptr_eq(s, t) {
                return units.clone();
            }
        }
        let units = std::rc::Rc::new(t.encode_utf16().collect::<Vec<u16>>());
        *c.borrow_mut() = Some((t.clone(), units.clone()));
        units
    })
}

pub fn get(obj: &V, key: &V) -> R {
    // A regular expression's flags as JavaScript names them.
    if let Some((_, flags)) = regex_parts(obj) {
        let flag = |c: char| Ok(V::Bool(flags.contains(c)));
        match &*to_str(key) {
            "global" => return flag('g'),
            "ignoreCase" => return flag('i'),
            "multiline" => return flag('m'),
            "sticky" => return flag('y'),
            "unicode" => return flag('u'),
            "dotAll" => return flag('s'),
            _ => {}
        }
    }
    if let Some((is_set, items)) = collection_of(obj) {
        return Ok(if to_str(key) == "size" { V::Float((items.borrow().len() / if is_set { 1 } else { 2 }) as f64) } else { V::Nil });
    }
    // A value's prototype: a port never changes one, so an empty record.
    if !matches!(obj, V::Nil) && !is_null(obj) && to_str(key) == "__proto__" {
        return Ok(crate::value::rec(vec![]));
    }
    // `x.constructor` of a value that isn't a record: a function, as in JavaScript.
    if !matches!(obj, V::Nil | V::Rec(_)) && !is_null(obj) && to_str(key) == "constructor" {
        return Ok(crate::value::fun(|_| Ok(V::Nil)));
    }
    Ok(match obj {
        V::List(items) => match index(key) {
            Some(i) => items.borrow().get(i).cloned().unwrap_or(V::Nil),
            None if to_str(key) == "length" => V::Float(items.borrow().len() as f64),
            None => V::Nil,
        },
        V::Str(_) => match index(key) {
            Some(i) => utf16(obj).get(i).map(|u| string(String::from_utf16_lossy(&[*u]))).unwrap_or(V::Nil),
            None if to_str(key) == "length" => V::Float(utf16(obj).len() as f64),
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
/// `xs.reduce(f, start)` (start: `[]` when not given) and `reduceRight`.
fn reduce(xs: &V, f: &V, start: &V, right: bool) -> R {
    let V::List(items) = xs else { return panic(format!("TypeError: {}.reduce is not a function", to_str(xs))) };
    let items: Vec<V> = items.borrow().clone();
    let order: Vec<usize> = if right { (0..items.len()).rev().collect() } else { (0..items.len()).collect() };
    let given = match start {
        V::List(s) => s.borrow().first().cloned(),
        _ => None,
    };
    let (mut acc, skip) = match given {
        Some(s) => (s, 0),
        None => match order.first() {
            Some(&i) => (items[i].clone(), 1),
            None => return panic("TypeError: Reduce of empty array with no initial value".to_string()),
        },
    };
    for &i in &order[skip..] {
        acc = crate::value::call(f, vec![acc, items[i].clone(), V::Float(i as f64), xs.clone()])?;
    }
    Ok(acc)
}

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

/// A built-in method of text or a list, as JavaScript has it. Text is
/// counted in UTF-16 units, as JavaScript counts it.
/// A port's `new Set()` or `new Map()`: a record whose one hidden field holds
/// a set's values, or a map's keys and values one after the other, in the
/// order they came.
fn collection(kind: &str, init: &V) -> V {
    let is_set = kind == "set";
    let mut items: Vec<V> = Vec::new();
    let from = match init {
        V::Nil => vec![],
        c if collection_of(c).is_some() => match crate::jscompat::call("iterate", std::slice::from_ref(c)) {
            Some(Ok(V::List(xs))) => xs.borrow().clone(),
            _ => vec![],
        },
        V::List(xs) => xs.borrow().clone(),
        V::Str(t) => t.chars().map(|c| string(c.to_string())).collect(),
        _ => vec![],
    };
    for x in from {
        if is_set {
            if !items.iter().any(|y| same_value(y, &x)) {
                items.push(x);
            }
        } else {
            let (k, val) = match &x {
                V::List(p) => (p.borrow().first().cloned().unwrap_or(V::Nil), p.borrow().get(1).cloned().unwrap_or(V::Nil)),
                _ => (V::Nil, V::Nil),
            };
            match items.chunks(2).position(|p| same_value(&p[0], &k)) {
                Some(i) => items[i * 2 + 1] = val,
                None => items.extend([k, val]),
            }
        }
    }
    rec(vec![(if is_set { "\u{0}set" } else { "\u{0}map" }, list(items))])
}

/// A set (true) or a map, and its items, if `v` is one.
fn collection_of(v: &V) -> Option<(bool, std::rc::Rc<std::cell::RefCell<Vec<V>>>)> {
    let V::Rec(r) = v else { return None };
    let r = r.borrow();
    if r.len() != 1 {
        return None;
    }
    let (k, x) = &r[0];
    match (&**k, x) {
        ("\u{0}set", V::List(items)) => Some((true, items.clone())),
        ("\u{0}map", V::List(items)) => Some((false, items.clone())),
        _ => None,
    }
}

/// JavaScript's SameValueZero: lists and records by identity, the rest by value.
fn same_value(a: &V, b: &V) -> bool {
    match (a, b) {
        (V::List(x), V::List(y)) => std::rc::Rc::ptr_eq(x, y),
        (V::Rec(x), V::Rec(y)) => std::rc::Rc::ptr_eq(x, y),
        (V::Int(x), V::Float(y)) | (V::Float(y), V::Int(x)) => *x as f64 == *y,
        (V::Float(x), V::Float(y)) => x == y || (x.is_nan() && y.is_nan()),
        _ => eq(a, b),
    }
}

fn collection_method(t: &V, is_set: bool, items: &std::rc::Rc<std::cell::RefCell<Vec<V>>>, name: &str, a: &[V]) -> R {
    let v = |i: usize| a.get(i).cloned().unwrap_or(V::Nil);
    let step = if is_set { 1 } else { 2 };
    let find = |k: &V| items.borrow().iter().step_by(step).position(|x| same_value(x, k));
    Ok(match name {
        "has" => V::Bool(find(&v(0)).is_some()),
        "add" if is_set => {
            if find(&v(0)).is_none() {
                items.borrow_mut().push(v(0));
            }
            t.clone()
        }
        "set" if !is_set => {
            match find(&v(0)) {
                Some(i) => items.borrow_mut()[i * 2 + 1] = v(1),
                None => items.borrow_mut().extend([v(0), v(1)]),
            }
            t.clone()
        }
        "get" => match find(&v(0)) {
            Some(i) if !is_set => items.borrow()[i * 2 + 1].clone(),
            _ => V::Nil,
        },
        "delete" => match find(&v(0)) {
            Some(i) => {
                items.borrow_mut().drain(i * step..i * step + step);
                V::Bool(true)
            }
            None => V::Bool(false),
        },
        "clear" => {
            items.borrow_mut().clear();
            V::Nil
        }
        "keys" => list(items.borrow().iter().step_by(step).cloned().collect()),
        "values" => list(if is_set { items.borrow().clone() } else { items.borrow().iter().skip(1).step_by(2).cloned().collect() }),
        "entries" => list(if is_set { items.borrow().iter().map(|x| list(vec![x.clone(), x.clone()])).collect() } else { items.borrow().chunks(2).map(|p| list(p.to_vec())).collect() }),
        "forEach" => {
            let all = items.borrow().clone();
            for p in all.chunks(step) {
                let (k, x) = (p[0].clone(), p.get(1).cloned().unwrap_or_else(|| p[0].clone()));
                crate::value::call(&v(0), vec![x, k, t.clone()])?;
            }
            V::Nil
        }
        _ => return panic(format!("TypeError: {} is not a function", name)),
    })
}

fn method(t: &V, name: &str, a: &[V]) -> R {
    if let Some((is_set, items)) = collection_of(t) {
        return collection_method(t, is_set, &items, name, a);
    }
    let v = |i: usize| a.get(i).cloned().unwrap_or(V::Nil);
    // A regular expression's own methods.
    if let Some((pattern, flags)) = regex_parts(t) {
        let text = to_str(&v(0));
        let found = if flags.contains('g') || flags.contains('y') { exec_from(t, &pattern, &flags, &text)? } else { exec(&pattern, &flags, &text)? };
        return Ok(match name {
            "exec" => found,
            "test" => V::Bool(!matches!(found, V::Nil)),
            _ => return panic(format!("TypeError: {} is not a function", name)),
        });
    }
    if matches!(t, V::Str(_)) && matches!(name, "replace" | "replaceAll" | "match" | "search" | "split") {
        let text = to_str(t);
        // The pattern: a regular expression, or text (as itself to replace or
        // split by; as a pattern to match or search).
        let (pattern, flags) = match regex_parts(&v(0)) {
            Some(p) => p,
            None if matches!(name, "match" | "search") => (to_str(&v(0)), String::new()),
            None if matches!(v(0), V::Nil) && name == "split" => return Ok(list(vec![string(text)])),
            None => (escape_regex(&to_str(&v(0))), if name == "replaceAll" { "g".into() } else { String::new() }),
        };
        return match name {
            "replace" | "replaceAll" => replace_with(&text, &pattern, &flags, &v(1)),
            "search" => {
                let r = regex(&pattern, &flags)?;
                Ok(V::Float(match r.find(&text) {
                    Ok(Some(m)) => text[..m.start()].encode_utf16().count() as f64,
                    _ => -1.0,
                }))
            }
            "match" if flags.contains('g') => {
                let r = regex(&pattern, &flags)?;
                let mut all = Vec::new();
                let mut at = 0;
                while at <= text.len() {
                    let Ok(Some(m)) = r.find_from_pos(&text, at) else { break };
                    all.push(s(m.as_str()));
                    at = if m.end() == m.start() { m.end() + text[m.end()..].chars().next().map_or(1, |c| c.len_utf8()) } else { m.end() };
                }
                Ok(if all.is_empty() { V::Nil } else { list(all) })
            }
            "match" => exec(&pattern, &flags, &text),
            _ => split_regex(&text, &pattern, &flags, &v(1)),
        };
    }
    let given = |i: usize| a.get(i).is_some_and(|x| !matches!(x, V::Nil));
    // A position from the start, or from the end when negative, kept in 0..=len.
    let place = |x: &V, len: usize, d: usize| -> usize {
        if matches!(x, V::Nil) {
            return d;
        }
        let i = integer(x);
        (if i < 0.0 { (len as f64 + i).max(0.0) } else { i.min(len as f64) }) as usize
    };
    if let V::List(items) = t {
        let len = items.borrow().len();
        return Ok(match name {
            "includes" => V::Bool(index_of(t, &v(0), &v(1)) >= 0.0),
            "at" => {
                let i = integer(&v(0));
                let i = if i < 0.0 { len as f64 + i } else { i };
                if i < 0.0 || i >= len as f64 { V::Nil } else { items.borrow()[i as usize].clone() }
            }
            "concat" => {
                let mut out = items.borrow().clone();
                for x in a {
                    match x {
                        V::List(more) => out.extend(more.borrow().iter().cloned()),
                        other => out.push(other.clone()),
                    }
                }
                list(out)
            }
            "flat" => {
                let mut out = Vec::new();
                for x in items.borrow().iter() {
                    match x {
                        V::List(more) => out.extend(more.borrow().iter().cloned()),
                        other => out.push(other.clone()),
                    }
                }
                list(out)
            }
            "reverse" => {
                items.borrow_mut().reverse();
                t.clone()
            }
            "toReversed" => list(items.borrow().iter().rev().cloned().collect()),
            "pop" => items.borrow_mut().pop().unwrap_or(V::Nil),
            "shift" => {
                if len == 0 { V::Nil } else { items.borrow_mut().remove(0) }
            }
            "push" => {
                let mut b = items.borrow_mut();
                b.extend(a.iter().cloned());
                V::Float(b.len() as f64)
            }
            "unshift" => {
                let mut b = items.borrow_mut();
                for (i, x) in a.iter().enumerate() {
                    b.insert(i, x.clone());
                }
                V::Float(b.len() as f64)
            }
            "fill" => {
                let (from, to) = (place(&v(1), len, 0), place(&v(2), len, len));
                let mut b = items.borrow_mut();
                for i in from..to.max(from) {
                    b[i] = v(0);
                }
                drop(b);
                t.clone()
            }
            "splice" => {
                let start = place(&v(0), len, 0);
                let count = if a.len() < 2 { len - start } else { (integer(&v(1)).max(0.0) as usize).min(len - start) };
                let mut b = items.borrow_mut();
                let removed: Vec<V> = b.splice(start..start + count, a.iter().skip(2).cloned()).collect();
                list(removed)
            }
            _ => return panic(format!("TypeError: {} is not a function", name)),
        });
    }
    let V::Str(_) = t else { return panic(format!("TypeError: {} is not a function", name)) };
    let text = to_str(t);
    let units: Vec<u16> = text.encode_utf16().collect();
    let from_units = |u: &[u16]| String::from_utf16_lossy(u);
    let pad = |start: bool| -> V {
        let want = integer(&v(0)).max(0.0) as usize;
        let fill: Vec<u16> = if given(1) { to_str(&v(1)).encode_utf16().collect() } else { vec![32] };
        if want <= units.len() || fill.is_empty() {
            return string(text.clone());
        }
        let extra: Vec<u16> = fill.iter().cycle().take(want - units.len()).cloned().collect();
        let all = if start { [extra, units.clone()].concat() } else { [units.clone(), extra].concat() };
        string(from_units(&all))
    };
    let space = |c: char| c.is_whitespace() || c == '\u{feff}';
    Ok(match name {
        "includes" => V::Bool(index_of(t, &v(0), &v(1)) >= 0.0),
        "charAt" => {
            let i = if given(0) { integer(&v(0)) } else { 0.0 };
            if i < 0.0 || i >= units.len() as f64 { s("") } else { string(from_units(&units[i as usize..i as usize + 1])) }
        }
        "at" => {
            let i = integer(&v(0));
            let i = if i < 0.0 { units.len() as f64 + i } else { i };
            if i < 0.0 || i >= units.len() as f64 { V::Nil } else { string(from_units(&units[i as usize..i as usize + 1])) }
        }
        "codePointAt" => {
            let i = if given(0) { integer(&v(0)) } else { 0.0 };
            if i < 0.0 || i >= units.len() as f64 {
                V::Nil
            } else {
                let i = i as usize;
                let (hi, lo) = (units[i] as u32, units.get(i + 1).copied().unwrap_or(0) as u32);
                V::Float(if (0xD800..0xDC00).contains(&hi) && (0xDC00..0xE000).contains(&lo) { 0x10000 + ((hi - 0xD800) << 10) + (lo - 0xDC00) } else { hi } as f64)
            }
        }
        "padStart" => pad(true),
        "padEnd" => pad(false),
        "repeat" => {
            let n = integer(&v(0));
            if n < 0.0 || n.is_infinite() {
                return panic("RangeError: Invalid count value");
            }
            string(text.repeat(n as usize))
        }
        "trimStart" | "trimLeft" => string(text.trim_start_matches(space).to_string()),
        "trimEnd" | "trimRight" => string(text.trim_end_matches(space).to_string()),
        "concat" => string(a.iter().fold(text.clone(), |acc, x| acc + &to_str(x))),
        "toLowerCase" => string(text.to_lowercase()),
        "toUpperCase" => string(text.to_uppercase()),
        "toLocaleLowerCase" if turkic(&v(0)) => string(text.replace('İ', "i").replace('I', "ı").to_lowercase()),
        "toLocaleUpperCase" if turkic(&v(0)) => string(text.replace('i', "İ").to_uppercase()),
        "toLocaleLowerCase" => string(text.to_lowercase()),
        "toLocaleUpperCase" => string(text.to_uppercase()),
        "localeCompare" => {
            let other = to_str(&v(0));
            V::Float(match text.cmp(&other) {
                std::cmp::Ordering::Less => -1.0,
                std::cmp::Ordering::Equal => 0.0,
                std::cmp::Ordering::Greater => 1.0,
            })
        }
        _ => return panic(format!("TypeError: {} is not a function", name)),
    })
}

/// A regular expression as a value: a record with its pattern and flags,
/// and `lastIndex` for one with `g` or `y`.
fn regex_value(pattern: &str, flags: &str) -> V {
    rec(vec![("__re", V::Bool(true)), ("source", s(pattern)), ("flags", s(flags)), ("lastIndex", V::Float(0.0)), ("index", V::Float(0.0))])
}

fn regex_parts(v: &V) -> Option<(String, String)> {
    let V::Rec(r) = v else { return None };
    let r = r.borrow();
    let field = |k: &str| r.iter().find(|(n, _)| &**n == k).map(|(_, v)| v.clone());
    if !matches!(field("__re"), Some(V::Bool(true))) {
        return None;
    }
    Some((to_str(&field("source")?), to_str(&field("flags")?)))
}

/// Text as a pattern that matches only itself.
fn escape_regex(t: &str) -> String {
    let mut out = String::new();
    for c in t.chars() {
        if "\\.+*?()|[]{}^$".contains(c) {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

/// `text.replace(pattern, replacement)`, the replacement text (with `$1`
/// and the rest) or a function given the match, its groups, where it starts
/// (in UTF-16 units) and the whole text.
fn replace_with(text: &str, pattern: &str, flags: &str, with: &V) -> R {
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
        match with {
            V::Fun(_) => {
                let mut args: Vec<V> = c.iter().map(|g| g.map(|m| s(m.as_str())).unwrap_or(V::Nil)).collect();
                args.push(V::Float(text[..m.start()].encode_utf16().count() as f64));
                args.push(s(text));
                out.push_str(&to_str(&crate::value::call(with, args)?));
            }
            other => expand(&to_str(other), &c, text, m.start(), m.end(), &mut out),
        }
        last = m.end();
        if !flags.contains('g') {
            break;
        }
        at = if m.end() == m.start() { m.end() + text[m.end()..].chars().next().map_or(1, |ch| ch.len_utf8()) } else { m.end() };
    }
    out.push_str(&text[last.min(text.len())..]);
    Ok(string(out))
}

/// `text.split(pattern, limit)` by a regular expression: its groups go in too.
fn split_regex(text: &str, pattern: &str, flags: &str, limit: &V) -> R {
    let r = regex(pattern, flags)?;
    let limit = if matches!(limit, V::Nil) { usize::MAX } else { integer(limit).max(0.0) as usize };
    let groups = |c: &fancy_regex::Captures<'_, str>| -> Vec<V> { c.iter().skip(1).map(|g| g.map(|m| s(m.as_str())).unwrap_or(V::Nil)).collect() };
    if text.is_empty() {
        return Ok(list(match r.captures(text) {
            Ok(Some(_)) => vec![],
            _ => vec![s("")],
        }));
    }
    let next = |b: usize| b + text[b..].chars().next().map_or(1, |c| c.len_utf8());
    let mut out = Vec::new();
    let (mut p, mut q) = (0, 0);
    while q < text.len() {
        let Ok(Some(c)) = r.captures_from_pos(text, q) else { break };
        let m = c.get(0).expect("a match has group 0");
        let (start, end) = (m.start(), m.end());
        if end == start && start >= text.len() {
            break;
        }
        if end == start && start == p {
            q = next(start);
            continue;
        }
        out.push(s(&text[p..start]));
        out.extend(groups(&c));
        p = end;
        q = if end == start { next(end) } else { end };
    }
    out.push(s(&text[p..]));
    out.truncate(limit);
    Ok(list(out))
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
