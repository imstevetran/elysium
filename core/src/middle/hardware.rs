//! Hardware needs: what a program needs of the device it runs on.
//!
//! - `hardware gps { accuracy: m  rate: Hz  probe { ... } }` declares a kind
//!   of hardware: its figures, each with a unit, and a probe that reads them
//!   on the device (a record of figures in base units, or nil without one).
//!   Kinds come from packages and programs; the compiler knows only the core
//!   ones its own standard library drives (cpu, ram, flash, wifi, ble, gpio,
//!   i2c, spi, usb).
//! - `profile Board: Chip { ... }` says what a device has. A board inherits
//!   from a chip (two levels at most); `elysium hardware Board` prints it.
//! - `func f() needs gps(accuracy <= 10 m)`: f can't run without it. Needs
//!   travel up through calls, so `main` calling f needs it too, unless the
//!   call is inside `when has gps(accuracy <= 10 m) { ... }` or elysium.json
//!   promises it (`"needs": {"gps": {"accuracy": "<= 10 m"}}`).
//! - With a device (`"device"` in elysium.json, or `ELYSIUM_DEVICE`), the
//!   compiler refuses a device that can't meet the promised needs.
//!
//! This pass runs before type checking: it checks all of that, then turns
//! each `when has` into an ordinary probe and comparison, so every target
//! runs it with no runtime support of its own.

use crate::error::{CompileError, Result, SourceSpan};
use crate::frontend::ast::{self, BinaryOpKind, Block, Expr, Item, Literal, Need, Node, Program, Quantity, SpecTest, Stmt};
use crate::middle::units;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};

