use logos::Logos;

/// The rest of a `"..."` after its opening quote: up to the closing one,
/// with backslash escapes. None if it never ends.
fn string_literal(lex: &mut logos::Lexer<Token>) -> Option<String> {
    let rest = lex.remainder().as_bytes();
    let mut i = 0;
    while i < rest.len() {
        match rest[i] {
            b'"' => {
                // A line break in the file is "\n" however the file was
                // saved (Windows saves "\r\n"); a written `\r` stays.
                let body = lex.remainder()[..i].replace("\r\n", "\n");
                let text = unescape(&body);
                lex.bump(i + 1);
                return Some(text);
            }
            b'\\' => i += 2,
            _ => i += 1,
        }
    }
    None
}

/// Turn the escapes in a double-quoted string into the characters they stand for:
/// `\n`, `\t`, `\r`, `\0`, `\\`, `\"`, `\'`, `\u{1F600}`. Unknown escapes stay as written.
pub fn unescape(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut chars = raw.chars().peekable();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match chars.next() {
            Some('n') => out.push('\n'),
            Some('t') => out.push('\t'),
            Some('r') => out.push('\r'),
            Some('0') => out.push('\0'),
            Some('\\') => out.push('\\'),
            Some('"') => out.push('"'),
            Some('\'') => out.push('\''),
            Some('u') if chars.peek() == Some(&'{') => {
                chars.next();
                let hex: String = chars.by_ref().take_while(|c| *c != '}').collect();
                match u32::from_str_radix(&hex, 16).ok().and_then(char::from_u32) {
                    Some(ch) => out.push(ch),
                    None => {
                        out.push_str("\\u{");
                        out.push_str(&hex);
                        out.push('}');
                    }
                }
            }
            Some(other) => {
                out.push('\\');
                out.push(other);
            }
            None => out.push('\\'),
        }
    }
    out
}

#[derive(Logos, Debug, Clone, PartialEq)]
pub enum Token {
    // Keywords
    #[token("let")]
    Let,
    #[token("var")]
    Var,
    #[token("func")]
    Func,
    #[token("if")]
    If,
    #[token("else")]
    Else,
    #[token("then")]
    Then,
    #[token("for")]
    For,
    #[token("in")]
    In,
    #[token("while")]
    While,
    #[token("break")]
    Break,
    #[token("continue")]
    Continue,
    #[token("return")]
    Return,
    #[token("match")]
    Match,
    #[token("case")]
    Case,
    #[token("try")]
    Try,
    #[token("catch")]
    Catch,
    #[token("finally")]
    Finally,
    #[token("async")]
    Async,
    #[token("await")]
    Await,
    #[token("spawn")]
    Spawn,
    #[token("throw")]
    Throw,
    #[token("throws")]
    Throws,
    #[token("class")]
    Class,
    #[token("init")]
    Init,
    #[token("enum")]
    Enum,
    #[token("component")]
    Component,
    #[token("state")]
    State,
    #[token("bc")]
    Bc,
    #[token("because")]
    Because,
    #[token("only")]
    Only,
    #[token("unsafe")]
    Unsafe,
    #[token("weak")]
    Weak,
    #[token("unowned")]
    Unowned,
    #[token("typealias")]
    Typealias,
    #[token("import")]
    Import,
    #[token("as")]
    As,
    #[token("true")]
    True,
    #[token("false")]
    False,
    #[token("nil")]
    Nil,
    #[token("do")]
    Do,
    #[token("render")]
    Render,
    #[token("extension")]
    Extension,

    // Testing keywords
    #[token("spec")]
    Spec,
    #[token("feat")]
    Feat,
    #[token("expect")]
    Expect,
    #[token("todo")]
    Todo,
    #[token("question")]
    KwQuestion,
    #[token("bench")]
    Bench,
    #[token("bm")]
    Bm,
    #[token("stub")]
    Stub,
    #[token("switch")]
    Switch,
    #[token("private")]
    Private,
    #[token("lazy")]
    Lazy,
    #[token("parallel")]
    Parallel,
    #[token("schedule")]
    Schedule,
    #[token("wait")]
    Wait,
    #[token("worker")]
    Worker,
    #[token("is")]
    Is,
    #[token("seal")]
    Seal,

