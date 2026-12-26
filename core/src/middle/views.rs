//! Components and views (decision 20): props are typed, views are checked
//! against what each view takes, `state` changes only in event handlers,
//! and a two-way binding needs `state` of the matching type.

use super::{BindKind, Type, TypeChecker};
use crate::ast::{Component, Expr, Literal, ViewChild, ViewNode};
use crate::error::CompileError;

/// A value a view takes.
#[derive(Clone, Copy, PartialEq)]
pub enum ArgType {
    String,
    Bool,
    Num,
    Float,
    /// Something shown as text: a string, number or `Bool`.
    Shown,
    /// A list (an Svg's `paths`: records of a path and how it's drawn).
    List,
    /// A view's size after layout: `{width, height}` in points (onLayout).
    Size,
}

impl ArgType {
    fn describe(self) -> &'static str {
        match self {
            ArgType::String => "a String",
            ArgType::Bool => "a Bool",
            ArgType::Num => "a number",
            ArgType::Float => "a Float",
            ArgType::Shown => "a String, number or Bool",
            ArgType::List => "a list",
            ArgType::Size => "a size",
        }
    }
    fn state_type(self) -> Type {
        match self {
            ArgType::String => Type::String,
            ArgType::Bool => Type::Bool,
            ArgType::Float | ArgType::Num => Type::Float,
            ArgType::Shown => Type::String,
            ArgType::List => Type::Array(Box::new(Type::Unknown)),
            ArgType::Size => Type::Record([("width".to_string(), Type::Float), ("height".to_string(), Type::Float)].into_iter().collect()),
        }
    }
}

/// What a built-in view takes.
pub struct ViewSpec {
    pub name: &'static str,
    /// Values given without a name: their type, and whether there can be several.
    pub positional: Option<(ArgType, bool)>,
    /// Named values: name, type, can it be a two-way binding?
    pub named: &'static [(&'static str, ArgType, bool)],
    /// Events: name and the type of the value the handler gets, if any.
    pub events: &'static [(&'static str, Option<ArgType>)],
    pub children: bool,
}

/// Every view takes these.
pub const COMMON: &[(&str, ArgType, bool)] = &[
    // A place on its screen that nav.go("/page#name") (or a Link to it) scrolls to.
    ("anchor", ArgType::String, false),
    // Room inside its edges: one number, or by side as in CSS ("12 20": top
    // and bottom, then the sides; "12 20 8 4": top, right, bottom, left).
    ("padding", ArgType::Shown, false),
    ("width", ArgType::Num, false),
    ("height", ArgType::Num, false),
    ("color", ArgType::String, false),
    ("background", ArgType::String, false),
    // The mouse pointer over the view: a CSS name ("pointer", "grab", "text",
    // "crosshair", "none"...) or a picture ("hand.png", its hot spot at the
    // corner, or "hand.png 4 2").
    ("cursor", ArgType::String, false),
    // Rounded corners, in points.
    ("radius", ArgType::Num, false),
    // A line around it: "1 #e4e4e7" (its width, then its colour), or a colour alone (1 wide).
    ("border", ArgType::String, false),
    // How high it floats over what's under it: 0 none, 1 a little, up to 4;
    // or "0 8 24 #1c191722" (across, down, blur, colour).
    ("shadow", ArgType::Shown, false),
    // How much shows through it: 0 (none of it shows) to 1.
    ("opacity", ArgType::Num, false),
    // Its background and text colour under the mouse, and its background while pressed.
    ("hoverBackground", ArgType::String, false),
    ("hoverColor", ArgType::String, false),
    ("pressedBackground", ArgType::String, false),
    // The ring the keyboard's focus draws around it: "3 #2e7d32" (its width,
    // then its colour), or "none". The theme's focus and focusWidth set it
    // for the whole app.
    ("focusRing", ArgType::String, false),
    // How the view comes in when it appears: "fade", "slide" (up from a
    // little below) or "scale" (grows from smaller).
    ("transition", ArgType::String, false),
    // Changes to its size, padding and colours glide instead of jumping.
    ("animate", ArgType::Bool, false),
    // Its share of the room its Row or Column leaves over (1: all of it, or
    // an equal share with the others that grow).
    ("grow", ArgType::Num, false),
    // The least and the most room it takes, in points.
    ("minWidth", ArgType::Num, false),
    ("maxWidth", ArgType::Num, false),
    ("minHeight", ArgType::Num, false),
    ("maxHeight", ArgType::Num, false),
    // In a Stack: pinned this far from its edges (left and right both: it
    // stretches between them).
    ("top", ArgType::Num, false),
    ("left", ArgType::Num, false),
    ("right", ArgType::Num, false),
    ("bottom", ArgType::Num, false),
    // What a screen reader says for it (an icon-only button: "Close").
    ("description", ArgType::String, false),
    // A toggle that's on, or something that opens (a menu, a section) that's open.
    ("pressed", ArgType::Bool, false),
    ("expanded", ArgType::Bool, false),
];

