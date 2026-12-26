//! `nav`: which screen an app shows, as a path ("/", "/house/3"), with a
//! history to go back through. A web page keeps it in its address (the
//! JavaScript runtime); here (a desktop, a phone's native UI, a test) it's
//! a list in memory.

use crate::value::*;
use std::cell::RefCell;
use std::rc::Rc;

thread_local! {
    static STACK: RefCell<Vec<String>> = RefCell::new(vec!["/".to_string()]);
    // The section to scroll to (its anchor, and whether smoothly): kept until
    // a view with that anchor is drawn, or the screen changes.
    static SECTION: RefCell<Option<(String, bool)>> = const { RefCell::new(None) };
    // The section the address would hold (nav.section()).
    static SHOWN: RefCell<Option<String>> = const { RefCell::new(None) };
}

/// "/pricing#plans": a screen and a section of it (a view with
/// anchor="plans"); "#plans": a section of this screen.
fn split(p: &str) -> (Option<String>, Option<String>) {
    let t = p.trim();
    match t.find('#') {
        None => (Some(t.to_string()), None),
        Some(i) => {
            let section = &t[i + 1..];
            ((i > 0).then(|| t[..i].to_string()), (!section.is_empty()).then(|| section.to_string()))
        }
    }
}

/// The section to scroll to, and whether smoothly, once the drawn tree holds
/// its anchor (`drawn` says whether it does): for the UI, after it has drawn.
pub fn take_section(drawn: impl Fn(&str) -> bool) -> Option<(String, bool)> {
    SECTION.with(|s| {
        let mut s = s.borrow_mut();
        if s.as_ref().is_some_and(|(name, _)| drawn(name)) { s.take() } else { None }
    })
}

fn seek(name: Option<String>, smooth: bool) {
    SECTION.with(|s| *s.borrow_mut() = name.map(|n| (n, smooth)));
}

/// "house/3" or "/house/3/" → "/house/3"; a full address stays as it is.
fn tidy(p: &str) -> String {
    let p = p.trim();
    if p.is_empty() {
        return "/".into();
    }
    let p = if p.starts_with('/') { p.to_string() } else { format!("/{}", p) };
    if p.len() > 1 { p.trim_end_matches('/').to_string() } else { p }
}

fn text(v: Option<&V>) -> String {
    match v {
        Some(V::Str(t)) => t.to_string(),
        Some(other) => show(other),
        None => String::new(),
    }
}

/// A web address ("https://...", "mailto:..."), not a screen of the app.
fn external(t: &str) -> bool {
    let mut cs = t.chars();
    cs.next().is_some_and(|c| c.is_ascii_alphabetic())
        && t.find(':').is_some_and(|i| t[..i].chars().all(|c| c.is_ascii_alphanumeric() || "+.-".contains(c)))
}

/// Opens a web address in the computer's browser. (A phone's native UI opens
/// its links itself.)
fn open_url(url: &str) {
    #[cfg(target_os = "macos")]
    let _ = std::process::Command::new("open").arg(url).spawn();
    #[cfg(all(target_os = "linux", not(target_os = "android")))]
    let _ = std::process::Command::new("xdg-open").arg(url).spawn();
    #[cfg(target_os = "windows")]
    let _ = std::process::Command::new("cmd").args(["/c", "start", "", url]).spawn();
    #[cfg(not(any(target_os = "macos", target_os = "linux", target_os = "windows")))]
    let _ = url;
}

/// Whether there's a screen to go back to.
pub fn can_go_back() -> bool {
    STACK.with(|s| s.borrow().len() > 1)
}

/// The path shown now.
pub fn path() -> String {
    STACK.with(|s| s.borrow().last().cloned().unwrap_or_else(|| "/".into()))
}

fn path_now() -> String {
    path()
}

pub fn call(name: &str, a: &[V]) -> R {
    Ok(match name {
        "path" => s(&path()),
        "go" => {
            let to = text(a.first());
            if external(&to) {
                open_url(&to);
                return Ok(V::Nil);
            }
            let (path, section) = split(&to);
            let p = path.map(|p| tidy(&p)).unwrap_or_else(path_now);
            let moved = p != path_now();
            STACK.with(|s| {
                let mut s = s.borrow_mut();
                if moved {
                    s.push(p);
                }
            });
            SHOWN.with(|s| *s.borrow_mut() = section.clone());
            if section.is_some() || moved {
                seek(section, true);
            }
            V::Nil
        }
        "section" => SHOWN.with(|t| t.borrow().as_deref().map(s).unwrap_or(V::Nil)),
        "scrollTo" => {
            seek(Some(text(a.first())), true);
            V::Nil
        }
        "jumpTo" => {
            seek(Some(text(a.first())), false);
            V::Nil
        }
        "replace" => {
            let (path, section) = split(&text(a.first()));
            let p = path.map(|p| tidy(&p)).unwrap_or_else(path_now);
            if section.is_some() || p != path_now() {
                seek(section.clone(), true);
            }
            STACK.with(|s| {
                let mut s = s.borrow_mut();
                s.pop();
                s.push(p);
            });
            SHOWN.with(|s| *s.borrow_mut() = section);
            V::Nil
        }
        "back" => V::Bool(STACK.with(|s| {
            let mut s = s.borrow_mut();
            if s.len() > 1 {
                s.pop();
                SHOWN.with(|t| *t.borrow_mut() = None);
                seek(None, true);
                true
            } else {
                false
            }
        })),
        "canGoBack" => V::Bool(STACK.with(|s| s.borrow().len() > 1)),
        "match" => match crate::server::route(&text(a.first()), &path()) {
            Some(params) => V::Rec(Rc::new(RefCell::new(params.into_iter().map(|(k, v)| (Rc::from(k.as_str()), s(&v))).collect()))),
            None => V::Nil,
        },
        other => return panic(format!("nav has no `{}`", other)),
    })
}
