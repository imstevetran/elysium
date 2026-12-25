//! Style sheets (CSS, SCSS, Sass, Less) become view props and the theme.

use std::path::Path;
use std::process::Command;

fn elysium(args: &[&str]) -> std::process::Output {
    Command::new(env!("CARGO_BIN_EXE_elysium")).args(args).current_dir(env!("CARGO_MANIFEST_DIR")).output().unwrap()
}

/// The props a style sheet gives a view, in the built page.
fn built(file: &str, name: &str) -> (String, String) {
    let out = std::env::temp_dir().join(format!("ely-styles-{}-{}", name, std::process::id()));
    let build = elysium(&["build", "--target", "web", file, "-o", out.to_str().unwrap()]);
    let js = std::fs::read_to_string(out.join("app.js")).unwrap_or_default();
    let _ = std::fs::remove_dir_all(&out);
    assert!(build.status.success(), "{}", String::from_utf8_lossy(&build.stderr));
    (js, String::from_utf8_lossy(&build.stderr).to_string())
}

#[test]
fn an_scss_sheet_styles_the_views_and_the_theme() {
    let (js, _) = built("examples/styles.elyx", "scss");
    for want in ["Georgia", "#1f3a5f", "#1f2937", "1 #000000/8", "between"] {
        assert!(js.contains(want), "the page has no `{}`", want);
    }
    // A class is gone once its props are on the view.
    assert!(!js.contains("\"page\""), "the class name was left in");
}

#[test]
fn less_and_css_sheets_give_props_and_warn_about_the_rest() {
    let (js, warnings) = built("tests/styles/chips.elyx", "less");
    // A colour under the mouse is a prop; a padding under it isn't.
    for want in ["#ff6600", "#0000ff/50", "hoverColor"] {
        assert!(js.contains(want), "the page has no `{}`", want);
    }
    assert!(warnings.contains(".chip:hover { padding: 2px }"), "no warning for :hover's padding: {}", warnings);
}

#[test]
fn a_class_no_sheet_has_is_an_error() {
    let check = elysium(&["check", "tests/styles/unknown.elyx"]);
    let text = String::from_utf8_lossy(&check.stderr).to_string() + &String::from_utf8_lossy(&check.stdout);
    assert!(!check.status.success());
    assert!(text.contains("there's no style `.chip`") && text.contains(".box"), "{}", text);
    assert!(Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/styles/plain.css").exists());
}
