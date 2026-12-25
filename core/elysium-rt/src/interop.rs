//! Rust code calling an Elysium program (`--target rust`): Rust values go in
//! and come out as Elysium values, and a call that fails gives an `Error`
//! instead of stopping the program.
//!
//! The generated crate's public functions use these: `fn area(s: Value) ->
//! Result<f64, Error>` turns its arguments into values with `IntoValue`,
//! calls the Elysium function, and turns the result back with `FromValue`.

use crate::value::*;
use std::fmt;

/// Why a call into Elysium failed.
#[derive(Clone, Debug, PartialEq)]
pub enum Error {
    /// The Elysium code threw this message (a `throw`, or an error from a
    /// `throws` function that nothing caught).
    Thrown(String),
    /// A bug found while running: a failed check, a position outside a list.
    Panic(String),
    /// The value that came back wasn't the type the Rust signature says.
    Type { wanted: &'static str, got: String },
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::Thrown(m) => write!(f, "{}", m),
            Error::Panic(m) => write!(f, "error: {}", m),
            Error::Type { wanted, got } => write!(f, "wanted {}, got {}", wanted, got),
        }
    }
}

impl std::error::Error for Error {}

/// A stopped computation as an `Error` (a `return` that got out is its value).
pub fn finish_call(r: R) -> Result<V, Error> {
    match finish(r) {
        Ok(v) => Ok(v),
        Err(Ctl::Thrown(v)) => Err(Error::Thrown(message_of(&v))),
        Err(Ctl::Panic(m)) | Err(Ctl::Expect(m)) => Err(Error::Panic(m)),
        Err(_) => Ok(V::Nil),
    }
}

/// A Rust value as an Elysium value.
pub trait IntoValue {
    fn into_value(self) -> V;
}

/// An Elysium value as a Rust value, or why it isn't one.
pub trait FromValue: Sized {
    fn from_value(v: V) -> Result<Self, Error>;
}

fn wrong<T>(wanted: &'static str, v: &V) -> Result<T, Error> {
    Err(Error::Type { wanted, got: type_name(v) })
}

impl IntoValue for V {
    fn into_value(self) -> V {
        self
    }
}
impl FromValue for V {
    fn from_value(v: V) -> Result<Self, Error> {
        Ok(v)
    }
}

impl IntoValue for () {
    fn into_value(self) -> V {
        V::Nil
    }
}
impl FromValue for () {
    fn from_value(_: V) -> Result<Self, Error> {
        Ok(())
    }
}

impl IntoValue for bool {
    fn into_value(self) -> V {
        V::Bool(self)
    }
}
impl FromValue for bool {
    fn from_value(v: V) -> Result<Self, Error> {
        match v {
            V::Bool(b) => Ok(b),
            other => wrong("Bool", &other),
        }
    }
}

impl IntoValue for i64 {
    fn into_value(self) -> V {
        V::Int(self)
    }
}
impl FromValue for i64 {
    fn from_value(v: V) -> Result<Self, Error> {
        match v {
            V::Int(i) => Ok(i),
            V::Float(f) if f.fract() == 0.0 => Ok(f as i64),
            other => wrong("Int", &other),
        }
    }
}

impl IntoValue for i32 {
    fn into_value(self) -> V {
        V::Int(self as i64)
    }
}

impl IntoValue for f64 {
    fn into_value(self) -> V {
        V::Float(self)
    }
}
impl FromValue for f64 {
    fn from_value(v: V) -> Result<Self, Error> {
        match v {
            V::Float(f) => Ok(f),
            V::Int(i) => Ok(i as f64),
            other => wrong("Float", &other),
        }
    }
}

impl IntoValue for &str {
    fn into_value(self) -> V {
        s(self)
    }
}
impl IntoValue for String {
    fn into_value(self) -> V {
        string(self)
    }
}
impl FromValue for String {
    fn from_value(v: V) -> Result<Self, Error> {
        match v {
            V::Str(t) => Ok(t.to_string()),
            other => wrong("String", &other),
        }
    }
}

impl<T: IntoValue> IntoValue for Vec<T> {
    fn into_value(self) -> V {
        list(self.into_iter().map(IntoValue::into_value).collect())
    }
}
impl<T: IntoValue + Clone> IntoValue for &[T] {
    fn into_value(self) -> V {
        list(self.iter().cloned().map(IntoValue::into_value).collect())
    }
}
impl<T: FromValue> FromValue for Vec<T> {
    fn from_value(v: V) -> Result<Self, Error> {
        match v {
            V::List(items) | V::Set(items) => items.borrow().iter().cloned().map(T::from_value).collect(),
            other => wrong("List", &other),
        }
    }
}

impl<T: IntoValue> IntoValue for Option<T> {
    fn into_value(self) -> V {
        match self {
            Some(x) => x.into_value(),
            None => V::Nil,
        }
    }
}
impl<T: FromValue> FromValue for Option<T> {
    fn from_value(v: V) -> Result<Self, Error> {
        match v {
            V::Nil => Ok(None),
            other => T::from_value(other).map(Some),
        }
    }
}

/// An Elysium `Result<T, E>`: `ok(v)` or `err(e)`.
impl<T: IntoValue, E: IntoValue> IntoValue for Result<T, E> {
    fn into_value(self) -> V {
        match self {
            Ok(x) => ok(x.into_value()),
            Err(e) => err(e.into_value()),
        }
    }
}
impl<T: FromValue, E: FromValue> FromValue for Result<T, E> {
    fn from_value(v: V) -> Result<Self, Error> {
        match v {
            V::Res(r) if r.ok => Ok(Ok(T::from_value(r.value.clone())?)),
            V::Res(r) => Ok(Err(E::from_value(r.value.clone())?)),
            other => wrong("Result", &other),
        }
    }
}

/// A Rust closure as an Elysium function: it takes the call's arguments.
pub fn function(f: impl Fn(Vec<V>) -> V + 'static) -> V {
    fun(move |args| Ok(f(args)))
}

/// Which case of an enum a value is (`"Circle"`), or `None` for a value
/// that isn't an enum's.
pub fn case_of(v: &V) -> Option<&'static str> {
    match v {
        V::Var(var) => Some(var.tag),
        _ => None,
    }
}

/// A field of a value: an enum case's by name (`"r"`), a record's, or an
/// object's; `Nil` when it has none.
pub fn field_of(v: &V, name: &str) -> V {
    match v {
        V::Var(var) => var.names.iter().position(|n| *n == name).and_then(|i| var.values.get(i).cloned()).unwrap_or(V::Nil),
        V::Rec(fields) => fields.borrow().iter().find(|(k, _)| &**k == name).map(|(_, v)| v.clone()).unwrap_or(V::Nil),
        V::Obj(o) => o.fields.borrow().iter().find(|(k, _)| *k == name).map(|(_, v)| v.clone()).unwrap_or(V::Nil),
        _ => V::Nil,
    }
}

/// A record (`{"name": "Ann", "age": 3}` in Elysium) from Rust pairs.
pub fn record(fields: Vec<(&str, V)>) -> V {
    rec(fields)
}

/// How Elysium prints a value (`print(v)`).
pub fn show_value(v: &V) -> String {
    show(v)
}
