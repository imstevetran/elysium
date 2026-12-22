//! `--target arduino`: an Arduino sketch for a board (ESP32 by default),
//! built and uploaded by arduino-cli. `--board host` runs the same sketch
//! on this computer, its pins simulated, to try a program with no board.

use std::path::{Path, PathBuf};
use std::process::Command;

use super::compile::load_checked;
use crate::backend::arduino;
use crate::error::{CompileError, Result};

/// The board when none is named: the ESP32 DevKit, the commonest Wi-Fi board.
pub const DEFAULT_BOARD: &str = "esp32:esp32:esp32";

fn board() -> String {
    super::options::get().board.unwrap_or_else(|| DEFAULT_BOARD.to_string())
}

/// Boards whose C++ has no standard library (so no lists or text that grow).
fn check_board(fqbn: &str) -> Result<()> {
    if fqbn.starts_with("arduino:avr:") || fqbn.starts_with("arduino:megaavr:") {
        return Err(CompileError::new(format!(
            "{} (an AVR board like the Uno R3 or Nano) has 2 KB of memory and no C++ standard library, which an Elysium program needs. \
             Use an ESP32 board: an ESP32 DevKit (esp32:esp32:esp32), an ESP32-S3 (esp32:esp32:esp32s3), an ESP32-C3 (esp32:esp32:esp32c3) or an Arduino Nano ESP32 (arduino:esp32:nano_nora)",
            fqbn
        )));
    }
    Ok(())
}

/// Write the sketch: `<dir>/<dir name>.ino` and the runtime beside it.
pub fn write_sketch(file: &PathBuf, dir: &Path, env: &str) -> Result<PathBuf> {
    let (program, _) = load_checked(file, env, "arduino")?;
    let code = arduino::emit_program(&program)?;
    let name = dir.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| "sketch".into());
    std::fs::create_dir_all(dir).map_err(|e| CompileError::new(format!("couldn't make {}: {}", dir.display(), e)))?;
    let ino = dir.join(format!("{}.ino", name));
    std::fs::write(&ino, code).map_err(|e| CompileError::new(format!("couldn't write {}: {}", ino.display(), e)))?;
    std::fs::write(dir.join("elysium.h"), arduino::RUNTIME).map_err(|e| CompileError::new(format!("couldn't write the runtime: {}", e)))?;
    Ok(ino)
}

fn sketch_dir(file: &PathBuf, output: Option<PathBuf>) -> PathBuf {
    output.unwrap_or_else(|| {
        let stem = file.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_else(|| "app".into());
        file.with_file_name(format!("{}_arduino", stem))
    })
}

fn arduino_cli(args: &[&str]) -> Result<()> {
    let status = Command::new("arduino-cli").args(args).status().map_err(|e| {
        CompileError::new(format!(
            "couldn't start arduino-cli ({}). Install it (https://arduino.github.io/arduino-cli, or `brew install arduino-cli`), then the board's core: `arduino-cli core install esp32:esp32`",
            e
        ))
    })?;
    if status.success() {
        Ok(())
    } else {
        Err(CompileError::new(format!("`arduino-cli {}` failed", args.join(" "))))
    }
}

/// A board that isn't an ESP32 may build C++ without exceptions, which Elysium's errors need.
fn hint(e: CompileError, fqbn: &str) -> CompileError {
    if fqbn.starts_with("esp32:") || fqbn.starts_with("arduino:esp32:") {
        return e;
    }
    CompileError::new(format!(
        "{}. Elysium is tested on ESP32 boards; another board's core must compile C++ with exceptions (look for an \"exceptions\" option: `arduino-cli board details -b {}`)",
        e.message, fqbn
    ))
}

/// Wi-Fi and HTTPS take most of an ESP32's default 1.3 MB for the program:
/// a sketch that uses them gets the 1.9 MB layout (still with over-the-air
/// updates), unless the board was named with its options.
fn board_options(fqbn: &str, ino: &Path) -> Vec<String> {
    let net = std::fs::read_to_string(ino).is_ok_and(|s| s.contains("#define ELYSIUM_NET"));
    if !net || !fqbn.starts_with("esp32:") || fqbn.split(':').count() != 3 {
        return Vec::new();
    }
    let details = Command::new("arduino-cli").args(["board", "details", "-b", fqbn]).output();
    if details.is_ok_and(|d| String::from_utf8_lossy(&d.stdout).contains("PartitionScheme=min_spiffs")) {
        println!("Wi-Fi and HTTPS need room: the program gets 1.9 MB of flash (PartitionScheme=min_spiffs; `--board {}:PartitionScheme=...` picks another)", fqbn);
        return vec!["--board-options".into(), "PartitionScheme=min_spiffs".into()];
    }
    Vec::new()
}

