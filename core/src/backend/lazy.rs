//! Which components can load lazily: those that only ever show inside an
//! `if` in markup (never the app's own component), so they may never be
//! needed. The web splits them into files of their own (see `shake::split`);
//! Flutter puts them in deferred libraries.

use crate::ast::*;
use std::collections::HashSet;

/// The smallest lazy file worth a request of its own (its code before
/// minifying, in bytes): under that, one request is quicker than two.
pub const LAZY_MIN: usize = 6000;

/// The components that only show inside an `if` in markup, by their
/// Elysium names, sorted.
pub fn conditional_components(program: &Program, root: Option<&str>) -> Vec<String> {
    let comps: HashSet<&str> = program
        .items
        .iter()
        .filter_map(|i| match &i.value {
            Item::Component(c) => Some(c.name.as_str()),
            _ => None,
        })
        .collect();
    let mut direct: HashSet<String> = HashSet::new();
    let mut maybe: HashSet<String> = HashSet::new();
    fn walk(v: &ViewNode, cond: bool, comps: &HashSet<&str>, direct: &mut HashSet<String>, maybe: &mut HashSet<String>) {
        if comps.contains(v.name.as_str()) {
            if cond {
                maybe.insert(v.name.clone());
            } else {
                direct.insert(v.name.clone());
            }
        }
        walk_children(&v.children, cond, comps, direct, maybe);
    }
    fn walk_children(cs: &[ViewChild], cond: bool, comps: &HashSet<&str>, direct: &mut HashSet<String>, maybe: &mut HashSet<String>) {
        for c in cs {
            match c {
                ViewChild::View(v) => walk(v, cond, comps, direct, maybe),
                ViewChild::If { then, els, .. } => {
                    walk_children(then, true, comps, direct, maybe);
                    walk_children(els, true, comps, direct, maybe);
                }
                ViewChild::For { body, .. } => walk_children(body, cond, comps, direct, maybe),
                ViewChild::Splice { .. } => {}
            }
        }
    }
    for i in &program.items {
        if let Item::Component(c) = &i.value {
            if let Some(v) = &c.view {
                walk(v, false, &comps, &mut direct, &mut maybe);
            }
        }
    }
    let mut out: Vec<String> = maybe.into_iter().filter(|n| !direct.contains(n) && Some(n.as_str()) != root).collect();
    out.sort();
    out
}
