//! Phase 6: the JavaScript backend runs the examples with the output they
//! promise. Each `tests/js_expected/<name>.out` holds the expected stdout of
//! `examples/<name>.ely`; `<name>.exit` holds the exit code when it isn't 0.
//! Skipped (with a note) where Node.js isn't installed.

use std::path::Path;
use std::process::Command;

#[test]
fn examples_run_on_node_with_expected_output() {
    if Command::new("node").arg("--version").output().is_err() {
        eprintln!("node isn't installed; skipping the JavaScript backend test");
        return;
    }
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let expected_dir = root.join("tests/js_expected");
    let work = std::env::temp_dir().join(format!("ely-js-test-{}", std::process::id()));
    std::fs::create_dir_all(&work).unwrap();
    let mut files: Vec<_> = std::fs::read_dir(&expected_dir)
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| p.extension().map_or(false, |e| e == "out"))
        .collect();
    files.sort();
    assert!(!files.is_empty());
    let mut failures = Vec::new();
    for out_file in files {
        let name = out_file.file_stem().unwrap().to_string_lossy().to_string();
        // An app may be written with tags (`.elyx`).
        let example = root.join("examples").join(format!("{}.ely", name));
        let example = if example.exists() { example } else { example.with_extension("elyx") };
        let expected = std::fs::read_to_string(&out_file).unwrap();
        let expected_code: i32 = std::fs::read_to_string(expected_dir.join(format!("{}.exit", name)))
            .map(|s| s.trim().parse().unwrap())
            .unwrap_or(0);
        let run = Command::new(env!("CARGO_BIN_EXE_elysium"))
            .args(["run", "--target", "js"])
            .arg(&example)
            .current_dir(&work)
            .output()
            .expect("run elysium");
        check(&name, "", &run, &expected, expected_code, &mut failures);
        // The release build (minified) does the same: its optimizer may
        // not change what a program does (gap 114).
        let small = work.join(format!("{}.release.js", name));
        let built = Command::new(env!("CARGO_BIN_EXE_elysium")).args(["build", "--target", "js", "--release"]).arg(&example).arg("-o").arg(&small).current_dir(&work).output().expect("build elysium");
        if !built.status.success() {
            failures.push(format!("{} (--release): the build failed\n{}", name, String::from_utf8_lossy(&built.stderr)));
            continue;
        }
        let run = Command::new("node").arg(&small).current_dir(&work).output().expect("run node");
        check(&name, " (--release)", &run, &expected, expected_code, &mut failures);
    }
    let _ = std::fs::remove_dir_all(&work);
    assert!(failures.is_empty(), "\n{}", failures.join("\n\n"));
}

/// Whether a run printed `expected` and ended with `expected_code`.
fn check(name: &str, how: &str, run: &std::process::Output, expected: &str, expected_code: i32, failures: &mut Vec<String>) {
    let stdout = String::from_utf8_lossy(&run.stdout);
    let code = run.status.code().unwrap_or(-1);
    // Git on Windows may check the expected files out with CRLF.
    let same = stdout.replace("\r\n", "\n").trim_end() == expected.replace("\r\n", "\n").trim_end();
    if !same || code != expected_code {
        failures.push(format!(
            "{}{}: exit {} (expected {})\n--- got\n{}\n--- expected\n{}\n--- stderr\n{}",
            name,
            how,
            code,
            expected_code,
            stdout,
            expected,
            String::from_utf8_lossy(&run.stderr)
        ));
    }
}

/// Plan item 11: a crash names the Elysium lines it went through, in the
/// file each function is in (through the source map Node reads).
#[test]
fn a_crash_names_the_elysium_lines() {
    if Command::new("node").arg("--version").output().is_err() {
        return;
    }
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/source_maps");
    let run = Command::new(env!("CARGO_BIN_EXE_elysium")).args(["run", "--target", "js", "main.ely"]).current_dir(&dir).output().unwrap();
    let err = String::from_utf8_lossy(&run.stderr);
    assert_eq!(String::from_utf8_lossy(&run.stdout), "start\n");
    assert!(err.starts_with("error: position 4 is outside the list (it has 2 items)\n"), "{}", err);
    assert!(err.contains("  at lib_half (lib.ely:3)\n  at main (main.ely:5)\n"), "{}", err);
}

