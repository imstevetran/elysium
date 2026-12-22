//! `spawn work(a, b)`: a top-level function run in the background
//! (decision 29).
//!
//! The task gets its own thread with its own copy of the program's
//! top-level values (they are set up again there), so nothing is shared and
//! nothing needs a lock. What goes in and what comes out is plain data
//! (nil, booleans, numbers, strings, lists, sets, records), copied across.
//! The same rules hold on the web (a Web Worker) and in Dart (an isolate).

use crate::value::*;
use std::cell::RefCell;
use std::rc::Rc;
use std::collections::VecDeque;
use std::sync::{Arc, Mutex};

/// A value that can cross to another thread.
enum Plain {
    Nil,
    Bool(bool),
    Int(i64),
    Float(f64),
    Str(String),
    List(Vec<Plain>),
    Set(Vec<Plain>),
    Rec(Vec<(String, Plain)>),
}

fn to_plain(v: &V) -> Result<Plain, String> {
    Ok(match v {
        V::Nil => Plain::Nil,
        V::Bool(b) => Plain::Bool(*b),
        V::Int(n) => Plain::Int(*n),
        V::Float(x) => Plain::Float(*x),
        V::Str(t) => Plain::Str(t.to_string()),
        V::List(l) => Plain::List(l.borrow().iter().map(to_plain).collect::<Result<_, _>>()?),
        V::Set(l) => Plain::Set(l.borrow().iter().map(to_plain).collect::<Result<_, _>>()?),
        V::Rec(r) => Plain::Rec(
            r.borrow().iter().map(|(k, v)| Ok((k.to_string(), to_plain(v)?))).collect::<Result<_, String>>()?,
        ),
        other => {
            return Err(format!(
                "a background task takes and gives plain data (numbers, strings, lists, records), not a {}",
                type_name(other)
            ))
        }
    })
}

fn from_plain(p: Plain) -> V {
    match p {
        Plain::Nil => V::Nil,
        Plain::Bool(b) => V::Bool(b),
        Plain::Int(n) => V::Int(n),
        Plain::Float(x) => V::Float(x),
        Plain::Str(t) => string(t),
        Plain::List(xs) => list(xs.into_iter().map(from_plain).collect()),
        Plain::Set(xs) => V::Set(Rc::new(RefCell::new(xs.into_iter().map(from_plain).collect()))),
        Plain::Rec(fs) => V::Rec(Rc::new(RefCell::new(
            fs.into_iter().map(|(k, v)| (Rc::from(k.as_str()), from_plain(v))).collect(),
        ))),
    }
}

/// What a task ends with: its result, or why it stopped.
type Outcome = Arc<Mutex<Option<Result<Plain, String>>>>;

/// Messages one way between a task and the program that started it.
type Mailbox = Arc<Mutex<VecDeque<Plain>>>;

/// A task as its starter sees it: how it ended, and the two mailboxes.
#[derive(Clone)]
struct Slot {
    outcome: Outcome,
    to_task: Mailbox,
    to_parent: Mailbox,
    /// In a browser the task is a Web Worker: messages to it go there.
    #[cfg(all(target_arch = "wasm32", feature = "webgpu"))]
    worker: Option<web_sys::Worker>,
}

thread_local! {
    static TASKS: RefCell<Vec<Slot>> = RefCell::new(Vec::new());
    /// In a task: its mailboxes from and to the program that started it.
    static PARENT: RefCell<Option<(Mailbox, Mailbox)>> = RefCell::new(None);
    /// True while a task sets up its own copy of the top-level values. A
    /// `spawn` there (`var job = spawn work()`) starts nothing, or every task
    /// would start another: its Task just never finishes.
    static SETTING_UP: std::cell::Cell<bool> = std::cell::Cell::new(false);
}

