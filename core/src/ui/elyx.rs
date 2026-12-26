// .elyx parser — TSX-like files for Elysium
//
// An .elyx file is an Elysium program (imports, classes, functions, specs,
// any number of components) whose components draw with markup in a
// `render { }` block. One looks like:
//
//   component Counter {
//       state count = 0
//
//       render {
//           <Column>
//               <Text>"Count: " + count</Text>
//               <Button label="Increment" onClick={count = count + 1} />
//           </Column>
//       }
//   }
//
// The markup becomes the same view tree a `.ely` component builds, so
// every backend shows it the same way. Inside markup:
//
//   for item in todos { <TodoRow item={item} /> }      a view per item
//   if open > 0 { <Text>"Busy"</Text> } else { ... }  views on a condition
//   <TextField value=draft />                          a two-way binding
//   <Checkbox onChange={v -> done = v} />              an event with its value
//   <TodoRow onRemove={(t) -> { ... }} />              a callback for your own component

use crate::error::sources::shifted;
use crate::ast::*;
use crate::error::{CompileError, Result, SourceSpan};
use crate::parser::Parser;

/// An .elyx file — a component with optional XML render block.
#[derive(Debug, Clone)]
pub struct ElyxFile {
    pub component: Node<Component>,
    pub render_block: Option<ElyxRenderBlock>,
}

/// The desugared XML render tree from an .elyx file.
#[derive(Debug, Clone)]
pub struct ElyxRenderBlock {
    pub root: ElyxNode,
    pub span: SourceSpan,
}

/// An XML-like node inside a render block.
#[derive(Debug, Clone)]
pub enum ElyxNode {
    Element {
        tag: String,
        attrs: Vec<(String, ElyxAttrValue)>,
        children: Vec<ElyxNode>,
    },
    Text(String),
    Expr(Box<Node<Expr>>),
    Fragment(Vec<ElyxNode>),
    /// `for item in items { ... }`
    For { var: String, iter: Expr, body: Vec<ElyxNode>, at: SourceSpan },
    /// `if cond { ... } else { ... }`
    If { cond: Expr, then: Vec<ElyxNode>, els: Vec<ElyxNode>, at: SourceSpan },
}

#[derive(Debug, Clone)]
pub enum ElyxAttrValue {
    String(String),
    Expr(Box<Node<Expr>>),
    Binding(String),
    /// `onClick={count = count + 1}`: statements run on the event.
    /// The handler's code, and where it starts in the file.
    Handler(String, usize),
}

/// Parse an .elyx file.
/// A source file as a program: `.elyx` files through [`parse_program`],
/// others through the Elysium parser.
pub fn parse_file(path: &std::path::Path, source: &str) -> Result<Program> {
    crate::error::sources::parsing(path, source, || {
        if path.extension().map_or(false, |e| e == "elyx") {
            parse_program(source)
        } else {
            Parser::new(source).parse_program()
        }
    })
}

/// An `.elyx` file as a program: everything in it, with each component's
/// markup turned into its view.
pub fn parse_program(source: &str) -> Result<Program> {
    // Blank out each render block (keeping every offset, so errors point
    // at the right place), parse the rest as Elysium, then give each
    // component the view its markup describes.
    let mut code = source.to_string();
    let mut blocks = Vec::new();
    let mut from = 0;
    while let Some((at, open, close)) = find_render(source, from)? {
        let root = parse_xml(&source[open + 1..close], open + 1)?;
        blocks.push((at, root));
        // One space per byte, so a letter like `²` (two bytes) keeps its width.
        let blank: String = source[at..=close].chars().map(|c| if c == '\n' { "\n".to_string() } else { " ".repeat(c.len_utf8()) }).collect();
        code.replace_range(at..=close, &blank);
        from = close + 1;
    }
    let mut program = Parser::new(&code).parse_program()?;
    for (at, root) in blocks {
        let owner = program.items.iter_mut().find(|i| {
            matches!(i.value, Item::Component(_)) && i.span.offset <= at && at < i.span.offset + i.span.length
        });
        match owner {
            Some(Node { value: Item::Component(c), .. }) => {
                if c.view.is_some() {
                    return Err(CompileError::new(&format!("the component `{}` has two views; a component shows one", c.name)));
                }
                c.view = Some(to_view(&root)?);
            }
            _ => return Err(CompileError::new("a `render { }` block belongs inside a component")),
        }
    }
    Ok(program)
}

/// The next `render {` at or after `from` that starts a line's code:
/// where `render` is, and its braces.
fn find_render(source: &str, from: usize) -> Result<Option<(usize, usize, usize)>> {
    let mut search = from;
    while let Some(i) = source[search..].find("render") {
        let at = search + i;
        search = at + 6;
        let line_start = source[..at].rfind('\n').map_or(0, |n| n + 1);
        if !source[line_start..at].trim().is_empty() {
            continue;
        }
        let rest = &source[at + 6..];
        let Some(brace) = rest.find(|c: char| !c.is_whitespace()).filter(|&j| rest[j..].starts_with('{')) else { continue };
        let open = at + 6 + brace;
        let close = matching_brace(source, open).ok_or_else(|| CompileError::new("a `render {` block isn't closed"))?;
        return Ok(Some((at, open, close)));
    }
    Ok(None)
}

