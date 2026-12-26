//! Boards: `gpio` drives a Raspberry Pi's pins natively and an Arduino's or
//! ESP32's with `--target arduino`. With ELYSIUM_GPIO=sim a program runs
//! without a board and writes each pin change, the same on every target.

use std::path::Path;
use std::process::Command;

fn have(tool: &str) -> bool {
    Command::new(tool).arg("--version").output().is_ok()
}

/// What the blink example writes (stdout and stderr together, in order).
pub const BLINK: &str = "gpio: pin 2 output
gpio: pin 4 input (pull up)
gpio: pin 2 on
gpio: pin 2 off
gpio: pin 2 on
gpio: pin 2 off
gpio: pin 2 on
gpio: pin 2 off
the button isn't pressed
gpio: pin 2 pwm 25%
done
";

fn run_sim(target: &str) -> String {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let out = Command::new("sh")
        .arg("-c")
        .arg(format!(
            "\"{}\" run --target {} \"{}\" 2>&1",
            env!("CARGO_BIN_EXE_elysium"),
            target,
            root.join("examples/iot/blink.ely").display()
        ))
        .env("ELYSIUM_GPIO", "sim")
        .output()
        .unwrap();
    let text = String::from_utf8_lossy(&out.stdout).to_string();
    assert!(out.status.success(), "{}", text);
    text
}

#[cfg(unix)]
#[test]
fn simulated_pins_natively() {
    assert_eq!(run_sim("native"), BLINK);
}

#[cfg(unix)]
#[test]
fn simulated_pins_on_node() {
    if have("node") {
        assert_eq!(run_sim("js"), BLINK);
    }
}

#[cfg(unix)]
#[test]
fn simulated_pins_on_dart() {
    if have("dart") {
        assert_eq!(run_sim("dart"), BLINK);
    }
}

/// Without a board or ELYSIUM_GPIO=sim, the program says where pins are.
#[cfg(unix)]
#[test]
fn no_pins_says_where_they_are() {
    if !have("node") {
        return;
    }
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let out = Command::new(env!("CARGO_BIN_EXE_elysium"))
        .args(["run", "--target", "js"])
        .arg(root.join("examples/iot/blink.ely"))
        .env_remove("ELYSIUM_GPIO")
        .output()
        .unwrap();
    assert!(!out.status.success());
    assert!(String::from_utf8_lossy(&out.stderr).contains("ELYSIUM_GPIO=sim"));
}

/// `--target arduino --board host`: the sketch an ESP32 would run, built
/// with this computer's C++ compiler, pins simulated.
#[cfg(unix)]
#[test]
fn the_arduino_sketch_runs_here_too() {
    if !have("c++") {
        eprintln!("no C++ compiler; skipping");
        return;
    }
    assert_eq!(run_sim("arduino --board host"), BLINK);
}

/// The thermostat: an enum, JSON and the analog input, the same natively,
/// on Node and as the ESP32's sketch.
#[cfg(unix)]
#[test]
fn the_thermostat_is_the_same_everywhere() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let run = |target: &str| {
        let out = Command::new("sh")
            .arg("-c")
            .arg(format!("\"{}\" run --target {} \"{}\" 2>&1", env!("CARGO_BIN_EXE_elysium"), target, root.join("examples/iot/thermostat.ely").display()))
            .env("ELYSIUM_GPIO", "sim")
            .output()
            .unwrap();
        let text: String = String::from_utf8_lossy(&out.stdout).lines().filter(|l| !l.starts_with("Downloading the Rust crates")).map(|l| format!("{}\n", l)).collect();
        assert!(out.status.success(), "{}: {}", target, text);
        text
    };
    let native = run("native");
    assert!(native.contains("{\"reading\":3,\"celsius\":-50,\"heater\":\"On\"}"), "{}", native);
    if have("node") {
        assert_eq!(run("js"), native);
    }
    if have("c++") {
        assert_eq!(run("arduino --board host"), native);
    }
}

