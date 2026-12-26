use crate::error::SourceSpan;

/// A node in the AST with source location information.
#[derive(Debug, Clone)]
pub struct Node<T> {
    pub value: T,
    pub span: SourceSpan,
}

impl<T> Node<T> {
    pub fn new(value: T, span: SourceSpan) -> Self {
        Self { value, span }
    }
}

/// Top-level program.
#[derive(Debug, Clone)]
pub struct Program {
    pub items: Vec<Node<Item>>,
}

/// A top-level item.
#[derive(Debug, Clone)]
pub enum Item {
    Function(Function),
    Class(Class),
    /// `interface Shape { func area() -> Float }`: methods a class promises.
    Interface(Interface),
    Enum(Enum),
    Component(Component),
    TypeAlias(TypeAlias),
    Import(String, Option<String>),
    Spec(Spec),
    Worker(WorkerDef),
    Extension(ExtensionStmt),
    /// `hardware gps { accuracy: m  rate: Hz  probe { ... } }`: a kind of
    /// hardware, its figures (with units) and how to read them on a device.
    Hardware(HardwareDef),
    /// `profile Board: Chip { ram = 8 MB  gps { accuracy = 2.5 m } }`: what
    /// a device has.
    Profile(ProfileDef),
}

/// A number with the unit it was written in (`2.5 m`, `512 KB`, `1080p`).
#[derive(Debug, Clone, PartialEq)]
pub struct Quantity {
    pub value: f64,
    pub unit: Option<String>,
}

/// One figure a need or guard asks for: `accuracy <= 5 m`.
#[derive(Debug, Clone)]
pub struct SpecTest {
    pub field: String,
    pub op: String,
    pub value: Quantity,
    pub span: crate::error::SourceSpan,
}

/// `gps(accuracy <= 5 m, rate >= 5 Hz)`, or just `ble`; a bare figure for a
/// kind with one (`ram >= 256 KB`) has the field "".
#[derive(Debug, Clone)]
pub struct Need {
    pub kind: String,
    pub tests: Vec<SpecTest>,
    pub span: crate::error::SourceSpan,
}

/// `when has gps(accuracy <= 5 m) as g`: the condition of an `if`.
#[derive(Debug, Clone)]
pub struct HardwareGuard {
    pub need: Need,
    pub binding: Option<String>,
}

#[derive(Debug, Clone)]
pub struct HardwareDef {
    pub name: String,
    /// Each figure with its unit (`accuracy: m`); None for a plain number.
    pub fields: Vec<(String, Option<String>)>,
    /// The function that reads it: its figures as a record, or nil.
    pub probe: Option<String>,
    pub doc_comment: Option<String>,
    pub span: crate::error::SourceSpan,
}

#[derive(Debug, Clone)]
pub struct ProfileDef {
    pub name: String,
    pub base: Option<String>,
    /// Each kind the device has: its figures (`gps { accuracy = 2.5 m }`),
    /// a single figure (`ram = 8 MB`, field ""), or none (`ble`).
    pub kinds: Vec<(String, Vec<(String, Quantity)>)>,
    pub doc_comment: Option<String>,
    pub span: crate::error::SourceSpan,
}

#[derive(Debug, Clone)]
pub struct Function {
    pub name: String,
    pub params: Vec<Param>,
    pub return_type: Option<TypeExpr>,
    pub body: Block,
    pub is_async: bool,
    pub is_private: bool,
    pub is_lazy: bool,
    pub is_getter: bool,
    pub is_setter: bool,
    pub schedule_expr: Option<String>,
    pub doc_comment: Option<String>,
    pub bc_reason: Option<String>,
    pub stub_envs: Option<Vec<String>>,
    pub type_params: Vec<String>,
    /// Declared `throws`: the function may throw, and callers must handle it.
    pub is_throws: bool,
    /// `expect func` / `actual(js) func` for platform code (decision 8).
    pub platform: Platform,
    /// `needs gps(accuracy <= 10 m)`: hardware it can't run without.
    pub needs: Vec<Need>,
}

#[derive(Debug, Clone)]
pub struct Param {
    pub name: String,
    pub type_ann: Option<TypeExpr>,
    pub is_rest: bool,
    /// A contract on the value: `age: Int only >= 0` (decision 19).
    pub refinement: Option<Refinement>,
    /// A component's prop that may be left out: `size: Int = 16`.
    pub default: Option<Expr>,
}

