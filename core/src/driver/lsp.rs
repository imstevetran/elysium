//! `elysium lsp`: a language server, so an editor shows Elysium's problems
//! as you type. It speaks the Language Server Protocol over its input and
//! output (as VS Code, Neovim, Helix, Zed and others do): each open file is
//! checked as it is in the editor, saved or not, with the files it imports,
//! and every problem the checker finds is marked where it is. It also
//! completes names (a module's functions after `game.`), goes to where a
//! function, class, enum, component or top-level `let` is declared, and
//! shows a function's signature and `///` summary on hover.

use std::collections::{HashMap, HashSet};
use std::io::{BufRead, Write};
use std::path::{Path, PathBuf};

use serde_json::{json, Value};

use super::source::set_open;
use crate::error::{sources, CompileError};

/// Serve on stdin and stdout until the editor says to exit.
pub fn serve() -> crate::error::Result<()> {
    let out = protocol_out();
    let mut server = Server { out, open: HashMap::new(), marked: HashSet::new(), known: HashMap::new() };
    let stdin = std::io::stdin();
    let mut input = stdin.lock();
    while let Some(message) = read_message(&mut input) {
        if !server.handle(message) {
            break;
        }
    }
    Ok(())
}

/// Where protocol messages go. Anything the compiler prints while checking
/// would break them, so on Unix stdout itself is pointed at stderr and the
/// messages go to a copy of the real stdout.
fn protocol_out() -> Box<dyn Write> {
    #[cfg(unix)]
    {
        use std::os::fd::FromRawFd;
        // SAFETY: dup and dup2 on the process's own standard descriptors;
        // the copy is owned by the File from here on.
        unsafe {
            let copy = libc::dup(1);
            if copy >= 0 && libc::dup2(2, 1) >= 0 {
                return Box::new(std::fs::File::from_raw_fd(copy));
            }
        }
    }
    Box::new(std::io::stdout())
}

/// One message: `Content-Length: n` headers, a blank line, n bytes of JSON.
fn read_message(input: &mut impl BufRead) -> Option<Value> {
    let mut length = None;
    loop {
        let mut line = String::new();
        if input.read_line(&mut line).ok()? == 0 {
            return None;
        }
        let line = line.trim_end();
        if line.is_empty() {
            break;
        }
        if let Some(n) = line.strip_prefix("Content-Length:") {
            length = n.trim().parse::<usize>().ok();
        }
    }
    let mut body = vec![0u8; length?];
    input.read_exact(&mut body).ok()?;
    serde_json::from_slice(&body).ok()
}

struct Server {
    out: Box<dyn Write>,
    /// Open files: their path and the editor's name for them (its URI).
    open: HashMap<PathBuf, String>,
    /// Files marked with problems last time, to clear when they're fixed.
    marked: HashSet<String>,
    /// Each file's declarations the last time it parsed.
    known: HashMap<PathBuf, Vec<Decl>>,
}

/// Something a program declares at the top: where, what kind, its
/// signature and its `///` summary.
#[derive(Clone)]
struct Decl {
    name: String,
    /// The protocol's completion kind: 3 function, 7 class, 13 enum, 6 variable.
    kind: u8,
    span: crate::error::SourceSpan,
    detail: String,
    doc: Option<String>,
}

