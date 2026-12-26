//! Elysium's standard modules on the native target: `console`, `fs`,
//! `string`, `regex`, `json`, `auth`, ... Each function takes its arguments
//! as a list, and behaves like the JavaScript reference runtime.

use crate::value::*;
use base64::Engine as _;
use sha2::Digest as _;
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

/// `module.name(args)`.
pub fn call_mod(module: &str, name: &str, args: Vec<V>) -> R {
    match try_call(module, name, args) {
        Some(r) => r,
        None => panic(format!("{}.{} isn't available on the native target yet", module, name)),
    }
}

/// `module.name` used as a value, such as `math.pi`.
pub fn mod_value(module: &str, name: &str) -> R {
    match (module, name) {
        ("math", "pi") | ("math", "PI") => Ok(V::Float(std::f64::consts::PI)),
        ("math", "e") | ("math", "E") => Ok(V::Float(std::f64::consts::E)),
        _ => {
            let (m, n) = (module.to_string(), name.to_string());
            Ok(fun(move |a| call_mod(&m, &n, a)))
        }
    }
}

fn f(a: &[V], i: usize) -> Result<f64, Ctl> {
    match a.get(i) {
        Some(V::Int(n)) => Ok(*n as f64),
        Some(V::Float(x)) => Ok(*x),
        other => panic(format!("expected a number, got {}", other.map(type_name).unwrap_or_else(|| "nothing".into()))),
    }
}

/// Argument `i` as text (`${a[i]}` on the other targets).
fn text(a: &[V], i: usize) -> String {
    show(&arg(a, i))
}

fn opt(a: &[V], i: usize) -> Option<V> {
    match a.get(i) {
        None | Some(V::Nil) => None,
        Some(v) => Some(v.clone()),
    }
}

fn bool_v(x: bool) -> R {
    Ok(V::Bool(x))
}

pub fn try_call(module: &str, name: &str, a: Vec<V>) -> Option<R> {
    match module {
        "console" => console(name, &a),
        "share" => crate::share::file(name, &a),
        "fs" => fs(name, &a),
        "clipboard" => crate::share::clipboard(name, &a),
        "string" => string_mod(name, &a),
        "regex" => regex_mod(name, &a),
        "datetime" => datetime(name, &a),
        "math" => math(name, &a),
        "js" => crate::jscompat::call(name, &a),
        "screen" => crate::screen::module(name, &a),
        "storage" => crate::storage::call(name, &a),
        "json" => json(name, &a),
        "set" => set(name, &a),
        "dict" => dict(name, &a),
        "env" => env(name, &a),
        "process" => process(name, &a),
        "exception" => exception(name, &a),
        "unique" => unique(name, &a),
        "auth" => auth(name, &a),
        "game" => crate::game::call(name, &a),
        "server" => crate::server::call_module(name, &a),
        "gpio" => crate::gpio::call(name, &a),
        "i2c" => crate::i2c::call(name, &a),
        "mqtt" => crate::mqtt::call(name, &a),
        "tcp" => crate::tcp::call(name, &a),
        "timer" => crate::timer::call(name, &a),
        "nav" => Some(crate::nav::call(name, &a)),
        "sqlite" => crate::sqlite::call(name, &a),
        "spi" => crate::spi::call(name, &a),
        "bits" => bits(name, &a),
        // A computer (or a Raspberry Pi) is on its own network already;
        // an ESP32 joins one (--target arduino).
        "wifi" => match name {
            "connect" | "connected" => Some(Ok(V::Bool(true))),
            _ => None,
        },
        "parent" => crate::spawn::parent(name, &a),
        "transport" => match name {
            "get" | "delete" => Some(http_sync(&name.to_uppercase(), &text(&a, 0), None, opt(&a, 1))),
            "post" | "put" | "patch" => Some(http_sync(&name.to_uppercase(), &text(&a, 0), opt(&a, 1), opt(&a, 2))),
            _ => None,
        },
        "http" => match name {
            "request" => Some(http_sync(&text(&a, 0).to_uppercase(), &text(&a, 1), opt(&a, 2), opt(&a, 3))),
            "get" => Some(http_sync("GET", &text(&a, 0), None, opt(&a, 1))),
            "post" => Some(http_sync("POST", &text(&a, 0), opt(&a, 1), opt(&a, 2))),
            _ => None,
        },
        "worker" | "webworker" => worker(name, &a),
        _ => None,
    }
}

// ---------- console ----------

fn console(name: &str, a: &[V]) -> Option<R> {
    Some(match name {
        "print" | "log" | "info" | "debug" => print(a.to_vec()),
        "write" => {
            write_out(&a.iter().map(show).collect::<String>());
            Ok(V::Nil)
        }
        "warn" | "error" => {
            write_err(&format!("{}\n", a.iter().map(show).collect::<String>()));
            Ok(V::Nil)
        }
        "readLine" => Ok(read_line()),
        "readAll" => {
            let mut all = String::new();
            let _ = std::io::Read::read_to_string(&mut std::io::stdin(), &mut all);
            Ok(string(all))
        }
        _ => return None,
    })
}

// ---------- fs ----------

fn fs(name: &str, a: &[V]) -> Option<R> {
    use std::fs as sfs;
    let p = text(a, 0);
    Some(match name {
        "readFile" => Ok(sfs::read_to_string(&p).map(string).unwrap_or(V::Nil)),
        "writeFile" => bool_v(sfs::write(&p, show(&arg(a, 1))).is_ok()),
        // Bytes as numbers from 0 to 255 (a picture, a sound): a number past
        // that keeps its lowest 8 bits.
        "readBytes" => Ok(match sfs::read(&p) {
            Ok(bytes) => list(bytes.into_iter().map(|b| V::Int(b as i64)).collect()),
            Err(_) => V::Nil,
        }),
        "writeBytes" => {
            let bytes: Vec<u8> = match arg(a, 1) {
                V::List(l) => l.borrow().iter().map(|v| match v {
                    V::Int(i) => *i as u8,
                    V::Float(f) => *f as i64 as u8,
                    _ => 0,
                }).collect(),
                _ => Vec::new(),
            };
            bool_v(sfs::write(&p, bytes).is_ok())
        }
        "appendFile" => {
            use std::io::Write as _;
            let ok = sfs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(&p)
                .and_then(|mut file| file.write_all(show(&arg(a, 1)).as_bytes()))
                .is_ok();
            bool_v(ok)
        }
        "exists" => bool_v(std::path::Path::new(&p).exists()),
        "remove" => {
            let path = std::path::Path::new(&p);
            bool_v(if path.is_dir() { sfs::remove_dir_all(path).is_ok() } else { sfs::remove_file(path).is_ok() })
        }
        "removeFile" => bool_v(sfs::remove_file(&p).is_ok()),
        "createDir" => bool_v(sfs::create_dir_all(&p).is_ok()),
        "removeDir" => bool_v(sfs::remove_dir_all(&p).is_ok()),
        "rename" => bool_v(sfs::rename(&p, text(a, 1)).is_ok()),
        "copyFile" => bool_v(sfs::copy(&p, text(a, 1)).is_ok()),
        "listDir" => match sfs::read_dir(&p) {
            Ok(entries) => {
                let mut names: Vec<String> =
                    entries.filter_map(|e| e.ok()).map(|e| e.file_name().to_string_lossy().to_string()).collect();
                names.sort();
                Ok(list(names.into_iter().map(string).collect()))
            }
            Err(_) => Ok(list(vec![])),
        },
        _ => return None,
    })
}

// ---------- bytes ----------
// Strings are text (UTF-8 when encoded). Decoding bytes that aren't text
// gives a string of byte values (one char per byte), which the encoders
// write back as those bytes.

thread_local! {
    static BINARY: RefCell<HashSet<String>> = RefCell::new(HashSet::new());
}

pub fn bytes_of(v: &V) -> Vec<u8> {
    let t = show(v);
    if BINARY.with(|b| b.borrow().contains(&t)) {
        return t.chars().map(|c| c as u32 as u8).collect();
    }
    t.into_bytes()
}

pub fn from_bytes(b: Vec<u8>) -> V {
    match String::from_utf8(b) {
        Ok(t) => string(t),
        Err(e) => {
            let t: String = e.into_bytes().into_iter().map(|x| x as char).collect();
            BINARY.with(|set| {
                let mut set = set.borrow_mut();
                if set.len() > 10000 {
                    set.clear();
                }
                set.insert(t.clone());
            });
            string(t)
        }
    }
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{:02x}", x)).collect()
}

pub(crate) fn encode(b: &[u8], enc: &str) -> String {
    match enc {
        "hex" => hex(b),
        "base64url" => base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(b),
        _ => base64::engine::general_purpose::STANDARD.encode(b),
    }
}

