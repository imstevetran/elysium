//! `elysium port <package>`: port a JavaScript package to Elysium exactly,
//! with its tests, so the result runs (and passes its own tests) with no
//! edits by hand.
//!
//! The port works on the parsed program (swc), not on its text. Every value
//! is `Any`, as in JavaScript, and where Elysium and JavaScript mean
//! different things (`+` on text, `/`, truthiness, `typeof`, regular
//! expressions) the port calls the `js` module, which gives JavaScript's
//! meaning on every target. Something the port can't carry over exactly
//! stops it, with the file and line, instead of writing code that's wrong.
//!
//! Tests written with mocha (`describe`/`it`) and expect.js become `spec`
//! and `feat` blocks with `expect`.

use crate::error::{CompileError, Result};
use std::collections::{HashMap, HashSet};
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use swc_core::common::{FileName, SourceMap, Span, Spanned};
use swc_core::ecma::ast::*;
use swc_core::ecma::parser::{EsSyntax, Parser, StringInput, Syntax};

/// Port the package in `dir` into `out`: `<name>.ely` and, if it has
/// tests, `<name>_test.ely`. Returns the files written.
pub fn port_package(dir: &Path, out: &Path) -> Result<Vec<PathBuf>> {
    let fail = |m: String| CompileError::new(m);
    let manifest: serde_json::Value = std::fs::read_to_string(dir.join("package.json"))
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or(serde_json::Value::Null);
    let package = manifest["name"].as_str().map(String::from).unwrap_or_else(|| {
        dir.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| "lib".into())
    });
    let name = identifier_for(&package);
    let main = manifest["main"].as_str().unwrap_or("index.js");
    let main = if dir.join(main).is_file() { dir.join(main) } else { dir.join(format!("{}.js", main.trim_end_matches(".js"))) };
    let source = std::fs::read_to_string(&main).map_err(|e| fail(format!("couldn't read {}: {}", main.display(), e)))?;

    let lib = port_library(&source, &file_label(&main, dir), &name)?;
    std::fs::create_dir_all(out).map_err(|e| fail(format!("couldn't create {}: {}", out.display(), e)))?;
    let mut written = Vec::new();
    let lib_file = out.join(format!("{}.ely", name));
    let header = format!("// {} — ported from the JavaScript package `{}` by `elysium port`.\n\n", name, package);
    std::fs::write(&lib_file, format!("{}{}", header, lib.code)).map_err(|e| fail(format!("couldn't write {}: {}", lib_file.display(), e)))?;
    written.push(lib_file);

    let tests = test_files(dir, &manifest);
    let several = tests.len() > 1;
    for test in &tests {
        let text = std::fs::read_to_string(test).map_err(|e| fail(format!("couldn't read {}: {}", test.display(), e)))?;
        let code = port_tests(&text, &file_label(test, dir), &name, &lib)?;
        // One test file: `<name>_test.ely`; several: `<name>_<file>_test.ely`.
        let file = if several {
            let stem = test.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
            out.join(format!("{}_{}_test.ely", name, identifier_for(&stem)))
        } else {
            out.join(format!("{}_test.ely", name))
        };
        std::fs::write(&file, format!("// The tests of `{}`, ported by `elysium port`.\n\n{}", package, code))
            .map_err(|e| fail(format!("couldn't write {}: {}", file.display(), e)))?;
        written.push(file);
    }
    Ok(written)
}

fn file_label(file: &Path, dir: &Path) -> String {
    file.strip_prefix(dir).unwrap_or(file).display().to_string()
}

/// `left-pad` → `leftPad`, `@scope/ms` → `ms`.
fn identifier_for(package: &str) -> String {
    let base = package.rsplit('/').next().unwrap_or(package);
    let mut out = String::new();
    let mut upper = false;
    for c in base.chars() {
        if c.is_ascii_alphanumeric() {
            out.push(if upper { c.to_ascii_uppercase() } else { c });
            upper = false;
        } else {
            upper = !out.is_empty();
        }
    }
    if out.is_empty() || out.starts_with(|c: char| c.is_ascii_digit()) {
        out.insert_str(0, "lib");
    }
    escape_name(&out)
}

/// The package's test files: those its `test` script names, or the usual places.
fn test_files(dir: &Path, manifest: &serde_json::Value) -> Vec<PathBuf> {
    let script = manifest["scripts"]["test"].as_str().unwrap_or("");
    let named: Vec<PathBuf> = script
        .split(|c: char| c.is_whitespace() || c == '&' || c == ';')
        .filter(|w| w.ends_with(".js"))
        .map(|w| dir.join(w))
        .filter(|p| p.is_file())
        .collect();
    if !named.is_empty() {
        return named;
    }
    // mocha with no files named runs `test/*.js`.
    if script.contains("mocha") && dir.join("test").is_dir() {
        let mut files: Vec<PathBuf> = std::fs::read_dir(dir.join("test"))
            .map(|d| d.filter_map(|e| e.ok()).map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x == "js")).collect())
            .unwrap_or_default();
        files.sort();
        if !files.is_empty() {
            return files;
        }
    }
    ["test.js", "tests.js", "test/index.js", "test/test.js"].iter().map(|f| dir.join(f)).filter(|p| p.is_file()).take(1).collect()
}

// ---------------------------------------------------------------- parsing

fn parse(source: &str, label: &str) -> Result<(Script, Arc<SourceMap>)> {
    let cm: Arc<SourceMap> = Default::default();
    let fm = cm.new_source_file(FileName::Custom(label.to_string()).into(), source.to_string());
    let syntax = Syntax::Es(EsSyntax { allow_return_outside_function: true, ..Default::default() });
    let mut parser = Parser::new(syntax, StringInput::from(&*fm), None);
    let script = parser.parse_script().map_err(|e| {
        let line = cm.lookup_char_pos(e.span().lo).line;
        CompileError::new(format!("{}:{}: this JavaScript doesn't parse: {}", label, line, e.kind().msg()))
    })?;
    Ok((script, cm))
}

/// What the library port tells the test port: its functions and how many
/// parameters each takes, and which can throw.
pub struct Library {
    pub code: String,
    /// The module's export: a function called `name`.
    name: String,
    arity: HashMap<String, usize>,
    throwing: HashSet<String>,
}

/// Port a CommonJS module whose export is one function (`module.exports = function`).
fn port_library(source: &str, label: &str, name: &str) -> Result<Library> {
    let (script, cm) = parse(source, label)?;
    let mut p = Porter::new(cm, label);

    // The functions, and which one is the export.
    let mut funcs: Vec<(String, &Function)> = Vec::new();
    let mut rest: Vec<&Stmt> = Vec::new();
    let mut export = name.to_string();
    for stmt in &script.body {
        match stmt {
            Stmt::Decl(Decl::Fn(f)) => funcs.push((escape_name(&f.ident.sym), &f.function)),
            Stmt::Expr(ExprStmt { expr, .. }) if is_directive(expr) => {}
            Stmt::Expr(ExprStmt { expr, .. }) => match (module_export(expr), named_export(expr)) {
                (Some(Expr::Fn(f)), _) => funcs.push((name.to_string(), &f.function)),
                (Some(Expr::Ident(i)), _) => export = escape_name(&i.sym),
                (Some(other), _) => p.unsupported(other.span(), "an export that isn't a function"),
                // `module.exports.parse = parse`: every function is the module's.
                (None, Some((_, Expr::Ident(_)))) => {}
                (None, Some((key, Expr::Fn(f)))) => funcs.push((escape_name(&key), &f.function)),
                (None, Some((_, other))) => p.unsupported(other.span(), "an export that isn't a function"),
                (None, None) => rest.push(stmt),
            },
            _ => rest.push(stmt),
        }
    }
    let name = export.as_str();
    if !funcs.iter().any(|(n, _)| n == name) {
        return Err(CompileError::new(format!("{}: the module doesn't export a function (`module.exports = function ...`)", label)));
    }
    for (n, f) in &funcs {
        p.arity.insert(n.clone(), f.params.len());
    }
    p.throwing = throwing(&funcs);

    for stmt in rest {
        p.top_stmt(stmt);
    }
    if !p.out.is_empty() {
        p.out.push('\n');
    }
    for (n, f) in &funcs {
        p.function(n, f);
    }
    p.finish()?;
    Ok(Library { code: p.out, name: name.to_string(), arity: p.arity, throwing: p.throwing })
}

/// `module.exports = X` or `exports = module.exports = X`: X.
fn module_export(e: &Expr) -> Option<&Expr> {
    let Expr::Assign(a) = e else { return None };
    let AssignTarget::Simple(SimpleAssignTarget::Member(m)) = &a.left else { return None };
    let is_exports = matches!(&*m.obj, Expr::Ident(i) if &*i.sym == "module") && matches!(&m.prop, MemberProp::Ident(p) if &*p.sym == "exports");
    if !is_exports || a.op != AssignOp::Assign {
        return None;
    }
    Some(&a.right)
}

