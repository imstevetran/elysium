//! `elysium diagram`: pictures of a program, drawn from its source.
//!
//! - `flow`: one function's flow chart (its ifs, loops, matches, returns).
//! - `calls`: which function calls which, grouped by file.
//! - `modules`: which file imports which (and the packages they use).
//! - `data`: the classes, enums, interfaces and record types, their fields,
//!   and how they refer to each other.
//!
//! The result is Mermaid, which GitHub, GitLab, VS Code and most docs tools
//! draw where it's written; `as_markdown` and `as_html` wrap it for a README
//! or a page to open.

use crate::error::{self, CompileError, SourceSpan};
use crate::frontend::ast::{self, Block, Expr, Item, Pattern, Stmt, TypeExpr};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::{Path, PathBuf};

/// The kinds of diagram, with a line on each for `--help` and errors.
pub const KINDS: &[(&str, &str)] = &[
    ("flow", "a function's flow chart (--func NAME; main by default)"),
    ("calls", "which function calls which"),
    ("modules", "which file imports which"),
    ("data", "the classes, enums and record types, with their fields"),
    ("infra", "what the program runs and talks to: servers, jobs, hosts, files, devices"),
];

/// One file of the program, parsed on its own.
struct File {
    /// How it's shown: its path from the entry file's folder.
    name: String,
    /// The name its functions are called by from other files (the alias).
    alias: Option<String>,
    program: ast::Program,
    /// What it imports: the file (or package) and the alias.
    imports: Vec<(String, Option<String>)>,
}

/// The entry file and every file it imports, each once.
fn load(entry: &Path) -> error::Result<Vec<File>> {
    let full = entry.canonicalize().unwrap_or_else(|_| entry.to_path_buf());
    let root = full.parent().map(|p| p.to_path_buf()).unwrap_or_default();
    let mut files: Vec<File> = Vec::new();
    let mut seen: HashMap<PathBuf, usize> = HashMap::new();
    let mut queue: Vec<(PathBuf, Option<String>)> = vec![(entry.to_path_buf(), None)];
    while let Some((path, alias)) = queue.pop() {
        let key = path.canonicalize().unwrap_or_else(|_| path.clone());
        if let Some(&i) = seen.get(&key) {
            if files[i].alias.is_none() {
                files[i].alias = alias;
            }
            continue;
        }
        let source = crate::driver::read_source_text(&path)?;
        let program = crate::elyx::parse_file(&path, &source)?;
        let from = path.parent().unwrap_or(Path::new("."));
        let mut imports = Vec::new();
        for item in &program.items {
            if let Item::Import(what, alias) = &item.value {
                let shown = match crate::driver::find_import_file(from, what) {
                    Ok(found) if !what.starts_with("#/") => {
                        queue.push((found.clone(), alias.clone()));
                        shown_path(&found, &root)
                    }
                    _ => what.clone(),
                };
                imports.push((shown, alias.clone()));
            }
        }
        seen.insert(key, files.len());
        files.push(File { name: shown_path(&path, &root), alias, program, imports });
    }
    Ok(files)
}

fn shown_path(path: &Path, root: &Path) -> String {
    let full = path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
    let root = root.canonicalize().unwrap_or_else(|_| root.to_path_buf());
    full.strip_prefix(&root).map(|p| p.to_path_buf()).unwrap_or(full).to_string_lossy().replace('\\', "/")
}

/// The diagram `kind` of the program that starts at `entry`, as Mermaid.
pub fn diagram(kind: &str, entry: &Path, func: Option<&str>) -> error::Result<String> {
    let files = load(entry)?;
    match kind {
        "flow" | "flowchart" => flow(&files, func.unwrap_or("main")),
        "calls" | "call" | "dependencies" | "deps" => Ok(calls(&files)),
        "modules" | "module" | "imports" => Ok(modules(&files)),
        "data" | "entities" | "types" | "classes" | "uml" => Ok(data(&files)),
        "infra" | "infrastructure" | "system" => Ok(infra(&files)),
        _ => {
            let kinds: Vec<String> = KINDS.iter().map(|(k, what)| format!("  {:<8} {}", k, what)).collect();
            Err(CompileError::new(format!("there's no `{}` diagram. The kinds are:\n{}", kind, kinds.join("\n"))))
        }
    }
}

/// Mermaid in a Markdown block (for a README or an issue).
pub fn as_markdown(mermaid: &str) -> String {
    format!("```mermaid\n{}```\n", mermaid)
}

/// A page that draws the diagram (Mermaid's script comes from a CDN).
pub fn as_html(title: &str, mermaid: &str) -> String {
    format!(
        "<!DOCTYPE html>\n<html lang=\"en\">\n<head>\n<meta charset=\"utf-8\">\n<title>{t}</title>\n\
<style>body{{font-family:system-ui,sans-serif;margin:24px;background:#fff}}h1{{font-size:18px}}</style>\n</head>\n<body>\n\
<h1>{t}</h1>\n<pre class=\"mermaid\">\n{m}</pre>\n\
<script type=\"module\">import mermaid from \"https://cdn.jsdelivr.net/npm/mermaid@11/dist/mermaid.esm.min.mjs\"; mermaid.initialize({{ startOnLoad: true, securityLevel: \"strict\" }});</script>\n\
</body>\n</html>\n",
        t = html_escape(title),
        m = html_escape(mermaid)
    )
}

fn html_escape(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}

