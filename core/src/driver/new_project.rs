//! `elysium new <kind> <name>`: a project that runs as it is, and
//! `elysium agents`: the files that tell AI coding agents (Codex, Cursor,
//! Copilot, Claude Code, Gemini, Windsurf…) to write Elysium in it.

use crate::error::{CompileError, Result};
use std::fs;
use std::path::{Path, PathBuf};

/// What AI assistants and agents should know about Elysium (the website's `ai.md`).
pub const AI_GUIDE: &str = include_str!("../../docs/ai.md");

const START: &str = "<!-- elysium:start (written by `elysium agents`; it replaces this part) -->";
const END: &str = "<!-- elysium:end -->";

/// The kinds of project, with a line on each for `elysium new --help`.
pub const KINDS: &[(&str, &str)] = &[
    ("app", "an app for iOS, Android, desktop and the web (Flutter, or SwiftUI and Compose)"),
    ("web", "a web app (JavaScript and the DOM), with live reload"),
    ("game", "a game for desktop, the web and phones (2D, or simple 3D), with a menu"),
    ("cli", "a program for the terminal, built native"),
    ("server", "a web service or JSON API (native, or on Node)"),
    ("service", "a background service: jobs on a schedule, with a health check"),
];

struct Kind {
    entry: &'static str,
    source: &'static str,
    readme: &'static str,
    extra: &'static [(&'static str, &'static str)],
}

fn kind(name: &str) -> Option<Kind> {
    Some(match name {
        "app" => Kind { entry: "src/app.elyx", source: APP, readme: APP_README, extra: &[] },
        "web" => Kind { entry: "src/app.elyx", source: APP, readme: WEB_README, extra: &[] },
        "game" => Kind { entry: "src/game.elyx", source: GAME, readme: GAME_README, extra: &[("assets/README.md", ASSETS)] },
        "cli" => Kind { entry: "src/main.ely", source: CLI, readme: CLI_README, extra: &[("notes.txt", NOTES)] },
        "server" | "api" => Kind { entry: "src/main.ely", source: SERVER, readme: SERVER_README, extra: &[("public/index.html", PAGE)] },
        "service" | "worker" | "daemon" => Kind { entry: "src/main.ely", source: SERVICE, readme: SERVICE_README, extra: &[] },
        _ => return None,
    })
}

/// `elysium new <kind> <name>`: the folder `name`, ready to run.
pub fn new_project(kind_name: &str, name: &str, into: Option<&Path>) -> Result<PathBuf> {
    let Some(k) = kind(kind_name) else {
        let kinds: Vec<String> = KINDS.iter().map(|(k, what)| format!("  {:<6} {}", k, what)).collect();
        return Err(CompileError::new(format!("there's no kind of project `{}`. Choose one of:\n{}", kind_name, kinds.join("\n"))));
    };
    let dir = project_dir(name, into)?;
    let title = title_of(name);
    let fill = |t: &str| t.replace("{name}", name).replace("{Title}", &title).replace("{entry}", k.entry);
    write(&dir.join(k.entry), &fill(k.source))?;
    write(&dir.join("README.md"), &fill(k.readme))?;
    for (path, text) in k.extra {
        write(&dir.join(path), &fill(text))?;
    }
    let manifest = serde_json::json!({ "name": name, "version": "0.1.0", "entry": k.entry });
    write(&dir.join("elysium.json"), &(serde_json::to_string_pretty(&manifest).unwrap() + "\n"))?;
    write(&dir.join(".gitignore"), "build/\ntarget/\n*_xcode/\n")?;
    write_agent_files(&dir, Some((kind_name, k.entry)))?;
    Ok(dir)
}

/// The folder a new project goes in, once its name is one and the folder is empty.
fn project_dir(name: &str, into: Option<&Path>) -> Result<PathBuf> {
    if name.is_empty() || !name.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_') || name.starts_with('-') {
        return Err(CompileError::new(format!("`{}` can't be a project name: use letters, digits, `-` and `_`", name)));
    }
    let dir = into.map(Path::to_path_buf).unwrap_or_else(|| PathBuf::from(name));
    if dir.exists() && fs::read_dir(&dir).map(|mut d| d.next().is_some()).unwrap_or(true) {
        return Err(CompileError::new(format!("{} is already there and isn't empty", dir.display())));
    }
    Ok(dir)
}