fn has_arduino_cli() -> bool {
    Command::new("arduino-cli").arg("version").output().map(|o| o.status.success()).unwrap_or(false)
}

/// Build the sketch for the computer this runs on (`--board host`).
pub fn build_host(file: &PathBuf, env: &str) -> Result<PathBuf> {
    let dir = std::env::temp_dir().join(format!("elysium-arduino-{}", std::process::id())).join("sketch");
    let ino = write_sketch(file, &dir, env)?;
    let exe = dir.join(if cfg!(windows) { "sketch.exe" } else { "sketch" });
    let compiler = std::env::var("CXX").unwrap_or_else(|_| "c++".into());
    let out = Command::new(&compiler)
        .args(["-std=c++17", "-O1", "-DELYSIUM_HOST", "-x", "c++"])
        .arg(&ino)
        .arg("-o")
        .arg(&exe)
        .output()
        .map_err(|e| CompileError::new(format!("couldn't start the C++ compiler `{}` (set CXX to another): {}", compiler, e)))?;
    if !out.status.success() {
        return Err(CompileError::new(format!(
            "the sketch didn't compile on this computer (a bug in Elysium's Arduino target):\n{}",
            String::from_utf8_lossy(&out.stderr)
        )));
    }
    Ok(exe)
}

/// `elysium build --target arduino`: the sketch, and the board's firmware
/// when arduino-cli is installed.
pub fn build(file: &PathBuf, output: Option<PathBuf>, env: &str) -> Result<()> {
    let fqbn = board();
    if fqbn == "host" {
        let exe = build_host(file, env)?;
        let to = output.unwrap_or_else(|| file.with_extension(""));
        std::fs::copy(&exe, &to).map_err(|e| CompileError::new(format!("couldn't write {}: {}", to.display(), e)))?;
        println!("Wrote {} (the sketch for this computer, pins simulated)", to.display());
        return Ok(());
    }
    check_board(&fqbn)?;
    let dir = sketch_dir(file, output);
    let ino = write_sketch(file, &dir, env)?;
    if !has_arduino_cli() {
        println!("Wrote the sketch {} (arduino-cli builds it: `arduino-cli compile --fqbn {} {}`)", ino.display(), fqbn, dir.display());
        return Ok(());
    }
    let build = dir.join("build");
    let d = dir.to_string_lossy().to_string();
    let b = build.to_string_lossy().to_string();
    let options = board_options(&fqbn, &ino);
    let mut args: Vec<&str> = vec!["compile", "--fqbn", &fqbn];
    args.extend(options.iter().map(String::as_str));
    args.extend(["--output-dir", &b, &d]);
    arduino_cli(&args).map_err(|e| hint(e, &fqbn))?;
    println!("Wrote the sketch {} and its firmware in {} (for {})", ino.display(), build.display(), fqbn);
    Ok(())
}

/// `elysium run --target arduino`: build, upload to the board on `--port`,
/// and show what it prints. `--board host` runs it here instead.
pub fn run(file: &PathBuf, env: &str) -> Result<()> {
    let fqbn = board();
    if fqbn == "host" {
        let exe = build_host(file, env)?;
        let status = Command::new(&exe).status().map_err(|e| CompileError::new(format!("couldn't run the sketch: {}", e)))?;
        if let Some(dir) = exe.parent().and_then(|p| p.parent()) {
            let _ = std::fs::remove_dir_all(dir);
        }
        if !status.success() {
            std::process::exit(status.code().unwrap_or(1));
        }
        return Ok(());
    }
    check_board(&fqbn)?;
    let port = super::options::get().port.ok_or_else(|| {
        CompileError::new(
            "say which port the board is on: `--port /dev/ttyUSB0` (`arduino-cli board list` shows them). `--board host` runs the program on this computer with simulated pins"
                .to_string(),
        )
    })?;
    let dir = sketch_dir(file, None);
    let ino = write_sketch(file, &dir, env)?;
    let d = dir.to_string_lossy().to_string();
    let options = board_options(&fqbn, &ino);
    let mut args: Vec<&str> = vec!["compile", "--fqbn", &fqbn];
    args.extend(options.iter().map(String::as_str));
    args.extend(["--upload", "-p", &port, &d]);
    arduino_cli(&args).map_err(|e| hint(e, &fqbn))?;
    // What the program prints, until Ctrl-C.
    arduino_cli(&["monitor", "-p", &port, "-c", "baudrate=115200"])
}
