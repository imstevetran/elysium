//! Options for the whole build, set once from the command line.

use std::sync::OnceLock;

#[derive(Clone, Copy, Debug, Default)]
pub struct BuildOptions {
    /// A build to ship: optimized, without symbols or debug info, and
    /// obfuscated where the target can be (Flutter, Android).
    pub release: bool,
    /// Put a web page's source maps, with the source, next to the page (to
    /// show the source on purpose). Without it they're kept privately.
    pub source_maps: bool,
}

static OPTIONS: OnceLock<BuildOptions> = OnceLock::new();

pub fn set(o: BuildOptions) {
    let _ = OPTIONS.set(o);
}

pub fn get() -> BuildOptions {
    OPTIONS.get().copied().unwrap_or_default()
}
