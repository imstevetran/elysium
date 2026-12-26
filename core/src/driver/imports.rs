//! Import resolution and merged program loading.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use crate::ast;
use crate::elyx;
use crate::error;
use crate::manifest;

use super::source::read_source;

/// Elysium's own modules that are written in Elysium. A program has them
/// with no import: using `input.` loads `input` (unless the program has a
/// name `input` of its own). `import "std/input" as input` works too.
pub const STD_MODULES: &[(&str, &str)] = &[("input", include_str!("../std/input.ely")), ("ease", include_str!("../std/ease.ely")), ("image", include_str!("../std/image.ely")), ("py", include_str!("../std/py.ely")), ("big", include_str!("../std/big.ely")), ("compress", include_str!("../std/compress.ely")), ("memcache", include_str!("../std/memcache.ely")), ("sql", include_str!("../std/sql.ely")), ("hash", include_str!("../std/hash.ely")), ("postgres", include_str!("../std/postgres.ely")), ("form", include_str!("../std/form.ely"))];

/// The standard modules a file's source uses (`input.x`, not after a dot)
/// and doesn't name itself (`let input`, a parameter `input:`, `as input`).
pub(crate) fn std_modules_used(source: &str) -> Vec<&'static str> {
    // The source's words, each with the characters around it.
    let chars: Vec<char> = source.chars().collect();
    let word = |c: char| c.is_alphanumeric() || c == '_';
    let mut words: Vec<(usize, usize)> = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        // Text in quotes and comments isn't code: "postgres://..." names no module.
        if chars[i] == '"' {
            i += 1;
            while i < chars.len() && chars[i] != '"' {
                i += if chars[i] == '\\' { 2 } else { 1 };
            }
            i += 1;
        } else if chars[i] == '/' && chars.get(i + 1) == Some(&'/') {
            while i < chars.len() && chars[i] != '\n' {
                i += 1;
            }
        } else if word(chars[i]) {
            let start = i;
            while i < chars.len() && word(chars[i]) {
                i += 1;
            }
            words.push((start, i));
        } else {
            i += 1;
        }
    }
    let text = |(a, b): (usize, usize)| chars[a..b].iter().collect::<String>();
    STD_MODULES
        .iter()
        .map(|(n, _)| *n)
        .filter(|n| {
            let mut used = false;
            for (k, &(a, b)) in words.iter().enumerate() {
                if text((a, b)) != *n {
                    continue;
                }
                let before = if k > 0 { text(words[k - 1]) } else { String::new() };
                if matches!(before.as_str(), "let" | "var" | "func" | "class" | "state" | "for" | "as") {
                    return false;
                }
                let next = chars[b..].iter().find(|c| **c != ' ' && **c != '\t');
                if next == Some(&':') {
                    return false;
                }
                if chars.get(b) == Some(&'.') && (a == 0 || chars[a - 1] != '.') {
                    used = true;
                }
            }
            used
        })
        .collect()
}

/// A program given as text (the playground), with the standard modules it
/// uses put in front, as `load_with_imports` does for a file.
/// Also gives the aliases, whose calls are renamed as for a file.
pub fn with_std_modules(file: &PathBuf, source: &str, program: ast::Program) -> error::Result<(ast::Program, std::collections::HashSet<String>)> {
    let used = std_modules_used(source);
    if used.is_empty() {
        return Ok((program, std::collections::HashSet::new()));
    }
    let mut state = Loading { items: Vec::new(), aliases: std::collections::HashSet::new(), init_count: 0, loaded: std::collections::HashMap::new(), plain: std::collections::HashSet::new(), stack: Vec::new(), sheets: Vec::new() };
    let span = program.items.first().map(|i| i.span.clone()).unwrap_or_else(|| crate::error::SourceSpan::new(0, 0));
    for name in used {
        let path = format!("std/{}", name);
        import_into(file, &path, &Some(name.to_string()), &mut state)?;
        state.items.push(ast::Node::new(ast::Item::Import(path, Some(name.to_string())), span.clone()));
    }
    state.items.extend(program.items);
    Ok((ast::Program { items: state.items }, state.aliases))
}

