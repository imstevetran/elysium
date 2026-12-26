//! `--target arduino`: a program as an Arduino sketch (C++), for ESP32,
//! ESP8266, the Raspberry Pi Pico and other boards whose C++ has the
//! standard library. arduino-cli builds and uploads it.
//!
//! The sketch is a thin layer over `arduino_runtime.h`, as the native
//! target's Rust is over elysium-rt: values are `ely::V`, operators and
//! methods are runtime calls, and errors are C++ exceptions (a `throw` is
//! `ely::Thrown`, a bug `ely::Panic`), which the boards' C++ has.
//!
//! What a board program needs is here: top-level values, functions,
//! lambdas, classes, enums and `match`, Results and `?`, if/while/for,
//! try/catch/throw, lists, records, text, numbers, `print`, `wait`,
//! `gpio`, `math`. What isn't yet (`async`, workers, most modules) stops
//! the build with a message that says so.

use crate::ast::*;
use crate::error::{CompileError, Result};
use std::collections::{HashMap, HashSet};

/// The runtime, written next to the sketch as `elysium.h`.
pub const RUNTIME: &str = include_str!("arduino_runtime.h");

fn not_yet(what: &str) -> CompileError {
    CompileError::new(format!("{} isn't available on --target arduino yet", what))
}

fn ident(name: &str) -> String {
    name.chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '_' }).collect()
}

/// A C++ string literal; octal escapes, which can't run into what follows.
fn cpp_str(text: &str) -> String {
    let mut out = String::from("\"");
    for b in text.bytes() {
        match b {
            b'"' => out.push_str("\\\""),
            b'\\' => out.push_str("\\\\"),
            b'\n' => out.push_str("\\n"),
            b'\r' => out.push_str("\\r"),
            b'\t' => out.push_str("\\t"),
            b'?' => out.push_str("\\?"),
            0x20..=0x7e => out.push(b as char),
            _ => out.push_str(&format!("\\{:03o}", b)),
        }
    }
    out.push('"');
    out
}

fn float_lit(f: f64) -> String {
    if f.is_nan() {
        "d(NAN)".into()
    } else if f.is_infinite() {
        if f > 0.0 { "d(INFINITY)".into() } else { "d(-INFINITY)".into() }
    } else {
        format!("d({:?})", f)
    }
}

const BUILTINS: &[&str] = &[
    "print", "len", "length", "str", "toString", "toInt", "int", "parseInt", "toFloat", "float", "parseFloat", "abs", "sqrt", "floor", "ceil",
    "round", "min", "max", "typeOf", "typeof", "sum", "assert", "panic",
];

const MODULES: &[&str] = &["gpio", "math", "datetime", "string", "console", "json", "env", "dict", "wifi", "http", "i2c", "mqtt", "spi", "bits"];

/// The module functions a board has (the rest stop the build, saying so).
pub const SUPPORTED: &[(&str, &[&str])] = &[
    ("gpio", &["output", "input", "write", "read", "analogRead", "pwm"]),
    (
        "math",
        &["sqrt", "pow", "abs", "floor", "ceil", "round", "min", "max", "sin", "cos", "tan", "asin", "acos", "atan", "atan2", "hypot", "log", "log2", "log10", "exp", "random", "square", "pi", "PI", "e", "E"],
    ),
    ("datetime", &["now", "nowMs"]),
    (
        "string",
        &[
            "length", "isEmpty", "startsWith", "endsWith", "contains", "includes", "toUpper", "toLower", "trim", "trimStart", "trimEnd", "charAt", "charCodeAt",
            "indexOf", "lastIndexOf", "slice", "substring", "replace", "replaceAll", "split", "padStart", "padEnd", "repeat", "concat", "toString", "toInt", "toFloat",
        ],
    ),
    ("console", &["print", "write", "log", "info", "debug", "warn", "error"]),
    ("json", &["parse", "stringify", "get", "buildObject", "buildArray", "free"]),
    ("env", &["get", "has", "set", "args"]),
    ("dict", &["create", "set", "get", "has", "delete", "keys", "values", "length", "clear", "free"]),
    ("wifi", &["connect", "connected"]),
    ("i2c", &["write", "read", "readRegister"]),
    ("mqtt", &["publish", "receive"]),
    ("spi", &["transfer"]),
    ("bits", &["and", "or", "xor", "not", "shiftLeft", "shiftRight", "signed"]),
    ("http", &["get", "post", "request"]),
];

fn check_supported(m: &str, f: &str) -> Result<()> {
    match SUPPORTED.iter().find(|(name, _)| *name == m) {
        Some((_, fs)) if fs.contains(&f) => Ok(()),
        _ => Err(not_yet(&format!("`{}.{}`", m, f))),
    }
}

struct Emitter {
    out: String,
    indent: usize,
    /// Top-level functions and how many parameters each takes.
    fns: HashMap<String, usize>,
    globals: HashSet<String>,
    /// Each scope's names: Elysium's name → the C++ variable.
    scopes: Vec<HashMap<String, String>>,
    /// Emitting the file's top-level code: its `let`s set globals.
    in_top: bool,
    /// Inside a lambda: the locals it captured (copies), which it can't change.
    captured: Vec<HashSet<String>>,
    tmp: usize,
    classes: HashMap<String, ClassInfo>,
    /// Each enum variant: its enum and its fields' names.
    variants: HashMap<String, (String, Vec<String>)>,
    /// Inside a method: the class's fields, which its code names bare.
    class_fields: Option<HashSet<String>>,
}

struct ClassInfo {
    fields: Vec<String>,
    /// How many values the constructor takes: `init`'s, or one per field.
    arity: usize,
    methods: HashMap<String, usize>,
}