/// On Dart too: the runtime reads the line table the compiler adds.
#[test]
fn a_dart_crash_names_the_elysium_lines() {
    if Command::new("dart").arg("--version").output().is_err() {
        return;
    }
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/source_maps");
    let run = Command::new(env!("CARGO_BIN_EXE_elysium")).args(["run", "--target", "dart", "main.ely"]).current_dir(&dir).output().unwrap();
    let err = String::from_utf8_lossy(&run.stderr);
    assert_eq!(String::from_utf8_lossy(&run.stdout), "start\n");
    assert!(err.starts_with("error: position 4 is outside the list (it has 2 items)\n"), "{}", err);
    assert!(err.contains("  at lib_half (lib.ely:3)\n  at main (main.ely:5)\n"), "{}", err);
}

/// And natively: each function notes the line it's on, and an error leaving
/// it adds that place (the same lines as on Node and Dart).
#[test]
fn a_native_crash_names_the_elysium_lines() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/source_maps");
    let run = Command::new(env!("CARGO_BIN_EXE_elysium")).args(["run", "--target", "native", "main.ely"]).current_dir(&dir).output().unwrap();
    let err = String::from_utf8_lossy(&run.stderr).replace("\r\n", "\n");
    assert_eq!(String::from_utf8_lossy(&run.stdout).replace("\r\n", "\n"), "start\n");
    assert!(err.starts_with("error: position 4 is outside the list (it has 2 items)\n"), "{}", err);
    assert!(err.contains("  at lib_half (lib.ely:3)\n  at main (main.ely:5)\n"), "{}", err);
}

/// A page (minified) carries app.js.map, naming the source files from the program's
/// folder (with their text), so the browser's tools show the .elyx lines.
#[test]
fn a_page_has_a_source_map() {
    if Command::new("node").arg("--version").output().is_err() {
        return;
    }
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let out = std::env::temp_dir().join(format!("ely-js-map-{}", std::process::id()));
    let build = Command::new(env!("CARGO_BIN_EXE_elysium"))
        .args(["build", "--release", "--target", "web", "--source-maps"])
        .arg(root.join("examples/todo_app.elyx"))
        .arg("-o")
        .arg(&out)
        .output()
        .unwrap();
    assert!(build.status.success(), "{}", String::from_utf8_lossy(&build.stderr));
    let js = std::fs::read_to_string(out.join("app.js")).unwrap();
    assert!(js.ends_with("//# sourceMappingURL=app.js.map\n"));
    assert!(!js.contains('\u{1}'));
    // Node's own reader: where do two lines of `summary` come from?
    let check = r#"
        const { SourceMap } = require("module"); const fs = require("fs"); const d = process.argv[1];
        const m = new SourceMap(JSON.parse(fs.readFileSync(d + "/app.js.map", "utf8")));
        const lines = fs.readFileSync(d + "/app.js", "utf8").split("\n");
        // The page is minified: find each piece's place within its line.
        const find = (re) => { for (const [i, l] of lines.entries()) { const c = l.search(re); if (c >= 0) return m.findEntry(i, c); } return {}; };
        const at = (re) => { const e = find(re); return e.originalSource + ":" + (e.originalLine + 1); };
        console.log(m.payload.sources.join(","), at(/"All done!"/), at(/" left"/), m.payload.sourcesContent[0].length > 0, find(/this\.todos=\w+\.add\(/).originalLine + 1);
    "#;
    let node = Command::new("node").args(["-e", check]).arg(&out).output().unwrap();
    let _ = std::fs::remove_dir_all(&out);
    assert_eq!(String::from_utf8_lossy(&node.stdout).trim(), "todo_app.elyx todo_app.elyx:28 todo_app.elyx:30 true 54", "{}", String::from_utf8_lossy(&node.stderr));
}

/// A page built to put online doesn't carry its source: no source map in
/// the folder or named by the page, and none of the program's comments
/// or names left in the code. The map (with the source) is kept in
/// Elysium's cache for reading crash reports.
#[test]
fn a_page_does_not_ship_its_source() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let out = std::env::temp_dir().join(format!("ely-js-private-{}", std::process::id()));
    let build = Command::new(env!("CARGO_BIN_EXE_elysium"))
        .args(["build", "--release", "--target", "web"])
        .arg(root.join("examples/todo_app.elyx"))
        .arg("-o")
        .arg(&out)
        .output()
        .unwrap();
    assert!(build.status.success(), "{}", String::from_utf8_lossy(&build.stderr));
    let said = String::from_utf8_lossy(&build.stdout).to_string();
    let files: Vec<String> = std::fs::read_dir(&out).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().to_string()).collect();
    let js = std::fs::read_to_string(out.join("app.js")).unwrap();
    let _ = std::fs::remove_dir_all(&out);
    assert!(!files.iter().any(|f| f.ends_with(".map")), "{:?}", files);
    assert!(!js.contains("sourceMappingURL"));
    for secret in ["One thing to do", "openCount", "How many todos are still open"] {
        assert!(!js.contains(secret), "the page still has {:?}", secret);
    }
    let kept = said.lines().find_map(|l| l.strip_prefix("The source maps (they hold your source) are kept in ")).and_then(|l| l.strip_suffix(", not in the page"));
    let kept = Path::new(kept.expect(&said));
    assert!(std::fs::read_to_string(kept.join("app.js.map")).unwrap().contains("One thing to do"));
}

