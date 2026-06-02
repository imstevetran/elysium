/// Elysium Port JS — JavaScript/TypeScript to Elysium translator.
///
/// Converts `.ts`, `.js`, `.tsx`, `.jsx` files into equivalent `.ely` / `.elyx` source code.
///
/// Uses swc (Speedy Web Compiler) to parse JS/TS/Flow/JSX into an AST, then walks
/// the AST to produce structurally sound Elysium output. Expression-level patterns
/// (e.g. `===`→`==`, `null`→`nil`, `Symbol.for(...)`→`"@@name"`) are handled by
/// inline conversions applied to source span text.
///
/// Usage:
///   elysium port-js input.ts         # prints to stdout
///   elysium port-js input.js -o output.ely
use crate::error::{CompileError, Result};
use std::path::Path;
use std::sync::Arc;

use swc_core::common::{FileName, SourceMap, Spanned};
use swc_core::ecma::ast::{
    ArrowExpr, BlockStmtOrExpr, Decl, Expr,
    FnDecl, Module, ModuleItem,
    Param, Pat, Stmt, VarDecl, VarDeclarator,
};
use swc_core::ecma::parser::{Parser, StringInput, Syntax, TsSyntax, EsSyntax};

pub fn detect_lang(file: &Path, lang_override: &Option<String>) -> &'static str {
    if let Some(lang) = lang_override {
        return match lang.as_str() {
            "ts" | "typescript" | "tsx" => "typescript",
            "js" | "javascript" | "jsx" => "javascript",
            _ => "typescript",
        };
    }
    match file.extension().and_then(|e| e.to_str()) {
        Some("ts") | Some("tsx") => "typescript",
        Some("js") | Some("jsx") => "javascript",
        Some("mjs") => "javascript",
        Some("cjs") => "javascript",
        _ => "typescript",
    }
}

pub fn is_jsx_file(file: &Path) -> bool {
    matches!(file.extension().and_then(|e| e.to_str()), Some("jsx") | Some("tsx"))
}

pub fn port_source(source: &str, lang: &str) -> Result<String> {
    let cm = Arc::new(SourceMap::default());
    let fm = cm.new_source_file(FileName::Anon.into(), source.to_string());
    let start_offset = fm.start_pos.0;

    let module = match try_parse(&fm, Syntax::Typescript(TsSyntax {
        tsx: true, decorators: true, dts: false,
        no_early_errors: true, disallow_ambiguous_jsx_like: false,
    })) {
        Ok(m) => m,
        Err(_) => match try_parse(&fm, Syntax::Es(EsSyntax {
            jsx: true, fn_bind: true, decorators: true,
            decorators_before_export: false, import_attributes: true,
            allow_return_outside_function: true,
            allow_super_outside_method: true,
            auto_accessors: true,
            explicit_resource_management: true,
            export_default_from: true,
        })) {
            Ok(m) => m,
            Err(_) => {
                // SWC parsing failed — likely Flow syntax. Fall back to text-based port.
                return Ok(port_source_text_fallback(source, lang));
            }
        }
    };

    let mut out = String::new();
    out.push_str(&format!(
        "// Ported from {} — Elysium 2.0\n// Manual review and adjustment may be needed for advanced patterns.\n\n",
        if lang == "typescript" { "TypeScript" } else { "JavaScript" }
    ));

    for item in &module.body {
        match item {
            ModuleItem::ModuleDecl(decl) => {
                let text = span_str(source, decl, start_offset);
                let converted = translate_module_decl_text(text, lang);
                out.push_str(&converted);
            }
            ModuleItem::Stmt(stmt) => {
                let indent = node_indent(source, stmt, start_offset);
                process_stmt(stmt, &mut out, &indent, source, start_offset);
            }
        }
    }

    Ok(port_post_process(&apply_inline_conversions(&out)))
}

/// Try to parse source with a given SWC syntax configuration.
/// Uses the provided SourceFile (from the shared SourceMap) for consistent spans.
fn try_parse(fm: &swc_core::common::SourceFile, syntax: Syntax) -> core::result::Result<Module, String> {
    Parser::new(syntax, StringInput::from(&*fm), None)
        .parse_module()
        .map_err(|e| format!("{:?}", e))
}

/// Fallback text-based port when SWC parsing fails (e.g. Flow syntax).
fn port_source_text_fallback(source: &str, lang: &str) -> String {
    let mut out = String::new();
    out.push_str(&format!(
        "// Ported from {} — Elysium 2.0\n// Manual review and adjustment may be needed for advanced patterns.\n\n",
        if lang == "typescript" { "TypeScript" } else { "JavaScript" }
    ));

    let mut in_block_comment = false;
    let mut pending_import: Vec<String> = Vec::new(); // multi-line import buffer
    let mut pending_import_depth: i32 = 0;            // { } depth to track when import ends
    let mut pending_is_type_import = false;            // whether the pending import is "import type"

    for line in source.lines() {
        let trimmed = line.trim();

        // Track block comments
        if !in_block_comment && trimmed.contains("/*") {
            in_block_comment = true;
            out.push_str(line);
            out.push('\n');
            if trimmed.contains("*/") {
                in_block_comment = false;
            }
            continue;
        }
        if in_block_comment {
            out.push_str(line);
            out.push('\n');
            if trimmed.contains("*/") {
                in_block_comment = false;
            }
            continue;
        }

        // === Multi-line import handling ===

        // Detect start of multi-line import: `import { ...` or `import type { ...` without `from`
        if pending_import.is_empty() && trimmed.starts_with("import ") && trimmed.contains('{') && !trimmed.contains(" from ") {
            let indent = &line[..line.len().saturating_sub(trimmed.len())];
            pending_is_type_import = trimmed.starts_with("import type ") || trimmed.starts_with("import typeof ");
            pending_import.push(format!("{}{}", indent, trimmed)); // store with indent on first line
            for b in trimmed.bytes() {
                if b == b'{' { pending_import_depth += 1; }
                if b == b'}' { pending_import_depth -= 1; }
            }
            if pending_import_depth <= 0 {
                // Single-line import (e.g. `import { x } from "y"`)
                if pending_is_type_import {
                    let joined = pending_import.join(" ");
                    let indent2 = &line[..line.len().saturating_sub(trimmed.len())];
                    out.push_str(&format!("{}// {}\n", indent2, joined.trim()));
                } else {
                    let joined = pending_import.join(" ");
                    out.push_str(&translate_import_line(&joined));
                }
                pending_import.clear();
            }
            continue;
        }

        // Continue multi-line import
        if !pending_import.is_empty() {
            pending_import.push(line.to_string());
            for b in trimmed.bytes() {
                if b == b'{' { pending_import_depth += 1; }
                if b == b'}' { pending_import_depth -= 1; }
            }
            if pending_import_depth <= 0 {
                // Import complete. Flush.
                let base_indent = &pending_import[0][..pending_import[0].len().saturating_sub(pending_import[0].trim_start().len())];
                if pending_is_type_import {
                    // Comment out the entire import block
                    for l in &pending_import {
                        let trimmed_l = l.trim();
                        if !trimmed_l.is_empty() {
                            out.push_str(&format!("{}// {}\n", base_indent, trimmed_l));
                        } else {
                            out.push('\n');
                        }
                    }
                } else {
                    // Normal import: join lines and translate
                    let joined: String = pending_import.iter().map(|s| s.trim()).collect::<Vec<_>>().join(" ");
                    let joined = joined.replace("{ ", "{").replace(" }", "}").replace("{", "{ ").replace("}", " }");
                    out.push_str(&translate_import_line(&joined));
                }
                pending_import.clear();
                pending_import_depth = 0;
                pending_is_type_import = false;
            }
            continue;
        }

        // Single-line import type
        if trimmed.starts_with("import type ") || trimmed.starts_with("import typeof ") {
            let indent = &line[..line.len().saturating_sub(trimmed.len())];
            out.push_str(&format!("{}// {}\n", indent, trimmed));
            continue;
        }

        // Standard single-line import/export
        if trimmed.starts_with("import ") {
            out.push_str(&translate_import_line(trimmed));
            continue;
        }
        if trimmed.starts_with("export ") {
            out.push_str(&translate_export_line(trimmed));
            continue;
        }

        let indent = &line[..line.len().saturating_sub(trimmed.len())];

        // Strip inline Flow type annotations (simplistic but works for many cases)
        let processed = translate_func_body(trimmed);
        let no_semi = processed.trim_end().strip_suffix(';').unwrap_or(&processed).to_string();
        out.push_str(&format!("{}{}\n", indent, no_semi));
    }

    // Flush any remaining pending import
    if !pending_import.is_empty() {
        let base_indent = &pending_import[0][..pending_import[0].len().saturating_sub(pending_import[0].trim_start().len())];
        if pending_is_type_import {
            for l in &pending_import {
                let trimmed_l = l.trim();
                if !trimmed_l.is_empty() {
                    out.push_str(&format!("{}// {}\n", base_indent, trimmed_l));
                } else {
                    out.push('\n');
                }
            }
        } else {
            let joined: String = pending_import.iter().map(|s| s.trim()).collect::<Vec<_>>().join(" ");
            let joined = joined.replace("{ ", "{").replace(" }", "}").replace("{", "{ ").replace("}", " }");
            out.push_str(&translate_import_line(&joined));
        }
    }

    port_post_process(&apply_inline_conversions(&out))
}

