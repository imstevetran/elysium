//! `elysium fmt`: lay out Elysium source the one way, so a project reads
//! the same whoever wrote it.
//!
//! It only changes whitespace. Each line is indented four spaces for every
//! line above it that left a bracket (`{`, `(`, `[`) open, and in `.elyx`
//! markup a tag open (or a tag's attributes going on to lines of their
//! own); a line that opens two at once (`game.run(..., (dt) -> {`) still
//! adds one level, and a line that starts by closing them (`})`) goes back. Trailing spaces go, runs of blank lines become one, and
//! the file ends with one line break (a file with Windows line breaks
//! keeps them). Lines inside a string or a block
//! comment that spans lines are left exactly as they are, and no line is
//! joined or split (a line break ends a statement). After formatting, the
//! text without its whitespace must be what it was; if it isn't, the file
//! is left alone and that's a bug to report.

const INDENT: &str = "    ";

#[derive(Clone, Copy, PartialEq, Debug)]
enum Kind {
    /// `{`, `(` or `[`, with the character that closes it.
    Bracket(char),
    /// A tag's opening, before its `>` (its attributes).
    TagOpen,
    /// Inside an element, between its tags.
    Element,
}

/// Something open, and the line it was opened on.
#[derive(Clone, Copy, PartialEq, Debug)]
struct Frame {
    kind: Kind,
    line: usize,
}

/// Formatted `source`, or why it can't be.
pub fn format(source: &str, markup: bool) -> Result<String, String> {
    // A file saved with Windows line ends keeps them.
    let crlf = source.contains("\r\n");
    let source = source.replace("\r\n", "\n");
    let lines: Vec<&str> = source.split('\n').collect();
    let mut stack: Vec<Frame> = Vec::new();
    // What the line before ended inside: a string, a backtick string or a
    // block comment (then the next line is left as it is).
    let mut inside: Option<&str> = None;
    let mut out: Vec<String> = Vec::new();
    let mut blank_run = 0;
    for (number, line) in lines.iter().enumerate() {
        let started_inside = inside.is_some();
        let trimmed = line.trim_start_matches([' ', '\t']);
        // How deep: the lines that left something open, after the closers
        // the line starts with.
        let depth = if started_inside { 0 } else { depth_at(trimmed, &stack) };
        scan(line, number, markup, &mut stack, &mut inside);
        if started_inside {
            // Part of a string or comment: exactly as written.
            out.push(line.to_string());
            blank_run = 0;
            continue;
        }
        let body = if inside.is_some() { trimmed.to_string() } else { trimmed.trim_end().to_string() };
        if body.is_empty() {
            blank_run += 1;
            // One blank line at most, and none at the top.
            if blank_run == 1 && !out.is_empty() {
                out.push(String::new());
            }
            continue;
        }
        blank_run = 0;
        out.push(format!("{}{}", INDENT.repeat(depth), body));
    }
    while out.last().is_some_and(|l| l.is_empty()) {
        out.pop();
    }
    let formatted = if out.is_empty() { String::new() } else { out.join("\n") + "\n" };
    let squeeze = |s: &str| s.chars().filter(|c| !c.is_whitespace()).collect::<String>();
    if squeeze(&formatted) != squeeze(&source) {
        return Err("formatting would change more than whitespace (a bug in elysium fmt)".into());
    }
    Ok(if crlf { formatted.replace('\n', "\r\n") } else { formatted })
}

/// The level a line goes at: how many lines left something open, once the
/// closers it starts with (`})`, `} />`, `</Column>`) are taken off.
fn depth_at(trimmed: &str, stack: &[Frame]) -> usize {
    let mut open: Vec<Frame> = stack.to_vec();
    let chars: Vec<char> = trimmed.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        let top = open.last().map(|f| f.kind);
        if c == ' ' || c == '\t' {
            i += 1;
        } else if top == Some(Kind::Bracket(c)) {
            open.pop();
            i += 1;
        } else if top == Some(Kind::TagOpen) && (c == '>' || (c == '/' && chars.get(i + 1) == Some(&'>'))) {
            open.pop();
            i += if c == '/' { 2 } else { 1 };
        } else if top == Some(Kind::Element) && c == '<' && chars.get(i + 1) == Some(&'/') {
            open.pop();
            while i < chars.len() && chars[i] != '>' {
                i += 1;
            }
            i += 1;
        } else {
            break;
        }
    }
    let mut lines: Vec<usize> = open.iter().map(|f| f.line).collect();
    lines.dedup();
    lines.len()
}