/// The `}` that closes the `{` at `open`, skipping braces in strings.
fn matching_brace(source: &str, open: usize) -> Option<usize> {
    let bytes = source.as_bytes();
    let (mut depth, mut i, mut quote) = (0i32, open, None::<u8>);
    while i < bytes.len() {
        let b = bytes[i];
        match quote {
            Some(q) => {
                if b == b'\\' {
                    i += 1;
                } else if b == q {
                    quote = None;
                }
            }
            None => match b {
                b'"' => quote = Some(b),
                b'{' => depth += 1,
                b'}' => {
                    depth -= 1;
                    if depth == 0 {
                        return Some(i);
                    }
                }
                _ => {}
            },
        }
        i += 1;
    }
    None
}

pub fn parse_elyx(source: &str) -> Result<ElyxFile> {
    // First, look for the render { ... } block and split the source
    let (elysium_part, xml_part_start, xml_part_end) = split_render_block(source)?;

    // Parse the Elysium part (component with body but no render block)
    let mut ely_parser = Parser::new(&elysium_part);
    let program = ely_parser.parse_program()?;

    // Extract the component
    let component = program
        .items
        .into_iter()
        .find_map(|item| {
            if let Item::Component(c) = item.value {
                Some(Node::new(c, item.span))
            } else {
                None
            }
        })
        .ok_or_else(|| {
            CompileError::new(
                ".elyx files must contain exactly one `component` declaration.",
            )
        })?;

    // Parse the render block XML if present
    let render_block = if let Some((start, end)) = xml_part_start.zip(xml_part_end) {
        let xml_source = &source[start..end];
        let root = parse_xml(xml_source, start)?;
        Some(ElyxRenderBlock {
            root,
            span: SourceSpan::new(start, end - start),
        })
    } else {
        None
    };

    let mut component = component;
    if let Some(rb) = &render_block {
        component.value.view = Some(to_view(&rb.root)?);
    }
    Ok(ElyxFile {
        component,
        render_block,
    })
}

fn lit_string(s: &str) -> Expr {
    Expr::Literal(Node::new(Literal::String(s.to_string()), SourceSpan::new(0, 0)))
}

/// Text inside a tag: `"Count: " + count` is an expression, `Hello` is text.
fn text_value(t: &str) -> Result<Expr> {
    if t.starts_with('"') {
        // Where this text is in the file isn't kept: its spans say no file.
        return crate::error::sources::unplaced(|| Parser::new(t).parse_expr())
            .map_err(|e| CompileError::new(&format!("In the text `{}`: {}", t, e.message)));
    }
    Ok(lit_string(t))
}