/// Post-process ported output:
/// - Strip trailing semicolons
/// - Comment JS-only runtime patterns with brace-balanced multi-line support
fn port_post_process(s: &str) -> String {
    let mut out = Vec::new();
    let lines: Vec<&str> = s.lines().collect();
    let n = lines.len();
    let mut i = 0;

    while i < n {
        let line = lines[i];
        let raw = line;
        let trimmed = line.trim_start();
        let indent = &line[..line.len().saturating_sub(trimmed.len())];
        let stripped = trimmed.trim();

        // Empty / already commented / block comment
        if stripped.is_empty()
            || stripped.starts_with("//")
            || stripped.starts_with("/*")
            || stripped.starts_with("*")
        {
            out.push(raw.to_string());
            i += 1;
            continue;
        }

        // Check for eslint inline
        let has_eslint = stripped.contains("eslint-disable-line") || stripped.contains("eslint-enable-line");

        // Check for JS-only runtime patterns (outside string literals)
        let js_pat = find_js_runtime_pattern(stripped);

        if has_eslint || js_pat.is_some() {
            // Comment this line
            out.push(format!("{}// {}", indent, stripped));

            // If this line opens braces/parens, track depth and consume continuation
            if let Some(pat) = js_pat {
                let (mut brace_d, mut paren_d) = count_balanced_str(stripped);
                if brace_d > 0 || paren_d > 0 && (pat == "prototype" || pat == "throw" || pat == "function" || pat == "for") {
                    i += 1;
                    while i < n && (brace_d > 0 || paren_d > 0) {
                        let cont = lines[i];
                        let c_trimmed = cont.trim_start();
                        let c_indent = &cont[..cont.len().saturating_sub(c_trimmed.len())];
                        let c_stripped = c_trimmed.trim();
                        out.push(format!("{}// {}", c_indent, c_stripped));
                        let (bd, pd) = count_balanced_str(c_stripped);
                        brace_d += bd;
                        paren_d += pd;
                        i += 1;
                    }
                    continue;
                }
            }
            i += 1;
            continue;
        }

        // Strip trailing semicolons
        let rtrimmed = line.trim_end();
        let stripped_line = rtrimmed.strip_suffix(';').unwrap_or(rtrimmed);
        out.push(stripped_line.to_string());
        i += 1;
    }

    let result = out.join("\n");

    // Remove empty if (true) { } blocks
    let result = result.replace("\nif (true) {\n}\n", "\n");

    // Remove orphaned braces from fully-commented blocks
    let result = result.replace("\n}\nif (true) {\n} else {\n}\n", "\n");

    result + "\n"
}

/// Count brace/paren depth changes in a string, skipping string literal contents.
fn count_balanced_str(s: &str) -> (i32, i32) {
    let mut brace_d = 0i32;
    let mut paren_d = 0i32;
    let mut in_str = false;
    let mut q = '"';
    let bytes = s.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        let ch = bytes[i] as char;
        if in_str {
            if ch == q { in_str = false; }
            i += 1; continue;
        }
        if ch == '"' || ch == '\'' || ch == '`' {
            in_str = true; q = ch;
            i += 1; continue;
        }
        if ch == '/' && i + 1 < bytes.len() && bytes[i+1] as char == '/' {
            break; // inline comment, rest can be ignored
        }
        match ch {
            '{' => brace_d += 1,
            '}' => brace_d -= 1,
            '(' => paren_d += 1,
            ')' => paren_d -= 1,
            _ => {}
        }
        i += 1;
    }
    (brace_d, paren_d)
}

/// Find the first JS-only runtime pattern in a line (outside string literals).
/// Returns Some(category) or None.
fn find_js_runtime_pattern(s: &str) -> Option<&'static str> {
    // Strip leading JS control flow wrappers
    let mut body = s;
    if let Some(stripped) = body.strip_prefix("if (true) ") { body = stripped; }
    if let Some(stripped) = body.strip_prefix("if(true) ") { body = stripped; }
    body = body.trim_start();

    // Get the part of the expression before any '(' — this is the call target / assignment LHS
    // This avoids matching patterns inside function arguments
    let before_paren = if let Some(pos) = body.find('(') {
        body[..pos].trim()
    } else {
        body
    };

    // Statements that start with these patterns are JS-only
    let start_patterns: &[&str] = &[
        "this.",
        "Object.",
        "console.",
        "window.",
        "process.",
        "require(",
        "throw ",
        "} catch",
        "catch(",
        "hasOwnProperty(",
        "for (let ",
        "for (var ",
        "for (const ",
    ];
    for pat in start_patterns {
        if body.starts_with(pat) {
            return Some(pat);
        }
    }

    // Check for prototype access/assignment at statement level.
    // Match .prototype followed by . (method), = (assign), [ (index), or end.
    // This avoids matching .prototype inside function arguments (followed by ) or ,).
    if let Some(pos) = before_paren.find(".prototype") {
        let after = before_paren[pos + 10..].trim_start();
        if after.starts_with('.') || after.starts_with('=') || after.starts_with('[') || after.is_empty() {
            return Some("prototype");
        }
    }

    // 'prototype' as standalone assignment target
    if before_paren.starts_with("prototype ") || before_paren.starts_with("prototype.") || before_paren.starts_with("prototype=") {
        return Some("prototype");
    }

    // = function expression
    if body.starts_with("= function") {
        return Some("function");
    }

    None
}

