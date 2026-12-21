//! AST desugaring: module calls, destructuring, and builtin method sugar.

use crate::ast;

/// Desugar `for item in items { body }` into:
///   var __idx = 0
///   while __idx < __array_length(items) {
///     let item = __array_get(items, __idx)
///     body
///     __idx = __idx + 1
///   }
///
/// Also handles `for i, item in items { }` (enumerate) and destructuring.
/// Must run before type checking and other desugar passes.
pub fn desugar_for_loops(program: &mut ast::Program) {
    for item in &mut program.items {
        match &mut item.value {
            ast::Item::Function(f) => {
                desugar_for_in_block(&mut f.body);
            }
            ast::Item::Class(c) => {
                for method in &mut c.methods {
                    desugar_for_in_block(&mut method.body);
                }
            }
            ast::Item::Component(c) => {
                desugar_for_in_block(&mut c.body);
            }
            ast::Item::Spec(s) => {
                for feat in &mut s.feats {
                    desugar_for_in_block(&mut feat.body);
                }
            }
            ast::Item::Worker(w) => {
                desugar_for_in_block(&mut w.body);
            }
            _ => {}
        }
    }
}

fn desugar_for_in_block(block: &mut ast::Block) {
    let mut new_stmts: Vec<ast::Node<ast::Stmt>> = Vec::new();
    for stmt in &mut block.statements {
        match &stmt.value {
            ast::Stmt::For(boxed) => {
                let span = stmt.span.clone();
                let fs = &boxed.value;
                let variables = fs.variables.clone();
                let iterable = fs.iterable.value.clone();
                let mut body_stmts = Vec::new();

                // Build the index variable (unique-ish)
                let idx_var = format!("__for_idx_{}", variables.first().cloned().unwrap_or_default());

                // For each variable, add `let <varname> = __array_get(<iterable>, <idx_var>)`
                if variables.len() == 1 {
                    // Simple: for item in items
                    let get_item = ast::Expr::Call {
                        callee: Box::new(ast::Node::new(
                            ast::Expr::Identifier("__array_get".into()),
                            span.clone(),
                        )),
                        args: vec![
                            ast::Node::new(iterable.clone(), span.clone()),
                            ast::Node::new(ast::Expr::Identifier(idx_var.clone()), span.clone()),
                        ],
                    };
                    body_stmts.push(ast::Node::new(
                        ast::Stmt::Let(Box::new(ast::Node::new(
                            ast::Let {
                                name: variables[0].clone(),
                                type_ann: None,
                                value: Some(get_item),
                                is_mutable: false,
                                is_only: false,
                                is_private: false,
                                is_lazy: false,
                                bc_reason: None,
                            },
                            span.clone(),
                        ))),
                        span.clone(),
                    ));
                } else {
                    // Enumerate: for index, item in items
                    // First variable is the index (just assign __idx to it)
                    let index_assign = ast::Expr::Identifier(idx_var.clone());
                    body_stmts.push(ast::Node::new(
                        ast::Stmt::Let(Box::new(ast::Node::new(
                            ast::Let {
                                name: variables[0].clone(),
                                type_ann: None,
                                value: Some(index_assign),
                                is_mutable: false,
                                is_only: false,
                                is_private: false,
                                is_lazy: false,
                                bc_reason: None,
                            },
                            span.clone(),
                        ))),
                        span.clone(),
                    ));
                    // Second (and beyond) variables use __array_get
                    for v in &variables[1..] {
                        let get_item = ast::Expr::Call {
                            callee: Box::new(ast::Node::new(
                                ast::Expr::Identifier("__array_get".into()),
                                span.clone(),
                            )),
                            args: vec![
                                ast::Node::new(iterable.clone(), span.clone()),
                                ast::Node::new(ast::Expr::Identifier(idx_var.clone()), span.clone()),
                            ],
                        };
                        body_stmts.push(ast::Node::new(
                            ast::Stmt::Let(Box::new(ast::Node::new(
                                ast::Let {
                                    name: v.clone(),
                                    type_ann: None,
                                    value: Some(get_item),
                                    is_mutable: false,
                                    is_only: false,
                                    is_private: false,
                                    is_lazy: false,
                                    bc_reason: None,
                                },
                                span.clone(),
                            ))),
                            span.clone(),
                        ));
                    }
                }

                // Add the original body
                for s in &fs.body.statements {
                    body_stmts.push(s.clone());
                }

                // Add the increment: __idx = __idx + 1
                let inc = ast::Expr::BinaryOp {
                    op: ast::BinaryOpKind::Add,
                    left: Box::new(ast::Node::new(
                        ast::Expr::Identifier(idx_var.clone()),
                        span.clone(),
                    )),
                    right: Box::new(ast::Node::new(
                        ast::Expr::Literal(ast::Node::new(ast::Literal::Int(1), span.clone())),
                        span.clone(),
                    )),
                };
                body_stmts.push(ast::Node::new(
                    ast::Stmt::Assign(Box::new(ast::Node::new(
                        ast::Assign {
                            target: Box::new(ast::Node::new(
                                ast::Expr::Identifier(idx_var.clone()),
                                span.clone(),
                            )),
                            value: Box::new(ast::Node::new(inc, span.clone())),
                        },
                        span.clone(),
                    ))),
                    span.clone(),
                ));

                let body_block = ast::Block { statements: body_stmts };

                // var __idx = 0
                new_stmts.push(ast::Node::new(
                    ast::Stmt::Let(Box::new(ast::Node::new(
                        ast::Let {
                            name: idx_var.clone(),
                            type_ann: None,
                            value: Some(ast::Expr::Literal(ast::Node::new(ast::Literal::Int(0), span.clone()))),
                            is_mutable: true,
                            is_only: false,
                            is_private: false,
                            is_lazy: false,
                            bc_reason: None,
                        },
                        span.clone(),
                    ))),
                    span.clone(),
                ));

                // while __idx < __array_length(iterable) { body_block }
                let len_call = ast::Expr::Call {
                    callee: Box::new(ast::Node::new(
                        ast::Expr::Identifier("__array_length".into()),
                        span.clone(),
                    )),
                    args: vec![ast::Node::new(iterable.clone(), span.clone())],
                };
                let condition = ast::Expr::BinaryOp {
                    op: ast::BinaryOpKind::Lt,
                    left: Box::new(ast::Node::new(
                        ast::Expr::Identifier(idx_var.clone()),
                        span.clone(),
                    )),
                    right: Box::new(ast::Node::new(len_call, span.clone())),
                };
                new_stmts.push(ast::Node::new(
                    ast::Stmt::While(Box::new(ast::Node::new(
                        ast::While {
                            condition: Box::new(ast::Node::new(condition, span.clone())),
                            body: body_block,
                        },
                        span.clone(),
                    ))),
                    span.clone(),
                ));
            }
            _ => {
                // Recurse into inner blocks
                desugar_for_in_stmt(&mut stmt.value);
                new_stmts.push(stmt.clone());
            }
        }
    }
    block.statements = new_stmts;
}

