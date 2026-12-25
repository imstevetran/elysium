//! `elysium port-py` and porting Python packages: a Python module becomes an
//! Elysium module, and its pytest tests become `spec` blocks, so the port
//! runs (and passes its own tests) on every target with no edits by hand.
//!
//! The port works on the parsed program (rustpython-parser), not its text.
//! Every value is `Any`, as in Python, and where Elysium and Python mean
//! different things (truthiness, `+` on lists, `//` and `%`, negative
//! indexes, slices, dicts with any key, `str()` and `repr()`, classes,
//! exceptions, `re`) the port calls the `py` module, which gives Python's
//! meaning on every target. Something the port can't carry over exactly
//! stops it, with the file and line, instead of writing code that's wrong.
//!
//! Calls the port can resolve (to a function of the module, a builtin, or
//! `re`) are direct, with keyword arguments and defaults put in place. Any
//! other call goes through `py.call(f, args, kwargs)`: a Python function as
//! a value is a lambda `(args, kwargs) -> ...` that sorts its arguments out
//! itself, so keywords and defaults work there too.

use crate::error::{CompileError, Result};
use rustpython_parser::ast::{self, Constant, Expr, Ranged, Stmt};
use std::collections::{BTreeSet, HashMap, HashSet};
use std::fmt::Write as _;
use std::path::{Path, PathBuf};

/// A parameter of a function: its name and its default (ported), and
/// whether it's `*args` or `**kwargs`.
#[derive(Clone, Debug)]
struct Param {
    name: String,
    default: Option<String>,
    star: bool,
    kw: bool,
    kw_only: bool,
}

/// What a name at the top of a module is.
#[derive(Clone, Debug)]
enum Top {
    /// A function, with its parameters.
    Func(Vec<Param>),
    /// A class.
    Class,
    /// A variable.
    Var,
    /// A name taken from another ported module: (module alias, its name there).
    From(String, String),
    /// A module imported whole (`import re`, `from . import util`): its alias.
    Module(String),
}

/// The port of one Python module.
pub struct Module {
    /// The Elysium module's name (its file is `<name>.ely`).
    pub name: String,
    /// Its code.
    pub code: String,
    /// The Python file it came from.
    pub file: PathBuf,
}

/// Python's builtin exception classes, which `py.builtin` makes.
const EXCEPTIONS: &[&str] = &[
    "Exception", "BaseException", "ValueError", "TypeError", "KeyError", "IndexError", "AttributeError", "ZeroDivisionError",
    "RuntimeError", "NotImplementedError", "AssertionError", "LookupError", "ArithmeticError", "OverflowError", "StopIteration",
    "OSError", "IOError", "FileNotFoundError", "UnicodeError", "UnicodeDecodeError", "UnicodeEncodeError", "NameError", "RecursionError",
];

/// Elysium's words and the modules it has without an import, which a
/// Python name can't be.
const RESERVED: &[&str] = &[
    "let", "var", "func", "if", "else", "then", "for", "in", "while", "break", "continue", "return", "match", "case", "try", "catch",
    "finally", "async", "await", "spawn", "throw", "throws", "class", "init", "enum", "component", "state", "bc", "because", "only",
    "unsafe", "weak", "unowned", "typealias", "import", "as", "true", "false", "nil", "do", "render", "extension", "spec", "describe",
    "feat", "it", "expect", "todo", "question", "bench", "bm", "stub", "switch", "private", "lazy", "parallel", "schedule", "wait",
    "worker", "is", "seal", "and", "or", "type", "js", "math", "string", "json", "regex", "exception", "main", "py", "bits", "console",
    "fs", "env", "storage", "image", "input", "ease", "game", "server", "screen", "http", "time", "print", "list", "map", "set", "ok",
    "err", "some", "none", "self", "super", "interface", "needs", "has", "when", "hardware", "probe", "expect", "actual", "struct",
    "protocol", "static", "public", "new", "use", "where", "with", "yield", "assert", "pass", "def", "lambda", "not", "del", "global",
    "nonlocal", "from", "raise", "except", "elif", "Any", "Int", "Float", "String", "Bool", "Result", "theme", "view", "views", "test",
];

/// A Python name as an Elysium name.
fn escape(n: &str) -> String {
    let mut out: String = n.chars().map(|c| if c.is_alphanumeric() || c == '_' { c } else { '_' }).collect();
    if out.starts_with("__") {
        // `__x` is kept for Elysium's own: `py__x`.
        out = format!("py{}", out);
    }
    if RESERVED.contains(&out.as_str()) {
        out.push('_');
    }
    out
}