/// A light sensor on I2C: each transfer is noted the same way on every
/// target (Dart too, where Flutter is installed), and a bad address is
/// caught. Without a bus (this computer), the message says where one is.
#[cfg(unix)]
#[test]
fn an_i2c_sensor_is_the_same_everywhere() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let run = |target: &str, sim: bool| {
        let out = Command::new("sh")
            .arg("-c")
            .arg(format!("\"{}\" run --target {} \"{}\" 2>&1", env!("CARGO_BIN_EXE_elysium"), target, root.join("examples/iot/light.ely").display()))
            .env("ELYSIUM_GPIO", if sim { "sim" } else { "" })
            .output()
            .unwrap();
        (out.status.success(), String::from_utf8_lossy(&out.stdout).to_string())
    };
    let (ok, native) = run("native", true);
    assert!(ok, "{}", native);
    assert!(native.contains("i2c: 0x23 write [16]\ni2c: 0x23 read 2\ngpio: pin 17 on\nreading 1: 0.0 lux"), "{}", native);
    if have("node") {
        assert_eq!(run("js", true).1, native);
    }
    if have("c++") {
        assert_eq!(run("arduino --board host", true).1, native);
    }
    if have("dart") {
        assert_eq!(run("dart", true).1, native);
    }
    if !cfg!(target_os = "linux") {
        let (ok, said) = run("native", false);
        assert!(!ok && said.contains("no GPIO pins"), "{}", said);
    }
    let dir = std::env::temp_dir().join(format!("ely-i2c-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let bad = dir.join("bad.ely");
    std::fs::write(&bad, "func main() {\n    i2c.write(0x80, [1])\n}\n").unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_elysium")).args(["run"]).arg(&bad).env("ELYSIUM_GPIO", "sim").output().unwrap();
    let said = String::from_utf8_lossy(&out.stderr).to_string();
    assert!(said.contains("an I2C address is a number from 0 to 127"), "{}", said);
    let _ = std::fs::remove_dir_all(&dir);
}

/// An SPI converter (examples/iot/dial.ely, an MCP3008): each transfer
/// printed the same on every target, zeros back; without the bus, a note
/// on how to get one; a bad mode, a clear message.
#[cfg(unix)]
#[test]
fn an_spi_device_is_the_same_everywhere() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let run = |target: &str, sim: bool| {
        let out = Command::new("sh")
            .arg("-c")
            .arg(format!("\"{}\" run --target {} \"{}\" 2>&1", env!("CARGO_BIN_EXE_elysium"), target, root.join("examples/iot/dial.ely").display()))
            .env("ELYSIUM_GPIO", if sim { "sim" } else { "" })
            .output()
            .unwrap();
        (out.status.success(), String::from_utf8_lossy(&out.stdout).to_string())
    };
    let (ok, native) = run("native", true);
    assert!(ok, "{}", native);
    assert!(native.contains("spi: chip 0 transfer [1, 128, 0]\ndial 1: 0 (0%)"), "{}", native);
    if have("node") {
        assert_eq!(run("js", true).1, native);
    }
    if have("c++") {
        assert_eq!(run("arduino --board host", true).1, native);
    }
    if have("dart") {
        assert_eq!(run("dart", true).1, native);
    }
    if !cfg!(target_os = "linux") {
        let (ok, said) = run("native", false);
        assert!(!ok && said.contains("this computer has no SPI bus"), "{}", said);
    }
    let dir = std::env::temp_dir().join(format!("ely-spi-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let bad = dir.join("bad.ely");
    std::fs::write(&bad, "func main() {\n    spi.transfer(0, [1], 1000000, 4)\n}\n").unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_elysium")).args(["run"]).arg(&bad).env("ELYSIUM_GPIO", "sim").output().unwrap();
    let said = String::from_utf8_lossy(&out.stderr).to_string();
    assert!(said.contains("the SPI mode is a number from 0 to 3, not 4"), "{}", said);
    let _ = std::fs::remove_dir_all(&dir);
}

/// The sensor drivers in packages/@elysium pass their specs (the datasheets'
/// worked examples) on Node and Dart, and the weather station built from
/// them talks to the buses the same way on every target.
#[cfg(unix)]
#[test]
fn sensor_drivers_are_the_same_everywhere() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let packages = root.parent().unwrap().join("packages/@elysium");
    for name in ["bh1750", "bme280", "sht31", "mcp3008", "ssd1306", "mpu6050", "ina219", "ads1115", "aht20", "vl53l0x", "crsf"] {
        let file = packages.join(name).join(format!("{}.ely", name));
        let mut targets = vec!["js"];
        if have("dart") {
            targets.push("dart");
        }
        for target in targets {
            let out = Command::new(env!("CARGO_BIN_EXE_elysium")).args(["test", "--target", target]).arg(&file).output().unwrap();
            let said = String::from_utf8_lossy(&out.stdout).to_string() + &String::from_utf8_lossy(&out.stderr);
            assert!(out.status.success() && said.contains("ALL TESTS PASSED"), "{} on {}: {}", name, target, said);
        }
    }
    let run_example = |target: &str, example: &str| {
        let out = Command::new("sh")
            .arg("-c")
            .arg(format!("\"{}\" run --target {} \"{}\" 2>&1", env!("CARGO_BIN_EXE_elysium"), target, root.join("examples/iot").join(example).display()))
            .env("ELYSIUM_GPIO", "sim")
            .output()
            .unwrap();
        let text: String = String::from_utf8_lossy(&out.stdout).lines().filter(|l| !l.starts_with("Downloading the Rust crates")).map(|l| format!("{}\n", l)).collect();
        assert!(out.status.success(), "{}: {}", target, text);
        text
    };
    let run = |target: &str| run_example(target, "weather.ely");
    let native = run("native");
    assert!(
        native.contains("i2c: 0x76 read 26 from register 136\ni2c: 0x76 read 7 from register 225")
            && native.contains("spi: chip 0 transfer [1, 128, 0]\nreading 1: 0.0 C, 0.0 hPa, 0.0 %, 0.0 lux, rain 0 of 1023"),
        "{}",
        native
    );
    if have("node") {
        assert_eq!(run("js"), native);
    }
    if have("c++") {
        assert_eq!(run("arduino --board host"), native);
    }
    if have("dart") {
        assert_eq!(run("dart"), native);
    }
    // The display: what it sends, and the picture it ends with. (Its
    // `screen` variable is named like a module, and hides it.)
    let native = run_example("native", "display.ely");
    assert!(native.starts_with("i2c: 0x3c write [0, 174, 213, 128, 168, 63,") && native.contains("\n#...#####.#....") && native.contains("\n#...##..#..###........#.##"), "{}", native);
    for target in ["js", "arduino --board host", "dart"] {
        let tool = match target {
            "js" => "node",
            "dart" => "dart",
            _ => "c++",
        };
        if have(tool) {
            assert_eq!(run_example(target, "display.ely"), native, "{}", target);
        }
    }
}

/// Every example either prints on --target arduino what it prints on the
/// other targets, or the build says what isn't available on a board yet.
/// (A sketch that doesn't compile, or prints something else, is a bug.)
#[cfg(unix)]
#[test]
fn examples_as_arduino_sketches() {
    if !have("c++") {
        eprintln!("no C++ compiler; skipping");
        return;
    }
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let expected_dir = root.join("tests/js_expected");
    let mut names: Vec<String> = std::fs::read_dir(&expected_dir)
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| p.extension().is_some_and(|e| e == "out"))
        .map(|p| p.file_stem().unwrap().to_string_lossy().to_string())
        .collect();
    names.sort();
    let work = std::env::temp_dir().join(format!("ely-arduino-test-{}", std::process::id()));
    std::fs::create_dir_all(&work).unwrap();
    let results = std::sync::Mutex::new((Vec::new(), Vec::new()));
    let chunks: Vec<Vec<String>> = names.chunks(names.len().div_ceil(6)).map(|c| c.to_vec()).collect();
    std::thread::scope(|scope| {
        for chunk in &chunks {
            let (root, expected_dir, work, results) = (&root, &expected_dir, &work, &results);
            scope.spawn(move || {
                for name in chunk {
                    let example = root.join("examples").join(format!("{}.ely", name));
                    let example = if example.exists() { example } else { example.with_extension("elyx") };
                    let source = std::fs::read_to_string(&example).unwrap_or_default();
                    if source.lines().any(|l| l.starts_with("component ")) {
                        continue;
                    }
                    let expected = std::fs::read_to_string(expected_dir.join(format!("{}.out", name))).unwrap();
                    let expected_code: i32 = std::fs::read_to_string(expected_dir.join(format!("{}.exit", name)))
                        .map(|s| s.trim().parse().unwrap())
                        .unwrap_or(0);
                    let run = Command::new(env!("CARGO_BIN_EXE_elysium"))
                        .args(["run", "--target", "arduino", "--board", "host"])
                        .arg(&example)
                        .current_dir(work)
                        .output()
                        .unwrap();
                    let stdout = String::from_utf8_lossy(&run.stdout).to_string();
                    let stderr = String::from_utf8_lossy(&run.stderr).to_string();
                    let mut r = results.lock().unwrap();
                    if stdout.trim_end() == expected.trim_end() && run.status.code() == Some(expected_code) {
                        r.0.push(name.clone());
                    } else if stderr.contains("on --target arduino yet") || stderr.contains("has no `actual(arduino)`") {
                        // Not on a board yet, and the message says so.
                    } else {
                        r.1.push(format!("{}: exit {:?}\n--- got\n{}\n--- expected\n{}\n--- stderr\n{}", name, run.status.code(), stdout, expected, stderr));
                    }
                }
            });
        }
    });
    let _ = std::fs::remove_dir_all(&work);
    let (passed, failed) = results.into_inner().unwrap();
    assert!(failed.is_empty(), "{}", failed.join("\n\n"));
    // The language itself works on a board: these must keep passing.
    for name in ["classes", "switch", "record_returns", "for_loop", "numbers", "math", "destructure", "generic", "seal", "discount", "list_methods", "bits", "evaluation_order"] {
        assert!(passed.iter().any(|p| p == name), "{} no longer runs on --target arduino", name);
    }
}

