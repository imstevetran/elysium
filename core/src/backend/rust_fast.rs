//! Typed fast paths for the native backend: a top-level function whose
//! parameters and result are declared `Int`, `Float` or `Bool`, and whose
//! body only does arithmetic, comparisons, local variables, `if`, `while` and
//! calls to other such functions, also gets a plain Rust version on `i64`,
//! `f64` and `bool` (`x_<name>`). Its usual function (`f_<name>`) unwraps the
//! values and calls it, so the rest of the program doesn't change; fast
//! functions call each other directly. The checks stay the same: a whole
//! number that overflows and a division by zero stop the program with the
//! same message.
//!
//! A function that uses anything else is left as it is.

use crate::frontend::ast::*;
use std::collections::HashMap;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum S {
    Int,
    Float,
    Bool,
}

impl S {
    pub fn rust(self) -> &'static str {
        match self {
            S::Int => "i64",
            S::Float => "f64",
            S::Bool => "bool",
        }
    }
    pub fn wrap(self) -> &'static str {
        match self {
            S::Int => "V::Int",
            S::Float => "V::Float",
            S::Bool => "V::Bool",
        }
    }
    fn arg(self) -> &'static str {
        match self {
            S::Int => "arg_int",
            S::Float => "arg_float",
            S::Bool => "arg_bool",
        }
    }
}

pub fn scalar(t: Option<&TypeExpr>) -> Option<S> {
    match t? {
        TypeExpr::Named(n) => match n.as_str() {
            "Int" => Some(S::Int),
            "Float" => Some(S::Float),
            "Bool" => Some(S::Bool),
            _ => None,
        },
        _ => None,
    }
}

type Sigs = HashMap<String, (Vec<S>, S)>;

fn ident(name: &str) -> String {
    name.chars().map(|c| if c.is_ascii_alphanumeric() || c == '_' { c } else { '_' }).collect()
}

fn rust_str(s: &str) -> String {
    format!("{:?}", s)
}

pub fn float_text(f: f64) -> String {
    if f.is_nan() {
        "f64::NAN".into()
    } else if f.is_infinite() {
        if f > 0.0 { "f64::INFINITY".into() } else { "f64::NEG_INFINITY".into() }
    } else {
        format!("{:?}_f64", f)
    }
}

/// The signature of a function that could have a fast path.
fn candidate(f: &Function) -> Option<(Vec<S>, S)> {
    if f.is_async
        || f.is_getter
        || f.is_setter
        || f.is_lazy
        || !f.type_params.is_empty()
        || f.schedule_expr.is_some()
        || f.stub_envs.is_some()
        || f.platform != Platform::Common
        || f.name == "main"
        || is_module_main(&f.name)
    {
        return None;
    }
    let mut ps = Vec::new();
    for p in &f.params {
        if p.is_rest || p.refinement.is_some() {
            return None;
        }
        ps.push(scalar(p.type_ann.as_ref())?);
    }
    Some((ps, scalar(f.return_type.as_ref())?))
}

/// The fast functions of a program, each with its Rust code (the fast
/// function and its usual function, which replaces the plain one).
pub fn plan(program: &Program) -> HashMap<String, String> {
    let mut count: HashMap<&str, usize> = HashMap::new();
    for item in &program.items {
        if let Item::Function(f) = &item.value {
            *count.entry(&f.name).or_default() += 1;
        }
    }
    let mut sigs: Sigs = HashMap::new();
    let mut fns: HashMap<String, &Function> = HashMap::new();
    for item in &program.items {
        if let Item::Function(f) = &item.value {
            if count[f.name.as_str()] != 1 {
                continue;
            }
            if let Some(sig) = candidate(f) {
                sigs.insert(f.name.clone(), sig);
                fns.insert(f.name.clone(), f);
            }
        }
    }
    // A function that calls one which can't be fast can't be either.
    loop {
        let mut code = HashMap::new();
        let mut failed = Vec::new();
        for (name, f) in &fns {
            match emit(f, &sigs) {
                Some(c) => {
                    code.insert(name.clone(), c);
                }
                None => failed.push(name.clone()),
            }
        }
        if failed.is_empty() {
            return code;
        }
        for name in failed {
            sigs.remove(&name);
            fns.remove(&name);
        }
    }
}