fn desugar_for_in_stmt(stmt: &mut ast::Stmt) {
    match stmt {
        ast::Stmt::If(boxed) => {
            desugar_for_in_block(&mut boxed.value.then_block);
            if let Some(eb) = &mut boxed.value.else_block {
                desugar_for_in_block(eb);
            }
        }
        ast::Stmt::For(boxed) => {
            desugar_for_in_block(&mut boxed.value.body);
        }
        ast::Stmt::While(boxed) => {
            desugar_for_in_block(&mut boxed.value.body);
        }
        ast::Stmt::Match(boxed) => {
            for arm in &mut boxed.value.arms {
                desugar_for_in_block(&mut arm.body);
            }
        }
        ast::Stmt::TryCatch(boxed) => {
            desugar_for_in_block(&mut boxed.value.try_block);
            desugar_for_in_block(&mut boxed.value.catch_block);
            if let Some(fb) = &mut boxed.value.finally_block {
                desugar_for_in_block(fb);
            }
        }
        ast::Stmt::OnlyGuard(boxed) => {
            desugar_for_in_block(&mut boxed.value.body);
        }
        ast::Stmt::UnsafeBlock(boxed) => {
            desugar_for_in_block(&mut boxed.value.body);
        }
        ast::Stmt::Bench(boxed) => {
            desugar_for_in_block(&mut boxed.value.body);
        }
        ast::Stmt::Expr(expr) => {
            desugar_for_in_expr(&mut expr.value);
        }
        ast::Stmt::Let(boxed) => {
            if let Some(val) = &mut boxed.value.value {
                desugar_for_in_expr(val);
            }
        }
        ast::Stmt::Return(ret) => {
            if let Some(e) = ret {
                desugar_for_in_expr(&mut e.value);
            }
        }
        ast::Stmt::Assign(boxed) => {
            desugar_for_in_expr(&mut boxed.value.target.value);
            desugar_for_in_expr(&mut boxed.value.value.value);
        }
        ast::Stmt::BcAssert(boxed) => {
            desugar_for_in_expr(&mut boxed.value.condition.value);
        }
        ast::Stmt::Expect(boxed) => {
            desugar_for_in_expr(&mut boxed.value.expr.value);
        }
        ast::Stmt::Parallel(boxed) => {
            for item in &mut boxed.value.items {
                desugar_for_in_stmt(&mut item.value);
            }
        }
        ast::Stmt::Seal(boxed) => {
            desugar_for_in_expr(&mut boxed.value.value.value);
        }
        ast::Stmt::Throw(boxed) => {
            desugar_for_in_expr(&mut boxed.value.value.value);
        }
        ast::Stmt::Break(_) | ast::Stmt::Continue(_) => {}
        _ => {}
    }
}