/// A server for the report example: it answers each POST with what it got.
fn echo_server() -> u16 {
    use std::io::{Read, Write};
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut s) = stream else { continue };
            let mut got = Vec::new();
            let mut buf = [0u8; 4096];
            // Headers, then as much body as content-length says.
            let (head, body) = loop {
                let Ok(n) = s.read(&mut buf) else { break (String::new(), String::new()) };
                if n == 0 {
                    break (String::new(), String::new());
                }
                got.extend_from_slice(&buf[..n]);
                let text = String::from_utf8_lossy(&got).to_string();
                if let Some(at) = text.find("\r\n\r\n") {
                    let head = text[..at].to_lowercase();
                    let want: usize = head.lines().find_map(|l| l.strip_prefix("content-length:")).map(|v| v.trim().parse().unwrap_or(0)).unwrap_or(0);
                    if got.len() >= at + 4 + want {
                        break (head, text[at + 4..at + 4 + want].to_string());
                    }
                }
            };
            let kind = head.lines().find_map(|l| l.strip_prefix("content-type:")).unwrap_or("").trim().to_string();
            let reply = format!("got {} as {}", body, kind);
            let _ = write!(s, "HTTP/1.1 200 OK\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{}", reply.len(), reply);
        }
    });
    port
}

/// The report example posts JSON: natively, and as the ESP32's sketch
/// (which uses curl on a computer, as the native target does).
#[cfg(unix)]
#[test]
fn reports_over_http() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let port = echo_server();
    let run = |target: &str| {
        let out = Command::new("sh")
            .arg("-c")
            .arg(format!("\"{}\" run --target {} \"{}\" 2>&1", env!("CARGO_BIN_EXE_elysium"), target, root.join("examples/iot/report.ely").display()))
            .env("ELYSIUM_GPIO", "sim")
            .env("REPORT_URL", format!("http://127.0.0.1:{}/readings", port))
            .output()
            .unwrap();
        let text: String = String::from_utf8_lossy(&out.stdout).lines().filter(|l| !l.starts_with("Downloading the Rust crates")).map(|l| format!("{}\n", l)).collect();
        assert!(out.status.success(), "{}: {}", target, text);
        text
    };
    let native = run("native");
    assert!(native.contains("sent 3: got {\"reading\":3,\"raw\":0} as application/json"), "{}", native);
    if have("c++") {
        assert_eq!(run("arduino --board host"), native);
    }
    if have("node") {
        assert_eq!(run("js"), native);
    }
}

