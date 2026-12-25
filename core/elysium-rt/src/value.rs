//! Elysium values for the native target (decision 23).
//!
//! Generated Rust programs use `elysium_rt::prelude::*`. Every value is a
//! [`V`]; every operation that can fail returns [`R`], so generated code
//! uses `?` everywhere. The meaning of each operation matches the JavaScript
//! reference runtime (decision 7: same output on every target).

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::fmt::Write as _;
use std::io::Write as _;
use std::rc::Rc;

// ---------- values ----------

pub type Str = Rc<str>;
pub type List = Rc<RefCell<Vec<V>>>;
pub type Rec = Rc<RefCell<Vec<(Str, V)>>>;

/// A function value: a lambda, a top-level function or a built-in.
pub struct Fun(pub Box<dyn Fn(Vec<V>) -> R>);

/// An instance of an Elysium class.
pub struct Obj {
    pub ty: &'static str,
    pub fields: RefCell<Vec<(&'static str, V)>>,
}

/// An enum value: `Circle(2.0)`, `Red`.
pub struct Variant {
    pub enum_name: &'static str,
    pub tag: &'static str,
    pub values: Vec<V>,
    pub names: &'static [&'static str],
}

/// `ok(v)` / `err(e)`.
pub struct ResV {
    pub ok: bool,
    pub value: V,
}

/// An exception value (`exception.create`, or a caught error).
pub struct Exc {
    pub message: String,
    pub stack: String,
}

pub struct Uniq {
    pub id: u64,
    pub description: V,
}

#[derive(Clone)]
pub enum V {
    Nil,
    Bool(bool),
    Int(i64),
    Float(f64),
    Str(Str),
    List(List),
    Rec(Rec),
    Set(List),
    Obj(Rc<Obj>),
    Var(Rc<Variant>),
    Res(Rc<ResV>),
    Fun(Rc<Fun>),
    Exc(Rc<Exc>),
    Uniq(Rc<Uniq>),
}

/// Why a computation stopped early.
pub enum Ctl {
    /// A bug found while running (a failed check, a position outside a list).
    /// `catch` doesn't catch it: the program stops.
    Panic(String),
    /// An Elysium `throw` of any value.
    Thrown(V),
    /// A failed `expect` in a spec.
    Expect(String),
    /// `return v` (or `x?` on an err/nil) from inside a `try` or a closure:
    /// the enclosing function returns `v`.
    Ret(V),
    /// `break` / `continue` from inside a `try` to a loop outside it.
    Brk,
    Cont,
}

pub type R = Result<V, Ctl>;

pub fn panic<T>(msg: impl Into<String>) -> Result<T, Ctl> {
    Err(Ctl::Panic(msg.into()))
}

// ---------- making values ----------

pub fn s(text: &str) -> V {
    V::Str(Rc::from(text))
}
pub fn string(text: String) -> V {
    V::Str(Rc::from(text))
}
pub fn list(items: Vec<V>) -> V {
    V::List(Rc::new(RefCell::new(items)))
}
pub fn rec(fields: Vec<(&str, V)>) -> V {
    V::Rec(Rc::new(RefCell::new(fields.into_iter().map(|(k, v)| (Rc::from(k), v)).collect())))
}
pub fn fun(f: impl Fn(Vec<V>) -> R + 'static) -> V {
    V::Fun(Rc::new(Fun(Box::new(f))))
}
/// Whether a field's name is `f`: the same literal (most often), else the
/// same length and first byte before the bytes are compared.
#[inline]
pub fn same_name(k: &str, f: &str) -> bool {
    if k.as_ptr() == f.as_ptr() && k.len() == f.len() {
        return true;
    }
    k.len() == f.len() && k.as_bytes().first() == f.as_bytes().first() && k == f
}

pub fn obj(ty: &'static str, fields: &[&'static str]) -> V {
    V::Obj(Rc::new(Obj { ty, fields: RefCell::new(fields.iter().map(|f| (*f, V::Nil)).collect()) }))
}
pub fn variant(enum_name: &'static str, tag: &'static str, values: Vec<V>, names: &'static [&'static str]) -> V {
    V::Var(Rc::new(Variant { enum_name, tag, values, names }))
}
pub fn ok(v: V) -> V {
    V::Res(Rc::new(ResV { ok: true, value: v }))
}
pub fn err(v: V) -> V {
    V::Res(Rc::new(ResV { ok: false, value: v }))
}
pub fn exc(message: String) -> V {
    V::Exc(Rc::new(Exc { message, stack: String::new() }))
}

/// A mutable local that a closure also uses.
pub type Cellv = Rc<RefCell<V>>;
pub fn cell(v: V) -> Cellv {
    Rc::new(RefCell::new(v))
}

/// Argument `i` of a call (nil when the caller passed fewer).
pub fn arg(a: &[V], i: usize) -> V {
    a.get(i).cloned().unwrap_or(V::Nil)
}

/// Arguments from position `i` on, as a list (a `...rest` parameter).
pub fn rest(a: &[V], i: usize) -> V {
    list(a.get(i..).map(|x| x.to_vec()).unwrap_or_default())
}

impl V {
    pub fn is_nil(&self) -> bool {
        matches!(self, V::Nil)
    }
}

/// Conditions: `if`, `while`, `&&`.
pub fn truthy(v: &V) -> bool {
    match v {
        V::Nil => false,
        V::Bool(b) => *b,
        V::Int(n) => *n != 0,
        V::Float(f) => *f != 0.0 && !f.is_nan(),
        V::Str(s) => !s.is_empty(),
        _ => true,
    }
}

pub fn b(x: bool) -> V {
    V::Bool(x)
}

// ---------- showing values ----------

pub fn show_float(f: f64) -> String {
    if f.is_finite() && f == f.trunc() && f.abs() < 1e21 {
        return format!("{:.1}", f);
    }
    if f.is_nan() {
        return "NaN".into();
    }
    if f.is_infinite() {
        return if f > 0.0 { "Infinity".into() } else { "-Infinity".into() };
    }
    let t = format!("{}", f);
    if f.abs() >= 1e21 || (f != 0.0 && f.abs() < 1e-6) {
        // Like Dart and JavaScript: 1e+21, 1e-7.
        let e = format!("{:e}", f);
        return match e.split_once('e') {
            Some((m, x)) if !x.starts_with('-') => format!("{}e+{}", m, x),
            _ => e,
        };
    }
    t
}

pub fn json_quote(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 2);
    json_quote_into(&mut out, text);
    out
}

/// `text` as a JSON string, onto the end of `out`. Runs of plain characters
/// are copied in one piece.
pub fn json_quote_into(out: &mut String, text: &str) {
    out.push('"');
    let plain = |b: u8| b >= 0x20 && b != b'"' && b != b'\\';
    if text.bytes().all(plain) {
        out.push_str(text);
        out.push('"');
        return;
    }
    for c in text.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\u{8}' => out.push_str("\\b"),
            '\u{c}' => out.push_str("\\f"),
            c if (c as u32) < 0x20 => {
                let _ = write!(out, "\\u{:04x}", c as u32);
            }
            c => out.push(c),
        }
    }
    out.push('"');
}

fn join_shown(items: &[V]) -> String {
    items.iter().map(|x| show_in(x, true)).collect::<Vec<_>>().join(", ")
}

pub fn show(v: &V) -> String {
    show_in(v, false)
}