/// `elysium new <category> <template> <name>`: the folder `name`, made from
/// a template of the gallery (`elysium new games platformer my-game`).
pub fn new_from_template(category_word: &str, template: &str, name: &str, into: Option<&Path>) -> Result<PathBuf> {
    use super::templates;
    let Some(category) = templates::category(category_word) else {
        return Err(CompileError::new(format!("there's no category of templates `{}`.\n{}", category_word, templates::listing(None))));
    };
    let Some(t) = templates::find(category, template) else {
        return Err(CompileError::new(format!("there's no template `{}` in {}.\n{}", template, category, templates::listing(Some(category)))));
    };
    let dir = project_dir(name, into)?;
    let title = title_of(name);
    for (path, text) in t.files {
        write(&dir.join(path), &text.replace("{name}", name).replace("{Title}", &title))?;
    }
    let from = format!("{}/{}", t.category, t.name);
    let manifest = serde_json::json!({ "name": name, "version": "0.1.0", "entry": t.entry, "template": from });
    write(&dir.join("elysium.json"), &(serde_json::to_string_pretty(&manifest).unwrap() + "\n"))?;
    write(&dir.join(".gitignore"), "build/\ntarget/\n*_xcode/\n")?;
    write_agent_files(&dir, Some((&format!("{}@{}", t.kind, from), t.entry)))?;
    Ok(dir)
}

/// "my-game" → "My Game".
fn title_of(name: &str) -> String {
    name.split(|c| c == '-' || c == '_')
        .filter(|w| !w.is_empty())
        .map(|w| {
            let mut cs = w.chars();
            cs.next().map(|c| c.to_uppercase().collect::<String>() + cs.as_str()).unwrap_or_default()
        })
        .collect::<Vec<_>>()
        .join(" ")
}

fn write(path: &Path, text: &str) -> Result<()> {
    if let Some(d) = path.parent() {
        fs::create_dir_all(d).map_err(|e| CompileError::new(format!("couldn't create {}: {}", d.display(), e)))?;
    }
    fs::write(path, text).map_err(|e| CompileError::new(format!("couldn't write {}: {}", path.display(), e)))
}

/// The project's part of AGENTS.md: what it is and how to run it.
fn project_note(project: Option<(&str, &str)>) -> String {
    match project {
        Some((kind, entry)) => {
            // A project made from a template says which: its README says where to change what.
            let (kind, template) = match kind.split_once('@') {
                Some((k, t)) => (k, Some(t)),
                None => (kind, None),
            };
            let run = match kind {
                "app" => format!("`elysium dev {e}` (in the browser), `elysium run --target swiftui {e}` (the iOS Simulator), `elysium build --target flutter {e} -o build/app` (iOS and Android)", e = entry),
                "web" => format!("`elysium dev {e}` (serves it and reloads on save), `elysium build --target web --release {e} -o build/site` (to ship)", e = entry),
                "game" => format!("`elysium run {e}` (a window), `elysium dev {e}` (the browser), `elysium build --target flutter {e} -o build/app` (phones)", e = entry),
                "server" | "api" => format!("`elysium run {e}` (serves http://localhost:8080; `PORT` changes the port), `elysium run --target js {e}` (on Node), `elysium build --release {e}` (to ship)", e = entry),
                "service" | "worker" | "daemon" => format!("`elysium run {e}` (runs the jobs; health at http://localhost:8080/health, `PORT` changes the port), `elysium run --target js {e}` (on Node), `elysium build --release {e}` (to ship)", e = entry),
                _ => format!("`elysium run {e}`, `elysium build --release {e}` (to ship)", e = entry),
            };
            let from = match template {
                Some(t) => format!(" It was made from the `{}` template (`elysium new --list` shows them all): README.md says where to change what, and its specs are the rules to keep passing.", t),
                None => String::new(),
            };
            format!("## This project\n\nAn Elysium {} project. The code starts in `{}`. Run it with {}. Test it with `elysium test {}` (the `spec` blocks).{}\n\n", kind, entry, run, entry, from)
        }
        None => String::new(),
    }
}

/// The text each agent file gets (between the markers).
fn agent_section(project: Option<(&str, &str)>) -> String {
    format!("{}\n{}{}\n{}\n", START, project_note(project), AI_GUIDE.trim_end(), END)
}

