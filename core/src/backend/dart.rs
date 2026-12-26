//! Dart backend (Phase 7): the command line (`--target dart`) and Flutter
//! (`--target flutter`, `ios`, `android`).
//!
//! Like the JavaScript backend, it works on the program as the type checker
//! saw it and asks the checker for types where Dart needs them. Values are
//! `dynamic` in the generated Dart: Elysium already checked the types, and
//! Dart keeps ints and doubles apart at run time, so `3.0` prints as `3.0`.
//!
//! The runtime (`dart_runtime.dart`) is written next to the program as
//! `elysium_rt.dart`; Flutter apps also get `elysium_ui.dart`, which turns
//! Elysium views into Flutter widgets.

use crate::ast::*;
use crate::type_checker::{Type, TypeChecker};
use std::collections::{HashMap, HashSet};
use std::fmt::Write;

pub const RUNTIME: &str = include_str!("dart_runtime.dart");
pub const UI_RUNTIME: &str = include_str!("dart_ui.dart");

/// Built-in modules: `fs.readFile(p)` → `$ely.call("fs", "readFile", [p])`.
const MODULES: &[&str] = &[
    "console", "fs", "transport", "string", "regex", "datetime", "auth", "dict", "set", "json", "js", "math", "env", "http",
    "worker", "webworker", "exception", "process", "unique", "jsobject", "jsreflect", "langchain", "langgraph", "game", "parent", "screen", "server", "gpio", "wifi", "i2c", "tcp", "timer", "nav", "sqlite", "mqtt", "spi", "bits", "storage", "share", "clipboard",
];

/// Names Dart reserves, or that would hide something the program needs.
const DART_RESERVED: &[&str] = &[
    "abstract", "as", "assert", "async", "await", "base", "break", "case", "catch", "class", "const", "continue",
    "covariant", "default", "deferred", "do", "dynamic", "else", "enum", "export", "extends", "extension",
    "external", "factory", "false", "final", "finally", "for", "Function", "get", "hide", "if", "implements",
    "import", "in", "interface", "is", "late", "library", "mixin", "new", "null", "of", "on", "operator", "part",
    "patch", "required", "rethrow", "return", "sealed", "set", "show", "static", "super", "switch", "sync",
    "this", "throw", "true", "try", "type", "typedef", "var", "void", "when", "with", "while", "yield", "main",
    "print", "identical", "List", "Map", "String", "int", "double", "num", "bool", "Object", "Set", "Future",
    "Iterable", "Duration", "DateTime", "Exception", "Error", "Type", "Null", "Never", "Symbol", "Record",
    "Widget", "State", "BuildContext", "StatefulWidget", "StatelessWidget", "widget", "context", "setState",
    "mounted", "build", "key", "Key",
];

/// Members every Dart object has: an Elysium method or field with one of
/// these names gets another name.
const OBJECT_MEMBERS: &[&str] = &["toString", "hashCode", "runtimeType", "noSuchMethod", "$type", "$fields"];

#[derive(Clone, Copy, PartialEq)]
pub enum DartMode {
    /// Run `main` on the command line.
    Run,
    /// Run every `spec` and report.
    Test,
    /// A Flutter app: components become widgets.
    Flutter,
}

pub struct DartEmitter<'a> {
    tc: Option<&'a TypeChecker>,
    out: String,
    indent: usize,
    /// variant name → (enum name, field names)
    variants: HashMap<String, (String, Vec<String>)>,
    /// class name → field names
    classes: HashMap<String, Vec<String>>,
    /// component name → prop names
    components: HashMap<String, Vec<String>>,
    class_fields: Option<HashSet<String>>,
    /// Local names in scope, each with its Dart name.
    locals: Vec<HashMap<String, String>>,
    /// Functions, classes and module variables: a local with one of these
    /// names gets a fresh Dart name (Dart won't let a block use a name
    /// before the block declares it).
    top_names: HashSet<String>,
    /// Functions with a `...rest` parameter: name → its position.
    rest_fns: HashMap<String, usize>,
    in_async: bool,
    tmp: usize,
    module_lets: HashSet<*const Let>,
    /// The names of those module variables: one named like a module (`screen`) hides the module.
    globals: HashSet<String>,
    /// Inside a component: its `state` names, so event handlers call `setState`.
    state_names: HashSet<String>,
    /// Inside a component: its name, for time-travel labels.
    component: String,
    /// Functions of core modules (decision 24): name here → (module, name
    /// there). Their bodies call the module's native code through
    /// `core_<module>.dart`.
    core: HashMap<String, (String, String)>,
    /// Whether the program uses `spawn` (decision 29).
    spawns: bool,
    /// Put components that may not show at first in deferred libraries.
    split: bool,
    /// What a lazy library starts with: main.dart's imports, and main.dart.
    lazy_header: String,
    /// The components that are (Elysium names).
    lazy: HashSet<String>,
    /// Their libraries: (the component's Dart name, its code with marks).
    libraries: Vec<(String, String)>,
    /// Where each statement's code starts, for the line table.
    marks: crate::backend::sourcemap::Marks,
}

pub fn emit_program(program: &Program, tc: Option<&TypeChecker>, mode: DartMode) -> String {
    emit_program_with_core(program, tc, mode, HashMap::new())
}

/// Like [`emit_program`], with the functions of core modules calling their
/// native code (`core` maps a function's name to its module and its name there).
pub fn emit_program_with_core(program: &Program, tc: Option<&TypeChecker>, mode: DartMode, core: HashMap<String, (String, String)>) -> String {
    let mut e = DartEmitter {
        tc,
        out: String::new(),
        indent: 0,
        variants: HashMap::new(),
        classes: HashMap::new(),
        components: HashMap::new(),
        class_fields: None,
        locals: vec![HashMap::new()],
        top_names: HashSet::new(),
        rest_fns: HashMap::new(),
        in_async: false,
        tmp: 0,
        module_lets: HashSet::new(),
        globals: HashSet::new(),
        state_names: HashSet::new(),
        component: String::new(),
        core,
        spawns: false,
        marks: Default::default(),
        split: false,
        lazy_header: String::new(),
        lazy: HashSet::new(),
        libraries: Vec::new(),
    };
    e.emit(program, mode);
    with_places(&e.out, &e.marks)
}

/// A Flutter app: `lib/main.dart`, and a library per component that may
/// not show at first, loaded the first time it shows (Flutter web makes
/// each one a file of its own).
pub struct FlutterCode {
    pub main: String,
    /// `(file name in lib/, code)`.
    pub libraries: Vec<(String, String)>,
}

/// The library a lazy component is in, and the prefix it's imported as.
fn lazy_library(name: &str) -> String {
    // Dart's style: lower case with underscores (`SettingsPanel` → `lazy_settings_panel`).
    let mut out = String::from("lazy");
    for (i, ch) in name.chars().enumerate() {
        if ch.is_uppercase() || i == 0 {
            out.push('_');
        }
        if ch != '$' {
            out.extend(ch.to_lowercase());
        }
    }
    out
}