pub fn show_in(v: &V, nested: bool) -> String {
    match v {
        V::Nil => "nil".into(),
        V::Bool(b) => b.to_string(),
        V::Int(n) => n.to_string(),
        V::Float(f) => show_float(*f),
        V::Str(s) => {
            if nested {
                json_quote(s)
            } else {
                s.to_string()
            }
        }
        V::Fun(_) => "<function>".into(),
        V::List(l) => format!("[{}]", join_shown(&l.borrow())),
        V::Set(l) => format!("{{{}}}", join_shown(&l.borrow())),
        V::Res(r) => {
            if r.ok {
                format!("ok({})", show_in(&r.value, true))
            } else {
                format!("err({})", show_in(&r.value, true))
            }
        }
        V::Var(x) => {
            if x.values.is_empty() {
                x.tag.to_string()
            } else {
                format!("{}({})", x.tag, join_shown(&x.values))
            }
        }
        V::Exc(e) => format!("Exception: {}", e.message),
        V::Uniq(u) => format!("unique({})", if u.description.is_nil() { String::new() } else { show(&u.description) }),
        V::Obj(o) => {
            let f = o.fields.borrow();
            let parts: Vec<String> = f.iter().map(|(k, v)| format!("{}: {}", k, show_in(v, true))).collect();
            format!("{}({})", o.ty, parts.join(", "))
        }
        V::Rec(r) => {
            let f = r.borrow();
            let parts: Vec<String> = f.iter().map(|(k, v)| format!("{}: {}", json_quote(k), show_in(v, true))).collect();
            format!("{{{}}}", parts.join(", "))
        }
    }
}

/// The text of a thrown value or an error.
pub fn message_of(v: &V) -> String {
    match v {
        V::Exc(e) => e.message.clone(),
        other => show(other),
    }
}

// ---------- output ----------

thread_local! {
    static FAILED: Cell<bool> = Cell::new(false);
    static OUT: RefCell<Option<Box<dyn FnMut(&str)>>> = RefCell::new(None);
}

/// Send output somewhere else (a phone's log, a test).
pub fn set_writer(w: impl FnMut(&str) + 'static) {
    OUT.with(|o| *o.borrow_mut() = Some(Box::new(w)));
}

/// Back to writing to standard output.
pub fn clear_writer() {
    OUT.with(|o| *o.borrow_mut() = None);
}

pub fn write_out(text: &str) {
    let used = OUT.with(|o| match o.borrow_mut().as_mut() {
        Some(w) => {
            w(text);
            true
        }
        None => false,
    });
    if !used {
        #[cfg(all(target_arch = "wasm32", feature = "webgpu"))]
        CONSOLE.with(|c| {
            // The browser console shows whole lines.
            let mut c = c.borrow_mut();
            c.push_str(text);
            while let Some(i) = c.find('\n') {
                web_sys::console::log_1(&c[..i].into());
                c.drain(..=i);
            }
        });
        #[cfg(not(all(target_arch = "wasm32", feature = "webgpu")))]
        {
            let mut out = std::io::stdout().lock();
            let _ = out.write_all(text.as_bytes());
        }
    }
}

#[cfg(all(target_arch = "wasm32", feature = "webgpu"))]
thread_local! {
    static CONSOLE: RefCell<String> = RefCell::new(String::new());
}

/// Show what's left of a printed line in the browser console.
#[cfg(all(target_arch = "wasm32", feature = "webgpu"))]
pub fn flush_console() {
    CONSOLE.with(|c| {
        let mut c = c.borrow_mut();
        if !c.is_empty() {
            web_sys::console::log_1(&c.as_str().into());
            c.clear();
        }
    });
}

pub fn write_err(text: &str) {
    #[cfg(all(target_arch = "wasm32", feature = "webgpu"))]
    {
        flush_console();
        web_sys::console::error_1(&text.trim_end().into());
        return;
    }
    #[allow(unreachable_code)]
    let _ = std::io::stdout().flush();
    let _ = std::io::stderr().write_all(text.as_bytes());
}

pub fn print(args: Vec<V>) -> R {
    let mut line: String = args.iter().map(show).collect();
    line.push('\n');
    write_out(&line);
    Ok(V::Nil)
}

// ---------- numbers ----------
// Whole numbers are 64-bit; going past that is a panic, not a wrong answer.

fn num_pair(a: &V, b: &V) -> Option<(f64, f64)> {
    let f = |v: &V| match v {
        V::Int(n) => Some(*n as f64),
        V::Float(x) => Some(*x),
        _ => None,
    };
    Some((f(a)?, f(b)?))
}

pub fn add(a: V, b: V) -> R {
    match (&a, &b) {
        (V::Int(x), V::Int(y)) => match x.checked_add(*y) {
            Some(r) => Ok(V::Int(r)),
            None => panic(format!("whole number too big: {} + {}", x, y)),
        },
        (V::Str(x), V::Str(y)) => {
            let mut t = String::with_capacity(x.len() + y.len());
            t.push_str(x);
            t.push_str(y);
            Ok(string(t))
        }
        (V::Str(_), _) | (_, V::Str(_)) => Ok(string(format!("{}{}", show(&a), show(&b)))),
        (V::List(x), V::List(y)) => {
            let mut items = x.borrow().clone();
            items.extend(y.borrow().iter().cloned());
            Ok(list(items))
        }
        _ => match num_pair(&a, &b) {
            Some((x, y)) => Ok(V::Float(x + y)),
            None => panic(format!("can't add {} and {}", type_name(&a), type_name(&b))),
        },
    }
}

pub fn sub(a: V, b: V) -> R {
    match (&a, &b) {
        (V::Int(x), V::Int(y)) => match x.checked_sub(*y) {
            Some(r) => Ok(V::Int(r)),
            None => panic(format!("whole number too big: {} - {}", x, y)),
        },
        _ => match num_pair(&a, &b) {
            Some((x, y)) => Ok(V::Float(x - y)),
            None => panic(format!("can't subtract {} from {}", type_name(&b), type_name(&a))),
        },
    }
}

pub fn mul(a: V, b: V) -> R {
    match (&a, &b) {
        (V::Int(x), V::Int(y)) => match x.checked_mul(*y) {
            Some(r) => Ok(V::Int(r)),
            None => panic(format!("whole number too big: {} * {}", x, y)),
        },
        _ => match num_pair(&a, &b) {
            Some((x, y)) => Ok(V::Float(x * y)),
            None => panic(format!("can't multiply {} by {}", type_name(&a), type_name(&b))),
        },
    }
}

/// `/`: whole numbers divide to a whole number, like the other targets.
pub fn div(a: V, b: V) -> R {
    match (&a, &b) {
        (V::Int(_), V::Int(0)) => panic("division by zero"),
        (V::Int(x), V::Int(y)) => Ok(V::Int(x.wrapping_div(*y))),
        _ => fdiv(a, b),
    }
}

/// `/` where the checker knows a side is a Float.
pub fn fdiv(a: V, b: V) -> R {
    match num_pair(&a, &b) {
        Some((x, y)) => Ok(V::Float(x / y)),
        None => panic(format!("can't divide {} by {}", type_name(&a), type_name(&b))),
    }
}

pub fn rem(a: V, b: V) -> R {
    match (&a, &b) {
        (V::Int(_), V::Int(0)) => panic("division by zero"),
        (V::Int(x), V::Int(y)) => Ok(V::Int(x.wrapping_rem(*y))),
        _ => match num_pair(&a, &b) {
            Some((x, y)) => Ok(V::Float(x % y)),
            None => panic(format!("can't take {} % {}", type_name(&a), type_name(&b))),
        },
    }
}

/// A decimal as a whole number (`toInt`, `round`, ...): it has to be one that fits.
pub fn whole(x: f64) -> Result<i64, Ctl> {
    if x.is_finite() && x.abs() < 9.223372036854775e18 {
        Ok(x as i64)
    } else {
        panic(format!("can't make a whole number of {}", show(&V::Float(x))))
    }
}