/// Events every view has: `onAppear` runs once, when the view is first
/// shown (to start a timer, or load what it shows).
/// `onLayout`: its size after layout, `{width, height}` in points, each
/// time it changes (the first layout too).
pub const COMMON_EVENTS: &[(&str, Option<ArgType>)] = &[("onAppear", None), ("onLayout", Some(ArgType::Size))];

/// `align` of a Row, Column or Grid: where children go across it.
pub const ALIGN: &[&str] = &["start", "center", "end", "stretch"];
/// `align` of a Text: where its lines go.
pub const TEXT_ALIGN: &[&str] = &["start", "center", "end"];
/// `justify` of a Row or Column: where children go along it.
pub const JUSTIFY: &[&str] = &["start", "center", "end", "between", "around", "evenly"];

pub const VIEWS: &[ViewSpec] = &[
    // weight 100..900 (bold is 700); font a family or the theme's "heading" or
    // "body" font; letterSpacing in points; lineHeight a multiple of the size;
    // align where the lines go; tabular: digits all as wide (for figures).
    ViewSpec {
        name: "Text",
        positional: Some((ArgType::Shown, true)),
        named: &[
            ("size", ArgType::Num, false),
            ("bold", ArgType::Bool, false),
            ("weight", ArgType::Num, false),
            ("font", ArgType::String, false),
            ("letterSpacing", ArgType::Num, false),
            ("lineHeight", ArgType::Num, false),
            ("align", ArgType::String, false),
            ("tabular", ArgType::Bool, false),
            // A heading, 1 (the page's title) to 6, for screen readers.
            ("heading", ArgType::Num, false),
            // The most lines it takes (1: it never wraps); the rest ends in "…".
            ("lines", ArgType::Num, false),
            // The label of the field beside it (a TextField's label).
            ("labels", ArgType::Bool, false),
        ],
        events: &[],
        // Only `<Span>`s (the elyx compiler makes each piece of text one).
        children: true,
    },
    // A Button shows its label, or the views it holds (an icon and a label: `<Button><Row>...</Row></Button>`).
    // A run of a Text in a style of its own: bolder, coloured, on a tint
    // (a chip in a sentence). Only inside a Text.
    ViewSpec {
        name: "Span",
        positional: Some((ArgType::Shown, true)),
        named: &[
            ("bold", ArgType::Bool, false),
            ("weight", ArgType::Num, false),
            ("italic", ArgType::Bool, false),
            ("underline", ArgType::Bool, false),
            ("size", ArgType::Num, false),
            ("font", ArgType::String, false),
            ("wrap", ArgType::Bool, false),
        ],
        events: &[],
        children: false,
    },
    ViewSpec { name: "Button", positional: Some((ArgType::String, false)), named: &[("label", ArgType::String, false), ("enabled", ArgType::Bool, false), ("variant", ArgType::String, false), ("size", ArgType::Num, false), ("weight", ArgType::Num, false), ("font", ArgType::String, false), ("lines", ArgType::Num, false), ("letterSpacing", ArgType::Num, false), ("tabular", ArgType::Bool, false), ("heading", ArgType::Num, false), ("submit", ArgType::Bool, false)], events: &[("onClick", None)], children: true },
    // keyboard: the phone's keyboard for it ("number", "decimal", "email",
    // "phone", "url"; "text" by default).
    ViewSpec { name: "TextField", positional: None, named: &[("value", ArgType::String, true), ("placeholder", ArgType::String, false), ("size", ArgType::Num, false), ("weight", ArgType::Num, false), ("font", ArgType::String, false), ("letterSpacing", ArgType::Num, false), ("tabular", ArgType::Bool, false), ("keyboard", ArgType::String, false), ("maxLength", ArgType::Num, false), ("autocomplete", ArgType::String, false), ("secure", ArgType::Bool, false), ("problem", ArgType::String, false), ("note", ArgType::String, false)], events: &[("onChange", Some(ArgType::String)), ("onSubmit", Some(ArgType::String))], children: false },
    ViewSpec { name: "Checkbox", positional: None, named: &[("checked", ArgType::Bool, true), ("label", ArgType::String, false)], events: &[("onChange", Some(ArgType::Bool))], children: false },
    ViewSpec { name: "Switch", positional: None, named: &[("on", ArgType::Bool, true), ("label", ArgType::String, false)], events: &[("onChange", Some(ArgType::Bool))], children: false },
    ViewSpec { name: "Slider", positional: None, named: &[("value", ArgType::Float, true), ("min", ArgType::Num, false), ("max", ArgType::Num, false)], events: &[("onChange", Some(ArgType::Float))], children: false },
    // A link: its text, and the screen it goes to (to="/house/3", which
    // `nav.path()` then gives) or a web address ("https://...", opened in
    // the browser). Clicking it runs `nav.go(to)`. Its text takes Text's
    // type (size, weight, font, letterSpacing) and is underlined unless
    // underline={false}; or it holds views (a picture, a pill), not underlined.
    ViewSpec {
        name: "Link",
        positional: Some((ArgType::Shown, true)),
        named: &[
            ("to", ArgType::String, false),
            ("size", ArgType::Num, false),
            ("bold", ArgType::Bool, false),
            ("weight", ArgType::Num, false),
            ("font", ArgType::String, false),
            ("letterSpacing", ArgType::Num, false),
            ("underline", ArgType::Bool, false),
        ],
        events: &[("onClick", None)],
        children: true,
    },
    ViewSpec { name: "Image", positional: Some((ArgType::String, false)), named: &[("src", ArgType::String, false)], events: &[], children: false },
    // A vector drawing: SVG path data ("M24 96 120 20 216 96"), drawn with a
    // line (stroke, strokeWidth) and filled (fill, or the text colour when it
    // has neither), scaled to fit its width and height. viewBox ("0 0 24 24")
    // is the path's room; without one it's the path's own bounds.
    ViewSpec {
        name: "Svg",
        positional: None,
        named: &[
            ("path", ArgType::String, false),
            ("stroke", ArgType::String, false),
            ("strokeWidth", ArgType::Num, false),
            ("fill", ArgType::String, false),
            ("viewBox", ArgType::String, false),
            // dash="6 4": a dashed line (on, off, ...), as SVG's stroke-dasharray.
            ("dash", ArgType::String, false),
            // Several paths, each drawn its own way: [{"path": "M...", "stroke":
            // "#1f3a5f", "strokeWidth": 2, "dash": "4 3"}, {"path": "...", "fill": "primary"}].
            ("paths", ArgType::List, false),
        ],
        events: &[],
        children: false,
    },
    ViewSpec { name: "Spacer", positional: None, named: &[("size", ArgType::Num, false)], events: &[], children: false },
    ViewSpec { name: "Column", positional: None, named: &[("spacing", ArgType::Num, false), ("align", ArgType::String, false), ("justify", ArgType::String, false), ("fill", ArgType::Bool, false), ("form", ArgType::Bool, false)], events: &[("onSubmit", None)], children: true },
    // wrap={true}: children that don't fit go on to the next line.
    ViewSpec { name: "Row", positional: None, named: &[("spacing", ArgType::Num, false), ("align", ArgType::String, false), ("justify", ArgType::String, false), ("wrap", ArgType::Bool, false)], events: &[], children: true },
    // Children in `columns` equal columns, row after row, each row as tall as its tallest.
    ViewSpec { name: "Grid", positional: None, named: &[("columns", ArgType::Num, false), ("spacing", ArgType::Num, false), ("align", ArgType::String, false)], events: &[], children: true },
    ViewSpec { name: "Stack", positional: None, named: &[], events: &[], children: true },
    ViewSpec { name: "ScrollView", positional: None, named: &[("horizontal", ArgType::Bool, false), ("spacing", ArgType::Num, false)], events: &[], children: true },
    ViewSpec { name: "ListView", positional: None, named: &[("spacing", ArgType::Num, false)], events: &[], children: true },
    // heading={2} on a Button or a clickable Card: a heading that holds the
    // button (<h2><button>), so a screen reader can jump between them.
    ViewSpec { name: "Card", positional: None, named: &[("heading", ArgType::Num, false)], events: &[("onClick", None)], children: true },
    // A panel at the bottom of its Stack, over the views before it (a phone's
    // inspector): `peek` tall, with a handle that opens it (a tap or a drag)
    // to `height`, or 85% of the Stack. Its views scroll inside it. With
    // `open` and `onChange` the app holds whether it's open; else it does.
    // Its `description` names its handle for screen readers, `radius` rounds
    // its top corners, and `handleColor` colours its handle.
    ViewSpec { name: "Sheet", positional: None, named: &[("open", ArgType::Bool, false), ("peek", ArgType::Num, false), ("height", ArgType::Num, false), ("handleColor", ArgType::String, false), ("handleSize", ArgType::String, false), ("spacing", ArgType::Num, false)], events: &[("onChange", Some(ArgType::Bool))], children: true },
    // A game in a box of the page: `onFrame` runs each frame with the seconds
    // since the last, and game.* draws in the box (game.width() is its width).
    ViewSpec { name: "Game", positional: None, named: &[], events: &[("onFrame", Some(ArgType::Float))], children: false },
    ViewSpec { name: "Screen", positional: None, named: &[("title", ArgType::String, false), ("showTitle", ArgType::Bool, false)], events: &[], children: true },
];

