//! Which platforms each standard module works on, what it uses underneath
//! there, and from that which platforms a program or package runs on
//! (`elysium compat`). `docs/COMPAT.md` is this, written out; a test keeps
//! the two the same and checks the runtimes have what it promises.

use crate::middle::stdlib;
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

/// The platforms: a short name, what it's called, and how to build for it.
pub const PLATFORMS: &[(&str, &str, &str)] = &[
    ("web", "Web page", "--target web"),
    ("webgpu", "WebGPU page", "--target webgpu"),
    ("node", "Node", "--target js"),
    ("desktop", "Desktop", "native: macOS, Linux, Windows"),
    ("pi", "Raspberry Pi", "native, on the Pi"),
    ("ios", "iOS app", "--target swiftui"),
    ("android", "Android app", "--target compose"),
    ("flutter", "Flutter", "--target flutter"),
    ("esp32", "ESP32", "--target arduino"),
];

/// How well a module works on a platform.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Level {
    Yes,
    Partly,
    No,
}

/// Each module: what it's for, and the platforms where it isn't simply
/// "yes", with what it uses or can't do there. The ESP32's column comes from
/// the functions `--target arduino` compiles (`backend::arduino::SUPPORTED`).
const MODULES: &[(&str, &str, &[(&str, Level, &str)])] = {
    use Level::*;
    &[
        ("ui", "Apps made of components (.elyx)", &[
            ("web", Yes, "the DOM"),
            ("webgpu", No, "a game draws its menus with game.ui"),
            ("node", No, "no screen"),
            ("desktop", Partly, "through Flutter: --target macos, windows or linux"),
            ("pi", Partly, "through Flutter: --target linux"),
            ("ios", Yes, "SwiftUI"),
            ("android", Yes, "Jetpack Compose"),
            ("flutter", Yes, "Flutter widgets"),
            ("esp32", No, "no screen"),
        ]),
        ("console", "Printing, and reading what's typed", &[
            ("web", Partly, "prints to the browser console; nothing to read"),
            ("webgpu", Partly, "prints to the browser console; nothing to read"),
            ("ios", Partly, "prints to the device log; nothing to read"),
            ("android", Partly, "prints to logcat; nothing to read"),
            ("flutter", Partly, "prints to the debug log; reads only on a computer"),
        ]),
        ("string", "Working with text", &[("flutter", Partly, "string.match isn't there yet")]),
        ("regex", "Regular expressions", &[]),
        ("math", "Numbers", &[]),
        ("json", "JSON text to records and back", &[]),
        ("set", "Sets", &[]),
        ("dict", "Dictionaries", &[]),
        ("bits", "Bit operations", &[]),
        ("exception", "Errors as values", &[]),
        ("datetime", "Dates, times and schedules' next runs", &[]),
        ("auth", "Hashing, tokens and passwords", &[]),
        ("fs", "Files", &[
            ("web", No, "a page has no files: use storage"),
            ("webgpu", No, "a page has no files: use storage"),
            ("ios", Partly, "the app's own folders only"),
            ("android", Partly, "the app's own folders only"),
            ("flutter", Partly, "the app's own folders on phones; none on the web"),
        ]),
        ("storage", "Texts an app keeps between visits", &[
            ("web", Yes, "localStorage"),
            ("webgpu", Yes, "localStorage"),
            ("node", Yes, "a file in the app-data folder"),
            ("desktop", Yes, "a file in the app-data folder"),
            ("pi", Yes, "a file in the app-data folder"),
            ("ios", Yes, "a file in Application Support"),
            ("android", Yes, "a file in the app's files folder"),
            ("flutter", Yes, "shared_preferences"),
        ]),
        ("share", "Giving the user a file", &[
            ("web", Yes, "a download"),
            ("webgpu", Yes, "a download"),
            ("node", Yes, "the Downloads folder"),
            ("desktop", Yes, "the Downloads folder"),
            ("pi", Yes, "the Downloads folder"),
            ("ios", Yes, "the share sheet"),
            ("android", Yes, "the share sheet"),
            ("flutter", Yes, "the share sheet on phones, the Downloads folder on computers"),
        ]),
        ("clipboard", "Copying text and pictures", &[
            ("web", Yes, "the browser's clipboard, from a click"),
            ("webgpu", Yes, "the browser's clipboard, from a click"),
            ("node", Partly, "the system's tool: pbcopy, wl-copy or xclip, Set-Clipboard"),
            ("desktop", Partly, "the system's tool: pbcopy, wl-copy or xclip, Set-Clipboard"),
            ("pi", Partly, "wl-copy or xclip, when installed"),
            ("ios", Yes, "the pasteboard"),
            ("android", Yes, "the clipboard"),
            ("flutter", Partly, "text everywhere; pictures on iOS, Android and macOS"),
        ]),
        ("env", "Environment variables and arguments", &[
            ("web", Partly, "a page has none: get gives nil"),
            ("webgpu", Partly, "a page has none: get gives nil"),
            ("ios", Partly, "the app's own environment only"),
            ("android", Partly, "the app's own environment only"),
            ("flutter", Partly, "none on the web"),
        ]),
        ("process", "Running other programs", &[
            ("web", No, "a page can't: ask a server to"),
            ("webgpu", No, "a page can't: ask a server to"),
            ("ios", No, "apps can't run programs"),
            ("android", No, "apps can't run programs"),
            ("flutter", Partly, "on a computer only; no time limit on Windows"),
        ]),
        ("http", "Web requests", &[
            ("web", Partly, "in an async func (fetch)"),
            ("webgpu", Partly, "in an async func (fetch)"),
            ("flutter", Partly, "in an async func on phones and the web"),
        ]),
        ("transport", "Web requests (older names)", &[
            ("web", Partly, "in an async func (fetch)"),
            ("webgpu", Partly, "in an async func (fetch)"),
            ("flutter", Partly, "in an async func on phones and the web"),
        ]),
        ("server", "Web services", &[
            ("web", No, "a page can't serve"),
            ("webgpu", No, "a page can't serve"),
            ("ios", No, "apps don't serve"),
            ("android", No, "apps don't serve"),
            ("flutter", Partly, "on a computer only"),
        ]),
        ("worker", "Background tasks", &[
            ("web", Yes, "Web Workers"),
            ("webgpu", Yes, "Web Workers"),
            ("node", Yes, "worker threads"),
            ("flutter", Yes, "isolates"),
        ]),
        ("parent", "A background task talking to its starter", &[
            ("web", Yes, "Web Workers"),
            ("webgpu", Yes, "Web Workers"),
            ("node", Yes, "worker threads"),
            ("flutter", Yes, "isolates"),
        ]),
        ("screen", "The screen's size and shape: turning, safe area, keyboard, folds", &[
            ("web", Yes, "Device Posture and Viewport Segments for folds; no hinge angle"),
            ("webgpu", Partly, "not in game windows yet"),
            ("node", No, "no screen"),
            ("desktop", Partly, "a window's size; no folds"),
            ("pi", Partly, "a window's size; no folds"),
            ("ios", Yes, "the hinge on iPhone Duo with iOS 27.1"),
            ("android", Yes, "Jetpack WindowManager and the hinge sensor"),
            ("flutter", Partly, "folds without the hinge angle or closed"),
        ]),
        ("game", "2D and 3D games", &[
            ("web", Yes, "a canvas, WebGL2 for 3D"),
            ("webgpu", Yes, "WebGPU"),
            ("node", No, "needs a window: run it natively or in a page"),
            ("desktop", Yes, "wgpu and winit"),
            ("pi", Yes, "wgpu and winit"),
            ("ios", No, "games on phones: --target flutter"),
            ("android", No, "games on phones: --target flutter"),
            ("flutter", Yes, "Flutter's canvas"),
        ]),
        ("gpio", "A board's pins", &[
            ("web", No, "no pins"),
            ("webgpu", No, "no pins"),
            ("node", Partly, "simulated, with ELYSIUM_GPIO=sim"),
            ("desktop", Partly, "simulated, with ELYSIUM_GPIO=sim"),
            ("pi", Yes, "Linux's GPIO device"),
            ("ios", No, "no pins"),
            ("android", No, "no pins"),
            ("flutter", Partly, "simulated on a computer"),
        ]),
        ("i2c", "I2C sensors and screens", &[
            ("web", No, "no bus"),
            ("webgpu", No, "no bus"),
            ("node", Partly, "simulated, with ELYSIUM_GPIO=sim"),
            ("desktop", Partly, "simulated, with ELYSIUM_GPIO=sim"),
            ("pi", Yes, "Linux's I2C device"),
            ("ios", No, "no bus"),
            ("android", No, "no bus"),
            ("flutter", Partly, "simulated on a computer"),
        ]),
        ("spi", "SPI devices", &[
            ("web", No, "no bus"),
            ("webgpu", No, "no bus"),
            ("node", Partly, "simulated, with ELYSIUM_GPIO=sim"),
            ("desktop", Partly, "simulated, with ELYSIUM_GPIO=sim"),
            ("pi", Yes, "Linux's SPI device"),
            ("ios", No, "no bus"),
            ("android", No, "no bus"),
            ("flutter", Partly, "simulated on a computer"),
        ]),
        ("mqtt", "MQTT messages", &[
            ("web", No, "a page can't open the connection"),
            ("webgpu", No, "a page can't open the connection"),
            ("ios", No, "not on phones yet"),
            ("android", No, "not on phones yet"),
            ("flutter", Partly, "on a computer only"),
        ]),
        ("nav", "Screens with an address (nav.go, nav.back, Link)", &[]),
        ("timer", "Timers (after, every)", &[
            ("ios", No, "not in native iOS UI yet"),
            ("android", No, "not in native Android UI yet"),
        ]),
        ("tcp", "TCP connections", &[
            ("web", No, "a page can't open the connection"),
            ("webgpu", No, "a page can't open the connection"),
            ("ios", No, "not on phones yet"),
            ("android", No, "not on phones yet"),
            ("flutter", Partly, "on a computer only"),
        ]),
        ("sqlite", "SQLite databases (the sql module)", &[
            ("web", No, "a page has no database files"),
            ("webgpu", No, "a page has no database files"),
            ("ios", No, "not in native iOS UI yet"),
            ("android", No, "not in native Android UI yet"),
            ("flutter", Partly, "the system's SQLite: computers and iOS, not Android"),
        ]),
        ("wifi", "Joining a Wi-Fi network", &[
            ("web", Partly, "already online: connect does nothing"),
            ("webgpu", Partly, "already online: connect does nothing"),
            ("node", Partly, "already online: connect does nothing"),
            ("desktop", Partly, "already online: connect does nothing"),
            ("pi", Partly, "already online: connect does nothing"),
            ("ios", Partly, "already online: connect does nothing"),
            ("android", Partly, "already online: connect does nothing"),
            ("flutter", Partly, "already online: connect does nothing"),
        ]),
        ("js", "JavaScript's own functions, for ported code", &[]),
    ]
};