fn from_b64(v: &V) -> Option<Vec<u8>> {
    let t = show(v).replace('-', "+").replace('_', "/");
    let body = t.trim_end_matches('=');
    if t.len() - body.len() > 2 || !body.chars().all(|c| c.is_ascii_alphanumeric() || c == '+' || c == '/') {
        return None;
    }
    let padded = format!("{}{}", body, "=".repeat((4 - body.len() % 4) % 4));
    base64::engine::general_purpose::STANDARD.decode(padded).ok()
}

fn sha256(b: &[u8]) -> Vec<u8> {
    sha2::Sha256::digest(b).to_vec()
}

fn md5(b: &[u8]) -> Vec<u8> {
    md5::Md5::digest(b).to_vec()
}

fn hmac_sha256(key: &[u8], data: &[u8]) -> Vec<u8> {
    use hmac::Mac as _;
    let mut m = <hmac::Hmac<sha2::Sha256> as hmac::Mac>::new_from_slice(key).expect("any key length");
    m.update(data);
    m.finalize().into_bytes().to_vec()
}

fn pbkdf2_hex(password: &[u8], salt: &[u8], rounds: u32) -> String {
    let mut out = [0u8; 32];
    pbkdf2::pbkdf2_hmac::<sha2::Sha256>(password, salt, rounds, &mut out);
    hex(&out)
}

fn random_bytes(n: usize) -> Vec<u8> {
    // /dev/urandom where there is one; otherwise the runtime's generator.
    use std::io::Read as _;
    let mut b = vec![0u8; n];
    if std::fs::File::open("/dev/urandom").and_then(|mut file| file.read_exact(&mut b)).is_ok() {
        return b;
    }
    b.iter_mut().for_each(|x| *x = (random() * 256.0) as u8);
    b
}

pub fn uuid() -> String {
    let mut b = random_bytes(16);
    b[6] = (b[6] & 0x0f) | 0x40;
    b[8] = (b[8] & 0x3f) | 0x80;
    let h = hex(&b);
    format!("{}-{}-{}-{}-{}", &h[0..8], &h[8..12], &h[12..16], &h[16..20], &h[20..])
}

// ---------- string ----------

fn string_mod(name: &str, a: &[V]) -> Option<R> {
    let first = arg(a, 0);
    Some(match name {
        "sha256" => Ok(string(hex(&sha256(&bytes_of(&first))))),
        "md5" => Ok(string(hex(&md5(&bytes_of(&first))))),
        "hmac" => {
            let enc = opt(a, 2).map(|v| show(&v)).unwrap_or_else(|| "hex".into());
            if !matches!(enc.as_str(), "hex" | "base64" | "base64url") {
                return Some(panic(format!("string.hmac gives hex, base64 or base64url, not {}", json_quote(&enc))));
            }
            Ok(string(encode(&hmac_sha256(&bytes_of(&arg(a, 1)), &bytes_of(&first)), &enc)))
        }
        "hexEncode" => Ok(string(hex(&bytes_of(&first)))),
        "hexDecode" => {
            let t = show(&first);
            if t.len() % 2 != 0 || !t.chars().all(|c| c.is_ascii_hexdigit()) {
                return Some(Ok(V::Nil));
            }
            let b: Vec<u8> = (0..t.len()).step_by(2).map(|i| u8::from_str_radix(&t[i..i + 2], 16).unwrap()).collect();
            Ok(from_bytes(b))
        }
        "base64Encode" => Ok(string(encode(&bytes_of(&first), "base64"))),
        "base64urlEncode" => Ok(string(encode(&bytes_of(&first), "base64url"))),
        "base64Decode" | "base64urlDecode" => Ok(from_b64(&first).map(from_bytes).unwrap_or(V::Nil)),
        "pbkdf2" => {
            let rounds = match opt(a, 2) {
                Some(V::Int(n)) => n.max(1) as u32,
                _ => 100000,
            };
            Ok(string(pbkdf2_hex(&bytes_of(&first), &bytes_of(&arg(a, 1)), rounds)))
        }
        "uuid" => Ok(string(uuid())),
        // Text as its UTF-8 bytes, and back (nil for bytes that aren't UTF-8).
        "toBytes" => Ok(list(bytes_of(&first).into_iter().map(|b| V::Int(b as i64)).collect())),
        "fromBytes" => {
            let bytes: Vec<u8> = match &first {
                V::List(l) => l.borrow().iter().map(|v| match v {
                    V::Int(i) => *i as u8,
                    V::Float(f) => *f as i64 as u8,
                    _ => 0,
                }).collect(),
                _ => Vec::new(),
            };
            Ok(match String::from_utf8(bytes) {
                Ok(t) => string(t),
                Err(_) => V::Nil,
            })
        }
        // Every string method, with the string first: string.trim(s).
        _ => return string_method(&show(&first), name, &a[1.min(a.len())..]),
    })
}

// ---------- regex ----------

thread_local! {
    static REGEXES: RefCell<HashMap<String, Rc<regex::Regex>>> = RefCell::new(HashMap::new());
}

fn re(pattern: &str) -> Result<Rc<regex::Regex>, Ctl> {
    if let Some(r) = REGEXES.with(|m| m.borrow().get(pattern).cloned()) {
        return Ok(r);
    }
    match regex::Regex::new(pattern) {
        Ok(r) => {
            let r = Rc::new(r);
            REGEXES.with(|m| m.borrow_mut().insert(pattern.to_string(), r.clone()));
            Ok(r)
        }
        Err(e) => panic(format!("bad regular expression {}: {}", json_quote(pattern), e)),
    }
}

fn regex_mod(name: &str, a: &[V]) -> Option<R> {
    if !matches!(name, "test" | "match" | "matchAll" | "search" | "replace" | "split") {
        return None;
    }
    let r = match re(&text(a, 0)) {
        Ok(r) => r,
        Err(e) => return Some(Err(e)),
    };
    let subject = text(a, 1);
    Some(match name {
        "test" => bool_v(r.is_match(&subject)),
        "match" => Ok(r.find(&subject).map(|m| s(m.as_str())).unwrap_or(V::Nil)),
        "matchAll" => Ok(list(r.find_iter(&subject).map(|m| s(m.as_str())).collect())),
        "search" => Ok(V::Int(r.find(&subject).map(|m| subject[..m.start()].encode_utf16().count() as i64).unwrap_or(-1))),
        // JavaScript's `$1` is Rust's `${1}`.
        "replace" => Ok(string(r.replace_all(&subject, js_replacement(&text(a, 2)).as_str()).into_owned())),
        _ => Ok(list(r.split(&subject).map(s).collect())),
    })
}

fn js_replacement(t: &str) -> String {
    let mut out = String::new();
    let mut chars = t.chars().peekable();
    while let Some(c) = chars.next() {
        if c != '$' {
            out.push(c);
            continue;
        }
        match chars.peek() {
            Some(d) if d.is_ascii_digit() => {
                let mut n = String::new();
                while let Some(d) = chars.peek().filter(|d| d.is_ascii_digit()) {
                    n.push(*d);
                    chars.next();
                }
                out.push_str(&format!("${{{}}}", n));
            }
            Some('&') => {
                chars.next();
                out.push_str("${0}");
            }
            Some('$') => {
                chars.next();
                out.push_str("$$");
            }
            _ => out.push_str("$$"),
        }
    }
    out
}

// ---------- datetime ----------

fn secs(t: &V) -> Result<i64, Ctl> {
    match t {
        V::Int(n) => Ok(*n),
        V::Float(x) => Ok(*x as i64),
        other => panic(format!("a time is a whole number of seconds, not {}", type_name(other))),
    }
}

/// A time in the local time zone (the page's, in a browser).
fn local(t: &V) -> Result<chrono::DateTime<chrono::FixedOffset>, Ctl> {
    let n = secs(t)?;
    let zone = chrono::FixedOffset::east_opt(crate::host::tz_offset_secs(n)).unwrap_or(chrono::FixedOffset::east_opt(0).unwrap());
    match chrono::DateTime::from_timestamp(n, 0) {
        Some(d) => Ok(d.with_timezone(&zone)),
        None => panic(format!("{} isn't a time", n)),
    }
}

fn iso(t: &V) -> R {
    let n = secs(t)?;
    match chrono::DateTime::from_timestamp(n, 0) {
        Some(d) => Ok(string(d.format("%Y-%m-%dT%H:%M:%S%.3fZ").to_string())),
        None => panic(format!("{} isn't a time", n)),
    }
}

