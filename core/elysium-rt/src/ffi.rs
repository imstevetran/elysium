//! Core modules called from other languages (decision 24): a Flutter app
//! through `dart:ffi`, a web page through WebAssembly.
//!
//! Each core module exports three C functions, named after the module:
//! `ely_<m>_call(name, name_len, args, args_len) -> *mut u8`,
//! `ely_<m>_alloc(len)` and `ely_<m>_free(ptr, len)`. Arguments go in as a
//! JSON list; the answer comes back in a buffer whose first four bytes are
//! its length (little-endian), then JSON: `{"ok": value, "out": printed}` or
//! `{"error": message, "out": printed}`. The caller frees it with length + 4. Only data crosses: numbers,
//! text, Bool, nil, and lists and records of them.
//!
//! A function the app passes (a callback) crosses as `{"$fn": id}`. Calling
//! it calls the host's `ely_host_callback(id, args, args_len)` with the
//! arguments as a JSON list; the host answers in a buffer it fills through
//! `ely_<m>_alloc` (length, then `{"ok": value}` or `{"error": message}`),
//! which is freed here. On the web that function is a wasm import; a native
//! host hands it over once with `ely_<m>_set_host`. A callback lives as long
//! as the call it was passed to.

use crate::modules::{json_parse, wire_stringify};
use crate::value::*;
use std::cell::{Cell, RefCell};
use std::rc::Rc;

/// The module's exported functions: `None` when there is no such function.
pub type Dispatch = fn(&str, Vec<V>) -> Option<R>;

thread_local! {
    static READY: Cell<bool> = Cell::new(false);
    static HOST: Cell<Option<HostFn>> = Cell::new(None);
}

/// The host's callback entry point: callback id, JSON arguments -> its answer.
pub type HostFn = unsafe extern "C" fn(u32, *const u8, usize) -> *mut u8;

/// A native host's callback entry point (the body of `ely_<m>_set_host`).
pub fn set_host(f: HostFn) {
    HOST.with(|h| h.set(Some(f)));
}

#[cfg(target_arch = "wasm32")]
#[link(wasm_import_module = "env")]
extern "C" {
    fn ely_host_callback(id: u32, args: *const u8, len: usize) -> *mut u8;
}

fn host() -> Option<HostFn> {
    #[cfg(target_arch = "wasm32")]
    {
        Some(ely_host_callback)
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        HOST.with(|h| h.get())
    }
}

/// Call the host's callback `id`.
fn call_host(id: u32, args: Vec<V>) -> R {
    let Some(f) = host() else {
        return Err(Ctl::Panic("this app can't take calls back from the core module".into()));
    };
    let a = wire_stringify(&list(args)).into_bytes();
    let reply = unsafe {
        let rp = f(id, a.as_ptr(), a.len());
        let len = u32::from_le_bytes(std::slice::from_raw_parts(rp, 4).try_into().unwrap()) as usize;
        let text = String::from_utf8_lossy(std::slice::from_raw_parts(rp.add(4), len)).into_owned();
        free(rp, len + 4);
        text
    };
    let r = json_parse(&reply);
    let field = |k: &str| match &r {
        V::Rec(fs) => fs.borrow().iter().find(|(n, _)| &**n == k).map(|(_, v)| v.clone()),
        _ => None,
    };
    match (field("ok"), field("error")) {
        (_, Some(e)) => Err(Ctl::Thrown(exc(match e {
            V::Str(t) => t.to_string(),
            _ => "the callback failed".into(),
        }))),
        (Some(v), _) => Ok(v),
        _ => Ok(V::Nil),
    }
}

/// An argument `{"$fn": id}` becomes a function that calls the host back.
fn callbacks(v: V) -> V {
    let id = match &v {
        V::Rec(fs) => {
            let fs = fs.borrow();
            match fs.as_slice() {
                [(k, V::Int(id))] if &**k == "$fn" => Some(*id as u32),
                _ => None,
            }
        }
        _ => None,
    };
    match id {
        Some(id) => fun(move |args| call_host(id, args)),
        None => v,
    }
}

