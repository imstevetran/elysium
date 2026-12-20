//! Compile pipeline: type-check → MIR → LLVM → link.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use crate::ast;
use crate::backend::codegen;
use crate::debug;
use crate::error;
use crate::extension;
use crate::hir;
use crate::mir;
use crate::ownership;
use crate::parser;
use crate::type_checker;

use super::desugar::{desugar_builtin_calls, desugar_contracts, desugar_destructuring, desugar_for_loops};
use super::imports::{find_project_root, load_with_imports};
use super::source::{has_imports, read_source};
use super::stubs::{filter_stubs, filter_stubs_raw};

/// Compile a C source file to a .o file (no caching; extensions change infrequently).
pub fn compile_c_file(c_path: &Path) -> error::Result<PathBuf> {
    let cache_dir = std::env::temp_dir().join("elysium_ext_cache");
    let _ = fs::create_dir_all(&cache_dir);
    let stem = c_path.file_stem().unwrap_or_default();
    let o_path = cache_dir.join(format!("{}.o", stem.to_string_lossy()));
    let status = Command::new("clang")
        .arg("-c")
        .arg(c_path)
        .arg("-o")
        .arg(&o_path)
        .status()
        .map_err(|e| error::CompileError::new(format!("failed to compile extension C file: {}", e)))?;
    if !status.success() {
        return Err(error::CompileError::new(
            format!("clang compilation of `{}` failed", c_path.display())
        ));
    }
    Ok(o_path)
}

/// Compile the merged program (root + all imports) through the full pipeline.
/// The caller type-checks the program as written, before the native rewrites.
pub fn compile_merged(
    source: &str,
    program: &ast::Program,
    file_path: &str,
    debug_enabled: bool,
    emit_ir: bool,
    output: Option<PathBuf>,
) -> error::Result<()> {
    // Ownership check
    let mut ownership = ownership::OwnershipChecker::new();
    ownership.check_program(program)?;

    // Lower: AST → HIR → MIR
    let hir_program = hir::lower(program, source);
    let mir_program = mir::lower(&hir_program, 1);

    // Codegen
    let mut codegen = codegen::Codegen::new("elysium_program")?;

    if debug_enabled {
        let debug_info = debug::DebugInfo::new();
        codegen.set_debug_info(debug_info);
    }

    codegen.compile(&mir_program, file_path)?;

    if emit_ir {
        println!("{}", codegen.print_ir());
    } else {
        let out_path = output.unwrap_or_else(|| PathBuf::from("a.out"));

        // Load extension runtime files
        let project_root = find_project_root(Path::new(".")).unwrap_or_else(|| PathBuf::from("."));
        let extensions = extension::load_extensions(&project_root)?;
        let mut ext_o_files: Vec<PathBuf> = Vec::new();
        for ext in &extensions {
            for runtime_path in &ext.runtime_files {
                let o_path = compile_c_file(runtime_path)?;
                ext_o_files.push(o_path);
            }
        }

        // Write LLVM bitcode
        let bc_path = out_path.with_extension("bc");
        codegen.write_to_file(bc_path.to_str().unwrap())?;

        // Compile .bc to .o
        let obj_path = out_path.with_extension("o");
        let compile_status = Command::new("clang")
            .arg("-c")
            .arg(&bc_path)
            .arg("-o")
            .arg(&obj_path)
            .status()
            .map_err(|e| error::CompileError::new(format!("failed to compile .bc: {}", e)))?;

        if !compile_status.success() {
            let _ = fs::remove_file(&bc_path);
            return Err(error::CompileError::new("clang compilation of .bc failed"));
        }

        // Link: .o + extension .o files -> executable
        let mut link_cmd = Command::new("clang");
        link_cmd.arg("-o").arg(&out_path)
            .arg(&obj_path);
        for ext_o in &ext_o_files {
            link_cmd.arg(ext_o);
        }
        link_cmd.arg("-lm")
            .arg("-framework").arg("CoreFoundation");

        let status = link_cmd.status()
            .map_err(|e| error::CompileError::new(format!("failed to invoke clang: {}", e)))?;

        if !status.success() {
            let _ = fs::remove_file(&bc_path);
            let _ = fs::remove_file(&obj_path);
            return Err(error::CompileError::new("linking with clang failed"));
        }

        // Clean up intermediate files
        let _ = fs::remove_file(&bc_path);
        let _ = fs::remove_file(&obj_path);

        println!("Compiled to {}", out_path.display());
    }

    Ok(())
}

