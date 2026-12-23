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
use std::rc::Rc;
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
    // The entry: `main`, or for an ES module package `exports` (a file, or
    // the "." entry's `import` / `require` / `default`).
    let entry = &manifest["exports"];
    let dot = if entry.get(".").is_some() { &entry["."] } else { entry };
    let from_exports = dot.as_str().or_else(|| ["require", "import", "node", "default"].iter().find_map(|k| match &dot[*k] {
        serde_json::Value::String(s) => Some(s.as_str()),
        v => v["default"].as_str(),
    }));
    let main = manifest["main"].as_str().or(from_exports).unwrap_or("index.js");
    let main = if dir.join(main).is_file() { dir.join(main) } else { dir.join(format!("{}.js", main.trim_end_matches(".js"))) };
    let source = std::fs::read_to_string(&main).map_err(|e| fail(format!("couldn't read {}: {}", main.display(), e)))?;

    let _ = source;
    // The main file and every file it requires, each its own module.
    let mut modules = Modules { dir: dir.to_path_buf(), package: name.clone(), done: HashMap::new(), stack: Vec::new(), code: Vec::new() };
    let lib = modules.port(&main, &name)?;
    std::fs::create_dir_all(out).map_err(|e| fail(format!("couldn't create {}: {}", out.display(), e)))?;
    let mut written = Vec::new();
    for (module, file, code, owner) in &modules.code {
        let path = out.join(format!("{}.ely", module));
        let header = match owner == &package {
            true => format!("// {} — `{}` of the JavaScript package `{}`, ported by `elysium port`.\n\n", module, file, package),
            false => format!("// {} — `{}` of the JavaScript package `{}` (a dependency of `{}`), ported by `elysium port`.\n\n", module, file, owner, package),
        };
        std::fs::write(&path, format!("{}{}", header, code)).map_err(|e| fail(format!("couldn't write {}: {}", path.display(), e)))?;
        written.push(path);
    }

    let tests = test_files(dir, &manifest);
    let several = tests.len() > 1;
    for test in &tests {
        let text = std::fs::read_to_string(test).map_err(|e| fail(format!("couldn't read {}: {}", test.display(), e)))?;
        let code = port_tests(&text, &file_label(test, dir), &lib)?;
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
    // An ES module (`import`, `export`) is ported as the CommonJS it means.
    let converted = esm_to_cjs(source, label)?;
    let source = converted.as_deref().unwrap_or(source);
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

/// An ES module as CommonJS, keeping every line where it was (so problems
/// are reported at the module's own lines): `import x from './y.js'` is
/// `var x = require('./y.js')`, `import { a, b as c }` takes them out
/// (`var { a, b: c } = require(...)`), `export function f` is followed by
/// `module.exports.f = f`, and `export default` is `module.exports =`.
/// None when the file has no `import` or `export` (a CommonJS file).
fn esm_to_cjs(source: &str, label: &str) -> Result<Option<String>> {
    if !(source.contains("export") || source.contains("import")) {
        return Ok(None);
    }
    let cm: Arc<SourceMap> = Default::default();
    let fm = cm.new_source_file(FileName::Custom(label.to_string()).into(), source.to_string());
    let mut parser = Parser::new(Syntax::Es(EsSyntax::default()), StringInput::from(&*fm), None);
    let Ok(module) = parser.parse_module() else { return Ok(None) };
    let has_esm = module.body.iter().any(|i| matches!(i, ModuleItem::ModuleDecl(_)));
    if !has_esm {
        return Ok(None);
    }
    let base = fm.start_pos.0;
    let at = |p: swc_core::common::BytePos| (p.0 - base) as usize;
    let text = |s: Span| &source[at(s.lo)..at(s.hi)];
    let fail = |s: Span, what: &str| {
        let line = cm.lookup_char_pos(s.lo).line;
        CompileError::new(format!("{}:{}: {} isn't supported yet", label, line, what))
    };
    // Replacements: (from, to, new text), in order.
    let mut edits: Vec<(usize, usize, String)> = Vec::new();
    // Each name a declaration gives, for `module.exports.name = name`.
    fn declared(d: &Decl) -> Vec<String> {
        match d {
            Decl::Fn(f) => vec![f.ident.sym.to_string()],
            Decl::Class(c) => vec![c.ident.sym.to_string()],
            Decl::Var(v) => v.decls.iter().filter_map(|d| match &d.name {
                Pat::Ident(i) => Some(i.id.sym.to_string()),
                _ => None,
            }).collect(),
            _ => vec![],
        }
    }
    let quote = |s: &Str| format!("{:?}", s.value.to_string_lossy());
    let lines_of = |s: &str| "\n".repeat(s.matches('\n').count());
    for item in &module.body {
        let ModuleItem::ModuleDecl(decl) = item else { continue };
        match decl {
            ModuleDecl::Import(i) => {
                if i.type_only {
                    edits.push((at(i.span.lo), at(i.span.hi), lines_of(text(i.span))));
                    continue;
                }
                let mut parts = Vec::new();
                let mut named = Vec::new();
                for spec in &i.specifiers {
                    match spec {
                        ImportSpecifier::Default(d) => parts.push(format!("var {} = require({});", d.local.sym, quote(&i.src))),
                        ImportSpecifier::Namespace(n) => parts.push(format!("var {} = require({});", n.local.sym, quote(&i.src))),
                        ImportSpecifier::Named(n) => {
                            let local = n.local.sym.to_string();
                            match &n.imported {
                                Some(ModuleExportName::Ident(x)) if *x.sym != *local => named.push(format!("{}: {}", x.sym, local)),
                                Some(ModuleExportName::Str(x)) => named.push(format!("{:?}: {}", x.value.to_string_lossy(), local)),
                                _ => named.push(local),
                            }
                        }
                    }
                }
                if !named.is_empty() {
                    parts.push(format!("var {{ {} }} = require({});", named.join(", "), quote(&i.src)));
                }
                if parts.is_empty() {
                    // `import './side-effect.js'`
                    parts.push(format!("require({});", quote(&i.src)));
                }
                edits.push((at(i.span.lo), at(i.span.hi), parts.join(" ") + lines_of(text(i.span)).as_str()));
            }
            ModuleDecl::ExportDecl(e) => {
                let names = declared(&e.decl);
                if names.is_empty() {
                    return Err(fail(e.span, "exporting a pattern or a type"));
                }
                // `export ` goes; the names are exported after it.
                edits.push((at(e.span.lo), at(e.decl.span().lo), String::new()));
                let after: Vec<String> = names.iter().map(|n| format!("module.exports.{} = {};", n, n)).collect();
                edits.push((at(e.span.hi), at(e.span.hi), format!(" {}", after.join(" "))));
            }
            ModuleDecl::ExportDefaultDecl(e) => match &e.decl {
                DefaultDecl::Fn(f) => {
                    // `export default function f() {}` is the function, exported.
                    edits.push((at(e.span.lo), at(f.function.span.lo).min(at(e.span.hi)), "module.exports = ".into()));
                    let _ = f;
                }
                DefaultDecl::Class(_) => edits.push((at(e.span.lo), at(e.span.lo) + text(e.span).find("class").unwrap_or(0), "module.exports = ".into())),
                _ => return Err(fail(e.span, "a default export of a type")),
            },
            ModuleDecl::ExportDefaultExpr(e) => {
                edits.push((at(e.span.lo), at(e.expr.span().lo), "module.exports = ".into()));
                if !text(e.span).trim_end().ends_with(';') {
                    edits.push((at(e.span.hi), at(e.span.hi), ";".into()));
                }
            }
            ModuleDecl::ExportNamed(e) if e.src.is_none() && !e.type_only => {
                let mut out = Vec::new();
                for spec in &e.specifiers {
                    let ExportSpecifier::Named(n) = spec else { return Err(fail(e.span, "this kind of export")) };
                    let name = |x: &ModuleExportName| match x {
                        ModuleExportName::Ident(i) => i.sym.to_string(),
                        ModuleExportName::Str(s) => s.value.to_string_lossy().to_string(),
                    };
                    let local = name(&n.orig);
                    let exported = n.exported.as_ref().map(name).unwrap_or_else(|| local.clone());
                    out.push(if exported == "default" { format!("module.exports = {};", local) } else { format!("module.exports.{} = {};", exported, local) });
                }
                edits.push((at(e.span.lo), at(e.span.hi), out.join(" ") + lines_of(text(e.span)).as_str()));
            }
            ModuleDecl::ExportNamed(e) if e.type_only => edits.push((at(e.span.lo), at(e.span.hi), lines_of(text(e.span)))),
            ModuleDecl::ExportNamed(e) => return Err(fail(e.span, "`export { ... } from` (passing on another module's names)")),
            ModuleDecl::ExportAll(e) => return Err(fail(e.span, "`export * from`")),
            other => return Err(fail(other.span(), "this kind of import or export")),
        }
    }
    edits.sort_by_key(|e| (e.0, e.1));
    let mut out = String::with_capacity(source.len());
    let mut pos = 0;
    for (from, to, with) in edits {
        if from < pos {
            continue;
        }
        out.push_str(&source[pos..from]);
        out.push_str(&with);
        pos = to;
    }
    out.push_str(&source[pos..]);
    Ok(Some(out))
}

/// `const f = (a, b) => ...` at a module's top is `function f(a, b) {...}`:
/// there an arrow has no `this` or `arguments` of its own to differ by.
fn top_arrows_to_functions(script: &mut Script) {
    for stmt in &mut script.body {
        let Stmt::Decl(Decl::Var(v)) = stmt else { continue };
        if v.decls.len() != 1 || !matches!(v.decls[0].name, Pat::Ident(_)) {
            continue;
        }
        let Some(Expr::Arrow(a)) = v.decls[0].init.as_deref() else { continue };
        let body = match &*a.body {
            BlockStmtOrExpr::BlockStmt(b) => b.clone(),
            BlockStmtOrExpr::Expr(e) => BlockStmt {
                span: e.span(),
                ctxt: Default::default(),
                stmts: vec![Stmt::Return(ReturnStmt { span: e.span(), arg: Some(e.clone()) })],
            },
        };
        let function = Function {
            params: a.params.iter().map(|p| Param { span: p.span(), decorators: vec![], pat: p.clone() }).collect(),
            decorators: vec![],
            span: a.span,
            ctxt: a.ctxt,
            body: Some(body),
            is_generator: a.is_generator,
            is_async: a.is_async,
            type_params: None,
            return_type: None,
        };
        v.decls[0].init = Some(Box::new(Expr::Fn(FnExpr { ident: None, function: Box::new(function) })));
    }
}

/// What the library port tells the test port: its functions and how many
/// parameters each takes, and which can throw.
#[derive(Clone)]
pub struct Library {
    /// The module the library's file became (`negotiator`, `negotiator_libCharset`).
    module: String,
    /// The module's export: a function called `name` (or, for a JSON file,
    /// the variable `value`).
    name: String,
    /// `exports.key = value`: variables of the module, read as `m.key`.
    values: HashSet<String>,
    /// Functions that read `arguments`: they take every argument, as a list, last.
    variadic: HashSet<String>,
    arity: HashMap<String, usize>,
    throwing: HashSet<String>,
    /// Constructors with prototype methods: class → method → function.
    classes: HashMap<String, HashMap<String, String>>,
}

/// The library's files, ported each into its own module.
struct Modules {
    dir: PathBuf,
    package: String,
    done: HashMap<PathBuf, Rc<Library>>,
    stack: Vec<PathBuf>,
    /// Each module, its source file, its code and its package, in the order ported.
    code: Vec<(String, String, String, String)>,
}

impl Modules {
    fn port(&mut self, file: &Path, module: &str) -> Result<Rc<Library>> {
        if let Some(lib) = self.done.get(file) {
            return Ok(lib.clone());
        }
        let (root, package) = self.owner(file);
        let label = if root == canonical(&self.dir) { file_label(file, &self.dir) } else { format!("{}/{}", package, file_label(file, &root)) };
        if self.stack.iter().any(|f| f == file) {
            return Err(CompileError::new(format!("{}: files that require each other in a circle can't be ported yet", label)));
        }
        let source = std::fs::read_to_string(file).map_err(|e| CompileError::new(format!("couldn't read {}: {}", file.display(), e)))?;
        // `require('./db.json')`: its value, parsed when the module loads.
        if file.extension().is_some_and(|x| x == "json") {
            if serde_json::from_str::<serde_json::Value>(&source).is_err() {
                return Err(CompileError::new(format!("{}: this isn't JSON", label)));
            }
            let lib = Rc::new(Library {
                module: module.to_string(),
                name: "value".into(),
                values: HashSet::from(["value".to_string()]),
                variadic: HashSet::new(),
                arity: HashMap::new(),
                throwing: HashSet::new(),
                classes: HashMap::new(),
            });
            self.done.insert(file.to_path_buf(), lib.clone());
            self.code.push((module.to_string(), label, format!("var value: Any = json.parse({})\n", quote(source.trim_end())), package));
            return Ok(lib);
        }
        self.stack.push(file.to_path_buf());
        let result = port_library(self, file, &source, &label, module);
        self.stack.pop();
        let (lib, code) = result?;
        let lib = Rc::new(lib);
        self.done.insert(file.to_path_buf(), lib.clone());
        // `module.exports = require('./x')`: importers use x itself.
        if lib.module == module {
            self.code.push((module.to_string(), label, code, package));
        }
        Ok(lib)
    }

    /// `require('./lib/charset')` from `from`: the file. A bare name
    /// (`require('content-type')`) is a package in a `node_modules` folder
    /// here or further up, as Node finds it.
    fn resolve(&self, from: &Path, spec: &str) -> Option<PathBuf> {
        if spec.starts_with('.') || spec.starts_with('/') {
            return file_at(&from.parent()?.join(spec));
        }
        let mut dir = from.parent();
        while let Some(d) = dir {
            let base = d.join("node_modules").join(spec);
            if base.join("package.json").is_file() {
                if let Some(main) = package_main(&base) {
                    return Some(main);
                }
            }
            if let Some(f) = file_at(&base) {
                return Some(f);
            }
            dir = d.parent();
        }
        None
    }

    /// The package a file belongs to: the nearest folder above it with a
    /// `package.json`, and the package's name.
    fn owner(&self, file: &Path) -> (PathBuf, String) {
        let top = canonical(&self.dir);
        let mut dir = file.parent();
        while let Some(d) = dir {
            if d == top {
                break;
            }
            if let Some(name) = package_name(d) {
                return (d.to_path_buf(), name);
            }
            dir = d.parent();
        }
        (top.clone(), package_name(&top).unwrap_or_else(|| self.package.clone()))
    }

    /// The module a library file becomes: `<package>_<path>`, or for a
    /// package it depends on, `<dependency>` (its main file) or
    /// `<dependency>_<path>`.
    fn module_for(&self, file: &Path) -> String {
        let (root, package) = self.owner(file);
        let prefix = if root == canonical(&self.dir) { self.package.clone() } else { identifier_for(&package) };
        if root != canonical(&self.dir) && package_main(&root).as_deref() == Some(file) {
            return prefix;
        }
        let rel = file.strip_prefix(&root).unwrap_or(file).with_extension("");
        let rel = rel.display().to_string().replace(['/', '\\'], "_");
        format!("{}_{}", prefix, identifier_for(&rel))
    }
}

fn canonical(p: &Path) -> PathBuf {
    std::fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf())
}

