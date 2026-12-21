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

/// A markup attribute that doesn't parse names its place.
#[test]
fn an_attribute_that_does_not_parse_names_its_line() {
    let dir = std::env::temp_dir().join(format!("ely-attr-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("bad.elyx"), "component App {\n    render {\n        <Text size={1 +}>hi</Text>\n    }\n}\n").unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_elysium")).args(["check", "bad.elyx"]).current_dir(&dir).output().unwrap();
    let err = String::from_utf8_lossy(&out.stderr).to_string();
    let _ = std::fs::remove_dir_all(&dir);
    assert!(err.contains("  --> bad.elyx:3:21\n"), "{}", err);
}