/// Text that's safe inside a Mermaid label in quotes.
fn label(s: &str) -> String {
    let one: String = s.split_whitespace().collect::<Vec<_>>().join(" ");
    let short = if one.chars().count() > 48 { format!("{}…", one.chars().take(47).collect::<String>()) } else { one };
    short.replace('"', "#quot;").replace('<', "#lt;").replace('>', "#gt;")
}

/// A node id Mermaid accepts.
fn id(s: &str) -> String {
    s.chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '_' }).collect()
}

/// A condition's text: some spans start at the `if` and run into the
/// block, so the keyword and everything from its `{` on are left out.
fn cond(span: &SourceSpan, fallback: &str) -> String {
    let Some(t) = text(span) else { return fallback.to_string() };
    let t = t.trim();
    let t = ["if ", "while ", "match "].iter().find_map(|k| t.strip_prefix(k)).unwrap_or(t);
    // `for x in xs {`: the part after `in`.
    let t = match t.strip_prefix("for ").and_then(|r| r.split_once(" in ")) {
        Some((_, over)) => over,
        None => t,
    };
    // The first `{` outside brackets and quotes opens the block.
    let (mut depth, mut quote) = (0i32, false);
    for (i, c) in t.char_indices() {
        match c {
            '"' => quote = !quote,
            '(' | '[' if !quote => depth += 1,
            ')' | ']' if !quote => depth -= 1,
            '{' if !quote && depth == 0 && i > 0 => return t[..i].trim().to_string(),
            _ => {}
        }
    }
    t.to_string()
}

/// The source text a span covers.
fn text(span: &SourceSpan) -> Option<String> {
    let (_, src) = crate::error::sources::file(span.file)?;
    let end = (span.offset + span.length).min(src.len());
    src.get(span.offset.min(end)..end).map(|s| s.to_string()).filter(|s| !s.trim().is_empty())
}

// ---------- flow ----------

fn find_function<'a>(files: &'a [File], name: &str) -> Option<&'a ast::Function> {
    let (class, method) = match name.split_once('.') {
        Some((c, m)) => (Some(c), m),
        None => (None, name),
    };
    for f in files {
        for item in &f.program.items {
            match (&item.value, class) {
                (Item::Function(func), None) if func.name == method => return Some(func),
                (Item::Class(c), Some(cn)) if c.name == cn => {
                    if let Some(m) = c.methods.iter().find(|m| m.name == method) {
                        return Some(m);
                    }
                }
                _ => {}
            }
        }
    }
    None
}

fn flow(files: &[File], name: &str) -> error::Result<String> {
    let Some(func) = find_function(files, name) else {
        let mut names: Vec<String> = Vec::new();
        for f in files {
            for item in &f.program.items {
                match &item.value {
                    Item::Function(func) => names.push(func.name.clone()),
                    Item::Class(c) => names.extend(c.methods.iter().map(|m| format!("{}.{}", c.name, m.name))),
                    _ => {}
                }
            }
        }
        return Err(CompileError::new(format!("there's no function `{}`. Functions: {}", name, names.join(", "))));
    };
    let mut fl = Flow { out: Vec::new(), n: 0, loops: Vec::new() };
    let params: Vec<String> = func.params.iter().map(|p| p.name.clone()).collect();
    let start = fl.node("([", "])", &format!("{}({})", name, params.join(", ")));
    let ends = fl.block(&func.body, vec![(start, None)]);
    let end = fl.node("([", "])", "end");
    fl.connect(&ends, &end);
    Ok(format!("flowchart TD\n{}\n", fl.out.join("\n")))
}

/// An edge's start: a node, and the label on the edge (yes, no, a case).
type End = (String, Option<String>);

struct Flow {
    out: Vec<String>,
    n: usize,
    /// For each loop being drawn: its test node, and where `break`s go.
    loops: Vec<(String, Vec<End>)>,
}

impl Flow {
    fn node(&mut self, open: &str, close: &str, text: &str) -> String {
        self.n += 1;
        let id = format!("n{}", self.n);
        self.out.push(format!("    {}{}\"{}\"{}", id, open, label(text), close));
        id
    }

    fn connect(&mut self, from: &[End], to: &str) {
        for (f, l) in from {
            match l {
                Some(l) => self.out.push(format!("    {} -->|\"{}\"| {}", f, label(l), to)),
                None => self.out.push(format!("    {} --> {}", f, to)),
            }
        }
    }

    /// Draw a block reached from `ins`; the ends it leaves from.
    fn block(&mut self, b: &Block, ins: Vec<End>) -> Vec<End> {
        let mut ends = ins;
        // Plain statements in a row share one box.
        let mut plain: Vec<String> = Vec::new();
        for stmt in &b.statements {
            if is_plain(&stmt.value) {
                plain.push(text(&stmt.span).unwrap_or_else(|| "…".into()));
                continue;
            }
            ends = self.flush(&mut plain, ends);
            ends = self.stmt(&stmt.value, &stmt.span, ends);
        }
        self.flush(&mut plain, ends)
    }

    fn flush(&mut self, plain: &mut Vec<String>, ends: Vec<End>) -> Vec<End> {
        if plain.is_empty() || ends.is_empty() {
            plain.clear();
            return ends;
        }
        let lines: Vec<String> = plain.drain(..).map(|l| label(l.lines().next().unwrap_or(""))).collect();
        self.n += 1;
        let id = format!("n{}", self.n);
        let shown = if lines.len() > 4 { format!("{}<br/>… {} more", lines[..3].join("<br/>"), lines.len() - 3) } else { lines.join("<br/>") };
        self.out.push(format!("    {}[\"{}\"]", id, shown));
        self.connect(&ends, &id);
        vec![(id, None)]
    }