/// `./x` as Node finds it: the file, `.js` added, or the folder's `index.js`.
fn file_at(base: &Path) -> Option<PathBuf> {
    [base.to_path_buf(), base.with_extension("js"), PathBuf::from(format!("{}.js", base.display())), base.join("index.js")]
        .into_iter()
        .find(|p| p.is_file())
        .map(|p| canonical(&p))
}

/// The `name` in a folder's `package.json`.
fn package_name(dir: &Path) -> Option<String> {
    let text = std::fs::read_to_string(dir.join("package.json")).ok()?;
    let manifest: serde_json::Value = serde_json::from_str(&text).ok()?;
    manifest["name"].as_str().map(String::from)
}

/// A package's main file: its `main`, or `index.js`.
fn package_main(dir: &Path) -> Option<PathBuf> {
    let text = std::fs::read_to_string(dir.join("package.json")).ok()?;
    let manifest: serde_json::Value = serde_json::from_str(&text).ok()?;
    file_at(&dir.join(manifest["main"].as_str().unwrap_or("index.js")))
}

/// `F.prototype.m = X`: F, m and X.
fn prototype_assign(e: &Expr) -> Option<(String, String, &Expr)> {
    let Expr::Assign(a) = e else { return None };
    let AssignTarget::Simple(SimpleAssignTarget::Member(m)) = &a.left else { return None };
    let MemberProp::Ident(method) = &m.prop else { return None };
    let class = prototype_of(&m.obj)?;
    (a.op == AssignOp::Assign).then(|| (class, method.sym.to_string(), &*a.right))
}

/// `F.prototype`: F.
fn prototype_of(e: &Expr) -> Option<String> {
    let Expr::Member(m) = e else { return None };
    let (Expr::Ident(c), MemberProp::Ident(p)) = (&*m.obj, &m.prop) else { return None };
    (&*p.sym == "prototype").then(|| c.sym.to_string())
}

/// Port one CommonJS file of the library: its functions (one of them the
/// export), constructors with prototype methods, and the files it requires.
fn port_library(modules: &mut Modules, file: &Path, source: &str, label: &str, name: &str) -> Result<(Library, String)> {
    let (mut script, cm) = parse(source, label)?;
    top_arrows_to_functions(&mut script);
    let mut p = Porter::new(cm, label);
    let mut imports_code = String::new();
    let module = name.to_string();

    // The functions, and which one is the export.
    let mut funcs: Vec<(String, &Function)> = Vec::new();
    let mut rest: Vec<&Stmt> = Vec::new();
    let mut export = name.to_string();
    // `exports.parse = parse`: a module of functions (with or without a main one).
    let mut named = false;
    let mut classes: HashMap<String, HashMap<String, String>> = HashMap::new();
    let mut aliases: Vec<(String, String, String)> = Vec::new();
    let mut forward: Option<Rc<Library>> = None;
    let mut renamed: Vec<(String, String)> = Vec::new();
    for stmt in &script.body {
        // `var extname = require('path').extname`: one of Node's own.
        if let Stmt::Decl(Decl::Var(v)) = stmt {
            if v.decls.iter().all(|d| d.init.as_deref().and_then(node_builtin).is_some()) {
                for d in &v.decls {
                    if let (Pat::Ident(i), Some(f)) = (&d.name, d.init.as_deref().and_then(node_builtin)) {
                        p.builtins.insert(i.id.sym.to_string(), f.to_string());
                    }
                }
                continue;
            }
        }
        // `var x = require('./y')`: the module y, ported first.
        if let Stmt::Decl(Decl::Var(v)) = stmt {
            if v.decls.iter().all(|d| d.init.as_deref().and_then(required).is_some_and(|r| r.starts_with('.') || modules.resolve(file, &r).is_some())) {
                for d in &v.decls {
                    let Some(spec) = d.init.as_deref().and_then(required) else { continue };
                    if !matches!(&d.name, Pat::Ident(_) | Pat::Object(_)) {
                        continue;
                    }
                    let Some(target) = modules.resolve(file, &spec) else {
                        p.unsupported(d.span, &format!("requiring `{}`, which isn't there", spec));
                        continue;
                    };
                    let module = modules.module_for(&target);
                    let lib = modules.port(&target, &module)?;
                    let alias = escape_name(&format!("m_{}", identifier_for(&spec.replace(['.', '/'], "_"))));
                    if !imports_code.contains(&format!(" as {}\n", alias)) {
                        let _ = writeln!(imports_code, "import \"./{}.ely\" as {}", lib.module, alias);
                    }
                    match &d.name {
                        Pat::Ident(i) => {
                            p.imports.insert(i.id.sym.to_string(), Import { alias, lib });
                        }
                        // `const { a, b: c } = require('./y')`: y's functions, by name here.
                        Pat::Object(o) => {
                            for prop in &o.props {
                                let (local, member) = match prop {
                                    ObjectPatProp::Assign(a) if a.value.is_none() => (a.key.sym.to_string(), a.key.sym.to_string()),
                                    ObjectPatProp::KeyValue(kv) => match (&kv.key, &*kv.value) {
                                        (PropName::Ident(k), Pat::Ident(v)) => (v.id.sym.to_string(), k.sym.to_string()),
                                        (PropName::Str(k), Pat::Ident(v)) => (v.id.sym.to_string(), k.value.to_string_lossy().to_string()),
                                        _ => {
                                            p.unsupported(d.span, "a nested pattern in what's taken from a module");
                                            continue;
                                        }
                                    },
                                    _ => {
                                        p.unsupported(d.span, "a default or `...rest` in what's taken from a module");
                                        continue;
                                    }
                                };
                                let f = escape_name(&member);
                                if !lib.arity.contains_key(&f) {
                                    p.unsupported(d.span, &format!("`{}`, which `{}` doesn't have as a function", member, spec));
                                    continue;
                                }
                                p.picked.insert(local, (alias.clone(), lib.clone(), f));
                            }
                        }
                        _ => {}
                    }
                }
                continue;
            }
        }
        match stmt {
            Stmt::Decl(Decl::Fn(f)) => funcs.push((escape_name(&f.ident.sym), &f.function)),
            // `var shout = function (s) {...}`: a function of the module too.
            Stmt::Decl(Decl::Var(v))
                if v.decls.len() == 1 && matches!((&v.decls[0].name, v.decls[0].init.as_deref()), (Pat::Ident(_), Some(Expr::Fn(_)))) =>
            {
                let (Pat::Ident(i), Some(Expr::Fn(f))) = (&v.decls[0].name, v.decls[0].init.as_deref()) else { unreachable!() };
                funcs.push((escape_name(&i.id.sym), &f.function))
            }
            Stmt::Expr(ExprStmt { expr, .. }) if is_directive(expr) => {}
            // `F.prototype.m = function () {...}`, or another method's name.
            Stmt::Expr(ExprStmt { expr, .. }) if prototype_assign(expr).is_some() => {
                let (class, method, value) = prototype_assign(expr).expect("checked");
                match value {
                    Expr::Fn(f) => {
                        let func = escape_name(&format!("{}_{}", class, method));
                        classes.entry(class.clone()).or_default().insert(method, func.clone());
                        funcs.push((func, &f.function));
                    }
                    Expr::Member(m) if prototype_of(&m.obj).as_deref() == Some(class.as_str()) => match &m.prop {
                        MemberProp::Ident(other) => aliases.push((class, method, other.sym.to_string())),
                        _ => p.unsupported(m.span, "a computed method name"),
                    },
                    other => p.unsupported(other.span(), "a method that isn't a function"),
                }
            }
            Stmt::Expr(ExprStmt { expr, .. }) => match (module_export(expr), named_export(expr)) {
                // `module.exports = require('./db.json')`: that module, as it is.
                (Some(e), _) if required(e).is_some() => {
                    let spec = required(e).expect("checked");
                    let Some(target) = modules.resolve(file, &spec) else {
                        p.unsupported(e.span(), &format!("requiring `{}`, which isn't there", spec));
                        continue;
                    };
                    let module = modules.module_for(&target);
                    forward = Some(modules.port(&target, &module)?);
                }
                (Some(Expr::Fn(f)), _) => funcs.push((name.to_string(), &f.function)),
                (Some(Expr::Ident(i)), _) => export = escape_name(&i.sym),
                (Some(other), _) => p.unsupported(other.span(), "an export that isn't a function"),
                // `module.exports.parse = parse`: every function is the module's.
                // `module.exports.is = typeis`: `is` too.
                (None, Some((key, Expr::Ident(f)))) => {
                    named = true;
                    if key != &*f.sym {
                        renamed.push((escape_name(&key), escape_name(&f.sym)));
                    }
                }
                (None, Some((key, Expr::Fn(f)))) => {
                    named = true;
                    funcs.push((escape_name(&key), &f.function))
                }
                // `exports.types = {}`: a variable of the module.
                (None, Some((key, _))) => {
                    named = true;
                    p.values.insert(escape_name(&key));
                    rest.push(stmt)
                }
                (None, None) => rest.push(stmt),
            },
            _ => rest.push(stmt),
        }
    }
    if let Some(lib) = forward {
        if funcs.is_empty() && rest.is_empty() && !named {
            p.finish()?;
            return Ok(((*lib).clone(), String::new()));
        }
        p.unsupported(script.span, "`module.exports = require(...)` beside other code");
    }
    for (class, method, other) in aliases {
        let methods = classes.entry(class).or_default();
        match methods.get(&other).cloned() {
            Some(func) => {
                methods.insert(method, func);
            }
            None => p.unsupported(script.span, &format!("the method `{}` named after `{}`, which comes later", method, other)),
        }
    }
    if !funcs.iter().any(|(n, _)| *n == export) && named {
        export = String::new();
    }
    // `new F(...)` of a package function with no prototype methods: a class too.
    let mut scan = Scan::default();
    for (_, f) in &funcs {
        f.body.iter().flat_map(|b| &b.stmts).for_each(|s| scan.stmt(s));
    }
    rest.iter().for_each(|s| scan.stmt(s));
    for (n, _) in &funcs {
        if scan.constructed.contains(n) {
            classes.entry(n.clone()).or_default();
        }
    }
    let name = export.as_str();
    if !name.is_empty() && !funcs.iter().any(|(n, _)| n == name) {
        return Err(CompileError::new(format!("{}: the module doesn't export a function (`module.exports = function ...`)", label)));
    }
    // Constructors and methods take `this` first.
    let mut methods: HashSet<String> = classes.values().flat_map(|m| m.values().cloned()).collect();
    methods.extend(classes.keys().cloned());
    for (n, f) in &funcs {
        p.arity.insert(n.clone(), f.params.len() + methods.contains(n) as usize);
        if uses_arguments(f) {
            if methods.contains(n) {
                p.unsupported(f.span, "a method that reads `arguments`");
            }
            p.variadic.insert(n.clone());
        }
    }
    for (key, f) in &renamed {
        match p.arity.get(f).copied() {
            Some(n) => {
                p.arity.insert(key.clone(), n);
                if p.variadic.contains(f) {
                    p.variadic.insert(key.clone());
                }
            }
            None => p.unsupported(script.span, &format!("exporting `{}`, which isn't a function of the module", f)),
        }
    }
    for class in classes.keys() {
        if let Some((_, f)) = funcs.iter().find(|(n, _)| n == class) {
            p.arity.insert(format!("{}_new", class), f.params.len());
        }
    }
    let mut imported: HashSet<String> = p.imports.iter().filter(|(_, i)| i.lib.throwing.contains(&i.lib.name)).map(|(b, _)| escape_name(b)).collect();
    for (binding, i) in &p.imports {
        imported.extend(i.lib.throwing.iter().map(|f| format!("{}.{}", binding, f)));
    }
    p.throwing = throwing(&funcs, &imported);
    for (key, f) in &renamed {
        if p.throwing.contains(f) {
            p.throwing.insert(key.clone());
        }
    }
    for class in classes.keys() {
        if p.throwing.contains(class) {
            p.throwing.insert(format!("{}_new", class));
        }
    }
    for (class, m) in &classes {
        for (method, func) in m {
            p.methods.entry(method.clone()).or_default().push(func.clone());
        }
        p.classes.insert(class.clone(), class.clone());
    }

    for stmt in rest {
        p.top_stmt(stmt);
    }
    if !p.out.is_empty() {
        p.out.push('\n');
    }
    for (n, f) in &funcs {
        p.this_scope = methods.contains(n);
        p.function(n, f);
        p.this_scope = false;
        if classes.contains_key(n) {
            p.constructor(n, f.params.len());
        }
    }
    // `module.exports.is = typeis`: `is` calls `typeis`.
    for (key, f) in &renamed {
        let n = p.arity.get(f).copied().unwrap_or(0);
        let mut params: Vec<String> = (0..n).map(|i| format!("a{}", i)).collect();
        if p.variadic.contains(f) {
            params.push("arguments_".into());
        }
        let throws = if p.throwing.contains(f) { " throws" } else { "" };
        let typed: Vec<String> = params.iter().map(|a| format!("{}: Any", a)).collect();
        p.line(&format!("func {}({}){} -> Any {{", key, typed.join(", "), throws));
        p.line(&format!("    return {}({})", f, params.join(", ")));
        p.line("}");
        p.out.push('\n');
    }
    p.finish()?;
    let code = if imports_code.is_empty() { p.out } else { format!("{}\n{}", imports_code, p.out) };
    Ok((Library { module, name: name.to_string(), values: p.values, variadic: p.variadic, arity: p.arity, throwing: p.throwing, classes }, code))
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

/// A parameter's name: `x`, or `x = default`.
fn param_name(p: &Pat) -> Option<String> {
    match p {
        Pat::Ident(i) => Some(i.id.sym.to_string()),
        Pat::Assign(a) => a.left.as_ident().map(|i| i.id.sym.to_string()),
        _ => None,
    }
}

/// `Array.prototype.slice`.
fn is_array_slice(e: &Expr) -> bool {
    let Expr::Member(m) = e else { return false };
    let Expr::Member(proto) = &*m.obj else { return false };
    matches!(&m.prop, MemberProp::Ident(p) if &*p.sym == "slice")
        && matches!(&proto.prop, MemberProp::Ident(p) if &*p.sym == "prototype")
        && matches!(&*proto.obj, Expr::Ident(i) if &*i.sym == "Array")
}

/// Does the function read `arguments` (its own, not an inner function's)?
fn uses_arguments(f: &Function) -> bool {
    use swc_core::ecma::visit::{Visit, VisitWith};
    struct Find(bool);
    impl Visit for Find {
        fn visit_ident(&mut self, i: &Ident) {
            self.0 |= &*i.sym == "arguments";
        }
        fn visit_function(&mut self, _: &Function) {}
    }
    let mut find = Find(false);
    if let Some(b) = &f.body {
        b.visit_with(&mut find);
    }
    find.0
}

/// `exports` or `module.exports`.
fn is_exports(e: &Expr) -> bool {
    match e {
        Expr::Ident(i) => &*i.sym == "exports",
        Expr::Member(m) => matches!(&*m.obj, Expr::Ident(i) if &*i.sym == "module") && matches!(&m.prop, MemberProp::Ident(p) if &*p.sym == "exports"),
        _ => false,
    }
}

/// `require('path').extname`: the runtime's function for it.
fn node_builtin(e: &Expr) -> Option<&'static str> {
    let Expr::Member(m) = e else { return None };
    let MemberProp::Ident(p) = &m.prop else { return None };
    match (required(&m.obj)?.as_str(), &*p.sym) {
        ("path", "extname") => Some("js.extname"),
        _ => None,
    }
}

