//! `elysium fmt`: lay out Elysium source the one way, so a project reads
//! the same whoever wrote it.
//!
//! It only changes whitespace. Each line is indented four spaces for every
//! line above it that left a bracket (`{`, `(`, `[`) open, and in `.elyx`
//! markup a tag open (or a tag's attributes going on to lines of their
//! own); a line that opens two at once (`game.run(..., (dt) -> {`) still
//! adds one level, and a line that starts by closing them (`})`) goes back. Trailing spaces go, runs of blank lines become one, and
//! the file ends with one line break (a file with Windows line breaks
//! keeps them).
//!
//! Within a line of code, runs of spaces become one, a binary operator
//! (`=`, `==`, `+`, `&&`, `->`, ...) has a space on each side, and a `{`
//! has one before it (`main() {`). `<` and `>` are left as written (they
//! may be a type's `List<Int>`), and so are markup lines and the spaces
//! before a comment. A `}` that ends a line of code and closes a bracket
//! opened on a line above goes on a line of its own (`print(x)}`). Lines
//! inside a string or a block comment that spans lines are left exactly as
//! they are, and no other line is joined or split (a line break ends a
//! statement). After formatting, the text without its whitespace must be
//! what it was; if it isn't, the file is left alone and that's a bug to
//! report.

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
        let before = stack.clone();
        scan(line, number, markup, &mut stack, &mut inside);
        if started_inside {
            // Part of a string or comment: exactly as written.
            out.push(line.to_string());
            blank_run = 0;
            continue;
        }
        let mut body = if inside.is_some() { trimmed.to_string() } else { trimmed.trim_end().to_string() };
        // A line of code (not one going on into a string or a comment, nor
        // markup): its spaces, and a `}` after code on a line of its own.
        let code = inside.is_none() && !(markup && (before.last().is_some_and(|f| f.kind != Kind::Bracket('}')) || has_tag(&body)));
        if code {
            body = space(&body);
            if let Some((head, tail)) = closer_after_code(&body, number, markup, &before) {
                let mut mid = before.clone();
                let mut none = None;
                scan(&head, number, markup, &mut mid, &mut none);
                blank_run = 0;
                out.push(format!("{}{}", INDENT.repeat(depth), head));
                out.push(format!("{}{}", INDENT.repeat(depth_at(&tail, &mid)), tail));
                continue;
            }
        }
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

/// Whether a line of markup holds a tag (`<Text>`, `</Column>`).
fn has_tag(line: &str) -> bool {
    let c: Vec<char> = line.chars().collect();
    (0..c.len()).any(|i| c[i] == '<' && c.get(i + 1).is_some_and(|n| n.is_ascii_alphabetic() || *n == '/'))
}

/// Words after which a `-` or `+` is a sign, not a sum (`return -1`).
const SIGN_AFTER: &[&str] = &["return", "case", "in", "if", "else", "while", "for", "let", "var", "throw", "match", "await", "when", "expect", "and", "or", "not", "yield", "then"];

