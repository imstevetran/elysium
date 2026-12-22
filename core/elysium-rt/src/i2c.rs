//! `i2c`: talk to a sensor or a display on the I2C bus (two wires, many
//! devices, each at its own address). On a Raspberry Pi (Linux) it goes
//! through the kernel's `/dev/i2c-N` device, with no library to install;
//! the `--target arduino` build uses the board's Wire library instead.
//!
//! - `i2c.write(address, bytes)`: send bytes to a device
//! - `i2c.read(address, count) -> [Int]`: read bytes from it
//! - `i2c.readRegister(address, register, count) -> [Int]`: the usual way
//!   to read a sensor: name a register, then read from it (in one go)
//!
//! With `ELYSIUM_GPIO=sim` a program runs without a board: each transfer is
//! written to stderr (`i2c: 0x23 write [16]`) and reads give zeros, the same
//! on every target.

use crate::value::*;

fn simulated() -> bool {
    std::env::var("ELYSIUM_GPIO").map(|v| v == "sim").unwrap_or(false)
}

fn note(line: &str) {
    write_err(&format!("i2c: {}\n", line));
}

fn hex(address: u16) -> String {
    format!("0x{:02x}", address)
}

fn address_of(a: &[V]) -> Result<u16, Ctl> {
    match a.first() {
        Some(V::Int(n)) if (0..=0x7f).contains(n) => Ok(*n as u16),
        other => Err(Ctl::Panic(format!(
            "an I2C address is a number from 0 to 127 (0x00 to 0x7f), not {}",
            other.map(show).unwrap_or_else(|| "nothing".into())
        ))),
    }
}

fn byte(v: &V) -> Result<u8, Ctl> {
    match v {
        V::Int(n) if (0..=255).contains(n) => Ok(*n as u8),
        other => Err(Ctl::Panic(format!("a byte is a number from 0 to 255, not {}", show(other)))),
    }
}

fn bytes_of(v: Option<&V>) -> Result<Vec<u8>, Ctl> {
    match v {
        Some(V::List(l)) => l.borrow().iter().map(byte).collect(),
        Some(V::Int(_)) => Ok(vec![byte(v.unwrap())?]),
        other => Err(Ctl::Panic(format!("i2c.write sends a list of bytes, not {}", other.map(show).unwrap_or_else(|| "nothing".into())))),
    }
}

fn count_of(v: Option<&V>) -> Result<usize, Ctl> {
    match v {
        Some(V::Int(n)) if (0..=4096).contains(n) => Ok(*n as usize),
        other => Err(Ctl::Panic(format!("how many bytes to read is a number from 0 up, not {}", other.map(show).unwrap_or_else(|| "nothing".into())))),
    }
}

fn shown(bytes: &[u8]) -> String {
    format!("[{}]", bytes.iter().map(|b| b.to_string()).collect::<Vec<_>>().join(", "))
}

fn as_list(bytes: Vec<u8>) -> V {
    list(bytes.into_iter().map(|b| V::Int(b as i64)).collect())
}

pub fn call(name: &str, a: &[V]) -> Option<R> {
    let run = || -> R {
        let address = address_of(a)?;
        match name {
            "write" => {
                let data = bytes_of(a.get(1))?;
                if simulated() {
                    note(&format!("{} write {}", hex(address), shown(&data)));
                    return Ok(V::Nil);
                }
                hw::transfer(address, &data, 0)?;
                Ok(V::Nil)
            }
            "read" => {
                let n = count_of(a.get(1))?;
                if simulated() {
                    note(&format!("{} read {}", hex(address), n));
                    return Ok(as_list(vec![0; n]));
                }
                Ok(as_list(hw::transfer(address, &[], n)?))
            }
            "readRegister" => {
                let register = byte(a.get(1).unwrap_or(&V::Nil))?;
                let n = count_of(a.get(2))?;
                if simulated() {
                    note(&format!("{} read {} from register {}", hex(address), n, register));
                    return Ok(as_list(vec![0; n]));
                }
                Ok(as_list(hw::transfer(address, &[register], n)?))
            }
            _ => unreachable!(),
        }
    };
    match name {
        "write" | "read" | "readRegister" => Some(run()),
        _ => None,
    }
}

/// The bus of a Linux board: `/dev/i2c-1` (the header's pins 3 and 5 on a
/// Raspberry Pi), or the one ELYSIUM_I2C_BUS names.
#[cfg(target_os = "linux")]
mod hw {
    use super::hex;
    use crate::value::Ctl;
    use std::cell::RefCell;
    use std::os::fd::AsRawFd;