/// A kind of hardware.
#[derive(Clone, Debug)]
pub struct Kind {
    /// Each figure and its dimension (None: a plain number). A kind with a
    /// single figure (`ram`) has one named "".
    pub fields: Vec<(String, Option<&'static str>)>,
    /// The function that reads it on the device.
    pub probe: Option<String>,
    pub builtin: bool,
}

/// The kinds Elysium's own standard library drives.
fn builtin_kinds() -> Vec<(&'static str, Vec<(&'static str, Option<&'static str>)>)> {
    vec![
        ("cpu", vec![("cores", None), ("clock", Some("frequency"))]),
        ("ram", vec![("", Some("data"))]),
        ("flash", vec![("", Some("data"))]),
        ("storage", vec![("", Some("data"))]),
        ("wifi", vec![]),
        ("ble", vec![("version", None)]),
        ("gpio", vec![("pins", None), ("adc", None)]),
        ("i2c", vec![]),
        ("spi", vec![]),
        ("usb", vec![]),
    ]
}

/// Profiles of common boards. A board of your own inherits from one:
/// `profile MyBoard: Esp32S3 { flash = 16 MB }`.
pub const BUILTIN_PROFILES: &str = r#"
profile Esp32 {
    cpu { cores = 2, clock = 240 MHz }
    ram = 520 KB
    flash = 4 MB
    wifi
    ble { version = 4.2 }
    gpio { pins = 34, adc = 18 }
    i2c
    spi
}

profile Esp32S3 {
    cpu { cores = 2, clock = 240 MHz }
    ram = 512 KB
    flash = 8 MB
    wifi
    ble { version = 5.0 }
    gpio { pins = 45, adc = 20 }
    i2c
    spi
    usb
}

profile Esp32C3 {
    cpu { cores = 1, clock = 160 MHz }
    ram = 400 KB
    flash = 4 MB
    wifi
    ble { version = 5.0 }
    gpio { pins = 22, adc = 6 }
    i2c
    spi
    usb
}

profile RaspberryPi4 {
    cpu { cores = 4, clock = 1.5 GHz }
    ram = 4 GB
    wifi
    ble { version = 5.0 }
    gpio { pins = 26 }
    i2c
    spi
    usb
}

profile RaspberryPi5 {
    cpu { cores = 4, clock = 2.4 GHz }
    ram = 8 GB
    wifi
    ble { version = 5.0 }
    gpio { pins = 26 }
    i2c
    spi
    usb
}

profile RaspberryPiZero2W {
    cpu { cores = 4, clock = 1 GHz }
    ram = 512 MB
    wifi
    ble { version = 4.2 }
    gpio { pins = 26 }
    i2c
    spi
}
"#;

/// A device's figures after inheritance: kind -> figure -> (value in base
/// units, the profile that set it).
#[derive(Clone, Debug, Default)]
pub struct Resolved {
    pub name: String,
    /// The profile and the ones it inherits from, nearest first.
    pub chain: Vec<String>,
    pub kinds: BTreeMap<String, BTreeMap<String, (f64, String)>>,
}

fn kinds_of(program: &Program) -> HashMap<String, Kind> {
    let mut kinds = HashMap::new();
    for (name, fields) in builtin_kinds() {
        kinds.insert(name.to_string(), Kind { fields: fields.into_iter().map(|(f, d)| (f.to_string(), d)).collect(), probe: None, builtin: true });
    }
    for item in &program.items {
        if let Item::Hardware(h) = &item.value {
            let fields = h.fields.iter().map(|(f, u)| (f.clone(), u.as_deref().and_then(units::unit).map(|(d, _)| d))).collect();
            kinds.insert(h.name.clone(), Kind { fields, probe: h.probe.clone(), builtin: false });
        }
    }
    kinds
}

fn profiles_of(program: &Program) -> HashMap<String, ast::ProfileDef> {
    let mut profiles = HashMap::new();
    if let Ok(builtin) = crate::frontend::parser::Parser::new(BUILTIN_PROFILES).parse_program() {
        for item in builtin.items {
            if let Item::Profile(p) = item.value {
                profiles.insert(p.name.clone(), p);
            }
        }
    }
    for item in &program.items {
        if let Item::Profile(p) = &item.value {
            profiles.insert(p.name.clone(), p.clone());
        }
    }
    profiles
}

/// The names of every profile the program can use, built-in ones included.
pub fn profile_names(program: &Program) -> Vec<String> {
    let mut names: Vec<String> = profiles_of(program).into_keys().collect();
    names.sort();
    names
}

/// Each hardware kind the program can name, with its figures.
pub fn kind_names(program: &Program) -> Vec<String> {
    let mut kinds: Vec<String> = kinds_of(program)
        .into_iter()
        .map(|(name, k)| {
            let figures: Vec<String> = k
                .fields
                .iter()
                .filter(|(f, _)| !f.is_empty())
                .map(|(f, d)| match d {
                    Some(d) => format!("{} {}", f, units::base(d)),
                    None => f.clone(),
                })
                .collect();
            if figures.is_empty() { name } else { format!("{}({})", name, figures.join(", ")) }
        })
        .collect();
    kinds.sort();
    kinds
}

/// A profile with what it inherits.
pub fn resolve(program: &Program, name: &str) -> Result<Resolved> {
    let profiles = profiles_of(program);
    let mut chain = Vec::new();
    let mut at = name.to_string();
    loop {
        let Some(p) = profiles.get(&at) else {
            let mut known: Vec<&String> = profiles.keys().collect();
            known.sort();
            let near = near(&at, known.iter().map(|s| s.as_str()));
            let mut msg = format!("there's no device profile `{}`", at);
            if let Some(n) = near {
                msg.push_str(&format!(": did you mean `{}`?", n));
            }
            return Err(CompileError::new(msg).with_help(format!(
                "built-in profiles: {}. Declare your own with `profile {}: Esp32S3 {{ ... }}`",
                known.iter().map(|s| s.as_str()).collect::<Vec<_>>().join(", "),
                at
            )));
        };
        if chain.contains(&p.name) {
            return Err(CompileError::with_span(format!("profile `{}` inherits from itself", p.name), p.span.clone()));
        }
        chain.push(p.name.clone());
        match &p.base {
            Some(b) => at = b.clone(),
            None => break,
        }
    }
    if chain.len() > 3 {
        let p = &profiles[name];
        return Err(CompileError::with_span(
            format!("profile `{}` inherits through {} levels ({}): two at most, so it's clear what a device has", name, chain.len() - 1, chain.join(" → ")),
            p.span.clone(),
        ));
    }
    let mut r = Resolved { name: name.to_string(), chain: chain.clone(), kinds: BTreeMap::new() };
    for pname in chain.iter().rev() {
        let p = &profiles[pname];
        for (kind, figures) in &p.kinds {
            let entry = r.kinds.entry(kind.clone()).or_default();
            for (field, q) in figures {
                entry.insert(field.clone(), (units::in_base(q.value, q.unit.as_deref()), pname.clone()));
            }
        }
    }
    Ok(r)
}

/// `elysium hardware Board`: the profile with what it inherits, and where
/// each figure comes from.
pub fn describe(program: &Program, name: &str) -> Result<String> {
    let r = resolve(program, name)?;
    let kinds = kinds_of(program);
    let profiles = profiles_of(program);
    let mut out = String::new();
    out.push_str(&r.name);
    if r.chain.len() > 1 {
        out.push_str(&format!("  (from {})", r.chain[1..].join(" ← ")));
    }
    out.push('\n');
    let width = r.kinds.keys().map(|k| k.len()).max().unwrap_or(0).max(4);
    for (kind, figures) in &r.kinds {
        let dim = |field: &str| kinds.get(kind).and_then(|k| k.fields.iter().find(|(f, _)| f == field).and_then(|(_, d)| *d));
        let mut parts = Vec::new();
        let mut from = HashSet::new();
        for (field, (v, p)) in figures {
            let shown = units::show(*v, dim(field));
            parts.push(if field.is_empty() { shown } else { format!("{} {}", field, shown) });
            from.insert(p.clone());
        }
        // Where it was declared, and what a nearer profile changed.
        let declared_in: Vec<&String> = r.chain.iter().filter(|p| profiles[*p].kinds.iter().any(|(k, _)| k == kind)).collect();
        let mut note = declared_in.first().map(|p| p.to_string()).unwrap_or_default();
        if declared_in.len() > 1 {
            let older = declared_in[1];
            let before: Vec<String> = profiles[older]
                .kinds
                .iter()
                .filter(|(k, _)| k == kind)
                .flat_map(|(_, f)| f.iter().map(|(field, q)| {
                    let s = units::show(units::in_base(q.value, q.unit.as_deref()), dim(field));
                    if field.is_empty() { s } else { format!("{} {}", field, s) }
                }))
                .collect();
            if !before.is_empty() {
                note = format!("{} ({}: {})", note, older, before.join(", "));
            }
        }
        let shown = if parts.is_empty() { "yes".to_string() } else { parts.join(", ") };
        out.push_str(&format!("  {:width$}  {:28} {}\n", kind, shown, note, width = width));
    }
    Ok(out)
}

/// The known name closest to a misspelt one.
fn near<'a>(name: &str, names: impl Iterator<Item = &'a str>) -> Option<String> {
    let names: Vec<String> = names.filter(|n| !n.is_empty()).map(String::from).collect();
    let sorted = |s: &str| {
        let mut c: Vec<char> = s.to_lowercase().chars().collect();
        c.sort();
        c
    };
    // Two letters swapped (`gsp`) is the commonest slip.
    if let Some(n) = names.iter().find(|n| n.len() == name.len() && sorted(n) == sorted(name)) {
        return Some(n.clone());
    }
    crate::middle::type_checker::views::closest(name, &names)
}

// ---------- needs ----------

/// Does `by` promise at least what `need` asks?
pub fn covers(by: &Need, need: &Need) -> bool {
    by.kind == need.kind && need.tests.iter().all(|t| by.tests.iter().any(|b| b.field == t.field && implies(b, t)))
}

fn value(t: &SpecTest) -> f64 {
    units::in_base(t.value.value, t.value.unit.as_deref())
}

/// Whether `a` holding means `b` holds (`<= 5 m` means `<= 10 m`).
fn implies(a: &SpecTest, b: &SpecTest) -> bool {
    let (x, y) = (value(a), value(b));
    match (a.op.as_str(), b.op.as_str()) {
        ("==", op) => units::holds(x, op, y),
        ("<=", "<=") | ("<", "<=") | ("<", "<") => x <= y,
        ("<=", "<") => x < y,
        (">=", ">=") | (">", ">=") | (">", ">") => x >= y,
        (">=", ">") => x > y,
        ("!=", "!=") => (x - y).abs() < 1e-9,
        _ => false,
    }
}

