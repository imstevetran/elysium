use crate::ast::*;
use crate::error::{CompileError, Result};
use std::collections::HashMap;

pub struct TypeChecker {
    types: HashMap<String, Type>,
    scopes: Vec<HashMap<String, Type>>,
    functions: HashMap<String, FunctionSignature>,
    errors: Vec<CompileError>,
    in_async: bool,
    loop_depth: u32,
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
    Function(Vec<Type>, Box<Type>),
    Tuple(Vec<Type>),
    Named(String, Vec<Type>),
    Future(Box<Type>),
    Union(Vec<Type>),
    Record(std::collections::HashMap<String, Type>),
    Infer,
    Error,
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
            types: HashMap::new(),
            scopes: vec![HashMap::new()],
            functions: HashMap::new(),
            errors: Vec::new(),
            in_async: false,
            loop_depth: 0,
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
                param_types: vec![Type::Infer],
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
                    param_types: vec![Type::Infer],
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
        // array.* builtins (for for-loop desugaring: __array_length, __array_get)
        {
            self.functions.insert(
                "__array_length".to_string(),
                FunctionSignature {
                    param_types: vec![Type::Array(Box::new(Type::Infer))],
                    return_type: Box::new(Type::Int),
                    is_async: false,
                },
            );
            self.functions.insert(
                "__array_get".to_string(),
                FunctionSignature {
                    param_types: vec![Type::Array(Box::new(Type::Infer)), Type::Int],
                    return_type: Box::new(Type::Infer),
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
                param_types: vec![Type::Infer, Type::String],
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

    pub fn check_program(&mut self, program: &Program) -> Result<()> {
        // First pass: collect all function signatures (including class methods)
        // and register type alias definitions
        for item in &program.items {
            match &item.value {
                Item::Function(f) => {
                    let sig = self.infer_function_signature(f);
                    self.functions.insert(f.name.clone(), sig);
                }
                Item::Class(c) => {
                    for method in &c.methods {
                        let sig = self.infer_function_signature(method);
                        self.functions.insert(method.name.clone(), sig);
                    }
                }
                Item::TypeAlias(ta) => {
                    let resolved = self.resolve_type_expr(&ta.type_expr);
                    self.types.insert(ta.name.clone(), resolved);
                }
                _ => {}
            }
        }

        // Second pass: check bodies (and validate annotations via unify)
        for item in &program.items {
            match &item.value {
                Item::Function(f) => {
                    self.check_func_body(f)?;
                }
                Item::Class(c) => {
                    for method in &c.methods {
                        self.check_func_body(method)?;
                    }
                }
                _ => {}
            }
        }

        if self.errors.is_empty() {
            Ok(())
        } else {
            Err(self.errors.remove(0))
        }
    }

    fn check_func_body(&mut self, f: &Function) -> Result<()> {
        // Skip stub functions — no body to type-check
        if f.stub_envs.is_some() {
            return Ok(());
        }
        let prev_async = self.in_async;
        self.in_async = f.is_async;
        self.scopes.push(HashMap::new());
        for param in &f.params {
            let ty = param
                .type_ann
                .as_ref()
                .map(|t| self.resolve_type_expr(t))
                .unwrap_or(Type::Infer);
            self.scopes.last_mut().unwrap().insert(param.name.clone(), ty);
        }

        let inferred_ret = self.check_block(&f.body).unwrap_or(Type::Nil);

        // Validate return type annotation against inferred return type
        if let Some(ret_type_expr) = &f.return_type {
            if let Err(_msg) = self.unify(&inferred_ret, ret_type_expr) {
                let annotated_t = self.resolve_type_expr(ret_type_expr);
                self.errors.push(CompileError::new(format!(
                    "return type mismatch in '{}': expected {}, got {}",
                    f.name,
                    Self::type_display(&annotated_t),
                    Self::type_display(&inferred_ret)
                )));
            }
        }

        self.scopes.pop();
        self.in_async = prev_async;
        Ok(())
    }

    fn infer_function_signature(&mut self, f: &Function) -> FunctionSignature {
        let param_types = f
            .params
            .iter()
            .map(|p| {
                p.type_ann
                    .as_ref()
                    .map(|t| self.resolve_type_expr(t))
                    .unwrap_or(Type::Infer)
            })
            .collect();
        let return_type = f
            .return_type
            .as_ref()
            .map(|t| Box::new(self.resolve_type_expr(t)))
            .unwrap_or(Box::new(Type::Infer));
        FunctionSignature {
            param_types,
            return_type,
            is_async: f.is_async,
        }
    }

    /// Compute the display representation of a resolved Type for error messages
    fn type_display(t: &Type) -> String {
        match t {
            Type::Int => "Int".into(),
            Type::Float => "Float".into(),
            Type::Bool => "Bool".into(),
            Type::String => "String".into(),
            Type::Char => "Char".into(),
            Type::Nil => "Nil".into(),
            Type::Array(inner) => format!("[{}]", Self::type_display(inner)),
            Type::Option(inner) => format!("{}?", Self::type_display(inner)),
            Type::Result(ok, err) => format!("Result<{}, {}>", Self::type_display(ok), Self::type_display(err)),
            Type::Function(params, ret) => {
                let p: Vec<String> = params.iter().map(|p| Self::type_display(p)).collect();
                format!("({}) -> {}", p.join(", "), Self::type_display(ret))
            }
            Type::Tuple(ts) => {
                let p: Vec<String> = ts.iter().map(|t| Self::type_display(t)).collect();
                format!("({})", p.join(", "))
            }
            Type::Named(name, params) => {
                if params.is_empty() {
                    name.clone()
                } else {
                    let p: Vec<String> = params.iter().map(|p| Self::type_display(p)).collect();
                    format!("{}<{}>", name, p.join(", "))
                }
            }
            Type::Future(inner) => format!("Future<{}>", Self::type_display(inner)),
            Type::Union(ts) => {
                let p: Vec<String> = ts.iter().map(|t| Self::type_display(t)).collect();
                p.join(" | ")
            }
            Type::Record(fields) => {
                let p: Vec<String> = fields.iter().map(|(n, t)| format!("{}: {}", n, Self::type_display(t))).collect();
                format!("{{ {} }}", p.join(", "))
            }
            Type::Infer => "_".into(),
            Type::Error => "!error".into(),
        }
    }

    /// Unify a resolved inferred type against a TypeExpr annotation.
    /// Returns Ok(()) if the inferred type is compatible with the annotation.
    fn unify(&mut self, inferred: &Type, annotated: &TypeExpr) -> std::result::Result<(), String> {
        let annotated_t = self.resolve_type_expr(annotated);
        self.check_type_equality(inferred, &annotated_t)
    }

    /// Structural type equality check (subtype-aware).
    /// `Infer` matches anything. Union members are checked individually.
    /// Records support width subtyping (extra fields on inferred are ok).
    fn check_type_equality(&self, a: &Type, b: &Type) -> std::result::Result<(), String> {
        // Infer matches anything
        if matches!(a, Type::Infer) || matches!(b, Type::Infer) {
            return Ok(());
        }

        match (a, b) {
            // Primitives
            (Type::Int, Type::Int)
            | (Type::Float, Type::Float)
            | (Type::Bool, Type::Bool)
            | (Type::String, Type::String)
            | (Type::Char, Type::Char)
            | (Type::Nil, Type::Nil) => Ok(()),

            // Union on annotated side: inferred must be a member
            (inferred, Type::Union(members)) => {
                if members.iter().any(|m| self.check_type_equality(inferred, m).is_ok()) {
                    Ok(())
                } else {
                    Err(format!(
                        "type {:?} is not in union [{}]",
                        inferred,
                        members.iter().map(|m| Self::type_display(m)).collect::<Vec<_>>().join(", ")
                    ))
                }
            }
            // Union on inferred side: at least one member must match (structural)
            (Type::Union(members), target) => {
                if members.iter().any(|m| self.check_type_equality(m, target).is_ok()) {
                    Ok(())
                } else {
                    Err(format!(
                        "no variant of union matches {}",
                        Self::type_display(target)
                    ))
                }
            }

            // Record: width subtyping — inferred must have at least the annotated fields
            (inferred_t, Type::Record(ann_fields)) => {
                if let Type::Record(inferred_fields) = inferred_t {
                    for (name, ann_type) in ann_fields {
                        match inferred_fields.get(name) {
                            Some(inf_type) => {
                                self.check_type_equality(inf_type, ann_type)?;
                            }
                            None => {
                                return Err(format!("missing field '{}' in record", name));
                            }
                        }
                    }
                    Ok(())
                } else {
                    Err(format!("expected a record type, got {}", Self::type_display(inferred_t)))
                }
            }

            // Array
            (Type::Array(a_inner), Type::Array(b_inner)) => self.check_type_equality(a_inner, b_inner),
            // Option
            (Type::Option(a_inner), Type::Option(b_inner)) => self.check_type_equality(a_inner, b_inner),
            // Result
            (Type::Result(a_ok, a_err), Type::Result(b_ok, b_err)) => {
                self.check_type_equality(a_ok, b_ok)?;
                self.check_type_equality(a_err, b_err)
            }
            // Function
            (Type::Function(a_params, a_ret), Type::Function(b_params, b_ret)) => {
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
            (Type::Named(n1, p1), Type::Named(n2, p2)) => {
                if n1 != n2 || p1.len() != p2.len() {
                    return Err(format!(
                        "expected type {} got {}",
                        Self::type_display(b),
                        Self::type_display(a)
                    ));
                }
                for (i, (ap, bp)) in p1.iter().zip(p2.iter()).enumerate() {
                    self.check_type_equality(ap, bp).map_err(|e| format!("type param {}: {}", i, e))?;
                }
                Ok(())
            }
            // Future
            (Type::Future(a_inner), Type::Future(b_inner)) => self.check_type_equality(a_inner, b_inner),

            // Error matches anything (to avoid cascading errors)
            (Type::Error, _) | (_, Type::Error) => Ok(()),

            _ => Err(format!(
                "type mismatch: expected {}, got {}",
                Self::type_display(b),
                Self::type_display(a)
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

    fn resolve_type_expr(&self, texpr: &TypeExpr) -> Type {
        match texpr {
            TypeExpr::Named(name) => {
                self.types.get(name).cloned().unwrap_or(Type::Named(name.clone(), vec![]))
            }
            TypeExpr::Generic(name, params) => {
                let resolved: Vec<Type> = params.iter().map(|p| self.resolve_type_expr(p)).collect();
                // Check if this generic is a known TypeExpr generic like Option<T>
                // If so, produce the proper Type variant
                let canonical = match name.as_str() {
                    "Option" if resolved.len() == 1 => Type::Option(Box::new(resolved.into_iter().next().unwrap())),
                    "Array" if resolved.len() == 1 => Type::Array(Box::new(resolved.into_iter().next().unwrap())),
                    "Future" if resolved.len() == 1 => Type::Future(Box::new(resolved.into_iter().next().unwrap())),
                    _ => Type::Named(name.clone(), resolved),
                };
                canonical
            }
            TypeExpr::Array(inner) => Type::Array(Box::new(self.resolve_type_expr(inner))),
            TypeExpr::Option(inner) => Type::Option(Box::new(self.resolve_type_expr(inner))),
            TypeExpr::Result(ok, err) => Type::Result(
                Box::new(self.resolve_type_expr(ok)),
                Box::new(self.resolve_type_expr(err)),
            ),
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
            TypeExpr::Function(params, ret) => Type::Function(
                params.iter().map(|p| self.resolve_type_expr(p)).collect(),
                Box::new(self.resolve_type_expr(ret)),
            ),
            TypeExpr::Tuple(ts) => {
                Type::Tuple(ts.iter().map(|t| self.resolve_type_expr(t)).collect())
            }
            TypeExpr::Record(fields) => {
                let mut map = std::collections::HashMap::new();
                for (name, texpr) in fields {
                    map.insert(name.clone(), self.resolve_type_expr(texpr));
                }
                Type::Record(map)
            }
            TypeExpr::Infer => Type::Infer,
        }
    }

    fn check_block(&mut self, block: &Block) -> Option<Type> {
        let mut last_type = None;
        for stmt in &block.statements {
            last_type = Some(self.check_stmt(&stmt.value));
        }
        last_type
    }

    fn check_stmt(&mut self, stmt: &Stmt) -> Type {
        match stmt {
            Stmt::Let(boxed_node) => {
                let let_stmt = &boxed_node.value;
                let ty = if let Some(val) = &let_stmt.value {
                    self.check_expr(val)
                } else {
                    Type::Infer
                };

                // Validate type annotation against inferred type
                if let Some(type_ann) = &let_stmt.type_ann {
                    if let Err(msg) = self.unify(&ty, type_ann) {
                        self.errors.push(CompileError::new(format!(
                            "type mismatch in let '{}': {}",
                            let_stmt.name, msg
                        )));
                    }
                }

                self.scopes.last_mut().unwrap().insert(let_stmt.name.clone(), ty.clone());
                ty
            }
            Stmt::Expr(boxed) => self.check_expr(&boxed.value),
            Stmt::Return(ret) => {
                ret.as_ref()
                    .map(|e| self.check_expr(&e.value))
                    .unwrap_or(Type::Nil)
            }
            Stmt::Assign(assign) => {
                let a = &assign.value;
                let val_ty = self.check_expr(&a.value.value);
                let _target_ty = self.check_expr(&a.target.value);
                val_ty
            }
            Stmt::BcAssert(assert) => {
                let _cond = self.check_expr(&assert.value.condition.value);
                Type::Nil
            }
            Stmt::If(boxed) => {
                let ifs = &boxed.value;
                let _ = self.check_expr(&ifs.condition.value);
                let then_ty = self.check_block(&ifs.then_block);
                let _else_ty = ifs
                    .else_block
                    .as_ref()
                    .map(|b| self.check_block(b))
                    .unwrap_or(None);
                then_ty.unwrap_or(Type::Nil)
            }
            Stmt::For(boxed) => {
                let fs = &boxed.value;
                let _ = self.check_expr(&fs.iterable.value);
                self.loop_depth += 1;
                for v in &fs.variables {
                    self.scopes.last_mut().unwrap().insert(v.clone(), Type::Infer);
                }
                self.check_block(&fs.body);
                self.loop_depth -= 1;
                Type::Nil
            }
            Stmt::While(boxed) => {
                let ws = &boxed.value;
                let _ = self.check_expr(&ws.condition.value);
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
                let _ = self.check_expr(&ms.value.value);
                for arm in &ms.arms {
                    self.check_block(&arm.body);
                }
                Type::Infer
            }
            Stmt::TryCatch(boxed) => {
                let tc = &boxed.value;
                let try_ty = self.check_block(&tc.try_block);
                let catch_ty = self.check_block(&tc.catch_block);
                catch_ty.unwrap_or(try_ty.unwrap_or(Type::Nil))
            }
            Stmt::OnlyGuard(boxed) => {
                let og = &boxed.value;
                let _ = self.check_expr(&og.condition.value);
                let body_ty = self.check_block(&og.body);
                body_ty.unwrap_or(Type::Nil)
            }
            Stmt::UnsafeBlock(boxed) => {
                self.check_block(&boxed.value.body);
                Type::Infer
            }
            Stmt::Expect(boxed) => {
                let _ = self.check_expr(&boxed.value.expr.value);
                Type::Nil
            }
            Stmt::Todo(_) | Stmt::Question(_) => Type::Nil,
            Stmt::Bench(boxed) => {
                self.check_block(&boxed.value.body);
                Type::Nil
            }
            Stmt::Parallel(boxed) => {
                for item in &boxed.value.items {
                    self.check_stmt(&item.value);
                }
                Type::Nil
            }
            Stmt::Wait(_) => Type::Nil,
            Stmt::Seal(boxed) => {
                let _ = self.check_expr(&boxed.value.value.value);
                Type::Nil
            }
            Stmt::Throw(boxed) => {
                let _ = self.check_expr(&boxed.value.value.value);
                // throw never returns — mark as diverging
                Type::Nil
            }
            Stmt::LetDestruct(_) => unreachable!("LetDestruct should be desugared before type checking"),
        }
    }

    fn check_expr(&mut self, expr: &Expr) -> Type {
        match expr {
            Expr::Literal(lit) => match &lit.value {
                Literal::Int(_) => Type::Int,
                Literal::Float(_) => Type::Float,
                Literal::Bool(_) => Type::Bool,
                Literal::String(_) => Type::String,
                Literal::Char(_) => Type::Char,
                Literal::Nil => Type::Nil,
            },
            Expr::Identifier(name) => {
                for scope in self.scopes.iter().rev() {
                    if let Some(ty) = scope.get(name) {
                        return ty.clone();
                    }
                }
                if let Some(sig) = self.functions.get(name) {
                    return Type::Function(sig.param_types.clone(), sig.return_type.clone());
                }
                Type::Infer
            }
            Expr::BinaryOp { op: _, left, right } => {
                let l = self.check_expr(&left.value);
                let r = self.check_expr(&right.value);
                match (l, r) {
                    (Type::Int, Type::Int) => Type::Int,
                    (Type::Float, _) | (_, Type::Float) => Type::Float,
                    (Type::Bool, Type::Bool) => Type::Bool,
                    (Type::String, _) | (_, Type::String) => Type::String,
                    _ => Type::Infer,
                }
            }
            Expr::UnaryOp { op: _, operand } => self.check_expr(&operand.value),
            Expr::Call { callee, args } => {
                let _callee_ty = self.check_expr(&callee.value);
                // If we know the function signature, pre-extract it to avoid borrow conflicts
                let known_sig = if let Expr::Identifier(name) = &callee.value {
                    self.functions.get(name).cloned()
                } else {
                    None
                };

                if let Some(sig) = &known_sig {
                    for (i, arg) in args.iter().enumerate() {
                        let arg_ty = self.check_expr(&arg.value);
                        if i < sig.param_types.len() {
                            let param_ty = &sig.param_types[i];
                            if !matches!(param_ty, Type::Infer) {
                                if let Err(msg) = self.check_type_equality(&arg_ty, param_ty) {
                                    self.errors.push(CompileError::new(format!(
                                        "argument {} of call to '{}': {}",
                                        i,
                                        self.identifier_name(&callee.value).unwrap_or("?".to_string()),
                                        msg
                                    )));
                                }
                            }
                        }
                    }
                    return *sig.return_type.clone();
                } else {
                    for arg in args {
                        self.check_expr(&arg.value);
                    }
                }
                Type::Infer
            }
            Expr::MethodCall { object, method: _, args } => {
                let _obj_ty = self.check_expr(&object.value);
                for arg in args {
                    self.check_expr(&arg.value);
                }
                Type::Infer
            }
            Expr::IfThenElse {
                condition,
                then_expr,
                else_expr,
            } => {
                let _ = self.check_expr(&condition.value);
                let then_ty = self.check_expr(&then_expr.value);
                let else_ty = else_expr.as_ref().map(|e| self.check_expr(&e.value)).unwrap_or(Type::Nil);
                if then_ty == else_ty { then_ty } else { Type::Infer }
            }
            Expr::Lambda { params, body } => {
                let param_types: Vec<Type> = params
                    .iter()
                    .map(|p| {
                        p.type_ann
                            .as_ref()
                            .map(|t| self.resolve_type_expr(t))
                            .unwrap_or(Type::Infer)
                    })
                    .collect();
                let ret_ty = self.check_expr(&body.value);
                Type::Function(param_types, Box::new(ret_ty))
            }
            Expr::Block(block) => self.check_block(block).unwrap_or(Type::Nil),
            Expr::Array(items) => {
                if items.is_empty() {
                    Type::Array(Box::new(Type::Infer))
                } else {
                    Type::Array(Box::new(self.check_expr(&items[0].value)))
                }
            }
            Expr::Tuple(items) => Type::Tuple(items.iter().map(|i| self.check_expr(&i.value)).collect()),
            Expr::Record(fields) => {
                for (_, expr) in fields { self.check_expr(&expr.value); }
                Type::Infer
            }
            Expr::Index { target, index } => {
                let _ = self.check_expr(&target.value);
                let _ = self.check_expr(&index.value);
                Type::Infer
            }
            Expr::MemberAccess { target, field: _ } => self.check_expr(&target.value),
            Expr::Range { start, end, .. } => {
                self.check_expr(&start.value);
                self.check_expr(&end.value);
                Type::Array(Box::new(Type::Int))
            }
            Expr::Spread(inner) => self.check_expr(&inner.value),
            Expr::BcAnnotation { expr, .. } => self.check_expr(&expr.value),
            Expr::ErrorPropagate(inner) => {
                let ty = self.check_expr(&inner.value);
                if let Type::Result(ok, _) = ty { *ok } else { Type::Infer }
            }
            Expr::Await(inner) => {
                if !self.in_async {
                    self.errors.push(crate::error::CompileError::new(
                        "`await` used outside of async function".to_string(),
                    ));
                }
                let ty = self.check_expr(&inner.value);
                match ty {
                    Type::Future(inner_ty) => *inner_ty,
                    Type::Infer => Type::Infer,
                    _ => {
                        self.errors.push(crate::error::CompileError::new(
                            format!("cannot `await` non-Future type {:?}", ty),
                        ));
                        Type::Error
                    }
                }
            }
            Expr::MatchExpression { value, arms } => {
                let _ = self.check_expr(&value.value);
                for arm in arms { self.check_block(&arm.body); }
                Type::Infer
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

    // ----- Spec items are ignored -----

    #[test]
    fn test_type_check_spec_is_ok() {
        assert_ok(r##"spec "math" { feat "add" { expect 1 + 1 } }"##);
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
        assert_ok("func f() { expect 1 + 2 }");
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
}