pub fn load_with_imports(file: &PathBuf) -> error::Result<(String, ast::Program, std::collections::HashSet<String>)> {
    let source = read_source(file)?;

    // Parse the root file
    let root_program = elyx::parse_file(file, &source)?;

    // Resolve imports by loading referenced files
    let mut state = Loading { items: Vec::new(), aliases: std::collections::HashSet::new(), init_count: 0, loaded: std::collections::HashMap::new(), plain: std::collections::HashSet::new(), stack: Vec::new(), sheets: Vec::new() };
    // The standard modules it uses come first, as an import would.
    for name in std_modules_used(&source) {
        let path = format!("std/{}", name);
        import_into(file, &path, &Some(name.to_string()), &mut state)?;
        // Kept, as an `import ... as input` is (see below).
        state.items.push(ast::Node::new(ast::Item::Import(path, Some(name.to_string())), root_program.items.first().map(|i| i.span.clone()).unwrap_or_else(|| ast::Node::new((), crate::error::SourceSpan::new(0, 0)).span)));
    }

    for item in &root_program.items {
        match &item.value {
            ast::Item::Import(import_path, alias) => {
                import_into(file, import_path, alias, &mut state).map_err(|e| at_import(e, &item.span))?;
                // Kept (the backends skip it), so errors can say `lib.Box`.
                if alias.is_some() {
                    state.items.push(item.clone());
                }
            }
            _ => state.items.push(item.clone()),
        }
    }

    // Style sheets become the views' props and the theme's roles.
    super::stylesheet::apply(&mut state.items, &state.sheets)?;

    Ok((source, ast::Program { items: state.items }, state.aliases))
}

/// An import error with no place of its own happened at the import line.
fn at_import(mut e: error::CompileError, span: &crate::error::SourceSpan) -> error::CompileError {
    if e.span.is_none() {
        e.span = Some(span.clone());
    }
    e
}

/// What loading a program's imports has gathered so far.
struct Loading {
    items: Vec<ast::Node<ast::Item>>,
    aliases: std::collections::HashSet<String>,
    init_count: usize,
    /// Each file loaded, by its alias: loaded once, however many import it.
    loaded: std::collections::HashMap<Option<String>, PathBuf>,
    /// Each file imported without an alias: loaded once too, however many
    /// paths reach it (A imports B and C, and both import D: one D, one copy
    /// of its variables).
    plain: std::collections::HashSet<PathBuf>,
    stack: Vec<PathBuf>,
    /// The style sheets imported (`import "styles.css"`), in order.
    sheets: Vec<super::stylesheet::Sheet>,
}

