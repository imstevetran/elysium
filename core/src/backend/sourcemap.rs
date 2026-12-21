//! Source maps for generated JavaScript (plan item 11): a backend marks
//! where each statement's code starts with `mark`; `finish` takes the marks
//! out and gives back the code and a version 3 source map pointing at the
//! `.ely` / `.elyx` lines, so Node and browsers report crashes there.

use crate::error::{sources, SourceSpan};
use std::path::{Path, PathBuf};

const START: char = '\u{1}';
const END: char = '\u{2}';

/// Marks kept while the code is written.
#[derive(Default)]
pub struct Marks {
    spans: Vec<SourceSpan>,
}

impl Marks {
    /// The text to put where `span`'s code starts.
    pub fn mark(&mut self, span: &SourceSpan) -> String {
        if span.file == 0 {
            // Code from somewhere this can't place: lines after it stay unmapped.
            return format!("{START}-{END}");
        }
        self.spans.push(span.clone());
        format!("{START}{}{END}", self.spans.len() - 1)
    }
}

/// How to name the sources in the map.
#[derive(Clone, Copy)]
pub enum Names<'a> {
    /// Absolute paths (a program Node runs here: its errors name the files).
    Absolute,
    /// Relative to this folder (a page you serve: no paths of this computer).
    RelativeTo(&'a Path),
}

impl Names<'_> {
    /// A copy, for another file of the same build.
    pub fn again(&self) -> Self {
        *self
    }
}

pub struct Mapped {
    pub code: String,
    /// The source map as JSON (`None` when nothing was marked).
    pub map: Option<String>,
}

/// Takes the marks out of `code` and makes its source map.
pub fn finish(code: &str, marks: &Marks, names: Names) -> Mapped {
    if !code.contains(START) {
        return Mapped { code: code.to_string(), map: None };
    }
    let mut out = String::with_capacity(code.len());
    let mut files: Vec<u32> = Vec::new();
    let mut mappings = String::new();
    // Relative fields of the last segment written.
    let (mut p_src, mut p_line, mut p_col) = (0i64, 0i64, 0i64);
    // The place the current line continues, when it has no mark of its own.
    let mut current: Option<(usize, usize, usize)> = None;
    for (i, line) in code.split('\n').enumerate() {
        if i > 0 {
            out.push('\n');
            mappings.push(';');
        }
        // This line's marks: the column of each and the place it stands for.
        let mut segs: Vec<(usize, Option<(usize, usize, usize)>)> = Vec::new();
        let mut text = String::with_capacity(line.len());
        let mut col16 = 0usize;
        let mut rest = line;
        while let Some(at) = rest.find(START) {
            let Some(end) = rest[at + 1..].find(END).map(|e| at + 1 + e) else { break };
            let before = &rest[..at];
            text.push_str(before);
            col16 += before.encode_utf16().count();
            let place = rest[at + 1..end].parse::<usize>().ok().and_then(|n| marks.spans.get(n)).and_then(|s| {
                let (_, line, col) = sources::locate(s)?;
                let f = files.iter().position(|&f| f == s.file).unwrap_or_else(|| {
                    files.push(s.file);
                    files.len() - 1
                });
                Some((f, line - 1, col - 1))
            });
            segs.push((col16, place));
            rest = &rest[end + 1..];
        }
        text.push_str(rest);
        // Without a mark where its code starts, a line continues the code before it.
        let marked_at_start = segs.first().map_or(false, |(c, _)| text.encode_utf16().take(*c).all(|u| u == b' ' as u16 || u == b'\t' as u16));
        let mut line_segs: Vec<(usize, (usize, usize, usize))> = Vec::new();
        if !marked_at_start {
            if let Some(p) = current {
                line_segs.push((0, p));
            }
        }
        line_segs.extend(segs.iter().filter_map(|(c, p)| p.map(|p| (*c, p))));
        if let Some((_, p)) = segs.last() {
            current = *p;
        }
        let mut p_gen = 0i64;
        for (k, (c, (f, l, sc))) in line_segs.iter().enumerate() {
            if k > 0 {
                mappings.push(',');
            }
            for v in [*c as i64 - p_gen, *f as i64 - p_src, *l as i64 - p_line, *sc as i64 - p_col] {
                vlq(&mut mappings, v);
            }
            p_gen = *c as i64;
            p_src = *f as i64;
            p_line = *l as i64;
            p_col = *sc as i64;
        }
        out.push_str(&text);
    }
    let mut paths = Vec::new();
    let mut contents = Vec::new();
    for id in &files {
        let (path, text) = sources::file(*id).expect("a marked file");
        let name = match names {
            Names::Absolute => path.canonicalize().unwrap_or(path.clone()).to_string_lossy().to_string(),
            Names::RelativeTo(dir) => relative(&path, dir),
        };
        paths.push(serde_json::Value::String(name));
        contents.push(serde_json::Value::String(text.to_string()));
    }
    let map = serde_json::json!({
        "version": 3,
        "sources": paths,
        "sourcesContent": contents,
        "names": [],
        "mappings": mappings,
    });
    Mapped { code: out, map: Some(map.to_string()) }
}