/// `Views`: views given to a component between its tags.
pub fn is_views(t: &Type) -> bool {
    matches!(t, Type::Named(n, args) if n == "Views" && args.is_empty())
}

pub fn view_spec(name: &str) -> Option<&'static ViewSpec> {
    VIEWS.iter().find(|v| v.name == name)
}

/// What a component takes, for using it inside other views.
#[derive(Clone, Debug)]
pub struct ComponentSig {
    pub props: Vec<(String, Type, bool /* has default */)>,
}

impl TypeChecker {
    pub(super) fn register_component(&mut self, c: &Component) {
        let props = c
            .params
            .iter()
            .map(|p| {
                let t = p.type_ann.as_ref().map(|t| self.resolve_type_expr(t)).unwrap_or(Type::Unknown);
                // `size: Int = 16` or `note: String?` may be left out.
                let optional = p.default.is_some() || matches!(p.type_ann, Some(crate::ast::TypeExpr::Option(_)));
                (p.name.clone(), t, optional)
            })
            .collect();
        self.components.insert(c.name.clone(), ComponentSig { props });
    }

    pub(super) fn check_component(&mut self, c: &Component) {
        let prev_fn = std::mem::replace(&mut self.current_fn, format!("component {}", c.name));
        self.push_scope();
        for p in &c.params {
            if p.type_ann.is_none() {
                self.errors.push(CompileError::new(format!(
                    "prop `{}` of `{}` needs a type, for example `{}: String`",
                    p.name, c.name, p.name
                )));
            }
            let t = p.type_ann.as_ref().map(|t| self.resolve_type_expr(t)).unwrap_or(Type::Unknown);
            if let Some(d) = &p.default {
                // A default is written out, so it means the same wherever the
                // component is used.
                if !written_out(d) {
                    self.errors.push(CompileError::new(format!(
                        "the default of prop `{}` is a value written out (a number, text, true or false, nil, or a list or record of those); for one worked out, make the prop optional (`{}: T?`) and work it out in the component",
                        p.name, p.name
                    )));
                }
                let dt = self.check_expr(d);
                if let Err(msg) = self.check_type_equality(&dt, &t) {
                    self.errors.push(CompileError::new(format!(
                        "prop `{}` of `{}` is {}, but its default is {}: {}",
                        p.name,
                        c.name,
                        self.type_display(&t),
                        self.type_display(&dt),
                        msg
                    )));
                }
            }
            self.declare(&p.name, t, BindKind::Param);
        }
        for s in &c.state_vars {
            let init = s.initial_value.as_ref().map(|e| self.check_expr(e)).unwrap_or(Type::Unknown);
            let t = match &s.type_ann {
                Some(te) => {
                    let declared = self.resolve_type_expr(te);
                    if let Err(msg) = self.check_type_equality(&init, &declared) {
                        self.errors.push(CompileError::new(format!(
                            "state `{}` is {} but starts as {}: {}",
                            s.name,
                            self.type_display(&declared),
                            self.type_display(&init),
                            msg
                        )));
                    }
                    declared
                }
                None => {
                    if matches!(self.shallow(&init), Type::Nil) {
                        self.errors.push(CompileError::new(format!(
                            "state `{}` starts as nil, so give it a type: `state {}: String? = nil`",
                            s.name, s.name
                        )));
                    }
                    init
                }
            };
            self.declare(&s.name, t, BindKind::State);
        }
        // Statements before the view run while it is built.
        for stmt in &c.body.statements {
            self.check_stmt(&stmt.value);
        }
        if let Some(v) = &c.view {
            self.check_view(v);
        }
        self.pop_scope();
        self.current_fn = prev_fn;
    }