/// A string as an Elysium string literal.
fn quote(s: &str) -> String {
    let mut out = String::from("\"");
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 || (0x7F..0xA0).contains(&(c as u32)) || crate::epm::review::hidden(c) => {
                let _ = write!(out, "\\u{{{:x}}}", c as u32);
            }
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// `inflection` → `inflection`, `python-slugify` → `pythonSlugify`.
pub fn identifier_for(package: &str) -> String {
    let mut out = String::new();
    let mut upper = false;
    for c in package.chars() {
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
    escape(&out)
}

/// The translator's state for one module.
struct Port<'a> {
    source: &'a str,
    file: String,
    /// The module's names and what each is.
    top: HashMap<String, Top>,
    /// The other ported modules this one imports: alias → their names.
    others: HashMap<String, HashMap<String, Top>>,
    /// Python modules imported by their name: alias → the module (`re`, `math`).
    std: HashMap<String, String>,
    /// The locals of each function being ported, innermost last.
    scopes: Vec<HashSet<String>>,
    /// Names declared `global` in the function being ported.
    globals: Vec<HashSet<String>>,
    /// The class whose methods are being ported, with its base.
    class: Option<(String, String)>,
    /// The name of the exception being handled, for a bare `raise`.
    handling: Vec<String>,
    /// Whether the module has statements to run before its functions (then
    /// every function starts with `ready()`).
    has_setup: bool,
    /// Lines written.
    counter: usize,
    /// Ported tests: whether this is a test file.
    testing: bool,
    /// Whether a comprehension is being ported (its loop variables are its own).
    in_comprehension: bool,
}

type Out<T> = Result<T>;

impl<'a> Port<'a> {
    fn line<R: Ranged + ?Sized>(&self, r: &R) -> usize {
        let at = usize::from(r.range().start());
        self.source[..at.min(self.source.len())].matches('\n').count() + 1
    }

    fn fail<T, R: Ranged + ?Sized>(&self, r: &R, what: &str) -> Out<T> {
        Err(CompileError::new(format!("{}:{}: {} doesn't port to Elysium yet", self.file, self.line(r), what)))
    }

    fn fresh(&mut self, base: &str) -> String {
        self.counter += 1;
        format!("{}{}", base, self.counter)
    }

    fn is_local(&self, n: &str) -> bool {
        let Some(scope) = self.scopes.last() else { return false };
        if self.globals.last().is_some_and(|g| g.contains(n)) {
            return false;
        }
        scope.contains(n) || self.scopes.iter().rev().skip(1).any(|s| s.contains(n))
    }

    // ---------- names ----------

    /// A name read as a value.
    fn name<R: Ranged + ?Sized>(&mut self, n: &str, r: &R) -> Out<String> {
        if self.is_local(n) {
            return Ok(escape(n));
        }
        match self.top.get(n).cloned() {
            Some(Top::Func(params)) => return Ok(self.wrapper(&escape(n), &params, false)),
            Some(Top::Class) | Some(Top::Var) => return Ok(escape(n)),
            Some(Top::From(m, name)) => {
                return Ok(match self.others.get(&m).and_then(|o| o.get(&name)).cloned() {
                    Some(Top::Func(params)) => self.wrapper(&format!("{}.{}", m, escape(&name)), &params, false),
                    _ => format!("{}.{}", m, escape(&name)),
                });
            }
            Some(Top::Module(m)) => return self.fail(r, &format!("the module `{}` used as a value", m)),
            None => {}
        }
        Ok(match n {
            "True" => "true".into(),
            "False" => "false".into(),
            "None" => "nil".into(),
            "str" | "int" | "float" | "bool" | "list" | "dict" | "set" | "tuple" | "object" | "type" | "bytes" | "frozenset" => {
                // As a class (`isinstance(x, str)`): its name; as a function: a wrapper.
                format!("py.builtinType({})", quote(n))
            }
            "len" | "repr" | "abs" | "sorted" | "reversed" | "sum" | "min" | "max" | "chr" | "ord" | "any" | "all" | "callable" => {
                format!("(a: Any, k: Any) -> {{\n    return py.callBuiltin({}, a, k)\n}}", quote(n))
            }
            e if EXCEPTIONS.contains(&e) => format!("py.builtin({})", quote(e)),
            "NotImplemented" => "py.builtin(\"NotImplemented\")".into(),
            "__name__" => quote(&self.file),
            _ => return self.fail(r, &format!("the name `{}` (not defined in the module, or one of Python's that the port doesn't have)", n)),
        })
    }

    /// A function as a value: a lambda that takes (args, kwargs) and calls it.
    fn wrapper(&self, callee: &str, params: &[Param], method: bool) -> String {
        let mut args = Vec::new();
        let named: Vec<String> = params.iter().filter(|p| !p.star && !p.kw).map(|p| quote(&p.name)).collect();
        let mut at = 0;
        for p in params {
            if p.star {
                args.push(format!("py.rest(a, {})", at));
            } else if p.kw {
                args.push(format!("py.restKw(k, [{}])", named.join(", ")));
            } else {
                let place = if p.kw_only { 1_000_000 } else { at };
                args.push(format!(
                    "py.arg(a, k, {}, {}, {}, {})",
                    place,
                    quote(&p.name),
                    p.default.clone().unwrap_or_else(|| "nil".into()),
                    p.default.is_some()
                ));
                if !p.kw_only {
                    at += 1;
                }
            }
        }
        let _ = method;
        format!("(a: Any, k: Any) -> {{\n    return {}({})\n}}", callee, args.join(", "))
    }

    // ---------- expressions ----------

    fn exprs(&mut self, es: &[Expr]) -> Out<Vec<String>> {
        es.iter().map(|e| self.expr(e)).collect()
    }

    /// A list of values, `*xs` spread in.
    fn list(&mut self, es: &[Expr]) -> Out<String> {
        if !es.iter().any(|e| matches!(e, Expr::Starred(_))) {
            return Ok(format!("[{}]", self.exprs(es)?.join(", ")));
        }
        let mut parts = Vec::new();
        for e in es {
            parts.push(match e {
                Expr::Starred(s) => format!("py.list({})", self.expr(&s.value)?),
                e => format!("[{}]", self.expr(e)?),
            });
        }
        Ok(format!("py.concat([{}])", parts.join(", ")))
    }

    /// An expression as a Bool, for `if` and `while`.
    fn test(&mut self, e: &Expr) -> Out<String> {
        Ok(match e {
            Expr::BoolOp(b) => {
                let parts: Vec<String> = b.values.iter().map(|v| self.test(v).map(|t| format!("({})", t))).collect::<Out<_>>()?;
                parts.join(match b.op {
                    ast::BoolOp::And => " && ",
                    ast::BoolOp::Or => " || ",
                })
            }
            Expr::UnaryOp(u) if matches!(u.op, ast::UnaryOp::Not) => format!("!({})", self.test(&u.operand)?),
            Expr::Compare(_) => self.expr(e)?,
            Expr::Constant(c) if matches!(c.value, Constant::Bool(_)) => self.expr(e)?,
            e => format!("py.truthy({})", self.expr(e)?),
        })
    }

    fn expr(&mut self, e: &Expr) -> Out<String> {
        Ok(match e {
            Expr::Constant(c) => self.constant(&c.value, e)?,
            Expr::Name(n) => self.name(n.id.as_str(), e)?,
            Expr::List(l) => self.list(&l.elts)?,
            Expr::Tuple(t) => self.list(&t.elts)?,
            Expr::Set(s) => format!("py.set({})", self.list(&s.elts)?),
            Expr::Dict(d) => {
                let mut pairs = Vec::new();
                let mut spread = Vec::new();
                for (k, v) in d.keys.iter().zip(&d.values) {
                    match k {
                        Some(k) => pairs.push(format!("[{}, {}]", self.expr(k)?, self.expr(v)?)),
                        None => spread.push((pairs.len(), self.expr(v)?)),
                    }
                }
                if spread.is_empty() {
                    format!("py.dict([{}])", pairs.join(", "))
                } else {
                    // `{**a, "k": v}`: merged in order.
                    let mut out = String::from("py.dict(nil)");
                    let mut at = 0;
                    for (before, d) in spread {
                        if before > at {
                            out = format!("py.bitop({}, \"|\", py.dict([{}]))", out, pairs[at..before].join(", "));
                            at = before;
                        }
                        out = format!("py.bitop({}, \"|\", {})", out, d);
                    }
                    if at < pairs.len() {
                        out = format!("py.bitop({}, \"|\", py.dict([{}]))", out, pairs[at..].join(", "));
                    }
                    out
                }
            }
            Expr::BoolOp(b) => {
                let mut values = b.values.iter().rev();
                let mut out = self.expr(values.next().expect("a value"))?;
                for v in values {
                    let left = self.expr(v)?;
                    let f = match b.op {
                        ast::BoolOp::And => "py.andThen",
                        ast::BoolOp::Or => "py.orElse",
                    };
                    out = format!("{}({}, () -> {{\n    return {}\n}})", f, left, out);
                }
                out
            }
            Expr::UnaryOp(u) => {
                let x = self.expr(&u.operand)?;
                match u.op {
                    ast::UnaryOp::Not => format!("!({})", self.test(&u.operand)?),
                    ast::UnaryOp::USub => match &*u.operand {
                        Expr::Constant(_) => format!("py.neg({})", x),
                        _ => format!("py.neg({})", x),
                    },
                    ast::UnaryOp::UAdd => x,
                    ast::UnaryOp::Invert => format!("bits.not(py.whole({}))", x),
                }
            }
            Expr::BinOp(b) => {
                let l = self.expr(&b.left)?;
                let r = self.expr(&b.right)?;
                self.binop(&b.op, l, r)
            }
            Expr::Compare(c) => {
                let mut parts = Vec::new();
                let mut left = self.expr(&c.left)?;
                for (op, right) in c.ops.iter().zip(&c.comparators) {
                    let r = self.expr(right)?;
                    parts.push(match op {
                        ast::CmpOp::Eq => format!("py.eq({}, {})", left, r),
                        ast::CmpOp::NotEq => format!("!py.eq({}, {})", left, r),
                        ast::CmpOp::Lt => format!("py.lt({}, {})", left, r),
                        ast::CmpOp::Gt => format!("py.lt({}, {})", r, left),
                        ast::CmpOp::LtE => format!("!py.lt({}, {})", r, left),
                        ast::CmpOp::GtE => format!("!py.lt({}, {})", left, r),
                        ast::CmpOp::Is => format!("py.same({}, {})", left, r),
                        ast::CmpOp::IsNot => format!("!py.same({}, {})", left, r),
                        ast::CmpOp::In => format!("py.contains({}, {})", r, left),
                        ast::CmpOp::NotIn => format!("!py.contains({}, {})", r, left),
                    });
                    left = r;
                }
                if parts.len() == 1 {
                    parts.pop().expect("one")
                } else {
                    format!("({})", parts.iter().map(|p| format!("({})", p)).collect::<Vec<_>>().join(" && "))
                }
            }
            Expr::IfExp(i) => format!("(if {} {{ {} }} else {{ {} }})", self.test(&i.test)?, self.expr(&i.body)?, self.expr(&i.orelse)?),
            Expr::Attribute(a) => self.attribute(a)?,
            Expr::Subscript(s) => {
                let v = self.expr(&s.value)?;
                match &*s.slice {
                    Expr::Slice(sl) => {
                        let part = |p: &Option<Box<Expr>>, me: &mut Self| -> Out<String> {
                            Ok(match p {
                                Some(x) => me.expr(x)?,
                                None => "nil".into(),
                            })
                        };
                        let lo = part(&sl.lower, self)?;
                        let hi = part(&sl.upper, self)?;
                        let step = part(&sl.step, self)?;
                        format!("py.slice({}, {}, {}, {})", v, lo, hi, step)
                    }
                    i => format!("py.getitem({}, {})", v, self.expr(i)?),
                }
            }
            Expr::Call(c) => self.call(c, e)?,
            Expr::Lambda(l) => {
                let params = self.params(&l.args)?;
                self.scopes.push(params.iter().map(|p| p.name.clone()).collect());
                self.globals.push(HashSet::new());
                let body = self.expr(&l.body);
                self.scopes.pop();
                self.globals.pop();
                let body = body?;
                let mut s = String::from("(a: Any, k: Any) -> {\n");
                s += &self.unpack_params(&params, 1);
                let _ = writeln!(s, "    return {}\n}}", body);
                s
            }
            Expr::JoinedStr(j) => {
                let mut parts = Vec::new();
                for v in &j.values {
                    parts.push(match v {
                        Expr::Constant(c) => match &c.value {
                            Constant::Str(s) => quote(s),
                            _ => return self.fail(v, "this f-string part"),
                        },
                        Expr::FormattedValue(f) => self.formatted(f)?,
                        v => self.expr(v)?,
                    });
                }
                if parts.is_empty() {
                    "\"\"".into()
                } else if parts.len() == 1 && !parts[0].starts_with('"') {
                    format!("({} + \"\")", parts[0])
                } else {
                    format!("({})", parts.join(" + "))
                }
            }
            Expr::FormattedValue(f) => self.formatted(f)?,
            Expr::ListComp(c) => self.comprehension("list", &c.generators, |me| Ok(vec![me.expr(&c.elt)?]))?,
            Expr::GeneratorExp(c) => self.comprehension("list", &c.generators, |me| Ok(vec![me.expr(&c.elt)?]))?,
            Expr::SetComp(c) => self.comprehension("set", &c.generators, |me| Ok(vec![me.expr(&c.elt)?]))?,
            Expr::DictComp(c) => self.comprehension("dict", &c.generators, |me| Ok(vec![me.expr(&c.key)?, me.expr(&c.value)?]))?,
            Expr::Starred(_) => return self.fail(e, "`*` here"),
            Expr::NamedExpr(_) => return self.fail(e, "`:=`"),
            Expr::Await(_) => return self.fail(e, "`await`"),
            Expr::Yield(_) | Expr::YieldFrom(_) => return self.fail(e, "a generator (`yield`)"),
            Expr::Slice(_) => return self.fail(e, "a slice here"),
        })
    }

    fn formatted(&mut self, f: &ast::ExprFormattedValue) -> Out<String> {
        let v = self.expr(&f.value)?;
        let v = match f.conversion {
            ast::ConversionFlag::Repr => format!("py.repr({})", v),
            ast::ConversionFlag::Str => format!("py.str({})", v),
            ast::ConversionFlag::Ascii => format!("py.repr({})", v),
            ast::ConversionFlag::None => v,
        };
        Ok(match &f.format_spec {
            None => format!("py.str({})", v),
            Some(spec) => {
                let s = self.expr(spec)?;
                format!("py.formatValue({}, {})", v, s)
            }
        })
    }

    fn binop(&self, op: &ast::Operator, l: String, r: String) -> String {
        match op {
            ast::Operator::Add => format!("py.add({}, {})", l, r),
            ast::Operator::Sub => format!("py.sub2({}, {})", l, r),
            ast::Operator::Mult => format!("py.mul({}, {})", l, r),
            ast::Operator::Div => format!("py.div({}, {})", l, r),
            ast::Operator::FloorDiv => format!("py.floordiv({}, {})", l, r),
            ast::Operator::Mod => format!("py.mod({}, {})", l, r),
            ast::Operator::Pow => format!("py.pow({}, {})", l, r),
            ast::Operator::BitOr => format!("py.bitop({}, \"|\", {})", l, r),
            ast::Operator::BitAnd => format!("py.bitop({}, \"&\", {})", l, r),
            ast::Operator::BitXor => format!("py.bitop({}, \"^\", {})", l, r),
            ast::Operator::LShift => format!("py.bitop({}, \"<<\", {})", l, r),
            ast::Operator::RShift => format!("py.bitop({}, \">>\", {})", l, r),
            ast::Operator::MatMult => format!("py.mul({}, {})", l, r),
        }
    }

    fn constant(&mut self, c: &Constant, at: &Expr) -> Out<String> {
        Ok(match c {
            Constant::None => "nil".into(),
            Constant::Bool(b) => b.to_string(),
            Constant::Str(s) => quote(s),
            Constant::Int(i) => {
                let text = i.to_string();
                match text.parse::<i64>() {
                    Ok(n) if n.unsigned_abs() < (1u64 << 53) => text,
                    _ => return self.fail(at, &format!("the whole number {} (too big for every target)", text)),
                }
            }
            Constant::Float(f) => {
                if f.is_infinite() {
                    "(1.0 / 0.0)".into()
                } else {
                    let t = format!("{:?}", f);
                    if t.contains('.') || t.contains('e') { t } else { format!("{}.0", t) }
                }
            }
            Constant::Tuple(items) => {
                let parts: Vec<String> = items.iter().map(|x| self.constant(x, at)).collect::<Out<_>>()?;
                format!("[{}]", parts.join(", "))
            }
            Constant::Bytes(_) => return self.fail(at, "bytes (b\"...\")"),
            Constant::Complex { .. } => return self.fail(at, "a complex number"),
            Constant::Ellipsis => "nil".into(),
        })
    }

    /// A comprehension as a lambda run at once: a loop that fills a list, set or dict.
    fn comprehension(&mut self, kind: &str, gens: &[ast::Comprehension], elt: impl FnOnce(&mut Self) -> Out<Vec<String>>) -> Out<String> {
        let mut scope = HashSet::new();
        for g in gens {
            targets(&g.target, &mut scope);
        }
        self.scopes.push(scope);
        let was = std::mem::replace(&mut self.in_comprehension, true);
        let result = (|| {
            let out = self.fresh("out");
            let mut s = String::from("js.invoke(() -> {\n");
            let _ = writeln!(s, "    let {}: Any = {}", out, match kind {
                "dict" => "py.dict(nil)",
                "set" => "py.set(nil)",
                _ => "[]",
            });
            let mut depth = 1;
            for g in gens {
                if g.is_async {
                    return self.fail(&g.iter, "`async for`");
                }
                let iter = self.expr(&g.iter)?;
                let ind = "    ".repeat(depth);
                let (var, unpack) = self.loop_target(&g.target, depth + 1)?;
                let _ = writeln!(s, "{}for {} in py.iter({}) {{", ind, var, iter);
                s += &unpack;
                depth += 1;
                for cond in &g.ifs {
                    let t = self.test(cond)?;
                    let _ = writeln!(s, "{}if {} {{", "    ".repeat(depth), t);
                    depth += 1;
                }
            }
            let parts = elt(self)?;
            let ind = "    ".repeat(depth);
            match kind {
                "dict" => {
                    let _ = writeln!(s, "{}py.setitem({}, {}, {})", ind, out, parts[0], parts[1]);
                }
                "set" => {
                    let _ = writeln!(s, "{}py.method({}, \"add\", [{}], nil)", ind, out, parts[0]);
                }
                _ => {
                    let _ = writeln!(s, "{}js.method({}, \"push\", [{}])", ind, out, parts[0]);
                }
            }
            while depth > 1 {
                depth -= 1;
                let _ = writeln!(s, "{}}}", "    ".repeat(depth));
            }
            let _ = write!(s, "    return {}\n}}, [])", out);
            Ok(s)
        })();
        self.in_comprehension = was;
        self.scopes.pop();
        result
    }

    /// A `for` target: the loop variable, and the lines that unpack it.
    fn loop_target(&mut self, t: &Expr, depth: usize) -> Out<(String, String)> {
        match t {
            Expr::Name(n) => {
                if self.is_local(n.id.as_str()) && !self.comprehension_var(n.id.as_str()) {
                    let v = self.fresh("item");
                    Ok((v.clone(), format!("{}{} = {}\n", "    ".repeat(depth), escape(n.id.as_str()), v)))
                } else {
                    Ok((escape(n.id.as_str()), String::new()))
                }
            }
            Expr::Tuple(_) | Expr::List(_) => {
                let v = self.fresh("item");
                let mut s = String::new();
                self.unpack(t, &v, depth, &mut s, true)?;
                Ok((v, s))
            }
            t => self.fail(t, "this loop target"),
        }
    }

    /// Whether a name is a comprehension's own variable (it's declared by its `for`).
    fn comprehension_var(&self, n: &str) -> bool {
        self.scopes.len() > 1 && self.scopes.last().is_some_and(|s| s.contains(n)) && self.in_comprehension
    }

    /// Unpack a value into names: `a, (b, c) = v`.
    fn unpack(&mut self, t: &Expr, value: &str, depth: usize, s: &mut String, declare: bool) -> Out<()> {
        let ind = "    ".repeat(depth);
        match t {
            Expr::Tuple(tt) => self.unpack_items(&tt.elts, value, depth, s, declare),
            Expr::List(l) => self.unpack_items(&l.elts, value, depth, s, declare),
            Expr::Name(n) => {
                let name = escape(n.id.as_str());
                let _ = writeln!(s, "{}{}{} = {}", ind, if declare && self.in_comprehension { "let " } else { "" }, name, value);
                Ok(())
            }
            other => {
                let line = self.assign_to(other, value.to_string())?;
                let _ = writeln!(s, "{}{}", ind, line);
                Ok(())
            }
        }
    }

    fn unpack_items(&mut self, items: &[Expr], value: &str, depth: usize, s: &mut String, declare: bool) -> Out<()> {
        let ind = "    ".repeat(depth);
        let all = self.fresh("parts");
        let _ = writeln!(s, "{}let {}: Any = py.list({})", ind, all, value);
        let star = items.iter().position(|e| matches!(e, Expr::Starred(_)));
        if star.is_none() {
            let _ = writeln!(s, "{}py.expectLength({}, {})", ind, all, items.len());
        }
        for (i, item) in items.iter().enumerate() {
            match (item, star) {
                (Expr::Starred(st), _) => {
                    let after = items.len() - i - 1;
                    let v = format!("py.slice({}, {}, {}, nil)", all, i, if after == 0 { "nil".into() } else { format!("-{}", after) });
                    self.unpack(&st.value, &v, depth, s, declare)?;
                }
                (item, Some(at)) if i > at => {
                    let v = format!("py.getitem({}, -{})", all, items.len() - i);
                    self.unpack(item, &v, depth, s, declare)?;
                }
                (item, _) => {
                    let v = format!("py.getitem({}, {})", all, i);
                    self.unpack(item, &v, depth, s, declare)?;
                }
            }
        }
        Ok(())
    }

    /// `target = value` for an attribute or an item.
    fn assign_to(&mut self, t: &Expr, value: String) -> Out<String> {
        Ok(match t {
            Expr::Name(n) => format!("{} = {}", escape(n.id.as_str()), value),
            Expr::Attribute(a) => format!("py.setattr({}, {}, {})", self.expr(&a.value)?, quote(a.attr.as_str()), value),
            Expr::Subscript(s) => match &*s.slice {
                Expr::Slice(_) => return self.fail(t, "assigning to a slice"),
                i => format!("py.setitem({}, {}, {})", self.expr(&s.value)?, self.expr(i)?, value),
            },
            t => return self.fail(t, "this assignment target"),
        })
    }

    fn attribute(&mut self, a: &ast::ExprAttribute) -> Out<String> {
        let attr = a.attr.as_str();
        if let Expr::Name(n) = &*a.value {
            let id = n.id.as_str();
            if !self.is_local(id) {
                if let Some(m) = self.std.get(id).cloned() {
                    return self.std_attribute(&m, attr, a);
                }
                if let Some(Top::Module(m)) = self.top.get(id).cloned() {
                    return Ok(match self.others.get(&m).and_then(|o| o.get(attr)).cloned() {
                        Some(Top::Func(params)) => self.wrapper(&format!("{}.{}", m, escape(attr)), &params, false),
                        Some(_) => format!("{}.{}", m, escape(attr)),
                        None => return self.fail(a, &format!("`{}.{}` (the module has no `{}`)", id, attr, attr)),
                    });
                }
            }
        }
        let v = self.expr(&a.value)?;
        Ok(format!("py.getattr({}, {})", v, quote(attr)))
    }

    /// `re.IGNORECASE`, `math.pi`, `string.ascii_lowercase`.
    fn std_attribute(&mut self, module: &str, attr: &str, at: &ast::ExprAttribute) -> Out<String> {
        Ok(match (module, attr) {
            ("re", "I" | "IGNORECASE") => "2".into(),
            ("re", "M" | "MULTILINE") => "8".into(),
            ("re", "S" | "DOTALL") => "16".into(),
            ("re", "X" | "VERBOSE") => "64".into(),
            ("re", "U" | "UNICODE" | "A" | "ASCII") => "0".into(),
            ("math", "pi") => "3.141592653589793".into(),
            ("math", "e") => "2.718281828459045".into(),
            ("math", "tau") => "6.283185307179586".into(),
            ("math", "inf") => "(1.0 / 0.0)".into(),
            ("math", "nan") => "(0.0 / 0.0)".into(),
            ("string", "ascii_lowercase") => quote("abcdefghijklmnopqrstuvwxyz"),
            ("string", "ascii_uppercase") => quote("ABCDEFGHIJKLMNOPQRSTUVWXYZ"),
            ("string", "ascii_letters") => quote("abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ"),
            ("string", "digits") => quote("0123456789"),
            ("string", "hexdigits") => quote("0123456789abcdefABCDEF"),
            ("string", "octdigits") => quote("01234567"),
            ("string", "punctuation") => quote("!\"#$%&'()*+,-./:;<=>?@[\\]^_`{|}~"),
            ("string", "whitespace") => quote(" \t\n\r\u{b}\u{c}"),
            ("sys", "maxsize") => "9007199254740991".into(),
            (m, a) if m == "re" || m == "math" => {
                // A function as a value: a wrapper.
                format!("(a: Any, k: Any) -> {{\n    return py.callStd({}, {}, a, k)\n}}", quote(m), quote(a))
            }
            (m, a) => return self.fail(at, &format!("`{}.{}` of Python's `{}` module", m, a, m)),
        })
    }

    /// The arguments of a call in the order of the callee's parameters.
    fn arrange(&mut self, params: &[Param], c: &ast::ExprCall, callee: &str) -> Out<Vec<String>> {
        if c.args.iter().any(|a| matches!(a, Expr::Starred(_))) || c.keywords.iter().any(|k| k.arg.is_none()) {
            // `f(*xs)` or `f(**kw)`: the callee sorts them out.
            return self.fail(c, &format!("`*`/`**` in a call of `{}`", callee));
        }
        let mut out: Vec<Option<String>> = vec![None; params.len()];
        let positional: Vec<usize> = params.iter().enumerate().filter(|(_, p)| !p.star && !p.kw && !p.kw_only).map(|(i, _)| i).collect();
        let star = params.iter().position(|p| p.star);
        let kw = params.iter().position(|p| p.kw);
        let mut extra = Vec::new();
        for (i, a) in c.args.iter().enumerate() {
            let v = self.expr(a)?;
            match positional.get(i) {
                Some(&at) => out[at] = Some(v),
                None if star.is_some() => extra.push(v),
                None => return self.fail(c, &format!("calling `{}` with {} arguments (it takes {})", callee, c.args.len(), positional.len())),
            }
        }
        let mut extra_kw = Vec::new();
        for k in &c.keywords {
            let name = k.arg.as_ref().expect("checked").as_str();
            let v = self.expr(&k.value)?;
            match params.iter().position(|p| p.name == name && !p.star && !p.kw) {
                Some(at) => out[at] = Some(v),
                None if kw.is_some() => extra_kw.push(format!("[{}, {}]", quote(name), v)),
                None => return self.fail(c, &format!("calling `{}` with `{}=` (it has no such parameter)", callee, name)),
            }
        }
        let mut args = Vec::new();
        for (i, p) in params.iter().enumerate() {
            if p.star {
                args.push(format!("[{}]", extra.join(", ")));
            } else if p.kw {
                args.push(format!("py.kwargs([{}])", extra_kw.join(", ")));
            } else {
                args.push(match out[i].take() {
                    Some(v) => v,
                    None => match &p.default {
                        Some(d) => d.clone(),
                        None => return self.fail(c, &format!("calling `{}` without `{}`", callee, p.name)),
                    },
                });
            }
        }
        Ok(args)
    }

    /// Positional arguments as a list, and keywords as a dict (or nil).
    fn dynamic_args(&mut self, c: &ast::ExprCall) -> Out<(String, String)> {
        let args = self.list(&c.args)?;
        if c.keywords.is_empty() {
            return Ok((args, "nil".into()));
        }
        let mut pairs = Vec::new();
        let mut spread = Vec::new();
        for k in &c.keywords {
            let v = self.expr(&k.value)?;
            match &k.arg {
                Some(n) => pairs.push(format!("[{}, {}]", quote(n.as_str()), v)),
                None => spread.push(v),
            }
        }
        let mut kw = format!("py.kwargs([{}])", pairs.join(", "));
        for s in spread {
            kw = format!("py.bitop({}, \"|\", {})", kw, s);
        }
        Ok((args, kw))
    }

    fn call(&mut self, c: &ast::ExprCall, at: &Expr) -> Out<String> {
        match &*c.func {
            Expr::Name(n) if !self.is_local(n.id.as_str()) => {
                let id = n.id.as_str();
                match self.top.get(id).cloned() {
                    Some(Top::Func(params)) => {
                        let args = self.arrange(&params, c, id)?;
                        return Ok(format!("{}({})", escape(id), args.join(", ")));
                    }
                    Some(Top::From(m, name)) => {
                        if let Some(Top::Func(params)) = self.others.get(&m).and_then(|o| o.get(&name)).cloned() {
                            let args = self.arrange(&params, c, id)?;
                            return Ok(format!("{}.{}({})", m, escape(&name), args.join(", ")));
                        }
                        let (args, kw) = self.dynamic_args(c)?;
                        return Ok(format!("py.call({}.{}, {}, {})", m, escape(&name), args, kw));
                    }
                    Some(Top::Class) | Some(Top::Var) => {
                        let (args, kw) = self.dynamic_args(c)?;
                        return Ok(format!("py.call({}, {}, {})", escape(id), args, kw));
                    }
                    Some(Top::Module(_)) => return self.fail(at, "calling a module"),
                    None => {}
                }
                if id == "super" {
                    return self.fail(at, "`super()` outside a method call");
                }
                if let Some(s) = self.builtin_call(id, c)? {
                    return Ok(s);
                }
                let f = self.name(id, at)?;
                let (args, kw) = self.dynamic_args(c)?;
                Ok(format!("py.call({}, {}, {})", f, args, kw))
            }
            Expr::Attribute(a) => {
                let attr = a.attr.as_str();
                // `super().name(...)`
                if let Expr::Call(inner) = &*a.value {
                    if matches!(&*inner.func, Expr::Name(n) if n.id.as_str() == "super") {
                        let Some((_, base)) = self.class.clone() else { return self.fail(at, "`super()` outside a class") };
                        let (args, kw) = self.dynamic_args(c)?;
                        return Ok(format!("py.invokeIn({}, {}, self_, {}, {})", base, quote(attr), args, kw));
                    }
                }
                if let Expr::Name(n) = &*a.value {
                    let id = n.id.as_str();
                    if !self.is_local(id) {
                        if let Some(m) = self.std.get(id).cloned() {
                            return self.std_call(&m, attr, c, at);
                        }
                        if let Some(Top::Module(m)) = self.top.get(id).cloned() {
                            return match self.others.get(&m).and_then(|o| o.get(attr)).cloned() {
                                Some(Top::Func(params)) => {
                                    let args = self.arrange(&params, c, attr)?;
                                    Ok(format!("{}.{}({})", m, escape(attr), args.join(", ")))
                                }
                                Some(_) => {
                                    let (args, kw) = self.dynamic_args(c)?;
                                    Ok(format!("py.call({}.{}, {}, {})", m, escape(attr), args, kw))
                                }
                                None => self.fail(at, &format!("`{}.{}` (the module has no `{}`)", id, attr, attr)),
                            };
                        }
                    }
                    // `str.lower(x)`, `dict.fromkeys(...)`: a builtin type's method.
                    if !self.is_local(id) && !self.top.contains_key(id) && matches!(id, "str" | "list" | "dict" | "set") {
                        let (args, kw) = self.dynamic_args(c)?;
                        return Ok(format!("py.typeMethod({}, {}, {}, {})", quote(id), quote(attr), args, kw));
                    }
                }
                let obj = self.expr(&a.value)?;
                let (args, kw) = self.dynamic_args(c)?;
                Ok(format!("py.method({}, {}, {}, {})", obj, quote(attr), args, kw))
            }
            f => {
                let f = self.expr(f)?;
                let (args, kw) = self.dynamic_args(c)?;
                Ok(format!("py.call({}, {}, {})", f, args, kw))
            }
        }
    }

    /// `re.sub(...)`, `math.floor(...)`.
    fn std_call(&mut self, module: &str, attr: &str, c: &ast::ExprCall, at: &Expr) -> Out<String> {
        let p = |names: &[&str], defaults: &[(&str, &str)]| -> Vec<Param> {
            names
                .iter()
                .map(|n| Param {
                    name: n.to_string(),
                    default: defaults.iter().find(|(d, _)| d == n).map(|(_, v)| v.to_string()),
                    star: false,
                    kw: false,
                    kw_only: false,
                })
                .collect()
        };
        let (func, params) = match (module, attr) {
            ("re", "search") => ("py.search", p(&["pattern", "string", "flags"], &[("flags", "nil")])),
            ("re", "match") => ("py.rematch", p(&["pattern", "string", "flags"], &[("flags", "nil")])),
            ("re", "fullmatch") => ("py.fullmatch", p(&["pattern", "string", "flags"], &[("flags", "nil")])),
            ("re", "findall") => ("py.findall", p(&["pattern", "string", "flags"], &[("flags", "nil")])),
            ("re", "finditer") => ("py.finditer", p(&["pattern", "string", "flags"], &[("flags", "nil")])),
            ("re", "sub") => ("py.sub", p(&["pattern", "repl", "string", "count", "flags"], &[("count", "nil"), ("flags", "nil")])),
            ("re", "split") => ("py.resplit", p(&["pattern", "string", "maxsplit", "flags"], &[("maxsplit", "nil"), ("flags", "nil")])),
            ("re", "compile") => ("py.compile", p(&["pattern", "flags"], &[("flags", "nil")])),
            ("re", "escape") => ("py.escape", p(&["pattern"], &[])),
            ("math", "floor") => ("py.floor", p(&["x"], &[])),
            ("math", "ceil") => ("py.ceil", p(&["x"], &[])),
            ("math", "trunc") => ("py.whole", p(&["x"], &[])),
            ("math", "sqrt") => ("py.sqrt", p(&["x"], &[])),
            ("math", "fabs") => ("py.fabs", p(&["x"], &[])),
            ("math", "isnan") => ("js.isNaN", p(&["x"], &[])),
            ("math", "isinf") => ("py.isinf", p(&["x"], &[])),
            ("math", "log") => ("py.log", p(&["x", "base"], &[("base", "nil")])),
            ("math", "log10") => ("py.log10", p(&["x"], &[])),
            ("math", "exp") => ("py.exp", p(&["x"], &[])),
            ("math", "pow") => ("py.fpow", p(&["x", "y"], &[])),
            ("math", "gcd") => ("py.gcd", p(&["a", "b"], &[])),
            (m, a) => return self.fail(at, &format!("`{}.{}` of Python's `{}` module", m, a, m)),
        };
        let args = self.arrange(&params, c, &format!("{}.{}", module, attr))?;
        Ok(format!("{}({})", func, args.join(", ")))
    }

    /// A call of one of Python's builtin functions, or None when `id` isn't one.
    fn builtin_call(&mut self, id: &str, c: &ast::ExprCall) -> Out<Option<String>> {
        let n = c.args.len();
        let a = |me: &mut Self, i: usize| -> Out<String> {
            match c.args.get(i) {
                Some(e) => me.expr(e),
                None => Ok("nil".into()),
            }
        };
        let kw = |me: &mut Self, name: &str| -> Out<String> {
            match c.keywords.iter().find(|k| k.arg.as_ref().is_some_and(|a| a.as_str() == name)) {
                Some(k) => me.expr(&k.value),
                None => Ok("nil".into()),
            }
        };
        let simple = |me: &mut Self, f: &str| -> Out<Option<String>> { Ok(Some(format!("{}({})", f, a(me, 0)?))) };
        if c.args.iter().any(|x| matches!(x, Expr::Starred(_))) && !matches!(id, "print" | "max" | "min" | "zip") {
            return self.fail(c, &format!("`*` in a call of `{}`", id));
        }
        Ok(match id {
            "len" => simple(self, "py.len")?,
            "repr" => simple(self, "py.repr")?,
            "abs" => simple(self, "py.abs")?,
            "chr" => simple(self, "py.chr")?,
            "ord" => simple(self, "py.ord")?,
            "any" => simple(self, "py.any")?,
            "all" => simple(self, "py.all")?,
            "callable" => Some(format!("(py.kind({}) == \"function\" || py.kind({}) == \"type\")", a(self, 0)?, a(self, 0)?)),
            "str" if n == 0 => Some("\"\"".into()),
            "str" => simple(self, "py.str")?,
            "bool" if n == 0 => Some("false".into()),
            "bool" => simple(self, "py.truthy")?,
            "int" if n == 0 => Some("0".into()),
            "int" => {
                let base = if n > 1 { a(self, 1)? } else { kw(self, "base")? };
                Some(format!("py.int({}, {})", a(self, 0)?, base))
            }
            "float" if n == 0 => Some("0.0".into()),
            "float" => simple(self, "py.float")?,
            "list" | "tuple" => Some(format!("py.list({})", a(self, 0)?)),
            "set" | "frozenset" => Some(format!("py.set({})", a(self, 0)?)),
            "dict" => {
                let base = a(self, 0)?;
                let (_, kws) = self.dynamic_args(&ast::ExprCall { range: c.range, func: c.func.clone(), args: Vec::new(), keywords: c.keywords.clone() })?;
                Some(if kws == "nil" { format!("py.dict({})", base) } else { format!("py.bitop(py.dict({}), \"|\", {})", base, kws) })
            }
            "range" => {
                let args = self.exprs(&c.args)?;
                Some(match args.len() {
                    1 => format!("py.range({}, nil, nil)", args[0]),
                    2 => format!("py.range({}, {}, nil)", args[0], args[1]),
                    _ => format!("py.range({}, {}, {})", args[0], args[1], args[2]),
                })
            }
            "enumerate" => {
                let start = if n > 1 { a(self, 1)? } else { kw(self, "start")? };
                Some(format!("py.enumerate({}, {})", a(self, 0)?, start))
            }
            "zip" => Some(format!("py.zip({})", self.list(&c.args)?)),
            "sorted" => Some(format!("py.sorted({}, {}, {})", a(self, 0)?, kw(self, "key")?, kw(self, "reverse")?)),
            "reversed" => simple(self, "py.reversed")?,
            "sum" => Some(format!("py.sum({}, {})", a(self, 0)?, if n > 1 { a(self, 1)? } else { kw(self, "start")? })),
            "min" | "max" => {
                let items = if n == 1 { a(self, 0)? } else { self.list(&c.args)? };
                let key = kw(self, "key")?;
                let default = c.keywords.iter().find(|k| k.arg.as_ref().is_some_and(|a| a.as_str() == "default"));
                let call = format!("py.extreme({}, {}, {})", items, key, id == "max");
                Some(match default {
                    Some(d) => {
                        let dv = self.expr(&d.value)?;
                        format!("(if py.len({}) == 0 {{ {} }} else {{ {} }})", items, dv, call)
                    }
                    None => call,
                })
            }
            "round" => Some(format!("py.round({}, {})", a(self, 0)?, if n > 1 { a(self, 1)? } else { kw(self, "ndigits")? })),
            "divmod" => Some(format!("[py.floordiv({}, {}), py.mod({}, {})]", a(self, 0)?, a(self, 1)?, a(self, 0)?, a(self, 1)?)),
            "pow" => Some(format!("py.pow({}, {})", a(self, 0)?, a(self, 1)?)),
            "isinstance" => Some(format!("py.isinstance({}, {})", a(self, 0)?, a(self, 1)?)),
            "issubclass" => Some(format!("py.isSubclass({}, {})", a(self, 0)?, a(self, 1)?)),
            "hasattr" => Some(format!("py.hasattr({}, py.str({}))", a(self, 0)?, a(self, 1)?)),
            "getattr" if n == 3 => {
                let (o, name, d) = (a(self, 0)?, a(self, 1)?, a(self, 2)?);
                Some(format!("(if py.hasattr({}, py.str({})) {{ py.getattr({}, py.str({})) }} else {{ {} }})", o, name, o, name, d))
            }
            "getattr" => Some(format!("py.getattr({}, py.str({}))", a(self, 0)?, a(self, 1)?)),
            "setattr" => Some(format!("py.setattr({}, py.str({}), {})", a(self, 0)?, a(self, 1)?, a(self, 2)?)),
            "type" if n == 1 => Some(format!("py.typeOf({})", a(self, 0)?)),
            "iter" => Some(format!("py.list({})", a(self, 0)?)),
            "id" => Some(format!("py.str({})", a(self, 0)?)),
            "hash" => Some(format!("py.repr({})", a(self, 0)?)),
            "format" => Some(format!("py.formatValue({}, {})", a(self, 0)?, if n > 1 { a(self, 1)? } else { "\"\"".into() })),
            "print" => {
                let values = self.list(&c.args)?;
                Some(format!("py.print({}, {}, {})", values, kw(self, "sep")?, kw(self, "end")?))
            }
            e if EXCEPTIONS.contains(&e) => {
                let (args, kw) = self.dynamic_args(c)?;
                Some(format!("py.call(py.builtin({}), {}, {})", quote(e), args, kw))
            }
            "open" | "input" | "eval" | "exec" | "compile" | "globals" | "locals" | "vars" | "__import__" => {
                return self.fail(c, &format!("`{}()`", id));
            }
            _ => None,
        })
    }

    // ---------- statements ----------

    fn block(&mut self, body: &[Stmt], depth: usize) -> Out<String> {
        let mut s = String::new();
        for st in body {
            s += &self.stmt(st, depth)?;
        }
        Ok(s)
    }

    fn stmt(&mut self, st: &Stmt, depth: usize) -> Out<String> {
        let ind = "    ".repeat(depth);
        let mut s = String::new();
        match st {
            Stmt::Expr(e) => {
                if matches!(&*e.value, Expr::Constant(c) if matches!(c.value, Constant::Str(_) | Constant::Ellipsis)) {
                    return Ok(String::new());
                }
                let v = self.expr(&e.value)?;
                let _ = writeln!(s, "{}{}", ind, v);
            }
            Stmt::Pass(_) => {}
            Stmt::Break(_) => {
                let _ = writeln!(s, "{}break", ind);
            }
            Stmt::Continue(_) => {
                let _ = writeln!(s, "{}continue", ind);
            }
            Stmt::Return(r) => {
                let v = match &r.value {
                    Some(v) => self.expr(v)?,
                    None => "nil".into(),
                };
                let _ = writeln!(s, "{}return {}", ind, v);
            }
            Stmt::Assign(a) => {
                let v = self.expr(&a.value)?;
                if a.targets.len() == 1 && matches!(&a.targets[0], Expr::Name(_) | Expr::Attribute(_) | Expr::Subscript(_)) {
                    let line = self.assign_to(&a.targets[0], v)?;
                    let _ = writeln!(s, "{}{}", ind, line);
                } else {
                    let tmp = self.fresh("value");
                    let _ = writeln!(s, "{}let {}: Any = {}", ind, tmp, v);
                    for t in &a.targets {
                        self.unpack(t, &tmp, depth, &mut s, false)?;
                    }
                }
            }
            Stmt::AnnAssign(a) => {
                if let Some(v) = &a.value {
                    let v = self.expr(v)?;
                    let line = self.assign_to(&a.target, v)?;
                    let _ = writeln!(s, "{}{}", ind, line);
                }
            }
            Stmt::AugAssign(a) => {
                let current = self.expr(&a.target)?;
                let r = self.expr(&a.value)?;
                let v = match a.op {
                    ast::Operator::Add => format!("py.iadd({}, {})", current, r),
                    ref op => self.binop(op, current, r),
                };
                let line = self.assign_to(&a.target, v)?;
                let _ = writeln!(s, "{}{}", ind, line);
            }
            Stmt::Delete(d) => {
                for t in &d.targets {
                    match t {
                        Expr::Subscript(sub) => {
                            let o = self.expr(&sub.value)?;
                            let i = self.expr(&sub.slice)?;
                            let _ = writeln!(s, "{}py.delitem({}, {})", ind, o, i);
                        }
                        Expr::Name(n) => {
                            let _ = writeln!(s, "{}{} = nil", ind, escape(n.id.as_str()));
                        }
                        t => return self.fail(t, "this `del`"),
                    }
                }
            }
            Stmt::If(i) => {
                let t = self.test(&i.test)?;
                let _ = writeln!(s, "{}if {} {{", ind, t);
                s += &self.block(&i.body, depth + 1)?;
                let mut orelse = &i.orelse;
                loop {
                    if orelse.is_empty() {
                        let _ = writeln!(s, "{}}}", ind);
                        break;
                    }
                    if let [Stmt::If(elif)] = orelse.as_slice() {
                        let t = self.test(&elif.test)?;
                        let _ = writeln!(s, "{}}} else if {} {{", ind, t);
                        s += &self.block(&elif.body, depth + 1)?;
                        orelse = &elif.orelse;
                        continue;
                    }
                    let _ = writeln!(s, "{}}} else {{", ind);
                    s += &self.block(orelse, depth + 1)?;
                    let _ = writeln!(s, "{}}}", ind);
                    break;
                }
            }
            Stmt::While(w) => {
                if !w.orelse.is_empty() {
                    return self.fail(st, "`while ... else`");
                }
                let t = self.test(&w.test)?;
                let _ = writeln!(s, "{}while {} {{", ind, t);
                s += &self.block(&w.body, depth + 1)?;
                let _ = writeln!(s, "{}}}", ind);
            }
            Stmt::For(f) => {
                let iter = self.expr(&f.iter)?;
                let broke = if f.orelse.is_empty() { None } else { Some(self.fresh("broke")) };
                if let Some(b) = &broke {
                    if f.body.iter().any(has_break) {
                        return self.fail(st, "`for ... else` with a `break`");
                    }
                    let _ = b;
                }
                let (var, unpack) = self.loop_target(&f.target, depth + 1)?;
                let _ = writeln!(s, "{}for {} in py.iter({}) {{", ind, var, iter);
                s += &unpack;
                s += &self.block(&f.body, depth + 1)?;
                let _ = writeln!(s, "{}}}", ind);
                if broke.is_some() {
                    s += &self.block(&f.orelse, depth)?;
                }
            }
            Stmt::Raise(r) => match &r.exc {
                Some(e) => {
                    let v = match &**e {
                        // `raise ValueError`: an instance of it.
                        Expr::Name(n) if EXCEPTIONS.contains(&n.id.as_str()) || matches!(self.top.get(n.id.as_str()), Some(Top::Class)) => {
                            format!("py.call({}, [], nil)", self.expr(e)?)
                        }
                        e => self.expr(e)?,
                    };
                    let _ = writeln!(s, "{}throw py.raised({})", ind, v);
                }
                None => match self.handling.last() {
                    Some(name) => {
                        let _ = writeln!(s, "{}throw {}", ind, name);
                    }
                    None => return self.fail(st, "`raise` with nothing being handled"),
                },
            },
            Stmt::Try(t) => s += &self.try_(&t.body, &t.handlers, &t.orelse, &t.finalbody, depth, st)?,
            Stmt::TryStar(_) => return self.fail(st, "`except*`"),
            Stmt::Assert(a) => {
                let t = self.test(&a.test)?;
                if self.testing {
                    let _ = writeln!(s, "{}expect {}", ind, t);
                } else {
                    let msg = match &a.msg {
                        Some(m) => format!("py.str({})", self.expr(m)?),
                        None => "\"\"".into(),
                    };
                    let _ = writeln!(s, "{}if !({}) {{", ind, t);
                    let _ = writeln!(s, "{}    throw py.error(\"AssertionError\", {})", ind, msg);
                    let _ = writeln!(s, "{}}}", ind);
                }
            }
            Stmt::With(w) => s += &self.with(w, depth)?,
            Stmt::FunctionDef(f) => {
                // A function inside a function: a lambda in a local.
                let params = self.params(&f.args)?;
                if !f.decorator_list.is_empty() {
                    return self.fail(st, "a decorator on a function inside a function");
                }
                let body = self.function_body(&params, &f.body, 1, false)?;
                let mut lam = String::from("(a: Any, k: Any) -> {\n");
                lam += &body;
                lam += "}";
                let _ = writeln!(s, "{}{} = {}", ind, escape(f.name.as_str()), indent_tail(&lam, depth));
            }
            Stmt::Global(_) | Stmt::Nonlocal(_) => {}
            Stmt::Import(_) | Stmt::ImportFrom(_) => {}
            Stmt::ClassDef(_) => return self.fail(st, "a class inside a function"),
            Stmt::AsyncFunctionDef(_) | Stmt::AsyncFor(_) | Stmt::AsyncWith(_) => return self.fail(st, "`async`"),
            Stmt::Match(_) => return self.fail(st, "`match`"),
            Stmt::TypeAlias(_) => {}
        }
        Ok(s)
    }

    /// `with pytest.raises(E):` in a test; other `with`s don't port yet.
    fn with(&mut self, w: &ast::StmtWith, depth: usize) -> Out<String> {
        let ind = "    ".repeat(depth);
        let [item] = w.items.as_slice() else { return self.fail(w, "a `with` of several things") };
        if let Expr::Call(c) = &item.context_expr {
            if let Expr::Attribute(a) = &*c.func {
                if matches!(&*a.value, Expr::Name(n) if n.id.as_str() == "pytest") && a.attr.as_str() == "raises" {
                    let kind = match c.args.first() {
                        Some(e) => self.expr(e)?,
                        None => return self.fail(w, "`pytest.raises()` with no exception"),
                    };
                    let pattern = match c.keywords.iter().find(|k| k.arg.as_ref().is_some_and(|a| a.as_str() == "match")) {
                        Some(k) => Some(self.expr(&k.value)?),
                        None => None,
                    };
                    let raised = self.fresh("raised");
                    let caught = self.fresh("caught");
                    let mut s = String::new();
                    let _ = writeln!(s, "{}var {} = false", ind, raised);
                    let _ = writeln!(s, "{}try {{", ind);
                    s += &self.block(&w.body, depth + 1)?;
                    let _ = writeln!(s, "{}}} catch {} {{", ind, caught);
                    let check = match pattern {
                        Some(p) => format!("py.isinstance({}, {}) && py.search({}, py.str({}), nil) != nil", caught, kind, p, caught),
                        None => format!("py.isinstance({}, {})", caught, kind),
                    };
                    let _ = writeln!(s, "{}    {} = {}", ind, raised, check);
                    if let Some(v) = &item.optional_vars {
                        if let Expr::Name(n) = &**v {
                            let _ = writeln!(s, "{}    {} = py.excinfo({})", ind, escape(n.id.as_str()), caught);
                        }
                    }
                    let _ = writeln!(s, "{}}}", ind);
                    let _ = writeln!(s, "{}expect {}", ind, raised);
                    return Ok(s);
                }
            }
        }
        self.fail(w, "`with`")
    }

    #[allow(clippy::too_many_arguments)]
    fn try_(&mut self, body: &[Stmt], handlers: &[ast::ExceptHandler], orelse: &[Stmt], finalbody: &[Stmt], depth: usize, st: &Stmt) -> Out<String> {
        let ind = "    ".repeat(depth);
        let mut s = String::new();
        let ok = if orelse.is_empty() { None } else { Some(self.fresh("finished")) };
        if let Some(f) = &ok {
            let _ = writeln!(s, "{}var {} = false", ind, f);
        }
        let _ = writeln!(s, "{}try {{", ind);
        s += &self.block(body, depth + 1)?;
        if let Some(f) = &ok {
            let _ = writeln!(s, "{}    {} = true", ind, f);
        }
        if !handlers.is_empty() {
            let e = self.fresh("caught");
            let _ = writeln!(s, "{}}} catch {} {{", ind, e);
            let mut first = true;
            let mut all = false;
            for h in handlers {
                let ast::ExceptHandler::ExceptHandler(h) = h;
                let cond = match &h.type_ {
                    None => None,
                    Some(t) => {
                        let classes = self.expr(t)?;
                        if classes == "py.builtin(\"Exception\")" || classes == "py.builtin(\"BaseException\")" {
                            None
                        } else {
                            Some(format!("py.isinstance({}, {})", e, classes))
                        }
                    }
                };
                let inner = "    ".repeat(depth + 2);
                match &cond {
                    Some(c) => {
                        let _ = writeln!(s, "{}    {}if {} {{", ind, if first { "" } else { "} else " }, c);
                    }
                    None => {
                        if first {
                            let _ = writeln!(s, "{}    if true {{", ind);
                        } else {
                            let _ = writeln!(s, "{}    }} else {{", ind);
                        }
                        all = true;
                    }
                }
                if let Some(name) = &h.name {
                    let _ = writeln!(s, "{}{} = {}", inner, escape(name.as_str()), e);
                }
                self.handling.push(e.clone());
                let b = self.block(&h.body, depth + 2);
                self.handling.pop();
                s += &b?;
                first = false;
                if all {
                    break;
                }
            }
            if !all {
                let _ = writeln!(s, "{}    }} else {{", ind);
                let _ = writeln!(s, "{}        throw {}", ind, e);
            }
            let _ = writeln!(s, "{}    }}", ind);
        }
        if !finalbody.is_empty() {
            let _ = writeln!(s, "{}}} finally {{", ind);
            s += &self.block(finalbody, depth + 1)?;
        }
        if handlers.is_empty() && finalbody.is_empty() {
            return self.fail(st, "`try` with neither `except` nor `finally`");
        }
        let _ = writeln!(s, "{}}}", ind);
        if let Some(f) = &ok {
            let _ = writeln!(s, "{}if {} {{", ind, f);
            s += &self.block(orelse, depth + 1)?;
            let _ = writeln!(s, "{}}}", ind);
        }
        Ok(s)
    }

    // ---------- functions ----------

    fn params(&mut self, a: &ast::Arguments) -> Out<Vec<Param>> {
        let mut out = Vec::new();
        for p in a.posonlyargs.iter().chain(&a.args) {
            let default = match &p.default {
                Some(d) => Some(self.expr(d)?),
                None => None,
            };
            out.push(Param { name: p.def.arg.to_string(), default, star: false, kw: false, kw_only: false });
        }
        if let Some(v) = &a.vararg {
            out.push(Param { name: v.arg.to_string(), default: None, star: true, kw: false, kw_only: false });
        }
        for p in &a.kwonlyargs {
            let default = match &p.default {
                Some(d) => Some(self.expr(d)?),
                None => None,
            };
            out.push(Param { name: p.def.arg.to_string(), default, star: false, kw: false, kw_only: true });
        }
        if let Some(v) = &a.kwarg {
            out.push(Param { name: v.arg.to_string(), default: None, star: false, kw: true, kw_only: false });
        }
        Ok(out)
    }

    /// The lines that take a lambda's parameters out of `a` and `k`.
    fn unpack_params(&self, params: &[Param], depth: usize) -> String {
        let ind = "    ".repeat(depth);
        let named: Vec<String> = params.iter().filter(|p| !p.star && !p.kw).map(|p| quote(&p.name)).collect();
        let mut s = String::new();
        let mut at = 0;
        for p in params {
            let v = if p.star {
                format!("py.rest(a, {})", at)
            } else if p.kw {
                format!("py.restKw(k, [{}])", named.join(", "))
            } else {
                let place = if p.kw_only { 1_000_000 } else { at };
                if !p.kw_only {
                    at += 1;
                }
                format!("py.arg(a, k, {}, {}, {}, {})", place, quote(&p.name), p.default.clone().unwrap_or_else(|| "nil".into()), p.default.is_some())
            };
            let _ = writeln!(s, "{}var {}: Any = {}", ind, escape(&p.name), v);
        }
        s
    }

    /// A function's body: its locals declared, then its statements, then `return nil`.
    /// `lambda` says it's a lambda's (its parameters come from `a` and `k`).
    fn function_body(&mut self, params: &[Param], body: &[Stmt], depth: usize, typed: bool) -> Out<String> {
        let ind = "    ".repeat(depth);
        let mut locals = BTreeSet::new();
        let mut globals = HashSet::new();
        for st in body {
            assigned(st, &mut locals, &mut globals);
        }
        // Parameters the body assigns to need a `var` of their own.
        let reassigned: HashSet<String> = params.iter().filter(|p| locals.contains(&p.name)).map(|p| p.name.clone()).collect();
        for p in params {
            locals.remove(&p.name);
        }
        let mut scope: HashSet<String> = params.iter().map(|p| p.name.clone()).collect();
        for l in &locals {
            if !globals.contains(l) {
                scope.insert(l.clone());
            }
        }
        self.scopes.push(scope);
        self.globals.push(globals.clone());
        let result = (|| {
            let mut s = String::new();
            if typed {
                // A parameter the body assigns to is a `var` of its own.
                for p in params.iter().filter(|p| reassigned.contains(&p.name)) {
                    let _ = writeln!(s, "{}var {}: Any = p_{}", ind, escape(&p.name), escape(&p.name));
                }
            } else {
                s += &self.unpack_params(params, depth);
            }
            for l in &locals {
                if !globals.contains(l) {
                    let _ = writeln!(s, "{}var {}: Any = nil", ind, escape(l));
                }
            }
            if self.has_setup && typed {
                let _ = writeln!(s, "{}ready()", ind);
            }
            let b = self.block(body, depth)?;
            s += &b;
            if !body.last().is_some_and(|l| matches!(l, Stmt::Return(_) | Stmt::Raise(_))) {
                let _ = writeln!(s, "{}return nil", ind);
            }
            Ok(s)
        })();
        self.scopes.pop();
        self.globals.pop();
        result
    }

    /// A top-level function: `func name(p_a: Any, ...) throws -> Any`.
    fn function(&mut self, name: &str, params: &[Param], body: &[Stmt], doc: Option<String>, private: bool) -> Out<String> {
        let mut s = String::new();
        let summary = doc.unwrap_or_else(|| format!("`{}` of the Python module `{}`.", name, self.file));
        let _ = writeln!(s, "/// Summary: {}", summary.replace('\n', " "));
        let mut locals = BTreeSet::new();
        let mut g = HashSet::new();
        for st in body {
            assigned(st, &mut locals, &mut g);
        }
        let sig: Vec<String> = params
            .iter()
            .map(|p| if locals.contains(&p.name) { format!("p_{}: Any", escape(&p.name)) } else { format!("{}: Any", escape(&p.name)) })
            .collect();
        let _ = writeln!(s, "{}func {}({}) throws -> Any {{", if private { "private " } else { "" }, escape(name), sig.join(", "));
        s += &self.function_body(params, body, 1, true)?;
        s += "}\n\n";
        Ok(s)
    }

    fn class(&mut self, c: &ast::StmtClassDef) -> Out<String> {
        let name = c.name.as_str();
        let base = match c.bases.as_slice() {
            [] => "nil".to_string(),
            [b] => match b {
                Expr::Name(n) if n.id.as_str() == "object" => "nil".to_string(),
                b => self.expr(b)?,
            },
            _ => return self.fail(c, "a class with several bases"),
        };
        if !c.decorator_list.is_empty() {
            return self.fail(c, "a decorator on a class");
        }
        let mut methods = Vec::new();
        let mut funcs = String::new();
        let prev = self.class.replace((name.to_string(), if base == "nil" { "py.builtin(\"object\")".into() } else { base.clone() }));
        for st in &c.body {
            match st {
                Stmt::FunctionDef(f) => {
                    let params = self.params(&f.args)?;
                    let mut wrap = None;
                    for d in &f.decorator_list {
                        match d {
                            Expr::Name(n) if matches!(n.id.as_str(), "staticmethod" | "classmethod" | "property") => wrap = Some(n.id.to_string()),
                            Expr::Attribute(a) if a.attr.as_str() == "setter" => return self.fail(d, "a property setter"),
                            d => return self.fail(d, "this decorator"),
                        }
                    }
                    let func = format!("{}_{}", name, f.name.as_str());
                    let doc = docstring(&f.body);
                    funcs += &self.function(&func, &params, &f.body, doc, true)?;
                    let w = self.wrapper(&escape(&func), &params, true);
                    let value = match wrap.as_deref() {
                        Some("staticmethod") => format!("py.staticmethod({})", w),
                        Some("classmethod") => format!("py.classmethod({})", w),
                        Some("property") => format!("py.property({})", w),
                        _ => w,
                    };
                    methods.push(format!("{}: {}", quote(f.name.as_str()), value));
                }
                Stmt::Assign(a) => match a.targets.as_slice() {
                    [Expr::Name(n)] => {
                        let v = self.expr(&a.value)?;
                        methods.push(format!("{}: {}", quote(n.id.as_str()), v));
                    }
                    _ => return self.fail(st, "this class attribute"),
                },
                Stmt::AnnAssign(a) => {
                    if let (Expr::Name(n), Some(v)) = (&*a.target, &a.value) {
                        let v = self.expr(v)?;
                        methods.push(format!("{}: {}", quote(n.id.as_str()), v));
                    }
                }
                Stmt::Pass(_) => {}
                Stmt::Expr(e) if matches!(&*e.value, Expr::Constant(_)) => {}
                st => return self.fail(st, "this statement in a class"),
            }
        }
        self.class = prev;
        let mut s = funcs;
        let _ = writeln!(s, "/// Summary: The class `{}` of the Python module `{}`.", name, self.file);
        let record = if methods.is_empty() {
            "{}".to_string()
        } else {
            format!("{{\n{}\n}}", methods.iter().map(|m| indent_tail(&format!("    {}", m), 1)).collect::<Vec<_>>().join(",\n"))
        };
        let _ = writeln!(s, "let {}: Any = py.klass({}, {}, {})\n", escape(name), quote(name), base, record);
        Ok(s)
    }

    // ---------- tests ----------

    /// pytest's tests: `def test_x():` and the methods of `class TestX:`, each a `feat`;
    /// `@pytest.mark.parametrize` runs one for each case.
    fn test_function(&mut self, f: &ast::StmtFunctionDef, method: bool) -> Out<String> {
        let mut cases: Vec<(Vec<String>, String)> = Vec::new();
        for d in &f.decorator_list {
            let Expr::Call(c) = d else { return self.fail(d, "this decorator on a test") };
            let path = dotted(&c.func);
            if path.ends_with("mark.parametrize") {
                let names: Vec<String> = match c.args.first() {
                    Some(Expr::Constant(k)) => match &k.value {
                        Constant::Str(s) => s.split(',').map(|n| n.trim().to_string()).filter(|n| !n.is_empty()).collect(),
                        _ => return self.fail(d, "these parametrize names"),
                    },
                    Some(Expr::List(l)) => l.elts.iter().filter_map(|e| if let Expr::Constant(k) = e { if let Constant::Str(s) = &k.value { Some(s.clone()) } else { None } } else { None }).collect(),
                    Some(Expr::Tuple(l)) => l.elts.iter().filter_map(|e| if let Expr::Constant(k) = e { if let Constant::Str(s) = &k.value { Some(s.clone()) } else { None } } else { None }).collect(),
                    _ => return self.fail(d, "these parametrize names"),
                };
                let values = match c.args.get(1) {
                    Some(v) => self.expr(v)?,
                    None => return self.fail(d, "parametrize with no cases"),
                };
                cases.push((names, values));
            } else if path.ends_with("mark.skip") || path.ends_with("mark.skipif") || path.ends_with("mark.xfail") {
                return Ok(String::new());
            } else {
                return self.fail(d, "this decorator on a test");
            }
        }
        let mut params: Vec<Param> = self.params(&f.args)?;
        if method {
            params.retain(|p| p.name != "self");
        }
        let case_names: HashSet<String> = cases.iter().flat_map(|(n, _)| n.clone()).collect();
        if let Some(p) = params.iter().find(|p| !case_names.contains(&p.name) && p.default.is_none()) {
            return self.fail(f, &format!("the pytest fixture `{}`", p.name));
        }
        let mut locals = BTreeSet::new();
        let mut globals = HashSet::new();
        for st in &f.body {
            assigned(st, &mut locals, &mut globals);
        }
        let mut scope: HashSet<String> = params.iter().map(|p| p.name.clone()).collect();
        scope.extend(locals.iter().cloned());
        scope.insert("self".into());
        self.scopes.push(scope);
        self.globals.push(globals);
        let result = (|| {
            let mut s = String::new();
            let _ = writeln!(s, "    feat {} {{", quote(f.name.as_str()));
            let mut depth = 2;
            if method {
                let _ = writeln!(s, "        var self_: Any = nil");
            }
            for p in &params {
                let _ = writeln!(s, "        var {}: Any = {}", escape(&p.name), p.default.clone().unwrap_or_else(|| "nil".into()));
            }
            for l in &locals {
                if !params.iter().any(|p| &p.name == l) {
                    let _ = writeln!(s, "        var {}: Any = nil", escape(l));
                }
            }
            for (names, values) in &cases {
                let ind = "    ".repeat(depth);
                let case = self.fresh("case");
                let _ = writeln!(s, "{}for {} in py.iter({}) {{", ind, case, values);
                if names.len() == 1 {
                    let _ = writeln!(s, "{}    {} = {}", ind, escape(&names[0]), case);
                } else {
                    for (i, n) in names.iter().enumerate() {
                        let _ = writeln!(s, "{}    {} = py.getitem({}, {})", ind, escape(n), case, i);
                    }
                }
                depth += 1;
            }
            s += &self.block(&f.body, depth)?;
            while depth > 2 {
                depth -= 1;
                let _ = writeln!(s, "{}}}", "    ".repeat(depth));
            }
            let _ = writeln!(s, "    }}");
            Ok(s)
        })();
        self.scopes.pop();
        self.globals.pop();
        result
    }
}

/// A function's docstring's first line.
fn docstring(body: &[Stmt]) -> Option<String> {
    if let Some(Stmt::Expr(e)) = body.first() {
        if let Expr::Constant(c) = &*e.value {
            if let Constant::Str(s) = &c.value {
                let first = s.trim().lines().next().unwrap_or("").trim().to_string();
                if !first.is_empty() {
                    return Some(first);
                }
            }
        }
    }
    None
}

fn dotted(e: &Expr) -> String {
    match e {
        Expr::Name(n) => n.id.to_string(),
        Expr::Attribute(a) => format!("{}.{}", dotted(&a.value), a.attr.as_str()),
        _ => String::new(),
    }
}

/// Lines after the first indented to sit at `depth`.
fn indent_tail(s: &str, depth: usize) -> String {
    let ind = "    ".repeat(depth);
    let mut lines = s.lines();
    let mut out = lines.next().unwrap_or("").to_string();
    for l in lines {
        out.push('\n');
        if !l.is_empty() {
            out.push_str(&ind);
        }
        out.push_str(l);
    }
    out
}

fn has_break(st: &Stmt) -> bool {
    match st {
        Stmt::Break(_) => true,
        Stmt::If(i) => i.body.iter().any(has_break) || i.orelse.iter().any(has_break),
        Stmt::Try(t) => t.body.iter().any(has_break) || t.handlers.iter().any(|h| {
            let ast::ExceptHandler::ExceptHandler(h) = h;
            h.body.iter().any(has_break)
        }),
        Stmt::With(w) => w.body.iter().any(has_break),
        _ => false,
    }
}

/// The names an assignment target binds.
fn targets(t: &Expr, out: &mut HashSet<String>) {
    match t {
        Expr::Name(n) => {
            out.insert(n.id.to_string());
        }
        Expr::Tuple(tt) => tt.elts.iter().for_each(|e| targets(e, out)),
        Expr::List(l) => l.elts.iter().for_each(|e| targets(e, out)),
        Expr::Starred(s) => targets(&s.value, out),
        _ => {}
    }
}

/// The names a function's statements assign (its locals), and those it declares `global`.
fn assigned(st: &Stmt, out: &mut BTreeSet<String>, globals: &mut HashSet<String>) {
    let mut names = HashSet::new();
    match st {
        Stmt::Assign(a) => a.targets.iter().for_each(|t| targets(t, &mut names)),
        Stmt::AnnAssign(a) => targets(&a.target, &mut names),
        Stmt::AugAssign(a) => targets(&a.target, &mut names),
        Stmt::For(f) => {
            targets(&f.target, &mut names);
            f.body.iter().chain(&f.orelse).for_each(|s| assigned(s, out, globals));
        }
        Stmt::While(w) => w.body.iter().chain(&w.orelse).for_each(|s| assigned(s, out, globals)),
        Stmt::If(i) => i.body.iter().chain(&i.orelse).for_each(|s| assigned(s, out, globals)),
        Stmt::With(w) => {
            for item in &w.items {
                if let Some(v) = &item.optional_vars {
                    targets(v, &mut names);
                }
            }
            w.body.iter().for_each(|s| assigned(s, out, globals));
        }
        Stmt::Try(t) => {
            t.body.iter().chain(&t.orelse).chain(&t.finalbody).for_each(|s| assigned(s, out, globals));
            for h in &t.handlers {
                let ast::ExceptHandler::ExceptHandler(h) = h;
                if let Some(n) = &h.name {
                    names.insert(n.to_string());
                }
                h.body.iter().for_each(|s| assigned(s, out, globals));
            }
        }
        Stmt::FunctionDef(f) => {
            names.insert(f.name.to_string());
        }
        Stmt::Global(g) => g.names.iter().for_each(|n| {
            globals.insert(n.to_string());
        }),
        Stmt::Nonlocal(g) => g.names.iter().for_each(|n| {
            globals.insert(n.to_string());
        }),
        _ => {}
    }
    out.extend(names);
}

/// The parameters of a function definition, for calls from other modules (defaults ported).
fn signature(port: &mut Port, f: &ast::StmtFunctionDef) -> Out<Vec<Param>> {
    port.params(&f.args)
}

/// Port one Python module. `name` is the Elysium module's name; `others`
/// are the modules it may import (by their Python dotted name) with their
/// Elysium names and top-level names.
pub fn port_module(source: &str, file: &str, name: &str, imports: &HashMap<String, (String, HashMap<String, TopInfo>)>, testing: bool) -> Result<(String, HashMap<String, TopInfo>)> {
    let parsed = rustpython_parser::parse(source, rustpython_parser::Mode::Module, file)
        .map_err(|e| CompileError::new(format!("{}: Python that doesn't parse: {}", file, e)))?;
    let ast::Mod::Module(m) = parsed else { return Err(CompileError::new(format!("{}: not a module", file))) };
    let mut port = Port {
        source,
        file: file.to_string(),
        top: HashMap::new(),
        others: HashMap::new(),
        std: HashMap::new(),
        scopes: Vec::new(),
        globals: Vec::new(),
        class: None,
        handling: Vec::new(),
        has_setup: false,
        counter: 0,
        testing,
        in_comprehension: false,
    };
    let _ = name;
    let mut header = String::new();
    let mut imported = BTreeSet::new();
    // First the names: imports, functions, classes and variables.
    let known_std = ["re", "math", "string", "sys"];
    let ignored = ["typing", "__future__", "abc", "typing_extensions", "pytest", "unittest", "dataclasses"];
    for st in &m.body {
        match st {
            Stmt::Import(i) => {
                for a in &i.names {
                    let module = a.name.as_str();
                    let alias = a.asname.as_ref().map(|n| n.to_string()).unwrap_or_else(|| module.split('.').next().unwrap_or(module).to_string());
                    if known_std.contains(&module) {
                        port.std.insert(alias, module.to_string());
                    } else if ignored.contains(&module) {
                    } else if let Some((ely, names)) = imports.get(module) {
                        port.top.insert(alias.clone(), Top::Module(ely.clone()));
                        port.others.insert(ely.clone(), names.iter().map(|(k, v)| (k.clone(), v.top())).collect());
                        imported.insert(ely.clone());
                    } else {
                        return port.fail(st, &format!("Python's `{}` module (`import {}`)", module, module));
                    }
                }
            }
            Stmt::ImportFrom(i) => {
                let level = i.level.map(|l| l.to_u32()).unwrap_or(0);
                let module = i.module.as_ref().map(|m| m.to_string()).unwrap_or_default();
                let key = format!("{}{}", ".".repeat(level as usize), module);
                if ignored.contains(&module.as_str()) || module.starts_with("typing") {
                    continue;
                }
                if known_std.contains(&module.as_str()) {
                    return port.fail(st, &format!("`from {} import ...` (write `import {}` and `{}.name`)", module, module, module));
                }
                for a in &i.names {
                    let n = a.name.as_str();
                    let alias = a.asname.as_ref().map(|n| n.to_string()).unwrap_or_else(|| n.to_string());
                    // `from . import util`: a module.
                    let sub = if key.ends_with('.') { format!("{}{}", key, n) } else { format!("{}.{}", key, n) };
                    if let Some((ely, names)) = imports.get(&sub) {
                        port.top.insert(alias, Top::Module(ely.clone()));
                        port.others.insert(ely.clone(), names.iter().map(|(k, v)| (k.clone(), v.top())).collect());
                        imported.insert(ely.clone());
                        continue;
                    }
                    match imports.get(&key) {
                        Some((ely, names)) => {
                            if n == "*" {
                                for (k, v) in names {
                                    if !k.starts_with('_') {
                                        port.top.insert(k.clone(), Top::From(ely.clone(), k.clone()));
                                        let _ = v;
                                    }
                                }
                            } else {
                                if !names.contains_key(n) {
                                    return port.fail(st, &format!("`{}` (the module `{}` has no `{}`)", n, key, n));
                                }
                                port.top.insert(alias, Top::From(ely.clone(), n.to_string()));
                            }
                            port.others.insert(ely.clone(), names.iter().map(|(k, v)| (k.clone(), v.top())).collect());
                            imported.insert(ely.clone());
                        }
                        None => return port.fail(st, &format!("`from {} import ...`: Python's `{}` module", key, key)),
                    }
                }
            }
            _ => {}
        }
    }
    for st in &m.body {
        match st {
            Stmt::FunctionDef(f) => {
                let is_test = testing && f.name.starts_with("test");
                if !is_test {
                    port.top.insert(f.name.to_string(), Top::Func(Vec::new()));
                }
            }
            Stmt::ClassDef(c) => {
                port.top.insert(c.name.to_string(), Top::Class);
            }
            Stmt::Assign(_) | Stmt::AnnAssign(_) | Stmt::AugAssign(_) | Stmt::For(_) | Stmt::If(_) | Stmt::Try(_) | Stmt::While(_) | Stmt::With(_) => {
                let mut names = BTreeSet::new();
                let mut g = HashSet::new();
                assigned(st, &mut names, &mut g);
                for n in names {
                    port.top.entry(n).or_insert(Top::Var);
                }
            }
            _ => {}
        }
    }
    // The functions' parameters (their defaults can name the module's own).
    for st in &m.body {
        if let Stmt::FunctionDef(f) = st {
            if let Some(Top::Func(_)) = port.top.get(f.name.as_str()) {
                let params = signature(&mut port, f)?;
                port.top.insert(f.name.to_string(), Top::Func(params));
            }
        }
    }
    // Statements that run when the module loads go in `ready()`.
    let setup: Vec<&Stmt> = m
        .body
        .iter()
        .filter(|st| match st {
            Stmt::FunctionDef(_) | Stmt::ClassDef(_) | Stmt::Import(_) | Stmt::ImportFrom(_) | Stmt::Pass(_) => false,
            Stmt::Expr(e) => !matches!(&*e.value, Expr::Constant(_)),
            Stmt::If(i) => !is_main_check(&i.test),
            Stmt::Assign(a) => !(a.targets.len() == 1 && matches!(&a.targets[0], Expr::Name(n) if n.id.as_str() == "__all__" || n.id.as_str() == "__version__" && false)),
            _ => true,
        })
        .collect();
    port.has_setup = !setup.is_empty() && !testing;

    let mut body = String::new();
    let mut vars = String::new();
    let mut names: Vec<(&String, &Top)> = port.top.iter().filter(|(_, t)| matches!(t, Top::Var)).collect();
    names.sort_by_key(|(n, _)| (*n).clone());
    for (n, _) in names {
        let _ = writeln!(vars, "var {}: Any = nil", escape(n));
    }
    let mut tests = String::new();
    for st in &m.body {
        match st {
            Stmt::FunctionDef(f) if testing && f.name.starts_with("test") => tests += &port.test_function(f, false)?,
            Stmt::FunctionDef(f) => {
                for d in &f.decorator_list {
                    if !dotted(d).starts_with("pytest.fixture") {
                        return port.fail(d, "a decorator on a function");
                    }
                }
                if f.decorator_list.iter().any(|d| dotted(d).starts_with("pytest.fixture")) {
                    return port.fail(f, "a pytest fixture");
                }
                let Some(Top::Func(params)) = port.top.get(f.name.as_str()).cloned() else { continue };
                body += &port.function(f.name.as_str(), &params, &f.body, docstring(&f.body), false)?;
            }
            Stmt::ClassDef(c) if testing && c.name.starts_with("Test") => {
                for item in &c.body {
                    match item {
                        Stmt::FunctionDef(f) if f.name.starts_with("test") => tests += &port.test_function(f, true)?,
                        Stmt::FunctionDef(f) if matches!(f.name.as_str(), "setup_method" | "setUp" | "teardown_method" | "tearDown") => {
                            return port.fail(f, "a test class's setup");
                        }
                        _ => {}
                    }
                }
            }
            Stmt::ClassDef(c) => body += &port.class(c)?,
            _ => {}
        }
    }
    let mut ready = String::new();
    if !setup.is_empty() {
        port.scopes.push(HashSet::new());
        port.globals.push(port.top.keys().cloned().collect());
        let mut code = String::new();
        let mut failed = None;
        for st in &setup {
            match port.stmt(st, if testing { 0 } else { 2 }) {
                Ok(c) => code += &c,
                Err(e) => {
                    failed = Some(e);
                    break;
                }
            }
        }
        port.scopes.pop();
        port.globals.pop();
        if let Some(e) = failed {
            return Err(e);
        }
        if testing {
            ready = code;
        } else {
            let _ = writeln!(ready, "var pyReady = false\n");
            let _ = writeln!(ready, "/// Summary: Runs the module's own statements, once, before its functions are used.");
            let _ = writeln!(ready, "private func ready() throws {{\n    if pyReady {{\n        return\n    }}\n    pyReady = true");
            let _ = writeln!(ready, "    try {{\n{}    }} catch e {{\n        pyReady = false\n        throw e\n    }}\n}}\n", code);
        }
    }
    for ely in &imported {
        let _ = writeln!(header, "import \"./{}.ely\" as {}", ely, ely);
    }
    if !imported.is_empty() {
        header.push('\n');
    }
    let mut out = header;
    if testing {
        out += &vars;
        out += &body;
        let _ = writeln!(out, "spec {} {{", quote(file));
        if !ready.is_empty() {
            // A test file's own statements: before its tests, in a feat of their own.
            let _ = writeln!(out, "    feat \"setup\" {{\n{}    }}", indent_tail(&format!("        {}", ready.trim_end()), 0));
        }
        out += &tests;
        out += "}\n";
    } else {
        out += &vars;
        if !vars.is_empty() {
            out.push('\n');
        }
        out += &ready;
        out += &body;
    }
    let info = port.top.iter().map(|(k, v)| (k.clone(), TopInfo(v.clone()))).collect();
    Ok((out, info))
}

/// What a module's name is, for the modules that import it.
#[derive(Clone, Debug)]
pub struct TopInfo(Top);

impl TopInfo {
    fn top(&self) -> Top {
        self.0.clone()
    }
}

fn is_main_check(e: &Expr) -> bool {
    matches!(e, Expr::Compare(c) if matches!(&*c.left, Expr::Name(n) if n.id.as_str() == "__name__"))
}

/// The Python package in `dir`: its name, its modules (dotted name → file)
/// and its test files.
pub struct Package {
    pub name: String,
    pub version: Option<String>,
    pub modules: Vec<(String, PathBuf)>,
    pub tests: Vec<PathBuf>,
}

/// Find a Python package's modules and tests: `src/<name>/`, `<name>/`
/// (a folder with `__init__.py`) or `<name>.py`, and `tests/test_*.py`,
/// `test/test_*.py` or `test_*.py`.
pub fn find_package(dir: &Path) -> Result<Package> {
    let read = |p: &Path| std::fs::read_to_string(p).unwrap_or_default();
    // The name: pyproject.toml's [project] name, setup.cfg's, setup.py's, or the folder's.
    let mut name = String::new();
    let mut version = None;
    let pyproject = read(&dir.join("pyproject.toml"));
    for line in pyproject.lines().chain(read(&dir.join("setup.cfg")).lines()) {
        let l = line.trim();
        if let Some(v) = l.strip_prefix("version") {
            let v = v.trim_start().trim_start_matches('=').trim().trim_matches('"').trim_matches('\'');
            if !v.is_empty() && version.is_none() && v.chars().next().is_some_and(|c| c.is_ascii_digit()) {
                version = Some(v.to_string());
            }
        }
        if let Some(v) = l.strip_prefix("name") {
            let v = v.trim_start().trim_start_matches('=').trim().trim_matches('"').trim_matches('\'');
            if !v.is_empty() && name.is_empty() {
                name = v.to_string();
            }
        }
    }
    if name.is_empty() {
        let setup = read(&dir.join("setup.py"));
        if let Some(at) = setup.find("name=") {
            let rest = &setup[at + 5..];
            let q = rest.chars().next().unwrap_or('"');
            name = rest[1..].split(q).next().unwrap_or("").to_string();
        }
    }
    if name.is_empty() {
        name = dir.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| "lib".into());
        // `inflection-0.5.1` from an sdist.
        if let Some((n, v)) = name.rsplit_once('-') {
            if v.chars().next().is_some_and(|c| c.is_ascii_digit()) {
                name = n.to_string();
            }
        }
    }
    let import_name = name.replace('-', "_").to_lowercase();
    let mut modules = Vec::new();
    let candidates = [dir.join("src").join(&import_name), dir.join(&import_name)];
    if let Some(pkg) = candidates.iter().find(|p| p.join("__init__.py").is_file()) {
        let mut files: Vec<PathBuf> = std::fs::read_dir(pkg).map(|r| r.flatten().map(|e| e.path()).collect()).unwrap_or_default();
        files.sort();
        for f in files {
            if f.extension().is_some_and(|e| e == "py") {
                let stem = f.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
                let dotted = if stem == "__init__" { import_name.clone() } else { format!("{}.{}", import_name, stem) };
                modules.push((dotted, f));
            }
        }
    } else if let Some(f) = [dir.join("src").join(format!("{}.py", import_name)), dir.join(format!("{}.py", import_name))].into_iter().find(|p| p.is_file()) {
        modules.push((import_name.clone(), f));
    } else {
        return Err(CompileError::new(format!(
            "{} has no Python package `{}` (looked for {0}/{1}/__init__.py, {0}/src/{1}/ and {0}/{1}.py)",
            dir.display(),
            import_name
        )));
    }
    let mut tests = Vec::new();
    for folder in [dir.join("tests"), dir.join("test"), dir.to_path_buf()] {
        let mut files: Vec<PathBuf> = std::fs::read_dir(&folder).map(|r| r.flatten().map(|e| e.path()).collect()).unwrap_or_default();
        files.sort();
        for f in files {
            let n = f.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
            if (n.starts_with("test_") || n.ends_with("_test.py")) && n.ends_with(".py") {
                tests.push(f);
            }
        }
    }
    Ok(Package { name, version, modules, tests })
}