    fn stmt(&mut self, stmt: &Stmt, span: &SourceSpan, ins: Vec<End>) -> Vec<End> {
        match stmt {
            Stmt::If(i) => {
                let cond = cond(&i.value.condition.span, "if");
                let d = self.node("{", "}", &cond);
                self.connect(&ins, &d);
                let mut out = self.block(&i.value.then_block, vec![(d.clone(), Some("yes".into()))]);
                match &i.value.else_block {
                    Some(e) => out.extend(self.block(e, vec![(d, Some("no".into()))])),
                    None => out.push((d, Some("no".into()))),
                }
                out
            }
            Stmt::While(w) => {
                let cond = cond(&w.value.condition.span, "while");
                let d = self.node("{", "}", &format!("while {}", cond));
                self.connect(&ins, &d);
                self.loop_body(&w.value.body, d, "no")
            }
            Stmt::For(f) => {
                let over = cond(&f.value.iterable.span, "…");
                let d = self.node("{{", "}}", &format!("for {} in {}", f.value.variables.join(", "), over));
                self.connect(&ins, &d);
                self.loop_body(&f.value.body, d, "done")
            }
            Stmt::Match(m) => {
                let v = cond(&m.value.value.span, "value");
                let d = self.node("{", "}", &format!("match {}", v));
                self.connect(&ins, &d);
                let mut out = Vec::new();
                for arm in &m.value.arms {
                    out.extend(self.block(&arm.body, vec![(d.clone(), Some(pattern(&arm.pattern)))]));
                }
                out
            }
            Stmt::TryCatch(t) => {
                let d = self.node("[/", "/]", "try");
                self.connect(&ins, &d);
                let mut out = self.block(&t.value.try_block, vec![(d.clone(), None)]);
                out.extend(self.block(&t.value.catch_block, vec![(d, Some("an error".into()))]));
                match &t.value.finally_block {
                    Some(f) => self.block(f, out),
                    None => out,
                }
            }
            Stmt::Return(_) | Stmt::Throw(_) => {
                let t = text(span).unwrap_or_else(|| "return".into());
                let r = self.node("([", "])", t.lines().next().unwrap_or(""));
                self.connect(&ins, &r);
                Vec::new()
            }
            Stmt::Break(_) => {
                if let Some((_, breaks)) = self.loops.last_mut() {
                    breaks.extend(ins);
                }
                Vec::new()
            }
            Stmt::Continue(_) => {
                if let Some((test, _)) = self.loops.last() {
                    let test = test.clone();
                    self.connect(&ins, &test);
                }
                Vec::new()
            }
            Stmt::Expr(e) => match &e.value {
                Expr::IfThenElse { condition, then_expr, else_expr } => {
                    let cond = cond(&condition.span, "if");
                    let d = self.node("{", "}", &cond);
                    self.connect(&ins, &d);
                    let a = self.node("[", "]", &text(&then_expr.span).unwrap_or_default());
                    self.connect(&[(d.clone(), Some("yes".into()))], &a);
                    let mut out = vec![(a, None)];
                    match else_expr {
                        Some(x) => {
                            let b = self.node("[", "]", &text(&x.span).unwrap_or_default());
                            self.connect(&[(d, Some("no".into()))], &b);
                            out.push((b, None));
                        }
                        None => out.push((d, Some("no".into()))),
                    }
                    out
                }
                Expr::MatchExpression { value, arms } => {
                    let v = cond(&value.span, "value");
                    let d = self.node("{", "}", &format!("match {}", v));
                    self.connect(&ins, &d);
                    let mut out = Vec::new();
                    for arm in arms {
                        out.extend(self.block(&arm.body, vec![(d.clone(), Some(pattern(&arm.pattern)))]));
                    }
                    out
                }
                Expr::Block(b) => self.block(b, ins),
                _ => {
                    let n = self.node("[", "]", &text(span).unwrap_or_default());
                    self.connect(&ins, &n);
                    vec![(n, None)]
                }
            },
            _ => {
                let n = self.node("[", "]", &text(span).unwrap_or_default());
                self.connect(&ins, &n);
                vec![(n, None)]
            }
        }
    }

    fn loop_body(&mut self, body: &Block, test: String, leave: &str) -> Vec<End> {
        self.loops.push((test.clone(), Vec::new()));
        let back = self.block(body, vec![(test.clone(), Some(if leave == "done" { "next".into() } else { "yes".into() }))]);
        self.connect(&back, &test);
        let (_, breaks) = self.loops.pop().unwrap_or_default();
        let mut out = vec![(test, Some(leave.to_string()))];
        out.extend(breaks);
        out
    }
}

/// A statement drawn as a line in a box (it doesn't branch).
fn is_plain(s: &Stmt) -> bool {
    match s {
        Stmt::Let(l) => !matches!(&l.value.value, Some(Expr::IfThenElse { .. } | Expr::MatchExpression { .. } | Expr::Block(_))),
        Stmt::Assign(_) | Stmt::LetDestruct(_) | Stmt::Seal(_) | Stmt::Expect(_) => true,
        Stmt::Expr(e) => !matches!(&e.value, Expr::IfThenElse { .. } | Expr::MatchExpression { .. } | Expr::Block(_)),
        _ => false,
    }
}