/// `gps(accuracy <= 10 m)` as written.
pub fn show_need(n: &Need) -> String {
    if n.tests.is_empty() {
        return n.kind.clone();
    }
    let test = |t: &SpecTest| {
        let v = match &t.value.unit {
            Some(u) if u == "p" => format!("{}p", fmt_num(t.value.value)),
            Some(u) => format!("{} {}", fmt_num(t.value.value), u),
            None => fmt_num(t.value.value),
        };
        if t.field.is_empty() { format!("{} {}", t.op, v) } else { format!("{} {} {}", t.field, t.op, v) }
    };
    if n.tests.len() == 1 && n.tests[0].field.is_empty() {
        return format!("{} {}", n.kind, test(&n.tests[0]));
    }
    format!("{}({})", n.kind, n.tests.iter().map(test).collect::<Vec<_>>().join(", "))
}

fn fmt_num(v: f64) -> String {
    if v.fract() == 0.0 { format!("{}", v as i64) } else { format!("{}", v) }
}

/// A dimension in a sentence: "a length", "an amount of data".
fn dimension_words(d: &str) -> String {
    match d {
        "data" => "an amount of data".into(),
        "pixels" => "a number of pixels".into(),
        "lines" => "a number of video lines".into(),
        "bits" => "a number of bits".into(),
        "signal" => "a signal strength".into(),
        "power" => "a power".into(),
        "" => "a plain number".into(),
        d => format!("a {}", d),
    }
}

/// The JSON elysium.json takes for a need.
fn need_json(n: &Need) -> String {
    let test = |t: &SpecTest| {
        let v = match &t.value.unit {
            Some(u) if u == "p" => format!("{}p", fmt_num(t.value.value)),
            Some(u) => format!("{} {}", fmt_num(t.value.value), u),
            None => fmt_num(t.value.value),
        };
        format!("{} {}", t.op, v)
    };
    if n.tests.is_empty() {
        format!("\"{}\": true", n.kind)
    } else if n.tests.len() == 1 && n.tests[0].field.is_empty() {
        format!("\"{}\": \"{}\"", n.kind, test(&n.tests[0]))
    } else {
        format!("\"{}\": {{{}}}", n.kind, n.tests.iter().map(|t| format!("\"{}\": \"{}\"", t.field, test(t))).collect::<Vec<_>>().join(", "))
    }
}

/// Is the need about a kind that exists, with its figures and their units?
fn check_need(n: &Need, kinds: &HashMap<String, Kind>) -> Result<()> {
    let Some(kind) = kinds.get(&n.kind) else {
        let near = near(&n.kind, kinds.keys().map(|s| s.as_str()));
        let mut msg = format!("there's no hardware kind `{}`", n.kind);
        if let Some(k) = near {
            msg.push_str(&format!(": did you mean `{}`?", k));
        }
        return Err(CompileError::with_span(msg, n.span.clone()).with_help(format!(
            "a package that drives it declares it (`hardware {} {{ ... }}`); built in are cpu, ram, flash, storage, wifi, ble, gpio, i2c, spi and usb",
            n.kind
        )));
    };
    for t in &n.tests {
        let Some((_, dim)) = kind.fields.iter().find(|(f, _)| *f == t.field) else {
            if t.field.is_empty() {
                let names: Vec<&str> = kind.fields.iter().map(|(f, _)| f.as_str()).collect();
                return Err(CompileError::with_span(
                    if names.is_empty() {
                        format!("`{}` has no figures to compare: write just `{}`", n.kind, n.kind)
                    } else {
                        format!("`{}` has several figures ({}): name the one you mean, like `{}({} ...)`", n.kind, names.join(", "), n.kind, names[0])
                    },
                    t.span.clone(),
                ));
            }
            let near = near(&t.field, kind.fields.iter().map(|(f, _)| f.as_str()));
            let mut msg = format!("`{}` has no figure `{}`", n.kind, t.field);
            if let Some(f) = near.filter(|f| !f.is_empty()) {
                msg.push_str(&format!(": did you mean `{}`?", f));
            }
            let names: Vec<&str> = kind.fields.iter().map(|(f, _)| f.as_str()).filter(|f| !f.is_empty()).collect();
            return Err(CompileError::with_span(msg, t.span.clone()).with_help(if names.is_empty() {
                format!("`{}` has a single figure: `{} >= ...`", n.kind, n.kind)
            } else {
                format!("its figures: {}", names.join(", "))
            }));
        };
        let what = if t.field.is_empty() { n.kind.clone() } else { format!("{}'s {}", n.kind, t.field) };
        match (dim, &t.value.unit) {
            (Some(d), None) => {
                return Err(CompileError::with_span(format!("{} needs a unit: `{} {}`", what, fmt_num(t.value.value), units::base(d)), t.span.clone()));
            }
            (Some(d), Some(u)) => {
                let (ud, _) = units::unit(u).unwrap_or(("", 1.0));
                if ud != *d {
                    return Err(CompileError::with_span(
                        format!("{} is {} (like `{}`), not {} (`{}`)", what, dimension_words(d), units::base(d), dimension_words(ud), u),
                        t.span.clone(),
                    ));
                }
            }
            (None, Some(u)) => {
                return Err(CompileError::with_span(format!("{} is a plain number: drop the `{}`", what, u), t.span.clone()));
            }
            (None, None) => {}
        }
    }
    Ok(())
}

// ---------- elysium.json ----------

#[derive(Default, Debug)]
struct Manifest {
    needs: Vec<Need>,
    prefers: Vec<Need>,
    device: Option<String>,
    name: Option<String>,
}

fn find_manifest(file: &Path) -> Option<PathBuf> {
    let mut dir = file.canonicalize().ok()?.parent()?.to_path_buf();
    for _ in 0..8 {
        let m = dir.join("elysium.json");
        if m.is_file() {
            return Some(m);
        }
        dir = dir.parent()?.to_path_buf();
    }
    None
}

