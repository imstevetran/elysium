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

/// Built-in modules: `fs.readFile(...)` → `__ely.fs.readFile(...)`.
const MODULES: &[&str] = &[
    "console", "fs", "transport", "string", "regex", "datetime", "auth", "dict", "set", "json",
    "math", "env", "http", "worker", "webworker", "exception", "unique", "jsobject", "jsreflect", "langchain",
    "langgraph",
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
}

pub struct JsEmitter<'a> {
    tc: Option<&'a TypeChecker>,
    out: String,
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
}

pub fn emit_program(program: &Program, tc: Option<&TypeChecker>, mode: JsMode) -> String {
    let mut e = JsEmitter {
        tc,
        out: String::new(),
        indent: 0,
        variants: HashMap::new(),
        classes: HashMap::new(),
        class_fields: None,
        locals: vec![HashMap::new()],
        in_async: false,
        tmp: 0,
        module_lets: HashSet::new(),
    };
    e.emit(program, mode);
    e.out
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

fn js_string(s: &str) -> String {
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

    fn emit(&mut self, program: &Program, mode: JsMode) {
        self.out.push_str("// Generated by the Elysium compiler (JavaScript backend).\n");
        self.out.push_str("\"use strict\";\n");
        self.out.push_str(RUNTIME);
        self.out.push('\n');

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
        }

        let mut has_main = false;
        let mut specs = Vec::new();
        for item in &program.items {
            match &item.value {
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
                Item::Class(c) => self.emit_class(c),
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
                    };
                    self.emit_function(&f, None);
                }
                Item::Spec(s) => specs.push(s),
                Item::Component(c) => {
                    self.line(&format!(
                        "// component {} is drawn by a UI backend (web: Phase 9); not part of this program.",
                        c.name
                    ));
                }
                Item::TypeAlias(_) | Item::Import(..) | Item::Extension(_) => {}
            }
        }

        // Imported files set themselves up first, in import order.
        let init_call = |inits: &[String]| -> String {
            inits.iter().map(|i| format!("{}();", i)).collect::<Vec<_>>().join(" ")
        };
        match mode {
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
                        self.line(&format!("[{}, () => {{", js_string(&feat.name)));
                        self.indent += 1;
                        self.push_scope();
                        self.emit_block_stmts(&feat.body, false);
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
                .map(|f| Param { name: f.name.clone(), type_ann: None, is_rest: false, refinement: None })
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
        } else if f.is_async {
            "async function ".to_string()
        } else {
            "function ".to_string()
        };
        self.line(&format!("{}{}({}) {{", prefix, name, params));
        self.indent += 1;
        let saved_async = self.in_async;
        let saved_fields = self.class_fields.take();
        self.in_async = f.is_async;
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
            self.emit_stmt(&stmt.value, tail && i + 1 == n);
        }
    }

    fn emit_block(&mut self, block: &Block, tail: bool) {
        self.push_scope();
        self.emit_block_stmts(block, tail);
        self.pop_scope();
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
                    match e {
                        Expr::MatchExpression { value, arms } => {
                            self.emit_match(&value.value, arms, true);
                        }
                        Expr::Block(b) => self.emit_block(b, true),
                        Expr::IfThenElse { condition, then_expr, else_expr } if else_expr.is_some() => {
                            let c = self.expr(&condition.value);
                            self.line(&format!("if ({}) {{", c));
                            self.indent += 1;
                            self.emit_stmt(&Stmt::Expr(then_expr.clone()), true);
                            self.indent -= 1;
                            self.line("} else {");
                            self.indent += 1;
                            self.emit_stmt(&Stmt::Expr(else_expr.clone().unwrap()), true);
                            self.indent -= 1;
                            self.line("}");
                        }
                        _ => {
                            let v = self.expr(e);
                            self.line(&format!("return {};", v));
                        }
                    }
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
                if self.in_async {
                    self.line(&format!("await __ely.sleepAsync({});", w.value.millis));
                } else {
                    self.line(&format!("__ely.sleep({});", w.value.millis));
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
        MODULES.contains(&name) && !self.is_local(name)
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
                        format!("(({}) => {})", plist, v)
                    }
                };
                self.pop_scope();
                self.in_async = saved_async;
                text
            }
            Expr::Block(b) => {
                let b = b.clone();
                self.iife(|s| s.emit_block(&b, true))
            }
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
            Expr::MatchExpression { value, arms } => {
                let value = value.value.clone();
                let arms = arms.clone();
                self.iife(|s| s.emit_match(&value, &arms, true))
            }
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
        let b = body("func f(a: Int, b: Int) -> Int { a / b }\nfunc g(a: Float, b: Float) -> Float { a / b }");
        assert!(b.contains("__ely.idiv(a, b)"), "{}", b);
        assert!(b.contains("(a / b)"), "{}", b);
    }

    #[test]
    fn match_on_enum_tests_tags_and_binds_fields() {
        let b = body(
            "enum Shape {\n Circle(radius: Float)\n Square(side: Float)\n}\nfunc area(s: Shape) -> Float {\n match s {\n case Circle(r) => 3.0 * r * r\n case Square(x) => x * x\n }\n}",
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

    #[test]
    fn fields_inside_methods_use_this() {
        let b = body("class User {\n let name: String\n func greet() -> String { \"Hi \" + name }\n}");
        assert!(b.contains("this.name"), "{}", b);
        assert!(b.contains("constructor(name)"), "{}", b);
    }
}
