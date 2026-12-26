//! JavaScript backend (Phase 6): the reference backend.
//!
//! Translates a checked program to one JavaScript file that runs on Node and
//! in browsers. The small runtime it needs (`js_runtime.js`) is copied into
//! the output, so the file has no dependencies.
//!
//! It works on the program as the type checker saw it (after destructuring,
//! contracts and imported-module calls are desugared, but before the
//! C-specific rewrites such as `for` → index loops), and asks the checker for
//! types where JavaScript can't tell on its own: `7 / 2` is integer division
//! only when both sides are `Int`, and a `Float` prints as `3.0`.

use crate::ast::*;
use crate::type_checker::{Type, TypeChecker};
use std::collections::{HashMap, HashSet};
use std::fmt::Write;

const RUNTIME: &str = include_str!("js_runtime.js");
/// The browser UI runtime (Phase 9): components drawn into the DOM.
pub const UI_RUNTIME: &str = include_str!("js_ui.js");

/// The UI runtime for a page. A debug build has all of it; any other leaves
/// out the parts marked `<debug>` (the inspector and its styles), so a
/// release page doesn't carry them.
pub fn ui_runtime(debug: bool) -> String {
    if debug {
        return UI_RUNTIME.to_string();
    }
    let mut out = String::with_capacity(UI_RUNTIME.len());
    let mut skipping = false;
    for line in UI_RUNTIME.lines() {
        let t = line.trim();
        if t.starts_with("// <debug>") || t == "/* <debug> */" {
            skipping = true;
            if t.starts_with("// <debug>") {
                out.push_str("  const inspector = { start() {}, draw() {} };\n");
            }
            continue;
        }
        if t == "// </debug>" || t == "/* </debug> */" {
            skipping = false;
            continue;
        }
        if !skipping {
            out.push_str(line);
            out.push('\n');
        }
    }
    out
}

/// Built-in modules: `fs.readFile(...)` → `__ely.fs.readFile(...)`.
const MODULES: &[&str] = &[
    "console", "fs", "transport", "string", "regex", "datetime", "auth", "dict", "set", "json", "js",
    "math", "env", "http", "worker", "webworker", "exception", "process", "unique", "jsobject", "jsreflect", "langchain",
    "langgraph", "game", "parent", "screen", "server", "gpio", "wifi", "i2c", "mqtt", "spi", "bits", "storage", "tcp", "timer", "nav", "sqlite", "share", "clipboard",
];

/// Names that are reserved in JavaScript but fine in Elysium.
const JS_RESERVED: &[&str] = &[
    "arguments", "await", "case", "catch", "class", "const", "continue", "debugger", "default",
    "delete", "do", "enum", "eval", "export", "extends", "finally", "function", "implements",
    "import", "in", "instanceof", "interface", "let", "new", "package", "private", "protected",
    "public", "static", "super", "switch", "typeof", "var", "void", "with", "yield", "undefined",
    "NaN", "Infinity", "Object", "Array", "String", "Number", "Boolean", "Math", "JSON", "Date",
    "Promise", "Symbol", "Error", "Map", "Set", "process", "require", "module", "globalThis",
];

#[derive(Clone, Copy, PartialEq)]
pub enum JsMode {
    /// Run `main`.
    Run,
    /// Run every `spec` and report.
    Test,
    /// A web page (Phase 9): an ES module that shows the root component.
    Web,
}

pub struct JsEmitter<'a> {
    tc: Option<&'a TypeChecker>,
    out: String,
    /// Where each statement's code starts, for the source map.
    marks: super::sourcemap::Marks,
    indent: usize,
    /// variant name → (enum name, field names)
    variants: HashMap<String, (String, Vec<String>)>,
    /// class name → field names
    classes: HashMap<String, Vec<String>>,
    /// Fields of the class whose methods are being emitted.
    class_fields: Option<HashSet<String>>,
    /// Local names in scope (to tell `name` the field from `name` the local),
    /// each with its JavaScript name: a `let` that redeclares a name in the
    /// same scope (`let x = x + 1`) gets a fresh one, `x$2`.
    locals: Vec<HashMap<String, String>>,
    in_async: bool,
    tmp: usize,
    /// The top-level `let`s of files: emitted as assignments to module variables.
    module_lets: HashSet<*const Let>,
    /// The names of those module variables: one named like a module (`screen`) hides the module.
    globals: HashSet<String>,
    /// component name → prop names
    components: HashMap<String, Vec<String>>,
    /// The component being emitted, for time-travel labels.
    component: String,
    /// Functions of core modules (decision 24): name here → (module, name
    /// there). In a web page they call the module's `.wasm`.
    core: HashMap<String, (String, String)>,
    /// Record changes for time travel (a development build).
    time_travel: bool,
    /// Functions run with `spawn` (decision 29): a task finds them by name.
    spawned: std::collections::BTreeSet<String>,
    /// Split components that may not show at first into their own files.
    split: bool,
    /// Those files: (the component's JavaScript name, its code).
    chunks: Vec<(String, String)>,
    /// Top-level functions only ever run by `spawn`: made `async`, so their
    /// `wait` lets a browser worker hear its messages (`parent.tryReceive()`).
    task_only: std::collections::HashSet<String>,
}

/// Options for a web page.
#[derive(Default)]
pub struct WebOptions {
    /// Core modules' functions: name here → (module, name there).
    pub core: HashMap<String, (String, String)>,
    /// Record every change and show the time-travel bar.
    pub time_travel: bool,
}

/// A web page's script: the program, its components, and the UI runtime,
/// as an ES module that shows the root component in `#app`.
pub fn emit_web(program: &Program, tc: Option<&TypeChecker>, options: WebOptions) -> String {
    emit_web_mapped(program, tc, options, super::sourcemap::Names::Absolute).code
}

/// A page's script and its source map.
pub fn emit_web_mapped(program: &Program, tc: Option<&TypeChecker>, options: WebOptions, names: super::sourcemap::Names) -> super::sourcemap::Mapped {
    let mut e = new_emitter(tc);
    e.core = options.core;
    e.time_travel = options.time_travel;
    e.emit(program, JsMode::Web);
    super::sourcemap::finish(&e.out, &e.marks, names)
}

/// A page's script and which source line each of its lines is (to minify
/// it and still make its source map).
pub fn emit_web_lines(program: &Program, tc: Option<&TypeChecker>, options: WebOptions, names: super::sourcemap::Names) -> super::sourcemap::Lines {
    emit_web_split(program, tc, options, names, false).0
}

/// A lazy component's file: its name, and its code with line places.
pub struct Chunk {
    pub file: String,
    pub lines: super::sourcemap::Lines,
}

/// A page for production: with `split`, components that may not show at
/// first (they're only ever inside an `if` in markup) and are big enough
/// come in their own files, loaded when first shown.
pub fn emit_web_split(
    program: &Program,
    tc: Option<&TypeChecker>,
    options: WebOptions,
    names: super::sourcemap::Names,
    split: bool,
) -> (super::sourcemap::Lines, Vec<Chunk>) {
    let mut e = new_emitter(tc);
    e.core = options.core;
    e.time_travel = options.time_travel;
    e.split = split && !options.time_travel;
    e.emit(program, JsMode::Web);
    let main = super::sourcemap::lines(&e.out, &e.marks, names.again());
    let chunks = std::mem::take(&mut e.chunks)
        .into_iter()
        .map(|(name, code)| Chunk { file: super::shake::chunk_file(&name), lines: super::sourcemap::lines(&code, &e.marks, names.again()) })
        .collect();
    (main, chunks)
}

pub use super::lazy::LAZY_MIN;

/// The components to load lazily, by their JavaScript names.
fn lazy_components(program: &Program, root: Option<&str>) -> Vec<String> {
    super::lazy::conditional_components(program, root).iter().map(|n| mangle(n)).collect()
}

fn new_emitter(tc: Option<&TypeChecker>) -> JsEmitter<'_> {
    JsEmitter {
        tc,
        out: String::new(),
        marks: Default::default(),
        indent: 0,
        variants: HashMap::new(),
        classes: HashMap::new(),
        class_fields: None,
        locals: vec![HashMap::new()],
        in_async: false,
        tmp: 0,
        module_lets: HashSet::new(),
            globals: HashSet::new(),
        components: HashMap::new(),
        component: String::new(),
        core: HashMap::new(),
        time_travel: false,
        spawned: Default::default(),
        split: false,
        chunks: Vec::new(),
        task_only: Default::default(),
    }
}

pub fn emit_program(program: &Program, tc: Option<&TypeChecker>, mode: JsMode) -> String {
    emit_program_mapped(program, tc, mode, super::sourcemap::Names::Absolute).code
}

