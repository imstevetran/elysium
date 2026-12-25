//! Phase 9: example apps built with `--target web` work in a real browser.
//! Each app is served from this test and driven by `tests/web/<app>.test.js`
//! in headless Chrome, through `tests/web/drive.mjs` (clicks, typing, time travel, and the shop's core
//! module as `.wasm`). Skipped (with a note) where Chrome isn't installed.

use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::process::Command;

fn chrome() -> Option<PathBuf> {
    let mac = PathBuf::from("/Applications/Google Chrome.app/Contents/MacOS/Google Chrome");
    if mac.exists() {
        return Some(mac);
    }
    ["google-chrome", "chromium", "chromium-browser", "/opt/pw-browsers/chromium"]
        .iter()
        .map(PathBuf::from)
        .find(|p| Command::new(p).arg("--version").output().map_or(false, |o| o.status.success()))
}

/// Serve `dir` on a free local port, on a thread, for the rest of the test.
fn serve(dir: PathBuf) -> u16 {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    std::thread::spawn(move || {
        for mut stream in listener.incoming().flatten() {
            let mut line = String::new();
            if BufReader::new(&stream).read_line(&mut line).is_err() {
                continue;
            }
            let path = line.split_whitespace().nth(1).unwrap_or("/").trim_start_matches('/').to_string();
            let (status, body) = match std::fs::read(dir.join(&path)) {
                Ok(b) => ("200 OK", b),
                Err(_) => ("404 Not Found", Vec::new()),
            };
            let kind = match Path::new(&path).extension().and_then(|e| e.to_str()) {
                Some("html") => "text/html",
                Some("js") => "text/javascript",
                Some("wasm") => "application/wasm",
                _ => "application/octet-stream",
            };
            let head = format!("HTTP/1.1 {}\r\nContent-Type: {}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", status, kind, body.len());
            let _ = stream.write_all(head.as_bytes());
            let _ = stream.write_all(&body);
        }
    });
    port
}

#[test]
fn example_apps_work_in_the_browser() {
    let Some(chrome) = chrome() else {
        eprintln!("Chrome isn't installed; skipping the web app test");
        return;
    };
    // Node drives Chrome (tests/web/drive.mjs).
    if Command::new("node").arg("--version").output().is_err() {
        eprintln!("node isn't installed; skipping the web app test");
        return;
    }
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let work = std::env::temp_dir().join(format!("ely-web-test-{}", std::process::id()));
    let mut failures = Vec::new();
    let mut apps = vec![("counter", "counter.elyx"), ("todo_app", "todo_app.elyx"), ("keyed", "../tests/screens/keyed.elyx"), ("lazy", "../tests/screens/lazy_panel.elyx"), ("long_list", "../tests/screens/long_list.elyx"), ("responsive", "responsive.elyx"), ("foldable", "foldable.elyx"), ("kept_note", "kept_note.elyx"), ("fill", "game/fill.ely"), ("cursors", "game/cursors.elyx"), ("pointer", "pointer.elyx"), ("motion", "motion.elyx"), ("children", "../tests/screens/children.elyx"), ("cards", "cards.elyx"), ("theme", "theme.elyx"), ("game_view", "game_view.elyx"), ("layout", "layout.elyx"), ("type", "type.elyx")];
    // The shop's core module is built for wasm32 (decision 24).
    let targets = Command::new("rustup").args(["target", "list", "--installed"]).output();
    if targets.map(|o| String::from_utf8_lossy(&o.stdout).contains("wasm32-unknown-unknown")).unwrap_or(false) {
        apps.push(("shop", "shop/app.elyx"));
    } else {
        eprintln!("wasm32-unknown-unknown isn't installed; skipping the shop page");
    }
    // Each page twice: the debug build a developer sees, and the --release one that ships.
    let builds: Vec<(&str, &str, bool)> = apps.iter().flat_map(|&(a, s)| [(a, s, false), (a, s, true)]).collect();
    for (app, source, release) in builds {
        let app_name = if release { format!("{} (--release)", app) } else { app.to_string() };
        let dir = work.join(if release { format!("{}-release", app) } else { app.to_string() });
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_elysium"));
        cmd.args(["build", "--target", "web"]);
        if release {
            cmd.arg("--release");
        }
        let build = cmd
            .arg(root.join("examples").join(source))
            .arg("-o")
            .arg(&dir)
            .output()
            .unwrap();
        if !build.status.success() {
            failures.push(format!("{}: build failed\n{}", app_name, String::from_utf8_lossy(&build.stderr)));
            continue;
        }
        std::fs::copy(root.join("tests/web/harness.html"), dir.join("test.html")).unwrap();
        std::fs::copy(root.join(format!("tests/web/{}.test.js", app)), dir.join("app.test.js")).unwrap();
        let port = serve(dir.clone());
        let profile = work.join(format!("{}-{}-profile", app, release));
        let out = Command::new("node")
            .arg(root.join("tests/web/drive.mjs"))
            .arg(&chrome)
            .arg(format!("http://127.0.0.1:{}/test.html", port))
            .arg(&profile)
            .output()
            .unwrap();
        let title = String::from_utf8_lossy(&out.stdout).trim().to_string();
        if title != "PASS" {
            failures.push(format!("{}: {}", app_name, title));
        }
    }
    let _ = std::fs::remove_dir_all(&work);
    assert!(failures.is_empty(), "{}", failures.join("\n\n"));
}

