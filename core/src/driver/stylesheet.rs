//! Style sheets (`import "styles.css"`, `.scss`, `.sass`, `.less`) become
//! Elysium's own styling, so a style sheet works on every target and not
//! only on the web: a class (`.card { padding: 16px }`) is the view props
//! it stands for (`padding={16}`) on each view that names it
//! (`<Column class="card">`), a rule for a view's name (`Button { ... }`)
//! goes on every view of that kind, and `:root` variables and `body`
//! become the theme's roles (and `@media (prefers-color-scheme: dark)` its
//! dark theme).
//!
//! Sass and SCSS are compiled with grass first; Less is turned into SCSS
//! (its variables, mixins and `&:extend`) and compiled the same way. What
//! a view can't show yet (`transform`, a radial gradient) is left out
//! with a warning that says so.

use crate::frontend::ast::{self, Expr, Literal, Node, Stmt, ViewArg, ViewChild, ViewNode};
use crate::error::{CompileError, SourceSpan};
use std::path::{Path, PathBuf};

/// The file extensions of style sheets.
pub fn is_style_sheet(path: &str) -> bool {
    let p = path.trim().trim_matches('"').to_ascii_lowercase();
    [".css", ".scss", ".sass", ".less"].iter().any(|e| p.ends_with(e))
}

/// A value a style gives a view prop.
#[derive(Debug, Clone, PartialEq)]
pub enum Val {
    Num(f64),
    Str(String),
    Bool(bool),
}

/// What a rule picks: views naming a class, or every view of a kind.
#[derive(Debug, Clone, PartialEq)]
pub enum Sel {
    Class(String),
    View(String),
}

#[derive(Debug, Clone)]
pub struct Rule {
    pub sel: Sel,
    pub props: Vec<(String, Val)>,
}

/// A style sheet, read and turned into view props and theme roles.
#[derive(Debug, Clone, Default)]
pub struct Sheet {
    pub file: PathBuf,
    pub rules: Vec<Rule>,
    pub light: Vec<(String, Val)>,
    pub dark: Vec<(String, Val)>,
    pub warnings: Vec<String>,
}

/// Read a style sheet and turn it into view props.
pub fn load(path: &Path) -> Result<Sheet, CompileError> {
    let source = std::fs::read_to_string(path).map_err(|e| CompileError::new(format!("can't read {}: {}", path.display(), e)))?;
    let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
    let css = compile_to_css(&source, &ext, path.parent().unwrap_or(Path::new(".")))
        .map_err(|e| CompileError::new(format!("{}: {}", path.display(), e)))?;
    let mut sheet = from_css(&css);
    sheet.file = path.to_path_buf();
    Ok(sheet)
}

/// Sass, SCSS and Less to plain CSS (plain CSS goes through too, which
/// takes away its comments).
pub fn compile_to_css(source: &str, ext: &str, dir: &Path) -> Result<String, String> {
    use grass::{InputSyntax, Options, OutputStyle};
    let (text, syntax) = match ext {
        "sass" => (source.to_string(), InputSyntax::Sass),
        "less" => (less_to_scss(source), InputSyntax::Scss),
        "scss" => (source.to_string(), InputSyntax::Scss),
        _ => (source.to_string(), InputSyntax::Css),
    };
    let options = Options::default().input_syntax(syntax).style(OutputStyle::Expanded).load_path(dir).quiet(true);
    grass::from_string(text, &options).map_err(|e| e.to_string().trim().to_string())
}

// ---------- Less ----------

const AT_RULES: &[&str] = &["media", "import", "keyframes", "font-face", "supports", "charset", "namespace", "page", "plugin", "layer", "container", "-webkit-keyframes"];