fn datetime(name: &str, a: &[V]) -> Option<R> {
    use chrono::{Datelike as _, Timelike as _};
    let plus = |k: i64| -> R { Ok(V::Int(secs(&arg(a, 0))? + secs(&arg(a, 1))? * k)) };
    let part = |g: fn(&chrono::DateTime<chrono::FixedOffset>) -> i64| -> R { Ok(V::Int(g(&local(&arg(a, 0))?))) };
    Some(match name {
        "now" => Ok(V::Int((crate::host::now_ms() / 1000.0).floor() as i64)),
        // Milliseconds since 1970, to time things.
        "nowMs" => Ok(V::Int(crate::host::now_ms().floor() as i64)),
        "parse" => {
            let t = text(a, 0);
            let parsed = chrono::DateTime::parse_from_rfc3339(&t)
                .map(|d| d.timestamp())
                .or_else(|_| chrono::NaiveDateTime::parse_from_str(&t, "%Y-%m-%dT%H:%M:%S").map(|d| d.and_utc().timestamp()))
                .or_else(|_| chrono::NaiveDateTime::parse_from_str(&t, "%Y-%m-%d %H:%M:%S").map(|d| d.and_utc().timestamp()))
                .or_else(|_| {
                    chrono::NaiveDate::parse_from_str(&t, "%Y-%m-%d").map(|d| d.and_hms_opt(0, 0, 0).unwrap().and_utc().timestamp())
                });
            Ok(parsed.map(V::Int).unwrap_or(V::Nil))
        }
        "fromTimestamp" | "toString" => iso(&arg(a, 0)),
        "addSeconds" => plus(1),
        "addMinutes" => plus(60),
        "addHours" => plus(3600),
        "addDays" => plus(86400),
        "diffSeconds" => plus(-1),
        "timestamp" => Ok(arg(a, 0)),
        "year" => part(|d| d.year() as i64),
        "month" => part(|d| d.month() as i64),
        "day" => part(|d| d.day() as i64),
        "hour" => part(|d| d.hour() as i64),
        "minute" => part(|d| d.minute() as i64),
        "second" => part(|d| d.second() as i64),
        "weekday" => part(|d| d.weekday().num_days_from_sunday() as i64),
        "nextRun" => {
            let from = match arg(a, 1) {
                V::Int(n) => n,
                V::Float(f) => f as i64,
                _ => 0,
            };
            Ok(next_run_any(&text(a, 0), from).map(V::Int).unwrap_or(V::Nil))
        }
        "format" => (|| {
            let d = local(&arg(a, 0))?;
            let pattern = opt(a, 1).map(|v| show(&v)).unwrap_or_else(|| "%Y-%m-%d %H:%M:%S".into());
            let mut out = String::new();
            let mut chars = pattern.chars().peekable();
            while let Some(c) = chars.next() {
                if c == '%' {
                    let piece = match chars.peek() {
                        Some('Y') => Some(format!("{}", d.year())),
                        Some('m') => Some(format!("{:02}", d.month())),
                        Some('d') => Some(format!("{:02}", d.day())),
                        Some('H') => Some(format!("{:02}", d.hour())),
                        Some('M') => Some(format!("{:02}", d.minute())),
                        Some('S') => Some(format!("{:02}", d.second())),
                        _ => None,
                    };
                    if let Some(p) = piece {
                        chars.next();
                        out.push_str(&p);
                        continue;
                    }
                }
                out.push(c);
            }
            Ok(string(out))
        })(),
        _ => return None,
    })
}

// ---------- math ----------

fn nums_of(v: &V) -> Result<Vec<f64>, Ctl> {
    let items = match v {
        V::Str(t) => match json_parse(t) {
            V::List(l) => l.borrow().clone(),
            _ => vec![],
        },
        V::List(l) => l.borrow().clone(),
        _ => vec![],
    };
    items.iter().map(|x| f(std::slice::from_ref(x), 0)).collect()
}

fn math(name: &str, a: &[V]) -> Option<R> {
    let one = |g: fn(f64) -> f64| -> R { Ok(V::Float(g(f(a, 0)?))) };
    let two = |g: fn(f64, f64) -> f64| -> R { Ok(V::Float(g(f(a, 0)?, f(a, 1)?))) };
    Some(match name {
        "sqrt" => one(f64::sqrt),
        "sin" => one(f64::sin),
        "cos" => one(f64::cos),
        "tan" => one(f64::tan),
        "atan" => one(f64::atan),
        "asin" => one(f64::asin),
        "acos" => one(f64::acos),
        "exp" => one(f64::exp),
        "log" => one(f64::ln),
        "log10" => one(f64::log10),
        "log2" => one(f64::log2),
        "atan2" => two(f64::atan2),
        "pow" => two(f64::powf),
        "hypot" => two(f64::hypot),
        "floor" | "ceil" | "round" | "abs" | "min" | "max" => builtin(name, a.to_vec()),
        "trunc" => f(a, 0).map(|x| V::Int(x.trunc() as i64)),
        "random" => Ok(V::Float(random())),
        "square" => mul(arg(a, 0), arg(a, 0)),
        "double" => add(arg(a, 0), arg(a, 0)),
        "clamp" => (|| Ok(V::Float(f(a, 0)?.max(f(a, 1)?).min(f(a, 2)?))))(),
        "mean" => nums_of(&arg(a, 0)).map(|l| V::Float(if l.is_empty() { 0.0 } else { l.iter().sum::<f64>() / l.len() as f64 })),
        "sum" => match arg(a, 0) {
            V::List(l) => (|| {
                let mut acc = V::Int(0);
                for x in l.borrow().clone() {
                    acc = add(acc, x)?;
                }
                Ok(acc)
            })(),
            other => nums_of(&other).map(|l| V::Float(l.iter().sum())),
        },
        "dot" | "euclidean" | "cosineSimilarity" => (|| {
            let (x, y) = (nums_of(&arg(a, 0))?, nums_of(&arg(a, 1))?);
            let pairs = x.iter().zip(y.iter());
            Ok(V::Float(match name {
                "dot" => pairs.map(|(p, q)| p * q).sum(),
                "euclidean" => pairs.map(|(p, q)| (p - q) * (p - q)).sum::<f64>().sqrt(),
                _ => {
                    let (mut dot, mut na, mut nb) = (0.0, 0.0, 0.0);
                    for (p, q) in pairs {
                        dot += p * q;
                        na += p * p;
                        nb += q * q;
                    }
                    if na != 0.0 && nb != 0.0 {
                        dot / (na * nb).sqrt()
                    } else {
                        0.0
                    }
                }
            }))
        })(),
        _ => return None,
    })
}

thread_local! {
    static SEED: RefCell<u64> = RefCell::new(crate::host::seed());
}

/// A number in [0, 1) (xorshift; not for secrets).
pub fn random() -> f64 {
    SEED.with(|seed| {
        let mut x = *seed.borrow();
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        *seed.borrow_mut() = x;
        (x >> 11) as f64 / (1u64 << 53) as f64
    })
}

// ---------- JSON ----------
// Hand-written so object keys keep their order, as in JavaScript.

pub fn json_parse(t: &str) -> V {
    let mut p = JsonParser { b: t.as_bytes(), i: 0 };
    match p.value() {
        Some(v) => {
            p.ws();
            if p.i == p.b.len() {
                v
            } else {
                V::Nil
            }
        }
        None => V::Nil,
    }
}

struct JsonParser<'a> {
    b: &'a [u8],
    i: usize,
}

impl<'a> JsonParser<'a> {
    fn ws(&mut self) {
        while self.i < self.b.len() && matches!(self.b[self.i], b' ' | b'\t' | b'\n' | b'\r') {
            self.i += 1;
        }
    }

    fn eat(&mut self, word: &str) -> bool {
        if self.b[self.i..].starts_with(word.as_bytes()) {
            self.i += word.len();
            true
        } else {
            false
        }
    }

    fn value(&mut self) -> Option<V> {
        self.ws();
        match *self.b.get(self.i)? {
            b'{' => {
                self.i += 1;
                let mut fields: Vec<(Str, V)> = Vec::new();
                self.ws();
                if !self.eat("}") {
                    loop {
                        self.ws();
                        let k = self.key()?;
                        self.ws();
                        if !self.eat(":") {
                            return None;
                        }
                        let v = self.value()?;
                        match fields.iter_mut().find(|(key, _)| *key == k) {
                            Some(slot) => slot.1 = v,
                            None => fields.push((k, v)),
                        }
                        self.ws();
                        if self.eat(",") {
                            continue;
                        }
                        if self.eat("}") {
                            break;
                        }
                        return None;
                    }
                }
                Some(V::Rec(Rc::new(RefCell::new(fields))))
            }
            b'[' => {
                self.i += 1;
                let mut items = Vec::new();
                self.ws();
                if !self.eat("]") {
                    loop {
                        items.push(self.value()?);
                        self.ws();
                        if self.eat(",") {
                            continue;
                        }
                        if self.eat("]") {
                            break;
                        }
                        return None;
                    }
                }
                Some(list(items))
            }
            b'"' => match self.plain_string() {
                Some(t) => Some(V::Str(Rc::from(t))),
                None => self.string().map(string),
            },
            b't' => self.eat("true").then_some(V::Bool(true)),
            b'f' => self.eat("false").then_some(V::Bool(false)),
            b'n' => self.eat("null").then_some(V::Nil),
            _ => self.number(),
        }
    }

