//! What people and AI assistants are shown must work: every project
//! `elysium new` makes type-checks and passes its specs, and every Elysium
//! block in the guides for them (`docs/ai.md`, `docs/build.md`,
//! `docs/make/*.md`) type-checks.

use std::path::Path;
use std::process::Command;

fn elysium(args: &[&str], dir: &Path) -> (bool, String) {
    let out = Command::new(env!("CARGO_BIN_EXE_elysium")).args(args).current_dir(dir).output().unwrap();
    (out.status.success(), format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr)))
}

#[test]
fn every_starter_checks_and_passes_its_specs() {
    let work = std::env::temp_dir().join(format!("ely-starters-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&work);
    std::fs::create_dir_all(&work).unwrap();
    for (kind, entry) in [("app", "src/app.elyx"), ("web", "src/app.elyx"), ("game", "src/game.elyx"), ("cli", "src/main.ely")] {
        let name = format!("my-{}", kind);
        let (ok, text) = elysium(&["new", kind, &name], &work);
        assert!(ok, "elysium new {}: {}", kind, text);
        let dir = work.join(&name);
        for file in ["AGENTS.md", "CLAUDE.md", "GEMINI.md", ".github/copilot-instructions.md", "README.md", "elysium.json"] {
            assert!(dir.join(file).exists(), "{} has no {}", name, file);
        }
        let (ok, text) = elysium(&["check", entry], &dir);
        assert!(ok, "{}: {}", name, text);
        let (ok, text) = elysium(&["test", entry], &dir);
        assert!(ok && text.contains("ALL TESTS PASSED"), "{}: {}", name, text);
    }
    let (ok, text) = elysium(&["run", "--target", "js", "src/main.ely"], &work.join("my-cli"));
    assert!(ok && text.contains("notes.txt: 13 words on 2 lines"), "{}", text);
    // A name that isn't one, and a kind that isn't one.
    assert!(!elysium(&["new", "app", "my app"], &work).0);
    let (ok, text) = elysium(&["new", "spaceship", "x"], &work);
    assert!(!ok && text.contains("game"), "{}", text);
    std::fs::remove_dir_all(&work).unwrap();
}

#[test]
fn the_guides_code_type_checks() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let work = std::env::temp_dir().join(format!("ely-guides-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&work);
    std::fs::create_dir_all(&work).unwrap();
    let mut n = 0;
    let mut guides = vec!["docs/ai.md".to_string(), "docs/build.md".to_string()];
    for e in std::fs::read_dir(root.join("docs/make")).unwrap() {
        guides.push(format!("docs/make/{}", e.unwrap().file_name().to_string_lossy()));
    }
    for guide in &guides {
        let text = std::fs::read_to_string(root.join(guide.as_str())).unwrap();
        for block in text.split("```elysium\n").skip(1) {
            let code = block.split("```").next().unwrap();
            // A spec block on its own needs the code it tests: those are shown, not checked.
            if code.trim_start().starts_with("spec ") {
                continue;
            }
            let ext = if code.contains("render {") { "elyx" } else { "ely" };
            let file = work.join(format!("block{}.{}", n, ext));
            std::fs::write(&file, code).unwrap();
            let (ok, out) = elysium(&["check", file.to_str().unwrap()], &work);
            assert!(ok, "a block in {} doesn't type-check:\n{}\n{}", guide, code, out);
            n += 1;
        }
    }
    assert!(n >= 5, "found only {} blocks", n);
    std::fs::remove_dir_all(&work).unwrap();
}