    fn known_views(&self) -> Vec<String> {
        let mut names: Vec<String> = VIEWS.iter().map(|v| v.name.to_string()).collect();
        names.extend(self.components.keys().cloned());
        names
    }

    fn arg_fits(&mut self, t: &Type, want: ArgType) -> bool {
        match (self.shallow(t), want) {
            (Type::Unknown | Type::Error | Type::Never | Type::Var(_), _) => true,
            (Type::String, ArgType::String) => true,
            (Type::Bool, ArgType::Bool) => true,
            (Type::Int | Type::Float, ArgType::Num) => true,
            (Type::Float | Type::Int, ArgType::Float) => true,
            (Type::String | Type::Int | Type::Float | Type::Bool, ArgType::Shown) => true,
            (Type::Array(_), ArgType::List) => true,
            _ => false,
        }
    }

    fn check_view(&mut self, v: &ViewNode) {
        if let Some(sig) = self.components.get(&v.name).cloned() {
            self.check_component_use(v, &sig);
            return;
        }
        let Some(spec) = view_spec(&v.name) else {
            let hint = {
                let names = self.known_views();
                closest(&v.name, &names).map(|n| format!(" Did you mean `{}`?", n)).unwrap_or_default()
            };
            self.errors.push(CompileError::new(format!("`{}` isn't a view or a component.{}", v.name, hint)));
            for a in &v.args {
                self.check_expr(&a.value);
            }
            self.check_view_children(&v.children);
            return;
        };
        let mut positional = 0;
        for a in &v.args {
            let found = self.errors.len();
            self.check_view_arg(v, &spec, a, &mut positional);
            if let Some(span) = &a.span {
                self.place(found, span);
            }
        }
        self.check_view_rest(v, &spec);
    }