    fn number(&mut self) -> Option<V> {
        let start = self.i;
        while self.i < self.b.len() && matches!(self.b[self.i], b'-' | b'+' | b'.' | b'e' | b'E' | b'0'..=b'9') {
            self.i += 1;
        }
        let t = std::str::from_utf8(&self.b[start..self.i]).ok()?;
        if t.is_empty() {
            return None;
        }
        if !t.contains(['.', 'e', 'E']) {
            if let Ok(n) = t.parse::<i64>() {
                return Some(V::Int(n));
            }
        }
        t.parse::<f64>().ok().map(V::Float)
    }

    /// A string with no escapes, read in one piece (the text came from a
    /// `&str`, so a slice between two quotes is whole UTF-8).
    fn plain_string(&mut self) -> Option<&'a str> {
        if self.b.get(self.i) != Some(&b'"') {
            return None;
        }
        let start = self.i + 1;
        let mut j = start;
        while j < self.b.len() {
            match self.b[j] {
                b'"' => {
                    let t = std::str::from_utf8(&self.b[start..j]).ok()?;
                    self.i = j + 1;
                    return Some(t);
                }
                b'\\' => return None,
                _ => j += 1,
            }
        }
        None
    }

    fn key(&mut self) -> Option<Str> {
        match self.plain_string() {
            Some(t) => Some(Rc::from(t)),
            None => self.string().map(|k| Rc::from(k.as_str())),
        }
    }

    fn string(&mut self) -> Option<String> {
        if let Some(t) = self.plain_string() {
            return Some(t.to_string());
        }
        if !self.eat("\"") {
            return None;
        }
        let mut out = String::new();
        loop {
            let c = *self.b.get(self.i)?;
            match c {
                b'"' => {
                    self.i += 1;
                    return Some(out);
                }
                b'\\' => {
                    let e = *self.b.get(self.i + 1)?;
                    self.i += 2;
                    match e {
                        b'"' => out.push('"'),
                        b'\\' => out.push('\\'),
                        b'/' => out.push('/'),
                        b'b' => out.push('\u{8}'),
                        b'f' => out.push('\u{c}'),
                        b'n' => out.push('\n'),
                        b'r' => out.push('\r'),
                        b't' => out.push('\t'),
                        b'u' => {
                            let mut code = self.hex4()?;
                            if (0xD800..0xDC00).contains(&code) && self.eat("\\u") {
                                let low = self.hex4()?;
                                code = 0x10000 + ((code - 0xD800) << 10) + (low.wrapping_sub(0xDC00) & 0x3ff);
                            }
                            out.push(char::from_u32(code).unwrap_or('\u{fffd}'));
                        }
                        _ => return None,
                    }
                }
                _ => {
                    // Copy the whole UTF-8 sequence.
                    let len = match c {
                        0x00..=0x7f => 1,
                        0xc0..=0xdf => 2,
                        0xe0..=0xef => 3,
                        _ => 4,
                    };
                    out.push_str(std::str::from_utf8(self.b.get(self.i..self.i + len)?).ok()?);
                    self.i += len;
                }
            }
        }
    }

    fn hex4(&mut self) -> Option<u32> {
        let t = std::str::from_utf8(self.b.get(self.i..self.i + 4)?).ok()?;
        self.i += 4;
        u32::from_str_radix(t, 16).ok()
    }
}

pub fn json_stringify(v: &V) -> String {
    stringify(v, false)
}

/// JSON for values crossing into another language: floats keep their point
/// (`2.0`), so a Float stays a Float on the other side.
pub fn wire_stringify(v: &V) -> String {
    stringify(v, true)
}

fn stringify(v: &V, wire: bool) -> String {
    let mut out = String::new();
    write_json(&mut out, v, wire);
    out
}

/// Writes `v` as JSON onto the end of `out`: one buffer for the whole text.
fn write_json(out: &mut String, v: &V, wire: bool) {
    use std::fmt::Write as _;
    match v {
        V::Nil => out.push_str("null"),
        V::Bool(b) => out.push_str(if *b { "true" } else { "false" }),
        V::Int(n) => {
            let _ = write!(out, "{}", n);
        }
        V::Float(x) => {
            if !x.is_finite() {
                out.push_str("null");
            } else if !wire && *x == x.trunc() && x.abs() < 1e21 {
                let _ = write!(out, "{}", *x as i64);
            } else {
                out.push_str(&show_float(*x));
            }
        }
        V::Str(t) => json_quote_into(out, t),
        V::List(l) | V::Set(l) => {
            out.push('[');
            for (i, x) in l.borrow().iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                write_json(out, x, wire);
            }
            out.push(']');
        }
        V::Rec(r) => {
            out.push('{');
            for (i, (k, x)) in r.borrow().iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                json_quote_into(out, k);
                out.push(':');
                write_json(out, x, wire);
            }
            out.push('}');
        }
        V::Obj(o) => {
            out.push('{');
            for (i, (k, x)) in o.fields.borrow().iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                json_quote_into(out, k);
                out.push(':');
                write_json(out, x, wire);
            }
            out.push('}');
        }
        V::Res(r) => {
            out.push_str(if r.ok { "{\"$result\":\"ok\",\"value\":" } else { "{\"$result\":\"err\",\"error\":" });
            write_json(out, &r.value, wire);
            out.push('}');
        }
        V::Var(x) => {
            out.push_str("{\"$enum\":");
            json_quote_into(out, x.enum_name);
            out.push_str(",\"$tag\":");
            json_quote_into(out, x.tag);
            out.push('}');
        }
        V::Exc(e) => {
            out.push_str("{\"$exception\":true,\"message\":");
            json_quote_into(out, &e.message);
            out.push('}');
        }
        _ => out.push_str("null"),
    }
}

fn json(name: &str, a: &[V]) -> Option<R> {
    Some(match name {
        "buildArray" => Ok(list(a.to_vec())),
        "free" => Ok(V::Nil),
        "parse" => Ok(json_parse(&text(a, 0))),
        "stringify" => Ok(string(json_stringify(&arg(a, 0)))),
        "get" => {
            let mut o = match arg(a, 0) {
                V::Str(t) => json_parse(&t),
                other => other,
            };
            let path: Vec<String> = match arg(a, 1) {
                V::Str(t) if t.contains('.') => t.split('.').map(String::from).collect(),
                other => vec![show(&other)],
            };
            for p in path {
                let next = match &o {
                    V::Rec(r) => r.borrow().iter().find(|(key, _)| **key == *p).map(|(_, v)| v.clone()),
                    V::List(l) => p.parse::<usize>().ok().and_then(|i| l.borrow().get(i).cloned()),
                    _ => None,
                };
                match next {
                    Some(v) => o = v,
                    None => return Some(Ok(V::Nil)),
                }
            }
            Ok(o)
        }
        "buildObject" => {
            let fields: Vec<(Str, V)> = a.chunks_exact(2).map(|kv| (Rc::from(show(&kv[0]).as_str()), kv[1].clone())).collect();
            Ok(V::Rec(Rc::new(RefCell::new(fields))))
        }
        "buildMessage" => Ok(rec(vec![("role", arg(a, 0)), ("content", arg(a, 1))])),
        _ => return None,
    })
}

// ---------- set ----------

fn set_items(v: &V) -> Result<List, Ctl> {
    match v {
        V::Set(l) => Ok(l.clone()),
        other => panic(format!("expected a set, got {}", type_name(other))),
    }
}

fn set_of(items: Vec<V>) -> V {
    let mut out: Vec<V> = Vec::new();
    for x in items {
        if !out.iter().any(|y| eq(&x, y)) {
            out.push(x);
        }
    }
    V::Set(Rc::new(RefCell::new(out)))
}

fn set(name: &str, a: &[V]) -> Option<R> {
    let s0 = || set_items(&arg(a, 0));
    let x = arg(a, 1);
    Some(match name {
        "create" => Ok(set_of(vec![])),
        "free" => Ok(V::Nil),
        "add" => s0().map(|l| {
            if !l.borrow().iter().any(|y| eq(&x, y)) {
                l.borrow_mut().push(x.clone());
            }
            V::Nil
        }),
        "has" => s0().map(|l| V::Bool(l.borrow().iter().any(|y| eq(&x, y)))),
        "delete" => s0().map(|l| {
            let pos = l.borrow().iter().position(|y| eq(&x, y));
            if let Some(i) = pos {
                l.borrow_mut().remove(i);
            }
            V::Bool(pos.is_some())
        }),
        "values" => s0().map(|l| list(l.borrow().clone())),
        "length" | "size" => s0().map(|l| V::Int(l.borrow().len() as i64)),
        "clear" => s0().map(|l| {
            l.borrow_mut().clear();
            V::Nil
        }),
        "union" | "intersection" | "difference" | "subset" => (|| {
            let (p, q) = (set_items(&arg(a, 0))?, set_items(&arg(a, 1))?);
            let (p, q) = (p.borrow().clone(), q.borrow().clone());
            let in_q = |v: &V| q.iter().any(|w| eq(v, w));
            Ok(match name {
                "union" => set_of(p.iter().chain(q.iter()).cloned().collect()),
                "intersection" => set_of(p.iter().filter(|v| in_q(v)).cloned().collect()),
                "difference" => set_of(p.iter().filter(|v| !in_q(v)).cloned().collect()),
                _ => V::Bool(p.iter().all(|v| in_q(v))),
            })
        })(),
        _ => return None,
    })
}

