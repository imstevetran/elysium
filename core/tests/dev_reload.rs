//! `elysium dev`: the page it serves listens for builds, and saving the
//! source sends a new build (or the error, when it doesn't build).

use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpStream;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

const APP: &str = "component App {\n    state count = 0\n\n    render {\n        <Column>\n            <Text>{\"Count: \" + count}</Text>\n            <Button label=\"Add\" onClick={count = count + 1} />\n        </Column>\n    }\n}\n";

fn get(addr: &str, path: &str) -> String {
    let mut s = TcpStream::connect(addr).unwrap();
    write!(s, "GET {path} HTTP/1.1\r\nHost: x\r\n\r\n").unwrap();
    let mut out = String::new();
    s.read_to_string(&mut out).unwrap();
    out
}

/// Reads server-sent events until one called `name`, and gives its data.
fn next_event(lines: &mut impl BufRead, name: &str) -> String {
    let mut event = String::new();
    loop {
        let mut line = String::new();
        assert!(lines.read_line(&mut line).unwrap() > 0, "the event stream ended");
        let line = line.trim_end();
        if let Some(e) = line.strip_prefix("event: ") {
            event = e.to_string();
        } else if let Some(d) = line.strip_prefix("data: ") {
            if event == name {
                return d.to_string();
            }
        }
    }
}

#[test]
fn saving_sends_a_new_build_or_the_error() {
    let dir = std::env::temp_dir().join(format!("ely-dev-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("app.elyx");
    std::fs::write(&file, APP).unwrap();
    let mut dev = Command::new(env!("CARGO_BIN_EXE_elysium"))
        .args(["dev", "app.elyx"])
        .current_dir(&dir)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut out = BufReader::new(dev.stdout.take().unwrap());
    let mut first = String::new();
    out.read_line(&mut first).unwrap();
    let addr = first.split("http://").nth(1).and_then(|r| r.split('/').next()).expect(&first).to_string();

    let page = get(&addr, "/");
    assert!(page.contains("new EventSource(\"/__elysium/events\")"), "{page}");

    let mut events = TcpStream::connect(&addr).unwrap();
    events.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
    write!(events, "GET /__elysium/events HTTP/1.1\r\nHost: x\r\n\r\n").unwrap();
    let mut events = BufReader::new(events);
    let start = next_event(&mut events, "build");

    // Saving a change: a new build. (Wait a moment so the file's time differs.)
    std::thread::sleep(Duration::from_millis(1100));
    std::fs::write(&file, APP.replace("Count: ", "Taps: ")).unwrap();
    let t = Instant::now();
    let next = next_event(&mut events, "build");
    assert_ne!(next, start);
    assert!(t.elapsed() < Duration::from_secs(5));
    assert!(get(&addr, "/app.js").contains("Taps: "));

    // A change that doesn't build: the error, saying where.
    std::thread::sleep(Duration::from_millis(1100));
    std::fs::write(&file, APP.replace("count + 1", "count + \"one\"")).unwrap();
    let error = next_event(&mut events, "error");
    assert!(error.contains("app.elyx:7:"), "{error}");

    let _ = dev.kill();
    let _ = dev.wait();
    let _ = std::fs::remove_dir_all(&dir);
}
