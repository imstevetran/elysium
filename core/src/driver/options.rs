//! Options for the whole build, set once from the command line.

use std::sync::OnceLock;

#[derive(Clone, Debug, Default)]
pub struct BuildOptions {
    /// A build to ship: optimized, without symbols or debug info, and
    /// obfuscated where the target can be (Flutter, Android).
    pub release: bool,
    /// Put a web page's source maps, with the source, next to the page (to
    /// show the source on purpose). Without it they're kept privately.
    pub source_maps: bool,
    /// `--target arduino`: the board (arduino-cli's FQBN, or `host` for
    /// this computer with simulated pins) and the port it's plugged into.
    pub board: Option<String>,
    pub port: Option<String>,
    /// A web page's screens at real paths (Some(true)) or in the hash
    /// (Some(false)), over elysium.json's ui.browser.paths.
    pub paths: Option<bool>,
    /// The folder a web page is served from (over ui.browser.base).
    pub base: Option<String>,
}

static OPTIONS: OnceLock<BuildOptions> = OnceLock::new();

pub fn set(o: BuildOptions) {
    let _ = OPTIONS.set(o);
}

pub fn get() -> BuildOptions {
    OPTIONS.get().cloned().unwrap_or_default()
}
