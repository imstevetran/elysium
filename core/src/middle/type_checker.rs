use crate::ast::*;
use crate::error::{CompileError, Result, SourceSpan};
use std::collections::{HashMap, HashSet};

/// A value known when compiling, for proving contracts (decision 19).
#[derive(Debug, Clone, PartialEq)]
enum ConstVal {
    Num(f64),
    Str(String),
    Bool(bool),
}

impl ConstVal {
    fn text(&self) -> String {
        match self {
            ConstVal::Num(n) => {
                if n.fract() == 0.0 { format!("{}", *n as i64) } else { n.to_string() }
            }
            ConstVal::Str(s) => format!("\"{}\"", s),
            ConstVal::Bool(b) => b.to_string(),
        }
    }
}

/// Is `v op bound` true? None if the values can't be compared.
fn compare_const(v: &ConstVal, op: BinaryOpKind, bound: &ConstVal) -> Option<bool> {
    use BinaryOpKind::*;
    match (v, bound) {
        (ConstVal::Num(a), ConstVal::Num(b)) => Some(match op {
            Ge => a >= b,
            Gt => a > b,
            Le => a <= b,
            Lt => a < b,
            Eq => a == b,
            Ne => a != b,
            _ => return None,
        }),
        (ConstVal::Str(a), ConstVal::Str(b)) => match op {
            Eq => Some(a == b),
            Ne => Some(a != b),
            _ => None,
        },
        (ConstVal::Bool(a), ConstVal::Bool(b)) => match op {
            Eq => Some(a == b),
            Ne => Some(a != b),
            _ => None,
        },
        _ => None,
    }
}

/// Does knowing `x fop a` prove `x rop b`?
fn fact_implies(fop: BinaryOpKind, a: &ConstVal, rop: BinaryOpKind, b: &ConstVal) -> bool {
    use BinaryOpKind::*;
    if fop == Eq {
        // x == a: the requirement holds if it holds for a.
        return compare_const(a, rop, b) == Some(true);
    }
    let (ConstVal::Num(a), ConstVal::Num(b)) = (a, b) else {
        return fop == rop && a == b;
    };
    match (rop, fop) {
        (Ge, Ge) | (Ge, Gt) => a >= b,
        (Gt, Gt) => a >= b,
        (Gt, Ge) => a > b,
        (Le, Le) | (Le, Lt) => a <= b,
        (Lt, Lt) => a <= b,
        (Lt, Le) => a < b,
        (Ne, Ne) => a == b,
        (Ne, Gt) | (Ne, Ge) => a > b || (fop == Gt && a == b),
        (Ne, Lt) | (Ne, Le) => a < b || (fop == Lt && a == b),
        _ => false,
    }
}

fn flip_op(op: BinaryOpKind) -> BinaryOpKind {
    use BinaryOpKind::*;
    match op {
        Ge => Le,
        Gt => Lt,
        Le => Ge,
        Lt => Gt,
        other => other,
    }
}

fn negate_op(op: BinaryOpKind) -> Option<BinaryOpKind> {
    use BinaryOpKind::*;
    Some(match op {
        Ge => Lt,
        Gt => Le,
        Le => Gt,
        Lt => Ge,
        Eq => Ne,
        Ne => Eq,
        _ => return None,
    })
}

/// How a name was declared, for the immutability check (decision 14).
#[derive(Debug, Clone, Copy, PartialEq)]
enum BindKind {
    Var,
    Let,
    Param,
    LoopVar,
    /// `let x` with no value: may be given its value later, once per block.
    Deferred { loop_depth: u32 },
    /// `only let x`: a value with one owner; using it as a value moves it.
    Only { loop_depth: u32 },
    /// A component's `state`: changed only inside event handlers.
    State,
}

#[path = "views.rs"]
pub mod views;

pub struct TypeChecker {
    /// Whether a value is used (a `Result` that isn't is an error): for the
    /// next block checked, the statement being checked, the expression being
    /// checked, and the arms of the match being checked.
    want_block: bool,
    stmt_want: bool,
    this_expr_want: bool,
    expr_want: bool,
    match_want: bool,
    /// Components, for using them inside views.
    components: HashMap<String, views::ComponentSig>,
    /// The colour roles of the program's `theme` blocks (`primary`, `surface`).
    theme_roles: HashSet<String>,
    /// Inside an event handler, where `state` may change.
    in_handler: bool,
    types: HashMap<String, Type>,
    scopes: Vec<HashMap<String, Type>>,
    /// Parallel to `scopes`: how each name was declared.
    kinds: Vec<HashMap<String, BindKind>>,
    /// Deferred `let`s given a value in each open block.
    block_assigned: Vec<std::collections::HashSet<String>>,
    functions: HashMap<String, FunctionSignature>,
    errors: Vec<CompileError>,
    in_async: bool,
    loop_depth: u32,
    /// Type variable bindings: `subst[id]` is what `Type::Var(id)` stands for.
    subst: Vec<Option<Type>>,
    /// Generic parameters (`<T>`) in scope while resolving type annotations.
    generic_scope: HashMap<String, Type>,
    /// Generic parameters of each generic function, by function name.
    fn_generics: HashMap<String, HashMap<String, Type>>,
    /// The return type `return` statements are checked against (None outside functions and in lambdas).
    expected_return: Option<Type>,
    saw_return: bool,
    current_fn: String,
    /// `let x` declarations with no value and no type, to report if never given one.
    pending_lets: Vec<(String, Type)>,
    /// Enum name -> its variant names, in declaration order.
    enums: HashMap<String, Vec<String>>,
    /// Variant name -> (enum name, field types).
    variants: HashMap<String, (String, Vec<Type>)>,
    /// Functions declared `throws` (decision 16).
    throwing: std::collections::HashSet<String>,
    /// The current function is declared `throws`.
    can_throw: bool,
    /// How many `try` blocks we're inside.
    try_depth: u32,
    /// Inside a lambda: something in it throws and isn't caught there, so
    /// the lambda's type is a throwing function.
    lambda_throws: Option<bool>,
    /// The types a lambda about to be checked gets for its parameters
    /// written without one: a list's element for `xs.map((x) -> ...)`.
    lambda_params: Option<Vec<Type>>,
    /// Names narrowed in a scope (`if x != nil`), with the scope's depth
    /// and the type they were declared with: an assignment may still give
    /// them any value of that type (`x = nil`).
    widened: Vec<(usize, String, Type)>,
    /// The scope holding the current function's parameters, and their names.
    param_scope: Option<usize>,
    fn_params: Vec<String>,
    /// Function -> its parameters it keeps beyond the call (returns, stores,
    /// captures), with how: an `only` value lent to one would have two owners.
    escapes: HashMap<String, HashMap<usize, String>>,
    /// `only` values lent to functions: (function, parameter, value, caller).
    lends: Vec<(String, usize, String, String)>,
    /// `only` values that have been moved, and where to (decision 17).
    moved: HashMap<String, String>,
    /// Moved values already reported, so each is reported once.
    reported_moves: std::collections::HashSet<String>,
    /// While checking a parallel task: the scope depth where the task starts.
    parallel_base: Option<usize>,
    /// Contracts on each function's parameters (decision 19).
    refinements: HashMap<String, Vec<Option<Refinement>>>,
    /// Facts known at this point, like `x >= 0` (from contracts, `if`, `bc`, `only`).
    facts: Vec<(String, BinaryOpKind, ConstVal)>,
    /// Contract checks the compiler couldn't prove; they run when the program runs.
    runtime_checks: Vec<String>,
    /// Parameter names of functions with contracts, for messages.
    param_names: HashMap<String, Vec<String>>,
    /// How many arguments each of the file's own functions takes (one with a
    /// `...rest` parameter takes any number, so it isn't here).
    arity: HashMap<String, usize>,
    /// Where a function's `...rest` parameter is: the arguments from there on
    /// are each one of its items.
    rest_at: HashMap<String, usize>,
    /// The type of each checked expression, by address (see `type_of`).
    expr_types: HashMap<usize, Type>,
    /// Top-level `let`/`var` of each file: name → (type, kind).
    /// Every name a file declares at the top: functions, classes, enums, ...
    top_names: std::collections::HashSet<String>,
    /// Fields of the class whose methods are being checked.
    class_fields: HashMap<String, Type>,
    /// Every class of the program.
    class_infos: HashMap<String, ClassInfo>,
    /// The names files are imported `as`: `lib_Box` is shown `lib.Box`.
    module_aliases: Vec<String>,
    /// The class whose methods are being checked.
    current_class: Option<String>,
    globals: HashMap<String, (Type, BindKind)>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Type {
    Int,
    Float,
    Bool,
    String,
    Char,
    Nil,
    Array(Box<Type>),
    Option(Box<Type>),
    Result(Box<Type>, Box<Type>),
    /// Parameters, result, and whether calling it can throw.
    Function(Vec<Type>, Box<Type>, bool),
    Tuple(Vec<Type>),
    Named(String, Vec<Type>),
    Future(Box<Type>),
    Union(Vec<Type>),
    Record(std::collections::HashMap<String, Type>),
    /// A type variable: a type the checker will work out from how a value is used.
    Var(u32),
    /// Code the checker can't type yet (method calls, class members,
    /// imported or global names). Compatible with anything, for now.
    Unknown,
    /// The type of code that never finishes (`throw`): fits anywhere.
    Never,
    Error,
}

/// What the checker knows about a class.
#[derive(Debug, Clone)]
struct ClassInfo {
    /// name, type, `var`?, private?
    fields: Vec<(String, Type, bool, bool)>,
    /// method name → (signature key in `functions`, private?, getter?)
    methods: HashMap<String, (String, bool, bool)>,
    /// What constructing it takes: `init`'s parameters, or the fields in order.
    init: Vec<Type>,
    /// An interface: only methods, and nothing is made from it.
    interface: bool,
    /// The interfaces a class says it meets.
    implements: Vec<String>,
}

#[derive(Debug, Clone)]
pub struct FunctionSignature {
    pub param_types: Vec<Type>,
    pub return_type: Box<Type>,
    pub is_async: bool,
}

impl TypeChecker {
    pub fn new() -> Self {
        let mut tc = Self {
            want_block: false,
            stmt_want: false,
            this_expr_want: true,
            expr_want: true,
            match_want: true,
            components: HashMap::new(),
            theme_roles: HashSet::new(),
            in_handler: false,
            types: HashMap::new(),
            scopes: vec![HashMap::new()],
            kinds: vec![HashMap::new()],
            block_assigned: Vec::new(),
            functions: HashMap::new(),
            errors: Vec::new(),
            in_async: false,
            loop_depth: 0,
            subst: Vec::new(),
            generic_scope: HashMap::new(),
            fn_generics: HashMap::new(),
            expected_return: None,
            saw_return: false,
            current_fn: String::new(),
            pending_lets: Vec::new(),
            enums: HashMap::new(),
            variants: HashMap::new(),
            throwing: std::collections::HashSet::new(),
            can_throw: false,
            try_depth: 0,
            lambda_throws: None,
            lambda_params: None,
            widened: Vec::new(),
            param_scope: None,
            fn_params: Vec::new(),
            escapes: HashMap::new(),
            lends: Vec::new(),
            moved: HashMap::new(),
            reported_moves: std::collections::HashSet::new(),
            parallel_base: None,
            refinements: HashMap::new(),
            facts: Vec::new(),
            runtime_checks: Vec::new(),
            param_names: HashMap::new(),
            arity: HashMap::new(),
            rest_at: HashMap::new(),
            expr_types: HashMap::new(),
            globals: HashMap::new(),
            top_names: std::collections::HashSet::new(),
            class_fields: HashMap::new(),
            class_infos: HashMap::new(),
            module_aliases: Vec::new(),
            current_class: None,
        };
        tc.register_builtins();
        tc
    }

    fn register_builtins(&mut self) {
        self.types.insert("Int".into(), Type::Int);
        self.types.insert("Float".into(), Type::Float);
        self.types.insert("Bool".into(), Type::Bool);
        self.types.insert("String".into(), Type::String);
        self.types.insert("Char".into(), Type::Char);
        self.types.insert("Nil".into(), Type::Nil);
        // Also register lowercase aliases for JS/TS compatibility
        self.types.insert("string".into(), Type::String);
        self.types.insert("number".into(), Type::Int);
        self.types.insert("boolean".into(), Type::Bool);
        self.types.insert("never".into(), Type::Nil);
        self.types.insert("void".into(), Type::Nil);
        // exception / unique — lowercase type names
        self.types.insert("exception".into(), Type::Named("exception".into(), vec![]));
        self.types.insert("unique".into(), Type::Named("unique".into(), vec![]));
        // Legacy PascalCase aliases for backward compat with ported code
        self.types.insert("Exception".into(), Type::Named("exception".into(), vec![]));
        self.types.insert("Unique".into(), Type::Named("unique".into(), vec![]));

        // __unique_create for creating Unique values (like JS Symbol)
        self.functions.insert(
            "__unique_create".to_string(),
            FunctionSignature {
                param_types: vec![Type::String],
                return_type: Box::new(Type::Named("unique".into(), vec![])),
                is_async: false,
            },
        );
        // overload: __unique_create() with no args (defaults to empty string)
        self.functions.insert(
            "__unique_create_nil".to_string(),
            FunctionSignature {
                param_types: vec![],
                return_type: Box::new(Type::Named("unique".into(), vec![])),
                is_async: false,
            },
        );

        self.functions.insert(
            "print".into(),
            FunctionSignature {
                param_types: vec![Type::Unknown],
                return_type: Box::new(Type::Nil),
                is_async: false,
            },
        );
        // console.* builtins (desugared from console.debug/warn/info/log/error)
        // and bare print (desugared to __console_print)
        for name in &[
            "__console_debug",
            "__console_info",
            "__console_warn",
            "__console_error",
            "__console_log",
            "__console_print",
        ] {
            self.functions.insert(
                name.to_string(),
                FunctionSignature {
                    param_types: vec![Type::Unknown],
                    return_type: Box::new(Type::Nil),
                    is_async: false,
                },
            );
        }
        // fs.* builtins (desugared from fs.readFile/writeFile/exists/...)
        {
            let void_sigs: &[(&str, Vec<Type>)] = &[
                ("__fs_writeFile", vec![Type::String, Type::String]),
                ("__fs_appendFile", vec![Type::String, Type::String]),
                ("__fs_removeFile", vec![Type::String]),
                ("__fs_createDir", vec![Type::String]),
                ("__fs_removeDir", vec![Type::String]),
                ("__fs_copyFile", vec![Type::String, Type::String]),
                ("__fs_rename", vec![Type::String, Type::String]),
            ];
            for (name, param_types) in void_sigs {
                self.functions.insert(
                    name.to_string(),
                    FunctionSignature {
                        param_types: param_types.clone(),
                        return_type: Box::new(Type::Nil),
                        is_async: false,
                    },
                );
            }
            let string_sigs: &[(&str, Vec<Type>)] = &[
                ("__fs_readFile", vec![Type::String]),
                ("__fs_readFileSync", vec![Type::String]),
            ];
            for (name, param_types) in string_sigs {
                self.functions.insert(
                    name.to_string(),
                    FunctionSignature {
                        param_types: param_types.clone(),
                        return_type: Box::new(Type::String),
                        is_async: false,
                    },
                );
            }
            let bool_sigs: &[(&str, Vec<Type>)] = &[
                ("__fs_exists", vec![Type::String]),
                ("__fs_isFile", vec![Type::String]),
                ("__fs_isDir", vec![Type::String]),
            ];
            for (name, param_types) in bool_sigs {
                self.functions.insert(
                    name.to_string(),
                    FunctionSignature {
                        param_types: param_types.clone(),
                        return_type: Box::new(Type::Bool),
                        is_async: false,
                    },
                );
            }
        }
        // transport.* builtins (HTTP, WebSocket, MQTT)
        {
            let http_sigs: &[(&str, Vec<Type>, Type)] = &[
                ("__transport_get", vec![Type::String], Type::String),
                ("__transport_post", vec![Type::String, Type::String], Type::String),
                ("__transport_put", vec![Type::String, Type::String], Type::String),
                ("__transport_delete", vec![Type::String], Type::String),
            ];
            for (name, param_types, ret_ty) in http_sigs {
                self.functions.insert(
                    name.to_string(),
                    FunctionSignature {
                        param_types: param_types.clone(),
                        return_type: Box::new(ret_ty.clone()),
                        is_async: false,
                    },
                );
            }
            let ws_sigs: &[(&str, Vec<Type>, Type)] = &[
                ("__transport_wsConnect", vec![Type::String], Type::String),
                ("__transport_wsSend", vec![Type::String, Type::String], Type::Nil),
                ("__transport_wsClose", vec![Type::String], Type::Nil),
            ];
            for (name, param_types, ret_ty) in ws_sigs {
                self.functions.insert(
                    name.to_string(),
                    FunctionSignature {
                        param_types: param_types.clone(),
                        return_type: Box::new(ret_ty.clone()),
                        is_async: false,
                    },
                );
            }
            let mqtt_sigs: &[(&str, Vec<Type>, Type)] = &[
                ("__transport_mqttConnect", vec![Type::String, Type::String], Type::String),
                ("__transport_mqttPublish", vec![Type::String, Type::String], Type::Nil),
                ("__transport_mqttSubscribe", vec![Type::String], Type::Nil),
                ("__transport_mqttDisconnect", vec![], Type::Nil),
            ];
            for (name, param_types, ret_ty) in mqtt_sigs {
                self.functions.insert(
                    name.to_string(),
                    FunctionSignature {
                        param_types: param_types.clone(),
                        return_type: Box::new(ret_ty.clone()),
                        is_async: false,
                    },
                );
            }
        }
        // string.* builtins (desugared from string.length(x) or x.length())
        // First arg is always the string receiver.
        {
            // String → Int
            let int_sigs: &[(&str, Vec<Type>)] = &[
                ("__string_length", vec![Type::String]),
                ("__string_charCodeAt", vec![Type::String, Type::Int]),
                ("__string_indexOf", vec![Type::String, Type::String]),
                ("__string_lastIndexOf", vec![Type::String, Type::String]),
                ("__string_search", vec![Type::String, Type::String]),
            ];
            for (name, param_types) in int_sigs {
                self.functions.insert(
                    name.to_string(),
                    FunctionSignature {
                        param_types: param_types.clone(),
                        return_type: Box::new(Type::Int),
                        is_async: false,
                    },
                );
            }
            // String → Bool
            let bool_sigs: &[(&str, Vec<Type>)] = &[
                ("__string_isEmpty", vec![Type::String]),
                ("__string_startsWith", vec![Type::String, Type::String]),
                ("__string_endsWith", vec![Type::String, Type::String]),
                ("__string_contains", vec![Type::String, Type::String]),
                ("__string_includes", vec![Type::String, Type::String]),
            ];
            for (name, param_types) in bool_sigs {
                self.functions.insert(
                    name.to_string(),
                    FunctionSignature {
                        param_types: param_types.clone(),
                        return_type: Box::new(Type::Bool),
                        is_async: false,
                    },
                );
            }
            // String → String (including crypto: sha256, md5, base64, hex)
            let string_sigs: &[(&str, Vec<Type>)] = &[
                ("__string_toUpper", vec![Type::String]),
                ("__string_toLower", vec![Type::String]),
                ("__string_trim", vec![Type::String]),
                ("__string_trimStart", vec![Type::String]),
                ("__string_trimEnd", vec![Type::String]),
                ("__string_toString", vec![Type::String]),
                ("__string_charAt", vec![Type::String, Type::Int]),
                ("__string_slice", vec![Type::String, Type::Int, Type::Int]),
                ("__string_substring", vec![Type::String, Type::Int, Type::Int]),
                ("__string_replace", vec![Type::String, Type::String, Type::String]),
                ("__string_concat", vec![Type::String, Type::String]),
                ("__string_padStart", vec![Type::String, Type::Int, Type::String]),
                ("__string_padEnd", vec![Type::String, Type::Int, Type::String]),
                ("__string_repeat", vec![Type::String, Type::Int]),
                ("__string_split", vec![Type::String, Type::String]),
                ("__string_match", vec![Type::String, Type::String]),
                // crypto: (String) → String (input → hash/encoded)
                ("__string_sha256", vec![Type::String]),
                ("__string_md5", vec![Type::String]),
                ("__string_base64Encode", vec![Type::String]),
                ("__string_base64Decode", vec![Type::String]),
                ("__string_hexEncode", vec![Type::String]),
                ("__string_hexDecode", vec![Type::String]),
            ];
            for (name, param_types) in string_sigs {
                self.functions.insert(
                    name.to_string(),
                    FunctionSignature {
                        param_types: param_types.clone(),
                        return_type: Box::new(Type::String),
                        is_async: false,
                    },
                );
            }
            // (String, String) → String (crypto: hmac with key)
            self.functions.insert(
                "__string_hmac".to_string(),
                FunctionSignature {
                    param_types: vec![Type::String, Type::String],
                    return_type: Box::new(Type::String),
                    is_async: false,
                },
            );
            // () → String
            self.functions.insert(
                "__string_uuid".to_string(),
                FunctionSignature {
                    param_types: vec![],
                    return_type: Box::new(Type::String),
                    is_async: false,
                },
            );
        }
        // regex.* builtins (desugared from regex.test/match/search/replace/split)
        {
            // (String, String) → Bool
            let bool_sigs: &[(&str, Vec<Type>)] = &[
                ("__regex_test", vec![Type::String, Type::String]),
            ];
            for (name, param_types) in bool_sigs {
                self.functions.insert(
                    name.to_string(),
                    FunctionSignature {
                        param_types: param_types.clone(),
                        return_type: Box::new(Type::Bool),
                        is_async: false,
                    },
                );
            }
            // (String, String) → Int
            let int_sigs: &[(&str, Vec<Type>)] = &[
                ("__regex_search", vec![Type::String, Type::String]),
            ];
            for (name, param_types) in int_sigs {
                self.functions.insert(
                    name.to_string(),
                    FunctionSignature {
                        param_types: param_types.clone(),
                        return_type: Box::new(Type::Int),
                        is_async: false,
                    },
                );
            }
            // (String, String) → String or (String, String, String) → String
            let string_sigs: &[(&str, Vec<Type>)] = &[
                ("__regex_match", vec![Type::String, Type::String]),
                ("__regex_replace", vec![Type::String, Type::String, Type::String]),
                ("__regex_split", vec![Type::String, Type::String]),
            ];
            for (name, param_types) in string_sigs {
                self.functions.insert(
                    name.to_string(),
                    FunctionSignature {
                        param_types: param_types.clone(),
                        return_type: Box::new(Type::String),
                        is_async: false,
                    },
                );
            }
        }
        // datetime.* builtins (unix timestamp as universal bridge)
        {
            // () → Int
            self.functions.insert(
                "__datetime_now".to_string(),
                FunctionSignature {
                    param_types: vec![],
                    return_type: Box::new(Type::Int),
                    is_async: false,
                },
            );
            // (Int, String) → String
            let fmt_sigs: &[(&str, Vec<Type>)] = &[
                ("__datetime_fromTimestamp", vec![Type::Int]),
                ("__datetime_format", vec![Type::Int, Type::String]),
            ];
            for (name, param_types) in fmt_sigs {
                self.functions.insert(
                    name.to_string(),
                    FunctionSignature {
                        param_types: param_types.clone(),
                        return_type: Box::new(Type::String),
                        is_async: false,
                    },
                );
            }
            // (String) → String
            self.functions.insert(
                "__datetime_parse".to_string(),
                FunctionSignature {
                    param_types: vec![Type::String],
                    return_type: Box::new(Type::String),
                    is_async: false,
                },
            );
            // (Int) → Int — component extraction
            let comp_sigs: &[&str] = &[
                "__datetime_year",
                "__datetime_month",
                "__datetime_day",
                "__datetime_hour",
                "__datetime_minute",
                "__datetime_second",
                "__datetime_weekday",
            ];
            for name in comp_sigs {
                self.functions.insert(
                    name.to_string(),
                    FunctionSignature {
                        param_types: vec![Type::Int],
                        return_type: Box::new(Type::Int),
                        is_async: false,
                    },
                );
            }
            // (Int, Int) → Int — arithmetic
            let arith_sigs: &[&str] = &[
                "__datetime_addDays",
                "__datetime_addHours",
                "__datetime_diffSeconds",
            ];
            for name in arith_sigs {
                self.functions.insert(
                    name.to_string(),
                    FunctionSignature {
                        param_types: vec![Type::Int, Type::Int],
                        return_type: Box::new(Type::Int),
                        is_async: false,
                    },
                );
            }
        }
        // auth.* builtins (Session, JWT, Passkey, OAuth2, Authorization, Multi-tenant)
        {
            // Most auth functions take String params and return String (JSON-encoded)
            let string_sigs: &[(&str, Vec<Type>)] = &[
                ("__auth_jwtSign", vec![Type::String, Type::String]),
                ("__auth_jwtVerify", vec![Type::String]),
                ("__auth_jwtDecode", vec![Type::String]),
                ("__auth_createSession", vec![Type::String, Type::String]),
                ("__auth_getSession", vec![Type::String]),
                ("__auth_hashPassword", vec![Type::String]),
                ("__auth_verifyPassword", vec![Type::String, Type::String]),
                ("__auth_checkPermission", vec![Type::String, Type::String]),
                ("__auth_hasRole", vec![Type::String, Type::String]),
                ("__auth_hasScope", vec![Type::String, Type::String]),
                ("__auth_oauth2Authorize", vec![Type::String, Type::String, Type::String]),
                ("__auth_oauth2Token", vec![Type::String, Type::String, Type::String]),
                ("__auth_oauth2Refresh", vec![Type::String, Type::String]),
                ("__auth_passkeyRegister", vec![Type::String, Type::String]),
                ("__auth_passkeyAuthenticate", vec![Type::String]),
                ("__auth_tenantContext", vec![Type::String]),
                ("__auth_getTenant", vec![]),
                ("__auth_listTenants", vec![]),
                ("__auth_createTenant", vec![Type::String, Type::String]),
                ("__auth_grantRole", vec![Type::String, Type::String]),
                ("__auth_grantPermission", vec![Type::String, Type::String]),
                ("__auth_revokeRole", vec![Type::String, Type::String]),
                ("__auth_revokePermission", vec![Type::String, Type::String]),
                ("__auth_generateApiKey", vec![Type::String]),
                ("__auth_validateApiKey", vec![Type::String]),
                ("__auth_checkAccess", vec![Type::String, Type::String, Type::String]),
                ("__auth_setRoles", vec![Type::String, Type::String]),
                ("__auth_setPermissions", vec![Type::String, Type::String]),
            ];
            for (name, param_types) in string_sigs {
                self.functions.insert(
                    name.to_string(),
                    FunctionSignature {
                        param_types: param_types.clone(),
                        return_type: Box::new(Type::String),
                        is_async: false,
                    },
                );
            }
            // destroySession: (String) → Nil
            self.functions.insert(
                "__auth_destroySession".to_string(),
                FunctionSignature {
                    param_types: vec![Type::String],
                    return_type: Box::new(Type::Nil),
                    is_async: false,
                },
            );
        }
        // worker.* builtins
        {
            let string_sigs: &[(&str, Vec<Type>)] = &[
                ("__worker_create", vec![Type::String]),
                ("__worker_send", vec![Type::String, Type::String]),
                ("__worker_post", vec![Type::String, Type::String]),
                ("__worker_receive", vec![Type::String]),
                ("__worker_wait", vec![Type::String]),
                ("__worker_terminate", vec![Type::String]),
                ("__worker_isRunning", vec![Type::String]),
                ("__worker_activeCount", vec![]),
                ("__worker_terminateAll", vec![]),
            ];
            for (name, param_types) in string_sigs {
                self.functions.insert(
                    name.to_string(),
                    FunctionSignature {
                        param_types: param_types.clone(),
                        return_type: Box::new(Type::String),
                        is_async: false,
                    },
                );
            }
        }
        // dict.* builtins (mutable key-value dictionary)
        {
            let string_sigs: &[(&str, Vec<Type>)] = &[
                ("__dict_create", vec![]),
                ("__dict_set", vec![Type::String, Type::String, Type::String]),
                ("__dict_get", vec![Type::String, Type::String]),
                ("__dict_has", vec![Type::String, Type::String]),
                ("__dict_delete", vec![Type::String, Type::String]),
                ("__dict_keys", vec![Type::String]),
                ("__dict_length", vec![Type::String]),
                ("__dict_clear", vec![Type::String]),
            ];
            for (name, param_types) in string_sigs {
                self.functions.insert(
                    name.to_string(),
                    FunctionSignature {
                        param_types: param_types.clone(),
                        return_type: Box::new(Type::String),
                        is_async: false,
                    },
                );
            }
        }
        // ok(value) / err(error) build a Result<T, E>; some(value) an optional.
        {
            let t = self.fresh();
            let e = self.fresh();
            self.functions.insert(
                "ok".to_string(),
                FunctionSignature {
                    param_types: vec![t.clone()],
                    return_type: Box::new(Type::Result(Box::new(t), Box::new(e))),
                    is_async: false,
                },
            );
            let t = self.fresh();
            let e = self.fresh();
            self.functions.insert(
                "err".to_string(),
                FunctionSignature {
                    param_types: vec![e.clone()],
                    return_type: Box::new(Type::Result(Box::new(t), Box::new(e))),
                    is_async: false,
                },
            );
            let t = self.fresh();
            self.functions.insert(
                "some".to_string(),
                FunctionSignature {
                    param_types: vec![t.clone()],
                    return_type: Box::new(Type::Option(Box::new(t))),
                    is_async: false,
                },
            );
        }
        // array.* builtins (for for-loop desugaring: __array_length, __array_get)
        {
            let t = self.fresh();
            self.functions.insert(
                "__array_length".to_string(),
                FunctionSignature {
                    param_types: vec![Type::Array(Box::new(t))],
                    return_type: Box::new(Type::Int),
                    is_async: false,
                },
            );
            let t = self.fresh();
            self.functions.insert(
                "__array_get".to_string(),
                FunctionSignature {
                    param_types: vec![Type::Array(Box::new(t.clone())), Type::Int],
                    return_type: Box::new(t),
                    is_async: false,
                },
            );
        }
        // set.* builtins (mutable string set backed by hash table)
        {
            let string_sigs: &[(&str, Vec<Type>)] = &[
                ("__set_create", vec![]),
                ("__set_add", vec![Type::String, Type::String]),
                ("__set_has", vec![Type::String, Type::String]),
                ("__set_delete", vec![Type::String, Type::String]),
                ("__set_values", vec![Type::String]),
                ("__set_length", vec![Type::String]),
                ("__set_clear", vec![Type::String]),
                ("__set_free", vec![Type::String]),
                ("__set_union", vec![Type::String, Type::String]),
                ("__set_intersection", vec![Type::String, Type::String]),
                ("__set_difference", vec![Type::String, Type::String]),
                ("__set_subset", vec![Type::String, Type::String]),
            ];
            for (name, param_types) in string_sigs {
                self.functions.insert(
                    name.to_string(),
                    FunctionSignature {
                        param_types: param_types.clone(),
                        return_type: Box::new(Type::String),
                        is_async: false,
                    },
                );
            }
        }
        // exception.* builtins (exception.create, .message, .stackTrace)
        {
            self.functions.insert(
                "__exception_create".to_string(),
                FunctionSignature {
                    param_types: vec![Type::String],
                    return_type: Box::new(Type::Named("exception".into(), vec![])),
                    is_async: false,
                },
            );
            self.functions.insert(
                "__exception_message".to_string(),
                FunctionSignature {
                    param_types: vec![Type::Named("exception".into(), vec![])],
                    return_type: Box::new(Type::String),
                    is_async: false,
                },
            );
            self.functions.insert(
                "__exception_stackTrace".to_string(),
                FunctionSignature {
                    param_types: vec![Type::Named("exception".into(), vec![])],
                    return_type: Box::new(Type::String),
                    is_async: false,
                },
            );
            self.functions.insert(
                "__exception_print".to_string(),
                FunctionSignature {
                    param_types: vec![Type::Named("exception".into(), vec![])],
                    return_type: Box::new(Type::Nil),
                    is_async: false,
                },
            );
            self.functions.insert(
                "__exception_free".to_string(),
                FunctionSignature {
                    param_types: vec![Type::Named("Exception".into(), vec![])],
                    return_type: Box::new(Type::Nil),
                    is_async: false,
                },
            );
        }
        // jsobject.* builtins (JavaScript Object.* compatibility)
        {
            let sigs: &[(&str, Vec<Type>)] = &[
                ("__jsobject_keys", vec![Type::String]),
                ("__jsobject_assign", vec![Type::String]),
                ("__jsobject_defineProperty", vec![Type::String, Type::String, Type::String]),
                ("__jsobject_defineProperties", vec![Type::String, Type::String]),
                ("__jsobject_getPrototypeOf", vec![Type::String]),
                ("__jsobject_getOwnPropertyDescriptor", vec![Type::String, Type::String]),
                ("__jsobject_getOwnPropertyNames", vec![Type::String]),
                ("__jsobject_freeze", vec![Type::String]),
                ("__jsobject_is", vec![Type::String, Type::String]),
                ("__jsobject_values", vec![Type::String]),
                ("__jsobject_entries", vec![Type::String]),
                ("__jsobject_isExtensible", vec![Type::String]),
                ("__jsobject_preventExtensions", vec![Type::String]),
                ("__jsobject_hasOwn", vec![Type::String, Type::String]),
            ];
            for (name, params) in sigs {
                self.functions.insert(
                    name.to_string(),
                    FunctionSignature {
                        param_types: params.clone(),
                        return_type: Box::new(Type::String),
                        is_async: false,
                    },
                );
            }
        }
        // jsreflect.* builtins (JavaScript Reflect API compatibility)
        {
            let sigs: &[(&str, Vec<Type>)] = &[
                ("__jsreflect_typeOf", vec![Type::String]),
                ("__jsreflect_properties", vec![Type::String]),
                ("__jsreflect_methods", vec![Type::String]),
                ("__jsreflect_annotations", vec![Type::String]),
                ("__jsreflect_docs", vec![Type::String]),
                ("__jsreflect_call", vec![Type::String, Type::String, Type::String]),
                ("__jsreflect_create", vec![Type::String, Type::String]),
                ("__jsreflect_construct", vec![Type::String, Type::String, Type::String]),
            ];
            for (name, params) in sigs {
                self.functions.insert(
                    name.to_string(),
                    FunctionSignature {
                        param_types: params.clone(),
                        return_type: Box::new(Type::String),
                        is_async: false,
                    },
                );
            }
        }
        // json.* builtins (JSON parsing and serialization)
        {
            let string_sigs: &[(&str, Vec<Type>)] = &[
                ("__json_parse", vec![Type::String]),
                ("__json_parseInline", vec![Type::String]),
                ("__json_get", vec![Type::String, Type::String]),
                ("__json_stringify", vec![Type::String]),
                ("__json_free", vec![Type::String]),
                ("__json_buildMessage", vec![Type::String, Type::String]),
            ];
            for (name, param_types) in string_sigs {
                self.functions.insert(
                    name.to_string(),
                    FunctionSignature {
                        param_types: param_types.clone(),
                        return_type: Box::new(Type::String),
                        is_async: false,
                    },
                );
            }
            // __json_buildObject is varargs: pairs of (String, String)*
            self.functions.insert(
                "__json_buildObject".to_string(),
                FunctionSignature {
                    param_types: vec![
                        Type::String, Type::String,
                        Type::String, Type::String,
                        Type::String, Type::String,
                        Type::String, Type::String,
                        Type::String, Type::String,
                        Type::String, Type::String,
                        Type::String, Type::String,
                        Type::String, Type::String,
                        Type::String, Type::String,
                        Type::String, Type::String,
                    ],
                    return_type: Box::new(Type::String),
                    is_async: false,
                },
            );
            // __json_buildArray is varargs too
            self.functions.insert(
                "__json_buildArray".to_string(),
                FunctionSignature {
                    param_types: vec![Type::String, Type::String, Type::String, Type::String,
                                      Type::String, Type::String, Type::String, Type::String],
                    return_type: Box::new(Type::String),
                    is_async: false,
                },
            );
        }
        // math.* builtins (extended math operations)
        {
            let unary_sigs: &[&str] = &[
                "sqrt", "abs", "floor", "ceil", "round",
                "sin", "cos", "tan", "log", "log2", "log10", "exp",
            ];
            for name in unary_sigs {
                let fn_name = format!("__math_{}", name);
                self.functions.insert(
                    fn_name,
                    FunctionSignature {
                        param_types: vec![Type::Float],
                        return_type: Box::new(Type::Float),
                        is_async: false,
                    },
                );
            }
            let binary_sigs: &[&str] = &[
                "pow", "max", "min",
            ];
            for name in binary_sigs {
                let fn_name = format!("__math_{}", name);
                self.functions.insert(
                    fn_name,
                    FunctionSignature {
                        param_types: vec![Type::Float, Type::Float],
                        return_type: Box::new(Type::Float),
                        is_async: false,
                    },
                );
            }
            // Array/vector math: all take String (JSON array strings) and return String
            let vec_sigs: &[(&str, Vec<Type>)] = &[
                ("__math_sum", vec![Type::String]),
                ("__math_mean", vec![Type::String]),
                ("__math_dot", vec![Type::String, Type::String]),
                ("__math_cosineSimilarity", vec![Type::String, Type::String]),
                ("__math_euclidean", vec![Type::String, Type::String]),
            ];
            for (name, param_types) in vec_sigs {
                self.functions.insert(
                    name.to_string(),
                    FunctionSignature {
                        param_types: param_types.clone(),
                        return_type: Box::new(Type::String),
                        is_async: false,
                    },
                );
            }
        }
        // env.* builtins (environment variables)
        {
            self.functions.insert(
                "__env_get".to_string(),
                FunctionSignature {
                    param_types: vec![Type::String],
                    return_type: Box::new(Type::String),
                    is_async: false,
                },
            );
            self.functions.insert(
                "__env_set".to_string(),
                FunctionSignature {
                    param_types: vec![Type::String, Type::String],
                    return_type: Box::new(Type::String),
                    is_async: false,
                },
            );
        }
        // http.* builtins (HTTP client with custom headers)
        self.functions.insert(
            "__http_request".to_string(),
            FunctionSignature {
                param_types: vec![Type::String, Type::String, Type::String, Type::String],
                return_type: Box::new(Type::String),
                is_async: false,
            },
        );
        self.functions.insert(
            "__http_requestSync".to_string(),
            FunctionSignature {
                param_types: vec![Type::String, Type::String, Type::String, Type::String],
                return_type: Box::new(Type::String),
                is_async: false,
            },
        );
        // __is_instanceof for runtime type checking (desugared from `is` operator)
        self.functions.insert(
            "__is_instanceof".to_string(),
            FunctionSignature {
                param_types: vec![Type::Unknown, Type::String],
                return_type: Box::new(Type::Bool),
                is_async: false,
            },
        );
        self.functions.insert(
            "sum".into(),
            FunctionSignature {
                param_types: vec![Type::Array(Box::new(Type::Float))],
                return_type: Box::new(Type::Float),
                is_async: false,
            },
        );
        self.functions.insert(
            "min".into(),
            FunctionSignature {
                param_types: vec![Type::Float, Type::Float],
                return_type: Box::new(Type::Float),
                is_async: false,
            },
        );
        self.functions.insert(
            "max".into(),
            FunctionSignature {
                param_types: vec![Type::Float, Type::Float],
                return_type: Box::new(Type::Float),
                is_async: false,
            },
        );
    }

