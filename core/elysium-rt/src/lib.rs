//! Elysium runtime for the native target.
//!
//! Generated Rust programs (decision 23) use [`prelude`]: values, the
//! operations on them, and the standard modules. The older modules (`arc`,
//! `task`, `channel`, `ui`) are kept for later typed code; [`fast`] has the typed fast paths.
//!
//! ```
//! use elysium_rt::prelude::*;
//! assert_eq!(show(&add(V::Int(2), V::Int(3)).ok().unwrap()), "5");
//! ```

pub mod arc;
pub mod channel;
pub mod fast;
pub mod ffi;
pub mod fiber;
pub mod game;
pub mod game3d;
pub mod gltf;
pub mod gpio;
pub mod i2c;
pub mod mqtt;
pub mod tcp;
pub mod timer;
pub mod nav;
pub mod sqlite;
pub mod spi;
pub mod game_ui;
#[cfg(feature = "gpu")]
mod game_window;
#[cfg(feature = "gpu")]
mod pads;
pub mod host;
pub mod interop;
pub mod modules;
pub mod screen;
pub mod server;
pub mod spawn;
pub mod storage;
pub mod share;
pub mod jscompat;
pub mod task;
pub mod theme;
#[cfg(feature = "game")]
pub(crate) mod video;
pub mod ui;
pub mod value;

pub mod prelude {
    pub use crate::modules::{call_mod, mod_value};
    pub use crate::spawn::spawn_task;
    pub use crate::value::*;
    pub use std::cell::RefCell;
    pub use std::rc::Rc;
}
