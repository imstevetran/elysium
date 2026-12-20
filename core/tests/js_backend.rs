//! Phase 6: the JavaScript backend runs the examples with the output they
//! promise. Each `tests/js_expected/<name>.out` holds the expected stdout of
//! `examples/<name>.ely`; `<name>.exit` holds the exit code when it isn't 0.
//! Skipped (with a note) where Node.js isn't installed.

use std::path::Path;
use std::process::Command;

#[test]
fn examples_run_on_node_with_expected_output() {
    if Command::new("node").arg("--version").output().is_err() {
        eprintln!("node isn't installed; skipping the JavaScript backend test");
        return;
    }
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let expected_dir = root.join("tests/js_expected");
    let work = std::env::temp_dir().join(format!("ely-js-test-{}", std::process::id()));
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
        let expected = std::fs::read_to_string(&out_file).unwrap();
        let expected_code: i32 = std::fs::read_to_string(expected_dir.join(format!("{}.exit", name)))
            .map(|s| s.trim().parse().unwrap())
            .unwrap_or(0);
        let run = Command::new(env!("CARGO_BIN_EXE_elysium"))
            .args(["run", "--target", "js"])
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
