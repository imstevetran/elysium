//! Elysium's standard modules on the native target: `console`, `math`,
//! `string`, ... Each function takes its arguments as a list, like the
//! other targets' runtimes.

use crate::value::*;
use std::cell::RefCell;

/// `module.name(args)`.
pub fn call_mod(module: &str, name: &str, args: Vec<V>) -> R {
    match try_call(module, name, args) {
        Some(r) => r,
        None => panic(format!("`{}.{}` isn't available on the native target yet", module, name)),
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

pub fn try_call(module: &str, name: &str, a: Vec<V>) -> Option<R> {
    Some(match (module, name) {
        ("console", "print" | "log" | "info" | "debug") => print(a),
        ("console", "write") => {
            write_out(&a.iter().map(show).collect::<String>());
            Ok(V::Nil)
        }
        ("console", "warn" | "error") => {
            write_err(&format!("{}\n", a.iter().map(show).collect::<String>()));
            Ok(V::Nil)
        }
        ("math", _) => math(name, &a),
        _ => return None,
    })
}

fn math(name: &str, a: &[V]) -> R {
    let one = |g: fn(f64) -> f64| -> R { Ok(V::Float(g(f(a, 0)?))) };
    match name {
        "sqrt" => one(f64::sqrt),
        "sin" => one(f64::sin),
        "cos" => one(f64::cos),
        "tan" => one(f64::tan),
        "atan" => one(f64::atan),
        "exp" => one(f64::exp),
        "log" => one(f64::ln),
        "log10" => one(f64::log10),
        "log2" => one(f64::log2),
        "atan2" => Ok(V::Float(f(a, 0)?.atan2(f(a, 1)?))),
        "pow" => Ok(V::Float(f(a, 0)?.powf(f(a, 1)?))),
        "hypot" => Ok(V::Float(f(a, 0)?.hypot(f(a, 1)?))),
        "floor" => Ok(V::Int(f(a, 0)?.floor() as i64)),
        "ceil" => Ok(V::Int(f(a, 0)?.ceil() as i64)),
        "round" => Ok(V::Int((f(a, 0)? + 0.5).floor() as i64)),
        "trunc" => Ok(V::Int(f(a, 0)?.trunc() as i64)),
        "abs" | "min" | "max" => builtin(name, a.to_vec()),
        "random" => Ok(V::Float(random())),
        "clamp" => {
            let (x, lo, hi) = (f(a, 0)?, f(a, 1)?, f(a, 2)?);
            Ok(V::Float(x.max(lo).min(hi)))
        }
        "pi" => Ok(V::Float(std::f64::consts::PI)),
        _ => panic(format!("`math.{}` isn't available on the native target yet", name)),
    }
}

thread_local! {
    static SEED: RefCell<u64> = RefCell::new(
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos() as u64).unwrap_or(1) | 1,
    );
}

/// A number in [0, 1) (xorshift; not for secrets).
pub fn random() -> f64 {
    SEED.with(|s| {
        let mut x = *s.borrow();
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        *s.borrow_mut() = x;
        (x >> 11) as f64 / (1u64 << 53) as f64
    })
}

/// Scheduled functions (`func f() schedule "every 5 seconds"`) run after main.
pub fn run_scheduled() {}
