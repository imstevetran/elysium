//! Native screens (decision 33): an app's components run here, in the
//! native build, and a host written once per platform draws what they
//! show with that platform's own widgets (SwiftUI, Jetpack Compose).
//!
//! A component is a class (its props and state are fields) whose `render`
//! gives the view tree as plain values: `{"t": "el", "name", "a", "values",
//! "children", "on"}` for a built-in view and `{"t": "comp", "cls",
//! "props"}` for a component. Instances are kept by their place in the
//! tree across renders, so their state stays.
//!
//! The host sees JSON. Each view is `{"id", "key", "type", "args",
//! "values", "children", "events"}` (`key` is its place, the same across
//! renders while the tree keeps its shape): `values` are the positional values as text,
//! `args` the named ones (`label` and `title` as text), `events` the names
//! of the events it answers. The host calls `event(id, name, value)` and
//! gets the new tree. Every answer is `{"tree": view, "out": printed}` or
//! `{"error": message, "out": printed}`.

use crate::modules::{json_parse, wire_stringify};
use crate::value::*;
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

type Maker = fn(V) -> R;

thread_local! {
    static MAKERS: RefCell<HashMap<&'static str, Maker>> = RefCell::new(HashMap::new());
    static SCREEN: RefCell<Option<Screen>> = RefCell::new(None);
}

struct Screen {
    root: &'static str,
    /// Component instances by their place in the tree: (class, object).
    instances: HashMap<String, (String, V)>,
    /// What each view of the last render answers: its `on` record.
    handlers: Vec<V>,
}

/// Called by the generated code for each component.
pub fn register_component(name: &'static str, make: Maker) {
    MAKERS.with(|m| m.borrow_mut().insert(name, make));
}

/// `screen.flat(items)`: a view's children, with the lists that `if` and
/// `for` give spliced in and nothing (`nil`) left out.
pub fn module(name: &str, a: &[V]) -> Option<R> {
    Some(match name {
        "flat" => {
            let mut out = Vec::new();
            for x in iter(arg(a, 0)).ok()? {
                match x {
                    V::List(l) => out.extend(l.borrow().iter().cloned()),
                    V::Nil => {}
                    other => out.push(other),
                }
            }
            Ok(list(out))
        }
        // `screen.each(items, f)`: what `for` in a view gives, spliced.
        "each" => (|| {
            let f = arg(a, 1);
            let mut out = Vec::new();
            for x in iter(arg(a, 0))? {
                match call(&f, vec![x])? {
                    V::List(l) => out.extend(l.borrow().iter().cloned()),
                    other => out.push(other),
                }
            }
            Ok(list(out))
        })(),
        _ => return None,
    })
}

fn key(v: &V, k: &str) -> V {
    match v {
        V::Rec(r) => r.borrow().iter().find(|(n, _)| n.as_ref() == k).map(|(_, x)| x.clone()).unwrap_or(V::Nil),
        _ => V::Nil,
    }
}

fn text(v: &V) -> String {
    match v {
        V::Str(t) => t.to_string(),
        other => show(other),
    }
}

impl Screen {
    /// The rendered tree of the component `cls` at `place`.
    fn instance(&mut self, cls: &str, props: V, place: &str, next: &mut HashMap<String, (String, V)>) -> R {
        let obj = match self.instances.get(place) {
            Some((c, o)) if c == cls => {
                call_method(o.clone(), "__set_props", vec![props])?;
                o.clone()
            }
            _ => {
                let make = MAKERS.with(|m| m.borrow().get(cls).copied());
                match make {
                    Some(make) => make(props)?,
                    None => return panic(format!("there is no component `{}`", cls)),
                }
            }
        };
        next.insert(place.to_string(), (cls.to_string(), obj.clone()));
        call_method(obj, "render", vec![])
    }

    fn view(&mut self, v: V, place: &str, next: &mut HashMap<String, (String, V)>, out: &mut String) -> Result<(), Ctl> {
        match text(&key(&v, "t")).as_str() {
            "comp" => {
                let cls = text(&key(&v, "cls"));
                let tree = self.instance(&cls, key(&v, "props"), place, next)?;
                self.view(tree, &format!("{}.{}", place, cls), next, out)
            }
            "el" => {
                let id = self.handlers.len();
                let on = key(&v, "on");
                self.handlers.push(on.clone());
                out.push_str(&format!(
                    "{{\"id\":{},\"key\":{},\"type\":{},\"args\":{{",
                    id,
                    json_quote(place),
                    json_quote(&text(&key(&v, "name")))
                ));
                if let V::Rec(r) = key(&v, "a") {
                    for (i, (n, x)) in r.borrow().iter().enumerate() {
                        let value = if matches!(n.as_ref(), "label" | "title") { json_quote(&text(x)) } else { wire_stringify(x) };
                        out.push_str(&format!("{}{}:{}", if i > 0 { "," } else { "" }, json_quote(n), value));
                    }
                }
                out.push_str("},\"values\":[");
                for (i, x) in iter(key(&v, "values"))?.iter().enumerate() {
                    out.push_str(&format!("{}{}", if i > 0 { "," } else { "" }, json_quote(&text(x))));
                }
                out.push_str("],\"events\":[");
                if let V::Rec(r) = &on {
                    let names: Vec<String> =
                        r.borrow().iter().filter(|(n, _)| n.as_ref() != "$bind").map(|(n, _)| json_quote(n)).collect();
                    let bound = r.borrow().iter().any(|(n, _)| n.as_ref() == "$bind");
                    let mut names = names;
                    if bound && !names.iter().any(|n| n == "\"onChange\"") {
                        names.push("\"onChange\"".into());
                    }
                    out.push_str(&names.join(","));
                }
                out.push_str("],\"children\":[");
                // A child's place: its `key` if it has one (the first of
                // equal keys; the rest by position), else its position.
                let mut seen = std::collections::HashSet::new();
                for (i, c) in iter(key(&v, "children"))?.into_iter().enumerate() {
                    if i > 0 {
                        out.push(',');
                    }
                    let k = key(&c, "key");
                    let at = match k {
                        V::Nil => format!("{}/{}", place, i),
                        k => {
                            let name = format!("{}/#{}", place, show(&k));
                            if seen.insert(name.clone()) { name } else { format!("{}/{}", place, i) }
                        }
                    };
                    self.view(c, &at, next, out)?;
                }
                out.push_str("]}");
                Ok(())
            }
            other => panic(format!("a view must be a view or a component, not `{}`", other)),
        }
    }

