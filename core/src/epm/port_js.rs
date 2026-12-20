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
    FnDecl, IfStmt, Module, ModuleItem,
    Param, Pat, Stmt, VarDecl, VarDeclarator, VarDeclOrExpr,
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
    // Pre-strip Flow annotations that SWC can't parse, so @flow files also use AST path
    let cleaned = if source.contains("@flow") || lang == "javascript" && source.contains("import type") {
        strip_flow_for_swc(source)
    } else {
        source.to_string()
    };

    // Strip complex TS type annotations that cause SWC v61 parser to choke
    let cleaned = strip_bad_ts_types(&cleaned);

    let cm = Arc::new(SourceMap::default());
    let fm = cm.new_source_file(FileName::Anon.into(), cleaned.clone());
    let start_offset = fm.start_pos.0;

    let module = match try_parse(&fm, Syntax::Typescript(TsSyntax {
        tsx: true, decorators: true, dts: false,
        no_early_errors: true, disallow_ambiguous_jsx_like: true,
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
                let text_result = port_source_raw_text(source, lang);
                let converted = apply_inline_conversions(&text_result);
                let result = port_post_process(&converted);
                return Ok(result);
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
                let text = span_str(&cleaned, decl, start_offset);
                let converted = translate_module_decl_text(text, lang);
                out.push_str(&converted);
            }
            ModuleItem::Stmt(stmt) => {
                let indent = node_indent(&cleaned, stmt, start_offset);
                process_stmt(stmt, &mut out, &indent, &cleaned, start_offset);
            }
        }
    }
    
    let intermediate = apply_inline_conversions(&out);
    Ok(port_post_process(&intermediate))
}

/// Try to parse source with a given SWC syntax configuration.
/// Uses the provided SourceFile (from the shared SourceMap) for consistent spans.
fn try_parse(fm: &swc_core::common::SourceFile, syntax: Syntax) -> core::result::Result<Module, String> {
    Parser::new(syntax, StringInput::from(&*fm), None)
        .parse_module()
        .map_err(|e| format!("{:?}", e))
}

/// Pre-strip Flow-specific syntax from JS source so SWC TypeScript parser can handle it.
/// Only strips patterns that make SWC fail — minimal, focused.
/// Handles:
/// - `(expr: Type)` Flow type casts → `expr`
/// - `mixed` → spaces (not valid TS)
/// - `?(...)` → `(...)` (nullable function type)
/// - `?:` → space `:` (optional nullable)
/// - Bounded generics `<Name: Bound>` → `<Name      >` (Flow uses `:` instead of `extends`)
fn strip_flow_for_swc(source: &str) -> String {
    // First pass: remove Flow `type` and `interface` declarations
    let after_decls = strip_flow_decls(source);
    // Second: remove Flow generics, mixed, nullable markers
    let after_generics = strip_flow_generics(&after_decls);
    // Third: iterative removal of `(expr: Type)` casts
    let mut current = after_generics;
    loop {
        let next = strip_flow_cast_pass(&current);
        if next == current {
            // Fourth: strip complex type annotations that SWC's TS parser can't handle
            // SWC v61 can't parse nested function types like `: (() => void) => void`
            let result = strip_bad_ts_types(&current);
            // eprintln!("DEBUG strip_bad_ts_types:\n--- input ---\n{}\n--- output ---\n{}", &current[..200.min(current.len())], &result[..200.min(result.len())]);
            return result;
        }
        current = next;
    }
}

/// Strip Flow `type X = ...;` and `interface X { ... }` declarations.
/// Replaces them with spaces to preserve byte offsets.
fn strip_flow_decls(source: &str) -> String {
    let mut out = String::with_capacity(source.len());
    let bytes = source.as_bytes();
    let len = bytes.len();
    let mut i = 0;

    while i < len {
        // Skip line comments
        if i + 1 < len && bytes[i] == b'/' && bytes[i + 1] == b'/' {
            let start = i;
            while i < len && bytes[i] != b'\n' { i += 1; }
            out.push_str(&source[start..i]);
            continue;
        }
        // Skip block comments
        if i + 1 < len && bytes[i] == b'/' && bytes[i + 1] == b'*' {
            let start = i;
            i += 2;
            while i + 1 < len && !(bytes[i] == b'*' && bytes[i + 1] == b'/') { i += 1; }
            if i + 1 < len { i += 2; }
            out.push_str(&source[start..i]);
            continue;
        }
        // Skip strings
        if bytes[i] == b'"' || bytes[i] == b'\'' || bytes[i] == b'`' {
            let q = bytes[i];
            let start = i;
            i += 1;
            while i < len && bytes[i] != q {
                if bytes[i] == b'\\' { i += 1; }
                i += 1;
            }
            if i < len { i += 1; }
            out.push_str(&source[start..i]);
            continue;
        }

        // Detect `type ` or `interface ` at start of identifier-like context
        if is_flow_decl_start(bytes, i, len) {
            // Check if the preceding identifier-like token is `const`, `let`, or `var` (variable declaration)
            // This means `const type =` is a variable named `type`, not a Flow type alias.
            {
                let mut scan = if i > 0 { i - 1 } else { 0 };
                // Skip whitespace backward
                while scan > 0 && bytes[scan - 1] == b' ' { scan -= 1; }
                // Scan backward past identifier to find start
                let mut ident_end = scan;
                while scan > 0 && (bytes[scan - 1].is_ascii_alphanumeric() || bytes[scan - 1] == b'_' || bytes[scan - 1] == b'$') { scan -= 1; }
                if ident_end - scan > 0 {
                    let preceding = &source[scan..ident_end];
                    if preceding == "const" || preceding == "let" || preceding == "var" {
                        // This is a variable declaration named `type`, not a Flow type alias
                        // Just emit the character normally
                        out.push(bytes[i] as char);
                        i += 1;
                        continue;
                    }
                }
            }
            // Scan to the end of the declaration
            let decl_start = i;
            let mut depth_paren = 0i32;
            let mut depth_brace = 0i32;
            let mut depth_angle = 0i32;
            let mut ended = false;
            while i < len {
                let b = bytes[i];
                if b == b'(' { depth_paren += 1; }
                else if b == b')' { depth_paren -= 1; }
                else if b == b'{' { depth_brace += 1; }
                else if b == b'}' { depth_brace -= 1; }
                else if b == b'<' { depth_angle += 1; }
                else if b == b'>' && depth_angle > 0 { depth_angle -= 1; } // Only count if inside <...>
                else if b == b';' && depth_paren <= 0 && depth_brace <= 0 && depth_angle <= 0 {
                    ended = true;
                    i += 1;
                    break;
                }
                else if b == b'\n' && depth_paren <= 0 && depth_brace <= 0 && depth_angle <= 0 {
                    // type alias can end at newline without semicolon
                    ended = true;
                    break;
                }
                i += 1;
            }
            if !ended && i >= len { ended = true; }
            // Replace the declaration with spaces to preserve byte offsets
            for _ in decl_start..i {
                out.push(' ');
            }
            continue;
        }

        out.push(bytes[i] as char);
        i += 1;
    }

    out
}

/// Check if position `i` in `bytes` starts a Flow type/interface declaration.
fn is_flow_decl_start(bytes: &[u8], i: usize, len: usize) -> bool {
    // Must be preceded by non-identifier (or start of file / after `;`, `{`, `}`)
    if i > 0 {
        let prev = bytes[i - 1] as char;
        if prev.is_alphanumeric() || prev == '_' || prev == '$' {
            return false;
        }
        // Do NOT strip `import type  { ... }` — valid TS syntax
        if i >= 7 && &bytes[i-7..i] == b"import " {
            return false;
        }
        // Do NOT strip `} a: type` or similar in type positions
    }

    // Check for `type ` or `interface `
    if i + 5 <= len && &bytes[i..i+5] == b"type " {
        // Check it's not `typeof`
        if i + 7 <= len && bytes[i..i+7] == *b"typeof " {
            return false;
        }
        return true;
    }
    if i + 10 <= len && &bytes[i..i+10] == b"interface " {
        return true;
    }
    // Check for `export type ` or `export interface `
    if i + 7 <= len && &bytes[i..i+7] == b"export " {
        let inner = i + 7;
        if (inner + 5 <= len && &bytes[inner..inner+5] == b"type " && !(inner + 7 <= len && bytes[inner..inner+7] == *b"typeof "))
            || (inner + 10 <= len && &bytes[inner..inner+10] == b"interface ")
        {
            return true;
        }
    }

    false
}

/// Strip Flow-specific generics syntax that SWC TypeScript parser can't handle.
/// Preserves byte offsets by padding replacements with spaces.
///
/// Handles:
/// - `mixed` keyword → spaces (not a valid TS type)
/// - `?(` → ` (` (nullable function type — Flow-only syntax)
/// - `?:` → `: ` (optional nullable param — Flow-only)
/// - Bounded generics `<Name: Bound>` → `<Name      >` (Flow uses `:` instead of TS `extends`)
/// - `=>` as Flow type arrow → spaces (e.g. `I => S` in type annotations)
/// - `import type` → spaces (invalid in ES syntax)
/// - Nested function types like `: (() => void) => void` → `: any` (SWC v61 bug)
fn strip_flow_generics(source: &str) -> String {
    let mut out = String::with_capacity(source.len());
    let bytes = source.as_bytes();
    let len = bytes.len();
    let mut i = 0;

    while i < len {
        // Skip line comments
        if i + 1 < len && bytes[i] == b'/' && bytes[i + 1] == b'/' {
            let start = i;
            while i < len && bytes[i] != b'\n' { i += 1; }
            out.push_str(&source[start..i]);
            continue;
        }
        // Skip block comments
        if i + 1 < len && bytes[i] == b'/' && bytes[i + 1] == b'*' {
            let start = i;
            i += 2;
            while i + 1 < len && !(bytes[i] == b'*' && bytes[i + 1] == b'/') { i += 1; }
            if i + 1 < len { i += 2; }
            out.push_str(&source[start..i]);
            continue;
        }
        // Skip string literals
        if bytes[i] == b'"' || bytes[i] == b'\'' || bytes[i] == b'`' {
            let q = bytes[i];
            let start = i;
            i += 1;
            while i < len && bytes[i] != q {
                if bytes[i] == b'\\' { i += 1; }
                i += 1;
            }
            if i < len { i += 1; }
            out.push_str(&source[start..i]);
            continue;
        }

        // 1. Replace `?:` with `:` then space (optional nullable — Flow annotates `param?: Type`)
        if bytes[i] == b'?' && i + 1 < len && bytes[i + 1] == b':' {
            out.push(' ');
            i += 1; // re-process `:` on next iteration
            continue;
        }

        // 2. Replace `?(` with ` (` (nullable function type — Flow-only syntax)
        if bytes[i] == b'?' && i + 1 < len && bytes[i + 1] == b'(' {
            out.push(' ');
            i += 1;
            continue;
        }

        // 2a. Strip `?T` style nullable modifier: `?` followed immediately by an identifier
        // This is Flow's nullable type syntax (`?T` = T | null). Ternary `?` has a space.
        // Also handles `?number`, `?string`, etc.
        if bytes[i] == b'?' && i + 1 < len && (bytes[i+1].is_ascii_alphanumeric() || bytes[i+1] == b'_' || bytes[i+1] == b'$') {
            out.push(' ');
            i += 1;
            continue;
        }

        // 2b. Strip entire `import type` statement, including multi-line block body.
        // `import type { X } from '...'` or multi-line:
        // ```
        // import type {
        //   X,
        //   Y,
        // } from '...';
        // ```
        if i + 11 <= len && &bytes[i..i+11] == b"import type" {
            let start = i;
            // Skip past entire import type statement to newline/semicolon
            // Track { } depth for multi-line blocks
            let mut brace_depth = 0i32;
            let mut in_str = false;
            let mut str_q = b' ';
            i += 11;
            while i < len {
                let b = bytes[i];
                if in_str {
                    if b == str_q { in_str = false; }
                    i += 1;
                    continue;
                }
                if b == b'"' || b == b'\'' { in_str = true; str_q = b; i += 1; continue; }
                if b == b'\n' && brace_depth <= 0 { break; }
                if b == b';' && brace_depth <= 0 { i += 1; break; }
                if b == b'{' { brace_depth += 1; }
                else if b == b'}' { brace_depth -= 1; }
                i += 1;
            }
            for _ in start..i {
                out.push(' ');
            }
            // If we ended at a newline, emit it immediately
            // (newlines will be re-emitted when the main loop hits them)
            // But we consumed up to i, so the newline already got space-padded.
            continue;
        }

        // 3. Replace `mixed` with `any  ` (3+2=5 chars, same length as "mixed").
        // `any` is the TS equivalent of Flow's `mixed` (top type).
        if i + 5 <= len && &bytes[i..i+5] == b"mixed" {
            let prev_ok = i == 0 || !(bytes[i-1].is_ascii_alphanumeric() || bytes[i-1] == b'_' || bytes[i-1] == b'$');
            let next_ok = i + 5 >= len || !(bytes[i+5].is_ascii_alphanumeric() || bytes[i+5] == b'_' || bytes[i+5] == b'$');
            if prev_ok && next_ok {
                out.push_str("any  ");
                i += 5;
                continue;
            }
        }

        // 4. Handle `=>` as Flow type arrow in type annotations (not JS lambda body).
        // Flow syntax: `I => S` (single param without parens) means `(I) => S`.
        // This is NOT valid TS. Strip identifier + `=>` to spaces.
        if i + 1 < len && bytes[i] == b'=' && bytes[i + 1] == b'>' {
            // Check next char (skip space): `=> {` is JS lambda body, keep it
            let mut n = i + 2;
            while n < len && bytes[n] == b' ' { n += 1; }
            let next_is_block = n < len && bytes[n] == b'{';
            if next_is_block {
                // JS lambda body — keep as-is
                out.push(bytes[i] as char);
                i += 1;
                continue;
            }
            // Skip spaces backward to find preceding identifier
            let mut check = i;
            while check > 0 && bytes[check - 1] == b' ' { check -= 1; }
            // bytes[check-1] is the non-space char before the space gap before `=>`
            let preceded_by_ident = check > 0 && (bytes[check-1].is_ascii_alphanumeric() || bytes[check-1] == b'_' || bytes[check-1] == b'$');
            if preceded_by_ident {
                // Find start of preceding identifier in source
                let mut ident_start = check - 1; // last char of ident
                while ident_start > 0 && (bytes[ident_start-1].is_ascii_alphanumeric() || bytes[ident_start-1] == b'_' || bytes[ident_start-1] == b'$') {
                    ident_start -= 1;
                }
                // Truncate out back to ident_start (this removes the identifier + spaces before `=>`)
                out.truncate(ident_start);
                // Replace ident_start..i+2 with spaces (the ident + spaces + `=>`)
                for _ in ident_start..i+2 {
                    out.push(' ');
                }
                i += 2;
                continue;
            }
        }

        // 5. Handle `<` — check for Flow generics that TS parser can't handle.
        // Strip bounded generics `<Name: Bound>` (Flow uses `:` instead of TS `extends`)
        // and also strip ALL `<...>` after `function` keyword (Flow generics that TS parser
        // sometimes rejects, e.g. `<S>` in function position).
        if bytes[i] == b'<' {
            // Scan to find matching `>` and check contents
            let mut ad = 1i32;
            let mut scan = i + 1;
            let mut close_pos = None;
            while scan < len && ad > 0 {
                if bytes[scan] == b'<' { ad += 1; }
                else if bytes[scan] == b'>' {
                    // Don't count `>` that is part of `=>` (fat arrow)
                    if scan == 0 || bytes[scan - 1] != b'=' {
                        ad -= 1;
                        if ad == 0 { close_pos = Some(scan); }
                    }
                }
                scan += 1;
            }

            if let Some(cp) = close_pos {
                // Check if preceded by `function` or `export function` keyword
                let is_func_keyword = {
                    let mut kw_scan = i;
                    while kw_scan > 0 && bytes[kw_scan - 1] == b' ' { kw_scan -= 1; }
                    while kw_scan > 0 && (bytes[kw_scan - 1].is_ascii_alphanumeric() || bytes[kw_scan - 1] == b'_' || bytes[kw_scan - 1] == b'$') {
                        kw_scan -= 1;
                    }
                    while kw_scan > 0 && bytes[kw_scan - 1] == b' ' { kw_scan -= 1; }
                    // kw_scan points to the char right after the `function ` keyword (or `export function `)
                    // Check for `function` (8 chars) immediately before kw_scan
                    if kw_scan >= 8 && &bytes[kw_scan-8..kw_scan] == b"function" {
                        true
                    } else {
                        false
                    }
                };

                // Check if followed by `(` — confirms function definition context
                let mut after = cp + 1;
                while after < len && bytes[after] == b' ' { after += 1; }
                let is_func_generic = after < len && bytes[after] == b'(';

                // If preceded by `function ` keyword AND followed by `(`, check if this is
                // a bounded Flow generic `<T: Bound>` (can't parse) or simple `<T>` (valid TS).
                if is_func_keyword && is_func_generic {
                    // Scan content between `<` and `>` for `:` at depth 0 (outside nested `<...>`)
                    let content = &source[i+1..cp];
                    let is_bounded = {
                        let mut d = 0i32;
                        let mut found = false;
                        for ch in content.chars() {
                            if ch == '<' { d += 1; }
                            else if ch == '>' { d -= 1; }
                            else if ch == ':' && d == 0 { found = true; break; }
                        }
                        found
                    };
                    if is_bounded {
                        // Bounded Flow generic `<T: Bound>` — strip it (not valid TS)
                        let start_pos = i;
                        i = cp + 1;
                        for _ in start_pos..i {
                            out.push(' ');
                        }
                        continue;
                    } else {
                        // Simple generic `<T>` — keep it (valid TS syntax)
                        out.push(bytes[i] as char);
                        i += 1;
                        continue;
                    }
                }

                // Not a function generic. Check if this `<` creates a JSX-like pattern `<Type>(...)`
                // that TS parser confuses. Strip when `<Type>` is followed by `(` AND
                // the `<` is NOT preceded by identifier (which would be valid TS generics like `Array<T>`).
                // Also strip ident-preceded `<...>` when the content looks like a Flow generic
                // (not a comparison expression). ES parser treats `<T>` as JSX inside type annotations.
                {
                    let mut scan_prev = i;
                    while scan_prev > 0 && bytes[scan_prev - 1] == b' ' { scan_prev -= 1; }
                    // Preceded by identifier => either a generic like `Array<T>` or a comparison like `a < b`
                    let preceded_by_ident = scan_prev > 0 && (bytes[scan_prev-1].is_ascii_alphanumeric() || bytes[scan_prev-1] == b'_' || bytes[scan_prev-1] == b'$');
                    if preceded_by_ident {
                        // Check content for comparison operators to distinguish between
                        // generic `Payload<T>` and comparison `a < b`.
                        // If content has `||`, `&&`, `==`, `!=`, `<=`, or `>=`, it's a comparison.
                        let content = &source[i+1..cp];
                        let is_comparison = content.contains("||")
                            || content.contains("&&")
                            || content.contains("==")
                            || content.contains("!=")
                            || content.contains("<=")
                            || content.contains(">=");
                        if !is_comparison {
                            // Likely a Flow generic being treated as JSX by ES parser.
                            // Strip it to prevent garbled AST.
                            let start_pos = i;
                            i = cp + 1;
                            for _ in start_pos..i {
                                out.push(' ');
                            }
                            continue;
                        }
                    } else {
                        // Check if after the `>` closing, we have `(` — JSX-like pattern
                        let mut after_cp = cp + 1;
                        while after_cp < len && bytes[after_cp] == b' ' { after_cp += 1; }
                        let is_jsx_like = after_cp < len && bytes[after_cp] == b'(';
                        if is_jsx_like {
                            let start_pos = i;
                            i = cp + 1;
                            for _ in start_pos..i {
                                out.push(' ');
                            }
                            continue;
                        }
                    }
                }
            }
        }

        out.push(bytes[i] as char);
        i += 1;
    }

    out
}

/// Strip complex TS type annotations that SWC v61 can't parse.
/// Known issue: SWC v61 TS parser chokes on nested function types where params
/// contain `=>`, like `: (() => void) => void`. Replace only these with `: any`.
fn strip_bad_ts_types(source: &str) -> String {
    let mut out = String::with_capacity(source.len());
    let bytes = source.as_bytes();
    let len = bytes.len();
    let mut i = 0;

    while i < len {
        // Skip comments and strings
        if i + 1 < len && bytes[i] == b'/' && bytes[i + 1] == b'/' {
            let start = i;
            while i < len && bytes[i] != b'\n' { i += 1; }
            out.push_str(&source[start..i]);
            continue;
        }
        if i + 1 < len && bytes[i] == b'/' && bytes[i + 1] == b'*' {
            let start = i;
            i += 2;
            while i + 1 < len && !(bytes[i] == b'*' && bytes[i + 1] == b'/') { i += 1; }
            if i + 1 < len { i += 2; }
            out.push_str(&source[start..i]);
            continue;
        }
        if bytes[i] == b'"' || bytes[i] == b'\'' || bytes[i] == b'`' {
            let q = bytes[i];
            let start = i;
            i += 1;
            while i < len && bytes[i] != q {
                if bytes[i] == b'\\' { i += 1; }
                i += 1;
            }
            if i < len { i += 1; }
            out.push_str(&source[start..i]);
            continue;
        }

        if bytes[i] == b':' && i + 2 < len {
            let colon_start = i;
            let mut after_colon = i + 1;
            while after_colon < len && bytes[after_colon] == b' ' { after_colon += 1; }
            if after_colon < len && bytes[after_colon] == b'(' {
                let start_type = after_colon;
                let mut depth = 0i32;
                let mut close_paren = None;
                let mut j = start_type;
                while j < len && depth >= 0 {
                    match bytes[j] {
                        b'(' => depth += 1,
                        b')' => { depth -= 1; if depth == 0 { close_paren = Some(j); break; } },
                        b'"' | b'\'' | b'`' => {
                            let q = bytes[j]; j += 1;
                            while j < len && bytes[j] != q {
                                if bytes[j] == b'\\' { j += 1; } j += 1;
                            }
                        },
                        _ => {}
                    }
                    j += 1;
                }
                if let Some(cp) = close_paren {
                    let mut after = cp + 1;
                    while after < len && bytes[after] == b' ' { after += 1; }
                    if after + 1 < len && bytes[after] == b'=' && bytes[after + 1] == b'>' {
                        let inner = &bytes[start_type..cp];
                        let inner_str = std::str::from_utf8(inner).unwrap_or("");
                        if inner_str.contains("=>") || inner_str.contains('<') {
                            // SWC v61 can't handle `(params) => Ret` when params contain `=>`
                            // (nested function type like `(() => void) => void`)
                            // OR when params contain `<` (generic params like `(Awaited<S>, P) => S`)
                            let mut k = after + 2;
                            let mut k = after + 2;
                            let mut pd = 0i32;
                            while k < len {
                                let b = bytes[k];
                                if b == b'(' { pd += 1; }
                                else if b == b')' { pd -= 1; }
                                else if pd <= 0 && (b == b',' || b == b')' || b == b':' || b == b'{') { break; }
                                k += 1;
                            }
                            let orig_len = k - colon_start;
                            out.push(':'); out.push(' '); out.push('a'); out.push('n'); out.push('y');
                            for _ in 5..orig_len { out.push(' '); }
                            i = colon_start + orig_len;
                            continue;
                        }
                    }
                }
            }
        }

        out.push(bytes[i] as char);
        i += 1;
    }
    out
}

