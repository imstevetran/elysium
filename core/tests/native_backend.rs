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