/// Start `run(args)` on a new thread, after `init` sets up the top-level
/// values there. Gives a Task.
pub fn spawn_task(init: fn() -> R, run: fn(Vec<V>) -> R, args: Vec<V>) -> R {
    let plain = match args.iter().map(to_plain).collect::<Result<Vec<_>, _>>() {
        Ok(p) => p,
        Err(m) => return panic(m),
    };
    #[allow(unused_mut)]
    let mut slot = Slot {
        outcome: Arc::new(Mutex::new(None)),
        to_task: Mailbox::default(),
        to_parent: Mailbox::default(),
        #[cfg(all(target_arch = "wasm32", feature = "webgpu"))]
        worker: None,
    };
    if SETTING_UP.with(|s| s.get()) {
        return Ok(task_value(slot));
    }
    #[cfg(all(target_arch = "wasm32", feature = "webgpu"))]
    {
        slot.worker = Some(web::start(&slot, init, run, &plain)?);
        return Ok(task_value(slot));
    }
    #[allow(unreachable_code)]
    let out = slot.outcome.clone();
    let boxes = (slot.to_task.clone(), slot.to_parent.clone());
    let started = std::thread::Builder::new().stack_size(64 * 1024 * 1024).spawn(move || {
        PARENT.with(|p| *p.borrow_mut() = Some(boxes));
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(move || {
            let go = || -> R {
                SETTING_UP.with(|s| s.set(true));
                let set_up = finish(init());
                SETTING_UP.with(|s| s.set(false));
                set_up?;
                finish(run(plain.into_iter().map(from_plain).collect()))
            };
            match go() {
                Ok(v) => to_plain(&v),
                Err(Ctl::Panic(m)) | Err(Ctl::Expect(m)) => Err(m),
                Err(Ctl::Thrown(v)) => Err(message_of(&v)),
                Err(_) => Ok(Plain::Nil),
            }
        }));
        let result = result.unwrap_or_else(|_| Err("it crashed".to_string()));
        *out.lock().unwrap() = Some(result);
    });
    if let Err(e) = started {
        return panic(format!("can't start a background task: {}", e));
    }
    Ok(task_value(slot))
}

fn task_value(slot: Slot) -> V {
    let id = TASKS.with(|t| {
        let mut t = t.borrow_mut();
        t.push(slot);
        t.len() - 1
    });
    let task = obj("Task", &["id"]);
    if let V::Obj(o) = &task {
        o.fields.borrow_mut()[0].1 = V::Int(id as i64);
    }
    task
}

fn slot_of(task: &V) -> Option<Slot> {
    let V::Obj(o) = task else { return None };
    if o.ty != "Task" {
        return None;
    }
    let Some(V::Int(id)) = o.fields.borrow().first().map(|f| f.1.clone()) else { return None };
    TASKS.with(|t| t.borrow().get(id as usize).cloned())
}

/// Put a copy of `v` in a mailbox.
fn post(to: &Mailbox, v: &V) -> R {
    match to_plain(v) {
        Ok(p) => {
            to.lock().unwrap().push_back(p);
            Ok(V::Nil)
        }
        Err(_) => panic(format!("a message to or from a background task is plain data (numbers, strings, lists, records), not a {}", type_name(v))),
    }
}

/// The next message in a mailbox, or nil.
fn take(from: &Mailbox) -> R {
    Ok(from.lock().unwrap().pop_front().map(from_plain).unwrap_or(V::Nil))
}

/// `parent.send(x)` and `parent.tryReceive()` in a task.
pub fn parent(name: &str, a: &[V]) -> Option<R> {
    // A task in a Web Worker posts to its starter at once.
    #[cfg(all(target_arch = "wasm32", feature = "webgpu"))]
    if name == "send" && web::IN_WORKER.with(|w| w.get()) {
        return Some(web::to_parent(a.first().unwrap_or(&V::Nil)));
    }
    let boxes = PARENT.with(|p| p.borrow().clone());
    Some(match (name, boxes) {
        (_, None) if matches!(name, "send" | "tryReceive") => panic("`parent` is for a background task, to talk to the program that started it"),
        ("send", Some((_, to_parent))) => post(&to_parent, a.first().unwrap_or(&V::Nil)),
        ("tryReceive", Some((to_task, _))) => take(&to_task),
        _ => return None,
    })
}

/// `task.done()`, `task.result()`, `task.send(x)` and `task.tryReceive()`;
/// None when `o` isn't a task.
pub fn task_method(o: &V, name: &str, args: &[V]) -> Option<R> {
    let slot = slot_of(o)?;
    let outcome = slot.outcome.clone();
    #[cfg(all(target_arch = "wasm32", feature = "webgpu"))]
    if let ("send", Some(w)) = (name, slot.worker.as_ref()) {
        return Some(web::to_task(w, &outcome, args.first().unwrap_or(&V::Nil)));
    }
    Some(match name {
        "send" => post(&slot.to_task, args.first().unwrap_or(&V::Nil)),
        "tryReceive" => take(&slot.to_parent),
        "done" => Ok(V::Bool(outcome.lock().unwrap().is_some())),
        "result" => {
            let mut slot = outcome.lock().unwrap();
            match slot.take() {
                None => panic("the task isn't finished yet: check `done()` before `result()`"),
                Some(Ok(p)) => {
                    // Keep it for the next `result()`: rebuild one copy now.
                    let v = from_plain(p);
                    *slot = Some(to_plain(&v));
                    Ok(v)
                }
                Some(Err(m)) => {
                    *slot = Some(Err(m.clone()));
                    panic(format!("the background task stopped: {}", m))
                }
            }
        }
        other => panic(format!("a Task has `done()`, `result()`, `send(x)` and `tryReceive()`, not `{}`", other)),
    })
}

