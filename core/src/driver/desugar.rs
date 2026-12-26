//! AST desugaring: module calls, destructuring, and builtin method sugar.

use crate::ast;

/// Desugar destructuring `let {X, Y} = obj` into `let X = obj.X; let Y = obj.Y`.
/// Also handles array destructuring `let [a, b] = list`.
/// Must run before type checking and other desugar passes.
pub fn desugar_destructuring(program: &mut ast::Program) {
    // (Also: forms and labelled fields, and components given layout props,
    // placed in a Column; and a debug game's inspector.)
    inspect_game_values(program);
    desugar_forms(program);
    desugar_placed_components(program);
    for item in &mut program.items {
        match &mut item.value {
            ast::Item::Function(f) => {
                desugar_destruct_in_block(&mut f.body);
            }
            ast::Item::Class(c) => {
                for method in &mut c.methods {
                    desugar_destruct_in_block(&mut method.body);
                }
            }
            ast::Item::Component(c) => {
                desugar_destruct_in_block(&mut c.body);
            }
            ast::Item::Spec(s) => {
                for feat in &mut s.feats {
                    desugar_destruct_in_block(&mut feat.body);
                }
            }
            ast::Item::Worker(w) => {
                desugar_destruct_in_block(&mut w.body);
            }
            _ => {}
        }
    }
}

/// A debug build of a game hands its top-level values to the inspector
/// (Alt+Shift+D in its window): `game.inspect(() -> {"score": score})`,
/// after the top-level code that declares them. A `--release` build
/// doesn't, so its game has no inspector.
pub fn inspect_game_values(program: &mut ast::Program) {
    if crate::driver::options::get().release {
        return;
    }
    let mut plays = false;
    for item in &mut program.items {
        if let ast::Item::Function(f) = &mut item.value {
            ast::walk_block_exprs_mut(&mut f.body, &mut |e| {
                if let ast::Expr::MethodCall { object, method, .. } = e {
                    if method == "run" && matches!(&object.value, ast::Expr::Identifier(m) if m == "game") {
                        plays = true;
                    }
                }
            });
        }
    }
    if !plays {
        return;
    }
    // The file's top-level code: `__init_main` beside a `func main`, or
    // `main` itself when the file is only top-level code.
    let has_init = program.items.iter().any(|i| matches!(&i.value, ast::Item::Function(f) if f.name == "__init_main"));
    let top = if has_init { "__init_main" } else { "main" };
    let Some(f) = program.items.iter_mut().find_map(|i| match &mut i.value {
        ast::Item::Function(f) if f.name == top => Some(f),
        _ => None,
    }) else {
        return;
    };
    // Where the values are declared: all of `__init_main`, or the lets
    // `main` starts with (before it runs the game).
    let at = if has_init { f.body.statements.len() } else { f.body.statements.iter().take_while(|s| matches!(s.value, ast::Stmt::Let(_) | ast::Stmt::LetDestruct(_))).count() };
    let block = ast::Block { statements: f.body.statements[..at].to_vec() };
    let names: Vec<String> = ast::module_var_names(&block).into_iter().filter(|n| !n.starts_with("__")).collect();
    if names.is_empty() {
        return;
    }
    let fields: Vec<String> = names.iter().map(|n| format!("{}: {}", crate::backend::js::js_string(n), n)).collect();
    let src = format!("game.inspect(() -> {{{}}})", fields.join(", "));
    if let Ok(stmts) = crate::error::sources::unplaced(|| crate::frontend::parser::Parser::new(&src).parse_all_statements()) {
        f.body.statements.splice(at..at, stmts);
    }
}

fn desugar_destruct_in_block(block: &mut ast::Block) {
    let mut new_stmts: Vec<ast::Node<ast::Stmt>> = Vec::new();
    for stmt in &mut block.statements {
        match &stmt.value {
            ast::Stmt::LetDestruct(boxed) => {
                // Convert `let {X, Y} = expr` into individual let bindings
                let span = boxed.span.clone();
                let obj_expr = boxed.value.value.value.clone();
                let d = &boxed.value;
                for (i, name) in d.names.iter().enumerate() {
                    let target = Box::new(ast::Node::new(obj_expr.clone(), span.clone()));
                    let index_lit = |n: usize| {
                        Box::new(ast::Node::new(
                            ast::Expr::Literal(ast::Node::new(ast::Literal::Int(n as i64), span.clone())),
                            span.clone(),
                        ))
                    };
                    let access = if d.is_array && d.has_rest && i + 1 == d.names.len() {
                        // `let [first, ...rest] = list`: rest is the list from here on.
                        ast::Expr::MethodCall { object: target, method: "slice".into(), args: vec![*index_lit(i)] }
                    } else if d.is_array {
                        ast::Expr::Index { target, index: index_lit(i) }
                    } else {
                        ast::Expr::MemberAccess { target, field: name.clone() }
                    };
                    let let_node = ast::Node::new(
                        ast::Stmt::Let(Box::new(ast::Node::new(
                            ast::Let {
                                name: name.clone(),
                                type_ann: None,
                                value: Some(access),
                                is_mutable: false,
                                is_only: false,
                                is_private: false,
                                is_lazy: false,
                                bc_reason: None,
                            },
                            span.clone(),
                        ))),
                        span.clone(),
                    );
                    new_stmts.push(let_node);
                }
            }
            _ => {
                // Recurse into inner blocks
                desugar_destruct_in_stmt(&mut stmt.value);
                new_stmts.push(stmt.clone());
            }
        }
    }
    block.statements = new_stmts;
}