pub fn compile_file(file: &PathBuf, output: Option<PathBuf>, emit_ir: bool, debug_enabled: bool, env: &str) -> error::Result<()> {
    let file_path = file.to_string_lossy().to_string();

    let (source, mut program) = if has_imports(file)? {
        let (src, p, aliases) = load_with_imports(file)?;
        (src, filter_stubs(p, &aliases, env))
    } else {
        let source = read_source(file)?;
        let mut parser = parser::Parser::new(&source);
        let program = parser.parse_program()?;
        let program = filter_stubs_raw(program, env);
        (source, program)
    };
    super::platform::select_platform(&mut program, Some("native"))?;
    desugar_destructuring(&mut program);
    desugar_contracts(&mut program);
    // Check the program as written, before the native backend's rewrites.
    type_checker::TypeChecker::new().check_program(&program)?;
    desugar_for_loops(&mut program);
    desugar_builtin_calls(&mut program);

    compile_merged(&source, &program, &file_path, debug_enabled, emit_ir, output)
}

pub fn compile_and_run(file: &PathBuf, debug_enabled: bool, emit_ir: bool, env: &str) -> error::Result<()> {
    let file_path = file.to_string_lossy().to_string();

    let (source, mut program) = if has_imports(file)? {
        let (src, p, aliases) = load_with_imports(file)?;
        (src, filter_stubs(p, &aliases, env))
    } else {
        let source = read_source(file)?;
        let mut parser = parser::Parser::new(&source);
        let program = parser.parse_program()?;
        let program = filter_stubs_raw(program, env);
        (source, program)
    };
    super::platform::select_platform(&mut program, Some("native"))?;
    desugar_destructuring(&mut program);
    desugar_contracts(&mut program);
    // Check the program as written, before the native backend's rewrites.
    type_checker::TypeChecker::new().check_program(&program)?;
    desugar_for_loops(&mut program);
    desugar_builtin_calls(&mut program);

    // Build to a temporary program, run it, and pass on its exit code.
    // (This used to build to `output.bc`, which the cleanup step then deleted,
    // so `run` never ran anything.)
    let exe = std::env::temp_dir().join(format!("elysium-run-{}", std::process::id()));
    compile_merged(&source, &program, &file_path, debug_enabled, emit_ir, Some(exe.clone()))?;
    if emit_ir {
        return Ok(());
    }
    let status = Command::new(&exe)
        .status()
        .map_err(|e| error::CompileError::new(format!("failed to run the program: {}", e)))?;
    let _ = fs::remove_file(&exe);
    if !status.success() {
        std::process::exit(status.code().unwrap_or(1));
    }
    Ok(())
}

pub fn check_file(file: &PathBuf, env: &str) -> error::Result<()> {
    let (_source, mut program) = if has_imports(file)? {
        let (src, p, aliases) = load_with_imports(file)?;
        (src, filter_stubs(p, &aliases, env))
    } else {
        let source = read_source(file)?;
        let mut parser = parser::Parser::new(&source);
        let program = parser.parse_program()?;
        let program = filter_stubs_raw(program, env);
        (source, program)
    };
    super::platform::select_platform(&mut program, None)?;
    desugar_destructuring(&mut program);
    desugar_contracts(&mut program);

    // Check the program as written, before the native backend's rewrites.
    let mut type_checker = type_checker::TypeChecker::new();
    if let Err(first) = type_checker.check_program(&program) {
        let all = type_checker.errors();
        if all.len() > 1 {
            eprintln!("{} problems:", all.len());
            for e in all.iter().skip(1) {
                eprintln!("  - {}", e.message);
            }
            eprintln!("and first:");
        }
        return Err(first);
    }

    let mut ownership = ownership::OwnershipChecker::new();
    ownership.check_program(&program)?;

    let checks = type_checker.runtime_checks();
    if !checks.is_empty() {
        println!(
            "{} contract check{} the compiler couldn't prove; {} run when the program runs:",
            checks.len(),
            if checks.len() == 1 { "" } else { "s" },
            if checks.len() == 1 { "it will" } else { "they will" }
        );
        for c in checks {
            println!("  - {}", c);
        }
    }
    println!("Type check passed.");
    Ok(())
}

