//! `elysium dev app.elyx`: build, serve and rebuild on every save.
//!
//! On the web the page reloads itself when a new build is ready (live
//! reload), keeping the program's top-level variables (a game's camera, its
//! time of day) when their kind hasn't changed; when a build fails, the page shows the error over the last good
//! build, and the terminal prints it, until the next save fixes it.
//!
//! Watching is by polling: every 300 ms it looks at the times the `.ely` /
//! `.elyx` files and assets in the program's folder last changed, so it
//! needs nothing from the operating system and works the same everywhere.

use crate::error::{self, CompileError};
use std::collections::HashMap;
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, SystemTime};

/// What the open pages hear about: a build number, and the error if the
/// last build failed.
#[derive(Default)]
struct Live {
    build: u64,
    error: Option<String>,
}

type Shared = Arc<(Mutex<Live>, Condvar)>;

/// The script a development page gets: it listens for new builds.
const LIVE_SCRIPT: &str = r#"<script>
(() => {
  const box = document.createElement("pre");
  box.style.cssText = "position:fixed;inset:auto 12px 12px 12px;max-height:60vh;overflow:auto;margin:0;padding:14px 16px;background:#2b0d0d;color:#ffd7d7;border:1px solid #e5484d;border-radius:8px;font:13px/1.5 ui-monospace,Menlo,monospace;white-space:pre-wrap;z-index:2147483647;display:none";
  const show = (text) => { box.textContent = text; box.style.display = text ? "block" : "none"; if (!box.isConnected) document.body.appendChild(box); };
  const events = new EventSource("/__elysium/events");
  let first = true;
  // The program's top-level variables live through the reload (see keep in the runtime).
  events.addEventListener("build", (e) => { if (first) { first = false; return; } try { globalThis.__elysiumKeep?.(); } catch {} location.reload(); });
  events.addEventListener("error", (e) => { if (e.data) show("Elysium: the last change doesn't build\n\n" + JSON.parse(e.data)); });
  events.addEventListener("fixed", () => show(""));
})();
</script>
"#;

/// The files whose changes mean a rebuild: sources and assets under the
/// program's folder (not build outputs or dependencies).
fn watched(root: &Path) -> HashMap<PathBuf, SystemTime> {
    let mut out = HashMap::new();
    let mut todo = vec![root.to_path_buf()];
    while let Some(dir) = todo.pop() {
        let Ok(entries) = std::fs::read_dir(&dir) else { continue };
        for e in entries.flatten() {
            let path = e.path();
            let name = e.file_name().to_string_lossy().to_string();
            if name.starts_with('.') || ["node_modules", "target", "build", "out", "dist"].contains(&name.as_str()) {
                continue;
            }
            if path.is_dir() {
                todo.push(path);
            } else if let Ok(t) = e.metadata().and_then(|m| m.modified()) {
                let ext = path.extension().and_then(|x| x.to_str()).unwrap_or("");
                let asset = path.components().any(|c| c.as_os_str() == "assets");
                if ext == "ely" || ext == "elyx" || name == "elysium.json" || asset {
                    out.insert(path, t);
                }
            }
        }
    }
    out
}

pub fn dev(file: &PathBuf, env: &str, target: &str) -> error::Result<()> {
    match target {
        "web" => dev_web(file, env),
        "flutter" | "ios" | "android" => dev_flutter(file, env, target),
        "native" | "macos" | "windows" | "linux" if super::compile::has_components(file) => dev_flutter(file, env, target),
        "native" | "macos" | "windows" | "linux" => {
            super::targets::desktop(target)?;
            dev_native(file, env)
        }
        other => Err(CompileError::new(format!(
            "`elysium dev` works for the web and for apps on Flutter (--target web, flutter, ios, android, or a desktop app). For {other}, use `elysium run --target {other}`"
        ))),
    }
}