/// The common part of Less in SCSS: `@x: v` variables, `@{x}`
/// interpolation, `~"..."`, mixins with and without parameters, and
/// `&:extend(.a)`.
pub fn less_to_scss(src: &str) -> String {
    let chars: Vec<char> = strip_comments(src).chars().collect();
    // Mixins with parameters: `.name(@a; @b: 2) { ... }`.
    let mut mixins: std::collections::HashSet<String> = std::collections::HashSet::new();
    let text: String = chars.iter().collect();
    for (i, _) in text.match_indices('.') {
        let rest = &text[i + 1..];
        let name: String = rest.chars().take_while(|c| c.is_alphanumeric() || *c == '-' || *c == '_').collect();
        if name.is_empty() {
            continue;
        }
        let after = &rest[name.len()..];
        if let Some(args) = after.strip_prefix('(') {
            if let Some(close) = args.find(')') {
                let tail = args[close + 1..].trim_start();
                if tail.starts_with('{') && (args[..close].trim().is_empty() || args[..close].contains('@')) {
                    mixins.insert(name);
                }
            }
        }
    }
    let mut out = String::new();
    let mut i = 0;
    let n = chars.len();
    let at_statement_start = |out: &str| {
        let t = out.trim_end();
        t.is_empty() || t.ends_with('{') || t.ends_with('}') || t.ends_with(';')
    };
    while i < n {
        let c = chars[i];
        if c == '"' || c == '\'' {
            let start = i;
            i += 1;
            while i < n && chars[i] != c {
                if chars[i] == '\\' {
                    i += 1;
                }
                i += 1;
            }
            i += 1;
            out.extend(&chars[start..i.min(n)]);
            continue;
        }
        if c == '~' && i + 1 < n && (chars[i + 1] == '"' || chars[i + 1] == '\'') {
            let q = chars[i + 1];
            let mut j = i + 2;
            while j < n && chars[j] != q {
                j += 1;
            }
            out.push_str("unquote(");
            out.extend(&chars[i + 1..(j + 1).min(n)]);
            out.push(')');
            i = j + 1;
            continue;
        }
        if c == '@' {
            if i + 1 < n && chars[i + 1] == '{' {
                // @{name} → #{$name}
                let mut j = i + 2;
                while j < n && chars[j] != '}' {
                    j += 1;
                }
                let name: String = chars[i + 2..j.min(n)].iter().collect();
                out.push_str(&format!("#{{${}}}", name));
                i = j + 1;
                continue;
            }
            let name: String = chars[i + 1..].iter().take_while(|c| c.is_alphanumeric() || **c == '-' || **c == '_').collect();
            if AT_RULES.contains(&name.as_str()) {
                out.push('@');
                i += 1;
                continue;
            }
            out.push('$');
            i += 1;
            continue;
        }
        if c == '&' && chars[i..].iter().collect::<String>().starts_with("&:extend(") {
            let rest: String = chars[i + 9..].iter().collect();
            if let Some(close) = rest.find(')') {
                out.push_str(&format!("@extend {}", rest[..close].trim().trim_end_matches(" all")));
                i += 9 + close + 1;
                continue;
            }
        }
        if c == '.' && at_statement_start(&out) {
            // A mixin: `.name(...) { ... }` defined, or `.name(...);` / `.name;` used.
            let name: String = chars[i + 1..].iter().take_while(|c| c.is_alphanumeric() || **c == '-' || **c == '_').collect();
            if !name.is_empty() {
                let mut j = i + 1 + name.chars().count();
                let mut args = String::new();
                let mut had_parens = false;
                if j < n && chars[j] == '(' {
                    let mut depth = 0;
                    let start = j;
                    while j < n {
                        if chars[j] == '(' {
                            depth += 1;
                        } else if chars[j] == ')' {
                            depth -= 1;
                            if depth == 0 {
                                break;
                            }
                        }
                        j += 1;
                    }
                    args = chars[start + 1..j.min(n)].iter().collect();
                    had_parens = true;
                    j += 1;
                }
                let mut k = j;
                while k < n && chars[k].is_whitespace() {
                    k += 1;
                }
                let next = chars.get(k).copied();
                let params = args.replace(';', ",").replace('@', "$");
                if mixins.contains(&name) && next == Some('{') {
                    out.push_str(&format!("@mixin {}({}) ", name, params));
                    i = k;
                    continue;
                }
                if next == Some(';') || next == Some('}') {
                    if mixins.contains(&name) {
                        out.push_str(&format!("@include {}({})", name, params));
                    } else if had_parens || next == Some(';') {
                        out.push_str(&format!("@extend .{}", name));
                    }
                    i = j;
                    continue;
                }
            }
        }
        out.push(c);
        i += 1;
    }
    hoist_variables(&out)
}

/// Less's variables can be used before they're set; Sass's can't. The
/// top-level ones go first.
fn hoist_variables(scss: &str) -> String {
    let mut vars = String::new();
    let mut rest = String::new();
    for (prelude, body) in parts(scss) {
        match body {
            None if prelude.starts_with('$') => {
                vars.push_str(&prelude);
                vars.push_str(";\n");
            }
            None => {
                rest.push_str(&prelude);
                rest.push_str(";\n");
            }
            Some(b) => {
                rest.push_str(&prelude);
                rest.push_str(" {");
                rest.push_str(&b);
                rest.push_str("}\n");
            }
        }
    }
    vars + rest.as_str()
}

fn strip_comments(src: &str) -> String {
    let chars: Vec<char> = src.chars().collect();
    let mut out = String::new();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if c == '"' || c == '\'' {
            let start = i;
            i += 1;
            while i < chars.len() && chars[i] != c {
                if chars[i] == '\\' {
                    i += 1;
                }
                i += 1;
            }
            i += 1;
            out.extend(&chars[start..i.min(chars.len())]);
            continue;
        }
        if c == '/' && chars.get(i + 1) == Some(&'*') {
            i += 2;
            while i + 1 < chars.len() && !(chars[i] == '*' && chars[i + 1] == '/') {
                i += 1;
            }
            i += 2;
            continue;
        }
        if c == '/' && chars.get(i + 1) == Some(&'/') && (i == 0 || chars[i - 1] != ':') {
            while i < chars.len() && chars[i] != '\n' {
                i += 1;
            }
            continue;
        }
        out.push(c);
        i += 1;
    }
    out
}

// ---------- CSS ----------

/// Plain CSS (as grass gives it) to rules and theme roles.
pub fn from_css(css: &str) -> Sheet {
    let mut sheet = Sheet::default();
    let text = strip_comments(css);
    read_block(&text, false, &mut sheet);
    sheet
}

/// The parts of a block: `prelude { body }` and `stmt;`.
fn parts(text: &str) -> Vec<(String, Option<String>)> {
    let chars: Vec<char> = text.chars().collect();
    let mut out = Vec::new();
    let mut i = 0;
    let mut start = 0;
    while i < chars.len() {
        match chars[i] {
            '"' | '\'' => {
                let q = chars[i];
                i += 1;
                while i < chars.len() && chars[i] != q {
                    if chars[i] == '\\' {
                        i += 1;
                    }
                    i += 1;
                }
            }
            ';' => {
                let s: String = chars[start..i].iter().collect();
                if !s.trim().is_empty() {
                    out.push((s.trim().to_string(), None));
                }
                start = i + 1;
            }
            '{' => {
                let prelude: String = chars[start..i].iter().collect();
                let mut depth = 1;
                let body_start = i + 1;
                i += 1;
                while i < chars.len() && depth > 0 {
                    match chars[i] {
                        '{' => depth += 1,
                        '}' => depth -= 1,
                        _ => {}
                    }
                    i += 1;
                }
                let body: String = chars[body_start..(i - 1).max(body_start)].iter().collect();
                out.push((prelude.trim().to_string(), Some(body)));
                start = i;
                continue;
            }
            _ => {}
        }
        i += 1;
    }
    let s: String = chars[start.min(chars.len())..].iter().collect();
    if !s.trim().is_empty() {
        out.push((s.trim().to_string(), None));
    }
    out
}