// ==================== JavaScript target (Phase 6) ====================

/// Load, desugar and check a program for the JavaScript backend, then write
/// it out. Returns the path written. Checking happens before the native-only
/// rewrites, so the backend sees `for` loops, records and module calls as
/// written.
pub fn build_js(file: &PathBuf, output: Option<PathBuf>, env: &str, test: bool) -> error::Result<PathBuf> {
    let (program, type_checker) = load_checked(file, env, "js")?;
    let mode = if test { crate::backend::js::JsMode::Test } else { crate::backend::js::JsMode::Run };
    let js = crate::backend::js::emit_program(&program, Some(&type_checker), mode);
    let out = output.unwrap_or_else(|| file.with_extension("js"));
    fs::write(&out, js).map_err(|e| error::CompileError::new(format!("couldn't write {}: {}", out.display(), e)))?;
    Ok(out)
}

/// Load a program (with its imports), keep the bodies for `target`, desugar
/// what every non-native backend shares, and type-check it.
pub fn load_checked(file: &PathBuf, env: &str, target: &str) -> error::Result<(ast::Program, type_checker::TypeChecker)> {
    let mut program = if file.extension().map_or(false, |e| e == "elyx") {
        let source = read_source(file)?;
        let elyx_file = crate::elyx::parse_elyx(&source)?;
        ast::Program { items: vec![ast::Node::new(ast::Item::Component(elyx_file.component.value), elyx_file.component.span)] }
    } else if has_imports(file)? {
        let (_src, p, aliases) = load_with_imports(file)?;
        filter_stubs(p, &aliases, env)
    } else {
        let source = read_source(file)?;
        let mut parser = parser::Parser::new(&source);
        let program = parser.parse_program()?;
        filter_stubs_raw(program, env)
    };
    super::platform::select_platform(&mut program, Some(target))?;
    desugar_destructuring(&mut program);
    desugar_contracts(&mut program);
    let mut type_checker = type_checker::TypeChecker::new();
    type_checker.check_program(&program)?;
    Ok((program, type_checker))
}

fn write_file(path: &std::path::Path, text: &str) -> error::Result<()> {
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir).map_err(|e| error::CompileError::new(format!("couldn't create {}: {}", dir.display(), e)))?;
    }
    fs::write(path, text).map_err(|e| error::CompileError::new(format!("couldn't write {}: {}", path.display(), e)))
}

// ==================== Native target through Rust (decision 23) ====================

/// Where native builds live: the runtime crate, one folder per program, and
/// one shared Cargo target folder so the runtime is compiled once.
fn native_cache() -> PathBuf {
    dirs::cache_dir().unwrap_or_else(std::env::temp_dir).join("elysium").join("native")
}

/// Write a file only when its text changed, so Cargo doesn't rebuild it.
fn write_if_changed(path: &std::path::Path, text: &str) -> error::Result<()> {
    if fs::read_to_string(path).map_or(false, |old| old == text) {
        return Ok(());
    }
    write_file(path, text)
}