/// Port the Python package in `dir` into `out`: a `.ely` file for each of
/// its modules and a `_test.ely` for each test file. Returns the files written.
pub fn port_package(dir: &Path, out: &Path) -> Result<Vec<PathBuf>> {
    let pkg = find_package(dir)?;
    let base = identifier_for(&pkg.name);
    let fail = |m: String| CompileError::new(m);
    std::fs::create_dir_all(out).map_err(|e| fail(format!("couldn't create {}: {}", out.display(), e)))?;
    // Each module's Elysium name: the package's own is `<base>`, the others `<base>_<module>`.
    let ely_name = |dotted: &str| -> String {
        match dotted.split_once('.') {
            None => base.clone(),
            Some((_, rest)) => format!("{}_{}", base, identifier_for(&rest.replace('.', "_"))),
        }
    };
    // Port in an order where a module comes after those it imports.
    let mut done: HashMap<String, (String, HashMap<String, TopInfo>)> = HashMap::new();
    let mut written = Vec::new();
    let mut left: Vec<(String, PathBuf)> = pkg.modules.clone();
    let root = pkg.modules.first().map(|(d, _)| d.split('.').next().unwrap_or("").to_string()).unwrap_or_default();
    let mut last_error = None;
    while !left.is_empty() {
        let before = left.len();
        let mut next = Vec::new();
        for (dotted, file) in left {
            let text = std::fs::read_to_string(&file).map_err(|e| fail(format!("couldn't read {}: {}", file.display(), e)))?;
            let label = file.strip_prefix(dir).unwrap_or(&file).display().to_string();
            let imports = imports_for(&dotted, &root, &done, file.file_name().is_some_and(|n| n == "__init__.py"));
            match port_module(&text, &label, &ely_name(&dotted), &imports, false) {
                Ok((code, info)) => {
                    let path = out.join(format!("{}.ely", ely_name(&dotted)));
                    std::fs::write(&path, format!("// {} — `{}` of the Python package `{}`, ported by `elysium port`.\n\n{}", ely_name(&dotted), label, pkg.name, code))
                        .map_err(|e| fail(format!("couldn't write {}: {}", path.display(), e)))?;
                    written.push(path);
                    done.insert(dotted.clone(), (ely_name(&dotted), info));
                }
                Err(e) => {
                    last_error = Some(e);
                    next.push((dotted, file));
                }
            }
        }
        if next.len() == before {
            return Err(last_error.expect("an error"));
        }
        left = next;
    }
    // The tests: the package's modules are theirs to import.
    let several = pkg.tests.len() > 1;
    for test in &pkg.tests {
        let text = std::fs::read_to_string(test).map_err(|e| fail(format!("couldn't read {}: {}", test.display(), e)))?;
        let label = test.strip_prefix(dir).unwrap_or(test).display().to_string();
        let imports = imports_for(&format!("{}.tests", root), &root, &done, false);
        match port_module(&text, &label, "tests", &imports, true) {
            Ok((code, _)) => {
                let stem = test.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
                let file = if several { out.join(format!("{}_{}_test.ely", base, identifier_for(&stem))) } else { out.join(format!("{}_test.ely", base)) };
                std::fs::write(&file, format!("// The tests of `{}` ({}), ported by `elysium port`.\n\n{}", pkg.name, label, code))
                    .map_err(|e| fail(format!("couldn't write {}: {}", file.display(), e)))?;
                written.push(file);
            }
            Err(e) => {
                let first = e.message.lines().take(3).collect::<Vec<_>>().join("\n    ");
                eprintln!("  The tests in {} weren't ported: {}", label, first);
            }
        }
    }
    Ok(written)
}

