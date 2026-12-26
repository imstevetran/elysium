use crate::ast::*;
use crate::error::Result;
use crate::lexer::{Token, TokenStream};

/// Recursive descent parser for Elysium 2.0
pub struct Parser {
    tokens: Vec<(usize, Token, usize)>,
    pos: usize,
    /// The source, for names after `.` that happen to be keywords.
    source: String,
    /// Set by `expect` / `actual(...)` for the function definition that follows.
    next_platform: Platform,
}

impl Parser {
    pub fn new(input: &str) -> Self {
        let tokens: Vec<_> = TokenStream::new(input).collect();
        Self {
            source: input.to_string(),
            tokens,
            pos: 0,
            next_platform: Platform::Common,
        }
    }

    pub fn parse_program(&mut self) -> Result<Program> {
        let mut items = Vec::new();
        let mut top_stmts = Vec::new();
        while self.pos < self.tokens.len() {
            // Platform code: `expect func ...` and `actual(js) func ...`.
            if let Some(item) = self.parse_platform_func()? {
                items.push(item);
                continue;
            }
            // `interface Name {`: a word, not a keyword (so `interface` stays a name elsewhere).
            if self.peek_interface() {
                items.push(self.parse_interface_def()?);
                continue;
            }
            // `hardware gps { ... }` and `profile Board: Chip { ... }`: words too.
            if self.peek_decl("hardware") {
                items.extend(self.parse_hardware_def()?);
                continue;
            }
            if self.peek_decl("profile") {
                items.push(self.parse_profile_def()?);
                continue;
            }
            // `theme { primary: "#1F3A5F" }` and `theme dark { ... }`.
            if matches!(self.tok_at(0), Some(Token::Identifier(n)) if n == "theme")
                && (matches!(self.tok_at(1), Some(Token::LBrace)) || (matches!(self.tok_at(1), Some(Token::Identifier(_))) && matches!(self.tok_at(2), Some(Token::LBrace))))
            {
                items.push(self.parse_theme_def()?);
                continue;
            }
            // Check for modifiers (private, lazy) before items and statements
            let is_mod = self.peek_is(&Token::Private) || self.peek_is(&Token::Lazy);

            if self.peek_is(&Token::Let)
                || self.peek_is(&Token::Var)
                || self.peek_is(&Token::Func)
                || self.peek_is(&Token::Async)
                || self.peek_is(&Token::Schedule)
                || self.peek_is(&Token::Class)
                || self.peek_is(&Token::Enum)
                || self.peek_is(&Token::Component)
                || self.peek_is(&Token::Typealias)
                || self.peek_is(&Token::Import)
                || self.peek_is(&Token::Spec)
                || self.peek_word_then_string("describe")
                || self.peek_is(&Token::Worker)
                || self.peek_is(&Token::Extension)
                || is_mod
            {
                // For modifiers, peek ahead to determine if this is a func item
                if is_mod {
                    let peek2 = if self.pos + 1 < self.tokens.len() {
                        Some(&self.tokens[self.pos + 1].1)
                    } else {
                        None
                    };
                    let peek3 = if self.pos + 2 < self.tokens.len() {
                        Some(&self.tokens[self.pos + 2].1)
                    } else {
                        None
                    };
                    // Modifier followed by func/async/class → item
                    // Modifier followed by another modifier then func/async/class → item
                    // Otherwise → stmt (private/lazy let/var)
                    let is_func_item = matches!(peek2, Some(Token::Func | Token::Async | Token::Class))
                        || (matches!(peek2, Some(Token::Private | Token::Lazy))
                            && matches!(peek3, Some(Token::Func | Token::Async | Token::Class)));
                    if is_func_item {
                        items.push(self.parse_item()?);
                    } else {
                        top_stmts.push(self.parse_stmt()?);
                    }
                } else {
                    // Check if we have a function/class/etc — these are items
                    if self.peek_is(&Token::Func) || self.peek_is(&Token::Async)
                        || self.peek_is(&Token::Schedule)
                        || self.peek_is(&Token::Class) || self.peek_is(&Token::Enum)
                        || self.peek_is(&Token::Component) || self.peek_is(&Token::Typealias)
                        || self.peek_is(&Token::Import)
                        || self.peek_is(&Token::Spec)
                        || self.peek_word_then_string("describe")
                        || self.peek_is(&Token::Worker)
                        || self.peek_is(&Token::Extension)
                    {
                        items.push(self.parse_item()?);
                    } else {
                        // let/var at top level: collect into synthetic main
                        top_stmts.push(self.parse_stmt()?);
                    }
                }
            } else {
                // Expression statement at top level
                top_stmts.push(self.parse_stmt()?);
            }
        }

        // If there are top-level statements, wrap them in a synthetic main function.
        // With a `func main()` of its own, they're the file's setup instead, run first.
        if !top_stmts.is_empty() {
            let saved_span = top_stmts.first().unwrap().span.clone();
            let has_main = items
                .iter()
                .any(|i| matches!(&i.value, Item::Function(f) if f.name == "main"));
            let name = if has_main { "__init_main" } else { "main" };
            items.push(Node::new(
                Item::Function(Function {
                    name: name.to_string(),
                    params: vec![],
                    return_type: None,
                    body: Block { statements: top_stmts },
                is_async: false,
                is_private: false,
                is_lazy: false,
                is_getter: false,
                is_setter: false,
                schedule_expr: None,
                doc_comment: None,
                bc_reason: None,
                stub_envs: None,
                type_params: Vec::new(),
                is_throws: false,
                platform: Platform::Common,
                needs: Vec::new(),
            }),
            saved_span,
            ));
        }

        Ok(Program { items })
    }

    // ==================== ITEMS ====================

    fn parse_item(&mut self) -> Result<Node<Item>> {
        if self.peek_is(&Token::Schedule) {
            self.parse_scheduled_func_def()
        } else if self.peek_is(&Token::Func) {
            self.parse_func_def(false, false, None)
        } else if self.peek_is(&Token::Async) {
            self.parse_async_func_def(false, false, None)
        } else if self.peek_is(&Token::Private) || self.peek_is(&Token::Lazy) {
            self.parse_func_or_class_with_mods()
        } else if self.peek_is(&Token::Class) {
            self.parse_class_def()
        } else if self.peek_interface() {
            self.parse_interface_def()
        } else if self.peek_is(&Token::Enum) {
            self.parse_enum_def()
        } else if self.peek_is(&Token::Component) {
            self.parse_component_def()
        } else if self.peek_is(&Token::Typealias) {
            self.parse_typealias_def()
        } else if self.peek_is(&Token::Import) {
            self.parse_import()
        } else if self.peek_is(&Token::Spec) || self.peek_word_then_string("describe") {
            self.parse_spec()
        } else if self.peek_is(&Token::Worker) {
            self.parse_worker_def()
        } else if self.peek_is(&Token::Extension) {
            self.parse_extension_stmt()
        } else {
            Err(self.error("expected a top-level definition"))
        }
    }

    /// Parse: `schedule "cron_expr" func name(...) { ... }`
    fn parse_scheduled_func_def(&mut self) -> Result<Node<Item>> {
        self.advance(); // "schedule"
        let (_, cron_expr) = self.expect_string()?;
        // Now expect func or async func
        if self.peek_is(&Token::Func) {
            self.parse_func_def(false, false, Some(cron_expr))
        } else if self.peek_is(&Token::Async) {
            self.parse_async_func_def(false, false, Some(cron_expr))
        } else {
            Err(self.error("expected `func` or `async func` after schedule expression"))
        }
    }

    /// Parse optional `private` and `lazy` modifiers before a `func`, `async func`, or `class`.
    /// Also handles `schedule` keyword.
    fn parse_func_or_class_with_mods(&mut self) -> Result<Node<Item>> {
        let mut is_private = false;
        let mut is_lazy = false;
        loop {
            if self.peek_is(&Token::Private) && !is_private {
                self.advance();
                is_private = true;
            } else if self.peek_is(&Token::Lazy) && !is_lazy {
                self.advance();
                is_lazy = true;
            } else {
                break;
            }
        }
        if self.peek_is(&Token::Func) {
            self.parse_func_def(is_private, is_lazy, None)
        } else if self.peek_is(&Token::Async) {
            self.parse_async_func_def(is_private, is_lazy, None)
        } else if self.peek_is(&Token::Class) {
            // private class (class-level access control noted but not enforced at runtime)
            self.parse_class_def()
        } else {
            Err(self.error("expected function, async function, or class after modifier"))
        }
    }

    fn parse_func_def(&mut self, is_private: bool, is_lazy: bool, schedule_expr: Option<String>) -> Result<Node<Item>> {
        let start = self.advance_span_start(); // "func"
        // After `func` a name can't be anything else, so keywords are fine (`func describe()`).
        let name = self.expect_member_name()?;
        // Parse optional generic type params: `<T, U>`
        let type_params = self.parse_type_params()?;
        self.expect(&Token::LParen)?;
        let params = self.parse_params()?;
        self.expect(&Token::RParen)?;
        let is_throws = self.parse_throws();
        let return_type = self.parse_return_type()?;
        let bc_reason = self.parse_bc_annotation()?;
        let needs = self.parse_needs_clause()?;
        let (stub_envs, body) = if self.next_platform == Platform::Expect {
            (None, Block { statements: vec![] })
        } else {
            self.parse_stub_or_body()?
        };
        let (_, end) = self.last_span();
        Ok(Node::new(
            Item::Function(Function {
                name,
                params,
                return_type,
                body,
                is_async: false,
                is_private,
                is_lazy,
                is_getter: false,
                is_setter: false,
                schedule_expr,
                doc_comment: None,
                bc_reason,
                stub_envs,
                type_params,
                is_throws,
                platform: std::mem::take(&mut self.next_platform),
                needs,
            }),
            crate::error::SourceSpan::new(start, end - start),
        ))
    }

    fn parse_async_func_def(&mut self, is_private: bool, is_lazy: bool, schedule_expr: Option<String>) -> Result<Node<Item>> {
        let start = self.advance_span_start(); // "async"
        self.expect(&Token::Func)?;
        let name = self.expect_identifier()?;
        // Parse optional generic type params: `<T, U>`
        let type_params = self.parse_type_params()?;
        self.expect(&Token::LParen)?;
        let params = self.parse_params()?;
        self.expect(&Token::RParen)?;
        let is_throws = self.parse_throws();
        let return_type = self.parse_return_type()?;
        let needs = self.parse_needs_clause()?;
        let (stub_envs, body) = if self.next_platform == Platform::Expect {
            (None, Block { statements: vec![] })
        } else {
            self.parse_stub_or_body()?
        };
        let (_, end) = self.last_span();
        Ok(Node::new(
            Item::Function(Function {
                name,
                params,
                return_type,
                body,
                is_async: true,
                is_private,
                is_lazy,
                is_getter: false,
                is_setter: false,
                schedule_expr,
                doc_comment: None,
                bc_reason: None,
                stub_envs,
                type_params,
                is_throws,
                platform: std::mem::take(&mut self.next_platform),
                needs,
            }),
            crate::error::SourceSpan::new(start, end - start),
        ))
    }

    /// `expect func f(x: Int) -> T` (no body) or `actual(js, web) func f(x: Int) -> T { ... }`.
    fn parse_platform_func(&mut self) -> Result<Option<Node<Item>>> {
        let tok = |p: &Self, i: usize| p.tokens.get(p.pos + i).map(|t| t.1.clone());
        let is_func = |t: Option<Token>| matches!(t, Some(Token::Func) | Some(Token::Async));
        if self.peek_is(&Token::Expect) && is_func(tok(self, 1)) {
            self.advance(); // "expect"
            self.next_platform = Platform::Expect;
            return Ok(Some(if self.peek_is(&Token::Async) {
                self.parse_async_func_def(false, false, None)?
            } else {
                self.parse_func_def(false, false, None)?
            }));
        }
        let is_actual = matches!(tok(self, 0), Some(Token::Identifier(ref n)) if n == "actual")
            && matches!(tok(self, 1), Some(Token::LParen));
        if !is_actual {
            return Ok(None);
        }
        // Find the matching `)` and make sure a function follows.
        let mut i = 2;
        while let Some(t) = tok(self, i) {
            if matches!(t, Token::RParen) {
                break;
            }
            i += 1;
        }
        if !is_func(tok(self, i + 1)) {
            return Ok(None);
        }
        self.advance(); // "actual"
        self.advance(); // "("
        let mut targets = Vec::new();
        while !self.peek_is(&Token::RParen) {
            targets.push(self.expect_member_name()?);
            if self.peek_is(&Token::Comma) {
                self.advance();
            }
        }
        self.advance(); // ")"
        if targets.is_empty() {
            return Err(self.error("`actual(...)` needs at least one target, for example `actual(js)`"));
        }
        self.next_platform = Platform::Actual(targets);
        Ok(Some(if self.peek_is(&Token::Async) {
            self.parse_async_func_def(false, false, None)?
        } else {
            self.parse_func_def(false, false, None)?
        }))
    }

    /// Parse `stub` or `stub: [env1, env2]` which replaces the function body.
    /// If no `stub`, parse a normal block body.
    /// Returns (stub_envs, body) where body is empty if stub.
    fn parse_stub_or_body(&mut self) -> Result<(Option<Vec<String>>, Block)> {
        if self.peek_is(&Token::Stub) {
            self.advance(); // "stub"
            let envs = if self.peek_is(&Token::Colon) {
                self.advance(); // ":"
                self.expect(&Token::LBracket)?; // "["
                let mut envs = Vec::new();
                if !self.peek_is(&Token::RBracket) {
                    let first = self.expect_identifier()?;
                    envs.push(first);
                    while self.peek_is(&Token::Comma) {
                        self.advance(); // ","
                        if self.peek_is(&Token::RBracket) {
                            break;
                        }
                        let env = self.expect_identifier()?;
                        envs.push(env);
                    }
                }
                self.expect(&Token::RBracket)?; // "]"
                Some(envs)
            } else {
                // stub without env spec = matches all environments
                Some(vec![])
            };
            Ok((envs, Block { statements: vec![] }))
        } else {
            let body = self.parse_block()?;
            Ok((None, body))
        }
    }

    fn parse_params(&mut self) -> Result<Vec<Param>> {
        let params = self.parse_props()?;
        if let Some(p) = params.iter().find(|p| p.default.is_some()) {
            return Err(self.error(&format!(
                "a function's parameter `{}` has no default; only a component's props do. Make it optional (`{}: T?`) and use `{} ?? value`",
                p.name, p.name, p.name
            )));
        }
        Ok(params)
    }

    /// A component's props: parameters that may have a default (`size: Int = 16`).
    fn parse_props(&mut self) -> Result<Vec<Param>> {
        let mut params = Vec::new();
        if !self.peek_is(&Token::RParen) {
            params.push(self.parse_param()?);
            while self.peek_is(&Token::Comma) {
                self.advance(); // ","
                if self.peek_is(&Token::RParen) {
                    break;
                }
                params.push(self.parse_param()?);
            }
        }
        Ok(params)
    }

    fn parse_param(&mut self) -> Result<Param> {
        let is_rest = self.peek_is(&Token::Ellipsis);
        if is_rest {
            self.advance(); // "..."
        }
        let name = self.expect_identifier()?;
        let type_ann = if self.peek_is(&Token::Colon) {
            self.advance(); // ":"
            Some(self.parse_type_expr()?)
        } else {
            None
        };
        let refinement = self.parse_refinement()?;
        // `size: Int = 16`: a component's prop that may be left out.
        let default = if self.peek_is(&Token::Assign) {
            self.advance(); // "="
            Some(self.parse_expr()?)
        } else {
            None
        };
        Ok(Param {
            name,
            type_ann,
            is_rest,
            refinement,
            default,
        })
    }

    /// Parse optional generic type parameters: `<T, U>`
    /// Returns an empty vec if no `<` follows the current position.
    fn parse_type_params(&mut self) -> Result<Vec<String>> {
        if !self.peek_is(&Token::Lt) {
            return Ok(Vec::new());
        }
        self.advance(); // "<"
        let mut params = Vec::new();
        if !self.peek_is(&Token::Gt) {
            let name = self.expect_identifier()?;
            params.push(name);
            while self.peek_is(&Token::Comma) {
                self.advance(); // ","
                if self.peek_is(&Token::Gt) {
                    break;
                }
                let name = self.expect_identifier()?;
                params.push(name);
            }
        }
        self.expect(&Token::Gt)?;
        Ok(params)
    }

    /// Optional contract after a type: `only >= 0`, `only 1...10` (decision 19).
    fn parse_refinement(&mut self) -> Result<Option<Refinement>> {
        if !self.peek_is(&Token::Only) {
            return Ok(None);
        }
        self.advance(); // "only"
        let op = if self.peek_is(&Token::GtEq) {
            Some(BinaryOpKind::Ge)
        } else if self.peek_is(&Token::Gt) {
            Some(BinaryOpKind::Gt)
        } else if self.peek_is(&Token::LtEq) {
            Some(BinaryOpKind::Le)
        } else if self.peek_is(&Token::Lt) {
            Some(BinaryOpKind::Lt)
        } else if self.peek_is(&Token::EqEq) {
            Some(BinaryOpKind::Eq)
        } else if self.peek_is(&Token::NotEq) {
            Some(BinaryOpKind::Ne)
        } else {
            None
        };
        if let Some(op) = op {
            self.advance();
            let bound = self.parse_unary_expr()?;
            return Ok(Some(Refinement::Compare(op, bound)));
        }
        match self.parse_expr()? {
            Expr::Range { start, end, inclusive } => Ok(Some(Refinement::Range {
                start: start.value,
                end: end.value,
                inclusive,
            })),
            _ => Err(self.error("expected a rule after `only`, for example `only >= 0` or `only 1...10`")),
        }
    }

    /// Optional `throws` after the parameter list (decision 16).
    fn parse_throws(&mut self) -> bool {
        if self.peek_is(&Token::Throws) {
            self.advance();
            true
        } else {
            false
        }
    }

    fn parse_return_type(&mut self) -> Result<Option<TypeExpr>> {
        if self.peek_is(&Token::Arrow) {
            self.advance(); // "->"
            Ok(Some(self.parse_type_expr()?))
        } else {
            Ok(None)
        }
    }

