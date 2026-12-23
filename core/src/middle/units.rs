//! Units for hardware figures (`2.5 m`, `512 KB`, `60 Hz`, `1080p`).
//!
//! A figure is kept in its dimension's base unit (metres, bytes, hertz,
//! pixels, lines, seconds, volts, amperes, watts), so `512 KB <= 1 MB`
//! compares what it means, and a unit of another dimension (`accuracy <= 5 MB`)
//! is a mistake the compiler can name. A probe reports its figures in the
//! base units.

/// A unit's dimension and how many base units one of it is.
pub fn unit(name: &str) -> Option<(&'static str, f64)> {
    Some(match name {
        "mm" => ("length", 0.001),
        "cm" => ("length", 0.01),
        "m" => ("length", 1.0),
        "km" => ("length", 1000.0),
        "B" => ("data", 1.0),
        "KB" => ("data", 1024.0),
        "MB" => ("data", 1024.0 * 1024.0),
        "GB" => ("data", 1024.0 * 1024.0 * 1024.0),
        "TB" => ("data", 1024.0 * 1024.0 * 1024.0 * 1024.0),
        "Hz" | "fps" => ("frequency", 1.0),
        "kHz" => ("frequency", 1e3),
        "MHz" => ("frequency", 1e6),
        "GHz" => ("frequency", 1e9),
        "px" => ("pixels", 1.0),
        // Video lines: 720p, 1080p, 2160p.
        "p" => ("lines", 1.0),
        "us" => ("time", 1e-6),
        "ms" => ("time", 0.001),
        "s" => ("time", 1.0),
        "min" => ("time", 60.0),
        "mV" => ("voltage", 0.001),
        "V" => ("voltage", 1.0),
        "mA" => ("current", 0.001),
        "A" => ("current", 1.0),
        "mW" => ("power", 0.001),
        "W" => ("power", 1.0),
        "dBm" => ("signal", 1.0),
        "bit" | "bits" => ("bits", 1.0),
        _ => return None,
    })
}

/// The base unit of a dimension, for messages.
pub fn base(dimension: &str) -> &'static str {
    match dimension {
        "length" => "m",
        "data" => "B",
        "frequency" => "Hz",
        "pixels" => "px",
        "lines" => "p",
        "time" => "s",
        "voltage" => "V",
        "current" => "A",
        "power" => "W",
        "signal" => "dBm",
        "bits" => "bit",
        _ => "",
    }
}

/// A figure in its base unit (`512 KB` is 524288).
pub fn in_base(value: f64, unit_name: Option<&str>) -> f64 {
    match unit_name.and_then(unit) {
        Some((_, factor)) => value * factor,
        None => value,
    }
}

/// A figure as people write it: the largest unit of its dimension that
/// keeps it at 1 or more (`8 MB`, `2.5 m`, `240 MHz`).
pub fn show(value: f64, dimension: Option<&str>) -> String {
    let ladder: &[(&str, f64)] = match dimension {
        Some("data") => &[("TB", 1024.0 * 1024.0 * 1024.0 * 1024.0), ("GB", 1024.0 * 1024.0 * 1024.0), ("MB", 1024.0 * 1024.0), ("KB", 1024.0), ("B", 1.0)],
        Some("frequency") => &[("GHz", 1e9), ("MHz", 1e6), ("kHz", 1e3), ("Hz", 1.0)],
        Some("length") => &[("km", 1000.0), ("m", 1.0), ("cm", 0.01), ("mm", 0.001)],
        Some("time") => &[("min", 60.0), ("s", 1.0), ("ms", 0.001), ("us", 1e-6)],
        Some("voltage") => &[("V", 1.0), ("mV", 0.001)],
        Some("current") => &[("A", 1.0), ("mA", 0.001)],
        Some("power") => &[("W", 1.0), ("mW", 0.001)],
        Some(d) => return format!("{} {}", number(value), base(d)).replace(" p", "p"),
        None => return number(value),
    };
    for (name, factor) in ladder {
        if value.abs() >= *factor || *factor == ladder.last().unwrap().1 {
            return format!("{} {}", number(value / factor), name);
        }
    }
    number(value)
}

fn number(v: f64) -> String {
    if v.fract() == 0.0 && v.abs() < 1e15 {
        format!("{}", v as i64)
    } else {
        let s = format!("{:.3}", v);
        s.trim_end_matches('0').trim_end_matches('.').to_string()
    }
}

/// Whether `actual op wanted` holds.
pub fn holds(actual: f64, op: &str, wanted: f64) -> bool {
    match op {
        "<=" => actual <= wanted,
        ">=" => actual >= wanted,
        "<" => actual < wanted,
        ">" => actual > wanted,
        "==" => (actual - wanted).abs() < 1e-9,
        "!=" => (actual - wanted).abs() >= 1e-9,
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn figures_in_base_units() {
        assert_eq!(in_base(512.0, Some("KB")), 524288.0);
        assert_eq!(in_base(2.5, Some("m")), 2.5);
        assert_eq!(in_base(240.0, Some("MHz")), 240e6);
        assert_eq!(show(8.0 * 1024.0 * 1024.0, Some("data")), "8 MB");
        assert_eq!(show(240e6, Some("frequency")), "240 MHz");
        assert_eq!(show(2.5, Some("length")), "2.5 m");
        assert_eq!(show(1080.0, Some("lines")), "1080p");
        assert_eq!(show(5.0, None), "5");
        assert!(holds(3.1, "<=", 5.0) && !holds(3.1, ">=", 5.0));
    }
}