fn answer(key: &str, value: String, out: &str) -> String {
    format!("{{{}:{},\"out\":{}}}", json_quote(key), value, json_quote(out))
}

fn message(c: Ctl) -> String {
    match c {
        Ctl::Panic(m) | Ctl::Expect(m) => m,
        Ctl::Thrown(v) => format!("uncaught {}", message_of(&v)),
        Ctl::Ret(_) | Ctl::Brk | Ctl::Cont => "the function ended in an unexpected way".into(),
    }
}

/// Call `name` with JSON `args`; the module's top level runs on the first call.
pub fn call_json(init: fn() -> R, dispatch: Dispatch, name: &str, args: &str) -> String {
    let out = Rc::new(RefCell::new(String::new()));
    let sink = out.clone();
    set_writer(move |t| sink.borrow_mut().push_str(t));
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| -> Result<Option<V>, Ctl> {
        if !READY.with(|r| r.replace(true)) {
            finish(init())?;
        }
        let args = match json_parse(args) {
            V::List(l) => l.borrow().iter().cloned().map(callbacks).collect(),
            _ => return panic("the arguments must be a JSON list"),
        };
        match dispatch(name, args) {
            Some(r) => finish(r).map(Some),
            None => Ok(None),
        }
    }));
    clear_writer();
    let printed = out.borrow().clone();
    match result {
        Ok(Ok(Some(v))) => answer("ok", wire_stringify(&v), &printed),
        Ok(Ok(None)) => answer("error", json_quote(&format!("this core module has no function `{}`", name)), &printed),
        Ok(Err(c)) => answer("error", json_quote(&message(c)), &printed),
        Err(_) => answer("error", json_quote("the core module crashed (a runtime bug)"), &printed),
    }
}

/// Make a value fit a parameter's declared type: a whole number passed to a
/// `Float` becomes a Float (JavaScript has one kind of number).
pub fn coerce(v: V, ty: &str) -> V {
    let ty = ty.trim();
    if let Some(inner) = ty.strip_suffix('?') {
        return if v.is_nil() { v } else { coerce(v, inner) };
    }
    match (ty, &v) {
        ("Float", V::Int(n)) => V::Float(*n as f64),
        _ => {
            let inner = ty.strip_prefix("List<").and_then(|t| t.strip_suffix('>'));
            match (inner, &v) {
                (Some(t), V::List(l)) => {
                    let items: Vec<V> = l.borrow().iter().cloned().map(|x| coerce(x, t)).collect();
                    list(items)
                }
                _ => v,
            }
        }
    }
}

/// A buffer the caller fills (WebAssembly hosts write the arguments here).
pub fn alloc(len: usize) -> *mut u8 {
    Box::into_raw(vec![0u8; len].into_boxed_slice()) as *mut u8
}

/// Give back a buffer from `alloc` or `c_call`.
///
/// # Safety
/// `ptr` and `len` must come from `alloc` or `c_call`, once.
pub unsafe fn free(ptr: *mut u8, len: usize) {
    drop(Box::from_raw(std::ptr::slice_from_raw_parts_mut(ptr, len)));
}

/// The body of `ely_<m>_call`.
///
/// # Safety
/// `name` and `args` must point at `name_len` and `args_len` readable bytes.
pub unsafe fn c_call(init: fn() -> R, dispatch: Dispatch, name: *const u8, name_len: usize, args: *const u8, args_len: usize) -> *mut u8 {
    let text = |p: *const u8, n: usize| -> String {
        if n == 0 {
            String::new()
        } else {
            String::from_utf8_lossy(std::slice::from_raw_parts(p, n)).into_owned()
        }
    };
    let reply = call_json(init, dispatch, &text(name, name_len), &text(args, args_len)).into_bytes();
    let mut buf = Vec::with_capacity(reply.len() + 4);
    buf.extend_from_slice(&(reply.len() as u32).to_le_bytes());
    buf.extend_from_slice(&reply);
    Box::into_raw(buf.into_boxed_slice()) as *mut u8
}
