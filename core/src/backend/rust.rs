//! Native backend (decision 23): Elysium → Rust source.
//!
//! The generated program uses `elysium_rt::prelude::*`. Every value is a `V`
//! and every fallible operation returns `R`, so expressions end in `?`. Each
//! function body runs in a closure whose result goes through `finish`, which
//! turns `Ctl::Ret` (a `return` from inside a `try`, or `x?`) into the
//! function's value. rustc (LLVM) then builds it for any target.

use crate::ast::*;
use crate::type_checker::{Type, TypeChecker};
use super::rust_fast::{float_text as fast_float, scalar, S};
use std::collections::{HashMap, HashSet};

pub const MODULES: &[&str] = &[
    "console", "fs", "transport", "string", "regex", "datetime", "auth", "dict", "set", "json", "js", "math", "env", "http",
    "worker", "webworker", "exception", "process", "unique", "jsobject", "jsreflect", "langchain", "langgraph", "game", "screen", "parent", "server",
    "gpio", "wifi", "i2c", "mqtt", "spi", "bits", "tcp", "sqlite", "timer", "nav",
 "storage", "share", "clipboard",
];

/// The runtime crate, written next to each generated program.
pub const RUNTIME_FILES: &[(&str, &str)] = &[
    ("Cargo.toml", include_str!("../../elysium-rt/Cargo.toml")),
    ("src/lib.rs", include_str!("../../elysium-rt/src/lib.rs")),
    ("src/value.rs", include_str!("../../elysium-rt/src/value.rs")),
    ("src/fast.rs", include_str!("../../elysium-rt/src/fast.rs")),
    ("src/ffi.rs", include_str!("../../elysium-rt/src/ffi.rs")),
    ("src/fiber.rs", include_str!("../../elysium-rt/src/fiber.rs")),
    ("src/game.rs", include_str!("../../elysium-rt/src/game.rs")),
    ("src/game_ui.rs", include_str!("../../elysium-rt/src/game_ui.rs")),
    ("src/game3d.rs", include_str!("../../elysium-rt/src/game3d.rs")),
    ("src/gltf.rs", include_str!("../../elysium-rt/src/gltf.rs")),
    ("src/gpio.rs", include_str!("../../elysium-rt/src/gpio.rs")),
    ("src/i2c.rs", include_str!("../../elysium-rt/src/i2c.rs")),
    ("src/mqtt.rs", include_str!("../../elysium-rt/src/mqtt.rs")),
    ("src/tcp.rs", include_str!("../../elysium-rt/src/tcp.rs")),
    ("src/timer.rs", include_str!("../../elysium-rt/src/timer.rs")),
    ("src/nav.rs", include_str!("../../elysium-rt/src/nav.rs")),
    ("src/sqlite.rs", include_str!("../../elysium-rt/src/sqlite.rs")),
    ("src/spi.rs", include_str!("../../elysium-rt/src/spi.rs")),
    ("src/game_window.rs", include_str!("../../elysium-rt/src/game_window.rs")),
    ("src/pads.rs", include_str!("../../elysium-rt/src/pads.rs")),
    ("src/spawn.rs", include_str!("../../elysium-rt/src/spawn.rs")),
    ("src/jscompat.rs", include_str!("../../elysium-rt/src/jscompat.rs")),
    ("src/video.rs", include_str!("../../elysium-rt/src/video.rs")),
    ("src/host.rs", include_str!("../../elysium-rt/src/host.rs")),
    ("src/modules.rs", include_str!("../../elysium-rt/src/modules.rs")),
    ("src/arc.rs", include_str!("../../elysium-rt/src/arc.rs")),
    ("src/task.rs", include_str!("../../elysium-rt/src/task.rs")),
    ("src/theme.rs", include_str!("../../elysium-rt/src/theme.rs")),
    ("src/interop.rs", include_str!("../../elysium-rt/src/interop.rs")),
    ("src/channel.rs", include_str!("../../elysium-rt/src/channel.rs")),
    ("src/ui.rs", include_str!("../../elysium-rt/src/ui.rs")),
    ("src/screen.rs", include_str!("../../elysium-rt/src/screen.rs")),
    ("src/storage.rs", include_str!("../../elysium-rt/src/storage.rs")),
    ("src/share.rs", include_str!("../../elysium-rt/src/share.rs")),
    ("src/server.rs", include_str!("../../elysium-rt/src/server.rs")),
];

#[derive(Clone, Copy, PartialEq)]
pub enum RustMode {
    /// Run `main`.
    Run,
    /// Run every `spec` and report.
    Test,
    /// A core module: a library other languages call (decision 24).
    Lib,
}

/// Where the value of a block's last statement goes.
#[derive(Clone, PartialEq)]
enum Tail {
    None,
    Ret,
    Set(String),
}

#[derive(Clone)]
struct Local {
    rust: String,
    cell: bool,
    /// A plain `i64`/`f64` instead of a value (see `plan_typed`).
    s: Option<S>,
}

pub struct RustEmitter<'a> {
    tc: Option<&'a TypeChecker>,
    /// Functions with a typed fast path: their code (see `rust_fast`).
    fast: HashMap<String, String>,
    out: String,
    indent: usize,
    /// variant name → (enum name, field names)
    variants: HashMap<String, (String, Vec<String>)>,
    /// class name → field names
    classes: HashMap<String, Vec<String>>,
    /// class name → method name → param count
    methods: HashMap<String, HashMap<String, usize>>,
    /// top-level function → (param count, rest position)
    fns: HashMap<String, (usize, Option<usize>)>,
    globals: HashSet<String>,
    module_lets: HashSet<*const Let>,
    /// The locals of the function being emitted that hold only numbers.
    typed: HashMap<String, S>,
    /// Whether statements note their line (`__at`) for an error's places:
    /// inside a function's own body, not inside a closure.
    trace: bool,
    /// Each class's fields declared `Int` or `Float`.
    class_types: HashMap<String, Vec<Option<S>>>,
    locals: Vec<HashMap<String, Local>>,
    class_fields: Option<HashSet<String>>,
    /// Names closures in the current function use: a `var` among them is a cell.
    captured: HashSet<String>,
    /// For each `try` we're inside (in this function), the loop depth when it began.
    tries: Vec<usize>,
    loops: usize,
    tmp: usize,
    current_class: Option<String>,
    /// Emitting an `async func`: its waits (`wait`, `http`) let other turns go on.
    in_async: bool,
    /// Emitting a file's top-level code: destructured names are globals.
    in_module_main: bool,
}

/// A file's functions that other languages can call: the top-level ones
/// that aren't `private` (and aren't the file's own top-level code).
pub fn exported_functions(program: &Program) -> Vec<&Function> {
    program
        .items
        .iter()
        .filter_map(|i| match &i.value {
            Item::Function(f) if !f.is_private && !is_module_main(&f.name) && !f.is_getter && !f.is_setter => Some(f),
            _ => None,
        })
        .collect()
}

/// A type as written: `List<Float>`, `String?`.
pub fn type_text(t: &TypeExpr) -> String {
    match t {
        TypeExpr::Named(n) => n.clone(),
        TypeExpr::Generic(n, args) => format!("{}<{}>", n, args.iter().map(type_text).collect::<Vec<_>>().join(", ")),
        TypeExpr::Array(t) => format!("List<{}>", type_text(t)),
        TypeExpr::Option(t) => format!("{}?", type_text(t)),
        TypeExpr::Result(a, b) => format!("Result<{}, {}>", type_text(a), type_text(b)),
        TypeExpr::Union(ts) => ts.iter().map(type_text).collect::<Vec<_>>().join(" | "),
        TypeExpr::Function(ps, r, _) => format!("({}) -> {}", ps.iter().map(type_text).collect::<Vec<_>>().join(", "), type_text(r)),
        TypeExpr::Tuple(ts) => format!("({})", ts.iter().map(type_text).collect::<Vec<_>>().join(", ")),
        TypeExpr::Record(fs) => format!("{{{}}}", fs.iter().map(|(n, t)| format!("{}: {}", n, type_text(t))).collect::<Vec<_>>().join(", ")),
        TypeExpr::Infer => "_".into(),
    }
}

/// A core module as a library: the program, plus its C entry points
/// A screen (decision 33): the program, its components lowered to classes,
/// and the C functions a SwiftUI or Compose host calls. `__drive` answers
/// the same calls on standard input, for a run without a host.
/// `time_travel`: record changes so the host can step back (a development build).
pub fn emit_screen(program: &Program, tc: Option<&TypeChecker>, root: &str, time_travel: bool) -> String {
    let mut code = emit_program(program, tc, RustMode::Lib);
    let root = rust_str(root);
    // `theme { ... }`: set before the first tree, which carries it to the host.
    let (light, dark) = super::themes(program);
    let call = |has: bool, n: &str| if has { format!("f_{}()?", n) } else { "V::Nil".into() };
    code.push_str(&format!(
        "\nfn __init_ui() -> R {{\n    let r = __init()?;\n    elysium_rt::screen::set_theme({}, {});\n    Ok(r)\n}}\n",
        call(light, "theme_light"),
        call(dark, "theme_dark")
    ));
    code.push_str(&format!(
        r#"
#[no_mangle]
pub extern "C" fn ely_ui_start() -> *mut std::os::raw::c_char {{
    elysium_rt::screen::to_c(elysium_rt::screen::start(__init_ui, {root}, {time_travel}))
}}

#[no_mangle]
pub unsafe extern "C" fn ely_ui_event(id: u32, event: *const std::os::raw::c_char, value: *const std::os::raw::c_char) -> *mut std::os::raw::c_char {{
    let (event, value) = (elysium_rt::screen::from_c(event), elysium_rt::screen::from_c(value));
    elysium_rt::screen::to_c(elysium_rt::screen::event(id as usize, &event, &value))
}}

#[no_mangle]
pub unsafe extern "C" fn ely_ui_free(text: *mut std::os::raw::c_char) {{
    elysium_rt::screen::free_c(text)
}}

#[allow(dead_code)]
pub fn __drive() {{
    elysium_rt::screen::drive(__init_ui, {root})
}}

// The Compose host's calls (dev.elysium.screen.Core), through JNI.
#[cfg(target_os = "android")]
mod __android {{
    use jni::objects::{{JClass, JString}};
    use jni::sys::{{jint, jstring}};
    use jni::JNIEnv;

    fn give(env: &mut JNIEnv, text: String) -> jstring {{
        env.new_string(text).map(|s| s.into_raw()).unwrap_or(std::ptr::null_mut())
    }}

    #[no_mangle]
    pub extern "system" fn Java_dev_elysium_screen_Core_start(mut env: JNIEnv, _: JClass) -> jstring {{
        let tree = elysium_rt::screen::start(super::__init_ui, {root}, {time_travel});
        give(&mut env, tree)
    }}

    #[no_mangle]
    pub extern "system" fn Java_dev_elysium_screen_Core_event(mut env: JNIEnv, _: JClass, id: jint, event: JString, value: JString) -> jstring {{
        let event: String = env.get_string(&event).map(|s| s.into()).unwrap_or_default();
        let value: String = env.get_string(&value).map(|s| s.into()).unwrap_or_default();
        let tree = elysium_rt::screen::event(id as usize, &event, &value);
        give(&mut env, tree)
    }}
}}
"#
    ));
    code
}

