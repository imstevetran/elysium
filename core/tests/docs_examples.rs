//! Every code block on the website that the playground runs
//! (assets/js/playground.js) compiles: what a reader runs works. A block
//! that isn't meant to run (a sketch of syntax, a wrong-way example) says
//! so with `<pre class="no-run">`, or ```` ```elysium no-run ```` in Markdown. The rules for which blocks are Elysium follow playground.js.

use std::path::{Path, PathBuf};

fn pages(dir: &Path, out: &mut Vec<PathBuf>) {
    for e in std::fs::read_dir(dir).unwrap().flatten() {
        let p = e.path();
        let name = e.file_name().to_string_lossy().to_string();
        if name.starts_with('.') || name.starts_with('_') || name == "compiler" {
            continue;
        }
        if p.is_dir() {
            pages(&p, out);
        } else if name.ends_with(".html") || name.ends_with(".md") {
            out.push(p);
        }
    }
}

fn unescape(s: &str) -> String {
    let mut out = String::new();
    let mut in_tag = false;
    for c in s.chars() {
        match c {
            '<' => in_tag = true,
            '>' if in_tag => in_tag = false,
            _ if !in_tag => out.push(c),
            _ => {}
        }
    }
    out.replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", "\"").replace("&#39;", "'").replace("&amp;", "&")
}

/// The code blocks of a page: (code, language, line in the page, runnable?).
fn blocks(path: &Path) -> Vec<(String, Option<String>, usize, bool)> {
    let text = std::fs::read_to_string(path).unwrap();
    let mut found = Vec::new();
    let line_of = |at: usize| text[..at].matches('\n').count() + 1;
    if path.extension().is_some_and(|e| e == "md") {
        let mut rest = 0;
        while let Some(start) = text[rest..].find("```") {
            let open = rest + start;
            let Some(nl) = text[open..].find('\n') else { break };
            let info = text[open + 3..open + nl].trim().to_string();
            let lang = info.split_whitespace().next().unwrap_or("").to_string();
            let body = open + nl + 1;
            let Some(close) = text[body..].find("```") else { break };
            let runnable = !info.split_whitespace().any(|w| w == "no-run");
            found.push((text[body..body + close].to_string(), (!lang.is_empty()).then_some(lang), line_of(open), runnable));
            rest = body + close + 3;
        }
    } else {
        let mut rest = 0;
        while let Some(start) = text[rest..].find("<pre") {
            let open = rest + start;
            let tag_end = open + text[open..].find('>').unwrap();
            let pre_tag = &text[open..tag_end];
            let Some(code_at) = text[tag_end..].find("<code") else { break };
            let code_open = tag_end + code_at;
            let code_tag_end = code_open + text[code_open..].find('>').unwrap();
            let code_tag = &text[code_open..code_tag_end];
            let Some(close) = text[code_tag_end..].find("</code>") else { break };
            let body = unescape(&text[code_tag_end + 1..code_tag_end + close]);
            let lang = code_tag.split("language-").nth(1).map(|l| l.split(|c: char| !c.is_alphanumeric() && c != '-').next().unwrap_or("").to_string());
            // Only a <pre> right around the <code> (no other element between).
            let direct = text[tag_end + 1..code_open].trim().is_empty();
            found.push((body, lang, line_of(open), direct && !pre_tag.contains("no-run")));
            rest = code_tag_end + close;
        }
    }
    found
}

const SHELL: &[&str] = &[
    "$ ", "npm ", "npx ", "cargo ", "elysium ", "cd ", "git ", "brew ", "curl ", "sudo ", "rustup ", "flutter ", "xcrun ", "adb ", "ELYSIUM_", "export ", "set ", "pip ",
    "node ", "python",
];
const STARTS: &[&str] = &["func", "component", "let", "var", "class", "enum", "interface", "spec", "import", "struct", "actual", "expect", "///"];

fn is_markup(text: &str) -> bool {
    let t = text.trim();
    let mut c = t.chars();
    c.next() == Some('<') && c.next().is_some_and(|c| c.is_ascii_uppercase()) && !t.contains("component ")
}

/// Is the block Elysium (as playground.js decides)?
fn is_elysium(code: &str, lang: &Option<String>) -> bool {
    if let Some(l) = lang {
        return matches!(l.as_str(), "elysium" | "ely" | "elyx");
    }
    let text = code.trim();
    if text.is_empty() || text.starts_with('{') || text.starts_with("<!") || text.starts_with('[') {
        return false;
    }
    if is_markup(text) {
        return true;
    }
    let first = text.lines().find(|l| !l.trim().is_empty() && !l.trim().starts_with("//")).unwrap_or("").trim();
    if SHELL.iter().any(|s| first.starts_with(s)) || first.starts_with('#') {
        return false;
    }
    text.lines().any(|l| {
        let l = l.trim_start();
        STARTS.iter().any(|s| l.starts_with(s) && l[s.len()..].chars().next().is_none_or(|c| !c.is_alphanumeric() && c != '_'))
    })
}

fn wrap(code: &str) -> String {
    if is_markup(code) {
        format!("component Example {{ render {{ {}\n}} }}\n", code.trim_start())
    } else {
        code.to_string()
    }
}

fn kind_of(code: &str) -> elysium::driver::Playground {
    use elysium::driver::Playground;
    let has = |w: &str| code.contains(w);
    if is_markup(code) || code.lines().any(|l| l.trim_start().starts_with("component ")) || has("game.run(") {
        Playground::Page
    } else if has("func main(") {
        Playground::Program
    } else if has("spec \"") {
        Playground::Tests
    } else {
        Playground::Program
    }
}

#[test]
fn every_runnable_example_on_the_website_compiles() {
    let docs = Path::new(env!("CARGO_MANIFEST_DIR")).join("docs");
    let mut files = Vec::new();
    pages(&docs, &mut files);
    files.sort();
    let mut failed = Vec::new();
    let mut count = 0;
    for f in &files {
        for (code, lang, line, runnable) in blocks(f) {
            if !runnable || !is_elysium(&code, &lang) {
                continue;
            }
            count += 1;
            if let Err(e) = elysium::driver::js_of_source(&wrap(&code), kind_of(&code)) {
                failed.push(format!("{}:{}: {}", f.strip_prefix(&docs).unwrap().display(), line, e.message.lines().next().unwrap_or("")));
            }
        }
    }
    assert!(count > 100, "only {} examples found", count);
    assert!(failed.is_empty(), "{} of {} examples on the website don't compile:\n{}", failed.len(), count, failed.join("\n"));
}

/// What the playground compiles runs, standard modules written in Elysium
/// included (their calls are linked as in a file, not left as `input.bind`).
#[test]
fn a_playground_program_runs() {
    let source = "func main() {\n    let a: Int? = nil\n    let b: Int? = 2\n    print(a ?? b)\n    input.bind(\"jump\", [\"Space\"])\n    print(input.bindings())\n}\n";
    let js = elysium::driver::js_of_source(source, elysium::driver::Playground::Program).expect("compiles");
    let dir = std::env::temp_dir().join(format!("ely_playground_{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("main.js");
    std::fs::write(&file, js).unwrap();
    let Ok(run) = std::process::Command::new("node").arg(&file).output() else {
        eprintln!("node isn't installed: skipped");
        return;
    };
    let _ = std::fs::remove_dir_all(&dir);
    let out = String::from_utf8_lossy(&run.stdout);
    assert_eq!(out, "2\n{\"jump\": [\"Space\"]}\n", "{}", String::from_utf8_lossy(&run.stderr));
}