/// An `.elyx` tag tree as the view tree `.ely` components use.
pub fn to_view(node: &ElyxNode) -> Result<ViewNode> {
    match node {
        ElyxNode::Element { tag, attrs, children } => {
            let mut v = ViewNode { name: tag.clone(), args: vec![], children: vec![], handlers: vec![] };
            for (name, val) in attrs {
                match val {
                    ElyxAttrValue::String(s) => v.args.push(ViewArg { name: Some(name.clone()), value: lit_string(s), binding: false, span: None }),
                    ElyxAttrValue::Expr(e) => v.args.push(ViewArg { name: Some(name.clone()), value: e.value.clone(), binding: false, span: Some(e.span.clone()) }),
                    ElyxAttrValue::Binding(b) => v.args.push(ViewArg { name: Some(name.clone()), value: Expr::Identifier(b.clone()), binding: true, span: None }),
                    // Your own component takes a callback as a value.
                    ElyxAttrValue::Handler(src, at) if crate::type_checker::views::view_spec(tag).is_none() && tag != "Form" => {
                        let value = shifted(*at, || Parser::new(src).parse_expr())
                            .map_err(|e| CompileError::new(&format!("In `{}={{...}}`: {}", name, e.message)))?;
                        v.args.push(ViewArg { name: Some(name.clone()), value, binding: false, span: None });
                    }
                    ElyxAttrValue::Handler(src, at) => {
                        let (param, body) = handler_param(src);
                        // The body is a piece of `src`: where it starts in the file.
                        let body_at = at + (body.as_ptr() as usize - src.as_ptr() as usize);
                        let stmts = shifted(body_at, || Parser::new(body).parse_all_statements())
                            .map_err(|e| CompileError::new(&format!("In `{}={{...}}`: {}", name, e.message)))?;
                        v.handlers.push(ViewHandler { event: name.clone(), param, body: Block { statements: stmts } });
                    }
                }
            }
            // A Link goes to its screen when it's clicked: `nav.go(to)`.
            if tag == "Link" && !v.args.iter().any(|a| a.name.as_deref() == Some("to")) {
                return Err(CompileError::new("A `Link` needs the screen it goes to: `<Link to=\"/settings\">\"Settings\"</Link>` (or a web address)"));
            }
            if tag == "Link" && !v.handlers.iter().any(|h| h.event == "onClick") {
                if let Some(to) = v.args.iter().find(|a| a.name.as_deref() == Some("to")).map(|a| a.value.clone()) {
                    let mut stmts = Parser::new("nav.go(0)").parse_all_statements()?;
                    if let Some(Stmt::Expr(e)) = stmts.first_mut().map(|s| &mut s.value) {
                        if let Expr::MethodCall { args, .. } = &mut e.value {
                            args[0].value = to;
                        }
                    }
                    v.handlers.push(ViewHandler { event: "onClick".into(), param: None, body: Block { statements: stmts } });
                }
            }
            // A Button or a Link holds views when it's given some (an icon and
            // a label, a picture); text alone, or a `{value}`, is its label.
            // A Text that holds a `<Span>`: each piece of it is a Span, in
            // order (`<Text><Span weight={600}>"Why. "</Span>"Because."</Text>`).
            let spans = tag == "Text" && children.iter().any(|c| matches!(c, ElyxNode::Element { tag, .. } if tag == "Span"));
            if spans {
                for c in children {
                    match c {
                        ElyxNode::Element { tag: t, .. } if t == "Span" => v.children.push(ViewChild::View(to_view(c)?)),
                        ElyxNode::Element { tag: t, .. } => {
                            return Err(CompileError::new(&format!("A `Text` holds text and `<Span>`s, not a `<{}>`: put the views in a Row or a Column", t)))
                        }
                        ElyxNode::Text(t) => v.children.push(ViewChild::View(span_of(text_value(t)?, None))),
                        ElyxNode::Expr(e) => v.children.push(ViewChild::View(span_of(e.value.clone(), Some(e.span.clone())))),
                        _ => v.children.extend(to_children(std::slice::from_ref(c))?),
                    }
                }
                return Ok(v);
            }
            let holds_views = if tag == "Button" || tag == "Link" {
                children.iter().any(|c| matches!(c, ElyxNode::Element { .. } | ElyxNode::For { .. } | ElyxNode::If { .. } | ElyxNode::Fragment(_)))
            } else if tag == "Text" {
                // (Its Spans were handled above: anything else is its text.)
                false
            } else {
                crate::type_checker::views::view_spec(tag).map_or(true, |s| s.children)
            };
            for c in children {
                match c {
                    ElyxNode::Element { .. } => v.children.push(ViewChild::View(to_view(c)?)),
                    ElyxNode::Fragment(cs) => {
                        for c in cs {
                            v.children.push(ViewChild::View(to_view(c)?));
                        }
                    }
                    ElyxNode::Text(t) => {
                        let value = text_value(t)?;
                        if holds_views {
                            v.children.push(ViewChild::View(ViewNode {
                                name: "Text".into(),
                                args: vec![ViewArg { name: None, value, binding: false, span: None }],
                                children: vec![],
                                handlers: vec![],
                            }));
                        } else {
                            v.args.push(ViewArg { name: None, value, binding: false, span: None });
                        }
                    }
                    // `{children}`, or any `{...}` in a built-in container: views put in here.
                    ElyxNode::Expr(e) if is_children(&e.value) || (holds_views && crate::type_checker::views::view_spec(tag).is_some_and(|s| s.children)) => {
                        v.children.push(ViewChild::Splice { expr: e.value.clone(), at: Some(e.span.clone()) })
                    }
                    ElyxNode::Expr(e) => v.args.push(ViewArg { name: None, value: e.value.clone(), binding: false, span: Some(e.span.clone()) }),
                    ElyxNode::For { .. } | ElyxNode::If { .. } => v.children.extend(to_children(std::slice::from_ref(c))?),
                }
            }
            Ok(v)
        }
        // A render (or a view's place) that is an `if` or a `for`: a Column
        // holds what it gives, stretching it across, so it sits as if the
        // Column weren't there (stretched where its parent stretches it).
        ElyxNode::For { .. } | ElyxNode::If { .. } => Ok(ViewNode {
            name: "Column".into(),
            args: vec![ViewArg { name: Some("align".into()), value: Expr::Literal(Node::new(Literal::String("stretch".into()), SourceSpan::new(0, 0))), binding: false, span: None }],
            children: to_children(std::slice::from_ref(node))?,
            handlers: vec![],
        }),
        ElyxNode::Fragment(cs) if cs.len() == 1 => to_view(&cs[0]),
        ElyxNode::Fragment(cs) => {
            let mut v = ViewNode { name: "Column".into(), args: vec![], children: vec![], handlers: vec![] };
            for c in cs {
                v.children.push(ViewChild::View(to_view(c)?));
            }
            Ok(v)
        }
        ElyxNode::Text(t) => Ok(ViewNode {
            name: "Text".into(),
            args: vec![ViewArg { name: None, value: text_value(t)?, binding: false, span: None }],
            children: vec![],
            handlers: vec![],
        }),
        ElyxNode::Expr(e) => Ok(ViewNode {
            name: "Text".into(),
            args: vec![ViewArg { name: None, value: e.value.clone(), binding: false, span: Some(e.span.clone()) }],
            children: vec![],
            handlers: vec![],
        }),
    }
}

