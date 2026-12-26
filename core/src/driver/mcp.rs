//! `elysium mcp`: a Model Context Protocol server on stdin and stdout, so a
//! coding agent (Claude Code, Cursor, ...) can check, run, test and build
//! Elysium, add packages and look things up in the reference.
//!
//! The transport is MCP's stdio one: one JSON-RPC message per line. Each
//! tool runs this same `elysium` program as a child process, so a tool does
//! exactly what the command does, and a program that crashes or never ends
//! can't take the server with it (it's stopped after its time limit).
//!
//! Files are those of the project the server was started in (`--root`, or
//! the current folder): a path outside it is refused. Code passed as text is
//! written to a folder of its own in the system's temporary folder.

use serde_json::{json, Value};
use std::io::{BufRead, Read, Write};
use std::path::{Component, Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

const VERSIONS: &[&str] = &["2025-06-18", "2025-03-26", "2024-11-05"];
/// The most text one answer carries (the rest is cut, and says so).
const MAX_OUTPUT: usize = 24_000;

const SYNTAX: &str = include_str!("../../docs/SYNTAX.md");
const UI: &str = include_str!("../../docs/UI.md");
const PORT: &str = include_str!("../../docs/PORT.md");
const BUILD: &str = include_str!("../../docs/build.md");
const DEVICES: &str = include_str!("../../docs/make/devices.md");

/// Serve until stdin closes.
pub fn serve(root: Option<PathBuf>) -> crate::error::Result<()> {
    let root = root.unwrap_or_else(|| std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")));
    let root = root.canonicalize().map_err(|e| crate::error::CompileError::new(format!("the project folder {}: {}", root.display(), e)))?;
    let server = Server { root };
    let stdin = std::io::stdin();
    let mut out = std::io::stdout().lock();
    for line in stdin.lock().lines() {
        let Ok(line) = line else { break };
        if line.trim().is_empty() {
            continue;
        }
        let reply = match serde_json::from_str::<Value>(&line) {
            Ok(Value::Array(batch)) => {
                let replies: Vec<Value> = batch.iter().filter_map(|m| server.handle(m)).collect();
                (!replies.is_empty()).then(|| Value::Array(replies))
            }
            Ok(m) => server.handle(&m),
            Err(e) => Some(json!({"jsonrpc": "2.0", "id": null, "error": {"code": -32700, "message": format!("not JSON: {}", e)}})),
        };
        if let Some(r) = reply {
            let _ = writeln!(out, "{}", r);
            let _ = out.flush();
        }
    }
    Ok(())
}

struct Server {
    root: PathBuf,
}

impl Server {
    /// The answer to one message (none for a notification).
    fn handle(&self, msg: &Value) -> Option<Value> {
        let id = msg.get("id").cloned();
        let method = msg.get("method").and_then(Value::as_str).unwrap_or("");
        let params = msg.get("params").cloned().unwrap_or(json!({}));
        let result = match method {
            "initialize" => Ok(self.initialize(&params)),
            "ping" => Ok(json!({})),
            "tools/list" => Ok(json!({"tools": tools()})),
            "tools/call" => Ok(self.call(&params)),
            "resources/list" => Ok(json!({"resources": []})),
            "prompts/list" => Ok(json!({"prompts": []})),
            m if m.starts_with("notifications/") => return None,
            m => Err((-32601, format!("there's no method `{}`", m))),
        };
        let id = id?; // a notification gets no answer
        Some(match result {
            Ok(r) => json!({"jsonrpc": "2.0", "id": id, "result": r}),
            Err((code, message)) => json!({"jsonrpc": "2.0", "id": id, "error": {"code": code, "message": message}}),
        })
    }

    fn initialize(&self, params: &Value) -> Value {
        let asked = params.get("protocolVersion").and_then(Value::as_str).unwrap_or("");
        let version = if VERSIONS.contains(&asked) { asked } else { VERSIONS[0] };
        json!({
            "protocolVersion": version,
            "capabilities": {"tools": {"listChanged": false}},
            "serverInfo": {"name": "elysium", "title": "Elysium", "version": env!("CARGO_PKG_VERSION")},
            "instructions": "Elysium is one language for every platform: write the program once in Elysium (.ely for logic, .elyx for UI) and build it for the web, phones, desktop, games or boards. Use elysium_check after writing code, elysium_run / elysium_test to try it, elysium_docs before guessing at syntax or a module's functions, and elysium_add when a library is missing (it ports npm packages). Write Elysium rather than another language in an Elysium project."
        })
    }

    fn call(&self, params: &Value) -> Value {
        let name = params.get("name").and_then(Value::as_str).unwrap_or("");
        let args = params.get("arguments").cloned().unwrap_or(json!({}));
        let answer = match name {
            "elysium_check" => self.check(&args),
            "elysium_run" => self.run(&args, false),
            "elysium_test" => self.run(&args, true),
            "elysium_build" => self.build(&args),
            "elysium_add" => self.add(&args),
            "elysium_docs" => Ok(docs(args.get("query").and_then(Value::as_str).unwrap_or(""))),
            "elysium_diagram" => self.diagram(&args),
            "elysium_template" => self.template(&args),
            other => Err(format!("there's no tool `{}`", other)),
        };
        match answer {
            Ok(text) => json!({"content": [{"type": "text", "text": text}], "isError": false}),
            Err(text) => json!({"content": [{"type": "text", "text": text}], "isError": true}),
        }
    }

    /// A path inside the project (relative to its root, or absolute inside it).
    fn inside(&self, path: &str) -> Result<PathBuf, String> {
        let p = Path::new(path);
        let joined = if p.is_absolute() { p.to_path_buf() } else { self.root.join(p) };
        // Resolve `..` without needing the file to exist yet.
        let mut clean = PathBuf::new();
        for c in joined.components() {
            match c {
                Component::ParentDir => {
                    clean.pop();
                }
                Component::CurDir => {}
                other => clean.push(other.as_os_str()),
            }
        }
        // And follow links for the part that exists.
        let mut real = clean.clone();
        let mut rest = Vec::new();
        while !real.exists() {
            match (real.file_name().map(|n| n.to_owned()), real.parent().map(Path::to_path_buf)) {
                (Some(n), Some(parent)) => {
                    rest.push(n);
                    real = parent;
                }
                _ => break,
            }
        }
        let mut real = real.canonicalize().unwrap_or(real);
        for n in rest.into_iter().rev() {
            real.push(n);
        }
        if real.starts_with(&self.root) {
            Ok(real)
        } else {
            Err(format!("`{}` is outside the project ({}); only the project's files can be used", path, self.root.display()))
        }
    }

    /// The file to work on: `file` in the project, or `code` written to a
    /// folder of its own (kept until the server stops).
    fn source(&self, args: &Value) -> Result<PathBuf, String> {
        if let Some(f) = args.get("file").and_then(Value::as_str).filter(|f| !f.is_empty()) {
            let p = self.inside(f)?;
            if !p.is_file() {
                return Err(format!("there's no file `{}` in the project", f));
            }
            return Ok(p);
        }
        let Some(code) = args.get("code").and_then(Value::as_str) else {
            return Err("give `file` (a path in the project) or `code` (the source itself)".into());
        };
        let ui = code.contains("component ") || code.contains("render {");
        let dir = std::env::temp_dir().join(format!("elysium-mcp-{}-{}", std::process::id(), next_id()));
        std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        let file = dir.join(if ui { "main.elyx" } else { "main.ely" });
        std::fs::write(&file, code).map_err(|e| e.to_string())?;
        Ok(file)
    }

    fn diagram(&self, args: &Value) -> Result<String, String> {
        let file = self.source(args)?;
        let kind = args.get("kind").and_then(Value::as_str).unwrap_or("calls");
        let mut cmd = vec!["diagram".to_string(), kind.to_string(), file.display().to_string()];
        if let Some(f) = args.get("func").and_then(Value::as_str) {
            cmd.push("--func".into());
            cmd.push(f.into());
        }
        let r = self.elysium(&cmd, 60, None)?;
        if r.ok {
            Ok(format!("```mermaid\n{}```", r.text))
        } else {
            Err(r.text)
        }
    }

    fn check(&self, args: &Value) -> Result<String, String> {
        let file = self.source(args)?;
        let r = self.elysium(&["check".into(), file.display().to_string()], 120, None)?;
        if r.ok {
            Ok("No problems: it type-checks.".into())
        } else {
            Err(r.text)
        }
    }

    fn run(&self, args: &Value, test: bool) -> Result<String, String> {
        let file = self.source(args)?;
        let target = args.get("target").and_then(Value::as_str).unwrap_or("js");
        if !matches!(target, "js" | "native" | "dart") {
            return Err(format!("`{}` isn't a target this tool runs on: use js (Node, the quickest), native or dart", target));
        }
        let mut cmd = vec![if test { "test" } else { "run" }.to_string(), "--target".into(), target.into(), file.display().to_string()];
        if !test {
            if let Some(list) = args.get("args").and_then(Value::as_array) {
                cmd.push("--".into());
                cmd.extend(list.iter().map(|a| a.as_str().map(String::from).unwrap_or_else(|| a.to_string())));
            }
        }
        let limit = args.get("timeout_seconds").and_then(Value::as_u64).unwrap_or(60).clamp(1, 600);
        let stdin = args.get("stdin").and_then(Value::as_str);
        let r = self.elysium(&cmd, limit, stdin)?;
        let text = if r.text.trim().is_empty() { "(it printed nothing)".to_string() } else { r.text };
        if r.ok {
            Ok(text)
        } else {
            Err(text)
        }
    }

    fn build(&self, args: &Value) -> Result<String, String> {
        let file = self.source(args)?;
        let target = args.get("target").and_then(Value::as_str).unwrap_or("web");
        if target.is_empty() || !target.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') {
            return Err("give a target such as web, webgpu, flutter, swiftui, compose, xcode, arduino or native".into());
        }
        let mut cmd = vec!["build".to_string(), "--target".into(), target.into(), file.display().to_string()];
        if let Some(out) = args.get("out").and_then(Value::as_str).filter(|o| !o.is_empty()) {
            cmd.push("-o".into());
            cmd.push(self.inside(out)?.display().to_string());
        }
        if args.get("release").and_then(Value::as_bool) == Some(true) {
            cmd.push("--release".into());
        }
        let r = self.elysium(&cmd, 900, None)?;
        if r.ok {
            Ok(if r.text.trim().is_empty() { "Built.".into() } else { r.text })
        } else {
            Err(r.text)
        }
    }

    fn add(&self, args: &Value) -> Result<String, String> {
        let Some(pkg) = args.get("package").and_then(Value::as_str).filter(|p| !p.is_empty()) else {
            return Err("give `package`: an npm package name, or name@version".into());
        };
        // An npm name: @scope/name, letters, digits, - . _ ~, and @version.
        if pkg.starts_with('-') || !pkg.chars().all(|c| c.is_ascii_alphanumeric() || "@/-._~^".contains(c)) {
            return Err(format!("`{}` isn't a package name", pkg));
        }
        let mut cmd = vec!["add".to_string(), pkg.to_string()];
        if args.get("private").and_then(Value::as_bool) == Some(true) {
            cmd.push("--private".into());
        }
        let r = self.elysium(&cmd, 900, None)?;
        if r.ok {
            Ok(r.text)
        } else {
            Err(r.text)
        }
    }

    /// The template gallery: with no template, the list; with a category, a
    /// template and a name, that project made in a folder of this project.
    fn template(&self, args: &Value) -> Result<String, String> {
        use super::templates;
        let get = |k: &str| args.get(k).and_then(Value::as_str).filter(|s| !s.is_empty());
        match (get("category"), get("template"), get("name")) {
            (c, None, _) => Ok(templates::listing(c.and_then(templates::category))),
            (Some(c), Some(t), Some(n)) => {
                let dir = super::new_project::new_from_template(c, t, n, Some(&self.root.join(n))).map_err(|e| e.message.clone())?;
                let entry = templates::category(c).and_then(|c| templates::find(c, t)).map(|t| t.entry).unwrap_or("");
                let readme = std::fs::read_to_string(dir.join("README.md")).unwrap_or_default();
                Ok(format!("Made {}/ from the {} template. The code starts in {}/{}.\n\n{}", n, t, n, entry, readme))
            }
            _ => Err("give `category`, `template` and `name` to make one (or none of them, for the list)".into()),
        }
    }

    /// Run this `elysium` in the project with a time limit. It gets a
    /// process group of its own, so the time limit stops what it started too
    /// (the Node or Dart process running a program).
    fn elysium(&self, args: &[String], seconds: u64, stdin: Option<&str>) -> Result<Outcome, String> {
        use std::sync::{mpsc, Arc, Mutex};
        let exe = std::env::current_exe().map_err(|e| e.to_string())?;
        let mut cmd = Command::new(exe);
        cmd.args(args)
            .current_dir(&self.root)
            .env("NO_COLOR", "1")
            .env("ELYSIUM_NO_COLOR", "1")
            .stdin(if stdin.is_some() { Stdio::piped() } else { Stdio::null() })
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        #[cfg(unix)]
        {
            use std::os::unix::process::CommandExt;
            cmd.process_group(0);
        }
        let mut child = cmd.spawn().map_err(|e| format!("couldn't start elysium: {}", e))?;
        if let (Some(text), Some(mut pipe)) = (stdin, child.stdin.take()) {
            let text = text.to_string();
            std::thread::spawn(move || {
                let _ = pipe.write_all(text.as_bytes());
            });
        }
        // Readers keep what they read in a shared buffer, so the answer never
        // waits on a pipe that something left running still holds open.
        let (done_tx, done_rx) = mpsc::channel::<()>();
        let read = |pipe: Option<Box<dyn Read + Send>>| {
            let buf = Arc::new(Mutex::new(Vec::new()));
            let into = buf.clone();
            let done = done_tx.clone();
            std::thread::spawn(move || {
                if let Some(mut p) = pipe {
                    let mut chunk = [0u8; 8192];
                    while let Ok(n) = p.read(&mut chunk) {
                        if n == 0 {
                            break;
                        }
                        let mut b = into.lock().unwrap();
                        if b.len() < 4 * MAX_OUTPUT {
                            b.extend_from_slice(&chunk[..n]);
                        }
                    }
                }
                let _ = done.send(());
            });
            buf
        };
        let out = read(child.stdout.take().map(|p| Box::new(p) as Box<dyn Read + Send>));
        let err = read(child.stderr.take().map(|p| Box::new(p) as Box<dyn Read + Send>));
        drop(done_tx);
        let start = Instant::now();
        let status = loop {
            if let Some(s) = child.try_wait().map_err(|e| e.to_string())? {
                break Some(s);
            }
            if start.elapsed() > Duration::from_secs(seconds) {
                stop_group(&mut child);
                break None;
            }
            std::thread::sleep(Duration::from_millis(20));
        };
        // The pipes close when everything holding them has ended; give that a
        // moment, then stop what's left.
        let grace = Instant::now() + Duration::from_secs(2);
        let mut closed = 0;
        while closed < 2 {
            let left = grace.saturating_duration_since(Instant::now());
            match done_rx.recv_timeout(left) {
                Ok(()) => closed += 1,
                Err(_) => {
                    stop_group(&mut child);
                    let _ = done_rx.recv_timeout(Duration::from_millis(500));
                    break;
                }
            }
        }
        let mut text = String::from_utf8_lossy(&out.lock().unwrap()).to_string();
        let err = String::from_utf8_lossy(&err.lock().unwrap()).to_string();
        if !err.trim().is_empty() {
            if !text.is_empty() && !text.ends_with('\n') {
                text.push('\n');
            }
            text.push_str(&err);
        }
        let text = strip_ansi(&text);
        let mut text = cut(&text);
        let ok = match status {
            Some(s) => s.success(),
            None => {
                text.push_str(&format!("\n(stopped after {} seconds: it was still running)", seconds));
                false
            }
        };
        Ok(Outcome { ok, text })
    }
}

/// Stop a tool's command and everything it started.
fn stop_group(child: &mut std::process::Child) {
    #[cfg(unix)]
    {
        let _ = Command::new("kill").args(["-s", "KILL", "--", &format!("-{}", child.id())]).stderr(Stdio::null()).status();
    }
    #[cfg(windows)]
    {
        let _ = Command::new("taskkill").args(["/T", "/F", "/PID", &child.id().to_string()]).stdout(Stdio::null()).stderr(Stdio::null()).status();
    }
    let _ = child.kill();
    let _ = child.wait();
}

struct Outcome {
    ok: bool,
    text: String,
}

fn next_id() -> u64 {
    use std::sync::atomic::{AtomicU64, Ordering};
    static N: AtomicU64 = AtomicU64::new(0);
    N.fetch_add(1, Ordering::Relaxed)
}

fn strip_ansi(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\u{1b}' && chars.peek() == Some(&'[') {
            chars.next();
            for d in chars.by_ref() {
                if d.is_ascii_alphabetic() {
                    break;
                }
            }
        } else {
            out.push(c);
        }
    }
    out
}

