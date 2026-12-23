//! `elysium lsp`: an editor's conversation with the language server, as
//! VS Code has it.

use std::io::{BufRead, BufReader, Read, Write};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};

use serde_json::{json, Value};

struct Editor {
    child: Child,
    input: ChildStdin,
    output: BufReader<ChildStdout>,
}

impl Editor {
    fn start() -> Editor {
        let mut child = Command::new(env!("CARGO_BIN_EXE_elysium")).arg("lsp").stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::inherit()).spawn().unwrap();
        let input = child.stdin.take().unwrap();
        let output = BufReader::new(child.stdout.take().unwrap());
        Editor { child, input, output }
    }

    fn send(&mut self, m: Value) {
        let body = m.to_string();
        write!(self.input, "Content-Length: {}\r\n\r\n{}", body.len(), body).unwrap();
        self.input.flush().unwrap();
    }

    fn next(&mut self) -> Value {
        let mut length = 0;
        loop {
            let mut line = String::new();
            assert!(self.output.read_line(&mut line).unwrap() > 0, "the server stopped");
            let line = line.trim_end();
            if line.is_empty() {
                break;
            }
            if let Some(n) = line.strip_prefix("Content-Length:") {
                length = n.trim().parse().unwrap();
            }
        }
        let mut body = vec![0u8; length];
        self.output.read_exact(&mut body).unwrap();
        serde_json::from_slice(&body).unwrap()
    }

    /// The next problems marked in `uri`.
    fn marks(&mut self, uri: &str) -> Vec<Value> {
        loop {
            let m = self.next();
            if m["method"] == "textDocument/publishDiagnostics" && m["params"]["uri"] == uri {
                return m["params"]["diagnostics"].as_array().unwrap().clone();
            }
        }
    }
}

#[test]
fn an_editor_sees_problems_as_they_are_typed() {
    let dir = std::env::temp_dir().join(format!("ely-lsp-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let dir = dir.canonicalize().unwrap();
    let file = dir.join("app.ely");
    // On disk: fine. In the editor (unsaved): a mistake on line 3.
    std::fs::write(&file, "func main() {\n    print(1)\n}\n").unwrap();
    let uri = uri_of(&file);

    let mut editor = Editor::start();
    editor.send(json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {"capabilities": {}}}));
    let reply = editor.next();
    assert_eq!(reply["id"], 1);
    assert_eq!(reply["result"]["capabilities"]["textDocumentSync"]["change"], 1);
    editor.send(json!({"jsonrpc": "2.0", "method": "initialized", "params": {}}));

    let wrong = "func main() {\n    let n: Int = 1\n    let s: String = n\n    print(s)\n}\n";
    editor.send(json!({"jsonrpc": "2.0", "method": "textDocument/didOpen", "params": {"textDocument": {"uri": uri, "languageId": "elysium", "version": 1, "text": wrong}}}));
    let marks = editor.marks(&uri);
    assert_eq!(marks.len(), 1, "{:?}", marks);
    assert_eq!(marks[0]["range"]["start"]["line"], 2, "{:?}", marks);
    assert!(marks[0]["message"].as_str().unwrap().contains("String"), "{:?}", marks);

    // Fixed in the editor: the mark goes.
    let right = "func main() {\n    let n: Int = 1\n    let s: String = \"\" + n\n    print(s)\n}\n";
    editor.send(json!({"jsonrpc": "2.0", "method": "textDocument/didChange", "params": {"textDocument": {"uri": uri, "version": 2}, "contentChanges": [{"text": right}]}}));
    assert_eq!(editor.marks(&uri), Vec::<Value>::new());

    // Formatting: one edit, the whole text laid out.
    let messy = "func main() {\n  print(1)\n}\n";
    editor.send(json!({"jsonrpc": "2.0", "method": "textDocument/didChange", "params": {"textDocument": {"uri": uri, "version": 3}, "contentChanges": [{"text": messy}]}}));
    editor.send(json!({"jsonrpc": "2.0", "id": 9, "method": "textDocument/formatting", "params": {"textDocument": {"uri": uri}, "options": {"tabSize": 4, "insertSpaces": true}}}));
    let edits = loop {
        let m = editor.next();
        if m["id"] == 9 {
            break m["result"].clone();
        }
    };
    assert_eq!(edits[0]["newText"], "func main() {\n    print(1)\n}\n", "{}", edits);

    // A request it doesn't answer gets an error, and it keeps going.
    editor.send(json!({"jsonrpc": "2.0", "id": 2, "method": "textDocument/rename", "params": {}}));
    let reply = editor.next();
    assert_eq!(reply["id"], 2);
    assert_eq!(reply["error"]["code"], -32601);

    editor.send(json!({"jsonrpc": "2.0", "id": 3, "method": "shutdown"}));
    assert_eq!(editor.next()["id"], 3);
    editor.send(json!({"jsonrpc": "2.0", "method": "exit"}));
    assert!(editor.child.wait().unwrap().success());
    let _ = std::fs::remove_dir_all(&dir);
}