/// Methods on numbers: `n.toFloat()`, `x.round()`, `a.max(b)`, ...
fn number_method(o: &V, name: &str, args: &[V]) -> Option<R> {
    let other = || args.first().cloned().unwrap_or(V::Nil);
    Some(match (o, name) {
        (V::Int(n), "toFloat") => Ok(V::Float(*n as f64)),
        (V::Int(n), "abs") => match n.checked_abs() {
            Some(a) => Ok(V::Int(a)),
            None => panic(format!("whole number too big: abs of {}", n)),
        },
        (V::Float(x), "abs") => Ok(V::Float(x.abs())),
        (V::Float(x), "toInt") => whole(x.trunc()).map(V::Int),
        (V::Float(x), "round") => whole(x.round()).map(V::Int),
        (V::Float(x), "floor") => whole(x.floor()).map(V::Int),
        (V::Float(x), "ceil") => whole(x.ceil()).map(V::Int),
        (V::Float(x), "isNaN") => Ok(V::Bool(x.is_nan())),
        (_, "min") => {
            let b = other();
            Ok(if truthy(&lt(b.clone(), o.clone()).ok()?) { b } else { o.clone() })
        }
        (_, "max") => {
            let b = other();
            Ok(if truthy(&gt(b.clone(), o.clone()).ok()?) { b } else { o.clone() })
        }
        _ => return None,
    })
}

pub fn neg(a: V) -> R {
    match a {
        V::Int(x) => match x.checked_neg() {
            Some(r) => Ok(V::Int(r)),
            None => panic(format!("whole number too big: -{}", x)),
        },
        V::Float(x) => Ok(V::Float(-x)),
        other => panic(format!("can't negate a {}", type_name(&other))),
    }
}

pub fn not(a: V) -> V {
    V::Bool(!truthy(&a))
}

/// Values from Elysium's Float functions are floats even when whole.
pub fn to_d(v: V) -> V {
    match v {
        V::Int(n) => V::Float(n as f64),
        other => other,
    }
}

fn cmp(a: &V, b: &V) -> Result<std::cmp::Ordering, Ctl> {
    if let (V::Int(x), V::Int(y)) = (a, b) {
        return Ok(x.cmp(y));
    }
    if let Some((x, y)) = num_pair(a, b) {
        return Ok(x.partial_cmp(&y).unwrap_or(std::cmp::Ordering::Equal));
    }
    if let (V::Str(x), V::Str(y)) = (a, b) {
        return Ok(x.cmp(y));
    }
    panic(format!("can't compare {} with {}", type_name(a), type_name(b)))
}

/// NaN is neither less, greater nor equal: every comparison with it is
/// false, as on the other targets.
fn has_nan(a: &V, b: &V) -> bool {
    matches!(a, V::Float(x) if x.is_nan()) || matches!(b, V::Float(y) if y.is_nan())
}
pub fn lt(a: V, b: V) -> R {
    lt_r(&a, &b)
}
pub fn gt(a: V, b: V) -> R {
    gt_r(&a, &b)
}
pub fn le(a: V, b: V) -> R {
    le_r(&a, &b)
}
pub fn ge(a: V, b: V) -> R {
    ge_r(&a, &b)
}
// The same, reading the values where they are (the compiler passes a
// variable by reference rather than copying it for one comparison).
pub fn lt_r(a: &V, b: &V) -> R {
    Ok(V::Bool(!has_nan(a, b) && cmp(a, b)?.is_lt()))
}
pub fn gt_r(a: &V, b: &V) -> R {
    Ok(V::Bool(!has_nan(a, b) && cmp(a, b)?.is_gt()))
}
pub fn le_r(a: &V, b: &V) -> R {
    Ok(V::Bool(!has_nan(a, b) && cmp(a, b)?.is_le()))
}
pub fn ge_r(a: &V, b: &V) -> R {
    Ok(V::Bool(!has_nan(a, b) && cmp(a, b)?.is_ge()))
}

// ---------- equality and types ----------

pub fn eq(a: &V, b: &V) -> bool {
    match (a, b) {
        (V::Nil, V::Nil) => true,
        (V::Bool(x), V::Bool(y)) => x == y,
        (V::Int(x), V::Int(y)) => x == y,
        (V::Str(x), V::Str(y)) => x == y,
        (V::List(x), V::List(y)) | (V::Set(x), V::Set(y)) => {
            if Rc::ptr_eq(x, y) {
                return true;
            }
            let (x, y) = (x.borrow(), y.borrow());
            x.len() == y.len() && x.iter().zip(y.iter()).all(|(p, q)| eq(p, q))
        }
        (V::Rec(x), V::Rec(y)) => {
            if Rc::ptr_eq(x, y) {
                return true;
            }
            let (x, y) = (x.borrow(), y.borrow());
            x.len() == y.len() && x.iter().all(|(k, v)| y.iter().any(|(k2, v2)| k == k2 && eq(v, v2)))
        }
        (V::Var(x), V::Var(y)) => {
            x.tag == y.tag && x.values.len() == y.values.len() && x.values.iter().zip(&y.values).all(|(p, q)| eq(p, q))
        }
        (V::Res(x), V::Res(y)) => x.ok == y.ok && eq(&x.value, &y.value),
        (V::Obj(x), V::Obj(y)) => {
            if Rc::ptr_eq(x, y) {
                return true;
            }
            let (fx, fy) = (x.fields.borrow(), y.fields.borrow());
            x.ty == y.ty && fx.len() == fy.len() && fx.iter().zip(fy.iter()).all(|(p, q)| p.0 == q.0 && eq(&p.1, &q.1))
        }
        (V::Fun(x), V::Fun(y)) => Rc::ptr_eq(x, y),
        (V::Exc(x), V::Exc(y)) => Rc::ptr_eq(x, y),
        (V::Uniq(x), V::Uniq(y)) => Rc::ptr_eq(x, y),
        _ => match num_pair(a, b) {
            Some((x, y)) => x == y,
            None => false,
        },
    }
}

pub fn eqv(a: V, b: V) -> V {
    V::Bool(eq(&a, &b))
}
pub fn nev(a: V, b: V) -> V {
    V::Bool(!eq(&a, &b))
}
// Comparisons for a condition: a plain yes or no, no Bool value made.
pub fn lt_b(a: &V, b: &V) -> Result<bool, Ctl> {
    Ok(!has_nan(a, b) && cmp(a, b)?.is_lt())
}
pub fn gt_b(a: &V, b: &V) -> Result<bool, Ctl> {
    Ok(!has_nan(a, b) && cmp(a, b)?.is_gt())
}
pub fn le_b(a: &V, b: &V) -> Result<bool, Ctl> {
    Ok(!has_nan(a, b) && cmp(a, b)?.is_le())
}
pub fn ge_b(a: &V, b: &V) -> Result<bool, Ctl> {
    Ok(!has_nan(a, b) && cmp(a, b)?.is_ge())
}

pub fn eqv_r(a: &V, b: &V) -> V {
    V::Bool(eq(a, b))
}
pub fn nev_r(a: &V, b: &V) -> V {
    V::Bool(!eq(a, b))
}

pub fn type_name(v: &V) -> String {
    match v {
        V::Nil => "Nil".into(),
        V::Int(_) => "Int".into(),
        V::Float(_) => "Float".into(),
        V::Str(_) => "String".into(),
        V::Bool(_) => "Bool".into(),
        V::Fun(_) => "Function".into(),
        V::List(_) => "Array".into(),
        V::Set(_) => "Set".into(),
        V::Res(_) => "Result".into(),
        V::Var(x) => x.enum_name.into(),
        V::Exc(_) => "exception".into(),
        V::Obj(o) => o.ty.into(),
        V::Uniq(_) => "Unique".into(),
        V::Rec(_) => "Record".into(),
    }
}