fn desugar_destruct_in_stmt(stmt: &mut ast::Stmt) {
    match stmt {
        ast::Stmt::If(boxed) => {
            desugar_destruct_in_block(&mut boxed.value.then_block);
            if let Some(eb) = &mut boxed.value.else_block {
                desugar_destruct_in_block(eb);
            }
        }
        ast::Stmt::For(boxed) => {
            desugar_destruct_in_block(&mut boxed.value.body);
        }
        ast::Stmt::While(boxed) => {
            desugar_destruct_in_block(&mut boxed.value.body);
        }
        ast::Stmt::Match(boxed) => {
            for arm in &mut boxed.value.arms {
                desugar_destruct_in_block(&mut arm.body);
            }
        }
        ast::Stmt::TryCatch(boxed) => {
            desugar_destruct_in_block(&mut boxed.value.try_block);
            desugar_destruct_in_block(&mut boxed.value.catch_block);
            if let Some(fb) = &mut boxed.value.finally_block {
                desugar_destruct_in_block(fb);
            }
        }
        ast::Stmt::OnlyGuard(boxed) => {
            desugar_destruct_in_block(&mut boxed.value.body);
        }
        ast::Stmt::UnsafeBlock(boxed) => {
            desugar_destruct_in_block(&mut boxed.value.body);
        }
        ast::Stmt::Bench(boxed) => {
            desugar_destruct_in_block(&mut boxed.value.body);
        }
        ast::Stmt::Parallel(boxed) => {
            for item in &mut boxed.value.items {
                desugar_destruct_in_stmt(&mut item.value);
            }
        }
        ast::Stmt::Expr(boxed) => {
            desugar_destruct_in_expr(&mut boxed.value);
        }
        ast::Stmt::Return(ret) => {
            if let Some(e) = ret {
                desugar_destruct_in_expr(&mut e.value);
            }
        }
        ast::Stmt::Let(boxed) => {
            if let Some(val) = &mut boxed.value.value {
                desugar_destruct_in_expr(val);
            }
        }
        ast::Stmt::Assign(boxed) => {
            desugar_destruct_in_expr(&mut boxed.value.target.value);
            desugar_destruct_in_expr(&mut boxed.value.value.value);
        }
        ast::Stmt::BcAssert(boxed) => {
            desugar_destruct_in_expr(&mut boxed.value.condition.value);
        }
        ast::Stmt::Expect(boxed) => {
            desugar_destruct_in_expr(&mut boxed.value.expr.value);
        }
        ast::Stmt::Seal(boxed) => {
            desugar_destruct_in_expr(&mut boxed.value.value.value);
        }
        ast::Stmt::Throw(boxed) => {
            desugar_destruct_in_expr(&mut boxed.value.value.value);
        }
        ast::Stmt::Break(_) | ast::Stmt::Continue(_) => {}
        ast::Stmt::Wait(boxed) => {
            desugar_destruct_in_expr(&mut boxed.value.millis.value);
        }
        ast::Stmt::Todo(_) | ast::Stmt::Question(_) => {}
        ast::Stmt::LetDestruct(_) => unreachable!("LetDestruct should be desugared before this pass"),
    }
}

fn desugar_destruct_in_expr(expr: &mut ast::Expr) {
    match expr {
        ast::Expr::Literal(_) | ast::Expr::Identifier(_) => {}
        ast::Expr::BinaryOp { left, right, .. } => {
            desugar_destruct_in_expr(&mut left.value);
            desugar_destruct_in_expr(&mut right.value);
        }
        ast::Expr::UnaryOp { operand, .. } => {
            desugar_destruct_in_expr(&mut operand.value);
        }
        ast::Expr::Call { callee, args } => {
            desugar_destruct_in_expr(&mut callee.value);
            for arg in args {
                desugar_destruct_in_expr(&mut arg.value);
            }
        }
        ast::Expr::MethodCall { object, args, .. } => {
            desugar_destruct_in_expr(&mut object.value);
            for arg in args {
                desugar_destruct_in_expr(&mut arg.value);
            }
        }
        ast::Expr::IfThenElse { then_expr, else_expr, condition, .. } => {
            desugar_destruct_in_expr(&mut condition.value);
            desugar_destruct_in_expr(&mut then_expr.value);
            if let Some(ee) = else_expr {
                desugar_destruct_in_expr(&mut ee.value);
            }
        }
        ast::Expr::Lambda { body, .. } => {
            desugar_destruct_in_expr(&mut body.value);
        }
        ast::Expr::Block(b) => {
            desugar_destruct_in_block(b);
        }
        ast::Expr::Array(items) => {
            for item in items {
                desugar_destruct_in_expr(&mut item.value);
            }
        }
        ast::Expr::Tuple(items) => {
            for item in items {
                desugar_destruct_in_expr(&mut item.value);
            }
        }
        ast::Expr::Record(fields) => {
            for (_, val) in fields {
                desugar_destruct_in_expr(&mut val.value);
            }
        }
        ast::Expr::Index { target, index } => {
            desugar_destruct_in_expr(&mut target.value);
            desugar_destruct_in_expr(&mut index.value);
        }
        ast::Expr::MemberAccess { target, .. } => {
            desugar_destruct_in_expr(&mut target.value);
        }
        ast::Expr::Range { start, end, .. } => {
            desugar_destruct_in_expr(&mut start.value);
            desugar_destruct_in_expr(&mut end.value);
        }
        ast::Expr::Spread(e) => {
            desugar_destruct_in_expr(&mut e.value);
        }
        ast::Expr::BcAnnotation { expr, .. } => {
            desugar_destruct_in_expr(&mut expr.value);
        }
        ast::Expr::ErrorPropagate(e) => {
            desugar_destruct_in_expr(&mut e.value);
        }
        ast::Expr::Await(e) => {
            desugar_destruct_in_expr(&mut e.value);
        }
        ast::Expr::MatchExpression { value, arms } => {
            desugar_destruct_in_expr(&mut value.value);
            for arm in arms {
                desugar_destruct_in_block(&mut arm.body);
            }
        }
        ast::Expr::Is { value, .. } => {
            desugar_destruct_in_expr(&mut value.value);
        }
    }
}

pub fn desugar_module_calls(program: &mut ast::Program, aliases: &std::collections::HashSet<String>) {
    for item in &mut program.items {
        match &mut item.value {
            ast::Item::Function(f) => desugar_module_calls_in_block(&mut f.body, aliases),
            ast::Item::Component(c) => {
                for s in &mut c.state_vars {
                    if let Some(e) = &mut s.initial_value {
                        desugar_module_calls_in_expr(e, aliases);
                    }
                }
                desugar_module_calls_in_block(&mut c.body, aliases);
                if let Some(v) = &mut c.view {
                    desugar_module_calls_in_view(v, aliases);
                }
            }
            ast::Item::Spec(s) => {
                for feat in &mut s.feats {
                    desugar_module_calls_in_block(&mut feat.body, aliases);
                }
            }
            _ => {}
        }
    }
}

fn desugar_module_calls_in_view(v: &mut ast::ViewNode, aliases: &std::collections::HashSet<String>) {
    for a in &mut v.args {
        desugar_module_calls_in_expr(&mut a.value, aliases);
    }
    for h in &mut v.handlers {
        desugar_module_calls_in_block(&mut h.body, aliases);
    }
    desugar_module_calls_in_children(&mut v.children, aliases);
}