fn pattern(p: &Pattern) -> String {
    match p {
        Pattern::Wildcard => "anything else".into(),
        Pattern::Binding(n) => n.clone(),
        Pattern::Literal(l) => match l {
            ast::Literal::Int(n) => n.to_string(),
            ast::Literal::Float(f) => f.to_string(),
            ast::Literal::Bool(b) => b.to_string(),
            ast::Literal::String(s) => format!("'{}'", s),
            ast::Literal::Char(c) => format!("'{}'", c),
            ast::Literal::Nil => "nil".into(),
        },
        Pattern::EnumVariant { name, bindings } if bindings.is_empty() => name.clone(),
        Pattern::EnumVariant { name, bindings } => format!("{}({})", name, bindings.join(", ")),
        Pattern::OnlyType(t) => t.clone(),
    }
}

// ---------- calls ----------

fn calls(files: &[File]) -> String {
    // Every function, by the name a call uses: `f`, `Class.m`, `alias.f`.
    let mut known: BTreeMap<String, String> = BTreeMap::new(); // call name -> node id
    let mut methods: HashMap<String, Vec<String>> = HashMap::new(); // method -> its classes
    let mut out = vec!["flowchart LR".to_string()];
    for (fi, f) in files.iter().enumerate() {
        let mut nodes = Vec::new();
        for item in &f.program.items {
            match &item.value {
                Item::Function(func) if !func.name.starts_with("__") => {
                    let node = format!("f{}_{}", fi, id(&func.name));
                    known.insert(func.name.clone(), node.clone());
                    if let Some(a) = &f.alias {
                        known.insert(format!("{}.{}", a, func.name), node.clone());
                    }
                    nodes.push(format!("        {}[\"{}\"]", node, label(&func.name)));
                }
                Item::Class(c) => {
                    for m in &c.methods {
                        let node = format!("f{}_{}_{}", fi, id(&c.name), id(&m.name));
                        known.insert(format!("{}.{}", c.name, m.name), node.clone());
                        methods.entry(m.name.clone()).or_default().push(format!("{}.{}", c.name, m.name));
                        nodes.push(format!("        {}[\"{}\"]", node, label(&format!("{}.{}", c.name, m.name))));
                    }
                }
                _ => {}
            }
        }
        if !nodes.is_empty() {
            out.push(format!("    subgraph m{}[\"{}\"]", fi, label(&f.name)));
            out.extend(nodes);
            out.push("    end".into());
        }
    }
    let mut edges: BTreeSet<(String, String)> = BTreeSet::new();
    for f in files {
        let mut bodies: Vec<(String, Block)> = Vec::new();
        for item in &f.program.items {
            match &item.value {
                Item::Function(func) if !func.name.starts_with("__") => bodies.push((func.name.clone(), func.body.clone())),
                Item::Class(c) => {
                    for m in &c.methods {
                        bodies.push((format!("{}.{}", c.name, m.name), m.body.clone()));
                    }
                }
                _ => {}
            }
        }
        for (caller, mut body) in bodies {
            let Some(from) = known.get(&caller).cloned() else { continue };
            let mut called: Vec<String> = Vec::new();
            ast::walk_block_exprs_mut(&mut body, &mut |e| match e {
                Expr::Call { callee, .. } => {
                    if let Expr::Identifier(n) = &callee.value {
                        called.push(n.clone());
                    }
                }
                Expr::MethodCall { object, method, .. } => match &object.value {
                    Expr::Identifier(o) => called.push(format!("{}.{}", o, method)),
                    _ => called.push(format!(".{}", method)),
                },
                _ => {}
            });
            for c in called {
                let to = known.get(&c).cloned().or_else(|| {
                    // `x.area()`: the method, when only one class has it.
                    let m = c.rsplit('.').next().unwrap_or(&c);
                    match methods.get(m).map(|v| v.as_slice()) {
                        Some([one]) if c.contains('.') => known.get(one).cloned(),
                        _ => None,
                    }
                });
                if let Some(to) = to {
                    if to != from {
                        edges.insert((from.clone(), to));
                    }
                }
            }
        }
    }
    for (a, b) in edges {
        out.push(format!("    {} --> {}", a, b));
    }
    out.join("\n") + "\n"
}

// ---------- modules ----------

fn modules(files: &[File]) -> String {
    let mut out = vec!["flowchart LR".to_string()];
    let mut ids: BTreeMap<String, String> = BTreeMap::new();
    for (i, f) in files.iter().enumerate() {
        ids.insert(f.name.clone(), format!("file{}", i));
        out.push(format!("    file{}[\"{}\"]", i, label(&f.name)));
    }
    let mut packages = 0;
    for f in files {
        let from = ids[&f.name].clone();
        for (what, alias) in &f.imports {
            let to = match ids.get(what) {
                Some(t) => t.clone(),
                None => {
                    packages += 1;
                    let p = format!("pkg{}", packages);
                    out.push(format!("    {}([\"{}\"])", p, label(what)));
                    ids.insert(what.clone(), p.clone());
                    p
                }
            };
            match alias {
                Some(a) => out.push(format!("    {} -->|\"as {}\"| {}", from, label(a), to)),
                None => out.push(format!("    {} --> {}", from, to)),
            }
        }
    }
    out.join("\n") + "\n"
}

// ---------- data ----------

fn type_text(t: &TypeExpr) -> String {
    match t {
        TypeExpr::Named(n) => n.clone(),
        TypeExpr::Generic(n, args) => format!("{}~{}~", n, args.iter().map(type_text).collect::<Vec<_>>().join(", ")),
        TypeExpr::Array(e) => format!("List~{}~", type_text(e)),
        TypeExpr::Option(e) => format!("{}?", type_text(e)),
        TypeExpr::Result(a, b) => format!("Result~{}, {}~", type_text(a), type_text(b)),
        TypeExpr::Union(ts) => ts.iter().map(type_text).collect::<Vec<_>>().join(" or "),
        TypeExpr::Function(..) => "Function".into(),
        TypeExpr::Tuple(ts) => format!("({})", ts.iter().map(type_text).collect::<Vec<_>>().join(", ")),
        TypeExpr::Record(_) => "Record".into(),
        TypeExpr::Infer => "Any".into(),
    }
}

