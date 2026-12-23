//! CLI helpers: test, highlight, lint, doc, dep-graph, gen-test, port-js.

use std::fs;
use std::path::PathBuf;

use crate::ast;
use crate::codegen_tools;
use crate::error;
use crate::highlighter;
use crate::linter;
use crate::parser;
use crate::port_js;
use crate::test_runner;

use super::source::read_source;

/// Where `elysium test` looks with no path: the folder of the project's
/// entry (elysium.json), else `src/`, else the current folder.
pub fn default_test_dir() -> PathBuf {
    let entry = std::fs::read_to_string("elysium.json")
        .ok()
        .and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok())
        .and_then(|j| j.get("entry").and_then(|e| e.as_str()).map(PathBuf::from));
    if let Some(dir) = entry.as_ref().and_then(|e| e.parent()).filter(|d| !d.as_os_str().is_empty() && d.is_dir()) {
        return dir.to_path_buf();
    }
    if PathBuf::from("src").is_dir() {
        return PathBuf::from("src");
    }
    if PathBuf::from("core/examples").is_dir() && !PathBuf::from("elysium.json").exists() {
        return PathBuf::from("core/examples/"); // the Elysium repository's own
    }
    PathBuf::from(".")
}

pub fn cmd_test(path: &Option<PathBuf>, dry_run: bool, env: &str, target: &str) -> error::Result<()> {
    // A web page's specs run its JavaScript (on Node); Flutter's run its Dart.
    let target = match target {
        "web" => "js",
        "flutter" | "ios" | "android" => "dart",
        t => t,
    };
    if target != "js" && target != "native" && target != "dart" {
        return Err(error::CompileError::new(format!("unknown target `{}`: use js, dart, native, web or flutter", target)));
    }
    let test_path = path.as_ref().cloned().unwrap_or_else(default_test_dir);

    // Collect files to test
    let files: Vec<PathBuf> = if test_path.is_dir() {
        test_runner::find_test_files(&test_path)
    } else if test_path.exists() {
        vec![test_path]
    } else {
        println!("No test files found at {:?}.", test_path);
        return Ok(());
    };

    if files.is_empty() {
        println!("No test files found.");
        return Ok(());
    }

    if dry_run {
        for file in &files {
            println!("[{}]", file.display());
            let source = read_source(file)?;
            let report = test_runner::list_tests(&source)?;
            println!("{}", report);
        }
        return Ok(());
    }

    let mut all_passed = true;

    for file in &files {
        println!("[{}]", file.display());
        let source = read_source(file)?;

        // Run the specs for real, built for the target.
        let has_specs = crate::elyx::parse_file(file, &source)
            .map(|p| p.items.iter().any(|i| matches!(i.value, crate::ast::Item::Spec(_))))
            .unwrap_or(true);
        if !has_specs {
            println!("  (no specs found)");
            continue;
        }
        let run = match target {
            "js" => super::compile::run_js_status(file, env, true),
            "dart" => super::compile::run_dart_status(file, env, true),
            _ => super::compile::run_native_status(file, env, true),
        };
        match run {
            Ok(0) => {}
            Ok(_) => all_passed = false,
            Err(e) => {
                // With its place, as `elysium check` shows it.
                eprintln!("  Error: {}", e.message);
                eprint!("{}", e.place());
                all_passed = false;
            }
        }
    }

    println!(
        "\nSummary: {} across {} file(s)",
        if all_passed { "ALL TESTS PASSED ✓" } else { "SOME TESTS FAILED ✗" },
        files.len()
    );

    if all_passed {
        Ok(())
    } else {
        Err(error::CompileError::new("Some tests failed"))
    }
}
pub fn highlight_file(
    file: &PathBuf,
    format: &str,
    output: &Option<PathBuf>,
) -> error::Result<()> {
    let source = read_source(file)?;

    match format {
        "ansi" => {
            highlighter::print_ansi(&source)
                .map_err(|e| error::CompileError::new(format!("Failed to write output: {}", e)))
        }
        "html" => {
            let html = highlighter::to_html(&source);
            if let Some(out_path) = output {
                fs::write(out_path, html)
                    .map_err(|e| error::CompileError::new(format!("Failed to write file: {}", e)))
            } else {
                println!("{}", html);
                Ok(())
            }
        }
        other => Err(error::CompileError::new(format!(
            "Unknown format '{}'. Use 'ansi' or 'html'.",
            other
        ))),
    }
}