/// For targets without source maps (Dart): the code without its marks, the
/// files, and where each run of lines comes from, as
/// `(first generated line, file, source line)`, lines counted from 1. A
/// run lasts until the next one; `file` is `None` where code can't be placed.
pub struct Lines {
    pub code: String,
    pub files: Vec<String>,
    /// The files' ids (`sources`), in the same order.
    pub ids: Vec<u32>,
    pub runs: Vec<(usize, Option<usize>, usize)>,
}

/// Takes the marks out of `code` and says which source line each line is.
pub fn lines(code: &str, marks: &Marks, names: Names) -> Lines {
    let mut out = String::with_capacity(code.len());
    let mut ids: Vec<u32> = Vec::new();
    let mut runs: Vec<(usize, Option<usize>, usize)> = Vec::new();
    // The place the current line continues, when it has no mark of its own.
    let mut current: Option<(usize, usize)> = None;
    for (i, line) in code.split('\n').enumerate() {
        if i > 0 {
            out.push('\n');
        }
        let mut text = String::with_capacity(line.len());
        let mut first: Option<Option<(usize, usize)>> = None;
        let mut last: Option<Option<(usize, usize)>> = None;
        let mut rest = line;
        while let Some(at) = rest.find(START) {
            let Some(end) = rest[at + 1..].find(END).map(|e| at + 1 + e) else { break };
            text.push_str(&rest[..at]);
            let place = rest[at + 1..end].parse::<usize>().ok().and_then(|n| marks.spans.get(n)).and_then(|s| {
                let (_, line, _) = sources::locate(s)?;
                let f = ids.iter().position(|&f| f == s.file).unwrap_or_else(|| {
                    ids.push(s.file);
                    ids.len() - 1
                });
                Some((f, line))
            });
            // A mark after code on the line doesn't change where the line starts.
            if first.is_none() && text.trim().is_empty() {
                first = Some(place);
            }
            last = Some(place);
            rest = &rest[end + 1..];
        }
        text.push_str(rest);
        let here = first.unwrap_or(current);
        if let Some(l) = last {
            current = l;
        }
        let run = (i + 1, here.map(|(f, _)| f), here.map_or(0, |(_, l)| l));
        if runs.last().map_or(true, |r| (r.1, r.2) != (run.1, run.2)) {
            runs.push(run);
        }
        out.push_str(&text);
    }
    let files = ids
        .iter()
        .map(|id| {
            let (path, _) = sources::file(*id).expect("a marked file");
            match names {
                Names::Absolute => path.canonicalize().unwrap_or(path.clone()).to_string_lossy().to_string(),
                Names::RelativeTo(dir) => relative(&path, dir),
            }
        })
        .collect();
    Lines { code: out, files, runs, ids }
}

impl Lines {
    /// The place of line `line` of the code (from 0): (file, line from 0).
    pub fn place(&self, line: usize) -> Option<(usize, usize)> {
        let i = self.runs.partition_point(|r| r.0 <= line + 1);
        let r = self.runs.get(i.checked_sub(1)?)?;
        Some((r.1?, r.2.checked_sub(1)?))
    }

    /// A version 3 source map for code made from this code (minified), given
    /// each of its places as (line, column, line of this code), all from 0.
    pub fn map_for(&self, points: &[(u32, u32, usize)]) -> String {
        let mut mappings = String::new();
        let (mut p_src, mut p_line) = (0i64, 0i64);
        let mut gen_line = 0u32;
        let mut p_gen = 0i64;
        let mut first_on_line = true;
        for &(line, col, from) in points {
            let Some((f, l)) = self.place(from) else { continue };
            while gen_line < line {
                mappings.push(';');
                gen_line += 1;
                p_gen = 0;
                first_on_line = true;
            }
            if !first_on_line {
                mappings.push(',');
            }
            first_on_line = false;
            for v in [col as i64 - p_gen, f as i64 - p_src, l as i64 - p_line, 0] {
                vlq(&mut mappings, v);
            }
            p_gen = col as i64;
            p_src = f as i64;
            p_line = l as i64;
        }
        let contents: Vec<serde_json::Value> = self.ids.iter().map(|id| serde_json::Value::String(sources::file(*id).map(|(_, t)| t.to_string()).unwrap_or_default())).collect();
        serde_json::json!({
            "version": 3,
            "sources": self.files,
            "sourcesContent": contents,
            "names": [],
            "mappings": mappings,
        })
        .to_string()
    }
}