/// `module.exports.key = X` or `exports.key = X`: key and X.
fn named_export(e: &Expr) -> Option<(String, &Expr)> {
    let Expr::Assign(a) = e else { return None };
    let AssignTarget::Simple(SimpleAssignTarget::Member(m)) = &a.left else { return None };
    let MemberProp::Ident(key) = &m.prop else { return None };
    let on_exports = match &*m.obj {
        Expr::Ident(i) => &*i.sym == "exports",
        Expr::Member(inner) => {
            matches!(&*inner.obj, Expr::Ident(i) if &*i.sym == "module") && matches!(&inner.prop, MemberProp::Ident(p) if &*p.sym == "exports")
        }
        _ => false,
    };
    (on_exports && a.op == AssignOp::Assign).then(|| (key.sym.to_string(), &*a.right))
}

/// `'use strict';`
fn is_directive(e: &Expr) -> bool {
    matches!(e, Expr::Lit(Lit::Str(_)))
}

/// The functions that can throw: those with a `throw`, and those that call one.
fn throwing(funcs: &[(String, &Function)]) -> HashSet<String> {
    let mut throws: HashSet<String> = HashSet::new();
    let mut calls: HashMap<String, HashSet<String>> = HashMap::new();
    for (n, f) in funcs {
        let mut scan = Scan::default();
        if let Some(body) = &f.body {
            for s in &body.stmts {
                scan.stmt(s);
            }
        }
        if scan.throws {
            throws.insert(n.clone());
        }
        calls.insert(n.clone(), scan.calls);
    }
    loop {
        let more: Vec<String> = calls
            .iter()
            .filter(|(n, c)| !throws.contains(*n) && c.iter().any(|x| throws.contains(x)))
            .map(|(n, _)| n.clone())
            .collect();
        if more.is_empty() {
            return throws;
        }
        throws.extend(more);
    }
}

/// What a function body does: whether it throws, and the names it calls.
#[derive(Default)]
struct Scan {
    throws: bool,
    calls: HashSet<String>,
    assigned: HashSet<String>,
}

impl Scan {
    fn stmt(&mut self, s: &Stmt) {
        match s {
            Stmt::Throw(t) => {
                self.throws = true;
                self.expr(&t.arg);
            }
            Stmt::Expr(e) => self.expr(&e.expr),
            Stmt::Return(r) => r.arg.iter().for_each(|e| self.expr(e)),
            Stmt::If(i) => {
                self.expr(&i.test);
                self.stmt(&i.cons);
                i.alt.iter().for_each(|a| self.stmt(a));
            }
            Stmt::Block(b) => b.stmts.iter().for_each(|s| self.stmt(s)),
            Stmt::Decl(Decl::Var(v)) => v.decls.iter().filter_map(|d| d.init.as_ref()).for_each(|e| self.expr(e)),
            Stmt::Switch(sw) => {
                self.expr(&sw.discriminant);
                for c in &sw.cases {
                    c.cons.iter().for_each(|s| self.stmt(s));
                }
            }
            Stmt::While(w) => {
                self.expr(&w.test);
                self.stmt(&w.body);
            }
            Stmt::For(f) => {
                if let Some(VarDeclOrExpr::Expr(e)) = &f.init {
                    self.expr(e);
                }
                if let Some(VarDeclOrExpr::VarDecl(v)) = &f.init {
                    v.decls.iter().filter_map(|d| d.init.as_ref()).for_each(|e| self.expr(e));
                }
                f.test.iter().for_each(|e| self.expr(e));
                f.update.iter().for_each(|e| self.expr(e));
                self.stmt(&f.body);
            }
            _ => {}
        }
    }

    fn expr(&mut self, e: &Expr) {
        match e {
            Expr::Call(c) => {
                if let Callee::Expr(callee) = &c.callee {
                    if let Expr::Ident(i) = &**callee {
                        self.calls.insert(escape_name(&i.sym));
                    } else {
                        self.expr(callee);
                    }
                }
                c.args.iter().for_each(|a| self.expr(&a.expr));
            }
            Expr::Assign(a) => {
                if let AssignTarget::Simple(SimpleAssignTarget::Ident(i)) = &a.left {
                    self.assigned.insert(i.id.sym.to_string());
                }
                self.expr(&a.right);
            }
            Expr::Update(u) => {
                if let Expr::Ident(i) = &*u.arg {
                    self.assigned.insert(i.sym.to_string());
                }
            }
            Expr::Bin(b) => {
                self.expr(&b.left);
                self.expr(&b.right);
            }
            Expr::Unary(u) => self.expr(&u.arg),
            Expr::Paren(p) => self.expr(&p.expr),
            Expr::Cond(c) => {
                self.expr(&c.test);
                self.expr(&c.cons);
                self.expr(&c.alt);
            }
            Expr::Member(m) => self.expr(&m.obj),
            Expr::New(n) => n.args.iter().flatten().for_each(|a| self.expr(&a.expr)),
            Expr::Array(a) => a.elems.iter().flatten().for_each(|x| self.expr(&x.expr)),
            Expr::Object(o) => {
                for p in &o.props {
                    if let PropOrSpread::Prop(p) = p {
                        if let Prop::KeyValue(kv) = &**p {
                            self.expr(&kv.value);
                        }
                    }
                }
            }
            _ => {}
        }
    }
}

// ---------------------------------------------------------------- the porter

/// What an expression is known to be: decides whether JavaScript's own
/// meaning needs `js.*` (`+` on two numbers is Elysium's `+`).
#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Bool,
    Num,
    Str,
    Any,
}

struct Porter {
    cm: Arc<SourceMap>,
    label: String,
    out: String,
    depth: usize,
    problems: Vec<String>,
    /// Ported functions and their number of parameters.
    arity: HashMap<String, usize>,
    throwing: HashSet<String>,
    /// In the tests: names bound to the library's export, and the module alias.
    library: HashSet<String>,
    alias: String,
    lib_name: String,
    /// In the tests: the library's functions and their parameters.
    lib_arity: HashMap<String, usize>,
    /// Names bound to a regular expression: its pattern and flags.
    regexes: HashMap<String, (String, String)>,
    /// In the tests: values a `describe` shares, moved to the top.
    hoisted: HashSet<String>,
    /// Counter for names the port makes up (`threw1`, ...).
    fresh: usize,
    /// The loops we're in: what a `continue` runs first (a `for`'s update).
    loops: Vec<Vec<String>>,
    /// `var m = re.exec(text)`: m's pattern, flags and text, for `m.index`.
    matches: HashMap<String, (String, String, String)>,
}

impl Porter {
    fn new(cm: Arc<SourceMap>, label: &str) -> Self {
        Porter {
            cm,
            label: label.to_string(),
            out: String::new(),
            depth: 0,
            problems: Vec::new(),
            arity: HashMap::new(),
            throwing: HashSet::new(),
            library: HashSet::new(),
            alias: String::new(),
            lib_name: String::new(),
            lib_arity: HashMap::new(),
            regexes: HashMap::new(),
            hoisted: HashSet::new(),
            fresh: 0,
            loops: Vec::new(),
            matches: HashMap::new(),
        }
    }

    fn finish(&self) -> Result<()> {
        if self.problems.is_empty() {
            return Ok(());
        }
        Err(CompileError::new(format!(
            "this package can't be ported exactly yet ({} {}):\n{}",
            self.problems.len(),
            if self.problems.len() == 1 { "thing" } else { "things" },
            self.problems.join("\n")
        )))
    }

    fn unsupported(&mut self, span: Span, what: &str) {
        let line = self.cm.lookup_char_pos(span.lo).line;
        self.problems.push(format!("  {}:{}: {} isn't supported yet", self.label, line, what));
    }

    fn line(&mut self, text: &str) {
        for _ in 0..self.depth {
            self.out.push_str("    ");
        }
        self.out.push_str(text);
        self.out.push('\n');
    }

    // ---------- functions and statements

    fn top_stmt(&mut self, s: &Stmt) {
        match s {
            // `var re = /.../g`: used where it's used, not stored.
            Stmt::Decl(Decl::Var(v)) if v.decls.iter().all(|d| matches!(d.init.as_deref(), Some(Expr::Lit(Lit::Regex(_))))) => {
                for d in &v.decls {
                    if let (Pat::Ident(i), Some(Expr::Lit(Lit::Regex(r)))) = (&d.name, d.init.as_deref()) {
                        self.regexes.insert(i.id.sym.to_string(), (r.exp.to_string(), r.flags.to_string()));
                    }
                }
            }
            Stmt::Decl(Decl::Var(v)) => self.var_decl(v, true),
            Stmt::Empty(_) => {}
            other => self.unsupported(other.span(), "a top-level statement other than a declaration"),
        }
    }