/// A piece of a Text's text as a Span of its own (plain).
fn span_of(value: Expr, span: Option<crate::error::SourceSpan>) -> ViewNode {
    ViewNode { name: "Span".into(), args: vec![ViewArg { name: None, value, binding: false, span }], children: vec![], handlers: vec![] }
}

/// Markup inside a container (or a `for` / `if`) as the container's children.
fn to_children(nodes: &[ElyxNode]) -> Result<Vec<ViewChild>> {
    let mut out = Vec::new();
    for n in nodes {
        match n {
            ElyxNode::For { var, iter, body, at } => out.push(ViewChild::For { var: var.clone(), iter: iter.clone(), body: to_children(body)?, at: Some(at.clone()) }),
            ElyxNode::If { cond, then, els, at } => out.push(ViewChild::If { cond: cond.clone(), then: to_children(then)?, els: to_children(els)?, at: Some(at.clone()) }),
            ElyxNode::Fragment(cs) => out.extend(to_children(cs)?),
            ElyxNode::Expr(e) if is_children(&e.value) => out.push(ViewChild::Splice { expr: e.value.clone(), at: Some(e.span.clone()) }),
            other => out.push(ViewChild::View(to_view(other)?)),
        }
    }
    Ok(out)
}

/// `{children}`: a component's views from between its tags.
fn is_children(e: &Expr) -> bool {
    matches!(e, Expr::Identifier(n) if n == "children")
}

/// `v -> done = v` or `(v) -> ...`: the event's value gets a name.
fn handler_param(src: &str) -> (Option<String>, &str) {
    let t = src.trim_start();
    if let Some(arrow) = t.find("->") {
        let head = t[..arrow].trim();
        let name = head.strip_prefix('(').and_then(|h| h.strip_suffix(')')).unwrap_or(head).trim();
        // `onClick={() -> { n = n + 1 }}`: a function of nothing runs its body.
        if head.replace(' ', "") == "()" {
            let body = t[arrow + 2..].trim();
            return (None, body.strip_prefix('{').and_then(|b| b.strip_suffix('}')).unwrap_or(body));
        }
        if !name.is_empty() && name.chars().all(|c| c.is_alphanumeric() || c == '_') && !name.chars().next().unwrap().is_numeric() {
            let body = t[arrow + 2..].trim();
            let body = body.strip_prefix('{').and_then(|b| b.strip_suffix('}')).unwrap_or(body);
            return (Some(name.to_string()), body);
        }
    }
    (None, src)
}

/// Split source into Elysium part (before render) and XML part (inside render block braces).
fn split_render_block(source: &str) -> Result<(String, Option<usize>, Option<usize>)> {
    // Look for "render {" in the source
    let render_pos = match source.find("render {") {
        Some(p) => p,
        None => return Ok((source.to_string(), None, None)),
    };

    // Find the matching closing brace for the render block
    let open_brace = match source[render_pos..].find('{').map(|p| render_pos + p) {
        Some(ob) => ob,
        None => return Err(CompileError::new("Expected `{` after `render`.")),
    };

    // Find matching `}` for the render block
    let mut depth = 0u32;
    let mut close_brace = None;
    for (i, ch) in source[open_brace..].char_indices() {
        match ch {
            '{' => depth += 1,
            '}' => {
                depth -= 1;
                if depth == 0 {
                    close_brace = Some(open_brace + i);
                    break;
                }
            }
            _ => {}
        }
    }

    let cb = match close_brace {
        Some(cb) => cb,
        None => return Err(CompileError::new("Unmatched `{` in render block.")),
    };

    // Elysium part: everything before `render` + `nil` + everything after render block
    let before_render = source[..render_pos].trim_end();
    let after_render = source[cb+1..].trim_end();
    let ely_part = format!("{}\n  nil\n{}\n", before_render, after_render);

    Ok((ely_part, Some(open_brace + 1), Some(cb)))
}

/// Parse XML-like content into an ElyxNode tree.
fn parse_xml(xml_source: &str, offset: usize) -> Result<ElyxNode> {
    let mut parser = XmlParser::new(xml_source, offset);
    parser.parse_fragment()
}

struct XmlParser<'a> {
    source: &'a str,
    offset: usize,
    pos: usize,
}

impl<'a> XmlParser<'a> {
    fn new(source: &'a str, offset: usize) -> Self {
        XmlParser {
            source,
            offset,
            pos: 0,
        }
    }

    fn skip_whitespace(&mut self) {
        while self.pos < self.source.len() {
            let c = self.source.as_bytes()[self.pos] as char;
            if c.is_whitespace() {
                self.pos += 1;
            } else {
                break;
            }
        }
    }

    fn expect_char(&mut self, c: char) -> Result<()> {
        self.skip_whitespace();
        if self.pos < self.source.len() && self.source.as_bytes()[self.pos] as char == c {
            self.pos += 1;
            Ok(())
        } else {
            let cur = if self.pos < self.source.len() {
                format!("`{}`", self.source.as_bytes()[self.pos] as char)
            } else {
                "end of input".to_string()
            };
            Err(CompileError::new(&format!(
                "Expected `{}` in XML render block, got {}.",
                c, cur
            )))
        }
    }