pub fn is_type(v: &V, t: &str) -> bool {
    match t {
        "Int" => matches!(v, V::Int(_)),
        "Float" | "Number" => matches!(v, V::Int(_) | V::Float(_)),
        "String" => matches!(v, V::Str(_)),
        "Bool" => matches!(v, V::Bool(_)),
        "Nil" => v.is_nil(),
        "Array" => matches!(v, V::List(_)),
        "Function" => matches!(v, V::Fun(_)),
        "Record" | "Object" => matches!(v, V::Rec(_) | V::Obj(_)),
        "exception" | "Exception" => matches!(v, V::Exc(_)),
        _ => match v {
            V::Var(x) => x.enum_name == t || x.tag == t,
            V::Obj(o) => o.ty == t,
            _ => false,
        },
    }
}

// ---------- collections ----------

fn char_count(text: &str) -> usize {
    // UTF-16 units, as JavaScript counts them. Plain ASCII text has one per byte.
    if text.is_ascii() {
        return text.len();
    }
    text.encode_utf16().count()
}

pub fn length(x: &V) -> Result<i64, Ctl> {
    Ok(match x {
        V::Nil => return panic("can't take the length of nil"),
        V::Str(t) => char_count(t) as i64,
        V::List(l) | V::Set(l) => l.borrow().len() as i64,
        V::Rec(r) => r.borrow().len() as i64,
        V::Obj(o) => o.fields.borrow().len() as i64,
        other => return panic(format!("a {} has no length", type_name(other))),
    })
}

fn utf16_at(text: &str, i: usize) -> String {
    // ASCII text: the byte itself; otherwise walk to the unit, nothing copied.
    if text.is_ascii() {
        return text[i..i + 1].to_string();
    }
    let unit = text.encode_utf16().nth(i).unwrap_or(0xfffd);
    String::from_utf16_lossy(&[unit])
}

pub fn at(t: V, i: V) -> R {
    at_r(&t, &i)
}

/// `t[i]`, reading `t` and `i` where they are.
pub fn at_r(t: &V, i: &V) -> R {
    match t {
        V::Nil => panic(format!("can't read [{}] of nil", show_in(i, true))),
        V::List(_) | V::Str(_) => {
            let n = length(t)?;
            let idx = match i {
                V::Int(n) => *n,
                other => return panic(format!("a position must be a whole number, not {}", show_in(other, true))),
            };
            if idx < 0 || idx >= n {
                return panic(if matches!(t, V::Str(_)) {
                    format!("position {} is outside the text (it has {} characters)", idx, n)
                } else {
                    format!("position {} is outside the list (it has {} items)", idx, n)
                });
            }
            Ok(match t {
                V::List(l) => l.borrow()[idx as usize].clone(),
                V::Str(text) => string(utf16_at(text, idx as usize)),
                _ => unreachable!(),
            })
        }
        V::Rec(r) => {
            let key = match i {
                V::Str(k) => k.to_string(),
                other => show(other),
            };
            Ok(r.borrow().iter().find(|(k, _)| **k == *key).map(|(_, v)| v.clone()).unwrap_or(V::Nil))
        }
        V::Obj(o) => {
            let key = show(i);
            Ok(o.fields.borrow().iter().find(|(k, _)| *k == key).map(|(_, v)| v.clone()).unwrap_or(V::Nil))
        }
        other => panic(format!("can't read [{}] of a {}", show_in(i, true), type_name(other))),
    }
}

thread_local! {
    static SEALED: RefCell<HashSet<usize>> = RefCell::new(HashSet::new());
}

fn addr(v: &V) -> Option<usize> {
    match v {
        V::List(l) | V::Set(l) => Some(Rc::as_ptr(l) as *const u8 as usize),
        V::Rec(r) => Some(Rc::as_ptr(r) as *const u8 as usize),
        V::Obj(o) => Some(Rc::as_ptr(o) as *const u8 as usize),
        _ => None,
    }
}

pub fn seal(v: V) -> R {
    if let Some(a) = addr(&v) {
        SEALED.with(|s| s.borrow_mut().insert(a));
    }
    Ok(v)
}

fn check_not_sealed(v: &V) -> Result<(), Ctl> {
    // Most programs seal nothing: no lookup then.
    if SEALED.with(|s| s.borrow().is_empty()) {
        return Ok(());
    }
    if let Some(a) = addr(v) {
        if SEALED.with(|s| s.borrow().contains(&a)) {
            return panic("this value is sealed, so it can't be changed");
        }
    }
    Ok(())
}

pub fn set_at(t: V, i: V, v: V) -> R {
    check_not_sealed(&t)?;
    match &t {
        V::Nil => panic(format!("can't set [{}] of nil", show_in(&i, true))),
        V::List(l) => {
            let n = l.borrow().len() as i64;
            match i {
                V::Int(idx) if idx >= 0 && idx < n => {
                    l.borrow_mut()[idx as usize] = v.clone();
                    Ok(v)
                }
                other => panic(format!("position {} is outside the list (it has {} items)", show(&other), n)),
            }
        }
        V::Rec(_) => {
            let key = show(&i);
            set_field(t.clone(), &key, v)
        }
        other => panic(format!("can't set [{}] of a {}", show_in(&i, true), type_name(other))),
    }
}

/// `x.f`.
/// `t.length`, reading `t` where it is.
pub fn len_r(t: &V) -> R {
    match t {
        V::Str(_) | V::List(_) | V::Set(_) => Ok(V::Int(length(t)?)),
        _ => get_field(t.clone(), "length"),
    }
}

/// `xs.push(v)` with one value: straight onto a list, the general way otherwise.
pub fn push_r(o: &V, v: V) -> R {
    if let V::List(l) = o {
        check_not_sealed(o)?;
        l.borrow_mut().push(v);
        return Ok(V::Nil);
    }
    call_method(o.clone(), "push", vec![v])
}

pub fn get_field(t: V, f: &str) -> R {
    get_field_r(&t, f)
}

/// `t.f` where the compiler knows `t`'s class and so the field's place:
/// straight to it, checked by name, the general way if it isn't there.
pub fn get_slot_r(t: &V, i: usize, f: &str) -> R {
    if let V::Obj(o) = t {
        if let Some((k, v)) = o.fields.borrow().get(i) {
            if same_name(k, f) {
                return Ok(v.clone());
            }
        }
    }
    get_field_r(t, f)
}

/// A field the class declares `Float`, read as a plain number (a whole
/// number stored there widens, as in arithmetic).
pub fn get_slot_f(t: &V, i: usize, f: &str) -> Result<f64, Ctl> {
    match get_slot_r(t, i, f)? {
        V::Float(x) => Ok(x),
        V::Int(n) => Ok(n as f64),
        other => Err(Ctl::Panic(format!("`{}` must be a Float, not {}", f, show_in(&other, true)))),
    }
}

/// A field the class declares `Int`, read as a plain whole number.
pub fn get_slot_i(t: &V, i: usize, f: &str) -> Result<i64, Ctl> {
    match get_slot_r(t, i, f)? {
        V::Int(n) => Ok(n),
        V::Float(x) if x.fract() == 0.0 && x.abs() < 9.0e15 => Ok(x as i64),
        other => Err(Ctl::Panic(format!("`{}` must be an Int, not {}", f, show_in(&other, true)))),
    }
}

/// A field the class declares `Bool`, read as a plain bool.
pub fn get_slot_b(t: &V, i: usize, f: &str) -> Result<bool, Ctl> {
    match get_slot_r(t, i, f)? {
        V::Bool(b) => Ok(b),
        other => Err(Ctl::Panic(format!("`{}` must be a Bool, not {}", f, show_in(&other, true)))),
    }
}

