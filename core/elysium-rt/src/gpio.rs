//! `gpio`: a board's pins. On a Raspberry Pi (Linux) the pins are driven
//! through the kernel's GPIO character device (`/dev/gpiochipN`, the v2
//! interface), the way libgpiod does it, with no library to install. On an
//! Arduino or ESP32 the `--target arduino` build calls the board's own
//! digitalWrite and friends instead (see the Arduino runtime).
//!
//! `ELYSIUM_GPIO=sim` runs a program without a board: each pin change is
//! written to stderr (`gpio: pin 17 on`), an input reads as its pull (high
//! with a pull-up, else low), and analog inputs read 0. Every target writes
//! the same lines, which is how the tests check them.
//!
//! - `gpio.output(pin)`, `gpio.input(pin, pull?)` with pull "up", "down" or
//!   "none" (the default)
//! - `gpio.write(pin, on)`, `gpio.read(pin) -> Bool`
//! - `gpio.analogRead(pin) -> Int` (a board with analog inputs: Arduino,
//!   ESP32; a Raspberry Pi has none)
//! - `gpio.pwm(pin, duty)` with duty from 0 to 1 (Arduino, ESP32)

use crate::value::*;
use std::cell::RefCell;
use std::collections::HashMap;

#[derive(Clone, Copy, PartialEq, Debug)]
enum Mode {
    Output,
    Input(Pull),
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Pull {
    Up,
    Down,
    None,
}

thread_local! {
    /// Pins set up so far: their mode, and (simulated) their level.
    static PINS: RefCell<HashMap<i64, (Mode, bool)>> = RefCell::new(HashMap::new());
}

fn simulated() -> bool {
    std::env::var("ELYSIUM_GPIO").map(|v| v == "sim").unwrap_or(false)
}

fn note(line: &str) {
    write_err(&format!("gpio: {}\n", line));
}

fn pin_of(a: &[V], i: usize) -> Result<i64, Ctl> {
    match a.get(i) {
        Some(V::Int(n)) if *n >= 0 => Ok(*n),
        Some(V::Float(f)) if *f >= 0.0 && f.fract() == 0.0 => Ok(*f as i64),
        other => Err(Ctl::Panic(format!("a pin is a number from 0 up, not {}", other.map(show).unwrap_or_else(|| "nothing".into())))),
    }
}

fn mode_of(pin: i64) -> Option<(Mode, bool)> {
    PINS.with(|p| p.borrow().get(&pin).copied())
}

fn set(pin: i64, mode: Mode, level: bool) {
    PINS.with(|p| {
        p.borrow_mut().insert(pin, (mode, level));
    });
}

pub fn call(name: &str, a: &[V]) -> Option<R> {
    Some(match name {
        "output" => (|| {
            let pin = pin_of(a, 0)?;
            set(pin, Mode::Output, false);
            if simulated() {
                note(&format!("pin {} output", pin));
                return Ok(V::Nil);
            }
            hw::setup(pin, Mode::Output)?;
            Ok(V::Nil)
        })(),
        "input" => (|| {
            let pin = pin_of(a, 0)?;
            let pull = match a.get(1).map(show).as_deref() {
                None | Some("none") | Some("nil") | Some("") => Pull::None,
                Some("up") => Pull::Up,
                Some("down") => Pull::Down,
                Some(other) => return Err(Ctl::Panic(format!("a pull is \"up\", \"down\" or \"none\", not \"{}\"", other))),
            };
            set(pin, Mode::Input(pull), pull == Pull::Up);
            if simulated() {
                let p = match pull {
                    Pull::Up => " (pull up)",
                    Pull::Down => " (pull down)",
                    Pull::None => "",
                };
                note(&format!("pin {} input{}", pin, p));
                return Ok(V::Nil);
            }
            hw::setup(pin, Mode::Input(pull))?;
            Ok(V::Nil)
        })(),
        "write" => (|| {
            let pin = pin_of(a, 0)?;
            let on = truthy_pin(a.get(1));
            match mode_of(pin) {
                Some((Mode::Output, _)) => {}
                _ => return Err(Ctl::Panic(format!("pin {} isn't an output: call gpio.output({}) first", pin, pin))),
            }
            set(pin, Mode::Output, on);
            if simulated() {
                note(&format!("pin {} {}", pin, if on { "on" } else { "off" }));
                return Ok(V::Nil);
            }
            hw::write(pin, on)?;
            Ok(V::Nil)
        })(),
        "read" => (|| {
            let pin = pin_of(a, 0)?;
            let Some((mode, level)) = mode_of(pin) else {
                return Err(Ctl::Panic(format!("pin {} isn't set up: call gpio.input({}) first", pin, pin)));
            };
            if simulated() {
                return Ok(V::Bool(level));
            }
            let _ = mode;
            Ok(V::Bool(hw::read(pin)?))
        })(),
        "analogRead" => (|| {
            let pin = pin_of(a, 0)?;
            if simulated() {
                return Ok(V::Int(0));
            }
            #[cfg(not(target_os = "linux"))]
            {
                let _ = pin;
                return hw::none();
            }
            #[cfg(target_os = "linux")]
            Err(Ctl::Panic(format!("pin {}: this board has no analog inputs (a Raspberry Pi needs an ADC chip; Arduino and ESP32 have them)", pin)))
        })(),
        "pwm" => (|| {
            let pin = pin_of(a, 0)?;
            let duty = match a.get(1) {
                Some(V::Int(n)) => *n as f64,
                Some(V::Float(f)) => *f,
                _ => 0.0,
            }
            .clamp(0.0, 1.0);
            if simulated() {
                note(&format!("pin {} pwm {}%", pin, (duty * 100.0).round() as i64));
                return Ok(V::Nil);
            }
            #[cfg(not(target_os = "linux"))]
            {
                let _ = pin;
                return hw::none();
            }
            #[cfg(target_os = "linux")]
            Err(Ctl::Panic(format!("pin {}: pwm isn't available on this board yet (it is on Arduino and ESP32)", pin)))
        })(),
        _ => return None,
    })
}

fn truthy_pin(v: Option<&V>) -> bool {
    match v {
        Some(V::Bool(b)) => *b,
        Some(V::Int(n)) => *n != 0,
        Some(V::Float(f)) => *f != 0.0,
        _ => false,
    }
}

/// The pins of a Linux board, through the GPIO character device (v2).
#[cfg(target_os = "linux")]
mod hw {
    use super::{Mode, Pull};
    use crate::value::Ctl;
    use std::cell::RefCell;
    use std::collections::HashMap;
    use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};