fn declared(program: &crate::ast::Program) -> Vec<Decl> {
    use crate::ast::{Item, Stmt};
    let mut out: Vec<Decl> = Vec::new();
    fn push(out: &mut Vec<Decl>, name: &str, kind: u8, span: &crate::error::SourceSpan, detail: String, doc: Option<String>) {
        if !name.starts_with("__") && !out.iter().any(|d| d.name == name) {
            let doc = doc.or_else(|| doc_above(span));
            out.push(Decl { name: name.to_string(), kind, span: span.clone(), detail, doc });
        }
    }
    for item in &program.items {
        let span = item.span.clone();
        let out = &mut out;
        let mut add = |name: &str, kind: u8, detail: String, doc: Option<String>| push(out, name, kind, &span, detail, doc);
        match &item.value {
            Item::Function(f) if crate::ast::is_module_main(&f.name) => {
                if f.name == "main" {
                    add("main", 3, "func main()".into(), f.doc_comment.clone());
                }
                // A file's top-level lets live in its main.
                for s in &f.body.statements {
                    if let Stmt::Let(l) = &s.value {
                        if l.value.name != "_" {
                            let ty = l.value.type_ann.as_ref().map(|t| format!(": {}", type_text(t))).unwrap_or_default();
                            push(out, &l.value.name, 6, &s.span, format!("{}{}", l.value.name, ty), None);
                        }
                    }
                }
            }
            Item::Function(f) => add(&f.name, 3, signature(f), f.doc_comment.clone()),
            Item::Class(c) if c.implements.is_empty() => add(&c.name, 7, format!("class {}", c.name), c.doc_comment.clone()),
            Item::Class(c) => add(&c.name, 7, format!("class {}: {}", c.name, c.implements.join(", ")), c.doc_comment.clone()),
            Item::Interface(i) => {
                let methods: Vec<String> = i.methods.iter().map(signature).collect();
                add(&i.name, 8, format!("interface {} {{\n    {}\n}}", i.name, methods.join("\n    ")), i.doc_comment.clone());
            }
            Item::Enum(e) => {
                let cases: Vec<&str> = e.variants.iter().map(|v| v.name.as_str()).collect();
                add(&e.name, 13, format!("enum {} {{ {} }}", e.name, cases.join(", ")), e.doc_comment.clone());
                for v in &e.variants {
                    add(&v.name, 20, format!("{}.{}", e.name, v.name), None);
                }
            }
            Item::Component(c) => add(&c.name, 7, format!("component {}", c.name), None),
            Item::TypeAlias(t) => add(&t.name, 7, format!("typealias {} = {}", t.name, type_text(&t.type_expr)), None),
            _ => {}
        }
    }
    out
}

/// The `///` lines just above a declaration (the parser doesn't keep them).
fn doc_above(span: &crate::error::SourceSpan) -> Option<String> {
    let (_, text) = sources::file(span.file)?;
    let before = &text[..span.offset.min(text.len())];
    let mut lines: Vec<&str> = Vec::new();
    // The declaration's own line up to it, then the lines above.
    for line in before.lines().rev().skip(if before.ends_with('\n') { 0 } else { 1 }) {
        match line.trim().strip_prefix("///") {
            Some(doc) => lines.push(doc.trim()),
            None => break,
        }
    }
    lines.reverse();
    (!lines.is_empty()).then(|| lines.join("\n"))
}

fn signature(f: &crate::ast::Function) -> String {
    let params: Vec<String> = f
        .params
        .iter()
        .map(|p| format!("{}{}{}", if p.is_rest { "..." } else { "" }, p.name, p.type_ann.as_ref().map(|t| format!(": {}", type_text(t))).unwrap_or_default()))
        .collect();
    let ret = f.return_type.as_ref().map(|t| format!(" -> {}", type_text(t))).unwrap_or_default();
    format!("{}func {}({}){}", if f.is_async { "async " } else { "" }, f.name, params.join(", "), ret)
}

fn type_text(t: &crate::ast::TypeExpr) -> String {
    use crate::ast::TypeExpr::*;
    let list = |ts: &[crate::ast::TypeExpr]| ts.iter().map(type_text).collect::<Vec<_>>().join(", ");
    match t {
        Named(n) => n.clone(),
        Generic(n, args) => format!("{}<{}>", n, list(args)),
        Array(t) => format!("[{}]", type_text(t)),
        Option(t) => format!("{}?", type_text(t)),
        Result(a, b) => format!("Result<{}, {}>", type_text(a), type_text(b)),
        Union(ts) => ts.iter().map(type_text).collect::<Vec<_>>().join(" | "),
        Function(ps, r, throws) => format!("({}){} -> {}", list(ps), if *throws { " throws" } else { "" }, type_text(r)),
        Tuple(ts) => format!("({})", list(ts)),
        Record(fs) => format!("{{{}}}", fs.iter().map(|(k, t)| format!("\"{}\": {}", k, type_text(t))).collect::<Vec<_>>().join(", ")),
        Infer => "_".into(),
    }
}