fn read_block(text: &str, dark: bool, sheet: &mut Sheet) {
    for (prelude, body) in parts(text) {
        let Some(body) = body else {
            if !prelude.starts_with("@charset") && !prelude.starts_with("@import") {
                sheet.warnings.push(format!("`{}` is left out", prelude));
            } else if prelude.starts_with("@import") {
                sheet.warnings.push(format!("`{}`: import the other style sheet from the program instead", prelude));
            }
            continue;
        };
        if let Some(rest) = prelude.strip_prefix("@media") {
            let q = rest.replace(' ', "");
            if q.contains("prefers-color-scheme:dark") {
                read_block(&body, true, sheet);
            } else if q.contains("prefers-color-scheme:light") {
                read_block(&body, false, sheet);
            } else {
                sheet.warnings.push(format!("`@media{}` is left out: a layout that fits the screen reads `screen.size()`", rest));
            }
            continue;
        }
        if prelude.starts_with('@') {
            let word: String = prelude.split_whitespace().next().unwrap_or("").to_string();
            sheet.warnings.push(format!("`{}` is left out (not a view's style)", word));
            continue;
        }
        let decls = declarations(&body);
        for sel in prelude.split(',').map(|s| s.trim()) {
            rule(sel, &decls, dark, sheet);
        }
    }
}

fn declarations(body: &str) -> Vec<(String, String)> {
    parts(body)
        .into_iter()
        .filter(|(_, b)| b.is_none())
        .filter_map(|(d, _)| {
            let (k, v) = d.split_once(':')?;
            let v = v.trim().trim_end_matches("!important").trim();
            Some((k.trim().to_ascii_lowercase(), v.to_string()))
        })
        .collect()
}

/// `--on-primary` → `onPrimary`.
fn camel(name: &str) -> String {
    let mut out = String::new();
    let mut up = false;
    for c in name.trim_start_matches('-').chars() {
        if c == '-' || c == '_' {
            up = !out.is_empty();
        } else if up {
            out.extend(c.to_uppercase());
            up = false;
        } else {
            out.push(c);
        }
    }
    out
}

fn rule(sel: &str, decls: &[(String, String)], dark: bool, sheet: &mut Sheet) {
    let theme_sel = matches!(sel, ":root" | "html" | "body" | "*" | ":host");
    if theme_sel {
        let mut roles = Vec::new();
        for (k, v) in decls {
            if let Some(var) = k.strip_prefix("--") {
                let name = camel(var);
                let val = if name == "radius" {
                    length(v).map(Val::Num)
                } else if name == "font" || k.contains("font") {
                    Some(Val::Str(font(v)))
                } else {
                    color(v).or_else(|| length(v).map(Val::Num))
                };
                match val {
                    Some(val) => roles.push((name, val)),
                    None => sheet.warnings.push(format!("`{}: {}` isn't a colour, a size or a font: left out of the theme", k, v)),
                }
                continue;
            }
            match k.as_str() {
                "font-family" => roles.push(("font".into(), Val::Str(font(v)))),
                "background" | "background-color" => match color(v) {
                    Some(c) => roles.push(("background".into(), c)),
                    None => sheet.warnings.push(format!("`{} {{ {}: {} }}` is left out: the page's background is a colour", sel, k, v)),
                },
                "color" => match color(v) {
                    Some(c) => roles.push(("text".into(), c)),
                    None => sheet.warnings.push(format!("`{} {{ color: {} }}` isn't a colour", sel, v)),
                },
                "margin" | "padding" | "box-sizing" | "font-size" | "line-height" | "-webkit-font-smoothing" | "-moz-osx-font-smoothing" | "text-rendering" | "min-height" | "height" | "width" => {}
                _ => sheet.warnings.push(format!("`{} {{ {} }}` is left out (not a theme role)", sel, k)),
            }
        }
        if dark { sheet.dark.extend(roles) } else { sheet.light.extend(roles) }
        return;
    }
    // `.card:hover` and `.card:active`: the colours under the mouse and while pressed.
    let (sel, state) = match sel.rsplit_once(':') {
        Some((base, "hover")) => (base, Some("hover")),
        Some((base, "active")) => (base, Some("active")),
        _ => (sel, None),
    };
    let target = if let Some(class) = sel.strip_prefix('.') {
        if class.chars().all(|c| c.is_alphanumeric() || c == '-' || c == '_') {
            Some(Sel::Class(class.to_string()))
        } else {
            None
        }
    } else if sel.chars().next().map(|c| c.is_ascii_uppercase()).unwrap_or(false) && sel.chars().all(|c| c.is_alphanumeric()) {
        Some(Sel::View(sel.to_string()))
    } else {
        None
    };
    let Some(target) = target else {
        let why = if sel.contains(':') {
            "states such as :hover aren't view styles yet"
        } else {
            "a style picks a class (`.card`) or a view (`Button`)"
        };
        sheet.warnings.push(format!("`{}` is left out: {}", sel, why));
        return;
    };
    if dark {
        sheet.warnings.push(format!("`{}` in dark mode is left out: dark mode changes the theme's roles (`:root {{ --surface: ... }}`); name a role in the rule instead", sel));
        return;
    }
    let mut props = Vec::new();
    for (k, v) in decls {
        match prop(k, v) {
            Ok(p) => {
                for (name, val) in p {
                    let renamed = match (state, name.as_str()) {
                        (None, _) => Some(name),
                        (Some("hover"), "background") => Some("hoverBackground".to_string()),
                        (Some("hover"), "color") => Some("hoverColor".to_string()),
                        (Some("active"), "background") => Some("pressedBackground".to_string()),
                        _ => None,
                    };
                    match renamed {
                        Some(n) => props.push((n, val)),
                        None => sheet.warnings.push(format!("`{}:{} {{ {}: {} }}` is left out: under the mouse a view changes its background and colour, and while pressed its background", sel, state.unwrap_or(""), k, v)),
                    }
                }
            }
            Err(why) => sheet.warnings.push(format!("`{} {{ {}: {} }}` is left out: {}", sel, k, v, why)),
        }
    }
    sheet.rules.push(Rule { sel: target, props });
}