    /// Contract checks the compiler couldn't prove, as plain sentences.
    pub fn runtime_checks(&self) -> &[String] {
        &self.runtime_checks
    }

    pub fn check_program(&mut self, program: &Program) -> Result<()> {
        // A theme block is a function `theme_light` (or `theme_dark`) giving a record.
        self.theme_roles = program
            .items
            .iter()
            .filter_map(|i| match &i.value {
                Item::Function(f) if f.name == "theme_light" || f.name == "theme_dark" => Some(f),
                _ => None,
            })
            .flat_map(|f| f.body.statements.iter())
            .filter_map(|st| match &st.value {
                Stmt::Expr(e) => match &e.value {
                    Expr::Record(fields) => Some(fields.iter().map(|(k, _)| k.clone()).collect::<Vec<_>>()),
                    _ => None,
                },
                Stmt::Return(Some(e)) => match &e.value {
                    Expr::Record(fields) => Some(fields.iter().map(|(k, _)| k.clone()).collect::<Vec<_>>()),
                    _ => None,
                },
                _ => None,
            })
            .flatten()
            .collect();
        self.module_aliases = program.items.iter().filter_map(|i| match &i.value {
            Item::Import(_, Some(a)) => Some(a.clone()),
            _ => None,
        }).collect();
        // Contracts on parameters, including ones from type aliases.
        let aliases = crate::driver::desugar::alias_refinements(program);
        for item in &program.items {
            let mut add = |f: &Function| {
                let rs: Vec<Option<Refinement>> = f
                    .params
                    .iter()
                    .map(|p| crate::driver::desugar::param_refinement(p, &aliases))
                    .collect();
                if rs.iter().any(|r| r.is_some()) {
                    self.refinements.insert(f.name.clone(), rs);
                    self.param_names.insert(f.name.clone(), f.params.iter().map(|p| p.name.clone()).collect());
                }
            };
            if let Item::Function(f) = &item.value {
                match f.params.iter().position(|p| p.is_rest) {
                    Some(i) => {
                        self.rest_at.insert(f.name.clone(), i);
                    }
                    None => {
                        self.arity.insert(f.name.clone(), f.params.len());
                    }
                }
            }
            match &item.value {
                Item::Function(f) => add(f),
                Item::Class(c) => c.methods.iter().for_each(|m| add(m)),
                _ => {}
            }
        }

        for item in &program.items {
            let name = match &item.value {
                Item::Function(f) => Some(f.name.clone()),
                Item::Class(c) => Some(c.name.clone()),
                Item::Enum(e) => Some(e.name.clone()),
                Item::TypeAlias(t) => Some(t.name.clone()),
                Item::Worker(w) => Some(w.name.clone()),
                Item::Component(c) => Some(c.name.clone()),
                Item::Import(_, Some(alias)) => Some(alias.clone()),
                _ => None,
            };
            self.top_names.extend(name);
        }

        let program_functions: std::collections::HashSet<String> = program
            .items
            .iter()
            .filter_map(|i| match &i.value {
                Item::Function(f) => Some(f.name.clone()),
                _ => None,
            })
            .collect();
        // First pass: collect all function signatures (including class methods)
        // and register type alias definitions
        for item in &program.items {
            match &item.value {
                Item::Function(f) => {
                    let sig = self.infer_function_signature(f);
                    self.functions.insert(f.name.clone(), sig);
                    if f.is_throws {
                        self.throwing.insert(f.name.clone());
                    }
                }
                Item::Class(c) => {
                    let fields: Vec<(String, Type, bool, bool)> = c
                        .fields
                        .iter()
                        .map(|f| {
                            let t = f.type_ann.as_ref().map(|t| self.resolve_type_expr(t)).unwrap_or(Type::Unknown);
                            (f.name.clone(), t, f.is_mutable, f.is_private)
                        })
                        .collect();
                    let mut methods = HashMap::new();
                    let mut init = None;
                    for method in &c.methods {
                        let sig = self.infer_function_signature(method);
                        let key = format!("{}.{}", c.name, method.name);
                        if method.name == "init" {
                            init = Some(sig.param_types.clone());
                        }
                        // Inside the class, its methods can be called by bare name.
                        if !program_functions.contains(&method.name) {
                            self.functions.insert(method.name.clone(), sig.clone());
                        }
                        self.functions.insert(key.clone(), sig);
                        if method.is_throws {
                            self.throwing.insert(method.name.clone());
                            self.throwing.insert(key.clone());
                        }
                        methods.insert(method.name.clone(), (key, method.is_private, method.is_getter));
                    }
                    let init = init.unwrap_or_else(|| fields.iter().map(|f| f.1.clone()).collect());
                    self.class_infos.insert(c.name.clone(), ClassInfo { fields, methods, init, interface: false, implements: c.implements.clone() });
                    self.types.insert(c.name.clone(), Type::Named(c.name.clone(), vec![]));
                }
                Item::Interface(i) => {
                    let mut methods = HashMap::new();
                    for method in &i.methods {
                        let key = format!("{}.{}", i.name, method.name);
                        let sig = self.infer_function_signature(method);
                        self.functions.insert(key.clone(), sig);
                        if method.is_throws {
                            self.throwing.insert(key.clone());
                        }
                        methods.insert(method.name.clone(), (key, false, false));
                    }
                    self.class_infos.insert(i.name.clone(), ClassInfo { fields: vec![], methods, init: vec![], interface: true, implements: vec![] });
                    self.types.insert(i.name.clone(), Type::Named(i.name.clone(), vec![]));
                }
                Item::TypeAlias(ta) => {
                    let resolved = self.resolve_type_expr(&ta.type_expr);
                    self.types.insert(ta.name.clone(), resolved);
                }
                Item::Enum(e) => self.register_enum(e),
                Item::Component(c) => self.register_component(c),
                _ => {}
            }
        }

        // Second pass: check bodies. It runs twice: the first run lets
        // unannotated functions learn their return and parameter types from
        // their bodies (so calls that come before a function's body in the
        // file still see its real types); only the second run's errors count.
        for round in 0..2 {
            for item in &program.items {
                let found = self.errors.len();
                let placed = |e: CompileError| placed(e, &item.span);
                match &item.value {
                    Item::Function(f) => {
                        self.check_func_body(f).map_err(placed)?;
                    }
                    Item::Class(c) => {
                        let fields: HashMap<String, Type> = c
                            .fields
                            .iter()
                            .map(|f| {
                                let t = f.type_ann.as_ref().map(|t| self.resolve_type_expr(t)).unwrap_or(Type::Unknown);
                                (f.name.clone(), t)
                            })
                            .collect();
                        self.class_fields = fields;
                        self.current_class = Some(c.name.clone());
                        for method in &c.methods {
                            self.check_func_body(method).map_err(placed)?;
                        }
                        self.current_class = None;
                        self.class_fields.clear();
                    }
                    Item::Component(c) => self.check_component(c),
                    // Each test is checked like a function; a throw in a test
                    // fails that test, so tests may throw.
                    Item::Spec(spec) => {
                        for feat in &spec.feats {
                            let f = Function {
                                name: format!("test '{}'", feat.name),
                                params: vec![],
                                return_type: None,
                                body: Block { statements: vec![] },
                                // A test may `await` an async func.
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
                                is_throws: true,
                                platform: Platform::Common,
                                needs: Vec::new(),
                            };
                            self.check_func_body_in(&f, &feat.body).map_err(placed)?;
                        }
                    }
                    _ => {}
                }
                self.place(found, &item.span);
            }
            if round == 0 {
                self.errors.clear();
                self.runtime_checks.clear();
            }
        }

        // Each class has what the interfaces it names promise.
        for item in &program.items {
            if let Item::Class(c) = &item.value {
                let found = self.errors.len();
                self.check_implements(c);
                self.place(found, &item.span);
            }
        }

        // An `only` value lent to a function that keeps that parameter.
        for (f, i, value, caller) in std::mem::take(&mut self.lends) {
            if let Some(how) = self.escapes.get(&f).and_then(|m| m.get(&i)) {
                self.errors.push(CompileError::new(format!(
                    "`{}` is an `only` value, but '{}' keeps what it's given there (it {}), so `{}` would have two owners in '{}'. Give '{}' a copy, or don't make `{}` `only`",
                    value, f, how, value, caller, f, value
                )));
            }
        }

        self.check_names_once(program);
        self.check_type_names(program);
        if self.errors.is_empty() {
            Ok(())
        } else {
            // Each mistake once, in the order found.
            let mut seen = std::collections::HashSet::new();
            self.errors.retain(|e| seen.insert(e.message.clone()));
            Err(self.errors[0].clone())
        }
    }

    /// Every error from the last `check_program`, not just the first.
    /// A top-level function's parameter and result types, as worked out.
    pub fn signature_of(&self, name: &str) -> Option<(Vec<Type>, Type)> {
        let sig = self.functions.get(name)?;
        Some((sig.param_types.iter().map(|t| self.resolve(t)).collect(), self.resolve(&sig.return_type)))
    }

    pub fn errors(&self) -> &[CompileError] {
        &self.errors
    }

    fn check_func_body(&mut self, f: &Function) -> Result<()> {
        self.check_func_body_in(f, &f.body)
    }

    /// Check a function whose body is `body` (a spec's test checks its own
    /// block, so the types found are kept for the very expressions the
    /// backends write: `1.0 / 60.0` in a test is a Float division).
    fn check_func_body_in(&mut self, f: &Function, body: &Block) -> Result<()> {
        // Skip stub functions — no body to type-check
        if f.stub_envs.is_some() {
            return Ok(());
        }
        let prev_async = self.in_async;
        let prev_generics = std::mem::take(&mut self.generic_scope);
        let prev_expected = self.expected_return.take();
        let prev_saw_return = self.saw_return;
        let prev_fn = std::mem::replace(&mut self.current_fn, f.name.clone());
        let prev_pending = std::mem::take(&mut self.pending_lets);

        let prev_can_throw = std::mem::replace(&mut self.can_throw, f.is_throws);
        let prev_try_depth = std::mem::replace(&mut self.try_depth, 0);
        let prev_moved = std::mem::take(&mut self.moved);
        let prev_reported = std::mem::take(&mut self.reported_moves);
        let prev_parallel = self.parallel_base.take();
        self.in_async = f.is_async;
        self.generic_scope = self.fn_generics.get(&f.name).cloned().unwrap_or_default();

        // Share the signature's types with the body, so what the body learns
        // about an unannotated parameter or return type is what callers see.
        // (Methods with the same name in different classes share one entry in
        // `functions`; fall back to fresh types when the shapes don't match.)
        let key = match &self.current_class {
            Some(c) => format!("{}.{}", c, f.name),
            None => f.name.clone(),
        };
        let sig = self
            .functions
            .get(&key)
            .filter(|s| s.param_types.len() == f.params.len())
            .cloned();
        let (param_types, ret_ty) = match sig {
            Some(s) => (s.param_types, *s.return_type),
            None => {
                let s = self.infer_function_signature(f);
                (s.param_types, *s.return_type)
            }
        };

        self.push_scope();
        for (param, ty) in f.params.iter().zip(param_types) {
            self.declare(&param.name, ty, BindKind::Param);
        }
        // Which parameters escape is tracked for plain functions (the ones an
        // `only` value can be lent to by name).
        let prev_param_scope = std::mem::replace(
            &mut self.param_scope,
            if self.current_class.is_none() { Some(self.kinds.len() - 1) } else { None },
        );
        let prev_fn_params = std::mem::replace(&mut self.fn_params, f.params.iter().map(|p| p.name.clone()).collect());

        self.expected_return = Some(ret_ty.clone());
        self.saw_return = false;

        // A function's own contracts are facts inside its body.
        let prev_facts = std::mem::take(&mut self.facts);
        if let Some(rs) = self.refinements.get(&f.name).cloned() {
            for (p, r) in f.params.iter().zip(rs.iter()) {
                if let Some(r) = r {
                    for (op, bound) in self.refinement_requirements(r) {
                        self.facts.push((p.name.clone(), op, bound));
                    }
                }
            }
        }

        // A function's last value is what it gives back; nothing takes
        // `main`'s (or a file's top level), so a Result there is lost.
        self.want_block = !crate::frontend::ast::is_module_main(&f.name);
        let inferred_ret = self.check_block(&body).unwrap_or(Type::Nil);
        // A parameter that's the function's last value is given back.
        if let Some(Stmt::Expr(e)) = body.statements.last().map(|s| &s.value) {
            if let Expr::Identifier(name) = &e.value {
                let name = name.clone();
                self.note_escape(&name, "gives it back");
            }
        }
        self.param_scope = prev_param_scope;
        self.fn_params = prev_fn_params;
        if crate::frontend::ast::is_module_main(&f.name) {
            self.collect_globals(&body);
        }

        // A function that says it gives back a value can't reach its end
        // without one: every target would give back nil instead.
        let gives_value = f.return_type.as_ref().is_some_and(|t| {
            let t = self.resolve_type_expr(t);
            !matches!(self.shallow(&t), Type::Nil | Type::Option(_) | Type::Unknown | Type::Never | Type::Error)
        });
        let falls_off = gives_value && !f.is_async && f.stub_envs.is_none() && f.platform != Platform::Expect && !body.statements.is_empty() && !block_ends(&body);
        if falls_off {
            let annotated_t = self.resolve_type_expr(f.return_type.as_ref().unwrap());
            let at = body.statements.last().map(|s| s.span.clone());
            let message = format!(
                "'{}' gives back {}, but it can reach its end without giving one (nil instead): end every way through with a value, or `return`",
                f.name,
                self.type_display(&annotated_t)
            );
            self.errors.push(match at {
                Some(span) => CompileError::with_span(message, span),
                None => CompileError::new(message),
            });
        } else if let Some(ret_type_expr) = f.return_type.as_ref().filter(|_| !ends_in_endless_loop(&body)) {
            // Validate the annotation against the block's final value.
            if let Err(msg) = self.unify(&inferred_ret, ret_type_expr) {
                let annotated_t = self.resolve_type_expr(ret_type_expr);
                let why = if matches!(self.shallow(&inferred_ret), Type::Option(_)) { format!(" ({})", msg) } else { String::new() };
                self.errors.push(CompileError::new(format!(
                    "return type mismatch in '{}': expected {}, got {}{}",
                    f.name,
                    self.type_display(&annotated_t),
                    self.type_display(&inferred_ret),
                    why
                )));
            }
        } else if !self.saw_return {
            // No annotation and no `return`: the function returns its last value.
            let _ = self.check_type_equality(&inferred_ret, &ret_ty);
        }

        self.report_pending_lets();
        self.facts = prev_facts;

        self.pop_scope();
        self.can_throw = prev_can_throw;
        self.try_depth = prev_try_depth;
        self.moved = prev_moved;
        self.reported_moves = prev_reported;
        self.parallel_base = prev_parallel;
        self.in_async = prev_async;
        self.generic_scope = prev_generics;
        self.expected_return = prev_expected;
        self.saw_return = prev_saw_return;
        self.current_fn = prev_fn;
        self.pending_lets = prev_pending;
        Ok(())
    }