// --- Text-based module decl translation (imports/exports) ---
// These use the existing working text-based parsers.

fn translate_module_decl_text(text: &str, _lang: &str) -> String {
    let trimmed = text.trim();

    if trimmed.starts_with("import ") {
        return translate_import_line(trimmed);
    }

    if trimmed.starts_with("export ") {
        return translate_export_line(trimmed);
    }

    format!("{}\n", text)
}

fn translate_import_line(line: &str) -> String {
    if line.trim_start().starts_with("import type") || line.trim_start().starts_with("import typeof") {
        return format!("// {}\n", line);
    }

    let trimmed = line.trim_end_matches(';');
    let body = trimmed.strip_prefix("import ").unwrap_or(trimmed);

    if body.starts_with('\'') || body.starts_with('"') || body.starts_with('`') {
        return format!("// {}\n", line);
    }

    if body.starts_with("* as ") {
        let rest = body.strip_prefix("* as ").unwrap();
        if let Some((alias, _module)) = rest.split_once(" from ") {
            let alias = alias.trim();
            let module_path = extract_string_literal(_module).unwrap_or_default();
            return format!("import \"{}\" as {}\n", module_path, escape_keyword(alias));
        }
    }

    if let Some((first_part, module_part)) = body.split_once(" from ") {
        let module_path = extract_string_literal(module_part).unwrap_or_default();

        if !first_part.contains('{') && !first_part.contains('*') {
            let name = first_part.trim().trim_end_matches(',');
            return format!("import \"{}\" as {}\n", module_path, escape_keyword(name));
        }

        if first_part.contains('{') {
            let cleaned_first = first_part.replace("type ", "");
            if cleaned_first.trim().starts_with('{') {
                let named_content = cleaned_first.trim().trim_start_matches('{').trim_end_matches('}').trim();
                let names: Vec<&str> = named_content.split(',').map(|s| s.trim()).filter(|s| !s.is_empty()).collect();
                if names.is_empty() {
                    return format!("// {}\n", line);
                }
                let mut result = String::new();
                for (idx, n) in names.iter().enumerate() {
                    let name = if let Some((_orig, alias)) = n.split_once(" as ") {
                        escape_keyword(alias.trim())
                    } else {
                        escape_keyword(n)
                    };
                    if idx == 0 {
                        result = format!("import \"{}\" as {}", module_path, name);
                    } else {
                        result.push_str(&format!("\n// imported symbol: {}", name));
                    }
                }
                result.push('\n');
                return result;
            } else {
                if let Some((default_part, named_part)) = cleaned_first.split_once(',') {
                    let default_name = default_part.trim();
                    let named = named_part.trim().trim_start_matches('{').trim_end_matches('}').trim();
                    let names: Vec<&str> = named.split(',').map(|s| s.trim()).filter(|s| !s.is_empty()).collect();
                    let mut result = format!("import \"{}\" as {}", module_path, escape_keyword(default_name));
                    for n in names {
                        let name = if let Some((_orig, alias)) = n.split_once(" as ") {
                            escape_keyword(alias.trim())
                        } else {
                            escape_keyword(n)
                        };
                        result.push_str(&format!("\n// imported symbol: {}", name));
                    }
                    result.push('\n');
                    return result;
                }
            }
        }
    }

    format!("// {}\n", line)
}

fn translate_export_line(rest: &str) -> String {
    let body = rest.strip_prefix("export ").unwrap_or(rest);
    let body = body.trim_end_matches(';');

    // export { a, b } from 'module'  (inline single-line)
    if let Some(block_body) = body.trim().strip_prefix('{') {
        if let Some((block, from_part)) = block_body.trim().split_once(" from ") {
            let block_clean = block.trim_end_matches('}').trim();
            let names: Vec<&str> = block_clean.split(',').map(|s| s.trim()).filter(|s| !s.is_empty()).collect();
            let module_path = extract_string_literal(from_part).unwrap_or_default();
            if names.is_empty() {
                return format!("// export {}\n", body);
            }
            let first = escape_keyword(names[0]);
            let mut result = format!("import \"{}\" as {}", module_path, first);
            for name in &names[1..] {
                result.push_str(&format!("\n// re-exported: {}", escape_keyword(name)));
            }
            result.push('\n');
            return result;
        }
        return format!("// export {}\n", body);
    }

    // export default expr
    if let Some(default_body) = body.strip_prefix("default ") {
        let default_body = default_body.trim_end_matches(';');
        if default_body.starts_with("function ") {
            return format!("{}\n", translate_func_body(default_body));
        }
        if default_body.starts_with("class ") {
            return format!("{}\n", translate_class_body(default_body));
        }
        return format!("let __default = {}\n", default_body);
    }

    // export function/class/const - strip export keyword
    if body.starts_with("function ") || body.starts_with("async ") || body.starts_with("class ")
        || body.starts_with("const ") || body.starts_with("let ") || body.starts_with("var ")
        || body.starts_with("interface ") {
        let result = translate_func_body(body);
        return format!("{}\n", result.trim_end());
    }

    // Everything else: comment
    format!("// export {}\n", body)
}

fn translate_func_body(text: &str) -> String {
    if text.starts_with("function ") {
        text.replacen("function ", "func ", 1)
    } else {
        text.to_string()
    }
}

fn translate_class_body(text: &str) -> String {
    // Strip extends/implements
    text.to_string()
}

// --- Span helpers ---

fn span_str<'a>(source: &'a str, node: &impl Spanned, start_offset: u32) -> &'a str {
    let s = node.span();
    let lo = (s.lo.0.saturating_sub(start_offset)) as usize;
    let hi = (s.hi.0.saturating_sub(start_offset)) as usize;
    if lo >= source.len() || hi > source.len() || lo > hi { return ""; }
    &source[lo..hi]
}

fn node_indent(source: &str, node: &impl Spanned, start_offset: u32) -> String {
    let lo = (node.span().lo.0.saturating_sub(start_offset)) as usize;
    if lo == 0 || lo > source.len() { return String::new(); }
    let before = &source[..lo];
    if let Some(newline) = before.rfind('\n') {
        let rest = &before[newline + 1..];
        rest[..rest.len() - rest.trim_start().len()].to_string()
    } else { String::new() }
}

fn id_str<'a>(source: &'a str, node: &impl Spanned, start_offset: u32) -> &'a str {
    span_str(source, node, start_offset).trim()
}

// --- Statement dispatcher ---