/// `"<= 5 m"`, `">= 1080p"`, `"5.0"` as a test.
fn parse_test(field: &str, text: &str, what: &str) -> Result<SpecTest> {
    let t = text.trim();
    let (op, rest) = ["<=", ">=", "==", "!=", "<", ">"]
        .iter()
        .find_map(|op| t.strip_prefix(op).map(|r| (op.to_string(), r.trim())))
        .unwrap_or_else(|| (">=".to_string(), t));
    let split = rest.find(|c: char| !(c.is_ascii_digit() || c == '.' || c == '-')).unwrap_or(rest.len());
    let (num, unit) = (rest[..split].trim(), rest[split..].trim());
    let value: f64 = num.parse().map_err(|_| CompileError::new(format!("elysium.json: {} `{}` isn't a figure: write it like \"<= 5 m\" or \">= 512 KB\"", what, text)))?;
    let unit = if unit.is_empty() {
        None
    } else if units::unit(unit).is_some() {
        Some(unit.to_string())
    } else {
        return Err(CompileError::new(format!("elysium.json: {} has a unit Elysium doesn't know: `{}`", what, unit)));
    };
    Ok(SpecTest { field: field.to_string(), op, value: Quantity { value, unit }, span: SourceSpan::new(0, 0) })
}

fn needs_from_json(v: Option<&serde_json::Value>, key: &str) -> Result<Vec<Need>> {
    let mut out = Vec::new();
    let Some(serde_json::Value::Object(map)) = v else { return Ok(out) };
    for (kind, spec) in map {
        let what = format!("\"{}\".{}", key, kind);
        let tests = match spec {
            serde_json::Value::Bool(true) | serde_json::Value::Null => vec![],
            serde_json::Value::String(s) if s.is_empty() => vec![],
            serde_json::Value::String(s) => vec![parse_test("", s, &what)?],
            serde_json::Value::Number(n) => vec![parse_test("", &n.to_string(), &what)?],
            serde_json::Value::Object(fields) => {
                let mut tests = Vec::new();
                for (field, f) in fields {
                    let text = match f {
                        serde_json::Value::String(s) => s.clone(),
                        serde_json::Value::Number(n) => n.to_string(),
                        _ => return Err(CompileError::new(format!("elysium.json: {}.{} should be a figure like \"<= 5 m\"", what, field))),
                    };
                    tests.push(parse_test(field, &text, &format!("{}.{}", what, field))?);
                }
                tests
            }
            _ => return Err(CompileError::new(format!("elysium.json: {} should be true, a figure (\">= 512 KB\") or figures ({{\"accuracy\": \"<= 5 m\"}})", what))),
        };
        out.push(Need { kind: kind.clone(), tests, span: SourceSpan::new(0, 0) });
    }
    Ok(out)
}

fn read_manifest(file: Option<&Path>) -> Result<Manifest> {
    let mut m = Manifest::default();
    if let Some(path) = file.and_then(find_manifest) {
        if let Ok(text) = std::fs::read_to_string(&path) {
            if let Ok(json) = serde_json::from_str::<serde_json::Value>(&text) {
                m.needs = needs_from_json(json.get("needs"), "needs")?;
                m.prefers = needs_from_json(json.get("prefers"), "prefers")?;
                m.device = json.get("device").and_then(|d| d.as_str()).map(String::from);
                m.name = json.get("name").and_then(|d| d.as_str()).map(String::from);
            }
        }
    }
    if let Ok(d) = std::env::var("ELYSIUM_DEVICE") {
        if !d.trim().is_empty() {
            m.device = Some(d.trim().to_string());
        }
    }
    Ok(m)
}

// ---------- calls and guards ----------

struct CallSite {
    callee: String,
    guards: Vec<Need>,
    span: SourceSpan,
}

/// Every call to a named function, with the `when has` checks around it.
struct Scan {
    guards: Vec<Need>,
    calls: Vec<CallSite>,
    /// The innermost expression with a place, for a call that has none.
    at: SourceSpan,
    /// Every `when has` seen.
    seen: Vec<Need>,
}

impl Scan {
    fn block(&mut self, b: &Block) {
        for s in &b.statements {
            let outer = self.at.clone();
            if s.span.length > 0 {
                self.at = s.span.clone();
            }
            self.stmt(&s.value);
            self.at = outer;
        }
    }

    fn stmt(&mut self, s: &Stmt) {
        match s {
            Stmt::Let(l) => {
                if let Some(v) = &l.value.value {
                    self.expr(v);
                }
            }
            Stmt::LetDestruct(d) => self.node(&d.value.value),
            Stmt::Expr(e) => self.node(e),
            Stmt::Return(Some(e)) => self.node(e),
            Stmt::Assign(a) => {
                self.node(&a.value.target);
                self.node(&a.value.value);
            }
            Stmt::BcAssert(b) => self.node(&b.value.condition),
            Stmt::If(i) => {
                self.node(&i.value.condition);
                match &i.value.hardware {
                    Some(g) => {
                        self.seen.push(g.need.clone());
                        self.guards.push(g.need.clone());
                        self.block(&i.value.then_block);
                        self.guards.pop();
                    }
                    None => self.block(&i.value.then_block),
                }
                if let Some(b) = &i.value.else_block {
                    self.block(b);
                }
            }
            Stmt::For(x) => {
                self.node(&x.value.iterable);
                self.block(&x.value.body);
            }
            Stmt::While(w) => {
                self.node(&w.value.condition);
                self.block(&w.value.body);
            }
            Stmt::Match(m) => {
                self.node(&m.value.value);
                for arm in &m.value.arms {
                    self.block(&arm.body);
                }
            }
            Stmt::TryCatch(t) => {
                self.block(&t.value.try_block);
                self.block(&t.value.catch_block);
                if let Some(b) = &t.value.finally_block {
                    self.block(b);
                }
            }
            Stmt::OnlyGuard(g) => {
                self.node(&g.value.condition);
                self.block(&g.value.body);
            }
            Stmt::UnsafeBlock(u) => self.block(&u.value.body),
            Stmt::Expect(e) => self.node(&e.value.expr),
            Stmt::Bench(b) => self.block(&b.value.body),
            Stmt::Parallel(p) => {
                for s in &p.value.items {
                    self.stmt(&s.value);
                }
            }
            Stmt::Seal(s) => self.node(&s.value.value),
            Stmt::Throw(t) => self.node(&t.value.value),
            Stmt::Wait(w) => self.node(&w.value.millis),
            _ => {}
        }
    }

    fn node(&mut self, n: &Node<Expr>) {
        let outer = self.at.clone();
        if n.span.length > 0 {
            self.at = n.span.clone();
        }
        self.expr(&n.value);
        self.at = outer;
    }