    fn function(&mut self, name: &str, f: &Function) {
        let mut scan = Scan::default();
        if let Some(body) = &f.body {
            body.stmts.iter().for_each(|s| scan.stmt(s));
        }
        let mut params = Vec::new();
        let mut copies = Vec::new();
        for p in &f.params {
            match &p.pat {
                Pat::Ident(i) => {
                    let n = escape_name(&i.id.sym);
                    // A parameter can't be changed in Elysium: change a copy.
                    if scan.assigned.contains(&*i.id.sym) {
                        params.push(format!("{}_: Any", n));
                        copies.push(format!("var {}: Any = {}_", n, n));
                    } else {
                        params.push(format!("{}: Any", n));
                    }
                }
                other => self.unsupported(other.span(), "a parameter that isn't a plain name"),
            }
        }
        if f.is_async || f.is_generator {
            self.unsupported(f.span, "an async or generator function");
        }
        let throws = if self.throwing.contains(name) { " throws" } else { "" };
        self.line(&format!("func {}({}){} -> Any {{", name, params.join(", "), throws));
        self.depth += 1;
        for c in copies {
            self.line(&c);
        }
        let stmts = f.body.as_ref().map(|b| b.stmts.as_slice()).unwrap_or(&[]);
        self.stmts(stmts);
        if !stmts.last().is_some_and(ends) {
            self.line("return nil");
        }
        self.depth -= 1;
        self.line("}");
        self.out.push('\n');
    }

    fn stmts(&mut self, stmts: &[Stmt]) {
        for s in stmts {
            self.stmt(s);
        }
    }

    fn var_decl(&mut self, v: &VarDecl, top: bool) {
        for d in &v.decls {
            let Pat::Ident(i) = &d.name else {
                self.unsupported(d.span, "destructuring");
                continue;
            };
            let value = match &d.init {
                Some(e) => self.expr(e).0,
                None => "nil".into(),
            };
            self.remember_match(&i.id.sym, d.init.as_deref());
            let keyword = if top && v.kind == VarDeclKind::Const { "let" } else { "var" };
            self.line(&format!("{} {}: Any = {}", keyword, escape_name(&i.id.sym), value));
        }
    }

    /// Remember `name = re.exec(text)` (text a name) so `name.index` can be found again.
    fn remember_match(&mut self, name: &str, value: Option<&Expr>) {
        // Assigning to either name makes what we knew about it stale.
        self.matches.retain(|m, (_, _, text)| m != name && text != name);
        let Some(Expr::Call(c)) = value else { return };
        let Callee::Expr(callee) = &c.callee else { return };
        let Expr::Member(m) = &**callee else { return };
        if !matches!(&m.prop, MemberProp::Ident(p) if &*p.sym == "exec") || c.args.len() != 1 {
            return;
        }
        let (Some((exp, flags)), Expr::Ident(text)) = (self.regex_of(&m.obj), &*c.args[0].expr) else { return };
        self.matches.insert(name.to_string(), (exp, flags, escape_name(&text.sym)));
    }

    fn block(&mut self, s: &Stmt) {
        self.depth += 1;
        match s {
            Stmt::Block(b) => self.stmts(&b.stmts),
            other => self.stmt(other),
        }
        self.depth -= 1;
    }

    fn stmt(&mut self, s: &Stmt) {
        match s {
            Stmt::Decl(Decl::Var(v)) => self.var_decl(v, false),
            Stmt::Return(r) => {
                let v = match &r.arg {
                    Some(e) => self.expr(e).0,
                    None => "nil".into(),
                };
                self.line(&format!("return {}", v));
            }
            Stmt::Throw(t) => {
                let v = self.expr(&t.arg).0;
                self.line(&format!("throw {}", v));
            }
            Stmt::If(i) => {
                let test = self.cond(&i.test);
                self.line(&format!("if {} {{", test));
                self.block(&i.cons);
                let mut alt = i.alt.as_deref();
                while let Some(a) = alt {
                    if let Stmt::If(next) = a {
                        let test = self.cond(&next.test);
                        self.line(&format!("}} else if {} {{", test));
                        self.block(&next.cons);
                        alt = next.alt.as_deref();
                    } else {
                        self.line("} else {");
                        self.block(a);
                        alt = None;
                    }
                }
                self.line("}");
            }
            Stmt::Block(b) => self.stmts(&b.stmts),
            Stmt::Expr(e) => self.expr_stmt(&e.expr),
            Stmt::Switch(sw) => self.switch(sw),
            Stmt::While(w) => {
                let test = self.cond(&w.test);
                self.line(&format!("while {} {{", test));
                self.loops.push(Vec::new());
                self.block(&w.body);
                self.loops.pop();
                self.line("}");
            }
            // `for (init; test; update) body`: init, then a `while` that runs
            // the update at the end of the body and before each `continue`.
            Stmt::For(f) => {
                match &f.init {
                    Some(VarDeclOrExpr::VarDecl(v)) => self.var_decl(v, false),
                    Some(VarDeclOrExpr::Expr(e)) => self.expr_stmt(e),
                    None => {}
                }
                let test = match &f.test {
                    Some(t) => self.cond(t),
                    None => "true".into(),
                };
                let update = match &f.update {
                    Some(u) => {
                        let saved = std::mem::take(&mut self.out);
                        let depth = std::mem::replace(&mut self.depth, 0);
                        self.expr_stmt(u);
                        self.depth = depth;
                        let code = std::mem::replace(&mut self.out, saved);
                        code.lines().map(str::to_string).collect()
                    }
                    None => Vec::new(),
                };
                self.line(&format!("while {} {{", test));
                self.loops.push(update.clone());
                self.block(&f.body);
                self.loops.pop();
                self.depth += 1;
                if !matches!(&*f.body, Stmt::Block(b) if b.stmts.last().is_some_and(|s| ends(s) || matches!(s, Stmt::Continue(_) | Stmt::Break(_)))) {
                    for l in &update {
                        self.line(l);
                    }
                }
                self.depth -= 1;
                self.line("}");
            }
            Stmt::Empty(_) => {}
            Stmt::Break(b) if b.label.is_none() => self.line("break"),
            Stmt::Continue(c) if c.label.is_none() && !self.loops.is_empty() => {
                for l in self.loops.last().cloned().unwrap_or_default() {
                    self.line(&l);
                }
                self.line("continue");
            }
            other => self.unsupported(other.span(), statement_name(other)),
        }
    }

    /// `switch`: cases that share a body (no statements of their own) each
    /// get a copy of it; a body must end with `break`, `return` or `throw`.
    fn switch(&mut self, sw: &SwitchStmt) {
        let (subject, kind) = self.expr(&sw.discriminant);
        self.line(&format!("switch {} {{", subject));
        self.depth += 1;
        let mut waiting: Vec<Option<&Expr>> = Vec::new();
        for (n, c) in sw.cases.iter().enumerate() {
            waiting.push(c.test.as_deref());
            if c.cons.is_empty() && n + 1 < sw.cases.len() {
                continue;
            }
            let body: Vec<&Stmt> = c.cons.iter().collect();
            let last = n + 1 == sw.cases.len();
            if !last && !body.last().is_some_and(|s| ends(s) || matches!(s, Stmt::Break(b) if b.label.is_none()) || matches!(s, Stmt::Continue(_))) {
                self.unsupported(c.span, "a `case` that falls through into the next one");
            }
            let body: Vec<&Stmt> = match body.last() {
                Some(Stmt::Break(b)) if b.label.is_none() => body[..body.len() - 1].to_vec(),
                _ => body,
            };
            for test in waiting.drain(..) {
                match test {
                    Some(t) => {
                        // A number matches a number of the same kind: Float, as JavaScript's are.
                        let value = match (kind, t) {
                            (Kind::Num, Expr::Lit(Lit::Num(n))) if n.value.fract() == 0.0 && n.value.abs() < 1e15 => format!("{}.0", n.value as i64),
                            _ => self.expr(t).0,
                        };
                        self.line(&format!("case {} then {{", value));
                    }
                    None => self.line("else {"),
                }
                self.depth += 1;
                for s in &body {
                    self.stmt(s);
                }
                self.depth -= 1;
                self.line("}");
            }
        }
        self.depth -= 1;
        self.line("}");
    }

