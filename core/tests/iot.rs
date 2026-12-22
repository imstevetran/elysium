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