/// A contract after `only`: a comparison with a bound, or a range.
#[derive(Debug, Clone)]
pub enum Refinement {
    /// `only >= 0`
    Compare(BinaryOpKind, Expr),
    /// `only 0...150` (inclusive) or `only 0..n` (exclusive end)
    Range { start: Expr, end: Expr, inclusive: bool },
}

#[derive(Debug, Clone)]
pub struct Class {
    pub name: String,
    pub fields: Vec<ClassField>,
    pub methods: Vec<Function>,
    pub doc_comment: Option<String>,
    /// The interfaces it says it meets: `class Square: Shape, Named`.
    pub implements: Vec<String>,
}

/// An interface: the methods (names, parameters, results) a class that
/// meets it has. Its methods have no bodies.
#[derive(Debug, Clone)]
pub struct Interface {
    pub name: String,
    pub methods: Vec<Function>,
    pub doc_comment: Option<String>,
}

#[derive(Debug, Clone)]
pub struct ClassField {
    pub name: String,
    pub is_mutable: bool,
    pub is_private: bool,
    pub type_ann: Option<TypeExpr>,
}

#[derive(Debug, Clone)]
pub struct Enum {
    pub name: String,
    pub variants: Vec<EnumVariant>,
    pub doc_comment: Option<String>,
}

#[derive(Debug, Clone)]
pub struct EnumVariant {
    pub name: String,
    pub fields: Vec<EnumField>,
}

#[derive(Debug, Clone)]
pub struct EnumField {
    pub name: String,
    pub type_ann: Option<TypeExpr>,
}

#[derive(Debug, Clone)]
pub struct Component {
    pub name: String,
    /// Props: `component Greeting(name: String)`.
    pub params: Vec<Param>,
    pub state_vars: Vec<StateVar>,
    /// Statements that run while the view is built (`let` helpers).
    pub body: Block,
    /// What the component shows: the view at the end of its body.
    pub view: Option<ViewNode>,
}

#[derive(Debug, Clone)]
pub struct StateVar {
    pub name: String,
    pub type_ann: Option<TypeExpr>,
    pub initial_value: Option<Expr>,
}

/// A view: `Button(label: "Save") onClick { save() }`, `Column { ... }`.
#[derive(Debug, Clone)]
pub struct ViewNode {
    /// A built-in view (`Text`, `Column`) or a component.
    pub name: String,
    pub args: Vec<ViewArg>,
    pub children: Vec<ViewChild>,
    pub handlers: Vec<ViewHandler>,
}

/// `label: "Save"`, a positional value, or a two-way binding `value <- name`.
#[derive(Debug, Clone)]
pub struct ViewArg {
    pub name: Option<String>,
    pub value: Expr,
    pub binding: bool,
    /// Where it's written, when known (for errors).
    pub span: Option<crate::error::SourceSpan>,
}

/// `onClick { ... }`, or `onChange { text -> ... }` with the event's value.
#[derive(Debug, Clone)]
pub struct ViewHandler {
    pub event: String,
    pub param: Option<String>,
    pub body: Block,
}

#[derive(Debug, Clone)]
pub enum ViewChild {
    View(ViewNode),
    /// `if c { ... } else { ... }` (or `if c then V else V`) inside a view.
    /// `at` is where its condition is written, when known (for errors).
    If { cond: Expr, then: Vec<ViewChild>, els: Vec<ViewChild>, at: Option<crate::error::SourceSpan> },
    /// `for item in items { ... }` inside a view; `at` is where `items` is.
    For { var: String, iter: Expr, body: Vec<ViewChild>, at: Option<crate::error::SourceSpan> },
    /// `{children}` inside a view: the views a component was given between
    /// its tags (a `Views` value), put in here.
    Splice { expr: Expr, at: Option<crate::error::SourceSpan> },
}

#[derive(Debug, Clone)]
pub struct TypeAlias {
    pub name: String,
    pub type_expr: TypeExpr,
    /// `typealias Age = Int only 0...150`
    pub refinement: Option<Refinement>,
}

/// A worker definition — a portable thread/worker construct.
#[derive(Debug, Clone)]
pub struct WorkerDef {
    pub name: String,
    pub params: Vec<Param>,
    pub body: Block,
    pub doc_comment: Option<String>,
}

/// An extension statement: `extension "name" { keywords: [...], runtime: { ... } }`
#[derive(Debug, Clone)]
pub struct ExtensionStmt {
    pub name: String,
    pub keywords: Vec<String>,
    pub runtime: Vec<RuntimeEntry>,
}