    // linux/gpio.h, the v2 interface.
    const FLAG_INPUT: u64 = 1 << 2;
    const FLAG_OUTPUT: u64 = 1 << 3;
    const FLAG_PULL_UP: u64 = 1 << 8;
    const FLAG_PULL_DOWN: u64 = 1 << 9;
    const FLAG_BIAS_DISABLED: u64 = 1 << 10;

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct Attribute {
        id: u32,
        padding: u32,
        value: u64,
    }

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct ConfigAttribute {
        attr: Attribute,
        mask: u64,
    }

    #[repr(C)]
    struct LineConfig {
        flags: u64,
        num_attrs: u32,
        padding: [u32; 5],
        attrs: [ConfigAttribute; 10],
    }

    #[repr(C)]
    pub(super) struct LineRequest {
        offsets: [u32; 64],
        consumer: [u8; 32],
        config: LineConfig,
        num_lines: u32,
        event_buffer_size: u32,
        padding: [u32; 5],
        fd: i32,
    }

    #[repr(C)]
    pub(super) struct LineValues {
        bits: u64,
        mask: u64,
    }

    #[repr(C)]
    pub(super) struct ChipInfo {
        name: [u8; 32],
        label: [u8; 32],
        lines: u32,
    }

    const fn iowr(nr: u64, size: usize) -> u64 {
        (3 << 30) | ((size as u64) << 16) | (0xB4 << 8) | nr
    }
    const fn ior(nr: u64, size: usize) -> u64 {
        (2 << 30) | ((size as u64) << 16) | (0xB4 << 8) | nr
    }
    pub(super) const GET_CHIPINFO: u64 = ior(0x01, std::mem::size_of::<ChipInfo>());
    pub(super) const GET_LINE: u64 = iowr(0x07, std::mem::size_of::<LineRequest>());
    pub(super) const GET_VALUES: u64 = iowr(0x0E, std::mem::size_of::<LineValues>());
    pub(super) const SET_VALUES: u64 = iowr(0x0F, std::mem::size_of::<LineValues>());

    thread_local! {
        static CHIP: RefCell<Option<std::fs::File>> = const { RefCell::new(None) };
        /// Each pin's line, held while the program runs.
        static LINES: RefCell<HashMap<i64, OwnedFd>> = RefCell::new(HashMap::new());
    }

    fn fail(what: &str, e: std::io::Error) -> Ctl {
        let hint = match e.raw_os_error() {
            Some(libc::EACCES) | Some(libc::EPERM) => " (add the user to the `gpio` group, or run it with sudo)",
            Some(libc::EBUSY) => " (another program is using that pin)",
            _ => "",
        };
        Ctl::Panic(format!("{}: {}{}", what, e, hint))
    }