    fn parse_bc_annotation(&mut self) -> Result<Option<String>> {
        if self.peek_is(&Token::Bc) || self.peek_is(&Token::Because) {
            self.advance(); // "bc" or "because"
            let reason = if self.is_string_lit() {
                let (_, val) = self.expect_string()?;
                Some(val)
            } else {
                None
            };
            Ok(reason)
        } else {
            Ok(None)
        }
    }

    // ==================== TYPES ====================

    fn parse_type_expr(&mut self) -> Result<TypeExpr> {
        let mut types = vec![self.parse_primary_type()?];
        // Handle union types: T | U | V
        while self.peek_is(&Token::Pipe) {
            self.advance(); // "|"
            types.push(self.parse_primary_type()?);
        }
        if types.len() == 1 {
            Ok(types.into_iter().next().unwrap())
        } else {
            Ok(TypeExpr::Union(types))
        }
    }

    /// A type, and `?` after it for "or nil": `Int?`, `[Int]?`, `{v: Int}?`.
    fn parse_primary_type(&mut self) -> Result<TypeExpr> {
        let mut t = self.parse_type_alone()?;
        while self.peek_is(&Token::Question) {
            self.advance(); // "?"
            if !matches!(t, TypeExpr::Option(_)) {
                t = TypeExpr::Option(Box::new(t));
            }
        }
        Ok(t)
    }

    fn parse_type_alone(&mut self) -> Result<TypeExpr> {
        // Record type: { name: Type, name: Type, ... }
        if self.peek_is(&Token::LBrace) {
            return self.parse_record_type();
        }
        // Parenthesized types: (T) or (T1, T2, ...) tuples
        if self.peek_is(&Token::LParen) {
            self.advance(); // "("
            let mut types = Vec::new();
            if !self.peek_is(&Token::RParen) {
                types.push(self.parse_type_expr()?); // use parse_type_expr for union inside parens
                while self.peek_is(&Token::Comma) {
                    self.advance(); // ","
                    types.push(self.parse_type_expr()?);
                }
            }
            self.expect(&Token::RParen)?;
            // A function type: `(Todo) -> Nil`, `() -> Int`, `(String) throws -> Int`.
            let throws = self.peek_is(&Token::Throws) && matches!(self.tok_at(1), Some(Token::Arrow));
            if throws {
                self.advance();
            }
            if self.peek_is(&Token::Arrow) {
                self.advance();
                let ret = self.parse_type_expr()?;
                return Ok(TypeExpr::Function(types, Box::new(ret), throws));
            }
            if types.is_empty() {
                return Err(self.error("`()` needs `-> Type` after it, for a function type"));
            }
            if types.len() == 1 {
                Ok(types.into_iter().next().unwrap())
            } else {
                Ok(TypeExpr::Tuple(types))
            }
        } else if self.peek_is(&Token::LBracket) {
            self.advance(); // "["
            let inner = self.parse_type_expr()?;
            self.expect(&Token::RBracket)?;
            Ok(TypeExpr::Array(Box::new(inner)))
        } else if self.is_identifier() {
            let name = self.expect_identifier()?;
            self.parse_named_type(name)
        } else {
            return Err(self.error("expected a type"));
        }
    }

    /// At `<` after a type's name: whether a type's arguments follow
    /// (`Task<Int>`, `Box<[Int]>`) and close with `>`, rather than a
    /// comparison (`x as Int < y`).
    fn closes_type_args(&self) -> bool {
        let mut depth = 0;
        let mut i = 0;
        let mut seen = false;
        while let Some(t) = self.tok_at(i) {
            match t {
                Token::Lt => depth += 1,
                Token::Gt => {
                    depth -= 1;
                    if depth == 0 {
                        return seen;
                    }
                }
                Token::Identifier(_) => seen = true,
                Token::Comma | Token::LBracket | Token::RBracket | Token::Question | Token::Dot
                | Token::LParen | Token::RParen | Token::Arrow | Token::Colon | Token::LBrace | Token::RBrace => {}
                _ => return false,
            }
            i += 1;
        }
        false
    }

    fn parse_record_type(&mut self) -> Result<TypeExpr> {
        self.advance(); // "{"
        let mut fields = Vec::new();
        while !self.peek_is(&Token::RBrace) && self.pos < self.tokens.len() {
            let name = self.expect_identifier()?;
            self.expect(&Token::Colon)?;
            let type_expr = self.parse_type_expr()?;
            fields.push((name, type_expr));
            // Optional trailing comma
            if self.peek_is(&Token::Comma) {
                self.advance();
            }
        }
        self.expect(&Token::RBrace)?;
        Ok(TypeExpr::Record(fields))
    }

    fn parse_named_type(&mut self, name: String) -> Result<TypeExpr> {
        // `lib.Box`: a type of a file imported `as lib` (which is `lib_Box`).
        let name = self.qualified_name(name);
        // Handle generic types: Option<T>, Result<T, E>
        if self.peek_is(&Token::Lt) {
            // This is "<" which we also parse, but our tokenizer uses it for less-than
            // For simplicity, handle known generic types
            let known = matches!(name.as_str(), "Result" | "Option" | "Array");
            match known || self.closes_type_args() {
                true => {
                    self.advance(); // "<"
                    let mut params = Vec::new();
                    params.push(self.parse_type_expr()?);
                    while self.peek_is(&Token::Comma) {
                        self.advance(); // ","
                        params.push(self.parse_type_expr()?);
                    }
                    self.expect(&Token::Gt)?;
                    Ok(TypeExpr::Generic(name, params))
                }
                false => Ok(TypeExpr::Named(name)),
            }
        } else {
            Ok(TypeExpr::Named(name))
        }
    }

    // ==================== CLASSES ====================

    fn parse_class_def(&mut self) -> Result<Node<Item>> {
        let start = self.advance_span_start(); // "class"
        let name = self.expect_identifier()?;
        // `class Square: Shape, Named`: the interfaces it meets.
        let mut implements = Vec::new();
        if self.peek_is(&Token::Colon) {
            self.advance();
            loop {
                let first = self.expect_identifier()?;
                implements.push(self.qualified_name(first));
                if !self.peek_is(&Token::Comma) {
                    break;
                }
                self.advance();
            }
        }
        self.expect(&Token::LBrace)?;
        let mut fields = Vec::new();
        let mut methods = Vec::new();
        // Fields written with a value: `var on: Bool = false`.
        let mut defaults: Vec<(String, Node<Expr>)> = Vec::new();
        while !self.peek_is(&Token::RBrace) && self.pos < self.tokens.len() {
            // Check if this looks like a method (private/lazy/init/func/getter/setter) or a field (let/var/private-field)
            let is_method_start = self.peek_is(&Token::Func)
                || self.peek_is(&Token::Async)
                || self.peek_is(&Token::Init)
                || self.peek_is_getter_setter();
            let is_mod_before_method = (self.peek_is(&Token::Private) || self.peek_is(&Token::Lazy))
                && {
                    let p2 = if self.pos + 1 < self.tokens.len() { Some(&self.tokens[self.pos + 1].1) } else { None };
                    matches!(p2, Some(Token::Func | Token::Async | Token::Init | Token::Private | Token::Lazy))
                };
            if is_method_start || is_mod_before_method {
                if let Item::Function(f) = self.parse_func_in_class()?.value {
                    methods.push(f);
                }
            } else {
                let field = self.parse_class_field()?;
                if self.peek_is(&Token::Assign) {
                    self.advance(); // "="
                    let at = self.tokens.get(self.pos).map(|t| t.0).unwrap_or(0);
                    let value = self.parse_expr()?;
                    let (_, to) = self.last_span();
                    defaults.push((field.name.clone(), Node::new(value, crate::error::SourceSpan::new(at, to.saturating_sub(at)))));
                }
                fields.push(field);
            }
        }
        self.expect(&Token::RBrace)?;
        if !defaults.is_empty() {
            self.give_fields_defaults(&fields, &defaults, &mut methods)?;
        }
        let (_, end) = self.last_span();
        Ok(Node::new(
            Item::Class(Class {
                name,
                fields,
                methods,
                doc_comment: None,
                implements,
            }),
            crate::error::SourceSpan::new(start, end - start),
        ))
    }

    /// `interface Shape { func area() -> Float  func name() -> String }`:
    /// methods without bodies, each on its own line.
    fn parse_interface_def(&mut self) -> Result<Node<Item>> {
        let start = self.advance_span_start(); // "interface"
        let name = self.expect_identifier()?;
        self.expect(&Token::LBrace)?;
        let mut methods = Vec::new();
        while !self.peek_is(&Token::RBrace) && self.pos < self.tokens.len() {
            let is_async = self.peek_is(&Token::Async);
            if is_async {
                self.advance();
            }
            if !self.peek_is(&Token::Func) {
                return Err(self.error("an interface lists methods: `func name(params) -> Type`, without a body"));
            }
            self.advance();
            let method = self.expect_member_name()?;
            let type_params = self.parse_type_params()?;
            self.expect(&Token::LParen)?;
            let params = self.parse_params()?;
            self.expect(&Token::RParen)?;
            let is_throws = self.parse_throws();
            let return_type = self.parse_return_type()?;
            if self.peek_is(&Token::LBrace) {
                return Err(self.error(&format!("`{}` in interface `{}` has a body; an interface only says what a method takes and gives (the class has the body)", method, name)));
            }
            methods.push(Function {
                name: method,
                params,
                return_type,
                body: Block { statements: vec![] },
                is_async,
                is_private: false,
                is_lazy: false,
                is_getter: false,
                is_setter: false,
                schedule_expr: None,
                doc_comment: None,
                bc_reason: None,
                stub_envs: None,
                type_params,
                is_throws,
                platform: Platform::Common,
                needs: Vec::new(),
            });
        }
        self.expect(&Token::RBrace)?;
        let (_, end) = self.last_span();
        Ok(Node::new(Item::Interface(Interface { name, methods, doc_comment: None }), crate::error::SourceSpan::new(start, end - start)))
    }

    /// Fields with a value start with it: the class's `init` sets them
    /// first. A class without an `init` gets one that takes the other
    /// fields, in order, so `Dev("lamp")` makes a `Dev` whose `on` is false.
    fn give_fields_defaults(&self, fields: &[ClassField], defaults: &[(String, Node<Expr>)], methods: &mut Vec<Function>) -> Result<()> {
        let this_field = |name: &str, span: &crate::error::SourceSpan| -> Result<Node<Expr>> {
            Ok(Node::new(Parser::new(&format!("this.{}", name)).parse_expr()?, span.clone()))
        };
        let assign = |target: Node<Expr>, value: Node<Expr>| -> Node<Stmt> {
            let span = value.span.clone();
            Node::new(Stmt::Assign(Box::new(Node::new(Assign { target: Box::new(target), value: Box::new(value) }, span.clone()))), span)
        };
        let mut start: Vec<Node<Stmt>> = Vec::new();
        for (name, value) in defaults {
            start.push(assign(this_field(name, &value.span)?, value.clone()));
        }
        if let Some(init) = methods.iter_mut().find(|m| m.name == "init") {
            start.extend(init.body.statements.drain(..));
            init.body.statements = start;
            return Ok(());
        }
        let mut params = Vec::new();
        for f in fields.iter().filter(|f| !defaults.iter().any(|(n, _)| n == &f.name)) {
            let span = crate::error::SourceSpan::new(0, 0);
            start.push(assign(this_field(&f.name, &span)?, Node::new(Parser::new(&f.name).parse_expr()?, span)));
            params.push(Param { name: f.name.clone(), type_ann: f.type_ann.clone(), is_rest: false, refinement: None, default: None });
        }
        methods.push(Function {
            name: "init".to_string(),
            params,
            return_type: None,
            body: Block { statements: start },
            is_async: false,
            is_private: false,
            is_lazy: false,
            is_getter: false,
            is_setter: false,
            schedule_expr: None,
            doc_comment: None,
            bc_reason: None,
            stub_envs: None,
            type_params: Vec::new(),
            is_throws: false,
            platform: Platform::Common,
            needs: Vec::new(),
        });
        Ok(())
    }

    fn parse_class_field(&mut self) -> Result<ClassField> {
        let is_private = if self.peek_is(&Token::Private) {
            self.advance(); // "private"
            true
        } else {
            false
        };
        let is_mutable = if self.peek_is(&Token::Var) {
            self.advance(); // "var"
            true
        } else {
            self.expect(&Token::Let)?;
            false
        };
        let name = self.expect_identifier()?;
        let type_ann = if self.peek_is(&Token::Colon) {
            self.advance(); // ":"
            Some(self.parse_type_expr()?)
        } else {
            None
        };
        Ok(ClassField {
            name,
            is_mutable,
            is_private,
            type_ann,
        })
    }

    fn parse_func_in_class(&mut self) -> Result<Node<Item>> {
        // Parse optional `private` and `lazy` modifiers
        let mut is_private = false;
        let mut is_lazy = false;
        loop {
            if self.peek_is(&Token::Private) && !is_private {
                self.advance();
                is_private = true;
            } else if self.peek_is(&Token::Lazy) && !is_lazy {
                self.advance();
                is_lazy = true;
            } else {
                break;
            }
        }
        // Parse optional `init` (constructor) or `async func` or plain `func`
        if self.peek_is(&Token::Init) {
            // `init` is sugar for a constructor method named after the class
            // but we just keep it as "init" for now — the class context provides the name
            self.advance(); // consume "init"
            self.expect(&Token::LParen)?;
            let params = self.parse_params()?;
            self.expect(&Token::RParen)?;
            let is_throws = self.parse_throws();
            let return_type = None; // init has no return type
            let body = self.parse_block()?;
            let (_, end) = self.last_span();
            Ok(Node::new(
                Item::Function(Function {
                    name: "init".to_string(),
                    params,
                    return_type,
                    body,
                    is_async: false,
                    is_private,
                    is_lazy,
                    is_getter: false,
                    is_setter: false,
                    schedule_expr: None,
                    doc_comment: None,
                    bc_reason: None,
                    stub_envs: None,
                    type_params: Vec::new(),
                    is_throws: is_throws,
                    platform: Platform::Common,
                    needs: Vec::new(),
                }),
                crate::error::SourceSpan::new(0, end),
            ))
        } else if self.pos < self.tokens.len() && matches!(&self.tokens[self.pos].1, Token::Identifier(s) if s == "get") {
            // Detect getter: `get propName { body }` — must be followed by identifier and `{`
            let next = self.pos + 1;
            if next < self.tokens.len() && matches!(&self.tokens[next].1, Token::Identifier(_))
                && next + 1 < self.tokens.len() && matches!(&self.tokens[next + 1].1, Token::LBrace)
            {
                self.advance(); // consume "get"
                let name = self.expect_identifier()?;
                let body = self.parse_block()?;
                let (_, end) = self.last_span();
                Ok(Node::new(
                    Item::Function(Function {
                        name,
                        params: vec![],
                        return_type: None,
                        body,
                        is_async: false,
                        is_private,
                        is_lazy,
                        is_getter: true,
                        is_setter: false,
                        schedule_expr: None,
                        doc_comment: None,
                        bc_reason: None,
                        stub_envs: None,
                        type_params: Vec::new(),
                        is_throws: false,
                        platform: Platform::Common,
                        needs: Vec::new(),
                    }),
                    crate::error::SourceSpan::new(0, end),
                ))
            } else {
                // Not a getter, parse as regular `func` with `get` as the function name
                self.parse_func_def(is_private, is_lazy, None)
            }
        } else if self.pos < self.tokens.len() && matches!(&self.tokens[self.pos].1, Token::Identifier(s) if s == "set") {
            // Detect setter: `set propName(param) { body }` — must be followed by identifier and `(`
            let next = self.pos + 1;
            if next < self.tokens.len() && matches!(&self.tokens[next].1, Token::Identifier(_))
                && next + 1 < self.tokens.len() && matches!(&self.tokens[next + 1].1, Token::LParen)
            {
                self.advance(); // consume "set"
                let name = self.expect_identifier()?;
                self.expect(&Token::LParen)?;
                let params = self.parse_params()?;
                self.expect(&Token::RParen)?;
                let body = self.parse_block()?;
                let (_, end) = self.last_span();
                Ok(Node::new(
                    Item::Function(Function {
                        name,
                        params,
                        return_type: None,
                        body,
                        is_async: false,
                        is_private,
                        is_lazy,
                        is_getter: false,
                        is_setter: true,
                        schedule_expr: None,
                        doc_comment: None,
                        bc_reason: None,
                        stub_envs: None,
                        type_params: Vec::new(),
                        is_throws: false,
                        platform: Platform::Common,
                        needs: Vec::new(),
                    }),
                    crate::error::SourceSpan::new(0, end),
                ))
            } else {
                // Not a setter, parse as regular `func` with `set` as the function name
                self.parse_func_def(is_private, is_lazy, None)
            }
        } else {
            self.parse_func_def(is_private, is_lazy, None)
        }
    }

    // ==================== ENUMS ====================

    fn parse_enum_def(&mut self) -> Result<Node<Item>> {
        let start = self.advance_span_start(); // "enum"
        let name = self.expect_identifier()?;
        self.expect(&Token::LBrace)?;
        let mut variants = Vec::new();
        while !self.peek_is(&Token::RBrace) && self.pos < self.tokens.len() {
            variants.push(self.parse_enum_variant()?);
            if self.peek_is(&Token::Comma) {
                self.advance(); // ","
            }
        }
        self.expect(&Token::RBrace)?;
        let (_, end) = self.last_span();
        Ok(Node::new(
            Item::Enum(Enum {
                name,
                variants,
                doc_comment: None,
            }),
            crate::error::SourceSpan::new(start, end - start),
        ))
    }

    fn parse_enum_variant(&mut self) -> Result<EnumVariant> {
        let name = self.expect_identifier()?;
        let fields = if self.peek_is(&Token::LParen) {
            self.advance(); // "("
            let mut fields = Vec::new();
            if !self.peek_is(&Token::RParen) {
                fields.push(self.parse_enum_field()?);
                while self.peek_is(&Token::Comma) {
                    self.advance(); // ","
                    fields.push(self.parse_enum_field()?);
                }
            }
            self.expect(&Token::RParen)?;
            fields
        } else {
            vec![]
        };
        Ok(EnumVariant { name, fields })
    }