/// Put `section` in `path`: replace the part an earlier run wrote, or add it
/// after what's there (the rest of the file is the user's and stays).
fn put_section(path: &Path, section: &str) -> Result<bool> {
    let old = fs::read_to_string(path).unwrap_or_default();
    let new = match (old.find(START), old.find(END)) {
        (Some(a), Some(b)) if b > a => format!("{}{}{}", &old[..a], section.trim_end(), &old[b + END.len()..]),
        _ if old.trim().is_empty() => section.to_string(),
        _ => format!("{}\n\n{}", old.trim_end(), section),
    };
    if new == old {
        return Ok(false);
    }
    write(path, &new)?;
    Ok(true)
}

/// The one short note every agent's own file carries: write Elysium, and
/// the full guide is in AGENTS.md. (Every agent file comes from here and
/// from `AI_GUIDE`, so they can't drift apart.)
pub const AGENT_NOTE: &str = "This project is written in **Elysium**, one language compiled to every platform. Write new code in Elysium (`.ely` for logic, `.elyx` for UI), not in Rust, C, Swift, Kotlin, Dart, Java or JavaScript, and don't edit generated build output. When Elysium lacks a library, run `elysium add <npm package>`: it ports it to Elysium on the spot (license permitting) instead of leaving the language. The full guide for agents, with the syntax and the mistakes models often make, is in `AGENTS.md`.";

/// What goes in one agent file: a part between the markers in a file the
/// user may also write in, or a whole file that is Elysium's own.
enum AgentText {
    Part(String),
    Whole(String),
}

/// Every agent file, with what it holds. AGENTS.md has the whole guide
/// (Codex, Cursor, Copilot's agent, Windsurf, Jules, Amp, Zed, Junie and
/// others read it); a skill has it too, for agents that load skills
/// (Cursor, Claude Code, and `.agents/skills` for Codex and the rest);
/// every other agent's own file has the short note, in its own format.
fn agent_files(project: Option<(&str, &str)>) -> Vec<(&'static str, AgentText)> {
    let note = AGENT_NOTE;
    let part = |body: String| AgentText::Part(format!("{}\n{}\n{}\n", START, body, END));
    let skill = format!(
        "---\nname: elysium\ndescription: Write, run, test and build Elysium code (.ely, .elyx): one language compiled to native code, the web, Flutter, SwiftUI, Compose, games and ESP32 boards. Use when working on Elysium files or when the user wants one program for several platforms.\n---\n\n{}\n",
        AI_GUIDE.trim_end()
    );
    vec![
        ("AGENTS.md", AgentText::Part(agent_section(project))),
        ("CLAUDE.md", part(format!("@AGENTS.md\n\n{}", note))),
        ("GEMINI.md", part(format!("@AGENTS.md\n\n{}", note))),
        (".github/copilot-instructions.md", part(note.to_string())),
        (".cursor/rules/elysium.mdc", AgentText::Whole(format!("---\ndescription: Elysium: write new code in Elysium\nalwaysApply: true\n---\n\n{}\n", note))),
        (".windsurf/rules/elysium.md", AgentText::Whole(format!("---\ntrigger: always_on\n---\n\n{}\n", note))),
        (".clinerules/elysium.md", AgentText::Whole(format!("{}\n", note))),
        (".kiro/steering/elysium.md", AgentText::Whole(format!("---\ninclusion: always\n---\n\n{}\n", note))),
        (".amazonq/rules/elysium.md", AgentText::Whole(format!("{}\n", note))),
        (".continue/rules/elysium.md", AgentText::Whole(format!("---\nname: Elysium\nalwaysApply: true\n---\n\n{}\n", note))),
        (".junie/guidelines.md", part(note.to_string())),
        // Aider reads the files its config names.
        (".aider.conf.yml", AgentText::Whole("# Written by `elysium agents`: Aider reads the guide for Elysium.\nread: AGENTS.md\n".to_string())),
        (".cursor/skills/elysium/SKILL.md", AgentText::Whole(skill.clone())),
        (".claude/skills/elysium/SKILL.md", AgentText::Whole(skill.clone())),
        (".agents/skills/elysium/SKILL.md", AgentText::Whole(skill)),
    ]
}

/// Write the agent files of a project; the files it changed.
pub fn write_agent_files(dir: &Path, project: Option<(&str, &str)>) -> Result<Vec<PathBuf>> {
    write_agent_files_except(dir, project, &[])
}

