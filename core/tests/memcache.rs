//! The memcache client (over `tcp`) against a small memcached of the
//! test's own (tests/memcache/server.js), the same answers on every target.

use std::io::{BufRead, BufReader};
use std::process::{Command, Stdio};

fn have(cmd: &str) -> bool {
    Command::new(cmd).arg("--version").output().is_ok()
}

#[test]
fn the_memcache_client_gives_the_same_answers_on_every_target() {
    if !have("node") {
        eprintln!("node isn't installed; skipping");
        return;
    }
    let root = env!("CARGO_MANIFEST_DIR");
    let mut server = Command::new("node").arg("tests/memcache/server.js").current_dir(root).stdout(Stdio::piped()).spawn().unwrap();
    let mut port = String::new();
    BufReader::new(server.stdout.take().unwrap()).read_line(&mut port).unwrap();
    let address = format!("127.0.0.1:{}", port.trim());
    let want = std::fs::read_to_string(format!("{}/tests/memcache/client.out", root)).unwrap();
    let mut targets = vec!["js"];
    if have("cargo") {
        targets.push("native");
    }
    if have("dart") {
        targets.push("dart");
    }
    let mut failures = Vec::new();
    for t in targets {
        let out = Command::new(env!("CARGO_BIN_EXE_elysium"))
            .args(["run", "--target", t, "tests/memcache/client.ely"])
            .env("MEMCACHED", &address)
            .current_dir(root)
            .output()
            .unwrap();
        let got = String::from_utf8_lossy(&out.stdout).to_string();
        if got != want {
            failures.push(format!("--target {}:\n{}\n{}", t, got, String::from_utf8_lossy(&out.stderr)));
        }
    }
    let _ = server.kill();
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}