/// Load `import_path` (imported by `file`) and, first, what it imports.
fn import_into(file: &Path, import_path: &str, alias: &Option<String>, state: &mut Loading) -> error::Result<()> {
    if super::stylesheet::is_style_sheet(import_path) {
        let from_dir = file.parent().unwrap_or(Path::new("."));
        let resolved = find_import_file(from_dir, import_path).map_err(error::CompileError::new)?;
        let resolved = resolved.canonicalize().unwrap_or(resolved);
        if state.plain.insert(resolved.clone()) {
            state.sheets.push(super::stylesheet::load(&resolved)?);
        }
        return Ok(());
    }
    {
        {
            {
                // A standard module comes from the compiler itself (so the
                // playground, with no files, has it too).
                let std_text = import_path.trim().trim_matches('"').strip_prefix("std/").map(|n| {
                    STD_MODULES.iter().find(|(m, _)| *m == n).map(|(_, t)| *t).ok_or_else(|| error::CompileError::new(format!("there's no standard module `{}` (there are: {})", n, STD_MODULES.iter().map(|(m, _)| *m).collect::<Vec<_>>().join(", "))))
                });
                let std_text = match std_text {
                    Some(t) => Some(t?),
                    None => None,
                };
                let resolved = if std_text.is_some() {
                    PathBuf::from(format!("std/{}.ely", import_path.trim().trim_matches('"').trim_start_matches("std/")))
                } else {
                    // Resolve relative to the importing file's directory
                    let from_dir = file.parent().unwrap_or(Path::new("."));
                    let resolved = find_import_file(from_dir, import_path)
                        .map_err(|e| error::CompileError::new(e))?;
                    resolved.canonicalize().unwrap_or(resolved)
                };
                if alias.is_some() {
                    match state.loaded.get(alias) {
                        Some(earlier) if *earlier == resolved => return Ok(()),
                        Some(earlier) => {
                            return Err(error::CompileError::new(format!(
                                "two different files are imported as `{}`: {} and {}",
                                alias.as_deref().unwrap_or(""),
                                earlier.display(),
                                resolved.display()
                            )))
                        }
                        None => {}
                    }
                }
                if alias.is_none() && state.plain.contains(&resolved) {
                    return Ok(());
                }
                if state.stack.contains(&resolved) {
                    return Err(error::CompileError::new(format!("{} imports itself through other files", resolved.display())));
                }

                // Read and parse the imported file
                let imported_source = match std_text {
                    Some(t) => t.to_string(),
                    None => read_source(&resolved)?,
                };
                let mut imported_program = elyx::parse_file(&resolved, &imported_source)?;
                {
                    // A standard module may use another (postgres uses hash), but not itself.
                    let own = import_path.trim().trim_matches('"').strip_prefix("std/");
                    let span = imported_program.items.first().map(|i| i.span.clone()).unwrap_or_else(|| crate::error::SourceSpan::new(0, 0));
                    for name in std_modules_used(&imported_source).into_iter().filter(|n| Some(*n) != own) {
                        imported_program.items.insert(0, ast::Node::new(ast::Item::Import(format!("std/{}", name), Some(name.to_string())), span.clone()));
                    }
                }

                // What it imports comes first (the standard modules it uses too).
                state.stack.push(resolved.clone());
                for it in &imported_program.items {
                    if let ast::Item::Import(inner, inner_alias) = &it.value {
                        import_into(&resolved, inner, inner_alias, state).map_err(|e| at_import(e, &it.span))?;
                    }
                }
                state.stack.pop();
                if alias.is_some() {
                    state.loaded.insert(alias.clone(), resolved.clone());
                } else {
                    state.plain.insert(resolved.clone());
                }
                let module_aliases = &mut state.aliases;
                let all_items = &mut state.items;

                // The module's own top-level names, which get the alias prefix.
                let own_names: std::collections::HashSet<String> = imported_program
                    .items
                    .iter()
                    .filter_map(|it| match &it.value {
                        ast::Item::Function(f) => Some(f.name.clone()),
                        ast::Item::Class(c) => Some(c.name.clone()),
                        _ => None,
                    })
                    .collect();
                // Its own type names (typealiases, classes, enums), which get the
                // prefix in its signatures too.
                let own_types: std::collections::HashSet<String> = imported_program
                    .items
                    .iter()
                    .filter_map(|it| match &it.value {
                        ast::Item::TypeAlias(t) => Some(t.name.clone()),
                        ast::Item::Class(c) => Some(c.name.clone()),
                        ast::Item::Interface(i) => Some(i.name.clone()),
                        ast::Item::Enum(e) => Some(e.name.clone()),
                        _ => None,
                    })
                    .collect();
                // The file's setup: its top-level code (`__init_main` when it also
                // has a `func main()`, which then isn't run on import).
                let has_setup = imported_program
                    .items
                    .iter()
                    .any(|it| matches!(&it.value, ast::Item::Function(f) if f.name == "__init_main"));
                let setup_name = if has_setup { "__init_main" } else { "main" };
                let is_setup = |it: &ast::Item| matches!(it, ast::Item::Function(f) if f.name == setup_name);
                // The module's top-level variables, which also get the prefix.
                let module_vars: std::collections::HashSet<String> = imported_program
                    .items
                    .iter()
                    .find_map(|it| match &it.value {
                        ast::Item::Function(f) if f.name == setup_name => Some(ast::module_var_names(&f.body)),
                        _ => None,
                    })
                    .unwrap_or_default()
                    .into_iter()
                    .collect();
                let init_name = format!("__init_{}", state.init_count);
                state.init_count += 1;
                // Add all items from the imported file (skip its own imports for now)
                for imported_item in &imported_program.items {
                    let skipped_main = has_setup
                        && matches!(&imported_item.value, ast::Item::Function(f) if f.name == "main");
                    // An imported file's tests stay with it: `elysium test` on that file runs them.
                    let is_spec = matches!(imported_item.value, ast::Item::Spec(..));
                    if !matches!(imported_item.value, ast::Item::Import(..)) && !skipped_main && !is_spec {
                        let mut renamed = imported_item.clone();
                        // If alias is present, prefix all item names with `{alias}_`
                        if let Some(alias_name) = alias {
                            module_aliases.insert(alias_name.clone());
                            match &mut renamed.value {
                                ast::Item::Function(f) => {
                                    f.name = format!("{}_{}", alias_name, f.name);
                                }
                                ast::Item::Class(c) => {
                                    c.name = format!("{}_{}", alias_name, c.name);
                                }
                                ast::Item::Interface(i) => {
                                    i.name = format!("{}_{}", alias_name, i.name);
                                }
                                ast::Item::Enum(e) => {
                                    e.name = format!("{}_{}", alias_name, e.name);
                                }
                                ast::Item::TypeAlias(ta) => {
                                    ta.name = format!("{}_{}", alias_name, ta.name);
                                }
                                ast::Item::Component(c) => {
                                    c.name = format!("{}_{}", alias_name, c.name);
                                }
                                // A kind keeps its name (`needs gps` anywhere); its probe
                                // is one of the module's functions, renamed above.
                                ast::Item::Hardware(h) => {
                                    if let Some(p) = &mut h.probe {
                                        *p = format!("{}_{}", alias_name, p);
                                    }
                                }
                                _ => {}
                            }
                        }
                        // Calls inside the module to its own functions follow the
                        // rename, and so do uses of its top-level variables (except
                        // in a function with a local of the same name).
                        if let Some(alias_name) = alias {
                            let rename_in = |body: &mut ast::Block, params: &[ast::Param], is_main: bool| {
                                let mut locals = std::collections::HashSet::new();
                                if !is_main {
                                    ast::declared_names(body, &mut locals);
                                    locals.extend(params.iter().map(|p| p.name.clone()));
                                }
                                let mut rename = |e: &mut ast::Expr| match e {
                                    ast::Expr::Call { callee, .. } => {
                                        if let ast::Expr::Identifier(n) = &mut callee.value {
                                            if own_names.contains(n.as_str()) {
                                                *n = format!("{}_{}", alias_name, n);
                                            }
                                        }
                                    }
                                    ast::Expr::Identifier(n) => {
                                        if module_vars.contains(n.as_str()) && !locals.contains(n.as_str()) {
                                            *n = format!("{}_{}", alias_name, n);
                                        }
                                    }
                                    _ => {}
                                };
                                ast::walk_block_exprs_mut(body, &mut rename);
                                // Its own type names inside bodies too: `var pieces: [Piece] = []`,
                                // `(p: Piece) -> ...`, `x is Piece` (else they'd name a type that
                                // isn't there any more: "expected Piece, got house.Piece").
                                body_types(body, &own_types, alias_name);
                                if is_main {
                                    for s in &mut body.statements {
                                        if let ast::Stmt::Let(l) = &mut s.value {
                                            if module_vars.contains(&l.value.name) {
                                                l.value.name = format!("{}_{}", alias_name, l.value.name);
                                            }
                                        }
                                    }
                                }
                            };
                            // `-> Calibration` in the module is `-> bme280_Calibration` now.
                            fn rename_type(t: &mut ast::TypeExpr, own: &std::collections::HashSet<String>, alias: &str) {
                                match t {
                                    ast::TypeExpr::Named(n) | ast::TypeExpr::Generic(n, _) if own.contains(n.as_str()) => {
                                        *n = format!("{}_{}", alias, n);
                                    }
                                    _ => {}
                                }
                                match t {
                                    ast::TypeExpr::Generic(_, ts) | ast::TypeExpr::Union(ts) | ast::TypeExpr::Tuple(ts) => {
                                        ts.iter_mut().for_each(|x| rename_type(x, own, alias))
                                    }
                                    ast::TypeExpr::Array(x) | ast::TypeExpr::Option(x) => rename_type(x, own, alias),
                                    ast::TypeExpr::Result(a, b) => {
                                        rename_type(a, own, alias);
                                        rename_type(b, own, alias);
                                    }
                                    ast::TypeExpr::Function(ps, r, _) => {
                                        ps.iter_mut().for_each(|x| rename_type(x, own, alias));
                                        rename_type(r, own, alias);
                                    }
                                    ast::TypeExpr::Record(fs) => fs.iter_mut().for_each(|(_, x)| rename_type(x, own, alias)),
                                    _ => {}
                                }
                            }
                            fn body_types(body: &mut ast::Block, own: &std::collections::HashSet<String>, alias: &str) {
                                for st in &mut body.statements {
                                    stmt_types(&mut st.value, own, alias);
                                }
                                ast::walk_block_exprs_mut(body, &mut |e: &mut ast::Expr| match e {
                                    ast::Expr::Lambda { params, .. } => {
                                        for p in params.iter_mut() {
                                            if let Some(t) = &mut p.type_ann {
                                                rename_type(t, own, alias);
                                            }
                                        }
                                    }
                                    ast::Expr::Block(b) => {
                                        for st in &mut b.statements {
                                            stmt_types(&mut st.value, own, alias);
                                        }
                                    }
                                    ast::Expr::Is { type_name, .. } if own.contains(type_name.as_str()) => {
                                        *type_name = format!("{}_{}", alias, type_name);
                                    }
                                    _ => {}
                                });
                            }
                            // The `let` annotations in a statement and the blocks inside it.
                            fn stmt_types(st: &mut ast::Stmt, own: &std::collections::HashSet<String>, alias: &str) {
                                let blocks = |b: &mut ast::Block| {
                                    for s in &mut b.statements {
                                        stmt_types(&mut s.value, own, alias);
                                    }
                                };
                                match st {
                                    ast::Stmt::Let(l) => {
                                        if let Some(t) = &mut l.value.type_ann {
                                            rename_type(t, own, alias);
                                        }
                                    }
                                    ast::Stmt::If(i) => {
                                        blocks(&mut i.value.then_block);
                                        if let Some(b) = &mut i.value.else_block {
                                            blocks(b);
                                        }
                                    }
                                    ast::Stmt::For(x) => blocks(&mut x.value.body),
                                    ast::Stmt::While(w) => blocks(&mut w.value.body),
                                    ast::Stmt::Match(m) => m.value.arms.iter_mut().for_each(|a| blocks(&mut a.body)),
                                    ast::Stmt::TryCatch(t) => {
                                        blocks(&mut t.value.try_block);
                                        blocks(&mut t.value.catch_block);
                                        if let Some(b) = &mut t.value.finally_block {
                                            blocks(b);
                                        }
                                    }
                                    ast::Stmt::OnlyGuard(g) => blocks(&mut g.value.body),
                                    ast::Stmt::UnsafeBlock(u) => blocks(&mut u.value.body),
                                    ast::Stmt::Bench(b) => blocks(&mut b.value.body),
                                    ast::Stmt::Parallel(p) => p.value.items.iter_mut().for_each(|s| stmt_types(&mut s.value, own, alias)),
                                    _ => {}
                                }
                            }
                            let sig = |f: &mut ast::Function| {
                                for p in &mut f.params {
                                    if let Some(t) = &mut p.type_ann {
                                        rename_type(t, &own_types, alias_name);
                                    }
                                }
                                if let Some(t) = &mut f.return_type {
                                    rename_type(t, &own_types, alias_name);
                                }
                            };
                            match &mut renamed.value {
                                ast::Item::Function(f) => sig(f),
                                ast::Item::Class(c) => {
                                    for field in &mut c.fields {
                                        if let Some(t) = &mut field.type_ann {
                                            rename_type(t, &own_types, alias_name);
                                        }
                                    }
                                    c.methods.iter_mut().for_each(sig);
                                    for i in &mut c.implements {
                                        if own_types.contains(i.as_str()) {
                                            *i = format!("{}_{}", alias_name, i);
                                        }
                                    }
                                }
                                ast::Item::Interface(i) => i.methods.iter_mut().for_each(sig),
                                ast::Item::TypeAlias(ta) => rename_type(&mut ta.type_expr, &own_types, alias_name),
                                _ => {}
                            }
                            match &mut renamed.value {
                                ast::Item::Function(f) => {
                                    let is_main = is_setup(&imported_item.value);
                                    let params = f.params.clone();
                                    rename_in(&mut f.body, &params, is_main);
                                }
                                ast::Item::Class(c) => {
                                    for m in &mut c.methods {
                                        let params = m.params.clone();
                                        rename_in(&mut m.body, &params, false);
                                    }
                                }
                                _ => {}
                            }
                        }
                        // An imported file's top-level code is its initializer.
                        if let ast::Item::Function(f) = &mut renamed.value {
                            if is_setup(&imported_item.value) {
                                f.name = init_name.clone();
                            }
                        }
                        all_items.push(renamed);
                    }
                }
            }
        }
    }
    Ok(())
}

