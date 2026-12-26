//! `elysium mcp`: a coding agent's conversation with the MCP server, one
//! JSON-RPC message per line on stdin and stdout.

use std::io::{BufRead, BufReader, Write};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::time::Instant;

use serde_json::{json, Value};

struct Agent {
    child: Child,
    input: ChildStdin,
    output: BufReader<ChildStdout>,
    next_id: u64,
}

impl Agent {
    fn start(root: &std::path::Path) -> Agent {
        let mut child = Command::new(env!("CARGO_BIN_EXE_elysium"))
            .args(["mcp", "--root"])
            .arg(root)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::inherit())
            .spawn()
            .unwrap();
        let input = child.stdin.take().unwrap();
        let output = BufReader::new(child.stdout.take().unwrap());
        Agent { child, input, output, next_id: 0 }
    }

    fn ask(&mut self, method: &str, params: Value) -> Value {
        self.next_id += 1;
        let m = json!({"jsonrpc": "2.0", "id": self.next_id, "method": method, "params": params});
        writeln!(self.input, "{}", m).unwrap();
        self.input.flush().unwrap();
        let mut line = String::new();
        assert!(self.output.read_line(&mut line).unwrap() > 0, "the server stopped");
        let reply: Value = serde_json::from_str(&line).unwrap();
        assert_eq!(reply["id"], self.next_id);
        reply
    }

    /// A tool's text, and whether it reported an error.
    fn tool(&mut self, name: &str, args: Value) -> (String, bool) {
        let r = self.ask("tools/call", json!({"name": name, "arguments": args}));
        let result = &r["result"];
        (result["content"][0]["text"].as_str().unwrap_or("").to_string(), result["isError"] == true)
    }
}

impl Drop for Agent {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

#[test]
fn an_agent_checks_runs_and_tests_elysium() {
    let dir = std::env::temp_dir().join(format!("ely-mcp-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("app.ely"),
        "func main() {\n    let name = console.readLine()\n    print(\"hello \" + name + \" \" + env.args().length)\n}\n\nspec \"sums\" {\n    it \"adds\" { expect 1 + 1 == 2 }\n}\n",
    )
    .unwrap();
    let mut agent = Agent::start(&dir);

    let init = agent.ask("initialize", json!({"protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": {"name": "test", "version": "1"}}));
    assert_eq!(init["result"]["protocolVersion"], "2025-06-18");
    assert_eq!(init["result"]["serverInfo"]["name"], "elysium");
    let tools = agent.ask("tools/list", json!({}));
    assert_eq!(tools["result"]["tools"].as_array().unwrap().len(), 8);

    // The template gallery: the list, then a project made from one.
    let (text, bad) = agent.tool("elysium_template", json!({}));
    assert!(!bad && text.contains("platformer"), "{}", text);
    let (text, bad) = agent.tool("elysium_template", json!({"category": "games", "template": "arena", "name": "shooter"}));
    assert!(!bad && text.contains("Make it yours"), "{}", text);
    let (text, bad) = agent.tool("elysium_check", json!({"file": "shooter/src/game.ely"}));
    assert!(!bad, "{}", text);

    // A diagram of the project's file, as Mermaid.
    let (text, bad) = agent.tool("elysium_diagram", json!({"kind": "flow", "file": "app.ely", "func": "main"}));
    assert!(!bad && text.contains("flowchart"), "{}", text);
    let (text, bad) = agent.tool("elysium_diagram", json!({"kind": "infra", "file": "app.ely"}));
    assert!(!bad && text.contains("flowchart LR"), "{}", text);

    // A problem comes back with its line.
    let (text, bad) = agent.tool("elysium_check", json!({"code": "func main() {\n    let x: Int = \"no\"\n}\n"}));
    assert!(bad && text.contains(":2:"), "{}", text);
    let (text, bad) = agent.tool("elysium_check", json!({"file": "app.ely"}));
    assert!(!bad, "{}", text);

    // A program's output, with its arguments and input.
    let (text, bad) = agent.tool("elysium_run", json!({"file": "app.ely", "args": ["a", "b"], "stdin": "Ann\n"}));
    assert!(!bad && text.contains("hello Ann 2"), "{}", text);
    let (text, bad) = agent.tool("elysium_test", json!({"file": "app.ely"}));
    assert!(!bad && text.contains("1 passed"), "{}", text);

    // A program that never ends is stopped at its limit, and the answer comes.
    let start = Instant::now();
    let (text, bad) = agent.tool("elysium_run", json!({"code": "func main() {\n    while true { }\n}\n", "timeout_seconds": 2}));
    assert!(bad && text.contains("stopped after 2 seconds"), "{}", text);
    assert!(start.elapsed().as_secs() < 20);

    // Only the project's files.
    let (text, bad) = agent.tool("elysium_check", json!({"file": "../../../../etc/hosts"}));
    assert!(bad && text.contains("outside the project"), "{}", text);
    let (_, bad) = agent.tool("elysium_add", json!({"package": "--registry=elsewhere"}));
    assert!(bad);

    // The reference.
    let (text, _) = agent.tool("elysium_docs", json!({"query": "string.split"}));
    assert!(text.contains("string.split("), "{}", text);

    let _ = std::fs::remove_dir_all(&dir);
}
