use codespan_reporting::diagnostic::{Diagnostic, Label, Severity};
use codespan_reporting::files::SimpleFile;
use codespan_reporting::term;
use termcolor::StandardStream;

pub type Spanned<T> = (T, SourceSpan);

#[derive(Debug, Clone, PartialEq)]
pub struct SourceSpan {
    pub offset: usize,
    pub length: usize,
    /// The file it's in: 0 when unknown, else a number from `sources::parsing`.
    pub file: u32,
}

impl SourceSpan {
    pub fn new(offset: usize, length: usize) -> Self {
        Self { offset: offset + sources::base(), length, file: sources::current() }
    }
}

/// The source files a program was parsed from, so a span (and so generated
/// code) can say which file and line it came from.
pub mod sources {
    use std::cell::{Cell, RefCell};
    use std::path::{Path, PathBuf};

    thread_local! {
        static FILES: RefCell<Vec<(PathBuf, std::rc::Rc<str>)>> = RefCell::new(Vec::new());
        static CURRENT: Cell<u32> = Cell::new(0);
        static BASE: Cell<usize> = Cell::new(0);
    }

    /// Added to every span's offset: where the piece being parsed starts.
    pub fn base() -> usize {
        BASE.with(|b| b.get())
    }

    /// Runs `parse` on a piece of the current file that starts at `offset`
    /// (markup's `{...}`), so its spans are the file's.
    pub fn shifted<T>(offset: usize, parse: impl FnOnce() -> T) -> T {
        let before = BASE.with(|b| b.replace(offset));
        let out = parse();
        BASE.with(|b| b.set(before));
        out
    }

    /// The file being parsed now (0 outside `parsing`).
    pub fn current() -> u32 {
        CURRENT.with(|c| c.get())
    }

    /// Runs `parse` with spans made in it belonging to `path`.
    pub fn parsing<T>(path: &Path, source: &str, parse: impl FnOnce() -> T) -> T {
        let id = FILES.with(|f| {
            let mut f = f.borrow_mut();
            f.push((path.to_path_buf(), std::rc::Rc::from(source)));
            f.len() as u32
        });
        let before = CURRENT.with(|c| c.replace(id));
        let out = shifted(0, parse);
        CURRENT.with(|c| c.set(before));
        out
    }

    /// Runs `parse` on a piece cut out of a file (markup), whose offsets
    /// aren't the file's: its spans say no file rather than a wrong line.
    pub fn unplaced<T>(parse: impl FnOnce() -> T) -> T {
        let before = CURRENT.with(|c| c.replace(0));
        let out = shifted(0, parse);
        CURRENT.with(|c| c.set(before));
        out
    }

    /// File `id`'s path and text.
    pub fn file(id: u32) -> Option<(PathBuf, std::rc::Rc<str>)> {
        if id == 0 {
            return None;
        }
        FILES.with(|f| f.borrow().get(id as usize - 1).cloned())
    }

    /// The file, line and column (both from 1) where `span` starts.
    pub fn locate(span: &super::SourceSpan) -> Option<(PathBuf, usize, usize)> {
        let (path, text) = file(span.file)?;
        let before = &text[..span.offset.min(text.len())];
        let line = before.matches('\n').count() + 1;
        let col = before.rsplit('\n').next().map_or(0, |l| l.chars().count()) + 1;
        Some((path, line, col))
    }
}

#[derive(Debug, Clone)]
pub struct CompileError {
    pub message: String,
    pub span: Option<SourceSpan>,
    pub help: Option<String>,
}

impl CompileError {
    pub fn new(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
            span: None,
            help: None,
        }
    }

    pub fn with_span(message: impl Into<String>, span: SourceSpan) -> Self {
        Self {
            message: message.into(),
            span: Some(span),
            help: None,
        }
    }

    /// Where it is, under the message: the file, line and column, and the
    /// line itself with the spot marked. Empty when it isn't known.
    pub fn place(&self) -> String {
        let Some(span) = &self.span else { return String::new() };
        let Some((path, line, col)) = sources::locate(span) else { return String::new() };
        let Some((_, text)) = sources::file(span.file) else { return String::new() };
        let shown = std::env::current_dir()
            .ok()
            .and_then(|d| path.canonicalize().ok().and_then(|p| p.strip_prefix(d.canonicalize().ok()?).ok().map(|p| p.to_path_buf())))
            .unwrap_or(path);
        let code = text.lines().nth(line - 1).unwrap_or("");
        let rest: String = code.chars().skip(col - 1).collect();
        // Up to the end of the line (a statement may go on to more lines).
        let len = self.span.as_ref().map_or(1, |s| s.length).min(rest.chars().count()).max(1);
        let margin = " ".repeat(line.to_string().len());
        let lead: String = code.chars().take(col - 1).map(|c| if c == '\t' { '\t' } else { ' ' }).collect();
        format!(
            "{m} --> {}:{}:{}\n{m} |\n{} | {}\n{m} | {}{}\n",
            shown.display(),
            line,
            col,
            line,
            code,
            lead,
            "^".repeat(len),
            m = margin
        )
    }

    pub fn with_help(mut self, help: impl Into<String>) -> Self {
        self.help = Some(help.into());
        self
    }

    pub fn emit(&self, source: &str, file_path: &str) {
        let stderr = StandardStream::stderr(termcolor::ColorChoice::Auto);
        let file = SimpleFile::new(file_path, source);

        let mut labels = Vec::new();
        if let Some(span) = &self.span {
            labels.push(
                Label::primary((), span.offset..span.offset + span.length)
                    .with_message(&self.message),
            );
        }

        let mut diagnostic = Diagnostic::new(Severity::Error)
            .with_message(&self.message)
            .with_labels(labels);

        if let Some(help) = &self.help {
            diagnostic = diagnostic.with_notes(vec![format!("help: {}", help)]);
        }

        term::emit(&mut stderr.lock(), &term::Config::default(), &file, &diagnostic)
            .unwrap();
    }
}

pub type Result<T> = std::result::Result<T, CompileError>;