    fn expr(&mut self, e: &Expr) {
        match e {
            Expr::Call { callee, args } => {
                if let Expr::Identifier(name) = &callee.value {
                    let span = if callee.span.length > 0 { callee.span.clone() } else { self.at.clone() };
                    self.calls.push(CallSite { callee: name.clone(), guards: self.guards.clone(), span });
                } else {
                    self.node(callee);
                }
                for a in args {
                    self.node(a);
                }
            }
            Expr::BinaryOp { left, right, .. } => {
                self.node(left);
                self.node(right);
            }
            Expr::UnaryOp { operand, .. } => self.node(operand),
            Expr::MethodCall { object, args, .. } => {
                self.node(object);
                for a in args {
                    self.node(a);
                }
            }
            Expr::IfThenElse { condition, then_expr, else_expr } => {
                self.node(condition);
                self.node(then_expr);
                if let Some(x) = else_expr {
                    self.node(x);
                }
            }
            Expr::Lambda { body, .. } => self.node(body),
            Expr::Block(b) => self.block(b),
            Expr::Array(xs) | Expr::Tuple(xs) => xs.iter().for_each(|x| self.node(x)),
            Expr::Record(fields) => fields.iter().for_each(|(_, x)| self.node(x)),
            Expr::Index { target, index } => {
                self.node(target);
                self.node(index);
            }
            Expr::MemberAccess { target, .. } => self.node(target),
            Expr::Range { start, end, .. } => {
                self.node(start);
                self.node(end);
            }
            Expr::Spread(x) | Expr::ErrorPropagate(x) | Expr::Await(x) => self.node(x),
            Expr::BcAnnotation { expr, .. } => self.node(expr),
            Expr::MatchExpression { value, arms } => {
                self.node(value);
                for arm in arms {
                    self.block(&arm.body);
                }
            }
            Expr::Is { value, .. } => self.node(value),
            Expr::Literal(_) | Expr::Identifier(_) => {}
        }
    }

    fn view(&mut self, children: &[ast::ViewChild]) {
        for c in children {
            match c {
                ast::ViewChild::View(v) => self.view_node(v),
                ast::ViewChild::If { cond, then, els, .. } => {
                    self.expr(cond);
                    self.view(then);
                    self.view(els);
                }
                ast::ViewChild::For { iter, body, .. } => {
                    self.expr(iter);
                    self.view(body);
                }
                ast::ViewChild::Splice { expr, .. } => self.expr(expr),
            }
        }
    }

    fn view_node(&mut self, v: &ast::ViewNode) {
        for a in &v.args {
            self.expr(&a.value);
        }
        for h in &v.handlers {
            self.block(&h.body);
        }
        self.view(&v.children);
    }
}

fn scan(f: impl FnOnce(&mut Scan)) -> Vec<CallSite> {
    let mut s = Scan { guards: Vec::new(), calls: Vec::new(), at: SourceSpan::new(0, 0), seen: Vec::new() };
    f(&mut s);
    s.calls
}

/// The hardware a program needs or checks for, as written
/// (`gps(accuracy <= 10 m)`), for diagrams.
pub fn mentioned(program: &Program) -> Vec<String> {
    let mut s = Scan { guards: Vec::new(), calls: Vec::new(), at: SourceSpan::new(0, 0), seen: Vec::new() };
    let mut out: Vec<String> = Vec::new();
    for item in &program.items {
        match &item.value {
            Item::Function(f) => {
                out.extend(f.needs.iter().map(show_need));
                s.block(&f.body);
            }
            Item::Class(c) => c.methods.iter().for_each(|m| s.block(&m.body)),
            Item::Component(c) => {
                s.block(&c.body);
                if let Some(v) = &c.view {
                    s.view_node(v);
                }
            }
            _ => {}
        }
    }
    out.extend(s.seen.iter().map(show_need));
    let mut kept: Vec<String> = Vec::new();
    for n in out {
        if !kept.contains(&n) {
            kept.push(n);
        }
    }
    kept
}

/// Each need a function has, with how it got it: the call it came through
/// (None when declared), for messages.
type Needs = Vec<(Need, Option<(String, SourceSpan)>)>;

fn add_need(set: &mut Needs, n: Need, via: Option<(String, SourceSpan)>) -> bool {
    if set.iter().any(|(m, _)| covers(m, &n)) {
        return false;
    }
    set.retain(|(m, _)| !covers(&n, m));
    set.push((n, via));
    true
}

/// What each function needs: what it declares, and what it calls without
/// checking for it first.
fn effective_needs(program: &Program) -> (HashMap<String, Needs>, HashMap<String, Vec<CallSite>>) {
    let mut needs: HashMap<String, Needs> = HashMap::new();
    let mut calls: HashMap<String, Vec<CallSite>> = HashMap::new();
    for item in &program.items {
        if let Item::Function(f) = &item.value {
            let mut set = Needs::new();
            for n in &f.needs {
                add_need(&mut set, n.clone(), None);
            }
            needs.insert(f.name.clone(), set);
            calls.insert(f.name.clone(), scan(|s| s.block(&f.body)));
        }
    }
    // Needs travel up the calls until nothing changes.
    for _ in 0..needs.len() + 1 {
        let mut changed = false;
        for (name, sites) in &calls {
            for site in sites {
                let Some(callee) = needs.get(&site.callee).cloned() else { continue };
                for (n, _) in callee {
                    if site.guards.iter().any(|g| covers(g, &n)) {
                        continue;
                    }
                    let set = needs.get_mut(name).unwrap();
                    if add_need(set, n, Some((site.callee.clone(), site.span.clone()))) {
                        changed = true;
                    }
                }
            }
        }
        if !changed {
            break;
        }
    }
    (needs, calls)
}

/// `trackSpeed → readFix`: how a need reached a function.
fn trail(needs: &HashMap<String, Needs>, from: &str, need: &Need) -> Vec<String> {
    let mut path = Vec::new();
    let mut at = from.to_string();
    for _ in 0..32 {
        let Some(set) = needs.get(&at) else { break };
        let Some((_, Some((callee, _)))) = set.iter().find(|(m, _)| covers(m, need) || covers(need, m)) else { break };
        path.push(callee.clone());
        at = callee.clone();
    }
    path
}

// ---------- lowering ----------