    fn peek_char(&self) -> Option<char> {
        if self.pos < self.source.len() {
            Some(self.source.as_bytes()[self.pos] as char)
        } else {
            None
        }
    }

    fn parse_fragment(&mut self) -> Result<ElyxNode> {
        let children = self.parse_children()?;
        if self.peek_char().is_some() {
            return Err(CompileError::new(&format!("Unexpected `{}` in markup.", self.peek_char().unwrap())));
        }
        if children.len() == 1 {
            Ok(children.into_iter().next().unwrap())
        } else {
            Ok(ElyxNode::Fragment(children))
        }
    }

    /// Views, text, `{expressions}`, `for` and `if`, up to a closing tag,
    /// a `}` or the end.
    fn parse_children(&mut self) -> Result<Vec<ElyxNode>> {
        let mut children = Vec::new();
        loop {
            self.skip_whitespace();
            // A comment between views is a comment, not text on the page.
            let rest = &self.source[self.pos..];
            if rest.starts_with("//") {
                self.pos += rest.find('\n').unwrap_or(rest.len());
                continue;
            }
            if rest.starts_with("/*") {
                let end = rest[2..].find("*/").ok_or_else(|| CompileError::new("a `/*` comment in markup isn't closed with `*/`"))?;
                self.pos += 2 + end + 2;
                continue;
            }
            match self.peek_char() {
                None | Some('}') => break,
                Some('<') if self.source[self.pos..].starts_with("</") => break,
                Some('<') => children.push(self.parse_element()?),
                Some('{') => children.push(self.parse_expr_interpolation()?),
                Some(_) if self.at_word("for") || self.at_word("if") => children.push(self.parse_control()?),
                Some(_) => {
                    let text = self.parse_text()?;
                    if !text.is_empty() {
                        children.push(ElyxNode::Text(text));
                    }
                }
            }
        }
        Ok(children)
    }

    /// Is `word` next, followed by a space?
    fn at_word(&self, word: &str) -> bool {
        let rest = &self.source[self.pos..];
        rest.starts_with(word) && rest[word.len()..].starts_with(|c: char| c.is_whitespace())
    }

    /// `for x in xs { ... }` or `if c { ... } else { ... }` (also `else if`).
    fn parse_control(&mut self) -> Result<ElyxNode> {
        let is_for = self.at_word("for");
        let open = self.source[self.pos..]
            .find('{')
            .map(|i| self.pos + i)
            .ok_or_else(|| CompileError::new("Expected `{` after `for` or `if` in markup."))?;
        let raw = &self.source[self.pos..open];
        // Where the header starts in the file.
        let header_at = self.offset + self.pos + (raw.len() - raw.trim_start().len());
        let header = raw.trim().to_string();
        self.pos = open + 1;
        let body = self.parse_children()?;
        self.expect_char('}')?;
        // Where a piece of `header` is in the file.
        let piece = |src: &str| SourceSpan::new(header_at + (src.as_ptr() as usize - header.as_ptr() as usize), src.len());
        // A piece of `header`: parsed with the file's offsets.
        let expr = |src: &str| {
            let at = header_at + (src.as_ptr() as usize - header.as_ptr() as usize);
            shifted(at, || Parser::new(src).parse_expr()).map_err(|e| CompileError::new(&format!("In `{}`: {}", header, e.message)))
        };
        if is_for {
            let rest = header["for".len()..].trim();
            let (var, iter) = rest
                .split_once(" in ")
                .ok_or_else(|| CompileError::new(&format!("Expected `for name in list {{` in markup, got `{}`.", header)))?;
            let at = piece(iter);
            return Ok(ElyxNode::For { var: var.trim().to_string(), iter: expr(iter)?, body, at });
        }
        let cond_src = header["if".len()..].trim();
        let at = piece(cond_src);
        let cond = expr(cond_src)?;
        self.skip_whitespace();
        let mut els = Vec::new();
        if self.source[self.pos..].starts_with("else") {
            self.pos += 4;
            self.skip_whitespace();
            if self.at_word("if") {
                els.push(self.parse_control()?);
            } else {
                self.expect_char('{')?;
                els = self.parse_children()?;
                self.expect_char('}')?;
            }
        }
        Ok(ElyxNode::If { cond, then: body, els, at })
    }

    fn parse_text(&mut self) -> Result<String> {
        let start = self.pos;
        while self.pos < self.source.len() {
            let c = self.source.as_bytes()[self.pos] as char;
            if c == '<' || c == '{' || c == '}' {
                break;
            }
            self.pos += 1;
        }
        Ok(self.source[start..self.pos].trim().to_string())
    }

    fn parse_expr_interpolation(&mut self) -> Result<ElyxNode> {
        self.expect_char('{')?;
        // Parse an Elysium expression until matching '}'
        let expr_start = self.pos;
        let mut depth = 1u32;
        while self.pos < self.source.len() && depth > 0 {
            let c = self.source.as_bytes()[self.pos] as char;
            match c {
                '{' => depth += 1,
                '}' => depth -= 1,
                _ => {}
            }
            if depth > 0 {
                self.pos += 1;
            }
        }
        let expr_source = self.source[expr_start..self.pos].to_string();
        let span_offset = self.offset + expr_start;
        self.pos += 1; // consume '}'

        // Parse the expression using the Elysium parser
        let expr = shifted(span_offset, || Parser::new(&expr_source).parse_expr()).map_err(|e| {
            CompileError::new(&format!("In render block expression: {}", e.message))
        })?;

        Ok(ElyxNode::Expr(Box::new(Node::new(
            expr,
            SourceSpan::new(span_offset, self.pos - expr_start - 1),
        ))))
    }