/// The program and its source map, which names the sources as `names` says.
pub fn emit_program_mapped(program: &Program, tc: Option<&TypeChecker>, mode: JsMode, names: super::sourcemap::Names) -> super::sourcemap::Mapped {
    let mut e = new_emitter(tc);
    e.emit(program, mode);
    super::sourcemap::finish(&e.out, &e.marks, names)
}

/// The functions that `spawn` runs and nothing else names: those that are
/// only ever a task's body.
/// The component a page shows: `App`, else the last one.
fn root_component(program: &Program) -> Option<String> {
    program
        .items
        .iter()
        .filter_map(|i| match &i.value {
            Item::Component(c) => Some(c.name.clone()),
            _ => None,
        })
        .fold(None, |found: Option<String>, n| if found.as_deref() == Some("App") { found } else { Some(n) })
}

fn task_only(program: &Program) -> std::collections::HashSet<String> {
    let mut spawned: std::collections::HashMap<String, usize> = Default::default();
    let mut named: std::collections::HashMap<String, usize> = Default::default();
    let mut count = |e: &mut Expr| match e {
        Expr::Call { callee, args } => {
            if matches!(&callee.value, Expr::Identifier(n) if n == "__spawn") {
                if let Some(Expr::Identifier(f)) = args.first().map(|a| &a.value) {
                    *spawned.entry(f.clone()).or_default() += 1;
                }
            }
        }
        Expr::Identifier(n) => *named.entry(n.clone()).or_default() += 1,
        _ => {}
    };
    for item in &program.items {
        match &item.value {
            Item::Function(f) => crate::frontend::ast::walk_block_exprs_mut(&mut f.body.clone(), &mut count),
            Item::Class(c) => {
                for m in &c.methods {
                    crate::frontend::ast::walk_block_exprs_mut(&mut m.body.clone(), &mut count);
                }
            }
            _ => {}
        }
    }
    spawned.into_iter().filter(|(f, n)| named.get(f) == Some(n)).map(|(f, _)| f).collect()
}

/// A property or method name: JavaScript allows keywords there (`box.delete()`).
fn prop(name: &str) -> String {
    name.replace(|c: char| !(c.is_alphanumeric() || c == '_' || c == '$'), "_")
}

fn mangle(name: &str) -> String {
    if JS_RESERVED.contains(&name) {
        format!("{}$", name)
    } else {
        name.replace(|c: char| !(c.is_alphanumeric() || c == '_' || c == '$'), "_")
    }
}

