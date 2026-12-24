//! docs/COMPAT.md is what `elysium compat --markdown` writes, and the
//! runtimes have every function of each module the page says works there:
//! the JavaScript runtime for web pages and Node, the Dart one for Flutter.

use std::collections::BTreeMap;
use std::path::Path;
use std::process::Command;

fn elysium(args: &[&str]) -> String {
    let out = Command::new(env!("CARGO_BIN_EXE_elysium")).args(args).output().unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    String::from_utf8_lossy(&out.stdout).to_string()
}

#[test]
fn the_page_is_current() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let page = root.join("docs/COMPAT.md");
    let made = elysium(&["compat", "--markdown"]);
    if std::env::var("ELY_UPDATE_COMPAT").is_ok() {
        std::fs::write(&page, &made).unwrap();
    }
    let kept = std::fs::read_to_string(&page).unwrap_or_default().replace("\r\n", "\n");
    assert!(kept == made, "docs/COMPAT.md is out of date: run `ELY_UPDATE_COMPAT=1 cargo test --test compat`");
}

/// Each module's level on a platform, from the table the command prints.
fn levels() -> BTreeMap<(String, String), String> {
    let mut out = BTreeMap::new();
    for line in elysium(&["compat"]).lines() {
        let mut words = line.split_whitespace();
        let Some(module) = words.next() else { continue };
        let rest: Vec<&str> = words.collect();
        for pair in rest.chunks(2) {
            if let [p, l] = pair {
                out.insert((module.to_string(), p.to_string()), l.to_string());
            }
        }
    }
    out
}

/// The functions the standard library lists for each module (`elysium
/// docs`-free: read off the checker's table through a program).
fn listed() -> BTreeMap<String, Vec<String>> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let text = std::fs::read_to_string(root.join("src/middle/stdlib.rs")).unwrap();
    let mut out: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for line in text.lines() {
        let l = line.trim_start();
        if let Some(rest) = l.strip_prefix("(\"") {
            let parts: Vec<&str> = rest.splitn(4, '"').collect();
            if parts.len() >= 3 && parts[1] == ", " {
                let (m, f) = (parts[0], parts[2]);
                if m.chars().all(|c| c.is_ascii_lowercase()) && f.chars().all(|c| c.is_ascii_alphanumeric()) {
                    out.entry(m.to_string()).or_default().push(f.to_string());
                }
            }
        }
    }
    out
}

fn check(runtime: &BTreeMap<String, Vec<String>>, platform: &str, levels: &BTreeMap<(String, String), String>, allowed: &[&str]) {
    let mut missing = Vec::new();
    for (m, fs) in listed() {
        let level = levels.get(&(m.clone(), platform.to_string())).map(String::as_str).unwrap_or("no");
        if level == "no" {
            continue;
        }
        for f in fs {
            let name = format!("{}.{}", m, f);
            if !runtime.get(&m).is_some_and(|have| have.contains(&f)) && !allowed.contains(&name.as_str()) {
                missing.push(name);
            }
        }
    }
    assert!(missing.is_empty(), "docs/COMPAT.md says these work on {}, but its runtime doesn't have them: {:?}", platform, missing);
}

#[test]
fn the_javascript_runtime_has_what_the_page_promises() {
    if Command::new("node").arg("--version").output().is_err() {
        return;
    }
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let out = Command::new("node").arg(root.join("tests/compat/js_modules.js")).arg(root.join("src/backend/js_runtime.js")).output().unwrap();
    let runtime: BTreeMap<String, Vec<String>> = serde_json::from_slice(&out.stdout).unwrap();
    let levels = levels();
    check(&runtime, "web", &levels, &[]);
    check(&runtime, "node", &levels, &[]);
}

#[test]
fn the_dart_runtime_has_what_the_page_promises() {
    if Command::new("dart").arg("--version").output().is_err() {
        return;
    }
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let dir = std::env::temp_dir().join(format!("ely-compat-dart-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::copy(root.join("src/backend/dart_runtime.dart"), dir.join("elysium_rt.dart")).unwrap();
    std::fs::copy(root.join("tests/compat/dart_modules.dart"), dir.join("probe.dart")).unwrap();
    let out = Command::new("dart").args(["run"]).arg(dir.join("probe.dart")).output().unwrap();
    let _ = std::fs::remove_dir_all(&dir);
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    let runtime: BTreeMap<String, Vec<String>> = serde_json::from_slice(&out.stdout).unwrap();
    // The page names this limit on Flutter.
    check(&runtime, "flutter", &levels(), &["string.match"]);
}