/// `ely_<name>_call`, `ely_<name>_alloc` and `ely_<name>_free`.
pub fn emit_library(program: &Program, tc: Option<&TypeChecker>, name: &str) -> String {
    let mut code = emit_program(program, tc, RustMode::Lib);
    let n = ident(name);
    code.push_str(&format!(
        r#"
#[no_mangle]
pub unsafe extern "C" fn ely_{n}_call(name: *const u8, name_len: usize, args: *const u8, args_len: usize) -> *mut u8 {{
    elysium_rt::ffi::c_call(__init, __dispatch, name, name_len, args, args_len)
}}

#[no_mangle]
pub extern "C" fn ely_{n}_alloc(len: usize) -> *mut u8 {{
    elysium_rt::ffi::alloc(len)
}}

#[no_mangle]
pub unsafe extern "C" fn ely_{n}_free(ptr: *mut u8, len: usize) {{
    elysium_rt::ffi::free(ptr, len)
}}

/// A native host's entry point for callbacks (the web's is a wasm import).
#[no_mangle]
pub extern "C" fn ely_{n}_set_host(f: elysium_rt::ffi::HostFn) {{
    elysium_rt::ffi::set_host(f)
}}
"#
    ));
    code
}

pub fn emit_program(program: &Program, tc: Option<&TypeChecker>, mode: RustMode) -> String {
    let mut e = RustEmitter {
        tc,
        // ELYSIUM_NO_FAST=1 builds without them (to compare).
        fast: if std::env::var_os("ELYSIUM_NO_FAST").is_some() { HashMap::new() } else { crate::backend::rust_fast::plan(program) },
        out: String::new(),
        indent: 0,
        variants: HashMap::new(),
        classes: HashMap::new(),
        methods: HashMap::new(),
        fns: HashMap::new(),
        globals: HashSet::new(),
        module_lets: HashSet::new(),
        typed: HashMap::new(),
        trace: false,
        class_types: HashMap::new(),
        locals: Vec::new(),
        class_fields: None,
        captured: HashSet::new(),
        tries: Vec::new(),
        loops: 0,
        tmp: 0,
        current_class: None,
        in_async: false,
        in_module_main: false,
    };
    e.emit(program, mode);
    e.out
}

fn rust_str(s: &str) -> String {
    format!("{:?}", s)
}

fn float_text(f: f64) -> String {
    if f.is_nan() {
        "f64::NAN".into()
    } else if f.is_infinite() {
        if f > 0.0 { "f64::INFINITY".into() } else { "f64::NEG_INFINITY".into() }
    } else {
        format!("{:?}_f64", f)
    }
}

/// A Rust identifier for an Elysium name (Elysium names are letters, digits and `_`).
fn ident(name: &str) -> String {
    name.chars().map(|c| if c.is_alphanumeric() || c == '_' { c } else { '_' }).collect()
}

fn is_builtin_function(name: &str) -> bool {
    matches!(
        name,
        "len" | "length" | "sum" | "sqrt" | "abs" | "min" | "max" | "floor" | "ceil" | "round" | "toString" | "str" | "toInt"
            | "int" | "parseInt" | "toFloat" | "float" | "parseFloat" | "typeOf" | "typeof" | "assert" | "panic"
    )
}

/// Identifiers a piece of code mentions (closures use this to know what to capture).
fn mentioned(debug: &str, out: &mut HashSet<String>) {
    let mut rest = debug;
    while let Some(i) = rest.find("Identifier(\"") {
        rest = &rest[i + 12..];
        if let Some(j) = rest.find('"') {
            out.insert(rest[..j].to_string());
            rest = &rest[j..];
        }
    }
    // Assignments name their target the same way, and `x?`/`x = ...` in closures too.
}

/// Names used inside any closure in a function body.
fn names_in_closures(debug: &str) -> HashSet<String> {
    let mut out = HashSet::new();
    let mut rest = debug;
    while let Some(i) = rest.find("Lambda {") {
        rest = &rest[i..];
        // The lambda's text runs to its matching brace.
        let mut depth = 0usize;
        let mut end = rest.len();
        for (k, c) in rest.char_indices() {
            match c {
                '{' | '(' | '[' => depth += 1,
                '}' | ')' | ']' => {
                    depth -= 1;
                    if depth == 0 {
                        end = k + 1;
                        break;
                    }
                }
                _ => {}
            }
        }
        mentioned(&rest[..end], &mut out);
        rest = &rest[8..];
    }
    out
}

impl<'a> RustEmitter<'a> {
    fn line(&mut self, text: &str) {
        for _ in 0..self.indent {
            self.out.push_str("    ");
        }
        self.out.push_str(text);
        self.out.push('\n');
    }

