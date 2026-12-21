//! A compile error says where it is: the file (an imported one too), line
//! and column, and the line with the spot marked.

use std::path::Path;
use std::process::Command;

#[test]
fn an_error_names_its_file_and_line() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/errors");
    let out = Command::new(env!("CARGO_BIN_EXE_elysium")).args(["check", "main.ely"]).current_dir(&dir).output().unwrap();
    assert!(!out.status.success());
    assert_eq!(
        String::from_utf8_lossy(&out.stderr),
        "Error: type mismatch in let 'x': type mismatch: expected String, got Int\n  --> lib.ely:2:5\n  |\n2 |     let x: String = n\n  |     ^^^^^^^^^^^^^^^^^\n"
    );
}

/// In `.elyx` markup too: a handler's statements are where they're written.
#[test]
fn an_error_in_markup_names_its_line() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/errors");
    let out = Command::new(env!("CARGO_BIN_EXE_elysium")).args(["check", "markup.elyx"]).current_dir(&dir).output().unwrap();
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(err.contains("  --> markup.elyx:9:17\n  |\n9 |                 let s: String = count\n"), "{}", err);
}