pub fn js_string(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\u{2028}' => out.push_str("\\u2028"),
            '\u{2029}' => out.push_str("\\u2029"),
            c if (c as u32) < 0x20 => {
                let _ = write!(out, "\\u{:04x}", c as u32);
            }
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

fn float_text(f: f64) -> String {
    if f.is_finite() && f.fract() == 0.0 {
        format!("{:.1}", f)
    } else {
        format!("{}", f)
    }
}

/// Does this type contain a `Float` (so printing needs to know)?
fn has_float(t: &Type) -> bool {
    match t {
        Type::Float => true,
        Type::Array(i) | Type::Option(i) | Type::Future(i) => has_float(i),
        Type::Result(a, b) => has_float(a) || has_float(b),
        Type::Tuple(ts) | Type::Union(ts) => ts.iter().any(has_float),
        Type::Record(m) => m.values().any(has_float),
        _ => false,
    }
}

/// A short description of a type for the runtime's `show`: only where floats are.
fn shape(t: &Type) -> String {
    match t {
        Type::Float => "\"f\"".into(),
        Type::Array(i) => format!("[{}]", shape(i)),
        Type::Option(i) | Type::Future(i) => shape(i),
        Type::Result(a, b) => format!("{{\"ok\":{},\"err\":{}}}", shape(a), shape(b)),
        Type::Tuple(ts) => format!("{{\"t\":[{}]}}", ts.iter().map(shape).collect::<Vec<_>>().join(",")),
        Type::Record(m) => {
            let mut keys: Vec<_> = m.keys().collect();
            keys.sort();
            let parts: Vec<String> = keys.iter().map(|k| format!("{}:{}", js_string(k), shape(&m[*k]))).collect();
            format!("{{\"r\":{{{}}}}}", parts.join(","))
        }
        _ => "0".into(),
    }
}

/// Does this block (not counting nested functions) use `?`?
fn uses_propagate(block: &Block) -> bool {
    fn in_expr(e: &Expr) -> bool {
        match e {
            Expr::ErrorPropagate(_) => true,
            Expr::BinaryOp { left, right, .. } => in_expr(&left.value) || in_expr(&right.value),
            Expr::UnaryOp { operand, .. } => in_expr(&operand.value),
            Expr::Call { callee, args } => in_expr(&callee.value) || args.iter().any(|a| in_expr(&a.value)),
            Expr::MethodCall { object, args, .. } => in_expr(&object.value) || args.iter().any(|a| in_expr(&a.value)),
            Expr::IfThenElse { condition, then_expr, else_expr } => {
                in_expr(&condition.value) || in_expr(&then_expr.value) || else_expr.as_ref().map_or(false, |e| in_expr(&e.value))
            }
            Expr::Block(b) => uses_propagate(b),
            Expr::Array(xs) | Expr::Tuple(xs) => xs.iter().any(|x| in_expr(&x.value)),
            Expr::Record(fs) => fs.iter().any(|(_, x)| in_expr(&x.value)),
            Expr::Index { target, index } => in_expr(&target.value) || in_expr(&index.value),
            Expr::MemberAccess { target, .. } => in_expr(&target.value),
            Expr::Spread(x) | Expr::Await(x) => in_expr(&x.value),
            Expr::BcAnnotation { expr, .. } => in_expr(&expr.value),
            Expr::MatchExpression { value, arms } => in_expr(&value.value) || arms.iter().any(|a| uses_propagate(&a.body)),
            Expr::Is { value, .. } => in_expr(&value.value),
            _ => false,
        }
    }
    block.statements.iter().any(|s| match &s.value {
        Stmt::Let(l) => l.value.value.as_ref().map_or(false, in_expr),
        Stmt::Expr(e) => in_expr(&e.value),
        Stmt::Return(Some(e)) => in_expr(&e.value),
        Stmt::Assign(a) => in_expr(&a.value.value.value),
        Stmt::If(i) => {
            in_expr(&i.value.condition.value)
                || uses_propagate(&i.value.then_block)
                || i.value.else_block.as_ref().map_or(false, uses_propagate)
        }
        Stmt::While(w) => in_expr(&w.value.condition.value) || uses_propagate(&w.value.body),
        Stmt::For(f) => in_expr(&f.value.iterable.value) || uses_propagate(&f.value.body),
        Stmt::Match(m) => in_expr(&m.value.value.value) || m.value.arms.iter().any(|a| uses_propagate(&a.body)),
        Stmt::TryCatch(t) => uses_propagate(&t.value.try_block) || uses_propagate(&t.value.catch_block),
        Stmt::OnlyGuard(g) => uses_propagate(&g.value.body),
        Stmt::UnsafeBlock(u) => uses_propagate(&u.value.body),
        Stmt::Bench(b) => uses_propagate(&b.value.body),
        _ => false,
    })
}

impl<'a> JsEmitter<'a> {
    // ----- output helpers -----

    /// Where the code for `span` starts (taken out again by `sourcemap::finish`).
    fn mark(&mut self, span: &crate::error::SourceSpan) {
        let m = self.marks.mark(span);
        self.out.push_str(&m);
    }

    fn line(&mut self, text: &str) {
        for _ in 0..self.indent {
            self.out.push_str("  ");
        }
        self.out.push_str(text);
        self.out.push('\n');
    }

    fn fresh(&mut self, base: &str) -> String {
        self.tmp += 1;
        format!("${}{}", base, self.tmp)
    }

    fn type_of(&self, e: &Expr) -> Type {
        match self.tc {
            Some(tc) => tc.type_of(e),
            None => Type::Unknown,
        }
    }

    fn push_scope(&mut self) {
        self.locals.push(HashMap::new());
    }

    fn pop_scope(&mut self) {
        self.locals.pop();
    }

    fn declare(&mut self, name: &str) {
        if let Some(s) = self.locals.last_mut() {
            s.insert(name.to_string(), mangle(name));
        }
    }

    /// Declare a `let`'s name and return its JavaScript name.
    fn declare_let(&mut self, name: &str) -> String {
        let js = match self.locals.last() {
            Some(s) if s.contains_key(name) => {
                self.tmp += 1;
                format!("{}${}", mangle(name), self.tmp)
            }
            _ => mangle(name),
        };
        if let Some(s) = self.locals.last_mut() {
            s.insert(name.to_string(), js.clone());
        }
        js
    }

    fn is_local(&self, name: &str) -> bool {
        self.locals.iter().any(|s| s.contains_key(name))
    }

    fn local_js_name(&self, name: &str) -> Option<&String> {
        self.locals.iter().rev().find_map(|s| s.get(name))
    }

    // ----- program -----

    /// The program, after the parts of the runtime it uses (tree shaking:
    /// see `shake`).
    fn emit(&mut self, program: &Program, mode: JsMode) {
        self.emit_all(program, mode);
        let Some(at) = self.out.find(RUNTIME) else { return };
        let program_code = self.out.split_off(at + RUNTIME.len());
        self.out.truncate(at);
        let ui_text = ui_runtime(self.time_travel);
        let ui = if mode == JsMode::Web { ui_text.as_str() } else { "" };
        let program_code = super::shake::program(&program_code);
        let uses = format!("{}\n{}", ui, program_code);
        self.out.push_str(&super::shake::runtime(RUNTIME, &uses));
        if self.split {
            let root = root_component(program);
            let lazy = lazy_components(program, root.as_deref());
            let split = super::shake::split(&program_code, &lazy, LAZY_MIN);
            self.out.push_str(&split.main);
            self.chunks = split.chunks;
        } else {
            self.out.push_str(&program_code);
        }
    }

    fn emit_all(&mut self, program: &Program, mode: JsMode) {
        self.task_only = task_only(program);
        self.out.push_str("// Generated by the Elysium compiler (JavaScript backend).\n");
        if mode == JsMode::Web {
            // An ES module (strict already): core modules come in as imports.
            let mut modules: Vec<&String> = self.core.values().map(|(m, _)| m).collect();
            modules.sort();
            modules.dedup();
            for m in &modules {
                self.out.push_str(&format!("import * as $core_{m} from \"./{m}.js\";\n"));
            }
        } else {
            self.out.push_str("\"use strict\";\n");
        }
        self.out.push_str(RUNTIME);
        self.out.push('\n');
        if mode == JsMode::Web {
            self.out.push_str(&ui_runtime(self.time_travel));
            self.out.push('\n');
        }
        // (The UI runtime goes through `shake::program` with the program:
        // its top-level functions the program doesn't use go too.)

        for item in &program.items {
            match &item.value {
                Item::Enum(en) => {
                    for v in &en.variants {
                        let fields = v
                            .fields
                            .iter()
                            .enumerate()
                            .map(|(i, f)| if f.name.is_empty() { format!("_{}", i) } else { f.name.clone() })
                            .collect();
                        self.variants.insert(v.name.clone(), (en.name.clone(), fields));
                    }
                }
                Item::Class(c) => {
                    self.classes.insert(c.name.clone(), c.fields.iter().map(|f| f.name.clone()).collect());
                }
                Item::Component(c) => {
                    self.components.insert(c.name.clone(), c.params.iter().map(|p| p.name.clone()).collect());
                }
                _ => {}
            }
        }

        // Top-level variables of every file are module variables.
        let mut module_vars = Vec::new();
        let mut inits = Vec::new();
        let mut root_main: Option<&Function> = None;
        for item in &program.items {
            if let Item::Function(f) = &item.value {
                if is_module_main(&f.name) {
                    module_vars.extend(module_var_names(&f.body));
                    for s in &f.body.statements {
                        if let Stmt::Let(l) = &s.value {
                            self.module_lets.insert(&l.value as *const Let);
                        }
                    }
                    if f.name == "main" {
                        root_main = Some(f);
                    } else {
                        inits.push(mangle(&f.name));
                    }
                }
            }
        }
        self.globals.extend(module_vars.iter().cloned());
        if !module_vars.is_empty() {
            // A name set twice at the top level is one module variable.
            let mut names: Vec<String> = Vec::new();
            for n in &module_vars {
                let m = mangle(n);
                if !names.contains(&m) {
                    names.push(m);
                }
            }
            self.line(&format!("let {};", names.join(", ")));
            // A development page keeps them through a reload (`elysium dev`).
            if self.time_travel {
                let get: Vec<String> = names.iter().map(|n| format!("{}: {}", crate::backend::js::js_string(n), n)).collect();
                let set: Vec<String> = names.iter().map(|n| format!("if ({k} in o) {n} = o[{k}];", k = crate::backend::js::js_string(n), n = n)).collect();
                // Its classes by name, read when it saves (they're defined further down).
                let classes: Vec<String> = program
                    .items
                    .iter()
                    .filter_map(|i| match &i.value {
                        Item::Class(c) => Some(mangle(&c.name)),
                        _ => None,
                    })
                    .map(|n| format!("{}: {}", crate::backend::js::js_string(&n), n))
                    .collect();
                self.line(&format!("__ely.keep(() => ({{{}}}), (o) => {{ {} }}, () => ({{{}}}));", get.join(", "), set.join(" "), classes.join(", ")));
            }
        }

        let mut has_main = false;
        let mut specs = Vec::new();
        for item in &program.items {
            self.mark(&item.span);
            match &item.value {
                Item::Hardware(_) | Item::Profile(_) => {}
                Item::Function(f) => {
                    if f.name == "main" {
                        has_main = true;
                    }
                    self.emit_function(f, None);
                    if let Some(expr) = &f.schedule_expr {
                        let name = mangle(&f.name);
                        self.line(&format!("__ely.schedule({}, {});", js_string(expr), name));
                    }
                }
                Item::Enum(en) => self.emit_enum(en),
                Item::Class(c) => {
                    self.emit_class(c);
                    // A component a game draws (`game.ui`), made by name.
                    if c.doc_comment.as_deref() == Some(crate::backend::native_ui::MARK) {
                        self.line(&format!("__ely.game.component({}, (p) => new {}(p));", js_string(&c.name), mangle(&c.name)));
                    }
                }
                Item::Worker(w) => {
                    // A worker is a function the runtime may run off the main thread.
                    let f = Function {
                        name: w.name.clone(),
                        params: w.params.clone(),
                        return_type: None,
                        body: w.body.clone(),
                        is_async: true,
                        is_private: false,
                        is_lazy: false,
                        is_getter: false,
                        is_setter: false,
                        schedule_expr: None,
                        doc_comment: None,
                        bc_reason: None,
                        stub_envs: None,
                        type_params: vec![],
                        is_throws: false,
                        platform: Platform::Common,
                        needs: Vec::new(),
                    };
                    self.emit_function(&f, None);
                }
                Item::Spec(s) => specs.push(s),
                Item::Component(c) => {
                    if mode == JsMode::Web {
                        self.emit_component(c);
                    } else {
                        self.line(&format!("// component {} is drawn by the web target (--target web).", c.name));
                    }
                }
                Item::TypeAlias(_) | Item::Interface(_) | Item::Import(..) | Item::Extension(_) => {}
            }
        }

        // Imported files set themselves up first, in import order.
        let init_call = |inits: &[String]| -> String {
            inits.iter().map(|i| format!("{}();", i)).collect::<Vec<_>>().join(" ")
        };
        // Background tasks load this same file again; they find their
        // functions here. Under Node `main` (and with it the top-level
        // setup) doesn't run in a task, so the task sets up first.
        if !self.spawned.is_empty() {
            let mut table: Vec<String> =
                self.spawned.iter().map(|n| format!("{}: {}", js_string(n), mangle(n))).collect();
            if mode == JsMode::Run && !inits.is_empty() {
                table.push(format!("__init: () => {{ {} }}", init_call(&inits)));
            }
            self.line(&format!("__ely.tasks({{ {} }});", table.join(", ")));
        }
        match mode {
            JsMode::Web => {
                // The files' top-level variables, then the core modules, then the page.
                if !inits.is_empty() {
                    let calls = init_call(&inits);
                    self.line(&calls);
                }
                if let Some(m) = root_main {
                    for s in &m.body.statements {
                        if matches!(s.value, Stmt::Let(_)) {
                            self.emit_stmt(&s.value, false);
                        }
                    }
                }
                let mut modules: Vec<String> = self.core.values().map(|(m, _)| m.clone()).collect();
                modules.sort();
                modules.dedup();
                for m in modules {
                    self.line(&format!("await $core_{}.load();", m));
                }
                let root = root_component(program);
                // `theme { ... }`: the page's colours, font and corners, before it draws.
                let (light, dark) = super::themes(program);
                if light || dark {
                    let call = |has: bool, n: &str| if has { format!("{}()", mangle(n)) } else { "null".into() };
                    // A page's views, or a game's drawing and its `game.ui` menus.
                    let to = if root.is_some() { "__ui" } else { "__ely.game" };
                    self.line(&format!("{}.theme({}, {});", to, call(light, "theme_light"), call(dark, "theme_dark")));
                }
                if self.time_travel {
                    self.line("__ui.history.enabled = true;");
                    if root.is_some() {
                        self.line("__ely.restoreKept();");
                    }
                }
                match root {
                    Some(r) if !self.spawned.is_empty() => {
                        self.line(&format!("if (!__ely.asTask()) __ui.mount({});", mangle(&r)))
                    }
                    Some(r) => self.line(&format!("__ui.mount({});", mangle(&r))),
                    // No component: the page runs `main` (a game draws on a canvas).
                    None if has_main => self.line("__ely.runMain(main);"),
                    None => self.line("__ely.panic(\"a web page needs a `component` to show\");"),
                }
            }
            JsMode::Run => {
                if has_main {
                    if inits.is_empty() {
                        self.line("__ely.runMain(main);");
                    } else {
                        let calls = init_call(&inits);
                        let a = if self.in_async_main(program) { "async " } else { "" };
                        self.line(&format!("__ely.runMain({}() => {{ {} return main(); }});", a, calls));
                    }
                } else if !inits.is_empty() {
                    let calls = init_call(&inits);
                    self.line(&format!("__ely.runMain(() => {{ {} }});", calls));
                }
            }
            JsMode::Test => {
                // Tests see the files' top-level variables, but don't run the program.
                if !inits.is_empty() {
                    let calls = init_call(&inits);
                    self.line(&calls);
                }
                if let Some(m) = root_main {
                    for s in &m.body.statements {
                        if matches!(s.value, Stmt::Let(_)) {
                            self.emit_stmt(&s.value, false);
                        }
                    }
                }
                self.line("__ely.runSpecs([");
                self.indent += 1;
                for s in specs {
                    self.line(&format!("[{}, [", js_string(&s.name)));
                    self.indent += 1;
                    for feat in &s.feats {
                        // A test that awaits an async func is async itself.
                        let is_async = format!("{:?}", feat.body).contains("Await(");
                        self.line(&format!("[{}, {}() => {{", js_string(&feat.name), if is_async { "async " } else { "" }));
                        self.indent += 1;
                        self.push_scope();
                        let saved_async = std::mem::replace(&mut self.in_async, is_async);
                        self.emit_block_stmts(&feat.body, false);
                        self.in_async = saved_async;
                        self.pop_scope();
                        self.indent -= 1;
                        self.line("}],");
                    }
                    self.indent -= 1;
                    self.line("]],");
                }
                self.indent -= 1;
                self.line("]);");
            }
        }
    }

    // ----- components (Phase 9, the web) -----

    fn emit_component(&mut self, c: &Component) {
        let name = mangle(&c.name);
        self.component = c.name.clone();
        self.line(&format!("class {} extends __ui.Component {{", name));
        self.indent += 1;
        // State starts from its value; props are read through `this.props`.
        self.line("constructor(props) {");
        self.indent += 1;
        self.line("super(props);");
        self.push_scope();
        self.component_scope(c);
        for st in &c.state_vars {
            let v = st.initial_value.as_ref().map(|e| self.expr(e)).unwrap_or_else(|| "null".into());
            self.line(&format!("this.{} = {};", prop(&st.name), v));
        }
        self.pop_scope();
        self.indent -= 1;
        self.line("}");
        // Time travel copies the state out and puts it back.
        let keys: Vec<String> = c.state_vars.iter().map(|st| format!("{}: this.{}", js_string(&st.name), prop(&st.name))).collect();
        self.line(&format!("$state() {{ return {{{}}}; }}", keys.join(", ")));
        let puts: Vec<String> = c.state_vars.iter().map(|st| format!("this.{} = s[{}];", prop(&st.name), js_string(&st.name))).collect();
        self.line(&format!("$restore(s) {{ {} }}", puts.join(" ")));
        self.line("render() {");
        self.indent += 1;
        self.push_scope();
        self.component_scope(c);
        self.emit_block_stmts(&c.body, false);
        match &c.view {
            Some(v) => {
                let w = self.view(v);
                self.line(&format!("return {};", w));
            }
            None => self.line("return __ui.view(\"Column\", {}, [], [], {});"),
        }
        self.pop_scope();
        self.indent -= 1;
        self.line("}");
        self.indent -= 1;
        self.line("}");
        self.line("");
        self.component.clear();
    }

    /// Inside a component, a prop is `this.props.name` and a state is `this.name`.
    fn component_scope(&mut self, c: &Component) {
        let scope = self.locals.last_mut().unwrap();
        for p in &c.params {
            scope.insert(p.name.clone(), format!("this.props.{}", prop(&p.name)));
        }
        for st in &c.state_vars {
            scope.insert(st.name.clone(), format!("this.{}", prop(&st.name)));
        }
    }

    /// Statements run as one change: re-render after, and record it.
    fn change_fn(&mut self, label: &str, params: String, body: &[&dyn Fn(&mut Self)], typing: bool) -> String {
        let saved = std::mem::take(&mut self.out);
        let saved_indent = self.indent;
        self.indent = 2;
        for f in body {
            f(self);
        }
        let inner = std::mem::replace(&mut self.out, saved);
        self.indent = saved_indent;
        let t = if typing { ", true" } else { "" };
        format!("({}) => {{\n  __ui.change(this, {}, () => {{\n{}  }}{});\n}}", params, js_string(label), inner, t)
    }

    /// `onClick { ... }`: an event handler.
    fn handler(&mut self, label: &str, param: Option<&str>, body: &Block) -> String {
        self.push_scope();
        let p = param.map(|p| self.declare_let(p)).unwrap_or_default();
        let f = self.change_fn(label, p, &[&|e: &mut Self| e.emit_block_stmts(body, false)], false);
        self.pop_scope();
        f
    }

    /// `(t) -> { t.done = true }` passed to a component: a change too.
    fn callback(&mut self, label: &str, params: &[Param], body: &Expr) -> String {
        self.push_scope();
        for p in params {
            self.declare(&p.name);
        }
        let plist = self.param_list(params);
        let f = self.change_fn(
            label,
            plist,
            &[&|e: &mut Self| match body {
                Expr::Block(b) => e.emit_block_stmts(b, false),
                other => {
                    let v = e.expr(other);
                    e.line(&format!("{};", v));
                }
            }],
            false,
        );
        self.pop_scope();
        f
    }

    /// A value a view shows: a Float shows as `3.0`, as everywhere else.
    fn shown(&mut self, e: &Expr) -> String {
        let t = self.type_of(e);
        let v = self.expr(e);
        if has_float(&t) {
            format!("__ely.show({}, {})", v, shape(&t))
        } else {
            v
        }
    }

    fn view(&mut self, v: &ViewNode) -> String {
        // `key={...}`: which item of a list it is, so the page keeps its state.
        let key = v.args.iter().find(|a| a.name.as_deref() == Some("key")).map(|a| a.value.clone());
        let key = match key {
            Some(k) => {
                let k = self.expr(&k);
                format!(", {}", k)
            }
            None => String::new(),
        };
        // The view's own arguments, not copied: the checker knows each
        // expression's type by where it is, and a Float shows as `3.0`.
        let own: Vec<_> = v.args.iter().filter(|a| a.name.as_deref() != Some("key")).collect();
        if let Some(props) = self.components.get(&v.name).cloned() {
            let mut args: Vec<String> = own
                .iter()
                .enumerate()
                .map(|(i, a)| {
                    let n = a.name.clone().unwrap_or_else(|| props.get(i).cloned().unwrap_or_default());
                    let value = match &a.value {
                        Expr::Lambda { params, body } if format!("{:?}", body).contains("Assign(") => {
                            let label = format!("{}: {}", self.component, n);
                            self.callback(&label, params, &body.value)
                        }
                        other => self.expr(other),
                    };
                    format!("{}: {}", prop(&n), value)
                })
                .collect();
            // Views between its tags: its `children`.
            if props.iter().any(|p| p == "children") && !own.iter().any(|a| a.name.as_deref() == Some("children")) {
                let kids = self.view_children(&v.children);
                args.push(format!("children: [{}]", kids));
            }
            return format!("__ui.comp({}, {{{}}}{})", mangle(&v.name), args.join(", "), key);
        }
        let mut named = Vec::new();
        let mut values = Vec::new();
        let mut handlers = Vec::new();
        for a in own {
            match &a.name {
                Some(n) => {
                    let value = if matches!(n.as_str(), "label" | "title") { self.shown(&a.value) } else { self.expr(&a.value) };
                    named.push(format!("{}: {}", js_string(n), value));
                    if a.binding {
                        // `value <- name`: the input sets the state.
                        let target = self.expr(&a.value);
                        let label = format!("{}: {} ← {}", self.component, crate::backend::dart::show_expr(&a.value), v.name);
                        let line = format!("{} = v;", target);
                        let f = self.change_fn(&label, "v".into(), &[&|e: &mut Self| e.line(&line)], true);
                        handlers.push(format!("\"$bind\": {}", f));
                    }
                }
                None => {
                    let value = self.shown(&a.value);
                    values.push(value);
                }
            }
        }
        for h in &v.handlers {
            let label = format!("{}: {} {}", self.component, v.name, h.event);
            let f = self.handler(&label, h.param.as_deref(), &h.body);
            handlers.push(format!("{}: {}", js_string(&h.event), f));
        }
        let children = self.view_children(&v.children);
        format!(
            "__ui.view({}, {{{}}}, [{}], [{}], {{{}}}{})",
            js_string(&v.name),
            named.join(", "),
            values.join(", "),
            children,
            handlers.join(", "),
            key
        )
    }

    fn view_children(&mut self, children: &[ViewChild]) -> String {
        let mut parts = Vec::new();
        for c in children {
            match c {
                ViewChild::View(v) => parts.push(self.view(v)),
                ViewChild::Splice { expr, .. } => {
                    let e = self.expr(expr);
                    parts.push(format!("...({} ?? [])", e));
                }
                ViewChild::If { cond, then, els, .. } => {
                    let c = self.expr(cond);
                    let t = self.view_children(then);
                    let e = self.view_children(els);
                    parts.push(format!("...({} === true ? [{}] : [{}])", c, t, e));
                }
                ViewChild::For { var, iter, body, .. } => {
                    let it = self.expr(iter);
                    self.push_scope();
                    let d = self.declare_let(var);
                    let b = self.view_children(body);
                    self.pop_scope();
                    parts.push(format!("...[...__ely.iter({})].flatMap(({}) => [{}])", it, d, b));
                }
            }
        }
        parts.join(", ")
    }

    fn in_async_main(&self, program: &Program) -> bool {
        program.items.iter().any(|i| matches!(&i.value, Item::Function(f) if f.name == "main" && f.is_async))
    }

    fn emit_enum(&mut self, en: &Enum) {
        for v in &en.variants {
            let (_, fields) = self.variants[&v.name].clone();
            let name = mangle(&v.name);
            if fields.is_empty() {
                self.line(&format!(
                    "const {} = Object.freeze({{ $enum: {}, $tag: {}, $v: [] }});",
                    name,
                    js_string(&en.name),
                    js_string(&v.name)
                ));
            } else {
                let params: Vec<String> = (0..fields.len()).map(|i| format!("a{}", i)).collect();
                let named: Vec<String> = fields
                    .iter()
                    .enumerate()
                    .map(|(i, f)| format!("{}: a{}", js_string(f), i))
                    .collect();
                self.line(&format!(
                    "function {}({}) {{ return Object.freeze({{ $enum: {}, $tag: {}, $v: [{}], {} }}); }}",
                    name,
                    params.join(", "),
                    js_string(&en.name),
                    js_string(&v.name),
                    params.join(", "),
                    named.join(", ")
                ));
            }
        }
    }

    fn emit_class(&mut self, c: &Class) {
        let fields: HashSet<String> = c.fields.iter().map(|f| f.name.clone()).collect();
        self.line(&format!("class {} {{", mangle(&c.name)));
        self.indent += 1;
        let init = c.methods.iter().find(|m| m.name == "init");
        // Without an `init`, a class takes its fields in order (like Swift's
        // memberwise initializer).
        let init_params: Vec<Param> = match init {
            Some(m) => m.params.clone(),
            None => c
                .fields
                .iter()
                .map(|f| Param { name: f.name.clone(), type_ann: None, is_rest: false, refinement: None, default: None })
                .collect(),
        };
        let plist = self.param_list(&init_params);
        self.line(&format!("constructor({}) {{", plist));
        self.indent += 1;
        for f in &c.fields {
            let value = if init.is_none() { mangle(&f.name) } else { "null".to_string() };
            self.line(&format!("this.{} = {};", prop(&f.name), value));
        }
        if let Some(m) = init {
            self.class_fields = Some(fields.clone());
            self.push_scope();
            for p in &m.params {
                self.declare(&p.name);
            }
            self.emit_block_stmts(&m.body, false);
            self.pop_scope();
            self.class_fields = None;
        }
        self.indent -= 1;
        self.line("}");
        for m in c.methods.iter().filter(|m| m.name != "init") {
            self.emit_function(m, Some(&fields));
        }
        self.indent -= 1;
        self.line("}");
    }

    fn param_list(&mut self, params: &[Param]) -> String {
        params
            .iter()
            .map(|p| if p.is_rest { format!("...{}", mangle(&p.name)) } else { mangle(&p.name) })
            .collect::<Vec<_>>()
            .join(", ")
    }

    fn emit_function(&mut self, f: &Function, class_fields: Option<&HashSet<String>>) {
        let name = if class_fields.is_some() { prop(&f.name) } else { mangle(&f.name) };
        let params = self.param_list(&f.params);
        if let (None, Some((m, there))) = (class_fields, self.core.get(&f.name).cloned()) {
            let args: Vec<String> = f.params.iter().map(|p| mangle(&p.name)).collect();
            self.line(&format!("function {}({}) {{ return $core_{}.call({}, [{}]); }}", name, params, m, js_string(&there), args.join(", ")));
            return;
        }
        let prefix = if class_fields.is_some() {
            if f.is_getter {
                "get ".to_string()
            } else if f.is_setter {
                "set ".to_string()
            } else if f.is_async {
                "async ".to_string()
            } else {
                String::new()
            }
        } else if f.is_async || self.task_only.contains(&f.name) {
            "async function ".to_string()
        } else {
            "function ".to_string()
        };
        self.line(&format!("{}{}({}) {{", prefix, name, params));
        self.indent += 1;
        let saved_async = self.in_async;
        let saved_fields = self.class_fields.take();
        self.in_async = f.is_async || (class_fields.is_none() && self.task_only.contains(&f.name));
        self.class_fields = class_fields.cloned();
        self.push_scope();
        for p in &f.params {
            self.declare(&p.name);
        }
        let propagate = uses_propagate(&f.body);
        if propagate {
            self.line("try {");
            self.indent += 1;
        }
        self.emit_block_stmts(&f.body, true);
        if propagate {
            self.indent -= 1;
            self.line("} catch ($e) { if ($e instanceof __ely.Propagate) return $e.result; throw $e; }");
        }
        self.pop_scope();
        self.in_async = saved_async;
        self.class_fields = saved_fields;
        self.indent -= 1;
        self.line("}");
    }

    // ----- statements -----

    /// Emit a block's statements. With `tail`, the last expression is returned.
    fn emit_block_stmts(&mut self, block: &Block, tail: bool) {
        let n = block.statements.len();
        for (i, stmt) in block.statements.iter().enumerate() {
            self.mark(&stmt.span);
            self.emit_stmt(&stmt.value, tail && i + 1 == n);
        }
    }

    fn emit_block(&mut self, block: &Block, tail: bool) {
        self.push_scope();
        self.emit_block_stmts(block, tail);
        self.pop_scope();
    }

    /// The last expression of a function or block: its value is returned.
    /// (Its branches are emitted where they are, not copied: the checker's
    /// types are found by each expression's place, which a copy hasn't.)
    fn emit_tail(&mut self, e: &Expr) {
        match e {
            Expr::MatchExpression { value, arms } => {
                self.emit_match(&value.value, arms, true);
            }
            Expr::Block(b) => self.emit_block(b, true),
            Expr::IfThenElse { condition, then_expr, else_expr: Some(else_expr) } => {
                let c = self.expr(&condition.value);
                self.line(&format!("if ({}) {{", c));
                self.indent += 1;
                self.emit_tail(&then_expr.value);
                self.indent -= 1;
                self.line("} else {");
                self.indent += 1;
                self.emit_tail(&else_expr.value);
                self.indent -= 1;
                self.line("}");
            }
            _ => {
                let v = self.expr(e);
                self.line(&format!("return {};", v));
            }
        }
    }

    fn emit_stmt(&mut self, stmt: &Stmt, tail: bool) {
        match stmt {
            Stmt::Let(l) => {
                let l = &l.value;
                let name = mangle(&l.name);
                if self.module_lets.contains(&(l as *const Let)) {
                    // Declared at the top of the program; set here, in order.
                    let v = l.value.as_ref().map(|v| self.expr(v)).unwrap_or_else(|| "null".into());
                    self.line(&format!("{} = {};", name, v));
                    return;
                }
                // The value first: in `let x = x + 1` it reads the old `x`.
                let v = l.value.as_ref().map(|v| self.expr(v)).unwrap_or_else(|| "null".into());
                let _ = name;
                let js = self.declare_let(&l.name);
                self.line(&format!("let {} = {};", js, v));
            }
            Stmt::LetDestruct(d) => {
                let d = &d.value;
                let v = self.expr(&d.value.value);
                let tmp = self.fresh("d");
                self.line(&format!("const {} = {};", tmp, v));
                for (i, n) in d.names.iter().enumerate() {
                    self.line(&format!("let {} = __ely.destruct({}, {}, {});", mangle(n), tmp, i, js_string(n)));
                    self.declare(n);
                }
            }
            Stmt::Expr(e) => {
                let e = &e.value;
                if tail {
                    self.emit_tail(e);
                } else {
                    match e {
                        Expr::MatchExpression { value, arms } => self.emit_match(&value.value, arms, false),
                        Expr::Block(b) => {
                            self.line("{");
                            self.indent += 1;
                            self.emit_block(b, false);
                            self.indent -= 1;
                            self.line("}");
                        }
                        _ => {
                            let v = self.expr(e);
                            self.line(&format!("{};", v));
                        }
                    }
                }
            }
            Stmt::Return(r) => match r {
                Some(e) => {
                    let v = self.expr(&e.value);
                    self.line(&format!("return {};", v));
                }
                None => self.line("return;"),
            },
            Stmt::Assign(a) => {
                let a = &a.value;
                let v = self.expr(&a.value.value);
                match &a.target.value {
                    Expr::Index { target, index } => {
                        let t = self.expr(&target.value);
                        let i = self.expr(&index.value);
                        self.line(&format!("__ely.setAt({}, {}, {});", t, i, v));
                    }
                    // `t.done = v` writes the field (reading it goes through `__ely.member`).
                    Expr::MemberAccess { target, field } if !matches!(&target.value, Expr::Identifier(m) if self.is_module(m)) => {
                        let t = self.expr(&target.value);
                        self.line(&format!("{}.{} = {};", t, prop(field), v));
                    }
                    other => {
                        let t = self.expr(other);
                        self.line(&format!("{} = {};", t, v));
                    }
                }
            }
            Stmt::BcAssert(b) => {
                let b = &b.value;
                let c = self.expr(&b.condition.value);
                self.line(&format!("if (!({})) __ely.checkFailed({});", c, js_string(&b.message)));
            }
            Stmt::If(i) => {
                let i = &i.value;
                let c = self.expr(&i.condition.value);
                self.line(&format!("if ({}) {{", c));
                self.indent += 1;
                self.emit_block(&i.then_block, tail);
                self.indent -= 1;
                match &i.else_block {
                    Some(eb) => {
                        // `else if` chains come through as an else block holding one if.
                        self.line("} else {");
                        self.indent += 1;
                        self.emit_block(eb, tail);
                        self.indent -= 1;
                        self.line("}");
                    }
                    None => {
                        self.line("}");
                        if tail {
                            self.line("return null;");
                        }
                    }
                }
            }
            Stmt::For(f) => {
                let f = &f.value;
                self.push_scope();
                match (&f.iterable.value, f.variables.len()) {
                    (Expr::Range { start, end, inclusive }, 1) => {
                        let s = self.expr(&start.value);
                        let e = self.expr(&end.value);
                        let v = mangle(&f.variables[0]);
                        let end_tmp = self.fresh("end");
                        self.line(&format!(
                            "for (let {v} = {s}, {end_tmp} = {e}; {v} {op} {end_tmp}; {v}++) {{",
                            op = if *inclusive { "<=" } else { "<" }
                        ));
                    }
                    (it, 1) => {
                        let it = self.expr(it);
                        self.line(&format!("for (const {} of __ely.iter({})) {{", mangle(&f.variables[0]), it));
                    }
                    (it, _) => {
                        let it = self.expr(it);
                        let names: Vec<String> = f.variables.iter().map(|v| mangle(v)).collect();
                        self.line(&format!("for (const [{}] of __ely.enumerate({})) {{", names.join(", "), it));
                    }
                }
                for v in &f.variables {
                    self.declare(v);
                }
                self.indent += 1;
                self.emit_block(&f.body, false);
                self.indent -= 1;
                self.line("}");
                self.pop_scope();
            }
            Stmt::While(w) => {
                let w = &w.value;
                let c = self.expr(&w.condition.value);
                self.line(&format!("while ({}) {{", c));
                self.indent += 1;
                self.emit_block(&w.body, false);
                self.indent -= 1;
                self.line("}");
            }
            Stmt::Match(m) => {
                let m = &m.value;
                self.emit_match(&m.value.value, &m.arms, tail);
            }
            Stmt::TryCatch(t) => {
                let t = &t.value;
                self.line("try {");
                self.indent += 1;
                self.emit_block(&t.try_block, tail);
                self.indent -= 1;
                self.line("} catch ($e) {");
                self.indent += 1;
                // Failed checks and other bugs aren't exceptions: they aren't caught.
                self.line("if (__ely.isPanic($e) || $e instanceof __ely.Propagate) throw $e;");
                self.push_scope();
                match &t.catch_pattern {
                    Some(Pattern::Binding(n)) => {
                        self.line(&format!("let {} = __ely.caught($e);", mangle(n)));
                        self.declare(n);
                    }
                    Some(Pattern::OnlyType(ty)) => {
                        self.line(&format!("if (!__ely.is(__ely.caught($e), {})) throw $e;", js_string(ty)));
                    }
                    _ => {}
                }
                self.emit_block_stmts(&t.catch_block, tail);
                self.pop_scope();
                self.indent -= 1;
                match &t.finally_block {
                    Some(fb) => {
                        self.line("} finally {");
                        self.indent += 1;
                        self.emit_block(fb, false);
                        self.indent -= 1;
                        self.line("}");
                    }
                    None => self.line("}"),
                }
            }
            Stmt::OnlyGuard(g) => {
                let g = &g.value;
                let c = self.expr(&g.condition.value);
                self.line(&format!("if ({}) {{", c));
                self.indent += 1;
                self.emit_block(&g.body, tail);
                self.indent -= 1;
                self.line("}");
                if tail {
                    self.line("return null;");
                }
            }
            Stmt::UnsafeBlock(u) => {
                self.line("{");
                self.indent += 1;
                self.emit_block(&u.value.body, tail);
                self.indent -= 1;
                self.line("}");
            }
            Stmt::Expect(x) => {
                let c = self.expr(&x.value.expr.value);
                self.line(&format!("__ely.expect({});", c));
            }
            Stmt::Todo(t) => {
                let msg = t.value.message.clone().map(|m| js_string(&m)).unwrap_or("null".into());
                self.line(&format!("__ely.todo({});", msg));
            }
            Stmt::Question(q) => {
                let msg = q.value.message.clone().map(|m| js_string(&m)).unwrap_or("null".into());
                self.line(&format!("__ely.question({});", msg));
            }
            Stmt::Bench(b) => {
                let t = self.fresh("t");
                self.line(&format!("const {} = __ely.benchStart();", t));
                self.line("{");
                self.indent += 1;
                self.emit_block(&b.value.body, false);
                self.indent -= 1;
                self.line("}");
                self.line(&format!("__ely.benchEnd({});", t));
            }
            Stmt::Parallel(p) => {
                // The checker made sure the tasks share nothing they could change,
                // so any order is a correct one. In an async function they run
                // at the same time; otherwise one after another.
                if self.in_async {
                    self.line("await Promise.all([");
                    self.indent += 1;
                    for item in &p.value.items {
                        self.line("(async () => {");
                        self.indent += 1;
                        self.push_scope();
                        self.emit_stmt(&item.value, false);
                        self.pop_scope();
                        self.indent -= 1;
                        self.line("})(),");
                    }
                    self.indent -= 1;
                    self.line("]);");
                } else {
                    for item in &p.value.items {
                        self.line("{");
                        self.indent += 1;
                        self.push_scope();
                        self.emit_stmt(&item.value, false);
                        self.pop_scope();
                        self.indent -= 1;
                        self.line("}");
                    }
                }
            }
            Stmt::Wait(w) => {
                let ms = self.expr(&w.value.millis.value);
                if self.in_async {
                    self.line(&format!("await __ely.sleepAsync({});", ms));
                } else {
                    self.line(&format!("__ely.sleep({});", ms));
                }
            }
            Stmt::Seal(s) => {
                let v = self.expr(&s.value.value.value);
                self.line(&format!("__ely.seal({});", v));
            }
            Stmt::Throw(t) => {
                let v = self.expr(&t.value.value.value);
                self.line(&format!("throw __ely.toThrow({});", v));
            }
            Stmt::Break(_) => self.line("break;"),
            Stmt::Continue(_) => self.line("continue;"),
        }
    }

    /// `match`: a chain of tests on a temporary. With `tail`, each arm returns its value.
    fn emit_match(&mut self, value: &Expr, arms: &[MatchArm], tail: bool) {
        let v = self.expr(value);
        let m = self.fresh("m");
        self.line("{");
        self.indent += 1;
        self.line(&format!("const {} = {};", m, v));
        let mut first = true;
        let mut exhaustive = false;
        for arm in arms {
            let (test, binds) = self.pattern(&arm.pattern, &m);
            let kw = if first { "if" } else { "} else if" };
            first = false;
            self.line(&format!("{} ({}) {{", kw, test));
            self.indent += 1;
            self.push_scope();
            for (name, expr) in &binds {
                self.line(&format!("const {} = {};", mangle(name), expr));
                self.declare(name);
            }
            self.emit_block_stmts(&arm.body, tail);
            self.pop_scope();
            self.indent -= 1;
            if test == "true" {
                exhaustive = true;
                break;
            }
        }
        if !arms.is_empty() {
            if !exhaustive {
                self.line("} else {");
                self.line(&format!("  __ely.noMatch({});", m));
            }
            self.line("}");
        }
        self.indent -= 1;
        self.line("}");
    }

    /// A pattern as (test, bindings) on the value in `m`.
    fn pattern(&mut self, p: &Pattern, m: &str) -> (String, Vec<(String, String)>) {
        match p {
            Pattern::Wildcard => ("true".into(), vec![]),
            Pattern::Binding(name) => {
                if name == "nil" || name == "none" || name == "None" {
                    return (format!("{} === null", m), vec![]);
                }
                if let Some((_, fields)) = self.variants.get(name) {
                    if fields.is_empty() {
                        return (format!("{}.$tag === {}", m, js_string(name)), vec![]);
                    }
                }
                ("true".into(), vec![(name.clone(), m.to_string())])
            }
            Pattern::Literal(l) => (format!("__ely.eq({}, {})", m, self.literal(l)), vec![]),
            Pattern::OnlyType(t) => (format!("__ely.is({}, {})", m, js_string(t)), vec![]),
            Pattern::EnumVariant { name, bindings } => {
                let bind_each = |vals: Vec<String>| -> Vec<(String, String)> {
                    bindings
                        .iter()
                        .zip(vals)
                        .filter(|(b, _)| b.as_str() != "_")
                        .map(|(b, v)| (b.clone(), v))
                        .collect()
                };
                match name.as_str() {
                    "ok" | "Ok" => (
                        format!("__ely.isOk({})", m),
                        bind_each(vec![format!("{}.value", m)]),
                    ),
                    "err" | "Err" => (
                        format!("__ely.isErr({})", m),
                        bind_each(vec![format!("{}.error", m)]),
                    ),
                    "some" | "Some" => (format!("{} !== null", m), bind_each(vec![m.to_string()])),
                    "none" | "None" | "nil" => (format!("{} === null", m), vec![]),
                    _ => {
                        let vals = (0..bindings.len()).map(|i| format!("{}.$v[{}]", m, i)).collect();
                        (format!("{} !== null && {}.$tag === {}", m, m, js_string(name)), bind_each(vals))
                    }
                }
            }
        }
    }

    // ----- expressions -----

    fn literal(&self, l: &Literal) -> String {
        match l {
            Literal::Int(n) => n.to_string(),
            Literal::Float(f) => float_text(*f),
            Literal::Bool(b) => b.to_string(),
            Literal::String(s) => js_string(s),
            Literal::Char(c) => js_string(&c.to_string()),
            Literal::Nil => "null".into(),
        }
    }

    fn args(&mut self, args: &[Node<Expr>]) -> String {
        args.iter().map(|a| self.expr(&a.value)).collect::<Vec<_>>().join(", ")
    }

    /// A statement-like expression (block, match) as a value: a function called at once.
    fn iife(&mut self, body: impl FnOnce(&mut Self)) -> String {
        let saved = std::mem::take(&mut self.out);
        let saved_indent = self.indent;
        self.indent = 1;
        body(self);
        let inner = std::mem::replace(&mut self.out, saved);
        self.indent = saved_indent;
        if self.in_async {
            format!("(await (async () => {{\n{}}})())", inner)
        } else {
            format!("(() => {{\n{}}})()", inner)
        }
    }

    fn is_module(&self, name: &str) -> bool {
        MODULES.contains(&name) && !self.is_local(name) && !self.globals.contains(name)
    }

    fn expr(&mut self, e: &Expr) -> String {
        match e {
            Expr::Literal(l) => self.literal(&l.value),
            Expr::Identifier(name) => self.identifier(name),
            Expr::BinaryOp { op, left, right } => self.binary(*op, &left.value, &right.value),
            Expr::UnaryOp { op, operand } => {
                let v = self.expr(&operand.value);
                match op {
                    UnaryOpKind::Neg => format!("(-{})", v),
                    UnaryOpKind::Not => format!("(!{})", v),
                }
            }
            Expr::Call { callee, args } => self.call(&callee.value, args),
            Expr::MethodCall { object, method, args } => {
                if let Expr::Identifier(m) = &object.value {
                    if self.is_module(m) {
                        let a = self.args(args);
                        // In an async func a request lets other work go on.
                        if m == "http" && self.in_async {
                            return format!("(await __ely.httpAsync({}, [{}]))", js_string(method), a);
                        }
                        return format!("__ely.{}.{}({})", m, method, a);
                    }
                    if self.classes.contains_key(m) && !self.is_local(m) {
                        // `User.new(...)`
                        let a = self.args(args);
                        if method == "new" {
                            return format!("new {}({})", mangle(m), a);
                        }
                        return format!("{}.{}({})", mangle(m), mangle(method), a);
                    }
                }
                // `x.toString()` of something holding decimals: they show as
                // `2.0`, as on the other targets (JavaScript has one kind of number).
                if method == "toString" && args.is_empty() {
                    let t = self.type_of(&object.value);
                    if has_float(&t) {
                        return format!("__ely.show({}, {})", self.expr(&object.value), shape(&t));
                    }
                }
                let o = self.expr(&object.value);
                let a = self.args(args);
                let sep = if a.is_empty() { "" } else { ", " };
                format!("__ely.method({}, {}{}{})", o, js_string(method), sep, a)
            }
            Expr::IfThenElse { condition, then_expr, else_expr } => {
                let c = self.expr(&condition.value);
                let t = self.expr(&then_expr.value);
                let f = match else_expr {
                    Some(x) => self.expr(&x.value),
                    None => "null".into(),
                };
                format!("({} ? {} : {})", c, t, f)
            }
            Expr::Lambda { params, body } => {
                let plist = self.param_list(params);
                let saved_async = self.in_async;
                self.in_async = false;
                self.push_scope();
                for p in params {
                    self.declare(&p.name);
                }
                let text = match &body.value {
                    Expr::Block(b) => {
                        let saved = std::mem::take(&mut self.out);
                        let saved_indent = self.indent;
                        self.indent = 1;
                        self.emit_block_stmts(b, true);
                        let inner = std::mem::replace(&mut self.out, saved);
                        self.indent = saved_indent;
                        format!("(({}) => {{\n{}}})", plist, inner)
                    }
                    other => {
                        let v = self.expr(other);
                        // An object literal as the body needs brackets, or it reads as a block.
                        if v.starts_with('{') {
                            format!("(({}) => ({}))", plist, v)
                        } else {
                            format!("(({}) => {})", plist, v)
                        }
                    }
                };
                self.pop_scope();
                self.in_async = saved_async;
                text
            }
            // (No copies: the checker's types are found by each expression's
            // address, so a copy would lose them, and `a / b` on Floats
            // would divide as Ints.)
            Expr::Block(b) => self.iife(|s| s.emit_block(b, true)),
            Expr::Array(items) => format!("[{}]", self.args(items)),
            Expr::Tuple(items) => format!("[{}]", self.args(items)),
            Expr::Record(fields) => {
                let parts: Vec<String> = fields
                    .iter()
                    .map(|(k, v)| {
                        let v = self.expr(&v.value);
                        format!("{}: {}", js_string(k), v)
                    })
                    .collect();
                format!("{{ {} }}", parts.join(", "))
            }
            Expr::Index { target, index } => {
                let t = self.expr(&target.value);
                let i = self.expr(&index.value);
                format!("__ely.at({}, {})", t, i)
            }
            Expr::MemberAccess { target, field } => {
                if let Expr::Identifier(m) = &target.value {
                    if self.is_module(m) {
                        return format!("__ely.{}.{}", m, field);
                    }
                    if m == "this" {
                        return format!("this.{}", prop(field));
                    }
                }
                let t = self.expr(&target.value);
                format!("__ely.member({}, {})", t, js_string(field))
            }
            Expr::Range { start, end, inclusive } => {
                let s = self.expr(&start.value);
                let en = self.expr(&end.value);
                format!("__ely.range({}, {}, {})", s, en, inclusive)
            }
            Expr::Spread(inner) => format!("...{}", self.expr(&inner.value)),
            Expr::BcAnnotation { expr, .. } => self.expr(&expr.value),
            Expr::ErrorPropagate(inner) => format!("__ely.propagate({})", self.expr(&inner.value)),
            Expr::Await(inner) => format!("(await {})", self.expr(&inner.value)),
            Expr::MatchExpression { value, arms } => self.iife(|s| s.emit_match(&value.value, arms, true)),
            Expr::Is { value, type_name } => {
                let v = self.expr(&value.value);
                format!("__ely.is({}, {})", v, js_string(type_name))
            }
        }
    }

    fn identifier(&self, name: &str) -> String {
        if name == "this" || name == "self" {
            return "this".into();
        }
        if name == "nil" {
            return "null".into();
        }
        if let Some(fields) = &self.class_fields {
            if fields.contains(name) && !self.is_local(name) {
                return format!("this.{}", prop(name));
            }
        }
        if let Some(js) = self.local_js_name(name) {
            return js.clone();
        }
        if let Some(b) = builtin_value(name) {
            return b.to_string();
        }
        mangle(name)
    }

    fn binary(&mut self, op: BinaryOpKind, l: &Expr, r: &Expr) -> String {
        use BinaryOpKind::*;
        let lt = self.type_of(l);
        let rt = self.type_of(r);
        let a = self.expr(l);
        let b = self.expr(r);
        let both_int = matches!(lt, Type::Int) && matches!(rt, Type::Int);
        let prim = |t: &Type| matches!(t, Type::Int | Type::Float | Type::Bool | Type::String | Type::Char);
        match op {
            Add => {
                let stringy = matches!(lt, Type::String) || matches!(rt, Type::String);
                if both_int {
                    format!("__ely.iadd({}, {})", a, b)
                } else if matches!(lt, Type::Float | Type::Int) && matches!(rt, Type::Float | Type::Int) {
                    format!("({} + {})", a, b)
                } else if stringy && !(has_float(&lt) || has_float(&rt)) && prim(&lt) && prim(&rt) {
                    format!("({} + {})", a, b)
                } else {
                    // Strings and floats: show the float as `3.0`.
                    format!("__ely.add({}, {}, {}, {})", a, b, shape(&lt), shape(&rt))
                }
            }
            Sub if both_int => format!("__ely.isub({}, {})", a, b),
            Mul if both_int => format!("__ely.imul({}, {})", a, b),
            Div if both_int => format!("__ely.idiv({}, {})", a, b),
            Mod if both_int => format!("__ely.imod({}, {})", a, b),
            Sub => format!("({} - {})", a, b),
            Mul => format!("({} * {})", a, b),
            Div if matches!(lt, Type::Float) || matches!(rt, Type::Float) => format!("({} / {})", a, b),
            Div => format!("__ely.div({}, {})", a, b),
            Mod => format!("__ely.mod({}, {})", a, b),
            Eq if prim(&lt) && prim(&rt) => format!("({} === {})", a, b),
            Ne if prim(&lt) && prim(&rt) => format!("({} !== {})", a, b),
            Eq => format!("__ely.eq({}, {})", a, b),
            Ne => format!("(!__ely.eq({}, {}))", a, b),
            Lt => format!("({} < {})", a, b),
            Gt => format!("({} > {})", a, b),
            Le => format!("({} <= {})", a, b),
            Ge => format!("({} >= {})", a, b),
            And => format!("({} && {})", a, b),
            Or => format!("({} || {})", a, b),
            Coalesce => format!("({} ?? {})", a, b),
        }
    }

    fn call(&mut self, callee: &Expr, args: &[Node<Expr>]) -> String {
        if let Expr::Identifier(name) = callee {
            if !self.is_local(name) {
                match name.as_str() {
                    "__spawn" => {
                        if let Some(Expr::Identifier(f)) = args.first().map(|a| &a.value) {
                            self.spawned.insert(f.clone());
                            let a = self.args(&args[1..]);
                            return format!("__ely.spawn({}, [{}])", js_string(f), a);
                        }
                    }
                    "print" => {
                        let parts: Vec<String> = args
                            .iter()
                            .map(|a| {
                                let t = self.type_of(&a.value);
                                let v = self.expr(&a.value);
                                if has_float(&t) {
                                    format!("__ely.show({}, {})", v, shape(&t))
                                } else {
                                    v
                                }
                            })
                            .collect();
                        return format!("__ely.print({})", parts.join(", "));
                    }
                    "not" if args.len() == 1 => return format!("(!{})", self.expr(&args[0].value)),
                    "ok" | "Ok" => return format!("__ely.ok({})", self.args(args)),
                    "err" | "Err" => return format!("__ely.err({})", self.args(args)),
                    "some" | "Some" => return self.args(args),
                    "__array_length" => return format!("__ely.length({})", self.args(args)),
                    "__array_get" => return format!("__ely.at({})", self.args(args)),
                    "unique" | "Unique" => return format!("__ely.unique.create({})", self.args(args)),
                    _ => {}
                }
                if self.classes.contains_key(name) {
                    return format!("new {}({})", mangle(name), self.args(args));
                }
                // Built-in module functions under their desugared names: `__fs_readFile`.
                if let Some(rest) = name.strip_prefix("__") {
                    if let Some((m, f)) = rest.split_once('_') {
                        // In an async func a request lets other work go on.
                        if m == "http" && self.in_async {
                            return format!("(await __ely.httpAsync({}, [{}]))", js_string(f), self.args(args));
                        }
                        if MODULES.contains(&m) {
                            return format!("__ely.{}.{}({})", m, f, self.args(args));
                        }
                    }
                    if let Some(b) = builtin_value(name) {
                        return format!("{}({})", b, self.args(args));
                    }
                }
                if let Some(b) = builtin_function(name) {
                    return format!("{}({})", b, self.args(args));
                }
            }
        }
        let c = match callee {
            Expr::Identifier(n) => self.identifier(n),
            other => self.expr(other),
        };
        format!("{}({})", c, self.args(args))
    }
}

/// Global functions the language provides.
fn builtin_function(name: &str) -> Option<&'static str> {
    Some(match name {
        "len" | "length" => "__ely.length",
        "sum" => "__ely.sum",
        "sqrt" => "Math.sqrt",
        "abs" => "Math.abs",
        "min" => "Math.min",
        "max" => "Math.max",
        "floor" => "__ely.floor",
        "ceil" => "__ely.ceil",
        "round" => "__ely.round",
        "toString" | "str" => "__ely.str",
        "toInt" | "int" | "parseInt" => "__ely.toInt",
        "toFloat" | "float" | "parseFloat" => "__ely.toFloat",
        "typeOf" | "typeof" => "__ely.typeName",
        "assert" => "__ely.assert",
        "panic" => "__ely.panic",
        _ => return None,
    })
}