    fn parse_element(&mut self) -> Result<ElyxNode> {
        self.expect_char('<')?;

        // Check for closing tag or self-closing
        if self.peek_char() == Some('/') {
            // This is a closing tag, not an element — should not happen at this level
            return Err(CompileError::new("Unexpected closing tag."));
        }

        // Parse tag name
        let tag = self.parse_name()?;

        // Parse attributes
        let mut attrs = Vec::new();
        loop {
            self.skip_whitespace();
            match self.peek_char() {
                Some('>') => {
                    self.pos += 1;
                    break;
                }
                Some('/') => {
                    // Self-closing tag
                    self.pos += 1;
                    self.expect_char('>')?;
                    return Ok(ElyxNode::Element {
                        tag,
                        attrs,
                        children: vec![],
                    });
                }
                Some(c) if !c.is_whitespace() && c != '/' && c != '>' => {
                    let attr = self.parse_attr()?;
                    attrs.push(attr);
                }
                _ => break,
            }
        }

        let children = self.parse_children()?;

        // Parse closing tag
        self.expect_char('<')?;
        self.expect_char('/')?;
        let close_tag = self.parse_name()?;
        if close_tag != tag {
            return Err(CompileError::new(&format!(
                "Mismatched closing tag: `</{}>` does not match `<{}>`.",
                close_tag, tag
            )));
        }
        self.expect_char('>')?;

        Ok(ElyxNode::Element {
            tag,
            attrs,
            children,
        })
    }

    fn parse_name(&mut self) -> Result<String> {
        self.skip_whitespace();
        let start = self.pos;
        while self.pos < self.source.len() {
            let c = self.source.as_bytes()[self.pos] as char;
            if c.is_alphanumeric() || c == '_' || c == '-' || c == ':' {
                self.pos += 1;
            } else {
                break;
            }
        }
        if self.pos == start {
            return Err(CompileError::new("Expected tag or attribute name in XML."));
        }
        Ok(self.source[start..self.pos].to_string())
    }

    fn parse_attr(&mut self) -> Result<(String, ElyxAttrValue)> {
        let name = self.parse_name()?;
        self.skip_whitespace();
        self.expect_char('=')?;

        self.skip_whitespace();
        match self.peek_char() {
            Some('"') | Some('\'') => {
                // String attribute value
                let quote = if self.peek_char() == Some('"') { '"' } else { '\'' };
                self.pos += 1;
                let start = self.pos;
                while self.pos < self.source.len() && self.source.as_bytes()[self.pos] as char != quote {
                    self.pos += 1;
                }
                let val = self.source[start..self.pos].to_string();
                self.pos += 1; // consume quote
                Ok((name, ElyxAttrValue::String(val)))
            }
            Some('{') => {
                // Expression attribute value
                self.pos += 1; // consume '{'
                let expr_start = self.pos;
                let mut depth = 1u32;
                while self.pos < self.source.len() && depth > 0 {
                    let c = self.source.as_bytes()[self.pos] as char;
                    match c {
                        '{' => depth += 1,
                        '}' => depth -= 1,
                        _ => {}
                    }
                    if depth > 0 {
                        self.pos += 1;
                    }
                }
                let expr_source = self.source[expr_start..self.pos].to_string();
                let span_offset = self.offset + expr_start;
                let span_len = self.pos - expr_start;
                self.pos += 1; // consume '}'
                if name.starts_with("on") && name.len() > 2 {
                    return Ok((name, ElyxAttrValue::Handler(expr_source, span_offset)));
                }

                let expr = shifted(span_offset, || Parser::new(&expr_source).parse_expr())
                    .map_err(|mut e| {
                        // The error keeps its place in the file.
                        e.message = format!("In attribute expression: {}", e.message);
                        if e.span.is_none() {
                            e.span = Some(SourceSpan::new(span_offset, span_len.max(1)));
                        }
                        e
                    })?;

                Ok((
                    name,
                    ElyxAttrValue::Expr(Box::new(Node::new(
                        expr,
                        SourceSpan::new(span_offset, span_len),
                    ))),
                ))
            }
            Some(c) if c.is_alphabetic() || c == '_' => {
                // Binding shorthand (e.g., value = count)
                let start = self.pos;
                while self.pos < self.source.len() {
                    let c = self.source.as_bytes()[self.pos] as char;
                    if c.is_alphanumeric() || c == '_' || c == '.' {
                        self.pos += 1;
                    } else {
                        break;
                    }
                }
                Ok((name, ElyxAttrValue::Binding(self.source[start..self.pos].to_string())))
            }
            other => Err(CompileError::new(&format!(
                "Expected attribute value (string, expression, or binding), got {:?}",
                other
            ))),
        }
    }
}