/// A platform-specific runtime entry in an extension block.
#[derive(Debug, Clone)]
pub struct RuntimeEntry {
    pub platform: String,
    pub path: String,
}

/// A block of statements.
#[derive(Debug, Clone)]
pub struct Block {
    pub statements: Vec<Node<Stmt>>,
}

/// Where a function's body comes from.
#[derive(Debug, Clone, PartialEq, Default)]
pub enum Platform {
    /// An ordinary function: one body for every target.
    #[default]
    Common,
    /// `expect func f(...) -> T`: declared here, implemented per target.
    Expect,
    /// `actual(js, web) func f(...)`: the body for these targets.
    Actual(Vec<String>),
}

/// A statement.
#[derive(Debug, Clone)]
pub enum Stmt {
    Let(Box<Node<Let>>),
    Expr(Box<Node<Expr>>),
    Return(Option<Box<Node<Expr>>>),
    Assign(Box<Node<Assign>>),
    BcAssert(Box<Node<BcAssert>>),
    If(Box<Node<If>>),
    For(Box<Node<For>>),
    While(Box<Node<While>>),
    Match(Box<Node<Match>>),
    TryCatch(Box<Node<TryCatch>>),
    OnlyGuard(Box<Node<OnlyGuard>>),
    UnsafeBlock(Box<Node<UnsafeBlock>>),
    Expect(Box<Node<Expect>>),
    Todo(Box<Node<Todo>>),
    Question(Box<Node<Question>>),
    Bench(Box<Node<Bench>>),
    Parallel(Box<Node<ParallelBlock>>),
    Wait(Box<Node<Wait>>),
    /// Seal statement: `seal <expr>` — prevents new properties on an object.
    Seal(Box<Node<Seal>>),
    /// Throw statement: `throw <expr>` — raise an exception.
    Throw(Box<Node<Throw>>),
    /// Destructuring let: `let {X, Y} = obj` — unpacks fields into individual bindings.
    LetDestruct(Box<Node<LetDestruct>>),
    /// Break statement: `break` — exits the enclosing loop.
    Break(Box<Node<Break>>),
    /// Continue statement: `continue` — jumps to the next iteration of the enclosing loop.
    Continue(Box<Node<Continue>>),
}

#[derive(Debug, Clone)]
pub struct ParallelBlock {
    pub items: Vec<Node<Stmt>>,
}

#[derive(Debug, Clone)]
pub struct Let {
    pub name: String,
    pub type_ann: Option<TypeExpr>,
    pub value: Option<Expr>,
    pub is_mutable: bool,
    pub is_only: bool,
    pub is_private: bool,
    pub is_lazy: bool,
    pub bc_reason: Option<String>,
}

#[derive(Debug, Clone)]
pub struct Assign {
    pub target: Box<Node<Expr>>,
    pub value: Box<Node<Expr>>,
}

#[derive(Debug, Clone)]
pub struct BcAssert {
    pub condition: Box<Node<Expr>>,
    pub message: String,
}

#[derive(Debug, Clone)]
pub struct If {
    pub condition: Box<Node<Expr>>,
    pub then_block: Block,
    pub else_block: Option<Block>,
    pub is_expression: bool,
    /// `when has camera as cam { ... }`: the program checks the device.
    pub hardware: Option<Box<HardwareGuard>>,
}

#[derive(Debug, Clone)]
pub struct For {
    /// Loop variable(s). For `for item in items` → ["item"].
    /// For `for index, item in items` (enumerate) → ["index", "item"].
    pub variables: Vec<String>,
    pub iterable: Box<Node<Expr>>,
    pub body: Block,
}

#[derive(Debug, Clone)]
pub struct While {
    pub condition: Box<Node<Expr>>,
    pub body: Block,
}

#[derive(Debug, Clone)]
pub struct Match {
    pub value: Box<Node<Expr>>,
    pub arms: Vec<MatchArm>,
}

#[derive(Debug, Clone)]
pub struct MatchArm {
    pub pattern: Pattern,
    pub body: Block,
}

#[derive(Debug, Clone)]
pub enum Pattern {
    Wildcard,
    Binding(String),
    Literal(Literal),
    EnumVariant { name: String, bindings: Vec<String> },
    OnlyType(String),
}

#[derive(Debug, Clone)]
pub struct TryCatch {
    pub try_block: Block,
    pub catch_pattern: Option<Pattern>,
    pub catch_block: Block,
    pub finally_block: Option<Block>,
}