    fn parse_enum_field(&mut self) -> Result<EnumField> {
        let name = self.expect_identifier()?;
        let type_ann = if self.peek_is(&Token::Colon) {
            self.advance(); // ":"
            Some(self.parse_type_expr()?)
        } else {
            None
        };
        Ok(EnumField { name, type_ann })
    }

    // ==================== COMPONENTS ====================

    fn parse_component_def(&mut self) -> Result<Node<Item>> {
        let start = self.advance_span_start(); // "component"
        let name = self.expect_identifier()?;
        let params = if self.peek_is(&Token::LParen) {
            self.advance();
            let ps = self.parse_props()?;
            self.expect(&Token::RParen)?;
            ps
        } else {
            vec![]
        };
        self.expect(&Token::LBrace)?;
        let mut state_vars = Vec::new();
        while self.peek_state_decl() {
            state_vars.push(self.parse_state_var()?);
        }
        // Statements, then the view the component shows.
        let mut stmts = Vec::new();
        let mut view = None;
        while !self.peek_is(&Token::RBrace) && self.pos < self.tokens.len() {
            if self.at_view_start() {
                view = Some(self.parse_view_node()?);
                if !self.peek_is(&Token::RBrace) {
                    return Err(self.error("a component shows one view, at the end of its body; put the others inside it, for example in a `Column { ... }`"));
                }
                break;
            }
            if self.peek_state_decl() {
                return Err(self.error("declare `state` at the top of the component"));
            }
            stmts.push(self.parse_stmt()?);
        }
        if view.is_some() || !stmts.is_empty() {
            self.expect(&Token::RBrace)?;
            let (_, end) = self.last_span();
            return Ok(Node::new(
                Item::Component(Component {
                    name,
                    params,
                    state_vars,
                    body: Block { statements: stmts },
                    view,
                }),
                crate::error::SourceSpan::new(start, end - start),
            ));
        }
        let body = if self.peek_is(&Token::Let)
            || self.peek_is(&Token::Var)
            || self.peek_is(&Token::If)
            || self.peek_is(&Token::For)
            || self.peek_is(&Token::While)
            || self.peek_is(&Token::Match)
            || self.peek_is(&Token::Try)
            || self.peek_is(&Token::Bc)
            || self.peek_is(&Token::Only)
            || self.peek_is(&Token::Unsafe)
            || self.peek_is(&Token::Return)
            || self.is_identifier()
            || self.is_int_lit()
            || self.is_float_lit()
            || self.is_string_lit()
            || self.is_char_lit()
            || self.peek_is(&Token::True)
            || self.peek_is(&Token::False)
            || self.peek_is(&Token::Nil)
            || self.peek_is(&Token::LParen)
            || self.peek_is(&Token::LBracket)
            || self.peek_is(&Token::LBrace)
        {
            // Component bodies use implicit block (no extra braces)
            let stmts = self.parse_statements_until_rbrace()?;
            Block { statements: stmts }
        } else {
            Block {
                statements: vec![],
            }
        };
        self.expect(&Token::RBrace)?;
        let (_, end) = self.last_span();
        Ok(Node::new(
            Item::Component(Component {
                name,
                params,
                state_vars,
                body,
                view: None,
            }),
            crate::error::SourceSpan::new(start, end - start),
        ))
    }

    fn parse_worker_def(&mut self) -> Result<Node<Item>> {
        let start = self.advance_span_start(); // "worker"
        let name = self.expect_identifier()?;
        self.expect(&Token::LParen)?;
        let params = self.parse_params()?;
        self.expect(&Token::RParen)?;
        self.expect(&Token::LBrace)?;
        let stmts = self.parse_statements_until_rbrace()?;
        self.expect(&Token::RBrace)?;
        let (_, end) = self.last_span();
        Ok(Node::new(
            Item::Worker(WorkerDef {
                name,
                params,
                body: Block { statements: stmts },
                doc_comment: None,
            }),
            crate::error::SourceSpan::new(start, end - start),
        ))
    }

    fn parse_state_var(&mut self) -> Result<StateVar> {
        self.expect(&Token::State)?;
        let name = self.expect_identifier()?;
        let type_ann = if self.peek_is(&Token::Colon) {
            self.advance();
            Some(self.parse_type_expr()?)
        } else {
            None
        };
        self.expect(&Token::Assign)?;
        let initial_value = self.parse_expr()?;
        Ok(StateVar {
            name,
            type_ann,
            initial_value: Some(initial_value),
        })
    }

    // ----- views -----

    fn tok_at(&self, i: usize) -> Option<&Token> {
        self.tokens.get(self.pos + i).map(|t| &t.1)
    }

    /// A view starts with a capitalized name followed by `(` or `{`.
    fn at_view_start(&self) -> bool {
        match (self.tok_at(0), self.tok_at(1)) {
            (Some(Token::Identifier(n)), Some(Token::LParen | Token::LBrace)) => {
                n.chars().next().map_or(false, |c| c.is_ascii_uppercase())
            }
            _ => false,
        }
    }

    fn parse_view_node(&mut self) -> Result<ViewNode> {
        let name = self.expect_identifier()?;
        let mut args = Vec::new();
        if self.peek_is(&Token::LParen) {
            self.advance();
            while !self.peek_is(&Token::RParen) {
                args.push(self.parse_view_arg()?);
                if self.peek_is(&Token::Comma) {
                    self.advance();
                } else if !self.peek_is(&Token::RParen) {
                    return Err(self.error("expected `,` or `)` between a view's values"));
                }
            }
            self.advance(); // ")"
        }
        let mut children = Vec::new();
        if self.peek_is(&Token::LBrace) {
            self.advance();
            children = self.parse_view_children()?;
            self.expect(&Token::RBrace)?;
        }
        // Event handlers: `onClick { ... }`.
        let mut handlers = Vec::new();
        loop {
            let event = match (self.tok_at(0), self.tok_at(1)) {
                (Some(Token::Identifier(n)), Some(Token::LBrace)) if n.starts_with("on") && n.len() > 2 => n.clone(),
                _ => break,
            };
            self.advance(); // event name
            self.advance(); // "{"
            let param = match (self.tok_at(0), self.tok_at(1)) {
                (Some(Token::Identifier(p)), Some(Token::Arrow)) => {
                    let p = p.clone();
                    self.advance();
                    self.advance();
                    Some(p)
                }
                _ => None,
            };
            let stmts = self.parse_statements_until_rbrace()?;
            self.expect(&Token::RBrace)?;
            handlers.push(ViewHandler { event, param, body: Block { statements: stmts } });
        }
        Ok(ViewNode { name, args, children, handlers })
    }

    fn parse_view_arg(&mut self) -> Result<ViewArg> {
        let start = if self.pos < self.tokens.len() { self.tokens[self.pos].0 } else { 0 };
        let mut arg = self.parse_view_arg_alone()?;
        let (_, end) = self.last_span();
        arg.span = Some(crate::error::SourceSpan::new(start, end.saturating_sub(start)));
        Ok(arg)
    }

    fn parse_view_arg_alone(&mut self) -> Result<ViewArg> {
        if let Some(Token::Identifier(n)) = self.tok_at(0) {
            let n = n.clone();
            match self.tok_at(1) {
                Some(Token::Colon) => {
                    self.advance();
                    self.advance();
                    let value = self.parse_expr()?;
                    return Ok(ViewArg { name: Some(n), value, binding: false, span: None });
                }
                // `value <- name` (or `value = name`): a two-way binding.
                Some(Token::LeftArrow) | Some(Token::Assign) => {
                    self.advance();
                    self.advance();
                    let target = self.expect_identifier()?;
                    return Ok(ViewArg { name: Some(n), value: Expr::Identifier(target), binding: true, span: None });
                }
                _ => {}
            }
        }
        let value = self.parse_expr()?;
        Ok(ViewArg { name: None, value, binding: false, span: None })
    }

    fn parse_view_children(&mut self) -> Result<Vec<ViewChild>> {
        let mut out = Vec::new();
        while !self.peek_is(&Token::RBrace) && self.pos < self.tokens.len() {
            out.push(self.parse_view_child()?);
        }
        Ok(out)
    }

    /// A child list in braces, or (after `then` / `else`) a single child.
    fn parse_view_branch(&mut self) -> Result<Vec<ViewChild>> {
        if self.peek_is(&Token::LBrace) {
            self.advance();
            let c = self.parse_view_children()?;
            self.expect(&Token::RBrace)?;
            Ok(c)
        } else {
            Ok(vec![self.parse_view_child()?])
        }
    }

    fn parse_view_child(&mut self) -> Result<ViewChild> {
        if self.peek_is(&Token::If) {
            self.advance();
            let from = if self.pos < self.tokens.len() { self.tokens[self.pos].0 } else { 0 };
            let cond = self.parse_or_expr()?;
            let at = Some(crate::error::SourceSpan::new(from, self.last_span().1.saturating_sub(from)));
            if self.peek_is(&Token::Then) {
                self.advance();
            }
            let then = self.parse_view_branch()?;
            let els = if self.peek_is(&Token::Else) {
                self.advance();
                self.parse_view_branch()?
            } else {
                vec![]
            };
            return Ok(ViewChild::If { cond, then, els, at });
        }
        if self.peek_is(&Token::For) {
            self.advance();
            let var = self.expect_identifier()?;
            self.expect(&Token::In)?;
            let from = if self.pos < self.tokens.len() { self.tokens[self.pos].0 } else { 0 };
            let iter = self.parse_or_expr()?;
            let at = Some(crate::error::SourceSpan::new(from, self.last_span().1.saturating_sub(from)));
            self.expect(&Token::LBrace)?;
            let body = self.parse_view_children()?;
            self.expect(&Token::RBrace)?;
            return Ok(ViewChild::For { var, iter, body, at });
        }
        if self.at_view_start() || matches!(self.tok_at(0), Some(Token::Identifier(n)) if n.chars().next().map_or(false, |c| c.is_ascii_uppercase())) {
            return Ok(ViewChild::View(self.parse_view_node()?));
        }
        Err(self.error("expected a view here, such as `Text(\"Hi\")`, an `if`, or a `for`"))
    }

    /// Parse: `extension "name" { keywords: [...], runtime: { ... } }`
    fn parse_extension_stmt(&mut self) -> Result<Node<Item>> {
        let start = self.advance_span_start(); // "extension"
        let (_, name) = self.expect_string()?;

        self.expect(&Token::LBrace)?;

        let mut keywords: Vec<String> = Vec::new();
        let mut runtime: Vec<RuntimeEntry> = Vec::new();

        // Parse optional block body: keywords: [...] and/or runtime: { ... }
        loop {
            if self.peek_is(&Token::RBrace) {
                break;
            }

            let field = self.expect_identifier()?;
            self.expect(&Token::Colon)?;

            match field.as_str() {
                "keywords" => {
                    self.expect(&Token::LBracket)?;
                    while !self.peek_is(&Token::RBracket) {
                        let (_, kw) = self.expect_string()?;
                        keywords.push(kw);
                        if self.peek_is(&Token::Comma) {
                            self.advance();
                        }
                    }
                    self.expect(&Token::RBracket)?;
                }
                "runtime" => {
                    self.expect(&Token::LBrace)?;
                    while !self.peek_is(&Token::RBrace) {
                        let platform = self.expect_identifier()?;
                        self.expect(&Token::Colon)?;
                        let (_, path) = self.expect_string()?;
                        runtime.push(RuntimeEntry { platform, path });
                        if self.peek_is(&Token::Comma) {
                            self.advance();
                        }
                    }
                    self.expect(&Token::RBrace)?;
                }
                _ => {
                    return Err(self.error(&format!("unknown field `{}` in extension block, expected `keywords` or `runtime`", field)));
                }
            }

            if self.peek_is(&Token::Comma) {
                self.advance();
            }
        }

        self.expect(&Token::RBrace)?;
        let (_, end) = self.last_span();
        Ok(Node::new(
            Item::Extension(ExtensionStmt { name, keywords, runtime }),
            crate::error::SourceSpan::new(start, end - start),
        ))
    }

    // ==================== TYPE ALIAS ====================

    fn parse_typealias_def(&mut self) -> Result<Node<Item>> {
        let start = self.advance_span_start(); // "typealias"
        let name = self.expect_identifier()?;
        self.expect(&Token::Assign)?;
        let type_expr = self.parse_type_expr()?;
        let refinement = self.parse_refinement()?;
        let (_, end) = self.last_span();
        Ok(Node::new(
            Item::TypeAlias(TypeAlias { name, type_expr, refinement }),
            crate::error::SourceSpan::new(start, end - start),
        ))
    }

    // ==================== IMPORT ====================

    fn parse_import(&mut self) -> Result<Node<Item>> {
        let start = self.advance_span_start(); // "import"
        let (_, path) = self.expect_string()?;

        // Optional: `as Alias`
        let alias = if self.peek_is(&Token::As) {
            self.advance(); // consume "as"
            Some(self.expect_identifier()?)
        } else {
            None
        };

        let (_, end) = self.last_span();
        Ok(Node::new(
            Item::Import(path, alias),
            crate::error::SourceSpan::new(start, end - start),
        ))
    }

    // ==================== SPEC ====================

    /// Parse: `spec "name" { feat "desc" { ... } ... }`
    fn parse_spec(&mut self) -> Result<Node<Item>> {
        let start = self.advance_span_start(); // "spec" or "describe"
        let (_, name) = self.expect_string()?;
        self.expect(&Token::LBrace)?;
        let mut feats = Vec::new();
        while !self.peek_is(&Token::RBrace) && self.pos < self.tokens.len() {
            if self.peek_is(&Token::Feat) || self.peek_word_then_string("it") {
                feats.push(self.parse_feat()?);
            } else {
                return Err(self.error("expected `feat` or `it` inside spec"));
            }
        }
        self.expect(&Token::RBrace)?;
        let (_, end) = self.last_span();
        Ok(Node::new(
            Item::Spec(Spec {
                name,
                feats,
            }),
            crate::error::SourceSpan::new(start, end - start),
        ))
    }

    /// Parse: `feat "description" { ... }` or `it "description" { ... }`
    fn parse_feat(&mut self) -> Result<Feat> {
        let _start = self.advance_span_start(); // "feat" or "it"
        let (_, name) = self.expect_string()?;
        let body = self.parse_block()?;
        Ok(Feat {
            name,
            body,
        })
    }

    // ==================== BLOCKS & STATEMENTS ====================

    fn parse_block(&mut self) -> Result<Block> {
        self.expect(&Token::LBrace)?;
        let stmts = self.parse_statements_until_rbrace()?;
        self.expect(&Token::RBrace)?;
        Ok(Block { statements: stmts })
    }

    /// A `match` arm body: a `{ ... }` block, or one statement or expression
    /// (`case Circle(r) => 3.14 * r * r`).
    fn parse_arm_body(&mut self) -> Result<Block> {
        if self.peek_is(&Token::LBrace) {
            return self.parse_block();
        }
        let stmt = self.parse_stmt()?;
        Ok(Block { statements: vec![stmt] })
    }

    /// Statements up to the end of the input (an `.elyx` event handler).
    pub fn parse_all_statements(&mut self) -> Result<Vec<Node<Stmt>>> {
        let stmts = self.parse_statements_until_rbrace()?;
        if self.pos < self.tokens.len() {
            return Err(self.error("unexpected `}`"));
        }
        Ok(stmts)
    }

    fn parse_statements_until_rbrace(&mut self) -> Result<Vec<Node<Stmt>>> {
        let mut stmts = Vec::new();
        while !self.peek_is(&Token::RBrace) && self.pos < self.tokens.len() {
            stmts.push(self.parse_stmt()?);
        }
        Ok(stmts)
    }

    fn parse_stmt(&mut self) -> Result<Node<Stmt>> {
        if self.peek_is(&Token::Let) {
            self.parse_let_stmt(false, false)
        } else if self.peek_is(&Token::Var) {
            self.parse_var_stmt(false)
        } else if self.peek_is(&Token::Lazy) {
            self.advance(); // "lazy"
            if self.peek_is(&Token::Let) || self.peek_is(&Token::Var) {
                self.parse_let_stmt(false, true)
            } else {
                Err(self.error("expected `let` or `var` after `lazy`"))
            }
        } else if self.peek_is(&Token::Private) {
            self.advance(); // "private"
            if self.peek_is(&Token::Let) || self.peek_is(&Token::Var) {
                self.parse_let_stmt(true, false)
            } else {
                Err(self.error("expected `let` or `var` after `private`"))
            }
        } else if self.peek_when_has() {
            self.parse_when_has_stmt()
        } else if self.peek_is(&Token::If) {
            self.parse_if_stmt()
        } else if self.peek_is(&Token::For) {
            self.parse_for_stmt()
        } else if self.peek_is(&Token::While) {
            self.parse_while_stmt()
        } else if self.peek_is(&Token::Break) {
            self.parse_break_stmt()
        } else if self.peek_is(&Token::Continue) {
            self.parse_continue_stmt()
        } else if self.peek_is(&Token::Return) {
            self.parse_return_stmt()
        } else if self.peek_is(&Token::Match) {
            self.parse_match_stmt()
        } else if self.peek_is(&Token::Switch) {
            self.parse_switch_stmt()
        } else if self.peek_is(&Token::Try) {
            self.parse_try_catch_stmt()
        } else if self.peek_is(&Token::Bc) || self.peek_is(&Token::Because) {
            self.parse_bc_assert_stmt()
        } else if self.peek_is(&Token::Only) && self.peek_at(1) == Some(&Token::Let) {
            // `only let x = value`: a value with one owner (decision 17).
            self.advance(); // "only"
            let mut node = self.parse_let_stmt(false, false)?;
            if let Stmt::Let(l) = &mut node.value {
                l.value.is_only = true;
            }
            Ok(node)
        } else if self.peek_is(&Token::Only) {
            self.parse_only_guard_stmt()
        } else if self.peek_is(&Token::Unsafe) {
            self.parse_unsafe_stmt()
        } else if self.peek_is(&Token::Expect) {
            self.parse_expect_stmt()
        } else if self.peek_is(&Token::Todo) {
            self.parse_todo_stmt()
        } else if self.peek_is(&Token::KwQuestion) {
            self.parse_question_stmt()
        } else if self.peek_is(&Token::Bench) || self.peek_is(&Token::Bm) {
            self.parse_bench_stmt()
        } else if self.peek_is(&Token::Parallel) {
            self.parse_parallel_block()
        } else if self.peek_is(&Token::Wait) {
            self.parse_wait_stmt()
        } else if self.peek_is(&Token::Seal) {
            self.parse_seal_stmt()
        } else if self.peek_is(&Token::Throw) {
            self.parse_throw_stmt()
        } else {
            self.parse_expr_stmt()
        }
    }