/// Completion (a module's functions after its dot, the program's own names),
/// go-to-definition across an import, and a function's summary on hover.
#[test]
fn an_editor_completes_and_finds_names() {
    let dir = std::env::temp_dir().join(format!("ely-lsp-names-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let dir = dir.canonicalize().unwrap();
    std::fs::write(dir.join("shapes.ely"), "/// Summary: The area of a square.\nfunc area(side: Float) -> Float {\n    side * side\n}\n").unwrap();
    let app = dir.join("app.ely");
    let text = "import \"shapes.ely\"\n\nlet size = 2.0\n\nfunc main() {\n    print(area(size))\n    game.\n}\n";
    std::fs::write(&app, text).unwrap();
    let uri = uri_of(&app);
    let mut editor = Editor::start();
    editor.send(json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {"capabilities": {}}}));
    let caps = editor.next();
    assert_eq!(caps["result"]["capabilities"]["definitionProvider"], true);
    editor.send(json!({"jsonrpc": "2.0", "method": "textDocument/didOpen", "params": {"textDocument": {"uri": uri, "languageId": "elysium", "version": 1, "text": text}}}));
    let ask = |editor: &mut Editor, id: i64, method: &str, line: usize, character: usize| -> Value {
        editor.send(json!({"jsonrpc": "2.0", "id": id, "method": method, "params": {"textDocument": {"uri": uri}, "position": {"line": line, "character": character}}}));
        loop {
            let m = editor.next();
            if m["id"] == id {
                return m["result"].clone();
            }
        }
    };
    // `game.|`: the game module's functions.
    let items = ask(&mut editor, 2, "textDocument/completion", 6, 9);
    let labels: Vec<&str> = items["items"].as_array().unwrap().iter().map(|i| i["label"].as_str().unwrap()).collect();
    assert!(labels.contains(&"circle") && labels.contains(&"run") && !labels.contains(&"area"), "{:?}", labels);
    // At the start of a line: the program's names, imported ones too, and keywords.
    let items = ask(&mut editor, 3, "textDocument/completion", 5, 4);
    let labels: Vec<&str> = items["items"].as_array().unwrap().iter().map(|i| i["label"].as_str().unwrap()).collect();
    assert!(labels.contains(&"area") && labels.contains(&"size") && labels.contains(&"game") && labels.contains(&"func"), "{:?}", labels);
    // `area` goes to shapes.ely, line 2 (from 0: 1).
    let at = ask(&mut editor, 4, "textDocument/definition", 5, 12);
    assert!(at["uri"].as_str().unwrap().ends_with("shapes.ely"), "{}", at);
    assert_eq!(at["range"]["start"]["line"], 1, "{}", at);
    // `size` goes to its let.
    let at = ask(&mut editor, 5, "textDocument/definition", 5, 17);
    assert_eq!(at["range"]["start"]["line"], 2, "{}", at);
    // Hovering `area`: its signature and summary.
    let shown = ask(&mut editor, 6, "textDocument/hover", 5, 11);
    let value = shown["contents"]["value"].as_str().unwrap();
    assert!(value.contains("func area(side: Float) -> Float") && value.contains("The area of a square."), "{}", value);
    editor.send(json!({"jsonrpc": "2.0", "method": "exit"}));
    let _ = editor.child.wait();
    let _ = std::fs::remove_dir_all(&dir);
}

/// The VS Code extension's client (vscode-elysium/src/lsp-client.js) with
/// this server, where Node is installed.
#[test]
fn the_vscode_client_marks_problems() {
    if Command::new("node").arg("--version").output().is_err() {
        eprintln!("node isn't installed; skipping");
        return;
    }
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
    let dir = std::env::temp_dir().join(format!("ely-lsp-client-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let out = Command::new("node").arg(root.join("vscode-elysium/test/client.test.js")).arg(env!("CARGO_BIN_EXE_elysium")).arg(&dir).output().unwrap();
    let _ = std::fs::remove_dir_all(&dir);
    assert!(out.status.success(), "{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
}

/// A file's URI as an editor writes it: file:///home/x/a.ely, or
/// file:///C:/Users/x/a.ely on Windows.
fn uri_of(path: &std::path::Path) -> String {
    let text = path.to_string_lossy();
    // Without Windows' \\?\ prefix (a canonical path's).
    let text = text.strip_prefix(r"\\?\").unwrap_or(&text).replace('\\', "/");
    if text.starts_with('/') { format!("file://{}", text) } else { format!("file:///{}", text) }
}
