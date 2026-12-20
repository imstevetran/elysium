//! Phase 13: a JavaScript package ported with `elysium port` passes its own
//! tests, with no edits by hand, on every target. `tests/porter/<name>` holds
//! the package as published (with its tests and license).

use std::path::Path;
use std::process::Command;

fn has(tool: &str) -> bool {
    Command::new(tool).arg("--version").output().is_ok_and(|o| o.status.success())
}

/// Port `tests/porter/<name>` and run its tests on each target that's installed.
fn port_and_test(name: &str, tests: usize) {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let work = std::env::temp_dir().join(format!("ely-port-{}-{}", name, std::process::id()));
    let elysium = env!("CARGO_BIN_EXE_elysium");
    let out = Command::new(elysium).arg("port").arg(root.join("tests/porter").join(name)).arg("-o").arg(&work).output().unwrap();
    assert!(out.status.success(), "the port failed:\n{}", String::from_utf8_lossy(&out.stderr));
    let test_file = work.join(format!("{}_test.ely", name));
    assert!(test_file.is_file(), "the tests were ported");

    let mut targets = vec!["native"];
    if has("node") {
        targets.push("js");
    }
    if has("dart") {
        targets.push("dart");
    }
    for target in targets {
        let run = Command::new(elysium).args(["test", "--target", target]).arg(&test_file).output().unwrap();
        let text = String::from_utf8_lossy(&run.stdout).to_string() + &String::from_utf8_lossy(&run.stderr);
        assert!(run.status.success(), "{}'s tests failed on {}:\n{}", name, target, text);
        assert!(text.contains(&format!("{} passed, 0 failed", tests)), "{} on {}:\n{}", name, target, text);
    }
    let _ = std::fs::remove_dir_all(&work);
}

#[test]
fn ms_passes_its_own_tests() {
    port_and_test("ms", 49);
}