struct E<'a> {
    sigs: &'a Sigs,
    ret: S,
    scopes: Vec<HashMap<String, (String, S)>>,
    out: String,
    indent: usize,
    loops: usize,
    n: usize,
    /// Whether statements note their line (`__at`).
    lines: bool,
}

type Fx<T> = Option<T>;

fn emit(f: &Function, sigs: &Sigs) -> Option<String> {
    let (ps, ret) = sigs.get(&f.name)?.clone();
    let mut e = E { sigs, ret, scopes: vec![HashMap::new()], out: String::new(), indent: 1, loops: 0, n: 0, lines: false };
    let mut params = Vec::new();
    for (p, s) in f.params.iter().zip(&ps) {
        let r = e.declare(&p.name, *s);
        params.push(format!("mut {}: {}", r, s.rust()));
    }
    e.line("use elysium_rt::fast::*;");
    // An error leaving it notes the line it was on, as in other functions.
    let file = f.body.statements.first().and_then(|s| crate::error::sources::locate(&s.span)).map(|(p, _, _)| super::rust::shown_path(&p));
    e.lines = file.is_some();
    if e.lines {
        e.line("let mut __at: u32 = 0;");
        e.line(&format!("let __r = (|| -> elysium_rt::fast::F<{}> {{", ret.rust()));
        e.indent += 1;
    }
    e.tail_block(&f.body)?;
    if let Some(file) = &file {
        e.indent -= 1;
        e.line("})();");
        e.line(&format!("elysium_rt::value::traced(__r, {}, {}, __at)", rust_str(&f.name), rust_str(file)));
    }
    let n = ident(&f.name);
    let wrapper_params: Vec<String> = f.params.iter().map(|p| format!("l_{}: V", ident(&p.name))).collect();
    let wrapper_args: Vec<String> = f
        .params
        .iter()
        .zip(&ps)
        .map(|(p, s)| format!("{}(l_{}, {}, {})?", s.arg(), ident(&p.name), rust_str(&f.name), rust_str(&p.name)))
        .collect();
    Some(format!(
        "/// `{name}` on plain {ret} values (a typed fast path).\n#[allow(unused_mut, unused_parens)]\nfn x_{n}({params}) -> elysium_rt::fast::F<{ret}> {{\n{body}}}\n\nfn f_{n}({wparams}) -> R {{\n    use elysium_rt::fast::*;\n    Ok({wrap}(x_{n}({wargs})?))\n}}\n\n",
        name = f.name,
        n = n,
        params = params.join(", "),
        ret = ret.rust(),
        body = e.out,
        wparams = wrapper_params.join(", "),
        wrap = ret.wrap(),
        wargs = wrapper_args.join(", "),
    ))
}

impl<'a> E<'a> {
    fn line(&mut self, t: &str) {
        for _ in 0..self.indent {
            self.out.push_str("    ");
        }
        self.out.push_str(t);
        self.out.push('\n');
    }

    fn declare(&mut self, name: &str, s: S) -> String {
        self.n += 1;
        let r = format!("l_{}_{}", ident(name), self.n);
        self.scopes.last_mut().unwrap().insert(name.to_string(), (r.clone(), s));
        r
    }

    fn local(&self, name: &str) -> Option<(String, S)> {
        self.scopes.iter().rev().find_map(|s| s.get(name).cloned())
    }

    /// `__at = N;` before a statement, for an error's places.
    fn at(&mut self, s: &Node<Stmt>) {
        if self.lines {
            if let Some((_, line, _)) = crate::error::sources::locate(&s.span) {
                self.line(&format!("__at = {};", line));
            }
        }
    }

