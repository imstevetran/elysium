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
            // A file's address may end in its content's hash (`app.js?v=...`).
            let path = line.split_whitespace().nth(1).unwrap_or("/").split('?').next().unwrap_or("").trim_start_matches('/').to_string();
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
    let mut apps = vec![("counter", "counter.elyx"), ("todo_app", "todo_app.elyx"), ("keyed", "../tests/screens/keyed.elyx"), ("lazy", "../tests/screens/lazy_panel.elyx"), ("long_list", "../tests/screens/long_list.elyx"), ("responsive", "responsive.elyx"), ("foldable", "foldable.elyx"), ("kept_note", "kept_note.elyx"), ("fill", "game/fill.ely"), ("cursors", "game/cursors.elyx"), ("pointer", "pointer.elyx"), ("motion", "motion.elyx"), ("children", "../tests/screens/children.elyx"), ("cards", "cards.elyx"), ("theme", "theme.elyx"), ("game_view", "game_view.elyx"), ("layout", "layout.elyx"), ("type", "type.elyx"), ("access", "access.elyx"), ("vector", "vector.elyx"), ("screens", "screens.elyx"), ("look", "look.elyx"), ("buttons", "buttons.elyx"), ("props", "props.elyx"), ("sheet", "sheet.elyx"), ("centred", "centred.elyx"), ("titled", "titled.elyx"), ("links", "links.elyx"), ("sections", "sections.elyx"), ("share_notes", "share_notes.elyx"), ("house_picture", "house_picture.elyx"), ("focus", "focus.elyx"), ("game_fill", "../tests/screens/game_fill.elyx"), ("measured", "measured.elyx"), ("section_paths", "section_paths.elyx"), ("game_clear", "../tests/screens/game_clear.elyx"), ("spans", "spans.elyx"), ("signup", "signup.elyx"), ("grown_panel", "../tests/screens/grown_panel.elyx"), ("game_pinned", "../tests/screens/game_pinned.elyx"), ("keyed_again", "keyed_again.elyx"), ("form_parts", "../tests/screens/form_parts.elyx"), ("roof", "game3d/roof.ely"), ("mesh_light", "game3d/mesh_light.ely"), ("name_entry", "game/name_entry.elyx"), ("chips", "../tests/screens/chips.elyx"), ("game_inspector", "../tests/screens/game_inspector.ely"), ("card_controls", "../tests/screens/card_controls.elyx")];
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
    remove_soon(&work);
    assert!(failures.is_empty(), "{}", failures.join("\n\n"));
}