pub fn lint_file(file: &PathBuf, format: &str) -> error::Result<()> {
    let source = read_source(file)?;

    match format {
        "text" => {
            let mut parser = parser::Parser::new(&source);
            match parser.parse_program() {
                Ok(program) => {
                    let result = linter::lint(&source, &program);
                    if result.diagnostics.is_empty() {
                        println!("No lint issues found.");
                    } else {
                        for diag in &result.diagnostics {
                            let line = source[..diag.offset].lines().count();
                            let prefix = diag.severity.prefix();
                            let help = diag
                                .help
                                .as_ref()
                                .map(|h| format!("\n  help: {}", h))
                                .unwrap_or_default();
                            println!(
                                "  {}[{}]: {} (line {}){}",
                                prefix, diag.rule_id, diag.message, line, help
                            );
                        }
                        println!("\nFound {} issue(s).", result.diagnostics.len());
                    }
                }
                Err(parse_err) => {
                    eprintln!("Parse error: {}", parse_err.message);
                    let result = linter::lint(&source, &ast::Program { items: vec![] });
                    for diag in &result.diagnostics {
                        let line = source[..diag.offset].lines().count();
                        let prefix = diag.severity.prefix();
                        println!("  {}[{}]: {} (line {})", prefix, diag.rule_id, diag.message, line);
                    }
                }
            }
            Ok(())
        }
        "json" => {
            let mut parser = parser::Parser::new(&source);
            match parser.parse_program() {
                Ok(program) => {
                    let result = linter::lint(&source, &program);
                    println!("[");
                    for (i, diag) in result.diagnostics.iter().enumerate() {
                        if i > 0 {
                            println!(",");
                        }
                        println!(
                            r#"  {{"severity":"{}","rule_id":"{}","message":"{}","offset":{},"length":{}}}"#,
                            diag.severity.prefix(),
                            diag.rule_id,
                            diag.message.replace('"', r#"\""#),
                            diag.offset,
                            diag.length
                        );
                    }
                    println!("]");
                }
                Err(e) => {
                    println!(
                        r#"[{{"severity":"error","rule_id":"parse-error","message":"{}"}}]"#,
                        e.message.replace('"', r#"\""#)
                    );
                }
            }
            Ok(())
        }
        other => Err(error::CompileError::new(format!(
            "Unknown format '{}'. Use 'text' or 'json'.",
            other
        ))),
    }
}

// ============================================================================
// Doc, Dep-Graph, Gen-Test
// ============================================================================

pub fn doc_file(file: &PathBuf, output: &Option<PathBuf>) -> error::Result<()> {
    let source = read_source(file)?;
    let program = codegen_tools::parse_source(&source)?;
    let md = codegen_tools::generate_doc(&source, &program);

    if let Some(out_path) = output {
        fs::write(out_path, md)
            .map_err(|e| error::CompileError::new(format!("Failed to write doc: {}", e)))
    } else {
        println!("{}", md);
        Ok(())
    }
}

pub fn dep_graph_file(file: &PathBuf, format: &str, output: &Option<PathBuf>) -> error::Result<()> {
    let source = read_source(file)?;
    let file_name = file.to_string_lossy().to_string();
    let program = codegen_tools::parse_source(&source)?;

    match format {
        "dot" => {
            let dot = codegen_tools::render_dot(&file_name, &program);
            if let Some(out_path) = output {
                fs::write(out_path, dot)
                    .map_err(|e| error::CompileError::new(format!("Failed to write DOT: {}", e)))
            } else {
                println!("{}", dot);
                Ok(())
            }
        }
        "json" => {
            let json = codegen_tools::render_json(&file_name, &program);
            if let Some(out_path) = output {
                fs::write(out_path, json)
                    .map_err(|e| error::CompileError::new(format!("Failed to write JSON: {}", e)))
            } else {
                println!("{}", json);
                Ok(())
            }
        }
        other => Err(error::CompileError::new(format!(
            "Unknown format '{}'. Use 'dot' or 'json'.",
            other
        ))),
    }
}

pub fn gen_test_file(file: &PathBuf, output: &Option<PathBuf>) -> error::Result<()> {
    let source = read_source(file)?;
    let file_name = file.to_string_lossy().to_string();
    let program = codegen_tools::parse_source(&source)?;
    let tests = codegen_tools::generate_tests(&file_name, &source, &program);

    if let Some(out_path) = output {
        fs::write(out_path, tests)
            .map_err(|e| error::CompileError::new(format!("Failed to write tests: {}", e)))
    } else {
        println!("{}", tests);
        Ok(())
    }
}

pub fn port_js_file(file: &PathBuf, output: &Option<PathBuf>, lang: &Option<String>) -> error::Result<()> {
    port_js::port_js_file(file.as_path(), output.as_ref().map(|p| p.as_path()), lang)
}

/// `elysium fmt`: format the Elysium files in `paths` (files or folders;
/// the current folder when none), or with `check` only say which aren't.
pub fn format_paths(paths: &[PathBuf], check: bool) -> error::Result<()> {
    let roots = if paths.is_empty() { vec![PathBuf::from(".")] } else { paths.to_vec() };
    let mut files = Vec::new();
    for root in &roots {
        collect_sources(root, &mut files);
    }
    let (mut changed, mut failed) = (Vec::new(), Vec::new());
    for file in &files {
        let Ok(text) = std::fs::read_to_string(file) else { continue };
        let markup = file.extension().is_some_and(|e| e == "elyx");
        match crate::formatter::format(&text, markup) {
            Ok(done) if done != text => {
                if !check {
                    std::fs::write(file, &done).map_err(|e| error::CompileError::new(format!("couldn't write {}: {}", file.display(), e)))?;
                }
                changed.push(file.display().to_string());
            }
            Ok(_) => {}
            Err(why) => failed.push(format!("{}: {}", file.display(), why)),
        }
    }
    for f in &failed {
        eprintln!("{}", f);
    }
    if check {
        for f in &changed {
            println!("not formatted: {}", f);
        }
        if !changed.is_empty() {
            return Err(error::CompileError::new(format!("{} file{} not formatted (run `elysium fmt`)", changed.len(), if changed.len() == 1 { "" } else { "s" })));
        }
    } else if !changed.is_empty() {
        println!("Formatted {} file{}.", changed.len(), if changed.len() == 1 { "" } else { "s" });
    }
    if !failed.is_empty() {
        return Err(error::CompileError::new("some files couldn't be formatted"));
    }
    Ok(())
}

/// The .ely and .elyx files at `path` (or under it, leaving out build
/// output, installed packages and hidden folders).
fn collect_sources(path: &std::path::Path, out: &mut Vec<PathBuf>) {
    if path.is_file() {
        if path.extension().is_some_and(|e| e == "ely" || e == "elyx") {
            out.push(path.to_path_buf());
        }
        return;
    }
    let Ok(entries) = std::fs::read_dir(path) else { return };
    let mut entries: Vec<_> = entries.flatten().map(|e| e.path()).collect();
    entries.sort();
    for p in entries {
        let name = p.file_name().and_then(|n| n.to_str()).unwrap_or("");
        if p.is_dir() && (name.starts_with('.') || matches!(name, "target" | "elysium_modules" | "node_modules" | "build")) {
            continue;
        }
        collect_sources(&p, out);
    }
}
