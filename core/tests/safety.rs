//! Phase 5 "safe by construction": every program in tests/reject must be
//! rejected by `elysium check` with the message named on its first line
//! (`// expect-error: ...`), and every program in tests/accept must pass.

use std::path::Path;
use std::process::Command;

fn check(path: &Path) -> (bool, String) {
    let out = Command::new(env!("CARGO_BIN_EXE_elysium"))
        .arg("check")
        .arg(path)
        .output()
        .expect("run elysium check");
    let text = format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    (out.status.success(), text)
}

fn programs(dir: &str) -> Vec<std::path::PathBuf> {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests").join(dir);
    let mut files: Vec<_> = std::fs::read_dir(&dir)
        .expect("read test dir")
        .map(|e| e.unwrap().path())
        .filter(|p| p.extension().map_or(false, |e| e == "ely" || e == "elyx"))
        .collect();
    files.sort();
    assert!(!files.is_empty(), "no programs in {}", dir.display());
    files
}

#[test]
fn rejected_programs_fail_with_their_message() {
    let mut failures = Vec::new();
    for path in programs("reject") {
        let src = std::fs::read_to_string(&path).unwrap();
        let expected = src
            .lines()
            .next()
            .and_then(|l| l.strip_prefix("// expect-error: "))
            .unwrap_or_else(|| panic!("{} needs a `// expect-error:` first line", path.display()))
            .trim()
            .to_string();
        let (ok, text) = check(&path);
        if ok || !text.contains(&expected) {
            failures.push(format!("{}: expected an error containing {:?}, got: {}", path.display(), expected, text.trim()));
        }
    }
    assert!(failures.is_empty(), "\n{}", failures.join("\n"));
}

#[test]
fn accepted_programs_pass() {
    let mut failures = Vec::new();
    for path in programs("accept") {
        let (ok, text) = check(&path);
        if !ok {
            failures.push(format!("{}: {}", path.display(), text.trim()));
        }
    }
    assert!(failures.is_empty(), "\n{}", failures.join("\n"));
}