    fn parse_let_stmt(&mut self, is_private: bool, is_lazy: bool) -> Result<Node<Stmt>> {
        let start = self.advance_span_start(); // "let"
        let is_only = false;

        // Check for destructuring: `let {X, Y} = obj` or `let [a, b] = list`
        if self.peek_is(&Token::LBrace) || self.peek_is(&Token::LBracket) {
            if is_lazy {
                return Err(self.error("a destructuring `let` can't be `lazy`: write a `lazy let` for each name"));
            }
            return self.parse_let_destruct(start);
        }

        let name = self.expect_identifier()?;
        let type_ann = if self.peek_is(&Token::Colon) {
            self.advance(); // ":"
            Some(self.parse_type_expr()?)
        } else {
            None
        };
        let value = if self.peek_is(&Token::Assign) {
            self.advance(); // "="
            Some(self.parse_expr()?)
        } else {
            None
        };
        let bc_reason = self.parse_bc_suffix()?;
        let (_, end) = self.last_span();
        Ok(Node::new(
            Stmt::Let(Box::new(Node::new(
                Let {
                    name,
                    type_ann,
                    value,
                    is_mutable: false,
                    is_only,
                    is_private,
                    is_lazy,
                    bc_reason,
                },
                crate::error::SourceSpan::new(start, end - start),
            ))),
            crate::error::SourceSpan::new(start, end - start),
        ))
    }

    /// Parse destructuring let: `let {X, Y, ...} = expr` or `let [a, b, ...] = expr`
    fn parse_let_destruct(&mut self, start: usize) -> Result<Node<Stmt>> {
        let mut names = Vec::new();
        let is_array = !self.peek_is(&Token::LBrace);
        let mut has_rest = false;

        if self.peek_is(&Token::LBrace) {
            // Object destructuring: `let {X, Y} = obj`
            self.advance(); // "{"
            while !self.peek_is(&Token::RBrace) && self.pos < self.tokens.len() {
                let name = self.expect_identifier()?;
                // Skip optional `: alias` — for now, we just take the first identifier
                if self.peek_is(&Token::Colon) {
                    self.advance(); // ":"
                    let _alias = self.expect_identifier()?;
                    // For now: key: alias → we bind to the alias name (like JS)
                    names.push(_alias);
                } else {
                    names.push(name);
                }
                if self.peek_is(&Token::Comma) {
                    self.advance(); // ","
                }
            }
            self.expect(&Token::RBrace)?;
        } else {
            // Array destructuring: `let [a, b] = list`
            self.advance(); // "["
            while !self.peek_is(&Token::RBracket) && self.pos < self.tokens.len() {
                // Skip `…` rest pattern
                if self.peek_is(&Token::Ellipsis) {
                    self.advance(); // "…"
                    let rest_name = self.expect_identifier()?;
                    names.push(rest_name);
                    has_rest = true;
                } else {
                    let name = self.expect_identifier()?;
                    names.push(name);
                }
                if self.peek_is(&Token::Comma) {
                    self.advance(); // ","
                }
            }
            self.expect(&Token::RBracket)?;
        }

        // Expect `= expr`
        self.expect(&Token::Assign)?;
        let value = Box::new(Node::new(self.parse_expr()?, crate::error::SourceSpan::new(start, 0)));
        let (_, end) = self.last_span();
        Ok(Node::new(
            Stmt::LetDestruct(Box::new(Node::new(
                LetDestruct { names, is_array, has_rest, value },
                crate::error::SourceSpan::new(start, end - start),
            ))),
            crate::error::SourceSpan::new(start, end - start),
        ))
    }

    fn parse_var_stmt(&mut self, is_private: bool) -> Result<Node<Stmt>> {
        let start = self.advance_span_start(); // "var"
        let is_only = false;

        // Check for destructuring: `var {X, Y} = obj` or `var [a, b] = list`
        if self.peek_is(&Token::LBrace) || self.peek_is(&Token::LBracket) {
            return self.parse_let_destruct(start);
        }

        let name = self.expect_identifier()?;
        let type_ann = if self.peek_is(&Token::Colon) {
            self.advance(); // ":"
            Some(self.parse_type_expr()?)
        } else {
            None
        };
        let value = if self.peek_is(&Token::Assign) {
            self.advance(); // "="
            Some(self.parse_expr()?)
        } else {
            None
        };
        let (_, end) = self.last_span();
        Ok(Node::new(
            Stmt::Let(Box::new(Node::new(
                Let {
                    name,
                    type_ann,
                    value,
                    is_mutable: true,
                    is_only,
                    is_private,
                    is_lazy: false,
                    bc_reason: None,
                },
                crate::error::SourceSpan::new(start, end - start),
            ))),
            crate::error::SourceSpan::new(start, end - start),
        ))
    }

    fn parse_bc_suffix(&mut self) -> Result<Option<String>> {
        // (A `bc` on the next line is a statement of its own: `bc cond, "why"`.)
        if (self.peek_is(&Token::Bc) || self.peek_is(&Token::Because)) && !self.newline_before() {
            self.advance(); // "bc" or "because"
            let (_, val) = self.expect_string()?;
            Ok(Some(val))
        } else {
            Ok(None)
        }
    }

    fn parse_expr_stmt(&mut self) -> Result<Node<Stmt>> {
        let start = if self.pos < self.tokens.len() {
            self.tokens[self.pos].0
        } else {
            return Err(self.error("expected expression"));
        };
        let expr = self.parse_expr()?;
        let (_, end) = self.last_span();

        // Check for assignment (ident = expr)
        if self.peek_is(&Token::Assign) {
            self.advance(); // "="
            let value = self.parse_expr()?;
            let (_, end2) = self.last_span();
            return Ok(Node::new(
                Stmt::Assign(Box::new(Node::new(
                    Assign {
                        target: Box::new(Node::new(expr, crate::error::SourceSpan::new(start, start))),
                        value: Box::new(Node::new(value, crate::error::SourceSpan::new(start, end2 - start))),
                    },
                    crate::error::SourceSpan::new(start, end2 - start),
                ))),
                crate::error::SourceSpan::new(start, end2 - start),
            ));
        }

        Ok(Node::new(
            Stmt::Expr(Box::new(Node::new(expr, crate::error::SourceSpan::new(start, end - start)))),
            crate::error::SourceSpan::new(start, end - start),
        ))
    }

    fn parse_parallel_block(&mut self) -> Result<Node<Stmt>> {
        let start = self.advance_span_start(); // "parallel"
        self.expect(&Token::LBrace)?;
        let mut items = Vec::new();
        while !self.peek_is(&Token::RBrace) && self.pos < self.tokens.len() {
            items.push(self.parse_stmt()?);
        }
        self.expect(&Token::RBrace)?;
        let (_, end) = self.last_span();
        Ok(Node::new(
            Stmt::Parallel(Box::new(Node::new(
                ParallelBlock { items },
                crate::error::SourceSpan::new(start, end - start),
            ))),
            crate::error::SourceSpan::new(start, end - start),
        ))
    }

    fn parse_return_stmt(&mut self) -> Result<Node<Stmt>> {
        let start = self.advance_span_start(); // "return"
        let value = if self.pos < self.tokens.len()
            && !self.peek_is(&Token::RBrace)
        {
            Some(self.parse_expr()?)
        } else {
            None
        };
        let (_, end) = self.last_span();
        Ok(Node::new(
            Stmt::Return(value.map(|e| Box::new(Node::new(e, crate::error::SourceSpan::new(start, end - start))))),
            crate::error::SourceSpan::new(start, end - start),
        ))
    }

    fn parse_if_stmt(&mut self) -> Result<Node<Stmt>> {
        let if_pos = self.pos;
        let start = self.advance_span_start(); // "if"
        let condition = self.parse_or_expr()?;
        if self.peek_is(&Token::Then) {
            // `if c then a else b` on its own line: an expression (often the
            // value a function returns).
            self.pos = if_pos;
            let expr = self.parse_expr()?;
            let (_, end) = self.last_span();
            let span = crate::error::SourceSpan::new(start, end - start);
            return Ok(Node::new(Stmt::Expr(Box::new(Node::new(expr, span.clone()))), span));
        }
        let then_block = self.parse_block()?;
        let else_block = if self.peek_is(&Token::Else) {
            self.advance(); // "else"
            if self.peek_is(&Token::If) {
                // `else if ...`: an else block holding the next if.
                let nested = self.parse_if_stmt()?;
                Some(Block { statements: vec![nested] })
            } else if self.peek_when_has() {
                let nested = self.parse_when_has_stmt()?;
                Some(Block { statements: vec![nested] })
            } else {
                Some(self.parse_block()?)
            }
        } else {
            None
        };
        let (_, end) = self.last_span();
        Ok(Node::new(
            Stmt::If(Box::new(Node::new(
                If {
                    condition: Box::new(Node::new(condition, crate::error::SourceSpan::new(start, end - start))),
                    then_block,
                    else_block,
                    is_expression: false,
                    hardware: None,
                },
                crate::error::SourceSpan::new(start, end - start),
            ))),
            crate::error::SourceSpan::new(start, end - start),
        ))
    }

    fn parse_for_stmt(&mut self) -> Result<Node<Stmt>> {
        let start = self.advance_span_start(); // "for"
        let variable = self.expect_identifier()?;
        self.expect(&Token::In)?;
        let iterable = self.parse_expr()?;
        let body = self.parse_block()?;
        let (_, end) = self.last_span();
        Ok(Node::new(
            Stmt::For(Box::new(Node::new(
                For {
                    variables: vec![variable],
                    iterable: Box::new(Node::new(iterable, crate::error::SourceSpan::new(start, end - start))),
                    body,
                },
                crate::error::SourceSpan::new(start, end - start),
            ))),
            crate::error::SourceSpan::new(start, end - start),
        ))
    }

    fn parse_while_stmt(&mut self) -> Result<Node<Stmt>> {
        let start = self.advance_span_start(); // "while"
        let condition = self.parse_expr()?;
        let body = self.parse_block()?;
        let (_, end) = self.last_span();
        Ok(Node::new(
            Stmt::While(Box::new(Node::new(
                While {
                    condition: Box::new(Node::new(condition, crate::error::SourceSpan::new(start, end - start))),
                    body,
                },
                crate::error::SourceSpan::new(start, end - start),
            ))),
            crate::error::SourceSpan::new(start, end - start),
        ))
    }

    fn parse_match_stmt(&mut self) -> Result<Node<Stmt>> {
        let start = self.advance_span_start(); // "match"
        let value = self.parse_expr()?;
        self.expect(&Token::LBrace)?;
        let mut arms = Vec::new();
        while !self.peek_is(&Token::RBrace) && self.pos < self.tokens.len() {
            self.expect(&Token::Case)?;
            let pattern = self.parse_pattern()?;
            self.expect(&Token::Arrow)?;
            let body = self.parse_arm_body()?;
            arms.push(MatchArm { pattern, body });
        }
        self.expect(&Token::RBrace)?;
        let (_, end) = self.last_span();
        Ok(Node::new(
            Stmt::Match(Box::new(Node::new(
                Match {
                    value: Box::new(Node::new(value, crate::error::SourceSpan::new(start, end - start))),
                    arms,
                },
                crate::error::SourceSpan::new(start, end - start),
            ))),
            crate::error::SourceSpan::new(start, end - start),
        ))
    }

    /// Parse `switch expr { case val then { ... } case val then { ... } else { ... } }`
    /// Desugars directly into the existing `Match` AST node (identical semantics, friendlier syntax).
    fn parse_switch_stmt(&mut self) -> Result<Node<Stmt>> {
        let start = self.advance_span_start(); // "switch"
        let value = self.parse_expr()?;
        self.expect(&Token::LBrace)?;
        let mut arms = Vec::new();
        let mut else_block: Option<Block> = None;
        while !self.peek_is(&Token::RBrace) && self.pos < self.tokens.len() {
            if self.peek_is(&Token::Else) {
                self.advance(); // "else"
                else_block = Some(self.parse_block()?);
                break; // else must be the last arm
            }
            self.expect(&Token::Case)?;
            let pattern = self.parse_pattern()?;
            self.expect(&Token::Then)?;
            let body = self.parse_block()?;
            arms.push(MatchArm { pattern, body });
        }
        self.expect(&Token::RBrace)?;
        // If there's an else block, add it as a wildcard arm
        if let Some(block) = else_block {
            arms.push(MatchArm {
                pattern: Pattern::Wildcard,
                body: block,
            });
        }
        let (_, end) = self.last_span();
        Ok(Node::new(
            Stmt::Match(Box::new(Node::new(
                Match {
                    value: Box::new(Node::new(value, crate::error::SourceSpan::new(start, end - start))),
                    arms,
                },
                crate::error::SourceSpan::new(start, end - start),
            ))),
            crate::error::SourceSpan::new(start, end - start),
        ))
    }

    fn parse_pattern(&mut self) -> Result<Pattern> {
        if self.peek_is(&Token::Only) {
            self.advance(); // "only"
            let name = self.expect_identifier()?;
            Ok(Pattern::OnlyType(name))
        } else if self.is_int_lit() {
            let (_, val) = self.expect_int()?;
            Ok(Pattern::Literal(Literal::Int(val)))
        } else if self.is_float_lit() {
            let (_, val) = self.expect_float()?;
            Ok(Pattern::Literal(Literal::Float(val)))
        } else if self.peek_is(&Token::True) {
            self.advance();
            Ok(Pattern::Literal(Literal::Bool(true)))
        } else if self.peek_is(&Token::False) {
            self.advance();
            Ok(Pattern::Literal(Literal::Bool(false)))
        } else if self.peek_is(&Token::Nil) {
            self.advance();
            Ok(Pattern::Literal(Literal::Nil))
        } else if self.is_string_lit() {
            let (_, val) = self.expect_string()?;
            Ok(Pattern::Literal(Literal::String(val)))
        } else if self.is_identifier() {
            let name = self.expect_identifier()?;
            if name == "_" {
                Ok(Pattern::Wildcard)
            } else if self.peek_is(&Token::LParen) {
                self.advance(); // "("
                let mut bindings = Vec::new();
                if !self.peek_is(&Token::RParen) {
                    bindings.push(self.expect_identifier()?);
                    while self.peek_is(&Token::Comma) {
                        self.advance(); // ","
                        bindings.push(self.expect_identifier()?);
                    }
                }
                self.expect(&Token::RParen)?;
                Ok(Pattern::EnumVariant { name, bindings })
            } else {
                Ok(Pattern::Binding(name))
            }
        } else {
            Err(self.error("expected pattern"))
        }
    }

    fn parse_try_catch_stmt(&mut self) -> Result<Node<Stmt>> {
        let start = self.advance_span_start(); // "try"
        let try_block = self.parse_block()?;
        self.expect(&Token::Catch)?;
        let catch_pattern = if self.is_identifier() || self.peek_is(&Token::Only) || self.peek_is(&Token::LBrace) {
            if !self.peek_is(&Token::LBrace) {
                Some(self.parse_pattern()?)
            } else {
                None
            }
        } else {
            None
        };
        let catch_block = self.parse_block()?;
        let finally_block = if self.peek_is(&Token::Finally) {
            self.advance(); // "finally"
            Some(self.parse_block()?)
        } else {
            None
        };
        let (_, end) = self.last_span();
        Ok(Node::new(
            Stmt::TryCatch(Box::new(Node::new(
                TryCatch {
                    try_block,
                    catch_pattern,
                    catch_block,
                    finally_block,
                },
                crate::error::SourceSpan::new(start, end - start),
            ))),
            crate::error::SourceSpan::new(start, end - start),
        ))
    }

    fn parse_bc_assert_stmt(&mut self) -> Result<Node<Stmt>> {
        let start = self.advance_span_start(); // "bc" or "because"
        let condition = self.parse_expr()?;
        self.expect(&Token::Comma)?;
        let (_, message) = self.expect_string()?;
        let (_, end) = self.last_span();
        Ok(Node::new(
            Stmt::BcAssert(Box::new(Node::new(
                BcAssert {
                    condition: Box::new(Node::new(condition, crate::error::SourceSpan::new(start, end - start))),
                    message,
                },
                crate::error::SourceSpan::new(start, end - start),
            ))),
            crate::error::SourceSpan::new(start, end - start),
        ))
    }

    fn parse_only_guard_stmt(&mut self) -> Result<Node<Stmt>> {
        let start = self.advance_span_start(); // "only"
        let condition = self.parse_expr()?;
        self.expect(&Token::Do)?;
        let body = self.parse_block()?;
        let (_, end) = self.last_span();
        Ok(Node::new(
            Stmt::OnlyGuard(Box::new(Node::new(
                OnlyGuard {
                    condition: Box::new(Node::new(condition, crate::error::SourceSpan::new(start, end - start))),
                    body,
                },
                crate::error::SourceSpan::new(start, end - start),
            ))),
            crate::error::SourceSpan::new(start, end - start),
        ))
    }

    fn parse_unsafe_stmt(&mut self) -> Result<Node<Stmt>> {
        let start = self.advance_span_start(); // "unsafe"
        let body = self.parse_block()?;
        let (_, end) = self.last_span();
        Ok(Node::new(
            Stmt::UnsafeBlock(Box::new(Node::new(
                UnsafeBlock { body },
                crate::error::SourceSpan::new(start, end - start),
            ))),
            crate::error::SourceSpan::new(start, end - start),
        ))
    }

    fn parse_expect_stmt(&mut self) -> Result<Node<Stmt>> {
        let start = self.advance_span_start(); // "expect"
        let expr = self.parse_expr()?;
        let (_, end) = self.last_span();
        Ok(Node::new(
            Stmt::Expect(Box::new(Node::new(
                Expect { expr: Box::new(Node::new(expr, crate::error::SourceSpan::new(0, 0))) },
                crate::error::SourceSpan::new(start, end - start),
            ))),
            crate::error::SourceSpan::new(start, end - start),
        ))
    }