pub fn emit_flutter(program: &Program, tc: Option<&TypeChecker>, core: HashMap<String, (String, String)>, split: bool) -> FlutterCode {
    let mut e = DartEmitter {
        tc,
        out: String::new(),
        indent: 0,
        variants: HashMap::new(),
        classes: HashMap::new(),
        components: HashMap::new(),
        class_fields: None,
        locals: vec![HashMap::new()],
        top_names: HashSet::new(),
        rest_fns: HashMap::new(),
        in_async: false,
        tmp: 0,
        module_lets: HashSet::new(),
        globals: HashSet::new(),
        state_names: HashSet::new(),
        component: String::new(),
        core,
        spawns: false,
        marks: Default::default(),
        split,
        lazy_header: String::new(),
        lazy: HashSet::new(),
        libraries: Vec::new(),
    };
    e.emit(program, DartMode::Flutter);
    let main = with_places(&e.out, &e.marks);
    let here = std::env::current_dir().unwrap_or_default();
    let libraries = std::mem::take(&mut e.libraries)
        .into_iter()
        .map(|(name, code)| {
            let l = crate::backend::sourcemap::lines(&code, &e.marks, crate::backend::sourcemap::Names::RelativeTo(&here));
            (format!("{}.dart", lazy_library(&name)), l.code)
        })
        .collect();
    FlutterCode { main, libraries }
}

/// Takes the marks out and adds the table of which `.ely` line each Dart
/// line is, which the runtime reads when the program crashes
/// (`$ely.places`), so it can say where in the source it was.
fn with_places(code: &str, marks: &crate::backend::sourcemap::Marks) -> String {
    use crate::backend::sourcemap::{lines, Names};
    let here = std::env::current_dir().unwrap_or_default();
    let l = lines(code, marks, Names::RelativeTo(&here));
    let mut out = l.code;
    let files: Vec<String> = l.files.iter().map(|f| dart_string(f)).collect();
    let runs: Vec<String> = l.runs.iter().map(|(at, f, line)| format!("{}, {}, {}", at, f.map_or(-1, |f| f as i64), line)).collect();
    if !out.ends_with('\n') {
        out.push('\n');
    }
    out.push_str(&format!(
        "\n// Which source line each line above is: (line here, file, line there).\nconst $placeFiles = <String>[{}];\nconst $placeRuns = <int>[{}];\n",
        files.join(", "),
        runs.join(", ")
    ));
    out
}

fn mangle(name: &str) -> String {
    if DART_RESERVED.contains(&name) {
        format!("{}$", name)
    } else {
        name.replace(|c: char| !(c.is_alphanumeric() || c == '_' || c == '$'), "_")
    }
}

/// A field or method name.
fn member_name(name: &str) -> String {
    if OBJECT_MEMBERS.contains(&name) || DART_RESERVED.contains(&name) {
        format!("{}$", name)
    } else {
        name.replace(|c: char| !(c.is_alphanumeric() || c == '_' || c == '$'), "_")
    }
}