// ---------- dict: values are handles (strings), as on the other targets ----------

thread_local! {
    static DICTS: RefCell<HashMap<String, Vec<(V, V)>>> = RefCell::new(HashMap::new());
    static COUNTS: RefCell<HashMap<&'static str, u64>> = RefCell::new(HashMap::new());
}

fn next(kind: &'static str) -> u64 {
    COUNTS.with(|c| {
        let mut c = c.borrow_mut();
        let n = c.entry(kind).or_insert(0);
        *n += 1;
        *n
    })
}

fn with_dict<T>(h: &V, f: impl FnOnce(&mut Vec<(V, V)>) -> T) -> Result<T, Ctl> {
    let key = show(h);
    let found = DICTS.with(|d| d.borrow_mut().get_mut(&key).map(f));
    match found {
        Some(t) => Ok(t),
        None => panic(format!("no dict {} (it was freed or never created)", show_in(h, true))),
    }
}

fn dict(name: &str, a: &[V]) -> Option<R> {
    let h = arg(a, 0);
    let k = arg(a, 1);
    Some(match name {
        "create" => {
            let id = format!("dict_{}", next("dict"));
            DICTS.with(|d| d.borrow_mut().insert(id.clone(), Vec::new()));
            Ok(string(id))
        }
        "set" => with_dict(&h, |d| {
            let v = arg(a, 2);
            match d.iter_mut().find(|(key, _)| eq(key, &k)) {
                Some(slot) => slot.1 = v,
                None => d.push((k.clone(), v)),
            }
            V::Nil
        }),
        "get" => with_dict(&h, |d| d.iter().find(|(key, _)| eq(key, &k)).map(|(_, v)| v.clone()).unwrap_or(V::Nil)),
        "has" => with_dict(&h, |d| V::Bool(d.iter().any(|(key, _)| eq(key, &k)))),
        "delete" => with_dict(&h, |d| {
            let pos = d.iter().position(|(key, _)| eq(key, &k));
            if let Some(i) = pos {
                d.remove(i);
            }
            V::Bool(pos.is_some())
        }),
        "keys" => with_dict(&h, |d| list(d.iter().map(|(key, _)| key.clone()).collect())),
        "values" => with_dict(&h, |d| list(d.iter().map(|(_, v)| v.clone()).collect())),
        "length" => with_dict(&h, |d| V::Int(d.len() as i64)),
        "clear" => with_dict(&h, |d| {
            d.clear();
            V::Nil
        }),
        "free" => {
            DICTS.with(|d| d.borrow_mut().remove(&show(&h)));
            Ok(V::Nil)
        }
        _ => return None,
    })
}

// ---------- env ----------

thread_local! {
    static ENV: RefCell<HashMap<String, String>> = RefCell::new(HashMap::new());
}

/// `process.run(cmd, args, input?, timeoutSeconds?)`: run a program (found
/// on the PATH), give it `input`, wait for it (at most `timeoutSeconds`, if
/// given) and return `{code, out, err}`. `code` is -1 when it couldn't start
/// or took too long; `err` then says why.
fn process(name: &str, a: &[V]) -> Option<R> {
    if name != "run" {
        return None;
    }
    let cmd = text(a, 0);
    let args: Vec<String> = match a.get(1) {
        Some(V::List(l)) => l.borrow().iter().map(|x| match x {
            V::Str(t) => t.to_string(),
            other => show(other),
        }).collect(),
        _ => Vec::new(),
    };
    let input = match a.get(2) {
        Some(V::Str(t)) => Some(t.to_string()),
        _ => None,
    };
    let limit = match a.get(3) {
        Some(V::Int(n)) if *n > 0 => Some(std::time::Duration::from_secs(*n as u64)),
        Some(V::Float(f)) if *f > 0.0 => Some(std::time::Duration::from_secs_f64(*f)),
        _ => None,
    };
    let done = |code: i64, out: String, err: String| Ok(rec(vec![("code", V::Int(code)), ("out", s(&out)), ("err", s(&err))]));
    use std::io::{Read, Write};
    use std::process::Stdio;
    let mut child = match std::process::Command::new(&cmd)
        .args(&args)
        .stdin(if input.is_some() { Stdio::piped() } else { Stdio::null() })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
    {
        Ok(c) => c,
        Err(e) => return Some(done(-1, String::new(), format!("couldn't run {}: {}", cmd, e))),
    };
    if let (Some(text), Some(mut pipe)) = (input, child.stdin.take()) {
        std::thread::spawn(move || {
            let _ = pipe.write_all(text.as_bytes());
        });
    }
    let reader = |p: Option<Box<dyn Read + Send>>| {
        std::thread::spawn(move || {
            let mut buf = Vec::new();
            if let Some(mut p) = p {
                let _ = p.read_to_end(&mut buf);
            }
            String::from_utf8_lossy(&buf).to_string()
        })
    };
    let out = reader(child.stdout.take().map(|p| Box::new(p) as Box<dyn Read + Send>));
    let err = reader(child.stderr.take().map(|p| Box::new(p) as Box<dyn Read + Send>));
    let start = std::time::Instant::now();
    let status = loop {
        match child.try_wait() {
            Ok(Some(st)) => break Some(st),
            Ok(None) if limit.is_some_and(|l| start.elapsed() >= l) => {
                let _ = child.kill();
                let _ = child.wait();
                break None;
            }
            Ok(None) => std::thread::sleep(std::time::Duration::from_millis(5)),
            Err(_) => break None,
        }
    };
    let (out, err) = (out.join().unwrap_or_default(), err.join().unwrap_or_default());
    Some(match status {
        Some(st) => done(st.code().unwrap_or(-1) as i64, out, err),
        None => done(-1, out, format!("{} took longer than {} seconds and was stopped", cmd, limit.map(|l| l.as_secs_f64()).unwrap_or(0.0))),
    })
}

fn env(name: &str, a: &[V]) -> Option<R> {
    let k = text(a, 0);
    let own = ENV.with(|e| e.borrow().get(&k).cloned());
    Some(match name {
        "get" => Ok(own.or_else(|| std::env::var(&k).ok()).map(string).unwrap_or(V::Nil)),
        "has" => bool_v(own.is_some() || std::env::var(&k).is_ok()),
        "set" => {
            ENV.with(|e| e.borrow_mut().insert(k, show(&arg(a, 1))));
            Ok(V::Nil)
        }
        "args" => Ok(list(program_args().into_iter().map(string).collect())),
        "flags" => {
            let switches: Vec<String> = match a.first() {
                Some(V::List(l)) => l.borrow().iter().map(show).collect(),
                _ => Vec::new(),
            };
            Ok(flags(&program_args(), &switches))
        }
        _ => return None,
    })
}

/// The program's arguments: those `elysium run file -- a b` passed on (in
/// `ELYSIUM_ARGS`, a JSON list), else the ones it was started with.
pub fn program_args() -> Vec<String> {
    if let Ok(given) = std::env::var("ELYSIUM_ARGS") {
        if let V::List(xs) = json_parse(&given) {
            return xs.borrow().iter().map(show).collect();
        }
    }
    std::env::args().skip(1).collect()
}

/// The program's arguments as a record (as npm's minimist reads them):
/// `--name=value` and `--name value` are text, a lone `--name` is true and
/// `--no-name` false, `-abc` is a, b and c true, and the rest go in `_`
/// (everything after `--` too). A name in `switches` never takes the next
/// argument as its value.
pub fn flags(args: &[String], switches: &[String]) -> V {
    let mut out: Vec<(String, V)> = Vec::new();
    let mut rest: Vec<V> = Vec::new();
    let set = |out: &mut Vec<(String, V)>, k: &str, v: V| match out.iter_mut().find(|(n, _)| n == k) {
        Some(slot) => slot.1 = v,
        None => out.push((k.to_string(), v)),
    };
    let mut i = 0;
    while i < args.len() {
        let a = &args[i];
        if a == "--" {
            rest.extend(args[i + 1..].iter().map(|x| string(x.clone())));
            break;
        }
        if let Some(name) = a.strip_prefix("--") {
            if let Some((k, v)) = name.split_once('=') {
                set(&mut out, k, string(v.to_string()));
            } else if let Some(k) = name.strip_prefix("no-") {
                set(&mut out, k, V::Bool(false));
            } else if !switches.iter().any(|s| s == name) && args.get(i + 1).is_some_and(|n| !n.starts_with('-')) {
                set(&mut out, name, string(args[i + 1].clone()));
                i += 1;
            } else {
                set(&mut out, name, V::Bool(true));
            }
        } else if a.len() > 1 && a.starts_with('-') && !a[1..].starts_with(|c: char| c.is_ascii_digit()) {
            for c in a[1..].chars() {
                set(&mut out, &c.to_string(), V::Bool(true));
            }
        } else {
            rest.push(string(a.clone()));
        }
        i += 1;
    }
    let mut fields = vec![("_".to_string(), list(rest))];
    fields.extend(out);
    V::Rec(std::rc::Rc::new(std::cell::RefCell::new(fields.into_iter().map(|(k, v)| (std::rc::Rc::from(k.as_str()), v)).collect())))
}