    fn block(&mut self, b: &Block) -> Fx<()> {
        self.scopes.push(HashMap::new());
        for s in &b.statements {
            self.at(s);
            self.stmt(&s.value)?;
        }
        self.scopes.pop();
        Some(())
    }

    /// A block whose every path gives the function's result.
    fn tail_block(&mut self, b: &Block) -> Fx<()> {
        let (last, rest) = b.statements.split_last()?;
        self.scopes.push(HashMap::new());
        for s in rest {
            self.at(s);
            self.stmt(&s.value)?;
        }
        self.at(last);
        match &last.value {
            Stmt::Expr(e) => {
                let v = self.value(&e.value, self.ret)?;
                self.line(&format!("return Ok({});", v));
            }
            Stmt::Return(Some(_)) => self.stmt(&last.value)?,
            Stmt::If(i) => {
                let i = &i.value;
                let else_block = i.else_block.as_ref()?;
                let c = self.value(&i.condition.value, S::Bool)?;
                self.line(&format!("if {} {{", c));
                self.indent += 1;
                self.tail_block(&i.then_block)?;
                self.indent -= 1;
                self.line("} else {");
                self.indent += 1;
                self.tail_block(else_block)?;
                self.indent -= 1;
                self.line("}");
            }
            _ => return None,
        }
        self.scopes.pop();
        Some(())
    }

    fn stmt(&mut self, s: &Stmt) -> Fx<()> {
        match s {
            Stmt::Let(l) => {
                let l = &l.value;
                let v = l.value.as_ref()?;
                let (t, code) = match &l.type_ann {
                    Some(ann) => {
                        let t = scalar(Some(ann))?;
                        (t, self.value(v, t)?)
                    }
                    None => self.expr(v)?,
                };
                let r = self.declare(&l.name, t);
                self.line(&format!("let mut {}: {} = {};", r, t.rust(), code));
            }
            Stmt::Assign(a) => {
                let Expr::Identifier(name) = &a.value.target.value else { return None };
                let (r, t) = self.local(name)?;
                let v = self.value(&a.value.value.value, t)?;
                self.line(&format!("{} = {};", r, v));
            }
            Stmt::Return(Some(e)) => {
                let v = self.value(&e.value, self.ret)?;
                self.line(&format!("return Ok({});", v));
            }
            Stmt::If(i) => {
                let i = &i.value;
                let c = self.value(&i.condition.value, S::Bool)?;
                self.line(&format!("if {} {{", c));
                self.indent += 1;
                self.block(&i.then_block)?;
                self.indent -= 1;
                if let Some(e) = &i.else_block {
                    self.line("} else {");
                    self.indent += 1;
                    self.block(e)?;
                    self.indent -= 1;
                }
                self.line("}");
            }
            Stmt::While(w) => {
                let w = &w.value;
                let c = self.value(&w.condition.value, S::Bool)?;
                self.line(&format!("while {} {{", c));
                self.indent += 1;
                self.loops += 1;
                self.block(&w.body)?;
                self.loops -= 1;
                self.indent -= 1;
                self.line("}");
            }
            Stmt::Break(_) if self.loops > 0 => self.line("break;"),
            Stmt::Continue(_) if self.loops > 0 => self.line("continue;"),
            Stmt::Expr(e) => {
                let (_, code) = self.expr(&e.value)?;
                self.line(&format!("let _ = {};", code));
            }
            _ => return None,
        }
        Some(())
    }

    /// `e` as a value of type `want` (the checker allows no other).
    fn value(&mut self, e: &Expr, want: S) -> Fx<String> {
        let (t, code) = self.expr(e)?;
        if t == want { Some(code) } else { None }
    }

