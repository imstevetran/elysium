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

thread_local! {
    static TASKS: RefCell<Vec<Outcome>> = RefCell::new(Vec::new());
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
    let outcome: Outcome = Arc::new(Mutex::new(None));
    if SETTING_UP.with(|s| s.get()) {
        return Ok(task_value(outcome));
    }
    let out = outcome.clone();
    let started = std::thread::Builder::new().stack_size(64 * 1024 * 1024).spawn(move || {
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
    Ok(task_value(outcome))
}

fn task_value(outcome: Outcome) -> V {
    let id = TASKS.with(|t| {
        let mut t = t.borrow_mut();
        t.push(outcome);
        t.len() - 1
    });
    let task = obj("Task", &["id"]);
    if let V::Obj(o) = &task {
        o.fields.borrow_mut()[0].1 = V::Int(id as i64);
    }
    task
}

fn outcome_of(task: &V) -> Option<Outcome> {
    let V::Obj(o) = task else { return None };
    if o.ty != "Task" {
        return None;
    }
    let Some(V::Int(id)) = o.fields.borrow().first().map(|f| f.1.clone()) else { return None };
    TASKS.with(|t| t.borrow().get(id as usize).cloned())
}

/// `task.done()` and `task.result()`; None when `o` isn't a task.
pub fn task_method(o: &V, name: &str) -> Option<R> {
    let outcome = outcome_of(o)?;
    Some(match name {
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
        other => panic(format!("a Task has `done()` and `result()`, not `{}`", other)),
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
            if let Some(Ok(V::Bool(true))) = task_method(t, "done") {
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
        let r = task_method(&t, "result").unwrap().ok().unwrap();
        assert_eq!(show(&r), show(&rec(vec![("total", V::Int(5)), ("of", s("dice"))])));
        // Again: the result stays.
        assert!(task_method(&t, "result").unwrap().is_ok());
    }

    #[test]
    fn a_failed_task_says_why() {
        let t = spawn_task(no_globals, fails, vec![]).ok().unwrap();
        wait(&t);
        match task_method(&t, "result").unwrap() {
            Err(Ctl::Panic(m)) => assert_eq!(m, "the background task stopped: no luck"),
            _ => std::panic!("expected the task's error"),
        }
    }

    #[test]
    fn functions_dont_cross() {
        match spawn_task(no_globals, sum, vec![fun(|_| Ok(V::Nil))]) {
            Err(Ctl::Panic(m)) => assert!(m.contains("plain data"), "{}", m),
            _ => std::panic!("a function must not cross"),
        }
    }
}
