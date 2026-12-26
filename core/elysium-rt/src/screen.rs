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
//!
//! Time travel (development builds): each event that changes a
//! component's state is recorded with every instance before and after it,
//! and the events `$back`, `$forward` and `$goto` (value: the step) put
//! them back. Answers then carry `"history": {"at", "of", "label"}`.

use crate::modules::{json_parse, wire_stringify};
use crate::value::*;
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

type Maker = fn(V) -> R;

thread_local! {
    static MAKERS: RefCell<HashMap<&'static str, Maker>> = RefCell::new(HashMap::new());
    static SCREEN: RefCell<Option<Screen>> = RefCell::new(None);
    /// The window's shape as the host gives it (`$size`): its size in
    /// points, the safe area, the keyboard and the fold. Nothing without a
    /// window (a program on the command line).
    static SHAPE: RefCell<V> = const { RefCell::new(V::Nil) };
}

/// The host tells the window's shape (a record like the `$size` event's);
/// games on a window call this each frame.
pub fn set_shape(shape: V) {
    SHAPE.with(|s| *s.borrow_mut() = shape);
}

fn shape(k: &str) -> V {
    SHAPE.with(|s| key(&s.borrow(), k))
}

fn float(v: &V) -> f64 {
    match v {
        V::Int(n) => *n as f64,
        V::Float(f) => *f,
        _ => 0.0,
    }
}

/// `screen.safeArea()`: what the notch, the camera, the home bar and the
/// corners cover, in points from each edge.
fn safe_area() -> V {
    let s = shape("safe");
    let side = |k: &str| V::Float(float(&key(&s, k)));
    rec(vec![("top", side("top")), ("bottom", side("bottom")), ("left", side("left")), ("right", side("right"))])
}

/// `screen.fold()`: how a foldable is folded. `state` is "none" (it doesn't
/// fold), "flat", "half" or "closed"; `angle` the hinge's angle in degrees
/// (180 flat), nil where the device doesn't say; `panels` how many panels
/// show (2 on a foldable open, 3 on a three-fold); `hinges` where each fold
/// lies on the screen.
fn fold() -> V {
    let f = shape("fold");
    let state = match key(&f, "state") {
        V::Str(s) if ["flat", "half", "closed"].contains(&&*s) => V::Str(s),
        _ => V::Str("none".into()),
    };
    let angle = match key(&f, "angle") {
        a @ (V::Int(_) | V::Float(_)) => V::Float(float(&a)),
        _ => V::Nil,
    };
    let hinges: Vec<V> = match key(&f, "hinges") {
        V::List(xs) => xs
            .borrow()
            .iter()
            .map(|h| rec(vec![("x", V::Float(float(&key(h, "x")))), ("y", V::Float(float(&key(h, "y")))), ("w", V::Float(float(&key(h, "w")))), ("h", V::Float(float(&key(h, "h"))))]))
            .collect(),
        _ => vec![],
    };
    let panels = match key(&f, "panels") {
        V::Int(n) if n > 0 => n,
        _ => hinges.len() as i64 + 1,
    };
    rec(vec![("state", state), ("angle", angle), ("panels", V::Int(panels)), ("hinges", list(hinges))])
}

/// "phone" under 600 wide, "tablet" under 1024, else "desktop" ("none"
/// without a screen), the same on every target.
fn size_kind(w: f64) -> &'static str {
    if w <= 0.0 {
        "none"
    } else if w < 600.0 {
        "phone"
    } else if w < 1024.0 {
        "tablet"
    } else {
        "desktop"
    }
}

struct Screen {
    root: &'static str,
    /// Component instances by their place in the tree: (class, object).
    instances: HashMap<String, (String, V)>,
    /// What each view of the last render answers: its `on` record, and
    /// its type and place (for time travel's labels).
    handlers: Vec<V>,
    views: Vec<(String, String)>,
    /// Time travel: on in development builds.
    history: Option<History>,
}

type Instances = HashMap<String, (String, V)>;