/// The word at a place in the text, and the name before its dot if it
/// has one (`game.ci|` is ("game", "ci")).
fn word_at(text: &str, line: usize, character: usize) -> (Option<String>, String) {
    let Some(code) = text.lines().nth(line) else { return (None, String::new()) };
    let units: Vec<u16> = code.encode_utf16().collect();
    let upto = String::from_utf16_lossy(&units[..character.min(units.len())]);
    let after = String::from_utf16_lossy(&units[character.min(units.len())..]);
    let is_word = |c: char| c.is_alphanumeric() || c == '_';
    let start: String = upto.chars().rev().take_while(|c| is_word(*c)).collect::<Vec<_>>().into_iter().rev().collect();
    let end: String = after.chars().take_while(|c| is_word(*c)).collect();
    let before = &upto[..upto.len() - start.len()];
    let qualifier = before.strip_suffix('.').map(|b| b.chars().rev().take_while(|c| is_word(*c)).collect::<Vec<_>>().into_iter().rev().collect::<String>()).filter(|q| !q.is_empty());
    (qualifier, format!("{}{}", start, end))
}

const KEYWORDS: &[&str] = &[
    "func", "let", "var", "if", "else", "for", "in", "while", "return", "match", "case", "class", "enum", "component", "state", "render", "import", "as",
    "async", "await", "try", "catch", "finally", "throw", "throws", "spec", "it", "expect", "describe", "only", "true", "false", "nil", "self", "spawn",
    "parallel", "typealias", "break", "continue", "ok", "err",
];

fn completions(qualifier: Option<&str>, decls: &[Decl]) -> Value {
    let mut items = Vec::new();
    match qualifier {
        // After `module.`: that module's functions, with their signatures.
        Some(m) if crate::middle::stdlib::is_module(m) => {
            for (module, function, sig) in crate::middle::stdlib::all() {
                if module == m {
                    items.push(json!({"label": function, "kind": 3, "detail": format!("{}.{}{}", module, function, sig)}));
                }
            }
        }
        // After an enum's name: its cases.
        Some(q) => {
            for d in decls {
                if d.kind == 20 && d.detail.starts_with(&format!("{}.", q)) {
                    items.push(json!({"label": d.name, "kind": 20, "detail": d.detail}));
                }
            }
        }
        None => {
            for d in decls {
                let mut item = json!({"label": d.name, "kind": d.kind, "detail": d.detail});
                if let Some(doc) = &d.doc {
                    item["documentation"] = json!(doc);
                }
                items.push(item);
            }
            let mut modules: Vec<&str> = crate::middle::stdlib::all().map(|(m, _, _)| m).collect();
            modules.dedup();
            for m in modules.iter().copied().collect::<std::collections::BTreeSet<_>>() {
                items.push(json!({"label": m, "kind": 9, "detail": format!("the {} module", m)}));
            }
            for k in KEYWORDS {
                items.push(json!({"label": k, "kind": 14}));
            }
        }
    }
    json!({"isIncomplete": false, "items": items})
}

fn hover(qualifier: Option<&str>, word: &str, decls: &[Decl]) -> Value {
    let shown = match qualifier {
        Some(m) => crate::middle::stdlib::all().find(|(module, function, _)| *module == m && *function == word).map(|(module, function, sig)| (format!("{}.{}{}", module, function, sig), None)),
        None => decls.iter().find(|d| d.name == word).map(|d| (d.detail.clone(), d.doc.clone())),
    };
    match shown {
        Some((code, doc)) => {
            let mut text = format!("```elysium\n{}\n```", code);
            if let Some(doc) = doc {
                text.push_str(&format!("\n\n{}", doc.trim().trim_start_matches("Summary:").trim()));
            }
            json!({"contents": {"kind": "markdown", "value": text}})
        }
        None => Value::Null,
    }
}

impl Server {
    fn send(&mut self, message: Value) {
        let body = message.to_string();
        let _ = write!(self.out, "Content-Length: {}\r\n\r\n{}", body.len(), body);
        let _ = self.out.flush();
    }

