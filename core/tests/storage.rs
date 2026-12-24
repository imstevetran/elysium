//! `storage` keeps its texts between runs, and the programs a computer runs
//! (Node, native, Dart) share one file in the app's data folder.

use std::path::Path;
use std::process::Command;

fn have(tool: &str) -> bool {
    Command::new(tool).arg("--version").output().is_ok()
}

fn visit(target: &str, data: &Path) -> String {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let out = Command::new(env!("CARGO_BIN_EXE_elysium"))
        .args(["run", "--target", target])
        .arg(root.join("tests/storage/visits.ely"))
        .env("ELYSIUM_DATA_DIR", data)
        .output()
        .unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    String::from_utf8_lossy(&out.stdout).trim().to_string()
}

#[test]
fn storage_survives_a_restart_and_is_shared_by_the_targets() {
    let data = std::env::temp_dir().join(format!("ely-storage-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&data);
    let mut targets = vec![];
    if have("node") {
        targets.push("js");
    }
    if have("cargo") {
        targets.push("native");
    }
    if have("dart") {
        targets.push("dart");
    }
    let mut n = 0;
    for t in &targets {
        for _ in 0..2 {
            n += 1;
            assert_eq!(visit(t, &data), format!("visit {}", n), "on {}", t);
        }
    }
    if n > 0 {
        let kept = std::fs::read_to_string(data.join("storage.json")).unwrap();
        assert!(kept.contains("\"visits\"") && kept.contains(&format!("\"{}\"", n)), "{}", kept);
    }
    let _ = std::fs::remove_dir_all(&data);
}