/// A font file in the program's assets (here one macOS has, so the test
/// carries no font): the theme's headingFont and a Text's font load it, by
/// its file name, in Chrome. Skipped without Chrome, Node or that font.
#[test]
fn a_font_file_loads_in_the_browser() {
    let font = Path::new("/System/Library/Fonts/Supplemental/Chalkduster.ttf");
    let Some(chrome) = chrome() else { return };
    if !font.is_file() || Command::new("node").arg("--version").output().is_err() {
        eprintln!("no Chalkduster.ttf or node here; skipping the font file test");
        return;
    }
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let work = std::env::temp_dir().join(format!("ely-font-file-{}", std::process::id()));
    let src = work.join("src");
    std::fs::create_dir_all(src.join("assets/fonts")).unwrap();
    std::fs::copy(font, src.join("assets/fonts/Chalkduster.ttf")).unwrap();
    // A variable font (every weight in one file), where macOS has one.
    let variable = Path::new("/System/Library/Fonts/NewYork.ttf");
    let has_variable = variable.is_file() && std::fs::copy(variable, src.join("assets/fonts/NewYork.ttf")).is_ok();
    std::fs::write(
        src.join("app.elyx"),
        if has_variable {
            "theme { headingFont: \"assets/fonts/Chalkduster.ttf\" }\n\ncomponent App {\n    render {\n        <Column>\n            <Text font=\"heading\">\"Heading\"</Text>\n            <Text font=\"assets/fonts/Chalkduster.ttf\">\"By file\"</Text>\n            <Text font=\"assets/fonts/NewYork.ttf\" weight={700}>\"Variable\"</Text>\n        </Column>\n    }\n}\n"
        } else {
            "theme { headingFont: \"assets/fonts/Chalkduster.ttf\" }\n\ncomponent App {\n    render {\n        <Column>\n            <Text font=\"heading\">\"Heading\"</Text>\n            <Text font=\"assets/fonts/Chalkduster.ttf\">\"By file\"</Text>\n        </Column>\n    }\n}\n"
        },
    )
    .unwrap();
    let dir = work.join("page");
    let build = Command::new(env!("CARGO_BIN_EXE_elysium")).args(["build", "--target", "web"]).arg(src.join("app.elyx")).arg("-o").arg(&dir).output().unwrap();
    assert!(build.status.success(), "{}", String::from_utf8_lossy(&build.stderr));
    std::fs::copy(root.join("tests/web/harness.html"), dir.join("test.html")).unwrap();
    std::fs::write(
        dir.join("app.test.js"),
        r#"export default async (t) => {
  // The files are fetched, then loaded.
  for (let i = 0; i < 50 && [...document.fonts].filter((f) => f.status === "loaded").length < document.querySelectorAll("p").length - 1; i++) await new Promise((r) => setTimeout(r, 50));
  await document.fonts.ready;
  const named = (n) => [...document.fonts].filter((f) => f.family === n || f.family === '"' + n + '"');
  const faces = named("Chalkduster");
  t.eq(faces.length, 1, "one face for the file, however many views use it");
  t.eq(faces[0] && faces[0].status, "loaded", "the font file loaded");
  t.eq(faces[0] && faces[0].weight, "normal", "a font of one weight is that weight (the browser makes it bolder)");
  for (const p of document.querySelectorAll("p")) if (p.textContent !== "Variable") t.eq(getComputedStyle(p).fontFamily.startsWith("Chalkduster"), true, p.textContent + " is in it");
  const vf = named("NewYork");
  if (document.querySelectorAll("p").length > 2) t.eq(vf[0] && vf[0].weight + " " + vf[0].status, "1 1000 loaded", "a variable font covers every weight");
};
"#,
    )
    .unwrap();
    let port = serve(dir.clone());
    let out = Command::new("node").arg(root.join("tests/web/drive.mjs")).arg(&chrome).arg(format!("http://127.0.0.1:{}/test.html", port)).arg(work.join("profile")).output().unwrap();
    remove_soon(&work);
    assert_eq!(String::from_utf8_lossy(&out.stdout).trim(), "PASS");
}

/// The web build puts the app's first draw in index.html, where it lays out
/// exactly as the app's own draw then does (a splash doesn't move), and
/// leaves it out when that draw read the window's size.
#[test]
fn a_rebuilt_page_names_its_files_by_their_content() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let work = std::env::temp_dir().join(format!("ely-hashed-{}", std::process::id()));
    remove_soon(&work);
    std::fs::create_dir_all(work.join("assets")).unwrap();
    std::fs::copy(root.join("tests/screens/lazy_panel.elyx"), work.join("app.elyx")).unwrap();
    std::fs::write(work.join("assets/note.txt"), "one").unwrap();
    let build = || {
        let out = Command::new(env!("CARGO_BIN_EXE_elysium"))
            .args(["build", "--release", "--target", "web"])
            .arg(work.join("app.elyx"))
            .arg("-o")
            .arg(work.join("site"))
            .output()
            .unwrap();
        assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
        let html = std::fs::read_to_string(work.join("site/index.html")).unwrap();
        let app = std::fs::read_to_string(work.join("site/app.js")).unwrap();
        let script = html.split("src=\"./app.js?v=").nth(1).expect("app.js is named with its hash").split('"').next().unwrap().to_string();
        let lazy = app.split("lazy-Settings.js?v=").nth(1).expect("the lazy file is named with its hash").split('"').next().unwrap().to_string();
        let note = app.split("\"assets/note.txt\":\"").nth(1).expect("the asset's hash").split('"').next().unwrap().to_string();
        (script, lazy, note)
    };
    let (script, lazy, note) = build();
    assert_eq!(build(), (script.clone(), lazy.clone(), note.clone()), "the same files give the same names");
    std::fs::write(work.join("assets/note.txt"), "two").unwrap();
    let (script2, lazy2, note2) = build();
    assert_ne!(note, note2, "a changed asset has a new name");
    assert_ne!(script, script2, "and so does the app that names it");
    assert_eq!(lazy, lazy2, "an unchanged file keeps its name");
    remove_soon(&work);
}