    fn parse_todo_stmt(&mut self) -> Result<Node<Stmt>> {
        let start = self.advance_span_start(); // "todo"
        let message = if self.is_string_lit() {
            let (_, msg) = self.expect_string()?;
            Some(msg)
        } else {
            None
        };
        let (_, end) = self.last_span();
        Ok(Node::new(
            Stmt::Todo(Box::new(Node::new(
                Todo { message },
                crate::error::SourceSpan::new(start, end - start),
            ))),
            crate::error::SourceSpan::new(start, end - start),
        ))
    }

    fn parse_question_stmt(&mut self) -> Result<Node<Stmt>> {
        let start = self.advance_span_start(); // "question"
        let message = if self.is_string_lit() {
            let (_, msg) = self.expect_string()?;
            Some(msg)
        } else {
            None
        };
        let (_, end) = self.last_span();
        Ok(Node::new(
            Stmt::Question(Box::new(Node::new(
                Question { message },
                crate::error::SourceSpan::new(start, end - start),
            ))),
            crate::error::SourceSpan::new(start, end - start),
        ))
    }

    fn parse_bench_stmt(&mut self) -> Result<Node<Stmt>> {
        let start = self.advance_span_start(); // "bench" or "bm"
        let body = self.parse_block()?;
        let (_, end) = self.last_span();
        Ok(Node::new(
            Stmt::Bench(Box::new(Node::new(
                Bench { body },
                crate::error::SourceSpan::new(start, end - start),
            ))),
            crate::error::SourceSpan::new(start, end - start),
        ))
    }

    fn parse_wait_stmt(&mut self) -> Result<Node<Stmt>> {
        let start = self.advance_span_start(); // "wait"
        let at = self.tokens.get(self.pos).map(|t| t.0).unwrap_or(start);
        let millis = self.parse_expr()?;
        let (_, end) = self.last_span();
        let millis = Node::new(millis, crate::error::SourceSpan::new(at, end.saturating_sub(at)));
        Ok(Node::new(
            Stmt::Wait(Box::new(Node::new(
                Wait { millis: Box::new(millis) },
                crate::error::SourceSpan::new(start, end - start),
            ))),
            crate::error::SourceSpan::new(start, end - start),
        ))
    }

    fn parse_seal_stmt(&mut self) -> Result<Node<Stmt>> {
        let start = self.advance_span_start(); // "seal"
        let value = self.parse_expr()?;
        let (_, end) = self.last_span();
        Ok(Node::new(
            Stmt::Seal(Box::new(Node::new(
                Seal {
                    value: Box::new(Node::new(value, crate::error::SourceSpan::new(start, end - start))),
                },
                crate::error::SourceSpan::new(start, end - start),
            ))),
            crate::error::SourceSpan::new(start, end - start),
        ))
    }

    fn parse_throw_stmt(&mut self) -> Result<Node<Stmt>> {
        let start = self.advance_span_start(); // "throw"
        let value = self.parse_expr()?;
        let (_, end) = self.last_span();
        Ok(Node::new(
            Stmt::Throw(Box::new(Node::new(
                Throw {
                    value: Box::new(Node::new(value, crate::error::SourceSpan::new(start, end - start))),
                },
                crate::error::SourceSpan::new(start, end - start),
            ))),
            crate::error::SourceSpan::new(start, end - start),
        ))
    }

    fn parse_break_stmt(&mut self) -> Result<Node<Stmt>> {
        let start = self.advance_span_start(); // "break"
        let (_, end) = self.last_span();
        Ok(Node::new(
            Stmt::Break(Box::new(Node::new(
                Break {
                },
                crate::error::SourceSpan::new(start, end - start),
            ))),
            crate::error::SourceSpan::new(start, end - start),
        ))
    }

    fn parse_continue_stmt(&mut self) -> Result<Node<Stmt>> {
        let start = self.advance_span_start(); // "continue"
        let (_, end) = self.last_span();
        Ok(Node::new(
            Stmt::Continue(Box::new(Node::new(
                Continue {
                },
                crate::error::SourceSpan::new(start, end - start),
            ))),
            crate::error::SourceSpan::new(start, end - start),
        ))
    }

    // ==================== EXPRESSIONS ====================

    pub fn parse_expr(&mut self) -> Result<Expr> {
        self.parse_if_then_else()
    }

    fn parse_if_then_else(&mut self) -> Result<Expr> {
        if self.peek_is(&Token::If) {
            let start = self.advance_span_start(); // "if"
            let condition = self.parse_or_expr()?;
            if self.peek_is(&Token::Then) {
                self.advance(); // "then"
                let then_expr = self.parse_or_expr()?;
                let else_expr = if self.peek_is(&Token::Else) {
                    self.advance(); // "else"
                    // `else if ... then ...` chains
                    let e = if self.peek_is(&Token::If) { self.parse_if_then_else()? } else { self.parse_or_expr()? };
                    Some(Box::new(Node::new(e, crate::error::SourceSpan::new(0,0))))
                } else {
                    None
                };
                let (_, end) = self.last_span();
                return Ok(Expr::IfThenElse {
                    condition: Box::new(Node::new(condition, crate::error::SourceSpan::new(start, end - start))),
                    then_expr: Box::new(Node::new(then_expr, crate::error::SourceSpan::new(start, end - start))),
                    else_expr,
                });
            }
            // The block form as a value: `let x = if c { 1 } else { 2 }`.
            let then_block = self.parse_block()?;
            let else_expr = if self.peek_is(&Token::Else) {
                self.advance(); // "else"
                let e = if self.peek_is(&Token::If) { self.parse_if_then_else()? } else { Expr::Block(self.parse_block()?) };
                Some(Box::new(Node::new(e, crate::error::SourceSpan::new(0, 0))))
            } else {
                None
            };
            let (_, end) = self.last_span();
            return Ok(Expr::IfThenElse {
                condition: Box::new(Node::new(condition, crate::error::SourceSpan::new(start, end - start))),
                then_expr: Box::new(Node::new(Expr::Block(then_block), crate::error::SourceSpan::new(start, end - start))),
                else_expr,
            });
        }
        self.parse_or_expr()
    }

    fn parse_or_expr(&mut self) -> Result<Expr> {
        let mut left = self.parse_and_expr()?;
        while self.peek_is(&Token::OrOr) {
            let op = BinaryOpKind::Or;
            self.advance(); // "||"
            let right = self.parse_and_expr()?;
            left = Expr::BinaryOp {
                op,
                left: Box::new(Node::new(left, crate::error::SourceSpan::new(0, 0))),
                right: Box::new(Node::new(right, crate::error::SourceSpan::new(0, 0))),
            };
        }
        Ok(left)
    }

    fn parse_and_expr(&mut self) -> Result<Expr> {
        let mut left = self.parse_cmp_expr()?;
        while self.peek_is(&Token::AndAnd) {
            let op = BinaryOpKind::And;
            self.advance(); // "&&"
            let right = self.parse_cmp_expr()?;
            left = Expr::BinaryOp {
                op,
                left: Box::new(Node::new(left, crate::error::SourceSpan::new(0, 0))),
                right: Box::new(Node::new(right, crate::error::SourceSpan::new(0, 0))),
            };
        }
        Ok(left)
    }

    /// `a ?? b`, binding tighter than comparisons (`x ?? 0 > 3` is `(x ?? 0) > 3`)
    /// and grouping to the right (`a ?? b ?? c` is `a ?? (b ?? c)`).
    /// `a..b` and `a...b`: arithmetic binds tighter, so `0..n * 2` is
    /// `0..(n * 2)` and `i + 1..n` is `(i + 1)..n`, as in Rust.
    fn parse_range_expr(&mut self) -> Result<Expr> {
        let start = self.parse_add_expr()?;
        let inclusive = if self.peek_is(&Token::Ellipsis) {
            true
        } else if self.peek_is(&Token::DotDot) {
            false
        } else {
            return Ok(start);
        };
        self.advance(); // ".." or "..."
        let end = self.parse_add_expr()?;
        Ok(Expr::Range {
            start: Box::new(Node::new(start, crate::error::SourceSpan::new(0, 0))),
            end: Box::new(Node::new(end, crate::error::SourceSpan::new(0, 0))),
            inclusive,
        })
    }

    fn parse_coalesce_expr(&mut self) -> Result<Expr> {
        let left = self.parse_range_expr()?;
        if self.peek_is(&Token::QuestionQuestion) {
            self.advance();
            let right = self.parse_coalesce_expr()?;
            return Ok(Expr::BinaryOp {
                op: BinaryOpKind::Coalesce,
                left: Box::new(Node::new(left, crate::error::SourceSpan::new(0, 0))),
                right: Box::new(Node::new(right, crate::error::SourceSpan::new(0, 0))),
            });
        }
        Ok(left)
    }

    fn parse_cmp_expr(&mut self) -> Result<Expr> {
        let left = self.parse_coalesce_expr()?;
        if self.peek_is(&Token::EqEq) {
            self.advance();
            let right = self.parse_coalesce_expr()?;
            Ok(Expr::BinaryOp {
                op: BinaryOpKind::Eq,
                left: Box::new(Node::new(left, crate::error::SourceSpan::new(0, 0))),
                right: Box::new(Node::new(right, crate::error::SourceSpan::new(0, 0))),
            })
        } else if self.peek_is(&Token::NotEq) {
            self.advance();
            let right = self.parse_coalesce_expr()?;
            Ok(Expr::BinaryOp {
                op: BinaryOpKind::Ne,
                left: Box::new(Node::new(left, crate::error::SourceSpan::new(0, 0))),
                right: Box::new(Node::new(right, crate::error::SourceSpan::new(0, 0))),
            })
        } else if self.peek_is(&Token::Lt) {
            self.advance();
            let right = self.parse_coalesce_expr()?;
            Ok(Expr::BinaryOp {
                op: BinaryOpKind::Lt,
                left: Box::new(Node::new(left, crate::error::SourceSpan::new(0, 0))),
                right: Box::new(Node::new(right, crate::error::SourceSpan::new(0, 0))),
            })
        } else if self.peek_is(&Token::Gt) {
            self.advance();
            let right = self.parse_coalesce_expr()?;
            Ok(Expr::BinaryOp {
                op: BinaryOpKind::Gt,
                left: Box::new(Node::new(left, crate::error::SourceSpan::new(0, 0))),
                right: Box::new(Node::new(right, crate::error::SourceSpan::new(0, 0))),
            })
        } else if self.peek_is(&Token::LtEq) {
            self.advance();
            let right = self.parse_coalesce_expr()?;
            Ok(Expr::BinaryOp {
                op: BinaryOpKind::Le,
                left: Box::new(Node::new(left, crate::error::SourceSpan::new(0, 0))),
                right: Box::new(Node::new(right, crate::error::SourceSpan::new(0, 0))),
            })
        } else if self.peek_is(&Token::GtEq) {
            self.advance();
            let right = self.parse_coalesce_expr()?;
            Ok(Expr::BinaryOp {
                op: BinaryOpKind::Ge,
                left: Box::new(Node::new(left, crate::error::SourceSpan::new(0, 0))),
                right: Box::new(Node::new(right, crate::error::SourceSpan::new(0, 0))),
            })
        } else if self.peek_is(&Token::Is) {
            self.advance(); // "is"
            let type_name = self.expect_identifier()?;
            let (_, _end) = self.last_span();
            Ok(Expr::Is {
                value: Box::new(Node::new(left, crate::error::SourceSpan::new(0, 0))),
                type_name,
            })
        } else {
            Ok(left)
        }
    }

    fn parse_add_expr(&mut self) -> Result<Expr> {
        let mut left = self.parse_mul_expr()?;
        while self.peek_is(&Token::Plus) || self.peek_is(&Token::Minus) {
            let op = if self.peek_is(&Token::Plus) {
                self.advance();
                BinaryOpKind::Add
            } else {
                self.advance();
                BinaryOpKind::Sub
            };
            let right = self.parse_mul_expr()?;
            left = Expr::BinaryOp {
                op,
                left: Box::new(Node::new(left, crate::error::SourceSpan::new(0, 0))),
                right: Box::new(Node::new(right, crate::error::SourceSpan::new(0, 0))),
            };
        }
        Ok(left)
    }

    fn parse_mul_expr(&mut self) -> Result<Expr> {
        let mut left = self.parse_unary_expr()?;
        while self.peek_is(&Token::Star) || self.peek_is(&Token::Slash) || self.peek_is(&Token::Percent) {
            let op = if self.peek_is(&Token::Star) {
                self.advance();
                BinaryOpKind::Mul
            } else if self.peek_is(&Token::Slash) {
                self.advance();
                BinaryOpKind::Div
            } else {
                self.advance();
                BinaryOpKind::Mod
            };
            let right = self.parse_unary_expr()?;
            left = Expr::BinaryOp {
                op,
                left: Box::new(Node::new(left, crate::error::SourceSpan::new(0, 0))),
                right: Box::new(Node::new(right, crate::error::SourceSpan::new(0, 0))),
            };
        }
        Ok(left)
    }

    fn parse_unary_expr(&mut self) -> Result<Expr> {
        if self.peek_is(&Token::Minus) {
            self.advance();
            let operand = self.parse_unary_expr()?;
            Ok(Expr::UnaryOp {
                op: UnaryOpKind::Neg,
                operand: Box::new(Node::new(operand, crate::error::SourceSpan::new(0, 0))),
            })
        } else if self.peek_is(&Token::Bang) {
            self.advance();
            let operand = self.parse_unary_expr()?;
            Ok(Expr::UnaryOp {
                op: UnaryOpKind::Not,
                operand: Box::new(Node::new(operand, crate::error::SourceSpan::new(0, 0))),
            })
        } else if self.peek_is(&Token::Ellipsis) || self.peek_is(&Token::Ellipsis2) {
            self.advance(); // "..." or "…"
            let operand = self.parse_postfix_expr()?;
            Ok(Expr::Spread(Box::new(Node::new(operand, crate::error::SourceSpan::new(0, 0)))))
        } else {
            self.parse_postfix_expr()
        }
    }

    fn parse_postfix_expr(&mut self) -> Result<Expr> {
        let mut expr = self.parse_primary_expr()?;

        loop {
            // A statement ends at the line: `(` or `[` that starts a line
            // begins the next statement, not a call or an index.
            if (self.peek_is(&Token::LParen) || self.peek_is(&Token::LBracket)) && self.newline_before() {
                break;
            }
            if self.peek_is(&Token::LParen) {
                // Function call
                self.advance(); // "("
                let mut args = Vec::new();
                if !self.peek_is(&Token::RParen) {
                    args.push(Node::new(self.parse_expr()?, crate::error::SourceSpan::new(0, 0)));
                    while self.peek_is(&Token::Comma) {
                        self.advance(); // ","
                        if self.peek_is(&Token::RParen) {
                            break;
                        }
                        args.push(Node::new(self.parse_expr()?, crate::error::SourceSpan::new(0, 0)));
                    }
                }
                self.expect(&Token::RParen)?;
                expr = Expr::Call {
                    callee: Box::new(Node::new(expr, crate::error::SourceSpan::new(0, 0))),
                    args,
                };
            } else if self.peek_is(&Token::Dot) {
                self.advance(); // "."
                let method = self.expect_member_name()?;
                if self.peek_is(&Token::LParen) {
                    // Method call
                    self.advance(); // "("
                    let mut args = Vec::new();
                    if !self.peek_is(&Token::RParen) {
                        args.push(Node::new(self.parse_expr()?, crate::error::SourceSpan::new(0, 0)));
                        while self.peek_is(&Token::Comma) {
                            self.advance(); // ","
                            if self.peek_is(&Token::RParen) {
                                break;
                            }
                            args.push(Node::new(self.parse_expr()?, crate::error::SourceSpan::new(0, 0)));
                        }
                    }
                    self.expect(&Token::RParen)?;
                    expr = Expr::MethodCall {
                        object: Box::new(Node::new(expr, crate::error::SourceSpan::new(0, 0))),
                        method,
                        args,
                    };
                } else {
                    expr = Expr::MemberAccess {
                        target: Box::new(Node::new(expr, crate::error::SourceSpan::new(0, 0))),
                        field: method,
                    };
                }
            } else if self.peek_is(&Token::LBracket) {
                self.advance(); // "["
                let index = self.parse_expr()?;
                self.expect(&Token::RBracket)?;
                expr = Expr::Index {
                    target: Box::new(Node::new(expr, crate::error::SourceSpan::new(0, 0))),
                    index: Box::new(Node::new(index, crate::error::SourceSpan::new(0, 0))),
                };
            } else if self.peek_is(&Token::Question) {
                self.advance(); // "?"
                expr = Expr::ErrorPropagate(Box::new(Node::new(expr, crate::error::SourceSpan::new(0, 0))));
            } else {
                break;
            }
        }

        // Check for bc annotation (on the same line)
        if (self.peek_is(&Token::Bc) || self.peek_is(&Token::Because)) && !self.newline_before() {
            self.advance();
            let (_, reason) = self.expect_string()?;
            expr = Expr::BcAnnotation {
                expr: Box::new(Node::new(expr, crate::error::SourceSpan::new(0, 0))),
                reason,
            };
        }

        Ok(expr)
    }