    fn check_view_arg(&mut self, v: &ViewNode, spec: &ViewSpec, a: &crate::ast::ViewArg, positional: &mut usize) {
        {
            let t = self.check_expr(&a.value);
            match &a.name {
                None => {
                    *positional += 1;
                    match spec.positional {
                        Some((want, many)) => {
                            if *positional > 1 && !many {
                                self.errors.push(CompileError::new(format!("`{}` takes one value without a name", v.name)));
                            } else if !self.arg_fits(&t, want) {
                                self.errors.push(CompileError::new(format!(
                                    "`{}` shows {}, but this is {}",
                                    v.name,
                                    want.describe(),
                                    self.type_display(&t)
                                )));
                            }
                        }
                        None => self.errors.push(CompileError::new(format!(
                            "`{}` takes only named values, for example `{}({}: ...)`",
                            v.name,
                            v.name,
                            spec.named.first().map(|n| n.0).unwrap_or("padding")
                        ))),
                    }
                }
                // `key`: which one this is, for every view (a new key makes a
                // new view, which runs its onAppear again).
                Some(n) if n == "key" => {}
                Some(n) => {
                    let found = spec.named.iter().chain(COMMON.iter()).find(|x| x.0 == n.as_str());
                    let Some(&(_, want, can_bind)) = found else {
                        let names: Vec<String> = spec.named.iter().chain(COMMON.iter()).map(|x| x.0.to_string()).collect();
                        let hint = closest(n, &names).map(|c| format!(" Did you mean `{}`?", c)).unwrap_or_default();
                        self.errors.push(CompileError::new(format!(
                            "`{}` has no `{}`.{} It takes: {}",
                            v.name,
                            n,
                            hint,
                            names.join(", ")
                        )));
                        return;
                    };
                    // align="centre": a word it doesn't know.
                    let words = match n.as_str() {
                        "align" if v.name == "Text" => Some(TEXT_ALIGN),
                        "align" => Some(ALIGN),
                        "justify" => Some(JUSTIFY),
                        _ => None,
                    };
                    if let (Some(words), Expr::Literal(lit)) = (words, &a.value) {
                        if let Literal::String(w) = &lit.value {
                            if !words.contains(&w.as_str()) {
                                let all: Vec<String> = words.iter().map(|w| w.to_string()).collect();
                                let hint = closest(w, &all).map(|c| format!(" Did you mean \"{}\"?", c)).unwrap_or_default();
                                self.errors.push(CompileError::new(format!(
                                    "`{}` of `{}` is one of {}, not \"{}\".{}",
                                    n,
                                    v.name,
                                    words.iter().map(|w| format!("\"{}\"", w)).collect::<Vec<_>>().join(", "),
                                    w,
                                    hint
                                )));
                            }
                        }
                    }
                    // An optional (`pressed={on}` with `on: Bool?`): nil leaves the
                    // prop as if it weren't given.
                    let t = match self.shallow(&t) {
                        Type::Option(inner) if !a.binding => *inner,
                        _ => t,
                    };
                    if a.binding {
                        self.check_binding(v, n, &a.value, want, can_bind, &t);
                    } else if !self.arg_fits(&t, want) {
                        self.errors.push(CompileError::new(format!(
                            "`{}` of `{}` is {}, but this is {}",
                            n,
                            v.name,
                            want.describe(),
                            self.type_display(&t)
                        )));
                    }
                }
            }
        }
    }

