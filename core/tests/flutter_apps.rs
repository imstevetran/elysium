//! Phase 7: example apps build into Flutter projects that pass `flutter
//! analyze` and the widget tests in `tests/flutter/<app>_*test.dart`
//! (tapping, typing, and time travel). Skipped (with a note) where Flutter
//! isn't installed.

use std::path::Path;
use std::process::Command;

fn flutter(dir: &Path, args: &[&str]) -> (bool, String) {
    let out = Command::new("flutter").args(args).current_dir(dir).output().expect("flutter runs");
    let text = format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
    (out.status.success(), text)
}

/// Phase 7b: the changes a recording build prints, kept the way
/// `elysium run --record` keeps them, make a file that a test replays.
fn record_and_replay(dir: &Path) -> Result<(), String> {
    let (ok, text) = flutter(dir, &["test", "--dart-define=ELYSIUM_RECORD=true", "test/todo_app_record_test.dart"]);
    if !ok {
        return Err(text);
    }
    let mut session = elysium::driver::record::Session::default();
    for line in text.lines() {
        session.line(line);
    }
    if session.len() != 3 {
        return Err(format!("recorded {} changes, not 3:\n{}\n{}", session.len(), session.json(), text));
    }
    let file = dir.join("session.json");
    std::fs::write(&file, session.json()).unwrap();
    let define = format!("--dart-define=ELYSIUM_SESSION={}", file.display());
    let (ok, text) = flutter(dir, &["test", &define, "test/todo_app_session_file_test.dart"]);
    if !ok || !text.contains("All tests passed") {
        return Err(text);
    }
    Ok(())
}

#[test]
fn example_apps_pass_analyze_and_widget_tests() {
    if Command::new("flutter").arg("--version").output().is_err() {
        eprintln!("flutter isn't installed; skipping the Flutter app test");
        return;
    }
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let work = std::env::temp_dir().join(format!("ely-flutter-test-{}", std::process::id()));
    std::fs::create_dir_all(&work).unwrap();
    let mut failures = Vec::new();
    // `shop` has a core module (decision 24): its build hook compiles Rust.
    for (app, source) in [("todo_app", "todo_app.elyx"), ("counter", "counter.elyx"), ("shop", "shop/app.elyx"), ("paddle", "game/paddle.ely"), ("rocket", "game/rocket.ely"), ("fingers", "game/fingers.ely"), ("menu", "game/menu.elyx"), ("cubes", "game3d/cubes.ely"), ("arm", "game3d/arm.ely"), ("lights", "game3d/lights.ely"), ("lamp", "game3d/lamp.ely"), ("morph", "game3d/morph.ely"), ("roof", "game3d/roof.ely"), ("movie", "game/movie.ely"), ("starminer", "starminer/starminer.ely"), ("sprites", "sprites/sprites.ely"), ("lazy_panel", "../tests/screens/lazy_panel.elyx"), ("long_list", "../tests/screens/long_list.elyx"), ("kept_note", "kept_note.elyx"), ("children", "../tests/screens/children.elyx"), ("theme", "theme.elyx"), ("themed_menu", "game/themed_menu.elyx"), ("game_view", "game_view.elyx"), ("layout", "layout.elyx"), ("name_entry", "game/name_entry.elyx")] {
        let dir = work.join(app);
        let build = Command::new(env!("CARGO_BIN_EXE_elysium"))
            .args(["build", "--target", "flutter"])
            .arg(root.join("examples").join(source))
            .arg("-o")
            .arg(&dir)
            .output()
            .unwrap();
        if !build.status.success() {
            failures.push(format!("{}: build failed\n{}", app, String::from_utf8_lossy(&build.stderr)));
            continue;
        }
        std::fs::create_dir_all(dir.join("test")).unwrap();
        for entry in std::fs::read_dir(root.join("tests/flutter")).unwrap() {
            let path = entry.unwrap().path();
            let file = path.file_name().unwrap().to_string_lossy().to_string();
            if file.starts_with(&format!("{}_", app)) {
                std::fs::copy(&path, dir.join("test").join(&file)).unwrap();
            }
        }
        let (ok, text) = flutter(&dir, &["pub", "get", "--offline"]);
        if !ok {
            let (ok2, text2) = flutter(&dir, &["pub", "get"]);
            if !ok2 {
                failures.push(format!("{}: pub get failed\n{}\n{}", app, text, text2));
                continue;
            }
        }
        let (_, text) = flutter(&dir, &["analyze"]);
        if !text.contains("No issues found") {
            failures.push(format!("{}: flutter analyze\n{}", app, text));
        }
        let (ok, text) = flutter(&dir, &["test"]);
        if !ok {
            failures.push(format!("{}: flutter test\n{}", app, text));
        }
        if app == "todo_app" {
            if let Err(e) = record_and_replay(&dir) {
                failures.push(format!("todo_app: --record\n{}", e));
            }
        }
    }
    let _ = std::fs::remove_dir_all(&work);
    assert!(failures.is_empty(), "{}", failures.join("\n\n"));
}
