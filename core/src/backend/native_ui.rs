//! Components for native screens (decision 33): each `component` becomes a
//! class the native backend already knows how to build. Its props and
//! state are fields; `render` runs the component's body and gives its view
//! tree as plain values, with each event as a closure, for
//! `elysium_rt::screen` to keep, show to the host and call back.

use crate::ast::*;
use crate::error::SourceSpan;

/// The mark on a class made from a component: the backend registers it.
pub const MARK: &str = "@component";

fn n<T>(v: T) -> Node<T> {
    Node::new(v, SourceSpan::new(0, 0))
}

fn b<T>(v: T) -> Box<Node<T>> {
    Box::new(n(v))
}

fn str_lit(t: &str) -> Expr {
    Expr::Literal(n(Literal::String(t.to_string())))
}

fn ident(name: &str) -> Expr {
    Expr::Identifier(name.to_string())
}

fn any_param(name: &str) -> Param {
    Param { name: name.to_string(), type_ann: Some(TypeExpr::Named("Any".into())), is_rest: false, refinement: None, default: None }
}

fn method(name: &str, params: Vec<Param>, statements: Vec<Node<Stmt>>, returns: bool) -> Function {
    Function {
        name: name.to_string(),
        params,
        return_type: if returns { Some(TypeExpr::Named("Any".into())) } else { None },
        body: Block { statements },
        is_async: false,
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
    }
}

fn assign(target: Expr, value: Expr) -> Node<Stmt> {
    n(Stmt::Assign(b(Assign { target: b(target), value: b(value) })))
}

fn this_field(name: &str) -> Expr {
    Expr::MemberAccess { target: b(ident("this")), field: name.to_string() }
}

fn lambda(param: &str, statements: Vec<Node<Stmt>>) -> Expr {
    Expr::Lambda { params: vec![any_param(param)], body: b(Expr::Block(Block { statements })) }
}

fn call_screen(f: &str, args: Vec<Expr>) -> Expr {
    Expr::MethodCall { object: b(ident("screen")), method: f.to_string(), args: args.into_iter().map(n).collect() }
}

/// Replace every component with its class.
pub fn lower_components(program: &mut Program) {
    let props: std::collections::HashMap<String, Vec<String>> = program
        .items
        .iter()
        .filter_map(|i| match &i.value {
            Item::Component(c) => Some((c.name.clone(), c.params.iter().map(|p| p.name.clone()).collect())),
            _ => None,
        })
        .collect();
    for item in &mut program.items {
        if let Item::Component(c) = &item.value {
            item.value = Item::Class(class_of(c, &props));
        }
    }
}

fn class_of(c: &Component, props: &std::collections::HashMap<String, Vec<String>>) -> Class {
    let mut fields = Vec::new();
    for p in &c.params {
        fields.push(ClassField { name: p.name.clone(), is_mutable: true, is_private: false, type_ann: Some(TypeExpr::Named("Any".into())) });
    }
    for s in &c.state_vars {
        fields.push(ClassField { name: s.name.clone(), is_mutable: true, is_private: false, type_ann: Some(TypeExpr::Named("Any".into())) });
    }
    let set_props: Vec<Node<Stmt>> = c
        .params
        .iter()
        .map(|p| assign(this_field(&p.name), Expr::Index { target: b(ident("__props")), index: b(str_lit(&p.name)) }))
        .collect();
    let mut init = set_props.clone();
    for s in &c.state_vars {
        let value = s.initial_value.clone().unwrap_or(Expr::Literal(n(Literal::Nil)));
        init.push(assign(this_field(&s.name), value));
    }
    let mut render = c.body.statements.clone();
    let tree = match &c.view {
        Some(v) => view(v, props),
        None => Expr::Literal(n(Literal::Nil)),
    };
    render.push(n(Stmt::Return(Some(b(tree)))));
    Class {
        name: c.name.clone(),
        fields,
        methods: vec![
            method("init", vec![any_param("__props")], init, false),
            method("__set_props", vec![any_param("__props")], set_props, false),
            method("render", vec![], render, true),
        ],
        doc_comment: Some(MARK.into()),
        implements: vec![],
    }
}