    fn check_view_rest(&mut self, v: &ViewNode, spec: &ViewSpec) {
        if !spec.children && !v.children.is_empty() {
            self.errors.push(CompileError::new(format!(
                "`{}` can't hold other views. Put them next to it in a `Column` or `Row`",
                v.name
            )));
        }
        self.check_view_children(&v.children);
        for h in &v.handlers {
            let Some(&(_, value)) = spec.events.iter().chain(COMMON_EVENTS).find(|e| e.0 == h.event) else {
                let list = spec.events.iter().chain(COMMON_EVENTS).map(|e| e.0).collect::<Vec<_>>().join(", ");
                self.errors.push(CompileError::new(format!("`{}` has no event `{}`. Its events: {}", v.name, h.event, list)));
                continue;
            };
            let param = h.param.as_ref().map(|p| (p.clone(), value.map(|t| t.state_type()).unwrap_or(Type::Nil)));
            if h.param.is_some() && value.is_none() {
                self.errors.push(CompileError::new(format!(
                    "`{}` of `{}` gives no value, so write `{} {{ ... }}` without `{} ->`",
                    h.event,
                    v.name,
                    h.event,
                    h.param.as_deref().unwrap_or("x")
                )));
            }
            self.check_handler(&h.body, param);
        }
    }