/// The modules a module may import, by each name it could use for them:
/// `pkg.util`, `.util` (from a sibling), `pkg`.
fn imports_for(dotted: &str, root: &str, done: &HashMap<String, (String, HashMap<String, TopInfo>)>, is_init: bool) -> HashMap<String, (String, HashMap<String, TopInfo>)> {
    let mut out = HashMap::new();
    // The package a module is in: `pkg` for `pkg.util`; `pkg` itself for its `__init__`.
    let parent = if is_init { dotted.to_string() } else { dotted.rsplit_once('.').map(|(p, _)| p.to_string()).unwrap_or_default() };
    for (name, v) in done {
        out.insert(name.clone(), v.clone());
        if let Some(rest) = name.strip_prefix(&format!("{}.", parent)) {
            out.insert(format!(".{}", rest), v.clone());
        }
        if name == &parent {
            out.insert(".".to_string(), v.clone());
        }
        let _ = root;
    }
    out
}

/// `elysium port-py file.py`: port one Python file.
pub fn port_py_file(file: &Path, output: Option<&Path>) -> Result<()> {
    let text = std::fs::read_to_string(file).map_err(|e| CompileError::new(format!("couldn't read {}: {}", file.display(), e)))?;
    let label = file.display().to_string();
    let testing = file.file_name().is_some_and(|n| n.to_string_lossy().starts_with("test_"));
    let stem = file.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_else(|| "module".into());
    let (code, _) = port_module(&text, &label, &identifier_for(&stem), &HashMap::new(), testing)?;
    let code = format!("// `{}`, ported from Python by `elysium port-py`.\n\n{}", label, code);
    match output {
        Some(p) => std::fs::write(p, code).map_err(|e| CompileError::new(format!("couldn't write {}: {}", p.display(), e))),
        None => {
            print!("{}", code);
            Ok(())
        }
    }
}