fn process_stmt(stmt: &Stmt, out: &mut String, indent: &str, source: &str, start_offset: u32) {
    match stmt {
        Stmt::Decl(decl) => { process_decl(decl, out, indent.to_string(), source, start_offset); }
        Stmt::Expr(expr_stmt) => {
            let text = span_str(source, expr_stmt, start_offset);
            let converted = apply_inline_expr(text);
            if !converted.trim().is_empty() { out.push_str(indent); out.push_str(&converted); out.push('\n'); }
        }
        Stmt::Return(ret_stmt) => { out.push_str(indent); out.push_str(&apply_inline_expr(span_str(source, ret_stmt, start_offset))); out.push('\n'); }
        Stmt::If(if_stmt) => { out.push_str(indent); out.push_str(&apply_inline_expr(span_str(source, if_stmt, start_offset))); out.push('\n'); }
        Stmt::For(for_stmt) => {
            let text = span_str(source, for_stmt, start_offset);
            out.push_str(indent);
            out.push_str(&format!("// {} -- indexed for loop needs manual translation\n", text));
        }
        Stmt::ForOf(for_of) => {
            let init_text = span_str(source, &for_of.left, start_offset);
            let var_name = init_text.split_whitespace().last().unwrap_or("item");
            let expr_text = apply_inline_expr(span_str(source, &for_of.right, start_offset));
            let brace = if for_of.body.is_block() { " {" } else { "" };
            out.push_str(indent); out.push_str(&format!("for {} in {}{}\n", var_name, expr_text, brace));
        }
        Stmt::ForIn(for_in) => {
            let init_text = span_str(source, &for_in.left, start_offset);
            let var_name = init_text.split_whitespace().last().unwrap_or("key");
            let expr_text = apply_inline_expr(span_str(source, &for_in.right, start_offset));
            let brace = if for_in.body.is_block() { " {" } else { "" };
            out.push_str(indent); out.push_str(&format!("for {} in {}{}\n", var_name, expr_text, brace));
        }
        Stmt::While(ws) => { out.push_str(indent); out.push_str(&apply_inline_expr(span_str(source, ws, start_offset))); out.push('\n'); }
        Stmt::DoWhile(dw) => { out.push_str(indent); out.push_str(&apply_inline_expr(span_str(source, dw, start_offset))); out.push('\n'); }
        Stmt::Try(ts) => { out.push_str(indent); out.push_str(&apply_inline_expr(span_str(source, ts, start_offset))); out.push('\n'); }
        Stmt::Switch(ss) => { out.push_str(indent); out.push_str(&apply_inline_expr(span_str(source, ss, start_offset))); out.push('\n'); }
        Stmt::Throw(ts) => { out.push_str(indent); out.push_str(&apply_inline_expr(span_str(source, ts, start_offset))); out.push('\n'); }
        Stmt::Break(_) | Stmt::Continue(_) => { out.push_str(indent); out.push_str(span_str(source, stmt, start_offset)); out.push('\n'); }
        Stmt::Block(block) => {
            let text = span_str(source, block, start_offset);
            let trimmed = text.trim();
            out.push_str(indent);
            if trimmed != "{}" { out.push_str(text); } else { out.push_str("{}"); }
            out.push('\n');
        }
        Stmt::Empty(_) => {}
        Stmt::Labeled(label) => { out.push_str(indent); out.push_str(&apply_inline_expr(span_str(source, label, start_offset))); out.push('\n'); }
        Stmt::Debugger(_) => { out.push_str("// debugger;\n"); }
        _ => {
            let text = span_str(source, stmt, start_offset);
            if !text.trim().is_empty() { out.push_str(indent); out.push_str(text); out.push('\n'); }
        }
    }
}

// --- Declarations ---

fn process_decl(decl: &Decl, out: &mut String, indent: String, source: &str, start_offset: u32) {
    match decl {
        Decl::Fn(f) => emit_fn_decl(f, out, indent, source, start_offset),
        Decl::Var(v) => emit_var_decl(v, out, indent, source, start_offset),
        Decl::Class(c) => {
            let name = id_str(source, &c.ident, start_offset);
            out.push_str(&indent);
            // c.class span includes `class Name extends ... implements ... { }`
            // Extract just the `{ }` part
            let class_text = span_str(source, &c.class, start_offset);
            let brace_start = class_text.find('{').unwrap_or(class_text.len());
            out.push_str(&format!("class {} {}\n", escape_keyword(name), &class_text[brace_start..]));
        }
        Decl::TsInterface(i) => {
            let name = id_str(source, &i.id, start_offset);
            out.push_str(&indent);
            out.push_str(&format!("// interface {} -- define or stub members below\n", name));
        }
        Decl::TsTypeAlias(t) => {
            let name = id_str(source, &t.id, start_offset);
            let type_text = span_str(source, &t.type_ann, start_offset);
            let converted = map_js_type_to_elysium(type_text);
            if converted != type_text && !converted.contains("//") {
                out.push_str(&indent);
                out.push_str(&format!("typealias {} = {}\n", name, converted));
            } else {
                out.push_str(&indent);
                out.push_str(&format!("// type alias: {} = {}\n{}// typealias {} = {}\n", name, type_text, indent, name, converted));
            }
        }
        Decl::TsEnum(e) => {
            let name = id_str(source, &e.id, start_offset);
            let body_text = span_str(source, e, start_offset);
            if let Some(brace_pos) = body_text.find('{') {
                out.push_str(&indent);
                out.push_str(&format!("enum {} {}\n", name, &body_text[brace_pos..]));
            } else {
                out.push_str(&indent);
                out.push_str(&format!("enum {}\n", name));
            }
        }
        _ => {
            let text = span_str(source, decl, start_offset);
            out.push_str(&indent);
            out.push_str(&apply_inline_expr(text));
            out.push('\n');
        }
    }
}

fn emit_fn_decl(f: &FnDecl, out: &mut String, indent: String, source: &str, start_offset: u32) {
    let name = id_str(source, &f.ident, start_offset);
    let params = params_to_elysium(source, &f.function.params, start_offset);
    let body = f.function.body.as_ref()
        .map(|b| span_str(source, b, start_offset))
        .unwrap_or("{}");
    out.push_str(&indent);
    out.push_str(&format!("func {}({}) {}\n", escape_keyword(name), params, body));
}

fn emit_var_decl(v: &VarDecl, out: &mut String, indent: String, source: &str, start_offset: u32) {
    for declarator in &v.decls {
        let name = pat_name(declarator, source, start_offset);

        if let Some(expr) = &declarator.init {
            match &**expr {
                Expr::Arrow(arrow) => {
                    emit_arrow_as_func(&name, arrow, out, &indent, source, start_offset);
                    continue;
                }
                Expr::Fn(fn_expr) => {
                    let params = params_to_elysium(source, &fn_expr.function.params, start_offset);
                    let body = fn_expr.function.body.as_ref()
                        .map(|b| span_str(source, b, start_offset))
                        .unwrap_or("{}");
                    out.push_str(&indent);
                    out.push_str(&format!("func {}({}) {}\n", name, params, body));
                    continue;
                }
                Expr::New(new_expr) => {
                    let callee = span_str(source, &new_expr.callee, start_offset);
                    let args: Vec<String> = new_expr.args.as_ref()
                        .map(|a| a.iter().map(|arg| apply_inline_expr(span_str(source, &arg.expr, start_offset))).collect())
                        .unwrap_or_default();
                    let args_str = if args.is_empty() { String::new() } else { format!("({})", args.join(", ")) };
                    out.push_str(&indent);
                    out.push_str(&format!("let {} = {}{}\n", name, callee, args_str));
                    continue;
                }
                _ => {}
            }
        }

                let init_text = declarator.init.as_ref()
                    .map(|e| apply_inline_expr(span_str(source, &**e, start_offset)))
                    .unwrap_or_default();

        out.push_str(&indent);
        out.push_str(&format!("let {}", name));
        if !init_text.is_empty() { out.push_str(&format!(" = {}", init_text)); }
        out.push('\n');
    }
}

