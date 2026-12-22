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

/// Start an example on a free port; the port it printed.
fn start(target: &str) -> (Child, u16) {
    start_example(target, "examples/server/api.ely")
}

fn start_example(target: &str, example: &str) -> (Child, u16) {
    start_with(target, example, &[])
}

fn start_with(target: &str, example: &str, envs: &[(&str, String)]) -> (Child, u16) {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_elysium"));
    cmd.args(["run", "--target", target])
        .arg(root.join(example))
        .envs(envs.iter().map(|(k, v)| (*k, v.as_str())))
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
                if let Some(p) = line.strip_prefix("Listening on http://localhost:").or_else(|| line.strip_prefix("Listening on https://localhost:")) {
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
    write!(s, "{} {} HTTP/1.1\r\nhost: 127.0.0.1:{}\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{}", method, path, port, body.len(), body).unwrap();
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
        // A client that connects and sends nothing (as browsers do, to be
        // ready) holds up no one else, and neither does one sending slowly.
        let _silent = TcpStream::connect(("127.0.0.1", port)).unwrap();
        let mut slow = TcpStream::connect(("127.0.0.1", port)).unwrap();
        slow.set_read_timeout(Some(Duration::from_secs(20))).unwrap();
        write!(slow, "GET /todos HTTP/1.1\r\nhost: local").unwrap();
        let started = std::time::Instant::now();
        assert_eq!(ask(port, "GET", "/nope", "").0, 404);
        assert!(started.elapsed() < Duration::from_secs(3), "a silent client held up a request for {:?}", started.elapsed());
        write!(slow, "host\r\nconnection: close\r\n\r\n").unwrap();
        let mut text = String::new();
        slow.read_to_string(&mut text).unwrap();
        assert!(text.starts_with("HTTP/1.1 200"), "{}", text);
    });
    stop(&mut child);
    if let Err(e) = result {
        std::panic::resume_unwind(e);
    }
}

/// A WebSocket client: the handshake, masked text frames out, frames in.
struct Ws(TcpStream, Vec<u8>);

impl Ws {
    fn open(port: u16, path: &str) -> Ws {
        let mut s = TcpStream::connect(("127.0.0.1", port)).unwrap();
        s.set_read_timeout(Some(Duration::from_secs(20))).unwrap();
        write!(s, "GET {} HTTP/1.1\r\nhost: localhost\r\nupgrade: websocket\r\nconnection: Upgrade\r\nsec-websocket-key: dGhlIHNhbXBsZSBub25jZQ==\r\nsec-websocket-version: 13\r\n\r\n", path).unwrap();
        let mut head = Vec::new();
        let mut b = [0u8; 1];
        while !head.ends_with(b"\r\n\r\n") {
            s.read_exact(&mut b).unwrap();
            head.push(b[0]);
        }
        let head = String::from_utf8_lossy(&head).to_ascii_lowercase();
        assert!(head.starts_with("http/1.1 101"), "{}", head);
        // The answer RFC 6455 gives for this key.
        assert!(head.contains("s3pplmbitxaq9kygzzhzrbk+xoo="), "{}", head);
        Ws(s, Vec::new())
    }

    fn send(&mut self, text: &str) {
        let mask = [7u8, 1, 9, 3];
        let mut f = vec![0x81, 0x80 | text.len() as u8];
        f.extend_from_slice(&mask);
        f.extend(text.bytes().enumerate().map(|(i, b)| b ^ mask[i % 4]));
        self.0.write_all(&f).unwrap();
    }

    /// The next text message.
    fn next(&mut self) -> String {
        loop {
            if self.1.len() >= 2 {
                let n = (self.1[1] & 0x7f) as usize;
                let (at, n) = if n == 126 && self.1.len() >= 4 { (4, u16::from_be_bytes([self.1[2], self.1[3]]) as usize) } else { (2, n) };
                if self.1.len() >= at + n {
                    let op = self.1[0] & 0x0f;
                    let text = String::from_utf8_lossy(&self.1[at..at + n]).into_owned();
                    self.1.drain(..at + n);
                    if op == 1 {
                        return text;
                    }
                    continue;
                }
            }
            let mut buf = [0u8; 4096];
            let n = self.0.read(&mut buf).unwrap();
            assert!(n > 0, "the socket closed");
            self.1.extend_from_slice(&buf[..n]);
        }
    }
}