struct Change {
    label: String,
    place: String,
    typing: bool,
    before: Instances,
    after: Instances,
}

#[derive(Default)]
struct History {
    changes: Vec<Change>,
    at: usize,
}

/// The most changes kept; the oldest go first.
const HISTORY_LIMIT: usize = 500;

/// A deep copy of a value, keeping shared parts shared. Functions,
/// exceptions and unique handles stay as they are.
fn copy(v: &V, seen: &mut HashMap<usize, V>) -> V {
    let id = match v {
        V::List(l) | V::Set(l) => Rc::as_ptr(l) as *const () as usize,
        V::Rec(r) => Rc::as_ptr(r) as *const () as usize,
        V::Obj(o) => Rc::as_ptr(o) as *const () as usize,
        _ => return v.clone(),
    };
    if let Some(done) = seen.get(&id) {
        return done.clone();
    }
    match v {
        V::List(l) | V::Set(l) => {
            let out = Rc::new(RefCell::new(Vec::new()));
            let made = if matches!(v, V::Set(_)) { V::Set(out.clone()) } else { V::List(out.clone()) };
            seen.insert(id, made.clone());
            let items: Vec<V> = l.borrow().iter().map(|x| copy(x, seen)).collect();
            *out.borrow_mut() = items;
            made
        }
        V::Rec(r) => {
            let out = Rc::new(RefCell::new(Vec::new()));
            seen.insert(id, V::Rec(out.clone()));
            let items: Vec<_> = r.borrow().iter().map(|(k, x)| (k.clone(), copy(x, seen))).collect();
            *out.borrow_mut() = items;
            V::Rec(out)
        }
        V::Obj(o) => {
            let made = Rc::new(Obj { ty: o.ty, fields: RefCell::new(Vec::new()) });
            seen.insert(id, V::Obj(made.clone()));
            let fields: Vec<_> = o.fields.borrow().iter().map(|(k, x)| (*k, copy(x, seen))).collect();
            *made.fields.borrow_mut() = fields;
            V::Obj(made)
        }
        _ => unreachable!(),
    }
}

/// Every instance, copied (sharing between them kept).
fn snapshot(instances: &Instances) -> Instances {
    let mut seen = HashMap::new();
    instances.iter().map(|(p, (c, o))| (p.clone(), (c.clone(), copy(o, &mut seen)))).collect()
}

/// Two snapshots hold the same state.
fn same(a: &Instances, b: &Instances) -> bool {
    a.len() == b.len() && a.iter().all(|(p, (c, o))| b.get(p).is_some_and(|(c2, o2)| c == c2 && show(o) == show(o2)))
}

/// Called by the generated code for each component.
pub fn register_component(name: &'static str, make: Maker) {
    MAKERS.with(|m| m.borrow_mut().insert(name, make));
}