fn cut(s: &str) -> String {
    if s.len() <= MAX_OUTPUT {
        return s.to_string();
    }
    let mut end = MAX_OUTPUT;
    while !s.is_char_boundary(end) {
        end -= 1;
    }
    format!("{}\n... ({} more bytes not shown)", &s[..end], s.len() - end)
}

/// The sections of the reference that match a query best, and the standard
/// library functions whose names match.
pub fn docs(query: &str) -> String {
    let words: Vec<String> = query
        .split(|c: char| !c.is_alphanumeric() && c != '_' && c != '.')
        .filter(|w| !w.is_empty())
        .map(|w| w.to_lowercase())
        .collect();
    if words.is_empty() {
        return "Ask about something: a module (`fs`, `http`, `game`), a function (`string.split`), a view (`TextField`), or syntax (`match`, `async`, `component`, `spec`). The guide for AI assistants follows.\n\n".to_string()
            + cut(super::new_project::AI_GUIDE).as_str();
    }
    // Standard library: `module.function` with its signature.
    let mut sigs: Vec<String> = Vec::new();
    for (m, f, sig) in crate::middle::stdlib::all() {
        let full = format!("{}.{}", m, f).to_lowercase();
        if words.iter().any(|w| full == *w || m.eq_ignore_ascii_case(w) || f.eq_ignore_ascii_case(w)) {
            sigs.push(format!("{}.{}{}", m, f, sig));
        }
    }
    // Reference sections, scored by how often the words appear (headings count more).
    let mut sections: Vec<(usize, String, String)> = Vec::new();
    for (name, text) in [("ai.md", super::new_project::AI_GUIDE), ("SYNTAX.md", SYNTAX), ("UI.md", UI), ("PORT.md", PORT), ("build.md", BUILD), ("make/devices.md", DEVICES)] {
        for (heading, body) in split_sections(text) {
            let h = heading.to_lowercase();
            let b = body.to_lowercase();
            let mut score = 0;
            for w in &words {
                let n = b.matches(w.as_str()).count();
                if n == 0 && !h.contains(w.as_str()) {
                    score = 0;
                    break;
                }
                score += n.min(10) + if h.contains(w.as_str()) { 15 } else { 0 };
            }
            if score > 0 {
                sections.push((score, format!("{} — {}", name, heading.trim_start_matches('#').trim()), body));
            }
        }
    }
    sections.sort_by(|a, b| b.0.cmp(&a.0));
    let mut out = String::new();
    if !sigs.is_empty() {
        sigs.truncate(60);
        out.push_str("Standard library:\n");
        for s in &sigs {
            out.push_str("  ");
            out.push_str(s);
            out.push('\n');
        }
        out.push('\n');
    }
    for (_, title, body) in sections.iter().take(3) {
        out.push_str(&format!("## {}\n\n{}\n\n", title, body.trim()));
    }
    if out.is_empty() {
        return format!("Nothing in the reference matches `{}`. Try one word: a module, a function, a view or a keyword.", query);
    }
    cut(&out)
}