    /// `let x` with no value and no type, never given a value: the compiler
    /// can't know what it holds.
    fn report_pending_lets(&mut self) {
        let pending = std::mem::take(&mut self.pending_lets);
        for (name, ty) in pending {
            if name.starts_with('_') {
                continue;
            }
            if let Type::Var(_) = self.shallow(&ty) {
                self.errors.push(CompileError::new(format!(
                    "can't work out the type of `{}` in '{}': give it a value or a type, for example `let {}: Int`",
                    name, self.current_fn, name
                )));
            }
        }
    }

    fn infer_function_signature(&mut self, f: &Function) -> FunctionSignature {
        // Generic parameters (`func f<T>`) become type variables. Calls
        // instantiate them afresh, so each call can use its own type.
        let mut generics = HashMap::new();
        for tp in &f.type_params {
            let v = self.fresh();
            generics.insert(tp.clone(), v);
        }
        let prev = std::mem::replace(&mut self.generic_scope, generics.clone());

        let mut param_types = Vec::new();
        for p in &f.params {
            let t = match &p.type_ann {
                Some(t) => self.resolve_type_expr(t),
                None => self.fresh(),
            };
            param_types.push(t);
        }
        let return_type = match &f.return_type {
            Some(t) => Box::new(self.resolve_type_expr(t)),
            None => Box::new(self.fresh()),
        };

        self.generic_scope = prev;
        if !generics.is_empty() {
            self.fn_generics.insert(f.name.clone(), generics);
        }
        FunctionSignature {
            param_types,
            return_type,
            is_async: f.is_async,
        }
    }

    // ----- Type variables -----

    fn fresh(&mut self) -> Type {
        let id = self.subst.len() as u32;
        self.subst.push(None);
        Type::Var(id)
    }

    /// Follow variable bindings at the top level only.
    fn shallow(&self, t: &Type) -> Type {
        let mut t = t.clone();
        while let Type::Var(id) = t {
            match &self.subst[id as usize] {
                Some(bound) => t = bound.clone(),
                None => return Type::Var(id),
            }
        }
        t
    }

    /// Replace every bound variable, all the way down.
    pub(crate) fn resolve(&self, t: &Type) -> Type {
        match self.shallow(t) {
            Type::Array(i) => Type::Array(Box::new(self.resolve(&i))),
            Type::Option(i) => Type::Option(Box::new(self.resolve(&i))),
            Type::Future(i) => Type::Future(Box::new(self.resolve(&i))),
            Type::Result(o, e) => Type::Result(Box::new(self.resolve(&o)), Box::new(self.resolve(&e))),
            Type::Function(ps, r, t) => Type::Function(
                ps.iter().map(|p| self.resolve(p)).collect(),
                Box::new(self.resolve(&r)),
                t,
            ),
            Type::Tuple(ts) => Type::Tuple(ts.iter().map(|t| self.resolve(t)).collect()),
            Type::Union(ts) => Type::Union(ts.iter().map(|t| self.resolve(t)).collect()),
            Type::Named(n, ps) => Type::Named(n, ps.iter().map(|p| self.resolve(p)).collect()),
            Type::Record(fs) => Type::Record(fs.iter().map(|(k, v)| (k.clone(), self.resolve(v))).collect()),
            other => other,
        }
    }

    fn occurs(&self, id: u32, t: &Type) -> bool {
        match self.shallow(t) {
            Type::Var(other) => other == id,
            Type::Array(i) | Type::Option(i) | Type::Future(i) => self.occurs(id, &i),
            Type::Result(o, e) => self.occurs(id, &o) || self.occurs(id, &e),
            Type::Function(ps, r, _) => ps.iter().any(|p| self.occurs(id, p)) || self.occurs(id, &r),
            Type::Tuple(ts) | Type::Union(ts) | Type::Named(_, ts) => ts.iter().any(|t| self.occurs(id, t)),
            Type::Record(fs) => fs.values().any(|t| self.occurs(id, t)),
            _ => false,
        }
    }

    fn bind(&mut self, id: u32, t: &Type) -> std::result::Result<(), String> {
        if let Type::Var(other) = self.shallow(t) {
            if other == id {
                return Ok(());
            }
        }
        if self.occurs(id, t) {
            return Err(format!("a type can't contain itself ({})", self.type_display(t)));
        }
        self.subst[id as usize] = Some(t.clone());
        Ok(())
    }

    /// Copy a signature's type, giving each still-unbound variable a new
    /// variable. This is what lets a generic or unannotated function be
    /// called with different types at different call sites.
    fn instantiate(&mut self, t: &Type, map: &mut HashMap<u32, Type>) -> Type {
        match self.shallow(t) {
            Type::Var(id) => {
                if let Some(v) = map.get(&id) {
                    return v.clone();
                }
                let v = self.fresh();
                map.insert(id, v.clone());
                v
            }
            Type::Array(i) => Type::Array(Box::new(self.instantiate(&i, map))),
            Type::Option(i) => Type::Option(Box::new(self.instantiate(&i, map))),
            Type::Future(i) => Type::Future(Box::new(self.instantiate(&i, map))),
            Type::Result(o, e) => {
                let o = self.instantiate(&o, map);
                let e = self.instantiate(&e, map);
                Type::Result(Box::new(o), Box::new(e))
            }
            Type::Function(ps, r, t) => {
                let ps = ps.iter().map(|p| self.instantiate(p, map)).collect();
                let r = self.instantiate(&r, map);
                Type::Function(ps, Box::new(r), t)
            }
            Type::Tuple(ts) => Type::Tuple(ts.iter().map(|t| self.instantiate(t, map)).collect()),
            Type::Union(ts) => Type::Union(ts.iter().map(|t| self.instantiate(t, map)).collect()),
            Type::Named(n, ps) => Type::Named(n, ps.iter().map(|p| self.instantiate(p, map)).collect()),
            Type::Record(fs) => {
                let mut out = std::collections::HashMap::new();
                for (k, v) in fs {
                    let v = self.instantiate(&v, map);
                    out.insert(k, v);
                }
                Type::Record(out)
            }
            other => other,
        }
    }

    fn instantiate_sig(&mut self, sig: &FunctionSignature) -> (Vec<Type>, Type) {
        let mut map = HashMap::new();
        let params = sig.param_types.iter().map(|p| self.instantiate(p, &mut map)).collect();
        let ret = self.instantiate(&sig.return_type, &mut map);
        (params, ret)
    }

    /// Try a unification; if it fails, undo any variable bindings it made.
    fn try_unify(&mut self, a: &Type, b: &Type) -> std::result::Result<(), String> {
        let snapshot = self.subst.clone();
        let r = self.check_type_equality(a, b);
        if r.is_err() {
            self.subst = snapshot;
        }
        r
    }

    /// Compute the display representation of a resolved Type for error messages
    fn type_display(&self, t: &Type) -> String {
        match self.shallow(t) {
            Type::Int => "Int".into(),
            Type::Float => "Float".into(),
            Type::Bool => "Bool".into(),
            Type::String => "String".into(),
            Type::Char => "Char".into(),
            Type::Nil => "Nil".into(),
            Type::Array(inner) => format!("[{}]", self.type_display(&inner)),
            Type::Option(inner) => format!("{}?", self.type_display(&inner)),
            Type::Result(ok, err) => format!("Result<{}, {}>", self.type_display(&ok), self.type_display(&err)),
            Type::Function(params, ret, throws) => {
                let p: Vec<String> = params.iter().map(|p| self.type_display(p)).collect();
                format!("({}){} -> {}", p.join(", "), if throws { " throws" } else { "" }, self.type_display(&ret))
            }
            Type::Tuple(ts) => {
                let p: Vec<String> = ts.iter().map(|t| self.type_display(t)).collect();
                format!("({})", p.join(", "))
            }
            Type::Named(name, params) => {
                let name = match self.module_aliases.iter().find(|a| name.starts_with(&format!("{}_", a))) {
                    Some(a) => format!("{}.{}", a, &name[a.len() + 1..]),
                    None => name,
                };
                if params.is_empty() {
                    name
                } else {
                    let p: Vec<String> = params.iter().map(|p| self.type_display(p)).collect();
                    format!("{}<{}>", name, p.join(", "))
                }
            }
            Type::Future(inner) => format!("Future<{}>", self.type_display(&inner)),
            Type::Union(ts) => {
                let p: Vec<String> = ts.iter().map(|t| self.type_display(t)).collect();
                p.join(" | ")
            }
            Type::Record(fields) => {
                let mut p: Vec<String> = fields.iter().map(|(n, t)| format!("{}: {}", n, self.type_display(t))).collect();
                p.sort();
                format!("{{ {} }}", p.join(", "))
            }
            Type::Var(_) => "_".into(),
            Type::Unknown => "Unknown".into(),
            Type::Never => "Never".into(),
            Type::Error => "!error".into(),
        }
    }

    /// Unify a resolved inferred type against a TypeExpr annotation.
    /// Returns Ok(()) if the inferred type is compatible with the annotation.
    fn unify(&mut self, inferred: &Type, annotated: &TypeExpr) -> std::result::Result<(), String> {
        let annotated_t = self.resolve_type_expr(annotated);
        self.check_type_equality(inferred, &annotated_t)
    }

    /// Structural unification (subtype-aware): `a` is the actual type, `b`
    /// the expected one. Unbound type variables are bound. `Unknown` (code the
    /// checker can't type yet) is compatible with anything. Union members are
    /// checked individually. Records support width subtyping.
    fn check_type_equality(&mut self, a: &Type, b: &Type) -> std::result::Result<(), String> {
        let a = self.shallow(a);
        let b = self.shallow(b);

        match (&a, &b) {
            (Type::Var(i), Type::Var(j)) if i == j => return Ok(()),
            (Type::Var(i), _) => return self.bind(*i, &b),
            (_, Type::Var(j)) => return self.bind(*j, &a),
            (Type::Unknown, _) | (_, Type::Unknown) => return Ok(()),
            (Type::Never, _) => return Ok(()),
            (Type::Error, _) | (_, Type::Error) => return Ok(()),
            _ => {}
        }

        match (&a, &b) {
            // Primitives
            (Type::Int, Type::Int)
            | (Type::Float, Type::Float)
            | (Type::Bool, Type::Bool)
            | (Type::String, Type::String)
            | (Type::Char, Type::Char)
            | (Type::Nil, Type::Nil) => Ok(()),

            // Union on both sides: every inferred member must fit the annotation
            (Type::Union(inferred_members), Type::Union(_)) => {
                for m in inferred_members.clone() {
                    self.check_type_equality(&m, &b)?;
                }
                Ok(())
            }

            // Union on annotated side: inferred must be a member
            (_, Type::Union(members)) => {
                for m in members.clone() {
                    if self.try_unify(&a, &m).is_ok() {
                        return Ok(());
                    }
                }
                Err(format!(
                    "type {} is not in union [{}]",
                    self.type_display(&a),
                    members.iter().map(|m| self.type_display(m)).collect::<Vec<_>>().join(", ")
                ))
            }
            // Union on inferred side: at least one member must match (structural)
            (Type::Union(members), _) => {
                for m in members.clone() {
                    if self.try_unify(&m, &b).is_ok() {
                        return Ok(());
                    }
                }
                Err(format!("no variant of union matches {}", self.type_display(&b)))
            }

            // Record: width subtyping — inferred must have at least the annotated fields
            (_, Type::Record(ann_fields)) => {
                if let Type::Record(inferred_fields) = &a {
                    for (name, ann_type) in ann_fields.clone() {
                        match inferred_fields.get(&name).cloned() {
                            Some(inf_type) => {
                                self.check_type_equality(&inf_type, &ann_type)?;
                            }
                            None => {
                                return Err(format!("missing field '{}' in record", name));
                            }
                        }
                    }
                    Ok(())
                } else {
                    Err(format!("expected a record type, got {}", self.type_display(&a)))
                }
            }

            // Option: `nil` and a plain `T` both fit where `T?` is expected
            // (never the other way round: a `T?` must be unwrapped first).
            (Type::Option(a_inner), Type::Option(b_inner)) => self.check_type_equality(a_inner, b_inner),
            (Type::Nil, Type::Option(_)) => Ok(()),
            (_, Type::Option(b_inner)) => {
                let inner = b_inner.clone();
                self.check_type_equality(&a, &inner)
            }
            (Type::Option(_), _) => Err(format!(
                "this may be nil ({}), but {} is expected. Check it for nil first, or give a default",
                self.type_display(&a),
                self.type_display(&b)
            )),
            // Array
            (Type::Array(a_inner), Type::Array(b_inner)) => self.check_type_equality(a_inner, b_inner),
            // Result
            (Type::Result(a_ok, a_err), Type::Result(b_ok, b_err)) => {
                self.check_type_equality(a_ok, b_ok)?;
                self.check_type_equality(a_err, b_err)
            }
            // Function
            (Type::Function(a_params, a_ret, _), Type::Function(b_params, b_ret, _)) => {
                if a_params.len() != b_params.len() {
                    return Err(format!(
                        "parameter count mismatch: {} vs {}",
                        a_params.len(),
                        b_params.len()
                    ));
                }
                for (i, (ap, bp)) in a_params.iter().zip(b_params.iter()).enumerate() {
                    self.check_type_equality(ap, bp).map_err(|e| format!("param {}: {}", i, e))?;
                }
                self.check_type_equality(a_ret, b_ret)
            }
            // Tuple
            (Type::Tuple(a_items), Type::Tuple(b_items)) => {
                if a_items.len() != b_items.len() {
                    return Err(format!(
                        "tuple length mismatch: {} vs {}",
                        a_items.len(),
                        b_items.len()
                    ));
                }
                for (i, (ai, bi)) in a_items.iter().zip(b_items.iter()).enumerate() {
                    self.check_type_equality(ai, bi).map_err(|e| format!("tuple element {}: {}", i, e))?;
                }
                Ok(())
            }
            // Named (typealias / generic)
            // A class where an interface it meets is expected.
            (Type::Named(n1, p1), Type::Named(n2, _)) if p1.is_empty() && n1 != n2 && self.meets(n1, n2) => Ok(()),
            (Type::Named(n1, _), Type::Named(n2, _)) if n1 != n2 && self.class_infos.get(n2).is_some_and(|i| i.interface) && self.class_infos.contains_key(n1) => Err(format!(
                "a {} isn't a {}: a class meets an interface when it says so and has its methods (`class {}: {} {{ ... }}`)",
                n1, n2, n1, n2
            )),
            (Type::Named(n1, p1), Type::Named(n2, p2)) => {
                if n1 != n2 || p1.len() != p2.len() {
                    return Err(format!(
                        "expected type {} got {}",
                        self.type_display(&b),
                        self.type_display(&a)
                    ));
                }
                for (i, (ap, bp)) in p1.iter().zip(p2.iter()).enumerate() {
                    self.check_type_equality(ap, bp).map_err(|e| format!("type param {}: {}", i, e))?;
                }
                Ok(())
            }
            // Future
            (Type::Future(a_inner), Type::Future(b_inner)) => self.check_type_equality(a_inner, b_inner),

            _ => Err(format!(
                "type mismatch: expected {}, got {}",
                self.type_display(&b),
                self.type_display(&a)
            )),
        }
    }

    /// Extract an identifier name from an Expr if it's a simple identifier
    fn identifier_name(&self, expr: &Expr) -> Option<String> {
        match expr {
            Expr::Identifier(name) => Some(name.clone()),
            _ => None,
        }
    }

    fn resolve_type_expr(&mut self, texpr: &TypeExpr) -> Type {
        match texpr {
            TypeExpr::Named(name) => {
                if let Some(t) = self.generic_scope.get(name) {
                    return t.clone();
                }
                // `Any`: a value the compiler doesn't check (JSON from outside).
                if name == "Any" && !self.types.contains_key(name) {
                    return Type::Unknown;
                }
                self.types.get(name).cloned().unwrap_or(Type::Named(name.clone(), vec![]))
            }
            TypeExpr::Generic(name, params) => {
                let resolved: Vec<Type> = params.iter().map(|p| self.resolve_type_expr(p)).collect();
                // Check if this generic is a known TypeExpr generic like Option<T>
                // If so, produce the proper Type variant
                match name.as_str() {
                    "Option" if resolved.len() == 1 => Type::Option(Box::new(resolved.into_iter().next().unwrap())),
                    "Array" if resolved.len() == 1 => Type::Array(Box::new(resolved.into_iter().next().unwrap())),
                    "Future" if resolved.len() == 1 => Type::Future(Box::new(resolved.into_iter().next().unwrap())),
                    "Result" if resolved.len() == 2 => {
                        let mut it = resolved.into_iter();
                        let ok = it.next().unwrap();
                        let err = it.next().unwrap();
                        Type::Result(Box::new(ok), Box::new(err))
                    }
                    _ => Type::Named(name.clone(), resolved),
                }
            }
            TypeExpr::Array(inner) => Type::Array(Box::new(self.resolve_type_expr(inner))),
            TypeExpr::Option(inner) => Type::Option(Box::new(self.resolve_type_expr(inner))),
            TypeExpr::Result(ok, err) => {
                let ok = self.resolve_type_expr(ok);
                let err = self.resolve_type_expr(err);
                Type::Result(Box::new(ok), Box::new(err))
            }
            TypeExpr::Union(ts) => {
                if ts.is_empty() {
                    Type::Error
                } else {
                    let resolved: Vec<Type> = ts.iter().map(|t| self.resolve_type_expr(t)).collect();
                    // Deduplicate and flatten nested unions
                    let mut flat = Vec::new();
                    for t in resolved {
                        match t {
                            Type::Union(members) => flat.extend(members),
                            _ => flat.push(t),
                        }
                    }
                    if flat.len() == 1 {
                        flat.into_iter().next().unwrap()
                    } else {
                        Type::Union(flat)
                    }
                }
            }
            TypeExpr::Function(params, ret, throws) => {
                let params = params.iter().map(|p| self.resolve_type_expr(p)).collect();
                let ret = self.resolve_type_expr(ret);
                Type::Function(params, Box::new(ret), *throws)
            }
            TypeExpr::Tuple(ts) => {
                Type::Tuple(ts.iter().map(|t| self.resolve_type_expr(t)).collect())
            }
            TypeExpr::Record(fields) => {
                let mut map = std::collections::HashMap::new();
                for (name, texpr) in fields {
                    let t = self.resolve_type_expr(texpr);
                    map.insert(name.clone(), t);
                }
                Type::Record(map)
            }
            TypeExpr::Infer => self.fresh(),
        }
    }

    fn check_block(&mut self, block: &Block) -> Option<Type> {
        self.block_assigned.push(std::collections::HashSet::new());
        let facts_mark = self.facts.len();
        let mut last_type = None;
        // The last statement is the block's value: used when the block's is.
        let want = std::mem::replace(&mut self.want_block, false);
        let n = block.statements.len();
        for (i, stmt) in block.statements.iter().enumerate() {
            self.stmt_want = want && i + 1 == n;
            let found = self.errors.len();
            let t = self.check_stmt(&stmt.value);
            // A `let` (or `var`) is a statement: a block that ends with one
            // has no value, not the value it names.
            last_type = Some(if matches!(stmt.value, Stmt::Let(_)) { Type::Nil } else { t });
            self.place(found, &stmt.span);
        }
        self.facts.truncate(facts_mark);
        self.block_assigned.pop();
        last_type
    }

    /// A name given to two things at the top of a file, or to two methods of
    /// a class: the targets would each pick a different one (or refuse), so
    /// it's an error at the second. Platform bodies (`expect`/`actual`),
    /// stubs and a getter/setter pair share a name on purpose.
    fn check_names_once(&mut self, program: &Program) {
        let mut seen: HashMap<String, (&'static str, SourceSpan)> = HashMap::new();
        let mut twice = |name: &str, kind: &'static str, span: &SourceSpan, errors: &mut Vec<CompileError>| {
            match seen.get(name) {
                Some((first, at)) => {
                    let line = crate::error::sources::locate(at).map(|(_, l, _)| format!(" (line {})", l)).unwrap_or_default();
                    errors.push(CompileError::with_span(
                        format!(
                            "`{}` is already {} {}{}: give this {} another name",
                            name,
                            if first.starts_with(['a', 'e', 'i', 'o', 'u']) { "an" } else { "a" },
                            first,
                            line,
                            kind
                        ),
                        span.clone(),
                    ));
                }
                None => {
                    seen.insert(name.to_string(), (kind, span.clone()));
                }
            }
        };
        let mut errors = Vec::new();
        for item in &program.items {
            match &item.value {
                Item::Function(f) if f.platform == Platform::Common && f.stub_envs.is_none() && !is_module_main(&f.name) => {
                    twice(&f.name, "function", &item.span, &mut errors)
                }
                Item::Class(c) => {
                    twice(&c.name, "class", &item.span, &mut errors);
                    let mut methods: HashMap<(String, bool, bool), ()> = HashMap::new();
                    for m in &c.methods {
                        if methods.insert((m.name.clone(), m.is_getter, m.is_setter), ()).is_some() {
                            errors.push(CompileError::with_span(
                                format!("`{}` has two methods named `{}`: give one another name", c.name, m.name),
                                item.span.clone(),
                            ));
                        }
                    }
                }
                Item::Enum(e) => twice(&e.name, "enum", &item.span, &mut errors),
                Item::Interface(i) => twice(&i.name, "interface", &item.span, &mut errors),
                Item::Component(c) => twice(&c.name, "component", &item.span, &mut errors),
                _ => {}
            }
        }
        self.errors.extend(errors);
    }

    /// A type written in a signature, a field or a `let` that is no type at
    /// all (a misspelling, or one never declared) is an error where it's
    /// written, instead of a puzzling mismatch later.
    fn check_type_names(&mut self, program: &Program) {
        // Types every program has without declaring them.
        const BUILT_IN: &[&str] = &["Any", "Dict", "Result", "Option", "Array", "Future", "Task"];
        let known: Vec<String> = self.types.keys().cloned().chain(BUILT_IN.iter().map(|s| s.to_string())).collect();
        let mut errors = Vec::new();
        let look = |t: &TypeExpr, generics: &[String], span: &SourceSpan, errors: &mut Vec<CompileError>| {
            let mut names = Vec::new();
            type_names(t, &mut names);
            for n in names {
                // `m.Type` from an imported module, and a function's own `<T>`.
                if n.contains('.') || generics.contains(&n) || known.contains(&n) {
                    continue;
                }
                let hint = crate::type_checker::views::closest(&n, &known).map(|c| format!(" Did you mean `{}`?", c)).unwrap_or_default();
                errors.push(CompileError::with_span(format!("there's no type `{}`.{}", n, hint), span.clone()));
            }
        };
        let function = |f: &Function, span: &SourceSpan, errors: &mut Vec<CompileError>| {
            for p in &f.params {
                if let Some(t) = &p.type_ann {
                    look(t, &f.type_params, span, errors);
                }
            }
            if let Some(t) = &f.return_type {
                look(t, &f.type_params, span, errors);
            }
            let mut lets = Vec::new();
            lets_with_types(&f.body, &mut lets);
            for (t, at) in lets {
                look(t, &f.type_params, at, errors);
            }
        };
        for item in &program.items {
            match &item.value {
                Item::Function(f) => function(f, &item.span, &mut errors),
                Item::Class(c) => {
                    for fld in &c.fields {
                        if let Some(t) = &fld.type_ann {
                            look(t, &[], &item.span, &mut errors);
                        }
                    }
                    for m in &c.methods {
                        function(m, &item.span, &mut errors);
                    }
                }
                Item::Interface(i) => {
                    for m in &i.methods {
                        function(m, &item.span, &mut errors);
                    }
                }
                Item::Enum(e) => {
                    for v in &e.variants {
                        for fld in &v.fields {
                            if let Some(t) = &fld.type_ann {
                                look(t, &[], &item.span, &mut errors);
                            }
                        }
                    }
                }
                Item::TypeAlias(ta) => look(&ta.type_expr, &[], &item.span, &mut errors),
                _ => {}
            }
        }
        // The cause first: what goes wrong later because of it comes after.
        self.errors.splice(0..0, errors);
    }

    /// Errors found since `from` that don't say where they are happened in
    /// `span` (the innermost statement, or item, they were found in).
    pub(super) fn place(&mut self, from: usize, span: &SourceSpan) {
        let from = from.min(self.errors.len());
        for e in &mut self.errors[from..] {
            if e.span.is_none() {
                e.span = Some(span.clone());
            }
        }
    }