/// A native program (a game, a tool): each save builds it again and, when
/// it builds, stops the running one and starts the new one. Cargo builds
/// only what changed, so that's a few seconds. A change that doesn't build
/// leaves the running program alone.
fn dev_native(file: &PathBuf, env: &str) -> error::Result<()> {
    // Each build is its own file: the running one isn't written over.
    let mut builds = 0u32;
    let mut running: Option<PathBuf> = None;
    let mut start = |child: &mut Option<std::process::Child>| -> bool {
        let started = std::time::Instant::now();
        builds += 1;
        let dest = std::env::temp_dir().join(format!("elysium-dev-{}-{}{}", std::process::id(), builds, std::env::consts::EXE_SUFFIX));
        match super::compile::native_for_dev(file, env, &dest) {
            Ok(mut cmd) => {
                if let Some(mut old) = child.take() {
                    let _ = old.kill();
                    let _ = old.wait();
                }
                if let Some(old) = running.replace(dest) {
                    let _ = std::fs::remove_file(old);
                }
                match cmd.spawn() {
                    Ok(c) => {
                        *child = Some(c);
                        println!("Started the new build ({} ms to build).", started.elapsed().as_millis());
                        true
                    }
                    Err(e) => {
                        eprintln!("Error: couldn't start the program: {}", e);
                        false
                    }
                }
            }
            Err(e) => {
                eprintln!("Error: {}\n{}{}", e.message, e.place(), if child.is_some() { "The running program keeps the last change that built." } else { "" });
                false
            }
        }
    };
    let mut child: Option<std::process::Child> = None;
    start(&mut child);
    println!("Watching for saves; each one restarts the program (stop with Ctrl-C).");
    let root = file.canonicalize().ok().and_then(|f| f.parent().map(Path::to_path_buf)).unwrap_or_else(|| PathBuf::from("."));
    let mut seen = watched(&root);
    loop {
        std::thread::sleep(Duration::from_millis(300));
        let now = watched(&root);
        if now != seen {
            seen = now;
            start(&mut child);
        }
    }
}

/// An app on Flutter: `flutter run` with its keyboard ours. Each save
/// writes the Dart again and presses `r` (hot reload): the app keeps its
/// state (what's typed, counts, the screen it's on) and gets the new code.
/// A change that doesn't build sends nothing; the app stays as it was.
fn dev_flutter(file: &PathBuf, env: &str, target: &str) -> error::Result<()> {
    use std::process::{Command, Stdio};
    let dir = super::targets::flutter_dir(file, None);
    super::build_flutter(file, &dir, env)?;
    let device: Vec<&str> = match target {
        "ios" => vec!["-d", "iPhone"],
        "android" => vec!["-d", "android"],
        "flutter" => vec![],
        desktop => {
            let platform = super::targets::desktop(desktop)?;
            super::compile::flutter_platform(&dir, platform)?;
            vec!["-d", platform]
        }
    };
    let mut child = Command::new("flutter")
        .arg("run")
        .args(&device)
        .current_dir(&dir)
        .stdin(Stdio::piped())
        .spawn()
        .map_err(|e| CompileError::new(format!("couldn't start flutter (is the Flutter SDK installed?): {}", e)))?;
    let mut keys = child.stdin.take().expect("flutter's input");
    println!("Running on Flutter; each save hot-reloads the app (stop with Ctrl-C or `q`).");
    let root = file.canonicalize().ok().and_then(|f| f.parent().map(Path::to_path_buf)).unwrap_or_else(|| PathBuf::from("."));
    // The Flutter project is in the program's folder: its files don't count.
    let ours = |p: &Path| !p.starts_with(&dir) && dir.canonicalize().map_or(true, |d| !p.starts_with(d));
    let mut seen: HashMap<PathBuf, SystemTime> = watched(&root).into_iter().filter(|(p, _)| ours(p)).collect();
    loop {
        std::thread::sleep(Duration::from_millis(300));
        if let Ok(Some(status)) = child.try_wait() {
            return if status.success() { Ok(()) } else { Err(CompileError::new("flutter run stopped")) };
        }
        let now: HashMap<PathBuf, SystemTime> = watched(&root).into_iter().filter(|(p, _)| ours(p)).collect();
        if now == seen {
            continue;
        }
        seen = now;
        match super::build_flutter(file, &dir, env) {
            Ok(_) => {
                println!("Saved: hot reload.");
                if keys.write_all(b"r").and_then(|_| keys.flush()).is_err() {
                    return Err(CompileError::new("flutter run stopped"));
                }
            }
            Err(e) => eprintln!("Error: {}\n{}The app keeps the last change that built.", e.message, e.place()),
        }
    }
}