/// A line typed or piped in, without its line break; nil at the end.
fn read_line() -> V {
    let _ = std::io::Write::flush(&mut std::io::stdout());
    let mut line = String::new();
    match std::io::stdin().read_line(&mut line) {
        Ok(0) | Err(_) => V::Nil,
        Ok(_) => {
            let t = line.strip_suffix('\n').unwrap_or(&line);
            string(t.strip_suffix('\r').unwrap_or(t).to_string())
        }
    }
}

// ---------- exception ----------

fn exception(name: &str, a: &[V]) -> Option<R> {
    let x = arg(a, 0);
    Some(match name {
        "create" => Ok(V::Exc(Rc::new(Exc { message: if x.is_nil() { String::new() } else { show(&x) }, stack: String::new() }))),
        "message" => Ok(string(message_of(&x))),
        "stackTrace" => Ok(match &x {
            V::Exc(e) => s(&e.stack),
            _ => s(""),
        }),
        "print" => {
            write_err(&format!("Exception: {}\n", if x.is_nil() { "nil".into() } else { message_of(&x) }));
            Ok(V::Nil)
        }
        _ => return None,
    })
}

// ---------- unique ----------

fn unique(name: &str, a: &[V]) -> Option<R> {
    Some(match name {
        "create" => Ok(V::Uniq(Rc::new(Uniq { id: next("unique"), description: arg(a, 0) }))),
        "create_nil" => Ok(V::Uniq(Rc::new(Uniq { id: next("unique"), description: V::Nil }))),
        "description" => match arg(a, 0) {
            V::Uniq(u) => Ok(u.description.clone()),
            other => panic(format!("expected a unique value, got {}", type_name(&other))),
        },
        "toString" => Ok(string(show(&arg(a, 0)))),
        "equals" => Ok(V::Bool(match (arg(a, 0), arg(a, 1)) {
            (V::Uniq(x), V::Uniq(y)) => Rc::ptr_eq(&x, &y),
            _ => false,
        })),
        _ => return None,
    })
}

// ---------- auth (everything lives in memory for the run) ----------

#[derive(Default)]
struct AuthState {
    sessions: Vec<(String, V)>,
    api_keys: Vec<(String, V)>,
    tenants: Vec<(String, V)>,
    roles: Vec<(V, Vec<V>)>,
    perms: Vec<(V, Vec<V>)>,
}

thread_local! {
    static AUTH: RefCell<AuthState> = RefCell::new(AuthState::default());
}

fn new_id(prefix: &str) -> String {
    let n = next("auth_id");
    let r = (random() * (1u64 << 30) as f64) as u64;
    format!("{}_{}{}", prefix, radix36(n), radix36(r))
}

fn radix36(mut n: u64) -> String {
    if n == 0 {
        return "0".into();
    }
    let digits = b"0123456789abcdefghijklmnopqrstuvwxyz";
    let mut out = Vec::new();
    while n > 0 {
        out.push(digits[(n % 36) as usize]);
        n /= 36;
    }
    out.reverse();
    String::from_utf8(out).unwrap()
}

fn entry<'a>(m: &'a mut Vec<(V, Vec<V>)>, k: &V) -> &'a mut Vec<V> {
    let i = match m.iter().position(|(key, _)| eq(key, k)) {
        Some(i) => i,
        None => {
            m.push((k.clone(), Vec::new()));
            m.len() - 1
        }
    };
    &mut m[i].1
}

fn flatten(a: &[V]) -> Vec<V> {
    let mut out: Vec<V> = Vec::new();
    for x in a {
        let items = match x {
            V::List(l) => l.borrow().clone(),
            other => vec![other.clone()],
        };
        for i in items {
            if !out.iter().any(|y| eq(y, &i)) {
                out.push(i);
            }
        }
    }
    out
}

fn lookup(m: &[(String, V)], k: &str) -> V {
    m.iter().find(|(i, _)| i == k).map(|(_, v)| v.clone()).unwrap_or(V::Nil)
}

fn auth(name: &str, a: &[V]) -> Option<R> {
    let x = arg(a, 0);
    let y = arg(a, 1);
    let has = |l: &Vec<V>, v: &V| l.iter().any(|w| eq(w, v));
    let sign = |key: &V, data: &str| encode(&hmac_sha256(&bytes_of(key), data.as_bytes()), "base64url");
    Some(match name {
        "sha256" | "hashPassword" => Ok(string(hex(&sha256(&bytes_of(&x))))),
        "md5" => Ok(string(hex(&md5(&bytes_of(&x))))),
        "verifyPassword" => bool_v(hex(&sha256(&bytes_of(&x))) == show(&y)),
        "jwtSign" => {
            let head = encode(b"{\"alg\":\"HS256\",\"typ\":\"JWT\"}", "base64url");
            let payload = match &y {
                V::Str(t) => t.to_string(),
                other => json_stringify(other),
            };
            let body = encode(payload.as_bytes(), "base64url");
            let sig = sign(&x, &format!("{}.{}", head, body));
            Ok(string(format!("{}.{}.{}", head, body, sig)))
        }
        "jwtVerify" => {
            let t = show(&y);
            let p: Vec<&str> = t.split('.').collect();
            bool_v(p.len() == 3 && sign(&x, &format!("{}.{}", p[0], p[1])) == p[2])
        }
        "jwtDecode" => {
            let t = show(&x);
            let p: Vec<&str> = t.split('.').collect();
            Ok(if p.len() < 2 { V::Nil } else { from_b64(&s(p[1])).map(from_bytes).unwrap_or(V::Nil) })
        }
        "createSession" => {
            let id = new_id("session");
            AUTH.with(|st| st.borrow_mut().sessions.push((id.clone(), x)));
            Ok(string(id))
        }
        "getSession" => Ok(AUTH.with(|st| lookup(&st.borrow().sessions, &show(&x)))),
        "destroySession" => {
            let k = show(&x);
            AUTH.with(|st| {
                let mut st = st.borrow_mut();
                let before = st.sessions.len();
                st.sessions.retain(|(i, _)| *i != k);
                bool_v(st.sessions.len() != before)
            })
        }
        "grantRole" | "grantPermission" => AUTH.with(|st| {
            let mut st = st.borrow_mut();
            let m = if name == "grantRole" { &mut st.roles } else { &mut st.perms };
            let l = entry(m, &x);
            if !l.iter().any(|w| eq(w, &y)) {
                l.push(y.clone());
            }
            bool_v(true)
        }),
        "revokeRole" | "revokePermission" => AUTH.with(|st| {
            let mut st = st.borrow_mut();
            let m = if name == "revokeRole" { &mut st.roles } else { &mut st.perms };
            let l = entry(m, &x);
            let before = l.len();
            l.retain(|w| !eq(w, &y));
            bool_v(l.len() != before)
        }),
        "hasRole" => AUTH.with(|st| bool_v(has(entry(&mut st.borrow_mut().roles, &x), &y))),
        "checkPermission" => AUTH.with(|st| bool_v(has(entry(&mut st.borrow_mut().perms, &x), &y))),
        "checkAccess" => AUTH.with(|st| {
            let mut st = st.borrow_mut();
            if has(entry(&mut st.perms, &x), &y) {
                return bool_v(true);
            }
            let roles = entry(&mut st.roles, &x).clone();
            bool_v(roles.iter().any(|r| has(entry(&mut st.perms, r), &y)))
        }),
        "setRoles" | "setPermissions" => AUTH.with(|st| {
            let mut st = st.borrow_mut();
            let m = if name == "setRoles" { &mut st.roles } else { &mut st.perms };
            *entry(m, &x) = flatten(&a[1.min(a.len())..]);
            bool_v(true)
        }),
        "hasScope" => {
            let want = show(&y);
            bool_v(show(&x).split([' ', ',']).filter(|p| !p.is_empty()).any(|p| p == want))
        }
        "generateApiKey" => {
            let k = new_id("key");
            AUTH.with(|st| st.borrow_mut().api_keys.push((k.clone(), x)));
            Ok(string(k))
        }
        "validateApiKey" => {
            let k = show(&x);
            AUTH.with(|st| bool_v(st.borrow().api_keys.iter().any(|(i, _)| *i == k)))
        }
        "createTenant" => {
            let id = new_id("tenant");
            AUTH.with(|st| st.borrow_mut().tenants.push((id.clone(), x)));
            Ok(string(id))
        }
        "getTenant" => Ok(AUTH.with(|st| lookup(&st.borrow().tenants, &show(&x)))),
        "listTenants" => Ok(AUTH.with(|st| list(st.borrow().tenants.iter().map(|(i, _)| s(i)).collect()))),
        "tenantContext" => {
            let k = show(&x);
            Ok(AUTH.with(|st| if st.borrow().tenants.iter().any(|(i, _)| *i == k) { x.clone() } else { V::Nil }))
        }
        _ => return None,
    })
}