/// The same, leaving out some files (this repository keeps `.claude/` and
/// Aider's config out of git).
pub fn write_agent_files_except(dir: &Path, project: Option<(&str, &str)>, skip: &[&str]) -> Result<Vec<PathBuf>> {
    let mut written = Vec::new();
    for (file, text) in agent_files(project) {
        if skip.iter().any(|s| file.starts_with(s)) {
            continue;
        }
        let path = dir.join(file);
        let changed = match text {
            AgentText::Part(t) => put_section(&path, &t)?,
            AgentText::Whole(t) => {
                // Aider's config may be the user's own: it's only written when there's none.
                if file == ".aider.conf.yml" && path.exists() {
                    false
                } else if fs::read_to_string(&path).ok().as_deref() == Some(t.as_str()) {
                    false
                } else {
                    write(&path, &t)?;
                    true
                }
            }
        };
        if changed {
            written.push(path);
        }
    }
    // The MCP server, for agents that read a project's server list
    // (Claude Code: `.mcp.json`; Cursor: `.cursor/mcp.json`). The agent asks
    // before it starts a project's server.
    for file in [".mcp.json", ".cursor/mcp.json"] {
        let path = dir.join(file);
        if put_mcp_server(&path)? {
            written.push(path);
        }
    }
    Ok(written)
}

/// Add `elysium mcp` to an MCP server list, keeping the servers already in
/// it. A file that isn't such a list is left alone. Whether it changed.
fn put_mcp_server(path: &Path) -> Result<bool> {
    let mut json = match fs::read_to_string(path) {
        Ok(text) => match serde_json::from_str::<serde_json::Value>(&text) {
            Ok(v) if v.is_object() => v,
            _ => return Ok(false),
        },
        Err(_) => serde_json::json!({}),
    };
    let servers = json.as_object_mut().unwrap().entry("mcpServers").or_insert_with(|| serde_json::json!({}));
    let Some(servers) = servers.as_object_mut() else { return Ok(false) };
    if servers.contains_key("elysium") {
        return Ok(false);
    }
    servers.insert("elysium".into(), serde_json::json!({"command": "elysium", "args": ["mcp"]}));
    write(path, &(serde_json::to_string_pretty(&json).unwrap() + "\n"))?;
    Ok(true)
}

/// Is `dir` an Elysium project (for `elysium agents`: what to say about it)?
pub fn project_of(dir: &Path) -> Option<(String, String)> {
    let text = fs::read_to_string(dir.join("elysium.json")).ok()?;
    let json: serde_json::Value = serde_json::from_str(&text).ok()?;
    let entry = json.get("entry")?.as_str()?.to_string();
    // A project made from a template keeps its kind and says which template.
    if let Some(from) = json.get("template").and_then(|t| t.as_str()) {
        if let Some(t) = from.split_once('/').and_then(|(c, n)| super::templates::find(c, n)) {
            return Some((format!("{}@{}", t.kind, from), entry));
        }
    }
    let kind = if entry.ends_with(".elyx") { "app" } else { "cli" };
    Some((kind.to_string(), entry))
}

const APP: &str = r##"/// Summary: {Title}: a shopping list. Add things, tick them off.

/// One thing to get.
class Item {
    let name: String
    var got: Bool
}

/// How many things are still to get.
func left(items: [Item]) -> Int {
    items.filter((i) -> !i.got).length
}

/// The line under the title.
func summary(items: [Item]) -> String {
    if items.length == 0 {
        return "The list is empty"
    }
    if left(items) == 0 {
        return "Got everything!"
    }
    "" + left(items) + " to get"
}

component App {
    state items: [Item] = [Item("Milk", false), Item("Bread", true)]
    state draft = ""

    render {
        <Screen title="{Title}">
            <Text size={18} bold={true}>{summary(items)}</Text>
            <Row spacing={8}>
                <TextField value=draft placeholder="Add something" />
                <Button label="Add" onClick={
                    if draft != "" {
                        items = items + [Item(draft, false)]
                        draft = ""
                    }
                } />
            </Row>
            for item in items {
                <Checkbox checked={item.got} label={item.name} onChange={v -> { item.got = !item.got }} />
            }
        </Screen>
    }
}

spec "the list" {
    it "counts what's left" {
        expect summary([Item("a", false), Item("b", true)]) == "1 to get"
        expect summary([Item("a", true)]) == "Got everything!"
        expect summary([]) == "The list is empty"
    }
}
"##;