    fn fresh(&mut self, base: &str) -> String {
        self.tmp += 1;
        format!("__{}{}", base, self.tmp)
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

    fn declare(&mut self, name: &str, cell: bool) -> String {
        let rust = format!("l_{}", ident(name));
        if let Some(s) = self.locals.last_mut() {
            s.insert(name.to_string(), Local { rust: rust.clone(), cell, s: None });
        }
        rust
    }

    /// Declares a local holding a plain number.
    fn declare_typed(&mut self, name: &str, t: S) -> String {
        let rust = format!("l_{}", ident(name));
        if let Some(s) = self.locals.last_mut() {
            s.insert(name.to_string(), Local { rust: rust.clone(), cell: false, s: Some(t) });
        }
        rust
    }

    fn local(&self, name: &str) -> Option<&Local> {
        self.locals.iter().rev().find_map(|s| s.get(name))
    }

    fn is_local(&self, name: &str) -> bool {
        self.local(name).is_some()
    }

    fn is_module(&self, name: &str) -> bool {
        MODULES.contains(&name) && !self.is_local(name) && !self.globals.contains(name)
    }

    fn class_of(&self, e: &Expr) -> Option<String> {
        if let Expr::Identifier(n) = e {
            if (n == "this" || n == "self") && self.class_fields.is_some() {
                return self.current_class.clone();
            }
        }
        match self.type_of(e) {
            Type::Named(n, _) if self.classes.contains_key(&n) => Some(n),
            _ => None,
        }
    }

    // ----- program -----

    fn emit(&mut self, program: &Program, mode: RustMode) {
        self.out.push_str("// Generated by the Elysium compiler (native backend, decision 23).\n");
        self.out.push_str("#![allow(warnings)]\n#![recursion_limit = \"1024\"]\nuse elysium_rt::prelude::*;\nuse elysium_rt::fast as fx;\n\n");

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
                    self.class_types.insert(c.name.clone(), c.fields.iter().map(|f| scalar(f.type_ann.as_ref())).collect());
                    let ms = c.methods.iter().map(|m| (m.name.clone(), m.params.len())).collect();
                    self.methods.insert(c.name.clone(), ms);
                }
                Item::Function(f) => {
                    self.fns.insert(f.name.clone(), (f.params.len(), f.params.iter().position(|p| p.is_rest)));
                }
                Item::Worker(w) => {
                    self.fns.insert(w.name.clone(), (w.params.len(), None));
                }
                _ => {}
            }
        }

        // Top-level variables of every file are globals. A variable of the
        // program's own `main` that nothing outside `main` names stays a
        // plain local, which is much faster to read and change (a global is
        // a thread-local cell). What outside `main` names is found in the
        // rest of the program's tree, so no kind of item is missed.
        let outside_main: String = program
            .items
            .iter()
            .filter(|it| !matches!(&it.value, Item::Function(g) if g.name == "main"))
            .map(|it| format!("{:?}", it.value))
            .collect();
        let used_outside = |n: &str| outside_main.contains(&format!("Identifier({:?})", n));
        let mut inits = Vec::new();
        let mut root_main: Option<&Function> = None;
        for item in &program.items {
            if let Item::Function(f) = &item.value {
                if is_module_main(&f.name) {
                    let global = |n: &str| f.name != "main" || used_outside(n);
                    for n in module_var_names(&f.body) {
                        if global(&n) {
                            self.globals.insert(n);
                        }
                    }
                    for s in &f.body.statements {
                        if let Stmt::Let(l) = &s.value {
                            if global(&l.value.name) {
                                self.module_lets.insert(&l.value as *const Let);
                            }
                        }
                    }
                    if f.name == "main" {
                        root_main = Some(f);
                    } else {
                        inits.push(format!("f_{}()?;", ident(&f.name)));
                    }
                }
            }
        }
        if !self.globals.is_empty() {
            let mut names: Vec<String> = self.globals.iter().cloned().collect();
            names.sort();
            self.line("thread_local! {");
            for n in names {
                let line = format!("    static G_{}: RefCell<V> = RefCell::new(V::Nil);", ident(&n));
                self.line(&line);
            }
            self.line("}");
            self.line("");
        }

        let mut registrations = Vec::new();
        let mut specs = Vec::new();
        let mut has_main = false;
        for item in &program.items {
            match &item.value {
                Item::Hardware(_) | Item::Profile(_) => {}
                Item::Function(f) => {
                    if f.name == "main" {
                        has_main = true;
                    }
                    self.emit_function(f, None);
                    if let Some(spec) = &f.schedule_expr {
                        registrations.push(format!("elysium_rt::modules::schedule({}, f_{});", rust_str(spec), ident(&f.name)));
                    }
                }
                Item::Enum(en) => self.emit_enum(en),
                Item::Class(c) => {
                    registrations.extend(self.emit_class(c));
                    if c.doc_comment.as_deref() == Some(crate::backend::native_ui::MARK) {
                        registrations.push(format!(
                            "elysium_rt::screen::register_component({}, |p| new_{}(p));",
                            rust_str(&c.name),
                            ident(&c.name)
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
                    let line = format!("// component {} is drawn by the Flutter target (--target flutter).", c.name);
                    self.line(&line);
                }
                Item::TypeAlias(_) | Item::Interface(_) | Item::Import(..) | Item::Extension(_) => {}
            }
        }

        self.line("fn __register() {");
        for r in &registrations {
            self.line(&format!("    {}", r));
        }
        self.line("}");
        self.line("");
        let mut init_calls = inits.join(" ");
        // `theme { ... }`: a game draws with its roles (a screen sets it in `__init_ui`).
        let (light, dark) = super::themes(program);
        if matches!(mode, RustMode::Run) && (light || dark) {
            let call = |has: bool, n: &str| if has { format!("f_{}()?", n) } else { "V::Nil".into() };
            init_calls.push_str(&format!(" elysium_rt::theme::set({}, {});", call(light, "theme_light"), call(dark, "theme_dark")));
        }
        match mode {
            RustMode::Run => {
                self.line("fn main() {");
                if has_main {
                    self.line(&format!("    run_main(|| {{ __register(); {} f_main() }});", init_calls));
                } else {
                    self.line(&format!("    run_main(|| {{ __register(); {} Ok(V::Nil) }});", init_calls));
                }
                self.line("}");
            }
            RustMode::Lib => {
                // The top level runs once, before the first call.
                self.line("fn __init() -> R {");
                self.indent += 1;
                self.line("__register();");
                if !init_calls.is_empty() {
                    self.line(&init_calls);
                }
                if let Some(m) = root_main {
                    self.push_scope();
                    for s in &m.body.statements {
                        if matches!(s.value, Stmt::Let(_)) {
                            self.emit_stmt(&s.value, &Tail::None);
                        }
                    }
                    self.pop_scope();
                }
                self.line("Ok(V::Nil)");
                self.indent -= 1;
                self.line("}");
                self.line("");
                self.line("fn __dispatch(name: &str, a: Vec<V>) -> Option<R> {");
                self.indent += 1;
                self.line("Some(match name {");
                self.indent += 1;
                for f in exported_functions(program) {
                    let args: Vec<String> = f
                        .params
                        .iter()
                        .enumerate()
                        .map(|(i, p)| {
                            let v = if p.is_rest { format!("rest(&a, {})", i) } else { format!("arg(&a, {})", i) };
                            match p.type_ann.as_ref().map(type_text) {
                                Some(t) if t.contains("Float") => format!("elysium_rt::ffi::coerce({}, {})", v, rust_str(&t)),
                                _ => v,
                            }
                        })
                        .collect();
                    let line = format!("{} => f_{}({}),", rust_str(&f.name), ident(&f.name), args.join(", "));
                    self.line(&line);
                }
                self.line("_ => return None,");
                self.indent -= 1;
                self.line("})");
                self.indent -= 1;
                self.line("}");
            }
            RustMode::Test => {
                self.line("fn __setup() -> R {");
                self.indent += 1;
                self.line("__register();");
                if !init_calls.is_empty() {
                    self.line(&init_calls);
                }
                if let Some(m) = root_main {
                    self.push_scope();
                    for s in &m.body.statements {
                        if matches!(s.value, Stmt::Let(_)) {
                            self.emit_stmt(&s.value, &Tail::None);
                        }
                    }
                    self.pop_scope();
                }
                self.line("Ok(V::Nil)");
                self.indent -= 1;
                self.line("}");
                self.line("");
                // Each test is a function of its own, and the table is built in
                // parts: a file with thousands of tests (a ported package's)
                // is many small functions for rustc, not one huge one.
                let mut n = 0;
                let mut table: Vec<(String, Vec<(String, usize)>)> = Vec::new();
                for s in &specs {
                    let mut feats = Vec::new();
                    for feat in &s.feats {
                        self.line(&format!("fn __feat_{}() -> R {{", n));
                        self.indent += 1;
                        self.prepare_function(&feat.body);
                        self.push_scope();
                        self.function_body(&[], &feat.body, false);
                        self.pop_scope();
                        self.indent -= 1;
                        self.line("}");
                        feats.push((feat.name.clone(), n));
                        n += 1;
                    }
                    table.push((s.name.clone(), feats));
                }
                self.line("");
                let parts: Vec<_> = table.chunks(200).collect();
                for (i, part) in parts.iter().enumerate() {
                    self.line(&format!("fn __specs_{}(out: &mut Vec<(&'static str, Vec<Feat>)>) {{", i));
                    self.indent += 1;
                    for (name, feats) in part.iter() {
                        let list: Vec<String> = feats.iter().map(|(f, k)| format!("({}, Box::new(__feat_{}) as Box<dyn Fn() -> R>)", rust_str(f), k)).collect();
                        self.line(&format!("out.push(({}, vec![{}]));", rust_str(name), list.join(", ")));
                    }
                    self.indent -= 1;
                    self.line("}");
                }
                self.line("fn __specs() -> Vec<(&'static str, Vec<Feat>)> {");
                self.indent += 1;
                self.line("let mut out = Vec::new();");
                for i in 0..parts.len() {
                    self.line(&format!("__specs_{}(&mut out);", i));
                }
                self.line("out");
                self.indent -= 1;
                self.line("}");
                self.line("");
                self.line("fn main() {");
                self.line("    run_tests(__setup, __specs);");
                self.line("}");
            }
        }
    }

    fn emit_enum(&mut self, en: &Enum) {
        for v in &en.variants {
            let (_, fields) = self.variants[&v.name].clone();
            let names: Vec<String> = fields.iter().map(|f| rust_str(f)).collect();
            let params: Vec<String> = (0..fields.len()).map(|i| format!("a{}", i)).collect();
            let line = format!(
                "fn e_{}({}) -> V {{ variant({}, {}, vec![{}], &[{}]) }}",
                ident(&v.name),
                params.iter().map(|p| format!("{}: V", p)).collect::<Vec<_>>().join(", "),
                rust_str(&en.name),
                rust_str(&v.name),
                params.join(", "),
                names.join(", ")
            );
            self.line(&line);
        }
        self.line("");
    }

    /// Emits a class's constructor and methods; returns its method registrations.
    fn emit_class(&mut self, c: &Class) -> Vec<String> {
        let fields: HashSet<String> = c.fields.iter().map(|f| f.name.clone()).collect();
        let field_list: Vec<String> = c.fields.iter().map(|f| rust_str(&f.name)).collect();
        let name = ident(&c.name);
        self.current_class = Some(c.name.clone());
        let init = c.methods.iter().find(|m| m.name == "init");
        self.push_scope();
        match init {
            None => {
                let ps: Vec<String> = c.fields.iter().map(|f| format!("{}: V", self.declare(&f.name, false))).collect();
                self.line(&format!("fn new_{}({}) -> R {{", name, ps.join(", ")));
                self.line(&format!("    let l_this = obj({}, &[{}]);", rust_str(&c.name), field_list.join(", ")));
                for f in &c.fields {
                    let line = format!("    set_field(l_this.clone(), {}, l_{}.clone())?;", rust_str(&f.name), ident(&f.name));
                    self.line(&line);
                }
                self.line("    Ok(l_this)");
                self.line("}");
            }
            Some(m) => {
                let ps: Vec<String> = m.params.iter().map(|p| format!("{}: V", self.declare(&p.name, false))).collect();
                self.line(&format!("fn new_{}({}) -> R {{", name, ps.join(", ")));
                self.indent += 1;
                self.line(&format!("let l_this = obj({}, &[{}]);", rust_str(&c.name), field_list.join(", ")));
                self.class_fields = Some(fields.clone());
                self.declare("this", false);
                self.line("finish((|| -> R {");
                self.indent += 1;
                self.prepare_function(&m.body);
                self.emit_block_stmts(&m.body, &Tail::None);
                self.line("Ok(V::Nil)");
                self.indent -= 1;
                self.line("})())?;");
                self.line("Ok(l_this)");
                self.indent -= 1;
                self.line("}");
            }
        }
        self.pop_scope();
        let mut regs = Vec::new();
        for m in c.methods.iter().filter(|m| m.name != "init") {
            self.emit_function(m, Some(&fields));
            let key = if m.is_getter {
                format!("get:{}", m.name)
            } else if m.is_setter {
                format!("set:{}", m.name)
            } else {
                m.name.clone()
            };
            let args: Vec<String> = (0..m.params.len())
                .map(|i| if m.params[i].is_rest { format!("rest(&a, {})", i) } else { format!("arg(&a, {})", i) })
                .collect();
            let sep = if args.is_empty() { "" } else { ", " };
            regs.push(format!(
                "register_method({}, {}, |t, a| m_{}_{}(t{}{}));",
                rust_str(&c.name),
                rust_str(&key),
                name,
                ident(&m.name),
                sep,
                args.join(", ")
            ));
        }
        self.class_fields = None;
        self.current_class = None;
        self.line("");
        regs
    }

    /// Work out which `var`s closures share, before emitting a body.
    fn prepare_function(&mut self, body: &Block) {
        self.captured = names_in_closures(&format!("{:?}", body));
        self.typed = self.plan_typed(body);
        self.tries.clear();
        self.loops = 0;
    }

    /// The statements of a function or closure, run through `finish`.
    fn function_body(&mut self, params: &[(String, String)], body: &Block, is_setter: bool) {
        self.function_body_named(params, body, is_setter, None);
    }

    /// A function's body; with a name, an error leaving it notes the
    /// function and the line it was on (`traced`), as Node and Dart show.
    fn function_body_named(&mut self, params: &[(String, String)], body: &Block, is_setter: bool, name: Option<&str>) {
        let _ = params;
        let file = body.statements.first().and_then(|s| crate::error::sources::locate(&s.span)).map(|(p, _, _)| shown_path(&p));
        let traced = match (name, file) {
            (Some(n), Some(f)) => Some((n.to_string(), f)),
            _ => None,
        };
        let saved = self.trace;
        self.trace = traced.is_some();
        if traced.is_some() {
            self.line("let mut __at: u32 = 0;");
            self.line("let __r = finish((|| -> R {");
        } else {
            self.line("finish((|| -> R {");
        }
        self.indent += 1;
        let tail = if is_setter { Tail::None } else { Tail::Ret };
        self.emit_block_stmts(body, &tail);
        self.line("#[allow(unreachable_code)]");
        self.line("Ok(V::Nil)");
        self.indent -= 1;
        match traced {
            Some((n, f)) => {
                self.line("})());");
                self.line(&format!("traced(__r, {}, {}, __at)", rust_str(&n), rust_str(&f)));
            }
            None => self.line("})())"),
        }
        self.trace = saved;
    }

    fn emit_function(&mut self, f: &Function, class_fields: Option<&HashSet<String>>) {
        if class_fields.is_none() && self.current_class.is_none() {
            if let Some(code) = self.fast.get(&f.name) {
                self.out.push_str(code);
                return;
            }
        }
        let name = match (&self.current_class, class_fields) {
            (Some(c), Some(_)) => format!("m_{}_{}", ident(c), ident(&f.name)),
            _ => format!("f_{}", ident(&f.name)),
        };
        let saved_fields = self.class_fields.take();
        let saved_captured = std::mem::take(&mut self.captured);
        let saved_async = std::mem::replace(&mut self.in_async, f.is_async);
        self.class_fields = class_fields.cloned();
        self.prepare_function(&f.body);
        self.push_scope();
        let mut ps: Vec<String> = Vec::new();
        if class_fields.is_some() {
            self.declare("this", false);
            ps.push("l_this: V".into());
        }
        let mut cells = Vec::new();
        for p in &f.params {
            let cell = self.captured.contains(&p.name) && assigns(&f.body, &p.name);
            let r = self.declare(&p.name, cell);
            ps.push(format!("{}: V", r));
            if cell {
                cells.push(r);
            }
        }
        // Module-level code declares globals, not locals.
        let saved_main = self.in_module_main;
        self.in_module_main = class_fields.is_none() && is_module_main(&f.name);
        self.line(&format!("fn {}({}) -> R {{", name, ps.join(", ")));
        self.indent += 1;
        for c in cells {
            self.line(&format!("let {c} = cell({c});"));
        }
        let shown = match (&self.current_class, class_fields) {
            (Some(c), Some(_)) => format!("{}.{}", c, f.name),
            _ => f.name.clone(),
        };
        self.function_body_named(&[], &f.body, f.is_setter, Some(&shown));
        self.in_module_main = saved_main;
        self.indent -= 1;
        self.line("}");
        self.line("");
        self.pop_scope();
        self.class_fields = saved_fields;
        self.captured = saved_captured;
        self.in_async = saved_async;
    }

    // ----- statements -----

    fn emit_block_stmts(&mut self, block: &Block, tail: &Tail) {
        let n = block.statements.len();
        for (i, stmt) in block.statements.iter().enumerate() {
            let t = if i + 1 == n { tail.clone() } else { Tail::None };
            if self.trace {
                if let Some((_, line, _)) = crate::error::sources::locate(&stmt.span) {
                    self.line(&format!("__at = {};", line));
                }
            }
            self.emit_stmt(&stmt.value, &t);
        }
    }

    fn emit_block(&mut self, block: &Block, tail: &Tail) {
        self.push_scope();
        self.emit_block_stmts(block, tail);
        self.pop_scope();
    }

    /// `return v` here: out of the function, or out of the `try` closure we're in.
    fn ret(&self, v: &str) -> String {
        if self.tries.is_empty() {
            format!("return Ok({});", v)
        } else {
            format!("return Err(Ctl::Ret({}));", v)
        }
    }

    /// `break` / `continue`: native when the loop is inside the current `try`.
    fn jump(&self, brk: bool) -> String {
        match self.tries.last() {
            Some(&depth) if self.loops <= depth => {
                format!("return Err(Ctl::{});", if brk { "Brk" } else { "Cont" })
            }
            _ => (if brk { "break;" } else { "continue;" }).to_string(),
        }
    }

    fn give(&mut self, tail: &Tail, v: String) {
        match tail {
            Tail::None => self.line(&format!("let _ = {};", v)),
            Tail::Ret => {
                let r = self.ret(&v);
                self.line(&r);
            }
            Tail::Set(name) => self.line(&format!("{} = {};", name, v)),
        }
    }

    fn assign_name(&mut self, name: &str, v: String) {
        if let Some(l) = self.local(name).cloned() {
            if let Some(t) = l.s {
                // Only reached when the plan's expression couldn't be typed here.
                let arg = if t == S::Int { "arg_int" } else { "arg_float" };
                self.line(&format!("{} = fx::{}({}, \"=\", {})?;", l.rust, arg, v, rust_str(name)));
                return;
            }
            if l.cell {
                self.line(&format!("{{ let __v = {}; *{}.borrow_mut() = __v; }}", v, l.rust));
            } else {
                self.line(&format!("{} = {};", l.rust, v));
            }
            return;
        }
        if let Some(fields) = &self.class_fields {
            if fields.contains(name) {
                self.line(&format!("set_field(l_this.clone(), {}, {})?;", rust_str(name), v));
                return;
            }
        }
        if self.globals.contains(name) {
            self.line(&format!("{{ let __v = {}; G_{}.with(|c| *c.borrow_mut() = __v); }}", v, ident(name)));
            return;
        }
        self.line(&format!("let _ = panic::<V>({})?;", rust_str(&format!("`{}` isn't a variable", name))));
    }

    fn emit_stmt(&mut self, stmt: &Stmt, tail: &Tail) {
        match stmt {
            Stmt::Let(l) => {
                let l = &l.value;
                let v = l.value.as_ref().map(|v| self.expr(v)).unwrap_or_else(|| "V::Nil".into());
                if self.module_lets.contains(&(l as *const Let)) {
                    self.line(&format!("{{ let __v = {}; G_{}.with(|c| *c.borrow_mut() = __v); }}", v, ident(&l.name)));
                    return;
                }
                if l.name == "_" {
                    self.line(&format!("let _ = {};", v));
                    return;
                }
                if let (Some(t), Some(init)) = (self.typed.get(&l.name).copied(), l.value.as_ref()) {
                    if let Some(code) = self.sexpr_as(init, t) {
                        let r = self.declare_typed(&l.name, t);
                        let m = if l.is_mutable { "mut " } else { "" };
                        self.line(&format!("let {}{}: {} = {};", m, r, t.rust(), code));
                        return;
                    }
                }
                let cell = l.is_mutable && self.captured.contains(&l.name);
                let r = self.declare(&l.name, cell);
                if cell {
                    self.line(&format!("let {} = cell({});", r, v));
                } else if l.is_mutable {
                    self.line(&format!("let mut {}: V = {};", r, v));
                } else {
                    self.line(&format!("let {}: V = {};", r, v));
                }
            }
            Stmt::LetDestruct(d) => {
                let d = &d.value;
                let v = self.expr(&d.value.value);
                let tmp = self.fresh("d");
                self.line(&format!("let {}: V = {};", tmp, v));
                for (i, n) in d.names.iter().enumerate() {
                    let value = format!("destruct({}.clone(), {}, {})?", tmp, i, rust_str(n));
                    if self.globals.contains(n) && self.in_module_main && self.locals.len() <= 1 {
                        self.line(&format!("{{ let __v = {}; G_{}.with(|c| *c.borrow_mut() = __v); }}", value, ident(n)));
                    } else {
                        let r = self.declare(n, false);
                        self.line(&format!("let {}: V = {};", r, value));
                    }
                }
            }
            Stmt::Expr(e) => {
                let e = &e.value;
                match e {
                    Expr::MatchExpression { value, arms } => self.emit_match(&value.value, arms, tail),
                    Expr::Block(b) => {
                        self.line("{");
                        self.indent += 1;
                        self.emit_block(b, tail);
                        self.indent -= 1;
                        self.line("}");
                    }
                    Expr::IfThenElse { condition, then_expr, else_expr } if *tail != Tail::None => {
                        let c = self.cond(&condition.value);
                        self.line(&format!("if {} {{", c));
                        self.indent += 1;
                        self.emit_stmt(&Stmt::Expr(then_expr.clone()), tail);
                        self.indent -= 1;
                        self.line("} else {");
                        self.indent += 1;
                        match else_expr {
                            Some(x) => self.emit_stmt(&Stmt::Expr(x.clone()), tail),
                            None => self.give(tail, "V::Nil".into()),
                        }
                        self.indent -= 1;
                        self.line("}");
                    }
                    _ => {
                        let v = self.expr(e);
                        self.give(tail, v);
                    }
                }
            }
            Stmt::Return(r) => {
                let v = match r {
                    Some(e) => self.expr(&e.value),
                    None => "V::Nil".into(),
                };
                let line = self.ret(&v);
                self.line(&line);
            }
            Stmt::Assign(a) => {
                let a = &a.value;
                if let Expr::Identifier(n) = &a.target.value {
                    if let Some(l) = self.local(n).cloned() {
                        if let Some(t) = l.s {
                            if let Some(code) = self.sexpr_as(&a.value.value, t) {
                                self.line(&format!("{} = {};", l.rust, code));
                                return;
                            }
                        }
                    }
                }
                let v = self.expr(&a.value.value);
                match &a.target.value {
                    Expr::Index { target, index } => {
                        let t = self.expr(&target.value);
                        let i = self.expr(&index.value);
                        self.line(&format!("{{ let __v = {}; set_at({}, {}, __v)?; }}", v, t, i));
                    }
                    Expr::MemberAccess { target, field } => {
                        let slot = self.slot_of(&target.value, field);
                        let t = self.by_ref(&target.value);
                        match slot {
                            Some(i) => self.line(&format!("{{ let __v = {}; set_slot_r({}, {}, {}, __v)?; }}", v, t, i, rust_str(field))),
                            None => self.line(&format!("{{ let __v = {}; set_field_r({}, {}, __v)?; }}", v, t, rust_str(field))),
                        }
                    }
                    Expr::Identifier(n) => self.assign_name(n, v),
                    _ => self.line(&format!("let _ = {};", v)),
                }
            }
            Stmt::BcAssert(b) => {
                let b = &b.value;
                let c = self.expr(&b.condition.value);
                self.line(&format!("if !matches!({}, V::Bool(true)) {{ check_failed({})?; }}", c, rust_str(&b.message)));
            }
            Stmt::If(i) => {
                let i = &i.value;
                let c = self.cond(&i.condition.value);
                self.line(&format!("if {} {{", c));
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
                    None => self.line("}"),
                }
            }
            Stmt::For(f) => {
                let f = &f.value;
                self.push_scope();
                match (&f.iterable.value, f.variables.len()) {
                    (Expr::Range { start, end, inclusive }, 1) => {
                        let s = self.expr(&start.value);
                        let e = self.expr(&end.value);
                        let i = self.fresh("i");
                        self.line(&format!(
                            "for {i} in range_ints({s}, {e}, {inc})? {{",
                            inc = inclusive
                        ));
                        let v = self.declare(&f.variables[0], false);
                        self.line(&format!("    let {}: V = V::Int({});", v, i));
                    }
                    (it, 1) => {
                        let it = self.expr(it);
                        let x = self.fresh("x");
                        self.line(&format!("for {} in iter({})? {{", x, it));
                        let v = self.declare(&f.variables[0], false);
                        self.line(&format!("    let {}: V = {};", v, x));
                    }
                    (it, _) => {
                        let it = self.expr(it);
                        let (i, x) = (self.fresh("i"), self.fresh("x"));
                        self.line(&format!("for ({}, {}) in iter({})?.into_iter().enumerate() {{", i, x, it));
                        let a = self.declare(&f.variables[0], false);
                        self.line(&format!("    let {}: V = V::Int({} as i64);", a, i));
                        let bname = self.declare(&f.variables[1], false);
                        self.line(&format!("    let {}: V = {};", bname, x));
                    }
                }
                self.loops += 1;
                self.indent += 1;
                self.emit_block(&f.body, &Tail::None);
                self.indent -= 1;
                self.loops -= 1;
                self.line("}");
                self.pop_scope();
            }
            Stmt::While(w) => {
                let w = &w.value;
                let c = self.cond(&w.condition.value);
                self.line(&format!("while {} {{", c));
                self.loops += 1;
                self.indent += 1;
                self.emit_block(&w.body, &Tail::None);
                self.indent -= 1;
                self.loops -= 1;
                self.line("}");
            }
            Stmt::Match(m) => {
                let m = &m.value;
                self.emit_match(&m.value.value, &m.arms, tail);
            }
            Stmt::TryCatch(t) => self.emit_try(&t.value, tail),
            Stmt::OnlyGuard(g) => {
                let g = &g.value;
                let c = self.cond(&g.condition.value);
                self.line(&format!("if {} {{", c));
                self.indent += 1;
                self.emit_block(&g.body, tail);
                self.indent -= 1;
                self.line("}");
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
                self.line(&format!("expect({})?;", c));
            }
            Stmt::Todo(t) => {
                let msg = t.value.message.clone().map(|m| format!("Some({})", rust_str(&m))).unwrap_or("None".into());
                self.line(&format!("todo({})?;", msg));
            }
            Stmt::Question(q) => {
                let msg = q.value.message.clone().map(|m| format!("Some({})", rust_str(&m))).unwrap_or("None".into());
                self.line(&format!("question({})?;", msg));
            }
            Stmt::Bench(b) => {
                let t = self.fresh("t");
                self.line(&format!("let {} = bench_start();", t));
                self.line("{");
                self.indent += 1;
                self.emit_block(&b.value.body, &Tail::None);
                self.indent -= 1;
                self.line("}");
                self.line(&format!("bench_end({})?;", t));
            }
            Stmt::Parallel(p) => {
                for item in &p.value.items {
                    self.line("{");
                    self.indent += 1;
                    self.push_scope();
                    self.emit_stmt(&item.value, &Tail::None);
                    self.pop_scope();
                    self.indent -= 1;
                    self.line("}");
                }
            }
            Stmt::Wait(w) => {
                let f = if self.in_async { "elysium_rt::fiber::sleep_async_ms" } else { "sleep_ms" };
                let ms = self.expr(&w.value.millis.value);
                self.line(&format!("{}({})?;", f, ms))
            }
            Stmt::Seal(s) => {
                let v = self.expr(&s.value.value.value);
                self.line(&format!("seal({})?;", v));
            }
            Stmt::Throw(t) => {
                let v = self.expr(&t.value.value.value);
                self.line(&format!("throw({})?;", v));
            }
            Stmt::Break(_) => {
                let j = self.jump(true);
                self.line(&j);
            }
            Stmt::Continue(_) => {
                let j = self.jump(false);
                self.line(&j);
            }
        }
    }

    fn emit_try(&mut self, t: &TryCatch, tail: &Tail) {
        let r = self.fresh("t");
        let in_loop = self.loops > self.tries.last().copied().unwrap_or(0) || (self.tries.is_empty() && self.loops > 0);
        self.line("{");
        self.indent += 1;
        self.tries.push(self.loops);
        self.line(&format!("let {}: R = (|| -> R {{", r));
        self.indent += 1;
        self.emit_block(&t.try_block, tail);
        self.line("#[allow(unreachable_code)]");
        self.line("Ok(V::Nil)");
        self.indent -= 1;
        self.line("})();");
        // The catch body runs in a closure too, so `return` in it works the same way.
        let test = match &t.catch_pattern {
            Some(Pattern::OnlyType(ty)) => format!("Err(e) if catchable(&e) && thrown_is(&e, {})", rust_str(ty)),
            _ => "Err(e) if catchable(&e)".to_string(),
        };
        self.line(&format!("let {}: R = match {} {{", r, r));
        self.indent += 1;
        self.line(&format!("{} => (|| -> R {{", test));
        self.indent += 1;
        self.push_scope();
        match &t.catch_pattern {
            Some(Pattern::Binding(n)) => {
                let d = self.declare(n, false);
                self.line(&format!("let {}: V = caught(e);", d));
            }
            _ => self.line("let _ = e;"),
        }
        self.emit_block_stmts(&t.catch_block, tail);
        self.pop_scope();
        self.line("#[allow(unreachable_code)]");
        self.line("Ok(V::Nil)");
        self.indent -= 1;
        self.line("})(),");
        self.line("other => other,");
        self.indent -= 1;
        self.line("};");
        self.tries.pop();
        if let Some(fb) = &t.finally_block {
            self.line("{");
            self.indent += 1;
            self.emit_block(fb, &Tail::None);
            self.indent -= 1;
            self.line("}");
        }
        let mut arms = vec![format!("Ok(_) => {{}}")];
        if in_loop {
            let (b, c) = (self.jump(true), self.jump(false));
            arms.push(format!("Err(Ctl::Brk) => {{ {} }}", b));
            arms.push(format!("Err(Ctl::Cont) => {{ {} }}", c));
        }
        arms.push("Err(e) => return Err(e),".into());
        self.line(&format!("match {} {{ {} }}", r, arms.join(" ")));
        self.indent -= 1;
        self.line("}");
    }

    fn emit_match(&mut self, value: &Expr, arms: &[MatchArm], tail: &Tail) {
        let v = self.expr(value);
        let m = self.fresh("m");
        self.line("{");
        self.indent += 1;
        self.line(&format!("let {}: V = {};", m, v));
        let mut first = true;
        let mut exhaustive = false;
        for arm in arms {
            let (test, binds) = self.pattern(&arm.pattern, &m);
            let kw = if first { "if" } else { "} else if" };
            first = false;
            self.line(&format!("{} {} {{", kw, test));
            self.indent += 1;
            self.push_scope();
            for (name, expr) in &binds {
                let d = self.declare(name, false);
                self.line(&format!("let {}: V = {};", d, expr));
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
                self.line(&format!("    no_match(&{})?;", m));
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
                    return (format!("{}.is_nil()", m), vec![]);
                }
                if let Some((_, fields)) = self.variants.get(name) {
                    if fields.is_empty() {
                        return (format!("tag_is(&{}, {})", m, rust_str(name)), vec![]);
                    }
                }
                ("true".into(), vec![(name.clone(), format!("{}.clone()", m))])
            }
            Pattern::Literal(l) => (format!("eq(&{}, &{})", m, self.literal(l)), vec![]),
            Pattern::OnlyType(t) => (format!("is_type(&{}, {})", m, rust_str(t)), vec![]),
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
                    "ok" | "Ok" => (format!("is_ok(&{})", m), bind_each(vec![format!("res_value(&{})", m)])),
                    "err" | "Err" => (format!("is_err(&{})", m), bind_each(vec![format!("res_value(&{})", m)])),
                    "some" | "Some" => (format!("!{}.is_nil()", m), bind_each(vec![format!("{}.clone()", m)])),
                    "none" | "None" | "nil" => (format!("{}.is_nil()", m), vec![]),
                    _ => {
                        let vals = (0..bindings.len()).map(|i| format!("field(&{}, {})", m, i)).collect();
                        (format!("tag_is(&{}, {})", m, rust_str(name)), bind_each(vals))
                    }
                }
            }
        }
    }

    // ----- expressions -----

    fn literal(&self, l: &Literal) -> String {
        match l {
            Literal::Int(n) => format!("V::Int({}_i64)", n),
            Literal::Float(f) => format!("V::Float({})", float_text(*f)),
            Literal::Bool(b) => format!("V::Bool({})", b),
            Literal::String(s) => format!("s({})", rust_str(s)),
            Literal::Char(c) => format!("s({})", rust_str(&c.to_string())),
            Literal::Nil => "V::Nil".into(),
        }
    }

    /// Items of a list, where `...xs` spreads.
    fn vec_of(&mut self, args: &[Node<Expr>]) -> String {
        if !args.iter().any(|a| matches!(a.value, Expr::Spread(_))) {
            let items: Vec<String> = args.iter().map(|a| self.expr(&a.value)).collect();
            return format!("vec![{}]", items.join(", "));
        }
        let mut parts = Vec::new();
        for a in args {
            match &a.value {
                Expr::Spread(inner) => parts.push(format!("__v.extend(iter({})?);", self.expr(&inner.value))),
                other => parts.push(format!("__v.push({});", self.expr(other))),
            }
        }
        format!("{{ let mut __v: Vec<V> = Vec::new(); {} __v }}", parts.join(" "))
    }

    /// Arguments for a function with `n` params: nil fills missing ones; with
    /// a spread or a rest param, they're unpacked from one list.
    fn fixed_args(&mut self, args: &[Node<Expr>], n: usize, rest_at: Option<usize>) -> (Option<String>, String) {
        if args.iter().any(|a| matches!(a.value, Expr::Spread(_))) || rest_at.is_some() {
            let all = self.vec_of(args);
            let parts: Vec<String> = (0..n)
                .map(|i| if Some(i) == rest_at { format!("rest(&__a, {})", i) } else { format!("arg(&__a, {})", i) })
                .collect();
            return (Some(all), parts.join(", "));
        }
        let mut parts: Vec<String> = args.iter().take(n).map(|a| self.expr(&a.value)).collect();
        while parts.len() < n {
            parts.push("V::Nil".into());
        }
        (None, parts.join(", "))
    }

    fn call_fixed(&mut self, fname: &str, lead: Option<String>, args: &[Node<Expr>], n: usize, rest_at: Option<usize>) -> String {
        let (packed, a) = self.fixed_args(args, n, rest_at);
        let all: Vec<String> = lead.into_iter().chain(if a.is_empty() { None } else { Some(a) }).collect();
        match packed {
            Some(list) => format!("{{ let __a: Vec<V> = {}; {}({})? }}", list, fname, all.join(", ")),
            None => format!("{}({})?", fname, all.join(", ")),
        }
    }

    fn float_result(&self, e: &Expr, code: String) -> String {
        if matches!(self.type_of(e), Type::Float) {
            format!("to_d({})", code)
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
                    UnaryOpKind::Neg => format!("neg({})?", v),
                    UnaryOpKind::Not => format!("not({})", v),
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
            Expr::MethodCall { object, method, args } => self.method_call(e, &object.value, method, args),
            Expr::IfThenElse { condition, then_expr, else_expr } => {
                let c = self.cond(&condition.value);
                let t = self.expr(&then_expr.value);
                let f = match else_expr {
                    Some(x) => self.expr(&x.value),
                    None => "V::Nil".into(),
                };
                format!("(if {} {{ {} }} else {{ {} }})", c, t, f)
            }
            Expr::Lambda { params, body } => self.lambda(params, &body.value),
            Expr::Block(b) => {
                let r = self.fresh("r");
                let saved = std::mem::take(&mut self.out);
                let saved_indent = self.indent;
                self.indent = 1;
                self.emit_block(b, &Tail::Set(r.clone()));
                let inner = std::mem::replace(&mut self.out, saved);
                self.indent = saved_indent;
                format!("{{\n    let mut {r}: V = V::Nil;\n{inner}    {r}\n}}")
            }
            Expr::Array(items) | Expr::Tuple(items) => format!("list({})", self.vec_of(items)),
            Expr::Record(fields) => {
                let parts: Vec<String> = fields
                    .iter()
                    .map(|(k, v)| {
                        let v = self.expr(&v.value);
                        format!("({}, {})", rust_str(k), v)
                    })
                    .collect();
                format!("rec(vec![{}])", parts.join(", "))
            }
            Expr::Index { target, index } => {
                let t = self.by_ref(&target.value);
                let i = self.by_ref(&index.value);
                format!("at_r({}, {})?", t, i)
            }
            Expr::MemberAccess { target, field } => {
                if let Expr::Identifier(m) = &target.value {
                    if self.is_module(m) {
                        return format!("mod_value({}, {})?", rust_str(m), rust_str(field));
                    }
                }
                if field == "length" {
                    let t = self.by_ref(&target.value);
                    return format!("len_r({})?", t);
                }
                let slot = self.slot_of(&target.value, field);
                let t = self.by_ref(&target.value);
                match slot {
                    Some(i) => format!("get_slot_r({}, {}, {})?", t, i, rust_str(field)),
                    None => format!("get_field_r({}, {})?", t, rust_str(field)),
                }
            }
            Expr::Range { start, end, inclusive } => {
                let s = self.expr(&start.value);
                let en = self.expr(&end.value);
                format!("range({}, {}, {})?", s, en, inclusive)
            }
            Expr::Spread(inner) => format!("list(iter({})?)", self.expr(&inner.value)),
            Expr::BcAnnotation { expr, .. } => self.expr(&expr.value),
            Expr::ErrorPropagate(inner) => format!("propagate({})?", self.expr(&inner.value)),
            Expr::Await(inner) => self.expr(&inner.value),
            Expr::MatchExpression { value, arms } => {
                let r = self.fresh("r");
                let saved = std::mem::take(&mut self.out);
                let saved_indent = self.indent;
                self.indent = 1;
                let (value, arms) = (value.value.clone(), arms.clone());
                self.emit_match(&value, &arms, &Tail::Set(r.clone()));
                let inner = std::mem::replace(&mut self.out, saved);
                self.indent = saved_indent;
                format!("{{\n    let mut {r}: V = V::Nil;\n{inner}    {r}\n}}")
            }
            Expr::Is { value, type_name } => {
                let v = self.expr(&value.value);
                format!("b(is_type(&{}, {}))", v, rust_str(type_name))
            }
        }
    }

    fn lambda(&mut self, params: &[Param], body: &Expr) -> String {
        // The closure gets its own copy of each outer local it uses (cells share).
        let mut used = HashSet::new();
        mentioned(&format!("{:?}", body), &mut used);
        let mut copies: Vec<String> = used
            .iter()
            .filter(|n| !params.iter().any(|p| &p.name == *n))
            .filter_map(|n| self.local(n).map(|l| l.rust.clone()))
            .collect();
        if self.class_fields.is_some() {
            copies.push("l_this".into());
        }
        copies.sort();
        copies.dedup();
        let saved_tries = std::mem::take(&mut self.tries);
        let saved_loops = self.loops;
        self.loops = 0;
        let saved_captured = self.captured.clone();
        // A lambda isn't async (as on the other targets), even in an async func.
        let saved_async = std::mem::replace(&mut self.in_async, false);
        let inner_body = match body {
            Expr::Block(b) => b.clone(),
            other => Block {
                statements: vec![Node::new(
                    Stmt::Expr(Box::new(Node::new(other.clone(), crate::error::SourceSpan::new(0, 0)))),
                    crate::error::SourceSpan::new(0, 0),
                )],
            },
        };
        self.captured.extend(names_in_closures(&format!("{:?}", inner_body)));
        self.push_scope();
        let mut header = Vec::new();
        for (i, p) in params.iter().enumerate() {
            let cell = self.captured.contains(&p.name) && assigns(&inner_body, &p.name);
            let r = self.declare(&p.name, cell);
            let value = if p.is_rest { format!("rest(&__a, {})", i) } else { format!("arg(&__a, {})", i) };
            header.push(if cell { format!("let {} = cell({});", r, value) } else { format!("let {}: V = {};", r, value) });
        }
        let saved_trace = std::mem::replace(&mut self.trace, false);
        let saved = std::mem::take(&mut self.out);
        let saved_indent = self.indent;
        self.indent = 2;
        for h in &header {
            self.line(h);
        }
        self.function_body(&[], &inner_body, false);
        let inner = std::mem::replace(&mut self.out, saved);
        self.trace = saved_trace;
        self.indent = saved_indent;
        self.pop_scope();
        self.in_async = saved_async;
        self.captured = saved_captured;
        self.tries = saved_tries;
        self.loops = saved_loops;
        let clones: String = copies.iter().map(|c| format!("let {c} = {c}.clone(); ")).collect();
        format!("{{ {}fun(move |__a: Vec<V>| -> R {{\n{}}}) }}", clones, inner)
    }

    fn identifier(&mut self, name: &str) -> String {
        if name == "this" || name == "self" {
            return "l_this.clone()".into();
        }
        if name == "nil" {
            return "V::Nil".into();
        }
        if let Some(l) = self.local(name) {
            if let Some(t) = l.s {
                return format!("{}({})", t.wrap(), l.rust);
            }
            return if l.cell { format!("{}.borrow().clone()", l.rust) } else { format!("{}.clone()", l.rust) };
        }
        if let Some(fields) = &self.class_fields {
            if fields.contains(name) {
                return format!("get_field(l_this.clone(), {})?", rust_str(name));
            }
        }
        if self.globals.contains(name) {
            return format!("G_{}.with(|c| c.borrow().clone())", ident(name));
        }
        if let Some((_, fields)) = self.variants.get(name).cloned() {
            if fields.is_empty() {
                return format!("e_{}()", ident(name));
            }
            let args: Vec<String> = (0..fields.len()).map(|i| format!("arg(&a, {})", i)).collect();
            return format!("fun(|a| Ok(e_{}({})))", ident(name), args.join(", "));
        }
        if let Some((n, rest_at)) = self.fns.get(name).copied() {
            let args: Vec<String> = (0..n)
                .map(|i| if Some(i) == rest_at { format!("rest(&a, {})", i) } else { format!("arg(&a, {})", i) })
                .collect();
            return format!("fun(|a| f_{}({}))", ident(name), args.join(", "));
        }
        if self.classes.contains_key(name) {
            let n = self.classes[name].len();
            let args: Vec<String> = (0..n).map(|i| format!("arg(&a, {})", i)).collect();
            return format!("fun(|a| new_{}({}))", ident(name), args.join(", "));
        }
        if is_builtin_function(name) || name == "print" {
            let n = name.to_string();
            return format!("fun(|a| builtin({}, a))", rust_str(&n));
        }
        if MODULES.contains(&name) {
            return format!("s({})", rust_str(name));
        }
        format!("panic::<V>({})?", rust_str(&format!("`{}` isn't defined", name)))
    }

    /// An expression to read by reference: a variable where it is (no copy,
    /// no count changed), anything else as a temporary.
    fn by_ref(&mut self, e: &Expr) -> String {
        if let Expr::Identifier(name) = e {
            if name == "this" || name == "self" {
                return "&l_this".into();
            }
            if let Some(l) = self.local(name) {
                if let Some(t) = l.s {
                    return format!("&{}({})", t.wrap(), l.rust);
                }
                if !l.cell {
                    return format!("&{}", l.rust);
                }
            }
        }
        format!("&({})", self.expr(e))
    }

    // ----- plain numbers -----

    /// The field's place and declared number type, when `target`'s class is known.
    fn typed_slot(&self, target: &Expr, field: &str) -> Option<(usize, S)> {
        let c = self.class_of(target)?;
        let i = self.classes.get(&c)?.iter().position(|f| f == field)?;
        let t = (*self.class_types.get(&c)?.get(i)?)?;
        Some((i, t))
    }

    /// Whether `.length` of this is a count (a list or a text, as the checker sees it).
    fn counts(&self, target: &Expr) -> bool {
        matches!(self.type_of(target), Type::Array(_) | Type::String)
    }

    /// The number type an expression has, given the locals in `env` that hold
    /// numbers: built only from number literals, those locals, arithmetic,
    /// `.length`, declared number fields and `math.sqrt`. `None` otherwise.
    fn skind(&self, e: &Expr, env: &HashMap<String, S>) -> Option<S> {
        use BinaryOpKind::*;
        match e {
            Expr::Literal(l) => match &l.value {
                Literal::Int(_) => Some(S::Int),
                Literal::Float(_) => Some(S::Float),
                _ => None,
            },
            Expr::Identifier(n) => env.get(n).copied(),
            Expr::UnaryOp { op: UnaryOpKind::Neg, operand } => self.skind(&operand.value, env),
            Expr::BinaryOp { op, left, right } if matches!(op, Add | Sub | Mul | Div | Mod) => {
                let a = self.skind(&left.value, env)?;
                let b = self.skind(&right.value, env)?;
                Some(if a == S::Int && b == S::Int { S::Int } else { S::Float })
            }
            Expr::MemberAccess { target, field } => {
                if field == "length" && self.counts(&target.value) {
                    return Some(S::Int);
                }
                self.typed_slot(&target.value, field).map(|(_, t)| t)
            }
            Expr::MethodCall { object, method, args } => {
                if let (Expr::Identifier(m), "sqrt", [a]) = (&object.value, method.as_str(), args.as_slice()) {
                    if m == "math" && !env.contains_key("math") && self.skind(&a.value, env).is_some() {
                        return Some(S::Float);
                    }
                }
                None
            }
            _ => None,
        }
    }

    /// An expression as plain Rust on `i64`/`f64`, with the same checks as
    /// the value functions (overflow and division by zero stop the program).
    fn sexpr(&mut self, e: &Expr) -> Option<(S, String)> {
        use BinaryOpKind::*;
        Some(match e {
            Expr::Literal(l) => match &l.value {
                Literal::Int(n) => (S::Int, format!("{}_i64", n)),
                Literal::Float(f) => (S::Float, fast_float(*f)),
                _ => return None,
            },
            Expr::Identifier(n) => {
                let l = self.local(n)?;
                (l.s?, l.rust.clone())
            }
            Expr::UnaryOp { op: UnaryOpKind::Neg, operand } => match self.sexpr(&operand.value)? {
                (S::Int, a) => (S::Int, format!("fx::ineg({})?", a)),
                (t, a) => (t, format!("(-{})", a)),
            },
            Expr::BinaryOp { op, left, right } if matches!(op, Add | Sub | Mul | Div | Mod) => return self.sbinary(*op, &left.value, &right.value),
            Expr::MemberAccess { target, field } => {
                if field == "length" && self.counts(&target.value) {
                    let t = self.by_ref(&target.value);
                    return Some((S::Int, format!("length({})?", t)));
                }
                let (i, t) = self.typed_slot(&target.value, field)?;
                let r = self.by_ref(&target.value);
                let f = match t {
                    S::Int => "get_slot_i",
                    S::Bool => "get_slot_b",
                    S::Float => "get_slot_f",
                };
                (t, format!("{}({}, {}, {})?", f, r, i, rust_str(field)))
            }
            Expr::MethodCall { object, method, args } => match (&object.value, method.as_str(), args.as_slice()) {
                (Expr::Identifier(m), "sqrt", [a]) if m == "math" && self.is_module("math") => {
                    let (t, x) = self.sexpr(&a.value)?;
                    let x = if t == S::Int { format!("({} as f64)", x) } else { x };
                    (S::Float, format!("{}.sqrt()", x))
                }
                _ => return None,
            },
            _ => return None,
        })
    }

    /// Arithmetic on two plain numbers.
    fn sbinary(&mut self, op: BinaryOpKind, l: &Expr, r: &Expr) -> Option<(S, String)> {
        use BinaryOpKind::*;
        Some({
            {
                let (lt, a) = self.sexpr(l)?;
                let (rt, b) = self.sexpr(r)?;
                if lt == S::Int && rt == S::Int {
                    let f = match op {
                        Add => "iadd",
                        Sub => "isub",
                        Mul => "imul",
                        Div => "idiv",
                        _ => "irem",
                    };
                    (S::Int, format!("fx::{}({}, {})?", f, a, b))
                } else {
                    let a = if lt == S::Int { format!("({} as f64)", a) } else { a };
                    let b = if rt == S::Int { format!("({} as f64)", b) } else { b };
                    let o = match op {
                        Add => "+",
                        Sub => "-",
                        Mul => "*",
                        Div => "/",
                        _ => "%",
                    };
                    (S::Float, format!("({} {} {})", a, o, b))
                }
            }
        })
    }

    /// `e` as a plain number of type `t` (a whole number widens to a Float).
    fn sexpr_as(&mut self, e: &Expr, t: S) -> Option<String> {
        match (self.sexpr(e)?, t) {
            ((a, code), b) if a == b => Some(code),
            ((S::Int, code), S::Float) => Some(format!("({} as f64)", code)),
            _ => None,
        }
    }

    /// Which locals of a function hold only numbers, so they can be plain
    /// `i64`/`f64`: every `let` of the name starts it with a number
    /// expression (see `skind`) and every assignment gives it one, and no
    /// closure uses it. A name whose lets or assignments weren't all found
    /// (in a place this walk doesn't look into) is left as a value.
    fn plan_typed(&self, body: &Block) -> HashMap<String, S> {
        let mut lets: HashMap<String, Vec<&Let>> = HashMap::new();
        let mut sets: HashMap<String, Vec<&Expr>> = HashMap::new();
        collect_lets(body, &mut lets, &mut sets);
        let debug = format!("{:?}", body);
        let mut env: HashMap<String, S> = HashMap::new();
        loop {
            let mut added = false;
            for (name, ls) in &lets {
                // A file-level variable itself is never one (see `module_lets` below);
                // a local of the same name shadows it, so the name alone doesn't matter.
                if env.contains_key(name) || self.captured.contains(name) {
                    continue;
                }
                let found_lets = debug.matches(&format!("Let(Node {{ value: Let {{ name: {:?},", name)).count();
                let found_sets = debug.matches(&format!("Assign(Node {{ value: Assign {{ target: Node {{ value: Identifier({:?})", name)).count();
                if found_lets != ls.len() || found_sets != sets.get(name).map_or(0, |v| v.len()) {
                    continue;
                }
                let mut kind: Option<S> = None;
                let mut ok = true;
                for l in ls {
                    if self.module_lets.contains(&(*l as *const Let)) {
                        ok = false;
                        break;
                    }
                    let k = match l.value.as_ref().and_then(|v| self.skind(v, &env)) {
                        Some(k) => k,
                        None => {
                            ok = false;
                            break;
                        }
                    };
                    let k = match (l.type_ann.as_ref(), k) {
                        (None, k) => k,
                        (Some(ann), k) => match (scalar(Some(ann)), k) {
                            (Some(S::Float), _) => S::Float,
                            (Some(S::Int), S::Int) => S::Int,
                            _ => {
                                ok = false;
                                break;
                            }
                        },
                    };
                    if kind.is_some() && kind != Some(k) {
                        ok = false;
                        break;
                    }
                    kind = Some(k);
                }
                let k = match (ok, kind) {
                    (true, Some(k)) => k,
                    _ => continue,
                };
                let mut with = env.clone();
                with.insert(name.clone(), k);
                let sets_ok = sets.get(name).map_or(true, |vs| {
                    vs.iter().all(|v| match self.skind(v, &with) {
                        Some(t) => t == k || (t == S::Int && k == S::Float),
                        None => false,
                    })
                });
                if sets_ok {
                    env.insert(name.clone(), k);
                    added = true;
                }
            }
            if !added {
                return env;
            }
        }
    }

    /// A condition as a Rust `bool`: comparisons, `&&`, `||` and `!` are
    /// worked out directly instead of making a Bool value and reading it back.
    fn cond(&mut self, e: &Expr) -> String {
        use BinaryOpKind::*;
        match e {
            Expr::Literal(l) if matches!(l.value, Literal::Bool(_)) => matches!(l.value, Literal::Bool(true)).to_string(),
            Expr::BinaryOp { op, left, right } => match op {
                And | Or => {
                    let a = self.cond(&left.value);
                    let b = self.cond(&right.value);
                    format!("({} {} {})", a, if *op == And { "&&" } else { "||" }, b)
                }
                Lt | Gt | Le | Ge | Eq | Ne => {
                    if let Some(c) = self.typed_compare(*op, &left.value, &right.value) {
                        return c;
                    }
                    let a = self.by_ref(&left.value);
                    let b = self.by_ref(&right.value);
                    match op {
                        Lt => format!("lt_b({}, {})?", a, b),
                        Gt => format!("gt_b({}, {})?", a, b),
                        Le => format!("le_b({}, {})?", a, b),
                        Ge => format!("ge_b({}, {})?", a, b),
                        Eq => format!("eq({}, {})", a, b),
                        _ => format!("!eq({}, {})", a, b),
                    }
                }
                _ => format!("truthy(&{})", self.expr(e)),
            },
            Expr::UnaryOp { op: UnaryOpKind::Not, operand } => format!("!({})", self.cond(&operand.value)),
            _ => format!("truthy(&{})", self.expr(e)),
        }
    }

    /// A comparison of two plain numbers, as plain Rust.
    fn typed_compare(&mut self, op: BinaryOpKind, l: &Expr, r: &Expr) -> Option<String> {
        use BinaryOpKind::*;
        let env = HashMap::new();
        // Only when both sides are plain numbers; work that out before emitting.
        let plain = |me: &Self, e: &Expr| me.skind(e, &env).is_some() || me.has_typed_local(e);
        if !plain(self, l) || !plain(self, r) {
            return None;
        }
        let (lt, a) = self.sexpr(l)?;
        let (rt, b) = self.sexpr(r)?;
        let (a, b) = match (lt, rt) {
            (S::Int, S::Float) => (format!("({} as f64)", a), b),
            (S::Float, S::Int) => (a, format!("({} as f64)", b)),
            _ => (a, b),
        };
        let o = match op {
            Lt => "<",
            Gt => ">",
            Le => "<=",
            Ge => ">=",
            Eq => "==",
            _ => "!=",
        };
        Some(format!("({} {} {})", a, o, b))
    }

    /// Whether an expression is built from typed locals and the like (see `skind`).
    fn has_typed_local(&self, e: &Expr) -> bool {
        let env: HashMap<String, S> = self
            .locals
            .iter()
            .flat_map(|sc| sc.iter())
            .filter_map(|(n, l)| l.s.map(|t| (n.clone(), t)))
            .collect();
        // Inner scopes win: a name shadowed by a value isn't a number.
        let env: HashMap<String, S> = env.into_iter().filter(|(n, _)| self.local(n).map_or(false, |l| l.s.is_some())).collect();
        self.skind(e, &env).is_some()
    }

    /// Where a field is in its object, when the expression's class is known.
    fn slot_of(&self, target: &Expr, field: &str) -> Option<usize> {
        let c = self.class_of(target)?;
        self.classes.get(&c)?.iter().position(|f| f == field)
    }

    fn binary(&mut self, op: BinaryOpKind, l: &Expr, r: &Expr) -> String {
        use BinaryOpKind::*;
        if matches!(op, Add | Sub | Mul | Div | Mod) && (self.has_typed_local(l) || self.has_typed_local(r)) {
            if let Some((t, code)) = self.sbinary(op, l, r) {
                return format!("{}({})", t.wrap(), code);
            }
        }
        if matches!(op, Lt | Gt | Le | Ge | Eq | Ne) {
            if let Some(c) = self.typed_compare(op, l, r) {
                return format!("V::Bool({})", c);
            }
        }
        if matches!(op, And | Or) {
            let a = self.cond(l);
            let b = self.cond(r);
            return format!("V::Bool({} {} {})", a, if op == And { "&&" } else { "||" }, b);
        }
        if matches!(op, Lt | Gt | Le | Ge | Eq | Ne) {
            let a = self.by_ref(l);
            let b = self.by_ref(r);
            return match op {
                Lt => format!("lt_r({}, {})?", a, b),
                Gt => format!("gt_r({}, {})?", a, b),
                Le => format!("le_r({}, {})?", a, b),
                Ge => format!("ge_r({}, {})?", a, b),
                Eq => format!("eqv_r({}, {})", a, b),
                _ => format!("nev_r({}, {})", a, b),
            };
        }
        let lt = self.type_of(l);
        let rt = self.type_of(r);
        let a = self.expr(l);
        let b = self.expr(r);
        match op {
            Add => format!("add({}, {})?", a, b),
            Sub => format!("sub({}, {})?", a, b),
            Mul => format!("mul({}, {})?", a, b),
            Div if matches!(lt, Type::Float) || matches!(rt, Type::Float) => format!("fdiv({}, {})?", a, b),
            Div => format!("div({}, {})?", a, b),
            Mod => format!("rem({}, {})?", a, b),
            Eq => format!("eqv({}, {})", a, b),
            Ne => format!("nev({}, {})", a, b),
            Lt => format!("lt({}, {})?", a, b),
            Gt => format!("gt({}, {})?", a, b),
            Le => format!("le({}, {})?", a, b),
            Ge => format!("ge({}, {})?", a, b),
            And | Or => unreachable!(),
            Coalesce => format!("{{ let __c: V = {}; if __c.is_nil() {{ {} }} else {{ __c }} }}", a, b),
        }
    }

    fn method_call(&mut self, whole: &Expr, object: &Expr, method: &str, args: &[Node<Expr>]) -> String {
        if let Expr::Identifier(m) = object {
            if self.is_module(m) {
                let a = self.vec_of(args);
                // In an async func a request lets other turns go on.
                if m == "http" && self.in_async {
                    return format!("elysium_rt::modules::http_async({}, &{})?", rust_str(method), a);
                }
                let code = format!("call_mod({}, {}, {})?", rust_str(m), rust_str(method), a);
                return self.float_result(whole, code);
            }
            if self.classes.contains_key(m) && !self.is_local(m) && !self.globals.contains(m) {
                if method == "new" {
                    return self.construct(m, args);
                }
                if let Some(n) = self.methods.get(m).and_then(|ms| ms.get(method)).copied() {
                    let f = format!("m_{}_{}", ident(m), ident(method));
                    return self.call_fixed(&f, Some("V::Nil".into()), args, n, None);
                }
            }
        }
        if let Some(c) = self.class_of(object) {
            if let Some(n) = self.methods.get(&c).and_then(|ms| ms.get(method)).copied() {
                let o = self.expr(object);
                let f = format!("m_{}_{}", ident(&c), ident(method));
                return self.call_fixed(&f, Some(o), args, n, None);
            }
        }
        if method == "push" && args.len() == 1 && !matches!(args[0].value, Expr::Spread(_)) {
            let o = self.by_ref(object);
            let v = self.expr(&args[0].value);
            return format!("push_r({}, {})?", o, v);
        }
        let o = self.expr(object);
        let a = self.vec_of(args);
        format!("call_method({}, {}, {})?", o, rust_str(method), a)
    }

    fn construct(&mut self, class: &str, args: &[Node<Expr>]) -> String {
        let n = match self.methods.get(class).and_then(|ms| ms.get("init")) {
            Some(n) => *n,
            None => self.classes[class].len(),
        };
        let f = format!("new_{}", ident(class));
        self.call_fixed(&f, None, args, n, None)
    }

    /// `spawn work(a, b)` (decision 29): the task's thread sets up the
    /// top-level values again, then calls the function with copies of the
    /// arguments. The checker made sure `work` is a top-level function.
    fn spawn(&mut self, args: &[Node<Expr>]) -> String {
        let Some(Expr::Identifier(name)) = args.first().map(|a| &a.value) else {
            return "panic(\"`spawn` needs a function call\")?".into();
        };
        let given: Vec<String> = (0..args.len() - 1).map(|i| format!("__a[{}].clone()", i)).collect();
        let init = if self.fns.contains_key("__init_main") { "f___init_main" } else { "|| -> R { Ok(V::Nil) }" };
        let values = self.vec_of(&args[1..]);
        format!(
            "spawn_task({}, |__a: Vec<V>| f_{}({}), {})?",
            init,
            ident(name),
            given.join(", "),
            values
        )
    }

    fn call(&mut self, callee: &Expr, args: &[Node<Expr>]) -> String {
        if let Expr::Identifier(name) = callee {
            if !self.is_local(name) && !self.globals.contains(name) {
                match name.as_str() {
                    "print" => return format!("print({})?", self.vec_of(args)),
                    "not" if args.len() == 1 => return format!("not({})", self.expr(&args[0].value)),
                    "ok" | "Ok" => {
                        let v = if args.is_empty() { "V::Nil".into() } else { self.expr(&args[0].value) };
                        return format!("ok({})", v);
                    }
                    "err" | "Err" => {
                        let v = if args.is_empty() { "V::Nil".into() } else { self.expr(&args[0].value) };
                        return format!("err({})", v);
                    }
                    "some" | "Some" => return self.expr(&args[0].value),
                    "__array_length" => return format!("V::Int(length(&{})?)", self.expr(&args[0].value)),
                    "__array_get" => {
                        let t = self.expr(&args[0].value);
                        let i = self.expr(&args[1].value);
                        return format!("at({}, {})?", t, i);
                    }
                    "unique" | "Unique" => return format!("call_mod(\"unique\", \"create\", {})?", self.vec_of(args)),
                    "__spawn" => return self.spawn(args),
                    _ => {}
                }
                if self.classes.contains_key(name) {
                    return self.construct(name, args);
                }
                if let Some((_, fields)) = self.variants.get(name).cloned() {
                    let (_, a) = self.fixed_args(args, fields.len(), None);
                    return format!("e_{}({})", ident(name), a);
                }
                if let Some((n, rest_at)) = self.fns.get(name).copied() {
                    let f = format!("f_{}", ident(name));
                    return self.call_fixed(&f, None, args, n, rest_at);
                }
                if let Some(rest) = name.strip_prefix("__") {
                    if let Some((m, f)) = rest.split_once('_') {
                        if m == "http" && self.in_async {
                            return format!("elysium_rt::modules::http_async({}, &{})?", rust_str(f), self.vec_of(args));
                        }
                        if MODULES.contains(&m) {
                            return format!("call_mod({}, {}, {})?", rust_str(m), rust_str(f), self.vec_of(args));
                        }
                    }
                    if name == "__is_instanceof" {
                        let v = self.expr(&args[0].value);
                        let t = self.expr(&args[1].value);
                        return format!("b(is_type(&{}, &show(&{})))", v, t);
                    }
                }
                if is_builtin_function(name) {
                    return format!("builtin({}, {})?", rust_str(name), self.vec_of(args));
                }
            }
        }
        let c = self.expr(callee);
        let a = self.vec_of(args);
        format!("call(&{}, {})?", c, a)
    }
}