// ---------- http ----------
// Synchronous, like the other targets: it runs `curl`.

/// `http.*` in an `async func`: the request runs on a helper thread while
/// other turns (a server's other requests) go on.
pub fn http_async(name: &str, a: &[V]) -> R {
    let a = a.to_vec();
    match name {
        "request" => http_call(&text(&a, 0).to_uppercase(), &text(&a, 1), opt(&a, 2), opt(&a, 3), true),
        "get" | "delete" => http_call(&name.to_uppercase(), &text(&a, 0), None, opt(&a, 1), true),
        _ => http_call(&name.to_uppercase(), &text(&a, 0), opt(&a, 1), opt(&a, 2), true),
    }
}

/// A request with curl: the reply's text, or what went wrong.
fn curl(method: &str, url: &str, headers: &[(String, String)], body: Option<&str>) -> Result<String, String> {
    let mut cmd = std::process::Command::new("curl");
    cmd.args(["-sS", "-X", method, url]);
    for (k, v) in headers {
        cmd.args(["-H", &format!("{}: {}", k, v)]);
    }
    if let Some(b) = body {
        cmd.args(["--data-binary", b]);
    }
    match cmd.output() {
        Ok(out) if out.status.success() => Ok(String::from_utf8_lossy(&out.stdout).to_string()),
        Ok(out) => Err(String::from_utf8_lossy(&out.stderr).trim().to_string()),
        Err(e) => Err(e.to_string()),
    }
}

fn http_sync(method: &str, url: &str, body: Option<V>, headers: Option<V>) -> R {
    http_call(method, url, body, headers, false)
}

/// A request; `aside` lets other turns go on while it runs (in an `async func`).
fn http_call(method: &str, url: &str, body: Option<V>, headers: Option<V>, aside: bool) -> R {
    if let Some(rest) = url.strip_prefix("__") {
        if let Some((dev, _)) = rest.split_once("__/") {
            return panic(format!("{} devices can't be reached from the native target yet", dev.to_uppercase()));
        }
    }
    let mut hs: Vec<(String, String)> = Vec::new();
    if let Some(V::Rec(h)) = &headers {
        for (k, v) in h.borrow().iter() {
            hs.push((k.to_string(), show(v)));
        }
    }
    let body = body.as_ref().map(show);
    let got = if aside {
        let (m, u) = (method.to_string(), url.to_string());
        crate::fiber::off_thread(move || curl(&m, &u, &hs, body.as_deref()))
    } else {
        curl(method, url, &hs, body.as_deref())
    };
    match got {
        Ok(text) => Ok(string(text)),
        Err(e) => {
            write_err(&format!("http {} {} failed: {}\n", method, url, e));
            Ok(V::Nil)
        }
    }
}

// ---------- workers: each worker echoes what it's sent ----------

thread_local! {
    static WORKERS: RefCell<Vec<(String, Vec<V>)>> = RefCell::new(Vec::new());
}

fn with_worker<T>(id: &V, f: impl FnOnce(&mut Vec<V>) -> T) -> Result<T, Ctl> {
    let key = show(id);
    let found = WORKERS.with(|w| w.borrow_mut().iter_mut().find(|(k, _)| *k == key).map(|(_, q)| f(q)));
    match found {
        Some(t) => Ok(t),
        None => panic(format!("no running worker {}", show_in(id, true))),
    }
}

fn worker(name: &str, a: &[V]) -> Option<R> {
    let id = arg(a, 0);
    Some(match name {
        "create" => {
            let k = format!("worker_{}", next("worker"));
            WORKERS.with(|w| w.borrow_mut().push((k.clone(), Vec::new())));
            Ok(string(k))
        }
        "isRunning" => {
            let k = show(&id);
            bool_v(WORKERS.with(|w| w.borrow().iter().any(|(i, _)| *i == k)))
        }
        "post" => with_worker(&id, |q| {
            q.push(arg(a, 1));
            V::Bool(true)
        }),
        "receive" | "wait" => with_worker(&id, |q| if q.is_empty() { s("") } else { q.remove(0) }),
        "send" => with_worker(&id, |_| arg(a, 1)),
        "activeCount" => Ok(V::Int(WORKERS.with(|w| w.borrow().len() as i64))),
        "terminate" => {
            let k = show(&id);
            WORKERS.with(|w| w.borrow_mut().retain(|(i, _)| *i != k));
            Ok(V::Nil)
        }
        "terminateAll" => {
            WORKERS.with(|w| w.borrow_mut().clear());
            Ok(V::Nil)
        }
        _ => return None,
    })
}

/// How often a schedule runs, in milliseconds (the same reading as the
/// JavaScript runtime's, so the targets agree).
pub fn interval_ms(spec: &str) -> u64 {
    let s = spec.trim().to_lowercase();
    let unit = |u: &str| -> Option<u64> {
        Some(match u {
            "second" | "seconds" => 1_000,
            "minute" | "minutes" => 60_000,
            "hour" | "hours" => 3_600_000,
            "day" | "days" => 86_400_000,
            "week" | "weeks" => 604_800_000,
            _ => return None,
        })
    };
    let words: Vec<&str> = s.split_whitespace().collect();
    match words.as_slice() {
        ["every", u] => {
            if let Some(ms) = unit(u) {
                return ms;
            }
        }
        ["every", n, u] => {
            if let (Ok(n), Some(ms)) = (n.parse::<u64>(), unit(u)) {
                return n * ms;
            }
        }
        _ => {}
    }
    match s.as_str() {
        "minutely" | "* * * * *" => return 60_000,
        "hourly" => return 3_600_000,
        "daily" => return 86_400_000,
        "weekly" => return 604_800_000,
        "monthly" | "every month" => return 2_592_000_000,
        _ => {}
    }
    if let [m, "*", "*", "*", "*"] = words.as_slice() {
        if let Some(n) = m.strip_prefix("*/").and_then(|n| n.parse::<u64>().ok()) {
            return n * 60_000;
        }
    }
    if let ["0", h, "*", "*", "*"] = words.as_slice() {
        if let Some(n) = h.strip_prefix("*/").and_then(|n| n.parse::<u64>().ok()) {
            return n * 3_600_000;
        }
    }
    86_400_000 // time-of-day and weekday schedules: checked daily
}

/// A clock schedule as cron ("m h dom mon dow"): a cron line, or "daily at
/// 08:00", "every monday at 9:00", "weekdays at 6pm"; None for an interval.
fn cron_of(spec: &str) -> Option<String> {
    let mut s = spec.trim().to_lowercase().split_whitespace().collect::<Vec<_>>().join(" ");
    // "at 17:30", "at 08:00 every day", "at 10:30 on monday": the time first.
    if let Some(rest) = s.strip_prefix("at ") {
        let (time, day) = match rest.split_once(" every ").or_else(|| rest.split_once(" on ")) {
            Some((t, d)) => (t.to_string(), d.to_string()),
            None => (rest.to_string(), "daily".to_string()),
        };
        s = format!("{} at {}", day, time);
    }
    // "every monday": at midnight.
    let bare = s.strip_prefix("every ").unwrap_or(&s);
    let bare = bare.strip_suffix('s').unwrap_or(bare);
    if ["sunday", "monday", "tuesday", "wednesday", "thursday", "friday", "saturday", "weekday", "weekend"].contains(&bare) {
        s = format!("{} at 0:00", s);
    }
    let fields: Vec<&str> = s.split(' ').collect();
    if fields.len() == 5 && s.chars().all(|c| c.is_ascii_digit() || "*,/- ".contains(c)) {
        return Some(s);
    }
    let rest = s.strip_prefix("every ").unwrap_or(&s);
    let (day, time) = rest.split_once(" at ")?;
    let day = day.strip_suffix('s').unwrap_or(day);
    let dow = match day {
        "day" | "daily" => "*".to_string(),
        "weekday" => "1-5".to_string(),
        "weekend" => "0,6".to_string(),
        d => ["sunday", "monday", "tuesday", "wednesday", "thursday", "friday", "saturday"].iter().position(|n| *n == d)?.to_string(),
    };
    let time = time.replace(' ', "");
    let (clock, half) = if let Some(c) = time.strip_suffix("am") { (c.to_string(), Some(false)) } else if let Some(c) = time.strip_suffix("pm") { (c.to_string(), Some(true)) } else { (time.clone(), None) };
    let (h, m) = match clock.split_once(':') {
        Some((h, m)) if m.len() == 2 => (h.parse::<u32>().ok()?, m.parse::<u32>().ok()?),
        None => (clock.parse::<u32>().ok()?, 0),
        _ => return None,
    };
    if h.to_string().len() > 2 {
        return None;
    }
    let h = match half {
        Some(true) if h < 12 => h + 12,
        Some(false) if h == 12 => 0,
        _ => h,
    };
    if h > 23 || m > 59 {
        return None;
    }
    Some(format!("{} {} * * {}", m, h, dow))
}

