//! Minifying a page's script (swc's minifier): shorter names, no spaces or
//! comments, code that can't run taken out. It also says, for each place in
//! the result, which line of the code it was given that place came from, so
//! the page's source map can still point at the `.ely` lines.

use swc_core::common::{sync::Lrc, FileName, Globals, Mark, SourceMap, GLOBALS};
use swc_core::ecma::ast::{EsVersion, Expr, ExprStmt, ParenExpr, Program};
use swc_core::ecma::codegen::{text_writer::JsWriter, Config, Emitter};
use swc_core::ecma::minifier::option::{CompressOptions, ExtraOptions, MangleOptions, MinifyOptions};
use swc_core::ecma::minifier::optimize;
use swc_core::ecma::parser::{parse_file_as_module, EsSyntax, Syntax};
use swc_core::ecma::transforms::base::{fixer::fixer, resolver};
use swc_core::ecma::visit::{VisitMut, VisitMutWith};

/// A place in the minified code: (line, column in UTF-16 units, line of the
/// code it came from), all counted from 0.
pub type Point = (u32, u32, usize);

pub struct Minified {
    pub code: String,
    pub points: Vec<Point>,
}

/// Minifies `code`, an ES module (a page's `app.js`).
pub fn minify(code: &str) -> Result<Minified, String> {
    let cm: Lrc<SourceMap> = Default::default();
    let fm = cm.new_source_file(Lrc::new(FileName::Anon), code.to_string());
    let mut errors = Vec::new();
    let module = parse_file_as_module(&fm, Syntax::Es(EsSyntax::default()), EsVersion::latest(), None, &mut errors)
        .map_err(|e| format!("couldn't read the generated JavaScript to minify it: {:?}", e.kind()))?;
    GLOBALS.set(&Globals::new(), || {
        let unresolved_mark = Mark::new();
        let top_level_mark = Mark::new();
        let mut program = Program::Module(module);
        program.visit_mut_with(&mut resolver(unresolved_mark, top_level_mark, false));
        let options = MinifyOptions {
            // collapse_vars and inline are off: each moved `let b = g()` into
            // an `a && b` that reads it (inline after inlining the function
            // it's in), so g() wasn't called when a was false (gap 114).
            compress: Some(CompressOptions { module: true, collapse_vars: false, inline: 0, ..Default::default() }),
            mangle: Some(MangleOptions { top_level: Some(true), ..Default::default() }),
            ..Default::default()
        };
        let extra = ExtraOptions { unresolved_mark, top_level_mark, mangle_name_cache: None };
        let mut program = optimize(program, cm.clone(), None, None, &options, &extra);
        program.visit_mut_with(&mut fixer(None));
        program.visit_mut_with(&mut StatementStarts);

        let mut out = Vec::new();
        let mut map = Vec::new();
        {
            let mut emitter = Emitter {
                cfg: Config::default().with_minify(true),
                cm: cm.clone(),
                comments: None,
                wr: JsWriter::new(cm.clone(), "\n", &mut out, Some(&mut map)),
            };
            emitter.emit_program(&program).map_err(|e| format!("couldn't write the minified JavaScript: {}", e))?;
        }
        let code = String::from_utf8(out).map_err(|e| e.to_string())?;
        let mut points: Vec<Point> = map
            .iter()
            .filter(|(pos, _)| !pos.is_dummy())
            .map(|(pos, at)| (at.line, at.col, cm.lookup_char_pos(*pos).line.saturating_sub(1)))
            .collect();
        points.sort();
        points.dedup_by_key(|p| (p.0, p.1));
        // Never hand on a script the browser would refuse.
        let check = cm.new_source_file(Lrc::new(FileName::Anon), code.clone());
        let mut errors = Vec::new();
        if let Err(e) = parse_file_as_module(&check, Syntax::Es(EsSyntax::default()), EsVersion::latest(), None, &mut errors) {
            return Err(format!(
                "the minified JavaScript doesn't parse ({:?}); this is a bug in Elysium's --release build: please report it. A build without --release works",
                e.kind()
            ));
        }
        Ok(Minified { code, points })
    })
}