/// Plain data as text, to cross to and from a Web Worker.
#[cfg_attr(not(all(target_arch = "wasm32", feature = "webgpu")), allow(dead_code))]
mod text {
    use super::Plain;

    pub fn encode(p: &Plain, out: &mut String) {
        use std::fmt::Write;
        match p {
            Plain::Nil => out.push('n'),
            Plain::Bool(b) => out.push(if *b { 't' } else { 'f' }),
            Plain::Int(n) => {
                let _ = write!(out, "i{};", n);
            }
            Plain::Float(x) => {
                let _ = write!(out, "d{:x};", x.to_bits());
            }
            Plain::Str(s) => {
                let _ = write!(out, "s{}:{}", s.len(), s);
            }
            Plain::List(xs) | Plain::Set(xs) => {
                let _ = write!(out, "{}{};", if matches!(p, Plain::List(_)) { 'l' } else { 'S' }, xs.len());
                xs.iter().for_each(|x| encode(x, out));
            }
            Plain::Rec(fields) => {
                let _ = write!(out, "r{};", fields.len());
                for (k, v) in fields {
                    let _ = write!(out, "{}:{}", k.len(), k);
                    encode(v, out);
                }
            }
        }
    }

    fn number(t: &mut &str) -> Option<String> {
        let end = t.find([';', ':'])?;
        let n = t[..end].to_string();
        *t = &t[end + 1..];
        Some(n)
    }

    fn string(t: &mut &str) -> Option<String> {
        let len: usize = number(t)?.parse().ok()?;
        let s = t.get(..len)?.to_string();
        *t = &t[len..];
        Some(s)
    }

    pub fn decode(t: &mut &str) -> Option<Plain> {
        let tag = t.chars().next()?;
        *t = &t[1..];
        Some(match tag {
            'n' => Plain::Nil,
            't' => Plain::Bool(true),
            'f' => Plain::Bool(false),
            'i' => Plain::Int(number(t)?.parse().ok()?),
            'd' => Plain::Float(f64::from_bits(u64::from_str_radix(&number(t)?, 16).ok()?)),
            's' => Plain::Str(string(t)?),
            'l' | 'S' => {
                let n: usize = number(t)?.parse().ok()?;
                let xs = (0..n).map(|_| decode(t)).collect::<Option<Vec<_>>>()?;
                if tag == 'l' {
                    Plain::List(xs)
                } else {
                    Plain::Set(xs)
                }
            }
            'r' => {
                let n: usize = number(t)?.parse().ok()?;
                let fields = (0..n).map(|_| Some((string(t)?, decode(t)?))).collect::<Option<Vec<_>>>()?;
                Plain::Rec(fields)
            }
            _ => return None,
        })
    }
}

/// Background tasks in a browser: each is a Web Worker (`task.js`) that
/// loads the same WebAssembly module. A function pointer is an index into
/// the module's table, so it names the same function in the worker's copy.
/// Like a task in the JavaScript build, a task hears its starter's
/// messages between turns, not while it runs.
#[cfg(all(target_arch = "wasm32", feature = "webgpu"))]
mod web {
    use super::*;
    use wasm_bindgen::prelude::*;
    use wasm_bindgen::JsCast;

    thread_local! {
        /// True in a worker running a task.
        pub static IN_WORKER: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
        /// Messages from the starter that arrived before or between runs.
        static INBOX: Mailbox = Mailbox::default();
    }

    fn encoded(p: &Plain) -> String {
        let mut s = String::new();
        text::encode(p, &mut s);
        s
    }

    fn plain_message(v: &V) -> Result<Plain, Ctl> {
        to_plain(v).map_err(|_| {
            Ctl::Panic(format!("a message to or from a background task is plain data (numbers, strings, lists, records), not a {}", type_name(v)))
        })
    }