fn dev_web(file: &PathBuf, env: &str) -> error::Result<()> {
    let stem = file.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_else(|| "app".into());
    // Named after the file's whole path: two projects' app.elyx (or a test's)
    // must not build into one folder, or one dev server serves the other.
    let place = {
        use std::hash::{Hash, Hasher};
        let mut h = std::collections::hash_map::DefaultHasher::new();
        file.canonicalize().unwrap_or_else(|_| file.clone()).hash(&mut h);
        h.finish()
    };
    let dir = super::compile::native_root().with_file_name("web").join(format!("{stem}-{:012x}-dev", place & 0xffff_ffff_ffff));
    let root = file.canonicalize().ok().and_then(|f| f.parent().map(Path::to_path_buf)).unwrap_or_else(|| PathBuf::from("."));
    let shared: Shared = Default::default();

    let build = |shared: &Shared| {
        let started = std::time::Instant::now();
        let result = super::compile::build_web(file, &dir, env, true).and_then(|index| {
            // The page listens for new builds.
            let html = std::fs::read_to_string(&index).map_err(|e| CompileError::new(e.to_string()))?;
            std::fs::write(&index, html.replacen("</body>", &format!("{LIVE_SCRIPT}</body>"), 1)).map_err(|e| CompileError::new(e.to_string()))
        });
        let (lock, wake) = &**shared;
        let mut live = lock.lock().unwrap();
        match result {
            Ok(()) => {
                live.build += 1;
                live.error = None;
                if live.build > 1 {
                    println!("Rebuilt in {} ms; the page reloads.", started.elapsed().as_millis());
                }
            }
            Err(e) => {
                let text = format!("{}\n{}", e.message, e.place()).trim_end().to_string();
                eprintln!("Error: {}", text);
                live.error = Some(text);
            }
        }
        wake.notify_all();
    };

    build(&shared);
    if lock_build(&shared) == 0 {
        // Nothing to serve yet: wait for a save that builds.
        eprintln!("Fix the error and save; `elysium dev` is watching.");
    }

    let listener = (8090..8190)
        .find_map(|port| std::net::TcpListener::bind(("127.0.0.1", port)).ok())
        .ok_or_else(|| CompileError::new("no free port between 8090 and 8189 to serve the page on"))?;
    let addr = listener.local_addr().map_err(|e| CompileError::new(e.to_string()))?;
    println!("Serving at http://{}/ and rebuilding on every save (stop with Ctrl-C)", addr);
    let serve_dir = dir.clone();
    let serve_shared = shared.clone();
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let dir = serve_dir.clone();
            let shared = serve_shared.clone();
            std::thread::spawn(move || answer(stream, &dir, &shared));
        }
    });

    let mut seen = watched(&root);
    loop {
        std::thread::sleep(Duration::from_millis(300));
        let now = watched(&root);
        if now != seen {
            seen = now;
            build(&shared);
        }
    }
}

fn lock_build(shared: &Shared) -> u64 {
    shared.0.lock().unwrap().build
}