fn chat(target: &str) {
    let (mut child, port) = start_example(target, "examples/server/chat.ely");
    let result = std::panic::catch_unwind(|| {
        let mut ann = Ws::open(port, "/room");
        assert_eq!(ann.next(), "welcome, you are #1");
        assert_eq!(ann.next(), "#1 joined (1 here)");
        let mut bo = Ws::open(port, "/room");
        assert_eq!(bo.next(), "welcome, you are #2");
        assert_eq!(bo.next(), "#2 joined (2 here)");
        assert_eq!(ann.next(), "#2 joined (2 here)");
        // HTTP still answers while sockets are open.
        assert_eq!(ask(port, "GET", "/people", "").2, r#"{"people":2}"#);
        ann.send("hello there");
        assert_eq!(ann.next(), "#1: hello there");
        assert_eq!(bo.next(), "#1: hello there");
        // Text the live function gives back goes to that socket only.
        bo.send("/who");
        assert_eq!(bo.next(), "2 here");
        assert_eq!(ask(port, "POST", "/announce", "closing soon").2, r#"{"sent":2}"#);
        assert_eq!(ann.next(), "announcement: closing soon");
        assert_eq!(bo.next(), "announcement: closing soon");
        drop(bo);
        assert_eq!(ann.next(), "#2 left");
    });
    stop(&mut child);
    if let Err(e) = result {
        std::panic::resume_unwind(e);
    }
}

#[test]
fn websockets_on_node() {
    if have("node") {
        chat("js");
    }
}

#[test]
fn websockets_natively() {
    if have("cargo") {
        chat("native");
    }
}

#[test]
fn websockets_on_dart() {
    if have("dart") {
        chat("dart");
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

/// An `async func` handler that waits holds up no other request: a quick
/// one is answered at once, two slow ones wait side by side, and a handler
/// can ask its own server (a plain one would wait for itself forever).
/// The handlers share the program's top-level values.
fn waits(target: &str) {
    let (mut child, port) = start_example(target, "examples/server/waits.ely");
    let result = std::panic::catch_unwind(|| {
        // Warm up (the first request on Node and Dart loads the handler).
        assert_eq!(ask(port, "GET", "/quick", "").2, "quick");
        let slow = std::thread::spawn(move || ask(port, "GET", "/slow", "").2);
        std::thread::sleep(Duration::from_millis(100));
        let started = std::time::Instant::now();
        assert_eq!(ask(port, "GET", "/quick", "").2, "quick");
        assert!(started.elapsed() < Duration::from_millis(300), "/quick waited for /slow: {:?}", started.elapsed());
        assert_eq!(slow.join().unwrap(), "slow");

        let started = std::time::Instant::now();
        let both: Vec<_> = (0..2).map(|_| std::thread::spawn(move || ask(port, "GET", "/slow", "").2)).collect();
        for t in both {
            assert_eq!(t.join().unwrap(), "slow");
        }
        assert!(started.elapsed() < Duration::from_millis(950), "two slow requests took {:?}", started.elapsed());

        assert_eq!(ask(port, "GET", "/both", "").2, "both: slow");
        // quick, slow, quick, slow, slow, both and its own slow, and this one.
        assert_eq!(ask(port, "GET", "/served", "").2, r#"{"served":8}"#);
    });
    stop(&mut child);
    if let Err(e) = result {
        std::panic::resume_unwind(e);
    }
}

#[test]
fn async_handlers_on_node() {
    if have("node") {
        waits("js");
    }
}

#[test]
fn async_handlers_natively() {
    if have("cargo") && have("curl") {
        waits("native");
    }
}

#[test]
fn async_handlers_on_dart() {
    if have("dart") {
        waits("dart");
    }
}

/// HTTPS with no proxy: the server is given a certificate and key, and curl
/// (trusting that certificate) gets the page. A client that connects and
/// never starts the handshake holds up no one, and one speaking plain HTTP
/// to the HTTPS port is turned away while the server goes on.
fn secure(target: &str) {
    let tls = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/tls");
    let cert = tls.join("cert.pem").to_string_lossy().to_string();
    let key = tls.join("key.pem").to_string_lossy().to_string();
    let (mut child, port) = start_with(target, "examples/server/secure.ely", &[("CERT", cert.clone()), ("KEY", key)]);
    let result = std::panic::catch_unwind(|| {
        let get = |path: &str| {
            let out = Command::new("curl")
                .args(["-sS", "--max-time", "20", "--cacert", &cert])
                .arg(format!("https://localhost:{}{}", port, path))
                .output()
                .unwrap();
            assert!(out.status.success(), "curl failed: {}", String::from_utf8_lossy(&out.stderr));
            String::from_utf8_lossy(&out.stdout).to_string()
        };
        assert_eq!(get("/"), "Hello over HTTPS");
        let _silent = TcpStream::connect(("127.0.0.1", port)).unwrap();
        let mut plain = TcpStream::connect(("127.0.0.1", port)).unwrap();
        plain.set_read_timeout(Some(Duration::from_secs(20))).unwrap();
        write!(plain, "GET / HTTP/1.1\r\nhost: localhost\r\n\r\n").unwrap();
        let mut back = Vec::new();
        let _ = plain.read_to_end(&mut back);
        assert!(!String::from_utf8_lossy(&back).contains("Hello over HTTPS"));
        let started = std::time::Instant::now();
        assert_eq!(get("/"), "Hello over HTTPS");
        assert!(started.elapsed() < Duration::from_secs(5), "{:?}", started.elapsed());
    });
    stop(&mut child);
    if let Err(e) = result {
        std::panic::resume_unwind(e);
    }
}

#[test]
fn https_on_node() {
    if have("node") && have("curl") {
        secure("js");
    }
}

#[test]
fn https_natively() {
    if have("cargo") && have("curl") {
        secure("native");
    }
}

#[test]
fn https_on_dart() {
    if have("dart") && have("curl") {
        secure("dart");
    }
}