    fn parse_primary_expr(&mut self) -> Result<Expr> {
        self.state_as_name();
        // `build.debug`: true in every build but a `--release` one. A
        // constant, so a release build leaves out `if build.debug { ... }`.
        if matches!(self.tok_at(0), Some(Token::Identifier(n)) if n == "build")
            && matches!(self.tok_at(1), Some(Token::Dot))
            && matches!(self.tok_at(2), Some(Token::Identifier(n)) if n == "debug")
        {
            let start = self.tokens[self.pos].0;
            self.pos += 3;
            let debug = !crate::driver::options::get().release;
            return Ok(Expr::Literal(Node::new(Literal::Bool(debug), crate::error::SourceSpan::new(start, 11))));
        }
        if self.is_int_lit() {
            let (start, val) = self.expect_int()?;
            let (_, _end) = self.last_span();
            Ok(Expr::Literal(Node::new(Literal::Int(val), crate::error::SourceSpan::new(start, 1))))
        } else if self.is_float_lit() {
            let (start, val) = self.expect_float()?;
            let (_, _end) = self.last_span();
            Ok(Expr::Literal(Node::new(Literal::Float(val), crate::error::SourceSpan::new(start, 1))))
        } else if self.is_string_lit() {
            let (start, val) = self.expect_string()?;
            let (_, _end) = self.last_span();
            Ok(Expr::Literal(Node::new(Literal::String(val), crate::error::SourceSpan::new(start, 1))))
        } else if self.is_char_lit() {
            let (start, val) = self.expect_char()?;
            let (_, _end) = self.last_span();
            Ok(Expr::Literal(Node::new(Literal::Char(val), crate::error::SourceSpan::new(start, 1))))
        } else if self.peek_is(&Token::True) {
            let (start, _) = self.expect_token(&Token::True)?;
            Ok(Expr::Literal(Node::new(Literal::Bool(true), crate::error::SourceSpan::new(start, 4))))
        } else if self.peek_is(&Token::False) {
            let (start, _) = self.expect_token(&Token::False)?;
            Ok(Expr::Literal(Node::new(Literal::Bool(false), crate::error::SourceSpan::new(start, 5))))
        } else if self.peek_is(&Token::Nil) {
            let (start, _) = self.expect_token(&Token::Nil)?;
            Ok(Expr::Literal(Node::new(Literal::Nil, crate::error::SourceSpan::new(start, 3))))
        } else if self.peek_is(&Token::Worker) {
            self.advance();
            Ok(Expr::Identifier("worker".to_string()))
        } else if self.is_identifier() {
            let name = self.expect_identifier()?;
            // Check for lambda
            if self.peek_is(&Token::Arrow) {
                self.advance(); // "->"
                let body = self.parse_expr()?;
                Ok(Expr::Lambda {
                    params: vec![Param {
                        name,
                        type_ann: None,
                        is_rest: false,
                        refinement: None,
                        default: None,
                    }],
                    body: Box::new(Node::new(body, crate::error::SourceSpan::new(0, 0))),
                })
            } else {
                Ok(Expr::Identifier(name))
            }
        } else if self.peek_is(&Token::Spawn) {
            // `spawn work(a, b)`: run a top-level function in the background
            // (decision 29). It becomes `__spawn(work, a, b)`; the checker
            // makes sure it can run anywhere.
            self.advance(); // "spawn"
            let call = self.parse_expr()?;
            match call {
                Expr::Call { callee, args } if matches!(callee.value, Expr::Identifier(_)) => {
                    let mut all = vec![*callee];
                    all.extend(args);
                    Ok(Expr::Call {
                        callee: Box::new(Node::new(Expr::Identifier("__spawn".into()), crate::error::SourceSpan::new(0, 0))),
                        args: all,
                    })
                }
                _ => Err(self.error("`spawn` runs a function call in the background: `spawn work(a, b)`")),
            }
        } else if self.peek_is(&Token::Await) {
            self.advance(); // "await"
            let expr = self.parse_expr()?;
            Ok(Expr::Await(Box::new(Node::new(expr, crate::error::SourceSpan::new(0, 0)))))
        } else if self.peek_is(&Token::LParen) {
            self.advance(); // "("
            // Lambda with a parameter list: `(a, b: Int, ...rest) -> body`.
            // Try to read a parameter list; if it isn't followed by an
            // arrow, go back and read a parenthesized expression or tuple.
            let save = self.pos;
            if let Some(params) = self.try_parse_lambda_params() {
                if self.peek_is(&Token::Arrow) {
                    self.advance(); // "->" or "=>"
                    let body = self.parse_expr()?;
                    return Ok(Expr::Lambda {
                        params,
                        body: Box::new(Node::new(body, crate::error::SourceSpan::new(0, 0))),
                    });
                }
            }
            self.pos = save;
            {
                // Tuple or parenthesized expression
                let expr = self.parse_expr()?;
                let mut items = vec![Node::new(expr, crate::error::SourceSpan::new(0, 0))];
                while self.peek_is(&Token::Comma) {
                    self.advance(); // ","
                    items.push(Node::new(self.parse_expr()?, crate::error::SourceSpan::new(0, 0)));
                }
                self.expect(&Token::RParen)?;
                if items.len() == 1 {
                    Ok(items.into_iter().next().unwrap().value)
                } else {
                    Ok(Expr::Tuple(items))
                }
            }
        } else if self.peek_is(&Token::LBracket) {
            self.advance(); // "["
            let mut items = Vec::new();
            if !self.peek_is(&Token::RBracket) {
                items.push(Node::new(self.parse_expr()?, crate::error::SourceSpan::new(0, 0)));
                while self.peek_is(&Token::Comma) {
                    self.advance(); // ","
                    if self.peek_is(&Token::RBracket) {
                        break;
                    }
                    items.push(Node::new(self.parse_expr()?, crate::error::SourceSpan::new(0, 0)));
                }
            }
            self.expect(&Token::RBracket)?;
            Ok(Expr::Array(items))
        } else if self.peek_is(&Token::LBrace) {
            self.parse_block_expr()
        } else if self.peek_is(&Token::Switch) {
            self.parse_switch_expr()
        } else {
            Err(self.error("expected expression"))
        }
    }

    /// Parse `switch expr { case val then { ... } else { ... } }` as an expression.
    fn parse_switch_expr(&mut self) -> Result<Expr> {
        self.advance(); // "switch"
        let value = self.parse_expr()?;
        self.expect(&Token::LBrace)?;
        let mut arms = Vec::new();
        let mut else_arm: Option<Block> = None;
        while !self.peek_is(&Token::RBrace) && self.pos < self.tokens.len() {
            if self.peek_is(&Token::Else) {
                self.advance(); // "else"
                else_arm = Some(self.parse_block()?);
                break;
            }
            self.expect(&Token::Case)?;
            let pattern = self.parse_pattern()?;
            self.expect(&Token::Then)?;
            let body = self.parse_block()?;
            arms.push(MatchArm { pattern, body });
        }
        self.expect(&Token::RBrace)?;
        if let Some(block) = else_arm {
            arms.push(MatchArm {
                pattern: Pattern::Wildcard,
                body: block,
            });
        }
        Ok(Expr::MatchExpression {
            value: Box::new(Node::new(value, crate::error::SourceSpan::new(0, 0))),
            arms,
        })
    }

    fn parse_block_expr(&mut self) -> Result<Expr> {
        // Check if this looks like a record/JSON literal: `{"key": value, ...}`
        // Heuristic: if the token after `{` is a string literal followed by colon, it's a record.
        let next_idx = self.pos + 1;
        if next_idx + 1 < self.tokens.len() {
            let next = &self.tokens[next_idx].1;
            let next_next = &self.tokens[next_idx + 1].1;
            let is_string = matches!(next, Token::StringLiteral(_) | Token::BacktickString(_));
            let is_colon = matches!(next_next, Token::Colon);
            if is_string && is_colon {
                return self.parse_record_literal();
            }
            // `{}` as a value is an empty record (an empty block would be nil).
            if matches!(next, Token::RBrace) {
                return self.parse_record_literal();
            }
        }
        let block = self.parse_block()?;
        Ok(Expr::Block(block))
    }

    /// Parse a record/JSON literal: `{ "key1": expr1, "key2": expr2 }`
    fn parse_record_literal(&mut self) -> Result<Expr> {
        self.advance(); // consume "{"
        let mut fields = Vec::new();
        while !self.peek_is(&Token::RBrace) && self.pos < self.tokens.len() {
            // Parse key
            let is_str = matches!(&self.tokens.get(self.pos).map(|t| &t.1), Some(Token::StringLiteral(_)) | Some(Token::BacktickString(_)));
            if !is_str {
                return Err(self.error("expected string key in record literal"));
            }
            let (_, key) = self.expect_string()?;
            self.expect(&Token::Colon)?;
            let value = self.parse_expr()?;
            fields.push((key, Node::new(value, crate::error::SourceSpan::new(0, 0))));
            // Optional comma
            if self.peek_is(&Token::Comma) {
                self.advance(); // ","
            }
        }
        self.expect(&Token::RBrace)?;
        Ok(Expr::Record(fields))
    }

    // ==================== HARDWARE ====================

    /// `word Name {` or `word Name: Base {` starts a declaration (`hardware`,
    /// `profile`), so the word stays a name everywhere else.
    fn peek_decl(&self, word: &str) -> bool {
        matches!(self.tok_at(0), Some(Token::Identifier(n)) if n == word)
            && matches!(self.tok_at(1), Some(Token::Identifier(_)))
            && (matches!(self.tok_at(2), Some(Token::LBrace))
                || (matches!(self.tok_at(2), Some(Token::Colon)) && matches!(self.tok_at(3), Some(Token::Identifier(_))) && matches!(self.tok_at(4), Some(Token::LBrace))))
    }

    fn peek_when_has(&self) -> bool {
        matches!(self.tok_at(0), Some(Token::Identifier(n)) if n == "when") && matches!(self.tok_at(1), Some(Token::Identifier(n)) if n == "has")
    }

    /// `state name ...`: a component's state (elsewhere `state` is a name).
    fn peek_state_decl(&self) -> bool {
        self.peek_is(&Token::State) && matches!(self.tok_at(1), Some(Token::Identifier(_)))
    }

    /// `state` is a keyword only where a component declares its state:
    /// anywhere else it's an ordinary name (`let state = 1`).
    fn state_as_name(&mut self) {
        if self.pos < self.tokens.len() && self.tokens[self.pos].1 == Token::State {
            self.tokens[self.pos].1 = Token::Identifier("state".to_string());
        }
    }

    fn peek_word(&self, word: &str) -> bool {
        matches!(self.tok_at(0), Some(Token::Identifier(n)) if n == word)
    }

    fn token_span(&self) -> crate::error::SourceSpan {
        match self.tokens.get(self.pos) {
            Some((start, _, end)) => crate::error::SourceSpan::new(*start, end - start),
            None => crate::error::SourceSpan::new(self.source.len(), 0),
        }
    }

    /// `2.5 m`, `512 KB`, `1080p`, `5`: a number and the unit after it on
    /// the same line, if it's one Elysium knows.
    fn parse_quantity(&mut self) -> Result<crate::frontend::ast::Quantity> {
        let negative = matches!(self.tok_at(0), Some(Token::Minus));
        if negative {
            self.advance();
        }
        let value = match self.tok_at(0) {
            Some(Token::IntLiteral(n)) => *n as f64,
            Some(Token::FloatLiteral(f)) => *f,
            _ => return Err(self.error("expected a number, with its unit (`5 m`, `512 KB`, `60 Hz`)")),
        };
        self.advance();
        let unit = match self.tok_at(0) {
            Some(Token::Identifier(u)) if !self.newline_before() && crate::middle::units::unit(u).is_some() => {
                let u = u.clone();
                self.advance();
                Some(u)
            }
            _ => None,
        };
        Ok(crate::frontend::ast::Quantity { value: if negative { -value } else { value }, unit })
    }

    fn parse_compare_op(&mut self) -> Option<String> {
        let op = match self.tok_at(0) {
            Some(Token::LtEq) => "<=",
            Some(Token::GtEq) => ">=",
            Some(Token::Lt) => "<",
            Some(Token::Gt) => ">",
            Some(Token::EqEq) => "==",
            Some(Token::NotEq) => "!=",
            _ => return None,
        };
        self.advance();
        Some(op.to_string())
    }

    /// `gps(accuracy <= 5 m, rate >= 5 Hz)`, `ble`, or `ram >= 256 KB`.
    fn parse_need(&mut self) -> Result<crate::frontend::ast::Need> {
        use crate::frontend::ast::{Need, SpecTest};
        let start = self.token_span();
        let kind = self.expect_member_name()?;
        let mut tests = Vec::new();
        if matches!(self.tok_at(0), Some(Token::LParen)) {
            self.advance();
            while !matches!(self.tok_at(0), Some(Token::RParen) | None) {
                let at = self.token_span();
                let field = self.expect_member_name()?;
                let op = self.parse_compare_op().ok_or_else(|| self.error(&format!("expected a comparison after `{}` (`<=`, `>=`, `<`, `>`, `==`)", field)))?;
                let value = self.parse_quantity()?;
                tests.push(SpecTest { field, op, value, span: at });
                if matches!(self.tok_at(0), Some(Token::Comma)) {
                    self.advance();
                }
            }
            self.expect(&Token::RParen)?;
        } else if let Some(op) = self.parse_compare_op() {
            let at = self.token_span();
            let value = self.parse_quantity()?;
            tests.push(SpecTest { field: String::new(), op, value, span: at });
        }
        let (_, end) = self.last_span();
        Ok(Need { kind, tests, span: crate::error::SourceSpan::new(start.offset, end.saturating_sub(start.offset)) })
    }

    /// `needs gps(accuracy <= 10 m), camera` after a function's signature.
    fn parse_needs_clause(&mut self) -> Result<Vec<crate::frontend::ast::Need>> {
        let mut needs = Vec::new();
        if !self.peek_word("needs") || !matches!(self.tok_at(1), Some(Token::Identifier(_))) {
            return Ok(needs);
        }
        self.advance(); // "needs"
        loop {
            needs.push(self.parse_need()?);
            if matches!(self.tok_at(0), Some(Token::Comma)) {
                self.advance();
            } else {
                break;
            }
        }
        Ok(needs)
    }

    /// `when has gps(accuracy <= 5 m) as g { ... } else when has gps { ... } else { ... }`:
    /// an `if` that checks the device.
    fn parse_when_has_stmt(&mut self) -> Result<Node<Stmt>> {
        let start = self.advance_span_start(); // "when"
        self.advance(); // "has"
        let need = self.parse_need()?;
        let binding = if self.peek_is(&Token::As) {
            self.advance();
            Some(self.expect_identifier()?)
        } else {
            None
        };
        let then_block = self.parse_block()?;
        let else_block = if self.peek_is(&Token::Else) {
            self.advance();
            if self.peek_when_has() {
                Some(Block { statements: vec![self.parse_when_has_stmt()?] })
            } else if self.peek_is(&Token::If) {
                Some(Block { statements: vec![self.parse_if_stmt()?] })
            } else {
                Some(self.parse_block()?)
            }
        } else {
            None
        };
        let (_, end) = self.last_span();
        let span = crate::error::SourceSpan::new(start, end - start);
        Ok(Node::new(
            Stmt::If(Box::new(Node::new(
                If {
                    condition: Box::new(Node::new(Expr::Literal(Node::new(Literal::Bool(true), span.clone())), span.clone())),
                    then_block,
                    else_block,
                    is_expression: false,
                    hardware: Some(Box::new(crate::frontend::ast::HardwareGuard { need, binding })),
                },
                span.clone(),
            ))),
            span,
        ))
    }

    /// `hardware gps { accuracy: m  rate: Hz  fix: number  probe { ... } }`:
    /// the kind, and its probe as a function of its own (`gps_probe`), so an
    /// imported package's probe can call the package's other functions.
    fn parse_hardware_def(&mut self) -> Result<Vec<Node<Item>>> {
        let start = self.advance_span_start(); // "hardware"
        let name = self.expect_identifier()?;
        self.expect(&Token::LBrace)?;
        let mut fields = Vec::new();
        let mut probe = None;
        while !matches!(self.tok_at(0), Some(Token::RBrace) | None) {
            if self.peek_word("probe") && matches!(self.tok_at(1), Some(Token::LBrace)) {
                let at = self.advance_span_start();
                let body = self.parse_block()?;
                let (_, end) = self.last_span();
                probe = Some(Node::new(
                    Item::Function(Function {
                        name: format!("{}_probe", name),
                        params: vec![],
                        return_type: Some(TypeExpr::Option(Box::new(TypeExpr::Named("Any".into())))),
                        body,
                        is_async: false,
                        is_private: false,
                        is_lazy: false,
                        is_getter: false,
                        is_setter: false,
                        schedule_expr: None,
                        doc_comment: Some(format!("Summary: Reads the device's {} (its figures, or nil without one).", name)),
                        bc_reason: None,
                        stub_envs: None,
                        type_params: vec![],
                        is_throws: false,
                        platform: Platform::Common,
                        needs: vec![],
                    }),
                    crate::error::SourceSpan::new(at, end - at),
                ));
                continue;
            }
            let field = self.expect_member_name()?;
            self.expect(&Token::Colon)?;
            let unit = match self.tok_at(0) {
                Some(Token::Identifier(u)) if u == "number" => None,
                Some(Token::Identifier(u)) if crate::middle::units::unit(u).is_some() => Some(u.clone()),
                _ => return Err(self.error(&format!("expected the unit of `{}` (like `m`, `KB`, `Hz`, `px`, `p`), or `number`", field))),
            };
            self.advance();
            fields.push((field, unit));
            if matches!(self.tok_at(0), Some(Token::Comma)) {
                self.advance();
            }
        }
        self.expect(&Token::RBrace)?;
        let (_, end) = self.last_span();
        let span = crate::error::SourceSpan::new(start, end - start);
        let mut items = vec![Node::new(
            Item::Hardware(crate::frontend::ast::HardwareDef { name: name.clone(), fields, probe: probe.as_ref().map(|_| format!("{}_probe", name)), doc_comment: None, span: span.clone() }),
            span,
        )];
        items.extend(probe);
        Ok(items)
    }

    /// `profile Board: Chip { ram = 8 MB  ble  gps { accuracy = 2.5 m, rate = 10 Hz } }`.
    fn parse_profile_def(&mut self) -> Result<Node<Item>> {
        let start = self.advance_span_start(); // "profile"
        let name = self.expect_identifier()?;
        let base = if matches!(self.tok_at(0), Some(Token::Colon)) {
            self.advance();
            Some(self.expect_identifier()?)
        } else {
            None
        };
        self.expect(&Token::LBrace)?;
        let mut kinds = Vec::new();
        while !matches!(self.tok_at(0), Some(Token::RBrace) | None) {
            let kind = self.expect_member_name()?;
            let mut figures = Vec::new();
            if matches!(self.tok_at(0), Some(Token::Assign)) {
                self.advance();
                figures.push((String::new(), self.parse_quantity()?));
            } else if matches!(self.tok_at(0), Some(Token::LBrace)) && !self.newline_before() {
                self.advance();
                while !matches!(self.tok_at(0), Some(Token::RBrace) | None) {
                    let field = self.expect_member_name()?;
                    self.expect(&Token::Assign)?;
                    figures.push((field, self.parse_quantity()?));
                    if matches!(self.tok_at(0), Some(Token::Comma)) {
                        self.advance();
                    }
                }
                self.expect(&Token::RBrace)?;
            }
            kinds.push((kind, figures));
            if matches!(self.tok_at(0), Some(Token::Comma)) {
                self.advance();
            }
        }
        self.expect(&Token::RBrace)?;
        let (_, end) = self.last_span();
        let span = crate::error::SourceSpan::new(start, end - start);
        Ok(Node::new(Item::Profile(crate::frontend::ast::ProfileDef { name, base, kinds, doc_comment: None, span: span.clone() }), span))
    }