/// The folder the built page says it's served from (its `ely-paths` meta), or "/".
fn page_base(root: &Path) -> String {
    let page = std::fs::read_to_string(root.join("index.html")).unwrap_or_default();
    page.split("<meta name=\"ely-paths\" content=\"")
        .nth(1)
        .and_then(|r| r.split('"').next())
        .filter(|b| b.starts_with('/'))
        .unwrap_or("/")
        .to_string()
}

/// Answers one request: a file of the page, or the stream of build events.
fn answer(mut stream: std::net::TcpStream, dir: &Path, shared: &Shared) {
    let mut line = String::new();
    if BufReader::new(&stream).read_line(&mut line).is_err() {
        return;
    }
    let path = line.split_whitespace().nth(1).unwrap_or("/").split('?').next().unwrap_or("/").to_string();
    if path == "/__elysium/events" {
        return events(stream, shared);
    }
    let root = match dir.canonicalize() {
        Ok(r) => r,
        Err(_) => return,
    };
    // A page served from a folder (ui.browser.base "/docs/"): its files are
    // asked for under it.
    let base = page_base(&root);
    let path = if base != "/" && (path.starts_with(&base) || path == base.trim_end_matches('/')) { format!("/{}", &path[(base.len() - 1).min(path.len())..].trim_start_matches('/')) } else { path };
    let rel = if path.ends_with('/') { format!("{}index.html", path) } else { path };
    let mut file = root.join(rel.trim_start_matches('/'));
    // A screen's path (ui.browser.paths: /house/3) has no file: the page.
    if !file.exists() && !rel.rsplit('/').next().unwrap_or("").contains('.') {
        file = root.join("index.html");
    }
    let inside = file.canonicalize().map_or(false, |f| f.starts_with(&root));
    let (status, body, kind) = match (inside, std::fs::read(&file)) {
        (true, Ok(body)) => ("200 OK", body, super::compile::content_type(&file)),
        _ => ("404 Not Found", b"not found".to_vec(), "text/plain"),
    };
    let head = format!("HTTP/1.1 {}\r\nContent-Type: {}\r\nContent-Length: {}\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n", status, kind, body.len());
    let _ = stream.write_all(head.as_bytes());
    let _ = stream.write_all(&body);
}

/// Server-sent events: `build` after each good build, `error` (the message
/// as JSON) after a bad one, `fixed` when a build works again.
fn events(mut stream: std::net::TcpStream, shared: &Shared) {
    if stream.write_all(b"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nCache-Control: no-store\r\nConnection: keep-alive\r\n\r\n").is_err() {
        return;
    }
    let (lock, wake) = &**shared;
    let mut sent: Option<(u64, Option<String>)> = None;
    loop {
        let (build, error) = {
            let live = lock.lock().unwrap();
            let live = if sent.as_ref().map_or(false, |(b, e)| *b == live.build && *e == live.error) {
                wake.wait_timeout(live, Duration::from_secs(15)).unwrap().0
            } else {
                live
            };
            (live.build, live.error.clone())
        };
        let mut msg = String::new();
        match &sent {
            _ if sent.as_ref().map_or(false, |(b, e)| *b == build && *e == error) => msg.push_str(": still here\n\n"),
            Some((b, e)) => {
                if *b != build {
                    msg.push_str(&format!("event: build\ndata: {}\n\n", build));
                } else if error.is_none() && e.is_some() {
                    msg.push_str("event: fixed\ndata: \n\n");
                }
                if let Some(err) = &error {
                    msg.push_str(&format!("event: error\ndata: {}\n\n", serde_json::Value::String(err.clone())));
                }
            }
            None => {
                msg.push_str(&format!("event: build\ndata: {}\n\n", build));
                if let Some(err) = &error {
                    msg.push_str(&format!("event: error\ndata: {}\n\n", serde_json::Value::String(err.clone())));
                }
            }
        }
        if stream.write_all(msg.as_bytes()).and_then(|_| stream.flush()).is_err() {
            return;
        }
        sent = Some((build, error));
    }
}