/// One line of code with its spaces made regular: runs of spaces become
/// one, binary operators get a space each side, and `{` one before it.
/// Strings, comments and the spaces before a comment stay as written.
fn space(line: &str) -> String {
    const OPS: &[&str] = &["==", "!=", "<=", ">=", "+=", "-=", "*=", "/=", "&&", "||", "??", "->", "=>", "=", "+", "-", "*", "/", "%"];
    let c: Vec<char> = line.chars().collect();
    let mut out = String::new();
    // A space is owed before the next thing; spaces just after an operator are dropped.
    let mut owed = false;
    let mut after_op = false;
    // The word being read, and the last one read (for `return -1`, `1e-5`).
    let mut word = String::new();
    let mut last_word = String::new();
    let mut i = 0;
    while i < c.len() {
        let ch = c[i];
        if ch == ' ' || ch == '\t' {
            let mut j = i;
            while j < c.len() && (c[j] == ' ' || c[j] == '\t') {
                j += 1;
            }
            if j + 1 < c.len() && c[j] == '/' && (c[j + 1] == '/' || c[j + 1] == '*') {
                // Spaces before a comment, as they are.
                out.extend(&c[i..j]);
                owed = false;
                after_op = false;
            } else if !after_op && !out.is_empty() {
                owed = true;
            }
            if !word.is_empty() {
                last_word = std::mem::take(&mut word);
            }
            i = j;
            continue;
        }
        let pay = |out: &mut String, owed: &mut bool| {
            if *owed {
                out.push(' ');
                *owed = false;
            }
        };
        // A string, as written.
        if ch == '"' || ch == '`' {
            pay(&mut out, &mut owed);
            after_op = false;
            let mut j = i + 1;
            while j < c.len() && c[j] != ch {
                j += if c[j] == '\\' { 2 } else { 1 };
            }
            let end = (j + 1).min(c.len());
            out.extend(&c[i..end]);
            last_word = String::from("\"");
            word.clear();
            i = end;
            continue;
        }
        // A comment, as written, to the end (or its `*/`).
        if ch == '/' && (c.get(i + 1) == Some(&'/') || c.get(i + 1) == Some(&'*')) {
            pay(&mut out, &mut owed);
            if c[i + 1] == '/' {
                out.extend(&c[i..]);
                break;
            }
            let mut j = i + 2;
            while j + 1 < c.len() && !(c[j] == '*' && c[j + 1] == '/') {
                j += 1;
            }
            let end = (j + 2).min(c.len());
            out.extend(&c[i..end]);
            after_op = false;
            i = end;
            continue;
        }
        if ch.is_alphanumeric() || ch == '_' {
            pay(&mut out, &mut owed);
            after_op = false;
            word.push(ch);
            out.push(ch);
            i += 1;
            continue;
        }
        if !word.is_empty() {
            last_word = std::mem::take(&mut word);
        }
        let op = OPS.iter().find(|o| c[i..].starts_with(&o.chars().collect::<Vec<_>>()));
        if let Some(op) = op {
            let n = op.chars().count();
            // Not part of a longer operator of another kind (`..`, `?.`, `=<`, `<-`).
            let next = c.get(i + n).copied().unwrap_or(' ');
            let prev = out.trim_end().chars().last();
            let after_value = prev.is_some_and(|p| p.is_alphanumeric() || matches!(p, '_' | ')' | ']' | '"' | '`' | '?'));
            let number_exp = last_word.chars().next().is_some_and(|d| d.is_ascii_digit()) && last_word.ends_with(['e', 'E']) && !owed;
            let sign = matches!(*op, "-" | "+" | "*" | "/" | "%") && (after_op || !after_value || number_exp || SIGN_AFTER.contains(&last_word.as_str()) && prev.is_some_and(|p| p.is_alphanumeric()));
            let glued = matches!(next, '=' | '<' | '>' | '.' | '&' | '|') && *op != "->" && *op != "=>" || prev == Some('.') || prev == Some('!');
            if !sign && !glued && prev.is_some() {
                while out.ends_with(' ') {
                    out.pop();
                }
                out.push(' ');
                out.push_str(op);
                out.push(' ');
                owed = false;
                after_op = true;
                last_word.clear();
                i += n;
                continue;
            }
            pay(&mut out, &mut owed);
            out.push_str(op);
            after_op = false;
            last_word.clear();
            i += n;
            continue;
        }
        if ch == '{' && !owed && out.chars().last().is_some_and(|p| p.is_alphanumeric() || matches!(p, '_' | ')' | ']')) {
            out.push(' ');
        }
        pay(&mut out, &mut owed);
        after_op = false;
        out.push(ch);
        last_word.clear();
        i += 1;
    }
    out.trim_end().to_string()
}

