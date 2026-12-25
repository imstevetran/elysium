//! `timer`: a function run once after some milliseconds (`after`), or again
//! and again (`every`), on the program's own thread whenever it waits (a
//! server between requests, a game between frames, and after `main` ends),
//! as JavaScript's and Dart's timers do. A program waits for its timers
//! before it ends, as Node does, until `cancel` stops them.

use crate::value::*;
use std::cell::{Cell, RefCell};

struct Timer {
    id: i64,
    due: f64,
    every: Option<f64>,
    f: V,
}

thread_local! {
    static TIMERS: RefCell<Vec<Timer>> = const { RefCell::new(Vec::new()) };
    static NEXT: Cell<i64> = const { Cell::new(1) };
}

fn ms(v: Option<&V>) -> f64 {
    match v {
        Some(V::Int(n)) => (*n).max(0) as f64,
        Some(V::Float(f)) => f.max(0.0),
        _ => 0.0,
    }
}

fn add(a: &[V], repeat: bool) -> V {
    let id = NEXT.with(|n| {
        let id = n.get();
        n.set(id + 1);
        id
    });
    let wait = ms(a.first());
    // `every(0, f)` would never let anything else run.
    let every = repeat.then(|| wait.max(1.0));
    let f = a.get(1).cloned().unwrap_or(V::Nil);
    TIMERS.with(|t| t.borrow_mut().push(Timer { id, due: crate::host::now_ms() + wait, every, f }));
    V::Int(id)
}

pub fn call(name: &str, a: &[V]) -> Option<R> {
    Some(Ok(match name {
        "after" => add(a, false),
        "every" => add(a, true),
        "cancel" => {
            let id = match a.first() {
                Some(V::Int(n)) => *n,
                _ => return Some(Ok(V::Nil)),
            };
            TIMERS.with(|t| t.borrow_mut().retain(|x| x.id != id));
            V::Nil
        }
        _ => return None,
    }))
}

/// Run the timers that are due, oldest due first; whether any ran.
pub fn run_due() -> bool {
    let now = crate::host::now_ms();
    let mut ran = false;
    loop {
        // One at a time: a timer may add or cancel others.
        let next = TIMERS.with(|t| {
            let mut t = t.borrow_mut();
            let i = t.iter().enumerate().filter(|(_, x)| x.due <= now).min_by(|a, b| a.1.due.total_cmp(&b.1.due)).map(|(i, _)| i)?;
            let f = t[i].f.clone();
            match t[i].every {
                Some(every) => t[i].due = now.max(t[i].due + every),
                None => {
                    t.remove(i);
                }
            }
            Some(f)
        });
        let Some(f) = next else { break };
        ran = true;
        if let Err(e) = finish(call_fn(&f)) {
            report(e);
        }
    }
    ran
}

fn call_fn(f: &V) -> R {
    crate::value::call(f, Vec::new())
}

/// How long until the next timer is due (ms), or nil when there's none.
pub fn next_wait() -> Option<f64> {
    TIMERS.with(|t| t.borrow().iter().map(|x| x.due).min_by(|a, b| a.total_cmp(b))).map(|due| (due - crate::host::now_ms()).max(0.0))
}

/// After `main`: wait for the timers, as Node does, until none is left.
#[cfg(not(target_arch = "wasm32"))]
pub fn run_until_done() {
    while let Some(wait) = next_wait() {
        if wait > 0.0 {
            std::thread::sleep(std::time::Duration::from_micros((wait * 1000.0) as u64));
        }
        run_due();
        let _ = std::io::Write::flush(&mut std::io::stdout());
    }
}