/// A small MQTT 3.1.1 broker for the tests: CONNECT, PUBLISH at QoS 0, 1 or 2
/// (a PUBACK for QoS 1, PUBREC and PUBCOMP for 2; subscribers get it at QoS 0), (kept
/// when retained, passed on to subscribers), SUBSCRIBE (with the retained
/// messages that match), UNSUBSCRIBE, PINGREQ, DISCONNECT.
fn mqtt_broker() -> u16 {
    use std::collections::HashMap;
    use std::io::{Read, Write};
    use std::net::{TcpListener, TcpStream};
    use std::sync::{Arc, Mutex};
    type Subs = Arc<Mutex<Vec<(usize, String, TcpStream)>>>;
    fn matches(f: &str, t: &str) -> bool {
        let (mut a, mut b) = (f.split('/'), t.split('/'));
        loop {
            match (a.next(), b.next()) {
                (Some("#"), _) => return true,
                (Some("+"), Some(_)) => {}
                (Some(x), Some(y)) if x == y => {}
                (None, None) => return true,
                _ => return false,
            }
        }
    }
    fn packet(first: u8, body: &[u8]) -> Vec<u8> {
        let mut out = vec![first];
        let mut n = body.len();
        loop {
            let mut b = (n % 128) as u8;
            n /= 128;
            if n > 0 {
                b |= 0x80;
            }
            out.push(b);
            if n == 0 {
                break;
            }
        }
        out.extend_from_slice(body);
        out
    }
    fn publish(topic: &str, msg: &[u8], retain: bool) -> Vec<u8> {
        let mut body = (topic.len() as u16).to_be_bytes().to_vec();
        body.extend_from_slice(topic.as_bytes());
        body.extend_from_slice(msg);
        packet(0x30 | retain as u8, &body)
    }
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let retained: Arc<Mutex<HashMap<String, Vec<u8>>>> = Arc::default();
    let subs: Subs = Arc::default();
    // QoS 2 messages a client has sent and not yet released, by number.
    let held: Arc<Mutex<std::collections::HashSet<(usize, [u8; 2])>>> = Arc::default();
    std::thread::spawn(move || {
        for (client, stream) in listener.incoming().enumerate() {
            let Ok(mut s) = stream else { continue };
            let (retained, subs, held) = (retained.clone(), subs.clone(), held.clone());
            std::thread::spawn(move || loop {
                let mut first = [0u8];
                if s.read_exact(&mut first).is_err() {
                    break;
                }
                let (mut len, mut shift) = (0usize, 0);
                loop {
                    let mut b = [0u8];
                    if s.read_exact(&mut b).is_err() {
                        return;
                    }
                    len |= ((b[0] & 0x7f) as usize) << shift;
                    shift += 7;
                    if b[0] & 0x80 == 0 {
                        break;
                    }
                }
                let mut body = vec![0u8; len];
                if s.read_exact(&mut body).is_err() {
                    break;
                }
                let str_at = |at: usize| -> (String, usize) {
                    let n = u16::from_be_bytes([body[at], body[at + 1]]) as usize;
                    (String::from_utf8_lossy(&body[at + 2..at + 2 + n]).to_string(), at + 2 + n)
                };
                match first[0] & 0xF0 {
                    0x10 => {
                        let _ = s.write_all(&[0x20, 2, 0, 0]);
                    }
                    0x30 => {
                        let (topic, mut at) = str_at(0);
                        if first[0] & 0x06 == 0x02 {
                            let _ = s.write_all(&[0x40, 2, body[at], body[at + 1]]);
                            at += 2;
                        } else if first[0] & 0x06 == 0x04 {
                            // QoS 2: PUBREC now, PUBCOMP on the PUBREL; a
                            // number already held isn't delivered again.
                            let id = [body[at], body[at + 1]];
                            let _ = s.write_all(&[0x50, 2, id[0], id[1]]);
                            at += 2;
                            if !held.lock().unwrap().insert((client, id)) {
                                continue;
                            }
                        }
                        let msg = body[at..].to_vec();
                        if first[0] & 1 == 1 {
                            retained.lock().unwrap().insert(topic.clone(), msg.clone());
                        }
                        for (_, f, out) in subs.lock().unwrap().iter_mut() {
                            if matches(f, &topic) {
                                let _ = out.write_all(&publish(&topic, &msg, false));
                            }
                        }
                    }
                    0x60 => {
                        held.lock().unwrap().remove(&(client, [body[0], body[1]]));
                        let _ = s.write_all(&[0x70, 2, body[0], body[1]]);
                    }
                    0x80 => {
                        let id = [body[0], body[1]];
                        let (filter, _) = str_at(2);
                        let _ = s.write_all(&packet(0x90, &[id[0], id[1], 0]));
                        for (t, m) in retained.lock().unwrap().iter() {
                            if matches(&filter, t) {
                                let _ = s.write_all(&publish(t, m, true));
                            }
                        }
                        subs.lock().unwrap().push((client, filter, s.try_clone().unwrap()));
                    }
                    0xA0 => {
                        let (filter, _) = str_at(2);
                        subs.lock().unwrap().retain(|(c, f, _)| !(*c == client && *f == filter));
                        let _ = s.write_all(&[0xB0, 2, body[0], body[1]]);
                    }
                    0xC0 => {
                        let _ = s.write_all(&[0xD0, 0]);
                    }
                    0xE0 => break,
                    _ => {}
                }
            });
        }
    });
    port
}

