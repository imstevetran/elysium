//! Tree shaking for generated JavaScript: a program gets only the parts of
//! the runtime it uses, and only its own functions and classes that are
//! reached from somewhere.
//!
//! It works by name, on the shape the compiler writes:
//!
//! - The runtime is one closure: top-level statements two spaces in, then
//!   `return { ... }` with what the program can use as `__ely.<name>`. An
//!   entry is kept when the program (or the UI runtime) names
//!   `__ely.<name>`; a declaration is kept when something kept mentions
//!   its name. A statement that declares nothing (it does something when
//!   the runtime loads) is always kept.
//! - The program's top-level `function` and `class` declarations are kept
//!   when something else in the program mentions them; every other
//!   top-level statement is kept as it is.
//!
//! Mentions are found by name anywhere (in strings and comments too), so
//! it keeps a little too much rather than too little.

use std::collections::{HashMap, HashSet};

/// One top-level statement: its text and the names it declares (`None`
/// when it only does something, so it's always kept).
struct Stmt<'a> {
    text: &'a str,
    names: Option<Vec<String>>,
}

/// The names a piece of code mentions.
fn idents(code: &str) -> HashSet<&str> {
    let mut out = HashSet::new();
    let b = code.as_bytes();
    let mut i = 0;
    while i < b.len() {
        let c = b[i];
        if c.is_ascii_alphabetic() || c == b'_' || c == b'$' {
            let s = i;
            while i < b.len() && (b[i].is_ascii_alphanumeric() || b[i] == b'_' || b[i] == b'$') {
                i += 1;
            }
            out.insert(&code[s..i]);
        } else {
            i += 1;
        }
    }
    out
}

/// What `__ely.<name>` the code uses.
fn ely_uses(code: &str) -> HashSet<String> {
    let mut out = HashSet::new();
    let mut rest = code;
    while let Some(at) = rest.find("__ely.") {
        let after = &rest[at + 6..];
        let n = after.bytes().take_while(|c| c.is_ascii_alphanumeric() || *c == b'_' || *c == b'$').count();
        out.insert(after[..n].to_string());
        rest = &after[n..];
    }
    out
}

/// Splits at commas that aren't inside brackets.
fn split_top(s: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let (mut depth, mut start) = (0i32, 0);
    for (i, c) in s.char_indices() {
        match c {
            '(' | '[' | '{' => depth += 1,
            ')' | ']' | '}' => depth -= 1,
            ',' if depth == 0 => {
                out.push(&s[start..i]);
                start = i + 1;
            }
            _ => {}
        }
    }
    out.push(&s[start..]);
    out
}

fn is_ident(s: &str) -> bool {
    !s.is_empty() && s.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_' || c == b'$') && !s.as_bytes()[0].is_ascii_digit()
}

/// The names a statement declares, if it's a plain declaration.
fn declared(text: &str) -> Option<Vec<String>> {
    // Past the comments in front of it.
    let code = text.lines().map(|l| unmarked(l).trim()).find(|l| !l.is_empty() && !l.starts_with("//"))?;
    let word = |rest: &str| -> Option<String> {
        let n: String = rest.trim_start().chars().take_while(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '$').collect();
        is_ident(&n).then_some(n)
    };
    for kw in ["async function* ", "async function ", "function* ", "function ", "class "] {
        if let Some(rest) = code.strip_prefix(kw) {
            return word(rest).map(|n| vec![n]);
        }
    }
    for kw in ["const ", "let ", "var "] {
        if let Some(rest) = code.strip_prefix(kw) {
            // The whole statement (it may go on over lines), up to its `;`.
            let body = &text[text.find(code)? + kw.len()..];
            let mut names = Vec::new();
            for d in split_top(body.trim_end().trim_end_matches(';')) {
                let lhs = d.split('=').next().unwrap_or("").trim();
                if !is_ident(lhs) {
                    return None; // destructuring and the like: keep it
                }
                names.push(lhs.to_string());
            }
            let _ = rest;
            return Some(names);
        }
    }
    None
}

/// The line without the source-map marks at its start.
fn unmarked(mut line: &str) -> &str {
    while let Some(rest) = line.strip_prefix('\u{1}') {
        match rest.find('\u{2}') {
            Some(e) => line = &rest[e + 1..],
            None => break,
        }
    }
    line
}

/// Splits code into top-level statements, where a statement starts on a
/// line indented `indent` spaces with something other than a closing
/// bracket; comment lines go with the statement after them.
fn statements(code: &str, indent: usize) -> Vec<Stmt<'_>> {
    let mut starts = Vec::new();
    let mut pending_comment: Option<usize> = None;
    let mut offset = 0;
    for line in code.split_inclusive('\n') {
        // A source-map mark may come before the indentation.
        let probe = unmarked(line);
        let lead = probe.len() - probe.trim_start_matches(' ').len();
        let rest = probe[lead..].trim_end();
        if lead == indent && !rest.is_empty() {
            if rest.starts_with("//") {
                pending_comment.get_or_insert(offset);
            } else if !rest.starts_with(['}', ')', ']', '.', '?', ':', '+', '-', '|', '&']) {
                starts.push(pending_comment.take().unwrap_or(offset));
            } else {
                pending_comment = None;
            }
        } else if !rest.is_empty() && lead < indent {
            pending_comment = None;
        }
        offset += line.len();
    }
    let mut out = Vec::new();
    // Text before the first statement stays as a statement that declares nothing.
    if starts.first().map_or(true, |&s| s > 0) {
        let end = starts.first().copied().unwrap_or(code.len());
        out.push(Stmt { text: &code[..end], names: None });
    }
    for (k, &s) in starts.iter().enumerate() {
        let e = starts.get(k + 1).copied().unwrap_or(code.len());
        let text = &code[s..e];
        out.push(Stmt { text, names: declared(text) });
    }
    out
}