/// The modules the table covers: every one the standard library lists in full.
pub fn modules() -> Vec<&'static str> {
    MODULES.iter().map(|m| m.0).collect()
}

/// How a module works on a platform, and what it uses or lacks there.
pub fn support(module: &str, platform: &str) -> (Level, String) {
    if platform == "esp32" {
        return board(module);
    }
    let Some((_, _, rows)) = MODULES.iter().find(|m| m.0 == module) else {
        return (Level::No, "not in the standard library".into());
    };
    match rows.iter().find(|r| r.0 == platform) {
        Some((_, level, note)) => (*level, note.to_string()),
        None => (Level::Yes, String::new()),
    }
}

/// On an ESP32: what `--target arduino` compiles of the module.
fn board(module: &str) -> (Level, String) {
    if module == "ui" {
        return (Level::No, "no screen".into());
    }
    let all = stdlib::functions_of(module);
    let have: Vec<&str> = crate::backend::arduino::SUPPORTED.iter().find(|(m, _)| *m == module).map(|(_, f)| f.to_vec()).unwrap_or_default();
    if have.is_empty() {
        return (Level::No, "not on a board yet".into());
    }
    let missing: Vec<&str> = all.iter().copied().filter(|f| !have.contains(f)).collect();
    if missing.is_empty() {
        (Level::Yes, String::new())
    } else {
        (Level::Partly, format!("has {}", have.join(", ")))
    }
}