#[test]
fn the_first_draw_loads_the_fonts_it_uses() {
    let font = Path::new("/System/Library/Fonts/NewYork.ttf");
    if !font.exists() || Command::new("node").arg("--version").output().is_err() {
        return;
    }
    let work = std::env::temp_dir().join(format!("ely-fonts-{}", std::process::id()));
    remove_soon(&work);
    std::fs::create_dir_all(work.join("assets/fonts")).unwrap();
    std::fs::copy(font, work.join("assets/fonts/NewYork.ttf")).unwrap();
    std::fs::copy("/System/Library/Fonts/Supplemental/Chalkduster.ttf", work.join("assets/fonts/Chalkduster.ttf")).ok();
    std::fs::write(
        work.join("app.elyx"),
        "theme { font: \"assets/fonts/NewYork.ttf\" }\n\ncomponent App {\n    render {\n        <Text weight={650}>\"Acme\"</Text>\n    }\n}\n",
    )
    .unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_elysium")).args(["build", "--target", "web"]).arg(work.join("app.elyx")).arg("-o").arg(work.join("site")).output().unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    let html = std::fs::read_to_string(work.join("site/index.html")).unwrap();
    assert!(html.contains("Acme"), "the first draw is in the page: {}", html);
    assert!(html.contains("<link rel=\"preload\" href=\"assets/fonts/NewYork.ttf?v="), "the theme's font is preloaded: {}", html);
    assert!(html.contains("font-family:\"NewYork\";src:url(\"assets/fonts/NewYork.ttf?v="), "and declared: {}", html);
    assert!(html.contains("font-weight:1 1000"), "a variable font for every weight: {}", html);
    assert!(!html.contains("Chalkduster.ttf"), "a font the draw doesn't use isn't loaded");
    remove_soon(&work);
}

#[test]
fn a_page_shows_its_first_draw_before_its_code() {
    let Some(chrome) = chrome() else { return };
    if Command::new("node").arg("--version").output().is_err() {
        return;
    }
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let work = std::env::temp_dir().join(format!("ely-first-draw-{}", std::process::id()));
    std::fs::create_dir_all(&work).unwrap();
    let build = |src: &Path, dir: &Path| {
        let out = Command::new(env!("CARGO_BIN_EXE_elysium")).args(["build", "--target", "web"]).arg(src).arg("-o").arg(dir).output().unwrap();
        assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
        std::fs::read_to_string(dir.join("index.html")).unwrap()
    };
    // A draw that depends on the window: the launch screen, not a guess.
    let sized = work.join("sized.elyx");
    std::fs::write(&sized, "component App {\n    render {\n        <Text>{\"Width \" + screen.width()}</Text>\n    }\n}\n").unwrap();
    let html = build(&sized, &work.join("sized"));
    assert!(html.contains("<div id=\"app\"></div>") && html.contains("<div id=\"ely-launch\""), "{}", html);
    // A debug build keeps its top-level variables through a reload (from
    // sessionStorage): that's the runtime's, not a read of the app's, so the
    // first draw stays (gap 106).
    let kept = work.join("kept.elyx");
    std::fs::write(&kept, "var visits = 0\n\ncomponent App {\n    render {\n        <Text>\"Welcome back\"</Text>\n    }\n}\n").unwrap();
    let html = build(&kept, &work.join("kept"));
    assert!(html.contains("Welcome back") && !html.contains("<div id=\"ely-launch\""), "{}", html);
    // The splash: in the page, and where the app draws it.
    let dir = work.join("page");
    let html = build(&root.join("examples/splash.elyx"), &dir);
    assert!(html.contains("Acme") && !html.contains("<div id=\"ely-launch\""), "{}", html);
    std::fs::copy(root.join("tests/web/harness.html"), dir.join("test.html")).unwrap();
    std::fs::write(
        dir.join("app.test.js"),
        r##"const rects = (doc) => [...doc.querySelectorAll("#app *")].map((e) => {
  const r = e.getBoundingClientRect();
  return e.tagName + " " + [r.x, r.y, r.width, r.height].map((n) => Math.round(n * 10) / 10).join(",");
});
export default async (t) => {
  await new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(r)));
  const live = rects(document);
  const html = (await (await fetch("index.html")).text()).replace(/<script[\s\S]*?<\/script>/g, "");
  const f = document.createElement("iframe");
  f.style.cssText = `position:fixed;left:0;top:0;width:${innerWidth}px;height:${innerHeight}px;border:0;opacity:0`;
  f.srcdoc = html;
  document.body.appendChild(f);
  await new Promise((r) => (f.onload = r));
  await new Promise((r) => setTimeout(r, 50));
  const pre = rects(f.contentDocument);
  f.remove();
  t.eq(pre.length, live.length, "the page holds the whole first draw");
  t.eq(pre.join(" | "), live.join(" | "), "each view is where the app draws it");
  t.eq(document.querySelectorAll("style[data-ely-pre]").length, 0, "the page's copy of the style goes");
};
"##,
    )
    .unwrap();
    let port = serve(dir.clone());
    let out = Command::new("node").arg(root.join("tests/web/drive.mjs")).arg(&chrome).arg(format!("http://127.0.0.1:{}/test.html", port)).arg(work.join("profile")).output().unwrap();
    remove_soon(&work);
    assert_eq!(String::from_utf8_lossy(&out.stdout).trim(), "PASS", "{}", String::from_utf8_lossy(&out.stderr));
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
    remove_soon(&work);
    let report = String::from_utf8_lossy(&out.stdout).trim().to_string();
    if report.contains("\"adapter\":false") {
        eprintln!("Chrome has no WebGPU adapter here; skipping the WebGPU test ({})", report);
        return;
    }
    assert!(report.contains("\"errors\":[]"), "{}", report);
    assert!(report.contains("\"pixels\":[[0,255,0],[231,76,60],[16,32,48],[16,32,48]]"), "{}", report);
}