    fn expr_stmt(&mut self, e: &Expr) {
        match e {
            Expr::Assign(a) => {
                let target = match &a.left {
                    AssignTarget::Simple(SimpleAssignTarget::Ident(i)) => {
                        let v = if a.op == AssignOp::Assign { Some(&*a.right) } else { None };
                        self.remember_match(&i.id.sym, v);
                        escape_name(&i.id.sym)
                    }
                    AssignTarget::Simple(SimpleAssignTarget::Member(m)) => self.member(m).0,
                    other => {
                        self.unsupported(other.span(), "this assignment");
                        return;
                    }
                };
                let value = self.expr(&a.right).0;
                let value = match a.op {
                    AssignOp::Assign => value,
                    AssignOp::AddAssign => format!("js.add({}, {})", target, value),
                    AssignOp::SubAssign => format!("{} - {}", target, value),
                    AssignOp::MulAssign => format!("{} * {}", target, value),
                    AssignOp::DivAssign => format!("js.div({}, {})", target, value),
                    _ => {
                        self.unsupported(a.span, "this kind of assignment");
                        value
                    }
                };
                self.line(&format!("{} = {}", target, value));
            }
            Expr::Update(u) => {
                let Expr::Ident(i) = &*u.arg else {
                    self.unsupported(u.span, "`++` or `--` on something other than a name");
                    return;
                };
                let n = escape_name(&i.sym);
                self.remember_match(&i.sym, None);
                let op = if u.op == UpdateOp::PlusPlus { "+" } else { "-" };
                self.line(&format!("{} = {} {} 1", n, n, op));
            }
            other => {
                let v = self.expr(other).0;
                self.line(&v);
            }
        }
    }

    // ---------- expressions

    /// A condition: a `Bool` (JavaScript's truthiness for anything else).
    fn cond(&mut self, e: &Expr) -> String {
        match e {
            Expr::Bin(b) if matches!(b.op, BinaryOp::LogicalAnd | BinaryOp::LogicalOr) => {
                let (l, r) = (self.cond(&b.left), self.cond(&b.right));
                format!("{} {} {}", wrap(&l), if b.op == BinaryOp::LogicalAnd { "&&" } else { "||" }, wrap(&r))
            }
            Expr::Unary(u) if u.op == UnaryOp::Bang => format!("!{}", wrap(&self.cond(&u.arg))),
            Expr::Paren(p) => self.cond(&p.expr),
            _ => {
                let (t, k) = self.expr(e);
                if k == Kind::Bool {
                    t
                } else {
                    format!("js.truthy({})", t)
                }
            }
        }
    }

    fn expr(&mut self, e: &Expr) -> (String, Kind) {
        match e {
            Expr::Lit(l) => self.lit(l),
            Expr::Ident(i) => match &*i.sym {
                "undefined" => ("nil".into(), Kind::Any),
                "NaN" => ("js.number(\"NaN\")".into(), Kind::Num),
                "Infinity" => ("js.number(\"Infinity\")".into(), Kind::Num),
                n if self.regexes.contains_key(n) => {
                    self.unsupported(i.span, "a regular expression used as a value");
                    (n.to_string(), Kind::Any)
                }
                n if self.library.contains(n) => (format!("{}.{}", self.alias, self.lib_name), Kind::Any),
                n => (escape_name(n), Kind::Any),
            },
            Expr::Paren(p) => {
                let (t, k) = self.expr(&p.expr);
                (format!("({})", t), k)
            }
            Expr::Unary(u) => self.unary(u),
            Expr::Bin(b) => self.binary(b),
            Expr::Cond(c) => {
                let test = self.cond(&c.test);
                let (a, ka) = self.expr(&c.cons);
                let (b, kb) = self.expr(&c.alt);
                (format!("if {} {{ {} }} else {{ {} }}", test, a, b), if ka == kb { ka } else { Kind::Any })
            }
            Expr::Call(c) => self.call(c),
            Expr::New(n) => self.new_expr(n),
            Expr::Member(m) => self.member(m),
            Expr::Array(a) => {
                let mut items = Vec::new();
                for x in a.elems.iter() {
                    match x {
                        Some(ExprOrSpread { spread: None, expr }) => items.push(self.expr(expr).0),
                        _ => self.unsupported(a.span, "a spread or a hole in an array"),
                    }
                }
                (format!("[{}]", items.join(", ")), Kind::Any)
            }
            Expr::Object(o) => self.object(o),
            Expr::Fn(_) | Expr::Arrow(_) => (self.callback(e, 0), Kind::Any),
            other => {
                self.unsupported(other.span(), expression_name(other));
                ("nil".into(), Kind::Any)
            }
        }
    }

    fn lit(&mut self, l: &Lit) -> (String, Kind) {
        match l {
            Lit::Num(n) => (number_text(n.value, n.raw.as_deref()), Kind::Num),
            Lit::Str(s) => (quote(&s.value.to_atom_lossy()), Kind::Str),
            Lit::Bool(b) => (b.value.to_string(), Kind::Bool),
            // `null` and `undefined` are different values in JavaScript.
            Lit::Null(_) => ("js.nullValue()".into(), Kind::Any),
            other => {
                self.unsupported(other.span(), "this literal (a regular expression only works with `.exec` or `.test`)");
                ("nil".into(), Kind::Any)
            }
        }
    }

    fn unary(&mut self, u: &UnaryExpr) -> (String, Kind) {
        match u.op {
            UnaryOp::Bang => (format!("!{}", wrap(&self.cond(&u.arg))), Kind::Bool),
            UnaryOp::TypeOf => (format!("js.typeof({})", self.expr(&u.arg).0), Kind::Str),
            UnaryOp::Minus => {
                let (t, k) = self.expr(&u.arg);
                if k == Kind::Num {
                    (format!("-{}", wrap(&t)), Kind::Num)
                } else {
                    (format!("-js.number({})", t), Kind::Num)
                }
            }
            UnaryOp::Plus => (format!("js.number({})", self.expr(&u.arg).0), Kind::Num),
            _ => {
                self.unsupported(u.span, "this unary operator");
                ("nil".into(), Kind::Any)
            }
        }
    }

    fn binary(&mut self, b: &BinExpr) -> (String, Kind) {
        use BinaryOp::*;
        if matches!(b.op, LogicalAnd | LogicalOr) {
            let (l, kl) = self.expr(&b.left);
            let (r, kr) = self.expr(&b.right);
            if kl == Kind::Bool && kr == Kind::Bool {
                return (format!("{} {} {}", wrap(&l), if b.op == LogicalAnd { "&&" } else { "||" }, wrap(&r)), Kind::Bool);
            }
            // The value of `a || b` is `a` or `b`: `a` must be safe to read twice.
            if !pure(&b.left) {
                self.unsupported(b.span, "`||` or `&&` on a value that calls something or changes something");
            }
            let truthy = if kl == Kind::Bool { l.clone() } else { format!("js.truthy({})", l) };
            let text = if b.op == LogicalOr {
                format!("if {} {{ {} }} else {{ {} }}", truthy, l, r)
            } else {
                format!("if {} {{ {} }} else {{ {} }}", truthy, r, l)
            };
            return (text, if kl == kr { kl } else { Kind::Any });
        }
        // Bit operators on numbers written out: worked out here.
        if matches!(b.op, LShift | RShift | ZeroFillRShift | BitOr | BitAnd | BitXor) {
            return match const_num(&Expr::Bin(b.clone())) {
                Some(v) => (number_text(v, None), Kind::Num),
                None => {
                    self.unsupported(b.span, &format!("the `{}` operator on values that aren't written out", b.op.as_str()));
                    ("nil".into(), Kind::Num)
                }
            };
        }
        let (l, kl) = self.expr(&b.left);
        let (r, kr) = self.expr(&b.right);
        let (l, r) = (wrap(&l), wrap(&r));
        match b.op {
            // `x == null`: undefined or null.
            EqEq | NotEq if is_nullish_lit(&b.left) || is_nullish_lit(&b.right) => {
                let other = if is_nullish_lit(&b.right) { &l } else { &r };
                let not = if b.op == NotEq { "!" } else { "" };
                (format!("{}js.nullish({})", not, other), Kind::Bool)
            }
            EqEq | EqEqEq => (format!("{} == {}", l, r), Kind::Bool),
            NotEq | NotEqEq => (format!("{} != {}", l, r), Kind::Bool),
            Lt => (format!("{} < {}", l, r), Kind::Bool),
            Gt => (format!("{} > {}", l, r), Kind::Bool),
            LtEq => (format!("{} <= {}", l, r), Kind::Bool),
            GtEq => (format!("{} >= {}", l, r), Kind::Bool),
            Add if kl == Kind::Num && kr == Kind::Num => (format!("{} + {}", l, r), Kind::Num),
            Add => {
                let k = if kl == Kind::Str || kr == Kind::Str { Kind::Str } else { Kind::Any };
                (format!("js.add({}, {})", unwrap(&l), unwrap(&r)), k)
            }
            Sub => (format!("{} - {}", l, r), Kind::Num),
            Mul => (format!("{} * {}", l, r), Kind::Num),
            Div => (format!("js.div({}, {})", unwrap(&l), unwrap(&r)), Kind::Num),
            Mod => (format!("js.mod({}, {})", unwrap(&l), unwrap(&r)), Kind::Num),
            NullishCoalescing => (format!("{} ?? {}", l, r), Kind::Any),
            _ => {
                self.unsupported(b.span, &format!("the `{}` operator", b.op.as_str()));
                ("nil".into(), Kind::Any)
            }
        }
    }