/// A TLS front for `broker` (as a broker on port 8883 has), with a broker
/// certificate for localhost and 127.0.0.1 signed by the tests' own CA (tests/tls).
fn tls_front(broker: u16) -> u16 {
    let tls = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/tls");
    tls_front_with(broker, &tls.join("mqtt-broker.pem"), &tls.join("mqtt-broker-key.pem"))
}

/// A test CA and a broker certificate it signs (for localhost), lasting 800
/// days, made now with openssl in `dir`: macOS and iOS refuse a server
/// certificate that lasts longer (tests/tls's lasts a century), so Dart,
/// which asks the system there, needs these. The CA's path, or None
/// without openssl.
fn short_lived_certs(dir: &Path) -> Option<std::path::PathBuf> {
    Command::new("openssl").arg("version").output().ok()?;
    std::fs::create_dir_all(dir).ok()?;
    std::fs::write(dir.join("ext.cnf"), "basicConstraints=CA:FALSE\nextendedKeyUsage=serverAuth\nsubjectAltName=DNS:localhost,IP:127.0.0.1\n").ok()?;
    let steps: [&[&str]; 3] = [
        &["req", "-x509", "-newkey", "rsa:2048", "-nodes", "-keyout", "ca.key", "-out", "ca.pem", "-days", "800", "-subj", "/CN=Elysium short-lived test CA", "-addext", "basicConstraints=critical,CA:TRUE", "-addext", "keyUsage=critical,keyCertSign,cRLSign"],
        &["req", "-newkey", "rsa:2048", "-nodes", "-keyout", "broker.key", "-out", "broker.csr", "-subj", "/CN=localhost"],
        &["x509", "-req", "-in", "broker.csr", "-CA", "ca.pem", "-CAkey", "ca.key", "-CAcreateserial", "-out", "broker.pem", "-days", "800", "-extfile", "ext.cnf"],
    ];
    for step in steps {
        if !Command::new("openssl").args(step).current_dir(dir).output().ok()?.status.success() {
            return None;
        }
    }
    Some(dir.join("ca.pem"))
}