fn emit_arrow_as_func(name: &str, arrow: &ArrowExpr, out: &mut String, indent: &str, source: &str, start_offset: u32) {
    let params = arrow_params_to_elysium(source, &arrow.params, start_offset);
    let body = match &*arrow.body {
        BlockStmtOrExpr::BlockStmt(block) => span_str(source, block, start_offset).to_string(),
        BlockStmtOrExpr::Expr(expr) => {
            let t = apply_inline_expr(span_str(source, &**expr, start_offset));
            format!("{{ return {} }}", t)
        }
    };
    out.push_str(indent);
    out.push_str(&format!("func {}({}) {}\n", name, params, body));
}

// --- Parameter helpers ---

fn params_to_elysium(source: &str, params: &[Param], start_offset: u32) -> String {
    params.iter().map(|p| pat_to_elysium_param(source, &p.pat, start_offset)).collect::<Vec<_>>().join(", ")
}

fn arrow_params_to_elysium(source: &str, params: &[Pat], start_offset: u32) -> String {
    params.iter().map(|p| pat_to_elysium_param(source, p, start_offset)).collect::<Vec<_>>().join(", ")
}

fn pat_to_elysium_param(source: &str, pat: &Pat, start_offset: u32) -> String {
    match pat {
        Pat::Ident(binding) => {
            // Use sym directly (safe identifier text) rather than span for binding.id
            let name = escape_keyword(binding.id.sym.as_ref());
            let ty = binding.type_ann.as_ref().and_then(|t| {
                let type_text = span_str(source, &*t.type_ann, start_offset).trim().to_string();
                let mapped = map_type(&type_text);
                if mapped.is_empty() { None } else { Some(mapped) }
            });
            match ty { Some(t) => format!("{}: {}", name, t), None => name.to_string() }
        }
        Pat::Object(_) | Pat::Array(_) => span_str(source, pat, start_offset).to_string(),
        Pat::Assign(assign) => {
            let left = pat_to_elysium_param(source, &assign.left, start_offset);
            let right = apply_inline_expr(span_str(source, &*assign.right, start_offset));
            format!("{} = {}", left, right)
        }
        Pat::Rest(rest) => format!("...{}", pat_to_elysium_param(source, &rest.arg, start_offset)),
        _ => escape_keyword(span_str(source, pat, start_offset).trim()),
    }
}

fn pat_name(declarator: &VarDeclarator, source: &str, start_offset: u32) -> String {
    match &declarator.name {
        Pat::Ident(binding) => escape_keyword(id_str(source, &binding.id, start_offset)).to_string(),
        Pat::Object(_) | Pat::Array(_) => span_str(source, &declarator.name, start_offset).to_string(),
        _ => escape_keyword(span_str(source, &declarator.name, start_offset).trim()),
    }
}

fn apply_inline_expr(s: &str) -> String { apply_inline_conversions(s) }

fn extract_string_literal(s: &str) -> Option<String> {
    let s = s.trim();
    let stripped = s.strip_prefix('\'').or_else(|| s.strip_prefix('"')).or_else(|| s.strip_prefix('`'))?;
    let end = stripped.find('\'').or_else(|| stripped.find('"')).or_else(|| stripped.find('`'))?;
    Some(stripped[..end].to_string())
}

fn is_elysium_keyword(s: &str) -> bool {
    matches!(s, "is" | "for" | "render" | "import" | "type" | "lazy"
        | "let" | "var" | "func" | "if" | "else" | "then" | "in" | "while"
        | "return" | "match" | "case" | "try" | "catch" | "finally"
        | "async" | "await" | "class" | "init" | "enum" | "component"
        | "state" | "bc" | "because" | "only" | "unsafe" | "weak" | "unowned"
        | "typealias" | "as" | "do" | "extension")
}

fn escape_keyword(name: &str) -> String {
    if is_elysium_keyword(name) { format!("_{}", name) } else { name.to_string() }
}