struct Lower<'a> {
    kinds: &'a HashMap<String, Kind>,
    device: Option<&'a Resolved>,
    counter: usize,
    errors: Vec<CompileError>,
}

fn sp() -> SourceSpan {
    SourceSpan::new(0, 0)
}

fn n<T>(v: T) -> Box<Node<T>> {
    Box::new(Node::new(v, sp()))
}

fn ident(name: &str) -> Expr {
    Expr::Identifier(name.to_string())
}

fn float(v: f64) -> Expr {
    Expr::Literal(Node::new(Literal::Float(v), sp()))
}

fn bin(op: BinaryOpKind, l: Expr, r: Expr) -> Expr {
    Expr::BinaryOp { op, left: n(l), right: n(r) }
}

fn nil() -> Expr {
    Expr::Literal(Node::new(Literal::Nil, sp()))
}

fn let_stmt(name: &str, ty: Option<ast::TypeExpr>, value: Expr) -> Node<Stmt> {
    Node::new(
        Stmt::Let(n(ast::Let { name: name.to_string(), type_ann: ty, value: Some(value), is_mutable: false, is_only: false, is_private: false, is_lazy: false, bc_reason: None })),
        sp(),
    )
}

fn any_opt() -> ast::TypeExpr {
    ast::TypeExpr::Option(Box::new(ast::TypeExpr::Named("Any".into())))
}

impl Lower<'_> {
    /// What reads the kind: its probe, else the device profile's figures,
    /// else nothing. The flag says the figures can't be known (a core kind
    /// with no device chosen): then only its presence counts.
    fn reading(&self, kind: &str) -> (Expr, bool) {
        let k = &self.kinds[kind];
        if let Some(p) = &k.probe {
            return (Expr::Call { callee: n(ident(p)), args: vec![] }, false);
        }
        match self.device {
            Some(d) => match d.kinds.get(kind) {
                Some(figures) => (
                    Expr::Record(figures.iter().map(|(f, (v, _))| (if f.is_empty() { "value".to_string() } else { f.clone() }, Node::new(float(*v), sp()))).collect()),
                    false,
                ),
                None => (nil(), false),
            },
            // Without a device the core kinds count as there; a package's kind
            // with no probe can't be read.
            None if k.builtin => (Expr::Record(vec![]), true),
            None => (nil(), false),
        }
    }

    /// `name != nil && name.accuracy <= 5.0 && ...`
    fn condition(&self, name: &str, need: &Need, unknown: bool) -> Expr {
        let mut cond = bin(BinaryOpKind::Ne, ident(name), nil());
        if unknown {
            return cond;
        }
        for t in &need.tests {
            let field = if t.field.is_empty() { "value".to_string() } else { t.field.clone() };
            let op = match t.op.as_str() {
                "<=" => BinaryOpKind::Le,
                ">=" => BinaryOpKind::Ge,
                "<" => BinaryOpKind::Lt,
                ">" => BinaryOpKind::Gt,
                "==" => BinaryOpKind::Eq,
                _ => BinaryOpKind::Ne,
            };
            let figure: Expr = Expr::MemberAccess { target: n(ident(name)), field };
            cond = bin(BinaryOpKind::And, cond, bin(op, figure, float(value(t))));
        }
        cond
    }

    fn block(&mut self, b: &mut Block) {
        let mut i = 0;
        while i < b.statements.len() {
            self.nested(&mut b.statements[i].value);
            let guard = match &mut b.statements[i].value {
                Stmt::If(x) => x.value.hardware.take(),
                _ => None,
            };
            if let Some(g) = guard {
                if let Err(e) = check_need(&g.need, self.kinds) {
                    self.errors.push(e);
                    i += 1;
                    continue;
                }
                self.counter += 1;
                let name = format!("__hw_{}", self.counter);
                let (reading, unknown) = self.reading(&g.need.kind);
                let cond = self.condition(&name, &g.need, unknown);
                if let Stmt::If(x) = &mut b.statements[i].value {
                    let span = x.value.condition.span.clone();
                    x.value.condition = Box::new(Node::new(cond, span));
                    if let Some(bind) = &g.binding {
                        // Its figures are numbers: a record type says so, so each
                        // prints the same on every target and a misspelt one is caught.
                        let figures: Vec<(String, ast::TypeExpr)> = self.kinds[&g.need.kind]
                            .fields
                            .iter()
                            .map(|(f, _)| (if f.is_empty() { "value".to_string() } else { f.clone() }, ast::TypeExpr::Named("Float".into())))
                            .collect();
                        let ty = if figures.is_empty() || unknown { ast::TypeExpr::Named("Any".into()) } else { ast::TypeExpr::Record(figures) };
                        x.value.then_block.statements.insert(0, let_stmt(bind, Some(ty), ident(&name)));
                    }
                }
                b.statements.insert(i, let_stmt(&name, Some(any_opt()), reading));
                i += 1;
            }
            i += 1;
        }
    }

    /// The blocks inside a statement, and inside its expressions (a
    /// callback's body).
    fn nested(&mut self, s: &mut Stmt) {
        match s {
            Stmt::If(x) => {
                self.block(&mut x.value.then_block);
                if let Some(b) = &mut x.value.else_block {
                    self.block(b);
                }
            }
            Stmt::For(x) => self.block(&mut x.value.body),
            Stmt::While(x) => self.block(&mut x.value.body),
            Stmt::Match(m) => {
                for arm in &mut m.value.arms {
                    self.block(&mut arm.body);
                }
            }
            Stmt::TryCatch(t) => {
                self.block(&mut t.value.try_block);
                self.block(&mut t.value.catch_block);
                if let Some(b) = &mut t.value.finally_block {
                    self.block(b);
                }
            }
            Stmt::OnlyGuard(g) => self.block(&mut g.value.body),
            Stmt::UnsafeBlock(u) => self.block(&mut u.value.body),
            Stmt::Bench(b) => self.block(&mut b.value.body),
            _ => {}
        }
        let mut inner: Vec<*mut Block> = Vec::new();
        let mut collect = |e: &mut Expr| match e {
            Expr::Block(b) => inner.push(b as *mut Block),
            Expr::MatchExpression { arms, .. } => {
                for arm in arms {
                    inner.push(&mut arm.body as *mut Block);
                }
            }
            _ => {}
        };
        // Only the statement's own expressions: its blocks were done above.
        match s {
            Stmt::If(x) => ast::walk_expr_mut(&mut x.value.condition.value, &mut collect),
            Stmt::For(x) => ast::walk_expr_mut(&mut x.value.iterable.value, &mut collect),
            Stmt::While(x) => ast::walk_expr_mut(&mut x.value.condition.value, &mut collect),
            Stmt::Match(m) => ast::walk_expr_mut(&mut m.value.value.value, &mut collect),
            Stmt::TryCatch(_) | Stmt::UnsafeBlock(_) | Stmt::Bench(_) => {}
            Stmt::OnlyGuard(g) => ast::walk_expr_mut(&mut g.value.condition.value, &mut collect),
            other => ast::walk_stmt_exprs_mut(other, &mut collect),
        }
        for b in inner {
            // SAFETY: each pointer is to a distinct block inside `s`, which
            // nothing else touches while these run; collected first so the
            // walk's borrow has ended.
            self.block(unsafe { &mut *b });
        }
    }

    fn view(&mut self, children: &mut [ast::ViewChild]) {
        for c in children {
            match c {
                ast::ViewChild::View(v) => {
                    for h in &mut v.handlers {
                        self.block(&mut h.body);
                    }
                    self.view(&mut v.children);
                }
                ast::ViewChild::If { then, els, .. } => {
                    self.view(then);
                    self.view(els);
                }
                ast::ViewChild::For { body, .. } => self.view(body),
                ast::ViewChild::Splice { .. } => {}
            }
        }
    }
}