/// A TLS front for `broker` with this certificate and key.
fn tls_front_with(broker: u16, cert: &Path, key: &Path) -> u16 {
    use rustls::pki_types::pem::PemObject;
    use rustls::pki_types::{CertificateDer, PrivateKeyDer};
    use std::io::{ErrorKind, Read, Write};
    use std::net::{TcpListener, TcpStream};
    use std::time::Duration;
    let certs: Vec<CertificateDer> = CertificateDer::pem_file_iter(cert).unwrap().map(|c| c.unwrap()).collect();
    let key = PrivateKeyDer::from_pem_file(key).unwrap();
    let provider = std::sync::Arc::new(rustls::crypto::ring::default_provider());
    let config = std::sync::Arc::new(
        rustls::ServerConfig::builder_with_provider(provider).with_safe_default_protocol_versions().unwrap().with_no_client_auth().with_single_cert(certs, key).unwrap(),
    );
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(outside) = stream else { continue };
            let config = config.clone();
            // One thread a client: whatever comes in either side goes out the other.
            std::thread::spawn(move || {
                let Ok(mut inside) = TcpStream::connect(("127.0.0.1", broker)) else { return };
                let _ = outside.set_read_timeout(Some(Duration::from_millis(5)));
                let _ = inside.set_read_timeout(Some(Duration::from_millis(5)));
                let mut t = rustls::StreamOwned::new(rustls::ServerConnection::new(config).unwrap(), outside);
                let mut buf = [0u8; 4096];
                loop {
                    match t.read(&mut buf) {
                        Ok(0) => return,
                        Ok(n) => {
                            if inside.write_all(&buf[..n]).is_err() {
                                return;
                            }
                        }
                        Err(e) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) => {}
                        Err(_) => return,
                    }
                    match inside.read(&mut buf) {
                        Ok(0) => return,
                        Ok(n) => {
                            if t.write_all(&buf[..n]).and_then(|_| t.flush()).is_err() {
                                return;
                            }
                        }
                        Err(e) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) => {}
                        Err(_) => return,
                    }
                }
            });
        }
    });
    port
}

/// mqtts://: the same example over TLS, natively, on Node, from the board's
/// sketch and on Dart, trusting the
/// broker's own certificate through ELYSIUM_CA_FILE; without it, refused.
#[cfg(unix)]
#[test]
fn mqtt_over_tls() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let port = tls_front(mqtt_broker());
    let ca = root.join("tests/tls/mqtt-ca.pem");
    let run_at = |target: &str, port: u16, ca: Option<&Path>| {
        let mut cmd = Command::new("sh");
        cmd.arg("-c")
            .arg(format!("\"{}\" run --target {} \"{}\" 2>&1", env!("CARGO_BIN_EXE_elysium"), target, root.join("examples/iot/mqtt.ely").display()))
            .env("ELYSIUM_GPIO", "sim")
            .env("MQTT_BROKER", format!("mqtts://localhost:{}", port))
            .env_remove("ELYSIUM_CA_FILE");
        if let Some(ca) = ca {
            cmd.env("ELYSIUM_CA_FILE", ca);
        }
        let out = cmd.output().unwrap();
        // A first build may say it's fetching crates (the TLS ones): not the program's output.
        String::from_utf8_lossy(&out.stdout).lines().filter(|l| !l.starts_with("Downloading the Rust crates")).map(|l| format!("{}\n", l)).collect::<String>()
    };
    let run = |target: &str, trust: bool| run_at(target, port, trust.then_some(ca.as_path()));
    let native = run("native", true);
    assert!(native.contains("the broker has the lamp's setting: true\n") && native.contains("reading 3: sent true, lamp on") && native.contains("nothing new on home/sensor: true"), "{}", native);
    if have("node") {
        assert_eq!(run("js", true), native);
    }
    // The board's sketch on this computer: TLS through the openssl command.
    let openssl = Command::new("openssl").arg("version").output().is_ok_and(|o| o.status.success());
    if have("c++") && openssl {
        assert_eq!(run("arduino --board host", true), native);
        let refused = run("arduino --board host", false);
        assert!(refused.contains("mqtt publish to mqtts://localhost") && refused.contains("TLS connection closed") && refused.contains("reading 1: sent false"), "{}", refused);
    }
    // Dart: a helper isolate makes the TLS connection (Dart has no synchronous
    // TLS), with certificates that macOS accepts (see short_lived_certs).
    let certs = std::env::temp_dir().join(format!("ely-mqtts-{}", std::process::id()));
    let dart = if have("dart") { short_lived_certs(&certs) } else { None };
    if let Some(short_ca) = &dart {
        let front = tls_front_with(mqtt_broker(), &certs.join("broker.pem"), &certs.join("broker.key"));
        assert_eq!(run_at("dart", front, Some(short_ca)), native);
        let refused = run_at("dart", front, None);
        assert!(refused.contains("mqtt publish to mqtts://localhost") && refused.contains("TLS:") && refused.contains("reading 1: sent false"), "{}", refused);
    }
    let _ = std::fs::remove_dir_all(&certs);
    // A certificate nobody said to trust: the call fails and says why.
    let refused = run("native", false);
    assert!(refused.contains("mqtt publish to mqtts://localhost") && refused.contains("isn't signed by an authority this computer trusts") && refused.contains("reading 1: sent false"), "{}", refused);
    if have("node") {
        let refused = run("js", false);
        assert!(refused.contains("mqtt publish to mqtts://localhost") && refused.contains("reading 1: sent false"), "{}", refused);
    }
}