/// The sketch for a program; built with ELYSIUM_HOST it also runs on a computer.
pub fn emit_program(program: &Program) -> Result<String> {
    let shown = format!("{:?}", program);
    let net = ["wifi", "http", "mqtt"].iter().any(|m| shown.contains(&format!("\"{}\"", m)) || shown.contains(&format!("__{}_", m)));
    let i2c = format!("{:?}", program).contains("\"i2c\"") || format!("{:?}", program).contains("__i2c_");
    let mut e = Emitter { out: String::new(), indent: 0, fns: HashMap::new(), globals: HashSet::new(), scopes: Vec::new(), in_top: false, captured: Vec::new(), tmp: 0, classes: HashMap::new(), variants: HashMap::new(), class_fields: None };
    e.program(program)?;
    if net {
        e.out = e.out.replacen("#include \"elysium.h\"", "#define ELYSIUM_NET\n#include \"elysium.h\"", 1);
    }
    // A broker with its own certificate (mqtts:// at home): ELYSIUM_CA_FILE
    // names it when the sketch is built, and the board trusts that one.
    if shown.contains("\"mqtt\"") || shown.contains("__mqtt_") {
        if let Ok(path) = std::env::var("ELYSIUM_CA_FILE") {
            let pem = std::fs::read_to_string(&path).map_err(|e| CompileError::new(format!("can't read the certificate in ELYSIUM_CA_FILE ({}): {}", path, e)))?;
            if !pem.contains("-----BEGIN CERTIFICATE-----") {
                return Err(CompileError::new(format!("ELYSIUM_CA_FILE ({}) isn't a PEM certificate", path)));
            }
            let lines: String = pem.lines().map(|l| format!("\"{}\\n\"\n", l.trim())).collect();
            e.out = e.out.replacen("#include \"elysium.h\"", &format!("#define ELYSIUM_CA \\\n{}\n#include \"elysium.h\"", lines.trim_end().replace('\n', " \\\n")), 1);
        }
    }
    if i2c {
        e.out = e.out.replacen("#include \"elysium.h\"", "#define ELYSIUM_I2C\n#include \"elysium.h\"", 1);
    }
    if shown.contains("\"spi\"") || shown.contains("__spi_") {
        e.out = e.out.replacen("#include \"elysium.h\"", "#define ELYSIUM_SPI\n#include \"elysium.h\"", 1);
    }
    Ok(e.out)
}

impl Emitter {
    fn line(&mut self, text: &str) {
        for _ in 0..self.indent {
            self.out.push_str("    ");
        }
        self.out.push_str(text);
        self.out.push('\n');
    }

    fn fresh(&mut self, base: &str) -> String {
        self.tmp += 1;
        format!("{}{}", base, self.tmp)
    }

    fn push_scope(&mut self) {
        self.scopes.push(HashMap::new());
    }
    fn pop_scope(&mut self) {
        self.scopes.pop();
    }

    fn declare(&mut self, name: &str) -> String {
        let taken = self.scopes.iter().any(|s| s.values().any(|v| *v == format!("l_{}", ident(name))));
        let cpp = if taken { self.fresh(&format!("l_{}_", ident(name))) } else { format!("l_{}", ident(name)) };
        self.scopes.last_mut().expect("a scope").insert(name.to_string(), cpp.clone());
        cpp
    }

    fn local(&self, name: &str) -> Option<String> {
        self.scopes.iter().rev().find_map(|s| s.get(name).cloned())
    }

    fn program(&mut self, program: &Program) -> Result<()> {
        let mut has_main = false;
        let mut inits: Vec<String> = Vec::new();
        for item in &program.items {
            match &item.value {
                Item::Hardware(_) | Item::Profile(_) => {}
                Item::Function(f) => {
                    if f.params.iter().any(|p| p.is_rest) {
                        return Err(not_yet(&format!("`{}`'s `...` parameter", f.name)));
                    }
                    self.fns.insert(f.name.clone(), f.params.len());
                    if f.name == "main" {
                        has_main = true;
                    } else if is_module_main(&f.name) {
                        inits.push(f.name.clone());
                    }
                    if is_module_main(&f.name) {
                        for s in &f.body.statements {
                            if let Stmt::Let(l) = &s.value {
                                self.globals.insert(l.value.name.clone());
                            }
                        }
                    }
                }
                Item::Class(c) => {
                    let init = c.methods.iter().find(|m| m.name == "init");
                    let info = ClassInfo {
                        fields: c.fields.iter().map(|f| f.name.clone()).collect(),
                        arity: init.map(|m| m.params.len()).unwrap_or(c.fields.len()),
                        methods: c.methods.iter().filter(|m| m.name != "init" && !m.is_getter && !m.is_setter).map(|m| (m.name.clone(), m.params.len())).collect(),
                    };
                    if c.methods.iter().any(|m| m.params.iter().any(|p| p.is_rest)) {
                        return Err(not_yet(&format!("a `...` parameter in class `{}`", c.name)));
                    }
                    self.classes.insert(c.name.clone(), info);
                }
                Item::Enum(en) => {
                    for v in &en.variants {
                        self.variants.insert(v.name.clone(), (en.name.clone(), v.fields.iter().map(|f| f.name.clone()).collect()));
                    }
                }
                Item::Component(c) => return Err(not_yet(&format!("a component (`{}`): a board has no screen", c.name))),
                Item::Worker(w) => return Err(not_yet(&format!("a worker (`{}`)", w.name))),
                Item::Spec(_) | Item::TypeAlias(_) | Item::Interface(_) | Item::Import(..) | Item::Extension(_) => {}
            }
        }
        self.line("// Written by Elysium (--target arduino): change the .ely file, not this one.");
        self.line("#include \"elysium.h\"");
        self.line("using namespace ely;");
        self.line("");
        self.line("#if defined(ARDUINO_ARCH_ESP32)");
        self.line("// Room for a program's calls: ESP32's loop task has 8 KB otherwise.");
        self.line("SET_LOOP_TASK_STACK_SIZE(32 * 1024);");
        self.line("#endif");
        self.line("");
        let mut globals: Vec<String> = self.globals.iter().cloned().collect();
        globals.sort();
        for g in &globals {
            self.line(&format!("static V g_{};", ident(g)));
        }
        if !globals.is_empty() {
            self.line("");
        }
        let mut names: Vec<(String, usize)> = self.fns.iter().map(|(k, v)| (k.clone(), *v)).collect();
        names.sort();
        for (name, n) in &names {
            let ps = vec!["V"; *n].join(", ");
            self.line(&format!("static V f_{}({});", ident(name), ps));
        }
        let mut classes: Vec<&Class> = Vec::new();
        for item in &program.items {
            if let Item::Class(c) = &item.value {
                classes.push(c);
            }
        }
        for c in &classes {
            let n = self.classes[&c.name].arity;
            self.line(&format!("static V new_{}({});", ident(&c.name), vec!["V"; n].join(", ")));
            for m in c.methods.iter().filter(|m| m.name != "init") {
                let ps = std::iter::once("V").chain(m.params.iter().map(|_| "V")).collect::<Vec<_>>().join(", ");
                self.line(&format!("static V {}({});", method_fn(&c.name, m), ps));
            }
        }
        self.line("");
        for item in &program.items {
            if let Item::Enum(en) = &item.value {
                for v in &en.variants {
                    let ps: Vec<String> = (0..v.fields.len()).map(|k| format!("V a{}", k)).collect();
                    let names: Vec<String> = v.fields.iter().map(|f| cpp_str(&f.name)).collect();
                    let vals: Vec<String> = (0..v.fields.len()).map(|k| format!("a{}", k)).collect();
                    self.line(&format!(
                        "static V e_{}({}) {{ return V::var({}, {}, {{{}}}, List{{{}}}); }}",
                        ident(&v.name),
                        ps.join(", "),
                        cpp_str(&en.name),
                        cpp_str(&v.name),
                        names.join(", "),
                        vals.join(", ")
                    ));
                }
                self.line("");
            }
        }
        let mut registrations = Vec::new();
        for c in &classes {
            registrations.extend(self.class(c)?);
        }
        for item in &program.items {
            if let Item::Function(f) = &item.value {
                self.function(f)?;
            }
        }
        self.line("static void __init() {");
        for r in &registrations {
            self.line(&format!("    {}", r));
        }
        for i in &inits {
            self.line(&format!("    f_{}();", ident(i)));
        }
        self.line("}");
        self.line("");
        let main = if has_main { "f_main" } else { "nullptr" };
        self.line("#ifdef ELYSIUM_HOST");
        self.line(&format!("int main() {{ ely::run(__init, {}); return 0; }}", main));
        self.line("#else");
        self.line("void setup() {");
        self.line("    Serial.begin(115200);");
        self.line("    delay(500);");
        self.line(&format!("    ely::run(__init, {});", main));
        self.line("}");
        self.line("");
        self.line("// The program ran in setup(); a board's loop just keeps it alive.");
        self.line("void loop() { delay(1000); }");
        self.line("#endif");
        Ok(())
    }

