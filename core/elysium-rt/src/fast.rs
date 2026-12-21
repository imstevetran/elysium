//! Typed fast paths: functions of whole numbers, decimals and booleans run on
//! `i64`, `f64` and `bool` directly, with the same checks (and messages) as
//! the operations on values.

use crate::value::{Ctl, V};

pub type F<T> = Result<T, Ctl>;

#[cold]
fn too_big(x: i64, op: &str, y: i64) -> Ctl {
    Ctl::Panic(format!("whole number too big: {} {} {}", x, op, y))
}

#[inline]
pub fn iadd(x: i64, y: i64) -> F<i64> {
    x.checked_add(y).ok_or_else(|| too_big(x, "+", y))
}
#[inline]
pub fn isub(x: i64, y: i64) -> F<i64> {
    x.checked_sub(y).ok_or_else(|| too_big(x, "-", y))
}
#[inline]
pub fn imul(x: i64, y: i64) -> F<i64> {
    x.checked_mul(y).ok_or_else(|| too_big(x, "*", y))
}
#[inline]
pub fn idiv(x: i64, y: i64) -> F<i64> {
    if y == 0 {
        return Err(Ctl::Panic("division by zero".into()));
    }
    Ok(x.wrapping_div(y))
}
#[inline]
pub fn irem(x: i64, y: i64) -> F<i64> {
    if y == 0 {
        return Err(Ctl::Panic("division by zero".into()));
    }
    Ok(x.wrapping_rem(y))
}
#[inline]
pub fn ineg(x: i64) -> F<i64> {
    x.checked_neg().ok_or_else(|| Ctl::Panic(format!("whole number too big: -{}", x)))
}

#[inline]
pub fn iabs(x: i64) -> F<i64> {
    x.checked_abs().ok_or_else(|| Ctl::Panic(format!("whole number too big: abs of {}", x)))
}
/// `a.min(b)` / `a.max(b)`, as on values (`b` only when it's smaller / larger).
#[inline]
pub fn fmin(a: f64, b: f64) -> f64 {
    if b < a { b } else { a }
}
#[inline]
pub fn fmax(a: f64, b: f64) -> f64 {
    if b > a { b } else { a }
}
pub use crate::value::whole;

/// A value passed to a fast function's `Int` parameter.
pub fn arg_int(v: V, f: &str, p: &str) -> F<i64> {
    match v {
        V::Int(n) => Ok(n),
        V::Float(x) if x.fract() == 0.0 && x.abs() < 9.0e15 => Ok(x as i64),
        v => Err(Ctl::Panic(format!("{}: `{}` must be an Int, not a {}", f, p, crate::value::type_name(&v)))),
    }
}
/// A value passed to a fast function's `Float` parameter (a whole number is
/// widened, as in arithmetic).
pub fn arg_float(v: V, f: &str, p: &str) -> F<f64> {
    match v {
        V::Float(x) => Ok(x),
        V::Int(n) => Ok(n as f64),
        v => Err(Ctl::Panic(format!("{}: `{}` must be a Float, not a {}", f, p, crate::value::type_name(&v)))),
    }
}
pub fn arg_bool(v: V, f: &str, p: &str) -> F<bool> {
    match v {
        V::Bool(b) => Ok(b),
        v => Err(Ctl::Panic(format!("{}: `{}` must be a Bool, not a {}", f, p, crate::value::type_name(&v)))),
    }
}
