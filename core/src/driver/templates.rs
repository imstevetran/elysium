//! The template gallery: `elysium new <category> <template> <name>` makes a
//! project from a template in `templates/<category>/<template>/` (a game
//! of a genre, an app of a kind), to change into something new instead of
//! starting from nothing. Each one runs, passes its specs and says in its
//! README where to change what.

/// One template: its category and name, a line on what it is, the kind of
/// project it is (for the run commands in AGENTS.md), its entry file and
/// its files (with `{name}` and `{Title}` filled in when it's made).
pub struct Template {
    pub category: &'static str,
    pub name: &'static str,
    pub about: &'static str,
    pub kind: &'static str,
    pub entry: &'static str,
    pub files: &'static [(&'static str, &'static str)],
}

/// The categories, with a line on each.
pub const CATEGORIES: &[(&str, &str)] = &[
    ("games", "games of common genres, to change into your own"),
    ("apps", "apps for iPhone, Android, desktop and the web, with screens, a theme and kept data"),
    ("web", "web pages and sites"),
];

macro_rules! file {
    ($dir:literal, $path:literal) => {
        ($path, include_str!(concat!("../../templates/", $dir, "/", $path)))
    };
}

/// Every template.
pub const TEMPLATES: &[Template] = &[
    Template {
        category: "games",
        name: "platformer",
        about: "run and jump across a level drawn as text; coins, a flag, a camera that follows",
        kind: "game",
        entry: "src/game.ely",
        files: &[file!("games/platformer", "src/game.ely"), file!("games/platformer", "README.md")],
    },
    Template {
        category: "games",
        name: "arena",
        about: "top-down: move, aim and fire at waves of enemies that close in (keyboard and mouse, or two sticks)",
        kind: "game",
        entry: "src/game.ely",
        files: &[file!("games/arena", "src/game.ely"), file!("games/arena", "README.md")],
    },
    Template {
        category: "games",
        name: "runner",
        about: "an endless runner: jump the crates, duck the birds, faster and faster; the best distance kept",
        kind: "game",
        entry: "src/game.ely",
        files: &[file!("games/runner", "src/game.ely"), file!("games/runner", "README.md")],
    },
    Template {
        category: "games",
        name: "match",
        about: "a tile-matching puzzle: swap neighbours to line up three, clear, fall and refill, in 30 moves",
        kind: "game",
        entry: "src/game.ely",
        files: &[file!("games/match", "src/game.ely"), file!("games/match", "README.md")],
    },
    Template {
        category: "apps",
        name: "habits",
        about: "a habit tracker: daily ticks, streaks, a page per habit with its last four weeks; kept between visits",
        kind: "app",
        entry: "src/app.elyx",
        files: &[file!("apps/habits", "src/app.elyx"), file!("apps/habits", "README.md")],
    },
    Template {
        category: "apps",
        name: "expenses",
        about: "an expense tracker: spending by category against a budget, in exact decimals; kept between visits",
        kind: "app",
        entry: "src/app.elyx",
        files: &[file!("apps/expenses", "src/app.elyx"), file!("apps/expenses", "README.md")],
    },
    Template {
        category: "web",
        name: "landing",
        about: "a product's landing page: headline, features, pricing, questions and a sign-up form; phone to desktop, dark mode",
        kind: "web",
        entry: "src/app.elyx",
        files: &[file!("web/landing", "src/app.elyx"), file!("web/landing", "README.md")],
    },
];

/// The category a word names (`game` and `games` are the same).
pub fn category(word: &str) -> Option<&'static str> {
    let w = word.trim_end_matches('s');
    CATEGORIES.iter().map(|(c, _)| *c).find(|c| c.trim_end_matches('s') == w)
}

/// A category's templates.
pub fn of(category: &str) -> Vec<&'static Template> {
    TEMPLATES.iter().filter(|t| t.category == category).collect()
}

/// The template `name` in `category`.
pub fn find(category: &str, name: &str) -> Option<&'static Template> {
    TEMPLATES.iter().find(|t| t.category == category && t.name == name)
}

/// The list `elysium new --list` prints: every category's templates, or one category's.
pub fn listing(only: Option<&str>) -> String {
    let mut out = String::new();
    for (c, what) in CATEGORIES {
        if only.is_some_and(|o| o != *c) {
            continue;
        }
        out.push_str(&format!("{}: {}\n", c, what));
        for t in of(c) {
            out.push_str(&format!("  {:<12} {}\n", t.name, t.about));
        }
    }
    out.push_str("\nMake one with `elysium new <category> <template> <name>`, e.g. `elysium new games platformer my-game`.\n");
    out
}