    fn function(&mut self, f: &Function) -> Result<()> {
        if f.is_async {
            return Err(not_yet(&format!("`async func {}`", f.name)));
        }
        self.push_scope();
        let ps: Vec<String> = f.params.iter().map(|p| format!("V {}", self.declare(&p.name))).collect();
        self.line(&format!("static V f_{}({}) {{", ident(&f.name), ps.join(", ")));
        self.indent += 1;
        self.in_top = is_module_main(&f.name);
        self.function_body(&f.body)?;
        self.in_top = false;
        self.indent -= 1;
        self.line("}");
        self.line("");
        self.pop_scope();
        Ok(())
    }

    /// A body that returns its last value; one with `?` returns what `?` stopped at.
    fn function_body(&mut self, b: &Block) -> Result<()> {
        let propagates = format!("{:?}", b).contains("ErrorPropagate(");
        if propagates {
            self.line("try {");
            self.indent += 1;
        }
        self.body(b, true)?;
        if propagates {
            self.indent -= 1;
            self.line("} catch (Propagate& p_) {");
            self.line("    return p_.value;");
            self.line("}");
        }
        Ok(())
    }

    /// A class's constructor and methods; returns their registrations.
    fn class(&mut self, c: &Class) -> Result<Vec<String>> {
        let info_fields = self.classes[&c.name].fields.clone();
        let fields: HashSet<String> = info_fields.iter().cloned().collect();
        let name = ident(&c.name);
        let start: Vec<String> = info_fields.iter().map(|f| format!("{{{}, nil()}}", cpp_str(f))).collect();
        let make = format!("V l_this = V::obj({}, Rec{{{}}});", cpp_str(&c.name), start.join(", "));
        self.push_scope();
        match c.methods.iter().find(|m| m.name == "init") {
            None => {
                let ps: Vec<String> = info_fields.iter().map(|f| format!("V {}", self.declare(f))).collect();
                self.line(&format!("static V new_{}({}) {{", name, ps.join(", ")));
                self.line(&format!("    {}", make));
                for f in &info_fields {
                    let v = self.local(f).expect("declared");
                    self.line(&format!("    set_field(l_this, {}, {});", cpp_str(f), v));
                }
                self.line("    return l_this;");
                self.line("}");
            }
            Some(m) => {
                let ps: Vec<String> = m.params.iter().map(|p| format!("V {}", self.declare(&p.name))).collect();
                self.line(&format!("static V new_{}({}) {{", name, ps.join(", ")));
                self.indent += 1;
                self.line(&make);
                self.class_fields = Some(fields.clone());
                self.line("[&]() -> V {");
                self.indent += 1;
                self.push_scope();
                self.function_body(&m.body)?;
                self.pop_scope();
                self.indent -= 1;
                self.line("}();");
                self.class_fields = None;
                self.line("return l_this;");
                self.indent -= 1;
                self.line("}");
            }
        }
        self.line("");
        self.pop_scope();
        let mut regs = Vec::new();
        for m in c.methods.iter().filter(|m| m.name != "init") {
            if m.is_async {
                return Err(not_yet(&format!("`async func {}`", m.name)));
            }
            let f = method_fn(&c.name, m);
            self.push_scope();
            let mut ps = vec!["V l_this".to_string()];
            for p in &m.params {
                ps.push(format!("V {}", self.declare(&p.name)));
            }
            self.line(&format!("static V {}({}) {{", f, ps.join(", ")));
            self.indent += 1;
            self.line("(void)l_this;");
            self.class_fields = Some(fields.clone());
            self.function_body(&m.body)?;
            self.class_fields = None;
            self.indent -= 1;
            self.line("}");
            self.line("");
            self.pop_scope();
            let key = if m.is_getter {
                format!("get:{}", m.name)
            } else if m.is_setter {
                format!("set:{}", m.name)
            } else {
                m.name.clone()
            };
            let args: Vec<String> = std::iter::once("t".to_string()).chain((0..m.params.len()).map(|k| format!("arg(a, {})", k))).collect();
            regs.push(format!(
                "register_method({}, {}, [](V t, std::vector<V>& a) -> V {{ (void)a; return {}({}); }});",
                cpp_str(&c.name),
                cpp_str(&key),
                f,
                args.join(", ")
            ));
        }
        Ok(regs)
    }