    fn reply(&mut self, id: &Value, result: Value) {
        self.send(json!({"jsonrpc": "2.0", "id": id, "result": result}));
    }

    /// Handle one message; false once the editor says to exit.
    fn handle(&mut self, m: Value) -> bool {
        let method = m["method"].as_str().unwrap_or("");
        let id = m.get("id").cloned();
        let params = &m["params"];
        match method {
            "initialize" => {
                let result = json!({
                    "capabilities": {
                        // The whole text on every change.
                        "textDocumentSync": {"openClose": true, "change": 1, "save": true},
                        "completionProvider": {"triggerCharacters": ["."]},
                        "definitionProvider": true,
                        "hoverProvider": true,
                        "documentFormattingProvider": true,
                    },
                    "serverInfo": {"name": "elysium", "version": env!("CARGO_PKG_VERSION")},
                });
                self.reply(id.as_ref().unwrap_or(&Value::Null), result);
            }
            "textDocument/didOpen" => {
                let doc = &params["textDocument"];
                self.opened(doc["uri"].as_str().unwrap_or(""), doc["text"].as_str().unwrap_or(""));
            }
            "textDocument/didChange" => {
                let uri = params["textDocument"]["uri"].as_str().unwrap_or("");
                // Full sync: the last change is the whole text.
                if let Some(text) = params["contentChanges"].as_array().and_then(|c| c.last()).and_then(|c| c["text"].as_str()) {
                    self.opened(uri, text);
                }
            }
            "textDocument/didSave" => self.check_all(),
            "textDocument/didClose" => {
                let path = to_path(params["textDocument"]["uri"].as_str().unwrap_or(""));
                set_open(&path, None);
                self.open.remove(&path);
                self.check_all();
            }
            "textDocument/completion" | "textDocument/definition" | "textDocument/hover" => {
                let path = to_path(params["textDocument"]["uri"].as_str().unwrap_or(""));
                let (line, character) = (params["position"]["line"].as_u64().unwrap_or(0) as usize, params["position"]["character"].as_u64().unwrap_or(0) as usize);
                let text = super::source::read_source(&path).unwrap_or_default();
                let (qualifier, word) = word_at(&text, line, character);
                let decls = self.declarations(&path, &text, line);
                let result = match method {
                    "textDocument/completion" => completions(qualifier.as_deref(), &decls),
                    "textDocument/definition" => self.definition(qualifier.as_deref(), &word, &decls, &path),
                    _ => hover(qualifier.as_deref(), &word, &decls),
                };
                self.reply(id.as_ref().unwrap_or(&Value::Null), result);
            }
            "textDocument/formatting" => {
                let path = to_path(params["textDocument"]["uri"].as_str().unwrap_or(""));
                let text = super::source::read_source(&path).unwrap_or_default();
                let markup = path.extension().is_some_and(|e| e == "elyx");
                // One edit: the whole text, when formatting changes it.
                let result = match crate::formatter::format(&text, markup) {
                    Ok(done) if done != text => {
                        // From the start to past the last line: all of it.
                        let (line, _) = position(&text, text.len());
                        json!([{"range": {"start": {"line": 0, "character": 0}, "end": {"line": line + 1, "character": 0}}, "newText": done}])
                    }
                    _ => json!([]),
                };
                self.reply(id.as_ref().unwrap_or(&Value::Null), result);
            }
            "shutdown" => {
                self.reply(id.as_ref().unwrap_or(&Value::Null), Value::Null);
            }
            "exit" => return false,
            _ => {
                // A request this server doesn't answer: say so, as the
                // protocol asks. Notifications it doesn't know are dropped.
                if let Some(id) = id {
                    if !method.is_empty() {
                        self.send(json!({"jsonrpc": "2.0", "id": id, "error": {"code": -32601, "message": format!("{} isn't supported", method)}}));
                    }
                }
            }
        }
        true
    }

    fn opened(&mut self, uri: &str, text: &str) {
        let path = to_path(uri);
        set_open(&path, Some(text.to_string()));
        self.open.insert(path, uri.to_string());
        self.check_all();
    }