/// A statement can't start with `function`, `class` or `{`: they'd be read
/// as a declaration or a block. The minifier can leave one there (a function
/// it inlined, called at once, starting a loop's body), so such a statement's
/// expression goes in brackets.
struct StatementStarts;

impl VisitMut for StatementStarts {
    fn visit_mut_expr_stmt(&mut self, s: &mut ExprStmt) {
        s.visit_mut_children_with(self);
        if starts_badly(&s.expr) {
            let inner = std::mem::replace(&mut s.expr, Box::new(Expr::Invalid(Default::default())));
            s.expr = Box::new(Expr::Paren(ParenExpr { span: Default::default(), expr: inner }));
        }
    }
}

/// Whether the leftmost part of `e`, as written out, is a function, a class or an object.
fn starts_badly(e: &Expr) -> bool {
    match e {
        Expr::Fn(_) | Expr::Class(_) | Expr::Object(_) => true,
        Expr::Bin(b) => starts_badly(&b.left),
        Expr::Seq(s) => s.exprs.first().is_some_and(|x| starts_badly(x)),
        Expr::Cond(c) => starts_badly(&c.test),
        Expr::Call(c) => match &c.callee {
            swc_core::ecma::ast::Callee::Expr(x) => starts_badly(x),
            _ => false,
        },
        Expr::Member(m) => starts_badly(&m.obj),
        Expr::TaggedTpl(t) => starts_badly(&t.tag),
        Expr::Update(u) => !u.prefix && starts_badly(&u.arg),
        Expr::Assign(a) => match &a.left {
            swc_core::ecma::ast::AssignTarget::Simple(swc_core::ecma::ast::SimpleAssignTarget::Member(m)) => starts_badly(&m.obj),
            _ => false,
        },
        Expr::OptChain(o) => match &*o.base {
            swc_core::ecma::ast::OptChainBase::Member(m) => starts_badly(&m.obj),
            swc_core::ecma::ast::OptChainBase::Call(c) => starts_badly(&c.callee),
        },
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A value given a name before another call keeps its place: the second
    /// call runs even when the first value is false (gap 114: `let a = f()`,
    /// `let b = g()`, `a && b` was folded into `f() && g()`).
    #[test]
    fn calls_named_before_an_and_all_run() {
        let code = "const __ely = globalThis.__elyTest = { iadd: (a, b) => a + b };\nlet calls;\nfunction probe(n) {\n  calls = __ely.iadd(calls, 1);\n  return (n > 5);\n}\nfunction both() {\n  let a = probe(1);\n  let b = probe(2);\n  return (a && b);\n}\nclass App {\n  render() { return ((\"\" + both()) + \" \") + calls; }\n}\ncalls = 0;\nconsole.log(new App().render());\n";
        let m = minify(code).unwrap();
        let Ok(out) = std::process::Command::new("node").args(["--input-type=module", "-e", &m.code]).output() else { return };
        assert_eq!(String::from_utf8_lossy(&out.stdout).trim(), "false 2", "{}", m.code);
    }

    #[test]
    fn it_gets_shorter_and_still_says_where_code_came_from() {
        let code = "// a comment\nfunction addNumbers(first, second) {\n  const total = first + second;\n  return total;\n}\nconsole.log(addNumbers(1, 2));\n";
        let m = minify(code).unwrap();
        assert!(m.code.len() < code.len() / 2, "{}", m.code);
        assert!(!m.code.contains("addNumbers") && !m.code.contains("comment"), "{}", m.code);
        // Every point comes from one of the lines given.
        assert!(!m.points.is_empty() && m.points.iter().all(|p| p.2 < 6), "{:?}", m.points);
    }

    /// An inlined function called at the start of a loop's body stays in
    /// brackets (a statement starting with `function` doesn't parse).
    #[test]
    fn a_function_never_starts_a_statement() {
        let code = "let n = 0; const xs = [1, 2];\nfunction near(t) { let lot = [0, 4]; return t > lot[0] && t < lot[1]; }\nexport function draw(want) { for (const t of xs) { if (near(t) === want) n += 1; } return n; }\n";
        let small = minify(code).unwrap();
        assert!(!small.code.contains(")function") && !small.code.contains(";function("), "{}", small.code);
    }
}