/// Check the program's hardware needs and lower `when has`; `file` is where
/// to look for elysium.json.
pub fn lower(program: &mut Program, file: Option<&Path>) -> Result<()> {
    let uses = program.items.iter().any(|i| match &i.value {
        Item::Hardware(_) | Item::Profile(_) => true,
        Item::Function(f) => !f.needs.is_empty(),
        _ => false,
    }) || has_guard(program);
    let manifest = read_manifest(file)?;
    if !uses && manifest.needs.is_empty() && manifest.prefers.is_empty() && manifest.device.is_none() {
        return Ok(());
    }
    let kinds = kinds_of(program);

    // Every need names a kind, figures it has, and units that fit.
    for item in &program.items {
        match &item.value {
            Item::Function(f) => {
                for need in &f.needs {
                    check_need(need, &kinds)?;
                }
            }
            Item::Profile(p) => {
                for (kind, figures) in &p.kinds {
                    if !kinds.contains_key(kind) {
                        continue; // a kind from a package this program doesn't use
                    }
                    let need = Need {
                        kind: kind.clone(),
                        tests: figures.iter().map(|(f, q)| SpecTest { field: f.clone(), op: "==".into(), value: q.clone(), span: p.span.clone() }).collect(),
                        span: p.span.clone(),
                    };
                    check_need(&need, &kinds).map_err(|e| CompileError::with_span(format!("in profile `{}`: {}", p.name, e.message), p.span.clone()))?;
                }
            }
            _ => {}
        }
    }
    for need in manifest.needs.iter().chain(&manifest.prefers) {
        check_need(need, &kinds).map_err(|e| CompileError::new(format!("elysium.json: {}", e.message)))?;
    }

    // Needs travel up the calls; what the program's entry points need must
    // be checked for, or promised in elysium.json.
    let (needs, _) = effective_needs(program);
    let mut roots: Vec<(String, Vec<CallSite>)> = Vec::new();
    for item in &program.items {
        match &item.value {
            Item::Function(f) if ast::is_module_main(&f.name) || f.schedule_expr.is_some() => {
                roots.push((format!("`{}`", f.name), scan(|s| s.block(&f.body))));
            }
            Item::Component(c) => {
                let sites = scan(|s| {
                    s.block(&c.body);
                    for v in &c.state_vars {
                        if let Some(e) = &v.initial_value {
                            s.expr(e);
                        }
                    }
                    if let Some(view) = &c.view {
                        s.view_node(view);
                    }
                });
                roots.push((format!("component `{}`", c.name), sites));
            }
            _ => {}
        }
    }
    for (root, sites) in &roots {
        for site in sites {
            let Some(callee) = needs.get(&site.callee) else { continue };
            for (need, _) in callee {
                if site.guards.iter().any(|g| covers(g, need)) || manifest.needs.iter().any(|m| covers(m, need)) {
                    continue;
                }
                let mut path = vec![site.callee.clone()];
                path.extend(trail(&needs, &site.callee, need));
                let loose = site.guards.iter().find(|g| g.kind == need.kind);
                let message = match loose {
                    Some(g) => format!("{} checks for {}, but {} needs {}", root, show_need(g), path.join(" → "), show_need(need)),
                    None => format!("{} needs {} (through {}), but doesn't check for it", root, show_need(need), path.join(" → ")),
                };
                return Err(CompileError::with_span(message, site.span.clone())
                .with_help(format!(
                    "put the call inside `when has {} {{ ... }}` (with an `else` for devices without it), or promise it in elysium.json: \"needs\": {{{}}}",
                    show_need(need),
                    need_json(need)
                )));
            }
        }
    }

    // The device must meet what the program promises.
    let device = match &manifest.device {
        Some(d) => Some(resolve(program, d)?),
        None => None,
    };
    if let Some(d) = &device {
        for need in &manifest.needs {
            if let Some(why) = unmet(d, need, &kinds) {
                return Err(CompileError::new(format!("{} can't run this program: it needs {}, and {}", d.name, show_need(need), why))
                    .with_help(format!("`elysium hardware {}` shows what it has; choose another device, or make the need a \"prefers\" and check for it with `when has`", d.name)));
            }
        }
        for want in &manifest.prefers {
            if let Some(why) = unmet(d, want, &kinds) {
                eprintln!("note: the program prefers {}, and {}: it runs with less", show_need(want), why);
            }
        }
    }

    // `when has` becomes a reading and a comparison.
    let mut lower = Lower { kinds: &kinds, device: device.as_ref(), counter: 0, errors: Vec::new() };
    lower_all(&mut lower, program);
    if let Some(e) = lower.errors.into_iter().next() {
        return Err(e);
    }

    // At start-up the program checks what it was promised (a kind with a
    // probe; the rest the compiler checked against the device).
    let program_name = manifest.name.clone().unwrap_or_else(|| "this program".into());
    let mut checks = Vec::new();
    for (i, need) in manifest.needs.iter().enumerate() {
        let Some(probe) = kinds.get(&need.kind).and_then(|k| k.probe.clone()) else { continue };
        let name = format!("__hw_needs_{}", i + 1);
        let lower = Lower { kinds: &kinds, device: None, counter: 0, errors: Vec::new() };
        checks.push(let_stmt(&name, Some(any_opt()), Expr::Call { callee: n(ident(&probe)), args: vec![] }));
        let message = format!("This device can't run {}: it needs {}", program_name, show_need(need));
        checks.push(Node::new(
            Stmt::BcAssert(n(ast::BcAssert { condition: n(lower.condition(&name, need, false)), message })),
            sp(),
        ));
    }
    if !checks.is_empty() {
        if let Some(main) = program.items.iter_mut().find_map(|i| match &mut i.value {
            Item::Function(f) if f.name == "main" => Some(f),
            _ => None,
        }) {
            checks.extend(main.body.statements.drain(..));
            main.body.statements = checks;
        }
    }

    program.items.retain(|i| !matches!(i.value, Item::Hardware(_) | Item::Profile(_)));
    Ok(())
}