#[derive(Debug, Clone)]
pub struct OnlyGuard {
    pub condition: Box<Node<Expr>>,
    pub body: Block,
}

#[derive(Debug, Clone)]
pub struct UnsafeBlock {
    pub body: Block,
}

// ==================== Testing / Spec ====================

/// A test suite: `spec "name" { feat "..." { ... } }`
#[derive(Debug, Clone)]
pub struct Spec {
    pub name: String,
    pub feats: Vec<Feat>,
}

/// A single test case: `feat "description" { ... }` or `it "description" { ... }`
#[derive(Debug, Clone)]
pub struct Feat {
    pub name: String,
    pub body: Block,
}

/// An assertion statement: `expect <expr>`
#[derive(Debug, Clone)]
pub struct Expect {
    pub expr: Box<Node<Expr>>,
}

/// A benchmark block: `bench { ... }` or `bm { ... }`
/// Measures wall-clock time and prints it to the log.
#[derive(Debug, Clone)]
pub struct Bench {
    pub body: Block,
}

/// A todo marker: `todo "message"` or just `todo`
#[derive(Debug, Clone)]
pub struct Todo {
    pub message: Option<String>,
}

/// An open question/concern: `question "message"` or just `question`
#[derive(Debug, Clone)]
pub struct Question {
    pub message: Option<String>,
}

/// A wait statement: `wait <milliseconds>`
#[derive(Debug, Clone)]
pub struct Wait {
    /// How long, in milliseconds: a number, or any Int (`wait doseSeconds * 1000`).
    pub millis: Box<Node<Expr>>,
}

/// A seal statement: `seal <expr>` — marks an object as sealed (prevents new properties).
/// Replaces `Object.freeze(obj)` from JS.
#[derive(Debug, Clone)]
pub struct Seal {
    pub value: Box<Node<Expr>>,
}

/// A throw statement: `throw <expr>` — raises an exception value.
#[derive(Debug, Clone)]
pub struct Throw {
    pub value: Box<Node<Expr>>,
}

/// A destructuring let: `let {X, Y} = obj` — unpacks fields into individual bindings.
/// Also supports array destructuring: `let [a, b] = list`.
#[derive(Debug, Clone)]
pub struct LetDestruct {
    pub names: Vec<String>,
    /// `let [a, b] = list` (true) or `let {a, b} = record` (false).
    pub is_array: bool,
    /// `let [first, ...rest] = list`: the last name takes the rest.
    pub has_rest: bool,
    pub value: Box<Node<Expr>>,
}

/// A break statement: `break` — exits the enclosing loop.
#[derive(Debug, Clone)]
pub struct Break {
}

/// A continue statement: `continue` — jumps to the next iteration of the enclosing loop.
#[derive(Debug, Clone)]
pub struct Continue {
}