/// The program's own types a type mentions, and whether it's many of them.
fn mentions(t: &TypeExpr, names: &BTreeSet<String>, many: bool, out: &mut Vec<(String, bool)>) {
    match t {
        TypeExpr::Named(n) if names.contains(n) => out.push((n.clone(), many)),
        TypeExpr::Generic(n, args) => {
            if names.contains(n) {
                out.push((n.clone(), many));
            }
            for a in args {
                mentions(a, names, many, out);
            }
        }
        TypeExpr::Array(e) => mentions(e, names, true, out),
        TypeExpr::Option(e) => mentions(e, names, many, out),
        TypeExpr::Result(a, b) => {
            mentions(a, names, many, out);
            mentions(b, names, many, out);
        }
        TypeExpr::Union(ts) | TypeExpr::Tuple(ts) => ts.iter().for_each(|t| mentions(t, names, many, out)),
        TypeExpr::Record(fs) => fs.iter().for_each(|(_, t)| mentions(t, names, many, out)),
        _ => {}
    }
}

/// A type's fields as class-diagram lines, and links to the program's types they hold.
fn fields_of<'a>(
    names: &BTreeSet<String>,
    owner: &str,
    fields: &mut dyn Iterator<Item = (&'a str, Option<&'a TypeExpr>)>,
    body: &mut Vec<String>,
    links: &mut BTreeSet<String>,
) {
    for (name, t) in fields {
        body.push(format!("        +{} {}", t.map(type_text).unwrap_or_else(|| "Any".into()), name));
        let Some(t) = t else { continue };
        let mut m = Vec::new();
        mentions(t, names, false, &mut m);
        for (to, many) in m {
            if to == owner {
                continue;
            }
            if many {
                links.insert(format!("    {} \"1\" --> \"*\" {} : {}", owner, to, name));
            } else {
                links.insert(format!("    {} --> {} : {}", owner, to, name));
            }
        }
    }
}

/// The program's components a view places, inside `if`s and `for`s too.
fn shows(v: &ast::ViewNode, names: &BTreeSet<String>, out: &mut BTreeSet<String>) {
    if names.contains(&v.name) {
        out.insert(v.name.clone());
    }
    fn kids(cs: &[ast::ViewChild], names: &BTreeSet<String>, out: &mut BTreeSet<String>) {
        for c in cs {
            match c {
                ast::ViewChild::View(v) => shows(v, names, out),
                ast::ViewChild::If { then, els, .. } => {
                    kids(then, names, out);
                    kids(els, names, out);
                }
                ast::ViewChild::For { body, .. } => kids(body, names, out),
                _ => {}
            }
        }
    }
    kids(&v.children, names, out);
}

/// The type of a `state` written without one, from its first value.
fn literal_type(e: &Expr) -> Option<&'static str> {
    match e {
        Expr::Literal(l) => Some(match &l.value {
            ast::Literal::Int(_) => "Int",
            ast::Literal::Float(_) => "Float",
            ast::Literal::String(_) => "String",
            ast::Literal::Bool(_) => "Bool",
            _ => return None,
        }),
        Expr::Array(_) => Some("List"),
        _ => None,
    }
}