    fn push_scope(&mut self) {
        self.scopes.push(HashMap::new());
        self.kinds.push(HashMap::new());
    }

    fn pop_scope(&mut self) {
        self.scopes.pop();
        self.kinds.pop();
        let depth = self.scopes.len();
        self.widened.retain(|(d, _, _)| *d <= depth);
    }

    fn declare(&mut self, name: &str, ty: Type, kind: BindKind) {
        // A new binding with this name is a new value.
        self.moved.remove(name);
        self.reported_moves.remove(name);
        self.scopes.last_mut().unwrap().insert(name.to_string(), ty);
        self.kinds.last_mut().unwrap().insert(name.to_string(), kind);
    }

    /// Where a name is declared: its kind and the index of its scope.
    fn lookup_kind(&self, name: &str) -> Option<(BindKind, usize)> {
        for (i, k) in self.kinds.iter().enumerate().rev() {
            if let Some(kind) = k.get(name) {
                return Some((*kind, i));
            }
        }
        // A file's top-level variable, from inside one of its functions.
        self.globals.get(name).map(|(_, k)| (*k, 0))
    }

    /// Decision 17: a moved `only` value can't be used again.
    /// Decision 18: a parallel task can't use an outer `var`.
    fn check_use(&mut self, name: &str) {
        if let Some(into) = self.moved.get(name).cloned() {
            if self.reported_moves.insert(name.to_string()) {
                self.errors.push(CompileError::new(format!(
                    "`{}` is an `only` value and was {}, so it can't be used here. An `only` value has one owner: make a copy before moving it if you need both",
                    name, into
                )));
            }
            return;
        }
        if let Some(base) = self.parallel_base {
            if let Some((kind, scope)) = self.lookup_kind(name) {
                if scope < base {
                    match kind {
                        BindKind::Var | BindKind::Deferred { .. } => {
                            if self.reported_moves.insert(format!("parallel:{}", name)) {
                                self.errors.push(CompileError::new(format!(
                                    "`{}` is a `var` shared by the tasks of a `parallel` block, so they could change it at the same time. Use a `let`, or give each task its own `var`",
                                    name
                                )));
                            }
                        }
                        BindKind::Only { .. } => {
                            // Taking an `only` value into a task moves it there.
                            self.moved.insert(name.to_string(), "moved into a parallel task".to_string());
                        }
                        _ => {}
                    }
                }
            }
        }
    }

    /// Using an `only` value as a whole value (not borrowing it for a call)
    /// moves it.
    /// `name`, if it's one of the current function's parameters, outlives
    /// the call (`how` says why).
    fn note_escape(&mut self, name: &str, how: &str) {
        let Some(at) = self.param_scope else { return };
        if let Some((BindKind::Param, i)) = self.lookup_kind(name) {
            if i == at {
                if let Some(idx) = self.fn_params.iter().position(|p| p == name) {
                    self.escapes.entry(self.current_fn.clone()).or_default().entry(idx).or_insert_with(|| how.to_string());
                }
            }
        }
    }

    fn note_move(&mut self, e: &Expr, into: &str) {
        if let Expr::Identifier(name) = e {
            self.note_escape(name, into);
            if let Some((BindKind::Only { loop_depth }, _)) = self.lookup_kind(name) {
                if self.loop_depth > loop_depth {
                    self.errors.push(CompileError::new(format!(
                        "`{}` is an `only` value and can't be moved inside a loop (the loop would move it more than once)",
                        name
                    )));
                }
                self.moved.entry(name.clone()).or_insert_with(|| into.to_string());
            }
        }
    }

    /// Decision 14: only `var`s change. A deferred `let` gets its value once
    /// (once per branch), never in a loop.
    fn check_field_assign(&mut self, class: &str, field: &str) {
        let Some(info) = self.class_infos.get(class) else { return };
        let Some((_, _, mutable, _)) = info.fields.iter().find(|f| f.0 == field).cloned() else { return };
        let in_init = self.inside_class(class) && self.current_fn == "init";
        if !mutable && !in_init {
            self.errors.push(CompileError::new(format!(
                "`{}` is a `let` field of `{}`, so only `init` can set it. Declare it with `var {}` if it needs to change",
                field, class, field
            )));
        }
    }

    fn check_can_assign(&mut self, name: &str) {
        // A bare field name inside a method.
        if self.lookup(name).is_none() && self.class_fields.contains_key(name) {
            if let Some(c) = self.current_class.clone() {
                self.check_field_assign(&c, name);
            }
            return;
        }
        let kind = self
            .kinds
            .iter()
            .rev()
            .find_map(|k| k.get(name).copied())
            .or_else(|| self.globals.get(name).map(|(_, k)| *k));
        let msg = match kind {
            None | Some(BindKind::Var) => return,
            Some(BindKind::State) if self.in_handler => return,
            Some(BindKind::State) => format!(
                "`{}` is state, so change it only in an event handler such as `onClick {{ ... }}`, not while the view is built",
                name
            ),
            Some(BindKind::Let) | Some(BindKind::Only { .. }) => format!(
                "`{}` is a `let`, so it can't be changed. Declare it with `var {}` if it needs to change",
                name, name
            ),
            Some(BindKind::Param) => format!(
                "`{}` is a parameter, so it can't be changed. Copy it into a `var` first, for example `var {}2 = {}`",
                name, name, name
            ),
            Some(BindKind::LoopVar) => format!(
                "`{}` is the loop variable, so it can't be changed. Copy it into a `var` first",
                name
            ),
            Some(BindKind::Deferred { loop_depth }) => {
                if self.loop_depth > loop_depth {
                    format!(
                        "`{}` is a `let`, so it can't be given a value inside a loop (the loop would set it again). Declare it with `var {}`",
                        name, name
                    )
                } else if self.block_assigned.last().map_or(false, |b| b.contains(name)) {
                    format!(
                        "`{}` is a `let` and already has its value. Declare it with `var {}` if it needs to change",
                        name, name
                    )
                } else {
                    if let Some(b) = self.block_assigned.last_mut() {
                        b.insert(name.to_string());
                    }
                    return;
                }
            }
        };
        self.errors.push(CompileError::new(msg));
    }

    fn check_stmt(&mut self, stmt: &Stmt) -> Type {
        let want = std::mem::replace(&mut self.stmt_want, false);
        match stmt {
            Stmt::Let(boxed_node) => {
                let let_stmt = &boxed_node.value;
                let annotated = let_stmt.type_ann.as_ref().map(|t| self.resolve_type_expr(t));

                let kind = if let_stmt.is_only {
                    BindKind::Only { loop_depth: self.loop_depth }
                } else if let_stmt.is_mutable {
                    BindKind::Var
                } else if let_stmt.value.is_none() {
                    BindKind::Deferred { loop_depth: self.loop_depth }
                } else {
                    BindKind::Let
                };
                let binding_ty = match (&let_stmt.value, annotated) {
                    (Some(val), Some(ann)) => {
                        let ty = self.check_expr(val);
                        if let Err(msg) = self.check_type_equality(&ty, &ann) {
                            self.errors.push(CompileError::new(format!(
                                "type mismatch in let '{}': {}",
                                let_stmt.name, msg
                            )));
                        }
                        // The annotation is the variable's type (e.g. a union).
                        ann
                    }
                    (Some(val), None) => {
                        let t = self.check_expr(val);
                        if matches!(self.shallow(&t), Type::Nil) {
                            // `var x = nil`: x is a `T?`, with T learned from later values.
                            let inner = self.fresh();
                            Type::Option(Box::new(inner))
                        } else {
                            t
                        }
                    }
                    (None, Some(ann)) => ann,
                    (None, None) => {
                        let v = self.fresh();
                        self.pending_lets.push((let_stmt.name.clone(), v.clone()));
                        v
                    }
                };

                if let Some(val) = &let_stmt.value {
                    if let_stmt.name != "_" {
                        self.note_move(val, &format!("moved into `{}`", let_stmt.name));
                    }
                }
                self.declare(&let_stmt.name, binding_ty.clone(), kind);
                binding_ty
            }
            Stmt::Expr(boxed) => {
                self.expr_want = want;
                let t = self.check_expr(&boxed.value);
                if want {
                    return t;
                }
                if let Type::Result(_, _) = self.shallow(&t) {
                    self.errors.push(CompileError::new(format!(
                        "a {} is ignored in '{}', so its error would be lost. Handle it with `match`, pass it on with `?`, or discard it on purpose with `let _ = ...`",
                        self.type_display(&t),
                        self.current_fn
                    )));
                }
                t
            }
            Stmt::Return(ret) => {
                let ty = ret
                    .as_ref()
                    .map(|e| self.check_expr(&e.value))
                    .unwrap_or(Type::Nil);
                if let Some(e) = ret {
                    self.note_move(&e.value, "returned");
                }
                if let Some(expected) = self.expected_return.clone() {
                    self.saw_return = true;
                    if let Err(msg) = self.check_type_equality(&ty, &expected) {
                        let why = if matches!(self.shallow(&ty), Type::Option(_)) { format!(" ({})", msg) } else { String::new() };
                        self.errors.push(CompileError::new(format!(
                            "return type mismatch in '{}': expected {}, got {}{}",
                            self.current_fn,
                            self.type_display(&expected),
                            self.type_display(&ty),
                            why
                        )));
                    }
                }
                ty
            }
            Stmt::Assign(assign) => {
                let a = &assign.value;
                if let Expr::Identifier(name) = &a.target.value {
                    self.check_can_assign(name);
                    self.facts.retain(|(n, _, _)| n != name);
                }
                // `this.make = make`: a `let` field is set only in `init`.
                if let Expr::MemberAccess { target, field } = &a.target.value {
                    let t = self.check_expr(&target.value);
                    if let Type::Named(c, _) = self.shallow(&t) {
                        self.check_field_assign(&c, field);
                    }
                }
                let val_ty = self.check_expr(&a.value.value);
                let into = self
                    .identifier_name(&a.target.value)
                    .map(|n| format!("moved into `{}`", n))
                    .unwrap_or_else(|| "moved by an assignment".to_string());
                self.note_move(&a.value.value, &into);
                // A name narrowed by `if x != nil` takes any value of its
                // declared type; after `x = nil` it isn't narrowed any more.
                let declared = match &a.target.value {
                    Expr::Identifier(name) => self.declared_type(name).map(|t| (name.clone(), t)),
                    _ => None,
                };
                let target_ty = match &declared {
                    Some((_, t)) => t.clone(),
                    None => self.check_expr(&a.target.value),
                };
                if let Some((name, t)) = &declared {
                    let still = !matches!(self.shallow(&val_ty), Type::Option(_) | Type::Nil);
                    if !still {
                        if let Some(scope) = self.scopes.iter_mut().rev().find(|s| s.contains_key(name)) {
                            scope.insert(name.clone(), t.clone());
                        }
                    }
                }
                if let Err(msg) = self.check_type_equality(&val_ty, &target_ty) {
                    let name = self
                        .identifier_name(&a.target.value)
                        .map(|n| format!("`{}`", n))
                        .unwrap_or_else(|| "this target".to_string());
                    self.errors.push(CompileError::new(format!(
                        "can't assign {} to {} (it holds {}): {}",
                        self.type_display(&val_ty),
                        name,
                        self.type_display(&target_ty),
                        msg
                    )));
                }
                // An assignment gives no value: `(t) -> { t.done = true }` returns nil.
                Type::Nil
            }
            Stmt::BcAssert(assert) => {
                let cond = self.check_expr(&assert.value.condition.value);
                self.expect_bool(&cond, "`bc` check");
                if self.const_eval(&assert.value.condition.value) == Some(ConstVal::Bool(false)) {
                    self.errors.push(CompileError::new(format!(
                        "this `bc` check in '{}' is always false, so it always fails: {}",
                        self.current_fn, assert.value.message
                    )));
                }
                // After the check, what it says is known for the rest of the block.
                let facts = self.facts_from(&assert.value.condition.value);
                self.facts.extend(facts);
                Type::Nil
            }
            Stmt::If(boxed) => {
                let ifs = &boxed.value;
                let cond = self.check_expr(&ifs.condition.value);
                self.expect_bool(&cond, "`if`");
                // A move in either branch counts afterwards ("may have moved").
                let before = self.moved.clone();
                let mark = self.facts.len();
                let cond_facts = self.facts_from(&ifs.condition.value);
                self.facts.extend(cond_facts.clone());
                // `if name != nil { ... }`: inside, `name` isn't optional.
                let present = self.nil_checks(&ifs.condition.value, true);
                let absent = self.nil_checks(&ifs.condition.value, false);
                self.push_scope();
                self.narrow(&present);
                self.want_block = want;
                let then_ty = self.check_block(&ifs.then_block);
                self.pop_scope();
                self.facts.truncate(mark);
                let after_then = std::mem::replace(&mut self.moved, before);
                self.push_scope();
                self.narrow(&absent);
                let _else_ty = ifs
                    .else_block
                    .as_ref()
                    .map(|b| {
                        self.want_block = want;
                        self.check_block(b)
                    })
                    .unwrap_or(None);
                self.pop_scope();
                self.moved.extend(after_then);
                // `if x < 0 { return }`: afterwards, x >= 0.
                let exits = matches!(
                    ifs.then_block.statements.last().map(|s| &s.value),
                    Some(Stmt::Return(_)) | Some(Stmt::Throw(_))
                );
                // `if name == nil { return }`: afterwards, `name` isn't optional.
                if exits && ifs.else_block.is_none() {
                    let after = self.nil_checks(&ifs.condition.value, false);
                    self.narrow(&after);
                }
                if exits && ifs.else_block.is_none() && cond_facts.len() == 1 {
                    let (n, op, v) = cond_facts[0].clone();
                    if let Some(neg) = negate_op(op) {
                        self.facts.push((n, neg, v));
                    }
                }
                then_ty.unwrap_or(Type::Nil)
            }
            Stmt::For(boxed) => {
                let fs = &boxed.value;
                let iter_ty = self.check_expr(&fs.iterable.value);
                let elem_ty = match self.shallow(&iter_ty) {
                    Type::Array(inner) => *inner,
                    Type::String => Type::String,
                    _ => Type::Unknown,
                };
                self.loop_depth += 1;
                match fs.variables.len() {
                    // `for index, item in items`
                    2 => {
                        self.declare(&fs.variables[0], Type::Int, BindKind::LoopVar);
                        self.declare(&fs.variables[1], elem_ty, BindKind::LoopVar);
                    }
                    _ => {
                        for v in &fs.variables {
                            self.declare(v, elem_ty.clone(), BindKind::LoopVar);
                        }
                    }
                }
                self.check_block(&fs.body);
                self.loop_depth -= 1;
                Type::Nil
            }
            Stmt::While(boxed) => {
                let ws = &boxed.value;
                let cond = self.check_expr(&ws.condition.value);
                self.expect_bool(&cond, "`while`");
                self.loop_depth += 1;
                self.check_block(&ws.body);
                self.loop_depth -= 1;
                Type::Nil
            }
            Stmt::Break(_) => {
                if self.loop_depth == 0 {
                    self.errors.push(CompileError::new(
                        "`break` outside of loop",
                    ));
                }
                Type::Nil
            }
            Stmt::Continue(_) => {
                if self.loop_depth == 0 {
                    self.errors.push(CompileError::new(
                        "`continue` outside of loop".to_string(),
                    ));
                }
                Type::Nil
            }
            Stmt::Match(boxed) => {
                let ms = &boxed.value;
                let value_ty = self.check_expr(&ms.value.value);
                self.match_want = want;
                self.check_match(&value_ty, &ms.arms)
            }
            Stmt::TryCatch(boxed) => {
                let tc = &boxed.value;
                self.try_depth += 1;
                self.want_block = want;
                let try_ty = self.check_block(&tc.try_block);
                self.try_depth -= 1;
                self.push_scope();
                if let Some(Pattern::Binding(name)) = &tc.catch_pattern {
                    self.declare(name, Type::Unknown, BindKind::Let);
                }
                self.want_block = want;
                let catch_ty = self.check_block(&tc.catch_block);
                self.pop_scope();
                if let Some(fin) = &tc.finally_block {
                    self.check_block(fin);
                }
                catch_ty.unwrap_or(try_ty.unwrap_or(Type::Nil))
            }
            Stmt::OnlyGuard(boxed) => {
                let og = &boxed.value;
                let cond = self.check_expr(&og.condition.value);
                self.expect_bool(&cond, "`only`");
                let og_facts = self.facts_from(&og.condition.value);
                let mark = self.facts.len();
                self.facts.extend(og_facts);
                let body_ty = self.check_block(&og.body);
                self.facts.truncate(mark);
                body_ty.unwrap_or(Type::Nil)
            }
            Stmt::UnsafeBlock(boxed) => {
                self.check_block(&boxed.value.body);
                Type::Unknown
            }
            Stmt::Expect(boxed) => {
                // A test checks a fact: `expect total == 30`, not `expect total`.
                let t = self.check_expr(&boxed.value.expr.value);
                self.expect_bool(&t, "`expect`");
                Type::Nil
            }
            Stmt::Todo(_) | Stmt::Question(_) => Type::Nil,
            Stmt::Bench(boxed) => {
                self.check_block(&boxed.value.body);
                Type::Nil
            }
            Stmt::Parallel(boxed) => {
                // Decision 18: each task has its own scope; tasks may read
                // outer lets and take `only` values, never share a var.
                let prev = self.parallel_base;
                for item in &boxed.value.items {
                    self.parallel_base = Some(self.scopes.len());
                    self.push_scope();
                    self.check_stmt(&item.value);
                    self.pop_scope();
                }
                self.parallel_base = prev;
                Type::Nil
            }
            Stmt::Wait(w) => {
                let t = self.check_expr(&w.value.millis.value);
                if matches!(self.resolve(&t), Type::Float | Type::String | Type::Bool) {
                    let msg = format!("`wait` takes a whole number of milliseconds, not a {}: `.toInt()` makes one", self.type_display(&t));
                    self.errors.push(CompileError::with_span(msg, w.value.millis.span.clone()));
                }
                Type::Nil
            }
            Stmt::Seal(boxed) => {
                let _ = self.check_expr(&boxed.value.value.value);
                Type::Nil
            }
            Stmt::Throw(boxed) => {
                let _ = self.check_expr(&boxed.value.value.value);
                self.throws_here(|this| format!(
                    "`throw` in '{}' isn't handled. Mark the function with `throws` (func {}(...) throws), or put the throw inside try/catch",
                    this.current_fn, this.current_fn
                ));
                // throw never returns — mark as diverging
                Type::Never
            }
            Stmt::LetDestruct(_) => unreachable!("LetDestruct should be desugared before type checking"),
        }
    }

    /// `a == b` with values that can never be equal (a Bool and a String) is a mistake.
    fn check_comparable(&mut self, l: &Type, r: &Type) {
        let (ls, rs) = (self.shallow(l), self.shallow(r));
        let concrete = |t: &Type| matches!(t, Type::Int | Type::Float | Type::Bool | Type::String | Type::Char | Type::Array(_) | Type::Named(..) | Type::Record(_) | Type::Result(..));
        if !concrete(&ls) || !concrete(&rs) {
            return; // nil, optionals, unknowns and inferred types compare freely
        }
        let numeric = |t: &Type| matches!(t, Type::Int | Type::Float);
        if numeric(&ls) && numeric(&rs) {
            return;
        }
        if self.try_unify(&ls, &rs).is_err() && self.try_unify(&rs, &ls).is_err() {
            self.errors.push(CompileError::new(format!(
                "comparing {} with {} is always false; they're different types",
                self.type_display(&ls),
                self.type_display(&rs)
            )));
        }
    }

    /// A class meets each interface it names: every method there, taking
    /// and giving the same types.
    fn check_implements(&mut self, c: &Class) {
        for iface in &c.implements {
            let Some(info) = self.class_infos.get(iface).cloned() else {
                self.errors.push(CompileError::new(format!("`{}` says it meets `{}`, but there's no interface `{}`", c.name, iface, iface)));
                continue;
            };
            if !info.interface {
                self.errors.push(CompileError::new(format!(
                    "`{}` is a class, not an interface: after `class {}:` come interfaces (`interface {} {{ func ... }}`)",
                    iface, c.name, iface
                )));
                continue;
            }
            let mut names: Vec<&String> = info.methods.keys().collect();
            names.sort();
            for name in names {
                let want = self.functions.get(&format!("{}.{}", iface, name)).cloned();
                let have = self.functions.get(&format!("{}.{}", c.name, name)).cloned();
                let (Some(want), Some(have)) = (want, have) else {
                    self.errors.push(CompileError::new(format!(
                        "`{}` says it meets `{}`, but it has no method `{}` (`{}` asks for `func {}(...)`)",
                        c.name, iface, name, iface, name
                    )));
                    continue;
                };
                let shown = |this: &Self, s: &FunctionSignature| {
                    format!(
                        "({}) -> {}",
                        s.param_types.iter().map(|t| this.type_display(t)).collect::<Vec<_>>().join(", "),
                        this.type_display(&s.return_type)
                    )
                };
                let fits = want.param_types.len() == have.param_types.len()
                    && want.param_types.iter().zip(&have.param_types).all(|(w, h)| self.check_type_equality(w, h).is_ok())
                    && self.check_type_equality(&have.return_type, &want.return_type).is_ok();
                if !fits {
                    self.errors.push(CompileError::new(format!(
                        "`{}.{}` takes and gives {}, but `{}` asks for {}",
                        c.name,
                        name,
                        shown(self, &have),
                        iface,
                        shown(self, &want)
                    )));
                }
            }
        }
    }

    /// Whether class `class` meets interface `iface` (it says so).
    fn meets(&self, class: &str, iface: &str) -> bool {
        self.class_infos.get(class).is_some_and(|c| c.implements.iter().any(|i| i == iface))
    }

    fn check_construct(&mut self, class: &str, args: &[Node<Expr>]) -> Type {
        if self.class_infos[class].interface {
            for a in args {
                self.check_expr(&a.value);
            }
            self.errors.push(CompileError::new(format!(
                "`{}` is an interface, so nothing is made from it: make a class that meets it (`class Thing: {} {{ ... }}`)",
                class, class
            )));
            return Type::Named(class.to_string(), vec![]);
        }
        let want = self.class_infos[class].init.clone();
        let arg_tys: Vec<Type> = args.iter().map(|a| self.check_expr(&a.value)).collect();
        if arg_tys.len() != want.len() {
            self.errors.push(CompileError::new(format!(
                "making a `{}` takes {} value{}, but this gives {}",
                class,
                want.len(),
                if want.len() == 1 { "" } else { "s" },
                arg_tys.len()
            )));
        }
        for (i, (got, w)) in arg_tys.iter().zip(want.iter()).enumerate() {
            if let Err(msg) = self.check_type_equality(got, w) {
                self.errors.push(CompileError::new(format!("argument {} of `{}`: {}", i, class, msg)));
            }
        }
        Type::Named(class.to_string(), vec![])
    }

    fn inside_class(&self, class: &str) -> bool {
        self.current_class.as_deref() == Some(class)
    }

    fn check_class_field(&mut self, class: &str, field: &str) -> Type {
        let info = self.class_infos[class].clone();
        if let Some((_, t, _, private)) = info.fields.iter().find(|f| f.0 == field) {
            if *private && !self.inside_class(class) {
                self.errors.push(CompileError::new(format!(
                    "`{}` is private to `{}`; only its own methods can use it",
                    field, class
                )));
            }
            return t.clone();
        }
        if let Some((key, private, getter)) = info.methods.get(field) {
            if *private && !self.inside_class(class) {
                self.errors.push(CompileError::new(format!(
                    "`{}` is private to `{}`; only its own methods can use it",
                    field, class
                )));
            }
            if *getter {
                return self.functions.get(key).map(|s| *s.return_type.clone()).unwrap_or(Type::Unknown);
            }
            return Type::Unknown; // a method used as a value
        }
        let mut names: Vec<String> = info.fields.iter().map(|f| f.0.clone()).collect();
        names.extend(info.methods.keys().filter(|m| *m != "init").cloned());
        names.sort();
        self.errors.push(CompileError::new(format!(
            "a `{}` has no `{}`. It has: {}",
            class,
            field,
            names.join(", ")
        )));
        Type::Error
    }

    fn check_class_method(&mut self, class: &str, method: &str, args: &[Node<Expr>]) -> Type {
        let info = self.class_infos[class].clone();
        let Some((key, private, _)) = info.methods.get(method).cloned() else {
            for a in args {
                self.check_expr(&a.value);
            }
            // A field holding a function: `button.onTap()`.
            if let Some((_, t, _, _)) = info.fields.iter().find(|f| f.0 == method) {
                if let Type::Function(_, ret, _) = self.shallow(t) {
                    return *ret;
                }
                return Type::Unknown;
            }
            let mut names: Vec<String> = info.methods.keys().filter(|m| *m != "init").cloned().collect();
            names.sort();
            self.errors.push(CompileError::new(format!(
                "a `{}` has no method `{}`. It has: {}",
                class,
                method,
                names.join(", ")
            )));
            return Type::Error;
        };
        if private && !self.inside_class(class) {
            self.errors.push(CompileError::new(format!(
                "`{}` is private to `{}`; only its own methods can call it",
                method, class
            )));
        }
        if self.throwing.contains(&key) {
            self.throws_here(|this| format!(
                "'{}.{}' can throw, so '{}' must handle it: call it inside try/catch, or mark '{}' with `throws`",
                class, method, this.current_fn, this.current_fn
            ));
        }
        let sig = self.functions.get(&key).cloned();
        let arg_tys: Vec<Type> = args.iter().map(|a| self.check_expr(&a.value)).collect();
        let Some(sig) = sig else { return Type::Unknown };
        let (params, ret) = self.instantiate_sig(&sig);
        if params.len() != arg_tys.len() {
            self.errors.push(CompileError::new(format!(
                "`{}.{}` takes {} argument{}, but this call gives {}",
                class,
                method,
                params.len(),
                if params.len() == 1 { "" } else { "s" },
                arg_tys.len()
            )));
        }
        for (i, (got, want)) in arg_tys.iter().zip(params.iter()).enumerate() {
            if let Err(msg) = self.check_type_equality(got, want) {
                self.errors.push(CompileError::new(format!(
                    "argument {} of `{}.{}`: {}",
                    i, class, method, msg
                )));
            }
        }
        ret
    }