    fn check_binding(&mut self, v: &ViewNode, arg: &str, value: &crate::ast::Expr, want: ArgType, can_bind: bool, t: &Type) {
        let target = match value {
            crate::ast::Expr::Identifier(n) => n.clone(),
            _ => String::new(),
        };
        if !can_bind {
            self.errors.push(CompileError::new(format!(
                "`{}` of `{}` can't be bound with `<-`; give it a value with `{}: ...`",
                arg, v.name, arg
            )));
            return;
        }
        if self.kind_of(&target) != Some(BindKind::State) {
            self.errors.push(CompileError::new(format!(
                "`{} <- {}` binds `{}` to the view, so `{}` must be the component's `state`",
                arg, target, target, target
            )));
            return;
        }
        let fits = match (self.shallow(t), want) {
            (Type::Float, ArgType::Float) => true,
            (Type::Unknown | Type::Error, _) => true,
            (other, w) => w != ArgType::Float && w != ArgType::Num && self.arg_fits(&other, w) && w != ArgType::Shown,
        };
        if !fits {
            self.errors.push(CompileError::new(format!(
                "`{}` of `{}` holds {}, but state `{}` is {}",
                arg,
                v.name,
                want.describe(),
                target,
                self.type_display(t)
            )));
        }
    }

    fn check_component_use(&mut self, v: &ViewNode, sig: &ComponentSig) {
        let mut given: Vec<String> = Vec::new();
        for (i, a) in v.args.iter().enumerate() {
            // A function passed to a component is called later, on an event,
            // so it may change state like an event handler.
            let callback = matches!(a.value, crate::ast::Expr::Lambda { .. });
            let now = self.in_handler || callback;
            let prev = std::mem::replace(&mut self.in_handler, now);
            let t = self.check_expr(&a.value);
            self.in_handler = prev;
            // `key`: which item of a list this is, for every view.
            if a.name.as_deref() == Some("key") {
                continue;
            }
            let prop = match &a.name {
                Some(n) => sig.props.iter().find(|p| &p.0 == n),
                None => sig.props.get(i),
            };
            let Some((pname, pt, _)) = prop.cloned() else {
                let names: Vec<String> = sig.props.iter().map(|p| p.0.clone()).collect();
                self.errors.push(CompileError::new(match &a.name {
                    Some(n) => format!(
                        "`{}` has no prop `{}`. Its props: {}",
                        v.name,
                        n,
                        if names.is_empty() { "none".into() } else { names.join(", ") }
                    ),
                    None => format!("`{}` takes {} prop{}", v.name, names.len(), if names.len() == 1 { "" } else { "s" }),
                }));
                continue;
            };
            if a.binding {
                self.errors.push(CompileError::new(format!(
                    "props are passed with `{}: ...`; `<-` binds only built-in inputs",
                    pname
                )));
            }
            if let Err(msg) = self.check_type_equality(&t, &pt) {
                self.errors.push(CompileError::new(format!(
                    "prop `{}` of `{}` is {}, but this is {}: {}",
                    pname,
                    v.name,
                    self.type_display(&pt),
                    self.type_display(&t),
                    msg
                )));
            }
            given.push(pname);
        }
        // Views between its tags are its `children: Views`, if it takes them.
        let takes_children = sig.props.iter().any(|(n, t, _)| n == "children" && is_views(t));
        if !v.children.is_empty() {
            if takes_children {
                if given.iter().any(|g| g == "children") {
                    self.errors.push(CompileError::new(format!("`{}` has its `children` between its tags or as a prop, not both", v.name)));
                }
                self.check_view_children(&v.children);
                given.push("children".into());
            } else {
                self.errors.push(CompileError::new(format!(
                    "`{}` is a component and can't hold other views. To take them, give it a prop `children: Views` and put `{{children}}` in its markup",
                    v.name
                )));
            }
        } else if takes_children {
            // None given: no views.
            given.push("children".into());
        }
        for (p, _, has_default) in &sig.props {
            if !has_default && !given.contains(p) {
                self.errors.push(CompileError::new(format!("`{}` needs its prop `{}`", v.name, p)));
            }
        }
        if let Some(h) = v.handlers.first() {
            self.errors.push(CompileError::new(format!(
                "`{}` is a component and has no event `{}`. Pass a function as a prop instead",
                v.name, h.event
            )));
        }
    }