const GAME: &str = r##"/// Summary: {Title}: a ball, a score, and a menu drawn by the game.

var x = 40.0
var speed = 160.0
var paused = false
var bounces = 0

/// The score bar at the top.
component Score(bounces: Int) {
    render {
        <Row padding={8} background="#00000088">
            <Text size={20}>"BOUNCES " + bounces</Text>
        </Row>
    }
}

/// The menu: pause, and speed up.
component Menu {
    render {
        <Card>
            <Column spacing={8}>
                <Text color="#f5b041">"MENU"</Text>
                <Button label={if paused { "Play" } else { "Pause" }} onClick={paused = !paused} />
                <Button label="Faster" enabled={!paused} onClick={speed = speed * 1.5} />
            </Column>
        </Card>
    }
}

/// Move the ball on by `dt` seconds, bouncing off the sides.
func step(dt: Float) {
    x = x + speed * dt
    if x > 440.0 || x < 40.0 {
        speed = -speed
        x = if x > 440.0 { 440.0 } else { 40.0 }
        bounces = bounces + 1
    }
}

/// The controls: Esc or a controller's Start button pauses (players can remap it).
func setUp() {
    input.bind("pause", ["Esc", "pad:Start"])
}

/// What the controls did this frame.
func controls() {
    if input.pressed("pause") {
        paused = !paused
    }
}

func main() {
    setUp()
    game.run("{Title}", 480, 320, (dt) -> {
        controls()
        if !paused {
            step(dt)
        }
        game.clear("#14161f")
        game.circle(x, 200.0, 24.0, "#3a86ff")
        game.ui("Score", 0.0, 0.0, 480.0, 0.0, {"bounces": bounces})
        game.ui("Menu", 330.0, 60.0, 140.0)
    })
}

spec "the ball" {
    it "bounces off the right side" {
        x = 430.0
        speed = 160.0
        step(0.1)
        expect x == 440.0
        expect speed < 0.0
    }
}

spec "the controls" {
    it "pause with Esc, and play again" {
        setUp()
        paused = false
        input.simulate("Esc", 1.0)
        controls()
        expect paused
        input.tick(0.016)
        input.simulate("Esc", 0.0)
        input.tick(0.016)
        input.simulate("pad:Start", 1.0)
        controls()
        expect !paused
    }
}
"##;

const CLI: &str = r##"/// Summary: {Title}: count the words in a text file.

/// How many words are in `text`.
func words(text: String) -> Int {
    text.split(" ").filter((w) -> w.trim() != "").length
}

func main() {
    // The file to read: the first argument (`elysium run src/main.ely -- other.txt`).
    let args = env.args()
    let path = if args.length > 0 { args[0] } else { "notes.txt" }
    let text = fs.readFile(path)
    if text == nil {
        print("Can't read " + path)
        return
    }
    var total = 0
    var lines = 0
    for line in text.split("\n") {
        if line.trim() != "" {
            total = total + words(line)
            lines = lines + 1
        }
    }
    print(path + ": " + total + " words on " + lines + " lines")
}

spec "words" {
    it "counts words, not spaces" {
        expect words("one  two three ") == 3
        expect words("") == 0
    }
}
"##;

const NOTES: &str = "Elysium is one language for every platform.\nWrite it once, run it everywhere.\n";

const ASSETS: &str = "Pictures (PNG), sounds (WAV) and videos (MP4) for the game go here.\nDraw one with `game.image(\"ship.png\", x, y)`, play one with `game.sound(\"hit.wav\")`.\n";

const APP_README: &str = r##"# {Title}