    /// Names that are fine without a local declaration: the file's own items,
    /// built-in modules and functions.
    fn is_declared_elsewhere(&self, name: &str) -> bool {
        const BUILTINS: &[&str] = &[
            "print", "not", "ok", "err", "Ok", "Err", "some", "Some", "none", "None", "unique", "Unique",
            "true", "false", "nil", "this", "self", "super", "exception", "Exception", "_",
        ];
        self.top_names.contains(name)
            || self.types.contains_key(name)
            || self.enums.contains_key(name)
            || super::stdlib::is_module(name)
            || BUILTINS.contains(&name)
            || name.starts_with("__")
    }

    /// The visible name closest to a misspelled one, if any is close.
    fn closest_name(&self, name: &str) -> Option<String> {
        fn distance(a: &str, b: &str) -> usize {
            let a: Vec<char> = a.chars().collect();
            let b: Vec<char> = b.chars().collect();
            let mut prev: Vec<usize> = (0..=b.len()).collect();
            for i in 1..=a.len() {
                let mut cur = vec![i; b.len() + 1];
                for j in 1..=b.len() {
                    let cost = if a[i - 1] == b[j - 1] { 0 } else { 1 };
                    cur[j] = (prev[j] + 1).min(cur[j - 1] + 1).min(prev[j - 1] + cost);
                }
                prev = cur;
            }
            prev[b.len()]
        }
        let mut candidates: Vec<&String> = self.scopes.iter().flat_map(|s| s.keys()).collect();
        candidates.extend(self.globals.keys());
        candidates.extend(self.class_fields.keys());
        candidates.extend(self.top_names.iter());
        let limit = if name.len() <= 4 { 1 } else { 2 };
        candidates
            .into_iter()
            .filter(|c| !c.starts_with("__"))
            .map(|c| (distance(name, c), c))
            .filter(|(d, _)| *d <= limit)
            .min()
            .map(|(_, c)| c.clone())
    }

    /// Remember a file's top-level variables for its functions to use.
    fn collect_globals(&mut self, body: &Block) {
        for stmt in &body.statements {
            if let Stmt::Let(l) = &stmt.value {
                let l = &l.value;
                if l.name == "_" {
                    continue;
                }
                let ty = match (&l.type_ann, &l.value) {
                    (Some(t), _) => self.resolve_type_expr(t),
                    (None, Some(v)) => {
                        let t = self.type_of(v);
                        match self.shallow(&t) {
                            Type::Nil => Type::Unknown,
                            t => t,
                        }
                    }
                    (None, None) => Type::Unknown,
                };
                let kind = if l.is_mutable { BindKind::Var } else { BindKind::Let };
                self.globals.insert(l.name.clone(), (ty, kind));
            }
        }
    }

    // ----- Nil checks -----

    /// Names a true condition proves present (`want_present`) or a false one
    /// proves present (`!want_present`): `x != nil`, `x != nil && y != nil`,
    /// and for the false case `x == nil`, `x == nil || y == nil`.
    fn nil_checks(&self, cond: &Expr, want_present: bool) -> Vec<(String, Type)> {
        let is_nil = |e: &Expr| matches!(e, Expr::Literal(l) if matches!(l.value, Literal::Nil))
            || matches!(e, Expr::Identifier(n) if n == "nil");
        match cond {
            Expr::BinaryOp { op, left, right } => {
                let joined = if want_present { BinaryOpKind::And } else { BinaryOpKind::Or };
                if *op == joined {
                    let mut v = self.nil_checks(&left.value, want_present);
                    v.extend(self.nil_checks(&right.value, want_present));
                    return v;
                }
                let test = if want_present { BinaryOpKind::Ne } else { BinaryOpKind::Eq };
                if *op != test {
                    return vec![];
                }
                let name = match (&left.value, &right.value) {
                    (Expr::Identifier(n), r) if is_nil(r) => n,
                    (l, Expr::Identifier(n)) if is_nil(l) => n,
                    _ => return vec![],
                };
                match self.lookup(name).map(|t| self.shallow(&t)) {
                    Some(Type::Option(inner)) => vec![(name.clone(), *inner)],
                    _ => vec![],
                }
            }
            _ => vec![],
        }
    }

    /// Give each name its present (non-optional) type in the current scope.
    fn narrow(&mut self, names: &[(String, Type)]) {
        for (name, ty) in names {
            let kind = self.lookup_kind(name).map(|(k, _)| k).unwrap_or(BindKind::Let);
            let declared = self.declared_type(name).or_else(|| self.lookup(name));
            if let Some(declared) = declared {
                self.widened.push((self.scopes.len(), name.clone(), declared));
            }
            self.scopes.last_mut().unwrap().insert(name.clone(), ty.clone());
            self.kinds.last_mut().unwrap().insert(name.clone(), kind);
        }
    }

    /// The type a narrowed name was declared with (nil for one not narrowed).
    fn declared_type(&self, name: &str) -> Option<Type> {
        self.widened.iter().rev().find(|(_, n, _)| n == name).map(|(_, _, t)| t.clone())
    }

    fn lookup(&self, name: &str) -> Option<Type> {
        self.scopes
            .iter()
            .rev()
            .find_map(|s| s.get(name).cloned())
            .or_else(|| self.globals.get(name).map(|(t, _)| t.clone()))
    }

    // ----- Standard library (decision 22) -----

    fn is_module_name(&self, name: &str) -> bool {
        super::stdlib::is_module(name) && self.lookup(name).is_none()
    }

    /// `fs.readFile(path)` and the rest: check arguments against the table.
    fn check_std_call(&mut self, module: &str, func: &str, args: &[Node<Expr>]) -> Type {
        use super::stdlib::{StdType, COMPLETE_MODULES};
        let arg_tys: Vec<Type> = args.iter().map(|a| self.check_expr(&a.value)).collect();
        if module == "parent" && func == "send" {
            self.check_message(arg_tys.first());
        }
        // `game.ui("Menu", ...)` names a component: one that isn't there
        // would draw nothing.
        if module == "game" && (func == "ui" || func == "uiLayout") {
            if let Some(Expr::Literal(lit)) = args.first().map(|a| &a.value) {
                if let Literal::String(name) = &lit.value {
                    // (After `lower_components` a component is a class of that name.)
                    if !self.components.contains_key(name) && !self.class_infos.contains_key(name) {
                        let names: Vec<String> = self.components.keys().cloned().collect();
                        let hint = match views::closest(name, &names) {
                            Some(n) => format!(": did you mean `{}`?", n),
                            None if names.is_empty() => format!(" (the program has no components: write one with `component {} {{ render {{ ... }} }}`, or import its .elyx file)", name),
                            None => format!(". The components are: {}", { let mut n = names.clone(); n.sort(); n.join(", ") }),
                        };
                        self.errors.push(CompileError::with_span(format!("there's no component `{}`{}", name, hint), if args[0].span.offset > 0 { args[0].span.clone() } else { lit.span.clone() }));
                    }
                }
            }
        }
        // A colour written out in a drawing call: a colour or one of the theme's roles.
        let colour_at = match (module, func) {
            ("game", "clear") => Some(0),
            ("game", "circle") => Some(3),
            ("game", "rect" | "line" | "text") => Some(4),
            _ => None,
        };
        if let Some(Node { value: Expr::Literal(lit), span }) = colour_at.and_then(|i| args.get(i)) {
            if let Literal::String(c) = &lit.value {
                if let Some(msg) = self.colour_problem(c) {
                    self.errors.push(CompileError::with_span(msg, if span.offset > 0 { span.clone() } else { lit.span.clone() }));
                }
            }
        }
        let Some(sig) = super::stdlib::signature(module, func) else {
            if COMPLETE_MODULES.contains(&module) {
                self.errors.push(CompileError::new(format!(
                    "`{}` has no function `{}`. It has: {}",
                    module,
                    func,
                    super::stdlib::functions_of(module).join(", ")
                )));
                return Type::Error;
            }
            return Type::Unknown;
        };
        let required = sig.params.iter().filter(|p| !p.optional && !p.rest).count();
        let has_rest = sig.params.iter().any(|p| p.rest);
        let max = if has_rest { usize::MAX } else { sig.params.len() };
        if arg_tys.len() < required || arg_tys.len() > max {
            let want = if required == max {
                format!("{} argument{}", required, if required == 1 { "" } else { "s" })
            } else if has_rest {
                format!("at least {}", required)
            } else {
                format!("{} to {} arguments", required, max)
            };
            self.errors.push(CompileError::new(format!(
                "`{}.{}` takes {}, but this call gives {}",
                module, func, want, arg_tys.len()
            )));
        }
        let mut num: Option<Type> = None;
        for (i, t) in arg_tys.iter().enumerate() {
            let p = match sig.params.get(i).or_else(|| sig.params.last().filter(|p| p.rest)) {
                Some(p) => p.clone(),
                None => continue,
            };
            match &p.ty {
                StdType::Num => {
                    let st = self.shallow(t);
                    match st {
                        Type::Int | Type::Float => {
                            if num.is_none() {
                                num = Some(st);
                            }
                        }
                        Type::Unknown | Type::Error | Type::Never => {}
                        Type::Var(_) => {}
                        other => self.errors.push(CompileError::new(format!(
                            "argument {} of `{}.{}` must be a number, but this is {}",
                            i,
                            module,
                            func,
                            self.type_display(&other)
                        ))),
                    }
                }
                StdType::Plain(Type::Unknown) => {}
                StdType::Plain(pt) => {
                    if let Err(msg) = self.check_type_equality(t, pt) {
                        self.errors.push(CompileError::new(format!(
                            "argument {} of `{}.{}`: {}",
                            i, module, func, msg
                        )));
                    }
                }
            }
        }
        match sig.ret {
            StdType::Num => num.unwrap_or(Type::Unknown),
            StdType::Plain(t) => t,
        }
    }

    /// What's wrong with a colour written out (`"#1f3a5f"`, `"red"`,
    /// `"primary"`, `"surface/50"`), or nothing.
    fn colour_problem(&self, c: &str) -> Option<String> {
        const NAMES: &[&str] = &["red", "green", "blue", "black", "white", "grey", "gray", "orange", "yellow", "purple", "pink", "teal", "transparent"];
        let (base, pct) = match c.rsplit_once('/') {
            Some((b, p)) => (b.trim(), Some(p.trim().trim_end_matches('%'))),
            None => (c, None),
        };
        if let Some(p) = pct {
            if p.parse::<f64>().map_or(true, |n| !(0.0..=100.0).contains(&n)) {
                return Some(format!("`{}`: the opacity after the slash is a percentage from 0 to 100 (\"surface/50\")", c));
            }
        }
        let hex = base.trim_start_matches('#');
        let is_hex = base.starts_with('#') && matches!(hex.len(), 3 | 4 | 6 | 8) && hex.chars().all(|ch| ch.is_ascii_hexdigit());
        if is_hex || NAMES.contains(&base.to_ascii_lowercase().as_str()) || self.theme_roles.contains(base) {
            return None;
        }
        let roles: Vec<String> = { let mut r: Vec<String> = self.theme_roles.iter().cloned().collect(); r.sort(); r };
        // `"surfaceE6"`: a role with hex opacity stuck on.
        let stuck = roles.iter().find(|r| base.len() == r.len() + 2 && base.starts_with(r.as_str()) && base[r.len()..].chars().all(|ch| ch.is_ascii_hexdigit()));
        let hint = if let Some(r) = stuck {
            let a = u8::from_str_radix(&base[r.len()..], 16).unwrap_or(255) as f64 / 255.0;
            format!(": a see-through role is written \"{}/{}\"", r, (a * 100.0).round())
        } else if let Some(n) = views::closest(base, &roles) {
            format!(": did you mean the role `{}`?", n)
        } else if roles.is_empty() {
            " (a colour is \"#rrggbb\" or a name like \"red\"; a role needs a `theme { ... }` block)".to_string()
        } else {
            format!(". The theme's roles are: {}", roles.join(", "))
        };
        Some(format!("`{}` is neither a colour nor a role of the theme{}", c, hint))
    }

    /// Methods on built-in values: `"abc".length()`, `items.push(4)`.
    /// `spawn work(a, b)` (decision 29): `work` is a top-level function, and
    /// what goes in and comes out is plain data, so the task can run on
    /// another thread, in a Web Worker or in an isolate with nothing shared.
    fn check_spawn(&mut self, args: &[Node<Expr>]) -> Type {
        let arg_tys: Vec<Type> = args[1..].iter().map(|a| self.check_expr(&a.value)).collect();
        let name = match &args[0].value {
            Expr::Identifier(n) if self.lookup(n).is_none() => n.clone(),
            _ => {
                self.errors.push(CompileError::new(
                    "`spawn` runs a top-level function: `spawn work(a, b)`, not a lambda or a method".to_string(),
                ));
                return Type::Error;
            }
        };
        let Some(sig) = self.functions.get(&name).cloned() else {
            self.errors.push(CompileError::new(format!(
                "`spawn` runs a top-level function, and there is no function `{}`",
                name
            )));
            return Type::Error;
        };
        if sig.param_types.len() != arg_tys.len() {
            self.errors.push(CompileError::new(format!(
                "`{}` takes {} argument{}, but `spawn` gives {}",
                name,
                sig.param_types.len(),
                if sig.param_types.len() == 1 { "" } else { "s" },
                arg_tys.len()
            )));
        }
        for (i, (given, want)) in arg_tys.iter().zip(sig.param_types.iter()).enumerate() {
            if let Err(msg) = self.check_type_equality(given, want) {
                self.errors.push(CompileError::new(format!("argument {} of `spawn {}`: {}", i, name, msg)));
            }
            if let Some(bad) = self.not_plain(given) {
                self.errors.push(CompileError::new(format!(
                    "`spawn {}` can only pass plain data (numbers, strings, lists, records) to the task, but argument {} is {}",
                    name, i, bad
                )));
            }
        }
        let ret = *sig.return_type.clone();
        if let Some(bad) = self.not_plain(&ret) {
            self.errors.push(CompileError::new(format!(
                "`spawn {}`: a task gives back plain data (numbers, strings, lists, records), but `{}` gives {}",
                name, name, bad
            )));
        }
        Type::Named("Task".into(), vec![ret])
    }

    /// A message to or from a task crosses too: plain data only.
    fn check_message(&mut self, t: Option<&Type>) {
        if let Some(bad) = t.and_then(|t| self.not_plain(t)) {
            self.errors.push(CompileError::new(format!(
                "a message to or from a background task is plain data (numbers, strings, lists, records), but this is {}",
                bad
            )));
        }
    }

    /// The part of a type that can't cross to another thread, if any.
    fn not_plain(&self, t: &Type) -> Option<String> {
        match self.shallow(t) {
            Type::Function(..) | Type::Future(_) | Type::Result(..) => Some(self.type_display(t)),
            Type::Named(n, _) if self.class_infos.contains_key(&n) || self.enums.contains_key(&n) || n == "Task" => {
                Some(format!("a {}", n))
            }
            Type::Array(x) | Type::Option(x) => self.not_plain(&x),
            Type::Named(_, ps) => ps.iter().find_map(|p| self.not_plain(p)),
            Type::Record(fs) => fs.values().find_map(|f| self.not_plain(f)),
            Type::Tuple(xs) | Type::Union(xs) => xs.iter().find_map(|x| self.not_plain(x)),
            _ => None,
        }
    }

    /// A member of an optional value: it may be nil, and then the program
    /// would stop. It has to be checked first (decision 13).
    fn maybe_nil(&self, e: &Expr, ty: &Type, what: &str) -> Option<String> {
        if !matches!(self.shallow(ty), Type::Option(_) | Type::Nil) {
            return None;
        }
        Some(match e {
            Expr::Identifier(n) => format!(
                "`{n}` may be nil, so `{n}{what}` could stop the program. Check it first (`if {n} != nil {{ ... }}`), or give a default (`({n} ?? ...){what}`)"
            ),
            _ => format!("this value may be nil, so `{what}` on it could stop the program. Keep it in a `let` and check it first, or give a default with `??`"),
        })
    }

    /// Methods on booleans, tuples and records: `toString()`, and a record's
    /// field that holds a function.
    fn check_plain_method(&mut self, obj_ty: &Type, method: &str, args: &[Node<Expr>]) -> Option<Type> {
        let t = self.shallow(obj_ty);
        let what = match &t {
            Type::Bool => "a Bool",
            Type::Tuple(_) => "a tuple",
            Type::Record(_) => "a record",
            _ => return None,
        };
        let arg_tys: Vec<Type> = args.iter().map(|a| self.check_expr(&a.value)).collect();
        if let Type::Record(fields) = &t {
            if let Some(f) = fields.get(method) {
                return Some(match self.shallow(f) {
                    Type::Function(ps, r, _) => {
                        if ps.len() != arg_tys.len() {
                            self.errors.push(CompileError::new(format!(
                                "`{}` takes {} argument{}, not {}",
                                method,
                                ps.len(),
                                if ps.len() == 1 { "" } else { "s" },
                                arg_tys.len()
                            )));
                        } else {
                            for (p, a) in ps.iter().zip(&arg_tys) {
                                if let Err(e) = self.try_unify(p, a) {
                                    self.errors.push(CompileError::new(format!("argument of `{}`: {}", method, e)));
                                }
                            }
                        }
                        *r
                    }
                    Type::Var(_) | Type::Unknown | Type::Error => Type::Unknown,
                    other => {
                        self.errors.push(CompileError::new(format!(
                            "the field `{}` is {}, not a function, so it can't be called",
                            method,
                            self.type_display(&other)
                        )));
                        Type::Error
                    }
                });
            }
        }
        if method == "toString" && arg_tys.is_empty() {
            return Some(Type::String);
        }
        let has = if matches!(t, Type::Record(_)) { "`toString()` and the fields that hold functions" } else { "only `toString()`" };
        self.errors.push(CompileError::new(format!("{} has no method `{}`: it has {}", what, method, has)));
        Some(Type::Error)
    }

    fn check_value_method(&mut self, obj_ty: &Type, method: &str, args: &[Node<Expr>]) -> Option<Type> {
        match self.shallow(obj_ty) {
            Type::Named(n, ps) if n == "Task" && ps.len() == 1 => {
                let arg_tys: Vec<Type> = args.iter().map(|a| self.check_expr(&a.value)).collect();
                let takes = if method == "send" { 1 } else { 0 };
                if arg_tys.len() != takes {
                    self.errors.push(CompileError::new(match takes {
                        1 => "`send` on a Task takes the message: `job.send(x)`".to_string(),
                        _ => format!("`{}` on a Task takes no arguments", method),
                    }));
                }
                match method {
                    "done" => Some(Type::Bool),
                    "result" => Some(ps[0].clone()),
                    // Messages to and from the task (its `parent.tryReceive()`
                    // and `parent.send(x)`): plain data, or nil when there's none.
                    "send" => {
                        self.check_message(arg_tys.first());
                        Some(Type::Nil)
                    }
                    "tryReceive" => Some(Type::Unknown),
                    other => {
                        self.errors.push(CompileError::new(format!(
                            "a Task has `done()`, `result()`, `send(x)` and `tryReceive()`, not `{}`",
                            other
                        )));
                        Some(Type::Error)
                    }
                }
            }
            // A Char is a one-letter string on every target: it has the same methods.
            Type::String | Type::Char => {
                // The string module's functions, with the string first.
                let sig = super::stdlib::signature("string", method);
                if sig.is_none() {
                    for a in args {
                        self.check_expr(&a.value);
                    }
                    self.errors.push(CompileError::new(format!(
                        "a {} has no method `{}`. It has: {}",
                        if matches!(self.shallow(obj_ty), Type::Char) { "Char" } else { "String" },
                        method,
                        super::stdlib::functions_of("string").join(", ")
                    )));
                    return Some(Type::Error);
                }
                let receiver = Node::new(Expr::Literal(Node::new(Literal::String(String::new()), crate::error::SourceSpan::new(0, 0))), crate::error::SourceSpan::new(0, 0));
                let mut all = vec![receiver];
                all.extend(args.iter().cloned());
                Some(self.check_std_call("string", method, &all))
            }
            Type::Array(elem) => Some(self.check_array_method(&elem, method, args)),
            t @ (Type::Int | Type::Float) => {
                let arg_tys: Vec<Type> = args.iter().map(|a| self.check_expr(&a.value)).collect();
                let int = t == Type::Int;
                let (takes, result): (usize, Type) = match (method, int) {
                    ("toString", _) => (0, Type::String),
                    ("abs", _) => (0, t.clone()),
                    ("min" | "max", _) => (1, t.clone()),
                    ("toFloat", true) => (0, Type::Float),
                    ("toInt" | "round" | "floor" | "ceil", false) => (0, Type::Int),
                    ("isNaN", false) => (0, Type::Bool),
                    _ => {
                        self.errors.push(CompileError::new(format!(
                            "{} has no method `{}`. It has: {}",
                            if int { "an Int" } else { "a Float" },
                            method,
                            if int { "toString, toFloat, abs, min, max" } else { "toString, toInt, round, floor, ceil, abs, min, max, isNaN" }
                        )));
                        return Some(Type::Error);
                    }
                };
                if arg_tys.len() != takes {
                    self.errors.push(CompileError::new(format!(
                        "`{}` on {} takes {}",
                        method,
                        if int { "an Int" } else { "a Float" },
                        if takes == 0 { "no arguments".to_string() } else if int { "one Int".to_string() } else { "one Float".to_string() }
                    )));
                } else if takes == 1 {
                    if let Err(e) = self.try_unify(&t, &arg_tys[0]) {
                        self.errors.push(CompileError::new(format!("`{}` on {}: {}", method, if int { "an Int" } else { "a Float" }, e)));
                    }
                }
                Some(result)
            }
            _ => None,
        }
    }

    /// Something here can throw. Caught by a `try` around it: fine. In a
    /// lambda: the lambda's type says it throws. In a `throws` function:
    /// fine. Otherwise it's an error, with `message`.
    fn throws_here(&mut self, message: impl FnOnce(&Self) -> String) {
        if self.try_depth > 0 {
            return;
        }
        if let Some(t) = self.lambda_throws.as_mut() {
            *t = true;
            return;
        }
        if !self.can_throw {
            let m = message(self);
            self.errors.push(CompileError::new(m));
        }
    }

    /// A function passed where `param` is wanted: one that can throw can't
    /// go where the receiver doesn't expect it to (it would call it outside
    /// any `try`).
    fn check_throwing_arg(&mut self, arg: &Type, param: &Type, what: &str) {
        if let (Type::Function(_, _, true), Type::Function(_, _, false)) = (self.shallow(arg), self.shallow(param)) {
            self.errors.push(CompileError::new(format!(
                "{} is a function that can throw, but it's passed where one that can't is expected; handle the error inside it (try/catch), or declare the parameter `(...) throws -> ...`",
                what
            )));
        }
    }

    fn check_array_method(&mut self, elem: &Type, method: &str, args: &[Node<Expr>]) -> Type {
        let elem = *Box::new(elem.clone());
        // A lambda given to the method knows its parameters' types from the
        // list (`xs.map((b) -> b.w)`: b is an element), so what it gives back
        // is known too.
        let hint: Option<Vec<Type>> = match method {
            "map" | "filter" | "find" | "any" | "all" | "forEach" => Some(vec![elem.clone()]),
            "sorted" | "sort" => Some(vec![elem.clone(), elem.clone()]),
            "reduce" => Some(vec![self.fresh(), elem.clone()]),
            _ => None,
        };
        let arg_tys: Vec<Type> = args
            .iter()
            .enumerate()
            .map(|(i, a)| {
                if i == 0 && matches!(a.value, Expr::Lambda { .. }) {
                    self.lambda_params = hint.clone();
                }
                let t = self.check_expr(&a.value);
                self.lambda_params = None;
                t
            })
            .collect();
        // Like Swift's `rethrows`: `xs.map(f)` throws when `f` does.
        if arg_tys.iter().any(|t| matches!(self.shallow(t), Type::Function(_, _, true))) {
            self.throws_here(|this| format!(
                "the function given to `{}` can throw, so '{}' must handle it: call it inside try/catch, or mark '{}' with `throws`",
                method, this.current_fn, this.current_fn
            ));
        }
        let arity = |this: &mut Self, n: std::ops::RangeInclusive<usize>| {
            if !n.contains(&arg_tys.len()) {
                this.errors.push(CompileError::new(format!(
                    "a list's `{}` takes {}, but this call gives {}",
                    method,
                    if n.start() == n.end() { format!("{} argument{}", n.start(), if *n.start() == 1 { "" } else { "s" }) } else { format!("{} to {} arguments", n.start(), n.end()) },
                    arg_tys.len()
                )));
            }
        };
        let fits = |this: &mut Self, i: usize, want: &Type| {
            if let Some(t) = arg_tys.get(i) {
                if let Err(msg) = this.check_type_equality(t, want) {
                    this.errors.push(CompileError::new(format!("argument {} of `{}`: {}", i, method, msg)));
                }
            }
        };
        let arr = Type::Array(Box::new(elem.clone()));
        match method {
            "length" | "count" => { arity(self, 0..=0); Type::Int }
            "isEmpty" => { arity(self, 0..=0); Type::Bool }
            "push" | "append" => {
                arity(self, 1..=usize::MAX);
                for i in 0..arg_tys.len() { fits(self, i, &elem); }
                for a in args { self.note_move(&a.value, "added to a list"); }
                Type::Nil
            }
            "pop" | "first" | "last" => { arity(self, 0..=0); Type::Option(Box::new(elem)) }
            "contains" | "includes" => { arity(self, 1..=1); fits(self, 0, &elem); Type::Bool }
            "indexOf" => { arity(self, 1..=1); fits(self, 0, &elem); Type::Int }
            "map" => {
                arity(self, 1..=1);
                let out = self.fresh();
                fits(self, 0, &Type::Function(vec![elem], Box::new(out.clone()), true));
                Type::Array(Box::new(out))
            }
            "filter" => {
                arity(self, 1..=1);
                fits(self, 0, &Type::Function(vec![elem], Box::new(Type::Bool), true));
                arr
            }
            "find" => {
                arity(self, 1..=1);
                fits(self, 0, &Type::Function(vec![elem.clone()], Box::new(Type::Bool), true));
                Type::Option(Box::new(elem))
            }
            "any" | "all" => {
                arity(self, 1..=1);
                fits(self, 0, &Type::Function(vec![elem], Box::new(Type::Bool), true));
                Type::Bool
            }
            "forEach" => {
                arity(self, 1..=1);
                let out = self.fresh();
                fits(self, 0, &Type::Function(vec![elem], Box::new(out), true));
                Type::Nil
            }
            "reduce" => {
                arity(self, 2..=2);
                let acc = arg_tys.get(1).cloned().unwrap_or(Type::Unknown);
                fits(self, 0, &Type::Function(vec![acc.clone(), elem], Box::new(acc.clone()), true));
                acc
            }
            "join" => { arity(self, 0..=1); fits(self, 0, &Type::String); Type::String }
            "reversed" | "reverse" => { arity(self, 0..=0); arr }
            "sorted" | "sort" => {
                arity(self, 0..=1);
                // The comparator's answer: below 0, 0 or above; an Int or a Float (`a.w - b.w`).
                let gives = match arg_tys.first().map(|t| self.shallow(t)) {
                    Some(Type::Function(_, r, _)) if matches!(self.shallow(&r), Type::Float) => Type::Float,
                    _ => Type::Int,
                };
                fits(self, 0, &Type::Function(vec![elem.clone(), elem], Box::new(gives), true));
                arr
            }
            "slice" => { arity(self, 1..=2); fits(self, 0, &Type::Int); fits(self, 1, &Type::Int); arr }
            "concat" => { arity(self, 1..=usize::MAX); for i in 0..arg_tys.len() { fits(self, i, &arr); } arr }
            "insert" => { arity(self, 2..=2); fits(self, 0, &Type::Int); fits(self, 1, &elem); Type::Nil }
            "remove" => { arity(self, 1..=1); fits(self, 0, &Type::Int); elem }
            "toString" => { arity(self, 0..=0); Type::String }
            _ => {
                self.errors.push(CompileError::new(format!(
                    "a list has no method `{}`. It has: length, isEmpty, push, pop, first, last, contains, indexOf, map, filter, find, any, all, forEach, reduce, join, reversed, sorted, slice, concat, insert, remove",
                    method
                )));
                Type::Error
            }
        }
    }

