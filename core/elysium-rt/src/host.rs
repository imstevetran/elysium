//! What the runtime asks of the machine it runs on: the clock, randomness,
//! the time zone and waiting. Native programs ask the OS. In a browser
//! (wasm32-unknown-unknown) the page's JavaScript provides these four
//! imports from the module `env`; the generated `.js` glue does that.

// A core module's imports. The WebGPU build of a game asks the browser
// through wasm-bindgen instead, so its glue needs no `env`.
#[cfg(all(target_arch = "wasm32", not(feature = "webgpu")))]
#[link(wasm_import_module = "env")]
extern "C" {
    fn ely_host_now_ms() -> f64;
    fn ely_host_random() -> f64;
    fn ely_host_tz_offset_min(ms: f64) -> f64;
}

#[cfg(all(target_arch = "wasm32", feature = "webgpu"))]
unsafe fn ely_host_now_ms() -> f64 {
    js_sys::Date::now()
}

#[cfg(all(target_arch = "wasm32", feature = "webgpu"))]
unsafe fn ely_host_random() -> f64 {
    js_sys::Math::random()
}

/// JavaScript's offset is UTC minus local; this is local minus UTC.
#[cfg(all(target_arch = "wasm32", feature = "webgpu"))]
unsafe fn ely_host_tz_offset_min(ms: f64) -> f64 {
    -js_sys::Date::new(&ms.into()).get_timezone_offset()
}

/// Milliseconds since 1970 (UTC).
pub fn now_ms() -> f64 {
    #[cfg(target_arch = "wasm32")]
    unsafe {
        ely_host_now_ms()
    }
    #[cfg(not(target_arch = "wasm32"))]
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs_f64() * 1000.0).unwrap_or(0.0)
}

/// A seed for the runtime's random numbers.
pub fn seed() -> u64 {
    #[cfg(target_arch = "wasm32")]
    let s = unsafe { (ely_host_random() * 9007199254740992.0) as u64 };
    #[cfg(not(target_arch = "wasm32"))]
    let s = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos() as u64).unwrap_or(1);
    s | 1
}

/// The local time zone's offset from UTC, in seconds, at time `secs`.
pub fn tz_offset_secs(secs: i64) -> i32 {
    #[cfg(target_arch = "wasm32")]
    unsafe {
        (ely_host_tz_offset_min(secs as f64 * 1000.0) * 60.0) as i32
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        use chrono::{Offset as _, TimeZone as _};
        match chrono::Local.timestamp_opt(secs, 0) {
            chrono::LocalResult::Single(d) | chrono::LocalResult::Ambiguous(d, _) => d.offset().fix().local_minus_utc(),
            chrono::LocalResult::None => 0,
        }
    }
}

/// Wait. In a browser a core module can't block the page, so it returns at once.
pub fn sleep(secs: f64) {
    #[cfg(not(target_arch = "wasm32"))]
    std::thread::sleep(std::time::Duration::from_secs_f64(secs.max(0.0)));
    #[cfg(target_arch = "wasm32")]
    let _ = secs;
}
