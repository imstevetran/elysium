//! Every 3D function the native runtime has is wired on the other targets
//! too: in the JavaScript runtime's game object and in the Dart runtime's
//! list of 3D calls (a missing one fails only when a program calls it).

const NATIVE: &str = include_str!("../elysium-rt/src/game.rs");
const JS: &str = include_str!("../src/backend/js_runtime.js");
const DART: &str = include_str!("../src/backend/dart_runtime.dart");

#[test]
fn every_3d_function_is_on_every_target() {
    let line = NATIVE.lines().find(|l| l.contains("=> return crate::game3d::call(name, a)")).expect("the native 3D calls");
    let names: Vec<&str> = line.split("=>").next().unwrap().split('|').map(|n| n.trim().trim_matches('"')).filter(|n| !n.is_empty()).collect();
    assert!(names.len() > 10, "{:?}", names);
    let dart = DART.lines().find(|l| l.starts_with("const scene3dNames")).expect("the Dart 3D calls");
    for name in names {
        assert!(JS.contains(&format!("      {}: (", name)), "game.{} is missing from the JavaScript runtime", name);
        assert!(dart.contains(&format!("'{}'", name)), "game.{} is missing from the Dart runtime's scene3dNames", name);
    }
}