    // Literals
    #[regex("[0-9]+", |lex| lex.slice().parse().ok())]
    // A sensor's address, a register, a bit mask: 0x23, 0b1010_0000.
    #[regex("0x[0-9a-fA-F][0-9a-fA-F_]*", |lex| i64::from_str_radix(&lex.slice()[2..].replace('_', ""), 16).ok())]
    #[regex("0b[01][01_]*", |lex| i64::from_str_radix(&lex.slice()[2..].replace('_', ""), 2).ok())]
    IntLiteral(i64),
    #[regex("[0-9]+\\.[0-9]+([eE][+-]?[0-9]+)?", |lex| lex.slice().parse().ok())]
    #[regex("[0-9]+[eE][+-]?[0-9]+", |lex| lex.slice().parse().ok())]
    FloatLiteral(f64),
    // Scanned by hand: the generated matcher goes one call deeper per
    // character, and a long string (a JSON file's) ran out of stack.
    #[token("\"", string_literal)]
    StringLiteral(String),
    /// Backtick strings: multi-line, can contain " but not backticks.
    /// E.g. `{"key": "value", "nested": [1, 2]}`
    #[regex(r#"`[^`]*`"#, |lex| {
        let s = lex.slice();
        Some(s[1..s.len()-1].replace("\r\n", "\n"))
    })]
    BacktickString(String),
    #[regex(r#"'[^']'"#, |lex| {
        let s = lex.slice().as_bytes();
        Some(s[1] as char)
    })]
    CharLiteral(char),

    // Identifiers
    #[regex("[a-zA-Z_][a-zA-Z0-9_]*", |lex| Some(lex.slice().to_string()))]
    Identifier(String),

    // Operators and punctuation
    #[token("=")]
    Assign,
    #[token("+")]
    Plus,
    #[token("-")]
    Minus,
    #[token("*")]
    Star,
    #[token("/")]
    Slash,
    #[token("%")]
    Percent,
    #[token("==")]
    EqEq,
    #[token("!=")]
    NotEq,
    #[token("<")]
    Lt,
    #[token(">")]
    Gt,
    #[token("<=")]
    LtEq,
    #[token(">=")]
    GtEq,
    #[token("&&")]
    #[token("and")]
    AndAnd,
    #[token("||")]
    #[token("or")]
    OrOr,
    #[token("!")]
    Bang,
    #[token("->")]
    #[token("=>")]
    Arrow,
    #[token(".")]
    Dot,
    #[token(",")]
    Comma,
    #[token(":")]
    Colon,
    #[token(";")]
    Semicolon,
    #[token("(")]
    LParen,
    #[token(")")]
    RParen,
    #[token("[")]
    LBracket,
    #[token("]")]
    RBracket,
    #[token("{")]
    LBrace,
    #[token("}")]
    RBrace,
    #[token("|")]
    Pipe,
    #[token("?")]
    Question,
    /// `a ?? b`: a, or b when a is nil.
    #[token("??")]
    QuestionQuestion,
    #[token("...")]
    Ellipsis,
    #[token("…")]
    Ellipsis2,
    #[token("..")]
    DotDot,
    #[token("<-")]
    LeftArrow,

    // Comments (skipped)
    #[regex(r"///[^\n]*", logos::skip)]
    DocComment,
    #[regex(r"//[^\n]*", logos::skip)]
    LineComment,
    #[regex(r"/\*[^*]*\*+([^/*][^*]*\*+)*/", logos::skip)]
    BlockComment,

    // Whitespace (skipped)
    #[regex(r"[ \t\r\n]+", logos::skip)]
    Whitespace,

    // Catch-all for errors
    Error,
}

/// A spanned token for the parser — yields (usize, Token, usize) tuples.
pub struct TokenStream<'a> {
    lexer: logos::Lexer<'a, Token>,
}

impl<'a> TokenStream<'a> {
    pub fn new(input: &'a str) -> Self {
        Self {
            lexer: Token::lexer(input),
        }
    }
}

impl<'a> Iterator for TokenStream<'a> {
    type Item = (usize, Token, usize);

