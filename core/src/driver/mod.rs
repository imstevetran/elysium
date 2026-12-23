//! Compiler driver: parse, desugar, compile, and CLI command implementations.

pub mod cli;

mod arduino;
mod commands;
mod compile;
mod dev;
pub use dev::dev;
pub use compile::clean_cache;
mod native_ui;
pub mod new_project;
pub mod options;
pub mod record;
pub(crate) mod desugar;
pub(crate) mod platform;
pub mod targets;
mod imports;
mod lsp;
pub use lsp::serve as serve_lsp;
mod source;
mod stubs;

pub use commands::{
    cmd_test, dep_graph_file, doc_file, gen_test_file, highlight_file, lint_file, port_js_file, format_paths};
pub use compile::{build_dart, build_flutter, build_js, build_native, check_file, diagnose, js_of_source, run_dart, run_js, run_native, run_native_status, Playground};
pub use targets::{build_for, run_for};
pub use source::is_elyx_file;
pub use stubs::resolve_env_alias;
