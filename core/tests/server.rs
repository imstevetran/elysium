//! `server.listen` serves real HTTP on every target: the example service
//! runs on Node, natively and on Dart (where they're on this computer), and
//! each one answers the same requests with the same replies.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpStream;
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::time::Duration;

fn have(tool: &str) -> bool {
    Command::new(tool).arg("--version").output().is_ok()
}

/// Start the example on a free port; the port it printed.
fn start(target: &str) -> (Child, u16) {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_elysium"));
    cmd.args(["run", "--target", target])
        .arg(root.join("examples/server/api.ely"))
        .env("PORT", "0")
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    // Its own process group, so stopping it stops what `elysium run` started.
    #[cfg(unix)]
    std::os::unix::process::CommandExt::process_group(&mut cmd, 0);
    let mut child = cmd.spawn().unwrap();
    let out = child.stdout.take().unwrap();
    let mut lines = BufReader::new(out).lines();
    let port = loop {
        match lines.next() {
            Some(Ok(line)) => {
                if let Some(p) = line.strip_prefix("Listening on http://localhost:") {
                    break p.trim().parse().unwrap();
                }
            }
            _ => {
                let mut err = String::new();
                let _ = child.stderr.take().unwrap().read_to_string(&mut err);
                stop(&mut child);
                panic!("the {} server didn't start: {}", target, err);
            }
        }
    };
    (child, port)
}

/// Stop the server and everything `elysium run` started for it.
fn stop(child: &mut Child) {
    #[cfg(unix)]
    let _ = Command::new("kill").args(["-TERM", &format!("-{}", child.id())]).status();
    #[cfg(windows)]
    let _ = Command::new("taskkill").args(["/T", "/F", "/PID", &child.id().to_string()]).output();
    let _ = child.kill();
    let _ = child.wait();
}

/// One request: (status, content-type, body).
fn ask(port: u16, method: &str, path: &str, body: &str) -> (u16, String, String) {
    let mut s = TcpStream::connect(("127.0.0.1", port)).unwrap();
    s.set_read_timeout(Some(Duration::from_secs(20))).unwrap();
    write!(s, "{} {} HTTP/1.1\r\nhost: localhost\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{}", method, path, body.len(), body).unwrap();
    let mut text = String::new();
    s.read_to_string(&mut text).unwrap();
    let (head, body) = text.split_once("\r\n\r\n").unwrap_or((&text, ""));
    let status = head.split_whitespace().nth(1).unwrap_or("0").parse().unwrap_or(0);
    let ty = head
        .lines()
        .find_map(|l| l.to_ascii_lowercase().strip_prefix("content-type:").map(|v| v.trim().to_string()))
        .unwrap_or_default();
    (status, ty, body.to_string())
}

fn check(target: &str) {
    let (mut child, port) = start(target);
    let result = std::panic::catch_unwind(|| {
        assert_eq!(ask(port, "GET", "/todos", ""), (200, "application/json".into(), r#"{"todos":["Buy milk","Write the report"],"count":2}"#.into()));
        assert_eq!(ask(port, "POST", "/todos", "Call Ann"), (201, "application/json".into(), r#"{"added":"Call Ann","count":3}"#.into()));
        assert_eq!(ask(port, "POST", "/todos", "").0, 400);
        assert_eq!(ask(port, "GET", "/hello/Le%20Na?loud=yes", "").2, "HELLO, LE NA!");
        let (st, ty, body) = ask(port, "GET", "/", "");
        assert_eq!((st, ty.as_str(), body.as_str()), (200, "text/html; charset=utf-8", "<h1>To do</h1><p>3 things</p>"));
        assert_eq!(ask(port, "GET", "/nope", "").0, 404);
    });
    stop(&mut child);
    if let Err(e) = result {
        std::panic::resume_unwind(e);
    }
}

#[test]
fn serves_on_node() {
    if !have("node") {
        return;
    }
    check("js");
}

#[test]
fn serves_natively() {
    if !have("cargo") {
        return;
    }
    check("native");
}

#[test]
fn serves_on_dart() {
    if !have("dart") {
        return;
    }
    check("dart");
}
