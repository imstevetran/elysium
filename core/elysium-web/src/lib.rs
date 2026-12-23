//! The Elysium compiler in a browser: the website's playground compiles a
//! code block to JavaScript here, as WebAssembly, and runs it in a sandboxed
//! frame. Nothing is sent anywhere. Built by `core/docs/play/build-wasm.sh`.

use elysium::driver::{js_of_source, Playground};
use wasm_bindgen::prelude::*;

/// Compile one file's source. `what` is "program" (what it prints),
/// "tests" (its spec blocks) or "page" (components, or a game). The answer
/// is JSON: `{"js": ...}`, or `{"error": ..., "line": n, "column": n}`.
#[wasm_bindgen]
pub fn compile(source: &str, what: &str) -> String {
    let what = match what {
        "page" => Playground::Page,
        "tests" => Playground::Tests,
        _ => Playground::Program,
    };
    // A panic in the compiler is an answer too, not a dead page.
    let result = std::panic::catch_unwind(|| js_of_source(source, what));
    let answer = match result {
        Ok(Ok(js)) => serde_json::json!({ "js": js }),
        Ok(Err(e)) => {
            let place = e.place();
            let (line, column) = place
                .lines()
                .next()
                .and_then(|l| l.rsplit(':').collect::<Vec<_>>().get(..2).map(|v| (v[1].parse::<usize>().ok(), v[0].trim().parse::<usize>().ok())))
                .unwrap_or((None, None));
            let mut message = e.message.clone();
            if let Some(help) = &e.help {
                message = format!("{}\nhelp: {}", message, help);
            }
            serde_json::json!({ "error": message, "place": place, "line": line, "column": column })
        }
        Err(_) => serde_json::json!({ "error": "the compiler stopped on this code (a bug in Elysium: please report it)" }),
    };
    answer.to_string()
}

/// The compiler's version.
#[wasm_bindgen]
pub fn version() -> String {
    env!("CARGO_PKG_VERSION").to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compiles_and_reports() {
        let ok: serde_json::Value = serde_json::from_str(&compile("func main() {\n    print(1 + 2)\n}\n", "program")).unwrap();
        assert!(ok["js"].as_str().unwrap().contains("main"), "{}", ok);
        let bad: serde_json::Value = serde_json::from_str(&compile("func main() {\n    let s: String = 1\n}\n", "program")).unwrap();
        assert!(bad["error"].is_string(), "{}", bad);
        assert_eq!(bad["line"], 2, "{}", bad);
        let page: serde_json::Value = serde_json::from_str(&compile("component App {\n    state n = 0\n    render {\n        <Text>\"n \" + n</Text>\n    }\n}\n", "page")).unwrap();
        assert!(page["js"].is_string(), "{}", page);
    }
}