/// Which statements to keep: those that declare nothing, and those whose
/// names are reached from `roots` or from what's kept.
fn reach(stmts: &[Stmt], roots: HashSet<String>) -> Vec<bool> {
    let mut by_name: HashMap<&str, usize> = HashMap::new();
    for (i, s) in stmts.iter().enumerate() {
        for n in s.names.iter().flatten() {
            by_name.insert(n, i);
        }
    }
    let mut keep = vec![false; stmts.len()];
    let mut todo: Vec<usize> = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();
    let mut want = |name: &str, todo: &mut Vec<usize>, keep: &mut Vec<bool>| {
        if let Some(&i) = by_name.get(name) {
            if !keep[i] {
                keep[i] = true;
                todo.push(i);
            }
        }
    };
    for r in &roots {
        want(r, &mut todo, &mut keep);
    }
    for (i, s) in stmts.iter().enumerate() {
        if s.names.is_none() && !keep[i] {
            keep[i] = true;
            todo.push(i);
        }
    }
    while let Some(i) = todo.pop() {
        for id in idents(stmts[i].text) {
            if seen.insert(id.to_string()) {
                want(id, &mut todo, &mut keep);
            }
        }
    }
    keep
}

/// The runtime with only what `uses` (the program and the UI runtime) needs.
pub fn runtime(runtime: &str, uses: &str) -> String {
    let (Some(open), Some(ret)) = (runtime.find("(() => {\n"), runtime.rfind("\n  return {\n")) else {
        return runtime.to_string();
    };
    let body_start = open + "(() => {\n".len();
    let Some(ret_end) = runtime[ret..].find("\n  };\n").map(|e| ret + e) else {
        return runtime.to_string();
    };
    let body = &runtime[body_start..ret + 1];
    let entries_src = &runtime[ret + "\n  return {\n".len()..ret_end];
    let used = ely_uses(uses);

    // The entries asked for, and what their values name.
    let mut kept_entries = Vec::new();
    let mut roots: HashSet<String> = HashSet::new();
    for e in split_top(entries_src) {
        let t = e.trim();
        if t.is_empty() {
            continue;
        }
        let key = t.split(':').next().unwrap_or("").trim();
        if !used.contains(key) {
            continue;
        }
        kept_entries.push(t.to_string());
        roots.extend(idents(t).into_iter().map(String::from));
    }

    let stmts = statements(body, 2);
    let keep = reach(&stmts, roots);
    let mut out = String::with_capacity(runtime.len());
    out.push_str(&runtime[..body_start]);
    for (s, k) in stmts.iter().zip(&keep) {
        if *k {
            out.push_str(s.text);
        }
    }
    out.push_str("  return {\n    ");
    out.push_str(&kept_entries.join(",\n    "));
    out.push_str("\n");
    out.push_str(&runtime[ret_end + 1..]);
    out
}

/// The program without top-level functions and classes nothing names.
pub fn program(code: &str) -> String {
    let stmts: Vec<Stmt> = statements(code, 0)
        .into_iter()
        .map(|s| {
            // Only functions and classes can go; anything else may do something.
            let removable = s.names.is_some() && {
                let first = s.text.lines().map(|l| unmarked(l).trim()).find(|l| !l.is_empty() && !l.starts_with("//")).unwrap_or("");
                first.starts_with("function ") || first.starts_with("async function") || first.starts_with("class ")
            };
            Stmt { text: s.text, names: if removable { s.names } else { None } }
        })
        .collect();
    let keep = reach(&stmts, HashSet::new());
    stmts.iter().zip(&keep).filter(|(_, k)| **k).map(|(s, _)| s.text).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const RT: &str = "const __ely = (() => {\n  const a = 1;\n  // b's comment\n  function b() {\n    return a;\n  }\n  const unused = () => {\n    return 2;\n  };\n  let x = 0, y = 1;\n  if (a) console.log(\"loaded\");\n  return {\n    b, c: (n) => n + y,\n    unused,\n  };\n})();\n";

    #[test]
    fn the_runtime_keeps_what_is_used() {
        let out = runtime(RT, "__ely.b();");
        assert!(out.contains("function b()") && out.contains("const a = 1;") && out.contains("// b's comment"), "{out}");
        assert!(!out.contains("const unused"), "{out}");
        assert!(!out.contains("let x = 0"), "{out}");
        assert!(out.contains("console.log(\"loaded\")"), "statements that do something stay: {out}");
        assert!(out.ends_with("  return {\n    b\n  };\n})();\n"), "{out}");
        // c needs y, declared with x.
        let out = runtime(RT, "__ely.c(1);");
        assert!(out.contains("let x = 0, y = 1;") && !out.contains("function b()"), "{out}");
    }

    #[test]
    fn the_program_drops_what_nothing_names() {
        let code = "\"use strict\";\nfunction used() {\n  return 1;\n}\nfunction unused() {\n  return used();\n}\nclass Point {\n}\nlet p = 1;\n__ely.runMain(() => used());\n";
        let out = program(code);
        assert!(out.contains("function used()") && !out.contains("function unused()") && !out.contains("class Point"), "{out}");
        assert!(out.contains("let p = 1;") && out.contains("__ely.runMain"), "{out}");
    }
}