/// Desugar an ElyxNode tree into Elysium expression AST nodes.
/// Converts e.g. `<Column><Text>"hello"</Text></Column>` into
/// `Column { children: [Text { content: "hello" }] }`.
pub fn desugar_render_block(block: &ElyxRenderBlock) -> Result<Expr> {
    desugar_node(&block.root)
}

fn desugar_node(node: &ElyxNode) -> Result<Expr> {
    match node {
        ElyxNode::Text(content) => Ok(Expr::Literal(Node::new(
            Literal::String(content.clone()),
            SourceSpan::new(0, 0),
        ))),
        ElyxNode::Expr(expr) => Ok(expr.value.clone()),
        ElyxNode::For { .. } | ElyxNode::If { .. } => Err(CompileError::new("`for` and `if` in markup become views; use `to_view`")),
        ElyxNode::Fragment(children) => {
            // Flatten fragments: if single child, return it directly
            if children.len() == 1 {
                return desugar_node(&children[0]);
            }
            // Multiple children: wrap in Column
            let mut child_exprs = Vec::new();
            for child in children {
                child_exprs.push(Node::new(
                    desugar_node(child)?,
                    SourceSpan::new(0, 0),
                ));
            }
            Ok(Expr::Call {
                callee: Box::new(Node::new(
                    Expr::Identifier("Column".to_string()),
                    SourceSpan::new(0, 0),
                )),
                args: vec![],
            })
        }
        ElyxNode::Element {
            tag: _,
            attrs,
            children,
        } => {
            // Convert the element to a named constructor call
            let mut child_exprs = Vec::new();
            for child in children {
                child_exprs.push(Node::new(
                    desugar_node(child)?,
                    SourceSpan::new(0, 0),
                ));
            }

            // Build attribute pairs
            let mut named_args = Vec::new();
            for (name, val) in attrs {
                let attr_expr = match val {
                    ElyxAttrValue::String(s) => Expr::Literal(Node::new(
                        Literal::String(s.clone()),
                        SourceSpan::new(0, 0),
                    )),
                    ElyxAttrValue::Expr(expr) => expr.value.clone(),
                    ElyxAttrValue::Binding(b) => Expr::Identifier(b.clone()),
                    ElyxAttrValue::Handler(..) => continue,
                };
                named_args.push((name.clone(), Node::new(attr_expr, SourceSpan::new(0, 0))));
            }

            if !child_exprs.is_empty() {
                named_args.push((
                    "children".to_string(),
                    Node::new(
                        Expr::Array(child_exprs),
                        SourceSpan::new(0, 0),
                    ),
                ));
            }

            // Use a record-like constructor
            let mut fields = Vec::new();
            for (name, val_node) in &named_args {
                fields.push((name.clone(), val_node.clone()));
            }

            Ok(Expr::Record(fields))
        }
    }
}

#[cfg(test)]
mod tests {

    #[test]
    fn a_handler_written_as_a_function_of_nothing_runs_its_body() {
        assert_eq!(handler_param("() -> { n = n + 1 }"), (None, " n = n + 1 "));
        assert_eq!(handler_param("( ) -> n = 0"), (None, "n = 0"));
        assert_eq!(handler_param("(v) -> { x = v }"), (Some("v".to_string()), " x = v "));
        assert_eq!(handler_param("n = n + 1"), (None, "n = n + 1"));
    }

    use super::*;

    #[test]
    fn letters_of_several_bytes_in_markup_keep_the_rest_in_place() {
        // A render block was blanked one space per letter, not per byte: the
        // code after it moved back, and the file's last bytes were lost.
        let src = "component P {\n    render {\n        <Text>\"m² 中文 é\"</Text>\n    }\n}\n\nfunc last() -> Int {\n    7\n}\n";
        let program = parse_program(src).unwrap();
        let f = program.items.iter().find_map(|i| match &i.value {
            Item::Function(f) if f.name == "last" => Some(i.span.clone()),
            _ => None,
        });
        let span = f.expect("the function after the markup is kept");
        assert_eq!(&src[span.offset..span.offset + 4], "func");
    }

    #[test]
    fn test_basic_element() {
        let source = "<Text>Hello</Text>";
        let (_, xml_start, _xml_end) = split_render_block(&format!("render {{{}}}", source))
            .unwrap();
        assert!(xml_start.is_some());
        let node = parse_xml(source, 0).unwrap();
        match node {
            ElyxNode::Element { tag, children, .. } => {
                assert_eq!(tag, "Text");
                assert_eq!(children.len(), 1);
                match &children[0] {
                    ElyxNode::Text(t) => assert_eq!(t, "Hello"),
                    _ => panic!("expected Text child"),
                }
            }
            _ => panic!("expected Element"),
        }
    }

    #[test]
    fn comments_between_views_are_not_text() {
        let source = "<Column>\n  // a title\n  <Text>Hi</Text>\n  /* more */\n</Column>";
        match parse_xml(source, 0).unwrap() {
            ElyxNode::Element { children, .. } => assert_eq!(children.len(), 1, "{:?}", children),
            other => panic!("expected an element, got {:?}", other),
        }
    }

