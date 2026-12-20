//! Phase 8 (decision 23): the native backend (Elysium → Rust → cargo) runs
//! every example with the same output and exit code as the JavaScript
//! backend. It uses `tests/js_expected/<name>.out`, unless
//! `tests/native_expected/<name>.out` exists (for examples whose output
//! names the target). Its specs pass too.
//! Skipped (with a note) where cargo isn't installed.

use std::path::Path;
use std::process::Command;

fn have_cargo() -> bool {
    Command::new("cargo").arg("--version").output().is_ok()
}

#[test]
fn examples_run_natively_with_the_same_output() {
    if !have_cargo() {
        eprintln!("cargo isn't installed; skipping the native backend test");
        return;
    }
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let expected_dir = root.join("tests/js_expected");
    let work = std::env::temp_dir().join(format!("ely-native-test-{}", std::process::id()));
    std::fs::create_dir_all(&work).unwrap();
    let mut files: Vec<_> = std::fs::read_dir(&expected_dir)
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| p.extension().map_or(false, |e| e == "out"))
        .collect();
    files.sort();
    assert!(!files.is_empty());
    let mut failures = Vec::new();
    for out_file in files {
        let name = out_file.file_stem().unwrap().to_string_lossy().to_string();
        let example = root.join("examples").join(format!("{}.ely", name));
        let own = root.join("tests/native_expected").join(format!("{}.out", name));
        let expected = std::fs::read_to_string(if own.exists() { &own } else { &out_file }).unwrap();
        let expected_code: i32 = std::fs::read_to_string(expected_dir.join(format!("{}.exit", name)))
            .map(|s| s.trim().parse().unwrap())
            .unwrap_or(0);
        let run = Command::new(env!("CARGO_BIN_EXE_elysium"))
            .args(["run", "--target", "native"])
            .arg(&example)
            .current_dir(&work)
            .output()
            .expect("run elysium");
        let stdout = String::from_utf8_lossy(&run.stdout);
        let code = run.status.code().unwrap_or(-1);
        if stdout.trim_end() != expected.trim_end() || code != expected_code {
            failures.push(format!(
                "{}: exit {} (expected {})\n--- got\n{}\n--- expected\n{}\n--- stderr\n{}",
                name,
                code,
                expected_code,
                stdout,
                expected,
                String::from_utf8_lossy(&run.stderr)
            ));
        }
    }
    let _ = std::fs::remove_dir_all(&work);
    assert!(failures.is_empty(), "\n{}", failures.join("\n\n"));
}

#[test]
fn specs_pass_natively() {
    if !have_cargo() {
        return;
    }
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    for name in ["spec_example", "spec_simple", "spec_keywords", "import_as_spec", "todo_question", "todo_app"] {
        let run = Command::new(env!("CARGO_BIN_EXE_elysium"))
            .args(["test", "--target", "native"])
            .arg(root.join("examples").join(format!("{}.ely", name)))
            .output()
            .expect("run elysium test");
        let out = String::from_utf8_lossy(&run.stdout);
        assert!(run.status.success() && out.contains("ALL TESTS PASSED"), "{}:\n{}\n{}", name, out, String::from_utf8_lossy(&run.stderr));
    }
}

/// Decision 24: a core module built as a library is called from Dart
/// through dart:ffi, with floats, lists, text and errors crossing.
#[test]
fn core_module_is_called_from_dart() {
    if !have_cargo() || Command::new("dart").arg("--version").output().is_err() {
        return;
    }
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let work = std::env::temp_dir().join(format!("ely-core-lib-{}", std::process::id()));
    let build = Command::new(env!("CARGO_BIN_EXE_elysium"))
        .args(["build", "--target", "lib"])
        .arg(root.join("examples/shop/pricing.ely"))
        .arg("-o")
        .arg(&work)
        .output()
        .unwrap();
    assert!(build.status.success(), "{}", String::from_utf8_lossy(&build.stderr));
    std::fs::write(
        work.join("main.dart"),
        "import 'core_pricing.dart' as pricing;\n\
         void main() {\n\
           print(pricing.call('total', [[4.99, 9.98], 10]));\n\
           print(pricing.call('slug', ['Arion HUD Pro!']));\n\
           try { pricing.call('unused', []); } catch (e) { print('error: $e'); }\n\
         }\n",
    )
    .unwrap();
    let run = Command::new("dart").args(["run", "main.dart"]).current_dir(&work).output().unwrap();
    let out = String::from_utf8_lossy(&run.stdout).to_string();
    let _ = std::fs::remove_dir_all(&work);
    assert_eq!(out, "16.47\narion-hud-pro\nerror: this core module has no function `unused`\n", "{}", String::from_utf8_lossy(&run.stderr));
}

/// Only data crosses into a core module: a class in a signature is an error.
#[test]
fn core_module_signatures_carry_only_data() {
    let dir = std::env::temp_dir().join(format!("ely-core-bad-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("bad.ely");
    std::fs::write(&file, "class Cart {\n    let total: Float\n}\n\nfunc price(c: Cart) -> Float {\n    c.total\n}\n").unwrap();
    let build = Command::new(env!("CARGO_BIN_EXE_elysium")).args(["build", "--target", "lib"]).arg(&file).output().unwrap();
    let err = String::from_utf8_lossy(&build.stderr).to_string();
    let _ = std::fs::remove_dir_all(&dir);
    assert!(!build.status.success());
    assert!(err.contains("`price` is called from the app, so only data can cross") && err.contains("`Cart`"), "{}", err);
}

/// Decision 24: the same core module, as WebAssembly, called from JavaScript
/// (Node here; the browser loads it the same way). Skipped when the
/// wasm32 Rust target or Node isn't installed.
#[test]
fn core_module_runs_as_wasm() {
    let targets = Command::new("rustup").args(["target", "list", "--installed"]).output();
    let has_wasm = targets.map(|o| String::from_utf8_lossy(&o.stdout).contains("wasm32-unknown-unknown")).unwrap_or(false);
    if !has_wasm || Command::new("node").arg("--version").output().is_err() {
        eprintln!("wasm32-unknown-unknown or node isn't installed; skipping the wasm test");
        return;
    }
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let work = std::env::temp_dir().join(format!("ely-core-wasm-{}", std::process::id()));
    let build = Command::new(env!("CARGO_BIN_EXE_elysium"))
        .args(["build", "--target", "wasm32"])
        .arg(root.join("examples/shop/pricing.ely"))
        .arg("-o")
        .arg(&work)
        .output()
        .unwrap();
    assert!(build.status.success(), "{}", String::from_utf8_lossy(&build.stderr));
    std::fs::write(
        work.join("t.mjs"),
        "import { readFileSync } from 'node:fs';\n\
         import { load, total, slug, call } from './pricing.js';\n\
         await load(readFileSync(new URL('./pricing.wasm', import.meta.url)));\n\
         console.log(total([4.99, 9.98], 10));\n\
         console.log(slug('Arion HUD Pro!'));\n\
         try { call('unused', []); } catch (e) { console.log('error: ' + e.message); }\n",
    )
    .unwrap();
    let run = Command::new("node").arg("t.mjs").current_dir(&work).output().unwrap();
    let out = String::from_utf8_lossy(&run.stdout).to_string();
    let _ = std::fs::remove_dir_all(&work);
    assert_eq!(out, "16.47\narion-hud-pro\nerror: this core module has no function `unused`\n", "{}", String::from_utf8_lossy(&run.stderr));
}