/// How well one function works on a platform: its module's level, except on
/// an ESP32, where each function is there or not.
fn function_support(module: &str, function: &str, platform: &str) -> (Level, String) {
    if platform == "esp32" && module != "ui" {
        let on_board = crate::backend::arduino::SUPPORTED.iter().any(|(m, f)| *m == module && f.contains(&function));
        return if on_board { (Level::Yes, String::new()) } else { (Level::No, "not on a board yet".into()) };
    }
    support(module, platform)
}

fn mark(level: Level) -> &'static str {
    match level {
        Level::Yes => "yes",
        Level::Partly => "partly",
        Level::No => "no",
    }
}

/// The standard-library calls (`module.function`) in a file's text: a module
/// name not after a dot, then a dot and a name.
fn calls_in(source: &str) -> BTreeSet<(String, String)> {
    let chars: Vec<char> = source.chars().collect();
    let word = |c: char| c.is_alphanumeric() || c == '_';
    let mut out = BTreeSet::new();
    let (mut i, mut in_string, mut in_comment) = (0, false, false);
    while i < chars.len() {
        let c = chars[i];
        if in_comment {
            if c == '\n' {
                in_comment = false;
            }
            i += 1;
            continue;
        }
        if in_string {
            if c == '\\' {
                i += 2;
                continue;
            }
            if c == '"' {
                in_string = false;
            }
            i += 1;
            continue;
        }
        if c == '"' {
            in_string = true;
            i += 1;
            continue;
        }
        if c == '/' && chars.get(i + 1) == Some(&'/') {
            in_comment = true;
            continue;
        }
        if word(c) {
            let start = i;
            while i < chars.len() && word(chars[i]) {
                i += 1;
            }
            let after_dot = start > 0 && chars[start - 1] == '.';
            let name: String = chars[start..i].iter().collect();
            if !after_dot && chars.get(i) == Some(&'.') && stdlib::is_module(&name) {
                let f0 = i + 1;
                let mut j = f0;
                while j < chars.len() && word(chars[j]) {
                    j += 1;
                }
                let f: String = chars[f0..j].iter().collect();
                if !f.is_empty() && stdlib::functions_of(&name).contains(&f.as_str()) {
                    out.insert((name, f));
                }
            }
            continue;
        }
        i += 1;
    }
    out
}

