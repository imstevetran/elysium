//! Platform code (decision 8): `expect func` declares an API once, and
//! `actual(js) func` / `actual(native) func` implement it per target.
//! Building for a target keeps that target's `actual`; `elysium check`
//! checks every `actual` against its `expect`.

use crate::ast::{self, Function, Item, Platform};
use crate::error::{CompileError, Result};
use std::collections::HashMap;

/// The targets `actual(...)` can name.
pub const TARGETS: &[&str] = &["native", "js", "dart", "flutter", "arduino"];

fn sig_text(t: &Option<ast::TypeExpr>) -> String {
    match t {
        Some(t) => type_text(t),
        None => "(no type)".into(),
    }
}

fn type_text(t: &ast::TypeExpr) -> String {
    use ast::TypeExpr::*;
    match t {
        Named(n) => n.clone(),
        Generic(n, ps) => format!("{}<{}>", n, ps.iter().map(type_text).collect::<Vec<_>>().join(", ")),
        Array(inner) => format!("[{}]", type_text(inner)),
        Option(inner) => format!("{}?", type_text(inner)),
        other => format!("{:?}", other),
    }
}

/// Why an `actual` doesn't match its `expect`, if it doesn't.
fn mismatch(expect: &Function, actual: &Function) -> Option<String> {
    if expect.params.len() != actual.params.len() {
        return Some(format!(
            "it takes {} parameter{}, but the `expect` takes {}",
            actual.params.len(),
            if actual.params.len() == 1 { "" } else { "s" },
            expect.params.len()
        ));
    }
    for (i, (e, a)) in expect.params.iter().zip(&actual.params).enumerate() {
        let (et, at) = (sig_text(&e.type_ann), sig_text(&a.type_ann));
        if et != at {
            return Some(format!("parameter {} (`{}`) is {} here but {} in the `expect`", i, a.name, at, et));
        }
    }
    let (er, ar) = (sig_text(&expect.return_type), sig_text(&actual.return_type));
    if er != ar {
        return Some(format!("it returns {} here but {} in the `expect`", ar, er));
    }
    if expect.is_async != actual.is_async {
        return Some("one is `async` and the other isn't".into());
    }
    if expect.is_throws != actual.is_throws {
        return Some("one is marked `throws` and the other isn't".into());
    }
    None
}