    // linux/i2c-dev.h and linux/i2c.h.
    const I2C_RDWR: u64 = 0x0707;
    const I2C_M_RD: u16 = 0x0001;

    #[repr(C)]
    pub(super) struct Msg {
        addr: u16,
        flags: u16,
        len: u16,
        buf: *mut u8,
    }

    #[repr(C)]
    pub(super) struct RdwrData {
        msgs: *mut Msg,
        nmsgs: u32,
    }

    thread_local! {
        static BUS: RefCell<Option<std::fs::File>> = const { RefCell::new(None) };
    }

    fn bus() -> Result<std::fs::File, Ctl> {
        if let Some(f) = BUS.with(|b| b.borrow().as_ref().and_then(|f| f.try_clone().ok())) {
            return Ok(f);
        }
        let path = std::env::var("ELYSIUM_I2C_BUS").unwrap_or_else(|_| "/dev/i2c-1".to_string());
        let f = std::fs::OpenOptions::new().read(true).write(true).open(&path).map_err(|e| {
            Ctl::Panic(match e.raw_os_error() {
                Some(libc::ENOENT) => format!(
                    "there's no I2C bus at {} (on a Raspberry Pi turn it on: `sudo raspi-config`, Interface Options, I2C; ELYSIUM_I2C_BUS names another; ELYSIUM_GPIO=sim runs the program without it)",
                    path
                ),
                Some(libc::EACCES) | Some(libc::EPERM) => format!("can't open {}: {} (add the user to the `i2c` group, or run it with sudo)", path, e),
                _ => format!("can't open {}: {}", path, e),
            })
        })?;
        let keep = f.try_clone().map_err(|e| Ctl::Panic(format!("can't open {}: {}", path, e)))?;
        BUS.with(|b| *b.borrow_mut() = Some(keep));
        Ok(f)
    }

    /// Send `out` (if any), then read `n` bytes (if any), in one transfer.
    pub fn transfer(address: u16, out: &[u8], n: usize) -> Result<Vec<u8>, Ctl> {
        let f = bus()?;
        let mut send = out.to_vec();
        let mut got = vec![0u8; n];
        let mut msgs = Vec::new();
        if !send.is_empty() {
            msgs.push(Msg { addr: address, flags: 0, len: send.len() as u16, buf: send.as_mut_ptr() });
        }
        if n > 0 {
            msgs.push(Msg { addr: address, flags: I2C_M_RD, len: n as u16, buf: got.as_mut_ptr() });
        }
        if msgs.is_empty() {
            return Ok(got);
        }
        let mut data = RdwrData { msgs: msgs.as_mut_ptr(), nmsgs: msgs.len() as u32 };
        // SAFETY: I2C_RDWR reads RdwrData and its messages, laid out as the
        // kernel's; each message's buffer lives until the call returns.
        if unsafe { libc::ioctl(f.as_raw_fd(), I2C_RDWR as _, &mut data) } < 0 {
            let e = std::io::Error::last_os_error();
            return Err(Ctl::Panic(match e.raw_os_error() {
                Some(libc::ENXIO) | Some(libc::EREMOTEIO) | Some(libc::EIO) => {
                    format!("nothing answered at {} on the I2C bus: check the wiring and the address (`i2cdetect -y 1` lists them)", hex(address))
                }
                _ => format!("the I2C transfer to {} failed: {}", hex(address), e),
            }));
        }
        Ok(got)
    }

    #[cfg(test)]
    mod tests {
        /// The structs match linux/i2c-dev.h on a 64-bit board.
        #[test]
        fn layout_matches_the_kernel() {
            #[cfg(target_pointer_width = "64")]
            {
                assert_eq!(std::mem::size_of::<super::Msg>(), 16);
                assert_eq!(std::mem::size_of::<super::RdwrData>(), 16);
            }
        }
    }
}

#[cfg(not(target_os = "linux"))]
mod hw {
    use crate::value::Ctl;

    pub fn transfer(_address: u16, _out: &[u8], _n: usize) -> Result<Vec<u8>, Ctl> {
        Err(Ctl::Panic(
            "this computer has no I2C bus (a Raspberry Pi has one, and an Arduino or ESP32 with --target arduino); ELYSIUM_GPIO=sim runs the program without it".to_string(),
        ))
    }
}