/// The files a program is made of: the file, and what it imports (packages
/// in elysium_modules/ included), each once.
fn files_of(file: &Path) -> Vec<PathBuf> {
    let mut seen: Vec<PathBuf> = Vec::new();
    let mut todo = vec![file.to_path_buf()];
    while let Some(f) = todo.pop() {
        let f = std::fs::canonicalize(&f).unwrap_or(f);
        if seen.contains(&f) {
            continue;
        }
        let text = std::fs::read_to_string(&f).unwrap_or_default();
        for line in text.lines() {
            let line = line.trim();
            if let Some(rest) = line.strip_prefix("import ") {
                if let Some(path) = rest.split('"').nth(1) {
                    if path.starts_with("std/") {
                        continue;
                    }
                    if let Ok(found) = super::imports::find_import_file(f.parent().unwrap_or(Path::new(".")), path) {
                        todo.push(found);
                    }
                }
            }
        }
        seen.push(f);
    }
    seen
}

/// A program's entry file: the file itself, or a package folder's entry
/// (its elysium.json "entry").
fn entry_of(path: &Path) -> crate::error::Result<PathBuf> {
    if path.is_dir() {
        let manifest = std::fs::read_to_string(path.join("elysium.json")).map_err(|_| crate::error::CompileError::new(format!("{} has no elysium.json", path.display())))?;
        let entry = serde_json::from_str::<serde_json::Value>(&manifest).ok().and_then(|v| v.get("entry").and_then(|e| e.as_str()).map(String::from)).unwrap_or_else(|| "main.ely".into());
        return Ok(path.join(entry));
    }
    Ok(path.to_path_buf())
}

