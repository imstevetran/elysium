//! Turns: functions that take turns on one thread, as `async` code does in
//! JavaScript and Dart. A server handler runs as a turn (`Turn::start`).
//! When an `async func` waits (`wait`, `http.*` inside one), its turn steps
//! aside and the program goes on with other work; the turn carries on where
//! it stopped once what it waited for is ready.
//!
//! Each turn has its own stack (a coroutine), and every turn runs on the
//! program's own thread, so they all see the same top-level values (which
//! live in `thread_local`s) and nothing needs a lock: a turn only ever stops
//! at a wait, never in the middle of a change.
//!
//! Outside a turn (in `main`, or in a plain `func` handler, which the
//! compiler gives the plain waits) the same calls just block, as before.

use crate::value::*;
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::Instant;

#[cfg(not(target_arch = "wasm32"))]
use corosensei::{stack::DefaultStack, Coroutine, CoroutineResult, Yielder};

/// Says when a turn that stepped aside can go on.
pub type Ready = Box<dyn FnMut() -> bool>;

/// A turn's stack: big enough for the deep calls a native program makes
/// (as a thread's main stack), only touched as it's used.
#[cfg(not(target_arch = "wasm32"))]
const STACK: usize = 8 * 1024 * 1024;

#[cfg(not(target_arch = "wasm32"))]
thread_local! {
    /// The running turn's way back to whoever resumed it.
    static CURRENT: Cell<*const Yielder<(), Ready>> = const { Cell::new(std::ptr::null()) };
    /// Stacks of turns that finished, kept for the next ones.
    static STACKS: RefCell<Vec<DefaultStack>> = const { RefCell::new(Vec::new()) };
}

/// A function running as a turn, until it finishes.
#[cfg(not(target_arch = "wasm32"))]
pub struct Turn {
    co: Option<Coroutine<(), Ready, R, DefaultStack>>,
    ready: Option<Ready>,
}

#[cfg(not(target_arch = "wasm32"))]
impl Turn {
    /// Run `f` as a turn up to its first wait; `poll` carries it on.
    pub fn start(f: impl FnOnce() -> R + 'static) -> (Turn, Option<R>) {
        let stack = STACKS.with(|s| s.borrow_mut().pop()).map(Ok).unwrap_or_else(|| DefaultStack::new(STACK));
        let stack = match stack {
            Ok(s) => s,
            // No room for another stack: run it here, start to finish.
            Err(_) => return (Turn { co: None, ready: None }, Some(f())),
        };
        let co = Coroutine::with_stack(stack, move |y: &Yielder<(), Ready>, ()| {
            CURRENT.with(|c| c.set(y as *const _));
            f()
        });
        let mut turn = Turn { co: Some(co), ready: None };
        let done = turn.step();
        (turn, done)
    }

    /// Carry the turn on if what it waits for is ready: its result once it
    /// has finished, None while it's still waiting.
    pub fn poll(&mut self) -> Option<R> {
        if let Some(ready) = self.ready.as_mut() {
            if !ready() {
                return None;
            }
        }
        self.step()
    }

    fn step(&mut self) -> Option<R> {
        let co = self.co.as_mut()?;
        let outer = CURRENT.with(|c| c.get());
        let out = co.resume(());
        CURRENT.with(|c| c.set(outer));
        match out {
            CoroutineResult::Yield(ready) => {
                self.ready = Some(ready);
                None
            }
            CoroutineResult::Return(r) => {
                if let Some(co) = self.co.take() {
                    STACKS.with(|s| {
                        let mut s = s.borrow_mut();
                        if s.len() < 16 {
                            s.push(co.into_stack());
                        }
                    });
                }
                Some(r)
            }
        }
    }
}

/// In a browser (WebAssembly) there are no turns: a function runs to its end.
#[cfg(target_arch = "wasm32")]
pub struct Turn;

#[cfg(target_arch = "wasm32")]
impl Turn {
    /// Run `f` to its end.
    pub fn start(f: impl FnOnce() -> R + 'static) -> (Turn, Option<R>) {
        (Turn, Some(f()))
    }

    /// Never waiting: `start` already finished it.
    pub fn poll(&mut self) -> Option<R> {
        None
    }
}