    /// `theme { primary: "#1F3A5F", background: "#F6F1E7", font: "Inter", radius: 8 }`
    /// (and `theme dark { ... }`): the app's colours by role, its font and
    /// its corners. It's a private function `theme_light` (or `theme_dark`)
    /// that gives the record; each target's UI starts with it.
    fn parse_theme_def(&mut self) -> Result<Node<Item>> {
        use crate::frontend::ast::{Block, Function, TypeExpr};
        let start = self.advance_span_start(); // "theme"
        let name = if matches!(self.tok_at(0), Some(Token::Identifier(_))) { self.expect_identifier()? } else { "light".to_string() };
        if name != "light" && name != "dark" {
            return Err(self.error("a theme is `theme { ... }` or `theme dark { ... }`"));
        }
        self.expect(&Token::LBrace)?;
        let mut fields = Vec::new();
        while !matches!(self.tok_at(0), Some(Token::RBrace) | None) {
            let key = match self.tok_at(0) {
                Some(Token::StringLiteral(s)) => {
                    let s = s.clone();
                    self.advance();
                    s
                }
                _ => self.expect_member_name()?,
            };
            self.expect(&Token::Colon)?;
            let from = self.tokens.get(self.pos).map(|t| t.0).unwrap_or(0);
            let value = self.parse_expr()?;
            let (_, to) = self.last_span();
            fields.push((key, Node::new(value, crate::error::SourceSpan::new(from, to.saturating_sub(from)))));
            if matches!(self.tok_at(0), Some(Token::Comma)) {
                self.advance();
            }
        }
        self.expect(&Token::RBrace)?;
        let (_, end) = self.last_span();
        let span = crate::error::SourceSpan::new(start, end - start);
        let record = Node::new(Expr::Record(fields), span.clone());
        let body = Block { statements: vec![Node::new(Stmt::Return(Some(Box::new(record))), span.clone())] };
        let f = Function {
            name: format!("theme_{}", name),
            params: vec![],
            return_type: Some(TypeExpr::Named("Any".into())),
            body,
            is_async: false,
            is_private: true,
            is_lazy: false,
            is_getter: false,
            is_setter: false,
            schedule_expr: None,
            doc_comment: Some(format!("The app's {} theme.", name)),
            bc_reason: None,
            stub_envs: None,
            type_params: vec![],
            is_throws: false,
            platform: Default::default(),
            needs: vec![],
        };
        Ok(Node::new(Item::Function(f), span))
    }

    // ==================== TOKEN HELPERS ====================

    fn advance(&mut self) {
        self.pos += 1;
    }

    /// Is there a line break between the last token and the next one?
    fn newline_before(&self) -> bool {
        if self.pos == 0 || self.pos >= self.tokens.len() {
            return false;
        }
        let (end, start) = (self.tokens[self.pos - 1].2, self.tokens[self.pos].0);
        start > end && self.source.get(end..start).is_some_and(|gap| gap.contains('\n'))
    }

    fn advance_span_start(&mut self) -> usize {
        let start = if self.pos < self.tokens.len() {
            self.tokens[self.pos].0
        } else {
            0
        };
        self.pos += 1;
        start
    }

    fn peek_is(&self, token: &Token) -> bool {
        if self.pos >= self.tokens.len() { return false; }
        let current = &self.tokens[self.pos].1;
        match (current, token) {
            (Token::Let, Token::Let) => true,
            (Token::Var, Token::Var) => true,
            (Token::Func, Token::Func) => true,
            (Token::If, Token::If) => true,
            (Token::Else, Token::Else) => true,
            (Token::Then, Token::Then) => true,
            (Token::QuestionQuestion, Token::QuestionQuestion) => true,
            (Token::For, Token::For) => true,
            (Token::In, Token::In) => true,
            (Token::While, Token::While) => true,
            (Token::Return, Token::Return) => true,
            (Token::Match, Token::Match) => true,
            (Token::Case, Token::Case) => true,
            (Token::Try, Token::Try) => true,
            (Token::Catch, Token::Catch) => true,
            (Token::Finally, Token::Finally) => true,
            (Token::Async, Token::Async) => true,
            (Token::Await, Token::Await) => true,
            (Token::Spawn, Token::Spawn) => true,
            (Token::Class, Token::Class) => true,
            (Token::Init, Token::Init) => true,
            (Token::Enum, Token::Enum) => true,
            (Token::Component, Token::Component) => true,
            (Token::State, Token::State) => true,
            (Token::Bc, Token::Bc) => true,
            (Token::Because, Token::Because) => true,
            (Token::Only, Token::Only) => true,
            (Token::Unsafe, Token::Unsafe) => true,
            (Token::Weak, Token::Weak) => true,
            (Token::Unowned, Token::Unowned) => true,
            (Token::Typealias, Token::Typealias) => true,
            (Token::Import, Token::Import) => true,
            (Token::As, Token::As) => true,
            (Token::True, Token::True) => true,
            (Token::False, Token::False) => true,
            (Token::Nil, Token::Nil) => true,
            (Token::Do, Token::Do) => true,
            (Token::Render, Token::Render) => true,
            (Token::Spec, Token::Spec) => true,
            (Token::Feat, Token::Feat) => true,
            (Token::Expect, Token::Expect) => true,
            (Token::Todo, Token::Todo) => true,
            (Token::KwQuestion, Token::KwQuestion) => true,
            (Token::Bench, Token::Bench) => true,
            (Token::Bm, Token::Bm) => true,
            (Token::Stub, Token::Stub) => true,
            (Token::Private, Token::Private) => true,
            (Token::Lazy, Token::Lazy) => true,
            (Token::Switch, Token::Switch) => true,
            (Token::Parallel, Token::Parallel) => true,
            (Token::Schedule, Token::Schedule) => true,
            (Token::Wait, Token::Wait) => true,
            (Token::Worker, Token::Worker) => true,
            (Token::Extension, Token::Extension) => true,
            (Token::Is, Token::Is) => true,
            (Token::Seal, Token::Seal) => true,
            (Token::Throw, Token::Throw) => true,
            (Token::Throws, Token::Throws) => true,
            (Token::Break, Token::Break) => true,
            (Token::Continue, Token::Continue) => true,
            (Token::Assign, Token::Assign) => true,
            (Token::Plus, Token::Plus) => true,
            (Token::Minus, Token::Minus) => true,
            (Token::Star, Token::Star) => true,
            (Token::Slash, Token::Slash) => true,
            (Token::Percent, Token::Percent) => true,
            (Token::EqEq, Token::EqEq) => true,
            (Token::NotEq, Token::NotEq) => true,
            (Token::Lt, Token::Lt) => true,
            (Token::Gt, Token::Gt) => true,
            (Token::LtEq, Token::LtEq) => true,
            (Token::GtEq, Token::GtEq) => true,
            (Token::AndAnd, Token::AndAnd) => true,
            (Token::OrOr, Token::OrOr) => true,
            (Token::Bang, Token::Bang) => true,
            (Token::Arrow, Token::Arrow) => true,
            (Token::Dot, Token::Dot) => true,
            (Token::Comma, Token::Comma) => true,
            (Token::Colon, Token::Colon) => true,
            (Token::Semicolon, Token::Semicolon) => true,
            (Token::LParen, Token::LParen) => true,
            (Token::RParen, Token::RParen) => true,
            (Token::LBracket, Token::LBracket) => true,
            (Token::RBracket, Token::RBracket) => true,
            (Token::LBrace, Token::LBrace) => true,
            (Token::RBrace, Token::RBrace) => true,
            (Token::Pipe, Token::Pipe) => true,
            (Token::Question, Token::Question) => true,
            (Token::Ellipsis, Token::Ellipsis) => true,
            (Token::Ellipsis2, Token::Ellipsis2) => true,
            (Token::DotDot, Token::DotDot) => true,
            (Token::LeftArrow, Token::LeftArrow) => true,
            (Token::Error, Token::Error) => true,
            _ => false,
        }
    }

    fn is_identifier(&self) -> bool {
        if self.pos >= self.tokens.len() { return false; }
        matches!(self.tokens[self.pos].1, Token::Identifier(_))
    }

    /// Check if the current token is an identifier "get" or "set" followed by another identifier
    /// and a `{` (for getter) or `(` (for setter). Only used in class context.
    fn peek_is_getter_setter(&self) -> bool {
        if self.pos >= self.tokens.len() { return false; }
        match &self.tokens[self.pos].1 {
            Token::Identifier(s) if s == "get" || s == "set" => {
                let next = self.pos + 1;
                if next < self.tokens.len() && matches!(&self.tokens[next].1, Token::Identifier(_)) {
                    let next2 = next + 1;
                    if next2 < self.tokens.len() {
                        matches!(&self.tokens[next2].1, Token::LBrace | Token::LParen)
                    } else {
                        false
                    }
                } else {
                    false
                }
            }
            _ => false,
        }
    }

    fn is_int_lit(&self) -> bool {
        if self.pos >= self.tokens.len() { return false; }
        matches!(self.tokens[self.pos].1, Token::IntLiteral(_))
    }

    fn is_float_lit(&self) -> bool {
        if self.pos >= self.tokens.len() { return false; }
        matches!(self.tokens[self.pos].1, Token::FloatLiteral(_))
    }

    /// `describe "..."` and `it "..."`: words that start a spec or a test
    /// only before a quoted name, and are plain names everywhere else.
    /// `name` or, followed by `.Member`, the name a file imported `as name`
    /// gives its `Member`: `name_Member`.
    fn qualified_name(&mut self, name: String) -> String {
        if self.peek_is(&Token::Dot) {
            if let Some(Token::Identifier(member)) = self.tok_at(1).cloned() {
                self.advance();
                self.advance();
                return format!("{}_{}", name, member);
            }
        }
        name
    }

    /// `interface Name {` starts an interface.
    fn peek_interface(&self) -> bool {
        matches!(self.tok_at(0), Some(Token::Identifier(n)) if n == "interface")
            && matches!(self.tok_at(1), Some(Token::Identifier(_)))
            && matches!(self.tok_at(2), Some(Token::LBrace))
    }

    fn peek_word_then_string(&self, word: &str) -> bool {
        matches!(self.tok_at(0), Some(Token::Identifier(n)) if n == word)
            && matches!(self.tok_at(1), Some(Token::StringLiteral(_) | Token::BacktickString(_)))
    }

    fn is_string_lit(&self) -> bool {
        if self.pos >= self.tokens.len() { return false; }
        matches!(self.tokens[self.pos].1, Token::StringLiteral(_) | Token::BacktickString(_))
    }

    fn is_char_lit(&self) -> bool {
        if self.pos >= self.tokens.len() { return false; }
        matches!(self.tokens[self.pos].1, Token::CharLiteral(_))
    }

    /// Read `name (: Type)?, ...` up to and including `)`. Returns None if the
    /// tokens aren't a parameter list (the caller restores the position).
    fn try_parse_lambda_params(&mut self) -> Option<Vec<Param>> {
        let mut params = Vec::new();
        loop {
            if self.peek_is(&Token::RParen) {
                self.advance();
                return Some(params);
            }
            let is_rest = if self.peek_is(&Token::Ellipsis) || self.peek_is(&Token::Ellipsis2) {
                self.advance();
                true
            } else {
                false
            };
            if !self.is_identifier() {
                return None;
            }
            let name = self.expect_identifier().ok()?;
            let type_ann = if self.peek_is(&Token::Colon) {
                self.advance();
                Some(self.parse_type_expr().ok()?)
            } else {
                None
            };
            params.push(Param { name, type_ann, is_rest, refinement: None, default: None });
            if self.peek_is(&Token::Comma) {
                self.advance();
            } else if !self.peek_is(&Token::RParen) {
                return None;
            }
        }
    }

    fn peek_at(&self, offset: usize) -> Option<&Token> {
        let idx = self.pos + offset;
        if idx < self.tokens.len() {
            Some(&self.tokens[idx].1)
        } else {
            None
        }
    }

    fn last_span(&self) -> (usize, usize) {
        if self.pos > 0 && self.pos - 1 < self.tokens.len() {
            let tok = &self.tokens[self.pos - 1];
            (tok.0, tok.2)
        } else {
            (0, 0)
        }
    }

    fn expect_token(&mut self, expected: &Token) -> Result<(usize, String)> {
        if self.pos < self.tokens.len() {
            let (start, ref tok, _end) = self.tokens[self.pos];
            if self.token_eq(tok, expected) {
                self.pos += 1;
                let repr = format!("{:?}", tok);
                Ok((start, repr))
            } else {
                Err(self.error(&format!("expected {:?}, got {:?}", expected, tok)))
            }
        } else {
            Err(self.error(&format!("expected {:?}, got end of input", expected)))
        }
    }

    fn token_eq(&self, a: &Token, b: &Token) -> bool {
        match (a, b) {
            (Token::Let, Token::Let) | (Token::Var, Token::Var) | (Token::Func, Token::Func)
            | (Token::If, Token::If) | (Token::Else, Token::Else) | (Token::Then, Token::Then)
            | (Token::For, Token::For) | (Token::In, Token::In) | (Token::While, Token::While)
            | (Token::Return, Token::Return) | (Token::Match, Token::Match)
            | (Token::Case, Token::Case) | (Token::Try, Token::Try) | (Token::Catch, Token::Catch)
            | (Token::Finally, Token::Finally) | (Token::Throw, Token::Throw) | (Token::Throws, Token::Throws) | (Token::Async, Token::Async)
            | (Token::Break, Token::Break) | (Token::Continue, Token::Continue)
            | (Token::Await, Token::Await) | (Token::Spawn, Token::Spawn) | (Token::Class, Token::Class)
            | (Token::Init, Token::Init) | (Token::Enum, Token::Enum)
            | (Token::Component, Token::Component) | (Token::State, Token::State)
            | (Token::Bc, Token::Bc) | (Token::Because, Token::Because)
            | (Token::Only, Token::Only) | (Token::Unsafe, Token::Unsafe)
            | (Token::Weak, Token::Weak) | (Token::Unowned, Token::Unowned)
            | (Token::Typealias, Token::Typealias) | (Token::Import, Token::Import) | (Token::As, Token::As)
            | (Token::True, Token::True) | (Token::False, Token::False)
            | (Token::Nil, Token::Nil) | (Token::Do, Token::Do)
            | (Token::Render, Token::Render)
            | (Token::Spec, Token::Spec)
            | (Token::Feat, Token::Feat)
            | (Token::Expect, Token::Expect)
            | (Token::Todo, Token::Todo) | (Token::KwQuestion, Token::KwQuestion)
            | (Token::Bench, Token::Bench) | (Token::Bm, Token::Bm)
            | (Token::Stub, Token::Stub)
            | (Token::Private, Token::Private) | (Token::Lazy, Token::Lazy) | (Token::Switch, Token::Switch)
            | (Token::Parallel, Token::Parallel)
            | (Token::Schedule, Token::Schedule) | (Token::Wait, Token::Wait)
            | (Token::Worker, Token::Worker) | (Token::Extension, Token::Extension) | (Token::Is, Token::Is)
            | (Token::Assign, Token::Assign) | (Token::Plus, Token::Plus)
            | (Token::Minus, Token::Minus) | (Token::Star, Token::Star)
            | (Token::Slash, Token::Slash) | (Token::Percent, Token::Percent)
            | (Token::EqEq, Token::EqEq) | (Token::NotEq, Token::NotEq)
            | (Token::Lt, Token::Lt) | (Token::Gt, Token::Gt)
            | (Token::LtEq, Token::LtEq) | (Token::GtEq, Token::GtEq)
            | (Token::AndAnd, Token::AndAnd) | (Token::OrOr, Token::OrOr)
            | (Token::Bang, Token::Bang) | (Token::Arrow, Token::Arrow)
            | (Token::Dot, Token::Dot) | (Token::Comma, Token::Comma)
            | (Token::Colon, Token::Colon) | (Token::Semicolon, Token::Semicolon)
            | (Token::LParen, Token::LParen) | (Token::RParen, Token::RParen)
            | (Token::LBracket, Token::LBracket) | (Token::RBracket, Token::RBracket)
            | (Token::LBrace, Token::LBrace) | (Token::RBrace, Token::RBrace)
            | (Token::Pipe, Token::Pipe) | (Token::Question, Token::Question) | (Token::QuestionQuestion, Token::QuestionQuestion)
            | (Token::Ellipsis, Token::Ellipsis) | (Token::Ellipsis2, Token::Ellipsis2) | (Token::DotDot, Token::DotDot)
            | (Token::LeftArrow, Token::LeftArrow) | (Token::Error, Token::Error) => true,
            (Token::Identifier(_), Token::Identifier(_))
            | (Token::IntLiteral(_), Token::IntLiteral(_))
            | (Token::FloatLiteral(_), Token::FloatLiteral(_))
            | (Token::StringLiteral(_), Token::StringLiteral(_))
            | (Token::BacktickString(_), Token::BacktickString(_))
            | (Token::CharLiteral(_), Token::CharLiteral(_)) => true,
            _ => false,
        }
    }

    fn expect(&mut self, expected: &Token) -> Result<()> {
        self.expect_token(expected)?;
        Ok(())
    }

    /// A name after `.`: any word, keywords included (`regex.match`, `list.for`).
    fn expect_member_name(&mut self) -> Result<String> {
        if let Some((start, _, end)) = self.tokens.get(self.pos) {
            if let Some(text) = self.source.get(*start..*end) {
                if !text.is_empty() && text.chars().all(|c| c.is_alphanumeric() || c == '_') && !text.chars().next().unwrap().is_ascii_digit() {
                    let text = text.to_string();
                    self.pos += 1;
                    return Ok(text);
                }
            }
        }
        self.expect_identifier()
    }