/// Where a program runs: per platform, its level and the calls that limit it.
pub fn program_support(path: &Path) -> crate::error::Result<Vec<(&'static str, Level, Vec<String>)>> {
    let entry = entry_of(path)?;
    if !entry.is_file() {
        return Err(crate::error::CompileError::new(format!("{} isn't a file", entry.display())));
    }
    let mut calls = BTreeSet::new();
    for f in files_of(&entry) {
        let text = std::fs::read_to_string(&f).unwrap_or_default();
        // An app made of components needs a screen to show them on.
        if text.lines().any(|l| l.trim_start().starts_with("component ")) {
            calls.insert(("ui".to_string(), "component".to_string()));
        }
        calls.extend(calls_in(&text));
    }
    let mut out = Vec::new();
    for (p, _, _) in PLATFORMS {
        let mut level = Level::Yes;
        let mut why: BTreeMap<String, String> = BTreeMap::new();
        for (m, f) in &calls {
            let (l, note) = function_support(m, f, p);
            if l == Level::Yes {
                continue;
            }
            if l == Level::No || level == Level::Yes {
                level = if l == Level::No { Level::No } else { Level::Partly };
            }
            // On a board a module may be there in part: name the function,
            // unless none of the module is.
            let key = if *p == "esp32" && board(m).0 != Level::No { format!("{}.{}", m, f) } else { m.clone() };
            why.entry(key).or_insert(note);
        }
        out.push((*p, level, why.into_iter().map(|(k, v)| if v.is_empty() { k } else { format!("{} ({})", k, v) }).collect()));
    }
    Ok(out)
}

/// `elysium compat`: the table, or where a program or package runs.
pub fn command(path: Option<&Path>, markdown: bool) -> crate::error::Result<()> {
    match path {
        None if markdown => print!("{}", markdown_page()),
        None => {
            for m in modules() {
                let cells: Vec<String> = PLATFORMS.iter().map(|(p, _, _)| format!("{} {}", p, mark(support(m, p).0))).collect();
                println!("{:<10} {}", m, cells.join("  "));
            }
        }
        Some(path) => {
            for (p, level, why) in program_support(path)? {
                let name = PLATFORMS.iter().find(|x| x.0 == p).map(|x| x.1).unwrap_or(p);
                if why.is_empty() {
                    println!("{:<13} {}", name, mark(level));
                } else {
                    println!("{:<13} {}: {}", name, mark(level), why.join("; "));
                }
            }
        }
    }
    Ok(())
}

/// The packages in the repository's packages/ folder, for the page.
fn repo_packages() -> Vec<(String, PathBuf)> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../packages");
    let mut out = Vec::new();
    for scope in std::fs::read_dir(&root).into_iter().flatten().flatten() {
        if !scope.file_name().to_string_lossy().starts_with('@') {
            continue;
        }
        for p in std::fs::read_dir(scope.path()).into_iter().flatten().flatten() {
            if p.path().join("elysium.json").is_file() {
                out.push((format!("{}/{}", scope.file_name().to_string_lossy(), p.file_name().to_string_lossy()), p.path()));
            }
        }
    }
    out.sort();
    out
}