    /// Is `name` one of the current class's fields (and not a local)?
    fn is_field(&self, name: &str) -> bool {
        self.local(name).is_none() && self.class_fields.as_ref().is_some_and(|f| f.contains(name))
    }

    /// A block's statements; `tail`: its last value is what the function returns.
    fn body(&mut self, b: &Block, tail: bool) -> Result<()> {
        let n = b.statements.len();
        for (k, s) in b.statements.iter().enumerate() {
            let last = tail && k + 1 == n;
            self.stmt(&s.value, last)?;
        }
        if tail && !ends_in_return(b) {
            self.line("return nil();");
        }
        Ok(())
    }

    fn block(&mut self, b: &Block, tail: bool) -> Result<()> {
        self.push_scope();
        self.body(b, tail)?;
        self.pop_scope();
        Ok(())
    }

    fn stmt(&mut self, s: &Stmt, tail: bool) -> Result<()> {
        match s {
            Stmt::Let(l) => {
                let l = &l.value;
                let v = match &l.value {
                    Some(e) => self.expr(e)?,
                    None => "nil()".into(),
                };
                if self.in_top && self.scopes.len() == 1 && self.globals.contains(&l.name) {
                    self.line(&format!("g_{} = {};", ident(&l.name), v));
                } else {
                    let name = self.declare(&l.name);
                    self.line(&format!("V {} = {};", name, v));
                }
                if tail {
                    self.line("return nil();");
                }
            }
            Stmt::Expr(e) => {
                let v = self.expr(&e.value)?;
                if tail {
                    self.line(&format!("return {};", v));
                } else {
                    self.line(&format!("(void)({});", v));
                }
            }
            Stmt::Return(v) => {
                let v = match v {
                    Some(e) => self.expr(&e.value)?,
                    None => "nil()".into(),
                };
                self.line(&format!("return {};", v));
            }
            Stmt::Assign(a) => {
                let v = self.expr(&a.value.value.value)?;
                match &a.value.target.value {
                    Expr::Identifier(name) if self.is_field(name) => {
                        self.line(&format!("set_field(l_this, {}, {});", cpp_str(name), v));
                    }
                    Expr::Identifier(name) => {
                        let target = self.place(name)?;
                        self.line(&format!("{} = {};", target, v));
                    }
                    Expr::Index { target, index } => {
                        let t = self.expr(&target.value)?;
                        let i = self.expr(&index.value)?;
                        self.line(&format!("set_at({}, {}, {});", t, i, v));
                    }
                    Expr::MemberAccess { target, field } => {
                        let t = self.expr(&target.value)?;
                        self.line(&format!("set_field({}, {}, {});", t, cpp_str(field), v));
                    }
                    _ => return Err(not_yet("that kind of assignment")),
                }
                if tail {
                    self.line("return nil();");
                }
            }
            Stmt::If(i) => {
                let i = &i.value;
                let c = self.expr(&i.condition.value)?;
                self.line(&format!("if (truthy({})) {{", c));
                self.indent += 1;
                self.block(&i.then_block, tail)?;
                self.indent -= 1;
                match &i.else_block {
                    Some(e) => {
                        self.line("} else {");
                        self.indent += 1;
                        self.block(e, tail)?;
                        self.indent -= 1;
                        self.line("}");
                    }
                    None => {
                        self.line("}");
                        if tail {
                            self.line("return nil();");
                        }
                    }
                }
            }
            Stmt::While(w) => {
                let w = &w.value;
                let c = self.expr(&w.condition.value)?;
                self.line(&format!("while (truthy({})) {{", c));
                self.indent += 1;
                self.block(&w.body, false)?;
                self.indent -= 1;
                self.line("}");
                if tail {
                    self.line("return nil();");
                }
            }
            Stmt::For(f) => {
                let f = &f.value;
                if f.variables.len() != 1 {
                    return Err(not_yet("a `for` with more than one name"));
                }
                if let Expr::Range { start, end, inclusive } = &f.iterable.value {
                    // Whole numbers, without building a list.
                    let a = self.expr(&start.value)?;
                    let z = self.expr(&end.value)?;
                    let (ta, tz, k) = (self.fresh("a_"), self.fresh("z_"), self.fresh("k_"));
                    self.line("{");
                    self.indent += 1;
                    self.line(&format!("V {} = {}, {} = {};", ta, a, tz, z));
                    self.line(&format!(
                        "if ({}.t != T::Int || {}.t != T::Int) panic(\"a range needs whole numbers, not \" + type_name({}) + \" and \" + type_name({}));",
                        ta, tz, ta, tz
                    ));
                    let op = if *inclusive { "<=" } else { "<" };
                    self.line(&format!("for (int64_t {k} = {ta}.i; {k} {op} {tz}.i; {k}++) {{"));
                    self.indent += 1;
                    self.push_scope();
                    let v = self.declare(&f.variables[0]);
                    self.line(&format!("V {} = n({});", v, k));
                    self.body(&f.body, false)?;
                    self.pop_scope();
                    self.indent -= 1;
                    self.line("}");
                    self.indent -= 1;
                    self.line("}");
                } else {
                    let it = self.expr(&f.iterable.value)?;
                    let x = self.fresh("x_");
                    self.line(&format!("for (V {} : iter({})) {{", x, it));
                    self.indent += 1;
                    self.push_scope();
                    let v = self.declare(&f.variables[0]);
                    self.line(&format!("V {} = {};", v, x));
                    self.body(&f.body, false)?;
                    self.pop_scope();
                    self.indent -= 1;
                    self.line("}");
                }
                if tail {
                    self.line("return nil();");
                }
            }
            Stmt::Break(_) => self.line("break;"),
            Stmt::Continue(_) => self.line("continue;"),
            Stmt::Wait(w) => {
                let ms = self.expr(&w.value.millis.value)?;
                self.line(&format!("wait(({}).i);", ms));
                if tail {
                    self.line("return nil();");
                }
            }
            Stmt::Throw(t) => {
                let v = self.expr(&t.value.value.value)?;
                self.line(&format!("throw Thrown{{{}}};", v));
            }
            Stmt::TryCatch(t) => {
                let t = &t.value;
                if t.finally_block.is_some() {
                    return Err(not_yet("`finally`"));
                }
                let e = self.fresh("e_");
                self.line("try {");
                self.indent += 1;
                self.block(&t.try_block, tail)?;
                self.indent -= 1;
                self.line(&format!("}} catch (Thrown& {}) {{", e));
                self.indent += 1;
                self.push_scope();
                match &t.catch_pattern {
                    Some(Pattern::Binding(name)) => {
                        let v = self.declare(name);
                        self.line(&format!("V {} = {}.value;", v, e));
                    }
                    None | Some(Pattern::Wildcard) => self.line(&format!("(void){};", e)),
                    Some(_) => return Err(not_yet("a `catch` that picks a type")),
                }
                self.body(&t.catch_block, tail)?;
                self.pop_scope();
                self.indent -= 1;
                self.line("}");
            }
            Stmt::BcAssert(a) => {
                let a = &a.value;
                let c = self.expr(&a.condition.value)?;
                self.line(&format!("if (!truthy({})) panic({});", c, cpp_str(&a.message)));
                if tail {
                    self.line("return nil();");
                }
            }
            Stmt::Match(m) => {
                let m = &m.value;
                self.emit_match(&m.value.value, &m.arms, tail)?;
            }
            Stmt::Expect(_) => return Err(not_yet("`expect` outside a spec")),
            Stmt::Todo(t) => {
                let m = t.value.message.clone().unwrap_or_else(|| "not written yet".into());
                self.line(&format!("panic({});", cpp_str(&format!("todo: {}", m))));
            }
            Stmt::Question(_) => return Err(not_yet("`?` questions")),
            Stmt::Bench(_) => return Err(not_yet("`bench`")),
            Stmt::Parallel(_) => return Err(not_yet("`parallel`")),
            Stmt::Seal(s) => {
                let v = self.expr(&s.value.value.value)?;
                self.line(&format!("seal({});", v));
                if tail {
                    self.line("return nil();");
                }
            }
            Stmt::LetDestruct(_) => return Err(not_yet("taking a value apart with `let {…}` / `let […]`")),
            Stmt::OnlyGuard(g) => {
                let g = &g.value;
                let c = self.expr(&g.condition.value)?;
                self.line(&format!("if (truthy({})) {{", c));
                self.indent += 1;
                self.block(&g.body, tail)?;
                self.indent -= 1;
                self.line("}");
                if tail {
                    self.line("return nil();");
                }
            }
            Stmt::UnsafeBlock(u) => {
                self.line("{");
                self.indent += 1;
                self.block(&u.value.body, tail)?;
                self.indent -= 1;
                self.line("}");
            }
        }
        Ok(())
    }