/// elysium.json `ui.browser.domains`: the page checks where it is first.
#[test]
fn a_page_can_be_kept_to_its_own_site() {
    let dir = std::env::temp_dir().join(format!("ely-js-domains-{}", std::process::id()));
    std::fs::create_dir_all(dir.join("src")).unwrap();
    std::fs::copy(Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/counter.elyx"), dir.join("src/app.elyx")).unwrap();
    std::fs::write(
        dir.join("elysium.json"),
        r#"{"name": "locked", "version": "0.1.0", "entry": "src/app.elyx", "ui": {"browser": {"domains": ["shop.example.com", "*.example.org"]}}}"#,
    )
    .unwrap();
    let build = Command::new(env!("CARGO_BIN_EXE_elysium")).args(["build", "--release", "--target", "web", "src/app.elyx", "-o", "out"]).current_dir(&dir).output().unwrap();
    assert!(build.status.success(), "{}", String::from_utf8_lossy(&build.stderr));
    let js = std::fs::read_to_string(dir.join("out/app.js")).unwrap();
    let _ = std::fs::remove_dir_all(&dir);
    assert!(js.starts_with("{const h=location.hostname.toLowerCase();if(![\"shop.example.com\",\"*.example.org\"]"), "{}", &js[..200.min(js.len())]);
    if Command::new("node").arg("--version").output().is_err() {
        return;
    }
    // The check alone, on a few sites: which start?
    let check = js.lines().next().unwrap().replace("document.body.textContent=", "void ");
    let script = format!(
        "for (const h of ['shop.example.com','a.example.org','example.org','evil.com','localhost','shop.example.com.evil.com']) {{ globalThis.location = {{hostname: h}}; try {{ {check} console.log(h, 'runs'); }} catch (e) {{ console.log(h, 'stops'); }} }}"
    );
    let out = Command::new("node").args(["-e", &script]).output().unwrap();
    assert_eq!(
        String::from_utf8_lossy(&out.stdout),
        "shop.example.com runs\na.example.org runs\nexample.org runs\nevil.com stops\nlocalhost runs\nshop.example.com.evil.com stops\n",
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
}

/// A --release page is always JavaScript the browser reads: a function the
/// minifier inlines and calls at the start of a loop's body stays in
/// brackets (a statement starting with `function` doesn't parse).
#[test]
fn a_release_page_always_parses() {
    if Command::new("node").arg("--version").output().is_err() {
        eprintln!("node isn't installed; skipping");
        return;
    }
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let out = std::env::temp_dir().join(format!("ely-js-release-parse-{}", std::process::id()));
    let build = Command::new(env!("CARGO_BIN_EXE_elysium"))
        .args(["build", "--release", "--target", "web"])
        .arg(root.join("tests/screens/release_trees.ely"))
        .arg("-o")
        .arg(&out)
        .output()
        .unwrap();
    assert!(build.status.success(), "{}", String::from_utf8_lossy(&build.stderr));
    let check = Command::new("node").arg("--check").arg(out.join("app.js")).output().unwrap();
    let _ = std::fs::remove_dir_all(&out);
    assert!(check.status.success(), "{}", String::from_utf8_lossy(&check.stderr));
}

/// A test's code is typed like a function's: `1.0 / 60.0` in a spec is a
/// Float division on Node and Dart, as natively.
#[test]
fn specs_pass_on_node_and_dart() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut targets = vec![];
    if Command::new("node").arg("--version").output().is_ok() {
        targets.push("js");
    }
    if Command::new("dart").arg("--version").output().is_ok() {
        targets.push("dart");
    }
    for target in targets {
        for name in ["spec_simple", "spec_example"] {
            let run = Command::new(env!("CARGO_BIN_EXE_elysium")).args(["test", "--target", target]).arg(root.join("examples").join(format!("{}.ely", name))).output().unwrap();
            let out = String::from_utf8_lossy(&run.stdout);
            assert!(run.status.success() && out.contains("ALL TESTS PASSED"), "{} on {}:\n{}\n{}", name, target, out, String::from_utf8_lossy(&run.stderr));
        }
    }
}
