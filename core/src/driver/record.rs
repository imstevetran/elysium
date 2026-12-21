//! `elysium run --record FILE` (phase 7b): a Flutter debug build prints every
//! named state change; this keeps them in FILE, which a test replays with
//! `elysiumReplay(...)` from the app's main.dart.

use crate::error::{CompileError, Result};
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// The changes of a session, put together from the app's printed lines:
/// `elysium-record <n> <piece>/<pieces> <text>`. Change `n` printed again
/// (typing merges into the last change) replaces it, and a change after
/// stepping back drops the ones that came after it.
#[derive(Default)]
pub struct Session {
    changes: Vec<String>,
    /// The change being put together: its number, the pieces so far.
    partial: Option<(usize, usize, String)>,
}

impl Session {
    /// Takes one line of the app's output; true when a change is complete.
    pub fn line(&mut self, line: &str) -> bool {
        let Some(at) = line.find("elysium-record ") else { return false };
        let mut rest = line[at + "elysium-record ".len()..].splitn(3, ' ');
        let (Some(n), Some(piece), Some(text)) = (rest.next(), rest.next(), rest.next()) else { return false };
        let (Ok(n), Some((i, of))) = (n.parse::<usize>(), piece.split_once('/')) else { return false };
        let (Ok(i), Ok(of)) = (i.parse::<usize>(), of.parse::<usize>()) else { return false };
        if n == 0 || i == 0 || i > of {
            return false;
        }
        let mut sofar = match self.partial.take() {
            Some((pn, pi, s)) if pn == n && pi + 1 == i => s,
            _ if i == 1 => String::new(),
            _ => return false, // a piece out of order: wait for the change's next print
        };
        sofar.push_str(text);
        if i < of {
            self.partial = Some((n, i, sofar));
            return false;
        }
        self.changes.truncate(n - 1);
        if self.changes.len() == n - 1 {
            self.changes.push(sofar);
            true
        } else {
            false // a change we missed the start of
        }
    }

    /// The session file: a JSON list, one change per line.
    pub fn json(&self) -> String {
        if self.changes.is_empty() {
            return "[]\n".into();
        }
        format!("[\n  {}\n]\n", self.changes.join(",\n  "))
    }

    pub fn len(&self) -> usize {
        self.changes.len()
    }
}

/// Runs `flutter <args>` in `dir` with recording on, keeping `file` up to
/// date after every change.
pub fn run_recording(dir: &Path, args: &[&str], file: &PathBuf) -> Result<()> {
    let file = if file.is_absolute() { file.clone() } else { std::env::current_dir().map(|d| d.join(file)).unwrap_or_else(|_| file.clone()) };
    let mut child = Command::new("flutter")
        .args(args)
        .arg("--dart-define=ELYSIUM_RECORD=true")
        .current_dir(dir)
        .stdout(Stdio::piped())
        .spawn()
        .map_err(|e| CompileError::new(format!("couldn't start flutter (is the Flutter SDK installed?): {}", e)))?;
    let save = |s: &Session| std::fs::write(&file, s.json()).map_err(|e| CompileError::new(format!("couldn't write {}: {}", file.display(), e)));
    let mut session = Session::default();
    save(&session)?;
    println!("Recording the changes to {}", file.display());
    let out = child.stdout.take().expect("piped");
    let mut stdout = std::io::stdout();
    for line in BufReader::new(out).lines() {
        let Ok(line) = line else { break };
        if line.contains("elysium-record ") {
            if session.line(&line) {
                save(&session)?;
            }
            continue;
        }
        let _ = writeln!(stdout, "{}", line);
    }
    let status = child.wait().map_err(|e| CompileError::new(e.to_string()))?;
    println!("Recorded {} change{} in {}", session.len(), if session.len() == 1 { "" } else { "s" }, file.display());
    if status.success() {
        Ok(())
    } else {
        Err(CompileError::new(format!("`flutter {}` failed", args.join(" "))))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_session_from_printed_lines() {
        let mut s = Session::default();
        assert!(!s.line("flutter: some other output"));
        // A change in two pieces, as an iOS run prints them.
        assert!(!s.line("flutter: elysium-record 1 1/2 {\"label\":\"App: dr"));
        assert!(s.line("flutter: elysium-record 1 2/2 aft\"}"));
        assert_eq!(s.json(), "[\n  {\"label\":\"App: draft\"}\n]\n");
        // Typing more prints change 1 again: it replaces it.
        assert!(s.line("elysium-record 1 1/1 {\"label\":\"typed\"}"));
        assert!(s.line("elysium-record 2 1/1 {\"label\":\"add\"}"));
        assert!(s.line("elysium-record 3 1/1 {\"label\":\"tick\"}"));
        assert_eq!(s.len(), 3);
        // Stepped back to 1, then a new change 2: the old 2 and 3 go.
        assert!(s.line("I/flutter ( 4242): elysium-record 2 1/1 {\"label\":\"remove\"}"));
        assert_eq!(s.json(), "[\n  {\"label\":\"typed\"},\n  {\"label\":\"remove\"}\n]\n");
        // A piece without its start is ignored.
        assert!(!s.line("elysium-record 3 2/2 x\"}"));
        assert_eq!(s.len(), 2);
        let v: serde_json::Value = serde_json::from_str(&s.json()).unwrap();
        assert_eq!(v.as_array().unwrap().len(), 2);
    }
}