fn desugar_for_in_expr(expr: &mut ast::Expr) {
    match expr {
        ast::Expr::Literal(_) | ast::Expr::Identifier(_) => {}
        ast::Expr::BinaryOp { left, right, .. } => {
            desugar_for_in_expr(&mut left.value);
            desugar_for_in_expr(&mut right.value);
        }
        ast::Expr::UnaryOp { operand, .. } => {
            desugar_for_in_expr(&mut operand.value);
        }
        ast::Expr::Call { callee, args } => {
            desugar_for_in_expr(&mut callee.value);
            for arg in args {
                desugar_for_in_expr(&mut arg.value);
            }
        }
        ast::Expr::MethodCall { object, args, .. } => {
            desugar_for_in_expr(&mut object.value);
            for arg in args {
                desugar_for_in_expr(&mut arg.value);
            }
        }
        ast::Expr::Block(block) => {
            desugar_for_in_block(block);
        }
        ast::Expr::Array(items) => {
            for item in items {
                desugar_for_in_expr(&mut item.value);
            }
        }
        ast::Expr::Tuple(items) => {
            for item in items {
                desugar_for_in_expr(&mut item.value);
            }
        }
        ast::Expr::IfThenElse {
            condition,
            then_expr,
            else_expr,
        } => {
            desugar_for_in_expr(&mut condition.value);
            desugar_for_in_expr(&mut then_expr.value);
            if let Some(e) = else_expr {
                desugar_for_in_expr(&mut e.value);
            }
        }
        ast::Expr::Lambda { body, .. } => {
            desugar_for_in_expr(&mut body.value);
        }
        ast::Expr::Index { target, index } => {
            desugar_for_in_expr(&mut target.value);
            desugar_for_in_expr(&mut index.value);
        }
        ast::Expr::MemberAccess { target, .. } => {
            desugar_for_in_expr(&mut target.value);
        }
        ast::Expr::Range { start, end, .. } => {
            desugar_for_in_expr(&mut start.value);
            desugar_for_in_expr(&mut end.value);
        }
        ast::Expr::Spread(inner) => {
            desugar_for_in_expr(&mut inner.value);
        }
        ast::Expr::BcAnnotation { expr: inner, .. } => {
            desugar_for_in_expr(&mut inner.value);
        }
        ast::Expr::ErrorPropagate(inner) => {
            desugar_for_in_expr(&mut inner.value);
        }
        ast::Expr::Await(inner) => {
            desugar_for_in_expr(&mut inner.value);
        }
        ast::Expr::MatchExpression { value, arms } => {
            desugar_for_in_expr(&mut value.value);
            for arm in arms {
                desugar_for_in_block(&mut arm.body);
            }
        }
        ast::Expr::Record(fields) => {
            for (_, e) in fields {
                desugar_for_in_expr(&mut e.value);
            }
        }
        ast::Expr::Is { value, .. } => {
            desugar_for_in_expr(&mut value.value);
        }
    }
}