/// Whether a block assigns to `name` (so a closure-shared param needs a cell).
/// A source file's name as an error shows it: from the folder the build runs
/// in when it's there, else just the file's name. Never a whole path, so a
/// built program doesn't carry the folders it was built in.
pub(crate) fn shown_path(p: &std::path::Path) -> String {
    let text = p.display().to_string();
    let p = std::path::PathBuf::from(text.strip_prefix(r"\\?\").unwrap_or(&text));
    if p.is_relative() {
        return p.display().to_string().replace('\\', "/");
    }
    if let Ok(here) = std::env::current_dir() {
        let here = here.canonicalize().unwrap_or(here);
        let full = p.canonicalize().unwrap_or(p.clone());
        if let Ok(rest) = full.strip_prefix(&here) {
            return rest.display().to_string().replace('\\', "/");
        }
    }
    p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
}

/// Every `let` and every assignment to a plain name in a block, looking into
/// nested blocks, loops, `if`s and `try`s. `plan_typed` checks the counts
/// against the whole tree, so a place this misses only keeps a name a value.
fn collect_lets<'a>(block: &'a Block, lets: &mut HashMap<String, Vec<&'a Let>>, sets: &mut HashMap<String, Vec<&'a Expr>>) {
    for st in &block.statements {
        match &st.value {
            Stmt::Let(l) => lets.entry(l.value.name.clone()).or_default().push(&l.value),
            Stmt::Assign(a) => {
                if let Expr::Identifier(n) = &a.value.target.value {
                    sets.entry(n.clone()).or_default().push(&a.value.value.value);
                }
            }
            Stmt::If(i) => {
                collect_lets(&i.value.then_block, lets, sets);
                if let Some(e) = &i.value.else_block {
                    collect_lets(e, lets, sets);
                }
            }
            Stmt::While(w) => collect_lets(&w.value.body, lets, sets),
            Stmt::For(f) => collect_lets(&f.value.body, lets, sets),
            Stmt::TryCatch(t) => {
                collect_lets(&t.value.try_block, lets, sets);
                collect_lets(&t.value.catch_block, lets, sets);
            }
            Stmt::Expr(e) => {
                if let Expr::Block(b) = &e.value {
                    collect_lets(b, lets, sets);
                }
            }
            _ => {}
        }
    }
}

fn assigns(block: &Block, name: &str) -> bool {
    let d = format!("{:?}", block);
    d.contains(&format!("target: Node {{ value: Identifier({:?})", name))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rust(src: &str) -> String {
        let program = crate::frontend::parser::Parser::new(src).parse_program().unwrap();
        emit_program(&program, None, RustMode::Run)
    }

    #[test]
    fn number_locals_are_plain_rust_numbers() {
        let code = rust(
            "
func count(n: Int) -> Int {
    var total = 0
    var i = 0
    while i < n {
        total = (total + i * i) % 1000
        i = i + 1
    }
    var shared = 0
    let add = () -> shared + 1
    var later = 0
    later = n
    total + add() + later
}
",
        );
        // Only numbers ever go into these: plain i64, with the overflow checks.
        assert!(code.contains("let mut l_total: i64 = 0_i64;"), "{}", code);
        assert!(code.contains("let mut l_i: i64 = 0_i64;"), "{}", code);
        assert!(code.contains("fx::iadd(") && code.contains("fx::imul(") && code.contains("fx::irem("), "{}", code);
        // A closure uses this one, and a parameter's value goes into that one: values.
        assert!(code.contains("l_shared: V") || code.contains("let l_shared = cell(") || code.contains("let mut l_shared: V"), "{}", code);
        assert!(code.contains("let mut l_later: V"), "{}", code);
    }
}

// ---------- `--target rust`: a crate Rust code depends on ----------

/// A Rust crate made from a program (`--target rust`): the program as
/// Rust, then a typed public function for each public Elysium function
/// (`func area(s: Shape) -> Float` becomes `pub fn area(s: Value) ->
/// Result<f64, Error>`), and `run()` for a program with a `main`, which the
/// crate's binary calls. Values are the runtime's, so the API is for one
/// thread, like the program.
/// `docs`: each function's and enum's `///` comment, by name.
pub fn emit_rust_crate(program: &Program, tc: Option<&TypeChecker>, has_main: bool, docs: &HashMap<String, String>) -> String {
    let mut code = emit_program(program, tc, RustMode::Lib);
    code.push_str(
        "\n// ---------- the crate's public Rust API ----------\n\n\
/// An Elysium value: what a function takes or gives when its type has no Rust counterpart (a record, an enum, a class).\n\
pub use elysium_rt::value::V as Value;\n\
/// Why a call failed: an error the Elysium code threw, or a bug it found while running.\n\
pub use elysium_rt::interop::Error;\n\
pub use elysium_rt::interop::{case_of, field_of, record, show_value, FromValue, IntoValue};\n\n\
thread_local! {\n    static __STARTED: std::cell::Cell<bool> = std::cell::Cell::new(false);\n}\n\n\
/// The program's top level, run once before the first call.\n\
fn __start() -> Result<(), Error> {\n    if !__STARTED.with(|s| s.replace(true)) {\n        elysium_rt::interop::finish_call(__init())?;\n    }\n    Ok(())\n}\n",
    );
    for f in exported_functions(program) {
        // An async function gives a task, which a Rust caller can't await.
        if f.is_async {
            continue;
        }
        let sig = tc.and_then(|t| t.signature_of(&f.name));
        let mut params = Vec::new();
        let mut args = Vec::new();
        for (i, p) in f.params.iter().enumerate() {
            let name = rust_ident(&snake(&p.name));
            let ty = if p.is_rest {
                "Vec<Value>".to_string()
            } else {
                let known = sig.as_ref().and_then(|(ps, _)| ps.get(i)).map(|t| rust_type(t, true));
                known.unwrap_or_else(|| "Value".into())
            };
            params.push(format!("{}: {}", name, ty));
            args.push(format!("{}.into_value()", name));
        }
        let ret = sig.as_ref().map(|(_, r)| rust_type(r, false)).unwrap_or_else(|| "Value".into());
        if let Some(doc) = docs.get(&f.name) {
            for line in doc.lines() {
                let line = line.trim().trim_start_matches("Summary:").trim();
                code.push_str(&format!("\n/// {}", line));
            }
        } else {
            code.push('\n');
        }
        code.push_str(&format!(
            "\npub fn {}({}) -> Result<{}, Error> {{\n    __start()?;\n    let v = elysium_rt::interop::finish_call(f_{}({}))?;\n    <{}>::from_value(v)\n}}\n",
            rust_ident(&snake(&f.name)),
            params.join(", "),
            ret,
            ident(&f.name),
            args.join(", "),
            ret
        ));
    }
    // Each enum's cases, to make one in Rust: `shape::circle(2.0)`.
    for item in &program.items {
        let Item::Enum(en) = &item.value else { continue };
        let doc = docs.get(&en.name).map(|d| d.lines().map(|l| l.trim().trim_start_matches("Summary:").trim()).collect::<Vec<_>>().join(" ")).unwrap_or_default();
        code.push_str(&format!("\n/// The cases of `{}`, to make one (`case_of` and `field_of` read one back). {}\npub mod {} {{\n    use super::*;\n", en.name, doc, rust_ident(&snake(&en.name))));
        for v in &en.variants {
            let params: Vec<String> = v.fields.iter().map(|f| format!("{}: {}", rust_ident(&snake(&f.name)), f.type_ann.as_ref().map(|t| written_rust_type(t, true)).unwrap_or_else(|| "Value".into()))).collect();
            let args: Vec<String> = v.fields.iter().map(|f| format!("{}.into_value()", rust_ident(&snake(&f.name)))).collect();
            code.push_str(&format!(
                "    pub fn {}({}) -> Value {{\n        e_{}({})\n    }}\n",
                rust_ident(&snake(&v.name)),
                params.join(", "),
                ident(&v.name),
                args.join(", ")
            ));
        }
        code.push_str("}\n");
    }
    if has_main {
        code.push_str(
            "\n/// Runs the program as its own binary does: the top level, then `main`; reports an error and exits.\n\
pub fn run() -> ! {\n    elysium_rt::value::run_main(|| {\n        __STARTED.with(|s| s.set(true));\n        __init()?;\n        f_main()\n    })\n}\n",
        );
    }
    code
}

/// A type as Rust names it in the crate's API: numbers, text, lists,
/// optionals and results as Rust's own; anything else as `Value`.
/// A parameter takes text as `&str`.
fn rust_type(t: &Type, param: bool) -> String {
    match t {
        Type::Int => "i64".into(),
        Type::Float => "f64".into(),
        Type::Bool => "bool".into(),
        Type::String if param => "&str".into(),
        Type::String | Type::Char => "String".into(),
        Type::Nil => "()".into(),
        Type::Named(n, _) if n == "Num" => "f64".into(),
        Type::Named(n, _) if n == "Void" => "()".into(),
        Type::Array(inner) => format!("Vec<{}>", rust_type(inner, false)),
        Type::Option(inner) => match rust_type(inner, false).as_str() {
            "Value" => "Value".into(),
            r => format!("Option<{}>", r),
        },
        Type::Result(a, b) => format!("Result<{}, {}>", rust_type(a, false), rust_type(b, false)),
        _ => "Value".into(),
    }
}

/// A type as written (`Float`, `[String]`), as the crate's API names it.
fn written_rust_type(t: &TypeExpr, param: bool) -> String {
    match t {
        TypeExpr::Named(n) => match n.as_str() {
            "Int" => "i64".into(),
            "Float" | "Num" => "f64".into(),
            "Bool" => "bool".into(),
            "String" if param => "&str".into(),
            "String" => "String".into(),
            _ => "Value".into(),
        },
        TypeExpr::Array(inner) => format!("Vec<{}>", written_rust_type(inner, false)),
        TypeExpr::Generic(n, args) if n == "List" && args.len() == 1 => format!("Vec<{}>", written_rust_type(&args[0], false)),
        TypeExpr::Option(inner) => match written_rust_type(inner, false).as_str() {
            "Value" => "Value".into(),
            r => format!("Option<{}>", r),
        },
        _ => "Value".into(),
    }
}

/// `speedKmh` as Rust spells a function: `speed_kmh`.
fn snake(name: &str) -> String {
    let mut out = String::new();
    let chars: Vec<char> = name.chars().collect();
    for (i, c) in chars.iter().enumerate() {
        if c.is_uppercase() {
            let prev_lower = i > 0 && (chars[i - 1].is_lowercase() || chars[i - 1].is_ascii_digit());
            let next_lower = chars.get(i + 1).map_or(false, |n| n.is_lowercase());
            if i > 0 && (prev_lower || next_lower && chars[i - 1].is_uppercase()) {
                out.push('_');
            }
            out.extend(c.to_lowercase());
        } else {
            out.push(*c);
        }
    }
    out
}

/// A name Rust can use: a keyword gets `r#`.
fn rust_ident(name: &str) -> String {
    const KEYWORDS: &[&str] = &[
        "as", "break", "const", "continue", "crate", "else", "enum", "extern", "false", "fn", "for", "if", "impl", "in", "let", "loop", "match", "mod",
        "move", "mut", "pub", "ref", "return", "static", "struct", "trait", "true", "type", "unsafe", "use", "where", "while", "async", "await", "dyn",
        "abstract", "become", "box", "do", "final", "macro", "override", "priv", "typeof", "unsized", "virtual", "yield", "try", "gen",
    ];
    if name == "self" || name == "Self" || name == "super" {
        format!("{}_", name)
    } else if KEYWORDS.contains(&name) {
        format!("r#{}", name)
    } else {
        name.to_string()
    }
}
