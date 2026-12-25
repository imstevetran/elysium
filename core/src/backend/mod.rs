pub mod js;
pub mod sourcemap;
pub mod lazy;
pub mod shake;
pub mod minify;
pub mod dart;
pub mod native_ui;
pub mod rust;
pub mod arduino;
pub mod rust_fast;
pub mod bindings;
pub mod codegen_tools;

/// Which themes the program declares (`theme { ... }`, `theme dark { ... }`):
/// the private functions `theme_light` and `theme_dark` the parser made.
pub fn themes(program: &crate::frontend::ast::Program) -> (bool, bool) {
    let has = |n: &str| program.items.iter().any(|i| matches!(&i.value, crate::frontend::ast::Item::Function(f) if f.name == n && f.params.is_empty()));
    (has("theme_light"), has("theme_dark"))
}