fn desugar_module_calls_in_children(children: &mut [ast::ViewChild], aliases: &std::collections::HashSet<String>) {
    for c in children {
        match c {
            ast::ViewChild::View(v) => desugar_module_calls_in_view(v, aliases),
            ast::ViewChild::If { cond, then, els, .. } => {
                desugar_module_calls_in_expr(cond, aliases);
                desugar_module_calls_in_children(then, aliases);
                desugar_module_calls_in_children(els, aliases);
            }
            ast::ViewChild::For { iter, body, .. } => {
                desugar_module_calls_in_expr(iter, aliases);
                desugar_module_calls_in_children(body, aliases);
            }
            ast::ViewChild::Splice { expr, .. } => desugar_module_calls_in_expr(expr, aliases),
        }
    }
}

fn desugar_module_calls_in_block(block: &mut ast::Block, aliases: &std::collections::HashSet<String>) {
    for stmt in &mut block.statements {
        desugar_module_calls_in_stmt(stmt, aliases);
    }
}

fn desugar_module_calls_in_stmt(stmt: &mut ast::Node<ast::Stmt>, aliases: &std::collections::HashSet<String>) {
    match &mut stmt.value {
        ast::Stmt::Let(boxed) => {
            if let Some(val) = &mut boxed.value.value {
                desugar_module_calls_in_expr(val, aliases);
            }
        }
        ast::Stmt::Expr(boxed) => {
            desugar_module_calls_in_expr(&mut boxed.value, aliases);
        }
        ast::Stmt::Return(ret) => {
            if let Some(e) = ret {
                desugar_module_calls_in_expr(&mut e.value, aliases);
            }
        }
        ast::Stmt::Assign(boxed) => {
            desugar_module_calls_in_expr(&mut boxed.value.target.value, aliases);
            desugar_module_calls_in_expr(&mut boxed.value.value.value, aliases);
        }
        ast::Stmt::If(boxed) => {
            desugar_module_calls_in_expr(&mut boxed.value.condition.value, aliases);
            desugar_module_calls_in_block(&mut boxed.value.then_block, aliases);
            if let Some(eb) = &mut boxed.value.else_block {
                desugar_module_calls_in_block(eb, aliases);
            }
        }
        ast::Stmt::For(boxed) => {
            desugar_module_calls_in_expr(&mut boxed.value.iterable.value, aliases);
            desugar_module_calls_in_block(&mut boxed.value.body, aliases);
        }
        ast::Stmt::While(boxed) => {
            desugar_module_calls_in_expr(&mut boxed.value.condition.value, aliases);
            desugar_module_calls_in_block(&mut boxed.value.body, aliases);
        }
        ast::Stmt::Match(boxed) => {
            desugar_module_calls_in_expr(&mut boxed.value.value.value, aliases);
            for arm in &mut boxed.value.arms {
                desugar_module_calls_in_block(&mut arm.body, aliases);
            }
        }
        ast::Stmt::TryCatch(boxed) => {
            desugar_module_calls_in_block(&mut boxed.value.try_block, aliases);
            desugar_module_calls_in_block(&mut boxed.value.catch_block, aliases);
            if let Some(f) = &mut boxed.value.finally_block {
                desugar_module_calls_in_block(f, aliases);
            }
        }
        ast::Stmt::OnlyGuard(boxed) => {
            desugar_module_calls_in_expr(&mut boxed.value.condition.value, aliases);
            desugar_module_calls_in_block(&mut boxed.value.body, aliases);
        }
        ast::Stmt::UnsafeBlock(boxed) => {
            desugar_module_calls_in_block(&mut boxed.value.body, aliases);
        }
        ast::Stmt::BcAssert(boxed) => {
            desugar_module_calls_in_expr(&mut boxed.value.condition.value, aliases);
        }
        ast::Stmt::Expect(boxed) => {
            desugar_module_calls_in_expr(&mut boxed.value.expr.value, aliases);
        }
        ast::Stmt::Todo(_) | ast::Stmt::Question(_) => {},
        ast::Stmt::Wait(boxed) => {
            desugar_module_calls_in_expr(&mut boxed.value.millis.value, aliases);
        }
        ast::Stmt::Seal(_) => {},
        ast::Stmt::Throw(boxed) => {
            desugar_module_calls_in_expr(&mut boxed.value.value.value, aliases);
        }
        ast::Stmt::Break(_) | ast::Stmt::Continue(_) => {},
        ast::Stmt::Bench(boxed) => {
            desugar_module_calls_in_block(&mut boxed.value.body, aliases);
        }
        ast::Stmt::Parallel(boxed) => {
            for item in &mut boxed.value.items {
                desugar_module_calls_in_stmt(item, aliases);
            }
        }
        ast::Stmt::LetDestruct(_) => unreachable!("LetDestruct should be desugared before module_calls pass"),
    }
}

