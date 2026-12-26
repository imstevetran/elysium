//! Compiler driver: parse, desugar, compile, and CLI command implementations.

pub mod cli;

mod arduino;
mod commands;
pub mod compat;
mod compile;
mod dev;
pub use dev::dev;
pub use compile::clean_cache;
mod native_ui;
pub mod new_project;
pub mod templates;
pub mod options;
pub mod record;
pub(crate) mod desugar;
pub(crate) mod platform;
pub mod targets;
pub(crate) mod imports;
pub use imports::find_import_file;
/// A source file's text (for tools that read the program, such as `elysium diagram`).
pub fn read_source_text(file: &std::path::Path) -> crate::error::Result<String> {
    source::read_source(&file.to_path_buf())
}
mod lsp;
mod mcp;
pub use mcp::docs as mcp_docs;
pub use mcp::serve as serve_mcp;
pub use lsp::serve as serve_lsp;
mod source;
mod stubs;
pub mod stylesheet;

pub use commands::{
    cmd_test, default_test_dir, dep_graph_file, doc_file, gen_test_file, highlight_file, lint_file, port_js_file, format_paths};
pub use compile::{build_dart, build_flutter, build_js, build_native, check_file, diagnose, js_of_source, run_dart, run_js, run_native, run_native_status, Playground};
pub use targets::{build_for, run_for, TARGETS};
pub use source::is_elyx_file;
pub use stubs::resolve_env_alias;

/// `elysium diagram`: print the diagram, or write it to `out` (.html is a
/// page that draws it, .md a Markdown block, anything else Mermaid).
/// `elysium hardware [Board] [--file app.ely]`.
pub fn hardware(name: Option<&str>, file: Option<&std::path::Path>) -> crate::error::Result<()> {
    use crate::middle::hardware as hw;
    let program = match file {
        Some(f) => {
            let path = f.to_path_buf();
            if source::has_imports(&path)? {
                imports::load_with_imports(&path)?.1
            } else {
                crate::elyx::parse_file(&path, &source::read_source(&path)?)?
            }
        }
        None => crate::frontend::ast::Program { items: vec![] },
    };
    match name {
        Some(n) => print!("{}", hw::describe(&program, n)?),
        None => {
            println!("Device profiles: {}", hw::profile_names(&program).join(", "));
            println!("Hardware kinds: {}", hw::kind_names(&program).join(", "));
            println!("Show one with `elysium hardware <profile>`; declare your own board with `profile MyBoard: Esp32S3 {{ ... }}`.");
        }
    }
    Ok(())
}

pub fn diagram(kind: &str, file: &std::path::Path, func: Option<&str>, out: Option<&std::path::Path>) -> crate::error::Result<()> {
    use crate::tools::diagram as d;
    let mermaid = d::diagram(kind, file, func)?;
    let Some(out) = out else {
        print!("{}", mermaid);
        return Ok(());
    };
    let title = format!("{}: {}", file.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default(), kind);
    let text = match out.extension().and_then(|e| e.to_str()) {
        Some("html") | Some("htm") => d::as_html(&title, &mermaid),
        Some("md") | Some("markdown") => d::as_markdown(&mermaid),
        _ => mermaid,
    };
    std::fs::write(out, text).map_err(|e| crate::error::CompileError::new(format!("couldn't write {}: {}", out.display(), e)))?;
    println!("Wrote {}", out.display());
    Ok(())
}