/// Build a native program: Elysium → Rust → `cargo build` (offline).
/// Returns the path of the built program.
pub fn build_native(file: &PathBuf, output: Option<PathBuf>, env: &str, test: bool) -> error::Result<PathBuf> {
    use crate::backend::rust;
    let (program, type_checker) = load_checked(file, env, "native")?;
    let mode = if test { rust::RustMode::Test } else { rust::RustMode::Run };
    let code = rust::emit_program(&program, Some(&type_checker), mode);

    let cache = native_cache();
    let rt = cache.join("elysium-rt");
    for (name, text) in rust::RUNTIME_FILES {
        write_if_changed(&rt.join(name), text)?;
    }
    let name = format!("ely_{}{}", flutter_name(file), if test { "_test" } else { "" });
    let app = cache.join("apps").join(&name);
    let manifest = format!(
        "[package]\nname = \"{name}\"\nversion = \"0.0.0\"\nedition = \"2021\"\n\n[dependencies]\nelysium-rt = {{ path = {rt:?} }}\n\n[profile.dev]\nopt-level = 1\n\n[workspace]\n",
        name = name,
        rt = rt.display().to_string()
    );
    write_if_changed(&app.join("Cargo.toml"), &manifest)?;
    write_if_changed(&app.join("src/main.rs"), &code)?;

    let out = Command::new("cargo")
        .args(["build", "--offline", "--quiet", "--message-format=short"])
        .current_dir(&app)
        .env("CARGO_TARGET_DIR", cache.join("target"))
        .output()
        .map_err(|e| error::CompileError::new(format!("couldn't start cargo (is Rust installed?): {}", e)))?;
    if !out.status.success() {
        let text = String::from_utf8_lossy(&out.stderr);
        let first: Vec<&str> = text.lines().filter(|l| l.contains("error")).take(8).collect();
        return Err(error::CompileError::new(format!(
            "the native backend made Rust that doesn't build (a compiler bug; --target js runs it). The Rust is in {}:\n{}",
            app.join("src/main.rs").display(),
            first.join("\n")
        )));
    }
    let built = cache.join("target").join("debug").join(&name);
    let dest = output.unwrap_or_else(|| {
        let stem = file.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_else(|| "a".into());
        file.with_file_name(stem)
    });
    fs::copy(&built, &dest).map_err(|e| error::CompileError::new(format!("couldn't write {}: {}", dest.display(), e)))?;
    Ok(dest)
}

/// Build natively and run, returning the program's exit code.
pub fn run_native_status(file: &PathBuf, env: &str, test: bool) -> error::Result<i32> {
    let dest = std::env::temp_dir().join(format!("elysium-native-{}", std::process::id()));
    let exe = build_native(file, Some(dest.clone()), env, test)?;
    let status = Command::new(&exe)
        .status()
        .map_err(|e| error::CompileError::new(format!("couldn't run {}: {}", exe.display(), e)))?;
    let _ = fs::remove_file(&dest);
    Ok(status.code().unwrap_or(1))
}

pub fn run_native(file: &PathBuf, env: &str, test: bool) -> error::Result<()> {
    let code = run_native_status(file, env, test)?;
    if code != 0 {
        std::process::exit(code);
    }
    Ok(())
}

// ==================== Dart and Flutter targets (Phase 7) ====================

/// Build for the Dart command line: `<dir>/main.dart` and its runtime.
pub fn build_dart(file: &PathBuf, dir: &std::path::Path, env: &str, test: bool) -> error::Result<PathBuf> {
    use crate::backend::dart;
    let (program, type_checker) = load_checked(file, env, "dart")?;
    let mode = if test { dart::DartMode::Test } else { dart::DartMode::Run };
    let code = dart::emit_program(&program, Some(&type_checker), mode);
    let main = dir.join("main.dart");
    write_file(&main, &code)?;
    write_file(&dir.join("elysium_rt.dart"), dart::RUNTIME)?;
    Ok(main)
}

/// Build for Dart and run it with `dart run`, returning its exit code.
pub fn run_dart_status(file: &PathBuf, env: &str, test: bool) -> error::Result<i32> {
    let dir = std::env::temp_dir().join(format!("elysium-dart-{}", std::process::id()));
    let main = build_dart(file, &dir, env, test)?;
    let status = Command::new("dart")
        .args(["run", "--offline"])
        .arg(&main)
        .status()
        .map_err(|e| error::CompileError::new(format!("couldn't start dart (is the Dart or Flutter SDK installed?): {}", e)))?;
    let _ = fs::remove_dir_all(&dir);
    Ok(status.code().unwrap_or(1))
}