    fn expr(&mut self, e: &Expr) -> Fx<(S, String)> {
        Some(match e {
            Expr::Literal(l) => match &l.value {
                Literal::Int(n) => (S::Int, format!("{}_i64", n)),
                Literal::Float(f) => (S::Float, float_text(*f)),
                Literal::Bool(b) => (S::Bool, b.to_string()),
                _ => return None,
            },
            Expr::Identifier(name) => {
                let (r, t) = self.local(name)?;
                (t, r)
            }
            Expr::UnaryOp { op, operand } => {
                let (t, a) = self.expr(&operand.value)?;
                match (op, t) {
                    (UnaryOpKind::Neg, S::Int) => (S::Int, format!("ineg({})?", a)),
                    (UnaryOpKind::Neg, S::Float) => (S::Float, format!("(-{})", a)),
                    (UnaryOpKind::Not, S::Bool) => (S::Bool, format!("(!{})", a)),
                    _ => return None,
                }
            }
            Expr::BinaryOp { op, left, right } => self.binary(*op, &left.value, &right.value)?,
            // Methods on numbers, as `value.rs` does them.
            Expr::MethodCall { object, method, args } => {
                let (t, x) = self.expr(&object.value)?;
                let one = |e: &mut Self| -> Fx<String> {
                    match args.as_slice() {
                        [a] => e.value(&a.value, t),
                        _ => None,
                    }
                };
                if !matches!(method.as_str(), "min" | "max") && !args.is_empty() {
                    return None;
                }
                match (t, method.as_str()) {
                    (S::Int, "toFloat") => (S::Float, format!("({} as f64)", x)),
                    (S::Int, "abs") => (S::Int, format!("iabs({})?", x)),
                    (S::Int, "min") => (S::Int, format!("{}.min({})", x, one(self)?)),
                    (S::Int, "max") => (S::Int, format!("{}.max({})", x, one(self)?)),
                    (S::Float, "abs") => (S::Float, format!("{}.abs()", x)),
                    (S::Float, "toInt") => (S::Int, format!("whole({}.trunc())?", x)),
                    (S::Float, "round") => (S::Int, format!("whole({}.round())?", x)),
                    (S::Float, "floor") => (S::Int, format!("whole({}.floor())?", x)),
                    (S::Float, "ceil") => (S::Int, format!("whole({}.ceil())?", x)),
                    (S::Float, "isNaN") => (S::Bool, format!("{}.is_nan()", x)),
                    (S::Float, "min") => (S::Float, format!("fmin({}, {})", x, one(self)?)),
                    (S::Float, "max") => (S::Float, format!("fmax({}, {})", x, one(self)?)),
                    _ => return None,
                }
            }
            Expr::IfThenElse { condition, then_expr, else_expr } => {
                let c = self.value(&condition.value, S::Bool)?;
                let (t, a) = self.expr(&then_expr.value)?;
                let (u, b) = self.expr(&else_expr.as_ref()?.value)?;
                if t != u {
                    return None;
                }
                (t, format!("(if {} {{ {} }} else {{ {} }})", c, a, b))
            }
            Expr::Call { callee, args } => {
                let Expr::Identifier(name) = &callee.value else { return None };
                if self.local(name).is_some() {
                    return None;
                }
                let (ps, ret) = self.sigs.get(name)?.clone();
                if ps.len() != args.len() {
                    return None;
                }
                let mut vs = Vec::new();
                for (a, p) in args.iter().zip(&ps) {
                    vs.push(self.value(&a.value, *p)?);
                }
                (ret, format!("x_{}({})?", ident(name), vs.join(", ")))
            }
            _ => return None,
        })
    }