    fn emit_match(&mut self, value: &Expr, arms: &[MatchArm], tail: bool) -> Result<()> {
        let v = self.expr(value)?;
        let m = self.fresh("m_");
        self.line("{");
        self.indent += 1;
        self.line(&format!("V {} = {};", m, v));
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
                let d = self.declare(name);
                self.line(&format!("V {} = {};", d, expr));
            }
            self.body(&arm.body, tail)?;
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
                self.line(&format!("    no_match({});", m));
            }
            self.line("}");
        }
        self.indent -= 1;
        self.line("}");
        if tail && arms.is_empty() {
            self.line("return nil();");
        }
        Ok(())
    }

    fn pattern(&mut self, p: &Pattern, m: &str) -> (String, Vec<(String, String)>) {
        match p {
            Pattern::Wildcard => ("true".into(), vec![]),
            Pattern::Binding(name) => {
                if name == "nil" || name == "none" || name == "None" {
                    return (format!("{}.nil()", m), vec![]);
                }
                if let Some((_, fields)) = self.variants.get(name) {
                    if fields.is_empty() {
                        return (format!("tag_is({}, {})", m, cpp_str(name)), vec![]);
                    }
                }
                ("true".into(), vec![(name.clone(), m.to_string())])
            }
            Pattern::Literal(l) => {
                let lit = self.expr(&Expr::Literal(Node::new(l.clone(), crate::error::SourceSpan::new(0, 0)))).unwrap_or_else(|_| "nil()".into());
                (format!("eq({}, {})", m, lit), vec![])
            }
            Pattern::OnlyType(t) => (format!("is_type({}, {})", m, cpp_str(t)), vec![]),
            Pattern::EnumVariant { name, bindings } => {
                let bind_each = |vals: Vec<String>| -> Vec<(String, String)> {
                    bindings.iter().zip(vals).filter(|(b, _)| b.as_str() != "_").map(|(b, v)| (b.clone(), v)).collect()
                };
                match name.as_str() {
                    "ok" | "Ok" => (format!("is_ok({})", m), bind_each(vec![format!("res_value({})", m)])),
                    "err" | "Err" => (format!("is_err({})", m), bind_each(vec![format!("res_value({})", m)])),
                    "some" | "Some" => (format!("!{}.nil()", m), bind_each(vec![m.to_string()])),
                    "none" | "None" | "nil" => (format!("{}.nil()", m), vec![]),
                    _ => {
                        let vals = (0..bindings.len()).map(|k| format!("variant_field({}, {})", m, k)).collect();
                        (format!("tag_is({}, {})", m, cpp_str(name)), bind_each(vals))
                    }
                }
            }
        }
    }

    /// What `name = …` writes to.
    fn place(&self, name: &str) -> Result<String> {
        if let Some(l) = self.local(name) {
            if self.captured.last().is_some_and(|c| c.contains(name)) {
                return Err(not_yet(&format!("a lambda that changes `{}`, a value outside it", name)));
            }
            return Ok(l);
        }
        if self.globals.contains(name) {
            return Ok(format!("g_{}", ident(name)));
        }
        Err(CompileError::new(format!("`{}` isn't defined", name)))
    }

    /// The values of a call, as a `std::vector<V>` (`...xs` spreads a list).
    fn args(&mut self, args: &[Node<Expr>]) -> Result<String> {
        if args.iter().any(|a| matches!(a.value, Expr::Spread(_))) {
            let t = self.fresh("v_");
            let mut parts = vec![format!("std::vector<V> {};", t)];
            for x in args {
                match &x.value {
                    Expr::Spread(inner) => {
                        let v = self.expr(&inner.value)?;
                        parts.push(format!("for (auto& x_ : iter({})) {}.push_back(x_);", v, t));
                    }
                    other => {
                        let v = self.expr(other)?;
                        parts.push(format!("{}.push_back({});", t, v));
                    }
                }
            }
            return Ok(format!("[&]() {{ {} return {}; }}()", parts.join(" "), t));
        }
        let xs: Result<Vec<String>> = args.iter().map(|a| self.expr(&a.value)).collect();
        Ok(format!("std::vector<V>{{{}}}", xs?.join(", ")))
    }

    /// An expression that runs statements: a C++ lambda called at once.
    fn inline_block(&mut self, b: &Block) -> Result<String> {
        if has_return(b) {
            return Err(not_yet("`return` inside a block used as a value"));
        }
        let saved_out = std::mem::take(&mut self.out);
        let saved_indent = self.indent;
        self.indent = 0;
        self.line("[&]() -> V {");
        self.indent += 1;
        self.block(b, true)?;
        self.indent -= 1;
        self.out.push('}');
        let code = std::mem::replace(&mut self.out, saved_out);
        self.indent = saved_indent;
        Ok(format!("{}()", code.trim_end()))
    }

    fn expr(&mut self, e: &Expr) -> Result<String> {
        Ok(match e {
            Expr::Literal(l) => match &l.value {
                Literal::Int(n) => format!("n(INT64_C({}))", n),
                Literal::Float(f) => float_lit(*f),
                Literal::Bool(x) => format!("b({})", x),
                Literal::String(t) => format!("V::str({})", cpp_str(t)),
                Literal::Char(c) => format!("V::str({})", cpp_str(&c.to_string())),
                Literal::Nil => "nil()".into(),
            },
            Expr::Identifier(name) => {
                if let Some(l) = self.local(name) {
                    l
                } else if (name == "this" || name == "self") && self.class_fields.is_some() {
                    "l_this".into()
                } else if self.is_field(name) {
                    format!("get_field(l_this, {})", cpp_str(name))
                } else if name == "nil" {
                    "nil()".into()
                } else if self.globals.contains(name) {
                    format!("g_{}", ident(name))
                } else if let Some(&n) = self.fns.get(name) {
                    let ps: Vec<String> = (0..n).map(|k| format!("arg(a, {})", k)).collect();
                    format!("V::fun([](std::vector<V>& a) -> V {{ (void)a; return f_{}({}); }})", ident(name), ps.join(", "))
                } else if let Some((_, fields)) = self.variants.get(name) {
                    if fields.is_empty() {
                        format!("e_{}()", ident(name))
                    } else {
                        let ps: Vec<String> = (0..fields.len()).map(|k| format!("arg(a, {})", k)).collect();
                        format!("V::fun([](std::vector<V>& a) -> V {{ return e_{}({}); }})", ident(name), ps.join(", "))
                    }
                } else if let Some(c) = self.classes.get(name) {
                    let ps: Vec<String> = (0..c.arity).map(|k| format!("arg(a, {})", k)).collect();
                    format!("V::fun([](std::vector<V>& a) -> V {{ (void)a; return new_{}({}); }})", ident(name), ps.join(", "))
                } else if BUILTINS.contains(&name.as_str()) {
                    format!("V::fun([](std::vector<V>& a) -> V {{ return builtin({}, a); }})", cpp_str(name))
                } else {
                    return Err(CompileError::new(format!("`{}` isn't defined", name)));
                }
            }
            Expr::BinaryOp { op, left, right } => {
                let a = self.expr(&left.value)?;
                let c = self.expr(&right.value)?;
                use BinaryOpKind::*;
                let f = match op {
                    Add => Some("add"),
                    Sub => Some("sub"),
                    Mul => Some("mul"),
                    Div => Some("div"),
                    Mod => Some("rem"),
                    Eq => Some("eqv"),
                    Ne => Some("nev"),
                    Lt => Some("lt"),
                    Gt => Some("gt"),
                    Le => Some("le"),
                    Ge => Some("ge"),
                    _ => None,
                };
                if let Some(f) = f {
                    return Ok(self.in_order(f, vec![a, c]));
                }
                match op {
                    And => format!("b(truthy({}) && truthy({}))", a, c),
                    Or => format!("b(truthy({}) || truthy({}))", a, c),
                    Coalesce => {
                        let t = self.fresh("t_");
                        format!("[&]() -> V {{ V {t} = {a}; return {t}.nil() ? {c} : {t}; }}()")
                    }
                    #[allow(unreachable_patterns)]
                    _ => return Err(not_yet("that operator")),
                }
            }
            Expr::UnaryOp { op, operand } => {
                let v = self.expr(&operand.value)?;
                match op {
                    UnaryOpKind::Neg => format!("neg({})", v),
                    UnaryOpKind::Not => format!("not_({})", v),
                }
            }
            Expr::Call { callee, args } => self.call(&callee.value, args)?,
            Expr::MethodCall { object, method, args } => {
                if let Expr::Identifier(m) = &object.value {
                    if MODULES.contains(&m.as_str()) && self.local(m).is_none() && !self.globals.contains(m) {
                        check_supported(m, method)?;
                        let a = self.args(args)?;
                        return Ok(format!("module({}, {}, {})", cpp_str(m), cpp_str(method), a));
                    }
                    if self.local(m).is_none() && !self.globals.contains(m) && !self.is_field(m) {
                        if let Some(c) = self.classes.get(m) {
                            if method == "new" {
                                let n = c.arity;
                                return self.fixed_call(&format!("new_{}", ident(m)), None, args, n);
                            }
                            if let Some(&n) = c.methods.get(method) {
                                return self.fixed_call(&format!("m_{}_{}", ident(m), ident(method)), Some("nil()".into()), args, n);
                            }
                        }
                        if !self.fns.contains_key(m) && !self.variants.contains_key(m) && m != "this" && m != "self" {
                            return Err(not_yet(&format!("the `{}` module", m)));
                        }
                    }
                }
                let o = self.expr(&object.value)?;
                let a = self.args(args)?;
                format!("call_method({}, {}, {})", o, cpp_str(method), a)
            }
            Expr::IfThenElse { condition, then_expr, else_expr } => {
                let c = self.expr(&condition.value)?;
                let a = self.value_of(&then_expr.value)?;
                let z = match else_expr {
                    Some(x) => self.value_of(&x.value)?,
                    None => "nil()".into(),
                };
                format!("(truthy({}) ? ({}) : ({}))", c, a, z)
            }
            Expr::Lambda { params, body } => self.lambda(params, &body.value)?,
            Expr::Block(b) => self.inline_block(b)?,
            Expr::Array(items) => {
                if items.iter().any(|x| matches!(x.value, Expr::Spread(_))) {
                    let t = self.fresh("l_");
                    let mut parts = vec![format!("List {};", t)];
                    for x in items {
                        match &x.value {
                            Expr::Spread(inner) => {
                                let v = self.expr(&inner.value)?;
                                parts.push(format!("for (auto& v_ : iter({})) {}.push_back(v_);", v, t));
                            }
                            other => {
                                let v = self.expr(other)?;
                                parts.push(format!("{}.push_back({});", t, v));
                            }
                        }
                    }
                    format!("[&]() -> V {{ {} return V::list(std::move({})); }}()", parts.join(" "), t)
                } else {
                    let xs: Result<Vec<String>> = items.iter().map(|x| self.expr(&x.value)).collect();
                    format!("V::list(List{{{}}})", xs?.join(", "))
                }
            }
            Expr::Record(fields) => {
                let mut parts = Vec::new();
                for (k, v) in fields {
                    let v = self.expr(&v.value)?;
                    parts.push(format!("{{{}, {}}}", cpp_str(k), v));
                }
                format!("V::rec(Rec{{{}}})", parts.join(", "))
            }
            Expr::Index { target, index } => {
                let t = self.expr(&target.value)?;
                let i = self.expr(&index.value)?;
                format!("at({}, {})", t, i)
            }
            Expr::MemberAccess { target, field } => {
                if let Expr::Identifier(m) = &target.value {
                    if MODULES.contains(&m.as_str()) && self.local(m).is_none() && !self.globals.contains(m) {
                        check_supported(m, field)?;
                        return Ok(format!("module_value({}, {})", cpp_str(m), cpp_str(field)));
                    }
                }
                let t = self.expr(&target.value)?;
                format!("get_field({}, {})", t, cpp_str(field))
            }
            Expr::Range { start, end, inclusive } => {
                let a = self.expr(&start.value)?;
                let z = self.expr(&end.value)?;
                format!("range({}, {}, {})", a, z, inclusive)
            }
            Expr::Is { value, type_name } => {
                let v = self.expr(&value.value)?;
                format!("b(is_type({}, {}))", v, cpp_str(type_name))
            }
            Expr::BcAnnotation { expr, .. } => self.expr(&expr.value)?,
            Expr::Spread(_) => return Err(not_yet("`...` here")),
            Expr::Tuple(_) => return Err(not_yet("tuples")),
            Expr::ErrorPropagate(inner) => format!("propagate({})", self.expr(&inner.value)?),
            Expr::Await(_) => return Err(not_yet("`await`")),
            Expr::MatchExpression { value, arms } => {
                if arms.iter().any(|a| has_return(&a.body)) {
                    return Err(not_yet("`return` inside a `match` used as a value"));
                }
                let saved_out = std::mem::take(&mut self.out);
                let saved_indent = self.indent;
                self.indent = 0;
                self.line("[&]() -> V {");
                self.indent += 1;
                let r = self.emit_match(&value.value, arms, true);
                self.line("return nil();");
                self.indent -= 1;
                self.out.push('}');
                let code = std::mem::replace(&mut self.out, saved_out);
                self.indent = saved_indent;
                r?;
                format!("{}()", code.trim_end())
            }
        })
    }

    /// A branch of an `if` used as a value.
    fn value_of(&mut self, e: &Expr) -> Result<String> {
        match e {
            Expr::Block(b) if b.statements.len() == 1 => match &b.statements[0].value {
                Stmt::Expr(x) => self.expr(&x.value),
                _ => self.inline_block(b),
            },
            other => self.expr(other),
        }
    }

    fn lambda(&mut self, params: &[Param], body: &Expr) -> Result<String> {
        if params.iter().any(|p| p.is_rest) {
            return Err(not_yet("a lambda's `...` parameter"));
        }
        let outside: HashSet<String> = self.scopes.iter().flat_map(|s| s.keys().cloned()).collect();
        let saved_out = std::mem::take(&mut self.out);
        let saved_indent = self.indent;
        let saved_top = self.in_top;
        self.in_top = false;
        self.indent = 0;
        self.captured.push(outside);
        self.push_scope();
        self.line("V::fun([=](std::vector<V>& a) -> V {");
        self.indent += 1;
        self.line("(void)a;");
        for (k, p) in params.iter().enumerate() {
            let v = self.declare(&p.name);
            self.line(&format!("V {} = arg(a, {});", v, k));
        }
        let b = match body {
            Expr::Block(b) => b.clone(),
            other => Block { statements: vec![Node::new(Stmt::Expr(Box::new(Node::new(other.clone(), crate::error::SourceSpan::new(0, 0)))), crate::error::SourceSpan::new(0, 0))] },
        };
        let r = self.function_body(&b);
        self.pop_scope();
        self.captured.pop();
        self.indent -= 1;
        self.out.push_str("})");
        let code = std::mem::replace(&mut self.out, saved_out);
        self.indent = saved_indent;
        self.in_top = saved_top;
        r?;
        Ok(code)
    }

    fn call(&mut self, callee: &Expr, args: &[Node<Expr>]) -> Result<String> {
        if let Expr::Identifier(name) = callee {
            if self.local(name).is_none() && !self.globals.contains(name) && !self.is_field(name) {
                if let Some(&n) = self.fns.get(name) {
                    return self.fixed_call(&format!("f_{}", ident(name)), None, args, n);
                }
                if let Some(rest) = name.strip_prefix("__") {
                    if let Some((m, f)) = rest.split_once('_') {
                        if MODULES.contains(&m) {
                            check_supported(m, f)?;
                            let a = self.args(args)?;
                            return Ok(format!("module({}, {}, {})", cpp_str(m), cpp_str(f), a));
                        }
                        return Err(not_yet(&format!("the `{}` module", m)));
                    }
                    if name == "__spawn" {
                        return Err(not_yet("`spawn` (tasks)"));
                    }
                    if name == "__is_instanceof" && args.len() == 2 {
                        let v = self.expr(&args[0].value)?;
                        let t = self.expr(&args[1].value)?;
                        return Ok(format!("b(is_type({}, show({})))", v, t));
                    }
                }
                if let Some(c) = self.classes.get(name) {
                    let n = c.arity;
                    return self.fixed_call(&format!("new_{}", ident(name)), None, args, n);
                }
                if let Some((_, fields)) = self.variants.get(name) {
                    let n = fields.len();
                    return self.fixed_call(&format!("e_{}", ident(name)), None, args, n);
                }
                match name.as_str() {
                    "ok" | "Ok" | "err" | "Err" => {
                        let v = if args.is_empty() { "nil()".into() } else { self.expr(&args[0].value)? };
                        return Ok(format!("{}({})", name.to_lowercase(), v));
                    }
                    "some" | "Some" if args.len() == 1 => return self.expr(&args[0].value),
                    "not" if args.len() == 1 => return Ok(format!("not_({})", self.expr(&args[0].value)?)),
                    "__array_length" if args.len() == 1 => return Ok(format!("n(length({}))", self.expr(&args[0].value)?)),
                    "__array_get" if args.len() == 2 => {
                        let t = self.expr(&args[0].value)?;
                        let i = self.expr(&args[1].value)?;
                        return Ok(format!("at({}, {})", t, i));
                    }
                    _ => {}
                }
                if BUILTINS.contains(&name.as_str()) {
                    let a = self.args(args)?;
                    return Ok(format!("builtin({}, {})", cpp_str(name), a));
                }
            }
        }
        if let Expr::Identifier(name) = callee {
            if self.local(name).is_none() && !self.globals.contains(name) && !self.is_field(name) && !self.fns.contains_key(name) {
                // Defined on the other targets (the checker knows it), not here.
                return Err(not_yet(&format!("`{}`", name)));
            }
        }
        let f = self.expr(callee)?;
        let a = self.args(args)?;
        Ok(format!("call({}, {})", f, a))
    }

    /// A call to a known C++ function that takes `n` values (missing ones are nil).
    fn fixed_call(&mut self, f: &str, this: Option<String>, args: &[Node<Expr>], n: usize) -> Result<String> {
        if args.iter().any(|a| matches!(a.value, Expr::Spread(_))) {
            let vec = self.args(args)?;
            let mut xs: Vec<String> = this.into_iter().collect();
            xs.extend((0..n).map(|k| format!("arg(a_, {})", k)));
            return Ok(format!("[&]() -> V {{ std::vector<V> a_ = {}; return {}({}); }}()", vec, f, xs.join(", ")));
        }
        if args.len() > n {
            return Err(CompileError::new(format!("`{}` takes {} values, not {}", f.trim_start_matches(|c| c != '_').trim_start_matches('_'), n, args.len())));
        }
        let mut xs: Vec<String> = this.into_iter().collect();
        for a in args {
            xs.push(self.expr(&a.value)?);
        }
        for _ in args.len()..n {
            xs.push("nil()".into());
        }
        Ok(self.in_order(f, xs))
    }

    /// `f(a, b, ...)` with its values worked out left to right, as Elysium
    /// says. C++ leaves the order open (GCC, which the ESP32 uses, goes right
    /// to left), so when more than one value calls something, each goes into
    /// a temporary first, in order.
    fn in_order(&mut self, f: &str, parts: Vec<String>) -> String {
        if parts.iter().filter(|p| p.contains('(')).count() < 2 {
            return format!("{}({})", f, parts.join(", "));
        }
        let names: Vec<String> = parts.iter().map(|_| self.fresh("o_")).collect();
        let lets: String = names.iter().zip(&parts).map(|(n, p)| format!("V {} = {}; ", n, p)).collect();
        format!("[&]() -> V {{ {}return {}({}); }}()", lets, f, names.join(", "))
    }
}

/// The C++ function for a method (a getter and a setter can share a name).
fn method_fn(class: &str, m: &Function) -> String {
    let kind = if m.is_getter {
        "get_"
    } else if m.is_setter {
        "set_"
    } else {
        ""
    };
    format!("m_{}_{}{}", ident(class), kind, ident(&m.name))
}

fn ends_in_return(b: &Block) -> bool {
    matches!(b.statements.last().map(|s| &s.value), Some(Stmt::Return(_)) | Some(Stmt::Throw(_)))
}

fn has_return(b: &Block) -> bool {
    format!("{:?}", b).contains("Return(")
}