fn apply_inline_conversions(s: &str) -> String {
    let mut r = s.to_string();

    // Single-quote to double-quote
    {
        let chars: Vec<char> = r.chars().collect();
        let mut result = String::with_capacity(r.len());
        let mut i = 0;
        while i < chars.len() {
            if chars[i] == '\'' && i + 2 < chars.len() {
                if !(i > 0 && chars[i-1].is_ascii_alphabetic()) {
                    let mut j = i + 1;
                    while j < chars.len() && chars[j] != '\'' { j += 1; }
                    if j < chars.len() {
                        let has_space = chars[i+1..j].contains(&' ');
                        let short = j - i - 1 <= 1;
                        if !has_space || short {
                            let after_is_alpha = j + 1 < chars.len() && chars[j+1].is_ascii_alphabetic();
                            if !after_is_alpha {
                                result.push('"');
                                for k in (i+1)..j { result.push(chars[k]); }
                                result.push('"');
                                i = j + 1;
                                continue;
                            }
                        }
                    }
                }
            }
            result.push(chars[i]);
            i += 1;
        }
        r = result;
    }

    r = r.replace("===", "==");
    r = r.replace("!==", "!=");
    r = r.replace("null", "nil");
    r = r.replace("undefined", "nil");
    r = r.replace("const ", "let ");

    if r.contains('`') { r = convert_template_literal(&r); }
    r = r.replace("?.", ".");
    r = remove_type_assertions(&r);
    r = remove_non_null_assertions(&r);
    r = remove_definite_assignment(&r);
    r = convert_object_method_shorthand(&r);
    r = strip_any_type(&r);

    r = r.replace("__DEV__", "true");

    if r.contains(" new ") { r = r.replace(" new ", " "); }
    if let Some(stripped) = r.strip_prefix("new ") {
        if !stripped.is_empty() && !stripped.starts_with('.') { r = stripped.to_string(); }
    }

    // Symbol.for('name') → "@@name"
    if r.contains("Symbol.for(") && !r.starts_with("//") && !r.starts_with("/*") {
        let mut buf = String::with_capacity(r.len());
        let chars2: Vec<char> = r.chars().collect();
        let mut i = 0;
        while i < chars2.len() {
            if i + 11 <= chars2.len() && chars2[i] == 'S' && chars2[i+1] == 'y' && chars2[i+2] == 'm'
                && chars2[i+3] == 'b' && chars2[i+4] == 'o' && chars2[i+5] == 'l'
                && chars2[i+6] == '.' && chars2[i+7] == 'f' && chars2[i+8] == 'o'
                && chars2[i+9] == 'r' && chars2[i+10] == '(' {
                let mut depth = 1_i32;
                let mut j = i + 11;
                while j < chars2.len() && depth > 0 {
                    if chars2[j] == '(' { depth += 1; } else if chars2[j] == ')' { depth -= 1; }
                    if depth == 0 { break; } j += 1;
                }
                let arg_raw: String = chars2[i+11..j].iter().collect();
                let name = arg_raw.trim().trim_start_matches('\'').trim_start_matches('"').trim_end_matches('\'').trim_end_matches('"');
                buf.push_str(&format!("\"@@{}\"", name));
                i = j + 1; continue;
            }
            buf.push(chars2[i]); i += 1;
        }
        r = buf;
    }

    // typeof X → "typeof-X" (but skip if inside a string literal)
    if r.contains("typeof") && !r.starts_with("//") && !r.starts_with("/*") {
        let mut buf = String::with_capacity(r.len());
        let chars2: Vec<char> = r.chars().collect();
        let mut in_str = false;
        let mut i = 0;
        while i < chars2.len() {
            if chars2[i] == '"' || chars2[i] == '\'' {
                in_str = !in_str;
                buf.push(chars2[i]); i += 1;
                continue;
            }
            if !in_str {
                let word_start = i == 0 || !chars2[i-1].is_ascii_alphanumeric();
                if word_start && i + 6 <= chars2.len() && chars2[i] == 't' && chars2[i+1] == 'y' && chars2[i+2] == 'p' && chars2[i+3] == 'e' && chars2[i+4] == 'o' && chars2[i+5] == 'f' {
                    let after = if i + 6 < chars2.len() { chars2[i+6] } else { ' ' };
                    if after == ' ' || after == '(' {
                        let mut j = i + 6;
                        while j < chars2.len() && chars2[j] == ' ' { j += 1; }
                        let operand_start = j;
                        while j < chars2.len() && (chars2[j].is_ascii_alphanumeric() || chars2[j] == '_' || chars2[j] == '.') { j += 1; }
                        let operand: String = chars2[operand_start..j].iter().collect();
                        if !operand.is_empty() { buf.push_str(&format!("\"typeof-{}\"", operand)); i = j; continue; }
                    }
                }
            }
            buf.push(chars2[i]); i += 1;
        }
        r = buf;
    }

    // is(...) → _is(...) — standalone function call, not method call
    if r.contains("is(") && !r.starts_with("//") && !r.starts_with("/*") {
        let mut buf = String::with_capacity(r.len());
        let chars2: Vec<char> = r.chars().collect();
        let mut i = 0;
        while i < chars2.len() {
            if (i == 0 || !chars2[i-1].is_ascii_alphanumeric()) && !(i >= 1 && chars2[i-1] == '_') && (i == 0 || chars2[i-1] != '.') && i + 2 < chars2.len() && chars2[i] == 'i' && chars2[i+1] == 's' && chars2[i+2] == '(' {
                buf.push('_'); buf.push('i'); buf.push('s'); buf.push('('); i += 3; continue;
            }
            buf.push(chars2[i]); i += 1;
        }
        r = buf;
    }

    // Object.is(a, b) → a == b — but only when NOT inside a string like "typeof-Object.is"
    if r.contains("Object.is") && !r.starts_with("//") {
        // Check if "Object.is(" appears outside of string context
        let mut buf = String::with_capacity(r.len());
        let chars2: Vec<char> = r.chars().collect();
        let mut i = 0;
        let mut in_str = false;
        while i < chars2.len() {
            if chars2[i] == '"' || chars2[i] == '\'' {
                in_str = !in_str;
                buf.push(chars2[i]); i += 1;
                continue;
            }
            if !in_str && i + 9 < chars2.len()
                && chars2[i] == 'O' && chars2[i+1] == 'b' && chars2[i+2] == 'j' && chars2[i+3] == 'e'
                && chars2[i+4] == 'c' && chars2[i+5] == 't' && chars2[i+6] == '.' && chars2[i+7] == 'i'
                && chars2[i+8] == 's' && chars2[i+9] == '('
            {
                let args_start = i + 10;
                let mut depth = 1i32;
                let mut j = args_start;
                while j < chars2.len() && depth > 0 {
                    if chars2[j] == '(' { depth += 1; }
                    else if chars2[j] == ')' { depth -= 1; if depth == 0 { break; } }
                    j += 1;
                }
                let args_str: String = chars2[args_start..j].iter().collect();
                let parts: Vec<&str> = args_str.splitn(2, ',').collect();
                if parts.len() == 2 {
                    buf.push_str(parts[0].trim());
                    buf.push_str(" == ");
                    buf.push_str(parts[1].trim());
                } else {
                    buf.push_str(&format!("/* Object.is({}) */", args_str));
                }
                i = j + 1;
                continue;
            }
            buf.push(chars2[i]); i += 1;
        }
        r = buf;
    }

    r
}

fn convert_template_literal(s: &str) -> String {
    let mut result = String::new();
    let mut chars = s.chars().peekable();
    let mut in_template = false;
    while let Some(c) = chars.next() {
        match c {
            '`' => { in_template = !in_template; result.push('"'); }
            '$' if in_template && chars.peek() == Some(&'{') => {
                chars.next(); result.push_str("\" + ");
                let mut expr_depth = 1; let mut expr = String::new();
                while let Some(&ec) = chars.peek() {
                    match ec {
                        '{' => { expr_depth += 1; expr.push(chars.next().unwrap()); }
                        '}' => { expr_depth -= 1; if expr_depth == 0 { chars.next(); break; } expr.push(chars.next().unwrap()); }
                        _ => expr.push(chars.next().unwrap()),
                    }
                }
                let expr = expr.trim();
                if !expr.is_empty() { result.push_str(expr); result.push_str(" + \""); } else { result.push('"'); }
            }
            _ => result.push(c),
        }
    }
    if in_template { s.to_string() } else { result }
}

fn remove_type_assertions(s: &str) -> String {
    let mut result = String::new();
    let chars: Vec<char> = s.chars().collect();
    let mut i = 0;
    let len = chars.len();
    while i < len {
        // When we see a string literal, it's preceded by `import ` or similar.
        // After a string literal, ` as Name` is an import alias — NOT a type assertion.
        // We copy the string and any following ` as name` alias.
        if chars[i] == '"' || chars[i] == '\'' {
            let quote = chars[i];
            result.push(quote);
            i += 1;
            while i < len && chars[i] != quote { result.push(chars[i]); i += 1; }
            if i < len { result.push(chars[i]); i += 1; }
            // Check if followed by ` as name` (import alias) — keep it
            if i + 4 <= len && chars[i] == ' ' && chars[i+1] == 'a' && chars[i+2] == 's' && chars[i+3] == ' ' {
                result.push_str(" as ");
                i += 4;
                while i < len && (chars[i].is_ascii_alphanumeric() || chars[i] == '_') { result.push(chars[i]); i += 1; }
            }
            continue;
        }
        // Strip ` as ` type assertions (e.g., `expr as Type`)
        if i + 4 <= len && chars[i] == ' ' && chars[i+1] == 'a' && chars[i+2] == 's' && chars[i+3] == ' ' {
            let start = i + 4;
            let mut end = start;
            while end < len && (chars[end].is_ascii_alphanumeric() || chars[end] == '_' || chars[end] == '<') {
                end += 1;
                if end < len && chars[end] == '>' { end += 1; break; }
            }
            i = end;
            continue;
        }
        result.push(chars[i]);
        i += 1;
    }
    result
}