    /// Start a worker for `run(args)`; its answers fill `slot`.
    pub fn start(slot: &Slot, init: fn() -> R, run: fn(Vec<V>) -> R, args: &[Plain]) -> Result<web_sys::Worker, Ctl> {
        let options = web_sys::WorkerOptions::new();
        options.set_type(web_sys::WorkerType::Module);
        let worker = web_sys::Worker::new_with_options("./task.js", &options)
            .map_err(|e| Ctl::Panic(format!("can't start a background task: {:?}", e)))?;
        let (outcome, inbox) = (slot.outcome.clone(), slot.to_parent.clone());
        let me = worker.clone();
        let on_message = Closure::<dyn FnMut(web_sys::MessageEvent)>::new(move |e: web_sys::MessageEvent| {
            let text = e.data().as_string().unwrap_or_default();
            let (kind, body) = text.split_at(text.find(':').map_or(0, |i| i + 1));
            let mut rest = body;
            match kind {
                "m:" => inbox.lock().unwrap().extend(text::decode(&mut rest)),
                "ok:" => {
                    *outcome.lock().unwrap() = Some(text::decode(&mut rest).ok_or_else(|| "its answer was garbled".to_string()));
                    me.terminate();
                }
                _ => {
                    *outcome.lock().unwrap() = Some(Err(body.to_string()));
                    me.terminate();
                }
            }
        });
        worker.set_onmessage(Some(on_message.as_ref().unchecked_ref()));
        on_message.forget();
        let outcome = slot.outcome.clone();
        let me = worker.clone();
        let on_error = Closure::<dyn FnMut(web_sys::ErrorEvent)>::new(move |e: web_sys::ErrorEvent| {
            let why = e.message();
            *outcome.lock().unwrap() = Some(Err(if why.is_empty() { "it crashed".to_string() } else { why }));
            me.terminate();
        });
        worker.set_onerror(Some(on_error.as_ref().unchecked_ref()));
        on_error.forget();
        // The arguments as a list.
        let mut job = format!("t:{}:{}:l{};", init as usize, run as usize, args.len());
        args.iter().for_each(|a| text::encode(a, &mut job));
        worker.post_message(&job.into()).map_err(|e| Ctl::Panic(format!("can't start a background task: {:?}", e)))?;
        Ok(worker)
    }

    /// `job.send(x)` to a task in a worker.
    pub fn to_task(worker: &web_sys::Worker, outcome: &Outcome, v: &V) -> R {
        let p = plain_message(v)?;
        if outcome.lock().unwrap().is_none() {
            let _ = worker.post_message(&format!("m:{}", encoded(&p)).into());
        }
        Ok(V::Nil)
    }

    /// `parent.send(x)` in a worker.
    pub fn to_parent(v: &V) -> R {
        let p = plain_message(v)?;
        let scope: web_sys::DedicatedWorkerGlobalScope = js_sys::global().unchecked_into();
        let _ = scope.post_message(&format!("m:{}", encoded(&p)).into());
        Ok(V::Nil)
    }

    /// In the worker: a message from the starter (`m:...`).
    #[wasm_bindgen]
    pub fn ely_task_message(message: String) {
        let mut rest = message.strip_prefix("m:").unwrap_or("");
        if let Some(p) = text::decode(&mut rest) {
            INBOX.with(|i| i.lock().unwrap().push_back(p));
        }
    }