/// Walk up from `dir` to find the project root (directory containing elysium.json).
pub fn find_project_root(dir: &std::path::Path) -> Option<PathBuf> {
    manifest::find_project_root(dir)
}

/// Map pre-scope package names to the official `@elysium/*` registry names.
fn legacy_package_alias(name: &str) -> &str {
    match name {
        "langchain" => "@elysium/langchain",
        "langgraph" => "@elysium/langgraph",
        "auth" => "@elysium/auth",
        "ble" => "@elysium/ble",
        "zigbee" => "@elysium/zigbee",
        other => other,
    }
}

/// `dir` joined with `rel`, with its `.` and `..` worked out. Windows'
/// canonical paths (`\\?\C:\...`) take each part literally, so
/// `\\?\C:\app\.\shapes.ely` would name no file.
fn join_clean(dir: &std::path::Path, rel: &str) -> PathBuf {
    let mut out = dir.to_path_buf();
    for part in std::path::Path::new(rel).components() {
        match part {
            std::path::Component::CurDir => {}
            std::path::Component::ParentDir => {
                out.pop();
            }
            other => out.push(other.as_os_str()),
        }
    }
    out
}

/// Try to resolve an import path relative to the source directory.
/// Supports:
///   import "./foo.ely"       — relative to importing file
///   import "@/foo"             — relative to project root
///   import "@/sub/bar"
///   import "#/package"        — package in the project's packages/ directory
pub fn find_import_file(from_dir: &std::path::Path, import_path: &str) -> std::result::Result<PathBuf, String> {
    let clean = import_path.trim().trim_matches('"');
    // Walk up from the real folder, even when the file was named relatively
    // (`examples/a.ely` has the parent `examples`, which has no parent of its own).
    let absolute = if from_dir.as_os_str().is_empty() { std::path::PathBuf::from(".") } else { from_dir.to_path_buf() };
    let absolute = absolute.canonicalize().unwrap_or(absolute);
    let from_dir = absolute.as_path();


    // Resolve @/ prefix: relative to project root
    if let Some(rest) = clean.strip_prefix("@/") {
        let root = find_project_root(from_dir)
            .ok_or_else(|| format!("cannot find project root (elysium.json) from `{}`", from_dir.display()))?;
        let candidate = join_clean(&root, rest);
        // Try exact path
        if candidate.exists() {
            return Ok(candidate);
        }
        // Try with .ely extension
        let with_ely = join_clean(&root, &format!("{}.ely", rest.trim_end_matches(".elyx")));
        if with_ely.exists() {
            return Ok(with_ely);
        }
        // Try with .elyx extension
        let with_elyx = join_clean(&root, &format!("{}.elyx", rest.trim_end_matches(".ely")));
        if with_elyx.exists() {
            return Ok(with_elyx);
        }
        return Err(format!(
            "there's no file `{}` to import (looked for {}, {}.ely and {}.elyx from the project's folder, where elysium.json is)",
            clean,
            rest,
            rest.trim_end_matches(".elyx").trim_end_matches(".ely"),
            rest.trim_end_matches(".ely").trim_end_matches(".elyx")
        ));
    }

    // Resolve #/ prefix: package installed from the registry (into elysium_modules/)
    if let Some(pkg_name) = clean.strip_prefix("#/") {
        let root = find_project_root(from_dir)
            .ok_or_else(|| format!("cannot find project root (elysium.json) from `{}`", from_dir.display()))?;
        // Legacy short names → official @elysium/* scope
        let pkg_name = legacy_package_alias(pkg_name);
        let mods_dir = root.join("elysium_modules");
        let pkg_dir = mods_dir.join(pkg_name);

        // Try elysium_modules/<name>/<entry> from manifest
        let manifest_path = pkg_dir.join("elysium.json");
        if manifest_path.exists() {
            // Read manifest to find entry file
            if let Ok(content) = std::fs::read_to_string(&manifest_path) {
                if let Ok(manifest) = serde_json::from_str::<HashMap<String, serde_json::Value>>(&content) {
                    let entry = manifest.get("entry")
                        .and_then(|v| v.as_str())
                        .unwrap_or("main.ely");
                    let entry_path = pkg_dir.join(entry);
                    if entry_path.exists() {
                        return Ok(entry_path);
                    }
                }
            }
        }
        // Fallback: try elysium_modules/<name>/main.ely
        let main_path = pkg_dir.join("main.ely");
        if main_path.exists() {
            return Ok(main_path);
        }
        // Fallback: try elysium_modules/<name>.ely
        let single_path = mods_dir.join(format!("{}.ely", pkg_name));
        if single_path.exists() {
            return Ok(single_path);
        }
        // Fallback: try packages/<name>/elysium.json → reads entry field (directory package)
        let pkg_local_dir = root.join("packages").join(pkg_name);
        let pkg_local_manifest = pkg_local_dir.join("elysium.json");
        if pkg_local_manifest.exists() {
            if let Ok(content) = std::fs::read_to_string(&pkg_local_manifest) {
                if let Ok(manifest) = serde_json::from_str::<HashMap<String, serde_json::Value>>(&content) {
                    let entry = manifest.get("entry")
                        .and_then(|v| v.as_str())
                        .unwrap_or("main.ely");
                    let entry_path = pkg_local_dir.join(entry);
                    if entry_path.exists() {
                        return Ok(entry_path);
                    }
                }
            }
        }
        // Fallback: try packages/<name>.ely (development: legacy single file)
        let pkg_path = root.join("packages").join(format!("{}.ely", pkg_name));
        if pkg_path.exists() {
            return Ok(pkg_path);
        }
        // Fallback: try packages/<name>/main.ely (development: legacy directory)
        let pkg_dir_path = pkg_local_dir.join("main.ely");
        if pkg_dir_path.exists() {
            return Ok(pkg_dir_path);
        }
        return Err(format!(
            "there's no package `{}` in this project. Run `elysium add {}`: it brings it from the Elysium registry, or ports the npm package `{}` to Elysium if its license allows. (Looked in: {}, {}, {}, {}, {}, {})",
            pkg_name,
            pkg_name,
            pkg_name,
            pkg_dir.display(),
            main_path.display(),
            single_path.display(),
            pkg_local_manifest.display(),
            pkg_path.display(),
            pkg_dir_path.display()
        ));
    }

    // Regular relative path
    let candidate = join_clean(from_dir, clean);

    // Try exact path
    if candidate.exists() {
        return Ok(candidate);
    }

    // Try with .ely extension
    let with_ely = join_clean(from_dir, &format!("{}.ely", clean.trim_end_matches(".elyx")));
    if with_ely.exists() {
        return Ok(with_ely);
    }

    // Try with .elyx extension
    let with_elyx = join_clean(from_dir, &format!("{}.elyx", clean.trim_end_matches(".ely")));
    if with_elyx.exists() {
        return Ok(with_elyx);
    }

    Err(format!(
        "there's no file `{}` to import (looked for {}, {}.ely and {}.elyx next to this file)",
        clean,
        clean,
        clean.trim_end_matches(".elyx").trim_end_matches(".ely"),
        clean.trim_end_matches(".ely").trim_end_matches(".elyx")
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    #[test]
    fn dot_parts_are_worked_out() {
        let dir = Path::new("/app/src");
        assert_eq!(join_clean(dir, "./shapes.ely"), PathBuf::from("/app/src/shapes.ely"));
        assert_eq!(join_clean(dir, "../lib/a.ely"), PathBuf::from("/app/lib/a.ely"));
        assert_eq!(join_clean(dir, "b.ely"), PathBuf::from("/app/src/b.ely"));
    }

    #[test]
    fn test_find_import_file_relative_exact() {
        // Use project root for a known path
        let project_root = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
        let dir = project_root.join("core").join("examples");
        let result = find_import_file(&dir, "discount.ely");
        assert!(result.is_ok(), "should find discount.ely: {:?}", result);
    }

    #[test]
    fn test_find_import_file_relative_adds_ely_extension() {
        let project_root = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
        let dir = project_root.join("core").join("examples");
        let result = find_import_file(&dir, "discount");
        assert!(result.is_ok(), "should find discount.ely by adding extension: {:?}", result);
    }

    #[test]
    fn test_find_import_file_nonexistent_returns_err() {
        let dir = Path::new("/tmp");
        let result = find_import_file(dir, "nonexistent_file_abc123.ely");
        assert!(result.is_err(), "should error for nonexistent file");
    }

    #[test]
    fn test_legacy_package_alias_maps_known() {
        assert_eq!(legacy_package_alias("langchain"), "@elysium/langchain");
        assert_eq!(legacy_package_alias("auth"), "@elysium/auth");
    }

    #[test]
    fn test_legacy_package_alias_passthrough_unknown() {
        assert_eq!(legacy_package_alias("unknown"), "unknown");
        assert_eq!(legacy_package_alias("react"), "react");
    }

    #[test]
    fn test_load_with_imports_root_program_only() {
        // A file with no imports should still parse and return empty module_aliases
        let mut tmp = std::env::temp_dir();
        tmp.push("_ely_test_noimports.ely");
        std::fs::write(&tmp, "func f() {}").unwrap();
        let result = load_with_imports(&tmp);
        assert!(result.is_ok(), "should parse file without imports: {:?}", result);
        let (_, program, aliases) = result.unwrap();
        assert!(aliases.is_empty(), "no module aliases expected");
        assert!(!program.items.is_empty(), "should have at least one item");
        let _ = std::fs::remove_file(&tmp);
    }
}