/// `--target webgpu`: a game built with the native game runtime in
/// WebAssembly draws with WebGPU in Chrome: shapes, a picture from its
/// assets (with its transparent pixels), and a background task's answer
/// (a Web Worker). Skipped where Chrome, Node, the wasm32 target or
/// wasm-bindgen's tool isn't installed, or Chrome has no WebGPU adapter.
#[test]
fn games_draw_with_webgpu_in_the_browser() {
    let Some(chrome) = chrome() else {
        eprintln!("Chrome isn't installed; skipping the WebGPU test");
        return;
    };
    let targets = Command::new("rustup").args(["target", "list", "--installed"]).output();
    let has_wasm = targets.map(|o| String::from_utf8_lossy(&o.stdout).contains("wasm32-unknown-unknown")).unwrap_or(false);
    let has = |p: &str| Command::new(p).arg("--version").output().is_ok_and(|o| o.status.success());
    if !has_wasm || !has("node") || !has("wasm-bindgen") {
        eprintln!("wasm32-unknown-unknown, node or wasm-bindgen isn't installed; skipping the WebGPU test");
        return;
    }
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let work = std::env::temp_dir().join(format!("ely-webgpu-test-{}", std::process::id()));
    let dir = work.join("game");
    let build = Command::new(env!("CARGO_BIN_EXE_elysium"))
        .args(["build", "--target", "webgpu"])
        .arg(root.join("tests/webgpu/game.ely"))
        .arg("-o")
        .arg(&dir)
        .output()
        .unwrap();
    let err = String::from_utf8_lossy(&build.stderr).to_string();
    if err.contains("needs wasm-bindgen") {
        eprintln!("{}; skipping the WebGPU test", err.trim());
        return;
    }
    assert!(build.status.success(), "{}", err);
    for file in ["index.html", "game.js", "game_bg.wasm", "task.js", "assets/walker.png"] {
        assert!(dir.join(file).exists(), "the build has no {}", file);
    }
    let port = serve(dir);
    let out = Command::new("node")
        .arg(root.join("tests/web/webgpu.mjs"))
        .arg(&chrome)
        .arg(format!("http://127.0.0.1:{}/index.html", port))
        .arg(work.join("profile"))
        // The square, the picture's middle and its transparent corner, the background.
        .arg("[[25,25],[134,26],[106,6],[280,90]]")
        .output()
        .unwrap();
    let _ = std::fs::remove_dir_all(&work);
    let report = String::from_utf8_lossy(&out.stdout).trim().to_string();
    if report.contains("\"adapter\":false") {
        eprintln!("Chrome has no WebGPU adapter here; skipping the WebGPU test ({})", report);
        return;
    }
    assert!(report.contains("\"errors\":[]"), "{}", report);
    assert!(report.contains("\"pixels\":[[0,255,0],[231,76,60],[16,32,48],[16,32,48]]"), "{}", report);
}