/// Every body that can hold a `when has`.
fn lower_all(lower: &mut Lower, program: &mut Program) {
    for item in &mut program.items {
        match &mut item.value {
            Item::Function(f) => lower.block(&mut f.body),
            Item::Class(c) => {
                for m in &mut c.methods {
                    lower.block(&mut m.body);
                }
            }
            Item::Component(c) => {
                lower.block(&mut c.body);
                if let Some(v) = &mut c.view {
                    for h in &mut v.handlers {
                        lower.block(&mut h.body);
                    }
                    lower.view(&mut v.children);
                }
            }
            Item::Spec(s) => {
                for b in spec_blocks(s) {
                    lower.block(b);
                }
            }
            _ => {}
        }
    }
}

fn spec_blocks(s: &mut ast::Spec) -> Vec<&mut Block> {
    let mut out = Vec::new();
    for f in &mut s.feats {
        out.push(&mut f.body);
    }
    out
}

/// Why the device doesn't meet the need, if it doesn't.
fn unmet(d: &Resolved, need: &Need, kinds: &HashMap<String, Kind>) -> Option<String> {
    let Some(figures) = d.kinds.get(&need.kind) else {
        return Some(format!("{} has no {}", d.name, need.kind));
    };
    let dim = |field: &str| kinds.get(&need.kind).and_then(|k| k.fields.iter().find(|(f, _)| f == field).and_then(|(_, d)| *d));
    for t in &need.tests {
        match figures.get(&t.field) {
            Some((v, _)) if units::holds(*v, &t.op, value(t)) => {}
            Some((v, _)) => {
                let what = if t.field.is_empty() { need.kind.clone() } else { format!("{} {}", need.kind, t.field) };
                return Some(format!("{}'s {} is {}", d.name, what, units::show(*v, dim(&t.field))));
            }
            None => {
                eprintln!(
                    "note: {}'s profile doesn't say its {}{}: the device is checked when the program starts",
                    d.name,
                    need.kind,
                    if t.field.is_empty() { String::new() } else { format!(" {}", t.field) }
                );
            }
        }
    }
    None
}

/// Is there a `when has` anywhere? Lowering a copy with no kinds known
/// reports each one.
fn has_guard(program: &Program) -> bool {
    let mut copy = program.clone();
    let kinds = HashMap::new();
    let mut probe = Lower { kinds: &kinds, device: None, counter: 0, errors: Vec::new() };
    lower_all(&mut probe, &mut copy);
    !probe.errors.is_empty()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn need(kind: &str, tests: &[(&str, &str, f64, Option<&str>)]) -> Need {
        Need {
            kind: kind.into(),
            tests: tests.iter().map(|(f, op, v, u)| SpecTest { field: f.to_string(), op: op.to_string(), value: Quantity { value: *v, unit: u.map(String::from) }, span: sp() }).collect(),
            span: sp(),
        }
    }

    #[test]
    fn a_stricter_need_covers_a_looser_one() {
        let five = need("gps", &[("accuracy", "<=", 5.0, Some("m"))]);
        let ten = need("gps", &[("accuracy", "<=", 10.0, Some("m"))]);
        assert!(covers(&five, &ten) && !covers(&ten, &five));
        assert!(covers(&five, &need("gps", &[])));
        assert!(!covers(&five, &need("camera", &[])));
        let kb = need("ram", &[("", ">=", 512.0, Some("KB"))]);
        let mb = need("ram", &[("", ">=", 1.0, Some("MB"))]);
        assert!(covers(&mb, &kb) && !covers(&kb, &mb));
    }

    #[test]
    fn figures_from_elysium_json() {
        let t = parse_test("accuracy", "<= 5 m", "x").unwrap();
        assert_eq!((t.op.as_str(), t.value.value, t.value.unit.as_deref()), ("<=", 5.0, Some("m")));
        let t = parse_test("", ">= 1080p", "x").unwrap();
        assert_eq!((t.op.as_str(), t.value.value, t.value.unit.as_deref()), (">=", 1080.0, Some("p")));
        assert!(parse_test("", "<= 5 parsecs", "x").is_err());
    }

    #[test]
    fn a_board_inherits_from_its_chip() {
        let program = crate::frontend::parser::Parser::new("profile Hud: Esp32S3 {\n    flash = 16 MB\n    ram = 8 MB\n}\n").parse_program().unwrap();
        let r = resolve(&program, "Hud").unwrap();
        assert_eq!(r.chain, vec!["Hud", "Esp32S3"]);
        assert_eq!(r.kinds["flash"][""].0, 16.0 * 1024.0 * 1024.0);
        assert_eq!(r.kinds["cpu"]["cores"].0, 2.0);
        let shown = describe(&program, "Hud").unwrap();
        assert!(shown.contains("flash") && shown.contains("16 MB") && shown.contains("Esp32S3: 8 MB"), "{}", shown);
        assert!(resolve(&program, "Esp32S4").unwrap_err().message.contains("did you mean `Esp32S3`"));
    }
}