    /// Check every open file (one may import another) and mark each file's
    /// problems, clearing the files that have none now.
    fn check_all(&mut self) {
        let mut found: HashMap<String, Vec<Value>> = HashMap::new();
        let files: Vec<(PathBuf, String)> = self.open.iter().map(|(p, u)| (p.clone(), u.clone())).collect();
        for (path, uri) in &files {
            found.entry(uri.clone()).or_default();
            if !is_source(path) {
                continue;
            }
            let env = super::resolve_env_alias(path, "local");
            // A bug in the compiler must not stop the server.
            let problems = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| super::diagnose(path, &env)))
                .unwrap_or_else(|_| vec![CompileError::new("the checker stopped on this file (a bug in Elysium)")]);
            for e in problems {
                let (at_uri, range) = self.place(&e, path, uri);
                let mut message = e.message.clone();
                if let Some(help) = &e.help {
                    message = format!("{}\n{}", message, help);
                }
                let mark = json!({"range": range, "severity": 1, "source": "elysium", "message": message});
                let list = found.entry(at_uri).or_default();
                if !list.contains(&mark) {
                    list.push(mark);
                }
            }
        }
        let before: Vec<String> = self.marked.drain().collect();
        for uri in before {
            found.entry(uri).or_default();
        }
        for (uri, marks) in found {
            if !marks.is_empty() {
                self.marked.insert(uri.clone());
            }
            self.send(json!({"jsonrpc": "2.0", "method": "textDocument/publishDiagnostics", "params": {"uri": uri, "diagnostics": marks}}));
        }
    }

    /// What `path` declares, and the files it imports. A file that doesn't
    /// parse because of the line being typed (`game.`) is read without that
    /// line; failing that, what it declared the last time it parsed.
    fn declarations(&mut self, path: &Path, text: &str, line: usize) -> Vec<Decl> {
        let parse = || {
            std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| -> crate::error::Result<crate::ast::Program> {
                if super::source::has_imports(&path.to_path_buf())? {
                    Ok(super::imports::load_with_imports(&path.to_path_buf())?.1)
                } else {
                    crate::elyx::parse_file(path, &super::source::read_source(&path.to_path_buf())?)
                }
            }))
            .map_err(|_| "the parser stopped".to_string())
            .and_then(|r| r.map_err(|e| e.message))
        };
        let program = parse().or_else(|_| {
            let without: Vec<&str> = text.lines().enumerate().map(|(i, l)| if i == line { "" } else { l }).collect();
            set_open(path, Some(without.join("\n") + "\n"));
            let program = parse();
            set_open(path, Some(text.to_string()));
            program
        });
        // Why there are no names at all, for the editor's log of the server.
        if let Err(why) = &program {
            if !self.known.contains_key(path) {
                eprintln!("elysium lsp: {} doesn't parse yet, so it has no names to offer: {}", path.display(), why);
            }
        }
        let program = program.ok();
        match program {
            Some(program) => {
                let decls = declared(&program);
                self.known.insert(path.to_path_buf(), decls.clone());
                decls
            }
            None => self.known.get(path).cloned().unwrap_or_default(),
        }
    }

    fn definition(&self, qualifier: Option<&str>, word: &str, decls: &[Decl], path: &Path) -> Value {
        if qualifier.is_some() || word.is_empty() {
            return Value::Null;
        }
        let Some(d) = decls.iter().find(|d| d.name == word) else { return Value::Null };
        let Some((file, text)) = sources::file(d.span.file) else { return Value::Null };
        let file = plain(file.canonicalize().unwrap_or(file));
        let uri = self.open.get(&file).cloned().unwrap_or_else(|| to_uri(&file));
        let _ = path;
        let (line, character) = position(&text, d.span.offset);
        json!({"uri": uri, "range": {"start": {"line": line, "character": character}, "end": {"line": line, "character": character}}})
    }

    /// Which file a problem is in, and where (lines and UTF-16 columns from
    /// 0, as the protocol counts). A problem with no place goes at the top
    /// of the file being checked.
    fn place(&self, e: &CompileError, checked: &Path, uri: &str) -> (String, Value) {
        let top = json!({"start": {"line": 0, "character": 0}, "end": {"line": 0, "character": 1}});
        let Some(span) = &e.span else { return (uri.to_string(), top) };
        let Some((path, text)) = sources::file(span.file) else { return (uri.to_string(), top) };
        let path = plain(path.canonicalize().unwrap_or(path));
        let at_uri = if path == checked { uri.to_string() } else { self.open.get(&path).cloned().unwrap_or_else(|| to_uri(&path)) };
        let start = span.offset.min(text.len());
        let end = (span.offset + span.length.max(1)).min(text.len());
        let (line, character) = position(&text, start);
        // The mark ends with its line at the latest.
        let (end_line, end_character) = position(&text, end);
        let end = if end_line == line { json!({"line": line, "character": end_character.max(character + 1)}) } else { json!({"line": line, "character": character + 1}) };
        (at_uri, json!({"start": {"line": line, "character": character}, "end": end}))
    }
}