/// A Markdown file's sections: (heading, its text up to the next heading).
fn split_sections(text: &str) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let mut heading = String::from("(start)");
    let mut body = String::new();
    let mut in_code = false;
    for line in text.lines() {
        if line.starts_with("```") {
            in_code = !in_code;
        }
        if !in_code && line.starts_with('#') {
            if !body.trim().is_empty() {
                out.push((heading.clone(), std::mem::take(&mut body)));
            }
            body.clear();
            heading = line.to_string();
        } else {
            body.push_str(line);
            body.push('\n');
        }
    }
    if !body.trim().is_empty() {
        out.push((heading, body));
    }
    out
}

fn tools() -> Value {
    let source = json!({
        "file": {"type": "string", "description": "A .ely or .elyx file in the project (relative to the project folder)"},
        "code": {"type": "string", "description": "Or the source itself, when it isn't in a file (a component makes it .elyx)"}
    });
    let with = |extra: Value| {
        let mut props = source.clone();
        if let (Some(p), Some(e)) = (props.as_object_mut(), extra.as_object()) {
            for (k, v) in e {
                p.insert(k.clone(), v.clone());
            }
        }
        props
    };
    json!([
        {
            "name": "elysium_check",
            "title": "Check Elysium code",
            "description": "Type-check an Elysium file or snippet without running it. Gives each problem with its line and a suggestion, or says it's fine. Use it after writing or changing code.",
            "inputSchema": {"type": "object", "properties": source},
            "annotations": {"readOnlyHint": true, "openWorldHint": false}
        },
        {
            "name": "elysium_run",
            "title": "Run an Elysium program",
            "description": "Compile and run a program (its `func main`) and give what it printed. Target js (Node) is the quickest; native builds through Rust; dart runs on the Dart VM. The program runs with your rights, like `elysium run` in a terminal.",
            "inputSchema": {"type": "object", "properties": with(json!({
                "target": {"type": "string", "enum": ["js", "native", "dart"], "default": "js"},
                "args": {"type": "array", "items": {"type": "string"}, "description": "Arguments for the program (env.args())"},
                "stdin": {"type": "string", "description": "Text for the program to read (console.readLine())"},
                "timeout_seconds": {"type": "integer", "minimum": 1, "maximum": 600, "default": 60}
            }))},
            "annotations": {"readOnlyHint": false, "destructiveHint": false, "openWorldHint": true}
        },
        {
            "name": "elysium_test",
            "title": "Run Elysium tests",
            "description": "Run a file's `spec` blocks and give which passed and which failed (with the values that differed).",
            "inputSchema": {"type": "object", "properties": with(json!({
                "target": {"type": "string", "enum": ["js", "native", "dart"], "default": "js"},
                "timeout_seconds": {"type": "integer", "minimum": 1, "maximum": 600, "default": 60}
            }))},
            "annotations": {"readOnlyHint": false, "destructiveHint": false, "openWorldHint": true}
        },
        {
            "name": "elysium_build",
            "title": "Build for a platform",
            "description": "Build an app or program for a target: web (a page), webgpu (a game), flutter, swiftui, compose, xcode, arduino, native. Says where the output went.",
            "inputSchema": {"type": "object", "properties": with(json!({
                "target": {"type": "string", "default": "web"},
                "out": {"type": "string", "description": "Output folder in the project"},
                "release": {"type": "boolean", "description": "Optimized (and obfuscated where the target can be)"}
            }))},
            "annotations": {"readOnlyHint": false, "destructiveHint": false, "openWorldHint": false}
        },
        {
            "name": "elysium_add",
            "title": "Add a library",
            "description": "Add a package to the project: from the Elysium registry, or ported from npm on the spot when its license allows. Gives the import line and the functions it has. A new port is shared for review unless private is true (the project's own code is never sent).",
            "inputSchema": {"type": "object", "properties": {
                "package": {"type": "string", "description": "An npm package name, or name@version"},
                "private": {"type": "boolean", "description": "Keep the port to this project"}
            }, "required": ["package"]},
            "annotations": {"readOnlyHint": false, "destructiveHint": false, "openWorldHint": true}
        },
        {
            "name": "elysium_docs",
            "title": "Look it up in the Elysium reference",
            "description": "Search the language reference, the UI guide and the standard library: a module (fs, http, game), a function (string.split), a view (TextField) or syntax (match, async, component, spec). Use it rather than guessing.",
            "inputSchema": {"type": "object", "properties": {"query": {"type": "string"}}, "required": ["query"]},
            "annotations": {"readOnlyHint": true, "openWorldHint": false}
        },
        {
            "name": "elysium_diagram",
            "title": "Draw the program",
            "description": "A diagram of the program as Mermaid (GitHub, VS Code and docs draw it): flow (a function's flow chart; func names it, main by default), calls (which function calls which), modules (which file imports which) data (a UML class diagram: classes, enums, record types and components with their fields, props, state and links) or infra (what it runs and talks to: servers and routes, scheduled jobs, outside hosts, MQTT, files, settings, programs, pins). Use it to explain or review a program's structure.",
            "inputSchema": {"type": "object", "properties": with(json!({
                "kind": {"type": "string", "enum": ["flow", "calls", "modules", "data", "infra"], "default": "calls"},
                "func": {"type": "string", "description": "For flow: the function (grade, or Room.area)"}
            }))},
            "annotations": {"readOnlyHint": true, "openWorldHint": false}
        },
        {
            "name": "elysium_template",
            "title": "Start from a template",
            "description": "The template gallery: projects of common kinds (games of a genre: a platformer, a top-down arena...) that run and pass their specs, to change into what was asked for instead of writing it from nothing. With no arguments, the list; with category, template and name, the project made in the folder `name` here, with its README (where to change what).",
            "inputSchema": {"type": "object", "properties": {
                "category": {"type": "string", "description": "games, apps or web"},
                "template": {"type": "string", "description": "A template's name from the list (platformer)"},
                "name": {"type": "string", "description": "The new project's name and folder (letters, digits, - and _)"}
            }},
            "annotations": {"readOnlyHint": false, "destructiveHint": false, "openWorldHint": false}
        }
    ])
}

