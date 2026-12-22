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
        let text = String::from_utf8_lossy(&out.stdout).to_string();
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
    for name in ["classes", "switch", "record_returns", "for_loop", "numbers", "math", "destructure", "generic", "seal", "discount"] {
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
        let text = String::from_utf8_lossy(&out.stdout).to_string();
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