    fn render(&mut self) -> Result<String, Ctl> {
        self.handlers.clear();
        let mut next = HashMap::new();
        let tree = self.instance(self.root, rec(vec![]), "", &mut next)?;
        let mut out = String::new();
        let place = format!(".{}", self.root);
        self.view(tree, &place, &mut next, &mut out)?;
        self.instances = next;
        Ok(out)
    }
}

fn message(c: Ctl) -> String {
    match c {
        Ctl::Panic(m) | Ctl::Expect(m) => m,
        Ctl::Thrown(v) => format!("uncaught {}", message_of(&v)),
        _ => "a handler ended in an unexpected way".into(),
    }
}

/// Run `f` with what it prints captured, as the host's answer.
fn answer(f: impl FnOnce() -> Result<String, Ctl>) -> String {
    let out = Rc::new(RefCell::new(String::new()));
    let sink = out.clone();
    set_writer(move |t| sink.borrow_mut().push_str(t));
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(f));
    clear_writer();
    let printed = json_quote(&out.borrow());
    match result {
        Ok(Ok(tree)) => format!("{{\"tree\":{},\"out\":{}}}", tree, printed),
        Ok(Err(c)) => format!("{{\"error\":{},\"out\":{}}}", json_quote(&message(c)), printed),
        Err(_) => format!("{{\"error\":\"the app crashed (a runtime bug)\",\"out\":{}}}", printed),
    }
}

/// The program's top level runs, then the root component shows.
pub fn start(init: fn() -> R, root: &'static str) -> String {
    answer(|| {
        finish(init())?;
        let mut screen = Screen { root, instances: HashMap::new(), handlers: Vec::new() };
        let tree = screen.render()?;
        SCREEN.with(|s| *s.borrow_mut() = Some(screen));
        Ok(tree)
    })
}

/// View `id` had `event` (`onClick`, `onChange`) with `value` (JSON): run
/// its handler (a bound value first), then render again.
pub fn event(id: usize, event: &str, value: &str) -> String {
    answer(|| {
        let on = SCREEN.with(|s| s.borrow().as_ref().and_then(|s| s.handlers.get(id).cloned()));
        let Some(on) = on else { return panic("the screen hasn't started, or there is no such view") };
        let value = json_parse(value);
        if event == "onChange" {
            if let f @ V::Fun(_) = key(&on, "$bind") {
                finish(call(&f, vec![value.clone()]))?;
            }
        }
        if let f @ V::Fun(_) = key(&on, event) {
            finish(call(&f, vec![value]))?;
        }
        let screen = SCREEN.with(|s| s.borrow_mut().take());
        let Some(mut screen) = screen else { return panic("the screen hasn't started") };
        let tree = screen.render();
        SCREEN.with(|s| *s.borrow_mut() = Some(screen));
        tree
    })
}

/// A text the host owns, from the C functions below.
pub fn to_c(text: String) -> *mut std::os::raw::c_char {
    std::ffi::CString::new(text.replace('\0', "")).expect("no NUL left").into_raw()
}

/// # Safety
/// `p` is a C string from this library (or null).
pub unsafe fn from_c(p: *const std::os::raw::c_char) -> String {
    if p.is_null() {
        return String::new();
    }
    std::ffi::CStr::from_ptr(p).to_string_lossy().into_owned()
}

/// # Safety
/// `p` came from `to_c` and isn't used after.
pub unsafe fn free_c(p: *mut std::os::raw::c_char) {
    if !p.is_null() {
        drop(std::ffi::CString::from_raw(p));
    }
}

/// Without a host: commands on standard input, one per line, each answered
/// with one line of JSON. `start`; `event <id> <name> <json value>`.
pub fn drive(init: fn() -> R, root: &'static str) {
    use std::io::BufRead;
    let stdin = std::io::stdin();
    for line in stdin.lock().lines() {
        let Ok(line) = line else { break };
        let mut parts = line.splitn(4, ' ');
        let reply = match parts.next() {
            Some("start") => start(init, root),
            Some("event") => {
                let id = parts.next().and_then(|n| n.parse().ok()).unwrap_or(usize::MAX);
                let name = parts.next().unwrap_or("onClick").to_string();
                let value = parts.next().unwrap_or("null").to_string();
                event(id, &name, &value)
            }
            Some("") | None => continue,
            Some(other) => format!("{{\"error\":{}}}", json_quote(&format!("no command `{}`", other))),
        };
        println!("{}", reply);
    }
}
