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
    let slot = Slot { outcome: Arc::new(Mutex::new(None)), to_task: Mailbox::default(), to_parent: Mailbox::default() };
    if SETTING_UP.with(|s| s.get()) {
        return Ok(task_value(slot));
    }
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