    fn expect_identifier(&mut self) -> Result<String> {
        self.state_as_name();
        if self.pos < self.tokens.len() {
            match &self.tokens[self.pos].1 {
                Token::Identifier(name) => {
                    let name = name.clone();
                    self.pos += 1;
                    Ok(name)
                }
                Token::Worker => {
                    self.pos += 1;
                    Ok("worker".to_string())
                }
                Token::Wait => {
                    self.pos += 1;
                    Ok("wait".to_string())
                }
                Token::Seal => {
                    self.pos += 1;
                    Ok("seal".to_string())
                }
                Token::Throw => {
                    self.pos += 1;
                    Ok("throw".to_string())
                }
                Token::Throws => {
                    self.pos += 1;
                    Ok("throws".to_string())
                }
                other => Err(self.error(&format!("expected identifier, got {:?}", other))),
            }
        } else {
            Err(self.error("expected identifier, got end of input"))
        }
    }

    fn expect_int(&mut self) -> Result<(usize, i64)> {
        if self.pos < self.tokens.len() {
            match &self.tokens[self.pos].1 {
                Token::IntLiteral(val) => {
                    let start = self.tokens[self.pos].0;
                    let val = *val;
                    self.pos += 1;
                    Ok((start, val))
                }
                other => Err(self.error(&format!("expected integer literal, got {:?}", other))),
            }
        } else {
            Err(self.error("expected integer literal, got end of input"))
        }
    }

    fn expect_float(&mut self) -> Result<(usize, f64)> {
        if self.pos < self.tokens.len() {
            match &self.tokens[self.pos].1 {
                Token::FloatLiteral(val) => {
                    let start = self.tokens[self.pos].0;
                    let val = *val;
                    self.pos += 1;
                    Ok((start, val))
                }
                other => Err(self.error(&format!("expected float literal, got {:?}", other))),
            }
        } else {
            Err(self.error("expected float literal, got end of input"))
        }
    }

    fn expect_string(&mut self) -> Result<(usize, String)> {
        if self.pos < self.tokens.len() {
            match &self.tokens[self.pos].1 {
                Token::StringLiteral(val) => {
                    let start = self.tokens[self.pos].0;
                    let val = val.clone();
                    self.pos += 1;
                    Ok((start, val))
                }
                Token::BacktickString(val) => {
                    let start = self.tokens[self.pos].0;
                    let val = val.clone();
                    self.pos += 1;
                    Ok((start, val))
                }
                other => Err(self.error(&format!("expected string literal, got {:?}", other))),
            }
        } else {
            Err(self.error("expected string literal, got end of input"))
        }
    }

    fn expect_char(&mut self) -> Result<(usize, char)> {
        if self.pos < self.tokens.len() {
            match &self.tokens[self.pos].1 {
                Token::CharLiteral(val) => {
                    let start = self.tokens[self.pos].0;
                    let val = *val;
                    self.pos += 1;
                    Ok((start, val))
                }
                other => Err(self.error(&format!("expected char literal, got {:?}", other))),
            }
        } else {
            Err(self.error("expected char literal, got end of input"))
        }
    }

    fn error(&self, msg: &str) -> crate::error::CompileError {
        let span = if self.pos < self.tokens.len() {
            let tok = &self.tokens[self.pos];
            Some(crate::error::SourceSpan::new(tok.0, tok.2 - tok.0))
        } else {
            None
        };
        let mut err = crate::error::CompileError::new(msg);
        err.span = span;
        err
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(src: &str) -> Program {
        let mut p = Parser::new(src);
        p.parse_program().expect("parse failed")
    }

    /// `describe` and `it` start a spec and a test only before a quoted
    /// name; anywhere else they're names like any other.
    #[test]
    fn describe_and_it_are_names_unless_a_name_follows() {
        let p = parse("func describe(n: Int) -> Int { n }\nfunc main() {\n    let it = describe(1)\n    print(it)\n}\ndescribe \"math\" {\n    it \"adds\" {\n        expect 1 + 1 == 2\n    }\n}\n");
        assert_eq!(p.items.len(), 3);
        assert!(matches!(&p.items[2].value, Item::Spec(_)), "{:?}", p.items[2].value);
    }

    /// A line that starts with `(` or `[` is a statement of its own, not a
    /// call or an index on the line before.
    #[test]
    fn a_paren_on_a_new_line_starts_a_statement() {
        let p = parse("func f(x: Float) -> Float {\n    let v = x * 2.0\n    (v - 0.5) * 100.0\n}\nfunc g() {\n    let xs = 1\n    [xs, 2]\n    h(1)\n    xs.m(2)[0]\n}\n");
        let f = get_body_stmts(&p.items[0].value);
        assert_eq!(f.len(), 2, "{:?}", f);
        let g = get_body_stmts(&p.items[1].value);
        assert_eq!(g.len(), 4, "{:?}", g);
        assert!(matches!(&g[2].value, Stmt::Expr(e) if matches!(e.value, Expr::Call { .. })));
        assert!(matches!(&g[3].value, Stmt::Expr(e) if matches!(e.value, Expr::Index { .. })));
    }

    fn parse_stmt(src: &str) -> Stmt {
        let mut p = Parser::new(src);
        p.parse_stmt().expect("parse_stmt failed").value
    }

    fn get_body_stmts(item: &Item) -> &[Node<Stmt>] {
        match item {
            Item::Function(f) => &f.body.statements,
            _ => panic!("expected function"),
        }
    }

    // ----- Import -----

    #[test]
    fn test_parse_import() {
        let prog = parse(r#"import "foo.ely""#);
        let item = &prog.items[0].value;
        match item {
            Item::Import(path, alias) => {
                assert_eq!(path, "foo.ely");
                assert!(alias.is_none());
            }
            _ => panic!("expected Import"),
        }
    }

    #[test]
    fn test_parse_import_as() {
        let prog = parse(r#"import "foo.ely" as mymod"#);
        let item = &prog.items[0].value;
        match item {
            Item::Import(path, alias) => {
                assert_eq!(path, "foo.ely");
                assert_eq!(alias.as_deref(), Some("mymod"));
            }
            _ => panic!("expected Import"),
        }
    }

    // ----- Spec / Describe -----

    #[test]
    fn test_parse_spec() {
        let prog = parse(r##"spec "math tests" {
            feat "add" { expect 1 + 1 }
            it "sub" { expect 5 - 3 }
        }"##);
        let item = &prog.items[0].value;
        match item {
            Item::Spec(s) => {
                assert_eq!(s.name, "math tests");
                assert_eq!(s.feats.len(), 2);
                assert_eq!(s.feats[0].name, "add");
                assert_eq!(s.feats[1].name, "sub");
                // Check expect inside first feat
                let feat_body = &s.feats[0].body.statements;
                assert!(matches!(feat_body[0].value, Stmt::Expect(_)));
            }
            _ => panic!("expected Spec"),
        }
    }

    #[test]
    fn test_parse_describe() {
        let prog = parse(r##"describe "suite" {
            feat "test" { expect true }
        }"##);
        assert!(matches!(&prog.items[0].value, Item::Spec(_)));
    }

    // ----- Expect -----

    #[test]
    fn test_parse_expect() {
        let prog = parse("func f() {\n    expect 1 + 2\n}");
        let stmts = get_body_stmts(&prog.items[0].value);
        match &stmts[0].value {
            Stmt::Expect(e) => {
                // Check the inner expression is a BinaryOp
                assert!(matches!(e.value.expr.value, Expr::BinaryOp { .. }));
            }
            other => panic!("expected Expect, got {:?}", other),
        }
    }

    // ----- Todo -----

    #[test]
    fn test_parse_todo_no_message() {
        let stmt = parse_stmt("todo");
        assert!(matches!(stmt, Stmt::Todo(_)));
        match &stmt {
            Stmt::Todo(t) => assert!(t.value.message.is_none()),
            _ => unreachable!(),
        }
    }

    #[test]
    fn test_parse_todo_with_message() {
        let stmt = parse_stmt(r#"todo "do this later""#);
        match &stmt {
            Stmt::Todo(t) => assert_eq!(t.value.message.as_deref(), Some("do this later")),
            _ => panic!("expected Todo"),
        }
    }

    // ----- Question -----

    #[test]
    fn test_parse_question_no_message() {
        let stmt = parse_stmt("question");
        assert!(matches!(stmt, Stmt::Question(_)));
    }

    #[test]
    fn test_parse_question_with_message() {
        let stmt = parse_stmt(r#"question "is this correct?""#);
        match &stmt {
            Stmt::Question(q) => assert_eq!(q.value.message.as_deref(), Some("is this correct?")),
            _ => panic!("expected Question"),
        }
    }

    // ----- Bench / Bm -----

    #[test]
    fn test_parse_bench() {
        let stmt = parse_stmt("bench { let x = 1 }");
        match &stmt {
            Stmt::Bench(b) => {
                assert_eq!(b.value.body.statements.len(), 1);
                assert!(matches!(&b.value.body.statements[0].value, Stmt::Let(_)));
            }
            _ => panic!("expected Bench"),
        }
    }

    #[test]
    fn test_parse_bm() {
        let stmt = parse_stmt("bm { let x = 1 }");
        assert!(matches!(stmt, Stmt::Bench(_)));
    }

    #[test]
    fn test_parse_bench_in_func() {
        let prog = parse("func f() {\n    bm {\n        let x = 42\n    }\n}");
        let stmts = get_body_stmts(&prog.items[0].value);
        assert!(matches!(&stmts[0].value, Stmt::Bench(_)));
    }

    // ----- Combined spec file -----

    #[test]
    fn test_parse_spec_with_import() {
        let prog = parse(r##"import "math.ely"
        spec "calc" {
            feat "add" { expect 1 + 1 }
        }"##);
        assert_eq!(prog.items.len(), 2);
        assert!(matches!(&prog.items[0].value, Item::Import(_, _)));
        assert!(matches!(&prog.items[1].value, Item::Spec(_)));
    }

    // ----- Error cases -----

    #[test]
    fn test_parse_expect_error_on_invalid() {
        let mut p = Parser::new("expect");
        let result = p.parse_stmt();
        assert!(result.is_err());
    }

    // ----- Stub -----

    #[test]
    fn test_parse_stub_bare() {
        let prog = parse("func foo(x: Int) -> Int stub");
        let f = match &prog.items[0].value {
            Item::Function(f) => f,
            _ => panic!("expected Function"),
        };
        assert_eq!(f.name, "foo");
        assert!(f.stub_envs.is_some());
        assert!(f.stub_envs.as_ref().unwrap().is_empty());
        assert!(f.body.statements.is_empty());
    }

    #[test]
    fn test_parse_stub_with_envs() {
        let prog = parse("func foo(x: Int) -> Int stub: [local, dev]");
        let f = match &prog.items[0].value {
            Item::Function(f) => f,
            _ => panic!("expected Function"),
        };
        assert_eq!(f.name, "foo");
        assert!(f.stub_envs.is_some());
        assert_eq!(f.stub_envs.as_ref().unwrap(), &vec!["local".to_string(), "dev".to_string()]);
        assert!(f.body.statements.is_empty());
    }

    #[test]
    fn test_parse_stub_single_env() {
        let prog = parse("func foo() stub: [test]");
        let f = match &prog.items[0].value {
            Item::Function(f) => f,
            _ => panic!("expected Function"),
        };
        assert_eq!(f.name, "foo");
        assert!(f.stub_envs.is_some());
        assert_eq!(f.stub_envs.as_ref().unwrap(), &vec!["test".to_string()]);
    }

    #[test]
    fn test_parse_async_stub() {
        let prog = parse("async func foo() -> String stub: [prod]");
        let f = match &prog.items[0].value {
            Item::Function(f) => f,
            _ => panic!("expected Function"),
        };
        assert_eq!(f.name, "foo");
        assert!(f.is_async);
        assert!(f.stub_envs.is_some());
        assert_eq!(f.stub_envs.as_ref().unwrap(), &vec!["prod".to_string()]);
    }

    // ----- Private / Lazy / Class -----

    #[test]
    fn test_parse_private_func() {
        let prog = parse("private func foo() -> Int { return 42 }");
        let f = match &prog.items[0].value {
            Item::Function(f) => f,
            _ => panic!("expected Function"),
        };
        assert_eq!(f.name, "foo");
        assert!(f.is_private);
    }

    #[test]
    fn test_parse_lazy_func() {
        let prog = parse("lazy func bar() -> Int { return 1 }");
        let f = match &prog.items[0].value {
            Item::Function(f) => f,
            _ => panic!("expected Function"),
        };
        assert_eq!(f.name, "bar");
        assert!(f.is_lazy);
    }

    #[test]
    fn test_parse_private_lazy_func() {
        let prog = parse("private lazy func baz() -> Int { return 1 }");
        let f = match &prog.items[0].value {
            Item::Function(f) => f,
            _ => panic!("expected Function"),
        };
        assert_eq!(f.name, "baz");
        assert!(f.is_private);
        assert!(f.is_lazy);
    }

    #[test]
    fn test_parse_lazy_let() {
        let mut p = Parser::new("lazy let x = 42");
        let stmt = p.parse_stmt().expect("parse failed").value;
        match &stmt {
            Stmt::Let(ls) => {
                assert!(ls.value.is_lazy);
                assert_eq!(ls.value.name, "x");
            }
            _ => panic!("expected Let"),
        }
    }

    #[test]
    fn state_is_a_name_outside_a_components_state() {
        let prog = parse("func f() -> Int {\n    var state = 1\n    state = state + 1\n    state\n}\ncomponent C {\n    state n = 0\n    Text(\"\" + n)\n}\n");
        assert_eq!(prog.items.len(), 2);
    }

    #[test]
    fn a_destructuring_let_cant_be_lazy() {
        let mut p = Parser::new("lazy let {a, b} = pair");
        let e = p.parse_stmt().err().expect("a lazy destructuring let should be refused");
        assert!(format!("{:?}", e).contains("be `lazy`"), "{:?}", e);
        let mut p = Parser::new("let {a, b} = pair");
        assert!(p.parse_stmt().is_ok());
    }

    #[test]
    fn test_parse_private_let() {
        let mut p = Parser::new("private let x = 42");
        let stmt = p.parse_stmt().expect("parse failed").value;
        match &stmt {
            Stmt::Let(ls) => {
                assert!(ls.value.is_private);
                assert_eq!(ls.value.name, "x");
            }
            _ => panic!("expected Let"),
        }
    }

    #[test]
    fn test_parse_class_with_methods() {
        let prog = parse("class Foo {\n\
            let x: Int\n\
            private let y: String\n\
            func bar() -> Int { return x }\n\
            private func baz() -> Bool { return true }\n\
            init(x: Int) {}\n\
        }");
        let cls = match &prog.items[0].value {
            Item::Class(c) => c,
            _ => panic!("expected Class"),
        };
        assert_eq!(cls.name, "Foo");
        assert_eq!(cls.fields.len(), 2);
        assert_eq!(cls.fields[0].name, "x");
        assert!(!cls.fields[0].is_private);
        assert_eq!(cls.fields[1].name, "y");
        assert!(cls.fields[1].is_private);
        assert_eq!(cls.methods.len(), 3);
        assert_eq!(cls.methods[0].name, "bar");
        assert!(!cls.methods[0].is_private);
        assert_eq!(cls.methods[1].name, "baz");
        assert!(cls.methods[1].is_private);
        assert_eq!(cls.methods[2].name, "init");
    }

    #[test]
    fn test_parse_switch_stmt() {
        let stmt = parse_stmt("switch x {
            case 1 then { println(\"one\") }
            case 2 then { println(\"two\") }
            else { println(\"other\") }
        }");
        match &stmt {
            Stmt::Match(m) => {
                assert_eq!(m.value.arms.len(), 3);
                assert!(matches!(m.value.arms[2].pattern, Pattern::Wildcard));
            }
            _ => panic!("expected Match"),
        }
    }

    #[test]
    fn test_parse_switch_expr() {
        // switch expression used as a value in a let
        let stmt = parse_stmt("let result = switch x {
            case 1 then { 10 }
            case 2 then { 20 }
            else { 0 }
        }");
        match &stmt {
            Stmt::Let(l) => {
                let val = l.value.value.as_ref().expect("expected some value");
                match val {
                    Expr::MatchExpression { arms, .. } => {
                        assert_eq!(arms.len(), 3);
                        assert!(matches!(arms[2].pattern, Pattern::Wildcard));
                    }
                    _ => panic!("expected MatchExpression"),
                }
            }
            _ => panic!("expected Let"),
        }
    }

    #[test]
    fn test_parse_switch_no_else() {
        let stmt = parse_stmt("switch x {
            case 1 then { println(\"one\") }
            case 2 then { println(\"two\") }
        }");
        match &stmt {
            Stmt::Match(m) => {
                assert_eq!(m.value.arms.len(), 2);
            }
            _ => panic!("expected Match"),
        }
    }

    // ----- Parallel Block -----

    #[test]
    fn test_parse_parallel_block() {
        let prog = parse("func f() {\n    parallel {\n        print(1)\n        print(2)\n    }\n}");
        let stmts = get_body_stmts(&prog.items[0].value);
        match &stmts[0].value {
            Stmt::Parallel(pb) => {
                assert_eq!(pb.value.items.len(), 2);
            }
            other => panic!("expected Parallel, got {:?}", other),
        }
    }

    #[test]
    fn test_parse_parallel_empty() {
        let prog = parse("func f() {\n    parallel {\n    }\n}");
        let stmts = get_body_stmts(&prog.items[0].value);
        match &stmts[0].value {
            Stmt::Parallel(pb) => {
                assert_eq!(pb.value.items.len(), 0);
            }
            other => panic!("expected Parallel, got {:?}", other),
        }
    }

    // ----- Await Expression -----

    #[test]
    fn test_parse_await_expr() {
        let prog = parse("async func f() {\n    let x = await foo()\n}");
        let stmts = get_body_stmts(&prog.items[0].value);
        match &stmts[0].value {
            Stmt::Let(l) => {
                if let Some(val) = &l.value.value {
                    assert!(matches!(val, Expr::Await(_)));
                } else {
                    panic!("expected value");
                }
            }
            other => panic!("expected Let, got {:?}", other),
        }
    }

    #[test]
    fn test_parse_await_basic() {
        let stmt = parse_stmt("let x = await getData()");
        match &stmt {
            Stmt::Let(l) => {
                assert!(l.value.value.is_some());
                assert!(matches!(l.value.value.as_ref().unwrap(), Expr::Await(_)));
            }
            other => panic!("expected Let, got {:?}", other),
        }
    }
}