/// The MQTT example talks to a broker: the same lines natively, on Node,
/// on Dart and from the board's sketch (sockets, as on a board).
#[cfg(unix)]
#[test]
fn mqtt_through_a_broker() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let port = mqtt_broker();
    let run = |target: &str| {
        let out = Command::new("sh")
            .arg("-c")
            .arg(format!("\"{}\" run --target {} \"{}\" 2>&1", env!("CARGO_BIN_EXE_elysium"), target, root.join("examples/iot/mqtt.ely").display()))
            .env("ELYSIUM_GPIO", "sim")
            .env("MQTT_BROKER", format!("mqtt://127.0.0.1:{}", port))
            .output()
            .unwrap();
        let text: String = String::from_utf8_lossy(&out.stdout).lines().filter(|l| !l.starts_with("Downloading the Rust crates")).map(|l| format!("{}\n", l)).collect();
        assert!(out.status.success(), "{}: {}", target, text);
        text
    };
    let native = run("native");
    assert!(native.contains("the broker has the lamp's setting: true\n") && native.contains("reading 3: sent true, lamp on") && native.contains("gpio: pin 17 on") && native.contains("the door count went once: true\n") && native.contains("nothing new on home/sensor: true"), "{}", native);
    if have("node") {
        assert_eq!(run("js"), native);
    }
    if have("c++") {
        assert_eq!(run("arduino --board host"), native);
    }
    if have("dart") {
        assert_eq!(run("dart"), native);
    }
    // No broker there: a note, and false or nil.
    let dir = std::env::temp_dir().join(format!("ely-mqtt-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let off = dir.join("off.ely");
    std::fs::write(&off, "func main() {\n    print(mqtt.publish(\"127.0.0.1:1\", \"a\", \"b\"))\n    print(mqtt.receive(\"127.0.0.1:1\", \"a\", 10))\n}\n").unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_elysium")).arg("run").arg(&off).output().unwrap();
    assert_eq!(String::from_utf8_lossy(&out.stdout), "false\nnil\n");
    assert!(String::from_utf8_lossy(&out.stderr).contains("mqtt publish to 127.0.0.1:1 failed"));
    // A broker that takes the connection but never confirms: QoS 1 and 2
    // say so (after sending twice each); QoS 3 isn't one.
    let quiet = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let quiet_port = quiet.local_addr().unwrap().port();
    let publishes = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let counted = publishes.clone();
    std::thread::spawn(move || {
        use std::io::{Read, Write};
        for stream in quiet.incoming() {
            let Ok(mut s) = stream else { continue };
            let counted = counted.clone();
            std::thread::spawn(move || {
                let mut buf = [0u8; 512];
                let mut connected = false;
                while let Ok(n) = s.read(&mut buf) {
                    if n == 0 {
                        break;
                    }
                    if !connected && buf[0] == 0x10 {
                        connected = true;
                        let _ = s.write_all(&[0x20, 2, 0, 0]);
                    }
                    // Each PUBLISH here is short and starts a read of its own.
                    if [0x32, 0x3A, 0x34, 0x3C].contains(&buf[0]) {
                        counted.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                    }
                }
            });
        }
    });
    let unconfirmed = dir.join("unconfirmed.ely");
    std::fs::write(&unconfirmed, format!("func main() {{\n    print(mqtt.publish(\"127.0.0.1:{p}\", \"a\", \"b\", false, 1))\n    print(mqtt.publish(\"127.0.0.1:{p}\", \"a\", \"b\", false, 2))\n    print(mqtt.publish(\"127.0.0.1:{p}\", \"a\", \"b\", false, 3))\n}}\n", p = quiet_port)).unwrap();
    for target in ["native", "js"] {
        if target == "js" && !have("node") {
            continue;
        }
        let before = publishes.load(std::sync::atomic::Ordering::SeqCst);
        let out = Command::new(env!("CARGO_BIN_EXE_elysium")).args(["run", "--target", target]).arg(&unconfirmed).output().unwrap();
        let said = String::from_utf8_lossy(&out.stderr);
        assert_eq!(String::from_utf8_lossy(&out.stdout), "false\nfalse\nfalse\n", "{}: {}", target, said);
        assert!(said.contains("the broker didn't confirm the message (QoS 1)") && said.contains("the broker didn't confirm the message (QoS 2)") && said.contains("QoS 3 isn't one (0, 1 or 2)"), "{}: {}", target, said);
        assert_eq!(publishes.load(std::sync::atomic::Ordering::SeqCst) - before, 4, "{}: each sent once, then once more", target);
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// The firmware for a real ESP32, where arduino-cli and its ESP32 core are
/// installed (nothing is uploaded).
#[test]
fn esp32_firmware() {
    let cores = Command::new("arduino-cli").args(["core", "list"]).output();
    let Ok(cores) = cores else {
        eprintln!("arduino-cli isn't installed; skipping");
        return;
    };
    if !String::from_utf8_lossy(&cores.stdout).contains("esp32:esp32") {
        eprintln!("arduino-cli has no ESP32 core; skipping");
        return;
    }
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let dir = std::env::temp_dir().join(format!("ely-esp32-{}", std::process::id())).join("blink");
    let out = Command::new(env!("CARGO_BIN_EXE_elysium"))
        .args(["build", "--target", "arduino", "--board", "esp32:esp32:esp32", "-o"])
        .arg(&dir)
        .arg(root.join("examples/iot/blink.ely"))
        .output()
        .unwrap();
    assert!(out.status.success(), "{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
    assert!(dir.join("blink.ino").exists() && dir.join("elysium.h").exists());
    assert!(dir.join("build/blink.ino.bin").exists(), "no firmware in {}", dir.join("build").display());
    // With Wi-Fi and HTTPS: the larger layout leaves the program room.
    let net = dir.with_file_name("report");
    let out = Command::new(env!("CARGO_BIN_EXE_elysium"))
        .args(["build", "--target", "arduino", "-o"])
        .arg(&net)
        .arg(root.join("examples/iot/report.ely"))
        .output()
        .unwrap();
    let said = String::from_utf8_lossy(&out.stdout).to_string();
    assert!(out.status.success(), "{}{}", said, String::from_utf8_lossy(&out.stderr));
    assert!(said.contains("PartitionScheme=min_spiffs") && net.join("build/report.ino.bin").exists(), "{}", said);
    // With I2C (the board's Wire library).
    let light = dir.with_file_name("light");
    let out = Command::new(env!("CARGO_BIN_EXE_elysium"))
        .args(["build", "--target", "arduino", "-o"])
        .arg(&light)
        .arg(root.join("examples/iot/light.ely"))
        .output()
        .unwrap();
    assert!(out.status.success() && light.join("build/light.ino.bin").exists(), "{}", String::from_utf8_lossy(&out.stderr));
    // With SPI (the board's SPI library).
    let dial = dir.with_file_name("dial");
    let out = Command::new(env!("CARGO_BIN_EXE_elysium"))
        .args(["build", "--target", "arduino", "-o"])
        .arg(&dial)
        .arg(root.join("examples/iot/dial.ely"))
        .output()
        .unwrap();
    assert!(out.status.success() && dial.join("build/dial.ino.bin").exists(), "{}", String::from_utf8_lossy(&out.stderr));
    // Built from driver packages (their imports, and their record types).
    let weather = dir.with_file_name("weather");
    let out = Command::new(env!("CARGO_BIN_EXE_elysium"))
        .args(["build", "--target", "arduino", "-o"])
        .arg(&weather)
        .arg(root.join("examples/iot/weather.ely"))
        .output()
        .unwrap();
    assert!(out.status.success() && weather.join("build/weather.ino.bin").exists(), "{}", String::from_utf8_lossy(&out.stderr));
    // A display, drawn by a class from a package.
    let display = dir.with_file_name("display");
    let out = Command::new(env!("CARGO_BIN_EXE_elysium"))
        .args(["build", "--target", "arduino", "-o"])
        .arg(&display)
        .arg(root.join("examples/iot/display.ely"))
        .output()
        .unwrap();
    assert!(out.status.success() && display.join("build/display.ino.bin").exists(), "{}", String::from_utf8_lossy(&out.stderr));
    // With MQTT (over the board's WiFiClient).
    let mqtt = dir.with_file_name("mqtt");
    let out = Command::new(env!("CARGO_BIN_EXE_elysium"))
        .args(["build", "--target", "arduino", "-o"])
        .arg(&mqtt)
        .arg(root.join("examples/iot/mqtt.ely"))
        .output()
        .unwrap();
    assert!(out.status.success() && mqtt.join("build/mqtt.ino.bin").exists(), "{}", String::from_utf8_lossy(&out.stderr));
    let _ = std::fs::remove_dir_all(dir.parent().unwrap());
}

/// An Uno R3 can't hold an Elysium program: the build says which boards can.
#[test]
fn an_uno_r3_says_which_boards_to_use() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let out = Command::new(env!("CARGO_BIN_EXE_elysium"))
        .args(["build", "--target", "arduino", "--board", "arduino:avr:uno", "-o"])
        .arg(std::env::temp_dir().join(format!("ely-uno-{}", std::process::id())))
        .arg(root.join("examples/iot/blink.ely"))
        .output()
        .unwrap();
    assert!(!out.status.success());
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(err.contains("esp32:esp32:esp32") && err.contains("no C++ standard library"), "{}", err);
}