    fn check_view_children(&mut self, children: &[ViewChild]) {
        for c in children {
            match c {
                ViewChild::View(v) => self.check_view(v),
                ViewChild::Splice { expr, at } => {
                    let found = self.errors.len();
                    let t = self.check_expr(expr);
                    if !matches!(self.shallow(&t), Type::Unknown | Type::Error | Type::Var(_)) && !is_views(&t) {
                        self.errors.push(CompileError::new(format!(
                            "`{{...}}` among views puts views in: it takes a component's `children: Views`, but this is {}. Show a value with <Text>",
                            self.type_display(&t)
                        )));
                    }
                    if let Some(at) = at {
                        self.place(found, at);
                    }
                }
                ViewChild::If { cond, then, els, at } => {
                    let found = self.errors.len();
                    let t = self.check_expr(cond);
                    if !matches!(self.shallow(&t), Type::Bool | Type::Unknown | Type::Error | Type::Var(_)) {
                        self.errors.push(CompileError::new(format!(
                            "a view's `if` needs a Bool, but this is {}",
                            self.type_display(&t)
                        )));
                    }
                    if let Some(at) = at {
                        self.place(found, at);
                    }
                    self.check_view_children(then);
                    self.check_view_children(els);
                }
                ViewChild::For { var, iter, body, at } => {
                    let found = self.errors.len();
                    let t = self.check_expr(iter);
                    let elem = match self.shallow(&t) {
                        Type::Array(e) => *e,
                        Type::Unknown | Type::Error | Type::Var(_) => Type::Unknown,
                        other => {
                            self.errors.push(CompileError::new(format!(
                                "a view's `for` goes through a list, but this is {}",
                                self.type_display(&other)
                            )));
                            Type::Unknown
                        }
                    };
                    if let Some(at) = at {
                        self.place(found, at);
                    }
                    self.push_scope();
                    self.declare(var, elem, BindKind::LoopVar);
                    self.check_view_children(body);
                    self.pop_scope();
                }
            }
        }
    }

    fn check_handler(&mut self, body: &crate::ast::Block, param: Option<(String, Type)>) {
        let prev = std::mem::replace(&mut self.in_handler, true);
        self.push_scope();
        if let Some((n, t)) = param {
            self.declare(&n, t, BindKind::Param);
        }
        for s in &body.statements {
            let found = self.errors.len();
            self.check_stmt(&s.value);
            self.place(found, &s.span);
        }
        self.pop_scope();
        self.in_handler = prev;
    }

    fn kind_of(&self, name: &str) -> Option<BindKind> {
        self.kinds.iter().rev().find_map(|k| k.get(name).copied())
    }
}

pub(crate) fn closest(name: &str, names: &[String]) -> Option<String> {
    fn distance(a: &str, b: &str) -> usize {
        let a: Vec<char> = a.to_lowercase().chars().collect();
        let b: Vec<char> = b.to_lowercase().chars().collect();
        let mut prev: Vec<usize> = (0..=b.len()).collect();
        for i in 1..=a.len() {
            let mut cur = vec![i; b.len() + 1];
            for j in 1..=b.len() {
                let cost = if a[i - 1] == b[j - 1] { 0 } else { 1 };
                cur[j] = (prev[j] + 1).min(cur[j - 1] + 1).min(prev[j - 1] + cost);
            }
            prev = cur;
        }
        prev[b.len()]
    }
    let limit = if name.len() <= 4 { 1 } else { 2 };
    names
        .iter()
        .map(|n| (distance(name, n), n))
        .filter(|(d, _)| *d <= limit)
        .min()
        .map(|(_, n)| n.clone())
}

/// A value written out: a literal, a negative number, or a list or record of them.
fn written_out(e: &crate::ast::Expr) -> bool {
    use crate::ast::Expr;
    match e {
        Expr::Literal(_) => true,
        Expr::UnaryOp { operand, .. } => matches!(&operand.value, Expr::Literal(_)),
        Expr::Array(items) => items.iter().all(|i| written_out(&i.value)),
        Expr::Record(fields) => fields.iter().all(|(_, v)| written_out(&v.value)),
        _ => false,
    }
}