/// `'use strict';`
fn is_directive(e: &Expr) -> bool {
    matches!(e, Expr::Lit(Lit::Str(_)))
}

/// The functions that can throw: those with a `throw`, and those that call one.
fn throwing(funcs: &[(String, &Function)], imported: &HashSet<String>) -> HashSet<String> {
    let mut throws: HashSet<String> = imported.clone();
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
            return throws.difference(imported).cloned().collect();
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
    /// `var`s declared anywhere in the body (not in functions inside it).
    declared: Vec<String>,
    /// Functions used with `new F(...)`.
    constructed: HashSet<String>,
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
            Stmt::Decl(Decl::Var(v)) => self.var(v),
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
                    self.var(v);
                }
                f.test.iter().for_each(|e| self.expr(e));
                f.update.iter().for_each(|e| self.expr(e));
                self.stmt(&f.body);
            }
            // What a `try` with a `catch` throws (or calls that throw) is caught.
            Stmt::Try(t) => {
                let mut inner = Scan::default();
                t.block.stmts.iter().for_each(|s| inner.stmt(s));
                if t.handler.is_none() {
                    self.throws |= inner.throws;
                    self.calls.extend(inner.calls);
                }
                self.assigned.extend(inner.assigned);
                self.constructed.extend(inner.constructed);
                for d in inner.declared {
                    if !self.declared.contains(&d) {
                        self.declared.push(d);
                    }
                }
                if let Some(h) = &t.handler {
                    h.body.stmts.iter().for_each(|s| self.stmt(s));
                }
                if let Some(f) = &t.finalizer {
                    f.stmts.iter().for_each(|s| self.stmt(s));
                }
            }
            _ => {}
        }
    }

    fn var(&mut self, v: &VarDecl) {
        for d in &v.decls {
            let names: Vec<String> = match &d.name {
                Pat::Ident(i) => vec![i.id.sym.to_string()],
                Pat::Array(a) => a.elems.iter().flatten().filter_map(|p| p.as_ident()).map(|i| i.id.sym.to_string()).collect(),
                _ => Vec::new(),
            };
            for n in names {
                if !self.declared.contains(&n) {
                    self.declared.push(n);
                }
            }
            d.init.iter().for_each(|e| self.expr(e));
        }
    }

    fn expr(&mut self, e: &Expr) {
        match e {
            Expr::Call(c) => {
                if let Callee::Expr(callee) = &c.callee {
                    if let Expr::Ident(i) = &**callee {
                        self.calls.insert(escape_name(&i.sym));
                    } else {
                        // `exports.lookup(x)` is the module's `lookup`;
                        // `contentType.parse(x)` is `contentType.parse`.
                        if let Expr::Member(m) = &**callee {
                            if let (Expr::Ident(o), MemberProp::Ident(p)) = (&*m.obj, &m.prop) {
                                match &*o.sym {
                                    "exports" => self.calls.insert(escape_name(&p.sym)),
                                    o => self.calls.insert(format!("{}.{}", o, escape_name(&p.sym))),
                                };
                            }
                        }
                        self.expr(callee);
                    }
                }
                c.args.iter().for_each(|a| self.expr(&a.expr));
            }
            Expr::Assign(a) => {
                match &a.left {
                    AssignTarget::Simple(SimpleAssignTarget::Ident(i)) => {
                        self.assigned.insert(i.id.sym.to_string());
                    }
                    AssignTarget::Simple(SimpleAssignTarget::Member(m)) => self.expr(&Expr::Member(m.clone())),
                    _ => {}
                }
                self.expr(&a.right);
            }
            Expr::Update(u) => {
                if let Expr::Ident(i) = &*u.arg {
                    self.assigned.insert(i.sym.to_string());
                }
            }
            Expr::Seq(q) => q.exprs.iter().for_each(|e| self.expr(e)),
            Expr::Tpl(t) => t.exprs.iter().for_each(|e| self.expr(e)),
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
            Expr::Member(m) => {
                self.expr(&m.obj);
                if let MemberProp::Computed(c) = &m.prop {
                    self.expr(&c.expr);
                }
            }
            Expr::New(n) => {
                if let Expr::Ident(i) = &*n.callee {
                    self.calls.insert(escape_name(&i.sym));
                    self.constructed.insert(escape_name(&i.sym));
                }
                n.args.iter().flatten().for_each(|a| self.expr(&a.expr));
            }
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

/// A scope in the tests: an index into `Porter::frames` (None: the file's).
type Scope = Option<usize>;

/// A module bound with `require`: its alias here and what it has.
struct Import {
    alias: String,
    lib: Rc<Library>,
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
    /// Names bound to another module with `require`.
    imports: HashMap<String, Import>,
    /// Names taken out of another module: `const { a, b: c } = require('./y')`
    /// (or `import { a, b as c } from './y.js'`): the module's alias, what it
    /// has, and the function's name there.
    picked: HashMap<String, (String, Rc<Library>, String)>,
    /// This module's methods (method → functions) and constructors.
    methods: HashMap<String, Vec<String>>,
    classes: HashMap<String, String>,
    /// Porting a constructor or method (or a test), where `this` is `this_`.
    this_scope: bool,
    /// The function's `var`s, declared at its top (JavaScript's scope).
    scopes: Vec<HashSet<String>>,
    /// The parameters of the functions we're in.
    params: Vec<HashSet<String>>,
    /// What `x++` inside the statement being ported does after it.
    post: Vec<String>,
    /// Inside a branch of `?:`, `||` or `&&`, where a change can't move out.
    branch: usize,
    /// In the tests: the scopes of helpers being expanded (names their
    /// parameters stand for, and the scope each expression belongs to; and
    /// the scope around), and the scope of what's being ported.
    frames: Vec<(HashMap<String, (Expr, Scope)>, Scope)>,
    visible: Scope,
    /// In the tests: the library, and the test file's helper functions.
    lib: Option<Rc<Library>>,
    helpers: HashMap<String, Function>,
    /// Names bound to a regular expression: its pattern and flags.
    regexes: HashMap<String, (String, String)>,
    /// In the tests: values a `describe` shares, moved to the top.
    hoisted: HashSet<String>,
    /// In the tests: names bound to an array written out (`var types = [...]`).
    arrays: HashMap<String, Vec<Expr>>,
    /// Counter for names the port makes up (`threw1`, ...).
    fresh: usize,
    /// The loops we're in: what a `continue` runs first (a `for`'s update).
    loops: Vec<Vec<String>>,
    /// `var m = re.exec(text)`: m's pattern, flags and text, for `m.index`.
    matches: HashMap<String, (String, String, String)>,
    /// `exports.key = value` in this module: its variables.
    values: HashSet<String>,
    /// Names bound to Node's own functions: name → the runtime's.
    builtins: HashMap<String, String>,
    /// Functions that read `arguments`.
    variadic: HashSet<String>,
    /// Top-level calls so far, each kept in a variable.
    inits: usize,
    /// The `catch`es we're in: the names their errors are bound to.
    caught: Vec<String>,
    /// In the tests: names bound to `require('deep-equal')`.
    deep_equal: HashSet<String>,
    /// `m = re.exec(text)` where re has `g` or `y`: re's state, for `m.index`.
    exec_states: HashMap<String, String>,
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
            imports: HashMap::new(),
            picked: HashMap::new(),
            methods: HashMap::new(),
            classes: HashMap::new(),
            this_scope: false,
            scopes: Vec::new(),
            params: Vec::new(),
            post: Vec::new(),
            branch: 0,
            frames: Vec::new(),
            visible: None,
            lib: None,
            helpers: HashMap::new(),
            regexes: HashMap::new(),
            hoisted: HashSet::new(),
            arrays: HashMap::new(),
            exec_states: HashMap::new(),
            deep_equal: HashSet::new(),
            caught: Vec::new(),
            values: HashSet::new(),
            builtins: HashMap::new(),
            inits: 0,
            variadic: HashSet::new(),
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
                        // With `g` or `y`, `exec` starts at `lastIndex`: kept here.
                        if r.flags.contains('g') || r.flags.contains('y') {
                            self.line(&format!("var {}_state: Any = js.regexState()", escape_name(&i.id.sym)));
                        }
                    }
                }
            }
            Stmt::Decl(Decl::Var(v)) => self.var_decl(v, true),
            Stmt::Empty(_) => {}
            // `exports.types = {}`: the module's variable `types`.
            Stmt::Expr(ExprStmt { expr, .. }) if named_export(expr).is_some() => {
                let (key, value) = named_export(expr).expect("checked");
                let (v, _) = self.expr(value);
                self.line(&format!("var {}: Any = {}", escape_name(&key), v));
            }
            // `populateMaps(...)` when the module loads: kept in a variable,
            // as a module runs only declarations.
            Stmt::Expr(ExprStmt { expr, .. }) if matches!(&**expr, Expr::Call(_)) => {
                let (v, _) = self.expr(expr);
                self.inits += 1;
                self.line(&format!("var init{}: Any = {}", self.inits, v));
            }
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
        if self.this_scope {
            params.push("this_: Any".to_string());
        }
        let names: HashSet<String> = f.params.iter().filter_map(|p| param_name(&p.pat)).collect();
        for p in &f.params {
            match &p.pat {
                // `source = 'default'`: what an `undefined` argument becomes.
                Pat::Assign(a) if a.left.as_ident().is_some() => {
                    let n = escape_name(&a.left.as_ident().expect("checked").id.sym);
                    let (d, _) = self.expr(&a.right);
                    params.push(format!("{}_: Any", n));
                    copies.push(format!("var {}: Any = if {}_ == nil {{ {} }} else {{ {}_ }}", n, n, d, n));
                }
                Pat::Ident(i) => {
                    let n = escape_name(&i.id.sym);
                    // A parameter can't be changed in Elysium: change a copy.
                    if scan.assigned.contains(&*i.id.sym) || scan.declared.contains(&i.id.sym.to_string()) {
                        params.push(format!("{}_: Any", n));
                        copies.push(format!("var {}: Any = {}_", n, n));
                    } else {
                        params.push(format!("{}: Any", n));
                    }
                }
                other => self.unsupported(other.span(), "a parameter that isn't a plain name"),
            }
        }
        if self.variadic.contains(name) {
            params.push("arguments_: Any".into());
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
        // A `var` belongs to the whole function, as in JavaScript.
        let hoisted = self.hoist(&scan.declared, &names);
        self.scopes.push(hoisted);
        self.params.push(names.clone());
        let saved = (std::mem::take(&mut self.post), std::mem::replace(&mut self.branch, 0));
        let stmts = f.body.as_ref().map(|b| b.stmts.as_slice()).unwrap_or(&[]);
        self.stmts(stmts);
        if !stmts.last().is_some_and(ends) {
            self.line("return nil");
        }
        (self.post, self.branch) = saved;
        self.scopes.pop();
        self.params.pop();
        self.depth -= 1;
        self.line("}");
        self.out.push('\n');
    }

    /// Declare a function's `var`s at its top: the names it gets.
    fn hoist(&mut self, declared: &[String], params: &HashSet<String>) -> HashSet<String> {
        let mut names = HashSet::new();
        for n in declared {
            if !params.contains(n) {
                self.line(&format!("var {}: Any = nil", escape_name(n)));
            }
            names.insert(n.clone());
        }
        names
    }

    /// `new F(...)`: a record of class F that F's body fills in, unless
    /// F returns an object of its own.
    fn constructor(&mut self, class: &str, params: usize) {
        let names: Vec<String> = (0..params).map(|i| format!("a{}", i)).collect();
        let throws = if self.throwing.contains(class) { " throws" } else { "" };
        let typed: Vec<String> = names.iter().map(|n| format!("{}: Any", n)).collect();
        self.line(&format!("func {}_new({}){} -> Any {{", class, typed.join(", "), throws));
        self.depth += 1;
        self.line(&format!("var this_: Any = {{\"__class\": {}}}", quote(class)));
        let mut args = vec!["this_".to_string()];
        args.extend(names);
        self.line(&format!("var result: Any = {}({})", class, args.join(", ")));
        self.line("if js.typeof(result) == \"object\" && !js.nullish(result) {");
        self.line("    return result");
        self.line("}");
        self.line("return this_");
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
            // `const [type, subtype] = text.split('/')`: the list's items.
            if let (Pat::Array(a), Some(init)) = (&d.name, &d.init) {
                if a.elems.iter().all(|e| e.as_ref().is_none_or(|p| p.as_ident().is_some())) {
                    let (value, _) = self.expr(init);
                    self.fresh += 1;
                    let list = format!("items{}", self.fresh);
                    self.line(&format!("var {}: Any = {}", list, value));
                    for (k, e) in a.elems.iter().enumerate() {
                        let Some(p) = e else { continue };
                        let n = &p.as_ident().expect("checked").id.sym;
                        let item = format!("js.get({}, {})", list, k);
                        if !top && self.scopes.last().is_some_and(|s| s.contains(&**n)) {
                            self.line(&format!("{} = {}", escape_name(n), item));
                        } else {
                            self.line(&format!("var {}: Any = {}", escape_name(n), item));
                        }
                    }
                    continue;
                }
            }
            let Pat::Ident(i) = &d.name else {
                self.unsupported(d.span, "destructuring");
                continue;
            };
            let value = match &d.init {
                Some(e) => self.expr(e).0,
                None => "nil".into(),
            };
            self.remember_match(&i.id.sym, d.init.as_deref());
            if !top && self.scopes.last().is_some_and(|s| s.contains(&*i.id.sym)) {
                if d.init.is_some() {
                    self.line(&format!("{} = {}", escape_name(&i.id.sym), value));
                }
                continue;
            }
            let keyword = if top && v.kind == VarDeclKind::Const { "let" } else { "var" };
            self.line(&format!("{} {}: Any = {}", keyword, escape_name(&i.id.sym), value));
        }
    }

    /// Remember `name = re.exec(text)` (text a name) so `name.index` can be found again.
    fn remember_match(&mut self, name: &str, value: Option<&Expr>) {
        // Assigning to either name makes what we knew about it stale.
        self.matches.retain(|m, (_, _, text)| m != name && text != name);
        self.exec_states.remove(name);
        let Some(Expr::Call(c)) = value else { return };
        let Callee::Expr(callee) = &c.callee else { return };
        let Expr::Member(m) = &**callee else { return };
        if !matches!(&m.prop, MemberProp::Ident(p) if &*p.sym == "exec") || c.args.len() != 1 {
            return;
        }
        if let Some(state) = self.regex_state(&m.obj) {
            self.exec_states.insert(name.to_string(), state);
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

    /// A statement, then what its `x++`s do after it.
    fn stmt(&mut self, s: &Stmt) {
        let mark = self.post.len();
        self.stmt_inner(s);
        let after = self.post.split_off(mark);
        match s {
            _ if after.is_empty() => {}
            Stmt::Expr(_) | Stmt::Decl(_) => after.iter().for_each(|l| self.line(l)),
            Stmt::Return(_) => {}
            other => self.unsupported(other.span(), "`x++` inside the test of this statement"),
        }
    }

    fn stmt_inner(&mut self, s: &Stmt) {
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
                        let at = self.out.len();
                        let test = self.cond(&next.test);
                        if self.out.len() != at {
                            self.unsupported(next.span, "a change inside the test of an `else if`");
                        }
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
            // `try { } catch (e) { } finally { }`: Elysium's own.
            Stmt::Try(t) => {
                self.line("try {");
                self.depth += 1;
                self.stmts(&t.block.stmts);
                self.depth -= 1;
                if let Some(h) = &t.handler {
                    let name = match &h.param {
                        Some(Pat::Ident(i)) => escape_name(&i.id.sym),
                        None => {
                            self.fresh += 1;
                            format!("caught{}", self.fresh)
                        }
                        Some(other) => {
                            self.unsupported(other.span(), "a `catch` that takes its error apart");
                            "e".into()
                        }
                    };
                    self.line(&format!("}} catch {} {{", name));
                    self.depth += 1;
                    self.caught.push(name.clone());
                    self.stmts(&h.body.stmts);
                    self.caught.pop();
                    self.depth -= 1;
                }
                if let Some(f) = &t.finalizer {
                    self.line("} finally {");
                    self.depth += 1;
                    self.stmts(&f.stmts);
                    self.depth -= 1;
                }
                self.line("}");
            }
            Stmt::While(w) => {
                // A test that changes something runs at the top of each turn.
                let saved = std::mem::take(&mut self.out);
                self.depth += 1;
                let test = self.cond(&w.test);
                self.depth -= 1;
                let before = std::mem::replace(&mut self.out, saved);
                if before.is_empty() {
                    self.line(&format!("while {} {{", test));
                } else {
                    self.line("while true {");
                    self.out.push_str(&before);
                    self.line(&format!("    if !{} {{", wrap(&test)));
                    self.line("        break");
                    self.line("    }");
                }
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
                    Some(VarDeclOrExpr::Expr(e)) => match &**e {
                        Expr::Seq(q) => q.exprs.iter().for_each(|e| self.expr_stmt(e)),
                        e => self.expr_stmt(e),
                    },
                    None => {}
                }
                let at = self.out.len();
                let test = match &f.test {
                    Some(t) => self.cond(t),
                    None => "true".into(),
                };
                if self.out.len() != at {
                    self.unsupported(f.span, "a change inside the test of a `for`");
                }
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
        // Without `default`, another value does nothing (Elysium wants it said).
        if sw.cases.iter().all(|c| c.test.is_some()) {
            self.line("else {");
            self.line("}");
        }
        self.depth -= 1;
        self.line("}");
    }

    fn expr_stmt(&mut self, e: &Expr) {
        match e {
            Expr::Seq(q) => q.exprs.iter().for_each(|e| self.expr_stmt(e)),
            Expr::Assign(a) => {
                if let AssignTarget::Simple(SimpleAssignTarget::Member(m)) = &a.left {
                    self.member_assign(m, a);
                    return;
                }
                let target = match &a.left {
                    AssignTarget::Simple(SimpleAssignTarget::Ident(i)) => {
                        let v = if a.op == AssignOp::Assign { Some(&*a.right) } else { None };
                        self.remember_match(&i.id.sym, v);
                        escape_name(&i.id.sym)
                    }
                    other => {
                        self.unsupported(other.span(), "this assignment");
                        return;
                    }
                };
                let value = self.expr(&a.right).0;
                let value = self.compound(a, &target, value);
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

    /// `x op= v`: the new value of x.
    fn compound(&mut self, a: &AssignExpr, target: &str, value: String) -> String {
        let bit = |op: &str| format!("js.bit({}, {}, {})", target, quote(op), value);
        match a.op {
            AssignOp::Assign => value,
            AssignOp::AddAssign => format!("js.add({}, {})", target, value),
            AssignOp::SubAssign => format!("js.sub({}, {})", target, value),
            AssignOp::MulAssign => format!("js.mul({}, {})", target, value),
            AssignOp::DivAssign => format!("js.div({}, {})", target, value),
            AssignOp::ModAssign => format!("js.mod({}, {})", target, value),
            AssignOp::BitOrAssign => bit("|"),
            AssignOp::BitAndAssign => bit("&"),
            AssignOp::BitXorAssign => bit("^"),
            AssignOp::LShiftAssign => bit("<<"),
            AssignOp::RShiftAssign => bit(">>"),
            AssignOp::ZeroFillRShiftAssign => bit(">>>"),
            _ => {
                self.unsupported(a.span, "this kind of assignment");
                value
            }
        }
    }

    /// `o.k = v`, `o[k] = v` (a list grows to take it), `list.length = n`.
    fn member_assign(&mut self, m: &MemberExpr, a: &AssignExpr) {
        // `re.lastIndex = i`, for a regular expression with `g` or `y`.
        if let (Some(state), MemberProp::Ident(p)) = (self.regex_state(&m.obj), &m.prop) {
            if &*p.sym == "lastIndex" {
                let current = format!("js.get({}, \"lastIndex\")", state);
                let value = self.expr(&a.right).0;
                let value = self.compound(a, &current, value);
                self.line(&format!("js.set({}, \"lastIndex\", {})", state, value));
                return;
            }
        }
        let obj = self.expr(&m.obj).0;
        match &m.prop {
            MemberProp::Ident(p) if &*p.sym == "length" && a.op == AssignOp::Assign => {
                let value = self.expr(&a.right).0;
                self.line(&format!("js.setLength({}, {})", obj, value));
            }
            MemberProp::Ident(_) | MemberProp::Computed(_) if string_key(&m.prop).is_some() => {
                let target = format!("{}[{}]", wrap(&obj), quote(&string_key(&m.prop).expect("checked")));
                let value = self.expr(&a.right).0;
                let value = self.compound(a, &target, value);
                self.line(&format!("{} = {}", target, value));
            }
            MemberProp::Computed(c) => {
                if a.op != AssignOp::Assign && !(pure(&m.obj) && pure(&c.expr)) {
                    self.unsupported(a.span, "`op=` on an element whose place calls or changes something");
                }
                let key = self.expr(&c.expr).0;
                let value = self.expr(&a.right).0;
                let current = format!("js.get({}, {})", obj, key);
                let value = self.compound(a, &current, value);
                self.line(&format!("js.set({}, {}, {})", obj, key, value));
            }
            _ => self.unsupported(a.span, "this assignment"),
        }
    }

    // ---------- expressions

    /// A condition: a `Bool` (JavaScript's truthiness for anything else).
    fn cond(&mut self, e: &Expr) -> String {
        match e {
            Expr::Bin(b) if matches!(b.op, BinaryOp::LogicalAnd | BinaryOp::LogicalOr) => {
                let l = self.cond(&b.left);
                self.branch += 1;
                let r = self.cond(&b.right);
                self.branch -= 1;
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
            Expr::Ident(i) if self.lookup(&i.sym).is_some() => {
                let (e, vis) = self.lookup(&i.sym).expect("checked");
                let saved = std::mem::replace(&mut self.visible, vis);
                let r = self.expr(&e);
                self.visible = saved;
                r
            }
            Expr::This(t) => {
                if !self.this_scope {
                    self.unsupported(t.span, "`this` outside a constructor or method");
                }
                ("this_".into(), Kind::Any)
            }
            Expr::Assign(a) => {
                if self.branch > 0 {
                    self.unsupported(a.span, "an assignment inside `?:`, `||` or `&&`");
                }
                self.expr_stmt(e);
                match &a.left {
                    AssignTarget::Simple(SimpleAssignTarget::Ident(i)) => (escape_name(&i.id.sym), Kind::Any),
                    AssignTarget::Simple(SimpleAssignTarget::Member(m)) if pure(&Expr::Member(m.clone())) => self.member(m),
                    _ => {
                        self.unsupported(a.span, "using the value of this assignment");
                        ("nil".into(), Kind::Any)
                    }
                }
            }
            Expr::Update(u) => {
                let Expr::Ident(i) = &*u.arg else {
                    self.unsupported(u.span, "`++` or `--` on something other than a name");
                    return ("nil".into(), Kind::Any);
                };
                if self.branch > 0 {
                    self.unsupported(u.span, "`++` or `--` inside `?:`, `||` or `&&`");
                }
                let n = escape_name(&i.sym);
                let change = format!("{} = {} {} 1", n, n, if u.op == UpdateOp::PlusPlus { "+" } else { "-" });
                if u.prefix {
                    self.line(&change);
                    (n, Kind::Any)
                } else {
                    // Its old value is used: the variable changes after the statement.
                    self.post.push(change);
                    (n, Kind::Any)
                }
            }
            Expr::Ident(i) => match &*i.sym {
                "undefined" => ("nil".into(), Kind::Any),
                "arguments" => ("arguments_".into(), Kind::Any),
                "NaN" => ("js.number(\"NaN\")".into(), Kind::Num),
                "Infinity" => ("js.number(\"Infinity\")".into(), Kind::Num),
                n if self.regexes.contains_key(n) => {
                    self.unsupported(i.span, "a regular expression used as a value");
                    (n.to_string(), Kind::Any)
                }
                n if self.imports.contains_key(n) => {
                    let i = &self.imports[n];
                    (format!("{}.{}", i.alias, i.lib.name), Kind::Any)
                }
                // A function of the package used as a value: a lambda that calls it.
                n if self.arity.contains_key(&escape_name(n)) && !self.scopes.iter().chain(&self.params).any(|s| s.contains(n)) => (self.callback(e, 0), Kind::Any),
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
                self.branch += 1;
                let (a, ka) = self.expr(&c.cons);
                let (b, kb) = self.expr(&c.alt);
                self.branch -= 1;
                (format!("if {} {{ {} }} else {{ {} }}", test, a, b), if ka == kb { ka } else { Kind::Any })
            }
            Expr::Call(c) => self.call(c),
            // `${a} and ${b}`: each value as JavaScript writes it (String(x)), joined.
            Expr::Tpl(t) => {
                let mut parts = Vec::new();
                for (i, q) in t.quasis.iter().enumerate() {
                    let Some(text) = &q.cooked else {
                        self.unsupported(q.span, "a template string with a bad escape");
                        continue;
                    };
                    let text = text.to_atom_lossy().to_string();
                    if !text.is_empty() || (parts.is_empty() && t.exprs.is_empty()) {
                        parts.push(quote(&text));
                    }
                    if let Some(e) = t.exprs.get(i) {
                        let (v, _) = self.expr(e);
                        parts.push(format!("js.str({})", v));
                    }
                }
                (if parts.len() == 1 { parts.remove(0) } else { format!("({})", parts.join(" + ")) }, Kind::Str)
            }
            // `a?.b`, `a?.m(x)`: nothing (undefined) when `a` is null or undefined.
            Expr::OptChain(o) => {
                let mut tests = Vec::new();
                let plain = without_optional(o, &mut tests);
                if !tests.iter().all(pure) {
                    self.unsupported(o.span, "`?.` after something that calls a function");
                }
                self.branch += 1;
                let guard: Vec<String> = tests.iter().map(|t| format!("js.nullish({})", self.expr(t).0)).collect();
                let (v, _) = self.expr(&plain);
                self.branch -= 1;
                (format!("if {} {{ nil }} else {{ {} }}", guard.join(" || "), v), Kind::Any)
            }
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
            self.branch += 1;
            let (r, kr) = self.expr(&b.right);
            self.branch -= 1;
            if kl == Kind::Bool && kr == Kind::Bool {
                return (format!("{} {} {}", wrap(&l), if b.op == LogicalAnd { "&&" } else { "||" }, wrap(&r)), Kind::Bool);
            }
            // The value of `a || b` is `a` or `b`: `a` is read twice, so
            // anything more than a name is worked out once, before.
            let l = if cheap(&b.left) {
                l
            } else if self.branch == 0 {
                self.fresh += 1;
                let t = format!("or{}", self.fresh);
                self.line(&format!("var {}: Any = {}", t, l));
                t
            } else {
                if !pure(&b.left) {
                    self.unsupported(b.span, "`||` or `&&` on a value that calls something or changes something");
                }
                l
            };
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
                    let (l, r) = (self.expr(&b.left).0, self.expr(&b.right).0);
                    (format!("js.bit({}, {}, {})", l, quote(b.op.as_str()), r), Kind::Num)
                }
            };
        }
        if b.op == InstanceOf {
            let class = match &*b.right {
                Expr::Ident(i) => self.class_of(&i.sym),
                _ => None,
            };
            let Some((_, class)) = class else {
                self.unsupported(b.span, "`instanceof` something other than a constructor of the package");
                return ("false".into(), Kind::Bool);
            };
            let l = self.expr(&b.left).0;
            return (format!("js.instanceOf({}, {})", l, quote(&class)), Kind::Bool);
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
            Lt | Gt | LtEq | GtEq if (kl == Kind::Num && kr == Kind::Num) || (kl == Kind::Str && kr == Kind::Str) => {
                (format!("{} {} {}", l, b.op.as_str(), r), Kind::Bool)
            }
            // JavaScript compares anything: undefined, text with numbers...
            Lt | Gt | LtEq | GtEq => (format!("js.compare({}, {}, {})", unwrap(&l), quote(b.op.as_str()), unwrap(&r)), Kind::Bool),
            Add if kl == Kind::Num && kr == Kind::Num => (format!("{} + {}", l, r), Kind::Num),
            Add => {
                let k = if kl == Kind::Str || kr == Kind::Str { Kind::Str } else { Kind::Any };
                (format!("js.add({}, {})", unwrap(&l), unwrap(&r)), k)
            }
            Sub if kl == Kind::Num && kr == Kind::Num => (format!("{} - {}", l, r), Kind::Num),
            Mul if kl == Kind::Num && kr == Kind::Num => (format!("{} * {}", l, r), Kind::Num),
            // `undefined - 1` is NaN in JavaScript, not an error.
            Sub => (format!("js.sub({}, {})", unwrap(&l), unwrap(&r)), Kind::Num),
            Mul => (format!("js.mul({}, {})", unwrap(&l), unwrap(&r)), Kind::Num),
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
                // A constructor called without `new` has no `this`.
                let mut args = args;
                if self.class_of(n).is_some() {
                    args.insert(0, "nil".into());
                }
                if let Some(f) = self.builtins.get(n) {
                    return (format!("{}({})", f, args.join(", ")), Kind::Any);
                }
                if let Some(i) = self.imports.get(n) {
                    let (alias, lib) = (i.alias.clone(), i.lib.clone());
                    let args = self.pass(lib.variadic.contains(&lib.name), lib.arity.get(&lib.name).copied(), args, c.span);
                    return (format!("{}.{}({})", alias, lib.name, args.join(", ")), Kind::Any);
                }
                if let Some((alias, lib, f)) = self.picked.get(n).cloned() {
                    let args = self.pass(lib.variadic.contains(&f), lib.arity.get(&f).copied(), args, c.span);
                    return (format!("{}.{}({})", alias, f, args.join(", ")), Kind::Any);
                }
                let f = escape_name(n);
                if self.arity.contains_key(&f) {
                    let args = self.pad(&f, args, c.span);
                    return (format!("{}({})", f, args.join(", ")), Kind::Any);
                }
                if self.deep_equal.contains(n) && args.len() == 2 {
                    return (format!("({} == {})", args[0], args[1]), Kind::Bool);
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

    /// What a name in the tests stands for (a helper's parameter): the
    /// expression, and how far down it can see.
    fn lookup(&self, name: &str) -> Option<(Expr, Scope)> {
        let mut at = self.visible;
        while let Some(i) = at {
            if let Some(b) = self.frames[i].0.get(name) {
                return Some(b.clone());
            }
            at = self.frames[i].1;
        }
        None
    }

    /// The constructor a name is: the call prefix (`alias.` or none) and class.
    fn class_of(&self, name: &str) -> Option<(String, String)> {
        if let Some(c) = self.classes.get(name) {
            return Some((String::new(), c.clone()));
        }
        let i = self.imports.get(name)?;
        i.lib.classes.contains_key(&i.lib.name).then(|| (format!("{}.", i.alias), i.lib.name.clone()))
    }

    /// The method `m` of the package's classes: the function to call (with
    /// `this` first) and its parameters, if exactly one class has it.
    fn method_of(&self, m: &str) -> Option<Option<(String, Option<usize>)>> {
        let mut found: Vec<(String, Option<usize>)> = Vec::new();
        for f in self.methods.get(m).into_iter().flatten() {
            found.push((f.clone(), self.arity.get(f).copied()));
        }
        for i in self.imports.values() {
            for methods in i.lib.classes.values() {
                if let Some(f) = methods.get(m) {
                    found.push((format!("{}.{}", i.alias, f), i.lib.arity.get(f).copied()));
                }
            }
        }
        found.dedup();
        match found.len() {
            0 => None,
            1 => Some(found.pop()),
            _ => Some(None),
        }
    }

    /// A named regular expression with `g` or `y`: its state's name.
    fn regex_state(&self, e: &Expr) -> Option<String> {
        let Expr::Ident(i) = e else { return None };
        let (_, flags) = self.regexes.get(&*i.sym)?;
        (flags.contains('g') || flags.contains('y')).then(|| format!("{}_state", escape_name(&i.sym)))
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
            // A function of the package by name: a lambda that calls it.
            Expr::Ident(i) if self.arity.contains_key(&escape_name(&i.sym)) || self.imports.contains_key(&*i.sym) => {
                let (f, n) = match self.imports.get(&*i.sym) {
                    Some(imp) => (format!("{}.{}", imp.alias, imp.lib.name), imp.lib.arity.get(&imp.lib.name).copied().unwrap_or(0)),
                    None => (escape_name(&i.sym), self.arity[&escape_name(&i.sym)]),
                };
                if self.throwing.contains(&escape_name(&i.sym)) || self.class_of(&i.sym).is_some() {
                    self.unsupported(i.span, "passing a function that can throw, or a constructor, as a value");
                }
                let names: Vec<String> = (0..n.max(at_least)).map(|k| format!("a{}", k)).collect();
                let typed: Vec<String> = names.iter().map(|n| format!("{}: Any", n)).collect();
                return format!("({}) -> {{\n{}    return {}({})\n{}}}", typed.join(", "), "    ".repeat(self.depth), f, names[..n].join(", "), "    ".repeat(self.depth));
            }
            // Any other value (`cond ? function () {...} : compare`): passed
            // as it is, and called as JavaScript would call it.
            other => return self.expr(other).0,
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
        let params: HashSet<String> = params.iter().filter_map(|p| p.as_ident()).map(|i| i.id.sym.to_string()).collect();
        let hoisted = self.hoist(&scan.declared, &params);
        self.scopes.push(hoisted);
        self.params.push(params);
        let saved_state = (std::mem::take(&mut self.post), std::mem::replace(&mut self.branch, 0));
        // A `function` has a `this` of its own; an arrow function uses the one outside.
        let saved_this = self.this_scope;
        if matches!(e, Expr::Fn(_)) {
            self.this_scope = false;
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
        self.this_scope = saved_this;
        (self.post, self.branch) = saved_state;
        self.scopes.pop();
        self.params.pop();
        self.depth -= 1;
        let inner = std::mem::replace(&mut self.out, saved);
        format!("({}) -> {{\n{}{}}}", names.join(", "), inner, "    ".repeat(self.depth))
    }

    /// The arguments for ported function `f`: missing ones are `nil`, as in JavaScript.
    fn pad(&mut self, f: &str, args: Vec<String>, span: Span) -> Vec<String> {
        let n = self.arity.get(f).copied();
        let variadic = self.variadic.contains(f);
        self.pass(variadic, n, args, span)
    }

    /// The arguments for a function taking `n`; one that reads `arguments`
    /// gets them all as a list too, last.
    fn pass(&mut self, variadic: bool, n: Option<usize>, mut args: Vec<String>, span: Span) -> Vec<String> {
        if !variadic {
            return self.pad_with(n, args, span);
        }
        let all = format!("[{}]", args.join(", "));
        args.truncate(n.unwrap_or(args.len()));
        let mut args = self.pad_with(n, args, span);
        args.push(all);
        args
    }

    fn pad_with(&mut self, n: Option<usize>, mut args: Vec<String>, span: Span) -> Vec<String> {
        let n = n.unwrap_or(args.len());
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
            let text = a.first().cloned().unwrap_or_else(|| "nil".into());
            let call = match self.regex_state(&m.obj) {
                Some(state) => format!("js.execFrom({}, {}, {}, {})", state, quote(&exp), quote(&flags), text),
                None => format!("js.exec({}, {}, {})", quote(&exp), quote(&flags), text),
            };
            return match method {
                "exec" => (call, Kind::Any),
                "test" => (format!("({} != nil)", call), Kind::Bool),
                _ => {
                    self.unsupported(span, &format!("the regular expression method `{}`", method));
                    ("nil".into(), Kind::Any)
                }
            };
        }
        // `Array.prototype.slice.call(arguments, 1)`.
        if method == "call" && is_array_slice(&m.obj) && !args.is_empty() {
            let mut a = self.args(args);
            while a.len() < 3 {
                a.push("nil".into());
            }
            return (format!("js.slice({})", a.join(", ")), Kind::Any);
        }
        // `exports.lookup(x)` inside the module: its own function.
        if is_exports(&m.obj) && self.arity.contains_key(&escape_name(method)) {
            let f = escape_name(method);
            let a = self.args(args);
            let a = self.pad(&f, a, span);
            return (format!("{}({})", f, a.join(", ")), Kind::Any);
        }
        // `bytes.format(x)`: a function another module exports.
        if let Expr::Ident(o) = &*m.obj {
            if let Some(i) = self.imports.get(&*o.sym) {
                let (alias, lib) = (i.alias.clone(), i.lib.clone());
                let f = escape_name(method);
                if !lib.arity.contains_key(&f) {
                    self.unsupported(span, &format!("`{}`, which the module doesn't have", method));
                }
                let a = self.args(args);
                let a = self.pass(lib.variadic.contains(&f), lib.arity.get(&f).copied(), a, span);
                return (format!("{}.{}({})", alias, f, a.join(", ")), Kind::Any);
            }
        }
        // `x.m(...)`, a method of one of the package's classes.
        if let Some(found) = self.method_of(method) {
            let Some((f, n)) = found else {
                self.unsupported(span, &format!("the method `{}`, which more than one class has", method));
                return ("nil".into(), Kind::Any);
            };
            let mut a = vec![self.expr(&m.obj).0];
            a.extend(self.args(args));
            let a = self.pad_with(n, a, span);
            return (format!("{}({})", f, a.join(", ")), Kind::Any);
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
                ("Object", "keys") if a.len() == 1 => return (format!("js.keys({})", a[0]), Kind::Any),
                ("Array", "isArray") if a.len() == 1 => return (format!("js.isArray({})", a[0]), Kind::Bool),
                ("Object", "create") if a.len() == 1 && matches!(&*args[0].expr, Expr::Lit(Lit::Null(_))) => return ("{}".into(), Kind::Any),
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
        if matches!(method, "map" | "filter" | "every" | "some" | "forEach") && args.len() == 1 {
            let f = self.callback(&args[0].expr, 3);
            let kind = if matches!(method, "every" | "some") { Kind::Bool } else { Kind::Any };
            return (format!("js.{}({}, {})", method, target, f), kind);
        }
        if method == "sort" && args.len() <= 1 {
            let f = match args.first() {
                Some(a) => self.callback(&a.expr, 2),
                None => "nil".into(),
            };
            return (format!("js.sort({}, {})", target, f), Kind::Any);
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
            ("indexOf", 1) => (format!("js.indexOf({}, {}, nil)", target, a[0]), Kind::Num),
            ("indexOf", 2) => (format!("js.indexOf({}, {}, {})", target, a[0], a[1]), Kind::Num),
            ("lastIndexOf", 1) => (format!("js.lastIndexOf({}, {}, nil)", target, a[0]), Kind::Num),
            ("lastIndexOf", 2) => (format!("js.lastIndexOf({}, {}, {})", target, a[0], a[1]), Kind::Num),
            ("substr", 1) => (format!("js.substr({}, {}, nil)", target, a[0]), Kind::Str),
            ("substr", 2) => (format!("js.substr({}, {}, {})", target, a[0], a[1]), Kind::Str),
            ("slice", 0) => (format!("js.slice({}, nil, nil)", target), Kind::Any),
            ("slice", 1) => (format!("js.slice({}, {}, nil)", target, a[0]), Kind::Any),
            ("slice", 2) => (format!("js.slice({}, {}, {})", target, a[0], a[1]), Kind::Any),
            ("push", 1) => (format!("js.push({}, {})", target, a[0]), Kind::Num),
            ("join", 0) => (format!("js.join({}, nil)", target), Kind::Str),
            ("join", 1) => (format!("js.join({}, {})", target, a[0]), Kind::Str),
            // `res.getHeader(name)`: a function kept in an object, called.
            // (A built-in method of text, lists or numbers isn't this: it's
            // reported, so a missing one doesn't fail only when it runs.)
            (m, _) if !BUILT_IN_METHODS.contains(&m) => (format!("js.invoke(js.get({}, {}), [{}])", target, quote(m), a.join(", ")), Kind::Any),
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
        // `new Array(n)`: a list of n empty places.
        if matches!(&*n.callee, Expr::Ident(i) if &*i.sym == "Array") && n.args.as_ref().is_some_and(|a| a.len() == 1) {
            let args = self.args(n.args.as_deref().unwrap_or(&[]));
            return (format!("js.array({})", args[0]), Kind::Any);
        }
        if let Expr::Ident(i) = &*n.callee {
            if let Some((prefix, class)) = self.class_of(&i.sym) {
                let args = self.args(n.args.as_deref().unwrap_or(&[]));
                let f = format!("{}_new", class);
                let count = match prefix.is_empty() {
                    true => self.arity.get(&f).copied(),
                    false => self.imports.get(&*i.sym).and_then(|imp| imp.lib.arity.get(&f).copied()),
                };
                let args = self.pad_with(count, args, n.span);
                return (format!("{}{}({})", prefix, f, args.join(", ")), Kind::Any);
            }
        }
        self.unsupported(n.span, "`new` of anything but an error or a constructor of the package");
        ("nil".into(), Kind::Any)
    }

    fn member(&mut self, m: &MemberExpr) -> (String, Kind) {
        // `match.index`, where `match = re.exec(text)`.
        if let (Expr::Ident(o), MemberProp::Ident(p)) = (&*m.obj, &m.prop) {
            if &*p.sym == "index" {
                if let Some((exp, flags, text)) = self.matches.get(&*o.sym).cloned() {
                    return (format!("js.search({}, {}, {})", text, quote(&exp), quote(&flags)), Kind::Num);
                }
                if let Some(state) = self.exec_states.get(&*o.sym) {
                    return (format!("js.number(js.get({}, \"index\"))", state), Kind::Num);
                }
            }
            // `err.message` in a `catch`: the exception's message.
            if &*p.sym == "message" && self.caught.contains(&escape_name(&o.sym)) {
                return (format!("exception.message({})", escape_name(&o.sym)), Kind::Str);
            }
            if &*p.sym == "lastIndex" {
                if let Some(state) = self.regex_state(&m.obj) {
                    return (format!("js.number(js.get({}, \"lastIndex\"))", state), Kind::Num);
                }
            }
        }
        if let MemberProp::Ident(p) = &m.prop {
            let key = escape_name(&p.sym);
            // `exports.types` inside the module: its variable.
            if is_exports(&m.obj) && self.values.contains(&key) {
                if self.scopes.iter().chain(&self.params).any(|s| s.contains(&*p.sym)) {
                    self.unsupported(m.span, &format!("`exports.{}` where `{}` is also a local name", p.sym, p.sym));
                }
                return (key, Kind::Any);
            }
            // `mime.types`: a variable another module exports.
            if let Expr::Ident(o) = &*m.obj {
                if let Some(i) = self.imports.get(&*o.sym) {
                    if i.lib.values.contains(&key) {
                        return (format!("{}.{}", i.alias, key), Kind::Any);
                    }
                }
            }
        }
        let (obj, _) = self.expr(&m.obj);
        match &m.prop {
            MemberProp::Ident(p) if &*p.sym == "length" => (format!("{}.length", wrap(&obj)), Kind::Num),
            MemberProp::Ident(p) => (format!("{}[{}]", wrap(&obj), quote(&p.sym)), Kind::Any),
            MemberProp::Computed(c) => match &*c.expr {
                Expr::Lit(Lit::Str(k)) => (format!("{}[{}]", wrap(&obj), quote(&k.value.to_atom_lossy())), Kind::Any),
                // `a[i]`: undefined past the end, a character of text.
                key => {
                    let key = self.expr(key).0;
                    (format!("js.get({}, {})", obj, key), Kind::Any)
                }
            },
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

/// Port mocha + expect.js (or node's assert) tests into `spec` / `feat` blocks.
fn port_tests(source: &str, label: &str, lib: &Rc<Library>) -> Result<String> {
    let (script, cm) = parse(source, label)?;
    let mut p = Porter::new(cm, label);
    p.throwing = lib.throwing.clone();
    p.lib = Some(lib.clone());
    let mut body = Vec::new();
    for s in &script.body {
        p.requires(s, &mut body);
    }
    p.out.push_str(&format!("import \"./{}.ely\" as {}\n\n", lib.module, lib.module));
    // The test file's own functions: helpers that write `describe`s or a
    // test's body are expanded where they're used; the others are ported.
    let mut rest = Vec::new();
    let mut ported: Vec<(String, &Function)> = Vec::new();
    for s in body {
        match s {
            Stmt::Decl(Decl::Fn(f)) if writes_suites(&f.function) || returned_test(&f.function).is_some() => {
                p.helpers.insert(f.ident.sym.to_string(), (*f.function).clone());
            }
            Stmt::Decl(Decl::Fn(f)) => ported.push((escape_name(&f.ident.sym), &f.function)),
            other => rest.push(other),
        }
    }
    for (n, f) in &ported {
        p.arity.insert(n.clone(), f.params.len());
    }
    for (n, f) in &ported {
        p.function(n, f);
    }
    let items: Vec<(Stmt, Scope)> = rest.into_iter().map(|s| (s.clone(), None)).collect();
    p.suite(&items, &[], &[]);
    p.finish()?;
    Ok(p.out)
}

/// Does this function call `describe` (so it writes suites)?
fn writes_suites(f: &Function) -> bool {
    f.body.as_ref().is_some_and(|b| b.stmts.iter().any(|s| matches!(suite_kind(s), Some("describe"))))
}

/// `function (...) { return function () { ... } }`: the test it returns.
fn returned_test(f: &Function) -> Option<&Function> {
    let body = f.body.as_ref()?;
    let [Stmt::Return(ReturnStmt { arg: Some(e), .. })] = body.stmts.as_slice() else { return None };
    match &**e {
        Expr::Fn(inner) if inner.function.params.is_empty() => Some(&inner.function),
        _ => None,
    }
}

/// Methods JavaScript's own values have (text, lists, numbers, objects).
const BUILT_IN_METHODS: &[&str] = &[
    "at", "charAt", "charCodeAt", "codePointAt", "concat", "endsWith", "includes", "indexOf", "lastIndexOf", "localeCompare",
    "match", "matchAll", "normalize", "padEnd", "padStart", "repeat", "replace", "replaceAll", "search", "slice", "split",
    "startsWith", "substring", "substr", "toLowerCase", "toUpperCase", "toLocaleLowerCase", "toLocaleUpperCase", "toString",
    "trim", "trimStart", "trimEnd", "trimLeft", "trimRight", "valueOf", "copyWithin", "entries", "every", "fill", "filter",
    "find", "findIndex", "findLast", "findLastIndex", "flat", "flatMap", "forEach", "join", "keys", "map", "pop", "push",
    "reduce", "reduceRight", "reverse", "shift", "some", "sort", "splice", "toReversed", "toSorted", "toSpliced", "unshift",
    "values", "with", "toFixed", "toExponential", "toPrecision", "hasOwnProperty", "isPrototypeOf", "propertyIsEnumerable",
    "toLocaleString", "call", "apply", "bind", "exec", "test",
];

/// `JSON.stringify` of a text: quoted, with `"`, `\\` and control characters escaped.
fn json_string(s: &str) -> String {
    let mut out = String::from("\"");
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\u{8}' => out.push_str("\\b"),
            '\u{c}' => out.push_str("\\f"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// A JavaScript value worked out while porting (a test's title).
#[derive(Clone)]
enum Known {
    Undefined,
    Null,
    Bool(bool),
    Num(f64),
    Str(String),
}

impl Known {
    fn truthy(&self) -> bool {
        match self {
            Known::Undefined | Known::Null => false,
            Known::Bool(b) => *b,
            Known::Num(n) => *n != 0.0 && !n.is_nan(),
            Known::Str(s) => !s.is_empty(),
        }
    }

    fn text(&self) -> String {
        match self {
            Known::Undefined => "undefined".into(),
            Known::Null => "null".into(),
            Known::Bool(b) => b.to_string(),
            Known::Num(n) if n.fract() == 0.0 && n.abs() < 1e21 => format!("{}", *n as i64),
            Known::Num(n) => format!("{}", n),
            Known::Str(s) => s.clone(),
        }
    }
}

/// `require` frameworks.
const FRAMEWORKS: &[&str] = &["expect.js", "chai", "assert", "should", "mocha"];

/// Which mocha call a statement is: `describe`, `it`, `skip` (a pending
/// test) or `before`.
fn suite_kind(s: &Stmt) -> Option<&'static str> {
    let Stmt::Expr(ExprStmt { expr, .. }) = s else { return None };
    let Expr::Call(c) = &**expr else { return None };
    let Callee::Expr(f) = &c.callee else { return None };
    match &**f {
        Expr::Ident(i) => match &*i.sym {
            "describe" | "context" => Some("describe"),
            "it" | "specify" | "test" => Some("it"),
            "before" | "beforeEach" => Some("before"),
            _ => None,
        },
        Expr::Member(m) => match (&*m.obj, &m.prop) {
            (Expr::Ident(o), MemberProp::Ident(p)) if matches!(&*o.sym, "it" | "describe" | "specify" | "context") && &*p.sym == "skip" => Some("skip"),
            _ => None,
        },
        _ => None,
    }
}

fn call_args(s: &Stmt) -> &[ExprOrSpread] {
    match s {
        Stmt::Expr(ExprStmt { expr, .. }) => match &**expr {
            Expr::Call(c) => &c.args,
            _ => &[],
        },
        _ => &[],
    }
}

/// The statements of a function written there with no parameters.
fn body_of(e: &Expr) -> Option<Vec<Stmt>> {
    match e {
        Expr::Fn(f) if f.function.params.is_empty() => Some(f.function.body.as_ref()?.stmts.clone()),
        Expr::Arrow(a) if a.params.is_empty() => match &*a.body {
            BlockStmtOrExpr::BlockStmt(b) => Some(b.stmts.clone()),
            BlockStmtOrExpr::Expr(x) => Some(vec![Stmt::Expr(ExprStmt { span: a.span, expr: x.clone() })]),
        },
        _ => None,
    }
}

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
            let lib = self.lib.clone().expect("the tests have their library");
            self.imports.insert(name.to_string(), Import { alias: lib.module.clone(), lib });
        } else if module == "deep-equal" {
            // A test helper, like `assert.deepEqual`: the same comparison.
            self.deep_equal.insert(name.to_string());
        } else if !FRAMEWORKS.contains(&module) {
            self.unsupported(span, &format!("requiring `{}`", module));
        }
    }

    /// Work out a test title while porting.
    fn known(&mut self, e: &Expr) -> Option<Known> {
        Some(match e {
            Expr::Lit(Lit::Str(s)) => Known::Str(s.value.to_atom_lossy().to_string()),
            Expr::Lit(Lit::Num(n)) => Known::Num(n.value),
            Expr::Lit(Lit::Bool(b)) => Known::Bool(b.value),
            Expr::Lit(Lit::Null(_)) => Known::Null,
            Expr::Ident(i) if &*i.sym == "undefined" => Known::Undefined,
            Expr::Ident(i) => {
                let (e, vis) = self.lookup(&i.sym)?;
                let saved = std::mem::replace(&mut self.visible, vis);
                let v = self.known(&e);
                self.visible = saved;
                v?
            }
            Expr::Paren(p) => self.known(&p.expr)?,
            // `JSON.stringify(x)` of a string, number, boolean or null.
            Expr::Call(CallExpr { callee: Callee::Expr(f), args, .. })
                if args.len() == 1
                    && matches!(&**f, Expr::Member(m) if matches!((&*m.obj, &m.prop), (Expr::Ident(o), MemberProp::Ident(p)) if &*o.sym == "JSON" && &*p.sym == "stringify")) =>
            {
                match self.known(&args[0].expr)? {
                    Known::Str(s) => Known::Str(json_string(&s)),
                    Known::Num(n) if !n.is_finite() => Known::Str("null".into()),
                    Known::Undefined => Known::Undefined,
                    other => Known::Str(other.text()),
                }
            }
            Expr::Unary(u) if u.op == UnaryOp::Bang => Known::Bool(!self.known(&u.arg)?.truthy()),
            Expr::Cond(c) => {
                if self.known(&c.test)?.truthy() {
                    self.known(&c.cons)?
                } else {
                    self.known(&c.alt)?
                }
            }
            Expr::Bin(b) if b.op == BinaryOp::Add => match (self.known(&b.left)?, self.known(&b.right)?) {
                (Known::Num(x), Known::Num(y)) => Known::Num(x + y),
                (l, r) => Known::Str(format!("{}{}", l.text(), r.text())),
            },
            _ => return None,
        })
    }

    /// The statements of a `describe` (each with how far down it sees):
    /// its own tests become one `spec`, inner `describe`s their own; a
    /// helper that writes `describe`s is expanded with its arguments.
    fn suite(&mut self, items: &[(Stmt, Scope)], names: &[String], setups: &[(Vec<Stmt>, Scope)]) {
        // `func()`, a function a helper was given: its statements, here.
        let mut flat: Vec<(Stmt, Scope)> = Vec::new();
        let mut queue: Vec<(Stmt, Scope)> = items.iter().rev().cloned().collect();
        while let Some((s, vis)) = queue.pop() {
            if let Stmt::Expr(ExprStmt { expr, .. }) = &s {
                if let Expr::Call(CallExpr { callee: Callee::Expr(f), args, .. }) = &**expr {
                    if let (Expr::Ident(i), true) = (&**f, args.is_empty()) {
                        self.visible = vis;
                        if let Some((bound, at)) = self.lookup(&i.sym) {
                            if let Some(stmts) = body_of(&bound) {
                                queue.extend(stmts.into_iter().rev().map(|s| (s, at)));
                                continue;
                            }
                        }
                    }
                }
                if is_directive(expr) {
                    continue;
                }
            }
            flat.push((s, vis));
        }

        let mut setups = setups.to_vec();
        let mut tests: Vec<(Stmt, Scope)> = Vec::new();
        let mut inner: Vec<(Stmt, Scope)> = Vec::new();
        for (s, vis) in flat {
            self.visible = vis;
            match suite_kind(&s) {
                Some("before") => match call_args(&s).first().and_then(|a| body_of(&a.expr)) {
                    Some(body) => setups.push((body, vis)),
                    None => self.unsupported(s.span(), "a `before` that isn't a function written there"),
                },
                Some("it") => tests.push((s, vis)),
                Some("skip") => {}
                Some(_) => inner.push((s, vis)),
                None => match &s {
                    // Values it shares with its tests go to the top of the file.
                    Stmt::Decl(Decl::Var(v)) => {
                        for d in &v.decls {
                            if let (Pat::Ident(i), Some(Expr::Array(a))) = (&d.name, d.init.as_deref()) {
                                if a.elems.iter().all(|x| x.as_ref().is_some_and(|x| x.spread.is_none())) {
                                    let items = a.elems.iter().flatten().map(|x| (*x.expr).clone()).collect();
                                    self.arrays.insert(i.id.sym.to_string(), items);
                                }
                            }
                            if let Pat::Ident(i) = &d.name {
                                if !self.hoisted.insert(i.id.sym.to_string()) {
                                    self.unsupported(d.span, &format!("two `describe`s sharing a value named `{}`", i.id.sym));
                                }
                            }
                        }
                        self.var_decl(v, true);
                    }
                    Stmt::Expr(ExprStmt { expr, .. }) if self.helper_call(expr).is_some() || self.each_call(expr).is_some() => {
                        inner.push((s.clone(), vis))
                    }
                    other => self.unsupported(other.span(), "a statement in the tests outside `describe` and `it`"),
                },
            }
        }

        if !tests.is_empty() {
            if names.is_empty() {
                self.unsupported(tests[0].0.span(), "an `it` outside `describe`");
            }
            self.line(&format!("spec {} {{", quote(&names.join(" "))));
            self.depth += 1;
            for (t, vis) in &tests {
                self.feat(t, *vis, &setups);
            }
            self.depth -= 1;
            self.line("}");
            self.out.push('\n');
        }

        for (s, vis) in inner {
            self.visible = vis;
            if let Some("describe") = suite_kind(&s) {
                let args = call_args(&s);
                let title = args.first().and_then(|a| self.known(&a.expr));
                let body = args.get(1).and_then(|a| body_of(&a.expr));
                let (Some(title), Some(body), 2) = (title, body, args.len()) else {
                    self.unsupported(s.span(), "a `describe` whose title isn't known while porting");
                    continue;
                };
                let mut names = names.to_vec();
                names.push(title.text());
                let items: Vec<(Stmt, Scope)> = body.into_iter().map(|b| (b, vis)).collect();
                self.suite(&items, &names, &setups);
                continue;
            }
            // `whenAccept('x', function () { ... })`: the helper's body, its
            // parameters standing for the arguments.
            let Stmt::Expr(ExprStmt { expr, .. }) = &s else { continue };
            // `types.forEach(function (type) { it(...) })`: the function's
            // body once for each item, `type` standing for it.
            if let Some((f, items)) = self.each_call(expr) {
                for (k, item) in items.into_iter().enumerate() {
                    let index = Expr::Lit(Lit::Num(Number { span: f.span, value: k as f64, raw: None }));
                    let at = self.frame(&f, &[item, index], vis);
                    let body: Vec<(Stmt, Scope)> = f.body.iter().flat_map(|b| b.stmts.iter()).map(|b| (b.clone(), Some(at))).collect();
                    self.suite(&body, names, &setups);
                }
                continue;
            }
            let Some((f, args)) = self.helper_call(expr) else { continue };
            let at = self.frame(&f, &args, vis);
            let mut items = Vec::new();
            for b in f.body.iter().flat_map(|b| b.stmts.iter()) {
                match b {
                    // The helper's own values: worked out where they're used.
                    Stmt::Decl(Decl::Var(v)) if v.decls.iter().all(|d| d.name.is_ident() && d.init.is_some()) => {
                        for d in &v.decls {
                            let name = d.name.as_ident().expect("checked").id.sym.to_string();
                            self.frames[at].0.insert(name, (*d.init.clone().expect("checked"), Some(at)));
                        }
                    }
                    other => items.push((other.clone(), Some(at))),
                }
            }
            self.suite(&items, names, &setups);
        }
    }

    /// `xs.forEach(function (x) { ... })` over an array written out in the
    /// tests: the function and the items.
    fn each_call(&self, e: &Expr) -> Option<(Function, Vec<Expr>)> {
        let Expr::Call(c) = e else { return None };
        let Callee::Expr(callee) = &c.callee else { return None };
        let Expr::Member(m) = &**callee else { return None };
        let MemberProp::Ident(p) = &m.prop else { return None };
        if &*p.sym != "forEach" || c.args.len() != 1 {
            return None;
        }
        let Expr::Fn(f) = &*c.args[0].expr else { return None };
        let items = match &*m.obj {
            Expr::Array(a) if a.elems.iter().all(|x| x.as_ref().is_some_and(|x| x.spread.is_none())) => {
                a.elems.iter().flatten().map(|x| (*x.expr).clone()).collect()
            }
            Expr::Ident(i) => self.arrays.get(&*i.sym)?.clone(),
            _ => return None,
        };
        Some(((*f.function).clone(), items))
    }

    /// `helper(args)`, where helper is one of the test file's own.
    fn helper_call(&self, e: &Expr) -> Option<(Function, Vec<Expr>)> {
        let Expr::Call(c) = e else { return None };
        let Callee::Expr(f) = &c.callee else { return None };
        let Expr::Ident(i) = &**f else { return None };
        let helper = self.helpers.get(&*i.sym)?;
        Some((helper.clone(), c.args.iter().map(|a| (*a.expr).clone()).collect()))
    }

    /// A new scope for a helper's body: its parameters stand for its
    /// arguments (which belong to `vis`).
    fn frame(&mut self, f: &Function, args: &[Expr], vis: Scope) -> usize {
        let mut frame = HashMap::new();
        for (k, p) in f.params.iter().enumerate() {
            let Pat::Ident(i) = &p.pat else {
                self.unsupported(p.span, "a helper parameter that isn't a plain name");
                continue;
            };
            let value = args.get(k).cloned().unwrap_or_else(|| Expr::Ident(Ident::new("undefined".into(), p.span, Default::default())));
            frame.insert(i.id.sym.to_string(), (value, vis));
        }
        self.frames.push((frame, vis));
        self.frames.len() - 1
    }

    /// `it(title, function () { ... })` (or a helper that returns the
    /// function): a `feat`, its `before`s first; mocha's `this` is `this_`.
    fn feat(&mut self, s: &Stmt, vis: Scope, setups: &[(Vec<Stmt>, Scope)]) {
        self.visible = vis;
        let args = call_args(s);
        let Some(title) = args.first().and_then(|a| self.known(&a.expr)) else {
            self.unsupported(s.span(), "an `it` whose title isn't known while porting");
            return;
        };
        let Some(test) = args.get(1) else { return };
        // The body, and how far down it sees.
        let (body, at) = match body_of(&test.expr) {
            Some(b) => (b, vis),
            None => match self.helper_call(&test.expr) {
                Some((f, a)) if returned_test(&f).is_some() => {
                    let body = returned_test(&f).and_then(|g| g.body.as_ref()).map(|b| b.stmts.clone()).unwrap_or_default();
                    let at = self.frame(&f, &a, vis);
                    (body, Some(at))
                }
                _ => {
                    self.unsupported(test.expr.span(), "a test that isn't a function written there");
                    return;
                }
            },
        };
        self.line(&format!("feat {} {{", quote(&title.text())));
        self.depth += 1;
        let saved_this = std::mem::replace(&mut self.this_scope, true);
        let start = self.out.len();
        for (stmts, v) in setups {
            self.visible = *v;
            for st in stmts {
                self.test_stmt(st);
            }
        }
        self.visible = at;
        for st in &body {
            self.test_stmt(st);
        }
        if self.out[start..].contains("this_") {
            let indent = "    ".repeat(self.depth);
            self.out.insert_str(start, &format!("{}var this_: Any = {{}}\n", indent));
        }
        self.this_scope = saved_this;
        self.depth -= 1;
        self.line("}");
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
                    // `f.bind(null, a, b)`: the call `f(a, b)`.
                    Expr::Call(CallExpr { callee: Callee::Expr(b), args, .. })
                        if matches!(&**b, Expr::Member(m) if matches!(&m.prop, MemberProp::Ident(p) if &*p.sym == "bind"))
                            && matches!(args.first().map(|a| &*a.expr), Some(Expr::Lit(Lit::Null(_))) | Some(Expr::This(_)) | None) =>
                    {
                        let Expr::Member(m) = &**b else { unreachable!() };
                        let call = Expr::Call(CallExpr {
                            span: m.span,
                            callee: Callee::Expr(m.obj.clone()),
                            args: args.iter().skip(1).cloned().collect(),
                            ..Default::default()
                        });
                        self.expr_stmt(&call);
                    }
                    other => self.unsupported(other.span(), "expecting a throw from something other than a function written there"),
                }
                self.depth -= 1;
                self.line("} catch e {");
                self.line(&format!("    {} = true", flag));
                if let Some(Expr::Lit(Lit::Regex(r))) = x.matching {
                    self.line(&format!(
                        "    expect js.exec({}, {}, exception.message(e)) != nil",
                        quote(&r.exp.to_string()),
                        quote(&r.flags.to_string())
                    ));
                }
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
    /// `assert.throws(f, /re/)`: what the error's message must match.
    matching: Option<&'a Expr>,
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
                return Some(Expectation { subject: &c.args[0].expr, negated, assertion: &last.sym, args: &call.args, matching: None });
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
    // `assert.throws(f, /re/)`: the error's message matches.
    let matching = match (method, args.get(1).map(|a| &*a.expr)) {
        ("throws", Some(e @ Expr::Lit(Lit::Regex(_)))) => Some(e),
        _ => None,
    };
    Some(Expectation { subject: &args[0].expr, negated, assertion, args: &args[1..values], matching })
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

/// A name, a literal or a field of a name: cheap to read twice.
fn cheap(e: &Expr) -> bool {
    match e {
        Expr::Ident(_) | Expr::Lit(_) | Expr::This(_) => true,
        Expr::Member(m) => matches!(m.prop, MemberProp::Ident(_)) && cheap(&m.obj),
        Expr::Paren(p) => cheap(&p.expr),
        _ => false,
    }
}

/// `o.k` or `o["k"]`: k.
fn string_key(p: &MemberProp) -> Option<String> {
    match p {
        MemberProp::Ident(i) => Some(i.sym.to_string()),
        MemberProp::Computed(c) => match &*c.expr {
            Expr::Lit(Lit::Str(s)) => Some(s.value.to_atom_lossy().to_string()),
            _ => None,
        },
        _ => None,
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

/// `a?.b?.m(x)` as `a.b.m(x)`, with what each `?.` tests (`a`, then `a.b`).
fn without_optional(o: &OptChainExpr, tests: &mut Vec<Expr>) -> Expr {
    let plain = |e: &Expr, tests: &mut Vec<Expr>| match e {
        Expr::OptChain(inner) => without_optional(inner, tests),
        other => other.clone(),
    };
    match &*o.base {
        OptChainBase::Member(m) => {
            let obj = plain(&m.obj, tests);
            if o.optional {
                tests.push(obj.clone());
            }
            Expr::Member(MemberExpr { span: m.span, obj: Box::new(obj), prop: m.prop.clone() })
        }
        OptChainBase::Call(c) => {
            let callee = plain(&c.callee, tests);
            if o.optional {
                tests.push(callee.clone());
            }
            Expr::Call(CallExpr { span: c.span, ctxt: c.ctxt, callee: Callee::Expr(Box::new(callee)), args: c.args.clone(), type_args: None })
        }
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
        Expr::Tpl(t) => t.exprs.iter().all(|e| pure(e)),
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

    /// Port one file's source, as the package's only module.
    fn port_source(source: &str, name: &str) -> Result<(Rc<Library>, String)> {
        let mut modules = Modules { dir: PathBuf::from("."), package: name.into(), done: HashMap::new(), stack: Vec::new(), code: Vec::new() };
        let (lib, code) = port_library(&mut modules, Path::new("./index.js"), source, "index.js", name)?;
        Ok((Rc::new(lib), code))
    }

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
        let (lib, code) = port_source(
            "var s = 1000;\nmodule.exports = function (val, options) {\n  options = options || {};\n  if (typeof val === 'string') return val.length + 's';\n  throw new Error('bad ' + val);\n};\n",
            "secs",
        )
        .unwrap();
        assert!(code.contains("func secs(val: Any, options_: Any) throws -> Any {"), "{}", code);
        assert!(code.contains("options = if js.truthy(options) { options } else { {} }"), "{}", code);
        assert!(code.contains("return js.add(val.length, \"s\")"), "{}", code);
        let tests = port_tests(
            "if (typeof require !== 'undefined') { expect = require('expect.js'); secs = require('./'); }\ndescribe('secs', function () {\n  it('works', function () {\n    expect(secs('ab')).to.be('2s');\n    expect(function () { secs(1); }).to.throwError();\n  });\n});\n",
            "test.js",
            &lib,
        )
        .unwrap();
        assert!(tests.contains("import \"./secs.ely\" as secs"), "{}", tests);
        assert!(tests.contains("expect secs.secs(\"ab\", nil) == \"2s\""), "{}", tests);
        assert!(tests.contains("expect threw1"), "{}", tests);
    }

    #[test]
    fn try_in_the_library() {
        let (lib, code) = port_source(
            "module.exports = safe\nmodule.exports.strict = strict\nfunction parse (t) { if (!t) throw new Error('none'); return t }\nfunction safe (t) { try { return parse(t) } catch (err) { return null } finally { t = 1 } }\nfunction strict (t) { try { return parse(t) } catch (e) { throw new Error('strict: ' + e.message) } }\n",
            "safe",
        )
        .unwrap();
        // A caught throw doesn't make the function `throws`; a rethrow does.
        assert!(!lib.throwing.contains("safe") && lib.throwing.contains("strict") && lib.throwing.contains("parse"), "{:?}", lib.throwing);
        assert!(code.contains("    try {\n        return parse(t)\n    } catch err {\n        return js.nullValue()\n    } finally {\n"), "{}", code);
        assert!(code.contains("exception.message(e)"), "{}", code);
    }

    #[test]
    fn template_strings() {
        let (_, code) = port_source("module.exports = f\nfunction f (n) { return `${n} item${n === 1 ? '' : 's'}\\n` }\n", "f").unwrap();
        assert!(code.contains("return (js.str(n) + \" item\" + js.str(if n == 1 { \"\" } else { \"s\" }) + \"\\n\")"), "{}", code);
        let (_, code) = port_source("module.exports = f\nfunction f () { return `` }\n", "f").unwrap();
        assert!(code.contains("return \"\""), "{}", code);
    }

    #[test]
    fn what_it_cant_port_stops_it() {
        let e = port_source("module.exports = function (a) { for (var k in a) {} };", "f").err().unwrap();
        assert!(e.message.contains("index.js:1: a `for ... in` loop isn't supported yet"), "{}", e.message);
    }

    #[test]
    fn classes_hoisting_and_changes_inside_expressions() {
        let (_, code) = port_source(
            "function C(x) { if (!(this instanceof C)) return new C(x); this.x = x; }\nC.prototype.get = function get(i) { var a = [1]; for (var i2 = 0, j = 0; i2 < 2; i2++) { a[j++] = i2; } a.length = j; return this.x || a; };\nC.prototype.fetch = C.prototype.get;\nmodule.exports = C;\n",
            "c",
        )
        .unwrap();
        assert!(code.contains("func C(this_: Any, x: Any) -> Any {"), "{}", code);
        assert!(code.contains("if !(js.instanceOf(this_, \"C\")) {"), "{}", code);
        assert!(code.contains("func C_new(a0: Any) -> Any {"), "{}", code);
        assert!(code.contains("func C_get(this_: Any, i: Any) -> Any {"), "{}", code);
        assert!(code.contains("    var j: Any = nil\n"), "{}", code);
        assert!(code.contains("js.set(a, j, i2)\n        j = j + 1\n"), "{}", code);
        assert!(code.contains("js.setLength(a, j)"), "{}", code);
    }

    #[test]
    fn helpers_that_write_describes_are_expanded() {
        let (lib, _) = port_source("module.exports = function f(r) { return r.a; };\n", "f").unwrap();
        let tests = port_tests(
            "var assert = require('assert')\nvar f = require('..')\ndescribe('f', function () {\n  when(undefined, function () {\n    it('reads', function () { assert.strictEqual(f(this.r), undefined) })\n  })\n  when('x', function () {\n    it('reads', check('x'))\n  })\n})\nfunction check(v) { return function () { assert.strictEqual(f(this.r), v) } }\nfunction when(a, fn) {\n  var d = !a ? 'when none' : 'when ' + a\n  describe(d, function () { before(function () { this.r = { a: a } }); fn() })\n}\n",
            "test.js",
            &lib,
        )
        .unwrap();
        assert!(tests.contains("spec \"f when none\" {"), "{}", tests);
        assert!(tests.contains("spec \"f when x\" {"), "{}", tests);
        assert!(tests.contains("this_[\"r\"] = {\"a\": \"x\"}"), "{}", tests);
        assert!(tests.contains("expect f.f(this_[\"r\"]) == \"x\""), "{}", tests);
    }
}