fn data(files: &[File]) -> String {
    let mut names: BTreeSet<String> = BTreeSet::new();
    for f in files {
        for item in &f.program.items {
            match &item.value {
                Item::Class(c) if c.doc_comment.as_deref() != Some(crate::backend::native_ui::MARK) => {
                    names.insert(c.name.clone());
                }
                Item::Enum(e) => {
                    names.insert(e.name.clone());
                }
                Item::Interface(i) => {
                    names.insert(i.name.clone());
                }
                Item::TypeAlias(t) if matches!(t.type_expr, TypeExpr::Record(_)) => {
                    names.insert(t.name.clone());
                }
                Item::Component(c) => {
                    names.insert(c.name.clone());
                }
                _ => {}
            }
        }
    }
    let mut out = vec!["classDiagram".to_string()];
    let mut links: BTreeSet<String> = BTreeSet::new();
    for f in files {
        for item in &f.program.items {
            match &item.value {
                Item::Class(c) if c.doc_comment.as_deref() != Some(crate::backend::native_ui::MARK) => {
                    let mut body = Vec::new();
                    fields_of(&names, &c.name, &mut c.fields.iter().map(|f| (f.name.as_str(), f.type_ann.as_ref())), &mut body, &mut links);
                    for m in &c.methods {
                        let params: Vec<String> = m.params.iter().map(|p| p.name.clone()).collect();
                        let ret = m.return_type.as_ref().map(|t| format!(" {}", type_text(t))).unwrap_or_default();
                        body.push(format!("        +{}({}){}", m.name, params.join(", "), ret));
                    }
                    for i in &c.implements {
                        links.insert(format!("    {} ..|> {}", c.name, i));
                    }
                    out.push(format!("    class {} {{", c.name));
                    out.extend(body);
                    out.push("    }".into());
                }
                Item::Interface(i) => {
                    out.push(format!("    class {} {{", i.name));
                    out.push("        <<interface>>".into());
                    for m in &i.methods {
                        let params: Vec<String> = m.params.iter().map(|p| p.name.clone()).collect();
                        let ret = m.return_type.as_ref().map(|t| format!(" {}", type_text(t))).unwrap_or_default();
                        out.push(format!("        +{}({}){}", m.name, params.join(", "), ret));
                    }
                    out.push("    }".into());
                }
                Item::Enum(e) => {
                    let mut body = vec!["        <<enumeration>>".to_string()];
                    for v in &e.variants {
                        if v.fields.is_empty() {
                            body.push(format!("        {}", v.name));
                        } else {
                            let fs: Vec<String> = v.fields.iter().map(|f| format!("{}: {}", f.name, f.type_ann.as_ref().map(type_text).unwrap_or_else(|| "Any".into()))).collect();
                            body.push(format!("        {}({})", v.name, fs.join(", ")));
                            for fld in &v.fields {
                                if let Some(t) = &fld.type_ann {
                                    let mut m = Vec::new();
                                    mentions(t, &names, false, &mut m);
                                    for (to, _) in m {
                                        if to != e.name {
                                            links.insert(format!("    {} --> {} : {}", e.name, to, v.name));
                                        }
                                    }
                                }
                            }
                        }
                    }
                    out.push(format!("    class {} {{", e.name));
                    out.extend(body);
                    out.push("    }".into());
                }
                // A component: its props (public) and its state (its own), the
                // types they hold, and the components its view shows.
                Item::Component(c) => {
                    let mut body = vec!["        <<component>>".to_string()];
                    fields_of(&names, &c.name, &mut c.params.iter().map(|p| (p.name.as_str(), p.type_ann.as_ref())), &mut body, &mut links);
                    let mut state = Vec::new();
                    fields_of(&names, &c.name, &mut c.state_vars.iter().map(|s| (s.name.as_str(), s.type_ann.as_ref())), &mut state, &mut links);
                    for (line, s) in state.iter_mut().zip(&c.state_vars) {
                        *line = line.replacen("+", "-", 1);
                        if s.type_ann.is_none() {
                            if let Some(t) = s.initial_value.as_ref().and_then(literal_type) {
                                *line = format!("        -{} {}", t, s.name);
                            }
                        }
                    }
                    body.extend(state);
                    let mut shown = BTreeSet::new();
                    if let Some(v) = &c.view {
                        shows(v, &names, &mut shown);
                    }
                    for to in shown.into_iter().filter(|to| to != &c.name) {
                        links.insert(format!("    {} ..> {} : shows", c.name, to));
                    }
                    out.push(format!("    class {} {{", c.name));
                    out.extend(body);
                    out.push("    }".into());
                }
                Item::TypeAlias(t) => {
                    if let TypeExpr::Record(fs) = &t.type_expr {
                        let mut body = vec!["        <<record>>".to_string()];
                        fields_of(&names, &t.name, &mut fs.iter().map(|(n, t)| (n.as_str(), Some(t))), &mut body, &mut links);
                        out.push(format!("    class {} {{", t.name));
                        out.extend(body);
                        out.push("    }".into());
                    }
                }
                _ => {}
            }
        }
    }
    if out.len() == 1 {
        out.push("    class Nothing {\n        <<no classes, enums or record types yet>>\n    }".into());
    }
    out.extend(links);
    out.join("\n") + "\n"
}

// ---------- infra ----------

/// A string or number written in the source, as text.
fn literal(e: &Expr) -> Option<String> {
    match e {
        Expr::Literal(l) => match &l.value {
            ast::Literal::String(s) => Some(s.clone()),
            ast::Literal::Int(n) => Some(n.to_string()),
            _ => None,
        },
        _ => None,
    }
}

/// The host of a URL (`https://api.x.com/v1` gives `api.x.com`).
fn host(url: &str) -> String {
    let rest = url.split_once("://").map(|(_, r)| r).unwrap_or(url);
    rest.split(['/', '?', '#']).next().unwrap_or(rest).to_string()
}

#[derive(Default)]
struct Infra {
    servers: Vec<String>,
    routes: BTreeSet<String>,
    jobs: Vec<(String, String)>,
    hosts: BTreeMap<String, BTreeSet<String>>,
    brokers: BTreeMap<String, BTreeSet<String>>,
    files: BTreeSet<String>,
    env: BTreeSet<String>,
    programs: BTreeSet<String>,
    pins: BTreeSet<String>,
    devices: BTreeSet<String>,
    window: bool,
    screens: Vec<String>,
}