    // ----- Contracts (decision 19) -----

    /// A value known when compiling: literals and arithmetic on them.
    fn const_eval(&self, e: &Expr) -> Option<ConstVal> {
        match e {
            Expr::Literal(l) => match &l.value {
                Literal::Int(n) => Some(ConstVal::Num(*n as f64)),
                Literal::Float(f) => Some(ConstVal::Num(*f)),
                Literal::String(s) => Some(ConstVal::Str(s.clone())),
                Literal::Bool(b) => Some(ConstVal::Bool(*b)),
                _ => None,
            },
            Expr::UnaryOp { op: UnaryOpKind::Neg, operand } => match self.const_eval(&operand.value)? {
                ConstVal::Num(n) => Some(ConstVal::Num(-n)),
                _ => None,
            },
            Expr::UnaryOp { op: UnaryOpKind::Not, operand } => match self.const_eval(&operand.value)? {
                ConstVal::Bool(b) => Some(ConstVal::Bool(!b)),
                _ => None,
            },
            Expr::BinaryOp { op, left, right } => {
                let l = self.const_eval(&left.value)?;
                let r = self.const_eval(&right.value)?;
                use BinaryOpKind::*;
                match (op, &l, &r) {
                    (And, ConstVal::Bool(a), ConstVal::Bool(b)) => Some(ConstVal::Bool(*a && *b)),
                    (Or, ConstVal::Bool(a), ConstVal::Bool(b)) => Some(ConstVal::Bool(*a || *b)),
                    (Add, ConstVal::Num(a), ConstVal::Num(b)) => Some(ConstVal::Num(a + b)),
                    (Sub, ConstVal::Num(a), ConstVal::Num(b)) => Some(ConstVal::Num(a - b)),
                    (Mul, ConstVal::Num(a), ConstVal::Num(b)) => Some(ConstVal::Num(a * b)),
                    (Ge | Gt | Le | Lt | Eq | Ne, _, _) => compare_const(&l, *op, &r).map(ConstVal::Bool),
                    _ => None,
                }
            }
            _ => None,
        }
    }

    /// Facts a true condition gives: `x >= 0 && x < 10` gives two.
    fn facts_from(&self, e: &Expr) -> Vec<(String, BinaryOpKind, ConstVal)> {
        match e {
            Expr::BinaryOp { op: BinaryOpKind::And, left, right } => {
                let mut f = self.facts_from(&left.value);
                f.extend(self.facts_from(&right.value));
                f
            }
            Expr::BinaryOp { op, left, right } if negate_op(*op).is_some() => {
                match (&left.value, &right.value) {
                    (Expr::Identifier(n), r) => self.const_eval(r).map(|v| vec![(n.clone(), *op, v)]).unwrap_or_default(),
                    (l, Expr::Identifier(n)) => self.const_eval(l).map(|v| vec![(n.clone(), flip_op(*op), v)]).unwrap_or_default(),
                    _ => vec![],
                }
            }
            _ => vec![],
        }
    }

    /// A contract as simple requirements: `x op bound` each.
    fn refinement_requirements(&self, r: &Refinement) -> Vec<(BinaryOpKind, ConstVal)> {
        match r {
            Refinement::Compare(op, bound) => self.const_eval(bound).map(|b| vec![(*op, b)]).unwrap_or_default(),
            Refinement::Range { start, end, inclusive } => {
                let mut v = Vec::new();
                if let Some(s) = self.const_eval(start) {
                    v.push((BinaryOpKind::Ge, s));
                }
                if let Some(e) = self.const_eval(end) {
                    v.push((if *inclusive { BinaryOpKind::Le } else { BinaryOpKind::Lt }, e));
                }
                v
            }
        }
    }

    /// Prove a contract at a call: a known value that breaks it is an error;
    /// one the compiler can't prove is checked when the program runs.
    fn check_contract(&mut self, fname: &str, index: usize, r: &Refinement, arg: &Expr) {
        let reqs = self.refinement_requirements(r);
        let desc_name = self
            .param_names
            .get(fname)
            .and_then(|ps| ps.get(index))
            .cloned()
            .unwrap_or_else(|| format!("argument {}", index));
        let desc = crate::driver::desugar::refinement_description(&desc_name, r);
        if let Some(v) = self.const_eval(arg) {
            for (op, bound) in &reqs {
                if compare_const(&v, *op, bound) == Some(false) {
                    self.errors.push(CompileError::new(format!(
                        "this call to '{}' breaks its rule: {}, but here it's {}",
                        fname, desc, v.text()
                    )));
                    return;
                }
            }
            if reqs.len() == self.requirement_count(r) {
                return; // proven
            }
        } else if let Expr::Identifier(n) = arg {
            let all = !reqs.is_empty()
                && reqs.len() == self.requirement_count(r)
                && reqs.iter().all(|(rop, b)| {
                    self.facts.iter().any(|(fname_, fop, a)| fname_ == n && fact_implies(*fop, a, *rop, b))
                });
            if all {
                return; // proven by what's known about the variable
            }
        }
        let note = format!(
            "'{}' calls '{}': {} — checked when the program runs",
            self.current_fn, fname, desc
        );
        if !self.runtime_checks.contains(&note) {
            self.runtime_checks.push(note);
        }
    }

    fn requirement_count(&self, r: &Refinement) -> usize {
        match r {
            Refinement::Compare(..) => 1,
            Refinement::Range { .. } => 2,
        }
    }

    /// Decision 15: conditions are Bool; there is no "truthiness".
    fn expect_bool(&mut self, t: &Type, what: &str) {
        let shown = self.shallow(t);
        let hint = match &shown {
            Type::Bool | Type::Unknown | Type::Error => return,
            Type::Var(_) => {
                let _ = self.check_type_equality(t, &Type::Bool);
                return;
            }
            Type::Option(_) | Type::Nil => "Compare it with nil instead, for example `x != nil`",
            Type::Int | Type::Float => "Compare it instead, for example `x != 0`",
            Type::String => "Compare it instead, for example `x != \"\"`",
            Type::Array(_) => "Check its length instead, for example `xs.length > 0`",
            _ => "Compare it to get true or false",
        };
        self.errors.push(CompileError::new(format!(
            "the condition of {} must be true or false (Bool), but this is {}. {}",
            what,
            self.type_display(&shown),
            hint
        )));
    }

    fn register_enum(&mut self, e: &Enum) {
        let enum_ty = Type::Named(e.name.clone(), vec![]);
        self.types.insert(e.name.clone(), enum_ty.clone());
        let mut names = Vec::new();
        for v in &e.variants {
            let mut fields = Vec::new();
            for f in &v.fields {
                let t = match &f.type_ann {
                    Some(t) => self.resolve_type_expr(t),
                    // Positional field written as a type: `Circle(Float)`.
                    None if self.types.contains_key(&f.name) => self.types[&f.name].clone(),
                    None => Type::Unknown,
                };
                fields.push(t);
            }
            names.push(v.name.clone());
            // Variants with fields are constructors: `Circle(2.0)`.
            if !fields.is_empty() && !self.functions.contains_key(&v.name) {
                self.functions.insert(
                    v.name.clone(),
                    FunctionSignature {
                        param_types: fields.clone(),
                        return_type: Box::new(enum_ty.clone()),
                        is_async: false,
                    },
                );
            }
            self.variants.insert(v.name.clone(), (e.name.clone(), fields));
        }
        self.enums.insert(e.name.clone(), names);
    }

    /// Check a `match` (or `switch`): bind each arm's pattern variables,
    /// require the arms to cover every case (decision 15), and give the match
    /// the arms' common type.
    fn check_match(&mut self, value_ty: &Type, arms: &[MatchArm]) -> Type {
        let want = std::mem::replace(&mut self.match_want, true);
        let mut catch_all = false;
        let mut covered: Vec<String> = Vec::new();
        let mut enum_name: Option<String> = match self.shallow(value_ty) {
            Type::Named(n, _) if self.enums.contains_key(&n) => Some(n),
            _ => None,
        };
        let mut arm_types: Vec<Type> = Vec::new();

        let moved_before = self.moved.clone();
        let mut moved_after = self.moved.clone();
        for arm in arms {
            self.moved = moved_before.clone();
            self.push_scope();
            match &arm.pattern {
                Pattern::Wildcard => catch_all = true,
                Pattern::Binding(name) => {
                    if let Some((en, fields)) = self.variants.get(name).cloned().filter(|(_, f)| f.is_empty()) {
                        // A unit variant: `case Red`.
                        let _ = fields;
                        enum_name.get_or_insert(en);
                        covered.push(name.clone());
                    } else if name == "none" {
                        covered.push("none".into());
                    } else {
                        catch_all = true;
                        self.declare(name, value_ty.clone(), BindKind::Let);
                    }
                }
                Pattern::EnumVariant { name, bindings } => {
                    let field_tys: Vec<Type> = if let Some((en, fields)) = self.variants.get(name).cloned() {
                        enum_name.get_or_insert(en.clone());
                        let _ = self.check_type_equality(value_ty, &Type::Named(en, vec![]));
                        fields
                    } else {
                        match (name.as_str(), self.shallow(value_ty)) {
                            ("ok", Type::Result(o, _)) => vec![*o],
                            ("err", Type::Result(_, e)) => vec![*e],
                            ("some", Type::Option(i)) => vec![*i],
                            _ => vec![],
                        }
                    };
                    for (i, b) in bindings.iter().enumerate() {
                        if b == "_" {
                            continue;
                        }
                        let t = field_tys.get(i).cloned().unwrap_or(Type::Unknown);
                        self.declare(b, t, BindKind::Let);
                    }
                    covered.push(name.clone());
                }
                Pattern::Literal(lit) => {
                    let lit_ty = match lit {
                        Literal::Int(_) => Type::Int,
                        Literal::Float(_) => Type::Float,
                        Literal::Bool(b) => {
                            covered.push(b.to_string());
                            Type::Bool
                        }
                        Literal::String(_) => Type::String,
                        Literal::Char(_) => Type::Char,
                        Literal::Nil => {
                            covered.push("none".into());
                            Type::Nil
                        }
                    };
                    if self.try_unify(&lit_ty, value_ty).is_err() {
                        self.errors.push(CompileError::new(format!(
                            "this case is {}, but the value being matched is {}",
                            self.type_display(&lit_ty),
                            self.type_display(value_ty)
                        )));
                    }
                }
                Pattern::OnlyType(_) => {}
            }
            self.want_block = want;
            let t = self.check_block(&arm.body).unwrap_or(Type::Nil);
            arm_types.push(t);
            self.pop_scope();
            moved_after.extend(self.moved.clone());
        }
        self.moved = moved_after;

        if !catch_all {
            let missing: Vec<String> = if let Some(en) = &enum_name {
                self.enums[en].iter().filter(|v| !covered.contains(v)).cloned().collect()
            } else {
                match self.shallow(value_ty) {
                    Type::Bool => ["true", "false"].iter().filter(|v| !covered.iter().any(|c| c == *v)).map(|v| v.to_string()).collect(),
                    Type::Result(_, _) => ["ok", "err"].iter().filter(|v| !covered.iter().any(|c| c == *v)).map(|v| format!("{}(...)", v)).collect(),
                    Type::Option(_) => {
                        let mut m = Vec::new();
                        if !covered.iter().any(|c| c == "some") { m.push("some(...)".to_string()); }
                        if !covered.iter().any(|c| c == "none") { m.push("nil".to_string()); }
                        m
                    }
                    _ => {
                        // ok/err or some/none patterns on a value not typed yet.
                        let has = |n: &str| covered.iter().any(|c| c == n);
                        if has("ok") || has("err") {
                            ["ok", "err"].iter().filter(|v| !has(v)).map(|v| format!("{}(...)", v)).collect()
                        } else if has("some") || has("none") {
                            ["some", "none"].iter().filter(|v| !has(v)).map(|v| v.to_string()).collect()
                        } else if has("true") && has("false") {
                            vec![]
                        } else {
                            vec!["every other value".to_string()]
                        }
                    }
                }
            };
            if !missing.is_empty() {
                let what = enum_name.clone().unwrap_or_else(|| self.type_display(value_ty));
                let list = missing.iter().map(|m| format!("`{}`", m)).collect::<Vec<_>>().join(", ");
                self.errors.push(CompileError::new(format!(
                    "this match on {} doesn't handle {}. Add a case for each, or `case _ =>` for the rest (`else` in a switch)",
                    what, list
                )));
            }
        }

        // The match's value: the arms' common type, if they agree.
        let mut result: Option<Type> = None;
        for t in arm_types {
            match &result {
                None => result = Some(t),
                Some(r) => {
                    let r = r.clone();
                    if self.try_unify(&t, &r).is_err() {
                        return Type::Unknown;
                    }
                }
            }
        }
        result.unwrap_or(Type::Nil)
    }

    fn is_numeric(t: &Type) -> bool {
        matches!(t, Type::Int | Type::Float)
    }

    /// Whether the expression being checked is used (read before checking
    /// any part of it).
    fn this_want(&mut self) -> bool {
        self.this_expr_want
    }

    fn check_expr(&mut self, expr: &Expr) -> Type {
        self.this_expr_want = std::mem::replace(&mut self.expr_want, true);
        let t = self.check_expr_inner(expr);
        // Remember each expression's type for the backends (keyed by address:
        // valid while the checked program isn't changed).
        self.expr_types.insert(expr as *const Expr as usize, t.clone());
        t
    }

    /// The type the checker worked out for an expression of the checked
    /// program, with every inferred part filled in. `Unknown` if not typed.
    pub fn type_of(&self, expr: &Expr) -> Type {
        match self.expr_types.get(&(expr as *const Expr as usize)) {
            Some(t) => self.resolve(t),
            None => Type::Unknown,
        }
    }

    fn check_expr_inner(&mut self, expr: &Expr) -> Type {
        match expr {
            Expr::Literal(lit) => match &lit.value {
                Literal::Int(_) => Type::Int,
                Literal::Float(_) => Type::Float,
                Literal::Bool(_) => Type::Bool,
                Literal::String(_) => Type::String,
                Literal::Char(_) => Type::Char,
                Literal::Nil => Type::Nil,
            },
            Expr::Identifier(name) if (name == "this" || name == "self") && self.current_class.is_some() => {
                Type::Named(self.current_class.clone().unwrap(), vec![])
            }
            Expr::Identifier(name) => {
                self.check_use(name);
                if self.lambda_throws.is_some() {
                    self.note_escape(name, "captures it in a lambda");
                }
                for scope in self.scopes.iter().rev() {
                    if let Some(ty) = scope.get(name) {
                        return ty.clone();
                    }
                }
                // In a method, the class's own field comes before the file's
                // top-level names (`main`'s variables among them).
                if let Some(ty) = self.class_fields.get(name) {
                    return ty.clone();
                }
                if let Some(sig) = self.functions.get(name).cloned() {
                    let (params, ret) = self.instantiate_sig(&sig);
                    let throws = self.throwing.contains(name);
                    return Type::Function(params, Box::new(ret), throws);
                }
                if let Some((en, fields)) = self.variants.get(name) {
                    if fields.is_empty() {
                        return Type::Named(en.clone(), vec![]);
                    }
                }
                if let Some((ty, _)) = self.globals.get(name) {
                    return ty.clone();
                }
                if !self.is_declared_elsewhere(name) {
                    let hint = self
                        .closest_name(name)
                        .map(|n| format!(" Did you mean `{}`?", n))
                        .unwrap_or_default();
                    self.errors.push(CompileError::new(format!(
                        "`{}` isn't defined.{}",
                        name, hint
                    )));
                    return Type::Error;
                }
                // Classes, imports and modules aren't typed yet.
                Type::Unknown
            }
            Expr::BinaryOp { op: BinaryOpKind::Coalesce, left, right } => {
                // `a ?? b`: a's value, or b when a is nil.
                let l = self.check_expr(&left.value);
                let r = self.check_expr(&right.value);
                match self.shallow(&l) {
                    Type::Option(inner) => {
                        // The default may be optional too (`a ?? b ?? 0`):
                        // what's inside it must fit, and the result may be nil.
                        let default = match self.shallow(&r) {
                            Type::Option(ri) => *ri,
                            Type::Nil => (*inner).clone(),
                            _ => r.clone(),
                        };
                        if let Err(msg) = self.check_type_equality(&default, &inner) {
                            self.errors.push(CompileError::new(format!(
                                "the default after `??` must fit the value before it: {}",
                                msg
                            )));
                        }
                        // `a ?? b` may still be nil when b may be.
                        if matches!(self.shallow(&r), Type::Option(_) | Type::Nil) { l } else { *inner }
                    }
                    Type::Nil => r,
                    _ => l,
                }
            }
            Expr::BinaryOp { op, left, right } => {
                let l = self.check_expr(&left.value);
                // `r != nil && use(r)`: on the right, `r` isn't optional (and
                // after `r == nil ||` it isn't either).
                let narrowed = match op {
                    BinaryOpKind::And => self.nil_checks(&left.value, true),
                    BinaryOpKind::Or => self.nil_checks(&left.value, false),
                    _ => vec![],
                };
                let r = if narrowed.is_empty() {
                    self.check_expr(&right.value)
                } else {
                    self.push_scope();
                    self.narrow(&narrowed);
                    let r = self.check_expr(&right.value);
                    self.pop_scope();
                    r
                };
                match op {
                    BinaryOpKind::Eq
                    | BinaryOpKind::Ne
                    | BinaryOpKind::Lt
                    | BinaryOpKind::Gt
                    | BinaryOpKind::Le
                    | BinaryOpKind::Ge
                    | BinaryOpKind::And
                    | BinaryOpKind::Or => {
                        if matches!(op, BinaryOpKind::Eq | BinaryOpKind::Ne) {
                            self.check_comparable(&l, &r);
                        }
                        if matches!(op, BinaryOpKind::And | BinaryOpKind::Or) {
                            let word = if *op == BinaryOpKind::And { "`and`" } else { "`or`" };
                            self.expect_bool(&l, word);
                            self.expect_bool(&r, word);
                        }
                        return Type::Bool;
                    }
                    _ => {}
                }
                let l = self.shallow(&l);
                let r = self.shallow(&r);
                // `-`, `*`, `/` and `%` take numbers: "a" - 1 stopped the program
                // natively but gave NaN on the web.
                if matches!(op, BinaryOpKind::Sub | BinaryOpKind::Mul | BinaryOpKind::Div | BinaryOpKind::Mod) {
                    let not_number = |t: &Type| matches!(t, Type::String | Type::Bool | Type::Array(_) | Type::Record(_) | Type::Nil | Type::Option(_));
                    if not_number(&l) || not_number(&r) {
                        let (verb, joiner) = match op {
                            BinaryOpKind::Sub => ("subtract", "from"),
                            BinaryOpKind::Mul => ("multiply", "by"),
                            BinaryOpKind::Div => ("divide", "by"),
                            _ => ("take the remainder of", "by"),
                        };
                        let (first, second) = if *op == BinaryOpKind::Sub { (&r, &l) } else { (&l, &r) };
                        let optional = matches!(l, Type::Option(_)) || matches!(r, Type::Option(_));
                        self.errors.push(CompileError::new(format!(
                            "can't {} {} {} {}: `{}` works on numbers{}",
                            verb,
                            self.type_display(first),
                            joiner,
                            self.type_display(second),
                            match op { BinaryOpKind::Sub => "-", BinaryOpKind::Mul => "*", BinaryOpKind::Div => "/", _ => "%" },
                            if optional { " (this may be nil: give a default with `??`)" } else { "" }
                        )));
                        return Type::Unknown;
                    }
                }
                match (&l, &r) {
                    (Type::Int, Type::Int) => Type::Int,
                    (Type::Float, _) | (_, Type::Float) if Self::is_numeric(&l) && Self::is_numeric(&r) => Type::Float,
                    (Type::Array(li), Type::Array(ri)) if *op == BinaryOpKind::Add => {
                        let (li, ri) = (li.clone(), ri.clone());
                        if let Err(msg) = self.check_type_equality(&ri, &li) {
                            self.errors.push(CompileError::new(format!(
                                "can't join {} and {} with `+`: {}",
                                self.type_display(&l),
                                self.type_display(&r),
                                msg
                            )));
                        }
                        Type::Array(li)
                    }
                    // Text joined with anything is text: "x = " + 1.5 is a String.
                    (Type::String, _) | (_, Type::String) if *op == BinaryOpKind::Add => Type::String,
                    (Type::Float, _) | (_, Type::Float) => Type::Float,
                    (Type::Bool, Type::Bool) => Type::Bool,
                    (Type::String, _) | (_, Type::String) => Type::String,
                    // One side not known yet: the result has the other side's numeric type.
                    (Type::Var(_), t) | (t, Type::Var(_)) if Self::is_numeric(t) => t.clone(),
                    _ => Type::Unknown,
                }
            }
            Expr::UnaryOp { op, operand } => {
                let t = self.check_expr(&operand.value);
                match op {
                    UnaryOpKind::Not => {
                        self.expect_bool(&t, "`not`");
                        Type::Bool
                    }
                    UnaryOpKind::Neg => t,
                }
            }
            Expr::Call { callee, args } => {
                if let Expr::Identifier(name) = &callee.value {
                    if name == "__spawn" && !args.is_empty() {
                        return self.check_spawn(args);
                    }
                }
                // `not(x)` is the word form of `!x`.
                if let Expr::Identifier(name) = &callee.value {
                    if name == "not" && args.len() == 1 && !self.functions.contains_key("not") {
                        let t = self.check_expr(&args[0].value);
                        self.expect_bool(&t, "`not`");
                        return Type::Bool;
                    }
                }
                // `Car("Toyota", "Prius")` builds a Car.
                if let Expr::Identifier(name) = &callee.value {
                    let shadowed = self.lookup(name).is_some() || self.functions.contains_key(name);
                    if !shadowed && self.class_infos.contains_key(name) {
                        return self.check_construct(name, args);
                    }
                }
                // A named function with a known signature: instantiate it for
                // this call and check every argument against it.
                let known_sig = if let Expr::Identifier(name) = &callee.value {
                    let shadowed = self.scopes.iter().any(|s| s.contains_key(name));
                    if shadowed { None } else { self.functions.get(name).cloned() }
                } else {
                    None
                };

                if let Some(sig) = known_sig {
                    let (params, ret) = self.instantiate_sig(&sig);
                    let fname = self.identifier_name(&callee.value).unwrap_or_else(|| "?".to_string());
                    if self.throwing.contains(&fname) {
                        self.throws_here(|this| format!(
                            "'{}' can throw, so '{}' must handle it: call it inside try/catch, or mark '{}' with `throws`",
                            fname, this.current_fn, this.current_fn
                        ));
                    }
                    if let Some(&n) = self.arity.get(&fname) {
                        if args.len() != n {
                            self.errors.push(CompileError::new(format!(
                                "`{}` takes {} argument{}, but this call gives {}",
                                fname,
                                n,
                                if n == 1 { "" } else { "s" },
                                args.len()
                            )));
                        }
                    }
                    let contracts = self.refinements.get(&fname).cloned();
                    for (i, arg) in args.iter().enumerate() {
                        let arg_ty = self.check_expr(&arg.value);
                        if let Expr::Identifier(a) = &arg.value {
                            if let Some((BindKind::Only { .. }, _)) = self.lookup_kind(a) {
                                self.lends.push((fname.clone(), i, a.clone(), self.current_fn.clone()));
                            }
                        }
                        let rest_item = self.rest_at.get(&fname).filter(|&&r| i >= r).and_then(|&r| match params.get(r).map(|t| self.shallow(t)) {
                            Some(Type::Array(item)) => Some(*item),
                            _ => None,
                        });
                        if let Some(param_ty) = rest_item.as_ref().or(if self.rest_at.get(&fname).is_some_and(|&r| i >= r) { None } else { params.get(i) }) {
                            self.check_throwing_arg(&arg_ty, param_ty, &format!("argument {} of '{}'", i, fname));
                            if let Err(msg) = self.check_type_equality(&arg_ty, param_ty) {
                                self.errors.push(CompileError::new(format!(
                                    "argument {} of call to '{}': {}",
                                    i, fname, msg
                                )));
                            }
                        }
                        if let Some(Some(r)) = contracts.as_ref().and_then(|c| c.get(i)) {
                            self.check_contract(&fname, i, r, &arg.value);
                        }
                    }
                    return ret;
                }

                // Calling a value: a lambda, a parameter, a variable.
                let callee_ty = self.check_expr(&callee.value);
                let arg_tys: Vec<Type> = args.iter().map(|a| self.check_expr(&a.value)).collect();
                match self.shallow(&callee_ty) {
                    Type::Function(params, ret, throws) => {
                        if throws {
                            let name = self.identifier_name(&callee.value).map(|n| format!("'{}'", n)).unwrap_or_else(|| "this function".to_string());
                            self.throws_here(|this| format!(
                                "{} can throw, so '{}' must handle it: call it inside try/catch, or mark '{}' with `throws`",
                                name, this.current_fn, this.current_fn
                            ));
                        }
                        if params.len() == arg_tys.len() {
                            for (i, (arg_ty, param_ty)) in arg_tys.iter().zip(params.iter()).enumerate() {
                                self.check_throwing_arg(arg_ty, param_ty, &format!("argument {}", i));
                                if let Err(msg) = self.check_type_equality(arg_ty, param_ty) {
                                    self.errors.push(CompileError::new(format!(
                                        "argument {} of call to {}: {}",
                                        i,
                                        self.identifier_name(&callee.value)
                                            .map(|n| format!("'{}'", n))
                                            .unwrap_or_else(|| "this function".to_string()),
                                        msg
                                    )));
                                }
                            }
                        }
                        *ret
                    }
                    Type::Var(id) => {
                        // A parameter used as a function: it must be one.
                        let ret = self.fresh();
                        let fn_ty = Type::Function(arg_tys, Box::new(ret.clone()), false);
                        let _ = self.bind(id, &fn_ty);
                        ret
                    }
                    _ => Type::Unknown,
                }
            }
            Expr::MethodCall { object, method, args } => {
                if let Expr::Identifier(m) = &object.value {
                    if self.is_module_name(m) {
                        return self.check_std_call(m, method, args);
                    }
                }
                if let Expr::Identifier(c) = &object.value {
                    if method == "new" && self.lookup(c).is_none() && self.class_infos.contains_key(c) {
                        return self.check_construct(c, args);
                    }
                }
                let before = self.errors.len();
                let obj_ty = self.check_expr(&object.value);
                // `dayjs.format()` with no `dayjs`: likely a library the project hasn't got.
                if let Expr::Identifier(m) = &object.value {
                    let plain = format!("`{}` isn't defined.", m);
                    if self.errors.len() == before + 1 && self.errors[before].message == plain {
                        self.errors[before] = CompileError::new(format!(
                            "`{m}` isn't defined. If it's a library, add it with `elysium add {m}` (it ports the npm package `{m}` to Elysium if its license allows), then `import \"#/{m}\" as {m}`."
                        ));
                    }
                }
                if let Some(msg) = self.maybe_nil(&object.value, &obj_ty, &format!(".{}()", method)) {
                    for arg in args {
                        self.check_expr(&arg.value);
                    }
                    self.errors.push(CompileError::new(msg));
                    return Type::Error;
                }
                let tried = self.errors.len();
                let found = match self.check_value_method(&obj_ty, method, args) {
                    Some(t) => Some(t),
                    None => self.check_plain_method(&obj_ty, method, args),
                };
                if let Some(t) = found {
                    // `screen.width()` where a state or variable `screen` hides the module.
                    if let Expr::Identifier(name) = &object.value {
                        let module_has = super::stdlib::signature(name, method).is_some()
                            || crate::driver::imports::STD_MODULES.iter().any(|(m, _)| m == name);
                        if self.errors.len() > tried && module_has && self.lookup(name).is_some() {
                            self.errors.truncate(tried);
                            self.errors.push(CompileError::new(format!(
                                "`{name}` here is your own `{name}` ({}), which hides the `{name}` module, so `{name}.{method}()` isn't the module's. Give yours another name (for example `{name}Name` or `current{}`)",
                                self.type_display(&obj_ty),
                                name[..1].to_uppercase() + &name[1..]
                            )));
                        }
                    }
                    return t;
                }
                if let Type::Named(c, _) = self.shallow(&obj_ty) {
                    if self.class_infos.contains_key(&c) {
                        return self.check_class_method(&c, method, args);
                    }
                }
                for arg in args {
                    self.check_expr(&arg.value);
                }
                // Class methods aren't typed yet.
                Type::Unknown
            }
            Expr::IfThenElse {
                condition,
                then_expr,
                else_expr,
            } => {
                let cond = self.check_expr(&condition.value);
                self.expect_bool(&cond, "`if`");
                // `if o != nil { o.wall } else { "" }`: as in an `if` statement.
                let present = self.nil_checks(&condition.value, true);
                let absent = self.nil_checks(&condition.value, false);
                self.push_scope();
                self.narrow(&present);
                let then_ty = self.check_expr(&then_expr.value);
                self.pop_scope();
                self.push_scope();
                self.narrow(&absent);
                let else_ty = else_expr.as_ref().map(|e| self.check_expr(&e.value)).unwrap_or(Type::Nil);
                self.pop_scope();
                if self.try_unify(&else_ty, &then_ty).is_ok() { then_ty } else { Type::Unknown }
            }
            Expr::Lambda { params, body } => {
                // (Taken now: a lambda inside this one gets its own.)
                let given = self.lambda_params.take().unwrap_or_default();
                let mut param_types = Vec::new();
                for (i, p) in params.iter().enumerate() {
                    let t = match &p.type_ann {
                        Some(t) => self.resolve_type_expr(t),
                        None => given.get(i).cloned().unwrap_or_else(|| self.fresh()),
                    };
                    param_types.push(t);
                }
                // A lambda has its own scope and its own `return`s.
                let prev_expected = self.expected_return.take();
                let prev_saw = self.saw_return;
                // It may run later, outside the `try` it's written in: what
                // it throws and doesn't catch itself goes in its type.
                let prev_lambda = self.lambda_throws.replace(false);
                let prev_try = std::mem::replace(&mut self.try_depth, 0);
                self.push_scope();
                for (p, t) in params.iter().zip(param_types.iter()) {
                    self.declare(&p.name, t.clone(), BindKind::Param);
                }
                let ret_ty = self.check_expr(&body.value);
                self.pop_scope();
                let throws = self.lambda_throws.unwrap_or(false);
                self.lambda_throws = prev_lambda;
                self.try_depth = prev_try;
                self.expected_return = prev_expected;
                self.saw_return = prev_saw;
                Type::Function(param_types, Box::new(ret_ty), throws)
            }
            Expr::Block(block) => {
                self.want_block = self.this_want();
                self.check_block(block).unwrap_or(Type::Nil)
            }
            Expr::Array(items) => {
                if items.is_empty() {
                    return Type::Array(Box::new(self.fresh()));
                }
                // Elements of different types make an array of their union.
                let mut members: Vec<Type> = Vec::new();
                for item in items {
                    let t = self.check_expr(&item.value);
                    self.note_move(&item.value, "put into an array");
                    let fits = members.clone().iter().any(|m| self.try_unify(&t, m).is_ok());
                    if !fits {
                        members.push(t);
                    }
                }
                if members.len() == 1 {
                    Type::Array(Box::new(members.remove(0)))
                } else {
                    Type::Array(Box::new(Type::Union(members)))
                }
            }
            Expr::Tuple(items) => Type::Tuple(items.iter().map(|i| self.check_expr(&i.value)).collect()),
            Expr::Record(fields) => {
                let mut map = std::collections::HashMap::new();
                for (name, expr) in fields {
                    let t = self.check_expr(&expr.value);
                    self.note_move(&expr.value, "put into a record");
                    map.insert(name.clone(), t);
                }
                Type::Record(map)
            }
            Expr::Index { target, index } => {
                let target_ty = self.check_expr(&target.value);
                let index_ty = self.check_expr(&index.value);
                match self.shallow(&target_ty) {
                    Type::Array(inner) => {
                        if let Err(msg) = self.check_type_equality(&index_ty, &Type::Int) {
                            self.errors.push(CompileError::new(format!(
                                "an array index must be an Int: {}",
                                msg
                            )));
                        }
                        *inner
                    }
                    Type::String => Type::String,
                    _ => Type::Unknown,
                }
            }
            Expr::MemberAccess { target, field } => {
                if let Expr::Identifier(m) = &target.value {
                    if self.is_module_name(m) {
                        return Type::Unknown; // `math.pi`
                    }
                }
                let target_ty = self.check_expr(&target.value);
                if let Some(msg) = self.maybe_nil(&target.value, &target_ty, &format!(".{}", field)) {
                    self.errors.push(CompileError::new(msg));
                    return Type::Error;
                }
                match self.shallow(&target_ty) {
                    Type::String | Type::Array(_) if field == "length" => Type::Int,
                    Type::Record(fields) => match fields.get(field) {
                        Some(t) => t.clone(),
                        None => {
                            self.errors.push(CompileError::new(format!(
                                "no field `{}` on {}",
                                field,
                                self.type_display(&target_ty)
                            )));
                            Type::Error
                        }
                    },
                    Type::Named(c, _) if self.class_infos.contains_key(&c) => self.check_class_field(&c, field),
                    // Modules and built-in properties aren't typed yet.
                    _ => Type::Unknown,
                }
            }
            Expr::Range { start, end, .. } => {
                self.check_expr(&start.value);
                self.check_expr(&end.value);
                Type::Array(Box::new(Type::Int))
            }
            Expr::Spread(inner) => self.check_expr(&inner.value),
            Expr::BcAnnotation { expr, .. } => self.check_expr(&expr.value),
            Expr::ErrorPropagate(inner) => {
                let ty = self.check_expr(&inner.value);
                match self.shallow(&ty) {
                    Type::Result(ok, _) => *ok,
                    Type::Option(inner) => *inner,
                    Type::Var(_) | Type::Unknown | Type::Error => Type::Unknown,
                    other => {
                        self.errors.push(CompileError::new(format!(
                            "`?` works on a Result or an Option, but this is {}",
                            self.type_display(&other)
                        )));
                        Type::Error
                    }
                }
            }
            Expr::Await(inner) => {
                if !self.in_async {
                    self.errors.push(crate::error::CompileError::new(
                        "`await` used outside of async function".to_string(),
                    ));
                }
                let ty = self.check_expr(&inner.value);
                match self.shallow(&ty) {
                    Type::Future(inner_ty) => *inner_ty,
                    Type::Var(_) | Type::Unknown | Type::Error => Type::Unknown,
                    // A call to an `async func` has the type it returns, and
                    // awaiting a value that's already there gives the value.
                    other => other,
                }
            }
            Expr::MatchExpression { value, arms } => {
                let want = self.this_want();
                let value_ty = self.check_expr(&value.value);
                self.match_want = want;
                self.check_match(&value_ty, arms)
            }
            Expr::Is { value, .. } => {
                self.check_expr(&value.value);
                Type::Bool
            }
        }
    }