/// An expression.
#[derive(Debug, Clone)]
pub enum Expr {
    Literal(Node<Literal>),
    Identifier(String),
    BinaryOp {
        op: BinaryOpKind,
        left: Box<Node<Expr>>,
        right: Box<Node<Expr>>,
    },
    UnaryOp {
        op: UnaryOpKind,
        operand: Box<Node<Expr>>,
    },
    Call {
        callee: Box<Node<Expr>>,
        args: Vec<Node<Expr>>,
    },
    MethodCall {
        object: Box<Node<Expr>>,
        method: String,
        args: Vec<Node<Expr>>,
    },
    IfThenElse {
        condition: Box<Node<Expr>>,
        then_expr: Box<Node<Expr>>,
        else_expr: Option<Box<Node<Expr>>>,
    },
    Lambda {
        params: Vec<Param>,
        body: Box<Node<Expr>>,
    },
    Block(Block),
    Array(Vec<Node<Expr>>),
    Tuple(Vec<Node<Expr>>),
    Record(Vec<(String, Node<Expr>)>),
    Index {
        target: Box<Node<Expr>>,
        index: Box<Node<Expr>>,
    },
    MemberAccess {
        target: Box<Node<Expr>>,
        field: String,
    },
    Range {
        start: Box<Node<Expr>>,
        end: Box<Node<Expr>>,
        inclusive: bool,
    },
    Spread(Box<Node<Expr>>),
    BcAnnotation {
        expr: Box<Node<Expr>>,
        reason: String,
    },
    ErrorPropagate(Box<Node<Expr>>),
    Await(Box<Node<Expr>>),
    MatchExpression {
        value: Box<Node<Expr>>,
        arms: Vec<MatchArm>,
    },
    Is {
        value: Box<Node<Expr>>,
        type_name: String,
    },
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum BinaryOpKind {
    Add,
    Sub,
    Mul,
    Div,
    Mod,
    Eq,
    Ne,
    Lt,
    Gt,
    Le,
    Ge,
    And,
    Or,
    /// `a ?? b`: `a`, or `b` when `a` is nil.
    Coalesce,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum UnaryOpKind {
    Neg,
    Not,
}

#[derive(Debug, Clone)]
pub enum Literal {
    Int(i64),
    Float(f64),
    Bool(bool),
    String(String),
    Char(char),
    Nil,
}

/// A type expression.
#[derive(Debug, Clone, PartialEq)]
pub enum TypeExpr {
    Named(String),
    Generic(String, Vec<TypeExpr>),
    Array(Box<TypeExpr>),
    Option(Box<TypeExpr>),
    Result(Box<TypeExpr>, Box<TypeExpr>),
    Union(Vec<TypeExpr>),
    /// Parameters, result, and whether it can throw: `(Int) throws -> Int`.
    Function(Vec<TypeExpr>, Box<TypeExpr>, bool),
    Tuple(Vec<TypeExpr>),
    Record(Vec<(String, TypeExpr)>),
    Infer,
}

// ==================== Walking ====================

/// Call `f` on every expression in a block, children first, including those
/// inside nested blocks, lambdas and match arms.
/// A file's top-level `let`/`var` names: they live in its `main` (or, for an
/// imported file, its `__init_N`), and every function of the file can use them.
pub fn module_var_names(main_body: &Block) -> Vec<String> {
    let mut names = Vec::new();
    for s in &main_body.statements {
        match &s.value {
            Stmt::Let(l) if l.value.name != "_" => names.push(l.value.name.clone()),
            Stmt::LetDestruct(d) => names.extend(d.value.names.iter().cloned()),
            _ => {}
        }
    }
    names
}

/// Whether a function is a file's top-level code.
pub fn is_module_main(name: &str) -> bool {
    name == "main" || name.starts_with("__init_")
}

/// Names a block declares with `let`/`var` anywhere inside it (not counting closures' params).
pub fn declared_names(block: &Block, out: &mut std::collections::HashSet<String>) {
    for s in &block.statements {
        match &s.value {
            Stmt::Let(l) => {
                out.insert(l.value.name.clone());
            }
            Stmt::LetDestruct(d) => out.extend(d.value.names.iter().cloned()),
            Stmt::If(i) => {
                declared_names(&i.value.then_block, out);
                if let Some(e) = &i.value.else_block {
                    declared_names(e, out);
                }
            }
            Stmt::For(f) => {
                out.extend(f.value.variables.iter().cloned());
                declared_names(&f.value.body, out);
            }
            Stmt::While(w) => declared_names(&w.value.body, out),
            Stmt::TryCatch(t) => {
                declared_names(&t.value.try_block, out);
                declared_names(&t.value.catch_block, out);
            }
            _ => {}
        }
    }
}

pub fn walk_block_exprs_mut(block: &mut Block, f: &mut dyn FnMut(&mut Expr)) {
    for stmt in &mut block.statements {
        walk_stmt_exprs_mut(&mut stmt.value, f);
    }
}

pub fn walk_stmt_exprs_mut(stmt: &mut Stmt, f: &mut dyn FnMut(&mut Expr)) {
    match stmt {
        Stmt::Let(l) => {
            if let Some(v) = &mut l.value.value {
                walk_expr_mut(v, f);
            }
        }
        Stmt::LetDestruct(d) => walk_expr_mut(&mut d.value.value.value, f),
        Stmt::Expr(e) => walk_expr_mut(&mut e.value, f),
        Stmt::Return(Some(e)) => walk_expr_mut(&mut e.value, f),
        Stmt::Return(None) => {}
        Stmt::Assign(a) => {
            walk_expr_mut(&mut a.value.target.value, f);
            walk_expr_mut(&mut a.value.value.value, f);
        }
        Stmt::BcAssert(b) => walk_expr_mut(&mut b.value.condition.value, f),
        Stmt::If(i) => {
            walk_expr_mut(&mut i.value.condition.value, f);
            walk_block_exprs_mut(&mut i.value.then_block, f);
            if let Some(b) = &mut i.value.else_block {
                walk_block_exprs_mut(b, f);
            }
        }
        Stmt::For(x) => {
            walk_expr_mut(&mut x.value.iterable.value, f);
            walk_block_exprs_mut(&mut x.value.body, f);
        }
        Stmt::While(w) => {
            walk_expr_mut(&mut w.value.condition.value, f);
            walk_block_exprs_mut(&mut w.value.body, f);
        }
        Stmt::Match(m) => {
            walk_expr_mut(&mut m.value.value.value, f);
            for arm in &mut m.value.arms {
                walk_block_exprs_mut(&mut arm.body, f);
            }
        }
        Stmt::TryCatch(t) => {
            walk_block_exprs_mut(&mut t.value.try_block, f);
            walk_block_exprs_mut(&mut t.value.catch_block, f);
            if let Some(b) = &mut t.value.finally_block {
                walk_block_exprs_mut(b, f);
            }
        }
        Stmt::OnlyGuard(g) => {
            walk_expr_mut(&mut g.value.condition.value, f);
            walk_block_exprs_mut(&mut g.value.body, f);
        }
        Stmt::UnsafeBlock(u) => walk_block_exprs_mut(&mut u.value.body, f),
        Stmt::Expect(e) => walk_expr_mut(&mut e.value.expr.value, f),
        Stmt::Bench(b) => walk_block_exprs_mut(&mut b.value.body, f),
        Stmt::Parallel(p) => {
            for s in &mut p.value.items {
                walk_stmt_exprs_mut(&mut s.value, f);
            }
        }
        Stmt::Seal(s) => walk_expr_mut(&mut s.value.value.value, f),
        Stmt::Throw(t) => walk_expr_mut(&mut t.value.value.value, f),
        Stmt::Wait(w) => walk_expr_mut(&mut w.value.millis.value, f),
        Stmt::Todo(_) | Stmt::Question(_) | Stmt::Break(_) | Stmt::Continue(_) => {}
    }
}

pub fn walk_expr_mut(expr: &mut Expr, f: &mut dyn FnMut(&mut Expr)) {
    match expr {
        Expr::Literal(_) | Expr::Identifier(_) => {}
        Expr::BinaryOp { left, right, .. } => {
            walk_expr_mut(&mut left.value, f);
            walk_expr_mut(&mut right.value, f);
        }
        Expr::UnaryOp { operand, .. } => walk_expr_mut(&mut operand.value, f),
        Expr::Call { callee, args } => {
            walk_expr_mut(&mut callee.value, f);
            for a in args {
                walk_expr_mut(&mut a.value, f);
            }
        }
        Expr::MethodCall { object, args, .. } => {
            walk_expr_mut(&mut object.value, f);
            for a in args {
                walk_expr_mut(&mut a.value, f);
            }
        }
        Expr::IfThenElse { condition, then_expr, else_expr } => {
            walk_expr_mut(&mut condition.value, f);
            walk_expr_mut(&mut then_expr.value, f);
            if let Some(e) = else_expr {
                walk_expr_mut(&mut e.value, f);
            }
        }
        Expr::Lambda { body, .. } => walk_expr_mut(&mut body.value, f),
        Expr::Block(b) => walk_block_exprs_mut(b, f),
        Expr::Array(xs) | Expr::Tuple(xs) => {
            for x in xs {
                walk_expr_mut(&mut x.value, f);
            }
        }
        Expr::Record(fields) => {
            for (_, x) in fields {
                walk_expr_mut(&mut x.value, f);
            }
        }
        Expr::Index { target, index } => {
            walk_expr_mut(&mut target.value, f);
            walk_expr_mut(&mut index.value, f);
        }
        Expr::MemberAccess { target, .. } => walk_expr_mut(&mut target.value, f),
        Expr::Range { start, end, .. } => {
            walk_expr_mut(&mut start.value, f);
            walk_expr_mut(&mut end.value, f);
        }
        Expr::Spread(x) | Expr::ErrorPropagate(x) | Expr::Await(x) => walk_expr_mut(&mut x.value, f),
        Expr::BcAnnotation { expr, .. } => walk_expr_mut(&mut expr.value, f),
        Expr::MatchExpression { value, arms } => {
            walk_expr_mut(&mut value.value, f);
            for arm in arms {
                walk_block_exprs_mut(&mut arm.body, f);
            }
        }
        Expr::Is { value, .. } => walk_expr_mut(&mut value.value, f),
    }
    f(expr);
}