    fn args(&mut self, args: &[ExprOrSpread]) -> Vec<String> {
        let mut out = Vec::new();
        for a in args {
            if a.spread.is_some() {
                self.unsupported(a.expr.span(), "a spread argument");
            }
            out.push(self.expr(&a.expr).0);
        }
        out
    }

    fn call(&mut self, c: &CallExpr) -> (String, Kind) {
        let Callee::Expr(callee) = &c.callee else {
            self.unsupported(c.span, "this call");
            return ("nil".into(), Kind::Any);
        };
        match &**callee {
            Expr::Ident(i) => {
                let n = &*i.sym;
                let args = self.args(&c.args);
                let one = |a: &Vec<String>| a.first().cloned().unwrap_or_else(|| "nil".into());
                match n {
                    "String" => return (format!("js.str({})", one(&args)), Kind::Str),
                    "Number" => return (format!("js.number({})", one(&args)), Kind::Num),
                    "Boolean" => return (format!("js.truthy({})", one(&args)), Kind::Bool),
                    "parseFloat" => return (format!("js.parseFloat({})", one(&args)), Kind::Num),
                    "parseInt" => {
                        let radix = args.get(1).cloned().unwrap_or_else(|| "nil".into());
                        return (format!("js.parseInt({}, {})", one(&args), radix), Kind::Num);
                    }
                    "isFinite" => return (format!("js.isFinite({})", one(&args)), Kind::Bool),
                    "isNaN" => return (format!("js.isNaN({})", one(&args)), Kind::Bool),
                    _ => {}
                }
                if self.library.contains(n) {
                    let f = self.lib_name.clone();
                    let args = self.pad_lib(&f, args, c.span);
                    return (format!("{}.{}({})", self.alias, f, args.join(", ")), Kind::Any);
                }
                let f = escape_name(n);
                if self.arity.contains_key(&f) {
                    let args = self.pad(&f, args, c.span);
                    return (format!("{}({})", f, args.join(", ")), Kind::Any);
                }
                self.unsupported(i.span, &format!("calling `{}`", n));
                ("nil".into(), Kind::Any)
            }
            Expr::Member(m) => self.method_call(m, &c.args, c.span),
            _ => {
                self.unsupported(c.span, "calling something other than a name or a method");
                ("nil".into(), Kind::Any)
            }
        }
    }

    /// The arguments for the library's function `f`, from the tests.
    fn pad_lib(&mut self, f: &str, args: Vec<String>, span: Span) -> Vec<String> {
        let saved = std::mem::replace(&mut self.arity, self.lib_arity.clone());
        let out = self.pad(f, args, span);
        self.arity = saved;
        out
    }

    /// The pattern and flags of a regular expression written here or named.
    fn regex_of(&self, e: &Expr) -> Option<(String, String)> {
        match e {
            Expr::Lit(Lit::Regex(r)) => Some((r.exp.to_string(), r.flags.to_string())),
            Expr::Ident(i) => self.regexes.get(&*i.sym).cloned(),
            Expr::Paren(p) => self.regex_of(&p.expr),
            _ => None,
        }
    }

    /// A function written as a value, as a lambda with at least `at_least`
    /// parameters (JavaScript calls a callback with more than it names).
    fn callback(&mut self, e: &Expr, at_least: usize) -> String {
        let (params, body): (Vec<&Pat>, Option<&BlockStmtOrExpr>) = match e {
            Expr::Fn(f) if !f.function.is_async && !f.function.is_generator => {
                (f.function.params.iter().map(|p| &p.pat).collect(), None)
            }
            Expr::Arrow(a) if !a.is_async => (a.params.iter().collect(), Some(&*a.body)),
            other => {
                self.unsupported(other.span(), "a callback that isn't a function written there");
                return "nil".into();
            }
        };
        let stmts: &[Stmt] = match (e, body) {
            (Expr::Fn(f), _) => f.function.body.as_ref().map(|b| b.stmts.as_slice()).unwrap_or(&[]),
            (_, Some(BlockStmtOrExpr::BlockStmt(b))) => b.stmts.as_slice(),
            _ => &[],
        };
        let mut scan = Scan::default();
        stmts.iter().for_each(|s| scan.stmt(s));
        let saved = std::mem::take(&mut self.out);
        let mut names = Vec::new();
        self.depth += 1;
        for p in &params {
            let Pat::Ident(i) = p else {
                self.unsupported(p.span(), "a parameter that isn't a plain name");
                continue;
            };
            let n = escape_name(&i.id.sym);
            if scan.assigned.contains(&*i.id.sym) {
                names.push(format!("{}_: Any", n));
                self.line(&format!("var {}: Any = {}_", n, n));
            } else {
                names.push(format!("{}: Any", n));
            }
        }
        while names.len() < at_least {
            names.push(format!("unused{}: Any", names.len()));
        }
        match body {
            Some(BlockStmtOrExpr::Expr(x)) => {
                let v = self.expr(x).0;
                self.line(&format!("return {}", v));
            }
            _ => {
                self.stmts(stmts);
                if !stmts.last().is_some_and(ends) {
                    self.line("return nil");
                }
            }
        }
        self.depth -= 1;
        let inner = std::mem::replace(&mut self.out, saved);
        format!("({}) -> {{\n{}{}}}", names.join(", "), inner, "    ".repeat(self.depth))
    }

    /// The arguments for ported function `f`: missing ones are `nil`, as in JavaScript.
    fn pad(&mut self, f: &str, mut args: Vec<String>, span: Span) -> Vec<String> {
        let n = self.arity.get(f).copied().unwrap_or(args.len());
        if args.len() > n {
            self.unsupported(span, "passing more arguments than the function takes");
        }
        while args.len() < n {
            args.push("nil".into());
        }
        args
    }

    fn method_call(&mut self, m: &MemberExpr, args: &[ExprOrSpread], span: Span) -> (String, Kind) {
        let MemberProp::Ident(prop) = &m.prop else {
            self.unsupported(span, "calling a computed method");
            return ("nil".into(), Kind::Any);
        };
        let method = &*prop.sym;
        // `/re/flags.exec(text)` and `.test(text)`.
        if let Some((exp, flags)) = self.regex_of(&m.obj) {
            let a = self.args(args);
            let call = format!("js.exec({}, {}, {})", quote(&exp), quote(&flags), a.first().cloned().unwrap_or_else(|| "nil".into()));
            return match method {
                "exec" => (call, Kind::Any),
                "test" => (format!("({} != nil)", call), Kind::Bool),
                _ => {
                    self.unsupported(span, &format!("the regular expression method `{}`", method));
                    ("nil".into(), Kind::Any)
                }
            };
        }
        // `bytes.format(x)` in the tests: the library's function.
        if let Expr::Ident(o) = &*m.obj {
            if self.library.contains(&*o.sym) {
                let f = escape_name(method);
                if !self.lib_arity.contains_key(&f) {
                    self.unsupported(span, &format!("`{}`, which the library doesn't have", method));
                }
                let a = self.args(args);
                let a = self.pad_lib(&f, a, span);
                return (format!("{}.{}({})", self.alias, f, a.join(", ")), Kind::Any);
            }
        }
        if let Some(o) = m.obj.as_ident().filter(|o| matches!(&*o.sym, "Math" | "JSON" | "Object" | "Array" | "Number" | "String")) {
            let a = self.args(args);
            let math = |f: &str| format!("math.{}({})", f, a.join(", "));
            match (&*o.sym, method) {
                ("Math", "abs") => return (math("abs"), Kind::Num),
                ("Math", "floor") => return (math("floor"), Kind::Num),
                ("Math", "ceil") => return (math("ceil"), Kind::Num),
                ("Math", "sqrt") => return (math("sqrt"), Kind::Num),
                ("Math", "pow") => return (math("pow"), Kind::Num),
                ("Math", "max") if a.len() == 2 => return (math("max"), Kind::Num),
                ("Math", "min") if a.len() == 2 => return (math("min"), Kind::Num),
                ("Math", "round") => return (format!("js.round({})", a.join(", ")), Kind::Num),
                ("Number", "isFinite") if a.len() == 1 => return (format!("js.numberIsFinite({})", a[0]), Kind::Bool),
                ("JSON", "stringify") if a.len() == 1 => return (format!("json.stringify({})", a[0]), Kind::Str),
                ("JSON", "parse") if a.len() == 1 => return (format!("json.parse({})", a[0]), Kind::Any),
                ("Math" | "JSON" | "Object" | "Array" | "Number" | "String", _) => {
                    self.unsupported(span, &format!("`{}.{}`", o.sym, method));
                    return ("nil".into(), Kind::Any);
                }
                _ => {}
            }
        }
        // Methods of text and lists.
        let target = self.expr(&m.obj).0;
        if method == "replace" && args.len() == 2 {
            if let Some((exp, flags)) = self.regex_of(&args[0].expr) {
                let r = self.expr(&args[1].expr).0;
                return (format!("js.replace({}, {}, {}, {})", target, quote(&exp), quote(&flags), r), Kind::Str);
            }
        }
        if method == "map" && args.len() == 1 {
            let f = self.callback(&args[0].expr, 3);
            return (format!("js.map({}, {})", target, f), Kind::Any);
        }
        let a = self.args(args);
        let string = |f: &str, extra: &[String]| {
            let mut all = vec![target.clone()];
            all.extend(extra.iter().cloned());
            format!("string.{}({})", f, all.join(", "))
        };
        match (method, a.len()) {
            ("toLowerCase", 0) => (string("toLower", &[]), Kind::Str),
            ("toUpperCase", 0) => (string("toUpper", &[]), Kind::Str),
            ("trim", 0) => (string("trim", &[]), Kind::Str),
            ("startsWith", 1) => (string("startsWith", &a), Kind::Bool),
            ("endsWith", 1) => (string("endsWith", &a), Kind::Bool),
            ("toString", 0) => (format!("js.str({})", target), Kind::Str),
            ("toFixed", 0) => (format!("js.toFixed({}, 0)", target), Kind::Str),
            ("toFixed", 1) => (format!("js.toFixed({}, {})", target, a[0]), Kind::Str),
            ("split", 1) => (format!("js.split({}, {})", target, a[0]), Kind::Any),
            ("charCodeAt", 0) => (format!("js.charCodeAt({}, 0)", target), Kind::Num),
            ("charCodeAt", 1) => (format!("js.charCodeAt({}, {})", target, a[0]), Kind::Num),
            ("substring", 1) => (format!("js.substring({}, {}, nil)", target, a[0]), Kind::Str),
            ("substring", 2) => (format!("js.substring({}, {}, {})", target, a[0], a[1]), Kind::Str),
            ("join", 0) => (format!("js.join({}, nil)", target), Kind::Str),
            ("join", 1) => (format!("js.join({}, {})", target, a[0]), Kind::Str),
            _ => {
                self.unsupported(span, &format!("the method `{}`", method));
                ("nil".into(), Kind::Any)
            }
        }
    }

