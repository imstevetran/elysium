//! Elysium 2.0 Runtime
//! This crate provides the runtime support for compiled Elysium programs.
//! It is linked into Elysium binaries for ARC, async scheduling, channels, and UI.
//!
//! ```
//! use elysium_rt::arc::Ref;
//! let val = Ref::new(42);
//! assert_eq!(*val.borrow().unwrap(), 42);
//! ```

pub mod arc;
pub mod task;
pub mod channel;
pub mod ui;