fn view(v: &ViewNode, props: &std::collections::HashMap<String, Vec<String>>) -> Expr {
    // `key={...}`: the view's place among its siblings, instead of its position.
    let key = v
        .args
        .iter()
        .find(|a| a.name.as_deref() == Some("key"))
        .map(|a| a.value.clone())
        .unwrap_or(Expr::Literal(n(Literal::Nil)));
    let args: Vec<&ViewArg> = v.args.iter().filter(|a| a.name.as_deref() != Some("key")).collect();
    if let Some(names) = props.get(&v.name) {
        let mut given: Vec<(String, Node<Expr>)> = args
            .iter()
            .enumerate()
            .map(|(i, a)| (a.name.clone().unwrap_or_else(|| names.get(i).cloned().unwrap_or_default()), n(a.value.clone())))
            .collect();
        // Views between its tags: its `children`.
        if names.iter().any(|p| p == "children") && !given.iter().any(|g| g.0 == "children") {
            given.push(("children".into(), n(children(&v.children, props))));
        }
        return Expr::Record(vec![
            ("t".into(), n(str_lit("comp"))),
            ("cls".into(), n(str_lit(&v.name))),
            ("props".into(), n(Expr::Record(given))),
            ("key".into(), n(key)),
        ]);
    }
    let mut named = Vec::new();
    let mut values = Vec::new();
    let mut on = Vec::new();
    for a in args {
        match &a.name {
            Some(name) => {
                named.push((name.clone(), n(a.value.clone())));
                if a.binding {
                    // `value <- name`: the input sets it.
                    on.push(("$bind".to_string(), n(lambda("__v", vec![assign(a.value.clone(), ident("__v"))]))));
                }
            }
            None => values.push(n(a.value.clone())),
        }
    }
    for h in &v.handlers {
        let param = h.param.clone().unwrap_or_else(|| "__event".into());
        on.push((h.event.clone(), n(lambda(&param, h.body.statements.clone()))));
    }
    Expr::Record(vec![
        ("t".into(), n(str_lit("el"))),
        ("name".into(), n(str_lit(&v.name))),
        ("a".into(), n(Expr::Record(named))),
        ("values".into(), n(Expr::Array(values))),
        ("children".into(), n(children(&v.children, props))),
        ("on".into(), n(Expr::Record(on))),
        ("key".into(), n(key)),
    ])
}

fn children(cs: &[ViewChild], props: &std::collections::HashMap<String, Vec<String>>) -> Expr {
    let items: Vec<Node<Expr>> = cs
        .iter()
        .map(|c| match c {
            ViewChild::View(v) => n(view(v, props)),
            // `{children}`: a list of views, flattened in with the rest.
            ViewChild::Splice { expr, .. } => n(expr.clone()),
            ViewChild::If { cond, then, els, .. } => n(Expr::IfThenElse {
                condition: b(cond.clone()),
                then_expr: b(children(then, props)),
                else_expr: Some(b(children(els, props))),
            }),
            ViewChild::For { var, iter, body, .. } => n(call_screen(
                "each",
                vec![
                    iter.clone(),
                    Expr::Lambda { params: vec![any_param(var)], body: b(children(body, props)) },
                ],
            )),
        })
        .collect();
    call_screen("flat", vec![Expr::Array(items)])
}

#[cfg(test)]
mod tests {
    /// A game's components become classes; the program must still check, or
    /// the build would use types found at places that are gone (gap 25: a
    /// string join compiled as a whole-number add, now and then).
    #[test]
    fn a_game_ui_program_checks_after_its_components_are_lowered() {
        let src = "component Panel {\n    state n = 0\n    Text(\"- \" + n)\n}\nfunc main() {\n    game.run(\"G\", 100, 100, (dt) -> {\n        game.ui(\"Panel\", 0.0, 0.0, 100.0)\n    })\n}\n";
        let mut program = crate::parser::Parser::new(src).parse_program().expect("parse");
        let mut first = crate::middle::type_checker::TypeChecker::new();
        first.check_program(&program).expect("checks before");
        super::lower_components(&mut program);
        let mut again = crate::middle::type_checker::TypeChecker::new();
        let checked = again.check_program(&program);
        assert!(checked.is_ok(), "{:?}", checked.err().map(|e| e.message));
    }
}
