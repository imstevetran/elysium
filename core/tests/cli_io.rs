//! Terminal programs read their arguments (`env.args()`) and what's typed or
//! piped in (`console.readLine()`, `console.readAll()`), the same way on
//! every target: through `elysium run file -- args`, and as a built program.

use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};

fn have(tool: &str) -> bool {
    Command::new(tool).arg("--version").output().is_ok()
}

/// Run `cmd` with `input` piped in; what it printed.
fn piped(mut cmd: Command, input: &str) -> String {
    let mut child = cmd.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().unwrap();
    child.stdin.take().unwrap().write_all(input.as_bytes()).unwrap();
    let out = child.wait_with_output().unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    String::from_utf8_lossy(&out.stdout).replace("\r\n", "\n")
}

fn run(target: &str) -> String {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_elysium"));
    cmd.args(["run", "--target", target]).arg(root.join("examples/cli/tally.ely")).args(["--", "--title", "Groceries", "-v", "shop.txt"]);
    piped(cmd, "3 eggs\r\n2 milk\n\nignored\n")
}

const EXPECTED: &str = "Groceries (4 arguments)\nverbose, for: shop.txt\n2 lines, 5 in all\n";

#[test]
fn reads_arguments_and_lines_on_node() {
    if have("node") {
        assert_eq!(run("js"), EXPECTED);
    }
}

#[test]
fn reads_arguments_and_lines_natively() {
    if have("cargo") {
        assert_eq!(run("native"), EXPECTED);
    }
}

#[test]
fn reads_arguments_and_lines_on_dart() {
    if have("dart") {
        assert_eq!(run("dart"), EXPECTED);
    }
}

/// A built program gets its own arguments, and `readAll` takes the rest of
/// the input after `readLine`.
#[test]
fn a_built_program_reads_its_own_arguments() {
    if !have("cargo") {
        return;
    }
    let work = std::env::temp_dir().join(format!("ely-cli-io-{}", std::process::id()));
    std::fs::create_dir_all(&work).unwrap();
    let src = work.join("echo.ely");
    std::fs::write(&src, "func main() {\n    print(env.args())\n    print(console.readLine() ?? \"none\")\n    print(string.trim(console.readAll()))\n    print(console.readLine() ?? \"end\")\n}\n").unwrap();
    let exe = work.join(if cfg!(windows) { "echo.exe" } else { "echo" });
    let build = Command::new(env!("CARGO_BIN_EXE_elysium")).arg("build").arg(&src).arg("-o").arg(&exe).output().unwrap();
    assert!(build.status.success(), "{}", String::from_utf8_lossy(&build.stderr));
    let mut cmd = Command::new(&exe);
    cmd.args(["one", "two words"]).env_remove("ELYSIUM_ARGS");
    assert_eq!(piped(cmd, "first\nsecond\nthird\n"), "[\"one\", \"two words\"]\nfirst\nsecond\nthird\nend\n");
    std::fs::remove_dir_all(&work).unwrap();
}