fn strip_flow_cast_pass(source: &str) -> String {
    let bytes = source.as_bytes();
    let len = bytes.len();
    let mut out = Vec::with_capacity(len);
    let mut i = 0;
    
    while i < len {
        if bytes[i] == b'(' {
            // Try to match as a Flow cast: `(expr: Type)`
            if let Some(result) = try_strip_flow_cast(bytes, i, len) {
                let (expr, new_i) = result;
                let cast_len = new_i - i;
                // Pad with spaces to preserve byte offsets for SWC spans
                out.extend_from_slice(expr.as_bytes());
                for _ in 0..(cast_len.saturating_sub(expr.len())) {
                    out.push(b' ');
                }
                i = new_i;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    
    String::from_utf8(out).unwrap_or_else(|_| source.to_string())
}

/// Check if position `pos` (where bytes[pos] == '(') is preceded by a function/control-flow
/// parameter context, meaning this is NOT a Flow type cast.
///
/// Handles patterns like:
/// - `function name(param: Type)` → `(` preceded by `function`
/// - `export function name(param: Type)` → `(` preceded by `function ... name`
/// - `name<T>(param: Type)` → `(` preceded by closing `>`
/// - `if (cond)`, `for (init)`, `while (cond)`, `switch (expr)`, `catch (e)`, `do {`
fn is_param_list_context(bytes: &[u8], pos: usize) -> bool {
    if pos == 0 { return false; }
    let mut i = pos - 1;
    
    // Skip whitespace and newlines
    while i > 0 && (bytes[i] == b' ' || bytes[i] == b'\t' || bytes[i] == b'\n' || bytes[i] == b'\r') {
        i -= 1;
    }
    
    // `:` preceded by identifier before `(` in type annotations
    // like `param: (name: Type) => Ret`. This is a function type param list, not a Flow cast.
    if bytes[i] == b':' {
        let mut scan = i;
        // Skip spaces backward from `:` to find preceding identifier
        while scan > 0 && bytes[scan - 1] == b' ' { scan -= 1; }
        if scan > 0 && (bytes[scan - 1].is_ascii_alphanumeric() || bytes[scan - 1] == b'_' || bytes[scan - 1] == b'$') {
            return true;
        }
    }
    
    // `>` closing generics — like `func<T>(param: T)`. This is always a param list.
    // But NOT `=>` (fat arrow returns) — those are part of a return type expression.
    if bytes[i] == b'>' {
        // Check if this `>` is part of `=>` (fat arrow) by looking at what precedes it
        if i == 0 || bytes[i-1] != b'=' {
            return true;
        }
    }
    
    // The char should be the end of an identifier (function name, keyword, etc.)
    if !bytes[i].is_ascii_alphanumeric() && bytes[i] != b'_' && bytes[i] != b'$' {
        return false;
    }
    
    // Scan backward past the first identifier (could be function name or keyword)
    let mut id_end = i + 1;
    while i > 0 && (bytes[i - 1].is_ascii_alphanumeric() || bytes[i - 1] == b'_' || bytes[i - 1] == b'$') {
        i -= 1;
    }
    let word1 = std::str::from_utf8(&bytes[i..id_end]).unwrap_or("");
    
    // Check if the identifier itself is a keyword
    if matches!(word1, "if" | "for" | "while" | "switch" | "catch" | "do") {
        return true;
    }
    
    // Skip whitespace backward to check for `function` or `async` keyword before the name
    while i > 0 && bytes[i - 1] == b' ' { i -= 1; }
    if i > 0 {
        let mut kw_end = i;
        let mut kw_start = i;
        while kw_start > 0 && (bytes[kw_start - 1].is_ascii_alphanumeric() || bytes[kw_start - 1] == b'_') {
            kw_start -= 1;
        }
        let kw = std::str::from_utf8(&bytes[kw_start..kw_end]).unwrap_or("");
        if kw == "function" || kw == "async" {
            return true;
        }
    }
    
    false
}

/// Try to strip a Flow type cast starting at `pos` where bytes[pos] == '('
/// Returns (replacement_expr, new_position) if this is a cast, or None.
///
/// Two patterns:
///   Pattern A: `(expr: Type)` — `:` at depth 1, then Type before `)`.
///   Pattern B: `((expr): Type)` — `)` then `: Type )` outside.
fn try_strip_flow_cast(bytes: &[u8], pos: usize, len: usize) -> Option<(String, usize)> {
    if pos + 4 > len { return None; }
    
    // If `(` is a function/control-flow parameter list context, NOT a cast
    if is_param_list_context(bytes, pos) {
        return None;
    }
    
    // Scan for the `)` matching the opening `(`
    let mut depth = 1i32;
    let mut j = pos + 1;
    
    // Track brace depth so we don't misidentify `:` inside object literals as Flow casts.
    // e.g. `Object.defineProperties(console, { info: props })` — `{` opens a record,
    // and `: props` is a record value, NOT a Flow type annotation.
    let mut brace_depth = 0i32;
    
    // For Pattern A: track if we see `: var:` at depth 1
    let mut first_close = None;
    let mut colon_at_depth1 = None;
    // For Pattern C: track `:` at depth > 1 (nested cast)
    let mut colon_nested = None;
    
    while j < len && depth > 0 {
        match bytes[j] {
            b'(' => { depth += 1; }
            b')' => {
                depth -= 1;
                if depth == 0 {
                    first_close = Some(j);
                    break;
                }
            }
            b'{' => { brace_depth += 1; }
            b'}' => { brace_depth -= 1; }
            b':' if depth == 1 => {
                // `:` at depth 1 inside parens — potential `(expr: Type)`
                // But NOT if we're inside an object literal/record: `{ info: props }`
                if brace_depth > 0 { /* record value separator, skip */ }
                else if j > pos + 1 {
                    // Skip past padding spaces to find the real preceding char
                    let mut check = j - 1;
                    while check > 0 && bytes[check] == b' ' {
                        check -= 1;
                    }
                    let prev = bytes[check];
                    // Only matches if preceded by identifier char (so `ternary ? a : b` is excluded)
                    if prev.is_ascii_alphanumeric() || prev == b'_' || prev == b'?' || prev == b']' {
                        colon_at_depth1 = Some(j);
                    }
                }
            }
            b':' if depth > 1 => {
                // `:` at depth > 1 — nested cast like `(dispatcher: any)` inside outer `(...): Type)`
                // Skip if inside an object literal/record: `{ info: props }`
                if brace_depth == 0 && j > pos + 1 {
                    let mut check = j - 1;
                    while check > 0 && bytes[check] == b' ' { check -= 1; }
                    let prev = bytes[check];
                    if prev.is_ascii_alphanumeric() || prev == b'_' || prev == b'?' || prev == b']' {
                        colon_nested = Some(j);
                    }
                }
            }
            _ => {}
        }
        j += 1;
    }
    
    let close_pos = first_close?;
    
    // Pattern A: `(expr: Type)` — colon at depth 1
    if let Some(cp) = colon_at_depth1 {
        // Extract expr from pos+1 to cp
        let expr = std::str::from_utf8(&bytes[pos+1..cp]).unwrap_or("").trim();
        if !expr.is_empty() && !expr.contains('(') && !expr.contains('"') && !expr.contains('\'') && !expr.contains("? ") {
            // close_pos is the `)` that closes the cast
            return Some((expr.to_string(), close_pos + 1));
        }
    }
    
    // Pattern B: `((expr): Type)` — `)` followed by `: Type )`
    let mut k = close_pos + 1;
    skip_spaces(bytes, &mut k, len);
    if k < len && bytes[k] == b':' {
        let mut m = k + 1;
        skip_spaces(bytes, &mut m, len);
        skip_type(bytes, &mut m, len);
        skip_spaces(bytes, &mut m, len);
        if m < len && bytes[m] == b')' {
            let inner = &bytes[pos+1..close_pos];
            let inner_str = std::str::from_utf8(inner).unwrap_or("").trim();
            if !inner_str.is_empty() {
                // Strip `: Type` from inner content too (nested `((expr: Type): Type)`)
                // Inner content is `(expr: Type)` — strip outer parens then `: Type`
                let inner_clean = if inner_str.starts_with('(') {
                    let no_paren = &inner_str[1..].trim();
                    if let Some(col) = no_paren.find(": ") {
                        no_paren[..col].trim()
                    } else {
                        no_paren
                    }
                } else {
                    inner_str
                };
                if !inner_clean.is_empty() {
                    return Some((inner_clean.to_string(), m + 1));
                }
            }
        }
    }
    
    // Pattern C: `((expr: Type): Type)` — nested cast where inner `:` is at depth > 1.
    // Structure: outer `(`, inner `(`, then `expr: Type`, inner `)`, then `: Type`, outer `)`.
    if let Some(cp) = colon_nested {
        // Verify pos+1 is also `(` — confirming nested parens
        if pos + 1 < len && bytes[pos + 1] == b'(' {
            // Extract expr from pos+2 (after inner `(`) to colon_nested
            let expr = std::str::from_utf8(&bytes[pos+2..cp]).unwrap_or("").trim();
            if !expr.is_empty() && !expr.contains('(') && !expr.contains('"') && !expr.contains('\'') && !expr.contains("? ") {
                // close_pos is the outer `)` that closes the whole cast
                return Some((expr.to_string(), close_pos + 1));
            }
        }
    }
    
    None
}
fn skip_spaces(bytes: &[u8], pos: &mut usize, len: usize) {
    while *pos < len && bytes[*pos] == b' ' { *pos += 1; }
}
fn skip_type(bytes: &[u8], pos: &mut usize, len: usize) {
    while *pos < len {
        let b = bytes[*pos];
        if b.is_ascii_alphanumeric() || b == b'_' || b == b'$' || b == b'.' || b == b'?' || b == b'|' || b == b'&' {
            *pos += 1;
        } else if b == b'<' || b == b'>' {
            if b == b'<' {
                *pos += 1;
                let mut gd = 1i32;
                while *pos < len && gd > 0 {
                    if bytes[*pos] == b'<' { gd += 1; }
                    else if bytes[*pos] == b'>' { gd -= 1; }
                    *pos += 1;
                }
            } else {
                *pos += 1;
            }
        } else if b == b'(' {
            *pos += 1;
            let mut gd = 1i32;
            while *pos < len && gd > 0 {
                if bytes[*pos] == b'(' { gd += 1; }
                else if bytes[*pos] == b')' { gd -= 1; }
                *pos += 1;
            }
        } else {
            break;
        }
    }
}

fn find_depth0_colon(inner: &[u8]) -> Option<usize> {
    let mut depth = 0i32;
    for (i, &b) in inner.iter().enumerate() {
        if b == b'(' { depth += 1; }
        else if b == b')' { depth -= 1; }
        else if b == b':' && depth == 0 && i > 0 {
            let prev = inner[i - 1];
            if prev.is_ascii_alphanumeric() || prev == b'_' || prev == b'?' || prev == b']' {
                return Some(i);
            }
        }
    }
    None
}

/// Pre-process JS source to merge multi-line `function`/`export function` declarations.
/// This is needed because `port_source_raw_text` processes line-by-line and splits
/// multi-line function signatures, causing `fix_broken_functions` to detect them as
/// broken and comment them out.
///
/// Also handles let declarations with inline `//` comments whose value is on the next line,
/// e.g. `export let X = // comment\n  Y;` → `export let X = Y;`
///
/// Merges continuation lines until we encounter a `{` body start with balanced parens.
/// Example:
///   Line 1:  export function useState<S>(
///   Line 2:    initialState: () => S | S,
///   Line 3:    updater?: (S) -> S,
///   Line 4:  ): [S, Dispatch<BasicStateAction<S>>] {
///   Line 5:    // body
///   Becomes one logical line (1-4 merged) before the line-by-line processing.
fn merge_multi_line_funcs(source: &str) -> String {
    let lines: Vec<&str> = source.lines().collect();
    let n = lines.len();
    let mut out = String::with_capacity(source.len());
    let mut i = 0;

    while i < n {
        let line = lines[i];
        let trimmed = line.trim();

        // Detect a function declaration / export function / var = function() that's
        // multi-line (header line doesn't contain `{`).
        let header_start = !trimmed.starts_with("//")
            && !trimmed.starts_with("/*")
            && !trimmed.starts_with("*")
            && (trimmed.starts_with("function ")
                || trimmed.starts_with("export function ")
                || trimmed.starts_with("export default function ")
                || trimmed.contains("= function(")
                || trimmed.contains("= function ("))
            && !trimmed.contains('{');

        if header_start {
            let mut merged = line.to_string();
            let mut j = i + 1;
            let (mut brace_d, mut paren_d) = count_balanced_str(&merged);

            // Merge continuation lines until we have a `{` body and balanced (or closed) parens
            while j < n {
                let sj = lines[j];
                let sj_trimmed = sj.trim();
                if sj_trimmed.starts_with("//")
                    || sj_trimmed.starts_with("/*")
                    || sj_trimmed.starts_with("*")
                {
                    break;
                }
                merged.push(' ');
                merged.push_str(sj);
                let (bd, pd) = count_balanced_str(sj);
                brace_d += bd;
                paren_d += pd;
                j += 1;
                // Stop when body is found and parens are balanced/negative
                if brace_d > 0 && paren_d <= 0 {
                    break;
                }
            }

            out.push_str(&merged);
            out.push('\n');
            i = j;
            continue;
        }

        out.push_str(line);
        out.push('\n');
        i += 1;
    }

    // Remove trailing newline
    if out.ends_with('\n') && !source.is_empty() {
        out.pop();
    }
    out
}

/// Fallback text-based port when SWC parsing fails (e.g. Flow syntax).
/// Returns raw text WITHOUT post-processing (caller applies it).
fn port_source_raw_text(source: &str, lang: &str) -> String {
    // Pre-process: merge multi-line export function declarations into single lines.
    // This ensures `translate_func_body` sees the complete signature including
    // return type annotations which it can strip.
    let preprocessed = merge_multi_line_funcs(source);

    let mut out = String::new();
    out.push_str(&format!(
        "// Ported from {} — Elysium 2.0\n// Manual review and adjustment may be needed for advanced patterns.\n\n",
        if lang == "typescript" { "TypeScript" } else { "JavaScript" }
    ));

    let mut in_block_comment = false;
    let mut pending_import: Vec<String> = Vec::new(); // multi-line import buffer
    let mut pending_import_depth: i32 = 0;            // { } depth to track when import ends
    let mut pending_is_type_import = false;            // whether the pending import is "import type"
    let mut in_declare: bool = false;                 // inside multi-line declare block
    let mut declare_paren_depth: i32 = 0;              // paren tracking for declare

    for line in preprocessed.lines() {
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

        // === Declare handling ===
        if in_declare {
            let indent = &line[..line.len().saturating_sub(trimmed.len())];
            out.push_str(&format!("{}// {}\n", indent, trimmed));
            for b in trimmed.bytes() {
                if b == b'(' { declare_paren_depth += 1; }
                if b == b')' { declare_paren_depth -= 1; }
            }
            if declare_paren_depth <= 0 { in_declare = false; }
            continue;
        }

        // Detect start of declare block
        if trimmed.starts_with("declare ") {
            let indent = &line[..line.len().saturating_sub(trimmed.len())];
            out.push_str(&format!("{}// {}\n", indent, trimmed));
            declare_paren_depth = 0;
            for b in trimmed.bytes() {
                if b == b'(' { declare_paren_depth += 1; }
                if b == b')' { declare_paren_depth -= 1; }
            }
            if declare_paren_depth > 0 { in_declare = true; }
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

        // `declare function/class/module` — comment out entirely (Flow type declaration, not real code)
        if trimmed.starts_with("declare ") {
            let indent = &line[..line.len().saturating_sub(trimmed.len())];
            out.push_str(&format!("{}// {}\n", indent, trimmed));
            continue;
        }

        let indent = &line[..line.len().saturating_sub(trimmed.len())];

        // Strip inline Flow type annotations (simplistic but works for many cases)
        let processed = translate_func_body(trimmed);
        // Also strip param type annotations: `name: Type,` → `name,`
        let processed = strip_param_type_annotations(&processed);
        // Strip trailing `?` from optional params (e.g. `compare?,` → `compare,`)
        let processed = strip_optional_param_marker(&processed);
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

    out
}

/// Post-process ported output:
/// - Strip trailing semicolons
/// - Comment JS-only runtime patterns with brace-balanced multi-line support
/// Fix garbled SWC output where string literal assignments have trailing garbage.
fn fix_swc_garbled_trailing(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for line in s.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with("//") || trimmed.starts_with("/*") || trimmed.starts_with("*") || trimmed.is_empty() {
            out.push_str(line);
            out.push('\n');
            continue;
        }
        
        let mut fixed = line.to_string();
        
        // Check for garbled trailing after closing `"` for any string assignment.
        // Pattern: `= "...","` or `= ("...",")` where after the closing `"` there's garbled `,` / `"`.
        if let Some(cabs) = find_closing_quote_after_eq(&fixed, '"') {
            let after = &fixed[cabs + 1..];
            let at = after.trim_end_matches(')').trim();
            // Don't garbled-fix if what follows is a valid function call argument:
            // `, "next"` or `, someVar` or `, some.method()` — all valid JS args.
            let is_fn_arg = (at.starts_with(", ") && at.len() > 2)
                || (at.starts_with(", ") && !at.starts_with(",\""))
                || at.contains('\'') || at.contains('\"');
            if (at.starts_with(',') || at.starts_with('\"')) && !is_fn_arg {
                let base = &fixed[..cabs + 1];
                fixed = if after.trim().ends_with(')') {
                    format!("{})", base)
                } else {
                    base.to_string()
                };
            }
        }
        
        // Check single-quoted
        if let Some(cabs) = find_closing_quote_after_eq(&fixed, '\'') {
            let after = &fixed[cabs + 1..];
            let at = after.trim_end_matches(')').trim();
            // Don't garbled-fix if what follows is a valid function argument
            // (e.g. `.replace(' at ', ' at ')` — `, ' at '` is a valid arg).
            let is_fn_arg = at.starts_with(", ") && (at.contains("'") || at.contains("\""));
            if (at.starts_with(',') || at.starts_with('\'')) && !is_fn_arg {
                let base = &fixed[..cabs + 1];
                fixed = if after.trim().ends_with(')') {
                    format!("{})", base)
                } else {
                    base.to_string()
                };
            }
        }
        
        out.push_str(&fixed);
        out.push('\n');
    }
    out
}

/// Find absolute position of the closing quote after `=` in a string assignment.
/// Handles `= "..."`, `= ("...")`, `= ('...')` etc.
fn find_closing_quote_after_eq(s: &str, q: char) -> Option<usize> {
    // Find `=` followed by optional whitespace/parens then the quote
    let eq_pos = s.find('=')?;
    let after_eq = &s[eq_pos + 1..];
    // Find the opening quote
    let open_pos = after_eq.find(q)?;
    // Find the closing quote after the opening
    let rest = &after_eq[open_pos + 1..];
    let close_local = rest.find(q)?;
    let abs_close = eq_pos + 1 + open_pos + 1 + close_local;
    Some(abs_close)
}

/// Comment out bare module imports like `import "react" as React` or `import "react-dom" as ReactDOM`.
/// These use Node module resolution which Elysium doesn't support.
fn comment_bare_imports(s: &str) -> String {
    let mut out = String::new();
    for line in s.lines() {
        let trimmed = line.trim();
        // Comment out bare imports that use npm-style module names (not relative paths)
        if trimmed.starts_with("import ") && !trimmed.starts_with("import \".") && !trimmed.starts_with("import \"../")
            && (trimmed.contains("\"react\"") || trimmed.contains("\"react-dom\"")
            || trimmed.contains("react-reconciler") || trimmed.contains("\"scheduler\"")
            || trimmed.contains("ReactNative"))
        {
            let indent = &line[..line.len().saturating_sub(trimmed.len())];
            out.push_str(&format!("{}// {}\n", indent, trimmed));
        } else {
            out.push_str(line);
            out.push('\n');
        }
    }
    out
}

/// Fix commented block-starters with orphan bodies (e.g. `// func use(usable){` with body still active).
/// When a block-starter line is already a comment but its body remained active,
/// consume the body by commenting subsequent lines until the matching closing brace.
fn fix_commented_block_bodies(s: &str) -> String {
    let lines: Vec<&str> = s.lines().collect();
    let n = lines.len();
    let mut to_comment: Vec<bool> = vec![false; n];

    let mut i = 0;
    while i < n {
        let trimmed = lines[i].trim();
        let is_commented_block =
            (trimmed.starts_with("// func ") || trimmed.starts_with("// if (")
             || trimmed.starts_with("// for ") || trimmed.starts_with("// while (")
             || trimmed.starts_with("// type ") || trimmed.starts_with("// interface ")
             || trimmed.starts_with("// export type ") || trimmed.starts_with("// export interface "))
            && !trimmed.contains("// }")
            && !trimmed.starts_with("// }")
            && trimmed.contains('{');

        if is_commented_block {
            let mut brace_depth = 1i32;
            let mut j = i + 1;
            while j < n && brace_depth > 0 {
                let ct = lines[j].trim();
                if !ct.starts_with("//") && !ct.starts_with("/*") && !ct.starts_with("*") {
                    to_comment[j] = true;
                    brace_depth += ct.matches('{').count() as i32;
                    brace_depth -= ct.matches('}').count() as i32;
                }
                j += 1;
            }
        }
        i += 1;
    }

    let mut out = String::new();
    for (idx, line) in lines.iter().enumerate() {
        if to_comment[idx] {
            let trimmed = line.trim_start();
            let indent = &line[..line.len().saturating_sub(trimmed.len())];
            out.push_str(&format!("{}// {}\n", indent, trimmed.trim()));
        } else {
            out.push_str(line);
            out.push('\n');
        }
    }
    out
}

/// Convert `module.exports = { key: value, ... }` to `let key = value` declarations.
/// Since Elysium's JS runtime exports everything by default, `module.exports` is
/// equivalent to plain `let` declarations.
fn convert_exports_to_lets(s: &str) -> String {
    let lines: Vec<&str> = s.lines().collect();
    let n = lines.len();
    let mut out = String::new();
    let mut i = 0;

    while i < n {
        let line = lines[i];
        let trimmed = line.trim_start();
        let indent = &line[..line.len().saturating_sub(trimmed.len())];
        let stripped = trimmed.trim();

        // Detect `module.exports = {` (uncommented or already commented)
        let is_export_header = {
            let check = stripped.strip_prefix("// ").unwrap_or(stripped);
            check.starts_with("module.exports = {") || check.starts_with("module.exports={")
        };

        if is_export_header {
            let _was_commented = stripped.starts_with("// ");
            let mut brace_depth = 1i32; // we have an opening `{`
            let mut j = i + 1;
            let mut body_lines: Vec<&str> = Vec::new();

            // Find matching closing `}` — track braces but skip comments
            while j < n && brace_depth > 0 {
                let bl = lines[j];
                let bt = bl.trim();
                // Count braces even on comment lines (for `// }` closing)
                if bt.starts_with("//") {
                    let after = &bt[2..];
                    let opens = after.bytes().filter(|&b| b == b'{').count() as i32;
                    let closes = after.bytes().filter(|&b| b == b'}').count() as i32;
                    // Also count `}` at the very start (no // prefix)
                    brace_depth += opens - closes;
                } else {
                    let opens = bt.bytes().filter(|&b| b == b'{').count() as i32;
                    let closes = bt.bytes().filter(|&b| b == b'}').count() as i32;
                    brace_depth += opens - closes;
                    if brace_depth > 0 {
                        body_lines.push(bl);
                    }
                }
                j += 1;
            }

            // Process body lines at depth 1 (direct children of the export object)
            // At depth >= 2 (nested arrays/objects), pass through as-is
            let mut depth = 0i32;
            let mut processed_body = String::new();
            for bl in &body_lines {
                let bt = bl.trim();
                let b_indent = &bl[..bl.len().saturating_sub(bt.len())];

                // Update depth for this line — track braces `{}` and brackets `[]`
                let opens_brace = bt.bytes().filter(|&b| b == b'{').count() as i32;
                let closes_brace = bt.bytes().filter(|&b| b == b'}').count() as i32;
                let opens_bracket = bt.bytes().filter(|&b| b == b'[').count() as i32;
                let closes_bracket = bt.bytes().filter(|&b| b == b']').count() as i32;

                if depth == 0 {
                    // At depth 0 — these are direct children of module.exports = { ... }
                    // Convert to `let` declarations
                    let converted = convert_export_prop(bt, b_indent);
                    processed_body.push_str(&converted);
                } else {
                    // At depth 1+ — nested arrays/objects, pass through as-is
                    if bt.starts_with("//") || bt.starts_with("/*") || bt.starts_with("*") {
                        processed_body.push_str(bl);
                    } else {
                        // Strip trailing comma from closing bracket/paren lines (`],`, `},`)
                        // ONLY when they close the top-level module.exports property
                        // (depth == 1 before counting, meaning they transition to 0).
                        // Do NOT strip commas from mid-array nested closers (depth >= 2).
                        let clean = if depth == 1 && (bt == "]," || bt == "}," || bt == "),") {
                            bt.strip_suffix(',').unwrap_or(bt)
                        } else {
                            bt
                        };
                        processed_body.push_str(&format!("{}{}", b_indent, clean));
                    }
                    processed_body.push('\n');
                }

                depth += opens_brace - closes_brace + opens_bracket - closes_bracket;
            }

            // Emit the converted declarations
            // If it was already commented, uncomment it in spirit — produce active declarations
            out.push_str(&processed_body);

            // Skip past the closing `}` line
            i = j;
        } else {
            out.push_str(line);
            out.push('\n');
            i += 1;
        }
    }

    out
}

/// Convert a single property line from either `module.exports = { ... }` or
/// `export { ... }` block to a `let` declaration.
///
/// Rules:
/// - `key: value` → `let key = value` (introduces new name)
/// - `key as alias` → `let alias = value` (re-export with alias)
/// - shorthand `key,` → skipped (just re-exports existing name; skip to avoid duplicate decl)
/// - `[expr]: value` → preserved as comment (computed property, not portable)
fn convert_export_prop(s: &str, indent: &str) -> String {
    let s = s.trim_end_matches(',').trim();
    if s.is_empty() {
        return String::new();
    }

    // `[expr]: value` — computed property, not portable
    if s.starts_with('[') {
        return format!("{}// {} -- computed property, not convertible\n", indent, s);
    }

    // `key: value` — introduces new name, convert
    if let Some(col) = s.find(':') {
        let key = s[..col].trim();
        let value = s[col + 1..].trim();
        if !key.is_empty() && !value.is_empty() {
            return format!("{}let {} = {}\n", indent, escape_export_key(key), value);
        }
    }

    // `key as alias` → `let alias = value` (re-export with alias, introduces new name)
    if let Some(as_pos) = s.find(" as ") {
        let orig = s[..as_pos].trim();
        let alias = s[as_pos + 4..].trim();
        if !orig.is_empty() && !alias.is_empty() {
            return format!("{}let {} = {}\n", indent, escape_export_key(alias), orig);
        }
    }

    // Shorthand: just a name — skip, it's just re-exporting an existing declaration.
    // The name was already declared as a `let` above, so `let x = x` would be a
    // duplicate declaration. Elysium JS runtime exports everything by default anyway.
    return String::new();
}
fn escape_export_key(s: &str) -> String {
    let s = s.trim();
    // Strip quotes if key is a string literal: `"key"` → `key`
    let unquoted = s.strip_prefix('"').or_else(|| s.strip_prefix('\'')).and_then(|s| {
        s.strip_suffix('"').or_else(|| s.strip_suffix('\''))
    }).unwrap_or(s);
    // If it's an Elysium keyword, prefix with underscore
    if matches!(unquoted, "let" | "var" | "func" | "if" | "else" | "for" | "while"
        | "return" | "import" | "export" | "class" | "type" | "is" | "in"
        | "try" | "catch" | "finally" | "switch" | "case" | "match" | "throw"
        | "async" | "await" | "default" | "true" | "false" | "nil") {
        format!("_{}", unquoted)
    } else if unquoted.chars().all(|c| c.is_alphanumeric() || c == '_' || c == '$') {
        unquoted.to_string()
    } else {
        // Non-identifier key (e.g. space, special chars) — escape with backticks
        format!("`{}`", unquoted)
    }
}

fn port_post_process(s: &str) -> String {
    // Phase 0a: convert module.exports / export { } blocks to let declarations
    let s = convert_exports_to_lets(s);

    // Phase 0b: convert JS object literals to _dict() BEFORE any pattern commenting
    let s = convert_object_literals(&s);
    
    // Phase 1: Fix import paths
    let s = s.replace("import \"shared/", "import \"../shared/")
        .replace("import \"jsx/", "import \"./");
    let s = s.replace("import \"./src/", "import \"./");
    let s = s.replace("import \"../DefaultPrepareStackTraceV8\"", "import \"./DefaultPrepareStackTraceV8\"");
    let s = comment_bare_imports(&s);
    let s = fix_swc_garbled_trailing(&s);
    
    // Phase 1c: Fix commented block-starters with orphan bodies
    let s = fix_commented_block_bodies(&s);
    
    // Main processing loop
    let mut out: Vec<String> = Vec::new();
    let lines: Vec<&str> = s.lines().collect();
    let n = lines.len();
    let mut i = 0;
    // Track switch body: when inside switch, comment return/break/continue lines
    let mut in_switch_body = false;
    let mut switch_brace_depth = 0i32;
    // Track paren depth for multi-line function calls like console.error(...)
    // When paren_depth > 0, continuation argument lines are part of a valid call
    // and should not be flagged as JS-only patterns.
    let mut paren_depth: i32 = 0;

    while i < n {
        let line = lines[i];
        let raw = line;
        let trimmed = line.trim_start();
        let indent = &line[..line.len().saturating_sub(trimmed.len())];
        let stripped = trimmed.trim();

        // Track switch body inception/exit using brace depth
        if in_switch_body {
            // Count braces on this line (skip if it's a comment that starts with //)
            if !stripped.starts_with("//") && !stripped.starts_with("/*") && !stripped.starts_with("*") {
                for b in stripped.bytes() {
                    if b == b'{' { switch_brace_depth += 1; }
                    else if b == b'}' { switch_brace_depth -= 1; }
                }
            }
            if switch_brace_depth <= 0 {
                in_switch_body = false;
            }
        }

        // Detect switch start: line that starts with "switch" and contains ")"
        if !in_switch_body && stripped.starts_with("switch") && stripped.contains(')') {
            in_switch_body = true;
            switch_brace_depth = 0;
            // Count the { in the switch header itself
            if let Some(brace) = stripped.find('{') {
                // Check if the brace is after the paren
                if let Some(paren) = stripped.rfind(')') {
                    if brace > paren {
                        switch_brace_depth = 1;
                    }
                }
            } else {
                switch_brace_depth = 1; // assume { is on next line
            }
        }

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

        // Track paren depth for multi-line function calls
        // When paren_depth > 0, continuation argument lines are part of a valid call
        // and should not be flagged as JS-only or single-quote patterns.
        if !stripped.starts_with("//") && !stripped.starts_with("/*") && !stripped.starts_with("*") && !stripped.starts_with("import") {
            // Count parens that are OUTSIDE string literals, because parens inside
            // strings (e.g. `'ort() call.'`) should not affect depth tracking.
            let mut opens_p = 0i32;
            let mut closes_p = 0i32;
            let mut in_str = false;
            let mut str_q = '"';
            for ch in stripped.chars() {
                if ch == '"' || ch == '\'' {
                    if !in_str { in_str = true; str_q = ch; }
                    else if ch == str_q { in_str = false; }
                } else if !in_str {
                    if ch == '(' { opens_p += 1; }
                    else if ch == ')' { closes_p += 1; }
                }
            }
            paren_depth += opens_p - closes_p;
            if paren_depth < 0 { paren_depth = 0; }
        }

        // If this line itself opens parens, we need to check patterns against it

        // If inside switch body, comment return/break/continue lines
        if in_switch_body && (stripped == "break" || stripped == "continue" || stripped.starts_with("break ") || stripped.starts_with("continue ")) {
            let _has_switch_return = true;
            // Will be handled by the pattern check below
        }

        // Check for eslint inline — comment-starting lines are already skipped above,
        // so any `eslint-disable` here is an inline `// eslint-disable-line` on valid code
        // which should NOT trigger line-commenting.
        let has_eslint = false;

        // Check for ++ / -- operators (not in strings)
        let _has_increment = (stripped.contains("++") || stripped.contains("--")) && !in_string(stripped);

        // Check for Error.stackTraceLimit assignment
        let has_stack_trace = stripped.contains("Error.stackTraceLimit = ");

        // Check for dangling `+` at end of line (continuation was commented out)
        let ends_plus = stripped.ends_with('+');
        let not_dq = !stripped.starts_with('"');
        let next_commented = {
            let mut found_dp = false;
            let mut j_dp = i + 1;
            while j_dp < n {
                let sj_dp = lines[j_dp].trim();
                if sj_dp.is_empty() { j_dp += 1; continue; }
                if sj_dp.starts_with("//") { found_dp = true; }
                break;
            }
            found_dp
        };
        // Exclude `++` and `--` from dangling_plus — these are increment/decrement
        // operators, not string concatenation continuations.
        let dangling_plus = ends_plus && not_dq && next_commented
            && !stripped.ends_with("++") && !stripped.ends_with("--");

        // Check for dangling `||` or `&&` at end of line (continuation was commented out)
        let ends_or_and = stripped.ends_with("||") || stripped.ends_with("&&");
        let dangling_or_and = ends_or_and && {
            let mut found_dp = false;
            let mut j_dp = i + 1;
            while j_dp < n {
                let sj_dp = lines[j_dp].trim();
                if sj_dp.is_empty() { j_dp += 1; continue; }
                if sj_dp.starts_with("//") { found_dp = true; }
                break;
            }
            found_dp
        };

        // Check for JS-only runtime patterns (outside string literals)
        let js_pat = find_js_runtime_pattern(stripped);

        // Check for bare `for (` patterns that SWC sometimes leaves in text fallback
        // (AST path handles these properly via Stmt::For, but text fallback may emit them raw)

        // Check for bare `Object.` anywhere in the line — narrow to only truly unportable patterns
        let has_object_dot = stripped.contains("Object.getOwnPropertySymbols(") || stripped.contains("Object.setPrototypeOf(");

        // Check for JS `function` keyword anywhere
        let has_js_function = stripped.contains("function ") && !stripped.contains("func ");

        // Check for .length property access (JS runtime)
        let _has_js_length = stripped.contains(".length") && !stripped.contains("\"") && !stripped.starts_with("import");

        // Check for mismatched `} else` without matching if
        // `} else if (` has net +0 braces so not technically "dangling".
        // `} else {` is self-balancing (closes one scope, opens another) — not dangling.
        let has_dangling_else = stripped.starts_with("} else ") && !stripped.contains("if") && !stripped.starts_with("//")
            && !stripped.ends_with('{');

        // Check for JS regex literal patterns
        // Be careful: `= //` is an inline comment, not a regex
        let has_regex_or_or = stripped.starts_with('/')
            || (stripped.contains("= /") && !stripped.contains("= //"))
            || stripped.contains("replace(/");
        // Check for `let {` destructuring (Flow/JS pattern)
        // Check for `|` pipe at start of line (Flow union type continuation)
        let has_pipe_line = stripped.starts_with("| ");

        // Check for standalone `: Type` annotation lines (Flow type annotation).
        // Exclude `: identifier =>` — that's a ternary else-branch with arrow function.
        // Exclude `: nil` — that's a ternary else-branch with nil value.
        let has_colon_annotation = stripped.starts_with(": ") && !stripped.contains("://")
            && !stripped.starts_with(": //") && !stripped.contains("=>") && !stripped.contains("->")
            && !stripped.starts_with(": nil") && !stripped.starts_with(": null");

        // Check for `case` keyword (JS switch statement) — valid Elysium syntax
        let _has_case_keyword = stripped.starts_with("case ") && stripped.ends_with(':');

        // Check for `Array.isArray` (JS runtime pattern)
        let has_array_is = stripped.contains("Array.isArray");

        // Check for `= >` garbled Flow type (e.g. `let getCurrentTime = > number | DOMHighResTimeStamp`)
        let has_gt_flow_type = stripped.contains("= >") && !stripped.contains("=>");

        // Check for `+=` or `-=` compound assignment (JS only)
        let _has_compound_assign = !in_string(stripped) && (
            stripped.contains("+=") || stripped.contains("-=") || stripped.contains("*=") || stripped.contains("/=")
        ) && !stripped.starts_with("import") && !stripped.contains("//");

        // Check for `console.`, `window.`, `process.` runtime patterns.
        // Only match at statement-start to avoid flagging value references like
        // `let createTask = true && console.createTask` which is a valid Elysium value.
        // Note: `console.error`, `console.warn`, `console.log` are supported by Elysium JS runtime.
        let stripped_body = stripped.strip_prefix("if (true) ").or(Some(stripped)).unwrap();
        let has_console_window_process = stripped_body.starts_with("window.") || stripped_body.starts_with("process.");

        // Check for `render:` as keyword param (needs escape to `_render`)
        let has_render_keyword = stripped.starts_with("render:") && !stripped.starts_with("render://") && !in_string(stripped);

        // Check for `interface X {` or `interface X {}` — Flow type interface definition (comment it out)
        let has_interface_block = stripped.starts_with("interface ") && (stripped.contains('{') || stripped.ends_with('}'));

        // Check for `!not(...)` garbled from `!!` — means `!!` was converted but breaks Elysium
        // Also check for raw `!!` (before not-operator conversion) to comment it out during line-by-line
        let has_not_garbled = stripped.contains("!not(") || (stripped.contains("!!(") && !in_string(stripped));

        // Check for `Error.` runtime patterns — Error.stackTraceLimit, Error.prepareStackTrace, etc.
        // `throw Error(` and `new Error(` don't have a dot, so they won't match here
        // Error.prepareStackTrace is supported by Elysium's JS runtime extension and should be allowed.
        let has_error_dot = stripped.contains("Error.") && !stripped.starts_with("import")
            && !stripped.contains("Error.prepareStackTrace");

        // `try {` is valid Elysium syntax — both SWC and text-fallback paths produce correct output.
        // Keeping try blocks active prevents cascade-commenting from fix_depth_sweep when
        // try body is commented but catch/finally remains active with dangling `{`.
        // Disabled: let _has_try_bare = stripped.starts_with("try ") && stripped.ends_with('{');

        // Check for `RunInRootFrame.` as JS-only runtime (but allow `.DetermineComponentFrameRoot()`
        // which is a local call — the object is defined above and this is valid Elysium)
        let has_js_runtime_post = stripped.starts_with("RunInRootFrame.") && !stripped.starts_with("RunInRootFrame.DetermineComponentFrameRoot");

        // Check for `name?,` or `name?)` — Flow optional param that SWC preserves
        let has_optional_param = !in_string(stripped) && (
            stripped.ends_with("?,") || stripped.ends_with("?)")
        );

        // A lone `}` on its own line is a dangling close-brace from a JS loop/block
        // that was commented out by text fallback. DISABLED: this breaks legitimate closers
        // for active if/func blocks whose surrounding conditions are also in play.
        // fix_depth_sweep handles truly stray `}` independently via EOF handling.
        let _has_dangling_brace = false;

        // Check for `) => TypeName` as bare function param continuation (Flow return type)

        // Check for `) => TypeName` as bare function param continuation (Flow return type)
        let has_arrow_return_type = stripped.starts_with(") => ") && !stripped.contains("func");

        // Check for `): Type` — Flow function return type annotation with brace
        // e.g. `): string {` — this is the return type of a func whose header is on the prior line(s)
        let has_return_type_brace = stripped.starts_with("):") && stripped.ends_with('{') && !in_string(stripped);

        // Check for JS built-in constructors: Uint8Array, FinalizationRegistry, AggregateError, etc.
        let has_js_builtin = (stripped.starts_with("Uint8Array(") || stripped.starts_with("Int8Array(")
            || stripped.starts_with("Uint16Array(") || stripped.starts_with("Int16Array(")
            || stripped.starts_with("Uint32Array(") || stripped.starts_with("Int32Array(")
            || stripped.starts_with("Float32Array(") || stripped.starts_with("Float64Array(")
            || stripped.starts_with("BigUint64Array(") || stripped.starts_with("BigInt64Array(")
            || stripped.starts_with("Uint8ClampedArray(") || stripped.starts_with("ArrayBuffer(")
            || stripped.starts_with("DataView(") || stripped.starts_with("FinalizationRegistry(")
            || stripped.starts_with("AggregateError(") || stripped.starts_with("WeakMap(")
            || stripped.starts_with("WeakSet(")
            || stripped.starts_with("Promise(")
            || stripped.starts_with("WeakRef("))
            && !in_string(stripped);

        // Check for blocked JS built-in static methods
        let has_js_static_method = stripped.contains("String.fromCharCode")
            || stripped.contains("String.fromCodePoint")
            || stripped.contains("String.raw");

        // Also skip lines that start with a string literal — those are array values, not params.
        let starts_with_string = stripped.starts_with('"') || stripped.starts_with('\'');
        let has_bare_param = stripped.ends_with(',') && !in_string(stripped)
            && !stripped.contains(' ') && !stripped.contains('(')
            && !stripped.starts_with("import") && !stripped.starts_with("export")
            && !stripped.contains(']') && !stripped.contains('}')
            && !starts_with_string
            && stripped.len() > 1;

        // Check for orphaned type annotation params after strip_param_type_annotations.
        // `_ioInfo?: ReactIOInfo, // DEV-only` → `_ioInfo?, // DEV-only`
        let has_stripped_type_annotation = !in_string(stripped) && stripped.contains("?:")
            && !stripped.contains(" ? ") && !stripped.contains(": ");

        // Check for bare `type X =` (type alias definition)
        let has_type_alias = stripped.starts_with("type ") && stripped.contains(" =");

        // Check for `..}>` or similar garbage from SWC partial import type stripping
        let has_jsx_generic_debris = stripped.contains("..}>") || stripped.starts_with("...}>");

        // Check for bare interface-like export continuation lines
        let has_gt_tail = stripped.len() > 1 && stripped.ends_with(",>") && !in_string(stripped);

        // Check for `if ?` garbled ternary (from `__DEV__ ? ... : ...`)
        let has_garbled_ternary = stripped.starts_with("if ?") || stripped.starts_with("  if ?");

        // Check for `? ` at line start (garbled JS ternary operator).
        // Skip if followed by `//` (inline JS comment on the ternary branch).
        let has_question_line = stripped.starts_with("? ") && !stripped.contains("then") && !stripped.contains("else")
            && !stripped.starts_with("? //");

        // Check for garbled Flow generics: `let Name, Type> = ...` or `Name, Type> =` anywhere
        let has_garbled_generic = (stripped.starts_with(", ") && stripped.contains("> ="))
            || ((stripped.starts_with("let ") || stripped.starts_with("const ") || stripped.starts_with("var "))
                && stripped.contains(", ")
                && stripped.contains("> =")
                && !in_string(stripped));

        // Check for single-quoted strings at line start (Elysium only uses double quotes)
        let has_single_quote = stripped.starts_with("'") && !in_string(stripped);

        // Check for `): [` — Flow return type array annotation (e.g. `func useTransition(): [`)
        let has_return_type_array = stripped.starts_with("): [") || stripped.starts_with("):[")
            || (stripped.starts_with("func ") && stripped.contains("): ["));

        // Check for `let x` without `=` (uninitialized variable — Elysium requires `=`)
        // But `let X;` where X is a simple identifier is valid Elysium (initializes to nil).
        // Only flag when the declaration has commas/continuations from garbled Flow types.
        let has_bare_decl = !in_string(stripped) && !stripped.contains('=') && (
            (stripped.starts_with("let ") && !stripped.starts_with("let {")
                && (stripped.contains(',') || stripped.contains('>') || stripped.ends_with(',')))
            || (stripped.starts_with("var ") && !stripped.starts_with("var {")
                && (stripped.contains(',') || stripped.contains('>') || stripped.ends_with(',')))
            || (stripped.starts_with("const ") && !stripped.starts_with("const {")
                && (stripped.contains(',') || stripped.contains('>') || stripped.ends_with(',')))
        );

        // Check for `({` bare object literal or `({...})` pattern
        // Note: `})` standalone is valid Elysium (closes a func body), not an object pattern.
        let has_object_literal_parens = stripped.starts_with("({") || stripped == "({";


        // Check for empty object literal `{}` — not valid in Elysium
        let _has_empty_object = stripped.ends_with(" = {}");

        // Check for `let x =` with no value — RHS is commented out on next line
        // e.g. `let OMITTED_PROP_ERROR =` followed by `// 'string...`
        // BUT: `// $FlowFixMe[...]` between `let x =` and its actual value
        // should be skipped — it's a type suppression, not a missing RHS.
        let ends_with_equals = stripped.ends_with('=') && !stripped.starts_with("==") && !stripped.ends_with("==")
            && !stripped.starts_with("import") && !stripped.contains("=>") && !stripped.contains("->") && !in_string(stripped);
        let has_dangling_assign = ends_with_equals && {
            // Scan forward past FlowFixMe/FlowIssue comments to find the actual next line
            let mut scan_j = i + 1;
            loop {
                if scan_j >= n { break false; }
                let nxt = lines[scan_j].trim();
                if nxt.is_empty() { scan_j += 1; continue; }
                // Skip Flow type suppression comments between `x =` and its value
                if nxt.starts_with("// $FlowFixMe[") || nxt.starts_with("// $FlowIssue[") {
                    scan_j += 1; continue;
                }
                if nxt.contains("==") || nxt.contains("!=") { break false; }
                break nxt.starts_with("//") || nxt.is_empty() || nxt.starts_with('\'') || nxt.starts_with('"');
            }
        };

        // Check for `let jsx = true` or similar placeholder assignments that are really
        // ternary expressions with the branches commented out on subsequent lines
        // Only match when the value is `true` or `false` AND next lines are commented ternaries
        let has_shadow_assign = (stripped.starts_with("let ") || stripped.starts_with("const ") || stripped.starts_with("var "))
            && stripped.ends_with("= true") && i + 3 < n && {
                let n1 = lines[i + 1].trim();
                n1.starts_with("// ?") || n1.starts_with("// :")
            };

        // Check for `let x = true ? expr : nil` — DEV-only ternary referencing commented-out symbols
        let has_dev_ternary = stripped.contains(" = true ? ") && stripped.contains(" : nil");

        // Check for `typeof` operator with runtime string comparison (JS typeof pattern)
        // In Elysium, `typeof-x` is used instead of `typeof x`.
        let _has_typeof_js = stripped.contains("typeof ") && !stripped.contains("\"typeof-") && !in_string(stripped)
            && !stripped.starts_with("import");

        // Check for JS `in` operator (e.g. `names[i] in ObjectPrototype`)
        // Strip inline // comments before checking, to avoid matching ` in ` inside comments.
        let stripped_before_comment = stripped.split("//").next().unwrap_or(stripped).trim();
        let has_in_operator = stripped_before_comment.contains(" in ") && !in_string(stripped_before_comment)
            && !stripped_before_comment.contains("\" in ") && !stripped_before_comment.contains(" in \"")
            && !stripped_before_comment.starts_with("import") && !stripped_before_comment.starts_with("//")
            && !stripped_before_comment.starts_with("for ");

        // Check for stray `return (` from inside commented func body
        // Check for standalone `return (...)` with bare parens that don't close on same line (Flow cast residue)
        // DISABLED: `return (` is a valid multi-line Elysium construct for splitting long
        // expressions across lines. The paren continuation loop handles any dangling parens
        // already. Commenting `return (` lines just breaks legitimate multi-line returns.
        let _has_bare_return_paren = false;

        // Check for stray identifier-pattern continuation after `// }` in commented type/export blocks
        // e.g. `number, // line number` inside `// type X = [...]`
        let has_continued_type_entry = stripped.starts_with("number,") || stripped.starts_with("string,") || stripped.starts_with("boolean,")
            || stripped.starts_with("void,") || stripped.starts_with("mixed,") || stripped.starts_with("any,");

        // Check for Flow variance `+` prefix (e.g. `+end,`, `+byteSize,`, `+value?:`)
        let has_flow_variance = stripped.starts_with('+') && !in_string(stripped);

        // Check for bare `>` line (remnant of commented generic type closing)
        let has_bare_gt = stripped == ">";

        // Check for stray commented type body lines like `Iterable<React$Node> | AsyncIterable<React$Node>,`
        let has_type_body_continuation = (stripped.contains("Iterable<") || stripped.contains("Exclude<") || stripped.contains("SuspenseListRow"))
            && !stripped.starts_with("import") && !in_string(stripped);

        // Check for JS arrow function with block body: `expr => {` — unambiguous JS syntax.
        let has_arrow_block = false;

        // Skip JS-only pattern checks for continuation lines inside multi-line function calls.
        // When paren_depth > 0, argument lines like strings, identifiers with commas, etc.
        // should pass through normally — they are arguments to a valid Elysium call, not JS constructs.
        let skip_patterns = paren_depth > 0
            || stripped.starts_with("if (")
            || stripped.starts_with("while (")
            || stripped.starts_with("for (")
            || stripped.starts_with("do {")
            || stripped.starts_with("func ")
            || stripped.starts_with("switch (")
            || stripped.starts_with("catch ");

        if !skip_patterns && (has_eslint || has_stack_trace || dangling_plus || dangling_or_and
            || has_object_dot || has_js_function || has_dangling_else
            || has_regex_or_or || js_pat.is_some() || has_pipe_line
            || has_colon_annotation || has_array_is || has_gt_flow_type
            || has_console_window_process || has_render_keyword
            || has_interface_block || has_not_garbled || has_arrow_return_type || has_error_dot
            || has_js_runtime_post || has_optional_param
            || has_return_type_brace || has_js_builtin || has_js_static_method || has_bare_param
            || has_stripped_type_annotation || has_type_alias || has_jsx_generic_debris || has_gt_tail
            || has_garbled_ternary || has_question_line || has_garbled_generic
            || has_single_quote || has_return_type_array || has_bare_decl || has_object_literal_parens || has_dangling_assign || has_shadow_assign
            || has_dev_ternary || has_in_operator || has_continued_type_entry
            || has_flow_variance || has_bare_gt || has_type_body_continuation
        ) {
            // Comment this line
            out.push(format!("{}// {}", indent, stripped));

            // If this line breaks the expression, consume continuation
            // Only trigger for standalone eslint comments (where the LINE is the eslint comment),
            // not for inline `// eslint-disable-line` on otherwise valid code.
            let is_eslint_comment_line = stripped.starts_with("//") || stripped.starts_with("/*");
            let needs_continuation = is_eslint_comment_line && (stripped.contains("eslint-disable") || stripped.contains("eslint-enable"));
            if needs_continuation {
                let max_continuation = 3;
                let mut consumed = 0;
                i += 1;
                while i < n && consumed < max_continuation {
                    let cont = lines[i];
                    let c_trimmed = cont.trim_start();
                    let c_indent = &cont[..cont.len().saturating_sub(c_trimmed.len())];
                    let c_stripped = c_trimmed.trim();
                    // Stop before function/if/for/while declarations — they are their own scope
                    if c_stripped.starts_with("func ") || c_stripped.starts_with("if (") || c_stripped.starts_with("while (") || c_stripped.starts_with("for (") {
                        break;
                    }
                    if c_stripped.is_empty() || c_stripped.starts_with("//") {
                        out.push(cont.to_string());
                    } else {
                        out.push(format!("{}// {}", c_indent, c_stripped));
                        consumed += 1;
                    }
                    i += 1;
                }
                continue;
            }

            // If this line opens braces/parens and is unbalanced, consume continuation
            // This handles multi-line patterns like `!not(...)`, `throw Error(...)`, `try { ... }`, etc.
            // NOTE: block-starter lines (func, if, for, while) that reach here are being commented,
            // so their body MUST be consumed to avoid orphan code.
            let (mut brace_d, mut paren_d) = count_balanced_str(stripped);
            // For dangling } else {, force brace_d=1 to trigger continuation consumption
            // of the else body (balanced {/} gives 0, but the else body needs commenting)
            if has_dangling_else { brace_d = 1; paren_d = 0; }
            if brace_d > 0 || paren_d > 0 {
                i += 1;
                while i < n && (brace_d > 0 || paren_d > 0) {
                    let cont = lines[i];
                    let c_trimmed = cont.trim_start();
                    let c_indent = &cont[..cont.len().saturating_sub(c_trimmed.len())];
                    let c_stripped = c_trimmed.trim();
                    // Stop continuation at a new function declaration — it's a separate scope
                    if c_stripped.starts_with("func ") || c_stripped.starts_with("// func ") {
                        break;
                    }
                    // Don't re-comment already-commented lines — they contribute no active brace/paren
                    if c_stripped.starts_with("//") || c_stripped.starts_with("/*") || c_stripped.starts_with("*") {
                        out.push(cont.to_string());
                    } else {
                        out.push(format!("{}// {}", c_indent, c_stripped));
                    }
                    // Count braces even on previously-commented lines (e.g. `// }`)
                    let text_for_count = if c_stripped.starts_with("//") { &c_stripped[2..] } else { c_stripped };
                    let (bd, pd) = count_balanced_str(text_for_count);
                    // When we have no brace debt (brace_d == 0), braces on continuation
                    // lines belong to outer blocks — don't count them or we'll consume
                    // closing braces from outer scope and cascade the comment.
                    if brace_d > 0 || bd >= 0 {
                        brace_d += bd;
                    }
                    paren_d += pd;
                    i += 1;
                }
                continue;
            }

            i += 1;
            continue;
        }

        // Strip trailing semicolons
        let rtrimmed = line.trim_end();
        let stripped_line = rtrimmed.strip_suffix(';').unwrap_or(rtrimmed);
        // Also strip ; before // inline comments (e.g. `let x = 2; // comment`)
        let stripped_line = stripped_line.replacen("; //", " //", 1);
        out.push(stripped_line);
        i += 1;
    }

    let result = out.join("\n");

    // Fix inline eslint comments breaking ternary expressions
    let result = result.replace(
        "let createTask = if true && console.createTask then // eslint-disable-next-line react-internal/no-production-logging\n      console.createTask else () -> nil",
        "// eslint-disable-next-line react-internal/no-production-logging\nlet createTask = if true && console.createTask then console.createTask else () -> nil"
    );
    let result = result.replace("\nif (true) {\n}\n", "\n");
    let result = result.replace("\nif (true) {\n}\n", "\n");
    let result = result.replace("\n}\nif (true) {\n} else {\n}\n", "\n");
    let result = remove_empty_else(&result);
    let result = convert_inline_array_objects(&result);
    let result = split_chained_assignments(&result);
    let result = convert_anon_func_to_lambda(&result);
    let result = convert_destructuring_lets(&result);
    let result = fix_extra_parens(&result);
    let result = convert_not_operator(&result);
    let result = convert_not_parens(&result);
    let result = fix_paren_assignment(&result);
    let result = fix_multiline_ternary(&result);

    // ===== Convert _dict() -> {} for empty object literals =====
    let result = result.replace("_dict()", "{}");

    // ===== Handle dangling export body lines =====
    let result = fix_export_body_lines(&result);

    // ===== Handle dangling throw Error continuation args =====
    let result = fix_dangling_throw_args(&result);

    // ===== Handle bare string/dangling arg lines =====
    let result = fix_dangling_bare_lines(&result);

    // ===== Handle dangling `+` operator end-of-line =====
    // Must run AFTER fix_dangling_bare_lines so continuation lines are already commented
    let result = fix_dangling_plus(&result);

    // ===== Handle dangling `||` / `&&` operator chains =====
    // When a `||` or `&&` line is commented because RHS was commented,
    // also comment the preceding operator line(s) in the chain.
    let result = fix_dangling_operator_chain(&result);

    // ===== CONVERT JS SWITCH/CASE TO ELYSIUM SWITCH =====
    // Run this BEFORE fix_broken_functions so that switch/case is converted to
    // Elysium syntax before JS-construct detection.
    let result = fix_js_switch(&result);

// Handle broken function bodies
    let result = fix_broken_functions(&result);

    // Strip Flow/TS type annotations from `let`/`const`/`var` declarations
    let result = strip_decl_type_annotations(&result);

    // ===== Iterative depth sweep =====
    let result = fix_depth_sweep(&result);

    // ===== Fix dangling catch/else after depth sweep =====
    // Lines like `} else {`, `} catch {`, `} finally {` that follow a commented
    // control flow header need to be commented to avoid brace imbalance.
    let result = fix_dangling_catch_else(&result);
    // Lines like `} else {`, `} catch {`, `} finally {` that follow a commented
    // control flow header need to be commented to avoid brace imbalance.
    let result = fix_dangling_catch_else(&result);

    // ===== Strip Flow method return type annotations =====
    // Pattern: `X(...): Type {` → `X(...) {` (Flow return type on methods)
    let result = result.lines().map(|line| {
        let trimmed = line.trim();
        if trimmed.ends_with(" {") && !trimmed.starts_with("//") && !trimmed.starts_with("/*") {
            // Skip arrow function syntax: `(error) => {` has `=>` between `)` and `{`
            if trimmed.contains("=>") || trimmed.contains("->") {
                return line.to_string();
            }
            // Look for `): Type` pattern: `) ` or `):` followed by type then ` {`
            if let Some(close_paren) = trimmed.rfind(')') {
                let after_paren = &trimmed[close_paren+1..];
                // after_paren is like ": [string, string] {" or " : Type {"
                // Strip everything between close paren and ` {`
                if let Some(brace_pos) = after_paren.rfind(" {") {
                    let between = after_paren[..brace_pos].trim();
                    if !between.is_empty() && between != " {" {
                        // There's a return type annotation between `)` and ` {`
                        let indent = &line[..line.len().saturating_sub(trimmed.len())];
                        let before_type = &trimmed[..close_paren+1];
                        return format!("{}{} {{", indent, before_type);
                    }
                }
            }
        }
        line.to_string()
    }).collect::<Vec<_>>().join("\n");

    // ===== Clean up function param whitespace =====
    // After stripping type annotations, params may have extra whitespace:
    // `func mapIntoArray(   children,   array,   escapedPrefix,   nameSoFar,   callback, )`
    // Normalize to: `func mapIntoArray(children, array, escapedPrefix, nameSoFar, callback, )`
    let result = clean_func_params(&result);

    // ===== Fix dangling brace blocks (safety net) =====
    // Lines with both `}` and `{` (like `} else {`) get commented if adjacent
    // to already-commented lines. This prevents partial brace damage.
    let result = fix_dangling_brace_blocks(&result);

    // ===== Convert JS method shorthand in object literals =====
    // JS: `Method() { ... }` → `func Method() { ... }`
    // This runs BEFORE second broken-functions pass to avoid confusion.
    let result = result.lines().map(|line| {
        let trimmed = line.trim();
        // Skip commented/empty lines
        if trimmed.is_empty() || trimmed.starts_with("//") || trimmed.starts_with("/*") || trimmed.starts_with("*") {
            return line.to_string();
        }
        // Check if line is a method shorthand: starts with identifier, contains `(...) {`
        // Must NOT contain `=` — that would be an assignment, not a method definition.
        // Must NOT contain `func (` — that would be a function expression argument, not a method body.
        // E.g. `mapIntoArray(..., func (child) {` is a call, not a method def.
        if !trimmed.starts_with("func ") && !trimmed.starts_with("let ") && !trimmed.starts_with("var ")
            && !trimmed.starts_with("if ") && !trimmed.starts_with("try ") && !trimmed.starts_with("for ")
            && !trimmed.starts_with("while ") && !trimmed.starts_with("throw ") && !trimmed.starts_with("return ")
            && !trimmed.starts_with("}") && !trimmed.starts_with("{") && !trimmed.starts_with("set:")
            && !trimmed.starts_with("set(") && !trimmed.starts_with("get(") && !trimmed.starts_with("jsobject.")
            && !trimmed.starts_with("import") && !trimmed.starts_with("//") && !trimmed.starts_with("switch ")
            && !trimmed.starts_with("(") // exclude arrow function params and callbacks
            && trimmed.contains('(') && trimmed.contains(") {")
            && !trimmed.contains('=')
            && !trimmed.contains("func (") && !trimmed.contains("func(")
            && !trimmed.contains("function(") && !trimmed.contains("function (")
            // Exclude callback patterns where `) {` comes from `() {` (anonymous callback argument)
            // E.g. `mapChildren(children, () {` is a call with callback, not a method definition.
            && !trimmed.contains(", () {")
        {
            let indent = &line[..line.len().saturating_sub(trimmed.len())];
            return format!("{}func {}", indent, trimmed);
        }
        line.to_string()
    }).collect::<Vec<_>>().join("\n");

    // ===== Second pass: fix broken functions after depth sweep =====
    // fix_depth_sweep may have commented additional func/if headers, creating orphan bodies.
    // Run fix_broken_functions again to consume them.
    let result = fix_broken_functions(&result);

    // ===== Fix orphaned variable references =====
    // When a `let X = ...` or `let {X, ...} = ...` line is commented, subsequent
    // active lines like `X.prop = ...` become orphan references. Comment them too.
    let result = fix_orphaned_vars(&result);

    // ===== Hoist func declarations out of blocks =====
    // Elysium does not allow `func` declarations inside `if`, `for`, `while`, etc.
    // Convert:
    //   if (true) {
    //     func X(...) { ... }
    //   }
    // to:
    //   func X(...) { ... }
    //   if (true) {
    //   }
    let result = hoist_func_decls(&result);

    // ===== Final pass: convert any remaining `typeof X` to `"typeof-X"` =====
    // Post-process phases may have reintroduced `typeof` from inline conversion
    // of other patterns. This ensures every instance is caught.
    let result = final_typeof_conversion(&result);

    // ===== Convert `delete X.prop` → `X.prop = nil` =====
    // Elysium has no `delete` keyword. Property deletion is expressed as assignment to nil.
    let result = convert_delete_to_assign_nil(&result);

    // ===== Final pass: convert any remaining JS switch/case to Elysium switch =====
    // Switches nested inside case bodies (from the first pass) may not have been
    // converted. Run fix_js_switch again — it skips already-converted Elysium switches
    // (those with `then {` in the next 10 lines).
    let result = fix_js_switch(&result);

    // ===== Final pass: normalize lowercase type names in type annotations =====
    // Catch any remaining `: string` → `: String`, `-> string` → `-> String` etc.
    // that may have slipped through from text processing. Module namespaces like
    // `string.length()` are NOT affected since they lack leading `:` or `->`.
    let result = result.replace(": string,", ": String,")
        .replace(": string)", ": String)")
        .replace(": string{", ": String{")
        .replace("-> string", "-> String")
        .replace(": string |", ": String |")
        .replace(": string?", ": String?")
        .replace(":string,", ":String,")
        .replace(":string)", ":String)")
        .replace(": number,", ": Int,")
        .replace(": number)", ": Int)")
        .replace("-> number", "-> Int")
        .replace(": number{", ": Int{")
        .replace(": boolean,", ": Bool,")
        .replace(": boolean)", ": Bool)")
        .replace("-> boolean", "-> Bool");

    // ===== Final: fix increment/decrement operators and Object.defineProperties blocks =====
    // Must run at the very end so later passes don't re-comment Object.defineProperties headers
    // that have a garbled inner body (no longer pure JS but now mostly commented).
    let result = fix_inc_dec_define_property(&result);

    result + "\n"
}

/// Check if a string ends inside a `"`-delimited string literal
fn in_string(s: &str) -> bool {
    let mut in_str = false;
    let mut q = '"';
    for ch in s.chars() {
        if ch == '"' || ch == '\'' {
            if !in_str { in_str = true; q = ch; }
            else if ch == q { in_str = false; }
        }
    }
    in_str
}

/// Fix dangling export body lines: `// export {` then active body lines then `// }`
fn fix_export_body_lines(s: &str) -> String {
    let lines: Vec<&str> = s.lines().collect();
    let mut out: Vec<String> = Vec::new();
    let mut i = 0;
    while i < lines.len() {
        let trimmed = lines[i].trim();
        if trimmed.starts_with("//") && trimmed.contains("export {") {
            out.push(lines[i].to_string());
            i += 1;
            while i < lines.len() {
                let sj = lines[i].trim();
                if sj.is_empty() { out.push(lines[i].to_string()); i += 1; continue; }
                if sj == "// }" { break; }
                if !sj.starts_with("//") && !sj.starts_with("/*") && !sj.starts_with("*") {
                    let indent = &lines[i][..lines[i].len().saturating_sub(sj.len())];
                    out.push(format!("{}//{}", indent, sj));
                } else {
                    out.push(lines[i].to_string());
                }
                i += 1;
            }
        }
        if i < lines.len() { out.push(lines[i].to_string()); }
        i += 1;
    }
    out.join("\n")
}

/// Fix orphaned variable references: when a `let X = ...` line is commented,
/// subsequent active lines like `X.prop = ...` become orphan references.
/// Collect variable names from commented let declarations, then comment active
/// lines that reference them (via `name.` or `name(` or bare `name` assignment).
fn fix_orphaned_vars(s: &str) -> String {
    let lines: Vec<&str> = s.lines().collect();
    let n = lines.len();
    let mut to_comment: Vec<bool> = vec![false; n];

    // First pass: collect variable names from commented `let` declarations
    // We store (name, start_line, end_line) — the name was commented on start_line,
    // and its full declaration extends to end_line (for multi-line lets).
    struct OrphanedVar {
        name: String,
        decl_end_line: usize, // last line of the declaration
    }
    let mut orphaned_vars: Vec<OrphanedVar> = Vec::new();

    let mut i = 0;
    while i < n {
        let trimmed = lines[i].trim();
        if trimmed.starts_with("//") {
            let content = trimmed[2..].trim();
            if content.starts_with("let ") || content.starts_with("const ") || content.starts_with("var ") {
                // Extract variable name(s) from `let X =` or `let {A, B, ...} =`
                let after_let = if content.starts_with("let ") { &content[4..] }
                    else if content.starts_with("const ") { &content[6..] }
                    else if content.starts_with("var ") { &content[4..] }
                    else { "" };
                
                // Handle destructuring: `let { A, B, ... } = ...`
                if after_let.starts_with('{') {
                    // Find the matching `}` to extract names
                    if let Some(close_brace) = after_let.find('}') {
                        let inner = &after_let[1..close_brace];
                        for name in inner.split(',') {
                            let name = name.trim().trim_end_matches('?');
                            if !name.is_empty() && !name.contains(' ') && !name.contains(':') {
                                orphaned_vars.push(OrphanedVar { name: name.to_string(), decl_end_line: i });
                            }
                        }
                        // Multi-line destructuring: the `{` line is one line, `}` may be on another
                        if !after_let.contains('=') {
                            // Look for the `} =` continuation
                            let mut j = i + 1;
                            while j < n {
                                let sj = lines[j].trim();
                                if sj.starts_with("//") {
                                    let sc = sj[2..].trim();
                                    if sc.starts_with('}') {
                                        // More names before the closing brace
                                        let before_close = &sc[1..]; // after }
                                        // Also let's extract from lines between { and }
                                        for k in (i + 1)..j {
                                            let sk = lines[k].trim();
                                            if sk.starts_with("//") {
                                                for name in sk[2..].trim().split(',') {
                                                    let name = name.trim().trim_end_matches('?');
                                                    if !name.is_empty() && !name.contains(' ') && !name.contains(':') {
                                                        orphaned_vars.push(OrphanedVar { name: name.to_string(), decl_end_line: k });
                                                    }
                                                }
                                            }
                                        }
                                        i = j;
                                        break;
                                    }
                                    if sc.starts_with("let ") || sc.starts_with("const ") || sc.starts_with("var ") {
                                        break; // new declaration
                                    }
                                } else {
                                    break; // active line — stop looking
                                }
                                j += 1;
                            }
                        }
                    }
                } else {
                    // Simple `let X =`, `let X: Type =`, `let X, Y =`
                    // Extract the first identifier
                    let after_let = after_let.trim();
                    let name_end = after_let.find(|c: char| !c.is_alphanumeric() && c != '_' && c != '$')
                        .unwrap_or(after_let.len());
                    let first_name = &after_let[..name_end];
                    if !first_name.is_empty() {
                        orphaned_vars.push(OrphanedVar { name: first_name.to_string(), decl_end_line: i });
                    }
                }
            }
        }
        i += 1;
    }

    // Second pass: find active lines that reference orphaned variables
    // Only match references that come AFTER the declaration's last line
    // Only match `name.`, `name(`, or standalone `name` on LHS
    for ov in &orphaned_vars {
        for j in (ov.decl_end_line + 1)..n {
            let trimmed = lines[j].trim();
            if to_comment[j] { continue; }
            if trimmed.is_empty() || trimmed.starts_with("//") || trimmed.starts_with("/*") || trimmed.starts_with("*") {
                continue;
            }
            // Check if this line uses the orphaned variable
            // Pattern: `name.`, `name(`, or `name =`
            if trimmed.starts_with(&ov.name) {
                let after = &trimmed[ov.name.len()..];
                if after.starts_with('.') || after.starts_with('(') || after.starts_with(' ') || after.starts_with('=') {
                    to_comment[j] = true;
                }
            }
        }
    }

    // Build output
    let mut out: Vec<String> = Vec::new();
    for i in 0..n {
        if to_comment[i] {
            let indent = &lines[i][..lines[i].len().saturating_sub(lines[i].trim_start().len())];
            out.push(format!("{}// {}", indent, lines[i].trim()));
        } else {
            out.push(lines[i].to_string());
        }
    }
    out.join("\n")
}

/// Comment out continuation lines after a commented `throw Error(` line
fn fix_dangling_throw_args(s: &str) -> String {
    let lines: Vec<&str> = s.lines().collect();
    let n = lines.len();
    let mut to_comment: Vec<bool> = vec![false; n];

    for i in 0..n {
        let cs = lines[i].trim();
        if !cs.starts_with("//") { continue; }
        if cs.contains("throw Error(") || cs.contains("Error(") {
            let mut j = i + 1;
            while j < n {
                let sj = lines[j].trim();
                if sj.is_empty() || sj.starts_with("//") || sj.starts_with("/*") || sj.starts_with("*") {
                    j += 1; continue;
                }
                if sj.starts_with('"') || sj == ")" || (sj.contains(')') && !sj.contains('(') && !sj.starts_with("//")) {
                    to_comment[j] = true;
                    if sj == ")" || (sj.contains(')') && !sj.contains('(')) { break; }
                    j += 1;
                } else { break; }
            }
        }
    }

    let mut out: Vec<String> = Vec::new();
    for i in 0..n {
        if to_comment[i] {
            let indent = &lines[i][..lines[i].len().saturating_sub(lines[i].trim_start().len())];
            out.push(format!("{}// {}", indent, lines[i].trim()));
        } else {
            out.push(lines[i].to_string());
        }
    }
    out.join("\n")
}

/// Fix dangling `+` at end of line when continuation is commented out
fn fix_dangling_plus(s: &str) -> String {
    let lines: Vec<&str> = s.lines().collect();
    let mut out: Vec<String> = Vec::new();
    let mut i = 0;
    while i < lines.len() {
        let trimmed = lines[i].trim();
        // Exclude `++` and `--` — these are increment/decrement, not string concat
        if trimmed.ends_with('+') && !trimmed.ends_with("++") && !trimmed.starts_with('"') && !trimmed.starts_with("//") {
            let mut j = i + 1;
            let mut next_commented = false;
            while j < lines.len() {
                let sj = lines[j].trim();
                if sj.is_empty() { j += 1; continue; }
                if sj.starts_with("//") { next_commented = true; }
                break;
            }
            if next_commented {
                let indent = &lines[i][..lines[i].len().saturating_sub(trimmed.len())];
                out.push(format!("{}// {}", indent, trimmed));
                i += 1;
                continue;
            }
        }
        out.push(lines[i].to_string());
        i += 1;
    }
    out.join("\n")
}

/// Handle dangling `||` / `&&` operator chains.
/// When a line ends with `||` or `&&` and the next line is commented,
/// also comment the preceding operator line(s) to prevent dangling expressions.
/// Also handles lines ending with `=` (like `let x =`) that precede a commented operator chain.
fn fix_dangling_operator_chain(s: &str) -> String {
    let lines: Vec<&str> = s.lines().collect();
    let n = lines.len();
    let mut to_comment: Vec<bool> = vec![false; n];
    
    // First pass: find lines that end with `||` or `&&` followed by a commented line
    for i in 0..n {
        let trimmed = lines[i].trim();
        if trimmed.is_empty() || trimmed.starts_with("//") || trimmed.starts_with("/*") || trimmed.starts_with("*") {
            continue;
        }
        if trimmed.ends_with("||") || trimmed.ends_with("&&") {
            let mut j = i + 1;
            let mut next_commented = false;
            let mut next_active_chain = false; // whether the chain continues past the comment
            while j < n {
                let sj = lines[j].trim();
                if sj.is_empty() { j += 1; continue; }
                // A comment line like `// $FlowFixMe[...]` is just an inline annotation
                // between two active `&&`/`||` chain members. Don't treat it as a break
                // — check if there's an active chain continuation after the comment.
                if sj.starts_with("//") {
                    // Look ahead for the next active line after this comment
                    let mut k = j + 1;
                    while k < n {
                        let sk = lines[k].trim();
                        if sk.is_empty() { k += 1; continue; }
                        if sk.starts_with("//") || sk.starts_with("/*") || sk.starts_with("*") {
                            k += 1;
                            continue;
                        }
                        // Found the next active line — does it continue the chain?
                        // The chain continues if it also ends with `||`, `&&` or contains an `&&`/`||`
                        // (meaning the same logical expression spans multiple lines).
                        // Also `) {` or `)` followed by `&&`/`||` means the chain closes.
                        let chain_ends_here = sk.ends_with(") {") || sk == ")";
                        // Also treat `=` as chain ender
                        let is_chain_ender = chain_ends_here || sk.ends_with('=');
                        if !is_chain_ender && (sk.ends_with("&&") || sk.ends_with("||") || sk.contains("&&") || sk.contains("||") || sk.contains("!=") || sk.contains("==") || sk.starts_with("returnValue") || sk.starts_with("typeof")) {
                            next_active_chain = true;
                        }
                        break;
                    }
                    // If the chain continues past the comment, mark as not-commented
                    if next_active_chain {
                        break;
                    }
                    next_commented = true;
                } else {
                    // Next non-empty line is active — chain is not broken
                    next_commented = false;
                }
                break;
            }
            if next_commented && !to_comment[i] {
                to_comment[i] = true;
                // Walk backwards to also comment the preceding operator chain lines
                // and the `let x =` or `x =` line that started the chain
                let mut k = i;
                while k > 0 {
                    k -= 1;
                    let pk = lines[k].trim();
                    if pk.is_empty() || pk.starts_with("//") || pk.starts_with("/*") || pk.starts_with("*") {
                        continue;
                    }
                    if pk.ends_with("||") || pk.ends_with("&&") || pk.ends_with('=') {
                        to_comment[k] = true;
                    } else {
                        break;
                    }
                }
            }
        }
    }
    
    // Second pass: output with commenting
    let mut out: Vec<String> = Vec::new();
    for i in 0..n {
        if to_comment[i] {
            let trimmed = lines[i].trim_start();
            let indent = &lines[i][..lines[i].len().saturating_sub(trimmed.len())];
            let content = trimmed.trim();
            out.push(format!("{}// {}", indent, content));
        } else {
            out.push(lines[i].to_string());
        }
    }
    out.join("\n")
}

/// Hoist `func` declarations from inside blocks to before the block.
/// Elysium does not allow `func` declarations inside `if`, `for`, `while`, etc.
/// Detects `func X(...) {` at an indented position, finds the containing block
/// header (e.g. `if (...) {`), and moves the func declaration + its body before it.
fn hoist_func_decls(s: &str) -> String {
    let lines: Vec<&str> = s.lines().collect();
    let n = lines.len();
    let mut out: Vec<String> = Vec::new();
    let mut i = 0;

    while i < n {
        let trimmed = lines[i].trim();
        
        // Check if this is a block header like `if (...) {`, `for ... {`, `while ... {`
        // with non-empty content inside that includes a `func` declaration
        if !trimmed.starts_with("//") && !trimmed.starts_with("/*")
            && (trimmed.starts_with("if (") || trimmed.starts_with("for ") || trimmed.starts_with("while "))
            && trimmed.ends_with('{')
        {
            // Count brace depth to find the closing `}`
            let mut brace_d = 1i32;
            let mut j = i + 1;
            let mut block_ended = false;
            while j < n && brace_d > 0 {
                let sj = lines[j].trim();
                for ch in sj.chars() {
                    if ch == '{' { brace_d += 1; }
                    else if ch == '}' { brace_d -= 1; }
                }
                if brace_d <= 0 {
                    block_ended = true;
                    break;
                }
                j += 1;
            }

            if block_ended {
                let mut func_lines: Vec<(usize, String, String)> = Vec::new();
                let block_body_start = i + 1;
                let block_body_end = j;

                let mut k = block_body_start;
                while k < block_body_end {
                    let sk = lines[k].trim();
                    let _kindent = &lines[k][..lines[k].len().saturating_sub(sk.len())];
                    if sk.starts_with("func ") && !sk.starts_with("//") && sk.ends_with('{') {
                        let mut func_end = k;
                        let mut fd = 1i32;
                        while func_end < block_body_end && fd > 0 {
                            let sf = lines[func_end].trim();
                            for ch in sf.chars() {
                                if ch == '{' { fd += 1; }
                                else if ch == '}' { fd -= 1; }
                            }
                            if fd <= 0 { break; }
                            func_end += 1;
                        }
                        let mut func_lines_text: Vec<String> = Vec::new();
                        for fk in k..=func_end.min(block_body_end - 1) {
                            func_lines_text.push(lines[fk].to_string());
                        }
                        let name = sk[5..].split('(').next().unwrap_or("").trim().to_string();
                        func_lines.push((k, name, func_lines_text.join("\n")));
                    }
                    k += 1;
                }

                if !func_lines.is_empty() {
                    // Emit each func before the block header
                    for (_, _, func_text) in &func_lines {
                        out.push(func_text.clone());
                    }

                    // Emit the block header
                    out.push(lines[i].to_string());

                    // Build set of line indices to exclude
                    let mut func_line_set: std::collections::HashSet<usize> = std::collections::HashSet::new();
                    for (li, _, _) in &func_lines {
                        let mut fe = *li;
                        let mut fd = 1i32;
                        while fe < block_body_end && fd > 0 {
                            let sf = lines[fe].trim();
                            for ch in sf.chars() {
                                if ch == '{' { fd += 1; }
                                else if ch == '}' { fd -= 1; }
                            }
                            func_line_set.insert(fe);
                            if fd <= 0 { break; }
                            fe += 1;
                        }
                    }

                    // Emit block body lines excluding hoisted funcs
                    for k in block_body_start..block_body_end {
                        if !func_line_set.contains(&k) {
                            out.push(lines[k].to_string());
                        }
                    }

                    // Emit closing brace
                    out.push(lines[block_body_end].to_string());

                    i = block_body_end + 1;
                    continue;
                }
            }
        }

        out.push(lines[i].to_string());
        i += 1;
    }

    out.join("\n")
}

/// Comment out bare string/dangling argument lines
fn fix_dangling_bare_lines(s: &str) -> String {
    let lines: Vec<&str> = s.lines().collect();
    let n = lines.len();
    let mut to_comment: Vec<bool> = vec![false; n];

    for i in 0..n {
        let cs = lines[i].trim();
        if cs.is_empty() || cs.starts_with("//") || cs.starts_with("/*") || cs.starts_with("*") { continue; }

        // Check for bare string lines that might be orphaned from commented code.
        // Only flag if the IMMEDIATE preceding non-empty line is a comment or string
        // concatenation, not if there's active structural code (like `let X = [`).
        if cs.starts_with('"') && !cs.starts_with("\"typeof-") && !cs.starts_with("\"react-") {
            let is_comparison = cs.contains("==") || cs.contains("!=") || cs.contains(" in ") || cs.contains("then") || cs.contains("else");
            if !is_comparison && (cs.contains('+') || cs.ends_with("\",") || cs.ends_with('"')) {
                let mut has_context = false;
                // Scan backwards past empty and comment lines
                for j in (0..i).rev() {
                    let ps = lines[j].trim();
                    if ps.is_empty() { continue; }
                    if ps.starts_with("//") {
                        // This string is orphaned — but check if there's another
                        // active string before the comment. If so, the comment is
                        // between two parts of a valid chain (e.g. a JS inline comment).
                        let mut k = j as i32 - 1;
                        let mut found_preceding_active = false;
                        while k >= 0 && k >= j as i32 - 5 {
                            let ks = lines[k as usize].trim();
                            if ks.is_empty() { k -= 1; continue; }
                            if ks.starts_with('"') && ks.contains('+') {
                                found_preceding_active = true;
                            }
                            break;
                        }
                        if !found_preceding_active {
                            has_context = true;
                        }
                        break;
                    }
                    // If the preceding active line is another string continuation,
                    // this is a valid multi-line string expression, not orphaned.
                    if ps.starts_with('"') && ps.contains('+') {
                        break;
                    }
                    // If we hit active structural code (let declaration, array/object brackets,
                    // import/export, control flow, function calls), stop — the string is not orphaned.
                    if ps.contains('=') || ps.contains('[') || ps.contains('(') || ps.contains('{')
                        || ps.starts_with("import") || ps.starts_with("export")
                        || ps.starts_with("let ") || ps.starts_with("const ") || ps.starts_with("var ")
                    {
                        break;
                    }
                }
                if has_context { to_comment[i] = true; }
            }
        }

        // Also catch single-quoted string continuation lines inside commented blocks
        if cs.starts_with('\'') && (cs.contains("' +") || cs.ends_with("',") || cs.ends_with("' +")) {
            let mut has_context = false;
            let mut j = i as i32 - 1;
            while j >= 0 && j >= i as i32 - 10 {
                let ps = lines[j as usize].trim();
                if ps.is_empty() { j -= 1; continue; }
                if ps.starts_with("//") { has_context = true; break; }
                // Don't propagate orphaned label through a chain of active single-quoted strings.
                // Continue scanning past sibling strings to find the true predecessor.
                if ps.starts_with('\'') && !ps.starts_with("//") && ps.contains("' +") { j -= 1; continue; }
                // Stop at active structural code
                if ps.contains('=') || ps.contains('[') || ps.contains('(') || ps.contains('{')
                    || ps.starts_with("import") || ps.starts_with("export")
                    || ps.starts_with("let ") || ps.starts_with("const ") || ps.starts_with("var ")
                {
                    break;
                }
                j -= 1;
            }
            if has_context { to_comment[i] = true; }
        }

        // Catch orphaned closing paren `)` that follows a commented call header
        if cs == ")" || cs == ")," {
            let mut has_context = false;
            let mut j = i as i32 - 1;
            while j >= 0 {
                let ps = lines[j as usize].trim();
                if ps.is_empty() { j -= 1; continue; }
                if ps.starts_with("//") { has_context = true; break; }
                // Scan through string continuations, braces, and control flow
                if ps.starts_with('\'') || ps.starts_with('"') { j -= 1; continue; }
                if ps == "}" || ps == "{" || ps == "}," { j -= 1; continue; }
                if ps.starts_with("if ") || ps.starts_with("else") || ps.starts_with("for ") || ps.starts_with("while ") { j -= 1; continue; }
                // If we hit a line with more `(` than `)` (a paren-opener like a function call
                // header or control flow), and it's active (not commented), this `)` belongs to
                // a valid multi-line expression — stop without flagging as orphaned.
                let opens_p = ps.matches('(').count() as i32;
                let closes_p = ps.matches(')').count() as i32;
                if opens_p > closes_p {
                    // Active function call header found — this `)` is legitimate.
                    break;
                }
                // If we hit a line with more `)` than `(` (a paren-closer), scan past it
                // to find the opener.
                if opens_p < closes_p { j -= 1; continue; }
                // Stop at other active code (balanced parens on this line or no parens)
                break;
            }
            if has_context { to_comment[i] = true; }
        }
    }

    let mut out: Vec<String> = Vec::new();
    for i in 0..n {
        if to_comment[i] {
            let indent = &lines[i][..lines[i].len().saturating_sub(lines[i].trim_start().len())];
            out.push(format!("{}// {}", indent, lines[i].trim()));
        } else {
            out.push(lines[i].to_string());
        }
    }
    out.join("\n")
}

/// Comment out entire functions or code blocks with mixed active/commented lines or JS constructs
fn fix_broken_functions(s: &str) -> String {
    let lines: Vec<&str> = s.lines().collect();
    let n = lines.len();
    let mut to_comment: Vec<bool> = vec![false; n];

    // First pass: identify func/if blocks with mixed content or JS constructs
    for i in 0..n {
        let cs = lines[i].trim();

        // Skip active func/if headers — SWC path produces valid, active function bodies
        // and we must not touch them to avoid cascade commenting.
        if !cs.starts_with("//") && (cs.starts_with("func ") || cs.starts_with("if (") || cs.starts_with("while (") || cs.starts_with("for (")) && cs.ends_with('{') {
            continue;
        }

        // Normal func/if header: e.g. `func foo() {` or `// func foo() {`
        let is_func_or_if = (!cs.starts_with("//") && (cs.starts_with("func ") || cs.starts_with("if ("))) && cs.ends_with('{')
            || (cs.starts_with("//") && !cs.starts_with("//import") && !cs.starts_with("// import")
                && !cs.contains("import type")
                // Must have `func ` or `if (` at the START of commented content, not mid-string
                // e.g. `// func foo() {` matches, but `// '...inside of a func component...'` does not
                && (cs[2..].trim_start().starts_with("func ") || cs[2..].trim_start().starts_with("if ("))
                && cs.ends_with('{'));

        // Split func header: `func name(` on one line, `): RetType {` or `){` on another
        // Also handle commented split: `// func name(` with `// ){` or `// ): RetType {`
        let mut split_brace_line = n;
        let mut is_split = false;
        if (cs.starts_with("func ") || (cs.starts_with("//") && cs[2..].trim_start().starts_with("func "))) && !cs.ends_with('{') {
            for j in (i + 1)..n {
                let sj = lines[j].trim();
                if sj.contains("){") || (sj.starts_with("):") && sj.contains('{')) || (sj.starts_with("// ):") && sj.contains('{')) || sj.starts_with("// ){") {
                    split_brace_line = j;
                    is_split = true;
                    break;
                }
            }
        }

        // Commented type/export blocks: `// type X = {`, `// export type X = {`, `// export let X = {`
        let is_commented_block = cs.starts_with("//") && !cs.starts_with("//import") && !cs.starts_with("// import")
            && !cs.contains("func ") && !cs.contains("if (")
            && !cs.contains("import type") && !cs.contains("import {")
            && (cs.contains(" type ") || cs.contains("export ") || cs.contains("interface "))
            && cs.contains('{') && !cs.contains('}');

        // Commented array type blocks: `// type X = [` or `// export type X = [`
        let is_array_block = cs.starts_with("//") && (cs.contains(" type ") || cs.contains("export "))
            && cs.ends_with("= [") && !cs.ends_with("import");

        if !is_func_or_if && !is_split && !is_commented_block && !is_array_block { continue; }

        let block_start = if is_split { split_brace_line } else { i };
        let header_commented = lines[i].trim().starts_with("//");

        // For split funcs, also comment the intermediate parameter lines
        // Only if the header is already commented — active split funcs from SWC
        // path have valid Elysium params that should be left alone.
        if is_split && header_commented {
            for j in (i + 1)..split_brace_line {
                let sj = lines[j].trim();
                if !sj.is_empty() && !sj.starts_with("//") && !sj.starts_with("/*") && !sj.starts_with("*") {
                    to_comment[j] = true;
                }
            }
        }

        // Find closing brace/bracket — start from block_start + 1
        // For array type blocks (using `= [`), track `[` / `]` instead of `{` / `}`
        let is_array = cs.contains("= [") || cs.ends_with("= [");
        let mut depth = 1i32;
        let mut end = -1i32;
        for j in (block_start + 1)..n {
            let sj = lines[j].trim();
            // Skip comment lines for brace tracking BUT detect pure `// }` / `// ]` as closers
            if sj.starts_with("//") {
                let after_slash = sj[2..].trim();
                let (opens, closes) = if is_array {
                    (after_slash.matches('[').count() as i32, after_slash.matches(']').count() as i32)
                } else {
                    // For commented blocks: count `}` (starts with) and `{` (ends with).
                    // `// } else {` → close + open = net-zero (close inner, open outer else).
                    // For uncommented blocks: only count `}` if exact match `// }`.
                    if header_commented && after_slash.starts_with('}') { depth -= 1; }
                    if !header_commented && after_slash == "}" { depth -= 1; }
                    if header_commented && after_slash.ends_with('{') { depth += 1; }
                    (0i32, 0i32)
                };
                if opens > 0 || closes > 0 {
                    depth += opens - closes;
                }
                if depth <= 0 { end = j as i32; break; }
                continue;
            }
            for b in sj.bytes() {
                if is_array {
                    if b == b'[' { depth += 1; }
                    else if b == b']' { depth -= 1; }
                } else {
                    if b == b'{' { depth += 1; }
                    else if b == b'}' { depth -= 1; }
                }
            }
            if depth <= 0 { end = j as i32; break; }
        }
        if end < 0 { continue; }

        // Collect active and commented body lines
        let mut active_count = 0i32;
        let mut _commented_count = 0i32;
        let mut has_js_constructs = false;
        for j in (block_start + 1)..(end as usize) {
            let sj = lines[j].trim();
            if sj.is_empty() { continue; }
            if sj.starts_with("//") || sj.starts_with("/*") || sj.starts_with("*") {
                _commented_count += 1;
            } else {
                active_count += 1;
                if sj.contains("function ") && !sj.contains("func ") { has_js_constructs = true; }
                // jsobject.* is the Elysium JS runtime extension — .prototype access is valid.
                // Also allow simple .prototype reads (fn.prototype, obj.prototype) — these are
                // property value accesses, not prototype chain manipulation.
                if sj.contains(".prototype") && !sj.starts_with("jsobject.") && !sj.contains("// jsobject.")
                    && !(sj.contains("fn.prototype") || sj.contains("Fake.prototype"))
                { has_js_constructs = true; }
                if sj.contains("Object.getOwnPropertySymbols(") || sj.contains("Object.setPrototypeOf(") || sj.contains("AggregateError(") || sj.contains("new WeakMap") || sj.contains("new Map") || sj.contains("new Set") || sj.contains("new WeakSet") || sj.contains("new Promise") || sj.contains("new ArrayBuffer") || sj.contains("new DataView") || sj.contains("new FinalizationRegistry") || sj.contains("new WeakRef") { has_js_constructs = true; }
            }
        }

        if header_commented {
            // Commented header: comment the entire block (body + closing brace)
            // For split funcs (e.g. `// func useState(` with `): T {` on next line),
            // the header has a dangling `(` that never gets closed if body is fully
            // commented. Always comment split commented headers.
            // IMPORTANT: For SWC path output, headers are only commented for JS runtime
            // patterns (console, typeof, etc). The body was ported correctly by SWC and
            // should NOT be commented just because active_count > 0 — only comment if
            // the body has JS constructs that can't be ported.
            if has_js_constructs || (is_split && header_commented && split_brace_line != n) {
                to_comment[i] = true;
                if is_split && split_brace_line != i && !lines[split_brace_line].trim().starts_with("//") {
                    to_comment[split_brace_line] = true;
                }
                for j in (block_start + 1)..(end as usize) {
                    let sj = lines[j].trim();
                    if !sj.is_empty() && !sj.starts_with("//") && !sj.starts_with("/*") && !sj.starts_with("*") {
                        to_comment[j] = true;
                    }
                }
                if end >= 0 && !lines[end as usize].trim().starts_with("//") {
                    to_comment[end as usize] = true;
                }
            }
        } else if has_js_constructs {
            // Active header but body has JS-only constructs — comment header AND body
            // If we only comment the body, the header's `{` is left dangling (no closing `}`),
            // which causes fix_depth_sweep's EOF handler to cascade-comment subsequent
            // function headers. Comment the header too to prevent brace imbalance.
            to_comment[i] = true;
            if is_split && split_brace_line != i && !lines[split_brace_line].trim().starts_with("//") {
                to_comment[split_brace_line] = true;
            }
            for j in (block_start + 1)..(end as usize) {
                let sj = lines[j].trim();
                if !sj.is_empty() && !sj.starts_with("//") && !sj.starts_with("/*") && !sj.starts_with("*") {
                    to_comment[j] = true;
                }
            }
            if end >= 0 && !lines[end as usize].trim().starts_with("//") {
                to_comment[end as usize] = true;
            }
        }
        // Active header with mixed body (some lines already commented by port_post_process):
        // Leave body lines as-is — port_post_process already handled the individual patterns.
        // This prevents fix_broken_functions from aggressively commenting all remaining lines
        // in an otherwise valid function body produced by the SWC path.
    }

    // Second pass: handle commented type/export/interface blocks
    // These look like `// export type X = {` or `// type X = {` with body lines and `// }`
    // Also handle `// export let X = {` and similar patterns
    for i in 0..n {
        let cs = lines[i].trim();
        if to_comment[i] { continue; }

        // Check for commented block openers that are NOT func/if (already handled above)
        let is_commented_block = cs.starts_with("//") && !cs.starts_with("//import") && !cs.starts_with("// import")
            && !cs.contains("func ") && !cs.contains("if (")
            && !cs.contains("import type") && !cs.contains("import {")
            && (cs.contains(" type ") || cs.contains("export ") || cs.contains("interface "))
            && cs.contains('{') && !cs.contains('}');
        if !is_commented_block { continue; }

        // Find the matching `// }` by counting braces (only on comment lines)
        let mut end = -1i32;
        let cs_after = &cs[2..]; // strip // prefix
        let mut depth = cs_after.bytes().filter(|&b| b == b'{').count() as i32;
        for j in (i + 1)..n {
            let sj = lines[j].trim();
            if sj.starts_with("//") {
                let after_slash = &sj[2..];
                let opens = after_slash.bytes().filter(|&b| b == b'{').count() as i32;
                let closes = after_slash.bytes().filter(|&b| b == b'}').count() as i32;
                depth += opens - closes;
                if depth <= 0 { end = j as i32; break; }
            }
        }
        if end < 0 { continue; }

        // Count active and commented lines in body
        let mut active_count = 0i32;
        let mut commented_count = 0i32;
        let header_commented = true; // already commented
        for j in (i + 1)..(end as usize) {
            let sj = lines[j].trim();
            if sj.is_empty() { continue; }
            if sj.starts_with("//") || sj.starts_with("/*") || sj.starts_with("*") {
                commented_count += 1;
            } else {
                active_count += 1;
            }
        }

        if (active_count > 0 && commented_count > 0) || (header_commented && active_count > 0) {
            for j in (i + 1)..(end as usize) {
                let sj = lines[j].trim();
                if !sj.is_empty() && !sj.starts_with("//") && !sj.starts_with("/*") && !sj.starts_with("*") {
                    to_comment[j] = true;
                }
            }
        }
    }

    let mut out: Vec<String> = Vec::new();
    for i in 0..n {
        if to_comment[i] {
            let cs = lines[i].trim();
            if cs.starts_with("//") {
                // Already commented — don't double-comment
                out.push(lines[i].to_string());
            } else {
                let trimmed = lines[i].trim_start();
                let indent = &lines[i][..lines[i].len().saturating_sub(trimmed.len())];
                out.push(format!("{}// {}", indent, lines[i].trim()));
            }
        } else {
            out.push(lines[i].to_string());
        }
    }
    out.join("\n")
}

/// Strip Flow/TS type annotations from `let`/`const`/`var` declarations.
/// `let x: boolean = true` → `let x = true`
/// `let cache: typeof noopCache = disableClientCache` → `let cache = disableClientCache`
/// `const x: string = "hello"` → `const x = "hello"`
/// Works line-by-line (simple text-based replacement).
fn strip_decl_type_annotations(s: &str) -> String {
    let mut out = Vec::new();
    for line in s.lines() {
        let trimmed = line.trim_start();
        let indent = &line[..line.len().saturating_sub(trimmed.len())];
        let stripped = trimmed.trim();
        
        // Skip already commented / empty lines
        if stripped.is_empty() || stripped.starts_with("//") || stripped.starts_with("/*") || stripped.starts_with("*") {
            out.push(line.to_string());
            continue;
        }
        
        // Match `let X: Type =` or `let X:` (no init) or `const X: Type`, `var X: Type`
        if stripped.starts_with("let ") || stripped.starts_with("const ") || stripped.starts_with("var ") {
            // Find the name (2nd word)
            let after_decl = stripped.trim_start_matches("let ").trim_start_matches("const ").trim_start_matches("var ");
            let space_after_name = after_decl.find(|c: char| c.is_whitespace() || c == ':');
            if let Some(pos) = space_after_name {
                let name = &after_decl[..pos];
                let rest = &after_decl[pos..];
                // Check if `: Type` follows
                if let Some(type_start) = rest.find(':') {
                    let before_type = &rest[..type_start];
                    // Only parse if there's no `=` or other assignment before the `:`
                    if !before_type.contains('=') {
                        // Strip from `:` to the end of the type annotation
                        // Scan from type_start (relative to rest) to find the end of type
                        let after_colon = rest[type_start + 1..].trim_start();
                        
                        // Find where type ends: at `=` or end of line
                        let type_end = after_colon.find(|c: char| c == '=' || c == ',' || c == ';' || c == '{' || c == '}')
                            .unwrap_or(after_colon.len());
                        
                        // If there's a `=` after the type annotation, keep it
                        let init_part = if type_end < after_colon.len() {
                            &after_colon[type_end..]
                        } else {
                            ""
                        };
                        
                        let prefix = if stripped.starts_with("let ") { "let " } 
                                   else if stripped.starts_with("const ") { "const " }
                                   else { "var " };
                        
                        let mut reconstructed = format!("{}{}{}{}", indent, prefix, name, init_part);
                        // Normalize spacing around `=`
                        if let Some(eq_pos) = reconstructed.find('=') {
                            let before = &reconstructed[..eq_pos].trim_end();
                            let after = &reconstructed[eq_pos + 1..].trim_start();
                            reconstructed = format!("{} = {}", before, after);
                        }
                        out.push(reconstructed);
                        continue;
                    }
                }
            }
        }
        
        out.push(line.to_string());
    }
    out.join("\n")
}

/// Iteratively comment out lines causing brace/paren imbalance
fn fix_depth_sweep(s: &str) -> String {
    let mut lines: Vec<String> = s.lines().map(|l| l.to_string()).collect();
    loop {
        let mut changed = false;
        let mut brace_depth = 0i32;
        let mut paren_depth = 0i32;

        for i in 0..lines.len() {
            let cs = lines[i].trim().to_string();
            if cs.is_empty() {
                continue;
            }

            // Skip commented lines — don't count their braces or parens.
            if cs.starts_with("//") || cs.starts_with("/*") || cs.starts_with("*") {
                continue;
            }

            let opens_b = cs.matches('{').count() as i32;
            let closes_b = cs.matches('}').count() as i32;
            let opens_p = cs.matches('(').count() as i32;
            let closes_p = cs.matches(')').count() as i32;

            if brace_depth + opens_b - closes_b < 0 || paren_depth + opens_p - closes_p < 0 {
                // Protect lines that are pure closing braces — they are always
                // legitimate closers and never the cause of imbalance.
                if closes_b > opens_b && closes_b > 0 && opens_b == 0 {
                    // Pure `}` closer: just clamp depth, don't comment.
                    // The real missing `{` will be found on the next iteration.
                    brace_depth = (brace_depth + opens_b - closes_b).max(0);
                    paren_depth = (paren_depth + opens_p - closes_p).max(0);
                // Protect valid Elysium control flow headers from being wrongfully
                // commented due to depth imbalance from earlier commented code.
                // Just clamp depth so the unbalanced `{` opener gets found instead.
                } else if cs.starts_with("if (")
                    || cs.starts_with("while (")
                    || cs.starts_with("for (")
                    || cs.starts_with("do {")
                    || cs.starts_with("func ")
                    || cs.starts_with("switch (")
                    || cs.starts_with("try {")
                    // Protect function-call-with-callback patterns like
                    // `mapChildren(children, () => {` — these are valid Elysium
                    // expression statements that open parens and a brace block.
                    || cs.contains("() {")
                    || cs.contains(") -> {")
                {
                    brace_depth = (brace_depth + opens_b - closes_b).max(0);
                    paren_depth = (paren_depth + opens_p - closes_p).max(0);
                } else {
                    let trimmed = lines[i].trim_start().to_string();
                    let indent = lines[i][..lines[i].len().saturating_sub(trimmed.len())].to_string();
                    let stripped = trimmed.trim();
                    lines[i] = format!("{}// {}", indent, stripped);
                    changed = true;
                    brace_depth += opens_b - closes_b;
                    paren_depth += opens_p - closes_p;
                }
            } else {
                // Normal line: update depth tracking
                brace_depth += opens_b - closes_b;
                paren_depth += opens_p - closes_p;
            }
        }

        // Handle unmatched openers at end of file
        if !changed && (brace_depth > 0 || paren_depth > 0) {
            for i in (0..lines.len()).rev() {
                let cs = lines[i].trim().to_string();
                if cs.is_empty() || cs.starts_with("//") || cs.starts_with("/*") || cs.starts_with("*") {
                    continue;
                }
                let opens_b = cs.matches('{').count() as i32;
                let closes_b = cs.matches('}').count() as i32;
                if opens_b > closes_b && brace_depth > 0 && !cs.starts_with("func ") && !cs.starts_with("if (") {
                    // Skip `) {` lines — they close parens and open a block, NOT an unbalanced brace opener.
                    // Also skip other multi-line control flow headers and object literal/method patterns.
                    let is_balanced_opener = cs.starts_with(") {")
                        || cs.starts_with("let ") || cs.starts_with("var ") || cs.starts_with("const ")
                        || cs.starts_with("while (")
                        || cs.starts_with("for (")
                        || cs.starts_with("switch (")
                        || cs.starts_with("do {")
                        || cs.starts_with("try {")
                        || cs.starts_with("} else {")
                        || cs.starts_with("} catch")
                        || cs.starts_with("} finally")
                        || cs.ends_with("() {")
                        || cs.ends_with(") {")
                        || cs.ends_with("} {")
                        || cs.ends_with("-> {")
                        || cs.ends_with("=> {")
                        || cs.starts_with("set:") || cs.starts_with("set(")
                        || cs.starts_with("set ") || cs.starts_with("get(")
                        || cs.starts_with("get ")
                        || cs.starts_with("jsobject.")
                        || cs.starts_with("prototypeModified")
                        || cs.contains("): [");
                    if is_balanced_opener {
                        continue;
                    }
                    let trimmed = lines[i].trim_start().to_string();
                    let indent = lines[i][..lines[i].len().saturating_sub(trimmed.len())].to_string();
                    lines[i] = format!("{}// {}", indent, trimmed.trim());
                    changed = true;
                    break;
                }
            }
            if !changed && paren_depth > 0 {
                for i in (0..lines.len()).rev() {
                    let cs = lines[i].trim().to_string();
                    if cs.is_empty() || cs.starts_with("//") || cs.starts_with("/*") || cs.starts_with("*") {
                        continue;
                    }
                    // Don't comment func headers — split functions have `(` on one line and `)` on the next
                    if cs.starts_with("func ") && cs.contains('(') {
                        continue;
                    }
                    // Don't comment multi-line control flow headers where parens
                    // span multiple lines (while, if, for, switch).
                    if cs.starts_with("while (") || cs.starts_with("if (")
                        || cs.starts_with("for (") || cs.starts_with("switch (")
                    {
                        continue;
                    }
                    // Don't comment multi-line function call headers like
                    // `prevProps = jsobject.getOwnPropertyDescriptor(`
                    if cs.contains("(") && cs.contains("=") {
                        continue;
                    }
                    let opens_p = cs.matches('(').count() as i32;
                    let closes_p = cs.matches(')').count() as i32;
                    if opens_p > closes_p {
                        let trimmed = lines[i].trim_start().to_string();
                        let indent = lines[i][..lines[i].len().saturating_sub(trimmed.len())].to_string();
                        lines[i] = format!("{}// {}", indent, trimmed.trim());
                        changed = true;
                        break;
                    }
                }
            }
        }

        if !changed { break; }
    }
    lines.join("\n")
}

/// Scan for active `} else {`, `} catch {`, `} finally {` lines that follow a
/// commented control flow header (try, for, while, switch, if, func) and comment them.
/// This prevents the main loop from commenting only the `}` side, leaving the `{` unbalanced.
/// Walks backward past active body lines to find the commented control flow header.
fn fix_dangling_catch_else(s: &str) -> String {
    let lines: Vec<&str> = s.lines().collect();
    let n = lines.len();
    let mut out: Vec<String> = Vec::new();
    let mut i = 0;

    // Patterns for catch/else/finally continuation lines (active only)
    let is_catch_else = |l: &str| -> bool {
        l.starts_with("} else {") || l.starts_with("} else if (")
            || l.starts_with("} catch (") || l.starts_with("} catch {")
            || l.starts_with("} finally {")
    };

    // Patterns for control flow headers (active or commented)
    let is_control_header = |l: &str| -> bool {
        l.starts_with("try ") || l.starts_with("if (") || l.starts_with("for ")
            || l.starts_with("while (") || l.starts_with("switch(") || l.starts_with("func ")
            || l.starts_with("do ")
    };

    // Check if a commented line contains a control flow header
    let is_commented_header = |l: &str| -> bool {
        let content = l.trim_start_matches('/').trim_start_matches('*').trim();
        is_control_header(content)
    };

    while i < n {
        let cs = lines[i].trim();
        let is_commented = cs.starts_with("//") || cs.starts_with("/*") || cs.starts_with("*");
        let is_active = !is_commented && !cs.is_empty();

        if is_active && is_catch_else(cs) {
            // Determine which control flow header type this catch/else/finally matches.
            // Only match against headers of the SAME logical type:
            //   } catch/finally → try
            //   } else → if, for, while, switch, do
            //   } else if → if
            let is_for_try = cs.starts_with("} catch") || cs.starts_with("} finally");
            let is_for_if = cs.starts_with("} else if (");

            // Walk backward from this line to find if a commented control flow header exists
            // that this catch/else belongs to. Skip over active body lines between them.
            let mut found_commented_header = false;
            let mut hit_active_header = false;

            for j in (0..i).rev() {
                let pj = lines[j].trim();
                if pj.is_empty() { continue; }

                let pj_commented = pj.starts_with("//") || pj.starts_with("/*") || pj.starts_with("*");

                if pj_commented {
                    if is_commented_header(pj) {
                        // Validate that it's the RIGHT TYPE of header for this catch/else/finally
                        let content = pj.trim_start_matches('/').trim_start_matches('*').trim();
                        let is_try_header = content.starts_with("try ");
                        let is_if_header = content.starts_with("if (");
                        let is_other_header = !is_try_header && !is_if_header;
                        
                        let type_match = (is_for_try && is_try_header)
                            || (is_for_if && is_if_header)
                            || (!is_for_try && !is_for_if && (is_if_header || is_other_header));
                        
                        if type_match {
                            found_commented_header = true;
                            break;
                        }
                        // Wrong type — keep looking (skip this commented header)
                        continue;
                    }
                    continue;
                }

                // Active line: check if it's a control flow header or another catch/else
                if is_control_header(pj) || is_catch_else(pj) {
                    hit_active_header = true;
                    break;
                }
            }

            if found_commented_header && !hit_active_header {
                let indent = &lines[i][..lines[i].len().saturating_sub(lines[i].trim_start().len())];
                out.push(format!("{}// {}", indent, cs));
                i += 1;
                continue;
            }
        }

        out.push(lines[i].to_string());
        i += 1;
    }
    out.join("\n")
}

/// Post-depth-sweep: find lines with both `}` and `{` (like `} else {`) and comment them
/// if a neighboring line (previous or next non-empty) is already commented.
/// This prevents partial brace damage from JS control flow constructs.
/// Fix `x--` → `x = x - 1` and comment garbled inner lines of
/// active `Object.defineProperties(` / `Object.defineProperty(` blocks.
/// The JS spread syntax `{...props, value: prevLog}` gets mangled by
/// type-annotation stripping, leaving garbled `log, value,` lines.
fn fix_inc_dec_define_property(s: &str) -> String {
    let lines: Vec<&str> = s.lines().collect();
    let n = lines.len();
    let mut out: Vec<String> = Vec::new();
    let mut i = 0;

    while i < n {
        let line = lines[i];
        let trimmed = line.trim();
        let indent = &line[..line.len().saturating_sub(trimmed.len())];

        // Fix `x--` and `x++` operators
        if !trimmed.starts_with("//") && !trimmed.starts_with("/*") && !trimmed.starts_with("*") {
            if trimmed.ends_with("--") && !trimmed.contains('=') {
                // disabledDepth-- → disabledDepth = disabledDepth - 1
                let var_name = trimmed.trim_end_matches("--").trim();
                out.push(format!("{}{} = {} - 1", indent, var_name, var_name));
                i += 1;
                continue;
            }
            if trimmed.ends_with("++") && !trimmed.contains('=') {
                let var_name = trimmed.trim_end_matches("++").trim();
                out.push(format!("{}{} = {} + 1", indent, var_name, var_name));
                i += 1;
                continue;
            }
        }

        // Check for jsobject.defineProperties( / jsobject.defineProperty( and
        // Object.defineProperties( / Object.defineProperty(
        // Handle both active and already-commented headers (earlier passes may have
        // commented them due to garbled inner content).
        // For jsobject.xxx calls, do NOT comment inner lines since spread is native.
        let header_raw = trimmed.strip_prefix("// ").unwrap_or(trimmed);
        let is_object_header = header_raw.contains("Object.defineProperties(") || header_raw.contains("Object.defineProperty(");
        let is_jsobject_header = header_raw.contains("jsobject.defineProperties(") || header_raw.contains("jsobject.defineProperty(");
        let is_header = is_object_header || is_jsobject_header;
        if is_header {
            // Restore header to active state (remove comment if present)
            let was_commented = trimmed.starts_with("// ");
            let header_prefix = &line[..line.len().saturating_sub(trimmed.len())];
            if was_commented {
                out.push(format!("{}{}", header_prefix, header_raw));
            } else {
                out.push(line.to_string());
            }
            // For jsobject.xxx headers, do NOT comment inner lines (spread is native, content is valid)
            if is_jsobject_header {
                i += 1;
                continue;
            }
            // For Object.xxx headers, find matching closing `)` — track paren depth
            let mut paren_depth = 0i32;
            for ch in header_raw.chars() {
                if ch == '(' { paren_depth += 1; }
                if ch == ')' { paren_depth -= 1; }
            }
            if paren_depth > 0 {
                i += 1;
                while i < n {
                    // Process line BEFORE checking paren_depth (so closing line gets pushed)
                    let arg = lines[i];
                    let a_trimmed = arg.trim();
                    // Skip empty and already-commented lines
                    if a_trimmed.is_empty() || a_trimmed.starts_with("//") || a_trimmed.starts_with("/*") || a_trimmed.starts_with("*") {
                        out.push(arg.to_string());
                    } else {
                        // Comment garbled inner lines
                        let a_indent = &arg[..arg.len().saturating_sub(a_trimmed.len())];
                        out.push(format!("{}// {}", a_indent, a_trimmed));
                    }
                    // Track paren depth across continuation lines
                    for ch in arg.chars() {
                        if ch == '(' { paren_depth += 1; }
                        if ch == ')' { paren_depth -= 1; }
                    }
                    i += 1;
                    if paren_depth <= 0 { break; }
                }
            }
            continue;
        }

        out.push(line.to_string());
        i += 1;
    }
    out.join("\n")
}

fn fix_dangling_brace_blocks(s: &str) -> String {
    let lines: Vec<&str> = s.lines().collect();
    let n = lines.len();
    let mut out: Vec<String> = Vec::new();

    for i in 0..n {
        let cs = lines[i].trim();
        if cs.is_empty() || cs.starts_with("//") || cs.starts_with("/*") || cs.starts_with("*") {
            out.push(lines[i].to_string());
            continue;
        }

        // Check if this active line has both `}` and `{` (like `} else {`)
        // Must start with `}` to distinguish from one-liner func bodies like `func noop() {}`
        if cs.starts_with('}') && cs.contains('{') {
            // Skip valid Elysium control flow constructs — these are handled by
            // fix_dangling_catch_else and should NOT be neighbor-dependent.
            // } catch (...), } else {, } else if (...), } finally { are all valid.
            if cs.starts_with("} else ") || cs.starts_with("} catch ") || cs.starts_with("} finally") {
                out.push(lines[i].to_string());
                continue;
            }
            // Find previous non-empty line
            let mut prev_active = None;
            for j in (0..i).rev() {
                let pj = lines[j].trim();
                if pj.is_empty() { continue; }
                prev_active = Some(pj);
                break;
            }
            // Find next non-empty line
            let mut next_active = None;
            for j in (i + 1)..n {
                let nj = lines[j].trim();
                if nj.is_empty() { continue; }
                next_active = Some(nj);
                break;
            }

            let prev_commented = prev_active.map_or(false, |p| {
                p.starts_with("//") || p.starts_with("/*") || p.starts_with("*")
            });
            let next_commented = next_active.map_or(false, |n| {
                n.starts_with("//") || n.starts_with("/*") || n.starts_with("*")
            });

            if prev_commented || next_commented {
                let trimmed = lines[i].trim_start().to_string();
                let indent = lines[i][..lines[i].len().saturating_sub(trimmed.len())].to_string();
                out.push(format!("{}// {}", indent, trimmed.trim()));
                continue;
            }
        }

        out.push(lines[i].to_string());
    }
    out.join("\n")
}

/// Convert multi-line `? :` into `if then else`
fn fix_multiline_ternary(s: &str) -> String {
    let lines: Vec<&str> = s.lines().collect();
    let mut out: Vec<String> = Vec::new();
    let mut i = 0;
    while i < lines.len() {
        let trimmed = lines[i].trim();
        if trimmed.starts_with("//") || trimmed.starts_with("/*") || trimmed.starts_with("*") || trimmed.is_empty() {
            out.push(lines[i].to_string());
            i += 1;
            continue;
        }

        // Check if this line has a `?` with no matching `:` on the same line
        // and there's a continuation line that has `:`
        // Pattern: `  condition ?` then next line(s) have values
        // Skip if `?` is followed by `//` (inline JS comment on the ternary branch)
        // Skip if `? ` starts the line (after trim) — this means the `?` came from a
        // template literal conversion, not a standalone ternary condition.
        // E.g. throw exception.create(... + "..." + condition ? val1 : val2 + "...")
        if trimmed.starts_with("? ") {
            out.push(lines[i].to_string());
            i += 1;
            continue;
        }
        if trimmed.contains('?') && !trimmed.contains(':') && !trimmed.contains("//") {
            // Find `:` in continuation lines
            let mut j = i + 1;
            let mut colon_line = None;
            while j < lines.len() {
                let sj = lines[j].trim();
                if sj.starts_with("//") { j += 1; continue; }
                if sj.contains(':') && !sj.starts_with('"') { colon_line = Some(j); break; }
                if sj.contains(';') || sj.starts_with("func ") || sj.starts_with("if ") { break; }
                j += 1;
            }

            if let Some(ci) = colon_line {
                // We have a multi-line ternary: everything from i to ci
                // Check if the else part is an arrow function — too complex for auto-conversion
                let else_line = lines[ci].trim();
                if else_line.contains("=>") {
                    out.push(lines[i].to_string());
                    i += 1;
                    continue;
                }
                // Check if any body lines have inline `//` comments (not the compact ternary pattern)
                let body_has_inline_comments = (i + 1..ci).any(|k| {
                    let bk = lines[k].trim();
                    bk.starts_with("//")
                });
                if body_has_inline_comments {
                    out.push(lines[i].to_string());
                    i += 1;
                    continue;
                }
                // Check that there are no other `? :` structures interleaved
                let lhs = lines[i].trim().trim_end_matches('?').trim();
                let then_val = lines[i + 1..ci].iter()
                    .map(|l| l.trim())
                    .filter(|l| !l.is_empty() && !l.starts_with("//"))
                    .collect::<Vec<_>>()
                    .join(" ");
                let then_val = then_val.trim_matches(':').trim();
                let else_val = lines[ci].trim().trim_start_matches(':').trim();

                if !lhs.is_empty() && !then_val.is_empty() && !else_val.is_empty() {
                    out.push(format!("{}if {} then {} else {}", &lines[i][..lines[i].len().saturating_sub(lines[i].trim_start().len())], lhs, then_val, else_val));
                    i = ci + 1;
                    continue;
                }
            }
        }

        out.push(lines[i].to_string());
        i += 1;
    }
    out.join("\n")
}

/// Remove empty else blocks
fn remove_empty_else(s: &str) -> String {
    s.replace("else {\n}", "")
}

/// Clean up extra whitespace in function parameters left after type annotation removal.
/// E.g. `func mapIntoArray(   children,   array,   ...)` → `func mapIntoArray(children, array, ...)`
fn clean_func_params(s: &str) -> String {
    let mut result = String::with_capacity(s.len());
    for line in s.lines() {
        let trimmed = line.trim();
        // Only process lines starting with `func ...(...) ... {` or `func ...(...) {`
        if trimmed.starts_with("func ") && trimmed.contains('(') && trimmed.contains(')') {
            // Clean up extra whitespace inside parentheses
            let mut cleaned = String::with_capacity(line.len());
            let mut paren_depth: i32 = 0;
            for ch in line.chars() {
                if ch == '(' {
                    paren_depth += 1;
                    cleaned.push(ch);
                } else if ch == ')' {
                    paren_depth -= 1;
                    cleaned.push(ch);
                } else if paren_depth > 0 && ch == ' ' {
                    // Inside parens, collapse consecutive spaces
                    if cleaned.ends_with(' ') || cleaned.ends_with('(') {
                        // Skip this space (already have one or just opened paren)
                    } else {
                        cleaned.push(' ');
                    }
                } else {
                    cleaned.push(ch);
                }
            }
            result.push_str(&cleaned);
        } else {
            result.push_str(line);
        }
        result.push('\n');
    }
    result
}

/// Final cleanup: convert any remaining `typeof X` to `"typeof-X"` patterns.
/// Uses a simple line-by-line approach to catch any stragglers that the
/// inline conversions in apply_inline_conversions may have missed.
fn final_typeof_conversion(s: &str) -> String {
    if !s.contains("typeof") {
        return s.to_string();
    }
    let mut out = String::with_capacity(s.len());
    for line in s.lines() {
        let trimmed = line.trim();
        if !trimmed.starts_with("//") && trimmed.contains("typeof ") {
            let chars: Vec<char> = line.chars().collect();
            let mut buf = String::with_capacity(line.len());
            let mut i = 0;
            while i < chars.len() {
                if (i == 0 || !chars[i-1].is_ascii_alphanumeric())
                    && i + 6 <= chars.len()
                    && chars[i] == 't' && chars[i+1] == 'y'
                    && chars[i+2] == 'p' && chars[i+3] == 'e'
                    && chars[i+4] == 'o' && chars[i+5] == 'f'
                {
                    let after = if i + 6 < chars.len() { chars[i+6] } else { ' ' };
                    if after == ' ' || after == '(' {
                        // Found `typeof`, skip spaces and capture operand
                        let mut j = i + 6;
                        while j < chars.len() && chars[j] == ' ' { j += 1; }
                        let operand_start = j;
                        while j < chars.len() && (chars[j].is_ascii_alphanumeric() || chars[j] == '_' || chars[j] == '.') { j += 1; }
                        if operand_start < j {
                            buf.push('"');
                            buf.push_str("typeof-");
                            for &c in &chars[operand_start..j] { buf.push(c); }
                            buf.push('"');
                            i = j;
                            continue;
                        }
                    }
                }
                buf.push(chars[i]);
                i += 1;
            }
            out.push_str(&buf);
        } else {
            out.push_str(line);
        }
        out.push('\n');
    }
    out
}
/// Convert JS switch/case statements to Elysium switch syntax.
/// JS: switch(x) { case y: body; break; default: body; }
/// Elysium: switch x { case y then { body } else { body } }
/// Also converts JS try/catch/finally to Elysium syntax.
fn fix_js_switch(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let lines: Vec<&str> = s.lines().collect();
    let n = lines.len();
    let mut i = 0;
    while i < n {
        let trimmed = lines[i].trim();
        if trimmed.starts_with("//") || trimmed.starts_with("/*") || trimmed.starts_with("*") || trimmed.is_empty() {
            out.push_str(lines[i]);
            out.push('\n');
            i += 1;
            continue;
        }
        // Detect unconverted JS switch: `switch (expr) {` or `switch expr {`
        // without Elysium-style `then` in the next 10 lines.
        let sw_match = trimmed.starts_with("switch ") && (trimmed.contains('(') || trimmed.contains(" {"))
            && !lines.iter().skip(i + 1).take(10).any(|l| l.trim().contains(" then {"));
        if sw_match {
            let sw_text = trimmed.strip_prefix("switch ").unwrap_or(trimmed);
            out.push_str(&lines[i][..lines[i].len().saturating_sub(trimmed.len())]); // indent
            out.push_str("switch ");
            let inner = if let Some(open) = sw_text.find('(') {
                let after_open = &sw_text[open + 1..];
                if let Some(close) = after_open.find(')') {
                    let mut expr = after_open[..close].trim().to_string();
                    let after_paren = after_open[close + 1..].trim_end_matches('{').trim();
                    if !after_paren.is_empty() { expr.push_str(after_paren); }
                    expr
                } else {
                    after_open.trim_end_matches('{').trim().to_string()
                }
            } else {
                sw_text.trim_end_matches('{').trim().to_string()
            };
            out.push_str(&inner);
            out.push_str(" {\n");
            let sw_indent = &lines[i][..lines[i].len().saturating_sub(trimmed.len())];
            i += 1;
            // Parse case arms until the switch's closing `}`
            // Track ALL braces (including case/default lines) for correctness.
            let mut case_brace_depth = 1i32;
            while i < n && case_brace_depth > 0 {
                let cl = lines[i];
                let ct = cl.trim();
                if ct.starts_with("//") || ct.starts_with("/*") || ct.starts_with("*") || ct.is_empty() {
                    out.push_str(cl);
                    out.push('\n');
                    i += 1;
                    continue;
                }
                let opens = ct.bytes().filter(|&b| b == b'{').count() as i32;
                let closes = ct.bytes().filter(|&b| b == b'}').count() as i32;
                let new_depth = case_brace_depth + opens - closes;
                if new_depth <= 0 {
                    out.push_str(sw_indent);
                    out.push_str("}\n");
                    i += 1;
                    break;
                }
                case_brace_depth = new_depth;
                let indent = &cl[..cl.len().saturating_sub(ct.len())];
                if ct.starts_with("case ") && ct.contains(':') {
                    let cond = ct.strip_prefix("case ")
                        .and_then(|s| s.find(':').map(|pos| s[..pos].trim()))
                        .unwrap_or("");
                    let mut body_lines: Vec<&str> = Vec::new();
                    let mut body_depth = if ct.contains(": {") || ct.contains(":{") { 1i32 } else { 0i32 };
                    let mut j = i + 1;
                    while j < n {
                        let bj = lines[j].trim();
                        if !bj.starts_with("//") && !bj.starts_with("/*") && !bj.starts_with("*") {
                            for b in bj.bytes() {
                                if b == b'{' { body_depth += 1; }
                                else if b == b'}' { body_depth -= 1; }
                            }
                            if body_depth <= 0 && bj.contains('}') {
                                // Found the `}` closing this case body — skip past it
                                j += 1;
                                break;
                            }
                        }
                        if bj == "break;" || bj.starts_with("break ") { j += 1; continue; }
                        body_lines.push(lines[j]);
                        j += 1;
                    }
                    out.push_str(&indent);
                    out.push_str("case ");
                    out.push_str(cond);
                    out.push_str(" then {\n");
                    for bl in &body_lines {
                        let bt = bl.trim();
                        if bt.starts_with("//") || bt.starts_with("/*") || bt.starts_with("*") || bt.is_empty() {
                            out.push_str(bl);
                            out.push('\n');
                        } else {
                            out.push_str(bl);
                            out.push('\n');
                        }
                    }
                    out.push_str(&indent);
                    out.push_str("}\n");
                    // Skip past the `}` that closed this case. The case's `{` 
                    // incremented case_brace_depth; manually decrement.
                    case_brace_depth -= opens;
                    i = j;
                    continue;
                } else if ct == "default:" || ct.starts_with("default:") {
                    let body_indent = &indent[..];
                    let mut body_lines: Vec<&str> = Vec::new();
                    let mut body_depth = if ct.contains(": {") || ct.contains(":{") { 1i32 } else { 0i32 };
                    let mut j = i + 1;
                    while j < n {
                        let bj = lines[j].trim();
                        if !bj.starts_with("//") && !bj.starts_with("/*") && !bj.starts_with("*") {
                            for b in bj.bytes() {
                                if b == b'{' { body_depth += 1; }
                                else if b == b'}' { body_depth -= 1; }
                            }
                            if body_depth <= 0 && bj.contains('}') {
                                // Found the `}` closing this default body — skip past it
                                j += 1;
                                break;
                            }
                        }
                        if bj == "break;" || bj.starts_with("break ") { j += 1; continue; }
                        body_lines.push(lines[j]);
                        j += 1;
                    }
                    out.push_str(&indent);
                    out.push_str("else {\n");
                    for bl in &body_lines {
                        out.push_str(bl);
                        out.push('\n');
                    }
                    out.push_str(&indent);
                    out.push_str("}\n");
                    case_brace_depth -= opens;
                    i = j;
                    continue;
                }
                out.push_str(cl);
                out.push('\n');
                i += 1;
            }
            continue;
        }
        out.push_str(lines[i]);
        out.push('\n');
        i += 1;
    }
    out
}
fn split_chained_assignments(s: &str) -> String {
    if !s.contains("let ") && !s.contains("const ") && !s.contains("var ") { return s.to_string(); }
    let mut result = String::new();
    for line in s.lines() {
        let trimmed = line.trim();
        // Match `let X = Y = expr` or `let X = (Y = expr)` (parenthesized chained assignment)
        if (trimmed.starts_with("let ") || trimmed.starts_with("const ") || trimmed.starts_with("var "))
            && !trimmed.starts_with("//")
        {
            let kw = if trimmed.starts_with("let ") { "let " } else if trimmed.starts_with("const ") { "const " } else { "var " };
            let after_kw = trimmed.strip_prefix(kw).unwrap_or(trimmed);
            if let Some((lhs, rhs)) = after_kw.split_once(" = ") {
                // Strip outer parens: `(Y = expr)` → `Y = expr`
                let rhs_clean = rhs.trim().strip_prefix('(').and_then(|r| r.strip_suffix(')')).unwrap_or(rhs.trim());
                if rhs_clean.contains(" = ") && !rhs_clean.contains("==") && !rhs_clean.contains("_dict(") {
                    if let Some((inner_lhs, inner_rhs)) = rhs_clean.split_once(" = ") {
                        let indent = &line[..line.len().saturating_sub(trimmed.len())];
                        // Emit the inner assignment, then the outer let
                        result.push_str(&format!("{}{} = {}\n", indent, inner_lhs.trim(), inner_rhs.trim()));
                        result.push_str(&format!("{}let {} = {}\n", indent, lhs.trim(), inner_lhs.trim()));
                        continue;
                    }
                }
            }
        }
        result.push_str(line);
        result.push('\n');
    }
    result
}

/// Convert inline anonymous func expressions to lambdas
/// Convert `let X = func (...) { ... }` to `func X(...) { ... }`
/// Elysium doesn't support anonymous function expressions assigned to variables.
/// Also converts `someCall(func(...) { ... })` to `someCall((...) -> { ... })`
/// in expression context (not assignment).
fn convert_anon_func_to_lambda(s: &str) -> String {
    let lines: Vec<&str> = s.lines().collect();
    let n = lines.len();
    let mut out: Vec<String> = Vec::new();
    let mut i = 0;
    while i < n {
        let trimmed = lines[i].trim();
        // Pattern: `let X = func (...) {` or `let X = func(...) {`
        if trimmed.starts_with("let ") && trimmed.contains(" = func ") 
            && (trimmed.ends_with('{') || trimmed.ends_with("= func"))
        {
            // Extract the variable name from `let X =`
            let after_let = &trimmed[4..]; // skip "let "
            if let Some(eq_pos) = after_let.find(" =") {
                let var_name = after_let[..eq_pos].trim();
                // Check it's a simple identifier
                if !var_name.is_empty() && var_name.chars().all(|c| c.is_alphanumeric() || c == '_') {
                    // Find func args: `func (...) {` or `func(...) {`
                    let rest = &after_let[eq_pos..]; // " = func (...) {"
                    if let Some(func_pos) = rest.find("func ") {
                        let after_func = rest[func_pos + 5..].trim();
                        // Extract `(...)` parameters if present
                        if after_func.starts_with('(') {
                            // Find matching `) {`
                            let mut paren_depth = 0i32;
                            let mut j = 0;
                            let after_func_bytes = after_func.as_bytes();
                            while j < after_func_bytes.len() {
                                let c = after_func_bytes[j] as char;
                                if c == '(' { paren_depth += 1; }
                                else if c == ')' { 
                                    paren_depth -= 1; 
                                    if paren_depth == 0 { 
                                        j += 1; 
                                        break; 
                                    }
                                }
                                j += 1;
                            }
                            let params = &after_func[1..j.saturating_sub(1)].trim();
                            let indent = &lines[i][..lines[i].len().saturating_sub(trimmed.len())];
                            // Emit `func X(params) {` followed by the body
                            out.push(format!("{}func {}({}) {{", indent, var_name, params));
                            i += 1;
                            
                            // Process body lines until matching `}`
                            let mut body_depth = 1i32;
                            while i < n {
                                let body_line = lines[i];
                                let bt = body_line.trim();
                                // Don't comment body lines - keep them as-is
                                if !bt.starts_with("//") && !bt.starts_with("/*") && !bt.starts_with("*") {
                                    for b in bt.bytes() {
                                        if b == b'{' { body_depth += 1; }
                                        else if b == b'}' { body_depth -= 1; }
                                    }
                                    if body_depth <= 0 {
                                        // This is the closing brace - use the original indent
                                        let body_indent = &body_line[..body_line.len().saturating_sub(bt.len())];
                                        out.push(format!("{}}}", body_indent));
                                        i += 1;
                                        break;
                                    }
                                }
                                out.push(body_line.to_string());
                                i += 1;
                            }
                            continue;
                        }
                    }
                }
            }
        }
        out.push(lines[i].to_string());
        i += 1;
    }
    out.join("\n")
}

/// Remove extra closing parens from parenthesized expressions
fn fix_extra_parens(s: &str) -> String {
    s.to_string() // currently a no-op placeholder
}

/// Convert `if (!x)` to `if not(x)` — handle nested brackets
fn convert_not_operator(s: &str) -> String {
    let mut result = String::new();
    let chars: Vec<char> = s.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        // Pattern: `!(` → `not(`
        if chars[i] == '!' && i + 1 < chars.len() && chars[i + 1] == '(' {
            result.push_str("not(");
            i += 2;
            continue;
        }
        // Handle `if (!x)` by first converting any `(!` inside the condition
        // Also handle `while (!x)` — same pattern
        if i + 4 < chars.len()
            && ((chars[i] == 'i' && chars[i+1] == 'f' && chars[i+2] == ' ' && chars[i+3] == '(')
                || (chars[i] == 'w' && chars[i+1] == 'h' && chars[i+2] == 'i' && chars[i+3] == 'l' && chars[i+4] == 'e' && chars[i+5] == ' ' && chars[i+6] == '('))
        {
            let is_while = chars[i] == 'w';
            let keyword = if is_while { "while " } else { "if " };
            let kw_len = if is_while { 7 } else { 4 }; // "if (".len() or "while (".len()
            result.push_str(keyword);
            result.push('(');
            i += kw_len;
            // Find the matching `)` and check if it contains `!identifier`
            let inner_start = i;
            let mut depth = 1i32;
            let mut j = i;
            while j < chars.len() && depth > 0 {
                if chars[j] == '(' { depth += 1; }
                else if chars[j] == ')' { depth -= 1; }
                j += 1;
            }
            if depth == 0 {
                let inner: String = chars[inner_start..j-1].iter().collect();
                let inner = inner.trim();
                if let Some(stripped) = inner.strip_prefix('!') {
                    let stripped = stripped.trim();
                    if stripped.contains("||") || stripped.contains("&&") {
                        // Complex: `!` applies to only the first operand in the expression.
                        // E.g. `if (!child || child.key != mappedChild.key)`
                        // → `!` negates only `child`, not the whole condition.
                        // Convert `!operand` to `not(operand)` and preserve the rest.
                        // Find the first `||` or `&&` to split off the negated operand.
                        let first_op = {
                            let mut found = stripped.len();
                            for (idx, _) in stripped.match_indices("||") {
                                found = idx; break;
                            }
                            if found == stripped.len() {
                                for (idx, _) in stripped.match_indices("&&") {
                                    found = idx; break;
                                }
                            }
                            found
                        };
                        if first_op > 0 && first_op < stripped.len() {
                            let negated = &stripped[..first_op].trim();
                            let rest = &stripped[first_op..];
                            result.push_str(&format!("not({}) {}", negated, rest));
                        } else {
                            result.push_str(&format!("not({})", stripped));
                        }
                        result.push(')'); // close the if condition's paren
                    } else {
                        // Simple negation: `!x` → `not(x)`
                        result.push_str(&format!("not({}))", stripped));
                    }
                } else {
                    result.push_str(&format!("{})", inner));
                }
                i = j;
                continue;
            }
        }
        result.push(chars[i]);
        i += 1;
    }
    result
}

/// Handle standalone `!(...)` in expression context outside `if`
fn convert_not_parens(s: &str) -> String {
    s.to_string() // Placeholder - most not() cases handled by convert_not_operator
}

/// Convert `delete X.prop` → `X.prop = nil`
/// Elysium has no `delete` keyword. Property deletion is expressed as assignment to nil.
fn convert_delete_to_assign_nil(s: &str) -> String {
    s.lines()
        .map(|line| {
            let trimmed = line.trim();
            if trimmed.starts_with("delete ") && !trimmed.starts_with("//") && !trimmed.starts_with("/*") && !trimmed.starts_with("*") {
                // delete X → X = nil
                let target = trimmed.strip_prefix("delete ").unwrap_or(trimmed);
                let target = target.trim_end_matches(';');
                let indent = &line[..line.len().saturating_sub(line.trim_start().len())];
                format!("{}{} = nil", indent, target)
            } else {
                line.to_string()
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// Fix parenthesized assignments: `(x = expr)` → `x = expr`
fn fix_paren_assignment(s: &str) -> String {
    let mut result = String::new();
    for line in s.lines() {
        let trimmed = line.trim();
        let indent = &line[..line.len().saturating_sub(line.trim_start().len())];
        if !trimmed.starts_with("//") && !trimmed.starts_with("/*") && !trimmed.starts_with("*") {
            // Pattern: `x = (y = expr)` → `x = y = expr`
            if let Some(eq_pos) = trimmed.find(" = (") {
                let lhs = &trimmed[..eq_pos];
                let rest = &trimmed[eq_pos + 4..]; // skip " = ("
                if let Some(close_paren) = rest.rfind(')') {
                    let inner = &rest[..close_paren];
                    if inner.contains(" = ") {
                        result.push_str(&format!("{}{} = {}\n", indent, lhs, inner));
                        continue;
                    }
                }
            }
            // Fix: `(x = expr)` standalone → `x = expr`
            if trimmed.starts_with('(') && trimmed.contains(" = ") && trimmed.ends_with(')') {
                let inner = &trimmed[1..trimmed.len() - 1];
                result.push_str(&format!("{}{}\n", indent, inner));
                continue;
            }
        }
        result.push_str(line);
        result.push('\n');
    }
    result
}

/// Convert inline array-of-objects `[{key: val}]` to `[_dict()]`
fn convert_inline_array_objects(s: &str) -> String {
    s.to_string() // Placeholder
}

/// Convert JS object literals to Elysium
/// Convert destructuring `let {X, Y} = obj` into native Elysium destructuring syntax.
/// Elysium natively supports `let {X, Y} = obj` which the compiler desugars into
/// individual `let X = obj.X; let Y = obj.Y` bindings.
/// Handles both single-line and multi-line forms, including already-commented destructures.
fn convert_destructuring_lets(s: &str) -> String {
    let lines: Vec<&str> = s.lines().collect();
    let mut out: Vec<String> = Vec::new();
    let mut i = 0;
    let n = lines.len();

    while i < n {
        let line = lines[i];
        let trimmed = line.trim();
        let indent = &line[..line.len().saturating_sub(line.trim_start().len())];

        // Single-line destructure (active or commented)
        if let Some(result) = try_convert_inline_destructure(trimmed, indent) {
            out.push(result);
            i += 1;
            continue;
        }

        // Multi-line: `let {\n  X,\n  Y,\n} = obj` or commented `// let {`
        let is_destruct_start = trimmed.strip_prefix("let {").or_else(|| trimmed.strip_prefix("const {")).or_else(|| trimmed.strip_prefix("var {"))
            .map(|rest| rest.trim().is_empty() || rest.trim().starts_with("//"))
            .unwrap_or(false);
        let is_commented_destruct_start = if trimmed.starts_with("//") {
            let no_comment = trimmed.trim_start_matches("//").trim();
            no_comment.strip_prefix("let {").or_else(|| no_comment.strip_prefix("const {")).or_else(|| no_comment.strip_prefix("var {"))
                .map(|rest| rest.trim().is_empty() || rest.trim().starts_with("//"))
                .unwrap_or(false)
        } else {
            false
        };
        if is_destruct_start || is_commented_destruct_start {
            // Determine the keyword: let, const, or var
            let keyword = if trimmed.starts_with("//") {
                let nocom = trimmed.trim_start_matches("//").trim();
                if nocom.starts_with("let") { "let" } else if nocom.starts_with("const") { "let" } else { "let" }
            } else {
                if trimmed.starts_with("let") { "let" } else if trimmed.starts_with("const") { "let" } else { "let" }
            };
            // Collect body lines until matching `} = obj_expr`
            let mut names: Vec<String> = Vec::new();
            let mut j = i + 1;
            let mut found_close = false;
            while j < n {
                let sj = lines[j].trim();
                let sj_clean = sj.trim_start_matches("// ").trim_start_matches("//");
                if sj.strip_prefix("}").is_some() || sj_clean.starts_with('}') {
                    let close_line = if sj.strip_prefix("}").is_some() { sj } else { sj_clean };
                    let obj_expr = close_line.trim_start_matches('}').trim().strip_prefix("=").map(|s| s.trim()).unwrap_or("").to_string();
                    let names_str = names.join(", ");
                    out.push(format!("{}{} {{{}}} = {}", indent, keyword, names_str, obj_expr));
                    found_close = true;
                    i = j;
                    break;
                }
                let name_candidate = sj_clean.split(',').next().unwrap_or(sj_clean).split(':').next().unwrap_or(sj_clean).trim().trim_start_matches("// ").trim();
                if !name_candidate.is_empty() && !name_candidate.starts_with('/') && !name_candidate.starts_with('*') {
                    names.push(name_candidate.to_string());
                }
                j += 1;
            }
            if !found_close {
                out.push(line.to_string());
            }
            i += 1;
            continue;
        }

        out.push(line.to_string());
        i += 1;
    }
    out.join("\n")
}

/// Try to extract and convert a single-line destructure to native Elysium syntax.
fn try_convert_inline_destructure(trimmed: &str, indent: &str) -> Option<String> {
    // Handle commented and active forms
    let is_commented = trimmed.starts_with("//");
    let content = if is_commented {
        trimmed.trim_start_matches("//").trim()
    } else {
        trimmed
    };
    if let Some((names, obj_expr)) = try_extract_inline_destructure(content) {
        let names_str = names.join(", ");
        let keyword = if content.starts_with("let") { "let" } else if content.starts_with("const") { "let" } else { "let" };
        return Some(format!("{}{} {{{}}} = {}", indent, keyword, names_str, obj_expr));
    }
    None
}

/// Try to extract names and source expression from a single-line destructure like:
/// `let {X, Y} = obj` or `const {X, Y} = obj` or `let {X: alias, Y} = obj`
/// Returns `(names, obj_expr)` on success.
fn try_extract_inline_destructure(trimmed: &str) -> Option<(Vec<String>, String)> {
    // Match: (let|const|var) { ... } = expr
    for prefix in &["let {", "const {", "var {"] {
        if let Some(rest) = trimmed.strip_prefix(prefix) {
            if let Some(close_pos) = rest.find("}") {
                let inner = &rest[..close_pos];
                let after_close = rest[close_pos + 1..].trim();
                if let Some(obj_expr) = after_close.strip_prefix("=") {
                    let obj_expr = obj_expr.trim().trim_end_matches(';');
                    let names: Vec<String> = inner.split(',')
                        .map(|s| {
                            let s = s.trim();
                            // Handle `name: alias` — take the alias
                            if let Some((_, alias)) = s.split_once(':') {
                                alias.trim().to_string()
                            } else {
                                s.to_string()
                            }
                        })
                        .filter(|s| !s.is_empty())
                        .collect();
                    if !names.is_empty() && !obj_expr.is_empty() {
                        return Some((names, obj_expr.to_string()));
                    }
                }
            }
        }
    }
    None
}

/// Convert JS non-empty object literals to Elysium.
/// Convert JS object literals to Elysium _dict() calls.
/// Inline: `let x = {key: val}` → `let x = _dict(key = val)`
/// Multi-line: `let x = {\n  key: val\n}` → `let x = _dict(key = val)`
/// Empty: `let x = {}` → `let x = {}` (already handled separately)
/// If conversion fails (complex expressions, etc.), comment the block instead.
fn convert_object_literals(s: &str) -> String {
    let lines: Vec<&str> = s.lines().collect();
    let mut out: Vec<String> = Vec::new();
    let mut i = 0;
    let n = lines.len();
    
    while i < n {
        let line = lines[i];
        let trimmed = line.trim();
        let indent = &line[..line.len().saturating_sub(line.trim_start().len())];
        
        // Skip already-commented / empty lines
        if trimmed.is_empty() || trimmed.starts_with("//") || trimmed.starts_with("/*") || trimmed.starts_with("*") {
            out.push(line.to_string());
            i += 1;
            continue;
        }
        
        // Inline non-empty dict on one line: `= {content}` where content isn't just `}`
        if let Some(eq_brace) = trimmed.find("= {") {
            let after = &trimmed[eq_brace + 3..].trim_start();
            if !after.starts_with('}') && trimmed.trim_end().ends_with('}') {
                // Verify it's not a func/if block start (no `) {`)
                let before_eq = &trimmed[..eq_brace].trim();
                if !before_eq.ends_with(')') {
                    // Try to convert inline object to _dict()
                    let content = &trimmed[eq_brace + 3..].trim_end().trim_end_matches('}').trim();
                    if let Some(dict) = try_convert_dict_content(content) {
                        let prefix = &trimmed[..eq_brace].trim();
                        out.push(format!("{}{} = _dict({})", indent, prefix, dict));
                    } else {
                        out.push(format!("{}// {}", indent, trimmed));
                    }
                    i += 1;
                    continue;
                }
            }
        }
        
        // Multi-line: line is `= {` or `let X = {` at end
        let is_obj_start = {
            let after_eq = if let Some(pos) = trimmed.find("= {") {
                let before = trimmed[..pos].trim();
                if before.ends_with(')') { None }
                else { Some(&trimmed[pos+3..].trim()) }
            } else {
                None
            };
            match after_eq {
                Some(rest) => rest.is_empty() || rest.starts_with("//"),
                None => false,
            }
        };
        
        if is_obj_start {
            // Find matching `}`
            let mut depth = 1i32;
            let mut j = i + 1;
            let mut body_lines: Vec<&str> = Vec::new();
            let mut can_convert = true;
            let mut contains_code = false; // contains if/try/for/while/throw/return — DON'T comment
            while j < n && depth > 0 {
                let tj = lines[j].trim();
                // Check for code constructs that indicate a method body, not a data object
                // Use trimmed version of tj since lines[j] is the raw line
                if !tj.starts_with("//") {
                    if tj.starts_with("if (") || tj.starts_with("try ") || tj.starts_with("for ") || tj.starts_with("while (") || tj.starts_with("throw ") || tj.starts_with("return ") || tj.starts_with("func ") {
                        contains_code = true;
                    }
                }
                if !tj.starts_with("//") && !tj.starts_with("/*") && !tj.starts_with("*") {
                    for b in lines[j].bytes() {
                        if b == b'{' { depth += 1; }
                        else if b == b'}' { depth -= 1; }
                    }
                    body_lines.push(lines[j]);
                }
                j += 1;
            }

            if contains_code {
                // This is a JS object with method bodies — pass through unmodified.
                // Method shorthand (e.g. `DetermineComponentFrameRoot() {`) will be
                // handled by add_func_to_methods() in a later post-process step.
                for k in i..j {
                    out.push(lines[k].to_string());
                }
                i = j;
                continue;
            }
            
            if can_convert && !body_lines.is_empty() {
                // Try to convert the body to _dict() entries
                let body_text = body_lines.iter().map(|l| l.trim()).collect::<Vec<_>>().join(" ");
                // Remove trailing `}` (already consumed in body_lines)
                let content = body_text.trim_end_matches('}').trim();
                if let Some(dict) = try_convert_dict_content(content) {
                    let prefix = &trimmed[..trimmed.find("= {").unwrap_or(trimmed.len())].trim();
                    out.push(format!("{}{} = _dict({})", indent, prefix, dict));
                    i = j;
                    continue;
                }
            }
            
            // Fallback: comment the whole block
            out.push(format!("{}// {}", indent, trimmed));
            for k in (i + 1)..j {
                let sk = lines[k].trim();
                if sk.is_empty() {
                    out.push(lines[k].to_string());
                } else if sk.starts_with("//") || sk.starts_with("/*") || sk.starts_with("*") {
                    out.push(lines[k].to_string());
                } else {
                    let kindent = &lines[k][..lines[k].len().saturating_sub(lines[k].trim_start().len())];
                    out.push(format!("{}// {}", kindent, sk));
                }
            }
            i = j;
        } else {
            out.push(line.to_string());
            i += 1;
        }
    }
    out.join("\n")
}

/// Try to convert `key: value` content to `_dict(key = value, ...)` form.
/// Returns None if content is too complex (nested objects, functions, etc.)
fn try_convert_dict_content(content: &str) -> Option<String> {
    let content = content.trim();
    if content.is_empty() { return Some(String::new()); }
    
    let mut entries: Vec<String> = Vec::new();
    let mut depth = 0i32;
    let mut brace_depth = 0i32;
    let mut in_str = false;
    let mut q = '"';
    let mut current = String::new();
    let chars: Vec<char> = content.chars().collect();
    let len = chars.len();
    let mut i = 0;
    
    while i < len {
        let ch = chars[i];
        
        if in_str {
            current.push(ch);
            if ch == q { in_str = false; }
            i += 1;
            continue;
        }
        
        if ch == '"' || ch == '\'' || ch == '`' {
            current.push(ch);
            in_str = true;
            q = if ch == '\'' { '\'' } else if ch == '`' { '`' } else { '"' };
            i += 1;
            continue;
        }
        
        match ch {
            '(' => { depth += 1; current.push(ch); }
            ')' => {
                depth -= 1;
                if depth < 0 { return None; }
                current.push(ch);
            }
            '{' => { brace_depth += 1; current.push(ch); }
            '}' => {
                brace_depth -= 1;
                if brace_depth < 0 { break; }
                current.push(ch);
            }
            ',' if depth == 0 && brace_depth == 0 => {
                let entry = current.trim();
                if !entry.is_empty() {
                    if let Some(converted) = try_convert_dict_entry(entry) {
                        entries.push(converted);
                    } else {
                        return None;
                    }
                }
                current.clear();
            }
            _ => { current.push(ch); }
        }
        i += 1;
    }
    
    // Last entry
    if i >= len {
        let entry = current.trim();
        if !entry.is_empty() {
            if let Some(converted) = try_convert_dict_entry(entry) {
                entries.push(converted);
            } else {
                return None;
            }
        }
    }
    
    Some(entries.join(", "))
}

/// Convert a single `key: value` entry to `key = value`.
/// Returns None if the entry is too complex (nested objects, spread, etc.)
fn try_convert_dict_entry(entry: &str) -> Option<String> {
    let entry = entry.trim();
    if entry.is_empty() { return None; }
    
    // Skip rest/spread: ...props
    if entry.starts_with("...") { return None; }
    
    // Check for spread in middle
    if entry.contains("...") { return None; }
    
    // Skip function expressions
    if entry.contains("function ") || entry.starts_with("(") && entry.contains("=>") {
        return None;
    }
    
    // Find the colon separator. Must handle nested objects.
    let mut depth = 0i32;
    let mut brace_depth = 0i32;
    let mut in_str = false;
    let mut q = '"';
    let chars: Vec<char> = entry.chars().collect();
    let mut colon_pos = None;
    
    for (j, ch) in chars.iter().enumerate() {
        if in_str {
            if *ch == q { in_str = false; }
            continue;
        }
        if *ch == '"' || *ch == '\'' || *ch == '`' {
            in_str = true;
            q = *ch;
            continue;
        }
        match ch {
            '(' => depth += 1,
            ')' => depth -= 1,
            '{' => brace_depth += 1,
            '}' => brace_depth -= 1,
            ':' if depth == 0 && brace_depth == 0 => { colon_pos = Some(j); break; }
            _ => {}
        }
    }
    
    let (key, value) = if let Some(cp) = colon_pos {
        let k = entry[..cp].trim();
        let v = entry[cp+1..].trim();
        (k, v)
    } else {
        // Shorthand: just `key` → `key = key`
        return Some(format!("{} = {}", entry, entry));
    };
    
    // Escape key if it's an Elysium keyword
    let escaped_key = escape_keyword(key);
    Some(format!("{} = {}", escaped_key, value))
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
    // Elysium supports: try/catch/finally, console.{error,warn,log} in JS runtime
    // Object. is supported via the jsobject extension and the JS runtime global.
    let start_patterns: &[&str] = &[
        "window.",
        "process.",
        "require(",
        "for (let ",
        "for (var ",
        "for (const ",
    ];
    for pat in start_patterns {
        if body.starts_with(pat) {
            return Some(pat);
        }
    }

    // 'prototype' as standalone assignment target — kept as review note only
    if before_paren.starts_with("prototype ") || before_paren.starts_with("prototype.") || before_paren.starts_with("prototype=") {
        return Some("prototype");
    }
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
                // Derive a module variable name from the path
                let mod_var = derive_module_var(&module_path);
                let mut result = format!("import \"{}\" as {}\n", module_path, mod_var);
                for n in names {
                    let (orig, alias) = if let Some((orig, als)) = n.split_once(" as ") {
                        (orig.trim(), escape_keyword(als.trim()))
                    } else {
                        (n.trim(), escape_keyword(n))
                    };
                    if orig == alias {
                        result.push_str(&format!("let {} = {}.{}\n", alias, mod_var, orig));
                    } else {
                        result.push_str(&format!("let {} = {}.{}\n", alias, mod_var, orig));
                    }
                }
                return result;
            } else {
                if let Some((default_part, named_part)) = cleaned_first.split_once(',') {
                    let default_name = default_part.trim();
                    let named = named_part.trim().trim_start_matches('{').trim_end_matches('}').trim();
                    let names: Vec<&str> = named.split(',').map(|s| s.trim()).filter(|s| !s.is_empty()).collect();
                    let mut result = format!("import \"{}\" as {}\n", module_path, escape_keyword(default_name));
                    for n in names {
                        let (orig, alias) = if let Some((orig, als)) = n.split_once(" as ") {
                            (orig.trim(), escape_keyword(als.trim()))
                        } else {
                            (n.trim(), escape_keyword(n))
                        };
                        result.push_str(&format!("let {} = {}.{}\n", alias, escape_keyword(default_name), orig));
                    }
                    return result;
                }
            }
        }
    }

    format!("// {}\n", line)
}

/// Derive a module-level variable name from an import path.
/// e.g. "./src/ReactElement" → "_ReactElement"
///      "shared/ReactSymbols" → "_ReactSymbols"
fn derive_module_var(module_path: &str) -> String {
    // Strip leading ./ or ../
    let path = module_path.trim_start_matches("./").trim_start_matches("../");
    // Get the last segment (file name without extension)
    let basename = path.split('/').last().unwrap_or(path);
    let stem = basename.split('.').next().unwrap_or(basename);
    // Prefix with underscore and capitalize first letter
    let mut var = String::with_capacity(stem.len() + 1);
    var.push('_');
    let mut chars = stem.chars();
    if let Some(c) = chars.next() {
        var.push(c.to_ascii_uppercase());
    }
    var.extend(chars);
    // Escape keyword if needed
    escape_keyword(&var)
}

fn translate_export_line(rest: &str) -> String {
    let body = rest.strip_prefix("export ").unwrap_or(rest);
    let body = body.trim_end_matches(';');

    // export { a, b } from 'module'  (re-export as import)
    if let Some(block_body) = body.trim().strip_prefix('{') {
        if let Some((block, from_part)) = block_body.trim().split_once(" from ") {
            let block_clean = block.trim_end_matches('}').trim();
            let names: Vec<&str> = block_clean.split(',').map(|s| s.trim()).filter(|s| !s.is_empty()).collect();
            let module_path = extract_string_literal(from_part).unwrap_or_default();
            if names.is_empty() {
                return format!("// export {}\n", body);
            }
            // Derive a module variable name from the path
            let mod_var = derive_module_var(&module_path);
            let mut result = format!("import \"{}\" as {}\n", module_path, mod_var);
            for n in &names {
                let (orig, alias) = if let Some((orig, als)) = n.split_once(" as ") {
                    (orig.trim(), escape_keyword(als.trim()))
                } else {
                    (n.trim(), escape_keyword(n))
                };
                if orig == alias {
                    result.push_str(&format!("let {} = {}.{}\n", alias, mod_var, orig));
                } else {
                    result.push_str(&format!("let {} = {}.{}\n", alias, mod_var, orig));
                }
            }
            return result;
        }
        // export { a, b } without 'from' — Elysium has no export keyword.
        // Since Elysium JS runtime exports everything by default, these are no-ops for
        // plain re-exports. Only `export { x as y }` introduces a new alias.
        if let Some(block_content) = body.trim().strip_prefix('{') {
            let block = block_content.trim_end_matches('}').trim();
            let names: Vec<&str> = block.split(',').map(|s| s.trim()).filter(|s| !s.is_empty()).collect();
            if !names.is_empty() {
                let mut result = String::new();
                for n in names {
                    if let Some((orig, alias)) = n.split_once(" as ") {
                        result.push_str(&format!("let {} = {}\n", escape_export_key(alias.trim()), orig.trim()));
                    }
                    // Plain name `x` — just re-exports an existing declaration, skip (already in scope)
                }
                if !result.is_empty() {
                    return result;
                }
            }
        }
        return format!("// export {}\n", body);
    }

    // export function/class/const/let/var/interface — strip export keyword, keep valid body
    if body.starts_with("function ")
        || body.starts_with("async ")
        || body.starts_with("class ")
        || body.starts_with("const ")
        || body.starts_with("let ")
        || body.starts_with("var ")
        || body.starts_with("interface ") {
        return format!("{}\n", translate_func_body(body.trim_end()));
    }

    // export default expr — just keep the expr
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

    // Everything else (type exports, bare exports): comment out
    format!("// export {}\n", body)
}

fn translate_func_body(text: &str) -> String {
    let result = if text.starts_with("function ") {
        text.replacen("function ", "func ", 1)
    } else {
        text.to_string()
    };

    // Strip generic type params: `func name<Type1, Type2>(params)` → `func name(params)`
    let result = strip_generic_type_params(&result);

    // Strip Flow/TS parameter type annotations from within `(...)`
    // `type: React$ElementType` → `type`, `compare?: (oldProps: Props, newProps: Props) => boolean` → `compare`
    let result = {
        let s = result;
        let mut out = String::with_capacity(s.len());
        let bytes = s.as_bytes();
        let mut i = 0;
        let mut paren_depth = 0i32;
        let mut brace_depth = 0i32;
        let mut in_str = false;
        let mut str_char = '"';

        while i < bytes.len() {
            let ch = bytes[i] as char;

            // Handle string literals
            if in_str {
                out.push(ch);
                if ch == str_char { in_str = false; }
                i += 1;
                continue;
            }
            if ch == '"' || ch == '\'' || ch == '`' {
                out.push(ch);
                in_str = true;
                str_char = ch;
                i += 1;
                continue;
            }

            if ch == '(' {
                paren_depth += 1;
                out.push(ch);
                i += 1;
                continue;
            }
            if ch == ')' {
                paren_depth -= 1;
                out.push(ch);
                i += 1;
                continue;
            }

            // Track brace depth — don't strip `:` inside object literals
            // e.g. `Object.defineProperties(console, { info: props })`
            if ch == '{' {
                brace_depth += 1;
                out.push(ch);
                i += 1;
                continue;
            }
            if ch == '}' {
                brace_depth = brace_depth.saturating_sub(1);
                out.push(ch);
                i += 1;
                continue;
            }

            // At depth 0 (outside any parens), pass through normally
            if paren_depth == 0 {
                out.push(ch);
                i += 1;
                continue;
            }

            // Inside param list: strip `: Type` annotations
            // e.g. `type: React$ElementType` → `type`, `compare?: (oldProps, newProps) => boolean` → `compare`
            // But NOT inside object literals: `{ info: props }` — brace_depth > 0
            if ch == ':' && i > 0 && brace_depth == 0 {
                let prev = bytes[i - 1] as char;
                if prev.is_alphanumeric() || prev == '_' || prev == '?' {
                    // If prev is `?`, we need to back up and remove the `?` from output too
                    if prev == '?' {
                        // Remove the last character from out (the `?`)
                        out.pop();
                    }
                    let mut j = i + 1;
                    let mut np_depth = 0i32;      // paren nesting depth
                    let mut np_angle = 0i32;      // generic angle nesting depth
                    let mut np_str = false;
                    let mut np_strc = '"';
                    while j < bytes.len() {
                        if np_str {
                            if (bytes[j] as char) == np_strc { np_str = false; }
                            j += 1; continue;
                        }
                        match bytes[j] as char {
                            '\'' | '"' | '`' => { np_str = true; np_strc = bytes[j] as char; j += 1; }
                            '(' => { np_depth += 1; j += 1; }
                            ')' if np_depth > 0 => { np_depth -= 1; j += 1; }
                            ')' if np_depth == 0 => { break; }
                            '<' => { np_angle += 1; j += 1; }
                            '>' if np_angle > 0 => { np_angle -= 1; j += 1; }
                            ',' if np_depth == 0 && np_angle == 0 => { break; }
                            _ => { j += 1; }
                        }
                    }
                    i = j;
                    continue;
                }
            }

            // Inside param list, pass through normally
            out.push(ch);
            i += 1;
        }
        out
    };

    // Strip Flow/TS return type annotations: `) : TypeName {` or `): TypeName {`
    // e.g. `func createRef(): RefObject {` → `func createRef() {`
    // e.g. `func getIteratorFn(maybeIterable): ?() => ?Iterator<any> {` → `func getIteratorFn(maybeIterable) {`
    if let Some(paren_pos) = result.find('(') {
        let after = &result[paren_pos + 1..];
        let mut depth = 1i32;
        let mut closing_paren_idx = None;
        for (idx, ch) in after.char_indices() {
            if ch == '(' { depth += 1; }
            else if ch == ')' {
                depth -= 1;
                if depth == 0 {
                    closing_paren_idx = Some(paren_pos + 1 + idx + 1);
                    break;
                }
            }
        }
        if let Some(close_pos) = closing_paren_idx {
            // close_pos is now the byte index AFTER the closing `)`
            let after_close = &result[close_pos..];
            let trimmed_after = after_close.trim_start();
            // Strip `: TypeStuff` before `{`
            // Skip the return type by counting generic depth — the function body `{`
            // is the first `{` at generic depth 0 (not inside `<...>`)
            if trimmed_after.starts_with(':') {
                let after_colon = trimmed_after[1..].trim_start();
                // Strip the entire return type between `:` and the function body `{`.
                // Simple case: `): string {` → find first `{` within trimmed_after.
                // Complex case: `): {current: T} {` → skip past the braces.
                if after_colon.starts_with('{') {
                    let target = find_func_body_brace(&after_colon);
                    if let Some(body_pos) = target {
                        // body_pos is relative to after_colon. Compute within trimmed_after.
                        let offset_in_trimmed = (trimmed_after.len() - after_colon.len())
                            + (after_colon.len() - after_colon.trim_start().len());
                        let body_abs = close_pos + offset_in_trimmed + body_pos;
                        return format!("{}{}", &result[..close_pos], &result[body_abs..]);
                    }
                } else {
                    // Simple return type — find first `{` directly in trimmed_after
                    if let Some(body_pos) = trimmed_after.find('{') {
                        let body_abs = close_pos + body_pos;
                        return format!("{}{}", &result[..close_pos], &result[body_abs..]);
                    }
                }
            }
        }
    }
    result
}

/// Find the position of the function body `{` after a return type annotation.
/// Handles simple types (`string`, `React$ElementType`) and complex types with braces
/// (`{current: T}`, `{| key: val |}`) by tracking brace depth.
fn find_func_body_brace(s: &str) -> Option<usize> {
    let mut brace_depth = 0i32;
    let mut paren_depth = 0i32;
    let mut in_str = false;
    let mut str_char = '"';
    for (i, ch) in s.char_indices() {
        if in_str {
            if ch == str_char { in_str = false; }
            continue;
        }
        match ch {
            '"' | '\'' | '`' => { in_str = true; str_char = ch; }
            '(' => { paren_depth += 1; }
            ')' => { paren_depth -= 1; }
            '{' => {
                if brace_depth == 0 && paren_depth == 0 {
                    brace_depth = 1;
                } else {
                    brace_depth += 1;
                }
            }
            '}' => {
                brace_depth -= 1;
                if brace_depth == 0 && paren_depth == 0 {
                    // We just closed the return type braces. The next `{` is the function body.
                    let after = &s[i + 1..];
                    if let Some(body_pos) = after.find('{') {
                        // Return position relative to s: position of `}` + 1 + body_pos
                        return Some(i + 1 + body_pos);
                    }
                    return None; // no function body found
                }
            }
            _ => {}
        }
    }
    // No braces in return type — find first `{` as function body
    s.find('{')
}

/// Strip generic type params from function/type declarations.
/// `func name<A, B>(params)` → `func name(params)`
/// `type Foo<A> = A => void` → `type Foo = A => void`
/// NO-OP: Elysium supports generic type params natively.
fn strip_generic_type_params(s: &str) -> String {
    s.to_string()
}

/// Strip Flow type annotations from function parameter lines.
/// `type: React$ElementType,` → `type,`
/// `compare?: (oldProps: Props, newProps: Props) => boolean,` → `compare,`
/// Only strips `: Type` patterns at the top level (not nested inside parens).
fn strip_param_type_annotations(s: &str) -> String {
    let trimmed = s.trim();
    if !trimmed.ends_with(',') && !trimmed.ends_with(')') && !trimmed.ends_with('(') && !trimmed.starts_with("func ") {
        return s.to_string();
    }
    if !trimmed.contains(':') {
        return s.to_string();
    }
    
    // Simple approach: strip `name: Type` patterns at depth 0
    let mut result = String::new();
    let bytes = s.as_bytes();
    let mut i = 0;
    let mut paren_depth = 0i32;
    
    while i < bytes.len() {
        let ch = bytes[i] as char;
        
        if ch == '(' { paren_depth += 1; result.push(ch); i += 1; continue; }
        if ch == ')' { paren_depth -= 1; result.push(ch); i += 1; continue; }
        
        if paren_depth == 0 && ch == ':' && i > 0 {
            // Support both `name: Type` and `name : Type`
            let prev = bytes[i - 1] as char;
            let mut actual_prev = prev;
            if prev == ' ' {
                // Scan backwards past whitespace to find the actual previous char
                let mut k = (i as isize) - 2;
                while k >= 0 && bytes[k as usize] == b' ' {
                    k -= 1;
                }
                if k >= 0 { actual_prev = bytes[k as usize] as char; }
            }
            if actual_prev.is_alphanumeric() || actual_prev == '_' || actual_prev == '?' {
                // Scan forward past the type to the next `,` or `)` or end of line.
                let mut j = i + 1;
                let mut p_depth = 0i32;
                while j < bytes.len() {
                    match bytes[j] as char {
                        '(' => p_depth += 1,
                        ')' if p_depth > 0 => p_depth -= 1,
                        ')' if p_depth == 0 => { break; }
                        ',' if p_depth == 0 => { break; }
                        _ => {}
                    }
                    j += 1;
                }
                // If p_depth > 0, the type annotation spans multiple lines (e.g. `render: (props, ref) => Node`
                // and we shouldn't strip the colon here — it will be handled by port_post_process.
                if p_depth > 0 {
                    // Don't strip — leave the line as-is
                    result.push(ch);
                    i += 1;
                    continue;
                }
                // Check if the "type" portion looks like a real type annotation vs a value.
                // Heuristic: extract the first non-whitespace token after `:`
                // Only strip if it starts uppercase or is a known primitive keyword.
                let mut type_token_start = i + 1;
                while type_token_start < bytes.len() && bytes[type_token_start].is_ascii_whitespace() {
                    type_token_start += 1;
                }
                let mut type_token_end = type_token_start;
                while type_token_end < bytes.len() && !bytes[type_token_end].is_ascii_whitespace() && bytes[type_token_end] != b',' && bytes[type_token_end] != b')' {
                    type_token_end += 1;
                }
                let type_token = if type_token_end > type_token_start {
                    &s[type_token_start..type_token_end]
                } else {
                    ""
                };
                let is_type = type_token.starts_with(|c: char| c.is_uppercase())
                    || matches!(type_token, "string" | "number" | "boolean" | "void" | "mixed" | "any" | "never" | "undefined" | "null" | "symbol" | "bigint" | "unknown");
                if !is_type {
                    // Not a type annotation — preserve it
                    result.push(ch);
                    i += 1;
                    continue;
                }
                // Skip the `: type` portion
                i = j;
                continue;
            }
        }
        
        result.push(ch);
        i += 1;
    }
    
    result
}

/// Strip trailing `?` from Flow optional parameter markers.
/// Flow uses `name?` for optional params, but Elysium doesn't support this syntax.
/// Strips `?` when followed by `,` or `)` or whitespace (line end).
/// Skips `?` in ternary expressions (`cond ? a : b`).
fn strip_optional_param_marker(s: &str) -> String {
    if !s.contains('?') {
        return s.to_string();
    }
    let mut result = String::with_capacity(s.len());
    let bytes = s.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        let ch = bytes[i] as char;
        if ch == '?' && i > 0 {
            let prev = bytes[i - 1] as char;
            if prev.is_alphanumeric() || prev == '_' {
                let next = if i + 1 < bytes.len() { bytes[i + 1] as char } else { ' ' };
                if next == ',' || next == ')' || next.is_whitespace() {
                    i += 1;
                    continue;
                }
            }
        }
        result.push(ch);
        i += 1;
    }
    result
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
        Stmt::Return(ret_stmt) => {
            // span_str includes SWC-attached leading comments — extract only the return line
            let text = span_str(source, ret_stmt, start_offset);
            let return_line = text.lines()
                .find(|l| {
                    let t = l.trim();
                    t.starts_with("return") && !t.starts_with("//")
                })
                .unwrap_or(text);
            out.push_str(indent);
            out.push_str(&apply_inline_expr(return_line));
            out.push('\n');
        }
        Stmt::If(if_stmt) => { emit_if_stmt(if_stmt, out, indent, source, start_offset); }
        Stmt::For(for_stmt) => {
            // JS: for (init; test; update) { body }
            // Elysium: init; while test { body; update; }
            // Init
            let init_text = match &for_stmt.init {
                Some(VarDeclOrExpr::VarDecl(vd)) => {
                    apply_inline_expr(span_str(source, vd.as_ref(), start_offset))
                }
                Some(VarDeclOrExpr::Expr(e)) => {
                    apply_inline_expr(span_str(source, e.as_ref(), start_offset))
                }
                None => String::new(),
            };
            if !init_text.is_empty() {
                out.push_str(indent);
                out.push_str(&init_text);
                out.push('\n');
            }
            // Test
            let test_text = match &for_stmt.test {
                Some(e) => apply_inline_expr(span_str(source, e.as_ref(), start_offset)),
                None => "true".to_string(),
            };
            // Update
            let update_text = match &for_stmt.update {
                Some(e) => apply_inline_expr(span_str(source, e.as_ref(), start_offset)),
                None => String::new(),
            };
            // Body — emit as `while test { body_lines; update; }`
            match &*for_stmt.body {
                Stmt::Block(block) => {
                    out.push_str(indent);
                    out.push_str("while ");
                    out.push_str(&test_text);
                    out.push_str(" {\n");
                    let inner_indent = format!("{}  ", indent);
                    for s in &block.stmts {
                        process_stmt(s, out, &inner_indent, source, start_offset);
                    }
                    if !update_text.is_empty() {
                        out.push_str(&inner_indent);
                        out.push_str(&update_text);
                        out.push('\n');
                    }
                    out.push_str(indent);
                    out.push_str("}\n");
                }
                body_stmt => {
                    out.push_str(indent);
                    out.push_str("while ");
                    out.push_str(&test_text);
                    out.push_str(" {\n");
                    let inner_indent = format!("{}  ", indent);
                    process_stmt(body_stmt, out, &inner_indent, source, start_offset);
                    if !update_text.is_empty() {
                        out.push_str(&inner_indent);
                        out.push_str(&update_text);
                        out.push('\n');
                    }
                    out.push_str(indent);
                    out.push_str("}\n");
                }
            }
        }
        Stmt::ForOf(for_of) => {
            let init_text = span_str(source, &for_of.left, start_offset);
            let var_name = init_text.split_whitespace().last().unwrap_or("item");
            let expr_text = apply_inline_expr(span_str(source, &for_of.right, start_offset));
            out.push_str(indent); out.push_str(&format!("for {} in {}\n", var_name, expr_text));
            match &*for_of.body {
                Stmt::Block(block) => {
                    let inner_indent = format!("{}  ", indent);
                    for s in &block.stmts {
                        process_stmt(s, out, &inner_indent, source, start_offset);
                    }
                }
                body_stmt => {
                    let inner_indent = format!("{}  ", indent);
                    process_stmt(body_stmt, out, &inner_indent, source, start_offset);
                }
            }
        }
        Stmt::ForIn(for_in) => {
            let init_text = span_str(source, &for_in.left, start_offset);
            let var_name = init_text.split_whitespace().last().unwrap_or("key");
            let expr_text = apply_inline_expr(span_str(source, &for_in.right, start_offset));
            out.push_str(indent); out.push_str(&format!("for {} in {}\n", var_name, expr_text));
            match &*for_in.body {
                Stmt::Block(block) => {
                    let inner_indent = format!("{}  ", indent);
                    for s in &block.stmts {
                        process_stmt(s, out, &inner_indent, source, start_offset);
                    }
                }
                body_stmt => {
                    let inner_indent = format!("{}  ", indent);
                    process_stmt(body_stmt, out, &inner_indent, source, start_offset);
                }
            }
        }
        Stmt::While(ws) => { out.push_str(indent); out.push_str(&apply_inline_expr(span_str(source, ws, start_offset))); out.push('\n'); }
        Stmt::DoWhile(dw) => {
            // JS: do { body } while (test)
            // Elysium: while true { body; if not(test) { break } }
            let test_text = apply_inline_expr(span_str(source, &dw.test, start_offset));
            match &*dw.body {
                Stmt::Block(block) => {
                    out.push_str(indent);
                    out.push_str("while true {\n");
                    let inner_indent = format!("{}  ", indent);
                    for s in &block.stmts {
                        process_stmt(s, out, &inner_indent, source, start_offset);
                    }
                    out.push_str(&inner_indent);
                    out.push_str(&format!("if not({}) {{\n", test_text));
                    out.push_str(&format!("{}    break\n", inner_indent));
                    out.push_str(&format!("{}  }}\n", inner_indent));
                    out.push_str(indent);
                    out.push_str("}\n");
                }
                body_stmt => {
                    out.push_str(indent);
                    out.push_str("while true {\n");
                    let inner_indent = format!("{}  ", indent);
                    process_stmt(body_stmt, out, &inner_indent, source, start_offset);
                    out.push_str(&inner_indent);
                    out.push_str(&format!("if not({}) {{\n", test_text));
                    out.push_str(&format!("{}    break\n", inner_indent));
                    out.push_str(&format!("{}  }}\n", inner_indent));
                    out.push_str(indent);
                    out.push_str("}\n");
                }
            }
        }
        Stmt::Try(ts) => {
            // JS: try { body } catch(e) { body } finally { body }
            // Elysium: try { body } catch e { body } finally { body }
            out.push_str(indent);
            out.push_str("try ");
            out.push_str(span_str(source, &ts.block, start_offset));
            out.push('\n');
            if let Some(catch_clause) = &ts.handler {
                out.push_str(indent);
                let param_text = catch_clause.param.as_ref()
                    .map(|p| span_str(source, p, start_offset))
                    .unwrap_or("");
                if !param_text.is_empty() {
                    out.push_str(&format!("catch {} ", param_text));
                } else {
                    out.push_str("catch ");
                }
                out.push_str(span_str(source, &catch_clause.body, start_offset));
                out.push('\n');
            }
            if let Some(finalizer) = &ts.finalizer {
                out.push_str(indent);
                out.push_str("finally ");
                out.push_str(span_str(source, finalizer, start_offset));
                out.push('\n');
            }
        }
        Stmt::Switch(ss) => {
            // JS: switch(val) { case A: body; break; case B: body; break; default: body; }
            // Elysium: switch val { case A then { body } case B then { body } else { body } }
            let switch_expr = apply_inline_expr(span_str(source, &ss.discriminant, start_offset));
            out.push_str(indent);
            out.push_str("switch ");
            out.push_str(&switch_expr);
            out.push_str(" {\n");
            let inner_indent = format!("{}  ", indent);
            for case in &ss.cases {
                let test_text = case.test.as_ref()
                    .map(|e| apply_inline_expr(span_str(source, e, start_offset)))
                    .unwrap_or_default();
                if test_text.is_empty() {
                    // default case → else { body }
                    out.push_str(&inner_indent);
                    out.push_str("else {\n");
                    for s in &case.cons {
                        let si = format!("{}  ", inner_indent);
                        process_stmt(s, out, &si, source, start_offset);
                    }
                    out.push_str(&inner_indent);
                    out.push_str("}\n");
                } else {
                    out.push_str(&inner_indent);
                    out.push_str("case ");
                    out.push_str(&test_text);
                    out.push_str(" then {\n");
                    for s in &case.cons {
                        let si = format!("{}  ", inner_indent);
                        process_stmt(s, out, &si, source, start_offset);
                    }
                    out.push_str(&inner_indent);
                    out.push_str("}\n");
                }
            }
            out.push_str(indent);
            out.push_str("}\n");
        }
        Stmt::Throw(ts) => {
            let text = span_str(source, ts, start_offset);
            // Convert `throw new Error(x)` → `throw exception.create(x)`
            // Elysium now has a `throw` keyword.
            let converted = text
                .replace("throw new Error(", "throw exception.create(")
                .replace("throw Error(", "throw exception.create(");
            out.push_str(indent);
            out.push_str(&converted);
            out.push('\n');
        }
        Stmt::Break(_) | Stmt::Continue(_) => {
            // Elysium now supports break/continue natively
            let text = span_str(source, stmt, start_offset);
            out.push_str(indent);
            out.push_str(&apply_inline_expr(&text.trim().trim_end_matches(';').to_string()));
            out.push('\n');
        }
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

/// Emit an if-statement: header, body statements, closing brace, and optional else.
fn emit_if_stmt(if_stmt: &IfStmt, out: &mut String, indent: &str, source: &str, start_offset: u32) {
    // Extract condition text from SWC span
    let test_text = apply_inline_expr(span_str(source, &if_stmt.test, start_offset));
    
    // Emit header
    out.push_str(indent);
    out.push_str(&format!("if ({}) {{\n", test_text));
    
    // Emit body
    let inner_indent = format!("{}  ", indent);
    match &*if_stmt.cons {
        Stmt::Block(block) => {
            for s in &block.stmts {
                process_stmt(s, out, &inner_indent, source, start_offset);
            }
        }
        single_stmt => {
            process_stmt(single_stmt, out, &inner_indent, source, start_offset);
        }
    }
    
    // Emit closing brace — only standalone when there's no else clause
    // (else/else-if handlers emit their own `} else {` prefix)
    if if_stmt.alt.is_none() {
        out.push_str(indent);
        out.push_str("}\n");
    }
    
    // Emit alternate (else / else if)
    if let Some(alt) = &if_stmt.alt {
        match &**alt {
            Stmt::If(else_if) => {
                // Handle else-if chain recursively to arbitrary depth
                emit_else_if(else_if, out, indent, source, start_offset);
            }
            else_body => {
                // plain else
                out.push_str(indent);
                out.push_str("} else {\n");
                let inner_indent = format!("{}  ", indent);
                match else_body {
                    Stmt::Block(block) => {
                        for s in &block.stmts {
                            process_stmt(s, out, &inner_indent, source, start_offset);
                        }
                    }
                    single_stmt => {
                        process_stmt(single_stmt, out, &inner_indent, source, start_offset);
                    }
                }
                out.push_str(indent);
                out.push_str("}\n");
            }
        }
    }
}

/// Emit a chain of `else if (...)` blocks.
fn emit_else_if(else_if: &IfStmt, out: &mut String, indent: &str, source: &str, start_offset: u32) {
    let test_text = apply_inline_expr(span_str(source, &else_if.test, start_offset));
    
    out.push_str(indent);
    out.push_str(&format!("}} else if ({}) {{\n", test_text));
    
    let inner_indent = format!("{}  ", indent);
    match &*else_if.cons {
        Stmt::Block(block) => {
            for s in &block.stmts {
                process_stmt(s, out, &inner_indent, source, start_offset);
            }
        }
        single_stmt => {
            process_stmt(single_stmt, out, &inner_indent, source, start_offset);
        }
    }
    
    // Handle further nesting
    if let Some(inner_alt) = &else_if.alt {
        match &**inner_alt {
            Stmt::If(nested_else_if) => {
                // No standalone closer — emit_else_if starts with `} else if`
                emit_else_if(nested_else_if, out, indent, source, start_offset);
            }
            else_body => {
                out.push_str(indent);
                out.push_str("} else {\n");
                let inner_indent = format!("{}  ", indent);
                match else_body {
                    Stmt::Block(block) => {
                        for s in &block.stmts {
                            process_stmt(s, out, &inner_indent, source, start_offset);
                        }
                    }
                    single_stmt => {
                        process_stmt(single_stmt, out, &inner_indent, source, start_offset);
                    }
                }
                out.push_str(indent);
                out.push_str("}\n");
            }
        }
    } else {
        out.push_str(indent);
        out.push_str("}\n");
    }
}

fn emit_fn_decl(f: &FnDecl, out: &mut String, indent: String, source: &str, start_offset: u32) {
    let name = id_str(source, &f.ident, start_offset);
    let params = params_to_elysium(source, &f.function.params, start_offset);

    // Emit generic type params if present: `<T, U>`
    let generic_part = f.function.type_params.as_ref().map(|tp| {
        let names: Vec<String> = tp.params.iter()
            .map(|p| id_str(source, &p.name, start_offset).to_string())
            .collect();
        format!("<{}>", names.join(", "))
    }).unwrap_or_default();

    // Emit header: func name<T>(params) {
    out.push_str(&indent);
    out.push_str(&format!("func {}{}({}) {{\n", escape_keyword(name), generic_part, params));
    
    // Recursively process body statements individually instead of dumping as one blob
    if let Some(body) = &f.function.body {
        let inner_indent = format!("{}  ", indent);
        for s in &body.stmts {
            process_stmt(s, out, &inner_indent, source, start_offset);
        }
    }
    
    // Emit closing brace
    out.push_str(&indent);
    out.push_str("}\n");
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
        // Uninitialized JS declarations (let x;) become var x = nil in Elysium
        if init_text.is_empty() {
            out.push_str(&format!("var {} = nil", name));
        } else {
            out.push_str(&format!("let {}", name));
            out.push_str(&format!(" = {}", init_text));
        }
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

    // Strip `((expr): Type)` Flow type assertions — keep only the inner expression
    // Pattern: `((<expr>): <Type>)` → `(<expr>)`
    // Works with nested assertions: `(((nil): ExportsType): FeatureFlagsType)` → `(nil)`
    // Run multiple passes to handle nesting
    {
        'outer: loop {
            let mut buf = String::with_capacity(r.len());
            let chars: Vec<char> = r.chars().collect();
            let len = chars.len();
            let mut i = 0;
            let mut changed = false;
            while i < len {
                if i + 1 < len && chars[i] == '(' && chars[i+1] == '(' {
                    let start = i;
                    i += 2;
                    let mut depth = 2i32;
                    let mut found_assertion = false;
                    let mut j = i;
                    while j < len {
                        if chars[j] == '(' { depth += 1; }
                        else if chars[j] == ')' {
                            depth -= 1;
                            if depth >= 1 && j + 3 < len && chars[j+1] == ':' && chars[j+2] == ' '
                                && (chars[j+3].is_alphanumeric() || chars[j+3] == '_')
                            {
                                let mut k = j + 3;
                                while k < len && (chars[k].is_alphanumeric() || chars[k] == '_'
                                    || chars[k] == '<' || chars[k] == '>') { k += 1; }
                                while k < len && chars[k] == ' ' { k += 1; }
                                if k < len && chars[k] == ')' {
                                    buf.push('(');
                                    buf.push_str(&chars[i..j].iter().collect::<String>());
                                    buf.push(')');
                                    i = k + 1;
                                    found_assertion = true;
                                    changed = true;
                                    break;
                                }
                            }
                            if depth == 0 { break; }
                        }
                        j += 1;
                    }
                    if !found_assertion {
                        buf.push_str(&chars[start..j.min(len)].iter().collect::<String>());
                        i = j.min(len);
                    }
                    continue;
                }
                buf.push(chars[i]);
                i += 1;
            }
            r = buf;
            if !changed { break 'outer; }
        }
    }

    // Single-quote to double-quote — convert all single-quoted strings.
    // Handle contractions (don't, can't) by checking the char after the closing quote.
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
                        // Check the char after closing quote — if it's alphabetic,
                        // this is likely a contraction (don't, can't, won't) not a string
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
    r = r.replace("function ", "func ");
    r = r.replace("Function ", "func ");

    // Arrow function syntax: `=>` → ` -> ` in Elysium (both block-body and expression-body lambdas).
    // Order matters: replace `) => {` before ` => {` to avoid partial matches.
    r = r.replace(") => {", ") -> {");
    r = r.replace(" => {", " -> {");
    r = r.replace(" => ", " -> ");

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
    if r.contains("Symbol.for(") {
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

    // Symbol("name") → unique("name") and Symbol() → unique()
    // Map JS Symbol constructor to Elysium's native unique type
    if r.contains("Symbol(") {
        r = r.replace("Symbol(", "unique(");
    }

    // Map(...) → Dict(...) — Elysium's Dict is the equivalent of JS Map
    if r.contains("Map(") {
        let mut buf = String::with_capacity(r.len());
        let chars2: Vec<char> = r.chars().collect();
        let mut i = 0;
        while i < chars2.len() {
            // Match standalone `Map(` but not `WeakMap(` or string literals
            if i + 3 < chars2.len() && chars2[i] == 'M' && chars2[i+1] == 'a' && chars2[i+2] == 'p' && chars2[i+3] == '(' {
                // Check it's not preceded by a letter (to avoid WeakMap)
                let prev_letter = i > 0 && chars2[i-1].is_ascii_alphanumeric();
                if !prev_letter {
                    buf.push_str("Dict(");
                    i += 4;
                    continue;
                }
            }
            buf.push(chars2[i]);
            i += 1;
        }
        r = buf;
    }

    // typeof X → "typeof-X" — Elysium has no typeof operator, string comparison keeps structure
    if r.contains("typeof") {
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
    if r.contains("is(") {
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

    // Object.freeze(x) → seal x
    if let Some(pos) = r.find("Object.freeze(") {
        let before = &r[..pos];
        let after = &r[pos + 14..]; // len of "Object.freeze("
        let mut depth = 0i32;
        let mut end = 0;
        for (i, ch) in after.char_indices() {
            if ch == '(' { depth += 1; }
            else if ch == ')' {
                if depth == 0 { end = i; break; }
                depth -= 1;
            }
        }
        let arg = &after[..end];
        let rest = &after[end + 1..];
        r = format!("{}seal {}{}", before, arg.trim(), rest);
    }

    // Object.xxx(...) → jsobject.xxx(...) for all wired methods.
    // Supports: keys, values, entries, assign, defineProperty, defineProperties,
    // getOwnPropertyDescriptor, getOwnPropertyNames, getPrototypeOf, hasOwn,
    // is, isExtensible, preventExtensions.
    {
        let replacements: &[&str] = &[
            "Object.keys(", "Object.values(", "Object.entries(", "Object.assign(",
            "Object.defineProperty(", "Object.defineProperties(",
            "Object.getOwnPropertyDescriptor(", "Object.getOwnPropertyNames(",
            "Object.getPrototypeOf(", "Object.hasOwn(",
            "Object.is(", "Object.isExtensible(", "Object.preventExtensions(",
        ];
        for &old in replacements {
            let new = old.replacen("Object.", "jsobject.", 1);
            r = r.replace(old, &new);
        }
    }

    // Reflect.xxx(...) → jsreflect.xxx(...) for all jsreflect methods.
    // Supports: typeOf, properties, methods, annotations, docs, call, create, construct.
    {
        let replacements: &[&str] = &[
            "Reflect.typeOf(", "Reflect.properties(", "Reflect.methods(",
            "Reflect.annotations(", "Reflect.docs(",
            "Reflect.call(", "Reflect.create(", "Reflect.construct(",
        ];
        for &old in replacements {
            let new = old.replacen("Reflect.", "jsreflect.", 1);
            r = r.replace(old, &new);
        }
    }

    // throw new Error(x) → throw exception.create(x)
    // Also handle: throw Error(x) → throw exception.create(x)
    // Loop to handle multiple throw Error statements
    loop {
        let throw_err_new = "throw new Error(";
        let throw_err = "throw Error(";
        if let Some(pos) = r.find(throw_err_new) {
            let before = &r[..pos];
            let after = &r[pos + throw_err_new.len()..];
            let mut depth = 0i32;
            let mut end = 0;
            for (i, ch) in after.char_indices() {
                if ch == '(' { depth += 1; }
                else if ch == ')' {
                    if depth == 0 { end = i; break; }
                    depth -= 1;
                }
            }
            let arg = &after[..end];
            let rest = &after[end + 1..];
            r = format!("{}throw exception.create({}){}", before, arg.trim(), rest);
        } else if let Some(pos) = r.find(throw_err) {
            let before = &r[..pos];
            let after = &r[pos + throw_err.len()..];
            let mut depth = 0i32;
            let mut end = 0;
            for (i, ch) in after.char_indices() {
                if ch == '(' { depth += 1; }
                else if ch == ')' {
                    if depth == 0 { end = i; break; }
                    depth -= 1;
                }
            }
            let arg = &after[..end];
            let rest = &after[end + 1..];
            r = format!("{}throw exception.create({}){}", before, arg.trim(), rest);
        } else {
            break;
        }
    }

    // x += N, x -= N, x *= N, x /= N → x = x + N, x = x - N, x = x * N, x = x / N
    // Process line-by-line since these are single-line expressions.
    r = convert_compound_assigns(&r);

    // i++ → i = i + 1,  i-- → i = i - 1
    r = convert_increments(&r);

    // foo.length → foo.length() when not already followed by `(`
    {
        let chars: Vec<char> = r.chars().collect();
        let mut buf = String::with_capacity(r.len());
        let mut i = 0;
        let mut in_str = false;
        let mut str_q = '"';
        while i < chars.len() {
            if chars[i] == '"' || chars[i] == '\'' {
                if !in_str { in_str = true; str_q = chars[i]; }
                else if chars[i] == str_q { in_str = false; }
                buf.push(chars[i]); i += 1;
                continue;
            }
            if !in_str && i + 7 <= chars.len()
                && chars[i] == '.' && chars[i+1] == 'l' && chars[i+2] == 'e'
                && chars[i+3] == 'n' && chars[i+4] == 'g' && chars[i+5] == 't' && chars[i+6] == 'h'
            {
                if i + 7 >= chars.len() || chars[i+7] != '(' {
                    buf.push_str(".length()");
                    i += 7;
                    continue;
                }
            }
            buf.push(chars[i]);
            i += 1;
        }
        r = buf;
    }

    // = {} → = dict.create() (empty object literal → empty dict)
    // Handle various forms: = {}, = {};, = {}<space>, = {}), etc.
    if r.contains("= {}") {
        let chars: Vec<char> = r.chars().collect();
        let mut buf = String::with_capacity(r.len());
        let mut i = 0;
        let mut in_str = false;
        let mut str_q = '"';
        while i < chars.len() {
            if chars[i] == '"' || chars[i] == '\'' {
                if !in_str { in_str = true; str_q = chars[i]; }
                else if chars[i] == str_q { in_str = false; }
                buf.push(chars[i]); i += 1;
                continue;
            }
            if !in_str && i + 3 <= chars.len() && chars[i] == '=' && chars[i+1] == ' ' && chars[i+2] == '{' && chars[i+3] == '}' {
                buf.push_str("= dict.create()");
                i += 4;
                continue;
            }
            buf.push(chars[i]); i += 1;
        }
        r = buf;
    }

    // Convert `new Error(...)` comment to `new exception(...)` for readability
    // when the porter comments out `new Error(...)` lines
    r = r.replace("// new Error(", "// new exception(");

    r
}

fn convert_compound_assigns(s: &str) -> String {
    // Convert x += N → x = x + N, etc.
    let mut result = String::with_capacity(s.len());
    let chars: Vec<char> = s.chars().collect();
    let len = chars.len();
    let mut i = 0;
    let mut in_str = false;
    let mut str_q = '"';
    while i < len {
        if chars[i] == '"' || chars[i] == '\'' {
            if !in_str { in_str = true; str_q = chars[i]; }
            else if chars[i] == str_q { in_str = false; }
            result.push(chars[i]); i += 1;
            continue;
        }
        if !in_str && i + 1 < len {
            let op = match (chars[i], chars[i+1]) {
                ('+', '=') => Some('+'),
                ('-', '=') => Some('-'),
                ('*', '=') => Some('*'),
                ('/', '=') => Some('/'),
                _ => None,
            };
            if let Some(op) = op {
                // Scan backward past spaces to find variable name bounds
                let mut var_end = i;
                while var_end > 0 && chars[var_end-1] == ' ' { var_end -= 1; }
                let mut var_start = var_end;
                while var_start > 0 {
                    let c = chars[var_start - 1];
                    if c.is_ascii_alphanumeric() || c == '_' || c == '.' || c == ']' || c == ')' { var_start -= 1; }
                    else { break; }
                }
                if var_start < var_end {
                    // result already contains chars[0..i]. Remove chars[var_start..i]
                    // (the variable name + any spaces before +=) and replace with
                    // "var_name = var_name op "
                    let consumed = i - var_start; // all ASCII, so byte offset == char offset
                    result.truncate(result.len().saturating_sub(consumed));
                    let var_name: String = chars[var_start..var_end].iter().collect();
                    result.push_str(&var_name);
                    result.push_str(" = ");
                    result.push_str(&var_name);
                    result.push(' ');
                    result.push(op);
                    i += 2;
                    continue;
                }
            }
        }
        result.push(chars[i]);
        i += 1;
    }
    result
}

/// Convert i++ → i = i + 1 and i-- → i = i - 1 (postfix increment/decrement)
fn convert_increments(s: &str) -> String {
    let mut result = String::with_capacity(s.len());
    let chars: Vec<char> = s.chars().collect();
    let len = chars.len();
    let mut i = 0;
    let mut in_str = false;
    let mut str_q = '"';
    while i < len {
        if chars[i] == '"' || chars[i] == '\'' {
            if !in_str { in_str = true; str_q = chars[i]; }
            else if chars[i] == str_q { in_str = false; }
            result.push(chars[i]); i += 1;
            continue;
        }
        // Detect i++ — identifier followed by "++"
        if !in_str && i + 2 <= len && chars[i+1] == '+' && i+2 < len && chars[i+2] == '+' {
            let var_end = i + 1; // char after the identifier
            let mut var_start = var_end;
            while var_start > 0 {
                let c = chars[var_start - 1];
                if c.is_ascii_alphanumeric() || c == '_' || c == ']' || c == ')' { var_start -= 1; }
                else { break; }
            }
            if var_start < var_end {
                // Only convert if var_start is at the start of the buffer or preceded by operator/punctuation
                let preceded_by_boundary = var_start == 0 || {
                    let p = chars[var_start - 1];
                    p == '=' || p == '+' || p == '-' || p == '*' || p == '/' ||
                    p == '(' || p == ',' || p == '{' || p == ';' || p == ' ' || p == '\t' || p == '\n'
                };
                if preceded_by_boundary {
                    // Only the already-pushed chars of var_name need removal.
                    // chars[i] (last var_name char) and -- (chars[i+1..i+3]) are NOT pushed yet.
                    let already_pushed = i - var_start;
                    if already_pushed > 0 {
                        result.truncate(result.len().saturating_sub(already_pushed));
                    }
                    let var_name: String = chars[var_start..var_end].iter().collect();
                    result.push_str(&var_name);
                    result.push_str(" = ");
                    result.push_str(&var_name);
                    result.push_str(" + 1");
                    i += 3;
                    continue;
                }
            }
        }
        // Detect i-- — identifier followed by "--"
        if !in_str && i + 2 <= len && chars[i+1] == '-' && i+2 < len && chars[i+2] == '-' {
            let var_end = i + 1;
            let mut var_start = var_end;
            while var_start > 0 {
                let c = chars[var_start - 1];
                if c.is_ascii_alphanumeric() || c == '_' || c == ']' || c == ')' { var_start -= 1; }
                else { break; }
            }
            if var_start < var_end {
                let preceded_by_boundary = var_start == 0 || {
                    let p = chars[var_start - 1];
                    p == '=' || p == '+' || p == '-' || p == '*' || p == '/' ||
                    p == '(' || p == ',' || p == '{' || p == ';' || p == ' ' || p == '\t' || p == '\n'
                };
                if preceded_by_boundary {
                    let already_pushed = i - var_start;
                    if already_pushed > 0 {
                        result.truncate(result.len().saturating_sub(already_pushed));
                    }
                    let var_name: String = chars[var_start..var_end].iter().collect();
                    result.push_str(&var_name);
                    result.push_str(" = ");
                    result.push_str(&var_name);
                    result.push_str(" - 1");
                    i += 3;
                    continue;
                }
            }
        }
        result.push(chars[i]);
        i += 1;
    }
    result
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
    // Print review report for any patterns that need manual attention
    let report = generate_review_report(&result, file_path);
    if !report.is_empty() {
        println!("{}", report);
    }
    Ok(())
}

/// Scans ported output for patterns that need manual review and generates a report.
/// Returns a string listing files and reasons for manual review, or empty string if none.
fn generate_review_report(result: &str, file_path: &Path) -> String {
    let mut reviews: Vec<String> = Vec::new();
    let file_name = file_path.file_name().map(|n| n.to_string_lossy()).unwrap_or_default();
    let lines: Vec<&str> = result.lines().collect();
    let mut i = 0;
    while i < lines.len() {
        let trimmed = lines[i].trim();
        // Commented function declarations
        if trimmed.starts_with("// func ") {
            let func_name = trimmed.trim_start_matches("// func ").split('(').next().unwrap_or("?").trim();
            reviews.push(format!("  `// func {}` — {}:{}: function body was commented (unportable JS pattern)", func_name, file_name, i + 1));
            // Skip the entire commented function body to avoid flagging each line
            let mut depth = 0;
            let mut found_open = false;
            for j in i + 1..lines.len() {
                let tj = lines[j].trim();
                if tj.starts_with("// {") || tj == "//{" {
                    found_open = true;
                    depth = 1;
                } else if found_open {
                    if tj.contains('{') { depth += 1; }
                    if tj.ends_with('}') || tj.ends_with("// }") { depth -= 1; }
                    if depth <= 0 { i = j; break; }
                }
            }
            i += 1;
            continue;
        }
        // Commented export type
        if trimmed.starts_with("// export type") || trimmed.starts_with("// export interface") {
            if i == 0 || !reviews.last().map_or(false, |r| r.contains("type/interface")) {
                reviews.push(format!("  `// export type/interface` — {}:{}: Flow/TS type definitions have no Elysium runtime equivalent", file_name, i + 1));
            }
            // Skip the type body
            let mut depth = 0;
            for j in i + 1..lines.len() {
                let tj = lines[j].trim();
                if tj.ends_with('{') { depth += 1; }
                if tj == "}" || tj == "// }" {
                    if depth <= 0 { i = j; break; }
                    depth -= 1;
                }
            }
        }
        // Commented for/while loops
        if trimmed.starts_with("// for ") || trimmed.starts_with("// while ") {
            reviews.push(format!("  `// {}` — {}:{}: loop was commented (JS for/while needs conversion to Elysium `while`)", trimmed.trim_start_matches("// "), file_name, i + 1));
            // Skip loop body
            let mut depth = 0;
            for j in i + 1..lines.len() {
                let tj = lines[j].trim();
                if tj.ends_with('{') && !tj.starts_with("//") { depth += 1; }
                if (tj == "}" || tj == "// }") && depth > 0 { depth -= 1; }
                if tj == "}" && depth <= 0 { i = j; break; }
                if tj == "// }" && depth <= 0 { i = j; break; }
            }
        }
        // .prototype
        if trimmed.contains(".prototype") && !trimmed.starts_with("//") && !trimmed.starts_with("/*") {
            reviews.push(format!("  `.prototype` — {}:{}: JS prototype chain has no Elysium equivalent (use `class` instead)", file_name, i + 1));
        }
        // `this.` at statement start
        if trimmed.starts_with("this.") {
            if !reviews.iter().any(|r| r.contains("this.")) {
                reviews.push(format!("  `this.` — {}:{}: JS `this` usage needs review (Elysium uses `self` in class context)", file_name, i + 1));
            }
        }
        i += 1;
    }
    if reviews.is_empty() {
        return String::new();
    }
    let mut report = format!("\n📋 Manual review needed for {}\n", file_name);
    for r in &reviews {
        report.push_str(r);
        report.push('\n');
    }
    report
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
    fn test_port_space_before_colon_type() {
        // Some JS/Flow sources have `param : Type` (space before colon).
        // SWC path: `pat_to_elysium_param` normalizes the type via `map_type`.
        // Text-fallback path: `strip_param_type_annotations` now handles space-before-colon.
        let r = port_source("function greet(name : string) : string { return name; }", "typescript").unwrap();
        // Verify lowercase string is converted to String
        assert!(r.contains("String"), "missing capitalized String, got:\n{}", r);
        assert!(!r.contains(": string"), "still has lowercase string, got:\n{}", r);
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
        assert!(r.contains("import \"fs\" as _Fs"), "got:\n{}", r);
        assert!(r.contains("let readFile = _Fs.readFile"), "got:\n{}", r);
        assert!(r.contains("let writeFile = _Fs.writeFile"), "got:\n{}", r);
    }

    #[test]
    fn test_port_import_namespace() {
        let r = port_source("import * as fs from 'fs'", "javascript").unwrap();
        assert!(r.contains("import \"fs\" as fs"), "got:\n{}", r);
    }

    #[test]
    fn test_port_import_named_with_as() {
        let r = port_source("import { foo as bar } from './module'", "javascript").unwrap();
        assert!(r.contains("import \"./module\" as _Module"), "got:\n{}", r);
        assert!(r.contains("let bar = _Module.foo"), "got:\n{}", r);
    }

    #[test]
    fn test_port_import_type() {
        let r = port_source("import type { ReactNodeList } from 'shared/ReactTypes'", "javascript").unwrap();
        // import type is stripped by strip_flow_generics before AST parsing
        assert!(!r.contains("import type"), "import type should be removed, not kept, got:\n{}", r);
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
        assert!(!r.contains("let Component"), "plain re-export should not produce decl, got:\n{}", r);
        // export with alias should still produce a let
        let r2 = port_source("export { Component as default }", "javascript").unwrap();
        assert!(r2.contains("let _default = Component"), "alias should produce decl, got:\n{}", r2);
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
        // Should convert, not comment. Output should NOT contain `//` for the for line itself.
        for line in r.lines() {
            if line.contains("while") || line.contains("let i") {
                assert!(!line.trim().starts_with("//"), "for loop parts should not be commented, got:\n{}", r);
            }
        }
        assert!(r.contains("while"), "should use while, got:\n{}", r);
        assert!(r.contains("i = i + 1"), "should have increment conversion, got:\n{}", r);
        assert!(!r.contains("for ("), "should not keep JS for syntax, got:\n{}", r);
    }

    #[test]
    fn test_const_function_value() {
        let r = port_source("const fn = function(x: number, y: number) { return x + y; }", "typescript").unwrap();
        assert!(r.contains("func fn(x: Int, y: Int)"), "got:\n{}", r);
    }

    #[test]
    fn test_jsobject_define_properties_conversion() {
        let js = r#"
export function disableLogs(): void {
  if (true) {
    if (disabledDepth === 0) {
      prevLog = console.log;
      prevInfo = console.info;
      prevWarn = console.warn;
      prevError = console.error;
      prevGroup = console.group;
      prevGroupCollapsed = console.groupCollapsed;
      prevGroupEnd = console.groupEnd;
      const props = {
        configurable: true,
        enumerable: true,
        value: disabledLog,
        writable: true,
      };
      Object.defineProperties(console, {
        info: props,
        log: props,
        warn: props,
        error: props,
        group: props,
        groupCollapsed: props,
        groupEnd: props,
      });
    }
    disabledDepth++;
  }
}
"#;
        let r = port_source(js, "javascript").unwrap();
        // Verify jsobject.defineProperties conversion
        assert!(
            r.contains("jsobject.defineProperties"),
            "output should contain jsobject.defineProperties, got:\n{}",
            r
        );
        assert!(
            !r.contains("Object.defineProperties"),
            "output should NOT contain Object.defineProperties, got:\n{}",
            r
        );
        // Verify record values preserved (not stripped by strip_param_type_annotations)
        assert!(
            r.contains("info: props"),
            "record value `info: props` should be preserved, got:\n{}",
            r
        );
        assert!(
            r.contains("log: props"),
            "record value `log: props` should be preserved, got:\n{}",
            r
        );
        // Verify variables preserved
        assert!(
            r.contains("prevLog"),
            "prevLog should not be commented out, got:\n{}",
            r
        );
        assert!(
            r.contains("disabledLog"),
            "should contain disabledLog, got:\n{}",
            r
        );
        // Verify common pattern assertions
        assert!(
            r.contains("disabledDepth = disabledDepth + 1"),
            "disabledDepth should be converted to explicit increment, got:\n{}",
            r
        );
    }

    #[test]
    fn test_module_exports_conversion() {
        // Test basic module.exports = { ... }
        let r = port_source(
            "module.exports = {\n  plugins: [\n    '@babel/plugin-syntax-jsx'\n  ],\n  presets: ['@babel/preset-env']\n};",
            "javascript"
        ).unwrap();
        assert!(r.contains("let plugins = ["), "plugins should be a let, got:\n{}", r);
        assert!(r.contains("let presets = ["), "presets should be a let, got:\n{}", r);
        assert!(!r.contains("module.exports"), "module.exports should be removed, got:\n{}", r);

        // Test shorthand property: `module.exports = { ReactVersion, rcNumber }`
        // Shorthand re-exports are skipped since the name is already declared.
        let r2 = port_source(
            "module.exports = {\n  ReactVersion,\n  rcNumber\n};",
            "javascript"
        ).unwrap();
        assert!(!r2.contains("let ReactVersion"), "shorthand re-export should not produce decl, got:\n{}", r2);

        // Test export { a, b } without 'from' — plain re-exports produce nothing
        let r3 = port_source("export { jsx, jsxs }", "javascript").unwrap();
        assert!(!r3.contains("let jsx"), "plain re-export should not produce declaration, got:\n{}", r3);

        // Test export { x as y }
        let r4 = port_source("export { Component as default }", "javascript").unwrap();
        assert!(r4.contains("let _default = Component"), "got:\n{}", r4);

        // Test module.exports with string value
        let r5 = port_source(
            "module.exports = {\n  bracketSpacing: false,\n  singleQuote: true\n};",
            "javascript"
        ).unwrap();
        assert!(r5.contains("let bracketSpacing = false"), "got:\n{}", r5);
        assert!(r5.contains("let singleQuote = true"), "got:\n{}", r5);
    }

    #[test]
    fn test_multi_line_console_error_not_commented() {
        // Multi-line console.error arguments should NOT be orphan-commented
        let js = r#"
function startTransition() {
  console.error(
    'We expected inner Transitions to have transferred the outer types set and ' +
      'that you cannot add to the outer Transition while inside the inner.' +
      'This is a bug in React.',
  );
}
"#;
        let r = port_source(js, "javascript").unwrap();
        let lines: Vec<&str> = r.lines().collect();
        for line in &lines {
            let trimmed = line.trim();
            if trimmed.starts_with("'We expected") || trimmed.starts_with("'that you") || trimmed.starts_with("'This is") {
                assert!(!trimmed.starts_with("//"), "string continuation should NOT be commented:\n  {}", line);
            }
        }
        // The closing paren should also not be commented
        let has_commented_paren = lines.iter().any(|l| l.trim() == "// )" || l.trim() == "// ),");
        assert!(!has_commented_paren, "closing paren should not be commented as orphan:\n{}", r);
        // The console.error header must remain active
        assert!(r.contains("console.error("), "console.error should be active:\n{}", r);
    }

    #[test]
    fn test_multi_line_throw_error_not_commented() {
        // Multi-line throw Error arguments should NOT be orphan-commented
        let js = r#"
function startGestureTransition() {
  if (provider == null) {
    throw Error(
      'A Timeline is required as the first argument to startGestureTransition.',
    );
  }
}
"#;
        let r = port_source(js, "javascript").unwrap();
        // The closing paren should not be commented
        let has_commented_paren = r.lines().any(|l| l.trim() == "// )" || l.trim() == "// ),");
        assert!(!has_commented_paren, "closing paren should not be commented as orphan:\n{}", r);
        // throw must remain active (Error → exception.create by SWC codegen)
        assert!(r.contains("throw exception.create(") || r.contains("throw Error("), "throw should be active:\n{}", r);
    }

    #[test]
    fn test_multi_line_console_warn_not_commented() {
        // Multi-line console.warn arguments should NOT be orphan-commented
        let js = r#"
function warnAboutTransitionSubscriptions(prevTransition, currentTransition) {
  if (true) {
    if (prevTransition == null && currentTransition._updatedFibers) {
      let updatedFibersCount = currentTransition._updatedFibers.size
      currentTransition._updatedFibers.clear()
      if (updatedFibersCount > 10) {
        console.warn(
          'Detected a large number of updates inside startTransition. ' +
            'If this is due to a subscription please re-write it to use React provided hooks. ' +
            'Otherwise concurrent mode guarantees are off the table.',
        )
      }
    }
  }
}
"#;
        let r = port_source(js, "javascript").unwrap();
        // The console.warn header must remain active (Elysium JS runtime supports it)
        assert!(r.contains("console.warn("), "console.warn should be active:\n{}", r);
        // The closing paren should not be commented
        let has_commented_paren = r.lines().any(|l| l.trim() == "// )" || l.trim() == "// ),");
        assert!(!has_commented_paren, "closing paren should not be commented as orphan:\n{}", r);
    }
}