    pub fn into_errors(self) -> Vec<CompileError> {
        self.errors
    }
}

/// `e`, said to be in `span` unless it already says where it is.
/// Whether running a block always ends in a value, a `return` or a `throw`
/// (its last statement does, every way through it), rather than reaching
/// its end with nothing.
fn block_ends(b: &Block) -> bool {
    let Some(last) = b.statements.last() else { return false };
    match &last.value {
        Stmt::Return(_) | Stmt::Throw(_) | Stmt::Expr(_) | Stmt::Match(_) => true,
        Stmt::If(i) => match &i.value.else_block {
            Some(e) => block_ends(&i.value.then_block) && block_ends(e),
            None => false,
        },
        Stmt::TryCatch(t) => block_ends(&t.value.try_block) && block_ends(&t.value.catch_block),
        Stmt::While(_) => ends_in_endless_loop(b),
        Stmt::Let(_) | Stmt::Assign(_) | Stmt::For(_) | Stmt::Break(_) | Stmt::Continue(_) => false,
        // Anything else (a test, a bench, platform code): not judged here.
        _ => true,
    }
}

/// `while true { ... }` with no `break` out of it as the block's last
/// statement: the block never reaches its end.
fn ends_in_endless_loop(b: &Block) -> bool {
    fn breaks(b: &Block) -> bool {
        b.statements.iter().any(|s| match &s.value {
            Stmt::Break(_) => true,
            Stmt::If(i) => breaks(&i.value.then_block) || i.value.else_block.as_ref().is_some_and(breaks),
            Stmt::TryCatch(t) => breaks(&t.value.try_block) || breaks(&t.value.catch_block),
            Stmt::Match(m) => m.value.arms.iter().any(|a| breaks(&a.body)),
            // A `break` inside an inner loop leaves that loop only.
            _ => false,
        })
    }
    match b.statements.last().map(|s| &s.value) {
        Some(Stmt::While(w)) => matches!(&w.value.condition.value, Expr::Literal(l) if matches!(l.value, Literal::Bool(true))) && !breaks(&w.value.body),
        _ => false,
    }
}

/// The type names a written type uses: `[Map<K, V>]` gives Map, K and V.
fn type_names(t: &TypeExpr, out: &mut Vec<String>) {
    match t {
        TypeExpr::Named(n) => out.push(n.clone()),
        TypeExpr::Generic(n, ps) => {
            out.push(n.clone());
            ps.iter().for_each(|p| type_names(p, out));
        }
        TypeExpr::Array(x) | TypeExpr::Option(x) => type_names(x, out),
        TypeExpr::Result(a, b) => {
            type_names(a, out);
            type_names(b, out);
        }
        TypeExpr::Union(ts) | TypeExpr::Tuple(ts) => ts.iter().for_each(|x| type_names(x, out)),
        TypeExpr::Function(ps, r, _) => {
            ps.iter().for_each(|p| type_names(p, out));
            type_names(r, out);
        }
        TypeExpr::Record(fs) => fs.iter().for_each(|(_, x)| type_names(x, out)),
        TypeExpr::Infer => {}
    }
}

/// Every `let x: T` in a block, with the statement's place, looking into
/// nested blocks, loops, `if`s and `try`s.
fn lets_with_types<'a>(b: &'a Block, out: &mut Vec<(&'a TypeExpr, &'a SourceSpan)>) {
    for st in &b.statements {
        match &st.value {
            Stmt::Let(l) => {
                if let Some(t) = &l.value.type_ann {
                    out.push((t, &st.span));
                }
            }
            Stmt::If(i) => {
                lets_with_types(&i.value.then_block, out);
                if let Some(e) = &i.value.else_block {
                    lets_with_types(e, out);
                }
            }
            Stmt::While(w) => lets_with_types(&w.value.body, out),
            Stmt::For(f) => lets_with_types(&f.value.body, out),
            Stmt::TryCatch(t) => {
                lets_with_types(&t.value.try_block, out);
                lets_with_types(&t.value.catch_block, out);
            }
            _ => {}
        }
    }
}

fn placed(mut e: CompileError, span: &SourceSpan) -> CompileError {
    if e.span.is_none() {
        e.span = Some(span.clone());
    }
    e
}

#[cfg(test)]
mod tests {
    use super::*;

    fn check_src(src: &str) -> std::result::Result<(), CompileError> {
        let mut p = crate::parser::Parser::new(src);
        let program = p.parse_program().expect("parse failed");
        let mut tc = TypeChecker::new();
        tc.check_program(&program)
    }

    fn assert_ok(src: &str) {
        let result = check_src(src);
        assert!(result.is_ok(), "expected Ok, got {:?}", result);
    }

    #[test]
    fn a_variable_that_hides_a_module_is_named_in_the_error() {
        let e = check_src("func main() {\n    let screen = \"home\"\n    print(screen.width())\n}\n").unwrap_err();
        assert!(e.message.contains("hides the `screen` module"), "{}", e.message);
        // Its own methods still work.
        assert_ok("func main() {\n    let screen = \"home\"\n    print(screen.length)\n}\n");
    }

    // ----- Spec items are ignored -----

    #[test]
    fn a_block_that_ends_with_a_let_has_no_value() {
        assert_ok("func flip() -> Bool { true }\nfunc goBack() -> Nil {\n    if flip() {\n        let went = flip()\n    } else {\n        print(\"no\")\n    }\n}\nfunc one() -> Nil {\n    let went = flip()\n}");
    }