/// Builtin names used as values.
fn builtin_value(name: &str) -> Option<&'static str> {
    Some(match name {
        "__is_instanceof" => "__ely.is",
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parser::Parser;

    fn js(src: &str) -> String {
        let mut p = Parser::new(src);
        let program = p.parse_program().expect("parse");
        let mut tc = TypeChecker::new();
        let _ = tc.check_program(&program);
        emit_program(&program, Some(&tc), JsMode::Run)
    }

    fn body(src: &str) -> String {
        let all = js(src);
        all.split("// ==== end of Elysium runtime ====").nth(1).unwrap_or("").to_string()
    }

    #[test]
    fn int_division_truncates_and_float_does_not() {
        let b = body("func f(a: Int, b: Int) -> Int { a / b }\nfunc g(a: Float, b: Float) -> Float { a / b }\nfunc main() { print(f(7, 2)) print(g(7.0, 2.0)) }");
        assert!(b.contains("__ely.idiv(a, b)"), "{}", b);
        assert!(b.contains("(a / b)"), "{}", b);
    }

    #[test]
    fn match_on_enum_tests_tags_and_binds_fields() {
        let b = body(
            "enum Shape {\n Circle(radius: Float)\n Square(side: Float)\n}\nfunc area(s: Shape) -> Float {\n match s {\n case Circle(r) => 3.0 * r * r\n case Square(x) => x * x\n }\n}\nfunc main() { print(area(Circle(1.0))) }",
        );
        assert!(b.contains("$tag === \"Circle\""), "{}", b);
        assert!(b.contains("const r = $m1.$v[0];"), "{}", b);
        assert!(b.contains("function Circle(a0)"), "{}", b);
    }

    #[test]
    fn strings_are_escaped() {
        let b = body("func main() { print(\"a\\n\\\"b\\\"\") }");
        assert!(b.contains("__ely.print(\"a\\n\\\"b\\\"\")"), "{}", b);
    }

    /// Tree shaking: what nothing uses isn't in the program.
    #[test]
    fn unused_functions_are_left_out() {
        let b = body("func used() -> Int { 1 }\nfunc unused() -> Int { used() }\nfunc main() { print(used()) }");
        assert!(b.contains("function used()") && !b.contains("function unused()"), "{}", b);
    }

    #[test]
    fn fields_inside_methods_use_this() {
        let b = body("class User {\n let name: String\n func greet() -> String { \"Hi \" + name }\n}\nfunc main() { print(User(\"Ann\").greet()) }");
        assert!(b.contains("this.name"), "{}", b);
        assert!(b.contains("constructor(name)"), "{}", b);
    }
}