/// Splits at the commas outside brackets.
fn top_split(v: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut depth = 0;
    for c in v.chars() {
        match c {
            '(' => depth += 1,
            ')' => depth -= 1,
            _ => {}
        }
        if c == ',' && depth == 0 {
            out.push(cur.trim().to_string());
            cur.clear();
        } else {
            cur.push(c);
        }
    }
    if !cur.trim().is_empty() {
        out.push(cur.trim().to_string());
    }
    out
}

/// `linear-gradient(to right, #fff, #eee 80%)` as `gradient(90, #fff, #eee)`
/// (its angle, 180 going down, then its colours; their positions are left out).
fn gradient(v: &str) -> Option<String> {
    let t = v.trim();
    let inner = t.get("linear-gradient(".len()..t.len().checked_sub(1)?)?;
    let mut parts = top_split(inner);
    let first = parts.first()?.to_ascii_lowercase();
    let angle = if let Some(d) = first.strip_suffix("deg") {
        parts.remove(0);
        d.trim().parse::<f64>().ok()?
    } else if let Some(to) = first.strip_prefix("to ") {
        parts.remove(0);
        match to.trim() {
            "top" => 0.0,
            "right" => 90.0,
            "bottom" => 180.0,
            "left" => 270.0,
            "top right" | "right top" => 45.0,
            "bottom right" | "right bottom" => 135.0,
            "bottom left" | "left bottom" => 225.0,
            "top left" | "left top" => 315.0,
            _ => return None,
        }
    } else {
        180.0
    };
    let stops: Vec<String> = parts
        .iter()
        .map(|p| words(p).into_iter().find_map(|w| match color(&w) { Some(Val::Str(c)) => Some(c), _ => None }))
        .collect::<Option<_>>()?;
    if stops.is_empty() {
        return None;
    }
    let a = if angle.fract() == 0.0 { format!("{}", angle as i64) } else { format!("{}", angle) };
    Some(format!("gradient({}, {})", a, stops.join(", ")))
}

fn font(v: &str) -> String {
    v.split(',').next().unwrap_or("").trim().trim_matches('"').trim_matches('\'').to_string()
}

/// A length in points: `16px`, `1rem` (16), `0`.
fn length(v: &str) -> Option<f64> {
    let v = v.trim();
    if v == "0" {
        return Some(0.0);
    }
    for (unit, scale) in [("px", 1.0), ("pt", 1.0), ("rem", 16.0), ("em", 16.0)] {
        if let Some(n) = v.strip_suffix(unit) {
            if let Ok(x) = n.trim().parse::<f64>() {
                return Some(x * scale);
            }
        }
    }
    v.parse::<f64>().ok()
}

