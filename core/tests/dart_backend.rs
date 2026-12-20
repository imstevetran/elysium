//! Phase 7: the Dart backend runs every example with the same output as the
//! JavaScript backend (decision 7: same meaning on every target). It uses
//! `tests/js_expected/<name>.out`, unless `tests/dart_expected/<name>.out`
//! exists (for examples whose output names the target).
//! Skipped (with a note) where the Dart SDK isn't installed.

use std::path::Path;
use std::process::Command;

#[test]
fn examples_run_on_dart_with_the_same_output() {
    if Command::new("dart").arg("--version").output().is_err() {
        eprintln!("dart isn't installed; skipping the Dart backend test");
        return;
    }
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let expected_dir = root.join("tests/js_expected");
    let work = std::env::temp_dir().join(format!("ely-dart-test-{}", std::process::id()));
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
        // An app may be written with tags (`.elyx`).
        let example = root.join("examples").join(format!("{}.ely", name));
        let example = if example.exists() { example } else { example.with_extension("elyx") };
        let own = root.join("tests/dart_expected").join(format!("{}.out", name));
        let expected = std::fs::read_to_string(if own.exists() { &own } else { &out_file }).unwrap();
        let expected_code: i32 = std::fs::read_to_string(expected_dir.join(format!("{}.exit", name)))
            .map(|s| s.trim().parse().unwrap())
            .unwrap_or(0);
        let run = Command::new(env!("CARGO_BIN_EXE_elysium"))
            .args(["run", "--target", "dart"])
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