pub fn run_dart(file: &PathBuf, env: &str, test: bool) -> error::Result<()> {
    let code = run_dart_status(file, env, test)?;
    if code != 0 {
        std::process::exit(code);
    }
    Ok(())
}

/// The Flutter project name for a source file: `todo_app.ely` → `todo_app`.
fn flutter_name(file: &PathBuf) -> String {
    let stem = file.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_else(|| "app".into());
    let mut n: String = stem
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c.to_ascii_lowercase() } else { '_' })
        .collect();
    if n.is_empty() || n.chars().next().unwrap().is_ascii_digit() {
        n = format!("app_{}", n);
    }
    n
}

/// Build a Flutter project in `dir`: the program in `lib/`, and (the first
/// time) the iOS and Android folders from `flutter create`.
pub fn build_flutter(file: &PathBuf, dir: &std::path::Path, env: &str) -> error::Result<PathBuf> {
    use crate::backend::dart;
    let (program, type_checker) = load_checked(file, env, "flutter")?;
    let has_component = program.items.iter().any(|i| matches!(i.value, ast::Item::Component(_)));
    if !has_component {
        return Err(error::CompileError::new(
            "a Flutter app needs a `component` to show. Add `component App { ... }`, or use --target dart for a program without a screen",
        ));
    }
    // `ui.mobile` in elysium.json: the app's name and id.
    let mobile = file
        .canonicalize()
        .ok()
        .and_then(|f| f.parent().map(|d| d.to_path_buf()))
        .and_then(|d| crate::epm::manifest::find_project_root(&d))
        .and_then(|root| crate::epm::manifest::load_manifest(&root).ok())
        .map(|m| m.ui.mobile)
        .unwrap_or_default();
    if !mobile.target.is_empty() && mobile.target != "flutter" {
        return Err(error::CompileError::new(format!(
            "elysium.json: `ui.mobile.target` is \"{}\", but phone apps are built with \"flutter\" (native widgets are planned for Phase 11)",
            mobile.target
        )));
    }
    let name = mobile.name.as_deref().map(|n| flutter_name(&PathBuf::from(n))).unwrap_or_else(|| flutter_name(file));
    let org = mobile.org.clone().unwrap_or_else(|| "com.example".into());
    if !dir.join("pubspec.yaml").exists() {
        let status = Command::new("flutter")
            .args(["create", "--no-pub", "--platforms", "ios,android", "--org", &org, "--project-name", &name])
            .arg(dir)
            .stdout(std::process::Stdio::null())
            .status()
            .map_err(|e| error::CompileError::new(format!("couldn't start flutter (is the Flutter SDK installed?): {}", e)))?;
        if !status.success() {
            return Err(error::CompileError::new("`flutter create` failed"));
        }
        let _ = fs::remove_dir_all(dir.join("test"));
    }
    let code = dart::emit_program(&program, Some(&type_checker), dart::DartMode::Flutter);
    write_file(&dir.join("lib/main.dart"), &code)?;
    write_file(&dir.join("lib/elysium_rt.dart"), dart::RUNTIME)?;
    write_file(&dir.join("lib/elysium_ui.dart"), dart::UI_RUNTIME)?;
    Ok(dir.to_path_buf())
}

/// Build for JavaScript and run it with Node, passing on its exit code.
pub fn run_js(file: &PathBuf, env: &str, test: bool) -> error::Result<()> {
    let code = run_js_status(file, env, test)?;
    if code != 0 {
        std::process::exit(code);
    }
    Ok(())
}

/// Build for JavaScript, run it with Node, and return its exit code.
pub fn run_js_status(file: &PathBuf, env: &str, test: bool) -> error::Result<i32> {
    let out = std::env::temp_dir().join(format!("elysium-run-{}.js", std::process::id()));
    build_js(file, Some(out.clone()), env, test)?;
    let status = Command::new("node")
        .arg(&out)
        .status()
        .map_err(|e| error::CompileError::new(format!("couldn't start node (is Node.js installed?): {}", e)))?;
    let _ = fs::remove_file(&out);
    Ok(status.code().unwrap_or(1))
}