    /// In the worker: run the task `t:<init>:<run>:<args>` and give back
    /// `ok:<value>` or `err:<why>`.
    #[wasm_bindgen]
    pub fn ely_task(job: String) -> String {
        let mut parts = job.splitn(4, ':');
        let (_, init, run, args) = (parts.next(), parts.next(), parts.next(), parts.next().unwrap_or(""));
        let (Some(Ok(init)), Some(Ok(run))) = (init.map(str::parse::<usize>), run.map(str::parse::<usize>)) else {
            return "err:the task was garbled".into();
        };
        let mut rest = args;
        let Some(Plain::List(args)) = text::decode(&mut rest) else { return "err:its arguments were garbled".into() };
        // The same module: these are the starter's functions.
        let init: fn() -> R = unsafe { std::mem::transmute(init) };
        let run: fn(Vec<V>) -> R = unsafe { std::mem::transmute(run) };
        IN_WORKER.with(|w| w.set(true));
        let inbox = INBOX.with(|i| i.clone());
        PARENT.with(|p| *p.borrow_mut() = Some((inbox, Mailbox::default())));
        SETTING_UP.with(|s| s.set(true));
        let set_up = finish(init());
        SETTING_UP.with(|s| s.set(false));
        let result = set_up.and_then(|_| finish(run(args.into_iter().map(from_plain).collect())));
        flush_console();
        match result {
            Ok(v) => match to_plain(&v) {
                Ok(p) => format!("ok:{}", encoded(&p)),
                Err(m) => format!("err:{}", m),
            },
            Err(Ctl::Panic(m)) | Err(Ctl::Expect(m)) => format!("err:{}", m),
            Err(Ctl::Thrown(v)) => format!("err:{}", message_of(&v)),
            Err(_) => "ok:n".into(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn no_globals() -> R {
        Ok(V::Nil)
    }
    fn sum(a: Vec<V>) -> R {
        let V::List(l) = &a[0] else { return panic("not a list") };
        let n: i64 = l.borrow().iter().map(|v| if let V::Int(n) = v { *n } else { 0 }).sum();
        Ok(rec(vec![("total", V::Int(n)), ("of", a[1].clone())]))
    }
    fn fails(_: Vec<V>) -> R {
        panic("no luck")
    }

    fn wait(t: &V) {
        for _ in 0..500 {
            if let Some(Ok(V::Bool(true))) = task_method(t, "done", &[]) {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        std::panic!("the task never finished");
    }

    #[test]
    fn plain_data_survives_the_text_format() {
        let v = rec(vec![
            ("name", s("a:b;c")),
            ("n", V::Int(-42)),
            ("x", V::Float(0.1)),
            ("ok", V::Bool(true)),
            ("xs", list(vec![V::Nil, s(""), V::Float(f64::NAN)])),
        ]);
        let mut t = String::new();
        text::encode(&to_plain(&v).unwrap(), &mut t);
        let mut rest = t.as_str();
        let back = from_plain(text::decode(&mut rest).unwrap());
        assert!(rest.is_empty());
        assert_eq!(show(&back), show(&v));
    }

    #[test]
    fn a_task_gives_back_plain_data() {
        let t = spawn_task(no_globals, sum, vec![list(vec![V::Int(2), V::Int(3)]), s("dice")]).ok().unwrap();
        wait(&t);
        let r = task_method(&t, "result", &[]).unwrap().ok().unwrap();
        assert_eq!(show(&r), show(&rec(vec![("total", V::Int(5)), ("of", s("dice"))])));
        // Again: the result stays.
        assert!(task_method(&t, "result", &[]).unwrap().is_ok());
    }

    #[test]
    fn a_failed_task_says_why() {
        let t = spawn_task(no_globals, fails, vec![]).ok().unwrap();
        wait(&t);
        match task_method(&t, "result", &[]).unwrap() {
            Err(Ctl::Panic(m)) => assert_eq!(m, "the background task stopped: no luck"),
            _ => std::panic!("expected the task's error"),
        }
    }

    /// Waits for numbers from its starter and sends each one back doubled;
    /// stops at 0.
    fn doubler(_: Vec<V>) -> R {
        loop {
            match parent("tryReceive", &[]).unwrap()? {
                V::Nil => std::thread::sleep(std::time::Duration::from_millis(1)),
                V::Int(0) => return Ok(s("stopped")),
                V::Int(n) => {
                    parent("send", &[rec(vec![("twice", V::Int(n * 2))])]).unwrap()?;
                }
                other => return panic(format!("not a number: {}", show(&other))),
            }
        }
    }

    #[test]
    fn messages_go_both_ways() {
        let t = spawn_task(no_globals, doubler, vec![]).ok().unwrap();
        // Nothing yet.
        assert!(matches!(task_method(&t, "tryReceive", &[]).unwrap(), Ok(V::Nil)));
        for n in [21, 5] {
            task_method(&t, "send", &[V::Int(n)]).unwrap().ok().unwrap();
        }
        let mut got = Vec::new();
        for _ in 0..1000 {
            match task_method(&t, "tryReceive", &[]).unwrap().ok().unwrap() {
                V::Nil => std::thread::sleep(std::time::Duration::from_millis(1)),
                v => got.push(show(&v)),
            }
            if got.len() == 2 {
                break;
            }
        }
        assert_eq!(got, vec![show(&rec(vec![("twice", V::Int(42))])), show(&rec(vec![("twice", V::Int(10))]))]);
        task_method(&t, "send", &[V::Int(0)]).unwrap().ok().unwrap();
        wait(&t);
        assert_eq!(show(&task_method(&t, "result", &[]).unwrap().ok().unwrap()), "stopped");
        // A function can't be a message; `parent` outside a task says what it's for.
        assert!(matches!(task_method(&t, "send", &[fun(|_| Ok(V::Nil))]).unwrap(), Err(Ctl::Panic(m)) if m.contains("plain data")));
        assert!(matches!(parent("send", &[V::Nil]).unwrap(), Err(Ctl::Panic(m)) if m.contains("background task")));
    }

    #[test]
    fn functions_dont_cross() {
        match spawn_task(no_globals, sum, vec![fun(|_| Ok(V::Nil))]) {
            Err(Ctl::Panic(m)) => assert!(m.contains("plain data"), "{}", m),
            _ => std::panic!("a function must not cross"),
        }
    }
}