/// `t.f = v` where the field's place is known (see `get_slot_r`).
pub fn set_slot_r(t: &V, i: usize, f: &str, v: V) -> R {
    if let V::Obj(o) = t {
        check_not_sealed(t)?;
        if let Some(slot) = o.fields.borrow_mut().get_mut(i) {
            if same_name(slot.0, f) {
                slot.1 = v.clone();
                return Ok(v);
            }
        }
    }
    set_field_r(t, f, v)
}

/// `t.f`, reading `t` where it is.
pub fn get_field_r(t: &V, f: &str) -> R {
    match t {
        V::Nil => panic(format!("can't read `{}` of nil", f)),
        V::Rec(r) => Ok(r.borrow().iter().find(|(k, _)| &**k == f).map(|(_, v)| v.clone()).unwrap_or(V::Nil)),
        V::Obj(o) => {
            if let Some(v) = o.fields.borrow().iter().find(|(k, _)| same_name(k, f)).map(|(_, v)| v.clone()) {
                return Ok(v);
            }
            // A getter: `get area -> Float`.
            if let Some(m) = find_method(o.ty, &format!("get:{}", f)) {
                return (m.0)(t.clone(), vec![]);
            }
            panic(format!("a {} has no `{}`", o.ty, f))
        }
        V::Str(_) | V::List(_) | V::Set(_) if f == "length" => Ok(V::Int(length(t)?)),
        V::Exc(e) if f == "message" => Ok(s(&e.message)),
        V::Exc(e) if f == "stack" => Ok(s(&e.stack)),
        V::Var(x) => match x.names.iter().position(|n| *n == f) {
            Some(i) => Ok(x.values[i].clone()),
            None => panic(format!("a {} has no `{}`", x.enum_name, f)),
        },
        V::Res(r) if f == "value" => Ok(if r.ok { r.value.clone() } else { V::Nil }),
        V::Res(r) if f == "error" => Ok(if r.ok { V::Nil } else { r.value.clone() }),
        V::Uniq(u) if f == "description" => Ok(u.description.clone()),
        other => panic(format!("a {} has no `{}`", type_name(other), f)),
    }
}

/// `x.f = v`.
pub fn set_field(t: V, f: &str, v: V) -> R {
    set_field_r(&t, f, v)
}

/// `t.f = v`, with `t` where it is.
pub fn set_field_r(t: &V, f: &str, v: V) -> R {
    check_not_sealed(t)?;
    match t {
        V::Rec(r) => {
            let mut r = r.borrow_mut();
            match r.iter_mut().find(|(k, _)| &**k == f) {
                Some(slot) => slot.1 = v.clone(),
                None => r.push((Rc::from(f), v.clone())),
            }
            Ok(v)
        }
        V::Obj(o) => {
            {
                let mut fields = o.fields.borrow_mut();
                if let Some(slot) = fields.iter_mut().find(|(k, _)| same_name(k, f)) {
                    slot.1 = v.clone();
                    return Ok(v);
                }
            }
            if let Some(m) = find_method(o.ty, &format!("set:{}", f)) {
                (m.0)(t.clone(), vec![v.clone()])?;
                return Ok(v);
            }
            panic(format!("a {} has no `{}`", o.ty, f))
        }
        V::Nil => panic(format!("can't set `{}` of nil", f)),
        other => panic(format!("can't set `{}` of a {}", f, type_name(other))),
    }
}

pub fn range(a: V, b: V, inclusive: bool) -> R {
    match (a, b) {
        (V::Int(x), V::Int(y)) => {
            let end = if inclusive { y.saturating_add(1) } else { y };
            Ok(list((x..end.max(x)).map(V::Int).collect()))
        }
        (x, y) => panic(format!("a range needs whole numbers, not {} and {}", type_name(&x), type_name(&y))),
    }
}

/// `for i in a..b`: the whole numbers, without building a list.
pub fn range_ints(a: V, b: V, inclusive: bool) -> Result<std::ops::Range<i64>, Ctl> {
    match (a, b) {
        (V::Int(x), V::Int(y)) => {
            let end = if inclusive { y.saturating_add(1) } else { y };
            Ok(x..end.max(x))
        }
        (x, y) => panic(format!("a range needs whole numbers, not {} and {}", type_name(&x), type_name(&y))),
    }
}

/// What `for x in v` walks over.
pub fn iter(x: V) -> Result<Vec<V>, Ctl> {
    Ok(match &x {
        V::Nil => return panic("can't loop over nil"),
        V::List(l) | V::Set(l) => l.borrow().clone(),
        V::Str(t) => t.chars().map(|c| string(c.to_string())).collect(),
        V::Rec(r) => r.borrow().iter().map(|(k, _)| V::Str(k.clone())).collect(),
        V::Int(n) => (0..*n).map(V::Int).collect(),
        V::Obj(o) => o.fields.borrow().iter().map(|(k, _)| s(k)).collect(),
        other => return panic(format!("can't loop over a {}", type_name(other))),
    })
}

/// `let [a, b] = v` / `let {a, b} = v`.
pub fn destruct(v: V, i: i64, name: &str) -> R {
    match &v {
        V::List(_) => at(v, V::Int(i)),
        _ => get_field(v, name),
    }
}

// ---------- calling ----------

/// Call a function value.
pub fn call(f: &V, args: Vec<V>) -> R {
    match f {
        V::Fun(func) => (func.0)(args),
        V::Nil => panic("can't call nil"),
        other => panic(format!("a {} isn't a function", type_name(other))),
    }
}

pub type Method = Rc<(Box<dyn Fn(V, Vec<V>) -> R>,)>;