/// `screen.flat(items)`: a view's children, with the lists that `if` and
/// `for` give spliced in and nothing (`nil`) left out.
pub fn module(name: &str, a: &[V]) -> Option<R> {
    Some(match name {
        "width" => Ok(V::Float(float(&shape("w")))),
        "height" => Ok(V::Float(float(&shape("h")))),
        "size" => Ok(V::Str(size_kind(float(&shape("w"))).into())),
        "orientation" => {
            let (w, h) = (float(&shape("w")), float(&shape("h")));
            Ok(V::Str(if w <= 0.0 { "none" } else if w > h { "landscape" } else { "portrait" }.into()))
        }
        "safeArea" => Ok(safe_area()),
        "keyboardHeight" => Ok(V::Float(float(&shape("keyboard")))),
        // An app, not a page in a browser tab: a WebGPU page's host says which.
        "installed" => Ok(V::Bool(match shape("installed") {
            V::Bool(b) => b,
            _ => !cfg!(target_arch = "wasm32"),
        })),
        "fold" => Ok(fold()),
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

/// A new instance of the component `cls` (registered by the program).
pub(crate) fn make(cls: &str, props: V) -> R {
    match MAKERS.with(|m| m.borrow().get(cls).copied()) {
        Some(make) => make(props),
        None => panic(format!("there is no component `{}`", cls)),
    }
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
                self.views.push((text(&key(&v, "name")), place.to_string()));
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
        self.views.clear();
        let mut next = HashMap::new();
        let tree = self.instance(self.root, rec(vec![]), "", &mut next)?;
        let mut out = String::new();
        let place = format!(".{}", self.root);
        self.view(tree, &place, &mut next, &mut out)?;
        self.instances = next;
        if let Some(h) = &self.history {
            let label = h.at.checked_sub(1).map(|i| h.changes[i].label.as_str()).unwrap_or("");
            out = format!("{}\u{0}{{\"at\":{},\"of\":{},\"label\":{}}}", out, h.at, h.changes.len(), json_quote(label));
        }
        Ok(out)
    }

    /// `$back`, `$forward`, `$goto`: step through the recorded changes.
    fn travel(&mut self, event: &str, value: &V) -> Result<(), Ctl> {
        let Some(mut h) = self.history.take() else { return panic("time travel is on in development builds (`elysium run`)") };
        let target = match event {
            "$back" => h.at.saturating_sub(1),
            "$forward" => (h.at + 1).min(h.changes.len()),
            "$goto" => match value {
                V::Int(n) => (*n).clamp(0, h.changes.len() as i64) as usize,
                V::Float(n) => (n.max(0.0) as usize).min(h.changes.len()),
                _ => h.at,
            },
            other => {
                self.history = Some(h);
                return panic(format!("no time travel step `{}`", other));
            }
        };
        // A snapshot is copied again as it's put back, so it stays as it was.
        if target < h.at {
            self.instances = snapshot(&h.changes[target].before);
        } else if target > h.at {
            self.instances = snapshot(&h.changes[target - 1].after);
        }
        h.at = target;
        self.history = Some(h);
        Ok(())
    }

    /// After an event's handlers: record what they changed, if anything.
    fn record(&mut self, (ty, place): (String, String), event: &str, before: Instances) {
        let after = snapshot(&self.instances);
        let Some(h) = self.history.as_mut() else { return };
        if same(&before, &after) {
            return;
        }
        // The component that shows the view: the last `.Name` in its place.
        let owner = place.rsplit_once('.').map(|(_, c)| c.split('/').next().unwrap_or("")).unwrap_or("");
        let label = format!("{}: {} {}", owner, ty, event);
        let typing = event == "onChange" && ty == "TextField";
        h.changes.truncate(h.at);
        // Typing into one field is one change, not one per letter.
        if let Some(last) = h.changes.last_mut() {
            if typing && last.typing && last.place == place {
                last.after = after;
                return;
            }
        }
        h.changes.push(Change { label, place, typing, before, after });
        if h.changes.len() > HISTORY_LIMIT {
            h.changes.remove(0);
        }
        h.at = h.changes.len();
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
    // `section`: nav.go("/pricing#plans") or nav.scrollTo asked for this one,
    // for the host to scroll to once it has drawn the tree; it waits for a
    // tree that has the anchor (`jump`: at once, not smoothly).
    let tree_text = match &result {
        Ok(Ok(tree)) => tree.as_str(),
        _ => "",
    };
    let mut section = crate::nav::take_section(|name| tree_text.contains(&format!("\"anchor\":{}", json_quote(name))))
        .map(|(s, smooth)| format!(",\"section\":{}{}", json_quote(&s), if smooth { "" } else { ",\"jump\":true" }))
        .unwrap_or_default();
    // `effects`: a file to offer (share.file) or something to copy, for the
    // host to do (crate::share).
    let effects = crate::share::take_effects();
    if !effects.is_empty() {
        section.push_str(&format!(",\"effects\":[{}]", effects.join(",")));
    }
    match result {
        Ok(Ok(tree)) => match tree.split_once('\u{0}') {
            // `back`: whether there's a screen to go back to (`nav`), so the
            // phone's back gesture leaves the app only from the first one.
            Some((tree, history)) => format!("{{\"tree\":{},\"out\":{},\"history\":{},\"back\":{}{}}}", tree, printed, history, crate::nav::can_go_back(), section),
            None => format!("{{\"tree\":{},\"out\":{},\"back\":{}{}}}", tree, printed, crate::nav::can_go_back(), section),
        },
        Ok(Err(c)) => format!("{{\"error\":{},\"out\":{}}}", json_quote(&message(c)), printed),
        Err(_) => format!("{{\"error\":\"the app crashed (a runtime bug)\",\"out\":{}}}", printed),
    }
}

/// The app's theme (its colours by role, font and corners), for the host.
pub fn set_theme(light: V, dark: V) {
    crate::theme::set(light, dark);
}

/// The program's top level runs, then the root component shows. The
/// answer carries the theme: `"theme": {"light": {...}, "dark": {...}}`.
pub fn start(init: fn() -> R, root: &'static str, time_travel: bool) -> String {
    let first = start_tree(init, root, time_travel);
    let (light, dark) = crate::theme::get();
    if matches!((&light, &dark), (V::Nil, V::Nil)) || !first.starts_with('{') {
        return first;
    }
    format!("{{\"theme\":{{\"light\":{},\"dark\":{}}},{}", wire_stringify(&light), wire_stringify(&dark), &first[1..])
}

fn start_tree(init: fn() -> R, root: &'static str, time_travel: bool) -> String {
    crate::share::set_host();
    answer(|| {
        finish(init())?;
        let history = if time_travel { Some(History::default()) } else { None };
        let mut screen = Screen { root, instances: HashMap::new(), handlers: Vec::new(), views: Vec::new(), history };
        let tree = screen.render()?;
        SCREEN.with(|s| *s.borrow_mut() = Some(screen));
        Ok(tree)
    })
}

/// View `id` had `event` (`onClick`, `onChange`) with `value` (JSON): run
/// its handler (a bound value first), then render again.
pub fn event(id: usize, event: &str, value: &str) -> String {
    answer(|| {
        let value = json_parse(value);
        // The window's shape changed (it resized, the phone turned or
        // folded, the keyboard came up): `{"w": 390, "h": 844, "safe":
        // {"top": 59, ...}, "keyboard": 0, "fold": {"state": "half", ...}}`.
        if event == "$size" {
            set_shape(value);
            let screen = SCREEN.with(|s| s.borrow_mut().take());
            let Some(mut screen) = screen else { return panic("the screen hasn't started") };
            let tree = screen.render();
            SCREEN.with(|s| *s.borrow_mut() = Some(screen));
            return tree;
        }
        // The phone's back gesture: back through `nav`'s screens.
        if event == "$navBack" {
            crate::nav::call("back", &[])?;
            let screen = SCREEN.with(|s| s.borrow_mut().take());
            let Some(mut screen) = screen else { return panic("the screen hasn't started") };
            let tree = screen.render();
            SCREEN.with(|s| *s.borrow_mut() = Some(screen));
            return tree;
        }
        if event.starts_with('$') {
            let screen = SCREEN.with(|s| s.borrow_mut().take());
            let Some(mut screen) = screen else { return panic("the screen hasn't started") };
            let moved = screen.travel(event, &value);
            let tree = moved.and_then(|_| screen.render());
            SCREEN.with(|s| *s.borrow_mut() = Some(screen));
            return tree;
        }
        let on = SCREEN.with(|s| s.borrow().as_ref().and_then(|s| s.handlers.get(id).cloned()));
        let Some(on) = on else { return panic("the screen hasn't started, or there is no such view") };
        // Time travel: the state before, and which view this was.
        let before = SCREEN.with(|s| {
            s.borrow().as_ref().filter(|s| s.history.is_some()).map(|s| (snapshot(&s.instances), s.views.get(id).cloned().unwrap_or_default()))
        });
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
        if let Some((before, view)) = before {
            screen.record(view, event, before);
        }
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
            Some("start") => start(init, root, true),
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
