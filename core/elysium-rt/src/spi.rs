//! `spi`: talk to a device on the SPI bus (a display, an SD card, an
//! analog-to-digital converter such as the MCP3008). SPI is full duplex:
//! for each byte sent, one comes back.
//!
//! - `spi.transfer(chip, bytes, speedHz?, mode?) -> [Int]`: select the
//!   device, send the bytes, and give the bytes that came back (as many).
//!   `chip` is the chip select: 0 or 1 on a Raspberry Pi (CE0, CE1:
//!   `/dev/spidev0.0` and `.1`), the CS pin on an ESP32. `speedHz` is 1 MHz
//!   by default, and `mode` (0 to 3, the clock's polarity and phase) 0.
//!
//! On a Raspberry Pi (Linux) it goes through the kernel's `/dev/spidevB.C`
//! device; the `--target arduino` build uses the board's SPI library. With
//! `ELYSIUM_GPIO=sim` each transfer is written to stderr
//! (`spi: chip 0 transfer [1, 128, 0]`) and zeros come back, on every target.

use crate::value::*;

fn simulated() -> bool {
    std::env::var("ELYSIUM_GPIO").map(|v| v == "sim").unwrap_or(false)
}

fn int_in(v: Option<&V>, low: i64, high: i64, what: &str) -> Result<i64, Ctl> {
    match v {
        Some(V::Int(n)) if (low..=high).contains(n) => Ok(*n),
        other => Err(Ctl::Panic(format!("{} is a number from {} to {}, not {}", what, low, high, other.map(show).unwrap_or_else(|| "nothing".into())))),
    }
}

fn bytes_of(v: Option<&V>) -> Result<Vec<u8>, Ctl> {
    let byte = |v: &V| match v {
        V::Int(n) if (0..=255).contains(n) => Ok(*n as u8),
        other => Err(Ctl::Panic(format!("a byte is a number from 0 to 255, not {}", show(other)))),
    };
    match v {
        Some(V::List(l)) => l.borrow().iter().map(byte).collect(),
        other => Err(Ctl::Panic(format!("spi.transfer sends a list of bytes, not {}", other.map(show).unwrap_or_else(|| "nothing".into())))),
    }
}

pub fn call(name: &str, a: &[V]) -> Option<R> {
    if name != "transfer" {
        return None;
    }
    let run = || -> R {
        let chip = int_in(a.first(), 0, 63, "the chip select")? as u8;
        let data = bytes_of(a.get(1))?;
        let speed = match a.get(2) {
            None | Some(V::Nil) => 1_000_000,
            v => int_in(v, 1_000, 80_000_000, "the SPI speed in Hz")? as u32,
        };
        let mode = match a.get(3) {
            None | Some(V::Nil) => 0,
            v => int_in(v, 0, 3, "the SPI mode")? as u8,
        };
        let got = if simulated() {
            let shown = data.iter().map(|b| b.to_string()).collect::<Vec<_>>().join(", ");
            write_err(&format!("spi: chip {} transfer [{}]\n", chip, shown));
            vec![0; data.len()]
        } else {
            hw::transfer(chip, &data, speed, mode)?
        };
        Ok(list(got.into_iter().map(|b| V::Int(b as i64)).collect()))
    };
    Some(run())
}

/// The bus of a Linux board: `/dev/spidev0.<chip>` (the header's pins 19,
/// 21, 23 and 24 or 26 on a Raspberry Pi), or ELYSIUM_SPI_BUS's number.
#[cfg(target_os = "linux")]
mod hw {
    use crate::value::Ctl;
    use std::os::fd::AsRawFd;

    // linux/spi/spidev.h: _IOW('k', 0, char[32]) and _IOW('k', 1, u8).
    const SPI_IOC_MESSAGE_1: u64 = 0x4020_6b00;
    const SPI_IOC_WR_MODE: u64 = 0x4001_6b01;

    #[repr(C)]
    #[derive(Default)]
    pub(super) struct Transfer {
        tx_buf: u64,
        rx_buf: u64,
        len: u32,
        speed_hz: u32,
        delay_usecs: u16,
        bits_per_word: u8,
        cs_change: u8,
        tx_nbits: u8,
        rx_nbits: u8,
        word_delay_usecs: u8,
        pad: u8,
    }

    pub fn transfer(chip: u8, out: &[u8], speed: u32, mode: u8) -> Result<Vec<u8>, Ctl> {
        let bus = std::env::var("ELYSIUM_SPI_BUS").unwrap_or_else(|_| "0".to_string());
        let path = format!("/dev/spidev{}.{}", bus, chip);
        let f = std::fs::OpenOptions::new().read(true).write(true).open(&path).map_err(|e| {
            Ctl::Panic(match e.raw_os_error() {
                Some(libc::ENOENT) => format!(
                    "there's no SPI device at {} (on a Raspberry Pi turn SPI on: `sudo raspi-config`, Interface Options, SPI; a Pi has chips 0 and 1; ELYSIUM_GPIO=sim runs the program without it)",
                    path
                ),
                Some(libc::EACCES) | Some(libc::EPERM) => format!("can't open {}: {} (add the user to the `spi` group, or run it with sudo)", path, e),
                _ => format!("can't open {}: {}", path, e),
            })
        })?;
        // SAFETY: SPI_IOC_WR_MODE reads one byte.
        if unsafe { libc::ioctl(f.as_raw_fd(), SPI_IOC_WR_MODE as _, &mode) } < 0 {
            return Err(Ctl::Panic(format!("can't set SPI mode {} on {}: {}", mode, path, std::io::Error::last_os_error())));
        }
        let mut got = vec![0u8; out.len()];
        if out.is_empty() {
            return Ok(got);
        }
        let t = Transfer {
            tx_buf: out.as_ptr() as u64,
            rx_buf: got.as_mut_ptr() as u64,
            len: out.len() as u32,
            speed_hz: speed,
            bits_per_word: 8,
            ..Default::default()
        };
        // SAFETY: SPI_IOC_MESSAGE(1) reads one Transfer, laid out as the
        // kernel's; both buffers hold `len` bytes and live past the call.
        if unsafe { libc::ioctl(f.as_raw_fd(), SPI_IOC_MESSAGE_1 as _, &t) } < 0 {
            return Err(Ctl::Panic(format!("the SPI transfer on {} failed: {}", path, std::io::Error::last_os_error())));
        }
        Ok(got)
    }

    #[cfg(test)]
    mod tests {
        /// The struct matches linux/spi/spidev.h (32 bytes, as the ioctl's number says).
        #[test]
        fn layout_matches_the_kernel() {
            assert_eq!(std::mem::size_of::<super::Transfer>(), 32);
        }
    }
}

#[cfg(not(target_os = "linux"))]
mod hw {
    use crate::value::Ctl;

    pub fn transfer(_chip: u8, _out: &[u8], _speed: u32, _mode: u8) -> Result<Vec<u8>, Ctl> {
        Err(Ctl::Panic(
            "this computer has no SPI bus (a Raspberry Pi has one, and an Arduino or ESP32 with --target arduino); ELYSIUM_GPIO=sim runs the program without it".to_string(),
        ))
    }
}