/// Space-separated values, keeping what's in parentheses together.
fn words(v: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut depth = 0;
    for c in v.chars() {
        match c {
            '(' => depth += 1,
            ')' => depth -= 1,
            _ => {}
        }
        if c.is_whitespace() && depth == 0 {
            if !cur.is_empty() {
                out.push(std::mem::take(&mut cur));
            }
        } else {
            cur.push(c);
        }
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

const NAMED: &[&str] = &[
    "black", "white", "red", "green", "blue", "yellow", "orange", "purple", "pink", "gray", "grey", "brown", "cyan", "magenta", "teal", "navy", "maroon", "olive", "lime", "aqua", "fuchsia", "silver", "gold", "indigo", "violet", "coral", "salmon", "tomato", "crimson", "khaki", "beige", "ivory", "lavender", "turquoise", "tan", "chocolate", "orchid", "plum", "transparent",
];

fn hex2(x: f64) -> String {
    format!("{:02x}", x.round().clamp(0.0, 255.0) as u8)
}

fn with_alpha(hex: String, a: f64) -> String {
    if a >= 1.0 {
        hex
    } else {
        format!("{}/{}", hex, (a * 100.0).round() as i64)
    }
}

/// A colour as Elysium writes it: `#rrggbb`, `#rrggbb/50` (half see-through),
/// a name, or a theme role (`var(--surface)` → `surface`).
fn color(v: &str) -> Option<Val> {
    let v = v.trim();
    let lower = v.to_ascii_lowercase();
    if let Some(inner) = lower.strip_prefix("var(").and_then(|s| s.strip_suffix(')')) {
        let name = inner.split(',').next().unwrap_or("").trim();
        return name.strip_prefix("--").map(|n| Val::Str(camel(n)));
    }
    if let Some(h) = lower.strip_prefix('#') {
        if !h.chars().all(|c| c.is_ascii_hexdigit()) {
            return None;
        }
        let full: String = match h.len() {
            3 | 4 => h.chars().flat_map(|c| [c, c]).collect(),
            6 | 8 => h.to_string(),
            _ => return None,
        };
        if full.len() == 8 {
            let a = u8::from_str_radix(&full[6..8], 16).ok()? as f64 / 255.0;
            return Some(Val::Str(with_alpha(format!("#{}", &full[..6]), a)));
        }
        return Some(Val::Str(format!("#{}", full)));
    }
    if lower == "transparent" {
        return Some(Val::Str("#000000/0".into()));
    }
    if NAMED.contains(&lower.as_str()) {
        return Some(Val::Str(lower));
    }
    let func = lower.split('(').next().unwrap_or("");
    let inner = lower.strip_prefix(func)?.strip_prefix('(')?.strip_suffix(')')?;
    let nums: Vec<&str> = inner.split(|c: char| c == ',' || c == '/' || c.is_whitespace()).filter(|s| !s.is_empty()).collect();
    let num = |s: &str, scale: f64| -> Option<f64> {
        if let Some(p) = s.strip_suffix('%') {
            p.parse::<f64>().ok().map(|x| x / 100.0 * scale)
        } else {
            s.trim_end_matches("deg").parse::<f64>().ok()
        }
    };
    match func {
        "rgb" | "rgba" if nums.len() >= 3 => {
            let (r, g, b) = (num(nums[0], 255.0)?, num(nums[1], 255.0)?, num(nums[2], 255.0)?);
            let a = if nums.len() > 3 { num(nums[3], 1.0)? } else { 1.0 };
            Some(Val::Str(with_alpha(format!("#{}{}{}", hex2(r), hex2(g), hex2(b)), a)))
        }
        "hsl" | "hsla" if nums.len() >= 3 => {
            let h = num(nums[0], 360.0)? / 360.0;
            let s = num(nums[1], 1.0)?;
            let l = num(nums[2], 1.0)?;
            let a = if nums.len() > 3 { num(nums[3], 1.0)? } else { 1.0 };
            let q = if l < 0.5 { l * (1.0 + s) } else { l + s - l * s };
            let p = 2.0 * l - q;
            let f = |t: f64| {
                let t = t.rem_euclid(1.0);
                if t < 1.0 / 6.0 {
                    p + (q - p) * 6.0 * t
                } else if t < 0.5 {
                    q
                } else if t < 2.0 / 3.0 {
                    p + (q - p) * (2.0 / 3.0 - t) * 6.0
                } else {
                    p
                }
            };
            let (r, g, b) = (f(h + 1.0 / 3.0) * 255.0, f(h) * 255.0, f(h - 1.0 / 3.0) * 255.0);
            Some(Val::Str(with_alpha(format!("#{}{}{}", hex2(r), hex2(g), hex2(b)), a)))
        }
        _ => None,
    }
}

fn place(v: &str, justify: bool) -> Option<String> {
    let s = match v.trim() {
        "flex-start" | "start" | "left" | "top" => "start",
        "center" => "center",
        "flex-end" | "end" | "right" | "bottom" => "end",
        "stretch" if !justify => "stretch",
        "space-between" if justify => "between",
        "space-around" if justify => "around",
        "space-evenly" if justify => "evenly",
        _ => return None,
    };
    Some(s.to_string())
}

/// One declaration as view props, or why it can't be one.
fn prop(k: &str, v: &str) -> Result<Vec<(String, Val)>, String> {
    let one = |name: &str, val: Option<Val>, why: &str| -> Result<Vec<(String, Val)>, String> {
        val.map(|x| vec![(name.to_string(), x)]).ok_or_else(|| why.to_string())
    };
    let size = |name: &str| one(name, length(v).map(Val::Num), "a size here is in px, pt or rem");
    match k {
        "padding" => {
            let ws = words(v);
            let sizes: Vec<Option<f64>> = ws.iter().map(|w| length(w)).collect();
            if sizes.iter().any(|s| s.is_none()) || sizes.is_empty() {
                return Err("a size here is in px, pt or rem".into());
            }
            let first = sizes[0];
            if sizes.iter().all(|s| *s == first) {
                Ok(vec![("padding".into(), Val::Num(first.unwrap_or(0.0)))])
            } else if sizes.len() <= 4 {
                // By side, as CSS says it: "12 20", "12 20 8", "12 20 8 4".
                let n = |x: f64| if x.fract() == 0.0 { format!("{}", x as i64) } else { format!("{}", x) };
                Ok(vec![("padding".into(), Val::Str(sizes.iter().map(|s| n(s.unwrap_or(0.0))).collect::<Vec<_>>().join(" ")))])
            } else {
                Err("a padding is one to four sizes".into())
            }
        }
        "width" | "height" | "top" | "left" | "right" | "bottom" => size(k),
        "min-width" => size("minWidth"),
        "max-width" => size("maxWidth"),
        "min-height" => size("minHeight"),
        "max-height" => size("maxHeight"),
        "gap" | "row-gap" | "column-gap" => size("spacing"),
        "border-radius" => {
            let ws = words(v);
            if ws.len() > 1 && ws.iter().any(|w| *w != ws[0]) {
                return Err("a view's corners are all rounded the same".into());
            }
            one("radius", length(&ws.first().cloned().unwrap_or_default()).map(Val::Num), "a radius is in px")
        }
        "color" => one("color", color(v), "a colour is #rgb, #rrggbb, rgb(), hsl(), a name or var(--role)"),
        "background" | "background-color" | "background-image" if v.trim().to_ascii_lowercase().starts_with("linear-gradient(") => {
            Ok(vec![("background".into(), Val::Str(gradient(v).ok_or("a gradient here is linear-gradient(an angle or `to bottom`, then its colours)")?))])
        }
        "background" | "background-color" => one("background", color(v), "a view's background is a colour or a linear-gradient (pictures aren't yet)"),
        "opacity" => {
            let t = v.trim();
            let n = match t.strip_suffix('%') {
                Some(p) => p.trim().parse::<f64>().map(|p| p / 100.0),
                None => t.parse::<f64>(),
            };
            Ok(vec![("opacity".into(), Val::Num(n.map_err(|_| "an opacity is 0 to 1 (or a percentage)".to_string())?.clamp(0.0, 1.0)))])
        }
        "border" => {
            if v.trim() == "none" || v.trim() == "0" {
                return Ok(vec![]);
            }
            let mut width = 1.0;
            let mut col = None;
            for w in words(v) {
                if let Some(x) = length(&w) {
                    width = x;
                } else if let Some(Val::Str(c)) = color(&w) {
                    col = Some(c);
                }
            }
            let c = col.ok_or("a border here has a colour")?;
            let w = if width.fract() == 0.0 { format!("{}", width as i64) } else { format!("{}", width) };
            Ok(vec![("border".into(), Val::Str(format!("{} {}", w, c)))])
        }
        "box-shadow" => {
            if v.trim() == "none" {
                return Ok(vec![("shadow".into(), Val::Num(0.0))]);
            }
            // The first shadow as it is: across, down, blur, colour.
            let first = top_split(v).into_iter().next().unwrap_or_default();
            let ws = words(&first);
            if ws.iter().any(|w| w == "inset") {
                return Err("a shadow inside a view (inset) isn't a view style yet".into());
            }
            let lens: Vec<f64> = ws.iter().filter_map(|w| length(w)).collect();
            if lens.len() < 2 {
                return Err("a shadow here is its offset across and down, its blur, then its colour".into());
            }
            let col = ws.iter().find_map(|w| match color(w) { Some(Val::Str(c)) => Some(c), _ => None }).unwrap_or_else(|| "#000000/20".into());
            let n = |x: f64| if x.fract() == 0.0 { format!("{}", x as i64) } else { format!("{}", x) };
            Ok(vec![("shadow".into(), Val::Str(format!("{} {} {} {}", n(lens[0]), n(lens[1]), n(lens.get(2).copied().unwrap_or(0.0)), col)))])
        }
        "cursor" => Ok(vec![("cursor".into(), Val::Str(v.trim().trim_matches('"').to_string()))]),
        "transition" => Ok(vec![("animate".into(), Val::Bool(v.trim() != "none"))]),
        "font-size" => one("size", length(v).map(Val::Num), "a font size is in px, pt or rem"),
        "font-weight" => {
            let w = v.trim();
            match w {
                "bold" | "bolder" => Ok(vec![("bold".into(), Val::Bool(true))]),
                "normal" | "lighter" => Ok(vec![("bold".into(), Val::Bool(false))]),
                _ => {
                    let n = w.parse::<f64>().map_err(|_| "a font weight is bold, normal or 100 to 900".to_string())?;
                    Ok(vec![("weight".into(), Val::Num(n))])
                }
            }
        }
        "font-family" => {
            // The first family; the theme's font stands behind it.
            let first = v.split(',').next().unwrap_or("").trim().trim_matches(|c| c == '"' || c == '\'').to_string();
            if first.is_empty() {
                return Err("a font family has a name".into());
            }
            Ok(vec![("font".into(), Val::Str(first))])
        }
        "letter-spacing" => {
            let t = v.trim();
            let n = if t == "normal" { Some(0.0) } else if let Some(em) = t.strip_suffix("em") { em.trim().parse::<f64>().ok().map(|e| e * 16.0) } else { length(t) };
            one("letterSpacing", n.map(Val::Num), "letter-spacing is in px, pt, rem or em")
        }
        "line-height" => {
            let t = v.trim();
            // A plain number or a percentage is a multiple of the size.
            let n = if let Some(p) = t.strip_suffix('%') { p.trim().parse::<f64>().ok().map(|p| p / 100.0) } else { t.parse::<f64>().ok() };
            one("lineHeight", n.map(Val::Num), "line-height here is a number (a multiple of the font size) or a percentage")
        }
        "text-align" => {
            let a = match v.trim() {
                "left" | "start" | "justify" => Some("start"),
                "center" => Some("center"),
                "right" | "end" => Some("end"),
                _ => None,
            };
            // A Text's `align`; align-items is a Row's or Column's.
            one("textAlign", a.map(|a| Val::Str(a.into())), "text-align is left, center or right")
        }
        "font-variant-numeric" => Ok(vec![("tabular".into(), Val::Bool(v.contains("tabular-nums")))]),
        "flex-grow" => one("grow", v.trim().parse::<f64>().ok().map(Val::Num), "flex-grow is a number"),
        "flex" => one("grow", words(v).first().and_then(|w| w.parse::<f64>().ok()).map(Val::Num), "flex here is a number (its grow)"),
        "justify-content" => one("justify", place(v, true).map(Val::Str), "justify is start, center, end, space-between, space-around or space-evenly"),
        "align-items" => one("align", place(v, false).map(Val::Str), "align is start, center, end or stretch"),
        "flex-wrap" => Ok(vec![("wrap".into(), Val::Bool(v.trim() == "wrap"))]),
        "grid-template-columns" => {
            let t = v.trim();
            let n = if let Some(r) = t.strip_prefix("repeat(") {
                r.split(',').next().and_then(|n| n.trim().parse::<f64>().ok())
            } else {
                Some(words(t).len() as f64)
            };
            one("columns", n.map(Val::Num), "columns are repeat(N, 1fr) or N sizes")
        }
        // What kind of view it is says these: a Row, a Column, a Grid, a Stack.
        "display" | "flex-direction" | "position" | "box-sizing" => Ok(vec![]),
        _ => Err("it isn't a view style yet".into()),
    }
}

// ---------- applying ----------

fn lit(v: &Val) -> Expr {
    let span = SourceSpan::new(0, 0);
    let l = match v {
        Val::Num(x) if x.fract() == 0.0 && x.abs() < 1e15 => Literal::Int(*x as i64),
        Val::Num(x) => Literal::Float(*x),
        Val::Str(s) => Literal::String(s.clone()),
        Val::Bool(b) => Literal::Bool(*b),
    };
    Expr::Literal(Node::new(l, span))
}

/// Put the style sheets into the program: each view's `class` becomes its
/// props (the ones written on the view win), and the sheets' roles join
/// the theme (the program's own `theme` wins).
pub fn apply(items: &mut Vec<Node<ast::Item>>, sheets: &[Sheet]) -> Result<(), CompileError> {
    for s in sheets {
        for w in &s.warnings {
            eprintln!("warning: {}: {}", s.file.display(), w);
        }
    }
    let mut errors = Vec::new();
    for item in items.iter_mut() {
        if let ast::Item::Component(c) = &mut item.value {
            if let Some(v) = &mut c.view {
                style_view(v, sheets, &mut errors);
            }
        }
    }
    if let Some(e) = errors.into_iter().next() {
        return Err(e);
    }
    for (name, which) in [("theme_light", false), ("theme_dark", true)] {
        let roles: Vec<(String, Val)> = sheets.iter().flat_map(|s| if which { s.dark.clone() } else { s.light.clone() }).collect();
        if roles.is_empty() {
            continue;
        }
        merge_theme(items, name, &roles);
    }
    Ok(())
}

fn merge_theme(items: &mut Vec<Node<ast::Item>>, name: &str, roles: &[(String, Val)]) {
    let span = SourceSpan::new(0, 0);
    for item in items.iter_mut() {
        if let ast::Item::Function(f) = &mut item.value {
            if f.name == name {
                if let Some(Node { value: Stmt::Return(Some(rec)), .. }) = f.body.statements.first_mut() {
                    if let Expr::Record(fields) = &mut rec.value {
                        for (k, v) in roles {
                            if !fields.iter().any(|(fk, _)| fk == k) {
                                fields.push((k.clone(), Node::new(lit(v), span.clone())));
                            }
                        }
                    }
                }
                return;
            }
        }
    }
    // No theme of its own: the sheets' roles are its theme. (Later roles
    // of the same name win, as in CSS.)
    let mut fields: Vec<(String, Node<Expr>)> = Vec::new();
    for (k, v) in roles {
        fields.retain(|(fk, _)| fk != k);
        fields.push((k.clone(), Node::new(lit(v), span.clone())));
    }
    let record = Node::new(Expr::Record(fields), span.clone());
    let f = ast::Function {
        name: name.to_string(),
        params: vec![],
        return_type: Some(ast::TypeExpr::Named("Any".into())),
        body: ast::Block { statements: vec![Node::new(Stmt::Return(Some(Box::new(record))), span.clone())] },
        is_async: false,
        is_private: true,
        is_lazy: false,
        is_getter: false,
        is_setter: false,
        schedule_expr: None,
        doc_comment: Some("The app's theme, from its style sheets.".into()),
        bc_reason: None,
        stub_envs: None,
        type_params: vec![],
        is_throws: false,
        platform: Default::default(),
        needs: vec![],
    };
    items.push(Node::new(ast::Item::Function(f), span));
}

/// Which props a built-in view takes (nil for a component of the program).
fn takes(view: &str) -> Option<Vec<&'static str>> {
    use crate::middle::type_checker::views::{COMMON, VIEWS};
    let spec = VIEWS.iter().find(|s| s.name == view)?;
    Some(spec.named.iter().map(|(n, _, _)| *n).chain(COMMON.iter().map(|(n, _, _)| *n)).collect())
}

fn style_view(v: &mut ViewNode, sheets: &[Sheet], errors: &mut Vec<CompileError>) {
    let at = v.args.iter().position(|a| a.name.as_deref() == Some("class"));
    let class_span = at.and_then(|i| v.args[i].span.clone());
    let classes: Vec<String> = match at.map(|i| v.args.remove(i)) {
        Some(ViewArg { value: Expr::Literal(l), span, .. }) => match &l.value {
            Literal::String(s) => s.split_whitespace().map(|s| s.to_string()).collect(),
            _ => {
                errors.push(err_at("a `class` is the names of styles, written out: `class=\"card wide\"`", span));
                vec![]
            }
        },
        Some(a) => {
            errors.push(err_at("a `class` is the names of styles, written out (`class=\"card wide\"`): to change a view's look as the program runs, give it the props themselves (`background={c}`)", a.span));
            vec![]
        }
        None => vec![],
    };
    let at_span = class_span.or_else(|| v.args.first().and_then(|a| a.span.clone()));
    if !classes.is_empty() && sheets.is_empty() {
        errors.push(err_at("`class` names a style from a style sheet, and this program imports none: add `import \"styles.css\"` (or .scss, .sass, .less)", at_span.clone()));
    }
    let allowed = takes(&v.name);
    if !classes.is_empty() && allowed.is_none() {
        errors.push(err_at(&format!("`class` goes on built-in views: give `{}` its look inside it, on its views", v.name), at_span.clone()));
    }
    for class in &classes {
        let known = sheets.iter().any(|s| s.rules.iter().any(|r| r.sel == Sel::Class(class.clone())));
        if !known && !sheets.is_empty() {
            let mut names: Vec<String> = sheets.iter().flat_map(|s| s.rules.iter()).filter_map(|r| if let Sel::Class(c) = &r.sel { Some(format!(".{}", c)) } else { None }).collect();
            names.sort();
            names.dedup();
            errors.push(err_at(&format!("there's no style `.{}` in the style sheets this program imports (they have: {})", class, if names.is_empty() { "none".to_string() } else { names.join(", ") }), at_span.clone()));
        }
    }
    if let Some(allowed) = allowed {
        // A view's own rules first, then its classes (as CSS weighs them),
        // each in the order of the sheets; what's written on the view wins.
        let mut props: Vec<(String, Val)> = Vec::new();
        for pass in [false, true] {
            for s in sheets {
                for r in &s.rules {
                    let hit = match &r.sel {
                        Sel::View(n) => !pass && *n == v.name,
                        Sel::Class(c) => pass && classes.contains(c),
                    };
                    if hit {
                        for (k, val) in &r.props {
                            props.retain(|(pk, _)| pk != k);
                            props.push((k.clone(), val.clone()));
                        }
                    }
                }
            }
        }
        let text = v.name == "Text";
        for (k, val) in props {
            // text-align places a Text's lines; align-items places a box's children.
            let k = match (k.as_str(), text) {
                ("textAlign", true) => "align".to_string(),
                ("textAlign", false) | ("align", true) => continue,
                _ => k,
            };
            if !allowed.contains(&k.as_str()) || v.args.iter().any(|a| a.name.as_deref() == Some(k.as_str())) {
                continue;
            }
            v.args.push(ViewArg { name: Some(k), value: lit(&val), binding: false, span: None });
        }
    }
    for child in v.children.iter_mut() {
        style_child(child, sheets, errors);
    }
}

fn style_child(c: &mut ViewChild, sheets: &[Sheet], errors: &mut Vec<CompileError>) {
    match c {
        ViewChild::View(v) => style_view(v, sheets, errors),
        ViewChild::If { then, els, .. } => {
            for x in then.iter_mut().chain(els.iter_mut()) {
                style_child(x, sheets, errors);
            }
        }
        ViewChild::For { body, .. } => {
            for x in body.iter_mut() {
                style_child(x, sheets, errors);
            }
        }
        ViewChild::Splice { .. } => {}
    }
}

fn err_at(msg: &str, span: Option<SourceSpan>) -> CompileError {
    let mut e = CompileError::new(msg.to_string());
    e.span = span;
    e
}

#[cfg(test)]
mod tests {
    use super::*;

    fn props_of(sheet: &Sheet, class: &str) -> Vec<(String, Val)> {
        sheet.rules.iter().filter(|r| r.sel == Sel::Class(class.into())).flat_map(|r| r.props.clone()).collect()
    }

    #[test]
    fn a_class_becomes_view_props() {
        let s = from_css(".card { padding: 16px; background: rgba(255, 255, 255, 0.5); border-radius: 0.5rem; border: 1px solid #e4e4e7; box-shadow: 0 2px 8px rgba(0,0,0,.1); transform: scale(2) }");
        assert_eq!(
            props_of(&s, "card"),
            vec![
                ("padding".into(), Val::Num(16.0)),
                ("background".into(), Val::Str("#ffffff/50".into())),
                ("radius".into(), Val::Num(8.0)),
                ("border".into(), Val::Str("1 #e4e4e7".into())),
                ("shadow".into(), Val::Str("0 2 8 #000000/10".into())),
            ]
        );
        assert!(s.warnings.iter().any(|w| w.contains("transform")), "{:?}", s.warnings);
    }

    #[test]
    fn padding_by_side_stays_by_side() {
        let s = from_css(".bar { padding: 8px 1rem }");
        assert_eq!(props_of(&s, "bar"), vec![("padding".into(), Val::Str("8 16".into()))]);
    }

    #[test]
    fn looks_become_view_props() {
        let s = from_css(".panel { background: linear-gradient(to right, #1f3a5f, rgba(61, 106, 158, 0.5) 80%); opacity: 60%; box-shadow: 0 8px 24px rgba(28, 25, 23, 0.13), 0 1px 2px #000 }\n.panel:hover { background: #efe7d6; color: var(--primary) }\n.panel:active { background: #e4d9c3; padding: 4px }");
        assert_eq!(
            props_of(&s, "panel"),
            vec![
                ("background".into(), Val::Str("gradient(90, #1f3a5f, #3d6a9e/50)".into())),
                ("opacity".into(), Val::Num(0.6)),
                ("shadow".into(), Val::Str("0 8 24 #1c1917/13".into())),
                ("hoverBackground".into(), Val::Str("#efe7d6".into())),
                ("hoverColor".into(), Val::Str("primary".into())),
                ("pressedBackground".into(), Val::Str("#e4d9c3".into())),
            ]
        );
        assert!(s.warnings.iter().any(|w| w.contains("padding")), "{:?}", s.warnings);
    }

    #[test]
    fn type_properties_become_a_texts_props() {
        let s = from_css(".title { font-family: 'Bricolage Grotesque', serif; font-weight: 650; letter-spacing: -0.02em; line-height: 1.2; text-align: center; font-variant-numeric: tabular-nums }");
        assert_eq!(
            props_of(&s, "title"),
            vec![
                ("font".into(), Val::Str("Bricolage Grotesque".into())),
                ("weight".into(), Val::Num(650.0)),
                ("letterSpacing".into(), Val::Num(-0.32)),
                ("lineHeight".into(), Val::Num(1.2)),
                ("textAlign".into(), Val::Str("center".into())),
                ("tabular".into(), Val::Bool(true)),
            ]
        );
    }

    #[test]
    fn root_variables_are_the_theme() {
        let s = from_css(":root { --primary: #1f3a5f; --on-primary: hsl(0, 0%, 100%); --radius: 6px } body { font-family: Georgia, serif } @media (prefers-color-scheme: dark) { :root { --primary: #8ab4f8 } } .x { color: var(--on-primary) }");
        assert_eq!(s.light, vec![("primary".into(), Val::Str("#1f3a5f".into())), ("onPrimary".into(), Val::Str("#ffffff".into())), ("radius".into(), Val::Num(6.0)), ("font".into(), Val::Str("Georgia".into()))]);
        assert_eq!(s.dark, vec![("primary".into(), Val::Str("#8ab4f8".into()))]);
        assert_eq!(props_of(&s, "x"), vec![("color".into(), Val::Str("onPrimary".into()))]);
    }

    #[test]
    fn scss_and_less_compile() {
        let scss = compile_to_css("$gap: 8px; .row { gap: $gap * 2; .inner { padding: $gap; } }", "scss", Path::new(".")).unwrap();
        let s = from_css(&scss);
        assert_eq!(props_of(&s, "row"), vec![("spacing".into(), Val::Num(16.0))]);
        // `.row .inner` picks views inside others: left out, with a warning.
        assert!(s.warnings.iter().any(|w| w.contains(".row .inner")));
        let less = compile_to_css("@brand: #ff6600;\n.rounded(@r: 4px) { border-radius: @r; }\n.base { color: @brand; }\n.button { .base; .rounded(10px); padding: (@r-base * 2); }\n@r-base: 6px;", "less", Path::new(".")).unwrap();
        let s = from_css(&less);
        assert_eq!(props_of(&s, "button"), vec![("color".into(), Val::Str("#ff6600".into())), ("radius".into(), Val::Num(10.0)), ("padding".into(), Val::Num(12.0))]);
        // `.base` is extended: its colour goes on .button too.
        assert!(s.rules.iter().any(|r| r.sel == Sel::Class("button".into()) && r.props.contains(&("color".into(), Val::Str("#ff6600".into())))), "{:?}", s.rules);
    }
}