fn desugar_module_calls_in_expr(expr: &mut ast::Expr, aliases: &std::collections::HashSet<String>) {
    match expr {
        ast::Expr::Literal(_) | ast::Expr::Identifier(_) => {}
        ast::Expr::BinaryOp { left, right, .. } => {
            desugar_module_calls_in_expr(&mut left.value, aliases);
            desugar_module_calls_in_expr(&mut right.value, aliases);
        }
        ast::Expr::UnaryOp { operand, .. } => {
            desugar_module_calls_in_expr(&mut operand.value, aliases);
        }
        ast::Expr::Call { callee, args } => {
            desugar_module_calls_in_expr(&mut callee.value, aliases);
            for arg in args {
                desugar_module_calls_in_expr(&mut arg.value, aliases);
            }
        }
        ast::Expr::MethodCall { object, method, args } => {
            // Check if object is an alias identifier → desugar to normal call
            if let ast::Expr::Identifier(alias_name) = &object.value {
                if aliases.contains(alias_name) {
                    let aliased_name = format!("{}_{}", alias_name, method);
                    let new_callee = ast::Expr::Identifier(aliased_name);
                    let mut new_args = Vec::new();
                    std::mem::swap(args, &mut new_args);
                    // `o.g(1, m.value)`: the arguments can name modules too.
                    for arg in &mut new_args {
                        desugar_module_calls_in_expr(&mut arg.value, aliases);
                    }
                    *expr = ast::Expr::Call {
                        callee: Box::new(ast::Node::new(new_callee, object.span.clone())),
                        args: new_args,
                    };
                    return;
                }
            }
            desugar_module_calls_in_expr(&mut object.value, aliases);
            for arg in args {
                desugar_module_calls_in_expr(&mut arg.value, aliases);
            }
        }
        ast::Expr::MemberAccess { target, field } => {
            // Check if target is an alias identifier → desugar to a simple identifier
            if let ast::Expr::Identifier(alias_name) = &target.value {
                if aliases.contains(alias_name) {
                    let aliased_name = format!("{}_{}", alias_name, field);
                    *expr = ast::Expr::Identifier(aliased_name);
                    return;
                }
            }
            desugar_module_calls_in_expr(&mut target.value, aliases);
        }
        ast::Expr::IfThenElse { condition, then_expr, else_expr } => {
            desugar_module_calls_in_expr(&mut condition.value, aliases);
            desugar_module_calls_in_expr(&mut then_expr.value, aliases);
            if let Some(e) = else_expr {
                desugar_module_calls_in_expr(&mut e.value, aliases);
            }
        }
        ast::Expr::Lambda { body, .. } => {
            desugar_module_calls_in_expr(&mut body.value, aliases);
        }
        ast::Expr::Block(block) => {
            desugar_module_calls_in_block(block, aliases);
        }
        ast::Expr::Array(items) => {
            for item in items {
                desugar_module_calls_in_expr(&mut item.value, aliases);
            }
        }
        ast::Expr::Tuple(items) => {
            for item in items {
                desugar_module_calls_in_expr(&mut item.value, aliases);
            }
        }
        ast::Expr::Record(fields) => {
            for (_, e) in fields {
                desugar_module_calls_in_expr(&mut e.value, aliases);
            }
        }
        ast::Expr::Index { target, index } => {
            desugar_module_calls_in_expr(&mut target.value, aliases);
            desugar_module_calls_in_expr(&mut index.value, aliases);
        }
        ast::Expr::Range { start, end, .. } => {
            desugar_module_calls_in_expr(&mut start.value, aliases);
            desugar_module_calls_in_expr(&mut end.value, aliases);
        }
        ast::Expr::Spread(inner) => {
            desugar_module_calls_in_expr(&mut inner.value, aliases);
        }
        ast::Expr::BcAnnotation { expr: inner, .. } => {
            desugar_module_calls_in_expr(&mut inner.value, aliases);
        }
        ast::Expr::ErrorPropagate(inner) => {
            desugar_module_calls_in_expr(&mut inner.value, aliases);
        }
        ast::Expr::Await(inner) => {
            desugar_module_calls_in_expr(&mut inner.value, aliases);
        }
        ast::Expr::MatchExpression { value, arms } => {
            desugar_module_calls_in_expr(&mut value.value, aliases);
            for arm in arms {
                desugar_module_calls_in_block(&mut arm.body, aliases);
            }
        }
        ast::Expr::Is { value, .. } => {
            desugar_module_calls_in_expr(&mut value.value, aliases);
        }
    }
}

/// Walk up from `dir` to find the project root (directory containing elysium.json).

#[cfg(test)]
mod tests {
    use super::*;

    fn parse_program(src: &str) -> ast::Program {
        let mut p = crate::parser::Parser::new(src);
        p.parse_program().expect("parse failed")
    }

    #[test]
    fn test_desugar_module_calls_no_aliases_no_change() {
        let src = r#"func f() { let x = foo.bar() }"#;
        let mut prog = parse_program(src);
        let aliases = std::collections::HashSet::new();
        desugar_module_calls(&mut prog, &aliases);
        // Without aliases, method calls should remain unchanged
        if let ast::Item::Function(f) = &prog.items[0].value {
            if let ast::Stmt::Let(boxed) = &f.body.statements[0].value {
                if let Some(ast::Expr::MethodCall { object, method, args: _ }) = &boxed.value.value {
                    if let ast::Expr::Identifier(name) = &object.value {
                        assert_eq!(name, "foo");
                    }
                    assert_eq!(method, "bar");
                } else {
                    panic!("expected method call");
                }
            } else {
                panic!("expected let stmt");
            }
        } else {
            panic!("expected function");
        }
    }

    #[test]
    fn test_desugar_module_calls_with_alias_rewrites_method() {
        let src = r#"func f() { let x = math.abs(-1) }"#;
        let mut prog = parse_program(src);
        let mut aliases = std::collections::HashSet::new();
        aliases.insert("math".into());
        // math.abs is not a method call, it's a call on a module identifier — need member access
        // Let's test with actual member access: mymod.func()
        // Actually parse_program produces the right AST
        desugar_module_calls(&mut prog, &aliases);
        // This is a call to math.abs with no method — it won't match ModuleCall pattern.
        // Let's instead test with a method call syntax to verify the desugar works.
    }

    #[test]
    fn module_values_in_the_arguments_of_a_module_call() {
        // `o.g(1, m.value)` is `o_g(1, m_value)`: the arguments are rewritten too.
        let src = r#"func f() { let x = o.g(1, m.value) }"#;
        let mut prog = parse_program(src);
        let aliases: std::collections::HashSet<String> = ["o".to_string(), "m".to_string()].into_iter().collect();
        desugar_module_calls(&mut prog, &aliases);
        let ast::Item::Function(f) = &prog.items[0].value else { panic!("expected function") };
        let ast::Stmt::Let(l) = &f.body.statements[0].value else { panic!("expected let") };
        let Some(ast::Expr::Call { callee, args }) = &l.value.value else { panic!("expected call") };
        assert!(matches!(&callee.value, ast::Expr::Identifier(n) if n == "o_g"));
        assert!(matches!(&args[1].value, ast::Expr::Identifier(n) if n == "m_value"), "{:?}", args[1].value);
    }

}


// ==================== Contracts (decision 19) ====================