/// A line of code ending in `}`s (and `)`s, `]`s after them) that close
/// brackets opened on lines above, with code before them: the code and
/// the closers, to go on two lines (`print(x)}`).
fn closer_after_code(line: &str, number: usize, markup: bool, before: &[Frame]) -> Option<(String, String)> {
    let c: Vec<char> = line.chars().collect();
    // (A line with a comment is left whole: its `}` may be the comment's.)
    let mut quote = None;
    for i in 0..c.len() {
        match quote {
            Some(q) if c[i] == q && (i == 0 || c[i - 1] != '\\') => quote = None,
            Some(_) => {}
            None if c[i] == '"' || c[i] == '`' => quote = Some(c[i]),
            None if c[i] == '/' && matches!(c.get(i + 1), Some('/') | Some('*')) => return None,
            None => {}
        }
    }
    let mut start = c.len();
    while start > 0 && matches!(c[start - 1], '}' | ')' | ']' | ' ') {
        start -= 1;
    }
    while start < c.len() && c[start] != '}' {
        start += 1;
    }
    if start >= c.len() {
        return None;
    }
    let head: String = c[..start].iter().collect::<String>().trim_end().to_string();
    let tail: String = c[start..].iter().collect::<String>().trim().to_string();
    if head.is_empty() {
        return None;
    }
    let mut stack = before.to_vec();
    let mut inside = None;
    scan(&head, number, markup, &mut stack, &mut inside);
    if inside.is_some() {
        return None;
    }
    for ch in tail.chars().filter(|ch| *ch != ' ') {
        match stack.last() {
            Some(f) if f.kind == Kind::Bracket(ch) && f.line < number => {
                stack.pop();
            }
            _ => return None,
        }
    }
    Some((head, tail))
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
    fn spaces_within_a_line() {
        // The issue's file: one space before `{`, around `=`, and the `}` on its own line.
        assert_eq!(format("func main()   {\nlet x=1\n    print(x)}\n", false).unwrap(), "func main() {\n    let x = 1\n    print(x)\n}\n");
        let src = "let y=a+b*-2\nlet z = f(-1, [x-1])\nreturn -1\nlet e = 1e-5\nif a==b&&c!=d||e??f {\n}\nlet g=(x)->x*2\nlet t: List<Int> =[]\n";
        let want = "let y = a + b * -2\nlet z = f(-1, [x - 1])\nreturn -1\nlet e = 1e-5\nif a == b && c != d || e ?? f {\n}\nlet g = (x) -> x * 2\nlet t: List<Int> = []\n";
        assert_eq!(format(src, false).unwrap(), want);
        // Strings and comments as written, and the spaces before a comment.
        assert_eq!(format("let s=\"a=b  c\"   // x=1\n", false).unwrap(), "let s = \"a=b  c\"   // x=1\n");
        assert_eq!(format("print(a ?? -1)\nlet q = 2 * -x\n// { \"key\": value }\n", false).unwrap(), "print(a ?? -1)\nlet q = 2 * -x\n// { \"key\": value }\n");
        assert_eq!(format("let r = a?.b ?? 0\nlet n = xs[0..2]\nlet k = x!\nlet m = !y\n", false).unwrap(), "let r = a?.b ?? 0\nlet n = xs[0..2]\nlet k = x!\nlet m = !y\n");
        // `}` closing this line's own bracket stays; so does `2]` closing a list.
        assert_eq!(format("let v = if c { 1 } else { 2 }\n", false).unwrap(), "let v = if c { 1 } else { 2 }\n");
        // Markup lines aren't touched: `label="Go"` keeps its `=`. (A `}`
        // that goes on to end its tag, `} />`, stays where it is.)
        let ui = "component C {\nrender {\n<Button label=\"Go\" onClick={\nn=n+1} />\n}\n}\n";
        assert_eq!(format(ui, true).unwrap(), "component C {\n    render {\n        <Button label=\"Go\" onClick={\n            n = n + 1} />\n    }\n}\n");
    }

    #[test]
    fn formatting_twice_changes_nothing() {
        let once = format("func main() {\nprint(1)\n}", false).unwrap();
        assert_eq!(format(&once, false).unwrap(), once);
    }
}