fn relative(path: &Path, dir: &Path) -> String {
    // Windows writes a found path as `\\?\D:\...` and a joined one as
    // `D:\...`: both are put the second way, so they can be compared.
    let plain = |p: PathBuf| match p.to_str().and_then(|s| s.strip_prefix(r"\\?\")) {
        Some(rest) if !rest.starts_with("UNC") => PathBuf::from(rest),
        _ => p,
    };
    let full = |p: &Path| plain(p.canonicalize().unwrap_or_else(|_| std::env::current_dir().map(|d| d.join(p)).unwrap_or(p.to_path_buf())));
    let (path, dir) = (full(path), full(dir));
    match path.strip_prefix(&dir) {
        Ok(p) => p.to_string_lossy().replace('\\', "/"),
        Err(_) => {
            // Outside the folder: up from it as far as they share.
            let (p, d): (Vec<_>, Vec<_>) = (path.components().collect(), dir.components().collect());
            let same = p.iter().zip(&d).take_while(|(a, b)| a == b).count();
            let mut parts: Vec<String> = std::iter::repeat("..".to_string()).take(d.len() - same).collect();
            parts.extend(p[same..].iter().map(|c| c.as_os_str().to_string_lossy().to_string()));
            parts.join("/")
        }
    }
}

/// A base64 VLQ number, as source maps write them.
fn vlq(out: &mut String, v: i64) {
    const B64: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut n = if v < 0 { ((-v) << 1) | 1 } else { v << 1 } as u64;
    loop {
        let mut digit = (n & 31) as usize;
        n >>= 5;
        if n > 0 {
            digit |= 32;
        }
        out.push(B64[digit] as char);
        if n == 0 {
            break;
        }
    }
}

/// `data:` URL of a map, for a script that carries its own.
pub fn inline(map: &str) -> String {
    format!("//# sourceMappingURL=data:application/json;base64,{}", base64(map.as_bytes()))
}

fn base64(b: &[u8]) -> String {
    const B64: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut s = String::with_capacity(b.len() * 4 / 3 + 4);
    for c in b.chunks(3) {
        let n = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
        for i in 0..4 {
            if i <= c.len() {
                s.push(B64[(n >> (18 - 6 * i) & 63) as usize] as char);
            } else {
                s.push('=');
            }
        }
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vlq_and_base64() {
        let mut s = String::new();
        for v in [0, 1, -1, 16, 123] {
            vlq(&mut s, v);
        }
        assert_eq!(s, "ACDgB2H");
        assert_eq!(base64(b"Man"), "TWFu");
        assert_eq!(base64(b"Ma"), "TWE=");
    }

    #[test]
    fn marks_become_a_map() {
        let src = "func f() {\n    let a = 1\n    print(a)\n}\n";
        let (s1, s2) = sources::parsing(Path::new("m.ely"), src, || (SourceSpan::new(15, 9), SourceSpan::new(29, 8)));
        let mut marks = Marks::default();
        let code = format!("// runtime\nfunction f() {{\n{}  let a = 1;\n{}  print(\n    a);\n}}\n", marks.mark(&s1), marks.mark(&s2));
        let m = finish(&code, &marks, Names::RelativeTo(Path::new(".")));
        assert!(!m.code.contains(START));
        assert!(m.code.starts_with("// runtime\nfunction f() {\n  let a = 1;\n"));
        let map: serde_json::Value = serde_json::from_str(&m.map.unwrap()).unwrap();
        assert_eq!(map["sources"][0], "m.ely");
        // Lines 3, 4 and 5 (the continued call) map to lines 2, 3 and 3; col 5.
        assert_eq!(map["mappings"], ";;AACI;AACA;AAAA;AAAA;AAAA");
    }

    #[test]
    fn marks_become_line_runs() {
        let src = "func f() {\n    let a = 1\n    print(a)\n}\n";
        let (s1, s2) = sources::parsing(Path::new("m.ely"), src, || (SourceSpan::new(15, 9), SourceSpan::new(29, 8)));
        let mut marks = Marks::default();
        let code = format!("// runtime\nvoid f() {{\n{}  var a = 1;\n{}  print(\n    a);\n}}\n", marks.mark(&s1), marks.mark(&s2));
        let l = lines(&code, &marks, Names::RelativeTo(Path::new(".")));
        assert!(l.code.starts_with("// runtime\nvoid f() {\n  var a = 1;\n"));
        assert_eq!(l.files, ["m.ely"]);
        // Lines 1-2 aren't placed; 3 is line 2; 4 and the call going on (5, 6, 7) are line 3.
        assert_eq!(l.runs, [(1, None, 0), (3, Some(0), 2), (4, Some(0), 3)]);
    }
}