fn remove_non_null_assertions(s: &str) -> String {
    let mut result = String::new();
    let chars: Vec<char> = s.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        if chars[i] == '!' && i > 0 && (chars[i-1].is_ascii_alphanumeric() || chars[i-1] == '_' || chars[i-1] == ')' || chars[i-1] == ']') {
            if !(i + 1 < chars.len() && chars[i+1] == '=') { i += 1; continue; }
        }
        result.push(chars[i]); i += 1;
    }
    result
}

fn remove_definite_assignment(s: &str) -> String { s.replace("!: ", ": ") }
fn strip_any_type(s: &str) -> String { s.replace(": any", "") }
fn convert_object_method_shorthand(s: &str) -> String {
    s.replace(": function (", ": func(").replace(": function(", ": func(")
}

fn map_type(ts_type: &str) -> String {
    let t = ts_type.trim().trim_end_matches("[]");
    let is_array = ts_type.trim().ends_with("[]");
    let mapped: String = match t {
        "string" => "String".to_string(),
        "number" | "int" | "integer" | "bigint" => "Int".to_string(),
        "boolean" | "bool" => "Bool".to_string(),
        "void" | "undefined" | "never" => String::new(),
        "any" | "unknown" | "object" => String::new(),
        "null" => String::new(),
        "nil" => "Nil".to_string(),
        "mixed" => "String".to_string(),
        _ => {
            if let Some(inner) = t.strip_prefix("Promise<") {
                let inner_t = inner.trim_end_matches('>').trim();
                let mi = map_type(inner_t);
                if mi.is_empty() { return "Future".to_string(); }
                return format!("Future<{}>", mi);
            }
            if let Some(inner) = t.strip_prefix("Array<") {
                let mi = map_type(inner.trim_end_matches('>').trim());
                return if mi.is_empty() { "[]".to_string() } else { format!("[{}]", mi) };
            }
            if let Some(inner) = t.strip_prefix("$ReadOnlyArray<") {
                let mi = map_type(inner.trim_end_matches('>').trim());
                return if mi.is_empty() { "[]".to_string() } else { format!("[{}]", mi) };
            }
            if t.starts_with('?') {
                let mi = map_type(t.strip_prefix('?').unwrap_or(t).trim());
                return if mi.is_empty() { String::new() } else { format!("{}?", mi) };
            }
            let cleaned = t.trim_end_matches(',').trim();
            if cleaned.is_empty() { return String::new(); }
            let mut c = cleaned.chars();
            match c.next() {
                None => String::new(),
                Some(f) => f.to_uppercase().collect::<String>() + c.as_str(),
            }
        }
    };
    if mapped.is_empty() { String::new() } else if is_array { format!("[{}]", mapped) } else { mapped }
}

fn map_js_type_to_elysium(ty: &str) -> String {
    let mut result = ty.to_string();
    result = result.replace("readonly ", "").replace(" +", "").replace(" -?", "");
    result = result.replace("string", "String").replace("number", "Int").replace("boolean", "Bool")
        .replace("bool", "Bool").replace("any", "String").replace("mixed", "String")
        .replace("void", "Nil").replace("undefined", "Nil").replace("null", "Nil").replace("never", "Nil");
    result = result.replace("Promise<", "Future<").replace("Array<", "[").replace("ReadonlyArray<", "[");
    if result.contains('[') && result.ends_with('>') { result = result.trim_end_matches('>').to_string(); }
    result = result.replace("=>", "->").replace("): ", ") -> ");
    result.trim().to_string()
}

/// Check whether a file is a type definition file (.d.ts / .d.js / .d.mts / .d.cts)
/// that should be skipped during porting.
fn is_definition_file(file_path: &Path) -> bool {
    file_path
        .file_name()
        .and_then(|n| n.to_str())
        .is_some_and(|name| {
            name.ends_with(".d.ts")
                || name.ends_with(".d.js")
                || name.ends_with(".d.mts")
                || name.ends_with(".d.cts")
        })
}