/// elysium.json's ui.browser.paths: screens at real paths (/house/3) through
/// the history API, a section in the address's hash (/#plans), Links with
/// those hrefs, and the files a static host needs to serve any path.
#[test]
fn screens_at_real_paths() {
    let Some(chrome) = chrome() else { return };
    if Command::new("node").arg("--version").output().is_err() {
        return;
    }
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let work = std::env::temp_dir().join(format!("ely-paths-{}", std::process::id()));
    remove_soon(&work);
    std::fs::create_dir_all(&work).unwrap();
    std::fs::write(work.join("elysium.json"), "{\"name\": \"paths\", \"version\": \"0.1.0\", \"ui\": {\"browser\": {\"paths\": true}}}\n").unwrap();
    std::fs::write(
        work.join("app.elyx"),
        r##"component App {
    render {
        <Column spacing={24}>
            <Link to="/house/3">"Oak Lane"</Link>
            <Link to="/#plans">"Plans"</Link>
            <Text>{"At " + nav.path() + " " + (nav.section() ?? "-")}</Text>
            <Column anchor="plans" minHeight={900}>
                <Text>"Plans"</Text>
            </Column>
            <Column minHeight={900}>
                <Text>"End"</Text>
            </Column>
        </Column>
    }
}
"##,
    )
    .unwrap();
    let dir = work.join("site");
    let build = Command::new(env!("CARGO_BIN_EXE_elysium")).args(["build", "--target", "web"]).arg(work.join("app.elyx")).arg("-o").arg(&dir).output().unwrap();
    assert!(build.status.success(), "{}", String::from_utf8_lossy(&build.stderr));
    let index = std::fs::read_to_string(dir.join("index.html")).unwrap();
    assert!(index.contains("<base href=\"/\">") && index.contains("name=\"ely-paths\""), "{}", index);
    assert_eq!(std::fs::read_to_string(dir.join("404.html")).unwrap(), index, "404.html is the page");
    assert!(std::fs::read_to_string(dir.join("_redirects")).unwrap().contains("/index.html  200"));
    // The harness, opened at /house/3 as the page would be.
    let harness = std::fs::read_to_string(root.join("tests/web/harness.html")).unwrap();
    let harness = harness.replacen("<head>", "<head><base href=\"/\"><meta name=\"ely-paths\" content=\"1\">", 1);
    std::fs::write(dir.join("test.html"), harness).unwrap();
    std::fs::write(
        dir.join("app.test.js"),
        r##"export const address = "/house/3";
const wait = (ms) => new Promise((r) => setTimeout(r, ms));
export default async (t) => {
  const at = () => t.texts().find((s) => s.startsWith("At "));
  t.eq(at(), "At /house/3 -", "the path is the address's own");
  const links = [...document.querySelectorAll("a.ely-link")];
  t.eq(links.map((a) => a.getAttribute("href")), ["/house/3", "/#plans"], "real hrefs");
  links[1].click();
  await wait(900);
  t.eq([location.pathname, location.hash], ["/", "#plans"], "a section is the hash");
  t.eq(at(), "At / plans", "nav.section()");
  t.eq(Math.round(document.querySelector('[data-ely-anchor="plans"]').getBoundingClientRect().top), 0, "scrolled to it");
  history.back();
  await wait(300);
  t.eq(at(), "At /house/3 -", "Back");
};
"##,
    )
    .unwrap();
    let port = serve(dir.clone());
    let out = Command::new("node").arg(root.join("tests/web/drive.mjs")).arg(&chrome).arg(format!("http://127.0.0.1:{}/test.html", port)).arg(work.join("profile")).output().unwrap();
    assert_eq!(String::from_utf8_lossy(&out.stdout).trim(), "PASS");

    // `--hash` builds the same project with screens in the hash instead.
    let hashed = work.join("hashed");
    let build = Command::new(env!("CARGO_BIN_EXE_elysium")).args(["build", "--target", "web", "--hash"]).arg(work.join("app.elyx")).arg("-o").arg(&hashed).output().unwrap();
    assert!(build.status.success(), "{}", String::from_utf8_lossy(&build.stderr));
    assert!(!std::fs::read_to_string(hashed.join("index.html")).unwrap().contains("ely-paths") && !hashed.join("404.html").exists(), "--hash: no real paths");

    // `--base /docs/`: served from a folder, its screens' paths under it.
    let sub = work.join("sub");
    let build = Command::new(env!("CARGO_BIN_EXE_elysium")).args(["build", "--target", "web", "--paths", "--base", "/docs/"]).arg(work.join("app.elyx")).arg("-o").arg(&sub).output().unwrap();
    assert!(build.status.success(), "{}", String::from_utf8_lossy(&build.stderr));
    let index = std::fs::read_to_string(sub.join("index.html")).unwrap();
    assert!(index.contains("<base href=\"/docs/\">") && index.contains("content=\"/docs/\""), "{}", index);
    assert_eq!(std::fs::read_to_string(sub.join("_redirects")).unwrap(), "/docs/*  /docs/index.html  200\n");
    let site = work.join("site2");
    std::fs::create_dir_all(&site).unwrap();
    std::fs::rename(&sub, site.join("docs")).unwrap();
    let harness = std::fs::read_to_string(root.join("tests/web/harness.html")).unwrap();
    let harness = harness.replacen("<head>", "<head><base href=\"/docs/\"><meta name=\"ely-paths\" content=\"/docs/\">", 1);
    std::fs::write(site.join("docs/test.html"), harness).unwrap();
    std::fs::write(
        site.join("docs/app.test.js"),
        r##"export const address = "/docs/house/3";
export default async (t) => {
  t.eq(t.texts().find((s) => s.startsWith("At ")), "At /house/3 -", "the path under the folder");
  t.eq([...document.querySelectorAll("a.ely-link")].map((a) => a.getAttribute("href")), ["/docs/house/3", "/docs/#plans"], "hrefs in the folder");
};
"##,
    )
    .unwrap();
    let port = serve(site.clone());
    let out = Command::new("node").arg(root.join("tests/web/drive.mjs")).arg(&chrome).arg(format!("http://127.0.0.1:{}/docs/test.html", port)).arg(work.join("profile2")).output().unwrap();
    remove_soon(&work);
    assert_eq!(String::from_utf8_lossy(&out.stdout).trim(), "PASS", "{}", String::from_utf8_lossy(&out.stderr));
}

/// Remove a test's folder, trying again for a moment while Chrome, just
/// stopped, finishes writing its profile there.
fn remove_soon(dir: &Path) {
    for _ in 0..20 {
        if std::fs::remove_dir_all(dir).is_ok() || !dir.exists() {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(250));
    }
}