    fn binary(&mut self, op: BinaryOpKind, l: &Expr, r: &Expr) -> Fx<(S, String)> {
        use BinaryOpKind::*;
        let (lt, a) = self.expr(l)?;
        let (rt, b) = self.expr(r)?;
        if matches!(op, And | Or) {
            if lt != S::Bool || rt != S::Bool {
                return None;
            }
            let o = if op == And { "&&" } else { "||" };
            return Some((S::Bool, format!("({} {} {})", a, o, b)));
        }
        if lt == S::Bool || rt == S::Bool {
            return match op {
                Eq | Ne if lt == rt => Some((S::Bool, format!("({} {} {})", a, if op == Eq { "==" } else { "!=" }, b))),
                _ => None,
            };
        }
        // A whole number and a decimal: the whole number widens.
        let (t, a, b) = match (lt, rt) {
            (S::Int, S::Int) => (S::Int, a, b),
            (S::Float, S::Float) => (S::Float, a, b),
            (S::Int, S::Float) => (S::Float, format!("({} as f64)", a), b),
            (S::Float, S::Int) => (S::Float, a, format!("({} as f64)", b)),
            _ => return None,
        };
        Some(match (t, op) {
            (S::Int, Add) => (S::Int, format!("iadd({}, {})?", a, b)),
            (S::Int, Sub) => (S::Int, format!("isub({}, {})?", a, b)),
            (S::Int, Mul) => (S::Int, format!("imul({}, {})?", a, b)),
            (S::Int, Div) => (S::Int, format!("idiv({}, {})?", a, b)),
            (S::Int, Mod) => (S::Int, format!("irem({}, {})?", a, b)),
            (S::Float, Add) => (S::Float, format!("({} + {})", a, b)),
            (S::Float, Sub) => (S::Float, format!("({} - {})", a, b)),
            (S::Float, Mul) => (S::Float, format!("({} * {})", a, b)),
            (S::Float, Div) => (S::Float, format!("({} / {})", a, b)),
            (S::Float, Mod) => (S::Float, format!("({} % {})", a, b)),
            (S::Int, Eq) | (S::Float, Eq) => (S::Bool, format!("({} == {})", a, b)),
            (S::Int, Ne) | (S::Float, Ne) => (S::Bool, format!("({} != {})", a, b)),
            (S::Int, Lt) => (S::Bool, format!("({} < {})", a, b)),
            (S::Int, Gt) => (S::Bool, format!("({} > {})", a, b)),
            (S::Int, Le) => (S::Bool, format!("({} <= {})", a, b)),
            (S::Int, Ge) => (S::Bool, format!("({} >= {})", a, b)),
            // Decimals compare as IEEE says (false with NaN), like the values.
            (S::Float, Lt) => (S::Bool, format!("({} < {})", a, b)),
            (S::Float, Gt) => (S::Bool, format!("({} > {})", a, b)),
            (S::Float, Le) => (S::Bool, format!("({} <= {})", a, b)),
            (S::Float, Ge) => (S::Bool, format!("({} >= {})", a, b)),
            _ => return None,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fast(src: &str) -> Vec<String> {
        let program = crate::frontend::parser::Parser::new(src).parse_program().unwrap();
        let mut names: Vec<String> = plan(&program).into_keys().collect();
        names.sort();
        names
    }

    #[test]
    fn only_number_functions_get_a_fast_path() {
        let src = "
func fib(n: Int) -> Int { if n < 2 { return n } return fib(n - 1) + fib(n - 2) }
func area(w: Float, h: Float) -> Float { w * h }
func big(x: Int) -> Bool { x > 10 && area(1.0, 2.0) > 1.0 }
func untyped(x) -> Int { x }
func shows(x: Int) -> Int { print(x)  x }
func callsShows(x: Int) -> Int { shows(x) + 1 }
func text(x: Int) -> String { \"a\" }
func maybe(x: Int) -> Int { if x > 0 { return 1 } }
";
        assert_eq!(fast(src), ["area", "big", "fib"]);
    }

    #[test]
    fn the_fast_path_keeps_the_checks() {
        let src = "func f(a: Int, b: Int) -> Int { a / b + a * b - -a }";
        let program = crate::frontend::parser::Parser::new(src).parse_program().unwrap();
        let code = &plan(&program)["f"];
        for check in ["idiv(", "imul(", "isub(", "iadd(", "ineg("] {
            assert!(code.contains(check), "{} in {}", check, code);
        }
        // The usual function unwraps the values and calls the fast one.
        assert!(code.contains("fn f_f(l_a: V, l_b: V) -> R"));
        assert!(code.contains("arg_int(l_a, \"f\", \"a\")?"));
    }
}