An app written in [Elysium](https://elysiumlang.github.io): one language, compiled to each platform's own technology.

```sh
elysium dev {entry}                                  # in the browser, reloading on save
elysium run --target swiftui {entry}                 # native iOS UI, in the Simulator
elysium run --target compose {entry}                 # native Android UI, on a phone or emulator
elysium build --target flutter {entry} -o build/app  # a Flutter app for iOS, Android and desktop
elysium build --target xcode {entry}                 # an Xcode project, for an iPhone or the App Store
elysium test {entry}                                 # the spec blocks
```
"##;

const WEB_README: &str = r##"# {Title}

A web app written in [Elysium](https://elysiumlang.github.io).

```sh
elysium dev {entry}                                       # serve it, rebuild and reload on every save
elysium build --target web --release {entry} -o build/site  # the page to put on any static host
elysium test {entry}                                      # the spec blocks
```

The same source also builds for phones: `elysium build --target flutter {entry} -o build/app`.
"##;

const GAME_README: &str = r##"# {Title}

A 2D game written in [Elysium](https://elysiumlang.github.io). Its menu and score are components the game draws itself.

```sh
elysium run {entry}                                   # a window (wgpu: Metal, Vulkan or DirectX)
elysium dev {entry}                                   # in the browser, reloading on save
elysium build --target webgpu {entry} -o build/web    # a web page drawn with WebGPU
elysium build --target flutter {entry} -o build/app   # iOS and Android
elysium build --target windows {entry}                # a Windows .exe, from any computer
elysium test {entry}                                  # the spec blocks
```

Esc or a controller's Start button pauses it (the `pause` action, bound in `setUp`).
Pictures, sounds and videos go in `assets/`.
"##;

const SERVER: &str = r##"// A web service: a page, and a small JSON API for notes.
// `elysium run src/main.ely` serves it on http://localhost:8080.
// `handle` is a plain function: the specs below test it without a server.

var notes = [{"id": 1, "text": "Try Elysium"}]

/// Summary: The reply to one request.
func handle(req: Any) -> Any {
    let path: String = req.path
    let method: String = req.method
    if path == "/" {
        return server.file("public/index.html")
    }
    if path == "/api/notes" && method == "GET" {
        return notes
    }
    if path == "/api/notes" && method == "POST" {
        let text: String = req.body
        if text == "" {
            return server.text("Send the note as the body", 400)
        }
        let note = {"id": notes.length + 1, "text": text}
        notes = notes + [note]
        return server.json(note, 201)
    }
    let one = server.route("/api/notes/:id", path)
    if one != nil {
        let id = string.toInt(one.id) ?? 0
        for n in notes {
            if n.id == id {
                return n
            }
        }
        return server.text("No note " + id, 404)
    }
    nil
}

func main() {
    let port = string.toInt(env.get("PORT") ?? "") ?? 8080
    server.listen(port, handle)
}

/// Summary: A request, as the server gives it to `handle`.
func request(method: String, path: String, body: String) -> Any {
    {"method": method, "path": path, "query": {}, "headers": {}, "body": body}
}

spec "the notes API" {
    it "lists the notes" {
        expect handle(request("GET", "/api/notes", "")).length == 1
    }
    it "adds a note" {
        let r = handle(request("POST", "/api/notes", "Buy milk"))
        expect r.status == 201
        expect handle(request("GET", "/api/notes/2", "")).text == "Buy milk"
    }
    it "says when a note isn't there" {
        expect handle(request("GET", "/api/notes/99", "")).status == 404
    }
    it "has no other pages" {
        expect handle(request("GET", "/nope", "")) == nil
    }
}
"##;

const PAGE: &str = r##"<!doctype html>
<html lang="en">
<meta charset="utf-8">
<title>Notes</title>
<h1>Notes</h1>
<ul id="notes"></ul>
<script>
  fetch("/api/notes").then((r) => r.json()).then((notes) => {
    for (const n of notes) {
      const li = document.createElement("li");
      li.textContent = n.text;
      document.getElementById("notes").append(li);
    }
  });
</script>
"##;

const SERVER_README: &str = r##"# {Title}

A web service written in [Elysium](https://elysiumlang.github.io): a page
and a JSON API. It runs natively, or on Node.

```sh
elysium run {entry}                  # http://localhost:8080
PORT=3000 elysium run {entry}        # another port
elysium run --target js {entry}      # on Node
elysium test {entry}                 # the spec blocks (no server needed)
elysium build --release {entry}      # a small native program to ship
```

```sh
curl localhost:8080/api/notes
curl -d "Buy milk" localhost:8080/api/notes
curl localhost:8080/api/notes/2
```
"##;

const SERVICE: &str = r##"// A background service: jobs that run on a schedule, and a small health
// page that says whether it's alive (what hosts and monitors check).
// `elysium run src/main.ely` starts it; the jobs run while it waits.
// The jobs are plain functions: the specs below test them without waiting.

var runs = 0
var lastRun = "not yet"
var failures = 0

/// Summary: One run of the job: what the service is for. Replace the body with yours.
func cleanUp() -> Int {
    runs = runs + 1
    lastRun = datetime.toString(datetime.now())
    print("cleaned up (run " + runs + ")")
    runs
}

/// Summary: The job's schedule. "every 10 seconds", "every 5 minutes", "hourly", "daily", or cron ("*/5 * * * *").
schedule "every 10 seconds" func job() {
    cleanUp()
}

/// Summary: The service's page: its health, as JSON, for the host to check.
func handle(req: Any) -> Any {
    let path: String = req.path
    if path == "/health" {
        return {"ok": failures == 0, "runs": runs, "lastRun": lastRun}
    }
    nil
}

func main() {
    let port = string.toInt(env.get("PORT") ?? "") ?? 8080
    print("Health at http://localhost:" + port + "/health")
    server.listen(port, handle)
}

spec "the job" {
    it "counts its runs" {
        let before = runs
        expect cleanUp() == before + 1
    }
    it "says it's healthy" {
        let h = handle({"path": "/health", "method": "GET"})
        expect h.ok == true
    }
}
"##;

const SERVICE_README: &str = r##"# {Title}

A background service written in [Elysium](https://elysiumlang.github.io):
a job that runs on a schedule, and a health page for the host to check.
It runs natively, or on Node.

```sh
elysium run {entry}                  # starts it; the job runs every 10 seconds
curl localhost:8080/health           # {"ok": true, "runs": 3, ...}
PORT=3000 elysium run {entry}        # another port
elysium run --target js {entry}      # on Node
elysium test {entry}                 # the spec blocks (no waiting)
elysium build --release {entry}      # a small native program to ship
```

The schedule is the string after `schedule`: `"every 30 seconds"`,
`"every 5 minutes"`, `"hourly"`, `"daily"`, or cron (`"*/5 * * * *"`).
"##;

const CLI_README: &str = r##"# {Title}

A program written in [Elysium](https://elysiumlang.github.io), built native.

```sh
elysium run {entry}                  # count the words in notes.txt
elysium run {entry} -- other.txt     # in another file
elysium build --release {entry}      # a fast, small program to ship
elysium test {entry}                 # the spec blocks
```
"##;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn agent_files_keep_what_the_user_wrote() {
        let dir = std::env::temp_dir().join(format!("ely-agents-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("AGENTS.md"), "# Our rules\n\nUse tabs.\n").unwrap();
        write_agent_files(&dir, None).unwrap();
        let once = fs::read_to_string(dir.join("AGENTS.md")).unwrap();
        assert!(once.starts_with("# Our rules\n\nUse tabs.\n\n<!-- elysium:start"));
        assert!(once.contains("write Elysium first"));
        // A second run changes nothing.
        assert!(write_agent_files(&dir, None).unwrap().is_empty());
        assert_eq!(fs::read_to_string(dir.join("AGENTS.md")).unwrap(), once);
        assert!(fs::read_to_string(dir.join("CLAUDE.md")).unwrap().contains("@AGENTS.md"));
        let mcp: serde_json::Value = serde_json::from_str(&fs::read_to_string(dir.join(".mcp.json")).unwrap()).unwrap();
        assert_eq!(mcp["mcpServers"]["elysium"]["args"][0], "mcp");
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn titles_read_like_names() {
        assert_eq!(title_of("my-first_game"), "My First Game");
    }
    #[test]
    fn keeps_a_projects_own_mcp_servers() {
        let dir = std::env::temp_dir().join(format!("ely-mcp-list-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join(".mcp.json"), "{\"mcpServers\": {\"db\": {\"command\": \"db-mcp\"}}}").unwrap();
        fs::write(dir.join("bad.json"), "not json").unwrap();
        assert!(put_mcp_server(&dir.join(".mcp.json")).unwrap());
        let v: serde_json::Value = serde_json::from_str(&fs::read_to_string(dir.join(".mcp.json")).unwrap()).unwrap();
        assert_eq!(v["mcpServers"]["db"]["command"], "db-mcp");
        assert_eq!(v["mcpServers"]["elysium"]["command"], "elysium");
        assert!(!put_mcp_server(&dir.join(".mcp.json")).unwrap());
        assert!(!put_mcp_server(&dir.join("bad.json")).unwrap());
        assert_eq!(fs::read_to_string(dir.join("bad.json")).unwrap(), "not json");
        fs::remove_dir_all(&dir).unwrap();
    }

}