/// The line and UTF-16 column (from 0) of byte `at` in `text`.
fn position(text: &str, at: usize) -> (usize, usize) {
    let mut at = at.min(text.len());
    while !text.is_char_boundary(at) {
        at -= 1;
    }
    let before = &text[..at];
    let line = before.matches('\n').count();
    let column = before.rsplit('\n').next().map_or(0, |l| l.encode_utf16().count());
    (line, column)
}

fn is_source(path: &Path) -> bool {
    matches!(path.extension().and_then(|e| e.to_str()), Some("ely") | Some("elyx"))
}

/// A `file://` URI's path (with %XX decoded).
fn to_path(uri: &str) -> PathBuf {
    let rest = uri.strip_prefix("file://").unwrap_or(uri);
    let bytes = rest.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let Ok(b) = u8::from_str_radix(&rest[i + 1..i + 3], 16) {
                out.push(b);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    let text = String::from_utf8_lossy(&out).to_string();
    // file:///C:/x on Windows.
    // (and file:////?/C:/x, from a canonical \\?\C:\x path).
    let text = if cfg!(windows) { text.trim_start_matches('/').trim_start_matches("?/").to_string() } else { text };
    let path = PathBuf::from(text);
    plain(path.canonicalize().unwrap_or(path))
}

/// A path without Windows' `\\?\` prefix (which `canonicalize` adds), so
/// it reads and turns into a URI the way the editor wrote it.
fn plain(path: PathBuf) -> PathBuf {
    match path.to_str().and_then(|s| s.strip_prefix(r"\\?\")) {
        Some(rest) if !rest.starts_with("UNC") => PathBuf::from(rest),
        _ => path,
    }
}

/// A path's `file://` URI.
fn to_uri(path: &Path) -> String {
    let text = path.to_string_lossy().replace('\\', "/");
    let mut out = String::from(if text.starts_with('/') { "file://" } else { "file:///" });
    for b in text.bytes() {
        if b.is_ascii_alphanumeric() || b"/-_.~:".contains(&b) {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{:02X}", b));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn places_and_names() {
        assert_eq!(position("ab\ncd", 4), (1, 1));
        // A character outside the basic plane counts as two.
        assert_eq!(position("😀x", 5), (0, 3));
        assert_eq!(to_uri(Path::new("/a b/c.ely")), "file:///a%20b/c.ely");
        if cfg!(windows) {
            assert_eq!(to_path("file:///C:/no-such-dir/a%20b.ely"), PathBuf::from("C:/no-such-dir/a b.ely"));
            assert_eq!(to_path("file:////?/C:/no-such-dir/a.ely"), PathBuf::from("C:/no-such-dir/a.ely"));
        } else {
            assert_eq!(to_path("file:///no-such-dir/a%20b.ely"), PathBuf::from("/no-such-dir/a b.ely"));
        }
        assert_eq!(word_at("    game.cir(1)", 0, 12), (Some("game".to_string()), "cir".to_string()));
        assert_eq!(word_at("let total = add(1, 2)", 0, 14), (None, "add".to_string()));
    }
}