    fn new_expr(&mut self, n: &NewExpr) -> (String, Kind) {
        if let Expr::Ident(i) = &*n.callee {
            if matches!(&*i.sym, "Error" | "TypeError" | "RangeError") {
                let args = self.args(n.args.as_deref().unwrap_or(&[]));
                let message = args.first().cloned().unwrap_or_else(|| "\"\"".into());
                return (format!("exception.create(js.str({}))", message), Kind::Any);
            }
        }
        self.unsupported(n.span, "`new` of anything but an error");
        ("nil".into(), Kind::Any)
    }

    fn member(&mut self, m: &MemberExpr) -> (String, Kind) {
        // `match.index`, where `match = re.exec(text)`.
        if let (Expr::Ident(o), MemberProp::Ident(p)) = (&*m.obj, &m.prop) {
            if &*p.sym == "index" {
                if let Some((exp, flags, text)) = self.matches.get(&*o.sym).cloned() {
                    return (format!("js.search({}, {}, {})", text, quote(&exp), quote(&flags)), Kind::Num);
                }
            }
        }
        let (obj, _) = self.expr(&m.obj);
        match &m.prop {
            MemberProp::Ident(p) if &*p.sym == "length" => (format!("{}.length", wrap(&obj)), Kind::Num),
            MemberProp::Ident(p) => (format!("{}[{}]", wrap(&obj), quote(&p.sym)), Kind::Any),
            MemberProp::Computed(c) => {
                let key = self.expr(&c.expr).0;
                (format!("{}[{}]", wrap(&obj), key), Kind::Any)
            }
            MemberProp::PrivateName(p) => {
                self.unsupported(p.span, "a private field");
                ("nil".into(), Kind::Any)
            }
        }
    }

    fn object(&mut self, o: &ObjectLit) -> (String, Kind) {
        let mut fields = Vec::new();
        for p in &o.props {
            let PropOrSpread::Prop(p) = p else {
                self.unsupported(o.span, "a spread in an object");
                continue;
            };
            match &**p {
                Prop::KeyValue(kv) => {
                    let key = match &kv.key {
                        PropName::Ident(i) => i.sym.to_string(),
                        PropName::Str(s) => s.value.to_atom_lossy().to_string(),
                        PropName::Num(n) => number_text(n.value, None),
                        other => {
                            self.unsupported(other.span(), "a computed key");
                            continue;
                        }
                    };
                    let value = self.expr(&kv.value).0;
                    fields.push(format!("{}: {}", quote(&key), value));
                }
                Prop::Shorthand(i) => fields.push(format!("{}: {}", quote(&i.sym), escape_name(&i.sym))),
                other => self.unsupported(other.span(), "a method or getter in an object"),
            }
        }
        (format!("{{{}}}", fields.join(", ")), Kind::Any)
    }
}

// ---------------------------------------------------------------- the tests

/// Port mocha + expect.js tests into `spec` / `feat` blocks.
fn port_tests(source: &str, label: &str, name: &str, lib: &Library) -> Result<String> {
    let (script, cm) = parse(source, label)?;
    let mut p = Porter::new(cm, label);
    p.lib_arity = lib.arity.clone();
    p.throwing = lib.throwing.clone();
    p.alias = name.to_string();
    p.lib_name = lib.name.clone();
    let mut body = Vec::new();
    for s in &script.body {
        p.requires(s, &mut body);
    }
    p.out.push_str(&format!("import \"./{}.ely\" as {}\n\n", name, name));
    for s in body {
        p.test_top(s, &[]);
    }
    p.finish()?;
    Ok(p.out)
}

/// `require` frameworks.
const FRAMEWORKS: &[&str] = &["expect.js", "chai", "assert", "should", "mocha"];