/// docs/COMPAT.md: the table, each limit explained, and the packages.
pub fn markdown_page() -> String {
    let icon = |l: Level| match l {
        Level::Yes => "✅",
        Level::Partly => "🟡",
        Level::No => "—",
    };
    let mut s = String::new();
    s.push_str("# Where each part of Elysium runs\n\n");
    s.push_str("<!-- Written by `elysium compat --markdown`; a test keeps it current. -->\n\n");
    s.push_str("One source runs on every platform, and the standard modules work on each as far as the platform allows. ");
    s.push_str("✅ works, 🟡 works with a limit (below), — isn't there. `elysium compat app.ely` says which platforms a program runs on, and which call stops it on the others; `elysium compat <package folder>` does the same for a package. ");
    let own: Vec<String> = crate::driver::imports::STD_MODULES.iter().map(|(m, _)| format!("`{}`", m)).collect();
    s.push_str(&format!("The modules written in Elysium itself ({}) are compiled with the program, so they run wherever it does.\n\n", own.join(", ")));
    s.push_str("| Module |");
    for (_, name, _) in PLATFORMS {
        s.push_str(&format!(" {} |", name));
    }
    s.push_str("\n| --- |");
    for _ in PLATFORMS {
        s.push_str(" :-: |");
    }
    s.push('\n');
    for m in modules() {
        s.push_str(&format!("| `{}` |", m));
        for (p, _, _) in PLATFORMS {
            s.push_str(&format!(" {} |", icon(support(m, p).0)));
        }
        s.push('\n');
    }
    s.push_str("\nThe platforms are built with:\n\n");
    for (_, name, how) in PLATFORMS {
        s.push_str(&format!("- **{}**: {}\n", name, how));
    }
    s.push_str("\n## What each module uses, and its limits\n\n");
    for (m, what, _) in MODULES {
        let notes: Vec<String> = PLATFORMS
            .iter()
            .filter_map(|(p, name, _)| {
                let (l, note) = support(m, p);
                if note.is_empty() {
                    None
                } else {
                    Some(format!("{} {}: {}", icon(l), name, note))
                }
            })
            .collect();
        if notes.is_empty() {
            continue;
        }
        s.push_str(&format!("**`{}`**: {}.\n", m, what));
        for n in notes {
            s.push_str(&format!("- {}\n", n));
        }
        s.push('\n');
    }
    s.push_str("## Packages\n\n");
    s.push_str("A package runs where everything it uses does: its calls and the packages it imports. These are the packages in this repository:\n\n");
    s.push_str("| Package |");
    for (_, name, _) in PLATFORMS {
        s.push_str(&format!(" {} |", name));
    }
    s.push_str("\n| --- |");
    for _ in PLATFORMS {
        s.push_str(" :-: |");
    }
    s.push('\n');
    let mut limits = Vec::new();
    for (name, dir) in repo_packages() {
        let Ok(rows) = program_support(&dir) else { continue };
        s.push_str(&format!("| `{}` |", name));
        for (p, level, why) in &rows {
            s.push_str(&format!(" {} |", icon(*level)));
            if !why.is_empty() && *level == Level::No {
                let pname = PLATFORMS.iter().find(|x| x.0 == *p).map(|x| x.1).unwrap_or(p);
                limits.push(format!("- `{}` on {}: {}", name, pname, why.join("; ")));
            }
        }
        s.push('\n');
    }
    if !limits.is_empty() {
        s.push_str("\nWhat stops them:\n\n");
        for l in limits {
            s.push_str(&l);
            s.push('\n');
        }
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_module_and_platform_is_covered() {
        for m in stdlib::COMPLETE_MODULES {
            assert!(modules().contains(m), "docs/COMPAT.md has no row for `{}`: add it to compat::MODULES", m);
        }
        for (m, _, rows) in MODULES {
            assert!(*m == "ui" || stdlib::is_module(m), "`{}` isn't a standard module", m);
            for (p, _, _) in rows.iter() {
                assert!(PLATFORMS.iter().any(|x| x.0 == *p), "`{}` lists an unknown platform `{}`", m, p);
                assert!(*p != "esp32" || *m == "ui", "`{}`: the ESP32's column comes from the Arduino backend", m);
            }
        }
    }

    #[test]
    fn calls_are_found_outside_strings_and_comments() {
        let src = "let a = storage.get(\"x\")\n// fs.readFile(p)\nprint(\"game.run\")\nlet b = x.storage.set(1)\n";
        let found: Vec<_> = calls_in(src).into_iter().collect();
        assert_eq!(found, vec![("storage".to_string(), "get".to_string())]);
    }
}