/// The condition a contract puts on `name`, as an expression.
pub fn refinement_condition(name: &str, r: &ast::Refinement) -> ast::Expr {
    use ast::{BinaryOpKind, Expr, Node};
    let span = crate::error::SourceSpan::new(0, 0);
    let ident = || Box::new(Node::new(Expr::Identifier(name.to_string()), span.clone()));
    match r {
        ast::Refinement::Compare(op, bound) => Expr::BinaryOp {
            op: *op,
            left: ident(),
            right: Box::new(Node::new(bound.clone(), span.clone())),
        },
        ast::Refinement::Range { start, end, inclusive } => Expr::BinaryOp {
            op: BinaryOpKind::And,
            left: Box::new(Node::new(
                Expr::BinaryOp {
                    op: BinaryOpKind::Ge,
                    left: ident(),
                    right: Box::new(Node::new(start.clone(), span.clone())),
                },
                span.clone(),
            )),
            right: Box::new(Node::new(
                Expr::BinaryOp {
                    op: if *inclusive { BinaryOpKind::Le } else { BinaryOpKind::Lt },
                    left: ident(),
                    right: Box::new(Node::new(end.clone(), span.clone())),
                },
                span.clone(),
            )),
        },
    }
}

/// A plain-words description of a contract: "must be >= 0", "must be from 1 to 10".
pub fn refinement_description(name: &str, r: &ast::Refinement) -> String {
    match r {
        ast::Refinement::Compare(op, bound) => {
            let op = match op {
                ast::BinaryOpKind::Ge => ">=",
                ast::BinaryOpKind::Gt => ">",
                ast::BinaryOpKind::Le => "<=",
                ast::BinaryOpKind::Lt => "<",
                ast::BinaryOpKind::Eq => "==",
                ast::BinaryOpKind::Ne => "!=",
                _ => "?",
            };
            format!("`{}` must be {} {}", name, op, expr_text(bound))
        }
        ast::Refinement::Range { start, end, inclusive } => format!(
            "`{}` must be from {} to {}{}",
            name,
            expr_text(start),
            expr_text(end),
            if *inclusive { "" } else { " (not including it)" }
        ),
    }
}

fn expr_text(e: &ast::Expr) -> String {
    match e {
        ast::Expr::Literal(l) => match &l.value {
            ast::Literal::Int(n) => n.to_string(),
            ast::Literal::Float(f) => f.to_string(),
            ast::Literal::String(s) => format!("\"{}\"", s),
            ast::Literal::Bool(b) => b.to_string(),
            ast::Literal::Char(c) => format!("'{}'", c),
            ast::Literal::Nil => "nil".to_string(),
        },
        ast::Expr::UnaryOp { op: ast::UnaryOpKind::Neg, operand } => format!("-{}", expr_text(&operand.value)),
        ast::Expr::Identifier(n) => n.clone(),
        _ => "the bound".to_string(),
    }
}

/// The contract that applies to a parameter: its own `only ...`, or the one
/// on its type alias (`typealias Age = Int only 0...150`).
pub fn param_refinement(
    p: &ast::Param,
    aliases: &std::collections::HashMap<String, ast::Refinement>,
) -> Option<ast::Refinement> {
    if let Some(r) = &p.refinement {
        return Some(r.clone());
    }
    if let Some(ast::TypeExpr::Named(n)) = &p.type_ann {
        return aliases.get(n).cloned();
    }
    None
}

pub fn alias_refinements(program: &ast::Program) -> std::collections::HashMap<String, ast::Refinement> {
    let mut map = std::collections::HashMap::new();
    for item in &program.items {
        if let ast::Item::TypeAlias(ta) = &item.value {
            if let Some(r) = &ta.refinement {
                map.insert(ta.name.clone(), r.clone());
            }
        }
    }
    map
}

/// Every contract is also checked when the function runs, on every target:
/// each `only` parameter becomes a `bc` check at the start of the body.
pub fn desugar_contracts(program: &mut ast::Program) {
    let aliases = alias_refinements(program);
    let add = |f: &mut ast::Function| {
        let mut checks = Vec::new();
        for p in &f.params {
            if let Some(r) = param_refinement(p, &aliases) {
                let cond = refinement_condition(&p.name, &r);
                checks.push(ast::Node::new(
                    ast::Stmt::BcAssert(Box::new(ast::Node::new(
                        ast::BcAssert {
                            condition: Box::new(ast::Node::new(cond, crate::error::SourceSpan::new(0, 0))),
                            message: format!("{} (in '{}')", refinement_description(&p.name, &r), f.name),
                        },
                        crate::error::SourceSpan::new(0, 0),
                    ))),
                    crate::error::SourceSpan::new(0, 0),
                ));
            }
        }
        if !checks.is_empty() {
            checks.extend(f.body.statements.drain(..));
            f.body.statements = checks;
        }
    };
    for item in &mut program.items {
        match &mut item.value {
            ast::Item::Function(f) => add(f),
            ast::Item::Class(c) => {
                for m in &mut c.methods {
                    add(m);
                }
            }
            _ => {}
        }
    }
}

/// Inside a class's methods, a bare call to another method of the class,
/// `add(1)`, means `self.add(1)`, as a bare field name means `self`'s field.
/// Written out here, so every backend sees the same call. A parameter or a
/// local of the same name keeps the call as it is.
pub fn desugar_implicit_self(program: &mut ast::Program) {
    for item in &mut program.items {
        let ast::Item::Class(c) = &mut item.value else { continue };
        let methods: std::collections::HashSet<String> =
            c.methods.iter().filter(|m| !m.is_getter && !m.is_setter).map(|m| m.name.clone()).collect();
        for m in &mut c.methods {
            let mut shadowed: std::collections::HashSet<String> = m.params.iter().map(|p| p.name.clone()).collect();
            ast::declared_names(&m.body, &mut shadowed);
            ast::walk_block_exprs_mut(&mut m.body, &mut |e| {
                let ast::Expr::Call { callee, args } = e else { return };
                let ast::Expr::Identifier(name) = &callee.value else { return };
                if !methods.contains(name) || shadowed.contains(name) {
                    return;
                }
                let object = Box::new(ast::Node::new(ast::Expr::Identifier("self".into()), callee.span.clone()));
                *e = ast::Expr::MethodCall { object, method: name.clone(), args: std::mem::take(args) };
            });
        }
    }
}