    fn next(&mut self) -> Option<Self::Item> {
        let tok = self.lexer.next()?;
        let span = self.lexer.span();
        let token = tok.unwrap_or(Token::Error);
        Some((span.start, token, span.end))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tokenize(input: &str) -> Vec<Token> {
        TokenStream::new(input).map(|(_, t, _)| t).collect()
    }

    macro_rules! assert_token {
        ($left:expr, $right:pat) => {
            match &$left {
                $right => {},
                other => panic!("expected pattern, got {:?}", other),
            }
        };
    }

    #[test]
    fn test_lex_spec_keyword() {
        let toks = tokenize("spec");
        assert_eq!(toks.len(), 1);
        assert_eq!(toks[0], Token::Spec);
    }

    #[test]
    fn hex_and_binary_numbers() {
        assert_eq!(tokenize("0x23 0xFF 0b1010_0000 0 42"), vec![Token::IntLiteral(0x23), Token::IntLiteral(255), Token::IntLiteral(160), Token::IntLiteral(0), Token::IntLiteral(42)]);
    }

    #[test]
    fn describe_and_it_are_names() {
        // They start a spec and a test only before a quoted name (the parser's call).
        assert_eq!(tokenize("describe it"), vec![Token::Identifier("describe".into()), Token::Identifier("it".into())]);
    }

    #[test]
    fn test_lex_feat_keyword() {
        let toks = tokenize("feat");
        assert_eq!(toks.len(), 1);
        assert_eq!(toks[0], Token::Feat);
    }


    #[test]
    fn test_lex_expect_keyword() {
        let toks = tokenize("expect");
        assert_eq!(toks.len(), 1);
        assert_eq!(toks[0], Token::Expect);
    }

    #[test]
    fn test_lex_todo_keyword() {
        let toks = tokenize("todo");
        assert_eq!(toks.len(), 1);
        assert_eq!(toks[0], Token::Todo);
    }

    #[test]
    fn test_lex_question_keyword() {
        let toks = tokenize("question");
        assert_eq!(toks.len(), 1);
        assert_eq!(toks[0], Token::KwQuestion);
    }

    #[test]
    fn test_lex_bench_keyword() {
        let toks = tokenize("bench");
        assert_eq!(toks.len(), 1);
        assert_eq!(toks[0], Token::Bench);
    }

    #[test]
    fn test_lex_bm_keyword() {
        let toks = tokenize("bm");
        assert_eq!(toks.len(), 1);
        assert_eq!(toks[0], Token::Bm);
    }

    #[test]
    fn test_lex_import_as_keywords() {
        let toks = tokenize("import as");
        assert_eq!(toks.len(), 2);
        assert_eq!(toks[0], Token::Import);
        assert_eq!(toks[1], Token::As);
    }

    #[test]
    fn test_lex_spec_suite() {
        let src = r#"spec "my tests" { feat "add" { expect 1 + 1 } }"#;
        let toks = tokenize(src);
        let keywords: Vec<&Token> = toks.iter().filter(|t| matches!(t,
            Token::Spec | Token::Feat
            | Token::Expect | Token::Todo | Token::KwQuestion
            | Token::Bench | Token::Bm | Token::Import | Token::As
        )).collect();
        assert_eq!(keywords.len(), 3);
        assert_eq!(*keywords[0], Token::Spec);
        assert_eq!(*keywords[1], Token::Feat);
        assert_eq!(*keywords[2], Token::Expect);
    }

    #[test]
    fn test_lex_bench_bm() {
        let toks = tokenize("bench { bm { } }");
        let keywords: Vec<&Token> = toks.iter().filter(|t| matches!(t, Token::Bench | Token::Bm)).collect();
        assert_eq!(keywords.len(), 2);
        assert_eq!(*keywords[0], Token::Bench);
        assert_eq!(*keywords[1], Token::Bm);
    }

    #[test]
    fn test_lex_todo_no_message() {
        let toks = tokenize("todo");
        assert_eq!(toks.len(), 1);
        assert_eq!(toks[0], Token::Todo);
    }

    #[test]
    fn test_lex_todo_with_message() {
        let toks = tokenize(r#"todo "fix this later""#);
        assert_eq!(toks.len(), 2); // todo keyword + string literal
        assert_eq!(toks[0], Token::Todo);
        assert_token!(toks[1], Token::StringLiteral(_));
    }

    #[test]
    fn long_strings_and_escapes() {
        // A JSON file's worth of text in one literal (it ran out of stack).
        let long = format!("\"{}\\\"{}\" x", "a".repeat(300_000), "b");
        let toks = tokenize(&long);
        assert_eq!(toks.len(), 2);
        match &toks[0] {
            Token::StringLiteral(s) => assert!(s.len() == 300_002 && s.ends_with("\"b")),
            other => panic!("expected a string, got {:?}", other),
        }
        // A line break saved as CRLF is still one "\n"; an escaped \r stays.
        assert_eq!(tokenize("`a\r\nb` \"c\r\nd\\r\""), vec![Token::BacktickString("a\nb".into()), Token::StringLiteral("c\nd\r".into())]);
        assert_eq!(tokenize(r#""a\\" "b""#), vec![Token::StringLiteral("a\\".into()), Token::StringLiteral("b".into())]);
    }

    #[test]
    fn test_lex_question_with_message() {
        let toks = tokenize(r#"question "why is this here?""#);
        assert_eq!(toks[0], Token::KwQuestion);
        assert_token!(toks[1], Token::StringLiteral(_));
    }

    #[test]
    fn test_lex_parallel_keyword() {
        let toks = tokenize("parallel");
        assert_eq!(toks.len(), 1);
        assert_eq!(toks[0], Token::Parallel);
    }

    #[test]
    fn test_lex_parallel_block() {
        let toks = tokenize("parallel {\n    print(1)\n}");
        let keywords: Vec<&Token> = toks.iter().filter(|t| matches!(t, Token::Parallel)).collect();
        assert_eq!(keywords.len(), 1);
        assert_eq!(*keywords[0], Token::Parallel);
    }
}