impl Porter {
    /// Note what each `x = require(...)` binds (and drop it); keep the rest.
    fn requires<'a>(&mut self, s: &'a Stmt, rest: &mut Vec<&'a Stmt>) {
        match s {
            // `if (typeof require !== 'undefined') { ... }`: only requires.
            Stmt::If(i) if i.alt.is_none() && mentions_require(&i.test) => {
                let inner: Vec<&Stmt> = match &*i.cons {
                    Stmt::Block(b) => b.stmts.iter().collect(),
                    other => vec![other],
                };
                for s in inner {
                    self.requires(s, rest);
                }
            }
            Stmt::Expr(ExprStmt { expr, .. }) => match &**expr {
                Expr::Assign(a) => match (&a.left, required(&a.right)) {
                    (AssignTarget::Simple(SimpleAssignTarget::Ident(i)), Some(what)) => self.bind(&i.id.sym, &what, a.span),
                    _ => rest.push(s),
                },
                _ => rest.push(s),
            },
            Stmt::Decl(Decl::Var(v)) if v.decls.iter().all(|d| d.init.as_deref().and_then(required).is_some()) => {
                for d in &v.decls {
                    if let (Pat::Ident(i), Some(what)) = (&d.name, d.init.as_deref().and_then(required)) {
                        self.bind(&i.id.sym, &what, d.span);
                    }
                }
            }
            _ => rest.push(s),
        }
    }

    fn bind(&mut self, name: &str, module: &str, span: Span) {
        if module.starts_with('.') {
            self.library.insert(name.to_string());
        } else if !FRAMEWORKS.contains(&module) {
            self.unsupported(span, &format!("requiring `{}`", module));
        }
    }

    /// `describe(name, function () { ... })` at the top, or inside one.
    fn test_top(&mut self, s: &Stmt, outer: &[String]) {
        if matches!(s, Stmt::Expr(ExprStmt { expr, .. }) if is_directive(expr)) {
            return;
        }
        let Some((kind, title, body)) = suite_call(s) else {
            self.unsupported(s.span(), "a statement in the tests outside `describe` and `it`");
            return;
        };
        match kind {
            "describe" => {
                let mut names = outer.to_vec();
                names.push(title);
                // Values it shares with its tests go to the top of the file.
                let (shared, body): (Vec<&Stmt>, Vec<&Stmt>) = body.iter().partition(|s| matches!(s, Stmt::Decl(Decl::Var(_))));
                for v in shared {
                    let Stmt::Decl(Decl::Var(v)) = v else { continue };
                    for d in &v.decls {
                        if let Pat::Ident(i) = &d.name {
                            if !self.hoisted.insert(i.id.sym.to_string()) {
                                self.unsupported(d.span, &format!("two `describe`s sharing a value named `{}`", i.id.sym));
                            }
                        }
                    }
                    self.var_decl(v, false);
                }
                // Its own tests in one spec; inner `describe`s become their own.
                let (tests, inner): (Vec<&Stmt>, Vec<&Stmt>) = body.into_iter().partition(|s| matches!(suite_call(s), Some(("it", _, _))));
                if !tests.is_empty() {
                    self.line(&format!("spec {} {{", quote(&names.join(" "))));
                    self.depth += 1;
                    for t in tests {
                        self.test_top(t, &names);
                    }
                    self.depth -= 1;
                    self.line("}");
                    self.out.push('\n');
                }
                for s in inner {
                    self.test_top(s, &names);
                }
            }
            _ if outer.is_empty() => self.unsupported(s.span(), "an `it` outside `describe`"),
            _ => {
                self.line(&format!("feat {} {{", quote(&title)));
                self.depth += 1;
                for s in body {
                    self.test_stmt(s);
                }
                self.depth -= 1;
                self.line("}");
            }
        }
    }

    fn test_stmt(&mut self, s: &Stmt) {
        if let Stmt::Expr(ExprStmt { expr, .. }) = s {
            if let Some(check) = expectation(expr).or_else(|| assertion(expr)) {
                self.expectation(check);
                return;
            }
        }
        self.stmt(s);
    }

    fn expectation(&mut self, x: Expectation) {
        let not = if x.negated { "!" } else { "" };
        match x.assertion {
            "be" | "equal" | "eql" | "strictEqual" | "deepEqual" | "deepStrictEqual" if x.args.len() == 1 => {
                let (a, _) = self.expr(x.subject);
                let (b, _) = self.expr(&x.args[0].expr);
                self.line(&format!("expect {} {} {}", a, if x.negated { "!=" } else { "==" }, b));
            }
            "ok" => {
                let (a, _) = self.expr(x.subject);
                self.line(&format!("expect {}js.truthy({})", not, a));
            }
            "a" | "an" if x.args.len() == 1 => {
                let (a, _) = self.expr(x.subject);
                let (t, _) = self.expr(&x.args[0].expr);
                self.line(&format!("expect {}(js.typeof({}) == {})", not, a, t));
            }
            "throwError" | "throwException" | "throw" | "throws" if x.args.is_empty() => {
                // The function's body runs here, in a `try`.
                self.fresh += 1;
                let flag = format!("threw{}", self.fresh);
                self.line(&format!("var {} = false", flag));
                self.line("try {");
                self.depth += 1;
                match x.subject {
                    Expr::Fn(f) if f.function.params.is_empty() => {
                        self.stmts(f.function.body.as_ref().map(|b| b.stmts.as_slice()).unwrap_or(&[]));
                    }
                    Expr::Arrow(a) if a.params.is_empty() => match &*a.body {
                        BlockStmtOrExpr::BlockStmt(b) => self.stmts(&b.stmts),
                        BlockStmtOrExpr::Expr(e) => self.expr_stmt(e),
                    },
                    other => self.unsupported(other.span(), "expecting a throw from something other than a function written there"),
                }
                self.depth -= 1;
                self.line("} catch e {");
                self.line(&format!("    {} = true", flag));
                self.line("}");
                self.line(&format!("expect {}{}", not, flag));
            }
            other => self.unsupported(x.subject.span(), &format!("the expect.js assertion `{}`", other)),
        }
    }
}

struct Expectation<'a> {
    subject: &'a Expr,
    negated: bool,
    assertion: &'a str,
    args: &'a [ExprOrSpread],
}

/// `expect(x).to.not.be(y)`: subject x, negated, `be`, [y].
fn expectation(e: &Expr) -> Option<Expectation<'_>> {
    let Expr::Call(call) = e else { return None };
    let Callee::Expr(callee) = &call.callee else { return None };
    let Expr::Member(m) = &**callee else { return None };
    let MemberProp::Ident(last) = &m.prop else { return None };
    let mut negated = false;
    let mut at = &*m.obj;
    loop {
        match at {
            Expr::Member(inner) => {
                if let MemberProp::Ident(p) = &inner.prop {
                    if &*p.sym == "not" {
                        negated = !negated;
                    }
                }
                at = &inner.obj;
            }
            Expr::Call(c) => {
                let Callee::Expr(f) = &c.callee else { return None };
                let Expr::Ident(i) = &**f else { return None };
                if &*i.sym != "expect" || c.args.len() != 1 {
                    return None;
                }
                return Some(Expectation { subject: &c.args[0].expr, negated, assertion: &last.sym, args: &call.args });
            }
            _ => return None,
        }
    }
}

/// node's `assert`: `assert.equal(a, b)`, `assert(x)`, `assert.throws(f)`
/// (a message after the values is left out).
fn assertion(e: &Expr) -> Option<Expectation<'_>> {
    let Expr::Call(call) = e else { return None };
    let Callee::Expr(callee) = &call.callee else { return None };
    let method: &str = match &**callee {
        Expr::Ident(i) if &*i.sym == "assert" => "ok",
        Expr::Member(m) => match (&*m.obj, &m.prop) {
            (Expr::Ident(o), MemberProp::Ident(p)) if &*o.sym == "assert" => &p.sym,
            _ => return None,
        },
        _ => return None,
    };
    let args = call.args.as_slice();
    let (assertion, negated, values): (&str, bool, usize) = match method {
        "equal" | "strictEqual" | "deepEqual" | "deepStrictEqual" => ("equal", false, 2),
        "notEqual" | "notStrictEqual" | "notDeepEqual" | "notDeepStrictEqual" => ("equal", true, 2),
        "ok" => ("ok", false, 1),
        "throws" => ("throws", false, 1),
        "doesNotThrow" => ("throws", true, 1),
        _ => return None,
    };
    if args.len() < values || args.len() > values + 1 {
        return None;
    }
    Some(Expectation { subject: &args[0].expr, negated, assertion, args: &args[1..values] })
}

/// `describe("x", function () {...})` or `it(...)`: the kind, title and body.
fn suite_call(s: &Stmt) -> Option<(&'static str, String, &[Stmt])> {
    let Stmt::Expr(ExprStmt { expr, .. }) = s else { return None };
    let Expr::Call(c) = &**expr else { return None };
    let Callee::Expr(f) = &c.callee else { return None };
    let Expr::Ident(i) = &**f else { return None };
    let kind = match &*i.sym {
        "describe" | "context" => "describe",
        "it" | "specify" | "test" => "it",
        _ => return None,
    };
    let [title, body] = c.args.as_slice() else { return None };
    let Expr::Lit(Lit::Str(t)) = &*title.expr else { return None };
    let stmts = match &*body.expr {
        Expr::Fn(f) if f.function.params.is_empty() => f.function.body.as_ref().map(|b| b.stmts.as_slice())?,
        Expr::Arrow(a) if a.params.is_empty() => match &*a.body {
            BlockStmtOrExpr::BlockStmt(b) => b.stmts.as_slice(),
            _ => return None,
        },
        _ => return None,
    };
    Some((kind, t.value.to_atom_lossy().to_string(), stmts))
}

/// `require('x')`: x.
fn required(e: &Expr) -> Option<String> {
    let Expr::Call(c) = e else { return None };
    let Callee::Expr(f) = &c.callee else { return None };
    let Expr::Ident(i) = &**f else { return None };
    if &*i.sym != "require" {
        return None;
    }
    match c.args.first().map(|a| &*a.expr) {
        Some(Expr::Lit(Lit::Str(s))) => Some(s.value.to_atom_lossy().to_string()),
        _ => None,
    }
}

fn mentions_require(e: &Expr) -> bool {
    match e {
        Expr::Ident(i) => &*i.sym == "require",
        Expr::Unary(u) => mentions_require(&u.arg),
        Expr::Bin(b) => mentions_require(&b.left) || mentions_require(&b.right),
        Expr::Paren(p) => mentions_require(&p.expr),
        _ => false,
    }
}

// ---------------------------------------------------------------- helpers

/// Does this statement always leave (so nothing after it runs)?
fn ends(s: &Stmt) -> bool {
    match s {
        Stmt::Return(_) | Stmt::Throw(_) => true,
        Stmt::If(i) => ends(&i.cons) && i.alt.as_deref().is_some_and(ends),
        Stmt::Block(b) => b.stmts.last().is_some_and(ends),
        _ => false,
    }
}

/// `null` or `undefined` written out.
fn is_nullish_lit(e: &Expr) -> bool {
    match e {
        Expr::Lit(Lit::Null(_)) => true,
        Expr::Ident(i) => &*i.sym == "undefined",
        Expr::Paren(p) => is_nullish_lit(&p.expr),
        _ => false,
    }
}