/// Step aside until `ready` says the turn can go on. Outside a turn, wait
/// here for it. Inside one, the turn is resumed from the same thread.
pub fn step_aside(mut ready: Ready) {
    #[cfg(not(target_arch = "wasm32"))]
    {
        let y = CURRENT.with(|c| c.get());
        if !y.is_null() {
            // SAFETY: CURRENT is set by the coroutine running on this thread
            // and points at its Yielder, which lives as long as that
            // coroutine's body; `step` puts the previous value back when the
            // coroutine stops, so a set pointer is always the running one's.
            let y = unsafe { &*y };
            CURRENT.with(|c| c.set(std::ptr::null()));
            y.suspend(ready);
            CURRENT.with(|c| c.set(y as *const _));
            return;
        }
    }
    while !ready() {
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
}

/// Whether this code runs in a turn (so a wait lets other turns go on).
pub fn in_turn() -> bool {
    #[cfg(not(target_arch = "wasm32"))]
    {
        !CURRENT.with(|c| c.get()).is_null()
    }
    #[cfg(target_arch = "wasm32")]
    {
        false
    }
}

/// `wait` in an `async func`: other turns go on in the meantime.
pub fn sleep_async_ms(ms: V) -> R {
    let ms = match ms {
        V::Int(n) => n.max(0) as f64,
        V::Float(f) => f.max(0.0),
        _ => 0.0,
    };
    if !in_turn() {
        return sleep_ms(V::Float(ms));
    }
    let until = Instant::now() + std::time::Duration::from_secs_f64(ms / 1000.0);
    step_aside(Box::new(move || Instant::now() >= until));
    Ok(V::Nil)
}

/// Run `work` on a helper thread while this turn steps aside (other turns go
/// on), and give what it returns. Outside a turn it runs here.
pub fn off_thread<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static) -> T {
    if !in_turn() {
        return work();
    }
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let _ = tx.send(work());
    });
    let got: Rc<RefCell<Option<T>>> = Rc::new(RefCell::new(None));
    let slot = got.clone();
    step_aside(Box::new(move || {
        if slot.borrow().is_some() {
            return true;
        }
        match rx.try_recv() {
            Ok(v) => {
                *slot.borrow_mut() = Some(v);
                true
            }
            Err(std::sync::mpsc::TryRecvError::Empty) => false,
            Err(std::sync::mpsc::TryRecvError::Disconnected) => true,
        }
    }));
    let v = got.borrow_mut().take();
    v.expect("the helper thread stopped without an answer")
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use super::*;

    #[test]
    fn turns_take_turns_and_share_the_thread() {
        thread_local!(static LOG: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) });
        let log = |s: &str| LOG.with(|l| l.borrow_mut().push(s.to_string()));
        let (mut slow, done) = Turn::start(move || {
            log("slow starts");
            sleep_async_ms(V::Int(40))?;
            log("slow ends");
            Ok(V::Int(1))
        });
        assert!(done.is_none());
        let (_, done) = Turn::start(move || {
            log("quick");
            Ok(V::Int(2))
        });
        assert!(matches!(done, Some(Ok(V::Int(2)))));
        let started = Instant::now();
        let out = loop {
            if let Some(r) = slow.poll() {
                break r;
            }
            std::thread::sleep(std::time::Duration::from_millis(1));
        };
        assert!(matches!(out, Ok(V::Int(1))));
        assert!(started.elapsed().as_millis() >= 30);
        assert_eq!(LOG.with(|l| l.borrow().clone()), ["slow starts", "quick", "slow ends"]);
        // Outside a turn, the same wait just waits.
        assert!(!in_turn());
        assert_eq!(off_thread(|| 5), 5);
    }

    #[test]
    fn a_helper_thread_does_the_slow_part() {
        let (mut t, done) = Turn::start(|| {
            let n = off_thread(|| {
                std::thread::sleep(std::time::Duration::from_millis(20));
                7
            });
            Ok(V::Int(n))
        });
        assert!(done.is_none());
        let out = loop {
            if let Some(r) = t.poll() {
                break r;
            }
            std::thread::sleep(std::time::Duration::from_millis(1));
        };
        assert!(matches!(out, Ok(V::Int(7))));
    }
}