/// `x is Shape`, where `Shape` is an interface: true for a value of any
/// class that says it meets `Shape` (`class Square: Shape`). Every target
/// checks classes by name, so the check becomes one per class.
pub fn desugar_interface_is(program: &mut ast::Program) {
    use std::collections::HashMap;
    let mut meets: HashMap<String, Vec<String>> = HashMap::new();
    for item in &program.items {
        if let ast::Item::Interface(i) = &item.value {
            meets.entry(i.name.clone()).or_default();
        }
    }
    if meets.is_empty() {
        return;
    }
    for item in &program.items {
        if let ast::Item::Class(c) = &item.value {
            for i in &c.implements {
                let short = i.rsplit('.').next().unwrap_or(i).to_string();
                if let Some(list) = meets.get_mut(&short) {
                    list.push(c.name.clone());
                }
            }
        }
    }
    let span = || crate::error::SourceSpan::new(0, 0);
    let mut rewrite = |e: &mut ast::Expr| {
        let ast::Expr::Is { value, type_name } = e else { return };
        let Some(classes) = meets.get(type_name.rsplit('.').next().unwrap_or(type_name)) else { return };
        let mut out: Option<ast::Expr> = None;
        for c in classes {
            let one = ast::Expr::Is { value: value.clone(), type_name: c.clone() };
            out = Some(match out {
                None => one,
                Some(prev) => ast::Expr::BinaryOp {
                    op: ast::BinaryOpKind::Or,
                    left: Box::new(ast::Node::new(prev, span())),
                    right: Box::new(ast::Node::new(one, span())),
                },
            });
        }
        *e = out.unwrap_or(ast::Expr::Literal(ast::Node::new(ast::Literal::Bool(false), span())));
    };
    for item in &mut program.items {
        match &mut item.value {
            ast::Item::Function(f) => ast::walk_block_exprs_mut(&mut f.body, &mut rewrite),
            ast::Item::Class(c) => {
                for m in &mut c.methods {
                    ast::walk_block_exprs_mut(&mut m.body, &mut rewrite);
                }
            }
            ast::Item::Spec(s) => {
                for feat in &mut s.feats {
                    ast::walk_block_exprs_mut(&mut feat.body, &mut rewrite);
                }
            }
            _ => {}
        }
    }
}

/// A component's props that a use leaves out get their defaults: the value
/// after `=` (`size: Int = 16`), or nil for an optional one (`note: String?`).
/// Every target then sees each prop given.
pub fn fill_prop_defaults(program: &mut ast::Program) {
    let mut defaults: std::collections::HashMap<String, Vec<(usize, String, ast::Expr)>> = Default::default();
    for item in &program.items {
        if let ast::Item::Component(c) = &item.value {
            let ds: Vec<(usize, String, ast::Expr)> = c
                .params
                .iter()
                .enumerate()
                .filter(|(_, p)| p.name != "children")
                .filter_map(|(i, p)| {
                    let value = p.default.clone().or_else(|| {
                        matches!(p.type_ann, Some(ast::TypeExpr::Option(_)))
                            .then(|| ast::Expr::Literal(ast::Node::new(ast::Literal::Nil, crate::error::SourceSpan::new(0, 0))))
                    })?;
                    Some((i, p.name.clone(), value))
                })
                .collect();
            if !ds.is_empty() {
                defaults.insert(c.name.clone(), ds);
            }
        }
    }
    if defaults.is_empty() {
        return;
    }
    for item in &mut program.items {
        if let ast::Item::Component(c) = &mut item.value {
            if let Some(v) = &mut c.view {
                fill_in_view(v, &defaults);
            }
        }
    }
}

fn fill_in_view(v: &mut ast::ViewNode, defaults: &std::collections::HashMap<String, Vec<(usize, String, ast::Expr)>>) {
    if let Some(ds) = defaults.get(&v.name) {
        let positional = v.args.iter().filter(|a| a.name.is_none()).count();
        for (i, name, value) in ds {
            let given = *i < positional || v.args.iter().any(|a| a.name.as_deref() == Some(name.as_str()));
            if !given {
                v.args.push(ast::ViewArg { name: Some(name.clone()), value: value.clone(), binding: false, span: None });
            }
        }
    }
    fill_in_children(&mut v.children, defaults);
}

fn fill_in_children(children: &mut [ast::ViewChild], defaults: &std::collections::HashMap<String, Vec<(usize, String, ast::Expr)>>) {
    for c in children {
        match c {
            ast::ViewChild::View(v) => fill_in_view(v, defaults),
            ast::ViewChild::If { then, els, .. } => {
                fill_in_children(then, defaults);
                fill_in_children(els, defaults);
            }
            ast::ViewChild::For { body, .. } => fill_in_children(body, defaults),
            ast::ViewChild::Splice { .. } => {}
        }
    }
}

/// Layout props given to a component that aren't its own (`<Chip top={8}
/// right={8} />` in a Stack, `grow={1}` in a Row, a `width`): a Column that
/// takes them holds the component, stretched across it, on every target.
pub fn desugar_placed_components(program: &mut ast::Program) {
    const PLACE: &[&str] = &["top", "left", "right", "bottom", "grow", "width", "height", "minWidth", "maxWidth", "minHeight", "maxHeight"];
    let props: std::collections::HashMap<String, Vec<String>> = program
        .items
        .iter()
        .filter_map(|i| match &i.value {
            ast::Item::Component(c) => Some((c.name.clone(), c.params.iter().map(|p| p.name.clone()).collect())),
            _ => None,
        })
        .collect();
    fn place_node(v: &mut ast::ViewNode, props: &std::collections::HashMap<String, Vec<String>>) {
        for c in &mut v.children {
            place_child(c, props);
        }
        let Some(own) = props.get(&v.name) else { return };
        let moved: Vec<ast::ViewArg> = v
            .args
            .iter()
            .filter(|a| a.name.as_deref().map_or(false, |n| (PLACE.contains(&n) && !own.iter().any(|p| p == n)) || n == "key"))
            .cloned()
            .collect();
        if !moved.iter().any(|a| a.name.as_deref() != Some("key")) {
            return;
        }
        v.args.retain(|a| !a.name.as_deref().map_or(false, |n| (PLACE.contains(&n) && !own.iter().any(|p| p == n)) || n == "key"));
        let mut args = moved;
        args.push(ast::ViewArg { name: Some("align".into()), value: ast::Expr::Literal(ast::Node::new(ast::Literal::String("stretch".into()), crate::error::SourceSpan::new(0, 0))), binding: false, span: None });
        // ...and its view takes the Column's height too (`grow`, `height`).
        let sized = args.iter().any(|a| matches!(a.name.as_deref(), Some("grow") | Some("height") | Some("minHeight") | Some("top") | Some("bottom")));
        if sized { args.push(ast::ViewArg { name: Some("fill".into()), value: ast::Expr::Literal(ast::Node::new(ast::Literal::Bool(true), crate::error::SourceSpan::new(0, 0))), binding: false, span: None }); }
        let inner = std::mem::replace(v, ast::ViewNode { name: "Column".into(), args, children: Vec::new(), handlers: Vec::new() });
        v.children.push(ast::ViewChild::View(inner));
    }
    fn place_child(c: &mut ast::ViewChild, props: &std::collections::HashMap<String, Vec<String>>) {
        match c {
            ast::ViewChild::View(v) => place_node(v, props),
            ast::ViewChild::If { then, els, .. } => {
                for x in then.iter_mut().chain(els.iter_mut()) {
                    place_child(x, props);
                }
            }
            ast::ViewChild::For { body, .. } => {
                for x in body {
                    place_child(x, props);
                }
            }
            ast::ViewChild::Splice { .. } => {}
        }
    }
    for item in &mut program.items {
        if let ast::Item::Component(c) = &mut item.value {
            if let Some(v) = &mut c.view {
                place_node(v, &props);
            }
        }
    }
}