/// Safe to work out twice: calls nothing and changes nothing.
fn pure(e: &Expr) -> bool {
    match e {
        Expr::Ident(_) | Expr::Lit(_) => true,
        Expr::Member(m) => pure(&m.obj) && !matches!(&m.prop, MemberProp::Computed(c) if !pure(&c.expr)),
        Expr::Paren(p) => pure(&p.expr),
        Expr::Unary(u) => u.op != UnaryOp::Delete && pure(&u.arg),
        Expr::Bin(b) => pure(&b.left) && pure(&b.right),
        Expr::Cond(c) => pure(&c.test) && pure(&c.cons) && pure(&c.alt),
        _ => false,
    }
}

/// A number worked out from numbers written out (`1 << 10`), as JavaScript would.
fn const_num(e: &Expr) -> Option<f64> {
    match e {
        Expr::Lit(Lit::Num(n)) => Some(n.value),
        Expr::Paren(p) => const_num(&p.expr),
        Expr::Unary(u) if u.op == UnaryOp::Minus => const_num(&u.arg).map(|v| -v),
        Expr::Bin(b) => {
            let (l, r) = (const_num(&b.left)?, const_num(&b.right)?);
            let (li, ri) = (l as i64 as i32, r as i64 as i32);
            Some(match b.op {
                BinaryOp::Add => l + r,
                BinaryOp::Sub => l - r,
                BinaryOp::Mul => l * r,
                BinaryOp::Div => l / r,
                BinaryOp::LShift => li.wrapping_shl(ri as u32 & 31) as f64,
                BinaryOp::RShift => li.wrapping_shr(ri as u32 & 31) as f64,
                BinaryOp::ZeroFillRShift => ((li as u32) >> (ri as u32 & 31)) as f64,
                BinaryOp::BitOr => (li | ri) as f64,
                BinaryOp::BitAnd => (li & ri) as f64,
                BinaryOp::BitXor => (li ^ ri) as f64,
                _ => return None,
            })
        }
        _ => None,
    }
}

/// Parentheses around anything but a single word, number, string or call.
fn wrap(t: &str) -> String {
    let plain = !t.contains(' ') || (t.starts_with('"') && t.ends_with('"') && !t[1..t.len() - 1].contains('"'));
    let closed = t.starts_with('(') && balanced_outer(t);
    if plain || closed {
        t.to_string()
    } else {
        format!("({})", t)
    }
}

fn unwrap(t: &str) -> String {
    if t.starts_with('(') && balanced_outer(t) {
        t[1..t.len() - 1].to_string()
    } else {
        t.to_string()
    }
}

/// Is `t` one parenthesised group, `( ... )`, that closes at its end?
fn balanced_outer(t: &str) -> bool {
    let mut depth = 0;
    let mut in_str = false;
    let mut escaped = false;
    for (i, c) in t.char_indices() {
        if in_str {
            match c {
                _ if escaped => escaped = false,
                '\\' => escaped = true,
                '"' => in_str = false,
                _ => {}
            }
            continue;
        }
        match c {
            '"' => in_str = true,
            '(' => depth += 1,
            ')' => {
                depth -= 1;
                if depth == 0 && i + 1 != t.len() {
                    return false;
                }
            }
            _ => {}
        }
    }
    t.ends_with(')')
}

/// A JavaScript number as Elysium writes it: whole numbers stay whole.
fn number_text(v: f64, raw: Option<&str>) -> String {
    let written_whole = raw.is_none_or(|r| !r.contains(['.', 'e', 'E']));
    if v.fract() == 0.0 && v.abs() < 9.007_199_254_740_992e15 && written_whole {
        format!("{}", v as i64)
    } else {
        let t = format!("{:?}", v);
        if t.contains(['.', 'e', 'E']) || t.contains("inf") || t.contains("NaN") {
            t
        } else {
            format!("{}.0", t)
        }
    }
}

/// An Elysium string literal.
fn quote(s: &str) -> String {
    let mut out = String::from("\"");
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => {
                let _ = write!(out, "\\u{{{:x}}}", c as u32);
            }
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// Elysium's words, which a JavaScript name can't be.
const KEYWORDS: &[&str] = &[
    "let", "var", "func", "if", "else", "then", "for", "in", "while", "break", "continue", "return", "match", "case", "try", "catch",
    "finally", "async", "await", "spawn", "throw", "throws", "class", "init", "enum", "component", "state", "bc", "because", "only",
    "unsafe", "weak", "unowned", "typealias", "import", "as", "true", "false", "nil", "do", "render", "extension", "spec", "describe",
    "feat", "it", "expect", "todo", "question", "bench", "bm", "stub", "switch", "private", "lazy", "parallel", "schedule", "wait",
    "worker", "is", "seal", "and", "or", "type", "js", "math", "string", "json", "regex", "exception", "main",
];

/// A JavaScript name as an Elysium name: words Elysium keeps get a `_`.
fn escape_name(n: &str) -> String {
    let n = n.replace('$', "_");
    if KEYWORDS.contains(&n.as_str()) {
        format!("{}_", n)
    } else {
        n
    }
}

fn statement_name(s: &Stmt) -> &'static str {
    match s {
        Stmt::For(_) => "a `for` loop",
        Stmt::ForIn(_) => "a `for ... in` loop",
        Stmt::ForOf(_) => "a `for ... of` loop",
        Stmt::DoWhile(_) => "a `do ... while` loop",
        Stmt::Try(_) => "`try`",
        Stmt::Labeled(_) => "a label",
        Stmt::Continue(_) => "`continue`",
        Stmt::Decl(Decl::Fn(_)) => "a function inside a function",
        Stmt::Decl(Decl::Class(_)) => "a class",
        _ => "this statement",
    }
}

fn expression_name(e: &Expr) -> &'static str {
    match e {
        Expr::This(_) => "`this`",
        Expr::Fn(_) | Expr::Arrow(_) => "a function as a value",
        Expr::Tpl(_) => "a template string",
        Expr::Seq(_) => "the comma operator",
        Expr::Class(_) => "a class",
        Expr::Await(_) => "`await`",
        Expr::Assign(_) => "an assignment inside an expression",
        Expr::Update(_) => "`++` or `--` inside an expression",
        _ => "this expression",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_numbers_and_text() {
        assert_eq!(identifier_for("left-pad"), "leftPad");
        assert_eq!(identifier_for("@scope/ms"), "ms");
        assert_eq!(escape_name("match"), "match_");
        assert_eq!(number_text(1000.0, Some("1000")), "1000");
        assert_eq!(number_text(365.25, Some("365.25")), "365.25");
        assert_eq!(number_text(1.0, Some("1.0")), "1.0");
        assert_eq!(quote("a\"b\\c\n"), "\"a\\\"b\\\\c\\n\"");
        assert_eq!(wrap("a + b"), "(a + b)");
        assert_eq!(wrap("f(a, b)"), "(f(a, b))");
        assert_eq!(wrap("(a) + (b)"), "((a) + (b))");
        assert_eq!(wrap("\"x y\""), "\"x y\"");
    }

    #[test]
    fn a_small_module_and_its_tests() {
        let lib = port_library(
            "var s = 1000;\nmodule.exports = function (val, options) {\n  options = options || {};\n  if (typeof val === 'string') return val.length + 's';\n  throw new Error('bad ' + val);\n};\n",
            "index.js",
            "secs",
        )
        .unwrap();
        assert!(lib.code.contains("func secs(val: Any, options_: Any) throws -> Any {"), "{}", lib.code);
        assert!(lib.code.contains("options = if js.truthy(options) { options } else { {} }"), "{}", lib.code);
        assert!(lib.code.contains("return js.add(val.length, \"s\")"), "{}", lib.code);
        let tests = port_tests(
            "if (typeof require !== 'undefined') { expect = require('expect.js'); secs = require('./'); }\ndescribe('secs', function () {\n  it('works', function () {\n    expect(secs('ab')).to.be('2s');\n    expect(function () { secs(1); }).to.throwError();\n  });\n});\n",
            "test.js",
            "secs",
            &lib,
        )
        .unwrap();
        assert!(tests.contains("import \"./secs.ely\" as secs"), "{}", tests);
        assert!(tests.contains("expect secs.secs(\"ab\", nil) == \"2s\""), "{}", tests);
        assert!(tests.contains("expect threw1"), "{}", tests);
    }

    #[test]
    fn what_it_cant_port_stops_it() {
        let e = port_library("module.exports = function (a) { for (var k in a) {} };", "index.js", "f").err().unwrap();
        assert!(e.message.contains("index.js:1: a `for ... in` loop isn't supported yet"), "{}", e.message);
    }
}