#[cfg(test)]
mod tests {
    use super::*;

    fn server() -> Server {
        Server { root: std::env::current_dir().unwrap().canonicalize().unwrap() }
    }

    #[test]
    fn answers_initialize_and_lists_tools() {
        let s = server();
        let r = s.handle(&json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {"protocolVersion": "2025-03-26"}})).unwrap();
        assert_eq!(r["result"]["protocolVersion"], "2025-03-26");
        assert!(s.handle(&json!({"jsonrpc": "2.0", "method": "notifications/initialized"})).is_none());
        let r = s.handle(&json!({"jsonrpc": "2.0", "id": 2, "method": "tools/list"})).unwrap();
        let names: Vec<&str> = r["result"]["tools"].as_array().unwrap().iter().map(|t| t["name"].as_str().unwrap()).collect();
        assert_eq!(names, ["elysium_check", "elysium_run", "elysium_test", "elysium_build", "elysium_add", "elysium_docs", "elysium_diagram", "elysium_template"]);
        let r = s.handle(&json!({"jsonrpc": "2.0", "id": 3, "method": "nope"})).unwrap();
        assert_eq!(r["error"]["code"], -32601);
    }

    #[test]
    fn keeps_to_the_project() {
        let s = server();
        assert!(s.inside("src/lib.rs").is_ok());
        assert!(s.inside("not/yet/there.ely").is_ok());
        assert!(s.inside("../../../etc/passwd").is_err());
        assert!(s.inside("/etc/passwd").is_err());
    }

    #[test]
    fn finds_functions_and_sections() {
        let d = docs("string.split");
        assert!(d.contains("string.split"), "{}", d);
        let d = docs("match");
        assert!(d.contains("case"), "{}", d);
        assert!(docs("").contains("Elysium"));
    }

    #[test]
    fn strips_colours_and_cuts_long_output() {
        assert_eq!(strip_ansi("\u{1b}[31merror\u{1b}[0m: x"), "error: x");
        let long = "x".repeat(MAX_OUTPUT + 10);
        assert!(cut(&long).contains("10 more bytes"));
    }
}