/// Check every `expect`/`actual` pair, then keep the bodies for `target`
/// (`None`: keep them all, renamed, so each one is type-checked).
pub fn select_platform(program: &mut ast::Program, target: Option<&str>) -> Result<()> {
    let mut expects: HashMap<String, Function> = HashMap::new();
    let mut actuals: HashMap<String, Vec<(Vec<String>, Function)>> = HashMap::new();
    for item in &program.items {
        if let Item::Function(f) = &item.value {
            match &f.platform {
                Platform::Expect => {
                    if expects.insert(f.name.clone(), f.clone()).is_some() {
                        return Err(CompileError::new(format!("`expect func {}` is declared twice", f.name)));
                    }
                }
                Platform::Actual(ts) => actuals.entry(f.name.clone()).or_default().push((ts.clone(), f.clone())),
                Platform::Common => {}
            }
        }
    }
    if expects.is_empty() && actuals.is_empty() {
        return Ok(());
    }
    for (name, list) in &actuals {
        let Some(e) = expects.get(name) else {
            return Err(CompileError::new(format!(
                "`actual func {}` has no `expect func {}` to implement. Declare it once with `expect func {}(...)`",
                name, name, name
            )));
        };
        let mut seen: HashMap<&str, ()> = HashMap::new();
        for (ts, a) in list {
            for t in ts {
                if !TARGETS.contains(&t.as_str()) {
                    return Err(CompileError::new(format!(
                        "`actual({})` names an unknown target. The targets are: {}",
                        t,
                        TARGETS.join(", ")
                    )));
                }
                if seen.insert(t.as_str(), ()).is_some() {
                    return Err(CompileError::new(format!("`{}` has two `actual` bodies for {}", name, t)));
                }
            }
            if let Some(why) = mismatch(e, a) {
                return Err(CompileError::new(format!(
                    "`actual({}) func {}` doesn't match its `expect`: {}",
                    ts.join(", "),
                    name,
                    why
                )));
            }
        }
    }

    let mut chosen: HashMap<String, Function> = HashMap::new();
    if let Some(t) = target {
        // A Flutter app runs Dart, so `actual(dart)` serves it when there's no `actual(flutter)`.
        let wanted: Vec<&str> = if t == "flutter" { vec!["flutter", "dart"] } else { vec![t] };
        for (name, list) in &actuals {
            let found = wanted.iter().find_map(|w| list.iter().find(|(ts, _)| ts.iter().any(|x| x == w)));
            if let Some((_, f)) = found {
                chosen.insert(name.clone(), f.clone());
            }
        }
        let mut missing: Vec<&String> = expects.keys().filter(|n| !chosen.contains_key(*n)).collect();
        missing.sort();
        if let Some(n) = missing.first() {
            return Err(CompileError::new(format!(
                "`{}` is declared with `expect` but has no `actual({})`, so this program can't be built for {}. Add `actual({}) func {}(...) {{ ... }}`",
                n, t, t, t, n
            )));
        }
    }

    let items = std::mem::take(&mut program.items);
    for mut item in items {
        if let Item::Function(f) = &mut item.value {
            match f.platform.clone() {
                Platform::Common => {}
                Platform::Expect => match target {
                    // Replaced by the chosen body, where the `expect` was declared.
                    Some(_) => {
                        let mut body = chosen.remove(&f.name).expect("checked above");
                        body.platform = Platform::Common;
                        *f = body;
                    }
                    // For checking: the signature, with no body to check.
                    None => {
                        f.stub_envs = Some(vec![]);
                        f.platform = Platform::Common;
                    }
                },
                Platform::Actual(ts) => match target {
                    Some(_) => continue,
                    None => {
                        // Only checked, never emitted: a name that reads well in errors.
                        f.name = format!("{} (actual {})", f.name, ts.join(", "));
                        f.platform = Platform::Common;
                    }
                },
            }
        }
        program.items.push(item);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parser::Parser;

    fn select(src: &str, target: Option<&str>) -> std::result::Result<Vec<String>, String> {
        let mut p = Parser::new(src).parse_program().map_err(|e| e.message)?;
        select_platform(&mut p, target).map_err(|e| e.message)?;
        Ok(p.items
            .iter()
            .filter_map(|i| match &i.value {
                Item::Function(f) => Some(format!("{}{}", f.name, if f.body.statements.is_empty() { "" } else { "{}" })),
                _ => None,
            })
            .collect())
    }

    const SRC: &str = "expect func f() -> Int\nactual(js) func f() -> Int { 1 }\nactual(native) func f() -> Int { 2 }";

    #[test]
    fn a_target_keeps_its_own_body() {
        assert_eq!(select(SRC, Some("js")).unwrap(), vec!["f{}"]);
        assert_eq!(select(SRC, Some("native")).unwrap(), vec!["f{}"]);
    }

    #[test]
    fn checking_keeps_every_body() {
        assert_eq!(select(SRC, None).unwrap(), vec!["f", "f (actual js){}", "f (actual native){}"]);
    }

    #[test]
    fn mistakes_are_reported() {
        let missing = select("expect func f() -> Int\nactual(js) func f() -> Int { 1 }", Some("native")).unwrap_err();
        assert!(missing.contains("has no `actual(native)`"), "{}", missing);
        let wrong = select("expect func f(x: Int) -> Int\nactual(js) func f(x: String) -> Int { 1 }", None).unwrap_err();
        assert!(wrong.contains("parameter 0 (`x`) is String here but Int in the `expect`"), "{}", wrong);
        let twice = select("expect func f() -> Int\nactual(js) func f() -> Int { 1 }\nactual(js) func f() -> Int { 2 }", None).unwrap_err();
        assert!(twice.contains("two `actual` bodies for js"), "{}", twice);
    }

    #[test]
    fn ordinary_programs_are_untouched() {
        assert_eq!(select("func actual(x: Int) -> Int { x }\nfunc g() -> Int { actual(1) }", Some("js")).unwrap(), vec!["actual{}", "g{}"]);
    }
}