fn infra(files: &[File]) -> String {
    let mut i = Infra::default();
    let mut bodies: Vec<Block> = Vec::new();
    for f in files {
        for item in &f.program.items {
            match &item.value {
                Item::Function(func) => {
                    if let Some(spec) = &func.schedule_expr {
                        i.jobs.push((func.name.clone(), spec.clone()));
                    }
                    bodies.push(func.body.clone());
                }
                Item::Class(c) => {
                    if c.doc_comment.as_deref() != Some(crate::backend::native_ui::MARK) {
                        bodies.extend(c.methods.iter().map(|m| m.body.clone()));
                    }
                }
                Item::Component(c) => {
                    i.screens.push(c.name.clone());
                    bodies.push(c.body.clone());
                }
                _ => {}
            }
        }
    }
    for mut body in bodies {
        ast::walk_block_exprs_mut(&mut body, &mut |e| match e {
            Expr::MethodCall { object, method, args } => {
                let Expr::Identifier(module) = &object.value else { return };
                let first = args.first().and_then(|a| literal(&a.value));
                let second = args.get(1).and_then(|a| literal(&a.value));
                match (module.as_str(), method.as_str()) {
                    ("server", "listen") => {
                        let port = args.first().map(|a| match &a.value {
                            Expr::Literal(_) => literal(&a.value).unwrap_or_default(),
                            Expr::Identifier(n) => n.clone(),
                            _ => text(&a.span).map(|t| t.trim().to_string()).filter(|t| t.len() <= 24).unwrap_or_else(|| "a port".into()),
                        });
                        i.servers.push(port.unwrap_or_else(|| "8080".into()));
                    }
                    ("server", "route") => {
                        if let Some(r) = first {
                            i.routes.insert(r);
                        }
                    }
                    ("http", "request") => {
                        let h = second.map(|u| host(&u)).unwrap_or_else(|| "a URL from the code".into());
                        i.hosts.entry(h).or_default().insert(first.unwrap_or_else(|| "request".into()).to_uppercase());
                    }
                    ("http", m) | ("transport", m) if ["get", "post", "put", "patch", "delete"].contains(&m) => {
                        let h = first.map(|u| host(&u)).unwrap_or_else(|| "a URL from the code".into());
                        i.hosts.entry(h).or_default().insert(m.to_uppercase());
                    }
                    ("mqtt", m @ ("publish" | "receive")) => {
                        let b = first.unwrap_or_else(|| "an MQTT broker".into());
                        let topic = second.map(|t| format!("{} {}", if m == "publish" { "sends" } else { "reads" }, t)).unwrap_or_else(|| m.to_string());
                        i.brokers.entry(b).or_default().insert(topic);
                    }
                    ("fs", _) => {
                        if let Some(f) = first {
                            i.files.insert(f);
                        }
                    }
                    ("env", "get") => {
                        if let Some(v) = first {
                            i.env.insert(v);
                        }
                    }
                    ("process", "run") => {
                        i.programs.insert(first.unwrap_or_else(|| "a program from the code".into()));
                    }
                    ("gpio", _) => {
                        if let Some(p) = first {
                            i.pins.insert(p);
                        }
                    }
                    ("wifi", "connect") => {
                        i.devices.insert(match first {
                            Some(n) => format!("Wi-Fi {}", n),
                            None => "Wi-Fi".into(),
                        });
                    }
                    ("i2c", _) => {
                        i.devices.insert("I2C devices".into());
                    }
                    ("spi", _) => {
                        i.devices.insert("SPI devices".into());
                    }
                    ("game", "run") => i.window = true,
                    _ => {}
                }
            }
            Expr::BinaryOp { op: ast::BinaryOpKind::Eq, left, right } => {
                // `path == "/health"` in a handler: a route it answers.
                for side in [&left.value, &right.value] {
                    if let Some(s) = literal(side) {
                        if s.starts_with('/') && (2..40).contains(&s.len()) && !s.contains(' ') {
                            i.routes.insert(s);
                        }
                    }
                }
            }
            _ => {}
        });
    }
    let name = files.first().map(|f| f.name.clone()).unwrap_or_default();
    let mut out = vec!["flowchart LR".to_string()];
    let mut inside = vec![format!("        app[\"{}\"]", label(&name))];
    if !i.screens.is_empty() {
        let shown: Vec<&str> = i.screens.iter().take(6).map(|s| s.as_str()).collect();
        let more = if i.screens.len() > 6 { format!(" +{}", i.screens.len() - 6) } else { String::new() };
        inside.push(format!("        screens[\"screens: {}{}\"]", label(&shown.join(", ")), more));
        inside.push("        app --- screens".into());
    }
    for (n, (f, spec)) in i.jobs.iter().enumerate() {
        inside.push(format!("        job{}[[\"{}: {}\"]]", n, label(f), label(spec)));
        inside.push(format!("        app --- job{}", n));
    }
    for (n, port) in i.servers.iter().enumerate() {
        let routes: Vec<&str> = i.routes.iter().take(8).map(|s| s.as_str()).collect();
        let more = if i.routes.len() > 8 { format!(" +{}", i.routes.len() - 8) } else { String::new() };
        let r = if routes.is_empty() { String::new() } else { format!("<br/>{}{}", label(&routes.join(" ")), more) };
        inside.push(format!("        srv{}[\"HTTP server :{}{}\"]", n, label(port), r));
        inside.push(format!("        app --- srv{}", n));
    }
    out.push("    subgraph program[\"the program\"]".into());
    out.extend(inside);
    out.push("    end".into());
    if !i.servers.is_empty() {
        out.push("    clients([\"browsers and clients\"])".into());
        for n in 0..i.servers.len() {
            out.push(format!("    clients -->|HTTP| srv{}", n));
        }
    }
    if i.window || !i.screens.is_empty() {
        out.push("    user([\"the user\"])".into());
        out.push("    user -->|taps, clicks, keys| app".into());
    }
    for (n, (h, methods)) in i.hosts.iter().enumerate() {
        out.push(format!("    host{}[(\"{}\")]", n, label(h)));
        out.push(format!("    app -->|\"{}\"| host{}", label(&methods.iter().cloned().collect::<Vec<_>>().join(", ")), n));
    }
    for (n, (b, topics)) in i.brokers.iter().enumerate() {
        out.push(format!("    mqtt{}{{{{\"MQTT {}\"}}}}", n, label(b)));
        out.push(format!("    app -->|\"{}\"| mqtt{}", label(&topics.iter().cloned().collect::<Vec<_>>().join(", ")), n));
    }
    if !i.files.is_empty() {
        out.push(format!("    files[/\"files: {}\"/]", label(&i.files.iter().cloned().collect::<Vec<_>>().join(", "))));
        out.push("    app --- files".into());
    }
    if !i.env.is_empty() {
        out.push(format!("    env[/\"settings: {}\"/]", label(&i.env.iter().cloned().collect::<Vec<_>>().join(", "))));
        out.push("    env --> app".into());
    }
    for (n, p) in i.programs.iter().enumerate() {
        out.push(format!("    prog{}[[\"runs {}\"]]", n, label(p)));
        out.push(format!("    app --> prog{}", n));
    }
    if !i.pins.is_empty() {
        out.push(format!("    pins[\"GPIO pins {}\"]", label(&i.pins.iter().cloned().collect::<Vec<_>>().join(", "))));
        out.push("    app --- pins".into());
    }
    let hardware = crate::middle::hardware::mentioned(&ast::Program { items: files.iter().flat_map(|f| f.program.items.clone()).collect() });
    if !hardware.is_empty() {
        out.push(format!("    needs[/\"device needs:<br/>{}\"/]", hardware.iter().map(|h| label(h)).collect::<Vec<_>>().join("<br/>")));
        out.push("    needs --- app".into());
    }
    for (n, d) in i.devices.iter().enumerate() {
        out.push(format!("    dev{}[\"{}\"]", n, label(d)));
        out.push(format!("    app --- dev{}", n));
    }
    out.join("\n") + "\n"
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write(dir: &Path, name: &str, text: &str) -> PathBuf {
        let p = dir.join(name);
        std::fs::write(&p, text).unwrap();
        p
    }

    #[test]
    fn each_diagram_of_a_small_program() {
        let dir = std::env::temp_dir().join(format!("ely-diagram-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        write(&dir, "shapes.ely", "enum Shape { Circle(r: Float), Square(side: Float) }\n\nclass Room {\n    let name: String\n    let shapes: [Shape]\n}\n\n/// Summary: The area.\nfunc area(s: Shape) -> Float {\n    match s {\n        case Circle(r) => 3.14 * r * r\n        case Square(side) => side * side\n    }\n}\n");
        let main = write(&dir, "main.ely", "import \"./shapes.ely\" as shapes\n\n/// Summary: Grade a score.\nfunc grade(n: Int) -> String {\n    var total = 0\n    for i in [1, 2] {\n        total = total + i\n    }\n    if n > 90 {\n        return \"A\"\n    }\n    \"B\"\n}\n\nfunc main() {\n    print(grade(95))\n    print(shapes.area(shapes.Square(2.0)))\n}\n");
        let flow = diagram("flow", &main, Some("grade")).unwrap();
        assert!(flow.starts_with("flowchart TD"), "{}", flow);
        assert!(flow.contains("{\"n #gt; 90\"}") && flow.contains("-->|\"yes\"|") && flow.contains("for i in [1, 2]"), "{}", flow);
        assert!(flow.contains("\"return #quot;A#quot;\""), "{}", flow);
        let calls = diagram("calls", &main, None).unwrap();
        assert!(calls.contains("subgraph") && calls.contains("f0_main --> f0_grade") && calls.contains("f0_main --> f1_area"), "{}", calls);
        let modules = diagram("modules", &main, None).unwrap();
        assert!(modules.contains("\"main.ely\"") && modules.contains("-->|\"as shapes\"|"), "{}", modules);
        let data = diagram("data", &main, None).unwrap();
        assert!(data.starts_with("classDiagram") && data.contains("<<enumeration>>") && data.contains("+List~Shape~ shapes"), "{}", data);
        assert!(data.contains("Room \"1\" --> \"*\" Shape : shapes"), "{}", data);
        // A component: its props, its state, the types they hold, the components it shows.
        let page = write(&dir, "page.elyx", "class Room {\n    let name: String\n}\n\ncomponent Badge(room: Room) {\n    render {\n        <Text>room.name</Text>\n    }\n}\n\ncomponent Page(rooms: [Room]) {\n    state picked = 0\n\n    render {\n        <Column>\n            for r in rooms {\n                <Badge room={r} />\n            }\n        </Column>\n    }\n}\n");
        let ui = diagram("data", &page, None).unwrap();
        for want in ["<<component>>", "class Page {", "+List~Room~ rooms", "-Int picked", "Page \"1\" --> \"*\" Room : rooms", "Badge --> Room : room", "Page ..> Badge : shows"] {
            assert!(ui.contains(want), "no {} in\n{}", want, ui);
        }
        assert!(diagram("flow", &main, Some("nope")).unwrap_err().message.contains("grade"));
        assert!(diagram("pie", &main, None).unwrap_err().message.contains("modules"));
        assert!(as_html("t", &flow).contains("class=\"mermaid\""));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn the_infrastructure_a_service_uses() {
        let dir = std::env::temp_dir().join(format!("ely-infra-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let main = write(&dir, "main.ely", "schedule \"every 5 minutes\" func sync() {\n    let r = http.get(\"https://api.example.com/v1/items\")\n    fs.writeFile(\"cache.json\", r ?? \"\")\n    process.run(\"git\", [\"pull\"])\n}\n\n/// Summary: Replies.\nfunc handle(req: Any) -> Any {\n    let path: String = req.path\n    if path == \"/health\" {\n        return {\"ok\": true}\n    }\n    nil\n}\n\nfunc main() {\n    let port = string.toInt(env.get(\"PORT\") ?? \"\") ?? 8080\n    server.listen(port, handle)\n}\n");
        let infra = diagram("infra", &main, None).unwrap();
        for want in ["sync: every 5 minutes", "HTTP server :port", "/health", "api.example.com", "|\"GET\"|", "files: cache.json", "settings: PORT", "runs git", "browsers and clients"] {
            assert!(infra.contains(want), "no {} in\n{}", want, infra);
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