/// Which values a cron field allows, from lo to hi.
fn cron_field(f: &str, lo: u32, hi: u32) -> Option<Vec<bool>> {
    let mut ok = vec![false; hi as usize + 1];
    for part in f.split(',') {
        let (range, step) = match part.split_once('/') {
            Some((r, s)) => (r, Some(s.parse::<u32>().ok()?)),
            None => (part, None),
        };
        let stepn = step.unwrap_or(1);
        if stepn == 0 {
            return None;
        }
        let (a, b) = if range == "*" {
            (lo, hi)
        } else {
            match range.split_once('-') {
                Some((x, y)) => (x.parse().ok()?, y.parse().ok()?),
                None => {
                    let x: u32 = range.parse().ok()?;
                    (x, if step.is_some() { hi } else { x })
                }
            }
        };
        let mut v = a;
        while v <= b {
            if v >= lo && v <= hi {
                ok[v as usize] = true;
            }
            v += stepn;
        }
    }
    Some(ok)
}

/// The first minute after `from` (seconds since 1970) a clock schedule runs,
/// in local time; None for an interval, or none within a year.
pub fn next_run(spec: &str, from: i64) -> Option<i64> {
    use chrono::{Datelike, Timelike};
    let cron = cron_of(spec)?;
    let f: Vec<&str> = cron.split(' ').collect();
    let (mi, ho, dm, mo) = (cron_field(f[0], 0, 59)?, cron_field(f[1], 0, 23)?, cron_field(f[2], 1, 31)?, cron_field(f[3], 1, 12)?);
    let mut dw = cron_field(f[4], 0, 7)?;
    if dw[7] {
        dw[0] = true;
    }
    let (any_day, any_week) = (f[2] == "*", f[4] == "*");
    let mut t = from.div_euclid(60) * 60 + 60;
    for _ in 0..527_040 {
        let local = t + crate::host::tz_offset_secs(t) as i64;
        let d = chrono::DateTime::from_timestamp(local, 0)?.naive_utc();
        let (day, week) = (dm[d.day() as usize], dw[d.weekday().num_days_from_sunday() as usize]);
        let day_ok = match (any_day, any_week) {
            (true, true) => true,
            (true, false) => week,
            (false, true) => day,
            (false, false) => day || week,
        };
        if mo[d.month() as usize] && day_ok && ho[d.hour() as usize] && mi[d.minute() as usize] {
            return Some(t);
        }
        t += 60;
    }
    None
}

/// `datetime.nextRun(spec, from)`: when a schedule runs next after `from`
/// (seconds): an interval from then, a clock schedule at its next local
/// time; None for a schedule it doesn't understand.
pub fn next_run_any(spec: &str, from: i64) -> Option<i64> {
    if cron_of(spec).is_some() {
        return next_run(spec, from);
    }
    interval_known(spec).then(|| from + (interval_ms(spec) / 1000) as i64)
}

fn interval_known(spec: &str) -> bool {
    let s = spec.trim().to_lowercase();
    let units = ["second", "seconds", "minute", "minutes", "hour", "hours", "day", "days", "week", "weeks"];
    let w: Vec<&str> = s.split_whitespace().collect();
    match w.as_slice() {
        ["every", u] => units.contains(u) || *u == "month",
        ["every", n, u] => n.parse::<u64>().is_ok() && units.contains(u),
        [one] => ["minutely", "hourly", "daily", "weekly", "monthly"].contains(one),
        _ => false,
    }
}

thread_local! {
    /// The scheduled functions: how often, when next, and the function.
    // (every ms, next run in ms since 1970, the function); host::now_ms works in a browser too.
    // A clock schedule ("daily at 08:00", cron) keeps its spec, to work out each next time.
    static SCHEDULED: RefCell<Vec<(u64, f64, fn() -> R, Option<String>)>> = RefCell::new(Vec::new());
}

/// `schedule "every 5 seconds" func f()`: f runs on the program's own thread
/// whenever it's waiting (a server between requests, a game between
/// frames), as JavaScript's timers do, so it shares the program's variables.
/// Like there, schedules alone don't keep a program running once `main` ends.
pub fn schedule(spec: &str, f: fn() -> R) {
    let now = crate::host::now_ms();
    if cron_of(spec).is_some() {
        // Never, if it can't happen within a year ("0 0 31 2 *").
        let next = next_run(spec, (now / 1000.0) as i64).map(|t| t as f64 * 1000.0).unwrap_or(f64::INFINITY);
        SCHEDULED.with(|s| s.borrow_mut().push((0, next, f, Some(spec.to_string()))));
        return;
    }
    let every = interval_ms(spec);
    SCHEDULED.with(|s| s.borrow_mut().push((every, now + every as f64, f, None)));
}

/// Run the scheduled functions that are due; whether any ran.
pub fn run_due() -> bool {
    let timers = crate::timer::run_due();
    if SCHEDULED.with(|s| s.borrow().is_empty()) {
        return timers;
    }
    let now = crate::host::now_ms();
    let due: Vec<fn() -> R> = SCHEDULED.with(|s| {
        let mut s = s.borrow_mut();
        let mut due = Vec::new();
        for (every, next, f, clock) in s.iter_mut() {
            if *next <= now {
                due.push(*f);
                *next = match clock {
                    Some(spec) => next_run(spec, (now / 1000.0) as i64).map(|t| t as f64 * 1000.0).unwrap_or(f64::INFINITY),
                    None => now + *every as f64,
                };
            }
        }
        due
    });
    for f in &due {
        if let Err(e) = crate::value::finish(f()) {
            crate::value::report(e);
        }
    }
    timers || !due.is_empty()
}

/// After `main`: nothing waits for schedules (as on the other targets), but
/// the program waits for its timers (`timer.after`), as Node and Dart do.
pub fn run_scheduled() {
    #[cfg(not(target_arch = "wasm32"))]
    crate::timer::run_until_done();
}

#[cfg(test)]
mod flag_tests {
    use super::*;

    fn read(args: &[&str], switches: &[&str]) -> String {
        let args: Vec<String> = args.iter().map(|s| s.to_string()).collect();
        let switches: Vec<String> = switches.iter().map(|s| s.to_string()).collect();
        json_stringify(&flags(&args, &switches))
    }

    #[test]
    fn flags_follow_minimist() {
        assert_eq!(read(&["a.txt", "--out=b.txt", "--level", "3", "-xv", "--no-color", "--", "--raw"], &[]), r#"{"_":["a.txt","--raw"],"out":"b.txt","level":"3","x":true,"v":true,"color":false}"#);
        // A switch doesn't take the next word; a name at the end is true.
        assert_eq!(read(&["--verbose", "file", "--dry"], &["verbose"]), r#"{"_":["file"],"verbose":true,"dry":true}"#);
        // A negative number is a plain argument.
        assert_eq!(read(&["-5", "--n", "-2"], &[]), r#"{"_":["-5","-2"],"n":true}"#);
    }
}

// ---------- bits ----------

/// `bits`: the bits of a 64-bit Int, the same on every target (a sensor's
/// flags and its registers' bytes).
fn bits(name: &str, a: &[V]) -> Option<R> {
    let int = |k: usize| -> Result<i64, Ctl> {
        match a.get(k) {
            Some(V::Int(n)) => Ok(*n),
            other => Err(Ctl::Panic(format!("bits.{} works on Ints, not {}", name, other.map(show).unwrap_or_else(|| "nothing".into())))),
        }
    };
    let places = |k: usize, high: i64, what: &str| -> Result<u32, Ctl> {
        let n = int(k)?;
        if (0..=high).contains(&n) {
            Ok(n as u32)
        } else {
            Err(Ctl::Panic(format!("{} is from 0 to {}, not {}", what, high, n)))
        }
    };
    let run = || -> R {
        Ok(V::Int(match name {
            "and" => int(0)? & int(1)?,
            "or" => int(0)? | int(1)?,
            "xor" => int(0)? ^ int(1)?,
            "not" => !int(0)?,
            "shiftLeft" => int(0)?.wrapping_shl(places(1, 63, "a shift")?),
            "shiftRight" => int(0)? >> places(1, 63, "a shift")?,
            "signed" => {
                let width = places(1, 64, "a width in bits")?;
                if width == 0 {
                    return Err(Ctl::Panic("a width in bits is from 1 to 64, not 0".into()));
                }
                let shift = 64 - width;
                (int(0)?.wrapping_shl(shift)) >> shift
            }
            _ => unreachable!(),
        }))
    };
    match name {
        "and" | "or" | "xor" | "not" | "shiftLeft" | "shiftRight" | "signed" => Some(run()),
        _ => None,
    }
}
