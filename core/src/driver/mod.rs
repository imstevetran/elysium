//! Compiler driver: parse, desugar, compile, and CLI command implementations.

pub mod cli;

mod commands;
mod compile;
pub(crate) mod desugar;
pub(crate) mod platform;
pub mod targets;
mod elyx_cmd;
mod imports;
mod source;
mod stubs;

pub use commands::{
    cmd_test, dep_graph_file, doc_file, gen_test_file, highlight_file, lint_file, port_js_file,
};
pub use compile::{build_dart, build_flutter, build_js, build_native, check_file, compile_and_run, compile_file, run_dart, run_js, run_native, run_native_status};
pub use targets::{build_for, run_for};
pub use elyx_cmd::{build_elyx, check_elyx};
pub use source::is_elyx_file;
pub use stubs::resolve_env_alias;