thread_local! {
    static METHODS: RefCell<HashMap<(&'static str, String), Method>> = RefCell::new(HashMap::new());
}

/// Generated programs register every class method at start-up, so a call on
/// a value of unknown type can find it.
pub fn register_method(class: &'static str, name: &str, m: impl Fn(V, Vec<V>) -> R + 'static) {
    METHODS.with(|t| t.borrow_mut().insert((class, name.to_string()), Rc::new((Box::new(m) as Box<dyn Fn(V, Vec<V>) -> R>,))));
}

pub fn find_method(class: &str, name: &str) -> Option<Method> {
    METHODS.with(|t| {
        let t = t.borrow();
        t.iter().find(|((c, n), _)| *c == class && n == name).map(|(_, m)| m.clone())
    })
}

fn num_arg(a: &[V], i: usize) -> Option<i64> {
    match a.get(i) {
        Some(V::Int(n)) => Some(*n),
        Some(V::Float(f)) => Some(*f as i64),
        _ => None,
    }
}

fn str_arg(a: &[V], i: usize) -> String {
    match a.get(i) {
        Some(V::Str(t)) => t.to_string(),
        Some(V::Nil) | None => String::new(),
        Some(other) => show(other),
    }
}

/// Positions in JavaScript's `slice`: negative counts from the end.
fn slice_bounds(n: usize, a: Option<i64>, b: Option<i64>) -> (usize, usize) {
    let norm = |x: Option<i64>, d: usize| -> usize {
        match x {
            None => d,
            Some(v) => {
                let v = if v < 0 { v + n as i64 } else { v };
                v.clamp(0, n as i64) as usize
            }
        }
    };
    let (s, e) = (norm(a, 0), norm(b, n));
    (s, e.max(s))
}

fn utf16_slice(text: &str, s: usize, e: usize) -> String {
    let units: Vec<u16> = text.encode_utf16().collect();
    String::from_utf16_lossy(&units[s..e])
}

fn index_of(text: &str, needle: &str) -> i64 {
    match text.find(needle) {
        Some(byte) => text[..byte].encode_utf16().count() as i64,
        None => -1,
    }
}

pub fn string_method(t: &str, name: &str, a: &[V]) -> Option<R> {
    let n = char_count(t);
    Some(Ok(match name {
        "length" => V::Int(n as i64),
        "isEmpty" => V::Bool(t.is_empty()),
        "startsWith" => V::Bool(t.starts_with(&str_arg(a, 0))),
        "endsWith" => V::Bool(t.ends_with(&str_arg(a, 0))),
        "contains" | "includes" => V::Bool(t.contains(&str_arg(a, 0))),
        "toUpper" | "toUpperCase" => string(t.to_uppercase()),
        "toLower" | "toLowerCase" => string(t.to_lowercase()),
        "trim" => s(t.trim()),
        "trimStart" => s(t.trim_start()),
        "trimEnd" => s(t.trim_end()),
        "charAt" => match num_arg(a, 0) {
            Some(i) if i >= 0 && (i as usize) < n => string(utf16_at(t, i as usize)),
            _ => s(""),
        },
        "charCodeAt" => match num_arg(a, 0) {
            Some(i) if i >= 0 && (i as usize) < n => V::Int(t.encode_utf16().nth(i as usize).unwrap() as i64),
            _ => V::Float(f64::NAN),
        },
        "indexOf" => V::Int(index_of(t, &str_arg(a, 0))),
        "lastIndexOf" => match t.rfind(&str_arg(a, 0)) {
            Some(byte) => V::Int(t[..byte].encode_utf16().count() as i64),
            None => V::Int(-1),
        },
        "slice" => {
            let (x, y) = slice_bounds(n, num_arg(a, 0), num_arg(a, 1));
            string(utf16_slice(t, x, y))
        }
        "substring" => {
            let c = |x: Option<i64>, d: usize| x.map(|v| v.clamp(0, n as i64) as usize).unwrap_or(d);
            let (mut x, mut y) = (c(num_arg(a, 0), 0), c(num_arg(a, 1), n));
            if x > y {
                std::mem::swap(&mut x, &mut y);
            }
            string(utf16_slice(t, x, y))
        }
        "replace" | "replaceAll" => {
            let from = str_arg(a, 0);
            if from.is_empty() {
                s(t)
            } else {
                string(t.replace(&from, &str_arg(a, 1)))
            }
        }
        "split" => {
            let sep = str_arg(a, 0);
            if sep.is_empty() {
                list(t.chars().map(|c| string(c.to_string())).collect())
            } else {
                list(t.split(sep.as_str()).map(s).collect())
            }
        }
        "padStart" | "padEnd" => {
            let width = num_arg(a, 0).unwrap_or(0).max(0) as usize;
            let fill = if a.len() > 1 && !a[1].is_nil() { str_arg(a, 1) } else { " ".into() };
            if n >= width || fill.is_empty() {
                s(t)
            } else {
                let pad: String = fill.chars().cycle().take(width - n).collect();
                if name == "padStart" {
                    string(pad + t)
                } else {
                    string(t.to_string() + &pad)
                }
            }
        }
        "repeat" => string(t.repeat(num_arg(a, 0).unwrap_or(0).max(0) as usize)),
        "concat" => string(format!("{}{}", t, a.iter().map(show).collect::<String>())),
        "toString" => s(t),
        "toInt" => to_int(&s(t)),
        "toFloat" => to_float(&s(t)),
        _ => return None,
    }))
}

fn js_compare(x: &V, y: &V) -> std::cmp::Ordering {
    match num_pair(x, y) {
        Some((p, q)) => p.partial_cmp(&q).unwrap_or(std::cmp::Ordering::Equal),
        None => show(x).cmp(&show(y)),
    }
}

fn sort_items(items: &mut Vec<V>, by: Option<&V>) -> Result<(), Ctl> {
    match by {
        None | Some(V::Nil) => {
            items.sort_by(js_compare);
            Ok(())
        }
        Some(f) => {
            // A comparator can fail, and Rust's sort can't stop early: keep the first error.
            let mut failure = None;
            items.sort_by(|x, y| {
                if failure.is_some() {
                    return std::cmp::Ordering::Equal;
                }
                match call(f, vec![x.clone(), y.clone()]) {
                    Ok(v) => match v {
                        V::Int(n) => n.cmp(&0),
                        V::Float(f) => f.partial_cmp(&0.0).unwrap_or(std::cmp::Ordering::Equal),
                        _ => std::cmp::Ordering::Equal,
                    },
                    Err(e) => {
                        failure = Some(e);
                        std::cmp::Ordering::Equal
                    }
                }
            });
            match failure {
                Some(e) => Err(e),
                None => Ok(()),
            }
        }
    }
}

fn list_method(lv: &V, l: &List, name: &str, a: &[V]) -> Option<R> {
    let r = (|| -> R {
        Ok(match name {
            "length" | "count" => V::Int(l.borrow().len() as i64),
            "isEmpty" => V::Bool(l.borrow().is_empty()),
            "push" | "append" => {
                check_not_sealed(lv)?;
                l.borrow_mut().extend(a.iter().cloned());
                V::Nil
            }
            "pop" => {
                check_not_sealed(lv)?;
                l.borrow_mut().pop().unwrap_or(V::Nil)
            }
            "first" => l.borrow().first().cloned().unwrap_or(V::Nil),
            "last" => l.borrow().last().cloned().unwrap_or(V::Nil),
            "contains" | "includes" => {
                let x = arg(a, 0);
                V::Bool(l.borrow().iter().any(|y| eq(&x, y)))
            }
            "indexOf" => {
                let x = arg(a, 0);
                V::Int(l.borrow().iter().position(|y| eq(&x, y)).map(|i| i as i64).unwrap_or(-1))
            }
            "map" => {
                let items = l.borrow().clone();
                let f = arg(a, 0);
                let mut out = Vec::with_capacity(items.len());
                for x in items {
                    out.push(call(&f, vec![x])?);
                }
                list(out)
            }
            "filter" => {
                let items = l.borrow().clone();
                let f = arg(a, 0);
                let mut out = Vec::new();
                for x in items {
                    if matches!(call(&f, vec![x.clone()])?, V::Bool(true)) {
                        out.push(x);
                    }
                }
                list(out)
            }
            "reduce" => {
                let items = l.borrow().clone();
                let f = arg(a, 0);
                let mut acc = arg(a, 1);
                for x in items {
                    acc = call(&f, vec![acc, x])?;
                }
                acc
            }
            "forEach" => {
                let items = l.borrow().clone();
                let f = arg(a, 0);
                for x in items {
                    call(&f, vec![x])?;
                }
                V::Nil
            }
            "find" => {
                let items = l.borrow().clone();
                let f = arg(a, 0);
                for x in items {
                    if matches!(call(&f, vec![x.clone()])?, V::Bool(true)) {
                        return Ok(x);
                    }
                }
                V::Nil
            }
            "any" | "all" => {
                let items = l.borrow().clone();
                let f = arg(a, 0);
                let want_all = name == "all";
                for x in items {
                    let hit = matches!(call(&f, vec![x])?, V::Bool(true));
                    if want_all && !hit {
                        return Ok(V::Bool(false));
                    }
                    if !want_all && hit {
                        return Ok(V::Bool(true));
                    }
                }
                V::Bool(want_all)
            }
            "join" => {
                let sep = if a.is_empty() || a[0].is_nil() { ",".to_string() } else { str_arg(a, 0) };
                string(l.borrow().iter().map(show).collect::<Vec<_>>().join(&sep))
            }
            "reversed" => list(l.borrow().iter().rev().cloned().collect()),
            "reverse" => {
                l.borrow_mut().reverse();
                lv.clone()
            }
            "sorted" => {
                let mut items = l.borrow().clone();
                sort_items(&mut items, a.first())?;
                list(items)
            }
            "sort" => {
                let mut items = l.borrow().clone();
                sort_items(&mut items, a.first())?;
                *l.borrow_mut() = items;
                lv.clone()
            }
            "slice" => {
                let n = l.borrow().len();
                let (x, y) = slice_bounds(n, num_arg(a, 0), num_arg(a, 1));
                list(l.borrow()[x..y].to_vec())
            }
            "concat" => {
                let mut items = l.borrow().clone();
                for x in a {
                    match x {
                        V::List(m) => items.extend(m.borrow().iter().cloned()),
                        other => items.push(other.clone()),
                    }
                }
                list(items)
            }
            "insert" => {
                let i = num_arg(a, 0).unwrap_or(0).clamp(0, l.borrow().len() as i64) as usize;
                l.borrow_mut().insert(i, arg(a, 1));
                V::Nil
            }
            "remove" => {
                at(lv.clone(), arg(a, 0))?;
                let i = num_arg(a, 0).unwrap_or(0) as usize;
                l.borrow_mut().remove(i)
            }
            "toString" => string(show(lv)),
            _ => return Err(Ctl::Brk), // not a list method
        })
    })();
    match r {
        Err(Ctl::Brk) => None,
        other => Some(other),
    }
}

/// `o.name(args)` on a value whose type the compiler doesn't know.
pub fn call_method(o: V, name: &str, args: Vec<V>) -> R {
    match &o {
        V::Nil => return panic(format!("can't call `{}` on nil", name)),
        V::Str(t) => {
            if let Some(r) = string_method(t, name, &args) {
                return r;
            }
            // "hello".sha256(): the `string` module's functions.
            let mut all = vec![o.clone()];
            all.extend(args.iter().cloned());
            if let Some(r) = crate::modules::try_call("string", name, all) {
                return r;
            }
        }
        V::List(l) => {
            if let Some(r) = list_method(&o, l, name, &args) {
                return r;
            }
        }
        V::Rec(r) => {
            let f = r.borrow().iter().find(|(k, _)| &**k == name).map(|(_, v)| v.clone());
            if let Some(f @ V::Fun(_)) = f {
                return call(&f, args);
            }
        }
        V::Obj(ob) if ob.ty == "Task" => {
            if let Some(r) = crate::spawn::task_method(&o, name, &args) {
                return r;
            }
        }
        V::Obj(ob) => {
            if let Some(m) = find_method(ob.ty, name) {
                return (m.0)(o.clone(), args);
            }
            // A field holding a function.
            let f = ob.fields.borrow().iter().find(|(k, _)| *k == name).map(|(_, v)| v.clone());
            if let Some(f @ V::Fun(_)) = f {
                return call(&f, args);
            }
        }
        V::Set(_) => {
            let mut all = vec![o.clone()];
            all.extend(args.iter().cloned());
            if let Some(r) = crate::modules::try_call("set", name, all) {
                return r;
            }
        }
        V::Int(_) | V::Float(_) => {
            if let Some(r) = number_method(&o, name, &args) {
                return r;
            }
        }
        _ => {}
    }
    match name {
        "toString" => Ok(string(show(&o))),
        "length" | "count" => Ok(V::Int(length(&o)?)),
        _ => panic(format!("a {} has no `{}`", type_name(&o), name)),
    }
}

// ---------- Result and Option ----------

pub fn is_ok(v: &V) -> bool {
    matches!(v, V::Res(r) if r.ok)
}
pub fn is_err(v: &V) -> bool {
    matches!(v, V::Res(r) if !r.ok)
}
pub fn res_value(v: &V) -> V {
    match v {
        V::Res(r) => r.value.clone(),
        _ => V::Nil,
    }
}
pub fn tag_is(v: &V, tag: &str) -> bool {
    matches!(v, V::Var(x) if x.tag == tag)
}
pub fn field(v: &V, i: usize) -> V {
    match v {
        V::Var(x) => x.values.get(i).cloned().unwrap_or(V::Nil),
        _ => V::Nil,
    }
}

/// `x?`: an err or nil returns from the enclosing function.
pub fn propagate(r: V) -> R {
    match &r {
        V::Nil => Err(Ctl::Ret(V::Nil)),
        V::Res(x) if !x.ok => Err(Ctl::Ret(r.clone())),
        V::Res(x) => Ok(x.value.clone()),
        _ => Ok(r),
    }
}

/// The end of a function body that may stop with `Ctl::Ret`.
pub fn finish(r: R) -> R {
    match r {
        Err(Ctl::Ret(v)) => Ok(v),
        Err(Ctl::Brk) | Err(Ctl::Cont) => Ok(V::Nil),
        other => other,
    }
}

// ---------- exceptions ----------

pub fn throw(v: V) -> R {
    Err(Ctl::Thrown(v))
}

/// Can a `catch` catch this? Failed checks and other bugs aren't exceptions.
pub fn catchable(c: &Ctl) -> bool {
    matches!(c, Ctl::Thrown(_))
}

/// `catch e: T`: was the thrown value a `T`?
pub fn thrown_is(c: &Ctl, t: &str) -> bool {
    match c {
        Ctl::Thrown(v) => is_type(v, t),
        _ => false,
    }
}

pub fn caught(c: Ctl) -> V {
    // Handled: the places it passed through no longer matter.
    TRACE.with(|t| t.borrow_mut().clear());
    match c {
        Ctl::Thrown(v) => v,
        Ctl::Panic(m) | Ctl::Expect(m) => exc(m),
        _ => V::Nil,
    }
}

pub fn check_failed(message: &str) -> R {
    panic(format!("check failed: {}", message))
}

pub fn no_match(v: &V) -> R {
    panic(format!("no case matched {}", show_in(v, true)))
}

// ---------- tests ----------

pub fn expect(cond: V) -> R {
    if !matches!(cond, V::Bool(true)) {
        return Err(Ctl::Expect(format!("expected true, got {}", show_in(&cond, true))));
    }
    Ok(V::Nil)
}

pub fn todo(msg: Option<&str>) -> R {
    write_err(&format!("TODO{}\n", msg.map(|m| format!(": {}", m)).unwrap_or_default()));
    Ok(V::Nil)
}

pub fn question(msg: Option<&str>) -> R {
    write_err(&format!("QUESTION{}\n", msg.map(|m| format!(": {}", m)).unwrap_or_default()));
    Ok(V::Nil)
}

pub type Feat = (&'static str, Box<dyn Fn() -> R>);

/// Run every `spec` and report, like the other targets.
pub fn run_specs(specs: Vec<(&'static str, Vec<Feat>)>) -> i32 {
    let (mut passed, mut failed) = (0, 0);
    for (name, feats) in specs {
        write_out(&format!("{}\n", name));
        for (feat, body) in feats {
            match finish(body()) {
                Ok(_) => {
                    passed += 1;
                    write_out(&format!("  ✓ {}\n", feat));
                }
                Err(e) => {
                    failed += 1;
                    let why = match e {
                        Ctl::Thrown(v) => format!("threw {}", message_of(&v)),
                        Ctl::Panic(m) | Ctl::Expect(m) => m,
                        _ => String::new(),
                    };
                    write_out(&format!("  ✗ {}: {}\n", feat, why));
                }
            }
        }
    }
    write_out(&format!("{} passed, {} failed\n", passed, failed));
    if failed > 0 {
        1
    } else {
        0
    }
}

// ---------- time ----------

pub fn sleep_ms(ms: V) -> R {
    match ms {
        V::Int(n) => crate::host::sleep(n.max(0) as f64 / 1000.0),
        V::Float(f) => crate::host::sleep(f / 1000.0),
        _ => {}
    }
    Ok(V::Nil)
}

/// When a `bench` block started, in milliseconds.
pub fn bench_start() -> f64 {
    crate::host::now_ms()
}

pub fn bench_end(start_ms: f64) -> R {
    write_out(&format!("bench: {:.6} s\n", (crate::host::now_ms() - start_ms) / 1000.0));
    Ok(V::Nil)
}

// ---------- conversions ----------

pub fn to_int(v: &V) -> V {
    match v {
        V::Int(n) => V::Int(*n),
        V::Float(f) => {
            if f.is_finite() {
                V::Int(f.trunc() as i64)
            } else {
                V::Nil
            }
        }
        other => {
            let text = show(other);
            let t = text.trim_start();
            let mut end = 0;
            for (i, c) in t.char_indices() {
                if c.is_ascii_digit() || (i == 0 && (c == '+' || c == '-')) {
                    end = i + c.len_utf8();
                } else {
                    break;
                }
            }
            t[..end].parse::<i64>().map(V::Int).unwrap_or(V::Nil)
        }
    }
}

pub fn to_float(v: &V) -> V {
    match v {
        V::Int(n) => V::Float(*n as f64),
        V::Float(f) => V::Float(*f),
        other => {
            let text = show(other);
            let t = text.trim_start();
            // The longest prefix that reads as a number, like parseFloat.
            let mut best = None;
            for end in (1..=t.len()).rev() {
                if !t.is_char_boundary(end) {
                    continue;
                }
                let p = &t[..end];
                if p.chars().all(|c| c.is_ascii_digit() || "+-.eE".contains(c)) {
                    if let Ok(f) = p.parse::<f64>() {
                        best = Some(f);
                        break;
                    }
                }
            }
            best.map(V::Float).unwrap_or(V::Nil)
        }
    }
}

// ---------- global functions ----------

fn num(v: &V) -> Result<f64, Ctl> {
    match v {
        V::Int(n) => Ok(*n as f64),
        V::Float(f) => Ok(*f),
        other => panic(format!("expected a number, got {}", type_name(other))),
    }
}

pub fn builtin(name: &str, a: Vec<V>) -> R {
    match name {
        "len" | "length" => Ok(V::Int(length(&arg(&a, 0))?)),
        "sum" => {
            let items = match (a.len(), a.first()) {
                (1, Some(V::List(l))) => l.borrow().clone(),
                _ => a.clone(),
            };
            let mut acc = V::Int(0);
            for x in items {
                acc = add(acc, x)?;
            }
            Ok(acc)
        }
        "sqrt" => Ok(V::Float(num(&arg(&a, 0))?.sqrt())),
        "abs" => match arg(&a, 0) {
            V::Int(n) => Ok(V::Int(n.abs())),
            other => Ok(V::Float(num(&other)?.abs())),
        },
        "min" | "max" => {
            let mut best = arg(&a, 0);
            for x in a.iter().skip(1) {
                let o = cmp(x, &best)?;
                if (name == "min" && o.is_lt()) || (name == "max" && o.is_gt()) {
                    best = x.clone();
                }
            }
            Ok(best)
        }
        "floor" => Ok(V::Int(num(&arg(&a, 0))?.floor() as i64)),
        "ceil" => Ok(V::Int(num(&arg(&a, 0))?.ceil() as i64)),
        "round" => Ok(V::Int((num(&arg(&a, 0))? + 0.5).floor() as i64)),
        "toString" | "str" => Ok(string(show(&arg(&a, 0)))),
        "toInt" | "int" | "parseInt" => Ok(to_int(&arg(&a, 0))),
        "toFloat" | "float" | "parseFloat" => Ok(to_float(&arg(&a, 0))),
        "typeOf" | "typeof" => Ok(string(type_name(&arg(&a, 0)))),
        "assert" => {
            if !matches!(arg(&a, 0), V::Bool(true)) {
                let why = match a.get(1) {
                    Some(m) if !m.is_nil() => format!(": {}", show(m)),
                    _ => String::new(),
                };
                return panic(format!("assertion failed{}", why));
            }
            Ok(V::Nil)
        }
        "print" => print(a),
        "panic" => panic(if a.is_empty() { "panic".to_string() } else { show(&a[0]) }),
        _ => panic(format!("no function `{}`", name)),
    }
}

// ---------- running ----------

pub fn report(e: Ctl) {
    match e {
        Ctl::Panic(m) | Ctl::Expect(m) => write_err(&format!("error: {}\n", m)),
        Ctl::Thrown(v) => write_err(&format!("Uncaught: {}\n", message_of(&v))),
        _ => return,
    }
    write_err(&where_text());
    FAILED.with(|f| f.set(true));
}

thread_local! {
    /// The functions an error going up has left, innermost first.
    static TRACE: RefCell<Vec<(&'static str, &'static str, u32)>> = RefCell::new(Vec::new());
}

/// A function's result on its way out: an error that isn't handled notes
/// the function and the line it was on, as Node and Dart print them.
#[inline]
pub fn traced<T>(r: Result<T, Ctl>, func: &'static str, file: &'static str, line: u32) -> Result<T, Ctl> {
    if let Err(Ctl::Panic(_) | Ctl::Thrown(_)) = &r {
        TRACE.with(|t| {
            let mut t = t.borrow_mut();
            if t.len() < 8 {
                t.push((func, file, line));
            }
        });
    }
    r
}

/// `  at f (file.ely:3)` for each place an error passed, as on Node: a path
/// under the current folder is shown from there.
fn where_text() -> String {
    let here = std::env::current_dir().ok().map(|d| format!("{}{}", d.display(), std::path::MAIN_SEPARATOR));
    TRACE.with(|t| {
        let t = t.borrow();
        let mut out = String::new();
        for (func, file, line) in t.iter() {
            let file = match &here {
                Some(h) if file.starts_with(h.as_str()) => &file[h.len()..],
                _ => file,
            };
            out.push_str(&format!("  at {} ({}:{})\n", func, file, line));
        }
        out
    })
}

/// In a browser (the WebGPU build of a game): run the top level and `main`
/// on the page's thread; a game's frames go on after it returns.
#[cfg(all(target_arch = "wasm32", feature = "webgpu"))]
pub fn run_main(main: fn() -> R) {
    if let Err(e) = finish(main()) {
        report(e);
    }
    flush_console();
}

/// Run the program's top level and `main`, report what went wrong, exit.
#[cfg(not(all(target_arch = "wasm32", feature = "webgpu")))]
pub fn run_main(main: fn() -> R) -> ! {
    // A game's window must be opened on the first thread (macOS asks for it).
    #[cfg(feature = "game")]
    {
        if let Err(e) = finish(main()) {
            report(e);
        }
        crate::modules::run_scheduled();
        let _ = std::io::stdout().flush();
        std::process::exit(if FAILED.with(|f| f.get()) { 1 } else { 0 });
    }
    #[allow(unreachable_code)]
    // Deep recursion is a stack overflow in Elysium too: give the program room.
    let code = std::thread::Builder::new()
        .stack_size(256 * 1024 * 1024)
        .spawn(move || {
            if let Err(e) = finish(main()) {
                report(e);
            }
            crate::modules::run_scheduled();
            let _ = std::io::stdout().flush();
            if FAILED.with(|f| f.get()) {
                1
            } else {
                0
            }
        })
        .expect("start the main thread")
        .join()
        .unwrap_or(1);
    std::process::exit(code)
}

/// `elysium test`: run the specs and exit with their result.
pub fn run_tests(setup: fn() -> R, specs: fn() -> Vec<(&'static str, Vec<Feat>)>) -> ! {
    let code = std::thread::Builder::new()
        .stack_size(256 * 1024 * 1024)
        .spawn(move || {
            let mut code = 0;
            if let Err(e) = finish(setup()) {
                report(e);
                code = 1;
            }
            code.max(run_specs(specs()))
        })
        .map(|h| h.join().unwrap_or(1))
        .unwrap_or(1);
    let _ = std::io::stdout().flush();
    std::process::exit(code)
}
