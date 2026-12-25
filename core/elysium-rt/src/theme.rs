//! `theme { ... }` and `theme dark { ... }`: the app's colours by role, its
//! font and its corners. A screen sends them to its host with the first
//! tree; a game draws with them (`game.rect(..., "primary")`, and the
//! colours `game.ui` views take when they set none).

use crate::value::V;
use std::cell::RefCell;

thread_local! {
    static THEME: RefCell<(V, V)> = const { RefCell::new((V::Nil, V::Nil)) };
}

/// Sets the theme (light, then dark; either may be nil).
pub fn set(light: V, dark: V) {
    THEME.with(|t| *t.borrow_mut() = (light, dark));
}

/// The theme as it was set.
pub fn get() -> (V, V) {
    THEME.with(|t| t.borrow().clone())
}

/// Whether the system shows dark mode: `ELYSIUM_APPEARANCE=dark` (or
/// `light`), else the system's setting where it can be read (macOS).
pub fn dark() -> bool {
    static DARK: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *DARK.get_or_init(|| match std::env::var("ELYSIUM_APPEARANCE").as_deref() {
        Ok("dark") => true,
        Ok(_) => false,
        Err(_) => system_dark(),
    })
}

#[cfg(all(target_os = "macos", not(target_arch = "wasm32")))]
fn system_dark() -> bool {
    std::process::Command::new("defaults")
        .args(["read", "-g", "AppleInterfaceStyle"])
        .output()
        .map(|o| String::from_utf8_lossy(&o.stdout).trim() == "Dark")
        .unwrap_or(false)
}

#[cfg(not(all(target_os = "macos", not(target_arch = "wasm32"))))]
fn system_dark() -> bool {
    false
}

fn field(r: &V, key: &str) -> Option<V> {
    match r {
        V::Rec(r) => r.borrow().iter().find(|(k, _)| &**k == key).map(|(_, v)| v.clone()),
        _ => None,
    }
}

/// A key of the theme in the mode the system shows (dark falls back to light).
pub fn value(key: &str) -> Option<V> {
    THEME.with(|t| {
        let t = t.borrow();
        let from_dark = if dark() { field(&t.1, key) } else { None };
        from_dark.or_else(|| field(&t.0, key)).filter(|v| !matches!(v, V::Nil))
    })
}

/// A colour role's colour (`"primary"` → `"#1f3a5f"`), when the theme has it.
pub fn role(name: &str) -> Option<String> {
    if name.starts_with('#') || name.is_empty() {
        return None;
    }
    match value(name)? {
        V::Str(s) => Some(s.to_string()),
        _ => None,
    }
}

/// Whether there's a theme at all.
pub fn any() -> bool {
    THEME.with(|t| {
        let t = t.borrow();
        !matches!((&t.0, &t.1), (V::Nil, V::Nil))
    })
}

/// `"surface/50"` (or `"#ff0000/50"`): the colour before the slash, and
/// the opacity after it as a fraction (50 is half see-through).
pub fn opacity(s: &str) -> Option<(&str, f32)> {
    let (base, pct) = s.rsplit_once('/')?;
    let pct: f32 = pct.trim().trim_end_matches('%').parse().ok()?;
    Some((base.trim(), (pct / 100.0).clamp(0.0, 1.0)))
}

/// Says once, on standard error, that a colour is neither a colour nor one
/// of the theme's roles (it draws white).
pub fn unknown_colour(s: &str) {
    thread_local! {
        static SAID: RefCell<std::collections::HashSet<String>> = RefCell::new(std::collections::HashSet::new());
    }
    if SAID.with(|said| said.borrow_mut().insert(s.to_string())) {
        let hint = if any() { " (a see-through role is written \"surface/50\")" } else { "" };
        eprintln!("warning: `{}` is neither a colour (\"#rrggbb\", a name) nor a role of the theme{}", s, hint);
    }
}