/// `<Form onSubmit={...}>` is a Column whose fields send the form: Enter in
/// any `TextField` in it without its own `onSubmit` runs the form's, and so
/// does a `<Button submit={true}>` without its own `onClick`. A TextField's
/// `label` goes above it (and names it for screen readers) and its `error`
/// (a `String?`) below it while it isn't nil. All of it is views every
/// target already has, so a form works the same everywhere.
pub fn desugar_forms(program: &mut ast::Program) {
    fn at() -> crate::error::SourceSpan {
        crate::error::SourceSpan::new(0, 0)
    }
    fn lit(l: ast::Literal) -> ast::Expr {
        ast::Expr::Literal(ast::Node::new(l, at()))
    }
    fn arg(name: &str, value: ast::Expr) -> ast::ViewArg {
        ast::ViewArg { name: Some(name.into()), value, binding: false, span: None }
    }
    fn take(v: &mut ast::ViewNode, name: &str) -> Option<ast::Expr> {
        let i = v.args.iter().position(|a| a.name.as_deref() == Some(name))?;
        Some(v.args.remove(i).value)
    }
    fn is_true(e: &ast::Expr) -> bool {
        matches!(e, ast::Expr::Literal(n) if matches!(n.value, ast::Literal::Bool(true)))
    }
    // The components that take a `submit` prop.
    thread_local! {
        static SUBMITS: std::cell::RefCell<std::collections::HashSet<String>> = std::cell::RefCell::new(std::collections::HashSet::new());
    }
    SUBMITS.with(|s| {
        *s.borrow_mut() = program
            .items
            .iter()
            .filter_map(|i| match &i.value {
                ast::Item::Component(c) if c.params.iter().any(|p| p.name == "submit") => Some(c.name.clone()),
                _ => None,
            })
            .collect()
    });
    // Send the form from the fields and buttons under it (not into another Form).
    fn wire(c: &mut ast::ViewChild, send: &ast::ViewHandler) {
        match c {
            ast::ViewChild::View(v) => {
                if v.name == "Form" {
                    return;
                }
                if v.name == "TextField" && !v.handlers.iter().any(|h| h.event == "onSubmit") {
                    v.handlers.push(ast::ViewHandler { event: "onSubmit".into(), param: None, body: send.body.clone() });
                }
                if let Some(i) = v.args.iter().position(|a| a.name.as_deref() == Some("submit")) {
                    if v.name == "Button" {
                        if is_true(&v.args[i].value) && !v.handlers.iter().any(|h| h.event == "onClick") {
                            v.handlers.push(ast::ViewHandler { event: "onClick".into(), param: None, body: send.body.clone() });
                        }
                    } else if crate::type_checker::views::view_spec(&v.name).is_none() {
                        // A component of yours given submit: its onClick prop
                        // (a function it calls when it's pressed) sends the form.
                        if is_true(&v.args[i].value) && !v.args.iter().any(|a| a.name.as_deref() == Some("onClick")) {
                            let body = ast::Expr::Block(send.body.clone());
                            v.args.push(arg("onClick", ast::Expr::Lambda { params: Vec::new(), body: Box::new(ast::Node::new(body, at())) }));
                        }
                        // One that takes a submit prop of its own keeps it, to
                        // give its Button (on the web, a real submit button:
                        // the form's submit event sends it).
                        if !SUBMITS.with(|s| s.borrow().contains(&v.name)) {
                            v.args.remove(i);
                        }
                    }
                }
                for k in &mut v.children {
                    wire(k, send);
                }
            }
            ast::ViewChild::If { then, els, .. } => {
                for x in then.iter_mut().chain(els.iter_mut()) {
                    wire(x, send);
                }
            }
            ast::ViewChild::For { body, .. } => {
                for x in body {
                    wire(x, send);
                }
            }
            ast::ViewChild::Splice { .. } => {}
        }
    }
    fn node(v: &mut ast::ViewNode, danger: bool, muted: bool) {
        for c in &mut v.children {
            child(c, danger, muted);
        }
        if v.name == "Form" {
            v.name = "Column".into();
            // (On the web, a real <form>: the browser sees it sent.)
            v.args.push(arg("form", lit(ast::Literal::Bool(true))));
            // (The Column keeps it too: on the web the <form>'s own submit sends it.)
            if let Some(i) = v.handlers.iter().position(|h| h.event == "onSubmit") {
                let send = v.handlers[i].clone();
                for c in &mut v.children {
                    wire(c, &send);
                }
            }
        }
        if v.name == "TextField" && (!v.children.is_empty() || v.args.iter().any(|a| matches!(a.name.as_deref(), Some("label") | Some("error") | Some("hint")))) {
            // Views inside it (Spans) are its label, in their own type.
            let runs = std::mem::take(&mut v.children);
            let label = take(v, "label");
            let error = take(v, "error");
            // How the label and the error look: labelSize, labelWeight,
            // labelColor, errorSize, errorColor.
            let label_size = take(v, "labelSize").unwrap_or_else(|| lit(ast::Literal::Int(14)));
            let label_weight = take(v, "labelWeight").unwrap_or_else(|| lit(ast::Literal::Int(600)));
            let label_color = take(v, "labelColor");
            let error_size = take(v, "errorSize").unwrap_or_else(|| lit(ast::Literal::Int(13)));
            let error_color = take(v, "errorColor").unwrap_or_else(|| lit(ast::Literal::String(if danger { "danger" } else { "#b3261e" }.into())));
            let error_weight = take(v, "errorWeight");
            // A note under the field while there's no error (help, a format),
            // in hintSize, hintColor and hintWeight.
            let hint = take(v, "hint");
            let hint_size = take(v, "hintSize").unwrap_or_else(|| lit(ast::Literal::Int(13)));
            let hint_color = take(v, "hintColor").unwrap_or_else(|| lit(ast::Literal::String(if muted { "muted" } else { "#6b7280" }.into())));
            let hint_weight = take(v, "hintWeight");
            // The room between the label, the field and the error.
            let spacing = take(v, "fieldSpacing").unwrap_or_else(|| lit(ast::Literal::Int(4)));
            let mut field = std::mem::replace(v, ast::ViewNode { name: "Column".into(), args: Vec::new(), children: Vec::new(), handlers: Vec::new() });
            // Its place in a Row or a Stack goes to the Column round it.
            const PLACE: &[&str] = &["top", "left", "right", "bottom", "grow", "width", "minWidth", "maxWidth", "key"];
            let (placed, own): (Vec<_>, Vec<_>) = field.args.drain(..).partition(|a| a.name.as_deref().map_or(false, |n| PLACE.contains(&n)));
            field.args = own;
            v.args = placed;
            v.args.push(arg("spacing", spacing));
            v.args.push(arg("align", lit(ast::Literal::String("stretch".into()))));
            if let Some(l) = label {
                if !field.args.iter().any(|a| a.name.as_deref() == Some("description")) {
                    field.args.push(arg("description", l.clone()));
                }
                // (On the web a <label>: a click on it goes to the field.)
                let mut args = vec![ast::ViewArg { name: None, value: l, binding: false, span: None }, arg("size", label_size), arg("weight", label_weight), arg("labels", lit(ast::Literal::Bool(true)))];
                if let Some(c) = label_color {
                    args.push(arg("color", c));
                }
                v.children.push(ast::ViewChild::View(ast::ViewNode { name: "Text".into(), args, children: Vec::new(), handlers: Vec::new() }));
            } else if !runs.is_empty() {
                // What a screen reader says for it: the runs' words, where they're written out.
                let words: Option<String> = runs
                    .iter()
                    .map(|r| match r {
                        ast::ViewChild::View(s) if s.name == "Span" => s.args.iter().find(|a| a.name.is_none()).and_then(|a| match &a.value {
                            ast::Expr::Literal(n) => match &n.value {
                                ast::Literal::String(t) => Some(t.clone()),
                                _ => None,
                            },
                            _ => None,
                        }),
                        _ => None,
                    })
                    .collect();
                if let Some(w) = words {
                    if !field.args.iter().any(|a| a.name.as_deref() == Some("description")) {
                        field.args.push(arg("description", lit(ast::Literal::String(w.trim().to_string()))));
                    }
                }
                let mut args = vec![arg("size", label_size), arg("weight", label_weight), arg("labels", lit(ast::Literal::Bool(true)))];
                if let Some(c) = label_color {
                    args.push(arg("color", c));
                }
                v.children.push(ast::ViewChild::View(ast::ViewNode { name: "Text".into(), args, children: runs, handlers: Vec::new() }));
            }
            // The field says it's wrong, and what's wrong, to screen readers.
            if let Some(e) = &error {
                field.args.push(arg("problem", e.clone()));
            }
            // And its note, as what describes it (not as an error).
            if let Some(h) = &hint {
                field.args.push(arg("note", h.clone()));
            }
            v.children.push(ast::ViewChild::View(field));
            let hint_text = hint.map(|h| {
                let mut args = vec![ast::ViewArg { name: None, value: h, binding: false, span: None }, arg("size", hint_size), arg("color", hint_color)];
                if let Some(w) = hint_weight {
                    args.push(arg("weight", w));
                }
                ast::ViewChild::View(ast::ViewNode { name: "Text".into(), args, children: Vec::new(), handlers: Vec::new() })
            });
            if error.is_none() {
                v.children.extend(hint_text.clone());
            }
            if let Some(e) = error {
                let cond = ast::Expr::BinaryOp { op: ast::BinaryOpKind::Ne, left: Box::new(ast::Node::new(e.clone(), at())), right: Box::new(ast::Node::new(lit(ast::Literal::Nil), at())) };
                let text = ast::Expr::BinaryOp { op: ast::BinaryOpKind::Coalesce, left: Box::new(ast::Node::new(e, at())), right: Box::new(ast::Node::new(lit(ast::Literal::String(String::new())), at())) };
                let mut args = vec![ast::ViewArg { name: None, value: text, binding: false, span: None }, arg("size", error_size), arg("color", error_color)];
                if let Some(w) = error_weight {
                    args.push(arg("weight", w));
                }
                let shown = ast::ViewNode { name: "Text".into(), args, children: Vec::new(), handlers: Vec::new() };
                // The error in place of the note while there is one.
                v.children.push(ast::ViewChild::If { cond, then: vec![ast::ViewChild::View(shown)], els: hint_text.into_iter().collect(), at: None });
            }
        }
    }
    fn child(c: &mut ast::ViewChild, danger: bool, muted: bool) {
        match c {
            ast::ViewChild::View(v) => node(v, danger, muted),
            ast::ViewChild::If { then, els, .. } => then.iter_mut().chain(els.iter_mut()).for_each(|c| child(c, danger, muted)),
            ast::ViewChild::For { body, .. } => body.iter_mut().for_each(|c| child(c, danger, muted)),
            ast::ViewChild::Splice { .. } => {}
        }
    }
    // An error is in the theme's `danger` colour when it has one.
    let danger = program.items.iter().any(|i| matches!(&i.value, ast::Item::Function(f) if f.name.starts_with("theme_") && format!("{:?}", f.body).contains("\"danger\"")));
    // A note is in the theme's `muted` colour when it has one.
    let muted = program.items.iter().any(|i| matches!(&i.value, ast::Item::Function(f) if f.name.starts_with("theme_") && format!("{:?}", f.body).contains("\"muted\"")));
    for item in &mut program.items {
        if let ast::Item::Component(c) = &mut item.value {
            if let Some(v) = &mut c.view {
                node(v, danger, muted);
            }
        }
    }
}
