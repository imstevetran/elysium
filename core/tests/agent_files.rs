//! The guides for AI coding agents in this repository are the ones
//! `elysium agents` writes, from one source (docs/ai.md and one short note):
//! a copy that drifts fails here. `ELY_UPDATE_AGENTS=1 cargo test --test
//! agent_files` writes them again.

use std::path::Path;

#[test]
fn the_repositorys_agent_files_are_the_ones_elysium_agents_writes() {
    let repo = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
    // `.claude/` is each person's own here, and stays out of git.
    let skip = [".claude/"];
    if std::env::var("ELY_UPDATE_AGENTS").is_ok() {
        elysium::driver::new_project::write_agent_files_except(repo, None, &skip).unwrap();
        return;
    }
    let work = std::env::temp_dir().join(format!("ely-agent-files-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&work);
    // A copy of what the repository has now, written again over itself.
    for file in ["AGENTS.md", "CLAUDE.md", "GEMINI.md", ".github/copilot-instructions.md", ".mcp.json", ".cursor/mcp.json"] {
        if let Ok(text) = std::fs::read_to_string(repo.join(file)) {
            let to = work.join(file);
            std::fs::create_dir_all(to.parent().unwrap()).unwrap();
            std::fs::write(to, text.replace("\r\n", "\n")).unwrap();
        }
    }
    let changed = elysium::driver::new_project::write_agent_files_except(&work, None, &skip).unwrap();
    let mut drifted = Vec::new();
    for path in changed {
        let rel = path.strip_prefix(&work).unwrap();
        // Git may check text out with Windows line breaks: those aren't drift.
        let now = std::fs::read_to_string(repo.join(rel)).unwrap_or_default().replace("\r\n", "\n");
        if now != std::fs::read_to_string(&path).unwrap().replace("\r\n", "\n") {
            drifted.push(rel.display().to_string());
        }
    }
    let _ = std::fs::remove_dir_all(&work);
    assert!(drifted.is_empty(), "these agent files differ from what `elysium agents` writes (run ELY_UPDATE_AGENTS=1 cargo test --test agent_files): {:?}", drifted);
}