    #[test]
    fn test_type_check_spec_is_ok() {
        assert_ok(r##"spec "math" { feat "add" { expect 1 + 1 == 2 } }"##);
    }

    #[test]
    fn test_type_check_describe_is_ok() {
        assert_ok(r##"describe "suite" { it "pass" { expect true } }"##);
    }

    #[test]
    fn test_type_check_todo_is_ok() {
        assert_ok("func f() { todo }");
    }

    #[test]
    fn test_type_check_todo_with_message_is_ok() {
        assert_ok(r##"func f() { todo "fix this" }"##);
    }

    #[test]
    fn test_type_check_question_is_ok() {
        assert_ok("func f() { question }");
    }

    #[test]
    fn test_type_check_bench_is_ok() {
        assert_ok("func f() { bench { let x = 1 } }");
    }

    #[test]
    fn test_type_check_bm_is_ok() {
        assert_ok("func f() { bm { let x = 42 } }");
    }

    #[test]
    fn test_type_check_expect_is_ok() {
        assert_ok("func f() { expect 1 + 2 == 3 }");
    }

    #[test]
    fn test_type_check_import_is_ok() {
        assert_ok(r##"import "foo.ely""##);
    }

    #[test]
    fn test_type_check_import_as_is_ok() {
        assert_ok(r##"import "foo.ely" as mymod"##);
    }

    // ----- Combined -----

    #[test]
    fn test_type_check_spec_with_bench() {
        assert_ok(r##"
            spec "perf" {
                feat "fib" { bench { let x = 1 } }
            }
        "##);
    }

    // ===== Union type tests =====

    #[test]
    fn test_union_type_annotation_pass() {
        // Int is in the union String | Int, so this should pass
        assert_ok("func f() { let x: String | Int = 42 }");
    }

    #[test]
    fn test_union_type_annotation_string_pass() {
        assert_ok("func f() { let x: String | Int = \"hello\" }");
    }

    #[test]
    fn test_union_type_annotation_fail() {
        // Bool is NOT in the union String | Int
        let result = check_src("func f() { let x: String | Int = true }");
        assert!(result.is_err(), "expected Err for bool in String|Int union");
    }

    #[test]
    fn test_union_type_annotation_nil_pass() {
        assert_ok("func f() { let x: String | Nil = nil }");
    }

    // ===== Record type tests =====

    #[test]
    fn test_record_type_annotation_syntax() {
        // The parser should parse { name: String, age: Int } as a record type expr
        assert_ok("func f() { let x: { name: String } }");
    }

    // ===== TypeAlias tests =====

    #[test]
    fn test_typealias_registration() {
        assert_ok(r##"
            typealias MyInt = Int
            func f() { let x: MyInt = 42 }
        "##);
    }

    #[test]
    fn test_typealias_union() {
        assert_ok(r##"
            typealias MyUnion = String | Int
            func f() { let x: MyUnion = 42 }
        "##);
    }

    #[test]
    fn test_typealias_fail_type_mismatch() {
        let result = check_src(r##"
            typealias MyInt = Int
            func f() { let x: MyInt = "hello" }
        "##);
        assert!(result.is_err(), "expected Err for typealias mismatch");
    }

    // ===== Unify / return type tests =====

    #[test]
    fn test_return_type_pass() {
        assert_ok("func f() -> Int { return 42 }");
    }

    #[test]
    fn test_return_type_fail() {
        let result = check_src("func f() -> Int { return \"hello\" }");
        assert!(result.is_err(), "expected Err for return type mismatch");
    }

    #[test]
    fn test_return_type_union_pass() {
        assert_ok("func f() -> String | Int { return 42 }");
    }

    #[test]
    fn test_return_type_union_string_pass() {
        assert_ok("func f() -> String | Int { return \"ok\" }");
    }

    // ===== Function call argument check tests =====

    #[test]
    fn test_arg_type_check_pass() {
        assert_ok("func add(a: Int, b: Int) -> Int { return a + b } func f() { let x = add(1, 2) }");
    }

    #[test]
    fn test_unify_with_record_type_mismatch() {
        // Nil is not a Record, so this should fail
        let result = check_src("func f() { let x: { name: String } = nil }");
        assert!(result.is_err(), "expected Err for Nil vs Record mismatch");
    }

    // ===== Inference (decision 13): type variables, no "matches anything" =====

    fn assert_err(src: &str, needle: &str) {
        match check_src(src) {
            Ok(()) => panic!("expected an error containing {:?}, but it passed:\n{}", needle, src),
            Err(e) => {
                let msg = format!("{:?}", e);
                assert!(msg.contains(needle), "expected error containing {:?}, got {}", needle, msg);
            }
        }
    }

    #[test]
    fn test_infer_return_type_flows_to_caller() {
        // Before: an unannotated function returned "anything".
        assert_err(
            "func g() { return 1 } func f() { let s: String = g() }",
            "type mismatch",
        );
    }

    #[test]
    fn test_infer_return_type_before_definition() {
        // The caller comes first in the file; the callee's type still flows.
        assert_err(
            "func f() { let s: String = g() } func g() { return 1 }",
            "type mismatch",
        );
    }

    #[test]
    fn test_infer_param_from_use() {
        // `x` goes to a Float parameter, so `g` takes a Float.
        assert_err(
            "func g(x) { __math_sqrt(x) } func f() { g(\"a\") }",
            "argument 0 of call to 'g'",
        );
    }

    #[test]
    fn test_unannotated_returns_must_agree() {
        assert_err(
            "func f(c: Bool) { if c { return 1 } return \"a\" }",
            "return type mismatch in 'f'",
        );
    }

    #[test]
    fn test_early_return_checked_against_annotation() {
        assert_err(
            "func f(c: Bool) -> Int { if c { return \"a\" } return 1 }",
            "return type mismatch in 'f'",
        );
    }

    #[test]
    fn test_comparison_is_bool() {
        assert_ok("func f() { let b: Bool = 1 < 2 }");
        assert_ok("func f(a: Int) { let b: Bool = a == 3 and true }");
        assert_ok("func f() { let b: Bool = not(false) }");
    }

    #[test]
    fn test_let_is_immutable() {
        assert_err("func f() { let x = 1  x = 2 }", "`x` is a `let`, so it can't be changed");
        assert_err("func f(n: Int) { n = 2 }", "`n` is a parameter");
        assert_err("func f() { for i in 0...3 { i = 5 } }", "`i` is the loop variable");
        assert_ok("func f() { var x = 1  x = 2 }");
    }

    #[test]
    fn test_deferred_let() {
        assert_ok("func f(c: Bool) { let x: Int  if c { x = 1 } else { x = 2 } }");
        assert_err("func f() { let x: Int  x = 1  x = 2 }", "already has its value");
        assert_err("func f() { let x: Int  while true { x = 1 } }", "inside a loop");
    }

    #[test]
    fn test_assignment_type_checked() {
        assert_err("func f() { var x = 1  x = \"a\" }", "can't assign String to `x`");
        // Inside `if p != nil`, p may still be set back to nil; then it's optional again.
        assert_ok("class P { let n: Int }\nfunc f(start: P?) {\n    var p = start\n    if p != nil {\n        print(p.n)\n        p = nil\n    }\n}\n");
        assert_err("class P { let n: Int }\nfunc f(start: P?) {\n    var p = start\n    if p != nil {\n        p = nil\n        print(p.n)\n    }\n}\n", "");
        assert_ok("func f() { var x = 1  x = 2 }");
    }

    #[test]
    fn test_let_without_value_needs_one() {
        assert_err("func f() { let x }", "can't work out the type of `x`");
        assert_ok("func f() { var x  x = 3 }");
        assert_ok("func f() { let x: Int }");
    }

    #[test]
    fn test_generic_function_per_call() {
        assert_ok("func id<T>(x: T) -> T { x } func f() { let a: Int = id(1)  let b: String = id(\"s\") }");
        assert_err("func id<T>(x: T) -> T { x } func f() { let c: String = id(1) }", "type mismatch");
    }

    #[test]
    fn test_unannotated_function_is_generic_at_call_sites() {
        assert_ok("func id(x) { x } func f() { let a: Int = id(1)  let b: String = id(\"s\") }");
    }

    #[test]
    fn test_lambda_called_with_wrong_type() {
        assert_err(
            "func f() { let g = (x: Int) -> x + 1  g(\"a\") }",
            "argument 0 of call to 'g'",
        );
    }

    #[test]
    fn test_record_field_types() {
        assert_err("func f() { let p = { \"name\": \"a\" }  let n: Int = p.name }", "type mismatch");
        assert_err("func f() { let p = { \"name\": \"a\" }  let n = p.age }", "no field `age`");
        assert_err("func f() { let x: { name: String } = { \"name\": 1 } }", "type mismatch");
    }

    #[test]
    fn test_array_index_and_elements() {
        assert_err("func f() { let xs = [1, 2]  let s: String = xs[0] }", "type mismatch");
        assert_err("func f() { let xs = [1, 2]  let v = xs[\"a\"] }", "array index must be an Int");
        assert_ok("func f() { let xs: [Int | String] = [1, \"a\"] }");
    }

    #[test]
    fn test_for_loop_variable_typed() {
        assert_err("func f() { for x in [1, 2] { let s: String = x } }", "type mismatch");
        assert_err("func f() { for i in 0...3 { let s: String = i } }", "type mismatch");
    }

    #[test]
    fn test_question_mark_needs_result() {
        assert_err("func f() { let x = 1  let y = x? }", "`?` works on a Result or an Option");
    }

    #[test]
    fn test_lambda_forms_parse_and_check() {
        // Inferred parameter, both arrows, several parameters.
        assert_err("func f() { let g = (x) -> __math_sqrt(x)  g(\"a\") }", "argument 0 of call to 'g'");
        assert_ok("func f() { let add = (a, b) => a + b  let n: Int = add(1, 2) }");
        assert_err("func f() { let add = (a: Int, b: Int) -> a + b  let s: String = add(1, 2) }", "type mismatch");
        assert_ok("func f() { let k = () -> 42  let n: Int = k() }");
        // Still a parenthesized expression or a tuple when there's no arrow.
        assert_ok("func f(x: Int) { let y: Int = (x) + 1  let t = (x, 2) }");
    }

    #[test]
    fn test_optional_values() {
        // nil and plain values fit an optional; an optional doesn't fit a plain type.
        assert_ok("func f() { let a: Int? = nil  let b: Int? = 3 }");
        assert_err("func f(a: Int?) { let b: Int = a }", "this may be nil");
        // `var x = nil` learns its type from later assignments.
        assert_ok("func f() { var g = nil  g = 3  g = 4 }");
        assert_err("func f() { var g = nil  g = 3  g = \"a\" }", "can't assign String to `g`");
        assert_err("func f() { var g = nil  g = 3  let n: Int = g }", "this may be nil");
    }

    const SHAPE: &str = "enum Shape {\n Circle(radius: Float)\n Rectangle(width: Float, height: Float)\n Dot\n}\n";

    #[test]
    fn test_match_enum_exhaustive() {
        assert_ok(&format!("{}func area(s: Shape) -> Float {{ match s {{\n case Circle(r) => 3.14 * r * r\n case Rectangle(w, h) => w * h\n case Dot => 0.0\n }} }}", SHAPE));
        assert_err(&format!("{}func area(s: Shape) -> Float {{ match s {{\n case Circle(r) => 3.14 * r * r\n case Dot => 0.0\n }} }}", SHAPE), "doesn't handle `Rectangle`");
        assert_ok(&format!("{}func area(s: Shape) -> Float {{ match s {{\n case Circle(r) => r\n case _ => 0.0\n }} }}", SHAPE));
    }

    #[test]
    fn test_match_pattern_variables_typed() {
        assert_err(&format!("{}func f(s: Shape) {{ match s {{\n case Circle(r) => {{ let t: String = r }}\n case _ => {{ }}\n }} }}", SHAPE), "type mismatch");
        assert_ok(&format!("{}func f() {{ let s = Circle(1.0)  let d = Dot }}", SHAPE));
        assert_err(&format!("{}func f() {{ let s = Circle(\"a\") }}", SHAPE), "argument 0 of call to 'Circle'");
    }

    #[test]
    fn test_match_bool_and_literals() {
        assert_ok("func f(b: Bool) { match b {\n case true => print(1)\n case false => print(2)\n } }");
        assert_err("func f(b: Bool) { match b {\n case true => print(1)\n } }", "doesn't handle `false`");
        assert_err("func f(n: Int) { match n {\n case 1 => print(1)\n } }", "doesn't handle `every other value`");
        assert_err("func f(n: Int) { match n {\n case \"a\" => print(1)\n case _ => print(2)\n } }", "this case is String");
    }

    #[test]
    fn test_switch_without_else_must_cover_everything() {
        assert_err("func f(n: Int) { switch n { case 1 then { print(1) } } }", "doesn't handle");
        assert_ok("func f(n: Int) { switch n { case 1 then { print(1) } else { print(2) } } }");
    }

    #[test]
    fn test_expect_needs_bool() {
        assert_err("spec \"s\" { feat \"f\" { expect 1 + 1 } }", "the condition of `expect` must be true or false");
        assert_ok("spec \"s\" { feat \"f\" { expect 1 + 1 == 2 } }");
    }

    #[test]
    fn test_conditions_are_bool() {
        assert_err("func f(n: Int) { if n { print(1) } }", "must be true or false (Bool), but this is Int");
        assert_err("func f(s: String) { while s { print(1) } }", "this is String");
        assert_err("func f(x: Int?) { if x { print(1) } }", "x != nil");
        assert_err("func f(n: Int) { let b = not(n) }", "condition of `not`");
        assert_err("func f(n: Int) { let b = n and true }", "condition of `and`");
        assert_err("func f(n: Int) { let b = true || n }", "condition of `or`");
        assert_ok("func f(n: Int) { if n != 0 { print(1) } }");
        // A parameter used as a condition is inferred to be a Bool.
        assert_err("func g(c) { if c { print(1) } } func f() { g(3) }", "argument 0 of call to 'g'");
    }

    #[test]
    fn test_checked_throws() {
        assert_err("func f() { throw 1 }", "`throw` in 'f' isn't handled");
        assert_ok("func f() throws { throw 1 }");
        assert_ok("func f() throws -> Int { throw 1 }");
        assert_ok("func f() { try { throw 1 } catch e { print(e) } }");
        assert_err("func g() throws { throw 1 } func f() { g() }", "'g' can throw, so 'f' must handle it");
        assert_ok("func g() throws { throw 1 } func f() throws { g() }");
        assert_ok("func g() throws { throw 1 } func f() { try { g() } catch { print(1) } }");
    }

    #[test]
    fn lambdas_carry_throws() {
        // A lambda that throws is a throwing function: calling it must be handled.
        assert_err("func f() { let g = () -> { throw 1 }\n g() }", "'g' can throw, so 'f' must handle it");
        assert_ok("func f() throws { let g = () -> { throw 1 }\n g() }");
        assert_ok("func f() { let g = () -> { throw 1 }\n try { g() } catch { print(1) } }");
        // Written inside a try, it may still run after the try is over.
        assert_err("func run(f: () -> Nil) { f() } func h() { try { run(() -> { throw 1 }) } catch { print(1) } }", "argument 0 of 'run' is a function that can throw");
        // A parameter can say it takes a throwing function; then calling it is what throws.
        assert_ok("func run(f: () throws -> Nil) throws { f() } func h() { try { run(() -> { throw 1 }) } catch { print(1) } }");
        assert_err("func run(f: () throws -> Nil) { f() }", "'f' can throw, so 'run' must handle it");
        // A lambda that catches its own error doesn't throw.
        assert_ok("func run(f: () -> Nil) { f() } func h() { run(() -> { try { throw 1 } catch { print(1) } }) }");
        // A named throwing function passed as a value throws too.
        assert_err("func g() throws { throw 1 } func run(f: () -> Nil) { f() } func h() { run(g) }", "argument 0 of 'run' is a function that can throw");
        // map/filter rethrow: the call throws when the function given to it does.
        assert_err("func p(s: String) throws -> Int { throw 1 } func h() { let xs = [\"a\"]\n xs.map((s) -> p(s)) }", "the function given to `map` can throw");
        assert_ok("func p(s: String) throws -> Int { throw 1 } func h() throws { let xs = [\"a\"]\n xs.map((s) -> p(s)) }");
        assert_ok("func p(s: String) -> Int { 1 } func h() { let xs = [\"a\"]\n xs.map((s) -> p(s)) }");
        // Inside catch, a throw needs its own handling.
        assert_err("func f() { try { print(1) } catch { throw 2 } }", "isn't handled");
    }

    #[test]
    fn optional_records_lists_and_results() {
        assert_ok("func m(b: Bool) -> {v: Int}? { if b { return {\"v\": 1} }  nil }\nfunc f() { let r = m(true)  if r != nil { print(r.v) } }");
        assert_ok("func m() -> [Int]? { nil }");
        assert_ok("func m() -> Result<Int, String>? { nil }");
        assert_err("func m() -> {v: Int}? { {\"v\": \"x\"} }", "mismatch");
    }

    #[test]
    fn test_ignored_result_is_an_error() {
        let g = "func g() -> Result<Int, String> { return ok(1) }\n";
        assert_err(&format!("{}func f() {{ g()  print(1) }}", g), "is ignored in 'f'");
        assert_ok(&format!("{}func f() {{ let _ = g()  print(1) }}", g));
        // A function's last value is given back, so a Result there isn't lost:
        // directly, through `if` / `match`, or in a block used as a value.
        assert_ok("func f(s: String) -> Result<Int, String> { ok(s.length) }");
        assert_ok("func f(s: String) -> Result<Int, String> { if s == \"\" { err(\"e\") } else { ok(1) } }");
        assert_ok(&format!("{}func f(b: Bool) -> Result<Int, String> {{ match b {{ case true => g()  case false => ok(0) }} }}", g));
        // But not at the end of a loop, an `if` that isn't the last, or `main`.
        assert_err(&format!("{}func f() {{ if true {{ g() }}  print(1) }}", g), "is ignored in 'f'");
        assert_err(&format!("{}func f() {{ for i in 0..2 {{ g() }} }}", g), "is ignored in 'f'");
        assert_err(&format!("{}func main() {{ g() }}", g), "is ignored in 'main'");
        assert_ok(&format!("{}func f() -> Result<Int, String> {{ let n = g()?  return ok(n) }}", g));
        assert_err(&format!("{}func f() {{ let n: String = g()? }}", g), "type mismatch");
        assert_err("func g() -> Result<Int, String> { return ok(\"a\") }", "return type mismatch");
        assert_err("func g() -> Result<Int, String> { return err(3) }", "return type mismatch");
        assert_ok(&format!("{}func f() {{ match g() {{\n case ok(n) => print(n)\n case err(e) => print(e)\n }} }}", g));
        assert_err(&format!("{}func f() {{ match g() {{\n case ok(n) => print(n)\n }} }}", g), "doesn't handle `err(...)`");
    }

    #[test]
    fn test_only_values_move() {
        assert_err("func f() { only let a = [1]  let b = a  print(a) }", "`a` is an `only` value and was moved into `b`");
        assert_ok("func f() { only let a = [1]  let b = a  print(b) }");
        // Passing to a function borrows.
        assert_ok("func f() { only let a = [1]  print(a)  print(a) }");
        // A move in one branch counts afterwards.
        assert_err("func f(c: Bool) { only let a = [1]  if c { let b = a }  print(a) }", "was moved into `b`");
        // Moving in a loop.
        assert_err("func f() { only let a = [1]  while true { let b = a } }", "can't be moved inside a loop");
        // A new binding with the same name is fine.
        assert_ok("func f() { only let a = [1]  let b = a  only let a = [2]  print(a) }");
        assert_err("func f() -> [Int] { only let a = [1]  let xs = [a]  return a }", "put into an array");
    }

    #[test]
    fn optional_members_are_checked_first() {
        let nil = "may be nil";
        assert_err("func f(o: {a: Int}?) -> Int { o.a }", nil);
        assert_err("func f(o: String?) -> Int { o.length }", nil);
        assert_err("func f(o: String?) -> String { o.trim() }", nil);
        assert_err("func f(xs: [String]) -> String { xs.first().trim() }", nil);
        // Checked, it's a plain value.
        assert_ok("func f(o: {a: Int}?) -> Int { if o != nil { return o.a } 0 }");
        assert_ok("func f(o: String?) -> String { if o == nil { return \"\" } o.trim() }");
        assert_ok("func f(o: String?) -> String { (o ?? \"x\").trim() }");
    }

    #[test]
    fn bools_tuples_and_records_have_their_methods() {
        assert_ok("func f(b: Bool) -> String { b.toString() }");
        assert_ok("func f() -> String { 'a'.toUpper() }");
        assert_ok("func f() -> Int { datetime.nowMs() - datetime.now() }");
        assert_err("func f() { 'a'.nope() }", "a Char has no method `nope`");
        assert_err("func f(b: Bool) { b.nope() }", "a Bool has no method `nope`");
        assert_err("func f() { let t = (1, 2)  t.nope() }", "a tuple has no method `nope`");
        assert_ok("func f() -> Int { let r = {\"add\": (a: Int, b: Int) -> a + b}  r.add(1, 2) }");
        assert_err("func f() { let r = {\"add\": (a: Int, b: Int) -> a + b}  let s: String = r.add(1, 2) }", "type mismatch");
        assert_err("func f() { let r = {\"n\": 1}  r.n() }", "the field `n` is Int, not a function");
        assert_err("func f() { let r = {\"n\": 1}  r.go() }", "a record has no method `go`");
    }

    #[test]
    fn numbers_have_methods() {
        assert_ok("func f(i: Int, x: Float) -> Int { let a: Float = i.toFloat()  let b: Int = x.round() + x.floor() + x.ceil() + x.toInt()  i.max(3).min(9) + b }");
        assert_ok("func f(x: Float) -> Bool { let y: Float = x.abs().max(1.0)  x.isNaN() }");
        assert_err("func f(i: Int) { let s: String = i.toFloat() }", "type mismatch");
        assert_err("func f(i: Int) { i.nope() }", "an Int has no method `nope`. It has: toString, toFloat");
        assert_err("func f(i: Int) { i.round() }", "an Int has no method `round`");
        assert_err("func f(x: Float) { x.toFloat() }", "a Float has no method `toFloat`");
        assert_err("func f(i: Int) { i.max() }", "`max` on an Int takes one Int");
        assert_err("func f(i: Int) { i.max(1.5) }", "`max` on an Int");
        assert_err("func f(x: Float) { x.round(2) }", "`round` on a Float takes no arguments");
    }

    #[test]
    fn a_lent_only_value_cant_be_kept() {
        let kept = "would have two owners";
        // Reading what it's lent is fine, as often as you like.
        assert_ok("func size(xs: [Int]) -> Int { xs.length } func f() { only let a = [1]  print(size(a))  print(size(a)) }");
        // Keeping it, any way, isn't.
        assert_err("func keep(xs: [Int]) -> [Int] { return xs } func f() { only let a = [1]  let b = keep(a) }", kept);
        assert_err("func keep(xs: [Int]) -> [Int] { xs } func f() { only let a = [1]  let b = keep(a) }", "it gives it back");
        assert_err("var saved = [[0]] func keep(xs: [Int]) { saved.push(xs) } func f() { only let a = [1]  keep(a) }", "added to a list");
        assert_err("func keep(xs: [Int]) -> () -> Int { () -> xs.length } func f() { only let a = [1]  let g = keep(a) }", "captures it in a lambda");
        assert_err("func keep(xs: [Int]) -> [[Int]] { [xs] } func f() { only let a = [1]  let b = keep(a) }", kept);
        // The function can be checked after its caller.
        assert_err("func f() { only let a = [1]  let b = keep(a) } func keep(xs: [Int]) -> [Int] { return xs }", kept);
        // A plain value can be kept: only `only` values have one owner.
        assert_ok("func keep(xs: [Int]) -> [Int] { return xs } func f() { let a = [1]  let b = keep(a)  print(a) }");
        // A lambda's own parameter with the same name isn't the function's.
        assert_ok("func use(xs: [Int]) -> Int { let g = (xs) -> xs.length\n g([2]) } func f() { only let a = [1]  print(use(a)) }");
        // Adding an `only` value to a list moves it.
        assert_err("func f() { only let a = [1]  var all = [[0]]  all.push(a)  print(a) }", "was added to a list");
    }

    #[test]
    fn test_parallel_tasks_dont_share_vars() {
        assert_err("func f() { var total = 0  parallel {\n total = 1\n total = 2\n } }", "shared by the tasks of a `parallel` block");
        assert_ok("func f() { let name = \"a\"  parallel {\n print(name)\n print(name)\n } }");
        assert_err("func f() { only let data = [1]  parallel {\n print(data)\n print(data)\n } }", "moved into a parallel task");
        assert_ok("func f() { only let data = [1]  parallel {\n print(data)\n print(2)\n } }");
        // Each task has its own scope.
        assert_ok("func f() { parallel {\n let x = 1\n let x = 2\n } }");
    }

    fn check_notes(src: &str) -> Vec<String> {
        let mut p = crate::parser::Parser::new(src);
        let program = p.parse_program().expect("parse failed");
        let mut tc = TypeChecker::new();
        tc.check_program(&program).expect("check failed");
        tc.runtime_checks().to_vec()
    }

    #[test]
    fn test_contracts_on_parameters() {
        let f = "func setAge(age: Int only >= 0) { print(age) }\n";
        assert_err(&format!("{}func g() {{ setAge(-1) }}", f), "breaks its rule: `age` must be >= 0, but here it's -1");
        assert!(check_notes(&format!("{}func g() {{ setAge(3) }}", f)).is_empty());
        // Unknown value: checked when the program runs, and reported.
        let notes = check_notes(&format!("{}func g(n: Int) {{ setAge(n) }}", f));
        assert_eq!(notes.len(), 1, "{:?}", notes);
        // Proven by the caller's own contract, an if, or an early return.
        assert!(check_notes(&format!("{}func g(n: Int only > 5) {{ setAge(n) }}", f)).is_empty());
        assert!(check_notes(&format!("{}func g(n: Int) {{ if n >= 0 {{ setAge(n) }} }}", f)).is_empty());
        assert!(check_notes(&format!("{}func g(n: Int) {{ if n < 0 {{ return }}\n setAge(n) }}", f)).is_empty());
        // ...but not once the variable changes.
        assert_eq!(check_notes(&format!("{}func g() {{ var n = 1  if n >= 0 {{ n = n - 5  setAge(n) }} }}", f)).len(), 1);
    }

    #[test]
    fn test_contract_ranges_and_aliases() {
        let f = "typealias Score = Int only 0...100\nfunc show(s: Score) { print(s) }\nfunc pick(n: Int only 1..10) { print(n) }\n";
        assert_err(&format!("{}func g() {{ show(101) }}", f), "`s` must be from 0 to 100, but here it's 101");
        assert_err(&format!("{}func g() {{ pick(10) }}", f), "must be from 1 to 10 (not including it)");
        assert_ok(&format!("{}func g() {{ show(100)  pick(9) }}", f));
    }

    #[test]
    fn test_bc_always_false() {
        assert_err("func f() { bc 1 > 2, \"never\" }", "always false");
        assert_ok("func f(x: Int) { bc x > 2, \"x is big\" }");
    }

    #[test]
    fn test_unknown_still_lenient() {
        // A type that was never declared used to pass (anything went with it);
        // it is now the error, where it's written.
        assert_err("func f(u: User) { let n: Int = u.count()  let s: String = u.first() }", "there's no type `User`");
    }

    #[test]
    fn test_list_and_string_methods_are_typed() {
        assert_ok("func f(xs: [Int]) -> Int { xs.count() }");
        assert_err("func f(xs: [Int]) { let s: String = xs.first() }", "this may be nil");
        assert_err("func f(xs: [Int]) { xs.push(\"a\") }", "argument 0 of `push`");
        assert_err("func f(xs: [Int]) { xs.frobnicate() }", "a list has no method `frobnicate`");
        assert_ok("func f(xs: [Int]) -> [Int] { xs.map(x -> x * 2) }");
        assert_err("func f(s: String) -> Bool { s.length() }", "type mismatch");
        assert_err("func f(s: String) { s.shout() }", "a String has no method `shout`");
    }

    #[test]
    fn a_name_is_given_once() {
        assert_err("func f() -> Int { 1 }\nfunc f() -> Int { 2 }", "`f` is already a function");
        assert_err("class A { var x: Int }\nfunc A() -> Int { 1 }", "`A` is already a class");
        assert_err("enum E { One }\nclass E { var x: Int }", "`E` is already an enum");
        assert_err("class A {\n var x: Int\n func m() -> Int { 1 }\n func m() -> Int { 2 }\n}", "`A` has two methods named `m`");
        // A getter and a setter share a name on purpose (and so do `expect`/
        // `actual` bodies: examples/platform*.ely go through the whole build).
        assert_ok("class A {\n var v: Int\n get size() -> Int { v }\n set size(n: Int) { v = n }\n}");
    }

    #[test]
    fn a_call_gives_each_argument() {
        assert_err("func f(a: Int) -> Int { a }\nfunc g() -> Int { f(1, 2) }", "`f` takes 1 argument, but this call gives 2");
        assert_err("func f(a: Int, b: Int) -> Int { a }\nfunc g() -> Int { f(1) }", "`f` takes 2 arguments, but this call gives 1");
        // `...rest` takes any number, each one of its items.
        assert_ok("func f(s: String, ...xs: [Int]) -> Int { 0 }\nfunc g() -> Int { f(\"a\") + f(\"a\", 1, 2, 3) }");
        assert_err("func f(...xs: [Int]) -> Int { 0 }\nfunc g() -> Int { f(1, \"b\") }", "argument 1 of call to 'f'");
    }

    #[test]
    fn arithmetic_takes_numbers() {
        assert_err("func f() { let s = \"a\" - 1 }", "can't subtract Int from String");
        assert_err("func f() { let s = \"ab\" * 3 }", "can't multiply String by Int");
        assert_err("func f(n: Int?) -> Int { n * 2 }", "this may be nil");
        assert_ok("func f(a: Int, b: Float) -> Float { a * b - b / 2.0 }");
        assert_ok("func f(n: Int) -> String { \"n = \" + n }");
    }

    #[test]
    fn a_value_is_given_back_every_way() {
        let msg = "can reach its end without giving one";
        assert_err("func f(c: Bool) -> Int {\n if c { return 1 }\n}", msg);
        assert_err("func f() -> Int {\n let x = 1\n}", msg);
        assert_err("func f(xs: [Int]) -> Int {\n for x in xs { return x }\n}", msg);
        assert_ok("func f(c: Bool) -> Int {\n if c { return 1 }\n 2\n}");
        assert_ok("func f(c: Bool) -> Int {\n if c { 1 } else { 2 }\n}");
        assert_ok("func f() -> Int {\n while true { return 1 }\n}");
        // Nil is a fine end for these.
        assert_ok("func f(c: Bool) -> Int? {\n if c { return 1 }\n}");
        assert_ok("func f(c: Bool) {\n if c { return }\n}");
    }

    #[test]
    fn a_type_must_exist() {
        assert_err("func f(n: Strng) -> Int { 1 }", "there's no type `Strng`. Did you mean `String`?");
        assert_err("class A { var x: Nope }", "there's no type `Nope`");
        assert_err("func f() -> [Flaot] { [] }", "there's no type `Flaot`");
        assert_err("func f() { let m: Wibble = 1 }", "there's no type `Wibble`");
        assert_err("enum E { Circle(r: Flot) }", "there's no type `Flot`");
        // Declared types, a function's own <T>, built-ins and module types are fine.
        assert_ok("class P { var x: Int }\nfunc f(p: P, d: Dict, a: Any) -> Result<Int, String> { ok(1) }");
        assert_ok("func first<T>(xs: [T]) -> T? { nil }");
    }

    #[test]
    fn test_standard_library_is_typed() {
        assert_err("func f() -> Bool { set.has(set.create(), \"a\") == \"true\" }", "comparing Bool with String is always false");
        assert_err("func f() { fs.readFil(\"a\") }", "`fs` has no function `readFil`");
        // Every built-in module is checked, so a misspelling is caught before the program runs.
        assert_err("func f() { process.exit(1) }", "`process` has no function `exit`. It has: run");
        assert_err("func f() { http.fetch(\"a\") }", "`http` has no function `fetch`");
        assert_err("func f() { gpio.digitalWrite(1, true) }", "`gpio` has no function `digitalWrite`");
        assert!(check_src("func f() { auth.setRoles(\"u\", \"a\", \"b\")\n print(auth.listTenants().length) }").is_ok());
        assert_err("func f() { fs.readFile() }", "`fs.readFile` takes 1 argument, but this call gives 0");
        assert_err("func f() -> String { fs.readFile(\"a\") }", "this may be nil");
        assert_ok("func f() -> String { fs.readFile(\"a\") ?? \"\" }");
        assert_ok("func f() -> Int { math.abs(-3) }");
        assert_ok("func f() -> Float { math.abs(-3.5) }");
    }

    #[test]
    fn test_classes_are_typed() {
        let car = "class Car {\n let make: String\n var miles: Int\n private let vin: String\n func drive(km: Int) -> Int { miles = miles + km\n miles }\n private func secret() -> String { vin }\n func code() -> String { this.secret() }\n}\n";
        let ok = |body: &str| assert_ok(&format!("{}{}", car, body));
        let err = |body: &str, needle: &str| assert_err(&format!("{}{}", car, body), needle);
        ok("func f() -> Int { let c = Car(\"VW\", 0, \"x\")\n c.drive(5) }");
        ok("func f() -> String { Car.new(\"VW\", 0, \"x\").make }");
        err("func f() -> Int { Car(\"VW\", 0, \"x\").make }", "return type mismatch");
        err("func f() { Car(\"VW\", \"0\", \"x\") }", "argument 1 of `Car`");
        err("func f() { Car(\"VW\") }", "making a `Car` takes 3 values, but this gives 1");
        err("func f() { Car(\"VW\", 0, \"x\").fly() }", "a `Car` has no method `fly`. It has: code, drive, secret");
        err("func f() { Car(\"VW\", 0, \"x\").colour }", "a `Car` has no `colour`");
        err("func f() { Car(\"VW\", 0, \"x\").drive(\"far\") }", "argument 0 of `Car.drive`");
        err("func f() -> String { Car(\"VW\", 0, \"x\").vin }", "`vin` is private to `Car`");
        err("func f() -> String { Car(\"VW\", 0, \"x\").secret() }", "`secret` is private to `Car`");
        ok("func f() -> String { Car(\"VW\", 0, \"x\").code() }");
        err("func f() { let c = Car(\"VW\", 0, \"x\")\n c.make = \"BMW\" }", "`make` is a `let` field of `Car`, so only `init` can set it");
        ok("func f() { let c = Car(\"VW\", 0, \"x\")\n c.miles = 3 }");
        assert_err("class P { let x: Int\n func move() { x = 1 } }", "`x` is a `let` field of `P`");
        assert_ok("class P { let x: Int\n init(v: Int) { this.x = v } }\nfunc f() -> Int { P(3).x }");
    }

    #[test]
    fn test_undefined_names_are_errors() {
        assert_err("func f() -> Int { let count = 1\n cont + 1 }", "`cont` isn't defined. Did you mean `count`?");
        assert_err("func f() { frobnicate(1) }", "`frobnicate` isn't defined");
        assert_err("func f() { dayjs.format(1) }", "If it's a library, add it with `elysium add dayjs`");
        assert_ok("func helper() -> Int { 1 }\nfunc f() -> Int { helper() }");
        assert_ok("class Counter { var count: Int\n func bump() { count = count + 1 } }");
        assert_ok("func f() -> Int { math.abs(-1) }");
    }

    #[test]
    fn test_top_level_variables_are_typed() {
        assert_ok("var visits = 0\nfunc visit() { visits = visits + 1 }");
        assert_err("var visits = 0\nfunc f() { visits = \"x\" }", "can't assign String to `visits`");
        assert_err("let limit = 3\nfunc f() { limit = 4 }", "limit");
        assert_ok("var visits = 0\nfunc main() { print(visits) }");
    }

    #[test]
    fn test_nil_checks_narrow() {
        assert_ok("func f(name: String?) -> String { if name != nil { name } else { \"anon\" } }");
        assert_ok("func f(name: String?) -> String { if name == nil { return \"anon\" }\n name }");
        assert_ok("func f(a: String?, b: String?) -> String { if a != nil && b != nil { a + b } else { \"\" } }");
        assert_err("func f(name: String?) -> String { name }", "this may be nil");
    }
}