    #[test]
    fn a_link_goes_to_its_screen_when_clicked() {
        let v = to_view(&parse_xml("<Link to=\"/house/3\">Oak Lane</Link>", 0).unwrap()).unwrap();
        let on = v.handlers.iter().find(|h| h.event == "onClick").expect("an onClick");
        match &on.body.statements[0].value {
            Stmt::Expr(e) => match &e.value {
                Expr::MethodCall { method, args, .. } => {
                    assert_eq!(method, "go");
                    assert!(matches!(&args[0].value, Expr::Literal(_)), "{:?}", args[0].value);
                }
                other => panic!("expected nav.go, got {:?}", other),
            },
            other => panic!("expected a call, got {:?}", other),
        }
        let missing = to_view(&parse_xml("<Link>Home</Link>", 0).unwrap()).unwrap_err();
        assert!(missing.message.contains("needs the screen it goes to"), "{}", missing.message);
    }

    #[test]
    fn test_nested_elements() {
        let source = "<Column><Text>Hi</Text><Text>There</Text></Column>";
        let node = parse_xml(source, 0).unwrap();
        match node {
            ElyxNode::Element { tag, children, .. } => {
                assert_eq!(tag, "Column");
                assert_eq!(children.len(), 2);
            }
            _ => panic!("expected Element"),
        }
    }

    #[test]
    fn test_self_closing() {
        let source = "<Button label=\"Click\" onClick={count + 1} />";
        let node = parse_xml(source, 0).unwrap();
        match node {
            ElyxNode::Element { tag, attrs, children } => {
                assert_eq!(tag, "Button");
                assert_eq!(attrs.len(), 2);
                assert!(children.is_empty());
            }
            _ => panic!("expected Element"),
        }
    }

    #[test]
    fn test_name_parsing() {
        let source = "my-element";
        let mut parser = XmlParser::new(source, 0);
        let name = parser.parse_name().unwrap();
        assert_eq!(name, "my-element");
    }

    #[test]
    fn test_text_content() {
        let source = "  Hello World  ";
        let mut parser = XmlParser::new(source, 0);
        let text = parser.parse_text();
        assert_eq!(text.unwrap(), "Hello World");
    }

    /// A whole program: every item stays, and each component gets its view.
    #[test]
    fn program_keeps_everything_and_each_view() {
        let src = r#"
func label(n: Int) -> String { "n" + n }

component Row1(n: Int, onPick: (Int) -> Nil) {
    render {
        <Button label={label(n)} onClick={onPick(n)} />
    }
}

component App {
    state items: [Int] = [1, 2]
    state on = false
    render {
        <Column>
            for i in items {
                <Row1 n={i} onPick={(x) -> { on = true }} />
            }
            if on {
                <Text>"On"</Text>
            } else if items.length > 3 {
                <Text>"Many"</Text>
            } else {
                <Text>"Off"</Text>
            }
            <Checkbox checked={on} label="On" onChange={v -> on = v} />
        </Column>
    }
}

spec "s" { feat "f" { expect label(1) == "n1" } }
"#;
        let p = parse_program(src).unwrap();
        assert_eq!(p.items.len(), 4);
        let comp = |name: &str| {
            p.items.iter().find_map(|i| match &i.value {
                Item::Component(c) if c.name == name => Some(c.clone()),
                _ => None,
            }).unwrap()
        };
        let app = comp("App").view.unwrap();
        assert_eq!(app.name, "Column");
        let ViewChild::For { var, body, .. } = &app.children[0] else { panic!("a for") };
        assert_eq!(var, "i");
        let ViewChild::View(row) = &body[0] else { panic!("a view") };
        // A callback to your own component is a value, not a handler.
        assert!(row.handlers.is_empty());
        assert!(row.args.iter().any(|a| a.name.as_deref() == Some("onPick")));
        let ViewChild::If { els, .. } = &app.children[1] else { panic!("an if") };
        assert!(matches!(els[0], ViewChild::If { .. }), "else if");
        let ViewChild::View(check) = &app.children[2] else { panic!("a view") };
        assert_eq!(check.handlers[0].param.as_deref(), Some("v"));
        // A built-in view's on... is a handler.
        assert_eq!(comp("Row1").view.unwrap().handlers.len(), 1);
    }

    #[test]
    fn render_outside_a_component_is_an_error() {
        assert!(parse_program("func f() {\n    render {\n <Text>Hi</Text>\n }\n}").is_err());
    }

    #[test]
    fn test_split_render_block_present() {
        let source = "component Foo {\n    state x = 1\n    render {\n        <Text>Hello</Text>\n    }\n}";
        let (ely_part, xml_start, _xml_end) = split_render_block(source).unwrap();
        assert!(xml_start.is_some());
        assert!(!ely_part.contains("render"));
    }

    #[test]
    fn test_split_render_block_absent() {
        let source = "component Foo { state x = 1 }";
        let (ely_part, xml_start, _) = split_render_block(source).unwrap();
        assert!(xml_start.is_none());
        assert_eq!(ely_part, source);
    }
}