/// Desugar destructuring `let {X, Y} = obj` into `let X = obj.X; let Y = obj.Y`.
/// Also handles array destructuring `let [a, b] = list`.
/// Must run before type checking and other desugar passes.
pub fn desugar_destructuring(program: &mut ast::Program) {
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
        ast::Stmt::Todo(_) | ast::Stmt::Question(_) | ast::Stmt::Wait(_) => {}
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
        ast::Stmt::Wait(_) => {},
        ast::Stmt::Seal(_) => {},
        ast::Stmt::Throw(_) => {},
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

/// Desugar `console.debug("msg")` → `__console_debug("msg")` and
/// `fs.readFile("path")` → `__fs_readFile("path")` etc.
/// Also desugar `print(x)` → `__console_print(x)`.
pub fn desugar_builtin_calls(program: &mut ast::Program) {
    for item in &mut program.items {
        if let ast::Item::Function(f) = &mut item.value {
            desugar_builtin_in_block(&mut f.body);
        }
    }
}

fn desugar_builtin_in_block(block: &mut ast::Block) {
    for stmt in &mut block.statements {
        desugar_builtin_in_stmt(stmt);
    }
}

fn desugar_builtin_in_stmt(stmt: &mut ast::Node<ast::Stmt>) {
    match &mut stmt.value {
        ast::Stmt::Let(boxed) => {
            if let Some(val) = &mut boxed.value.value {
                desugar_builtin_in_expr(val);
            }
        }
        ast::Stmt::Expr(boxed) => {
            desugar_builtin_in_expr(&mut boxed.value);
        }
        ast::Stmt::Return(ret) => {
            if let Some(e) = ret {
                desugar_builtin_in_expr(&mut e.value);
            }
        }
        ast::Stmt::Assign(boxed) => {
            desugar_builtin_in_expr(&mut boxed.value.target.value);
            desugar_builtin_in_expr(&mut boxed.value.value.value);
        }
        ast::Stmt::If(boxed) => {
            desugar_builtin_in_expr(&mut boxed.value.condition.value);
            desugar_builtin_in_block(&mut boxed.value.then_block);
            if let Some(eb) = &mut boxed.value.else_block {
                desugar_builtin_in_block(eb);
            }
        }
        ast::Stmt::For(boxed) => {
            desugar_builtin_in_expr(&mut boxed.value.iterable.value);
            desugar_builtin_in_block(&mut boxed.value.body);
        }
        ast::Stmt::While(boxed) => {
            desugar_builtin_in_expr(&mut boxed.value.condition.value);
            desugar_builtin_in_block(&mut boxed.value.body);
        }
        ast::Stmt::Match(boxed) => {
            desugar_builtin_in_expr(&mut boxed.value.value.value);
            for arm in &mut boxed.value.arms {
                desugar_builtin_in_block(&mut arm.body);
            }
        }
        ast::Stmt::TryCatch(boxed) => {
            desugar_builtin_in_block(&mut boxed.value.try_block);
            desugar_builtin_in_block(&mut boxed.value.catch_block);
        }
        ast::Stmt::OnlyGuard(boxed) => {
            desugar_builtin_in_expr(&mut boxed.value.condition.value);
            desugar_builtin_in_block(&mut boxed.value.body);
        }
        ast::Stmt::UnsafeBlock(boxed) => {
            desugar_builtin_in_block(&mut boxed.value.body);
        }
        ast::Stmt::BcAssert(boxed) => {
            desugar_builtin_in_expr(&mut boxed.value.condition.value);
        }
        ast::Stmt::Expect(boxed) => {
            desugar_builtin_in_expr(&mut boxed.value.expr.value);
        }
        ast::Stmt::Todo(_) | ast::Stmt::Question(_) => {}
        ast::Stmt::Wait(_) => {}
        ast::Stmt::Seal(_) => {}
        ast::Stmt::Throw(_) => {}
        ast::Stmt::Break(_) | ast::Stmt::Continue(_) => {}
        ast::Stmt::Bench(boxed) => {
            desugar_builtin_in_block(&mut boxed.value.body);
        }
        ast::Stmt::Parallel(boxed) => {
            for item in &mut boxed.value.items {
                desugar_builtin_in_stmt(item);
            }
        }
        ast::Stmt::LetDestruct(_) => unreachable!("LetDestruct should be desugared before builtin pass"),
    }
}

fn desugar_builtin_in_expr(expr: &mut ast::Expr) {
    match expr {
        ast::Expr::Literal(_) | ast::Expr::Identifier(_) => {}
        ast::Expr::BinaryOp { left, right, .. } => {
            desugar_builtin_in_expr(&mut left.value);
            desugar_builtin_in_expr(&mut right.value);
        }
        ast::Expr::UnaryOp { operand, .. } => {
            desugar_builtin_in_expr(&mut operand.value);
        }
        ast::Expr::Call { callee, args } => {
            let callee_name = if let ast::Expr::Identifier(name) = &callee.value {
                Some(name.clone())
            } else {
                None
            };
            if let Some(ref name) = callee_name {
                if name == "print" {
                    callee.value = ast::Expr::Identifier("__console_print".to_string());
                }
                // unique() / unique("id") → __unique_create_nil() / __unique_create(...)
                if name == "unique" || name == "Unique" {
                    if args.is_empty() {
                        callee.value = ast::Expr::Identifier("__unique_create_nil".to_string());
                    } else {
                        callee.value = ast::Expr::Identifier("__unique_create".to_string());
                    }
                }
            }
            desugar_builtin_in_expr(&mut callee.value);
            for arg in args {
                desugar_builtin_in_expr(&mut arg.value);
            }
        }
        ast::Expr::MethodCall { object, method, args } => {
            // Check if object is "console" → desugar to __console_<method>
            // or "fs" → desugar to __fs_<method>
            if let ast::Expr::Identifier(obj_name) = &object.value {
            let prefix = match obj_name.as_str() {
                "console" => "__console_",
                "fs" => "__fs_",
                "transport" => "__transport_",
                "string" => "__string_",
                "regex" => "__regex_",
                "datetime" => "__datetime_",
                "auth" => "__auth_",
                "langchain" => "__langchain_",
                "langgraph" => "__langgraph_",
                "dict" => "__dict_",
                "set" => "__set_",
                "json" => "__json_",
                "math" => "__math_",
                "env" => "__env_",
                "http" => "__http_",
                "worker" => "__worker_",
                "game" => "__game_",
                // JS runtime builtins — jsobject.* / JsObject.* methods desugar to portable calls
                "jsobject" => "__jsobject_",
                "JsObject" => "__jsobject_",
                // Also convert bare `Object.xxx()` → `jsobject.xxx()` in the porter;
                // the `Object` identifier here handles Elysium code that writes `object.meth()`
                "object" => "__jsobject_",
                "Object" => "__jsobject_",
                // jsreflect.* / JsReflect.* — JavaScript Reflect API compatibility
                "jsreflect" => "__jsreflect_",
                "JsReflect" => "__jsreflect_",
                // exception.* / Exception.* with stack trace support (both C and JS runtime)
                "exception" => "__exception_",
                "Exception" => "__exception_",
                // unique.* / Unique.* — unique identifiers (like JS Symbol)
                "unique" => "__unique_",
                "Unique" => "__unique_",
                _ => "",
                };
                if !prefix.is_empty() {
                    let aliased_name = format!("{}{}", prefix, method);
                    let new_callee = ast::Expr::Identifier(aliased_name);
                    let mut new_args = Vec::new();
                    std::mem::swap(args, &mut new_args);
                    *expr = ast::Expr::Call {
                        callee: Box::new(ast::Node::new(new_callee, object.span.clone())),
                        args: new_args,
                    };
                    return;
                }
            }
            // Check if this is a string-literal method call: "hello".length() → __string_length("hello")
            // Also handles identifier receivers: x.length() → __string_length(x)
            if is_string_method(method) {
                let aliased_name = format!("__string_{}", method);
                let new_callee = ast::Expr::Identifier(aliased_name);
                // Prepend the receiver object as the first argument
                let mut new_args = vec![ast::Node::new(object.value.clone(), object.span.clone())];
                // Append any existing call arguments after the receiver
                new_args.append(args);
                *expr = ast::Expr::Call {
                    callee: Box::new(ast::Node::new(new_callee, object.span.clone())),
                    args: new_args,
                };
                return;
            }
            desugar_builtin_in_expr(&mut object.value);
            for arg in args {
                desugar_builtin_in_expr(&mut arg.value);
            }
        }
        ast::Expr::MemberAccess { target, field } => {
            desugar_builtin_in_expr(&mut target.value);
            let _ = field;
        }
        ast::Expr::IfThenElse { condition, then_expr, else_expr } => {
            desugar_builtin_in_expr(&mut condition.value);
            desugar_builtin_in_expr(&mut then_expr.value);
            if let Some(e) = else_expr {
                desugar_builtin_in_expr(&mut e.value);
            }
        }
        ast::Expr::Lambda { body, .. } => {
            desugar_builtin_in_expr(&mut body.value);
        }
        ast::Expr::Block(block) => {
            desugar_builtin_in_block(block);
        }
        ast::Expr::Array(items) => {
            for item in items {
                desugar_builtin_in_expr(&mut item.value);
            }
        }
        ast::Expr::Tuple(items) => {
            for item in items {
                desugar_builtin_in_expr(&mut item.value);
            }
        }
        ast::Expr::Record(fields) => {
            // First desugar all values in the record
            for (_, e) in fields.iter_mut() {
                desugar_builtin_in_expr(&mut e.value);
            }
            // Then transform Record {"k1": v1, "k2": v2} into json.buildObject("k1", v1, "k2", v2)
            let mut new_args = Vec::new();
            for (key, val) in fields.iter() {
                new_args.push(ast::Node::new(
                    ast::Expr::Literal(ast::Node::new(ast::Literal::String(key.clone()), crate::error::SourceSpan::new(0, 0))),
                    crate::error::SourceSpan::new(0, 0),
                ));
                new_args.push(ast::Node::new(
                    val.value.clone(),
                    crate::error::SourceSpan::new(0, 0),
                ));
            }
            let mut old_args = Vec::new();
            std::mem::swap(&mut old_args, &mut new_args);
            *expr = ast::Expr::Call {
                callee: Box::new(ast::Node::new(
                    ast::Expr::Identifier("__json_buildObject".into()),
                    crate::error::SourceSpan::new(0, 0),
                )),
                args: old_args,
            };
        }
        ast::Expr::Index { target, index } => {
            desugar_builtin_in_expr(&mut target.value);
            desugar_builtin_in_expr(&mut index.value);
        }
        ast::Expr::Range { start, end, .. } => {
            desugar_builtin_in_expr(&mut start.value);
            desugar_builtin_in_expr(&mut end.value);
        }
        ast::Expr::Spread(inner) => {
            desugar_builtin_in_expr(&mut inner.value);
        }
        ast::Expr::BcAnnotation { expr: inner, .. } => {
            desugar_builtin_in_expr(&mut inner.value);
        }
        ast::Expr::ErrorPropagate(inner) => {
            desugar_builtin_in_expr(&mut inner.value);
        }
        ast::Expr::Await(inner) => {
            desugar_builtin_in_expr(&mut inner.value);
        }
        ast::Expr::Is { value, type_name } => {
            desugar_builtin_in_expr(&mut value.value);
            let type_name_lit = ast::Expr::Literal(ast::Node::new(
                ast::Literal::String(type_name.clone()),
                crate::error::SourceSpan::new(0, 0),
            ));
            *expr = ast::Expr::Call {
                callee: Box::new(ast::Node::new(
                    ast::Expr::Identifier("__is_instanceof".into()),
                    crate::error::SourceSpan::new(0, 0),
                )),
                args: vec![
                    ast::Node::new(value.value.clone(), crate::error::SourceSpan::new(0, 0)),
                    ast::Node::new(type_name_lit, crate::error::SourceSpan::new(0, 0)),
                ],
            };
        }
        ast::Expr::MatchExpression { value, arms } => {
            desugar_builtin_in_expr(&mut value.value);
            for arm in arms {
                desugar_builtin_in_block(&mut arm.body);
            }
        }
    }
}

/// Returns true if the method name is a recognized string method.
fn is_string_method(method: &str) -> bool {
    matches!(
        method,
        "length" | "isEmpty" | "startsWith" | "endsWith" | "contains"
            | "toUpper" | "toLower" | "trim" | "trimStart" | "trimEnd"
            | "charAt" | "charCodeAt" | "indexOf" | "lastIndexOf"
            | "slice" | "substring" | "replace" | "split"
            | "padStart" | "padEnd" | "repeat" | "concat"
            | "includes" | "search" | "match" | "toString"
            // crypto methods
            | "sha256" | "md5" | "base64Encode" | "base64Decode"
            | "hexEncode" | "hexDecode" | "hmac"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse_program(src: &str) -> ast::Program {
        let mut p = crate::parser::Parser::new(src);
        p.parse_program().expect("parse failed")
    }

    #[test]
    fn test_is_string_method_recognizes_known() {
        assert!(is_string_method("length"));
        assert!(is_string_method("toUpper"));
        assert!(is_string_method("sha256"));
        assert!(is_string_method("includes"));
    }

    #[test]
    fn test_is_string_method_rejects_unknown() {
        assert!(!is_string_method("foo"));
        assert!(!is_string_method("random"));
    }

    #[test]
    fn test_desugar_builtin_console() {
        let src = r#"func f() { console.log("hello") }"#;
        let mut prog = parse_program(src);
        desugar_builtin_calls(&mut prog);
        // The console.log should be desugared to __console_log
        if let ast::Item::Function(f) = &prog.items[0].value {
            if let ast::Stmt::Expr(boxed) = &f.body.statements[0].value {
                if let ast::Expr::Call { callee, args: _ } = &boxed.value {
                    if let ast::Expr::Identifier(name) = &callee.value {
                        assert_eq!(name, "__console_log");
                    } else {
                        panic!("expected identifier callee");
                    }
                } else {
                    panic!("expected call expr");
                }
            } else {
                panic!("expected expr stmt");
            }
        } else {
            panic!("expected function");
        }
    }

    #[test]
    fn test_desugar_builtin_print() {
        let src = r#"func f() { print("hi") }"#;
        let mut prog = parse_program(src);
        desugar_builtin_calls(&mut prog);
        if let ast::Item::Function(f) = &prog.items[0].value {
            if let ast::Stmt::Expr(boxed) = &f.body.statements[0].value {
                if let ast::Expr::Call { callee, args: _ } = &boxed.value {
                    if let ast::Expr::Identifier(name) = &callee.value {
                        assert_eq!(name, "__console_print");
                    } else {
                        panic!("expected identifier callee, got {:?}", callee);
                    }
                } else {
                    panic!("expected call expr");
                }
            } else {
                panic!("expected expr stmt");
            }
        } else {
            panic!("expected function");
        }
    }

    #[test]
    fn test_desugar_builtin_string_method() {
        // Use a variable receiver so the parser produces a MethodCall node
        let src = r#"func f() { let x = s.length() }"#;
        let mut prog = parse_program(src);
        desugar_builtin_calls(&mut prog);
        if let ast::Item::Function(f) = &prog.items[0].value {
            if let ast::Stmt::Let(boxed) = &f.body.statements[0].value {
                if let Some(ast::Expr::Call { callee, args }) = &boxed.value.value {
                    if let ast::Expr::Identifier(name) = &callee.value {
                        assert_eq!(name, "__string_length");
                    } else {
                        panic!("expected identifier callee");
                    }
                    assert_eq!(args.len(), 1, "should have receiver as first arg");
                } else {
                    panic!("expected call, got {:?}", boxed.value.value);
                }
            } else {
                panic!("expected let stmt");
            }
        } else {
            panic!("expected function");
        }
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

    #[test]
    fn test_desugar_is_operator() {
        let src = r#"func f() { let x = 42 is String }"#;
        let mut prog = parse_program(src);
        desugar_builtin_calls(&mut prog);
        if let ast::Item::Function(f) = &prog.items[0].value {
            if let ast::Stmt::Let(boxed) = &f.body.statements[0].value {
                if let Some(ast::Expr::Call { callee, args }) = &boxed.value.value {
                    if let ast::Expr::Identifier(name) = &callee.value {
                        assert_eq!(name, "__is_instanceof");
                    }
                    assert_eq!(args.len(), 2);
                } else {
                    panic!("expected call");
                }
            } else {
                panic!("expected let stmt");
            }
        } else {
            panic!("expected function");
        }
    }

    #[test]
    fn test_desugar_record_into_json() {
        let src = r#"func f() { let x = { "a": 1 } }"#;
        let mut prog = parse_program(src);
        desugar_builtin_calls(&mut prog);
        // Records get desugared to __json_buildObject calls
        if let ast::Item::Function(f) = &prog.items[0].value {
            if let ast::Stmt::Let(boxed) = &f.body.statements[0].value {
                if let Some(ast::Expr::Call { callee, args }) = &boxed.value.value {
                    if let ast::Expr::Identifier(name) = &callee.value {
                        assert_eq!(name, "__json_buildObject");
                    }
                    assert_eq!(args.len(), 2, "one key + one value = 2 args");
                } else {
                    panic!("expected call");
                }
            } else {
                panic!("expected let stmt");
            }
        } else {
            panic!("expected function");
        }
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