    /// The chip with the header's pins: ELYSIUM_GPIO_CHIP, else the first
    /// whose label is the SoC's pin controller (`pinctrl-…`), else gpiochip0.
    fn chip() -> Result<std::fs::File, Ctl> {
        if let Some(f) = CHIP.with(|c| c.borrow().as_ref().and_then(|f| f.try_clone().ok())) {
            return Ok(f);
        }
        let open = |p: &str| std::fs::OpenOptions::new().read(true).write(true).open(p);
        let path = match std::env::var("ELYSIUM_GPIO_CHIP") {
            Ok(p) => p,
            Err(_) => {
                let mut found = None;
                for n in 0..16 {
                    let p = format!("/dev/gpiochip{}", n);
                    let Ok(f) = open(&p) else { continue };
                    let mut info: ChipInfo = unsafe { std::mem::zeroed() };
                    // SAFETY: GET_CHIPINFO fills a ChipInfo, which is sized and laid out as the kernel's.
                    if unsafe { libc::ioctl(f.as_raw_fd(), GET_CHIPINFO as _, &mut info) } == 0 {
                        let label = String::from_utf8_lossy(&info.label).trim_end_matches('\0').to_string();
                        if label.starts_with("pinctrl-") {
                            found = Some(p);
                            break;
                        }
                    }
                }
                found.unwrap_or_else(|| "/dev/gpiochip0".to_string())
            }
        };
        let f = open(&path).map_err(|e| {
            if e.kind() == std::io::ErrorKind::NotFound {
                Ctl::Panic(format!("this computer has no GPIO pins ({} isn't there); ELYSIUM_GPIO=sim runs the program without them", path))
            } else {
                fail(&format!("can't open {}", path), e)
            }
        })?;
        let keep = f.try_clone().map_err(|e| fail("can't open the GPIO chip", e))?;
        CHIP.with(|c| *c.borrow_mut() = Some(keep));
        Ok(f)
    }

    pub fn setup(pin: i64, mode: Mode) -> Result<(), Ctl> {
        LINES.with(|l| l.borrow_mut().remove(&pin));
        let chip = chip()?;
        let mut req: LineRequest = unsafe { std::mem::zeroed() };
        req.offsets[0] = pin as u32;
        req.num_lines = 1;
        let name = b"elysium";
        req.consumer[..name.len()].copy_from_slice(name);
        req.config.flags = match mode {
            Mode::Output => FLAG_OUTPUT,
            Mode::Input(Pull::Up) => FLAG_INPUT | FLAG_PULL_UP,
            Mode::Input(Pull::Down) => FLAG_INPUT | FLAG_PULL_DOWN,
            Mode::Input(Pull::None) => FLAG_INPUT | FLAG_BIAS_DISABLED,
        };
        // SAFETY: GET_LINE reads and fills a LineRequest laid out as the kernel's.
        if unsafe { libc::ioctl(chip.as_raw_fd(), GET_LINE as _, &mut req) } != 0 {
            return Err(fail(&format!("can't set up pin {}", pin), std::io::Error::last_os_error()));
        }
        // SAFETY: on success the kernel gave a new file descriptor for the line.
        let fd = unsafe { OwnedFd::from_raw_fd(req.fd) };
        LINES.with(|l| l.borrow_mut().insert(pin, fd));
        Ok(())
    }

    fn line(pin: i64) -> Result<i32, Ctl> {
        LINES
            .with(|l| l.borrow().get(&pin).map(|f| f.as_raw_fd()))
            .ok_or_else(|| Ctl::Panic(format!("pin {} isn't set up", pin)))
    }

    pub fn write(pin: i64, on: bool) -> Result<(), Ctl> {
        let mut v = LineValues { bits: on as u64, mask: 1 };
        // SAFETY: SET_VALUES reads a LineValues laid out as the kernel's.
        if unsafe { libc::ioctl(line(pin)?, SET_VALUES as _, &mut v) } != 0 {
            return Err(fail(&format!("can't set pin {}", pin), std::io::Error::last_os_error()));
        }
        Ok(())
    }

    pub fn read(pin: i64) -> Result<bool, Ctl> {
        let mut v = LineValues { bits: 0, mask: 1 };
        // SAFETY: GET_VALUES fills a LineValues laid out as the kernel's.
        if unsafe { libc::ioctl(line(pin)?, GET_VALUES as _, &mut v) } != 0 {
            return Err(fail(&format!("can't read pin {}", pin), std::io::Error::last_os_error()));
        }
        Ok(v.bits & 1 == 1)
    }
}

/// A computer with no GPIO pins (macOS, Windows): say so, and how to try
/// the program anyway.
#[cfg(not(target_os = "linux"))]
mod hw {
    use super::Mode;
    use crate::value::Ctl;

    pub fn none<T>() -> Result<T, Ctl> {
        Err(Ctl::Panic(
            "this computer has no GPIO pins (they're on a Raspberry Pi, or an Arduino or ESP32 with --target arduino); ELYSIUM_GPIO=sim runs the program without them".to_string(),
        ))
    }
    pub fn setup(_pin: i64, _mode: Mode) -> Result<(), Ctl> {
        none()
    }
    pub fn write(_pin: i64, _on: bool) -> Result<(), Ctl> {
        none()
    }
    pub fn read(_pin: i64) -> Result<bool, Ctl> {
        none()
    }
}

#[cfg(test)]
mod tests {
    #[cfg(target_os = "linux")]
    #[test]
    fn the_kernels_layout() {
        use super::hw::*;
        // linux/gpio.h: struct gpio_v2_line_request is 592 bytes, and the
        // ioctl numbers are as libgpiod's.
        assert_eq!(std::mem::size_of::<LineRequest>(), 592);
        assert_eq!(GET_LINE, 0xC250_B407);
        assert_eq!(SET_VALUES, 0xC010_B40F);
        assert_eq!(GET_VALUES, 0xC010_B40E);
        assert_eq!(GET_CHIPINFO, 0x8044_B401);
    }
}