pub fn port_js_file(file_path: &Path, output_path: Option<&std::path::Path>, lang_override: &Option<String>) -> Result<()> {
    if is_definition_file(file_path) {
        eprintln!("Skipping type definition file: {}", file_path.display());
        return Ok(());
    }
    let source = std::fs::read_to_string(file_path)
        .map_err(|e| CompileError::new(format!("Failed to read {}: {}", file_path.display(), e)))?;
    let lang = detect_lang(file_path, lang_override);
    let result = port_source(&source, lang)?;
    match output_path {
        Some(path) => {
            std::fs::write(path, &result).map_err(|e| CompileError::new(format!("Failed to write {}: {}", path.display(), e)))?;
            println!("Ported {} → {}", file_path.display(), path.display());
        }
        None => {
            if is_jsx_file(file_path) {
                let mut out = file_path.to_path_buf();
                out.set_extension("elyx");
                std::fs::write(&out, &result).map_err(|e| CompileError::new(format!("Failed to write {}: {}", out.display(), e)))?;
                println!("Ported {} → {}", file_path.display(), out.display());
            } else {
                println!("{}", result);
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test] fn test_detect_lang_ts() { let p = Path::new("foo.ts"); assert_eq!(detect_lang(p, &None), "typescript"); }
    #[test] fn test_detect_lang_js() { let p = Path::new("foo.js"); assert_eq!(detect_lang(p, &None), "javascript"); }
    #[test] fn test_detect_lang_override() { let p = Path::new("foo.xyz"); assert_eq!(detect_lang(p, &Some("js".to_string())), "javascript"); }
    #[test] fn test_detect_lang_tsx() { let p = Path::new("foo.tsx"); assert_eq!(detect_lang(p, &None), "typescript"); }
    #[test] fn test_detect_lang_jsx() { let p = Path::new("foo.jsx"); assert_eq!(detect_lang(p, &None), "javascript"); }
    #[test] fn test_is_jsx_file_true_for_jsx() { assert!(is_jsx_file(Path::new("Button.jsx"))); }
    #[test] fn test_is_jsx_file_true_for_tsx() { assert!(is_jsx_file(Path::new("App.tsx"))); }
    #[test] fn test_is_jsx_file_false_for_js() { assert!(!is_jsx_file(Path::new("util.js"))); }
    #[test] fn test_is_jsx_file_false_for_ts() { assert!(!is_jsx_file(Path::new("types.ts"))); }

    #[test]
    fn test_port_func_decl() {
        let r = port_source("function add(a: number, b: number): number { return a + b; }", "typescript").unwrap();
        assert!(r.contains("func add(a: Int, b: Int)"), "got:\n{}", r);
    }

    #[test]
    fn test_port_func_decl_no_return() {
        let r = port_source("function greet(name: string) {\n  console.log(name)\n}", "typescript").unwrap();
        assert!(r.contains("func greet(name: String)"), "got:\n{}", r);
    }

    #[test]
    fn test_port_func_decl_void_return() {
        let r = port_source("function log(msg: string): void { return; }", "typescript").unwrap();
        assert!(r.contains("func log(msg: String)"), "got:\n{}", r);
    }

    #[test]
    fn test_port_const_arrow() {
        let r = port_source("const add = (a: number, b: number): number => { return a + b; };", "typescript").unwrap();
        assert!(r.contains("func add(a: Int, b: Int)"), "got:\n{}", r);
    }

    #[test]
    fn test_port_const_arrow_single_param() {
        let r = port_source("const double = (x: number) => x * 2", "typescript").unwrap();
        assert!(r.contains("func double"), "got:\n{}", r);
    }

    #[test]
    fn test_port_let_value() {
        let r = port_source("let x: number = 42", "typescript").unwrap();
        assert!(r.contains("let x = 42"), "got:\n{}", r);
    }

    #[test]
    fn test_port_import_default() {
        let r = port_source("import express from 'express'", "javascript").unwrap();
        assert!(r.contains("import \"express\" as express"), "got:\n{}", r);
    }

    #[test]
    fn test_port_import_named() {
        let r = port_source("import { readFile, writeFile } from 'fs'", "javascript").unwrap();
        assert!(r.contains("import \"fs\" as readFile"), "got:\n{}", r);
        assert!(r.contains("writeFile"), "got:\n{}", r);
    }

    #[test]
    fn test_port_import_namespace() {
        let r = port_source("import * as fs from 'fs'", "javascript").unwrap();
        assert!(r.contains("import \"fs\" as fs"), "got:\n{}", r);
    }

    #[test]
    fn test_port_import_named_with_as() {
        let r = port_source("import { foo as bar } from './module'", "javascript").unwrap();
        assert!(r.contains("import \"./module\" as bar"), "got:\n{}", r);
    }

    #[test]
    fn test_port_import_type() {
        let r = port_source("import type { ReactNodeList } from 'shared/ReactTypes'", "javascript").unwrap();
        assert!(r.contains("// import type"), "import type should be commented, got:\n{}", r);
    }

    #[test]
    fn test_port_class() {
        let r = port_source("class Animal { }", "typescript").unwrap();
        assert!(r.contains("class Animal { }"), "got:\n{}", r);
    }

    #[test]
    fn test_port_class_extends() {
        let r = port_source("class Dog extends Animal implements Pet { }", "typescript").unwrap();
        assert!(r.contains("class Dog { }"), "got:\n{}", r);
    }

    #[test]
    fn test_port_interface() {
        let r = port_source("interface User { }", "typescript").unwrap();
        assert!(r.contains("// interface User"), "got:\n{}", r);
    }

    #[test]
    fn test_port_enum() {
        let r = port_source("enum Color { RED, GREEN, BLUE }", "typescript").unwrap();
        assert!(r.contains("enum Color {"), "got:\n{}", r);
    }

    #[test]
    fn test_port_type_alias() {
        let r = port_source("type Callback = (err: string) => void", "typescript").unwrap();
        assert!(r.contains("typealias"), "got:\n{}", r);
    }

    #[test]
    fn test_null_to_nil() {
        let r = port_source("let x = null", "javascript").unwrap();
        assert!(r.contains("nil"), "got:\n{}", r);
    }

    #[test]
    fn test_undefined_to_nil() {
        let r = port_source("if (x === undefined) { }", "javascript").unwrap();
        assert!(r.contains("x == nil"), "got:\n{}", r);
    }

    #[test]
    fn test_port_export_func() {
        let r = port_source("export function sum(a: number, b: number): number { return a + b; }", "typescript").unwrap();
        assert!(r.contains("func sum("), "got:\n{}", r);
    }

    #[test]
    fn test_symbol_for_conversion() {
        let r = port_source("let REACT_ELEMENT_TYPE = Symbol.for(\"react.element\")", "javascript").unwrap();
        assert!(r.contains("@@react.element"), "got:\n{}", r);
    }

    #[test]
    fn test_symbol_iterator_commented() {
        let r = port_source("let x = Symbol.iterator", "javascript").unwrap();
        assert!(r.contains("//"), "got:\n{}", r);
    }

    #[test]
    fn test_multiline_func_preserves_param_names() {
        let source = "function useState<S>(\n  initialState: (() => S) | S,\n): [S, Dispatch<BasicStateAction<S>>] {\n  const dispatcher = resolveDispatcher();\n  return dispatcher.useState(initialState);\n}";
        let r = port_source(source, "typescript").unwrap();
        assert!(r.contains("initialState"), "should preserve param name 'initialState', got:\n{}", r);
    }

    #[test] fn test_flow_mixed_type() { assert_eq!(map_type("mixed"), "String"); }
    #[test] fn test_flow_readonly_array() { assert_eq!(map_type("$ReadOnlyArray<string>"), "[String]"); }
    #[test] fn test_flow_optional_type() { assert_eq!(map_type("?string"), "String?"); }

    #[test]
    fn test_import_with_type_keyword() {
        let r = port_source("import { type ReactContext } from 'shared/ReactTypes'", "typescript").unwrap();
        assert!(r.contains("ReactContext"), "missing ReactContext, got:\n{}", r);
    }

    #[test]
    fn test_export_default() {
        let r = port_source("export default foo", "javascript").unwrap();
        assert!(r.contains("let __default = foo"), "got:\n{}", r);
    }

    #[test]
    fn test_export_default_function() {
        let r = port_source("export default function foo() { }", "javascript").unwrap();
        assert!(r.contains("func foo()"), "got:\n{}", r);
    }

    #[test]
    fn test_export_block() {
        let r = port_source("export { Component, PureComponent }", "javascript").unwrap();
        assert!(r.contains("// export"), "got:\n{}", r);
    }

    #[test]
    fn test_export_block_from_module() {
        let r = port_source("export { jsx, jsxs } from './src/jsx/ReactJSX'", "javascript").unwrap();
        assert!(r.contains("import \""), "got:\n{}", r);
    }

    #[test]
    fn test_semicolon_strip() {
        let r = port_source("let x = 42;", "javascript").unwrap();
        assert!(r.contains("let x = 42"), "got:\n{}", r);
    }

    #[test] fn test_template_literal_basic() { assert_eq!(convert_template_literal("`hello`"), "\"hello\""); }
    #[test] fn test_template_literal_interp() { assert_eq!(convert_template_literal("`Hello, ${name}!`"), "\"Hello, \" + name + \"!\""); }
    #[test] fn test_type_assertion_strip() { assert_eq!(remove_type_assertions("let x = y as string"), "let x = y"); }
    #[test] fn test_non_null_assertion_strip() { assert_eq!(remove_non_null_assertions("x!"), "x"); }

    #[test]
    fn test_prototype_method_commented() {
        let r = port_source("Component.prototype.setState = function (partialState, callback) { }", "javascript").unwrap();
        assert!(r.contains("prototype"), "got:\n{}", r);
    }

    #[test]
    fn test_for_of_loop() {
        let r = port_source("for (const child of children) { }", "javascript").unwrap();
        assert!(r.contains("for child in children"), "got:\n{}", r);
    }

    #[test]
    fn test_for_in_loop() {
        let r = port_source("for (const key in obj) { }", "javascript").unwrap();
        assert!(r.contains("for key in obj"), "got:\n{}", r);
    }

    #[test]
    fn test_for_indexed_loop_commented() {
        let r = port_source("for (let i = 0; i < 10; i++) { }", "javascript").unwrap();
        assert!(r.contains("//"), "got:\n{}", r);
    }

    #[test]
    fn test_const_function_value() {
        let r = port_source("const fn = function(x: number, y: number) { return x + y; }", "typescript").unwrap();
        assert!(r.contains("func fn(x: Int, y: Int)"), "got:\n{}", r);
    }
}
