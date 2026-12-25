//! `--target rust`: a program as a Cargo crate that Rust code depends on.
//! The crate's binary prints what the program prints on every target, and
//! a Rust program calls its public functions with Rust's own types.

use std::path::Path;
use std::process::Command;

fn cargo_run(dir: &Path, target: &Path) -> String {
    let out = Command::new("cargo")
        .args(["run", "-q"])
        .env("CARGO_TARGET_DIR", target)
        .current_dir(dir)
        .output()
        .unwrap();
    assert!(out.status.success(), "cargo run in {} failed:\n{}", dir.display(), String::from_utf8_lossy(&out.stderr));
    String::from_utf8_lossy(&out.stdout).to_string()
}

#[test]
fn a_program_becomes_a_crate_rust_calls() {
    if Command::new("cargo").arg("--version").output().is_err() {
        return;
    }
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let work = std::env::temp_dir().join(format!("ely-rust-target-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&work);
    let krate = work.join("rust_shapes");
    let build = Command::new(env!("CARGO_BIN_EXE_elysium"))
        .args(["build", "--target", "rust"])
        .arg(root.join("examples/rust_shapes.ely"))
        .arg("-o")
        .arg(&krate)
        .output()
        .unwrap();
    assert!(build.status.success(), "{}", String::from_utf8_lossy(&build.stderr));

    // Its public functions, typed.
    let lib = std::fs::read_to_string(krate.join("src/lib.rs")).unwrap();
    for sig in [
        "/// The area of a shape.\npub fn area(s: Value) -> Result<f64, Error>",
        "pub fn half(n: i64) -> Result<Result<i64, String>, Error>",
        "pub fn total(xs: Vec<i64>) -> Result<i64, Error>",
        "pub fn greet(name: &str) -> Result<String, Error>",
        "pub fn first_word(text: &str) -> Result<Option<String>, Error>",
        "pub mod shape {",
        "pub fn circle(r: f64) -> Value",
    ] {
        assert!(lib.contains(sig), "lib.rs has no `{}`", sig);
    }
    assert!(krate.join("elysium-rt/Cargo.toml").is_file(), "the runtime goes beside the crate");

    // One target folder for both, kept between runs: the runtime compiles once.
    let target = std::env::temp_dir().join("ely-rust-target-build");
    let expected = std::fs::read_to_string(root.join("tests/js_expected/rust_shapes.out")).unwrap();
    assert_eq!(cargo_run(&krate, &target), expected, "the crate's binary prints what the program prints");

    // A Rust program that depends on it.
    let user = work.join("user");
    std::fs::create_dir_all(user.join("src")).unwrap();
    std::fs::write(
        user.join("Cargo.toml"),
        "[package]\nname = \"user\"\nversion = \"0.1.0\"\nedition = \"2021\"\n\n[dependencies]\nrust_shapes = { path = \"../rust_shapes\" }\n\n[workspace]\n",
    )
    .unwrap();
    std::fs::write(
        user.join("src/main.rs"),
        r#"fn main() -> Result<(), rust_shapes::Error> {
    let sq = rust_shapes::shape::square(3.0);
    println!("area {}", rust_shapes::area(sq.clone())?);
    println!("case {:?} side {}", rust_shapes::case_of(&sq), rust_shapes::show_value(&rust_shapes::field_of(&sq, "side")));
    println!("half {:?} {:?}", rust_shapes::half(6)?, rust_shapes::half(7)?);
    println!("total {}", rust_shapes::total(vec![4, 5, 6])?);
    println!("{}", rust_shapes::greet("Rust")?);
    match rust_shapes::greet("") {
        Err(e) => println!("caught: {}", e),
        Ok(t) => println!("not caught: {}", t),
    }
    println!("first {:?} {:?}", rust_shapes::first_word("hello world")?, rust_shapes::first_word("")?);
    Ok(())
}
"#,
    )
    .unwrap();
    assert_eq!(
        cargo_run(&user, &target),
        "area 9\ncase Some(\"Square\") side 3.0\nhalf Ok(3) Err(\"odd\")\ntotal 15\nhi from Elysium, Rust (1 calls)\ncaught: no name\nfirst Some(\"hello\") None\n"
    );
    let _ = std::fs::remove_dir_all(&work);
}