/// Follow one line's brackets, tags, strings and comments.
fn scan(line: &str, number: usize, markup: bool, stack: &mut Vec<Frame>, inside: &mut Option<&'static str>) {
    let push = |stack: &mut Vec<Frame>, kind: Kind| stack.push(Frame { kind, line: number });
    let top = |stack: &Vec<Frame>| stack.last().map(|f| f.kind);
    let chars: Vec<char> = line.chars().collect();
    let mut i = 0;
    // The last character that wasn't a space, to tell a tag from `a<b`.
    let mut before = ' ';
    while i < chars.len() {
        let c = chars[i];
        let next = chars.get(i + 1).copied().unwrap_or('\0');
        match *inside {
            Some("\"") => {
                if c == '\\' {
                    i += 2;
                    continue;
                }
                if c == '"' {
                    *inside = None;
                }
                i += 1;
                continue;
            }
            Some("`") => {
                if c == '\\' {
                    i += 2;
                    continue;
                }
                if c == '`' {
                    *inside = None;
                }
                i += 1;
                continue;
            }
            Some(_) => {
                if c == '*' && next == '/' {
                    *inside = None;
                    i += 2;
                } else {
                    i += 1;
                }
                continue;
            }
            None => {}
        }
        match c {
            '"' => *inside = Some("\""),
            '`' => *inside = Some("`"),
            '/' if next == '/' => return,
            '/' if next == '*' => {
                *inside = Some("*/");
                i += 2;
                continue;
            }
            '{' => push(stack, Kind::Bracket('}')),
            '(' => push(stack, Kind::Bracket(')')),
            '[' => push(stack, Kind::Bracket(']')),
            '}' | ')' | ']' => {
                if top(stack) == Some(Kind::Bracket(c)) {
                    stack.pop();
                }
            }
            '<' if markup && next == '/' && top(stack) == Some(Kind::Element) => {
                // `</Name>`: the element ends.
                stack.pop();
                while i < chars.len() && chars[i] != '>' {
                    i += 1;
                }
            }
            // (Right after text, a capital starts a tag: `"Why. "<Span>`.)
            '<' if markup && next.is_ascii_alphabetic() && !(before.is_alphanumeric() || matches!(before, '_' | ')' | ']') || (before == '"' && !next.is_ascii_uppercase())) => push(stack, Kind::TagOpen),
            '/' if next == '>' && top(stack) == Some(Kind::TagOpen) => {
                stack.pop();
                i += 2;
                before = '>';
                continue;
            }
            '>' if top(stack) == Some(Kind::TagOpen) => {
                stack.pop();
                push(stack, Kind::Element);
            }
            _ => {}
        }
        if !c.is_whitespace() {
            before = c;
        }
        i += 1;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn indents_by_brackets_and_keeps_strings() {
        let messy = "func main() {\n  let xs = [\n1,\n      2]\n\n\n\n    if true {   \n print(\"a  {b\")\n        }\n}\n\n";
        assert_eq!(format(messy, false).unwrap(), "func main() {\n    let xs = [\n        1,\n        2]\n\n    if true {\n        print(\"a  {b\")\n    }\n}\n");
        // A string over two lines is kept as written.
        let multi = "func main() {\n  let s = \"one\n  two  \"\n}\n";
        assert_eq!(format(multi, false).unwrap(), "func main() {\n    let s = \"one\n  two  \"\n}\n");
        // Comments don't count their brackets.
        assert_eq!(format("func f() { // {\n}\n", false).unwrap(), "func f() { // {\n}\n");
    }

    #[test]
    fn indents_markup_by_its_tags() {
        let messy = "component C {\nrender {\n<Column spacing={8}>\n<Text>\"Hi\"</Text>\n<Button\nlabel=\"Go\"\nonClick={go()}\n/>\n</Column>\n}\n}\n";
        assert_eq!(
            format(messy, true).unwrap(),
            "component C {\n    render {\n        <Column spacing={8}>\n            <Text>\"Hi\"</Text>\n            <Button\n                label=\"Go\"\n                onClick={go()}\n            />\n        </Column>\n    }\n}\n"
        );
        // A comparison or a generic isn't a tag.
        assert_eq!(format("func f(a: List<Int>) {\nif a.length <b {\n}\n}\n", true).unwrap(), "func f(a: List<Int>) {\n    if a.length <b {\n    }\n}\n");
    }

    #[test]
    fn two_brackets_on_one_line_are_one_level() {
        let src = "func main() {\ngame.run(\"x\", 1, 2, (dt) -> {\ndraw()\n})\n}\n";
        assert_eq!(format(src, false).unwrap(), "func main() {\n    game.run(\"x\", 1, 2, (dt) -> {\n        draw()\n    })\n}\n");
        let spans = "<Column>\n<Text>\"Why \"<Span bold={true}>\"this\"</Span></Text>\n<Text>\"b\"</Text>\n</Column>\n";
        assert_eq!(format(spans, true).unwrap(), "<Column>\n    <Text>\"Why \"<Span bold={true}>\"this\"</Span></Text>\n    <Text>\"b\"</Text>\n</Column>\n");
        let tag = "<Column>\n<Button label=\"a\" onClick={\nn = 0\n} />\n</Column>\n";
        assert_eq!(format(tag, true).unwrap(), "<Column>\n    <Button label=\"a\" onClick={\n        n = 0\n    } />\n</Column>\n");
    }

    #[test]
    fn windows_line_breaks_stay() {
        let src = "func main() {\r\nprint(1)\r\n}\r\n";
        assert_eq!(format(src, false).unwrap(), "func main() {\r\n    print(1)\r\n}\r\n");
        assert_eq!(format("func main() {\r\n    print(1)\r\n}\r\n", false).unwrap(), "func main() {\r\n    print(1)\r\n}\r\n");
    }

    #[test]
    fn formatting_twice_changes_nothing() {
        let once = format("func main() {\nprint(1)\n}", false).unwrap();
        assert_eq!(format(&once, false).unwrap(), once);
    }
}