pub fn dart_string(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '$' => out.push_str("\\$"),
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

fn float_text(f: f64) -> String {
    if f.is_finite() && f.fract() == 0.0 {
        format!("{:.1}", f)
    } else {
        format!("{:?}", f)
    }
}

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

fn is_num(t: &Type) -> bool {
    matches!(t, Type::Int | Type::Float)
}

impl<'a> DartEmitter<'a> {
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

    fn declare(&mut self, name: &str) -> String {
        let dart = self.declare_let(name);
        dart
    }

    /// Declare a local and return its Dart name: a fresh one when the name is
    /// already visible, so a block never shadows a name it already used.
    fn declare_let(&mut self, name: &str) -> String {
        let taken = self.locals.iter().any(|s| s.contains_key(name)) || self.top_names.contains(name) || self.state_names.contains(name);
        let dart = if taken {
            self.tmp += 1;
            format!("{}${}", mangle(name), self.tmp)
        } else {
            mangle(name)
        };
        if let Some(s) = self.locals.last_mut() {
            s.insert(name.to_string(), dart.clone());
        }
        dart
    }

    fn is_local(&self, name: &str) -> bool {
        self.locals.iter().any(|s| s.contains_key(name))
    }

    fn local_name(&self, name: &str) -> Option<&String> {
        self.locals.iter().rev().find_map(|s| s.get(name))
    }

    // ----- program -----

    fn emit(&mut self, program: &Program, mode: DartMode) {
        self.out.push_str("// Generated by the Elysium compiler (Dart backend).\n");
        self.out.push_str("// ignore_for_file: unused_local_variable, dead_code, unnecessary_this, non_constant_identifier_names, unused_element, prefer_function_declarations_over_variables, unnecessary_brace_in_string_interps, dead_null_aware_expression, unused_import, invalid_null_aware_operator, curly_braces_in_flow_control_structures, avoid_init_to_null, unnecessary_null_comparison, prefer_const_constructors, no_leading_underscores_for_local_identifiers, unnecessary_cast, camel_case_types\n");
        self.out.push_str("import 'elysium_rt.dart' as $ely;\n");
        let mut modules: Vec<&String> = self.core.values().map(|(m, _)| m).collect();
        modules.sort();
        modules.dedup();
        for m in modules {
            self.out.push_str(&format!("import 'core_{m}.dart' as $core_{m};\n"));
        }
        if mode == DartMode::Flutter {
            self.out.push_str("import 'package:flutter/widgets.dart';\n");
            self.out.push_str("import 'elysium_ui.dart' as $ui;\n");
        }
        let header = self.out.clone();
        let header_end = self.out.len();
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
                        self.top_names.insert(v.name.clone());
                    }
                }
                Item::Class(c) => {
                    self.classes.insert(c.name.clone(), c.fields.iter().map(|f| f.name.clone()).collect());
                    self.top_names.insert(c.name.clone());
                }
                Item::Function(f) => {
                    self.top_names.insert(f.name.clone());
                    if let Some(i) = f.params.iter().position(|p| p.is_rest) {
                        self.rest_fns.insert(f.name.clone(), i);
                    }
                }
                Item::Component(c) => {
                    self.components.insert(c.name.clone(), c.params.iter().map(|p| p.name.clone()).collect());
                    self.top_names.insert(c.name.clone());
                }
                Item::Worker(w) => {
                    self.top_names.insert(w.name.clone());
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
                    self.globals.extend(module_var_names(&f.body));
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
        let mut names: Vec<String> = Vec::new();
        for n in &module_vars {
            let m = mangle(n);
            if !names.contains(&m) {
                names.push(m);
            }
            self.top_names.insert(n.clone());
        }
        if !names.is_empty() {
            self.line(&format!("dynamic {};", names.join(", ")));
        }

        if self.split && mode == DartMode::Flutter {
            self.choose_lazy(program);
            if !self.lazy.is_empty() {
                let mut names: Vec<&String> = self.lazy.iter().collect();
                names.sort();
                let imports: String = names
                    .iter()
                    .map(|n| format!("import '{0}.dart' deferred as {0};\n", lazy_library(&mangle(n))))
                    .collect();
                self.out.insert_str(header_end, &imports);
                self.lazy_header = format!("{}{}import 'main.dart';\n\n", header, imports);
            }
        }

        let mut has_main = false;
        let mut specs = Vec::new();
        let mut schedules = Vec::new();
        let mut game_components: Vec<String> = Vec::new();
        let mut components = Vec::new();
        for item in &program.items {
            let m = self.marks.mark(&item.span);
            self.out.push_str(&m);
            match &item.value {
                Item::Hardware(_) | Item::Profile(_) => {}
                Item::Function(f) => {
                    if f.name == "main" {
                        has_main = true;
                    }
                    self.emit_function(f, None);
                    if let Some(expr) = &f.schedule_expr {
                        schedules.push(format!("$ely.schedule({}, {});", dart_string(expr), mangle(&f.name)));
                    }
                }
                Item::Enum(en) => self.emit_enum(en),
                Item::Class(c) => {
                    self.emit_class(c);
                    // A component a game draws (`game.ui`), made by name.
                    if c.doc_comment.as_deref() == Some(crate::backend::native_ui::MARK) {
                        let n = mangle(&c.name);
                        game_components.push(format!(
                            "$ely.call(\"game\", \"component\", <dynamic>[{}, (dynamic p) => {}(p), (dynamic o, dynamic p) => (o as {}).__set_props(p), (dynamic o) => (o as {}).render()]);",
                            dart_string(&c.name), n, n, n
                        ));
                    }
                }
                Item::Worker(w) => {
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
                    if mode == DartMode::Flutter && self.lazy.contains(&c.name) {
                        // In its own library: `lib/lazy_<Name>.dart`.
                        let saved = std::mem::take(&mut self.out);
                        let saved_indent = self.indent;
                        self.indent = 0;
                        let own = format!("import '{0}.dart' deferred as {0};\n", lazy_library(&mangle(&c.name)));
                        self.out.push_str(&self.lazy_header.replace(&own, ""));
                        self.emit_component(c);
                        let code = std::mem::replace(&mut self.out, saved);
                        self.indent = saved_indent;
                        self.libraries.push((mangle(&c.name), code));
                        components.push(c.name.clone());
                    } else if mode == DartMode::Flutter {
                        self.emit_component(c);
                        components.push(c.name.clone());
                    } else {
                        self.line(&format!("// component {} is drawn by the Flutter target (--target flutter).", c.name));
                    }
                }
                Item::TypeAlias(_) | Item::Interface(_) | Item::Import(..) | Item::Extension(_) => {}
            }
        }

        // Components a game draws are made by name: registered first, in every mode.
        if !game_components.is_empty() {
            self.line(&format!("void $ely_components() {{ {} }}", game_components.join(" ")));
            inits.insert(0, "$ely_components".to_string());
        }
        let init_calls: String = inits.iter().map(|i| format!("{}(); ", i)).collect();
        if self.spawns {
            // A task's isolate starts with empty top-level variables: it sets
            // them up with this first.
            self.line(&format!("dynamic __task_init() {{ {}}}", init_calls));
        }
        let sched: String = schedules.iter().map(|s| format!("{} ", s)).collect();
        let async_main = program.items.iter().any(|i| matches!(&i.value, Item::Function(f) if f.name == "main" && f.is_async));
        self.line("");
        match mode {
            DartMode::Run => {
                self.line("void main() {");
                self.line("  $ely.places($placeFiles, $placeRuns);");
                let a = if async_main { "async " } else { "" };
                if has_main {
                    self.line(&format!("  $ely.runMain(() {}{{ {}{}return main$(); }});", a, init_calls, sched));
                } else {
                    self.line(&format!("  $ely.runMain(() {{ {}{}}});", init_calls, sched));
                }
                self.line("}");
            }
            DartMode::Test => {
                self.line("void main() {");
                self.line("  $ely.places($placeFiles, $placeRuns);");
                self.indent += 1;
                self.line("$ely.runMain(() async {");
                self.indent += 1;
                if !init_calls.is_empty() {
                    self.line(init_calls.trim());
                }
                if let Some(m) = root_main {
                    for s in &m.body.statements {
                        if matches!(s.value, Stmt::Let(_)) {
                            self.emit_stmt(&s.value, false);
                        }
                    }
                }
                self.line("await $ely.runSpecs([");
                self.indent += 1;
                for s in specs {
                    self.line(&format!("[{}, [", dart_string(&s.name)));
                    self.indent += 1;
                    for feat in &s.feats {
                        let is_async = feat_is_async(&feat.body);
                        self.line(&format!("[{}, () {}{{", dart_string(&feat.name), if is_async { "async " } else { "" }));
                        self.indent += 1;
                        let saved = self.in_async;
                        self.in_async = is_async;
                        self.push_scope();
                        self.emit_block_stmts(&feat.body, false);
                        self.pop_scope();
                        self.in_async = saved;
                        self.indent -= 1;
                        self.line("}],");
                    }
                    self.indent -= 1;
                    self.line("]],");
                }
                self.indent -= 1;
                self.line("]);");
                self.indent -= 1;
                self.line("});");
                self.indent -= 1;
                self.line("}");
            }
            DartMode::Flutter => {
                let root = if components.iter().any(|c| c == "App") {
                    Some("App".to_string())
                } else {
                    components.last().cloned()
                };
                let start = if has_main {
                    format!("() {{ {}{}return main$(); }}", init_calls, sched)
                } else {
                    format!("() {{ {}{}return null; }}", init_calls, sched)
                };
                let classes: Vec<String> = program
                    .items
                    .iter()
                    .filter_map(|i| match &i.value {
                        Item::Class(c) => Some(format!("{}: {}.$blank", dart_string(&c.name), mangle(&c.name))),
                        _ => None,
                    })
                    .collect();
                self.line("/// Puts the app in the state a session recorded with `elysium run --record`");
                self.line("/// ended in, one change at a time (the step bar can go back through it).");
                self.line(&format!(
                    "void elysiumReplay(String session) => $ui.replay(session, <String, $ely.Obj Function()>{{{}}});",
                    classes.join(", ")
                ));
                self.line("void main() {");
                self.line("  $ely.places($placeFiles, $placeRuns);");
                let (light, dark) = super::themes(program);
                if light || dark {
                    let call = |has: bool, n: &str| if has { format!("{}()", mangle(n)) } else { "null".into() };
                    self.line(&format!("  $ui.theme({}, {});", call(light, "theme_light"), call(dark, "theme_dark")));
                }
                match root {
                    Some(r) => self.line(&format!("  $ui.start({}, () => {}());", start, mangle(&r))),
                    None => self.line(&format!("  $ui.start({}, null);", start)),
                }
                if !self.lazy.is_empty() {
                    let mut names: Vec<String> = self.lazy.iter().map(|n| format!("{}.loadLibrary", lazy_library(&mangle(n)))).collect();
                    names.sort();
                    self.line(&format!("  $ui.loadSoon([{}]);", names.join(", ")));
                }
                self.line("}");
            }
        }
    }

    fn emit_enum(&mut self, en: &Enum) {
        for v in &en.variants {
            let (_, fields) = self.variants[&v.name].clone();
            let name = mangle(&v.name);
            let names: Vec<String> = fields.iter().map(|f| dart_string(f)).collect();
            if fields.is_empty() {
                self.line(&format!(
                    "const {} = $ely.Variant({}, {}, <dynamic>[], <String>[]);",
                    name,
                    dart_string(&en.name),
                    dart_string(&v.name)
                ));
            } else {
                let params: Vec<String> = (0..fields.len()).map(|i| format!("a{}", i)).collect();
                self.line(&format!(
                    "$ely.Variant {}({}) => $ely.Variant({}, {}, <dynamic>[{}], <String>[{}]);",
                    name,
                    params.iter().map(|p| format!("dynamic {}", p)).collect::<Vec<_>>().join(", "),
                    dart_string(&en.name),
                    dart_string(&v.name),
                    params.join(", "),
                    names.join(", ")
                ));
            }
        }
    }

    fn emit_class(&mut self, c: &Class) {
        let fields: HashSet<String> = c.fields.iter().map(|f| f.name.clone()).collect();
        let name = mangle(&c.name);
        self.line(&format!("class {} implements $ely.Obj {{", name));
        self.indent += 1;
        for f in &c.fields {
            self.line(&format!("dynamic {};", member_name(&f.name)));
        }
        let init = c.methods.iter().find(|m| m.name == "init");
        match init {
            None => {
                let ps: Vec<String> = c.fields.iter().map(|f| format!("this.{}", member_name(&f.name))).collect();
                self.line(&format!("{}({});", name, ps.join(", ")));
            }
            Some(m) => {
                self.class_fields = Some(fields.clone());
                self.push_scope();
                let ps: Vec<String> = m.params.iter().map(|p| format!("dynamic {}", self.declare(&p.name))).collect();
                // An empty body is `;` (Dart's lints ask for it).
                if m.body.statements.is_empty() {
                    self.line(&format!("{}({});", name, ps.join(", ")));
                } else {
                    self.line(&format!("{}({}) {{", name, ps.join(", ")));
                    self.indent += 1;
                    self.emit_block_stmts(&m.body, false);
                    self.indent -= 1;
                    self.line("}");
                }
                self.pop_scope();
                self.class_fields = None;
            }
        }
        self.line("@override");
        self.line(&format!("String get $type => {};", dart_string(&c.name)));
        self.line("@override");
        let fs: Vec<String> = c
            .fields
            .iter()
            .map(|f| format!("{}: {}", dart_string(&f.name), member_name(&f.name)))
            .collect();
        self.line(&format!("Map<String, dynamic> $fields() => <String, dynamic>{{{}}};", fs.join(", ")));
        // For time-travel snapshots: a copy made without running `init`.
        self.line(&format!("{}.$blank();", name));
        self.line("@override");
        self.line(&format!("{} $copy(Map<Object, Object> seen) {{", name));
        self.line(&format!("  final o = {}.$blank();", name));
        self.line("  seen[this] = o;");
        for f in &c.fields {
            let m = member_name(&f.name);
            self.line(&format!("  o.{} = $ely.copy({}, seen);", m, m));
        }
        self.line("  return o;");
        self.line("}");
        self.line("@override");
        self.line("void $load(Map<String, dynamic> f) {");
        for f in &c.fields {
            self.line(&format!("  {} = f[{}];", member_name(&f.name), dart_string(&f.name)));
        }
        self.line("}");
        for m in c.methods.iter().filter(|m| m.name != "init") {
            self.emit_function(m, Some(&fields));
        }
        self.indent -= 1;
        self.line("}");
    }

    fn param_decls(&mut self, params: &[Param]) -> String {
        params
            .iter()
            .map(|p| format!("dynamic {}", self.declare(&p.name)))
            .collect::<Vec<_>>()
            .join(", ")
    }

    fn emit_function(&mut self, f: &Function, class_fields: Option<&HashSet<String>>) {
        let name = if class_fields.is_some() {
            member_name(&f.name)
        } else if f.name == "main" {
            "main$".to_string()
        } else {
            mangle(&f.name)
        };
        let saved_async = self.in_async;
        let saved_fields = self.class_fields.take();
        self.in_async = f.is_async;
        self.class_fields = class_fields.cloned();
        self.push_scope();
        let params = self.param_decls(&f.params);
        if let (None, Some((m, there))) = (class_fields, self.core.get(&f.name).cloned()) {
            let args: Vec<String> = f.params.iter().map(|p| self.locals.last().unwrap()[&p.name].clone()).collect();
            self.line(&format!("dynamic {}({}) => $core_{}.call({}, [{}]);", name, params, m, dart_string(&there), args.join(", ")));
            self.pop_scope();
            self.class_fields = saved_fields;
            self.in_async = saved_async;
            return;
        }
        let a = if f.is_async { " async" } else { "" };
        if f.is_getter && class_fields.is_some() {
            self.line(&format!("dynamic get {}{} {{", name, a));
        } else if f.is_setter && class_fields.is_some() {
            self.line(&format!("set {}({}) {{", name, params));
        } else {
            self.line(&format!("dynamic {}({}){} {{", name, params, a));
        }
        self.indent += 1;
        let propagate = uses_propagate(&f.body);
        if propagate {
            self.line("try {");
            self.indent += 1;
        }
        self.emit_block_stmts(&f.body, !f.is_setter);
        if propagate {
            self.indent -= 1;
            self.line("} on $ely.Propagate catch ($e) { return $e.result; }");
        }
        self.pop_scope();
        self.in_async = saved_async;
        self.class_fields = saved_fields;
        self.indent -= 1;
        self.line("}");
    }

    // ----- statements -----

    fn emit_block_stmts(&mut self, block: &Block, tail: bool) {
        let n = block.statements.len();
        for (i, stmt) in block.statements.iter().enumerate() {
            let m = self.marks.mark(&stmt.span);
            self.out.push_str(&m);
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
            Expr::MatchExpression { value, arms } => self.emit_match(&value.value, arms, true),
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
                if self.module_lets.contains(&(l as *const Let)) {
                    let v = l.value.as_ref().map(|v| self.expr(v)).unwrap_or_else(|| "null".into());
                    self.line(&format!("{} = {};", mangle(&l.name), v));
                    return;
                }
                let v = l.value.as_ref().map(|v| self.expr(v)).unwrap_or_else(|| "null".into());
                let d = self.declare_let(&l.name);
                self.line(&format!("dynamic {} = {};", d, v));
            }
            Stmt::LetDestruct(d) => {
                let d = &d.value;
                let v = self.expr(&d.value.value);
                let tmp = self.fresh("d");
                self.line(&format!("final {} = {};", tmp, v));
                for (i, n) in d.names.iter().enumerate() {
                    let dn = self.declare_let(n);
                    self.line(&format!("dynamic {} = $ely.destruct({}, {}, {});", dn, tmp, i, dart_string(n)));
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
                None => self.line("return null;"),
            },
            Stmt::Assign(a) => {
                let a = &a.value;
                let v = self.expr(&a.value.value);
                match &a.target.value {
                    Expr::Index { target, index } => {
                        let t = self.expr(&target.value);
                        let i = self.expr(&index.value);
                        self.line(&format!("$ely.setAt({}, {}, {});", t, i, v));
                    }
                    Expr::MemberAccess { target, field } => {
                        let known = self.class_of(&target.value);
                        let t = self.expr(&target.value);
                        if known.is_some() || matches!(&target.value, Expr::Identifier(n) if n == "this" || n == "self") {
                            self.line(&format!("{}.{} = {};", t, member_name(field), v));
                        } else {
                            let tmp = self.fresh("o");
                            self.line(&format!(
                                "{{ final dynamic {tmp} = {t}; if ({tmp} is Map) {{ {tmp}[{f}] = {v}; }} else {{ {tmp}.{m} = {v}; }} }}",
                                f = dart_string(field),
                                m = member_name(field)
                            ));
                        }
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
                self.line(&format!("if ({} != true) $ely.checkFailed({});", c, dart_string(&b.message)));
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
                        let v = self.declare_let(&f.variables[0]);
                        let end_tmp = self.fresh("end");
                        self.line(&format!(
                            "for (dynamic {v} = {s}, {end_tmp} = {e}; {v} {op} {end_tmp}; {v}++) {{",
                            op = if *inclusive { "<=" } else { "<" }
                        ));
                    }
                    (it, 1) => {
                        let it = self.expr(it);
                        let v = self.declare_let(&f.variables[0]);
                        self.line(&format!("for (final dynamic {} in $ely.iter({})) {{", v, it));
                    }
                    (it, _) => {
                        let it = self.expr(it);
                        let pair = self.fresh("p");
                        self.line(&format!("for (final {} in $ely.enumerate({})) {{", pair, it));
                        for (i, var) in f.variables.iter().enumerate() {
                            let v = self.declare_let(var);
                            self.line(&format!("  final dynamic {} = {}[{}];", v, pair, i));
                        }
                    }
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
                self.line("if ($ely.isPanic($e) || $e is $ely.Propagate) rethrow;");
                self.push_scope();
                match &t.catch_pattern {
                    Some(Pattern::Binding(n)) => {
                        let d = self.declare_let(n);
                        self.line(&format!("dynamic {} = $ely.caught($e);", d));
                    }
                    Some(Pattern::OnlyType(ty)) => {
                        self.line(&format!("if (!$ely.isType($ely.caught($e), {})) rethrow;", dart_string(ty)));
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
                self.line(&format!("$ely.expect({});", c));
            }
            Stmt::Todo(t) => {
                let msg = t.value.message.clone().map(|m| dart_string(&m)).unwrap_or("null".into());
                self.line(&format!("$ely.todo({});", msg));
            }
            Stmt::Question(q) => {
                let msg = q.value.message.clone().map(|m| dart_string(&m)).unwrap_or("null".into());
                self.line(&format!("$ely.question({});", msg));
            }
            Stmt::Bench(b) => {
                let t = self.fresh("t");
                self.line(&format!("final {} = $ely.benchStart();", t));
                self.line("{");
                self.indent += 1;
                self.emit_block(&b.value.body, false);
                self.indent -= 1;
                self.line("}");
                self.line(&format!("$ely.benchEnd({});", t));
            }
            Stmt::Parallel(p) => {
                if self.in_async {
                    self.line("await Future.wait(<Future<dynamic>>[");
                    self.indent += 1;
                    for item in &p.value.items {
                        self.line("(() async {");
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
                    self.line(&format!("await $ely.sleepAsync({});", ms));
                } else {
                    self.line(&format!("$ely.sleep({});", ms));
                }
            }
            Stmt::Seal(s) => {
                let v = self.expr(&s.value.value.value);
                self.line(&format!("$ely.seal({});", v));
            }
            Stmt::Throw(t) => {
                let v = self.expr(&t.value.value.value);
                self.line(&format!("throw $ely.toThrow({});", v));
            }
            Stmt::Break(_) => self.line("break;"),
            Stmt::Continue(_) => self.line("continue;"),
        }
    }

    fn emit_match(&mut self, value: &Expr, arms: &[MatchArm], tail: bool) {
        let v = self.expr(value);
        let m = self.fresh("m");
        self.line("{");
        self.indent += 1;
        self.line(&format!("final dynamic {} = {};", m, v));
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
                let d = self.declare_let(name);
                self.line(&format!("final dynamic {} = {};", d, expr));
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
                self.line(&format!("  $ely.noMatch({});", m));
            }
            self.line("}");
        }
        self.indent -= 1;
        self.line("}");
    }

    fn pattern(&mut self, p: &Pattern, m: &str) -> (String, Vec<(String, String)>) {
        match p {
            Pattern::Wildcard => ("true".into(), vec![]),
            Pattern::Binding(name) => {
                if name == "nil" || name == "none" || name == "None" {
                    return (format!("{} == null", m), vec![]);
                }
                if let Some((_, fields)) = self.variants.get(name) {
                    if fields.is_empty() {
                        return (format!("$ely.tagIs({}, {})", m, dart_string(name)), vec![]);
                    }
                }
                ("true".into(), vec![(name.clone(), m.to_string())])
            }
            Pattern::Literal(l) => (format!("$ely.eq({}, {})", m, self.literal(l)), vec![]),
            Pattern::OnlyType(t) => (format!("$ely.isType({}, {})", m, dart_string(t)), vec![]),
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
                    "ok" | "Ok" => (format!("$ely.isOk({})", m), bind_each(vec![format!("({} as $ely.Result).value", m)])),
                    "err" | "Err" => (format!("$ely.isErr({})", m), bind_each(vec![format!("({} as $ely.Result).error", m)])),
                    "some" | "Some" => (format!("{} != null", m), bind_each(vec![m.to_string()])),
                    "none" | "None" | "nil" => (format!("{} == null", m), vec![]),
                    _ => {
                        let vals = (0..bindings.len()).map(|i| format!("$ely.field({}, {})", m, i)).collect();
                        (format!("$ely.tagIs({}, {})", m, dart_string(name)), bind_each(vals))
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
            Literal::String(s) => dart_string(s),
            Literal::Char(c) => dart_string(&c.to_string()),
            Literal::Nil => "null".into(),
        }
    }

    /// Arguments as the items of a Dart list (`...xs` spreads).
    fn list_items(&mut self, args: &[Node<Expr>]) -> String {
        args.iter()
            .map(|a| match &a.value {
                Expr::Spread(inner) => format!("...$ely.iter({})", self.expr(&inner.value)),
                other => self.expr(other),
            })
            .collect::<Vec<_>>()
            .join(", ")
    }

    fn arg_list(&mut self, args: &[Node<Expr>]) -> String {
        format!("<dynamic>[{}]", self.list_items(args))
    }

    fn has_spread(args: &[Node<Expr>]) -> bool {
        args.iter().any(|a| matches!(a.value, Expr::Spread(_)))
    }

    /// Arguments for a call to a Dart function of fixed arity.
    fn call_args(&mut self, name: Option<&str>, args: &[Node<Expr>]) -> String {
        if let Some(i) = name.and_then(|n| self.rest_fns.get(n).copied()) {
            let mut parts: Vec<String> = args.iter().take(i).map(|a| self.expr(&a.value)).collect();
            let rest = self.arg_list(&args[i.min(args.len())..]);
            parts.push(rest);
            return parts.join(", ");
        }
        args.iter().map(|a| self.expr(&a.value)).collect::<Vec<_>>().join(", ")
    }

    fn closure(&mut self, body: impl FnOnce(&mut Self)) -> String {
        let saved = std::mem::take(&mut self.out);
        let saved_indent = self.indent;
        self.indent = 1;
        body(self);
        let inner = std::mem::replace(&mut self.out, saved);
        self.indent = saved_indent;
        if self.in_async {
            format!("(await (() async {{\n{}}})())", inner)
        } else {
            format!("(() {{\n{}}})()", inner)
        }
    }

    fn is_module(&self, name: &str) -> bool {
        MODULES.contains(&name) && !self.is_local(name) && !self.globals.contains(name)
    }

    /// The class of an expression's value, when the checker knows it.
    fn class_of(&self, e: &Expr) -> Option<String> {
        match self.type_of(e) {
            Type::Named(n, _) if self.classes.contains_key(&n) => Some(n),
            _ => None,
        }
    }

    fn float_result(&self, e: &Expr, code: String) -> String {
        if matches!(self.type_of(e), Type::Float) {
            format!("$ely.toD({})", code)
        } else {
            code
        }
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
            Expr::Call { callee, args } => {
                let code = self.call(&callee.value, args);
                if let Expr::Identifier(n) = &callee.value {
                    if n.starts_with("__") && !self.is_local(n) {
                        return self.float_result(e, code);
                    }
                }
                code
            }
            Expr::MethodCall { object, method, args } => {
                if let Expr::Identifier(m) = &object.value {
                    if self.is_module(m) {
                        let a = self.arg_list(args);
                        // In an async func a request lets other work go on.
                        if m == "http" && self.in_async {
                            return format!("(await $ely.httpAsync({}, {}))", dart_string(method), a);
                        }
                        let code = format!("$ely.call({}, {}, {})", dart_string(m), dart_string(method), a);
                        return self.float_result(e, code);
                    }
                    if self.classes.contains_key(m) && !self.is_local(m) {
                        let a = self.call_args(None, args);
                        if method == "new" {
                            return format!("{}({})", mangle(m), a);
                        }
                        return format!("{}.{}({})", mangle(m), member_name(method), a);
                    }
                }
                if self.class_of(&object.value).is_some() && !Self::has_spread(args) {
                    let o = self.expr(&object.value);
                    let a = self.call_args(None, args);
                    return format!("{}.{}({})", o, member_name(method), a);
                }
                let o = self.expr(&object.value);
                let a = self.arg_list(args);
                let n = args.len();
                let fwd: Vec<String> = (0..n).map(|i| format!("a[{}]", i)).collect();
                format!(
                    "$ely.method({}, {}, {}, (dynamic o, List a) => o.{}({}))",
                    o,
                    dart_string(method),
                    a,
                    member_name(method),
                    fwd.join(", ")
                )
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
                let saved_async = self.in_async;
                self.in_async = false;
                self.push_scope();
                let plist = self.param_decls(params);
                let text = match &body.value {
                    Expr::Block(b) => {
                        let saved = std::mem::take(&mut self.out);
                        let saved_indent = self.indent;
                        self.indent = 1;
                        self.emit_block_stmts(b, true);
                        let inner = std::mem::replace(&mut self.out, saved);
                        self.indent = saved_indent;
                        format!("(({}) {{\n{}}})", plist, inner)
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
            Expr::Block(b) => self.closure(|s| s.emit_block(b, true)),
            Expr::Array(items) | Expr::Tuple(items) => format!("<dynamic>[{}]", self.list_items(items)),
            Expr::Record(fields) => {
                let parts: Vec<String> = fields
                    .iter()
                    .map(|(k, v)| {
                        let v = self.expr(&v.value);
                        format!("{}: {}", dart_string(k), v)
                    })
                    .collect();
                format!("<String, dynamic>{{{}}}", parts.join(", "))
            }
            Expr::Index { target, index } => {
                let t = self.expr(&target.value);
                let i = self.expr(&index.value);
                format!("$ely.at({}, {})", t, i)
            }
            Expr::MemberAccess { target, field } => {
                if let Expr::Identifier(m) = &target.value {
                    if self.is_module(m) {
                        return format!("$ely.modValue({}, {})", dart_string(m), dart_string(field));
                    }
                    if m == "this" || m == "self" {
                        return format!("this.{}", member_name(field));
                    }
                }
                if self.class_of(&target.value).is_some() {
                    let t = self.expr(&target.value);
                    return format!("{}.{}", t, member_name(field));
                }
                let t = self.expr(&target.value);
                format!("$ely.member({}, {}, (dynamic o) => o.{})", t, dart_string(field), member_name(field))
            }
            Expr::Range { start, end, inclusive } => {
                let s = self.expr(&start.value);
                let en = self.expr(&end.value);
                format!("$ely.range({}, {}, {})", s, en, inclusive)
            }
            Expr::Spread(inner) => format!("$ely.iter({})", self.expr(&inner.value)),
            Expr::BcAnnotation { expr, .. } => self.expr(&expr.value),
            Expr::ErrorPropagate(inner) => format!("$ely.propagate({})", self.expr(&inner.value)),
            Expr::Await(inner) => format!("(await {})", self.expr(&inner.value)),
            // (No copies: types are found by each expression's address.)
            Expr::MatchExpression { value, arms } => self.closure(|s| s.emit_match(&value.value, arms, true)),
            Expr::Is { value, type_name } => {
                let v = self.expr(&value.value);
                format!("$ely.isType({}, {})", v, dart_string(type_name))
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
                return format!("this.{}", member_name(name));
            }
        }
        if let Some(d) = self.local_name(name) {
            return d.clone();
        }
        if name == "__is_instanceof" {
            return "$ely.isType".into();
        }
        if name == "main" {
            return "main$".into();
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
        let both_num = is_num(&lt) && is_num(&rt);
        let prim = |t: &Type| matches!(t, Type::Int | Type::Float | Type::Bool | Type::String | Type::Char);
        match op {
            Add if both_int => format!("$ely.iadd({}, {})", a, b),
            Add if both_num => format!("({} + {})", a, b),
            // Joining text: `+` only when both sides are surely strings.
            Add if matches!(l, Expr::Literal(_)) && matches!(r, Expr::Literal(_)) && matches!(lt, Type::String) && matches!(rt, Type::String) => {
                format!("({} + {})", a, b)
            }
            Add => format!("$ely.add({}, {})", a, b),
            Sub if both_int => format!("$ely.isub({}, {})", a, b),
            Mul if both_int => format!("$ely.imul({}, {})", a, b),
            Div if both_int => format!("$ely.idiv({}, {})", a, b),
            Mod if both_int => format!("$ely.imod({}, {})", a, b),
            Sub => format!("({} - {})", a, b),
            Mul => format!("({} * {})", a, b),
            Div if matches!(lt, Type::Float) || matches!(rt, Type::Float) => format!("({} / {})", a, b),
            Div => format!("$ely.div({}, {})", a, b),
            Mod => format!("$ely.mod({}, {})", a, b),
            Eq if prim(&lt) && prim(&rt) => format!("({} == {})", a, b),
            Ne if prim(&lt) && prim(&rt) => format!("({} != {})", a, b),
            Eq => format!("$ely.eq({}, {})", a, b),
            Ne => format!("(!$ely.eq({}, {}))", a, b),
            Lt if both_num => format!("({} < {})", a, b),
            Gt if both_num => format!("({} > {})", a, b),
            Le if both_num => format!("({} <= {})", a, b),
            Ge if both_num => format!("({} >= {})", a, b),
            Lt => format!("$ely.lt({}, {})", a, b),
            Gt => format!("$ely.gt({}, {})", a, b),
            Le => format!("$ely.le({}, {})", a, b),
            Ge => format!("$ely.ge({}, {})", a, b),
            And => format!("({} && {})", a, b),
            Or => format!("({} || {})", a, b),
            Coalesce => format!("({} ?? {})", a, b),
        }
    }

    fn call(&mut self, callee: &Expr, args: &[Node<Expr>]) -> String {
        if let Expr::Identifier(name) = callee {
            if !self.is_local(name) {
                match name.as_str() {
                    "print" => return format!("$ely.print({})", self.arg_list(args)),
                    "__spawn" if matches!(args.first().map(|a| &a.value), Some(Expr::Identifier(_))) => {
                        self.spawns = true;
                        let Some(Expr::Identifier(f)) = args.first().map(|a| &a.value) else { unreachable!() };
                        let given: Vec<String> = args[1..].iter().map(|a| self.expr(&a.value)).collect();
                        return format!("$ely.spawnTask({}, <dynamic>[{}], __task_init)", mangle(f), given.join(", "));
                    }
                    "not" if args.len() == 1 => return format!("(!{})", self.expr(&args[0].value)),
                    "ok" | "Ok" => return format!("$ely.ok({})", if args.is_empty() { "null".into() } else { self.expr(&args[0].value) }),
                    "err" | "Err" => return format!("$ely.err({})", if args.is_empty() { "null".into() } else { self.expr(&args[0].value) }),
                    "some" | "Some" => return self.expr(&args[0].value),
                    "__array_length" => return format!("$ely.length({})", self.expr(&args[0].value)),
                    "__array_get" => {
                        let t = self.expr(&args[0].value);
                        let i = self.expr(&args[1].value);
                        return format!("$ely.at({}, {})", t, i);
                    }
                    "unique" | "Unique" => return format!("$ely.call(\"unique\", \"create\", {})", self.arg_list(args)),
                    _ => {}
                }
                if self.classes.contains_key(name) {
                    return format!("{}({})", mangle(name), self.call_args(None, args));
                }
                if let Some(rest) = name.strip_prefix("__") {
                    if let Some((m, f)) = rest.split_once('_') {
                        // In an async func a request lets other work go on.
                        if m == "http" && self.in_async {
                            return format!("(await $ely.httpAsync({}, {}))", dart_string(f), self.arg_list(args));
                        }
                        if MODULES.contains(&m) {
                            return format!("$ely.call({}, {}, {})", dart_string(m), dart_string(f), self.arg_list(args));
                        }
                    }
                    if name == "__is_instanceof" {
                        let v = self.expr(&args[0].value);
                        let t = self.expr(&args[1].value);
                        return format!("$ely.isType({}, {})", v, t);
                    }
                }
                if is_builtin_function(name) && !self.top_names.contains(name) {
                    return format!("$ely.builtin({}, {})", dart_string(name), self.arg_list(args));
                }
            }
        }
        let callee_name = match callee {
            Expr::Identifier(n) if !self.is_local(n) => Some(n.as_str()),
            _ => None,
        };
        let c = match callee {
            Expr::Identifier(n) => self.identifier(n),
            other => format!("({})", self.expr(other)),
        };
        if Self::has_spread(args) {
            return format!("Function.apply({}, {})", c, self.arg_list(args));
        }
        format!("{}({})", c, self.call_args(callee_name, args))
    }

    // ----- components (Flutter) -----

    /// The components to put in deferred libraries: those that only show
    /// inside an `if`, and whose code is big enough to be worth it. A name
    /// starting with `_` is private to main.dart in Dart, so a component
    /// that uses one stays there.
    fn choose_lazy(&mut self, program: &Program) {
        let comps: Vec<&Component> = program
            .items
            .iter()
            .filter_map(|i| match &i.value {
                Item::Component(c) => Some(c),
                _ => None,
            })
            .collect();
        let root = if comps.iter().any(|c| c.name == "App") { Some("App".to_string()) } else { comps.last().map(|c| c.name.clone()) };
        let private: Vec<String> = program
            .items
            .iter()
            .filter_map(|i| match &i.value {
                Item::Function(f) if f.name.starts_with('_') => Some(f.name.clone()),
                Item::Class(c) if c.name.starts_with('_') => Some(c.name.clone()),
                _ => None,
            })
            .collect();
        for name in super::lazy::conditional_components(program, root.as_deref()) {
            let Some(c) = comps.iter().find(|c| c.name == name) else { continue };
            let saved = std::mem::take(&mut self.out);
            let (indent, tmp) = (self.indent, self.tmp);
            self.indent = 0;
            self.emit_component(c);
            let code = std::mem::replace(&mut self.out, saved);
            self.indent = indent;
            self.tmp = tmp;
            let size = code.chars().filter(|ch| *ch != '\u{1}' && *ch != '\u{2}').count();
            let uses_private = private.iter().any(|p| code.contains(p.as_str()));
            if size >= super::lazy::LAZY_MIN && !uses_private {
                self.lazy.insert(name);
            }
        }
    }

    fn emit_component(&mut self, c: &Component) {
        let name = mangle(&c.name);
        let props: Vec<String> = c.params.iter().map(|p| member_name(&p.name)).collect();
        self.line(&format!("class {} extends StatefulWidget {{", name));
        self.indent += 1;
        for p in &props {
            self.line(&format!("final dynamic {};", p));
        }
        let ctor: Vec<String> = props.iter().map(|p| format!("this.{}", p)).collect();
        if ctor.is_empty() {
            self.line(&format!("const {}({{super.key}});", name));
        } else {
            self.line(&format!("const {}({{super.key, {}}});", name, ctor.join(", ")));
        }
        self.line("@override");
        self.line(&format!("State<{}> createState() => {}$State();", name, name));
        self.indent -= 1;
        self.line("}");
        self.line("");
        self.line(&format!("class {}$State extends State<{}> with $ui.Recorded<{}> {{", name, name, name));
        self.indent += 1;
        self.state_names = c.state_vars.iter().map(|s| s.name.clone()).collect();
        self.component = c.name.clone();
        // State starts from its value; props are read through `widget`.
        self.push_scope();
        for p in &c.params {
            self.locals.last_mut().unwrap().insert(p.name.clone(), format!("widget.{}", member_name(&p.name)));
        }
        for s in &c.state_vars {
            let v = s.initial_value.as_ref().map(|e| self.expr(e)).unwrap_or_else(|| "null".into());
            self.line(&format!("late dynamic {} = {};", mangle(&s.name), v));
        }
        self.pop_scope();
        // Time travel copies the state out and puts it back.
        let keys: Vec<String> = c
            .state_vars
            .iter()
            .map(|s| format!("{}: {}", dart_string(&s.name), mangle(&s.name)))
            .collect();
        self.line("@override");
        self.line(&format!("Map<String, dynamic> $state() => <String, dynamic>{{{}}};", keys.join(", ")));
        self.line("@override");
        self.line("void $restore(Map<String, dynamic> s) {");
        for st in &c.state_vars {
            self.line(&format!("  {} = s[{}];", mangle(&st.name), dart_string(&st.name)));
        }
        self.line("}");
        self.line("@override");
        self.line("Widget build(BuildContext context) {");
        self.indent += 1;
        self.push_scope();
        for p in &c.params {
            let d = self.declare_let(&p.name);
            self.line(&format!("final dynamic {} = widget.{};", d, member_name(&p.name)));
        }
        self.emit_block_stmts(&c.body, false);
        match &c.view {
            Some(v) => {
                let w = self.view(v);
                self.line(&format!("return {};", w));
            }
            None => self.line("return $ui.view(\"Column\", const <String, dynamic>{}, const <dynamic>[], const <Widget>[], const <String, Function>{});"),
        }
        self.pop_scope();
        self.indent -= 1;
        self.line("}");
        self.indent -= 1;
        self.line("}");
        self.line("");
        self.state_names.clear();
        self.component.clear();
    }

    /// An event handler: its body runs inside `setState`, so the view is
    /// built again with the new state.
    fn handler(&mut self, label: &str, param: Option<&str>, body: &Block) -> String {
        self.push_scope();
        // A handler that doesn't name the event's value still takes it (a
        // TextField's onSubmit gives its text): an optional parameter.
        let p = param.map(|p| format!("dynamic {}", self.declare_let(p))).unwrap_or_else(|| "[dynamic _]".into());
        let saved = std::mem::take(&mut self.out);
        let saved_indent = self.indent;
        self.indent = 2;
        self.emit_block_stmts(body, false);
        let inner = std::mem::replace(&mut self.out, saved);
        self.indent = saved_indent;
        self.pop_scope();
        format!("({}) {{\n  $ui.change(this, {}, () {{\n{}  }});\n}}", p, dart_string(label), inner)
    }

    /// `(t) -> { t.done = true }` passed to a component: changes inside `setState`.
    fn callback(&mut self, label: &str, params: &[Param], body: &Expr) -> String {
        self.push_scope();
        let plist = self.param_decls(params);
        let saved = std::mem::take(&mut self.out);
        let saved_indent = self.indent;
        self.indent = 2;
        match body {
            Expr::Block(b) => self.emit_block_stmts(b, false),
            other => {
                let v = self.expr(other);
                self.line(&format!("{};", v));
            }
        }
        let inner = std::mem::replace(&mut self.out, saved);
        self.indent = saved_indent;
        self.pop_scope();
        format!("({}) {{\n  $ui.change(this, {}, () {{\n{}  }});\n}}", plist, dart_string(label), inner)
    }

    fn view(&mut self, v: &ViewNode) -> String {
        if let Some(props) = self.components.get(&v.name).cloned() {
            let mut args: Vec<String> = v
                .args
                .iter()
                .enumerate()
                .map(|(i, a)| {
                    // `key={...}`: Flutter keeps a widget's state with its key.
                    if a.name.as_deref() == Some("key") {
                        let k = self.expr(&a.value);
                        return format!("key: ValueKey({})", k);
                    }
                    let n = a.name.clone().unwrap_or_else(|| props.get(i).cloned().unwrap_or_default());
                    let value = match &a.value {
                        // A callback that changes something runs in `setState`, so this view redraws.
                        Expr::Lambda { params, body } if format!("{:?}", body).contains("Assign(") => {
                            let label = format!("{}: {}", self.component, n);
                            self.callback(&label, params, &body.value)
                        }
                        other => self.expr(other),
                    };
                    format!("{}: {}", member_name(&n), value)
                })
                .collect();
            // Views between its tags: its `children`.
            if props.iter().any(|p| p == "children") && !v.args.iter().any(|a| a.name.as_deref() == Some("children")) {
                let kids = self.view_children(&v.children);
                args.push(format!("{}: <Widget>[{}]", member_name("children"), kids));
            }
            if self.lazy.contains(&v.name) {
                // Drawn once its library is in (`$ui.Lazy`); a key goes on the outside.
                let lib = lazy_library(&mangle(&v.name));
                let (keys, rest): (Vec<String>, Vec<String>) = args.into_iter().partition(|a| a.starts_with("key: "));
                let key = keys.first().map(|k| format!(", {}", k)).unwrap_or_default();
                return format!("$ui.Lazy({lib}.loadLibrary, () => {lib}.{}({}){key})", mangle(&v.name), rest.join(", "));
            }
            return format!("{}({})", mangle(&v.name), args.join(", "));
        }
        let mut named = Vec::new();
        let mut values = Vec::new();
        let mut handlers = Vec::new();
        for a in &v.args {
            let value = self.expr(&a.value);
            match &a.name {
                Some(n) => {
                    named.push(format!("{}: {}", dart_string(n), value));
                    if a.binding {
                        // `value <- name`: the input sets the state.
                        let target = self.expr(&a.value);
                        let label = dart_string(&format!("{}: {} ← {}", self.component, crate::backend::dart::show_expr(&a.value), v.name));
                        handlers.push(format!(
                            "\"\\$bind\": (dynamic v) {{ $ui.change(this, {}, () {{ {} = v; }}, typing: true); }}",
                            label, target
                        ));
                    }
                }
                None => values.push(value),
            }
        }
        for h in &v.handlers {
            let label = format!("{}: {} {}", self.component, v.name, h.event);
            let f = self.handler(&label, h.param.as_deref(), &h.body);
            handlers.push(format!("{}: {}", dart_string(&h.event), f));
        }
        let children = self.view_children(&v.children);
        format!(
            "$ui.view({}, <String, dynamic>{{{}}}, <dynamic>[{}], <Widget>[{}], <String, Function>{{{}}})",
            dart_string(&v.name),
            named.join(", "),
            values.join(", "),
            children,
            handlers.join(", ")
        )
    }

    fn view_children(&mut self, children: &[ViewChild]) -> String {
        let mut parts = Vec::new();
        for c in children {
            match c {
                ViewChild::View(v) => parts.push(self.view(v)),
                ViewChild::Splice { expr, .. } => {
                    let e = self.expr(expr);
                    parts.push(format!("...(({} ?? const <Widget>[]) as List).cast<Widget>()", e));
                }
                ViewChild::If { cond, then, els, .. } => {
                    let c = self.expr(cond);
                    let t = self.view_children(then);
                    if els.is_empty() {
                        parts.push(format!("if ({} == true) ...<Widget>[{}]", c, t));
                    } else {
                        let e = self.view_children(els);
                        parts.push(format!("if ({} == true) ...<Widget>[{}] else ...<Widget>[{}]", c, t, e));
                    }
                }
                ViewChild::For { var, iter, body, .. } => {
                    let it = self.expr(iter);
                    self.push_scope();
                    let d = self.declare_let(var);
                    let b = self.view_children(body);
                    self.pop_scope();
                    parts.push(format!("for (final dynamic {} in $ely.iter({})) ...<Widget>[{}]", d, it, b));
                }
            }
        }
        parts.join(", ")
    }
}

fn feat_is_async(b: &Block) -> bool {
    format!("{:?}", b).contains("Await(")
}

fn is_builtin_function(name: &str) -> bool {
    matches!(
        name,
        "len" | "length" | "sum" | "sqrt" | "abs" | "min" | "max" | "floor" | "ceil" | "round" | "toString" | "str" | "toInt"
            | "int" | "parseInt" | "toFloat" | "float" | "parseFloat" | "typeOf" | "typeof" | "assert" | "panic"
    )
}

/// A short name for a bound value in time-travel labels: `draft`, `form.name`.
pub(crate) fn show_expr(e: &Expr) -> String {
    match e {
        Expr::Identifier(n) => n.clone(),
        Expr::MemberAccess { target, field } => format!("{}.{}", show_expr(&target.value), field),
        _ => "value".into(),
    }
}
