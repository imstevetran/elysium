//! Compile pipeline: type-check → MIR → LLVM → link.

use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use crate::ast;
use crate::error;
use crate::ownership;
use crate::type_checker;

use super::desugar::{desugar_contracts, desugar_destructuring, desugar_implicit_self, desugar_interface_is, fill_prop_defaults};
use super::imports::load_with_imports;
use super::source::{has_imports, read_source};
use super::stubs::{filter_stubs, filter_stubs_raw};

pub fn check_file(file: &PathBuf, env: &str) -> error::Result<()> {
    let (_source, mut program) = if has_imports(file)? {
        let (src, p, aliases) = load_with_imports(file)?;
        (src, filter_stubs(p, &aliases, env))
    } else {
        let source = read_source(file)?;
        let program = crate::elyx::parse_file(file, &source)?;
        let program = filter_stubs_raw(program, env);
        (source, program)
    };
    super::platform::select_platform(&mut program, None)?;
    desugar_destructuring(&mut program);
    desugar_implicit_self(&mut program);
    desugar_contracts(&mut program);
    desugar_interface_is(&mut program);
    crate::middle::hardware::lower(&mut program, Some(file.as_path()))?;

    // Check the program as written, before the native backend's rewrites.
    let mut type_checker = type_checker::TypeChecker::new();
    if let Err(first) = type_checker.check_program(&program) {
        let all = type_checker.errors();
        if all.len() > 1 {
            eprintln!("{} problems:", all.len());
            for e in all.iter().skip(1) {
                // Each with where it is (the first is shown in full below).
                let at = e.span.as_ref().and_then(crate::error::sources::locate);
                match at {
                    Some((path, line, col)) => eprintln!("  - {}:{}:{}: {}", path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default(), line, col, e.message),
                    None => eprintln!("  - {}", e.message),
                }
            }
            eprintln!("and first:");
        }
        return Err(first);
    }

    let mut ownership = ownership::OwnershipChecker::new();
    ownership.check_program(&program)?;
    // A component's props a use leaves out get their defaults.
    fill_prop_defaults(&mut program);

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

/// Every problem `check` would find in `file`, without printing anything
/// (for the language server): the type checker's, else the first from
/// loading or ownership.
pub fn diagnose(file: &PathBuf, env: &str) -> Vec<error::CompileError> {
    let loaded = (|| -> error::Result<ast::Program> {
        let mut program = if has_imports(file)? {
            let (_, p, aliases) = load_with_imports(file)?;
            filter_stubs(p, &aliases, env)
        } else {
            let source = read_source(file)?;
            filter_stubs_raw(crate::elyx::parse_file(file, &source)?, env)
        };
        super::platform::select_platform(&mut program, None)?;
        desugar_destructuring(&mut program);
        desugar_implicit_self(&mut program);
        desugar_contracts(&mut program);
        desugar_interface_is(&mut program);
        crate::middle::hardware::lower(&mut program, Some(file.as_path()))?;
        Ok(program)
    })();
    let program = match loaded {
        Ok(p) => p,
        Err(e) => return vec![e],
    };
    let mut type_checker = type_checker::TypeChecker::new();
    if let Err(first) = type_checker.check_program(&program) {
        let all = type_checker.errors();
        return if all.is_empty() { vec![first] } else { all.to_vec() };
    }
    let mut ownership = ownership::OwnershipChecker::new();
    match ownership.check_program(&program) {
        Ok(_) => Vec::new(),
        Err(e) => vec![e],
    }
}

// ==================== JavaScript target (Phase 6) ====================

/// Load, desugar and check a program for the JavaScript backend, then write
/// it out. Returns the path written. Checking happens before the native-only
/// rewrites, so the backend sees `for` loops, records and module calls as
/// written.
pub fn build_js(file: &PathBuf, output: Option<PathBuf>, env: &str, test: bool) -> error::Result<PathBuf> {
    build_js_mapped(file, output, env, test, false)
}

/// With `inline`, the source map is inside the script and names the files
/// by their full paths (a program run here); else it's `<out>.map` beside
/// it, naming them from the program's folder.
fn build_js_mapped(file: &PathBuf, output: Option<PathBuf>, env: &str, test: bool, inline: bool) -> error::Result<PathBuf> {
    use crate::backend::sourcemap::{self, Names};
    let (program, type_checker) = load_checked(file, env, "js")?;
    let mode = if test { crate::backend::js::JsMode::Test } else { crate::backend::js::JsMode::Run };
    let home = file.parent().map(|p| p.to_path_buf()).unwrap_or_default();
    let names = if inline { Names::Absolute } else { Names::RelativeTo(&home) };
    let mapped = crate::backend::js::emit_program_mapped(&program, Some(&type_checker), mode, names);
    let out = output.unwrap_or_else(|| file.with_extension("js"));
    let mut js = mapped.code;
    if let Some(map) = mapped.map {
        if inline {
            js.push_str(&sourcemap::inline(&map));
        } else {
            let map_file = PathBuf::from(format!("{}.map", out.display()));
            write_file(&map_file, &map)?;
            js.push_str(&format!("//# sourceMappingURL={}", map_file.file_name().unwrap().to_string_lossy()));
        }
        js.push('\n');
    }
    fs::write(&out, js).map_err(|e| error::CompileError::new(format!("couldn't write {}: {}", out.display(), e)))?;
    Ok(out)
}

/// Load a program (with its imports), keep the bodies for `target`, desugar
/// what every non-native backend shares, and type-check it.
pub fn load_checked(file: &PathBuf, env: &str, target: &str) -> error::Result<(ast::Program, type_checker::TypeChecker)> {
    let mut program = if has_imports(file)? {
        let (_src, p, aliases) = load_with_imports(file)?;
        filter_stubs(p, &aliases, env)
    } else {
        let source = read_source(file)?;
        let program = crate::elyx::parse_file(file, &source)?;
        filter_stubs_raw(program, env)
    };
    super::platform::select_platform(&mut program, Some(target))?;
    desugar_destructuring(&mut program);
    desugar_implicit_self(&mut program);
    desugar_contracts(&mut program);
    desugar_interface_is(&mut program);
    crate::middle::hardware::lower(&mut program, Some(file.as_path()))?;
    let mut type_checker = type_checker::TypeChecker::new();
    type_checker.check_program(&program)?;
    // A component's props a use leaves out get their defaults.
    fill_prop_defaults(&mut program);
    // A game draws its components itself (`game.ui`): they become classes
    // whose `render` gives the view tree as data, on every target.
    if uses_game_ui(&program) {
        crate::backend::native_ui::lower_components(&mut program);
        // The classes are new expressions: the checker's types are found by
        // each expression's place, so they're checked again (otherwise one
        // could be given the type of something checked before at its place).
        // The new checker is kept even if it finds a problem: the first
        // one's places are stale now, and an expression the new one didn't
        // type is compiled the general way, which is always right.
        let mut again = type_checker::TypeChecker::new();
        let _ = again.check_program(&program);
        type_checker = again;
    }
    Ok((program, type_checker))
}

/// What a page of the website's playground runs.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Playground {
    /// A program: what it prints is shown.
    Program,
    /// Its `spec` blocks, run as tests.
    Tests,
    /// A page: its components, or a game (as `--target web`).
    Page,
}

/// The source of one file as JavaScript, with no files read or written: the
/// compiler in a browser (the website's playground, `elysium-web`). Imports
/// of other files aren't there to follow; the standard library is.
pub fn js_of_source(source: &str, what: Playground) -> error::Result<String> {
    let page = what == Playground::Page;
    let name = if source.contains("component ") || source.contains("render {") { "main.elyx" } else { "main.ely" };
    let file = PathBuf::from(name);
    let program = crate::elyx::parse_file(&file, source)?;
    let (program, aliases) = super::imports::with_std_modules(&file, source, program)?;
    let mut program = filter_stubs(program, &aliases, "local");
    super::platform::select_platform(&mut program, Some(if page { "web" } else { "js" }))?;
    desugar_destructuring(&mut program);
    desugar_implicit_self(&mut program);
    desugar_contracts(&mut program);
    desugar_interface_is(&mut program);
    crate::middle::hardware::lower(&mut program, None)?;
    let mut type_checker = type_checker::TypeChecker::new();
    type_checker.check_program(&program)?;
    fill_prop_defaults(&mut program);
    if uses_game_ui(&program) {
        crate::backend::native_ui::lower_components(&mut program);
    }
    Ok(match what {
        Playground::Page => crate::backend::js::emit_web(&program, Some(&type_checker), crate::backend::js::WebOptions { core: Default::default(), time_travel: false }),
        Playground::Program => crate::backend::js::emit_program(&program, Some(&type_checker), crate::backend::js::JsMode::Run),
        Playground::Tests => crate::backend::js::emit_program(&program, Some(&type_checker), crate::backend::js::JsMode::Test),
    })
}

/// Does the program call `game.ui` or `game.uiLayout`?
pub(crate) fn uses_game_ui(program: &ast::Program) -> bool {
    let mut program = program.clone();
    let mut found = false;
    let mut look = |e: &mut ast::Expr| {
        if let ast::Expr::MethodCall { object, method, .. } = e {
            if matches!(&object.value, ast::Expr::Identifier(m) if m == "game") && (method == "ui" || method == "uiLayout") {
                found = true;
            }
        }
    };
    for item in &mut program.items {
        match &mut item.value {
            ast::Item::Function(f) => ast::walk_block_exprs_mut(&mut f.body, &mut look),
            ast::Item::Class(c) => c.methods.iter_mut().for_each(|m| ast::walk_block_exprs_mut(&mut m.body, &mut look)),
            ast::Item::Component(c) => ast::walk_block_exprs_mut(&mut c.body, &mut look),
            ast::Item::Spec(s) => s.feats.iter_mut().for_each(|f| ast::walk_block_exprs_mut(&mut f.body, &mut look)),
            _ => {}
        }
    }
    found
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
/// A program for Windows ends in `.exe`, or Windows won't start it.
fn with_exe(path: PathBuf, exe: &str) -> PathBuf {
    if exe.is_empty() || path.extension().is_some_and(|e| e.eq_ignore_ascii_case("exe")) {
        return path;
    }
    let mut s = path.into_os_string();
    s.push(exe);
    PathBuf::from(s)
}

/// The runtime crate and the programs' crates, in a folder of this
/// compiler's own (by a hash of its runtime's files): two compilers on one
/// computer (another version, or one being worked on) never build with each
/// other's runtime.
pub(crate) fn native_cache() -> PathBuf {
    static OWN: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    let own = OWN.get_or_init(|| {
        use std::hash::{Hash, Hasher};
        let mut h = std::collections::hash_map::DefaultHasher::new();
        for (name, text) in crate::backend::rust::RUNTIME_FILES {
            name.hash(&mut h);
            text.hash(&mut h);
        }
        format!("rt-{:016x}", h.finish())
    });
    native_root().join(own)
}

/// Where native builds live, for every compiler.
pub(crate) fn native_root() -> PathBuf {
    elysium_cache().join("native")
}

/// The Cargo target folder all of them share, so the libraries the runtime
/// uses are compiled once (Cargo locks it while it builds).
pub(crate) fn native_target() -> PathBuf {
    native_root().join("target")
}

/// Where Elysium keeps what it builds and downloads to go faster next time.
pub fn elysium_cache() -> PathBuf {
    dirs::cache_dir().unwrap_or_else(std::env::temp_dir).join("elysium")
}

/// `elysium clean`: empty the cache (it fills again as programs are built).
/// The folder, and how many bytes it held.
pub fn clean_cache() -> error::Result<(PathBuf, u64)> {
    fn size(p: &Path) -> u64 {
        match fs::symlink_metadata(p) {
            Ok(m) if m.is_dir() => fs::read_dir(p).map(|es| es.flatten().map(|e| size(&e.path())).sum()).unwrap_or(0),
            Ok(m) => m.len(),
            Err(_) => 0,
        }
    }
    let dir = elysium_cache();
    let bytes = size(&dir);
    if dir.exists() {
        fs::remove_dir_all(&dir).map_err(|e| error::CompileError::new(format!("couldn't empty {}: {}", dir.display(), e)))?;
    }
    Ok((dir, bytes))
}

/// How big the shared native build folder may grow (`ELYSIUM_CACHE_MAX_GB`,
/// 4 GB if unset; 0 for no limit). Every program built adds its own files,
/// and every change to the runtime builds it again, so without one it only
/// grows (20 GB on a computer that ran the tests for a few weeks).
fn cache_cap() -> Option<u64> {
    let gb = std::env::var("ELYSIUM_CACHE_MAX_GB").ok().and_then(|v| v.trim().parse::<f64>().ok()).unwrap_or(4.0);
    (gb > 0.0).then(|| (gb * 1024.0 * 1024.0 * 1024.0) as u64)
}

/// After a build: remember which compiled files it used (Cargo lists each,
/// the ones it reused too), then, if the shared folder is past its cap,
/// take away the files used longest ago until it's at 70% of it. The
/// libraries every program uses are used by every build, so they stay; what
/// goes is programs not built for a while and the runtime's old versions.
/// Cargo builds again whatever it later needs that's gone. A build folder
/// another build is using (Cargo holds its lock) is left for next time.
fn note_use_and_trim(stdout: &[u8]) {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
    let index = native_root().join("used.tsv");
    let mut used: std::collections::HashMap<PathBuf, u64> = fs::read_to_string(&index)
        .unwrap_or_default()
        .lines()
        .filter_map(|l| l.split_once('\t'))
        .filter_map(|(t, p)| Some((PathBuf::from(p), t.parse().ok()?)))
        .collect();
    for line in String::from_utf8_lossy(stdout).lines() {
        let Ok(msg) = serde_json::from_str::<serde_json::Value>(line) else { continue };
        if msg["reason"] != "compiler-artifact" {
            continue;
        }
        let files = msg["filenames"].as_array().into_iter().flatten().chain(msg["executable"].as_str().map(|_| &msg["executable"]));
        for f in files.filter_map(|f| f.as_str()) {
            used.insert(PathBuf::from(f), now);
        }
    }
    let target = native_target();
    used.retain(|p, _| p.exists());
    if let Some(cap) = cache_cap() {
        trim_cache(&target, cap, now, &mut used);
    }
    // The runtime's sources for other versions of the compiler, untouched for a week.
    if let Ok(es) = fs::read_dir(native_root()) {
        let own = native_cache();
        for e in es.flatten() {
            let p = e.path();
            let old = e.metadata().and_then(|m| m.modified()).ok().and_then(|t| t.elapsed().ok()).is_some_and(|d| d.as_secs() > 7 * 24 * 3600);
            if p != own && old && p.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.starts_with("rt-")) {
                let _ = fs::remove_dir_all(&p);
            }
        }
    }
    let text: String = used.iter().map(|(p, t)| format!("{}\t{}\n", t, p.display())).collect();
    let _ = fs::write(&index, text);
}

/// Take the files used longest ago out of the shared build folder until
/// it's at 70% of `cap`, if it's past it, in each build folder (a profile,
/// per target) whose Cargo lock is free, holding that lock meanwhile.
fn trim_cache(target: &Path, cap: u64, now: u64, used: &mut std::collections::HashMap<PathBuf, u64>) {
    fn files(dir: &Path, out: &mut Vec<(PathBuf, u64, u64)>) {
        let Ok(es) = fs::read_dir(dir) else { return };
        for e in es.flatten() {
            let p = e.path();
            let Ok(m) = fs::symlink_metadata(&p) else { continue };
            if m.is_dir() {
                files(&p, out);
            } else if p.file_name().is_some_and(|n| n != ".cargo-lock" && n != "CACHEDIR.TAG") {
                let when = m.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0, |d| d.as_secs());
                out.push((p, m.len(), when));
            }
        }
    }
    let mut all = Vec::new();
    files(target, &mut all);
    let total: u64 = all.iter().map(|f| f.1).sum();
    if total <= cap {
        return;
    }
    // The build folders: target/<profile> and target/<triple>/<profile>,
    // each with Cargo's lock file in it.
    let mut folders = Vec::new();
    for e in fs::read_dir(target).into_iter().flatten().flatten() {
        let p = e.path();
        if p.join(".cargo-lock").exists() {
            folders.push(p);
        } else if p.is_dir() {
            folders.extend(fs::read_dir(&p).into_iter().flatten().flatten().map(|e| e.path()).filter(|q| q.join(".cargo-lock").exists()));
        }
    }
    let mut locks = Vec::new();
    for f in &folders {
        if let Ok(file) = fs::OpenOptions::new().read(true).write(true).open(f.join(".cargo-lock")) {
            if file.try_lock().is_ok() {
                locks.push((f.clone(), file));
            }
        }
    }
    // Oldest use first (a file Cargo never listed: when it was written);
    // nothing used or written in the last ten minutes.
    let mut gone: Vec<(PathBuf, u64, u64)> = all
        .into_iter()
        // Only what Cargo looks for before reusing it: the compiled crates in
        // deps/ and the programs beside it. A build script's own folder
        // (build/*/out, such as SQLite's bindgen.rs) isn't checked: taking one
        // file from it leaves Cargo sure it's built and the build broken.
        .filter(|(p, _, _)| {
            locks.iter().any(|(f, _)| {
                p.strip_prefix(f).is_ok_and(|rest| {
                    let parts: Vec<_> = rest.components().collect();
                    parts.len() == 1 || (parts.len() == 2 && parts[0].as_os_str() == "deps")
                })
            })
        })
        .map(|(p, len, written)| {
            let last = used.get(&p).copied().unwrap_or(written).max(written);
            (p, len, last)
        })
        .filter(|f| now.saturating_sub(f.2) > 600)
        .collect();
    gone.sort_by_key(|f| f.2);
    let mut left = total;
    let goal = cap / 10 * 7;
    for (p, len, _) in gone {
        if left <= goal {
            break;
        }
        if fs::remove_file(&p).is_ok() {
            left = left.saturating_sub(len);
            used.remove(&p);
        }
    }
    drop(locks);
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
    build_native_with(file, output, env, test, !test, None)
}

/// Build a native program for another computer: `x86_64-pc-windows-gnu`
/// (a `.exe`, linked with MinGW) or a Linux triple. The program's assets
/// go beside it, as for a build for this computer.
pub fn build_native_for(file: &PathBuf, output: Option<PathBuf>, env: &str, triple: &str) -> error::Result<PathBuf> {
    build_native_with(file, output, env, false, true, Some(triple))
}

/// `assets`: copy the program's `assets` folder beside the build. A
/// throwaway build that's run at once (`elysium run`) reads them where
/// they are instead.
fn build_native_with(file: &PathBuf, output: Option<PathBuf>, env: &str, test: bool, assets: bool, triple: Option<&str>) -> error::Result<PathBuf> {
    use crate::backend::rust;
    let (program, type_checker) = load_checked(file, env, "native")?;
    let mode = if test { rust::RustMode::Test } else { rust::RustMode::Run };
    let code = rust::emit_program(&program, Some(&type_checker), mode);

    let name = format!("ely_{}{}", cache_name(file), if test { "_test" } else { "" });
    let app = native_cache().join("apps").join(&name);
    write_crate(&app, &name, &code, CrateKind::Bin)?;
    let exe = if triple.map_or(cfg!(windows), |t| t.contains("windows")) { ".exe" } else { "" };
    if triple.is_some_and(|t| t.ends_with("windows-gnu")) && which("x86_64-w64-mingw32-gcc").is_none() {
        return Err(error::CompileError::new(
            "a Windows program is linked with MinGW, which isn't installed (on a Mac: `brew install mingw-w64`)".to_string(),
        ));
    }
    // MinGW's C++ library (the video decoder is C++) goes inside the
    // program: Windows doesn't have it, so a `.exe` must run without it.
    let mut envs = Vec::new();
    if triple.is_some_and(|t| t.ends_with("windows-gnu")) {
        envs.push(("CXXSTDLIB_x86_64_pc_windows_gnu".to_string(), String::new()));
        envs.push((
            "CARGO_TARGET_X86_64_PC_WINDOWS_GNU_RUSTFLAGS".to_string(),
            // The C++ library and what it uses, then the C runtime again
            // for their calls into it (the linker reads left to right).
            [
                "-static", "-Wl,-Bstatic", "-lstdc++", "-lwinpthread", "-lgcc_eh", "-lgcc", "-Wl,-Bdynamic", "-lmingwex", "-lucrt", "-lkernel32",
            ]
            .map(|a| format!("-C link-arg={a}"))
            .join(" "),
        ));
    }
    // `--release`: optimized, without symbols or debug info.
    let release = super::options::get().release && !test;
    cargo_build(&app, triple, release, &envs)?;
    let mut built = native_target();
    if let Some(t) = triple {
        built = built.join(t);
    }
    let built = built.join(if release { "release" } else { "debug" }).join(format!("{}{}", name, exe));
    let dest = output.map(|o| with_exe(o, exe)).unwrap_or_else(|| {
        let stem = file.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_else(|| "a".into());
        file.with_file_name(format!("{}{}", stem, exe))
    });
    fs::copy(&built, &dest).map_err(|e| error::CompileError::new(format!("couldn't write {}: {}", dest.display(), e)))?;
    // A game finds its pictures in `assets` beside the program.
    if assets {
        copy_assets(file, dest.parent().unwrap_or(Path::new(".")))?;
    }
    Ok(dest)
}

/// The wasm-bindgen this runtime is built with: its command-line tool must
/// be the same version.
const WASM_BINDGEN: &str = "0.2.129";

/// `--target webgpu`: a game as a web page that draws with WebGPU. The
/// program and the native game runtime are built for wasm32 (the same
/// drawing, input and sound as on this computer); wasm-bindgen writes the
/// glue, and the page fetches the assets before the game starts.
pub fn build_webgpu(file: &PathBuf, dir: &Path, env: &str) -> error::Result<PathBuf> {
    use crate::backend::rust;
    let (program, type_checker) = load_checked(file, env, "native")?;
    let code = rust::emit_program(&program, Some(&type_checker), rust::RustMode::Run);
    if !code.contains("call_mod(\"game\"") {
        return Err(error::CompileError::new(
            "--target webgpu builds a game (a program that calls `game.run`); a page of components is `--target web`".to_string(),
        ));
    }
    let tool = which("wasm-bindgen").ok_or_else(|| {
        error::CompileError::new(format!(
            "the WebGPU build needs wasm-bindgen's tool: `cargo install wasm-bindgen-cli --version {WASM_BINDGEN}`"
        ))
    })?;
    let version = Command::new(&tool).arg("--version").output().map(|o| String::from_utf8_lossy(&o.stdout).to_string()).unwrap_or_default();
    if !version.contains(WASM_BINDGEN) {
        return Err(error::CompileError::new(format!(
            "the WebGPU build needs wasm-bindgen {WASM_BINDGEN}, and this computer has {}: `cargo install wasm-bindgen-cli --version {WASM_BINDGEN} --force`",
            version.trim()
        )));
    }
    let name = format!("ely_{}_webgpu", cache_name(file));
    let app = native_cache().join("apps").join(&name);
    let rt = native_cache().join("elysium-rt");
    write_runtime(&rt)?;
    // The page starts the program once its assets are in (`ely_start`).
    let code = format!(
        "{code}\n#[wasm_bindgen::prelude::wasm_bindgen]\npub fn ely_start() {{\n    main()\n}}\n"
    );
    let manifest = format!(
        "[package]\nname = \"{name}\"\nversion = \"0.0.0\"\nedition = \"2021\"\n\n[lib]\ncrate-type = [\"cdylib\"]\n\n[dependencies]\nelysium-rt = {{ path = \"../../elysium-rt\", features = [\"webgpu\"] }}\nwasm-bindgen = \"={WASM_BINDGEN}\"\n\n[profile.dev]\nopt-level = 1\n\n[profile.dev.package.\"*\"]\ndebug = false\nopt-level = 2\n\n[profile.release]\nopt-level = \"s\"\nlto = true\ncodegen-units = 1\ndebug = false\nstrip = true\n\n[workspace]\n"
    );
    write_if_changed(&app.join("Cargo.toml"), &manifest)?;
    write_if_changed(&app.join("src/lib.rs"), &code)?;
    let release = super::options::get().release;
    cargo_build(&app, Some("wasm32-unknown-unknown"), release, &[])?;
    let wasm = native_target()
        .join("wasm32-unknown-unknown")
        .join(if release { "release" } else { "debug" })
        .join(format!("{name}.wasm"));
    fs::create_dir_all(dir).map_err(|e| error::CompileError::new(format!("couldn't create {}: {}", dir.display(), e)))?;
    let out = Command::new(&tool)
        .args(["--target", "web", "--no-typescript", "--out-name", "game", "--out-dir"])
        .arg(dir)
        .arg(&wasm)
        .output()
        .map_err(|e| error::CompileError::new(format!("couldn't run wasm-bindgen: {}", e)))?;
    if !out.status.success() {
        return Err(error::CompileError::new(format!("wasm-bindgen failed: {}", String::from_utf8_lossy(&out.stderr).trim())));
    }
    // A background task (`spawn`) is a worker with its own copy of the module.
    let task = dir.join("task.js");
    let worker = r#"// A background task of the game: the same module, run in a Web Worker.
import init, { ely_task, ely_task_message } from "./game.js";
const ready = init();
self.onmessage = async (e) => {
  await ready;
  const m = String(e.data);
  if (m.startsWith("t:")) self.postMessage(ely_task(m));
  else ely_task_message(m);
};
"#;
    fs::write(&task, worker).map_err(|e| error::CompileError::new(format!("couldn't write {}: {}", task.display(), e)))?;
    // The assets, and the list the page fetches.
    let _ = fs::remove_dir_all(dir.join("assets"));
    copy_assets(file, dir)?;
    let mut files = Vec::new();
    if let Some(from) = assets_of(file) {
        list_files(&from, "", &mut files);
    }
    let title = file.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_else(|| "game".into());
    // Videos aren't fetched first: a <video> streams them as they play.
    let list = files
        .iter()
        .filter(|f| ![".mp4", ".webm", ".mov", ".m4v"].iter().any(|e| f.to_lowercase().ends_with(e)))
        .map(|f| format!("{:?}", f))
        .collect::<Vec<_>>()
        .join(",");
    let index = dir.join("index.html");
    let page = format!(
        r#"<!DOCTYPE html>
<html>
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>{title}</title>
<style>
  html, body {{ margin: 0; height: 100%; background: #000; display: flex; align-items: center; justify-content: center; }}
  canvas {{ display: block; outline: none; touch-action: none; }}
  #why {{ color: #ccc; font: 16px system-ui, sans-serif; max-width: 32em; padding: 1em; text-align: center; }}
</style>
</head>
<body>
<script type="module">
import init, {{ ely_asset, ely_start }} from "./game.js";
const why = (text) => {{
  const p = document.createElement("p");
  p.id = "why";
  p.textContent = text;
  document.body.append(p);
}};
if (!navigator.gpu) {{
  why("This game draws with WebGPU, which this browser doesn't have. Try a recent Chrome, Edge or Safari.");
}} else {{
  await init();
  // The assets folder, fetched before the game starts.
  for (const name of [{list}]) {{
    const res = await fetch("assets/" + name);
    if (res.ok) ely_asset(name, new Uint8Array(await res.arrayBuffer()));
  }}
  ely_start();
  // The canvas takes the keys.
  document.querySelector("canvas")?.focus();
}}
</script>
</body>
</html>
"#
    );
    fs::write(&index, page).map_err(|e| error::CompileError::new(format!("couldn't write {}: {}", index.display(), e)))?;
    Ok(index)
}

/// The files under `dir`, as paths relative to it with `/`.
fn list_files(dir: &Path, rel: &str, into: &mut Vec<String>) {
    let mut entries: Vec<_> = fs::read_dir(dir).into_iter().flatten().flatten().collect();
    entries.sort_by_key(|e| e.file_name());
    for e in entries {
        let name = e.file_name().to_string_lossy().to_string();
        if name.starts_with('.') {
            continue;
        }
        if e.path().is_dir() {
            list_files(&e.path(), &format!("{rel}{name}/"), into);
        } else {
            into.push(format!("{rel}{name}"));
        }
    }
}

/// The `assets` folder beside a program (pictures for `game.image`), if it has one.
/// A short hash of a file's bytes (FNV-1a), for its address: a rebuilt page
/// names a changed file differently, so no browser keeps an old copy.
pub(crate) fn content_hash(bytes: &[u8]) -> String {
    let mut h: u64 = 0xcbf29ce484222325;
    for b in bytes {
        h ^= *b as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    format!("{:010x}", h & 0xff_ffff_ffff)
}

/// A preload and an @font-face for each font file of `assets` whose family
/// (its file name) the page's first draw uses.
fn first_draw_fonts(file: &Path, drawn: &str) -> String {
    let Some(from) = assets_of(file) else { return String::new() };
    let mut out = String::new();
    for (path, v) in asset_versions(file) {
        let p = Path::new(&path);
        let ext = p.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
        let (mime, format) = match ext.as_str() {
            "woff2" => ("font/woff2", "woff2"),
            "woff" => ("font/woff", "woff"),
            "ttf" => ("font/ttf", "truetype"),
            "otf" => ("font/otf", "opentype"),
            _ => continue,
        };
        let name = p.file_stem().and_then(|s| s.to_str()).unwrap_or("");
        if name.is_empty() || !(drawn.contains(&format!("\"{}\"", name)) || drawn.contains(&format!("&quot;{}&quot;", name))) {
            continue;
        }
        let url = format!("{}?v={}", path, v);
        let bytes = fs::read(from.join(path.trim_start_matches("assets/"))).unwrap_or_default();
        let weight = if font_is_variable(&bytes) { "font-weight:1 1000;" } else { "" };
        out.push_str(&format!(
            "<link rel=\"preload\" href=\"{}\" as=\"font\" type=\"{}\" crossorigin><style data-ely-font>@font-face{{font-family:\"{}\";src:url(\"{}\") format(\"{}\");{}font-display:block}}</style>",
            escape_html(&url), mime, name.replace('"', ""), url, format, weight
        ));
    }
    out
}

/// Whether a font file (TrueType, OpenType, WOFF or WOFF2) has every weight
/// in it: an `fvar` table.
pub(crate) fn font_is_variable(b: &[u8]) -> bool {
    let u16at = |i: usize| b.get(i..i + 2).map(|s| u16::from_be_bytes([s[0], s[1]]) as usize);
    let tag = |i: usize| b.get(i..i + 4) == Some(b"fvar".as_slice());
    match b.get(0..4) {
        Some(b"wOFF") => {
            let n = u16at(12).unwrap_or(0);
            (0..n).any(|k| tag(44 + k * 20))
        }
        Some(b"wOF2") => {
            let n = u16at(12).unwrap_or(0);
            let mut i = 48;
            // UIntBase128: up to five bytes, seven bits each.
            let base128 = |i: &mut usize| -> Option<u32> {
                let mut v: u32 = 0;
                for _ in 0..5 {
                    let byte = *b.get(*i)?;
                    *i += 1;
                    v = (v << 7) | (byte & 0x7f) as u32;
                    if byte & 0x80 == 0 {
                        return Some(v);
                    }
                }
                None
            };
            for _ in 0..n {
                let Some(&flags) = b.get(i) else { return false };
                i += 1;
                let known = (flags & 63) as usize;
                if known == 63 {
                    if tag(i) {
                        return true;
                    }
                    i += 4;
                } else if known == 47 {
                    return true;
                }
                if base128(&mut i).is_none() {
                    return false;
                }
                let version = flags >> 6;
                let transformed = if known == 10 || known == 11 { version != 3 } else { version != 0 };
                if transformed && base128(&mut i).is_none() {
                    return false;
                }
            }
            false
        }
        Some(_) => {
            let n = u16at(4).unwrap_or(0);
            (0..n).any(|k| tag(12 + k * 16))
        }
        None => false,
    }
}

/// Each asset's path ("assets/fonts/Geist.ttf") and its content's hash.
fn asset_versions(file: &Path) -> Vec<(String, String)> {
    fn walk(dir: &Path, rel: &str, out: &mut Vec<(String, String)>) {
        let Ok(entries) = fs::read_dir(dir) else { return };
        let mut entries: Vec<_> = entries.flatten().collect();
        entries.sort_by_key(|e| e.file_name());
        for e in entries {
            let name = e.file_name().to_string_lossy().to_string();
            if name.starts_with('.') {
                continue;
            }
            let path = e.path();
            if path.is_dir() {
                walk(&path, &format!("{}{}/", rel, name), out);
            } else if let Ok(bytes) = fs::read(&path) {
                out.push((format!("{}{}", rel, name), content_hash(&bytes)));
            }
        }
    }
    let mut out = Vec::new();
    if let Some(from) = assets_of(file) {
        walk(&from, "assets/", &mut out);
    }
    out
}

pub(crate) fn assets_of(file: &Path) -> Option<PathBuf> {
    let dir = file.parent().unwrap_or(Path::new(".")).join("assets");
    dir.is_dir().then_some(dir)
}

/// Copy a program's `assets` folder into `into/assets`, and return the
/// folders copied (relative, like `assets/ships/`), for a Flutter pubspec.
pub(crate) fn copy_assets(file: &Path, into: &Path) -> error::Result<Vec<String>> {
    let Some(from) = assets_of(file) else { return Ok(Vec::new()) };
    let to = into.join("assets");
    if fs::canonicalize(&from).ok() == fs::canonicalize(&to).ok() {
        return Ok(Vec::new());
    }
    let mut dirs = Vec::new();
    copy_tree(&from, &to, "assets/", &mut dirs)?;
    Ok(dirs)
}

fn copy_tree(from: &Path, to: &Path, rel: &str, dirs: &mut Vec<String>) -> error::Result<()> {
    let fail = |e: std::io::Error| error::CompileError::new(format!("couldn't copy the assets to {}: {}", to.display(), e));
    fs::create_dir_all(to).map_err(fail)?;
    dirs.push(rel.to_string());
    let mut entries: Vec<_> = fs::read_dir(from).map_err(fail)?.filter_map(|e| e.ok()).collect();
    entries.sort_by_key(|e| e.file_name());
    for e in entries {
        let name = e.file_name().to_string_lossy().to_string();
        if name.starts_with('.') {
            continue;
        }
        let path = e.path();
        if path.is_dir() {
            copy_tree(&path, &to.join(&name), &format!("{}{}/", rel, name), dirs)?;
        } else {
            fs::copy(&path, to.join(&name)).map_err(fail)?;
        }
    }
    Ok(())
}

#[derive(Clone, Copy, PartialEq)]
pub(crate) enum CrateKind {
    Bin,
    /// A core module: a dynamic library (and a static one), or `.wasm`.
    Lib,
}

/// The runtime crate, next to the generated crates in `dir`'s parent.
fn write_runtime(dir: &std::path::Path) -> error::Result<()> {
    for (name, text) in crate::backend::rust::RUNTIME_FILES {
        write_if_changed(&dir.join(name), text)?;
    }
    Ok(())
}

/// A generated crate in `dir`, using the runtime at `../elysium-rt`.
pub(crate) fn write_crate(dir: &std::path::Path, name: &str, code: &str, kind: CrateKind) -> error::Result<()> {
    let parent = dir.parent().expect("a crate folder has a parent");
    let rt = if parent.ends_with("apps") { parent.parent().unwrap().join("elysium-rt") } else { parent.join("elysium-rt") };
    write_runtime(&rt)?;
    let rel = if parent.ends_with("apps") { "../../elysium-rt" } else { "../elysium-rt" };
    let (lib, main) = match kind {
        CrateKind::Bin => ("", "src/main.rs"),
        CrateKind::Lib => ("[lib]\ncrate-type = [\"cdylib\", \"staticlib\"]\n\n", "src/lib.rs"),
    };
    // A game opens a window and draws with the GPU (decision 26).
    // Turn on what the program uses: a window and the GPU for a game, HTTPS
    // for a server.
    let mut wanted: Vec<&str> = Vec::new();
    if code.contains("call_mod(\"game\"") {
        wanted.push("\"game\"");
    }
    if code.contains("call_mod(\"server\"") || code.contains("call_mod(\"mqtt\"") {
        wanted.push("\"tls\"");
    }
    if code.contains("call_mod(\"sqlite\"") {
        wanted.push("\"sqlite\"");
    }
    let features = if wanted.is_empty() { String::new() } else { format!(", features = [{}]", wanted.join(", ")) };
    // A native screen answers the Compose host through JNI on Android.
    let android = if code.contains("Java_dev_elysium_screen_Core_start") {
        "\n[target.'cfg(target_os = \"android\")'.dependencies]\njni = \"0.21\"\n"
    } else {
        ""
    };
    // A program on a computer or a board is built for speed; a library for
    // a phone app (Flutter, Compose, SwiftUI) for size, since it ships
    // inside the app.
    let opt = if matches!(kind, CrateKind::Lib) { "\"s\"" } else { "3" };
    // Libraries are built without debug info: smaller and faster to build.
    let manifest = format!(
        "[package]\nname = \"{name}\"\nversion = \"0.0.0\"\nedition = \"2021\"\n\n{lib}[dependencies]\nelysium-rt = {{ path = \"{rel}\"{features} }}\n{android}\n[profile.dev]\nopt-level = 1\n\n[profile.dev.package.\"*\"]\ndebug = false\n\n[profile.release]\nopt-level = {opt}\nlto = true\ncodegen-units = 1\ndebug = false\nstrip = true\n\n[workspace]\n"
    );
    write_if_changed(&dir.join("Cargo.toml"), &manifest)?;
    write_if_changed(&dir.join(main), code)
}

/// `cargo build --offline` in a generated crate, with the shared target folder.
pub(crate) fn cargo_build(dir: &std::path::Path, triple: Option<&str>, release: bool, envs: &[(String, String)]) -> error::Result<()> {
    match cargo_build_once(dir, triple, release, envs, true) {
        // A crate the runtime needs isn't downloaded yet (the first game
        // build fetches wgpu and winit): fetch it once, then build again.
        Err(e)
            if e.message.contains("failed to download")
                || e.message.contains("attempting to make an HTTP request")
                || e.message.contains("you're using offline mode") =>
        {
            eprintln!("Downloading the Rust crates this program needs (once)...");
            cargo_build_once(dir, triple, release, envs, false)
        }
        other => other,
    }
}

fn cargo_build_once(dir: &std::path::Path, triple: Option<&str>, release: bool, envs: &[(String, String)], offline: bool) -> error::Result<()> {
    let mut cmd = Command::new("cargo");
    cmd.arg("build");
    if offline {
        cmd.arg("--offline");
    }
    // Each compiled file it used goes to stdout as JSON (to keep the cache
    // under its cap); problems still go to stderr, one line each.
    cmd.args(["--quiet", "--message-format=json-diagnostic-short,json-render-diagnostics"]);
    if release {
        cmd.arg("--release");
    }
    if let Some(t) = triple {
        cmd.args(["--target", t]);
    }
    // A release build doesn't carry this computer's paths (they'd name you
    // in every panic message): your home folder becomes `~`.
    let mut envs = envs.to_vec();
    if release {
        if let Some(home) = dirs::home_dir() {
            let remap = format!("--remap-path-prefix={}=~", home.display());
            match envs.iter_mut().find(|(k, _)| k.starts_with("CARGO_TARGET_") && k.ends_with("_RUSTFLAGS")) {
                Some((_, v)) => {
                    v.push(' ');
                    v.push_str(&remap);
                }
                None => envs.push(("RUSTFLAGS".to_string(), remap)),
            }
        }
    }
    // Incremental compilation saves nothing on these programs (a rebuild of
    // a 350-line game takes the same second either way, most of it linking),
    // but its cache grows with every program built: 11 GB after a while.
    // Off, unless you set CARGO_INCREMENTAL yourself.
    if std::env::var_os("CARGO_INCREMENTAL").is_none() {
        cmd.env("CARGO_INCREMENTAL", "0");
    }
    let out = cmd
        .current_dir(dir)
        .env("CARGO_TARGET_DIR", native_target())
        .envs(envs.iter().map(|(k, v)| (k.as_str(), v.as_str())))
        .output()
        .map_err(|e| error::CompileError::new(format!("couldn't start cargo (is Rust installed?): {}", e)))?;
    if out.status.success() {
        note_use_and_trim(&out.stdout);
        return Ok(());
    }
    let text = String::from_utf8_lossy(&out.stderr);
    if let Some(t) = triple {
        if text.contains("may not be installed") || text.contains("can't find crate for `core`") || text.contains("can't find crate for `std`") {
            return Err(error::CompileError::new(format!(
                "Rust can't build for {t} yet. Add it once with:\n  rustup target add {t}"
            )));
        }
    }
    // Offline, Cargo picks only from crates it has: one that isn't there yet
    // shows as a version it can't choose ("failed to select a version for
    // `log`"), with the reminder about offline mode on a line of its own.
    if offline && (text.contains("offline mode") || text.contains("failed to select a version")) {
        return Err(error::CompileError::new(format!("you're using offline mode:\n{}", text.trim_end())));
    }
    let first: Vec<&str> = text.lines().filter(|l| l.contains("error")).take(8).collect();
    // A version Cargo can't choose: its whole explanation, not a compiler bug.
    if text.contains("failed to select a version") {
        return Err(error::CompileError::new(format!("cargo couldn't choose versions for what the runtime needs:\n{}", text.trim_end())));
    }
    if text.contains("failed to download") || text.contains("attempting to make an HTTP request") || text.contains("failed to get `") {
        return Err(error::CompileError::new(format!("cargo couldn't download what the runtime needs (are you online?):\n{}", first.join("\n"))));
    }
    Err(error::CompileError::new(format!(
        "the native backend made Rust that doesn't build (a compiler bug; --target js runs it). The Rust is in {}:\n{}",
        dir.join("src").display(),
        first.join("\n")
    )))
}

/// The component an app shows: `App`, else the last one (as on the web).
pub fn root_component(program: &ast::Program) -> Option<String> {
    program
        .items
        .iter()
        .filter_map(|i| match &i.value {
            ast::Item::Component(c) => Some(c.name.clone()),
            _ => None,
        })
        .fold(None, |found: Option<String>, n| if found.as_deref() == Some("App") { found } else { Some(n) })
}

/// The Rust code of a native screen (decision 33): the program with its
/// components as classes, and the C functions its host calls.
pub fn screen_code(file: &PathBuf, env: &str, time_travel: bool) -> error::Result<String> {
    use crate::backend::{native_ui, rust};
    let (mut program, type_checker) = load_checked(file, env, "native")?;
    let root = root_component(&program).ok_or_else(|| {
        error::CompileError::new("a native screen needs a `component` to show: add `component App { ... }`")
    })?;
    native_ui::lower_components(&mut program);
    Ok(rust::emit_screen(&program, Some(&type_checker), &root, time_travel))
}

/// `elysium build --target screen`: the app without a host, a program that
/// answers the host's calls on standard input (`start`, `event <id> <name>
/// <value>`), one line of JSON each. Tests drive apps with it.
pub fn build_screen_driver(file: &PathBuf, output: Option<PathBuf>, env: &str) -> error::Result<PathBuf> {
    let code = format!("{}
fn main() {{
    __drive();
}}
", screen_code(file, env, true)?);
    let name = format!("ely_{}_screen", cache_name(file));
    let app = native_cache().join("apps").join(&name);
    write_crate(&app, &name, &code, CrateKind::Bin)?;
    cargo_build(&app, None, false, &[])?;
    let exe = if cfg!(windows) { ".exe" } else { "" };
    let built = native_target().join("debug").join(format!("{}{}", name, exe));
    let dest = with_exe(output.unwrap_or_else(|| file.with_extension("screen")), exe);
    fs::copy(&built, &dest).map_err(|e| error::CompileError::new(format!("couldn't write {}: {}", dest.display(), e)))?;
    Ok(dest)
}

/// The module name of a core file: `pricing.ely` → `pricing`.
pub fn core_name(file: &std::path::Path) -> String {
    flutter_name(&file.to_path_buf())
}

/// A core module's program, its Rust library code, and its exported functions.
/// Only data crosses into a core module, so a signature that takes or gives
/// a class, an enum or a function is an error here, before anything is built.
/// A core module's Rust code, its exported functions (with their parameter
/// names), and its `.d.ts` for the web.
pub fn core_library(file: &PathBuf, env: &str) -> error::Result<(String, Vec<(String, Vec<String>)>, String)> {
    use crate::backend::rust;
    let (program, type_checker) = load_checked(file, env, "native")?;
    let own: HashSet<String> = {
        let source = read_source(file)?;
        let p = crate::elyx::parse_file(file, &source)?;
        p.items
            .iter()
            .filter_map(|i| match &i.value {
                ast::Item::Function(f) => Some(f.name.clone()),
                _ => None,
            })
            .collect()
    };
    let not_data: HashSet<String> = program
        .items
        .iter()
        .filter_map(|i| match &i.value {
            ast::Item::Class(c) => Some(c.name.clone()),
            ast::Item::Enum(e) => Some(e.name.clone()),
            _ => None,
        })
        .collect();
    fn bad(t: &ast::TypeExpr, not_data: &HashSet<String>) -> Option<String> {
        use ast::TypeExpr::*;
        match t {
            Named(n) if not_data.contains(n) => Some(n.clone()),
            Function(..) => Some(rust::type_text(t)),
            Generic(_, ts) | Union(ts) | Tuple(ts) => ts.iter().find_map(|t| bad(t, not_data)),
            Array(t) | Option(t) => bad(t, not_data),
            Result(a, b) => bad(a, not_data).or_else(|| bad(b, not_data)),
            Record(fs) => fs.iter().find_map(|(_, t)| bad(t, not_data)),
            _ => None,
        }
    }
    let mut names = Vec::new();
    let mut typed = Vec::new();
    for f in rust::exported_functions(&program) {
        if !own.contains(&f.name) {
            continue;
        }
        // A parameter can be a function the app passes (a callback) whose
        // own parameters and result are data; nothing else can be a function.
        let params = f.params.iter().filter_map(|p| p.type_ann.as_ref()).flat_map(|t| match t {
            ast::TypeExpr::Function(ps, r, _) => ps.iter().chain(std::iter::once(&**r)).collect::<Vec<_>>(),
            t => vec![t],
        });
        for t in params.chain(f.return_type.as_ref()) {
            if let Some(b) = bad(t, &not_data) {
                return Err(error::CompileError::new(format!(
                    "{}: `{}` is called from the app, so only data can cross: numbers, text, Bool, nil, and lists and records of them, and functions of them passed in. It uses `{}`; make the function `private`, or pass the data it needs",
                    file.display(),
                    f.name,
                    b
                )));
            }
        }
        names.push((f.name.clone(), f.params.iter().map(|p| p.name.clone()).collect()));
        let (ptys, ret) = type_checker.signature_of(&f.name).unwrap_or((Vec::new(), crate::middle::type_checker::Type::Unknown));
        let ts = |t: Option<&crate::middle::type_checker::Type>| t.map(crate::backend::bindings::ts_type).unwrap_or_else(|| "unknown".into());
        typed.push((
            f.name.clone(),
            f.params.iter().enumerate().map(|(i, p)| (p.name.clone(), ts(ptys.get(i)))).collect(),
            ts(Some(&ret)),
        ));
    }
    let dts = crate::backend::bindings::dts(&core_name(file), &typed);
    Ok((rust::emit_library(&program, Some(&type_checker), &core_name(file)), names, dts))
}

/// `elysium build --target lib`: a core module as a library for this computer,
/// with Dart bindings (`core_<m>.dart`) that open it.
pub fn build_lib(file: &PathBuf, output: Option<PathBuf>, env: &str) -> error::Result<PathBuf> {
    let (code, _, _) = core_library(file, env)?;
    let m = core_name(file);
    let name = format!("ely_core_{}", m);
    let dir = native_cache().join("apps").join(&name);
    write_crate(&dir, &name, &code, CrateKind::Lib)?;
    cargo_build(&dir, None, true, &[])?;
    let ext = if cfg!(target_os = "macos") { "dylib" } else if cfg!(windows) { "dll" } else { "so" };
    let prefix = if cfg!(windows) { "" } else { "lib" };
    let built = native_target().join("release").join(format!("{}{}.{}", prefix, name, ext));
    let out_dir = output.unwrap_or_else(|| file.with_file_name(format!("{}_lib", m)));
    fs::create_dir_all(&out_dir).map_err(|e| error::CompileError::new(format!("couldn't create {}: {}", out_dir.display(), e)))?;
    let lib = out_dir.join(format!("{}{}.{}", prefix, name, ext));
    fs::copy(&built, &lib).map_err(|e| error::CompileError::new(format!("couldn't write {}: {}", lib.display(), e)))?;
    let abs = lib.canonicalize().unwrap_or(lib.clone());
    let dart = crate::backend::bindings::dart(&m, crate::backend::bindings::DartLoad::Path(&abs.to_string_lossy()));
    write_file(&out_dir.join(format!("core_{}.dart", m)), &dart)?;
    write_file(&out_dir.join("elysium_rt.dart"), crate::backend::dart::RUNTIME)?;
    Ok(lib)
}

/// `elysium build --target wasm32`: a core module as WebAssembly for the
/// browser, `<m>.wasm`, with `<m>.js` (an ES module) to load and call it.
pub fn build_wasm(file: &PathBuf, output: Option<PathBuf>, env: &str) -> error::Result<PathBuf> {
    let (code, functions, dts) = core_library(file, env)?;
    let m = core_name(file);
    let name = format!("ely_core_{}", m);
    let dir = native_cache().join("apps").join(&name);
    write_crate(&dir, &name, &code, CrateKind::Lib)?;
    cargo_build(&dir, Some("wasm32-unknown-unknown"), true, &[])?;
    let built = native_target().join("wasm32-unknown-unknown/release").join(format!("{}.wasm", name));
    let out_dir = output.unwrap_or_else(|| file.with_file_name(format!("{}_wasm", m)));
    fs::create_dir_all(&out_dir).map_err(|e| error::CompileError::new(format!("couldn't create {}: {}", out_dir.display(), e)))?;
    let wasm = out_dir.join(format!("{}.wasm", m));
    fs::copy(&built, &wasm).map_err(|e| error::CompileError::new(format!("couldn't write {}: {}", wasm.display(), e)))?;
    write_file(&out_dir.join(format!("{}.js", m)), &crate::backend::bindings::js(&m, &functions))?;
    write_file(&out_dir.join(format!("{}.d.ts", m)), &dts)?;
    Ok(wasm)
}

/// Build natively and run, returning the program's exit code.
/// A native program built for running now, and how to start it (its
/// assets are read where they are). For `elysium dev`, which restarts it.
pub(crate) fn native_for_dev(file: &PathBuf, env: &str, dest: &Path) -> error::Result<Command> {
    let exe = build_native_with(file, Some(dest.to_path_buf()), env, false, false, None)?;
    let mut cmd = Command::new(&exe);
    if let Some(assets) = assets_of(file) {
        cmd.env("ELYSIUM_ASSETS", assets);
    }
    cmd.env("ELYSIUM_APP", app_name(file));
    Ok(cmd)
}

/// The name a program's data folder (storage) goes by when `elysium run`
/// runs it: its source file's, whatever the temporary build is called.
fn app_name(file: &Path) -> String {
    file.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_else(|| "app".into())
}

/// Remove what earlier runs left in the temporary folder: a run stopped by
/// Ctrl-C, a time limit or a closed window never gets to remove its own
/// build. Only this kind's (`elysium-native-…`), and only those over a day
/// old, so a program still running keeps its file.
fn sweep_old_runs(prefix: &str) {
    let Ok(entries) = fs::read_dir(std::env::temp_dir()) else { return };
    let day = std::time::Duration::from_secs(24 * 60 * 60);
    for e in entries.flatten() {
        if !e.file_name().to_string_lossy().starts_with(prefix) {
            continue;
        }
        let old = e.metadata().and_then(|m| m.modified()).ok().and_then(|t| t.elapsed().ok()).is_some_and(|age| age > day);
        if old {
            let p = e.path();
            let _ = if p.is_dir() { fs::remove_dir_all(&p) } else { fs::remove_file(&p) };
        }
    }
}

pub fn run_native_status(file: &PathBuf, env: &str, test: bool) -> error::Result<i32> {
    sweep_old_runs("elysium-native-");
    let dest = std::env::temp_dir().join(format!("elysium-native-{}", std::process::id()));
    let exe = build_native_with(file, Some(dest.clone()), env, test, false, None)?;
    let mut cmd = Command::new(&exe);
    if let Some(assets) = assets_of(file) {
        cmd.env("ELYSIUM_ASSETS", assets);
    }
    cmd.env("ELYSIUM_APP", app_name(file));
    let status = cmd
        .status()
        .map_err(|e| error::CompileError::new(format!("couldn't run {}: {}", exe.display(), e)))?;
    let _ = fs::remove_file(&exe);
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
    sweep_old_runs("elysium-dart-");
    let dir = std::env::temp_dir().join(format!("elysium-dart-{}", std::process::id()));
    let main = build_dart(file, &dir, env, test)?;
    let status = Command::new("dart")
        .args(["run", "--offline"])
        .arg(&main)
        .env("ELYSIUM_APP", app_name(file))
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

/// The Flutter project name for a source file: `todo_app.elyx` → `todo_app`.
/// A program's crate in the build cache: its name and a hash of where it
/// is, so two programs with the same file name (built at once) don't share one.
fn cache_name(file: &PathBuf) -> String {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    file.canonicalize().unwrap_or_else(|_| file.clone()).hash(&mut h);
    format!("{}_{:08x}", flutter_name(file), h.finish() as u32)
}

pub(crate) fn flutter_name(file: &PathBuf) -> String {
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

/// Does the program show components (a UI app)? `.elyx` files always do.
/// A desktop build of a UI app is a Flutter desktop app (decision 27).
pub fn has_components(file: &PathBuf) -> bool {
    let Ok(source) = read_source(file) else { return file.extension().map_or(false, |e| e == "elyx") };
    match crate::elyx::parse_file(file, &source) {
        // A game that draws its components (`game.ui`) is a game.
        Ok(p) if uses_game_ui(&p) => false,
        Ok(p) => file.extension().map_or(false, |e| e == "elyx") || p.items.iter().any(|i| matches!(i.value, ast::Item::Component(_))),
        Err(_) => file.extension().map_or(false, |e| e == "elyx"),
    }
}

/// Add a platform's folder (`macos`, `windows`, `linux`) to a Flutter project once.
pub fn flutter_platform(dir: &Path, platform: &str) -> error::Result<()> {
    if dir.join(platform).exists() {
        return Ok(());
    }
    let status = Command::new("flutter")
        .args(["create", "--no-pub", "--platforms", platform, "."])
        .current_dir(dir)
        .stdout(std::process::Stdio::null())
        .status()
        .map_err(|e| error::CompileError::new(format!("couldn't start flutter (is the Flutter SDK installed?): {}", e)))?;
    if !status.success() {
        return Err(error::CompileError::new(format!("`flutter create --platforms {}` failed", platform)));
    }
    let _ = fs::remove_dir_all(dir.join("test"));
    Ok(())
}

/// Build a Flutter project in `dir`: the program in `lib/`, and (the first
/// time) the iOS and Android folders from `flutter create`.
pub fn build_flutter(file: &PathBuf, dir: &std::path::Path, env: &str) -> error::Result<PathBuf> {
    use crate::backend::dart;
    let (program, type_checker) = load_checked(file, env, "flutter")?;
    // A component to show, or a `main` that runs a game (decision 26).
    let shows = program.items.iter().any(|i| match &i.value {
        ast::Item::Component(_) => true,
        ast::Item::Function(f) => f.name == "main",
        _ => false,
    });
    if !shows {
        return Err(error::CompileError::new(
            "a Flutter app needs a `component` to show, or a `main` (a game). Add `component App { ... }`, or use --target dart for a program without a screen",
        ));
    }
    // `ui.mobile` in elysium.json: the app's name and id; `core`: its core modules.
    let project = file
        .canonicalize()
        .ok()
        .and_then(|f| f.parent().map(|d| d.to_path_buf()))
        .and_then(|d| crate::epm::manifest::find_project_root(&d))
        .and_then(|root| crate::epm::manifest::load_manifest(&root).ok().map(|m| (root, m)));
    let mobile = project.as_ref().map(|(_, m)| m.ui.mobile.clone()).unwrap_or_default();
    if !mobile.target.is_empty() && mobile.target != "flutter" && mobile.target != "native" {
        return Err(error::CompileError::new(format!(
            "elysium.json: `ui.mobile.target` is \"{}\": use \"flutter\" (Flutter's widgets) or \"native\" (SwiftUI and Jetpack Compose)",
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
    let core = match &project {
        Some((root, m)) if !m.core.is_empty() => flutter_core(file, root, &m.core, dir, &name, env)?,
        _ => std::collections::HashMap::new(),
    };
    // Components that may not show at first go in deferred libraries,
    // lib/lazy_<Name>.dart (Flutter web loads each as a file of its own).
    let flutter = dart::emit_flutter(&program, Some(&type_checker), core, true);
    if let Ok(entries) = fs::read_dir(dir.join("lib")) {
        for e in entries.flatten() {
            let n = e.file_name().to_string_lossy().to_string();
            if n.starts_with("lazy_") && n.ends_with(".dart") && !flutter.libraries.iter().any(|(f, _)| *f == n) {
                let _ = fs::remove_file(e.path());
            }
        }
    }
    for (file, code) in &flutter.libraries {
        write_file(&dir.join("lib").join(file), code)?;
    }
    let mut code = flutter.main;
    // Videos (decision 30) play in the platform's player: the app gets the
    // video_player plugin and the file that hands it to the game.
    let videos = code.contains("$ely.call(\"game\", \"video\"");
    if videos {
        code = code
            .replacen("import 'elysium_ui.dart' as $ui;\n", "import 'elysium_ui.dart' as $ui;\nimport 'elysium_video.dart';\n", 1)
            .replacen("void main() {\n", "void main() {\n  $ui.gameVideos = AppVideos();\n", 1);
        write_file(&dir.join("lib/elysium_video.dart"), include_str!("../backend/flutter_game/elysium_video.dart"))?;
        let pubspec_path = dir.join("pubspec.yaml");
        let pubspec = fs::read_to_string(&pubspec_path).map_err(|e| error::CompileError::new(format!("couldn't read {}: {}", pubspec_path.display(), e)))?;
        if !pubspec.contains("\n  video_player:") {
            write_file(&pubspec_path, &pubspec.replacen("\ndependencies:\n", "\ndependencies:\n  video_player: ^2.10.0\n", 1))?;
        }
    }
    // Storage (decision 33) keeps its texts in shared_preferences: the app
    // gets the plugin, and reads what's kept before it starts.
    if code.contains("$ely.call(\"storage\"") {
        code = code
            .replacen("import 'elysium_ui.dart' as $ui;\n", "import 'elysium_ui.dart' as $ui;\nimport 'elysium_storage.dart';\n", 1)
            .replacen("void main() {\n", "Future<void> main() async {\n  await useAppStorage();\n", 1);
        write_file(&dir.join("lib/elysium_storage.dart"), include_str!("../backend/flutter_game/elysium_storage.dart"))?;
        let pubspec_path = dir.join("pubspec.yaml");
        let pubspec = fs::read_to_string(&pubspec_path).map_err(|e| error::CompileError::new(format!("couldn't read {}: {}", pubspec_path.display(), e)))?;
        if !pubspec.contains("\n  shared_preferences:") {
            write_file(&pubspec_path, &pubspec.replacen("\ndependencies:\n", "\ndependencies:\n  shared_preferences: ^2.5.3\n", 1))?;
        }
    }
    write_file(&dir.join("lib/main.dart"), &code)?;
    write_file(&dir.join("lib/elysium_rt.dart"), dart::RUNTIME)?;
    write_file(&dir.join("lib/elysium_ui.dart"), dart::UI_RUNTIME)?;
    // Pictures for game.image, listed in the pubspec so Flutter bundles them.
    let dirs = copy_assets(file, dir)?;
    if !dirs.is_empty() {
        let pubspec_path = dir.join("pubspec.yaml");
        let pubspec = fs::read_to_string(&pubspec_path).map_err(|e| error::CompileError::new(format!("couldn't read {}: {}", pubspec_path.display(), e)))?;
        if !pubspec.contains("\n  assets:\n") {
            let list: String = dirs.iter().map(|d| format!("    - {}\n", d)).collect();
            let pubspec = match pubspec.find("\nflutter:\n") {
                Some(i) => format!("{}\nflutter:\n  assets:\n{}{}", &pubspec[..i], list, &pubspec[i + "\nflutter:\n".len()..]),
                None => format!("{}\nflutter:\n  assets:\n{}", pubspec, list),
            };
            write_file(&pubspec_path, &pubspec)?;
        }
    }
    // A game gets its sound from a small plugin in the project (decision 28),
    // and an app that shares a file or copies a picture its platform code.
    if code.contains("$ely.call(\"game\"") || code.contains("$ely.call(\"share\"") || code.contains("$ely.call(\"clipboard\"") {
        flutter_game_plugin(dir)?;
    }
    Ok(dir.to_path_buf())
}

/// `elysium_game/`: a Flutter plugin with the platform code games need
/// (sound). It starts from `flutter create --template=plugin`, so its build
/// files match the installed Flutter, and gets Elysium's code in place of
/// the template's.
fn flutter_game_plugin(dir: &Path) -> error::Result<()> {
    let plugin = dir.join("elysium_game");
    if !plugin.join("pubspec.yaml").exists() {
        let status = Command::new("flutter")
            .args(["create", "--no-pub", "--template=plugin", "--org", "dev.elysium", "--platforms", "ios,android,macos", "elysium_game"])
            .current_dir(dir)
            .stdout(std::process::Stdio::null())
            .status()
            .map_err(|e| error::CompileError::new(format!("couldn't start flutter: {}", e)))?;
        if !status.success() {
            return Err(error::CompileError::new("`flutter create --template=plugin` failed"));
        }
        // Keep only the build files: the template's example, tests and
        // generated messages are replaced by the files below.
        for gone in ["example", "test", "pigeon", "lib", "android/src/test"] {
            let _ = fs::remove_dir_all(plugin.join(gone));
        }
        for os in ["ios", "macos"] {
            let src = plugin.join(os).join("elysium_game/Sources/elysium_game");
            let _ = fs::remove_file(src.join("Messages.g.swift"));
        }
        let _ = fs::remove_file(plugin.join("android/src/main/kotlin/dev/elysium/elysium_game/Messages.g.kt"));
    }
    write_file(&plugin.join("lib/elysium_game.dart"), include_str!("../backend/flutter_game/elysium_game.dart"))?;
    // Its file provider (ElysiumFiles), for share.file and clipboard.copyPicture.
    write_file(
        &plugin.join("android/src/main/AndroidManifest.xml"),
        "<manifest xmlns:android=\"http://schemas.android.com/apk/res/android\"\n  package=\"dev.elysium.elysium_game\">\n  <application>\n    <provider\n      android:name=\"dev.elysium.elysium_game.ElysiumFiles\"\n      android:authorities=\"${applicationId}.elysium.files\"\n      android:exported=\"false\"\n      android:grantUriPermissions=\"true\" />\n  </application>\n</manifest>\n",
    )?;
    write_file(
        &plugin.join("android/src/main/kotlin/dev/elysium/elysium_game/ElysiumGamePlugin.kt"),
        include_str!("../backend/flutter_game/ElysiumGamePlugin.kt"),
    )?;
    for os in ["ios", "macos"] {
        write_file(
            &plugin.join(os).join("elysium_game/Sources/elysium_game/ElysiumGamePlugin.swift"),
            include_str!("../backend/flutter_game/ElysiumGamePlugin.swift"),
        )?;
    }
    let pubspec_path = dir.join("pubspec.yaml");
    let pubspec = fs::read_to_string(&pubspec_path).map_err(|e| error::CompileError::new(format!("couldn't read {}: {}", pubspec_path.display(), e)))?;
    if !pubspec.contains("\n  elysium_game:") {
        let pubspec = pubspec.replacen("\ndependencies:\n", "\ndependencies:\n  elysium_game:\n    path: elysium_game\n", 1);
        write_file(&pubspec_path, &pubspec)?;
    }
    Ok(())
}

/// The core modules of a Flutter app (decision 24): each becomes a Rust
/// crate in `elysium_core/`, built by `hook/build.dart` for the platform
/// Flutter builds for, and called through `lib/core_<m>.dart`. Returns the
/// app's names for their functions.
fn flutter_core(
    file: &PathBuf,
    root: &Path,
    core: &[String],
    dir: &Path,
    package: &str,
    env: &str,
) -> error::Result<std::collections::HashMap<String, (String, String)>> {
    use crate::backend::bindings;
    // How the app imports each file: `import "./pricing.ely" as pricing`.
    let source = read_source(file)?;
    let entry = crate::elyx::parse_file(file, &source)?;
    let here = file.canonicalize().ok().and_then(|f| f.parent().map(|d| d.to_path_buf())).unwrap_or_default();
    let mut map = std::collections::HashMap::new();
    let mut modules = Vec::new();
    for rel in core {
        let core_file = root.join(rel);
        let wanted = core_file.canonicalize().map_err(|_| {
            error::CompileError::new(format!("elysium.json: the core module {} doesn't exist", core_file.display()))
        })?;
        let (code, names, _) = core_library(&wanted, env)?;
        let m = core_name(&wanted);
        write_crate(&dir.join("elysium_core").join(&m), &format!("ely_core_{}", m), &code, CrateKind::Lib)?;
        write_file(&dir.join(format!("lib/core_{}.dart", m)), &bindings::dart(&m, bindings::DartLoad::Asset { package }))?;
        for (local, there) in core_names(&entry, &here, &wanted, &names) {
            map.insert(local, (m.clone(), there));
        }
        modules.push(m);
    }
    let cargo = Command::new("sh")
        .args(["-c", "command -v cargo"])
        .output()
        .ok()
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .filter(|p| !p.is_empty())
        .unwrap_or_else(|| "cargo".into());
    write_if_changed(&dir.join("hook/build.dart"), &flutter_hook(&modules, &cargo))?;
    // The hook's packages.
    let pubspec_path = dir.join("pubspec.yaml");
    let mut pubspec = fs::read_to_string(&pubspec_path).map_err(|e| error::CompileError::new(format!("couldn't read {}: {}", pubspec_path.display(), e)))?;
    if !pubspec.contains("\n  hooks:") {
        pubspec = pubspec.replacen("\ndependencies:\n", "\ndependencies:\n  hooks: ^2.2.0\n  code_assets: ^2.2.0\n", 1);
        write_file(&pubspec_path, &pubspec)?;
    }
    Ok(map)
}

fn flutter_hook(modules: &[String], cargo: &str) -> String {
    let list = modules.iter().map(|m| format!("'{}'", m)).collect::<Vec<_>>().join(", ");
    format!(
        r#"// Generated by Elysium: builds the app's core modules (the Rust crates in
// elysium_core/) for the platform Flutter is building for.
import 'dart:io';

import 'package:code_assets/code_assets.dart';
import 'package:hooks/hooks.dart';

const modules = [{list}];
const cargo = {cargo:?};

void main(List<String> args) async {{
  await build(args, (input, output) async {{
    if (!input.config.buildCodeAssets) return;
    final code = input.config.code;
    final os = code.targetOS;
    final arch = code.targetArchitecture;
    final env = <String, String>{{}};
    final String triple;
    if (os == OS.iOS) {{
      final sim = code.iOS.targetSdk == IOSSdk.iPhoneSimulator;
      triple = arch == Architecture.x64 ? 'x86_64-apple-ios' : (sim ? 'aarch64-apple-ios-sim' : 'aarch64-apple-ios');
      final v = code.iOS.deploymentVersion;
      env['IPHONEOS_DEPLOYMENT_TARGET'] = '${{v.major}}.${{v.minor}}';
    }} else if (os == OS.android) {{
      final (t, clang) = switch (arch) {{
        Architecture.arm64 => ('aarch64-linux-android', 'aarch64-linux-android'),
        Architecture.arm => ('armv7-linux-androideabi', 'armv7a-linux-androideabi'),
        Architecture.x64 => ('x86_64-linux-android', 'x86_64-linux-android'),
        Architecture.ia32 => ('i686-linux-android', 'i686-linux-android'),
        _ => throw UnsupportedError('Android on $arch'),
      }};
      triple = t;
      final bin = File.fromUri(code.cCompiler!.compiler).parent.path;
      final api = code.android.targetNdkApi < 21 ? 21 : code.android.targetNdkApi;
      env['CARGO_TARGET_${{t.toUpperCase().replaceAll('-', '_')}}_LINKER'] = '$bin/$clang$api-clang';
    }} else if (os == OS.macOS) {{
      triple = arch == Architecture.x64 ? 'x86_64-apple-darwin' : 'aarch64-apple-darwin';
      final v = code.macOS.deploymentVersion;
      env['MACOSX_DEPLOYMENT_TARGET'] = '${{v.major}}.${{v.minor}}';
    }} else if (os == OS.linux) {{
      triple = arch == Architecture.arm64 ? 'aarch64-unknown-linux-gnu' : 'x86_64-unknown-linux-gnu';
    }} else if (os == OS.windows) {{
      triple = arch == Architecture.arm64 ? 'aarch64-pc-windows-msvc' : 'x86_64-pc-windows-msvc';
    }} else {{
      throw UnsupportedError('core modules on $os');
    }}
    final target = input.outputDirectoryShared.resolve('cargo/');
    env['CARGO_TARGET_DIR'] = target.toFilePath();
    // Only what cargo needs: Xcode's build settings (SDKROOT, LD, ...) would
    // otherwise reach the build scripts Rust compiles for this computer.
    for (final k in ['PATH', 'HOME', 'USER', 'TMPDIR', 'LANG', 'CARGO_HOME', 'RUSTUP_HOME', 'RUSTUP_TOOLCHAIN']) {{
      final v = Platform.environment[k];
      if (v != null) env[k] = v;
    }}
    for (final m in modules) {{
      final crate = input.packageRoot.resolve('elysium_core/$m/');
      final r = await Process.run(
        File(cargo).existsSync() ? cargo : 'cargo',
        ['build', '--offline', '--release', '--quiet', '--target', triple],
        workingDirectory: crate.toFilePath(),
        environment: env,
        includeParentEnvironment: false,
      );
      if (r.exitCode != 0) {{
        throw Exception('Building the core module $m for $triple failed. If Rust can\'t build for it yet, run `rustup target add $triple`.\n${{r.stderr}}');
      }}
      final lib = switch (os) {{
        OS.windows => 'ely_core_$m.dll',
        OS.macOS || OS.iOS => 'libely_core_$m.dylib',
        _ => 'libely_core_$m.so',
      }};
      output.assets.code.add(CodeAsset(
        package: input.packageName,
        name: 'elysium_$m',
        linkMode: DynamicLoadingBundled(),
        file: target.resolve('$triple/release/$lib'),
      ));
      output.dependencies.add(crate.resolve('src/lib.rs'));
      output.dependencies.add(crate.resolve('Cargo.toml'));
    }}
  }});
}}
"#
    )
}

/// The app's names for a core module's functions: `pricing_total` when the
/// app says `import "./pricing.ely" as pricing`.
fn core_names(entry: &ast::Program, here: &Path, wanted: &Path, names: &[(String, Vec<String>)]) -> Vec<(String, String)> {
    let mut out = Vec::new();
    for item in &entry.items {
        if let ast::Item::Import(path, alias) = &item.value {
            if here.join(path).canonicalize().ok().as_deref() == Some(wanted) {
                for (n, _) in names {
                    let local = alias.as_ref().map(|a| format!("{}_{}", a, n)).unwrap_or_else(|| n.clone());
                    out.push((local, n.clone()));
                }
            }
        }
    }
    out
}

/// `elysium build --target web`: a page (`index.html` + `app.js`) that shows
/// the program's root component; core modules come along as `.wasm`.
/// `time_travel` makes a development page (`elysium run` / `elysium dev`):
/// with time travel, and not minified. Otherwise the page is minified.
/// The check at the start of a page with `domains`: on another site it
/// says so and stops (a module that throws runs nothing more). It keeps a
/// copied page from working as it is on someone else's site; it isn't a
/// lock someone determined can't remove.
fn domain_lock(domains: &[String]) -> String {
    let list: Vec<String> = domains.iter().map(|d| crate::backend::js::js_string(&d.trim().to_ascii_lowercase())).collect();
    format!(
        "{{const h=location.hostname.toLowerCase();if(![{}].some(d=>d.startsWith(\"*.\")?h===d.slice(2)||h.endsWith(d.slice(1)):h===d)&&h!==\"localhost\"&&h!==\"127.0.0.1\"&&h!==\"[::1]\"){{document.body.textContent=\"This app runs on its own site.\";throw new Error(\"this page isn't on its own site\")}}}}\n",
        list.join(",")
    )
}

pub fn build_web(file: &PathBuf, dir: &Path, env: &str, time_travel: bool) -> error::Result<PathBuf> {
    use crate::backend::js;
    let (program, type_checker) = load_checked(file, env, "web")?;
    let shows = program.items.iter().any(|i| match &i.value {
        ast::Item::Component(_) => true,
        ast::Item::Function(f) => f.name == "main",
        _ => false,
    });
    if !shows {
        return Err(error::CompileError::new(
            "a web page needs a `component` to show, or a `main` (a game). Add `component App { ... }`",
        ));
    }
    let project = file
        .canonicalize()
        .ok()
        .and_then(|f| f.parent().map(|d| d.to_path_buf()))
        .and_then(|d| crate::epm::manifest::find_project_root(&d))
        .and_then(|root| crate::epm::manifest::load_manifest(&root).ok().map(|m| (root, m)));
    let mut core = std::collections::HashMap::new();
    if let Some((root, m)) = project.as_ref().filter(|(_, m)| !m.core.is_empty()) {
        let source = read_source(file)?;
        let entry = crate::elyx::parse_file(file, &source)?;
        let here = file.canonicalize().ok().and_then(|f| f.parent().map(|d| d.to_path_buf())).unwrap_or_default();
        for rel in &m.core {
            let wanted = root.join(rel).canonicalize().map_err(|_| {
                error::CompileError::new(format!("elysium.json: the core module {} doesn't exist", root.join(rel).display()))
            })?;
            let (_, names, _) = core_library(&wanted, env)?;
            build_wasm(&wanted, Some(dir.to_path_buf()), env)?;
            let module = core_name(&wanted);
            for (local, there) in core_names(&entry, &here, &wanted, &names) {
                core.insert(local, (module.clone(), there));
            }
        }
    }
    // The page's browser tools show the .ely files through app.js.map.
    let home = file.parent().map(|p| p.to_path_buf()).unwrap_or_default();
    let names = crate::backend::sourcemap::Names::RelativeTo(&home);
    // A page to put online doesn't carry its source: its source maps hold
    // the .ely files themselves, so they're kept in Elysium's cache for
    // reading crash reports, unless `--source-maps` asks for them in the
    // page. (A development build is only served here: it keeps them.)
    let _ = fs::create_dir_all(dir);
    let private_maps = (!time_travel && !super::options::get().source_maps).then(|| {
        // One folder per page: its name, and a hash of where it's written.
        use std::hash::{Hash, Hasher};
        let stem = file.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_else(|| "app".into());
        let mut h = std::collections::hash_map::DefaultHasher::new();
        fs::canonicalize(dir).unwrap_or_else(|_| dir.to_path_buf()).hash(&mut h);
        native_root().with_file_name("sourcemaps").join(format!("{}-{:08x}", stem, h.finish() as u32))
    });
    if let Some(keep) = &private_maps {
        let _ = fs::remove_dir_all(keep);
        fs::create_dir_all(keep).map_err(|e| error::CompileError::new(format!("couldn't create {}: {}", keep.display(), e)))?;
    }
    for old in ["app.js.map"] {
        let _ = fs::remove_file(dir.join(old));
    }
    // Lazy files from an earlier build go: this build writes its own.
    if let Ok(entries) = fs::read_dir(dir) {
        for e in entries.flatten() {
            let n = e.file_name().to_string_lossy().to_string();
            if n.starts_with("lazy-") && (n.ends_with(".js") || n.ends_with(".js.map")) {
                let _ = fs::remove_file(e.path());
            }
        }
    }
    let (mut code, map) = if time_travel {
        let mapped = js::emit_web_mapped(&program, Some(&type_checker), js::WebOptions { core, time_travel }, names);
        (mapped.code, mapped.map)
    } else {
        let (lines, chunks) = js::emit_web_split(&program, Some(&type_checker), js::WebOptions { core, time_travel }, names, true);
        let mut versions = Vec::new();
        for chunk in chunks {
            let small = crate::backend::minify::minify(&chunk.lines.code).map_err(error::CompileError::new)?;
            let mut code = small.code;
            if !code.ends_with('\n') {
                code.push('\n');
            }
            if !chunk.lines.files.is_empty() {
                let map = chunk.lines.map_for(&small.points);
                match &private_maps {
                    None => {
                        write_file(&dir.join(format!("{}.map", chunk.file)), &map)?;
                        code.push_str(&format!("//# sourceMappingURL={}.map\n", chunk.file));
                    }
                    Some(keep) => write_file(&keep.join(format!("{}.map", chunk.file)), &map)?,
                }
            }
            versions.push((chunk.file.clone(), content_hash(code.as_bytes())));
            write_file(&dir.join(&chunk.file), &code)?;
        }
        let small = crate::backend::minify::minify(&lines.code).map_err(error::CompileError::new)?;
        let map = (!lines.files.is_empty()).then(|| lines.map_for(&small.points));
        // Each file the page loads later is named with its content's hash, so a
        // browser never runs an old copy from its cache after a rebuild.
        let mut code = small.code;
        for (file, v) in &versions {
            code = code.replace(&format!("\"./{}\"", file), &format!("\"./{}?v={}\"", file, v));
        }
        (code, map)
    };
    if !code.ends_with('\n') {
        code.push('\n');
    }
    // A page that only runs on its own site (elysium.json: ui.browser.domains).
    let domains = project.as_ref().map(|(_, m)| m.ui.browser.domains.clone()).unwrap_or_default();
    if !domains.is_empty() && !time_travel {
        code = format!("{}{}", domain_lock(&domains), code);
    }
    if let Some(map) = map {
        match &private_maps {
            None => {
                write_file(&dir.join("app.js.map"), &map)?;
                code.push_str("//# sourceMappingURL=app.js.map\n");
            }
            Some(keep) => {
                write_file(&keep.join("app.js.map"), &map)?;
                println!("The source maps (they hold your source) are kept in {}, not in the page", keep.display());
            }
        }
    }
    // The assets' hashes, for the runtime to add to their addresses.
    let assets = asset_versions(file);
    if !assets.is_empty() {
        let pairs: Vec<String> = assets.iter().map(|(k, v)| format!("{}:\"{}\"", serde_json::to_string(k).unwrap_or_default(), v)).collect();
        code = format!("globalThis.__elyV={{{}}};\n{}", pairs.join(","), code);
    }
    let app_version = content_hash(code.as_bytes());
    write_file(&dir.join("app.js"), &code)?;
    copy_assets(file, dir)?;
    // The project's name (for its entry and any other page of it); a file
    // outside a project, its own name. A `Screen`'s title then names the tab.
    let title = project
        .as_ref()
        .map(|(_, m)| m.name.clone())
        .filter(|n| !n.is_empty())
        .unwrap_or_else(|| file.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default());
    let picture = project.as_ref().and_then(|(root, m)| m.ui.browser.launch.as_ref().map(|p| root.join(p)));
    // ui.browser.paths: screens at real paths (example.com/house/3). The
    // page's files are then found from the site's root at any path.
    // `--paths` or `--hash` choose for this build.
    let opts = super::options::get();
    let paths = opts.paths.unwrap_or_else(|| project.as_ref().is_some_and(|(_, m)| m.ui.browser.paths));
    // The folder it's served from: "/" (the root), or "/docs/".
    let base = {
        let b = opts.base.clone().or_else(|| project.as_ref().and_then(|(_, m)| m.ui.browser.base.clone())).unwrap_or_else(|| "/".into());
        let b = b.trim().trim_matches('/');
        if b.is_empty() { "/".to_string() } else { format!("/{}/", b) }
    };
    if let Some(p) = &picture {
        let name = p.file_name().ok_or_else(|| error::CompileError::new("elysium.json: ui.browser.launch names no file"))?;
        fs::copy(p, dir.join(name)).map_err(|e| error::CompileError::new(format!("elysium.json: the launch picture {}: {}", p.display(), e)))?;
    }
    let (launch_style, launch) = launch_screen(&program, &title, picture.as_ref().and_then(|p| p.file_name()).map(|n| n.to_string_lossy().to_string()));
    // The app's first draw, in the page itself: what shows while the code
    // loads, the same as what the app then draws, so a splash doesn't move.
    // Left out (the launch screen shows instead) without Node, or when that
    // draw read the window's size or saved storage, which differ by visitor.
    let first = first_draw(&dir.join("app.js"));
    let (head_extra, app_div, launch, title) = match first {
        Some(d) => {
            // The UI runtime's own style goes when the app draws (it adds its
            // own); a named one (the theme's) the app finds and keeps.
            let mut css: String = d.head.iter().map(|(id, css)| {
                let css = css.replace("</", "<\\/");
                if id.is_empty() { format!("<style data-ely-pre>{}</style>", css) } else { format!("<style id=\"{}\">{}</style>", escape_html(id), css) }
            }).collect();
            // The font files the first draw uses load with the page, so its
            // text doesn't move when they come.
            css.push_str(&first_draw_fonts(file, &format!("{}{}", css, d.html)));
            let div = format!("<div id=\"app\" class=\"{}\">{}</div>", escape_html(&d.cls), d.html);
            // A screen other than the first one's address: its own draw is
            // different, so the launch screen shows instead until the code has loaded.
            let (launch, check) = if d.address {
                (
                    launch.replacen("<div id=\"ely-launch\"", "<div id=\"ely-launch\" hidden", 1),
                    format!(
                        "\n<script>{{const p=decodeURI({}).replace(/\\/+$/,\"\");if(p&&p!==\"/\"){{document.getElementById(\"app\").textContent=\"\";document.getElementById(\"ely-launch\").hidden=false}}}}</script>",
                        if paths { format!("location.pathname.slice({})", base.len() - 1) } else { "location.hash.slice(1).replace(/#.*$/,\"\")".to_string() }
                    ),
                )
            } else {
                (String::new(), String::new())
            };
            let title = if d.title.is_empty() { title } else { d.title.clone() };
            (css, format!("{}{}", div, check), launch, title)
        }
        None => (String::new(), "<div id=\"app\"></div>".to_string(), launch, title),
    };
    let html = format!(
        "<!DOCTYPE html>\n<html lang=\"en\">\n<head>\n<meta charset=\"utf-8\">\n<meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">{}\n<title>{}</title>\n<style>{}</style>{}\n</head>\n<body>\n{}\n{}\n<script type=\"module\" src=\"./app.js?v={}\"></script>\n<script type=\"module\">{}</script>\n</body>\n</html>\n",
        if paths { format!("\n<base href=\"{}\">\n<meta name=\"ely-paths\" content=\"{}\">", base, base) } else { String::new() },
        escape_html(&title),
        launch_style,
        head_extra,
        launch,
        app_div,
        app_version,
        // After app.js (modules run in order): the app has drawn, so the launch screen fades out.
        "const l=document.getElementById(\"ely-launch\");if(l){l.style.opacity=\"0\";setTimeout(()=>l.remove(),260)}"
    );
    let index = dir.join("index.html");
    write_file(&index, &html)?;
    // A host serves the page at any path: GitHub Pages and others serve
    // 404.html for a path with no file, Netlify and Cloudflare Pages read
    // _redirects. (Other hosts: send every path without a file to index.html.)
    if paths {
        write_file(&dir.join("404.html"), &html)?;
        write_file(&dir.join("_redirects"), &format!("{}*  {}index.html  200\n", base, base))?;
    } else {
        for old in ["404.html", "_redirects"] {
            let _ = fs::remove_file(dir.join(old));
        }
    }
    Ok(index)
}

/// A page's first draw, as `prerender.js` takes it on Node.
struct FirstDraw {
    html: String,
    cls: String,
    head: Vec<(String, String)>,
    title: String,
    address: bool,
}

/// Runs the built app.js once on Node, against a stand-in for the page, and
/// gives its first draw: nil without Node, when it fails, or when that draw
/// read what differs between visitors (the window's size, saved storage).
fn first_draw(app_js: &Path) -> Option<FirstDraw> {
    use std::io::Write;
    if std::env::var_os("ELYSIUM_NO_PRERENDER").is_some() {
        return None;
    }
    let mut child = Command::new("node")
        .arg("-")
        .arg(app_js)
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null())
        .spawn()
        .ok()?;
    child.stdin.take()?.write_all(include_str!("../backend/prerender.js").as_bytes()).ok()?;
    let out = child.wait_with_output().ok()?;
    let v: serde_json::Value = serde_json::from_slice(&out.stdout).ok()?;
    if v["ok"] != true || v["reads"]["screen"] == true || v["reads"]["storage"] == true {
        return None;
    }
    let text = |k: &str| v[k].as_str().unwrap_or_default().to_string();
    Some(FirstDraw {
        html: text("html"),
        cls: text("cls"),
        head: v["head"].as_array()?.iter().map(|h| (h["id"].as_str().unwrap_or_default().to_string(), h["css"].as_str().unwrap_or_default().to_string())).collect(),
        title: text("title"),
        address: v["reads"]["address"] == true,
    })
}

fn escape_html(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('"', "&quot;")
}

/// A theme block's colours (`theme { background: "#f6f1e7", ... }`), by role.
fn theme_colors(program: &ast::Program, name: &str) -> std::collections::HashMap<String, String> {
    let mut out = std::collections::HashMap::new();
    for item in &program.items {
        let ast::Item::Function(f) = &item.value else { continue };
        if f.name != name {
            continue;
        }
        for st in &f.body.statements {
            let e = match &st.value {
                ast::Stmt::Expr(e) | ast::Stmt::Return(Some(e)) => e,
                _ => continue,
            };
            if let ast::Expr::Record(fields) = &e.value {
                for (k, v) in fields {
                    if let ast::Expr::Literal(l) = &v.value {
                        if let ast::Literal::String(s) = &l.value {
                            out.insert(k.clone(), s.clone());
                        }
                    }
                }
            }
        }
    }
    out
}

/// The launch screen: in the page itself, so it shows at once, before the
/// code has loaded, in the theme's colours (its dark ones in dark mode), with
/// the launch picture or the app's name; the app fades it out when it starts.
fn launch_screen(program: &ast::Program, title: &str, picture: Option<String>) -> (String, String) {
    let safe = |c: &str| c.chars().all(|ch| ch.is_ascii_alphanumeric() || "#(),.% ".contains(ch));
    let pick = |t: &std::collections::HashMap<String, String>, roles: &[&str], or: &str| {
        roles.iter().find_map(|r| t.get(*r).filter(|c| safe(c)).cloned()).unwrap_or_else(|| or.to_string())
    };
    let light = theme_colors(program, "theme_light");
    let dark = theme_colors(program, "theme_dark");
    let mut style = format!(
        "#ely-launch{{position:fixed;inset:0;z-index:2147483647;display:flex;align-items:center;justify-content:center;background:{};color:{};font:600 28px/1.2 {};transition:opacity .25s}}#ely-launch img{{max-width:40vw;max-height:40vh}}",
        pick(&light, &["background", "surface"], "#ffffff"),
        pick(&light, &["primary", "text"], "#1c1917"),
        pick(&light, &["font"], "system-ui, sans-serif")
    );
    if !dark.is_empty() {
        style.push_str(&format!(
            "@media (prefers-color-scheme: dark){{#ely-launch{{background:{};color:{}}}}}",
            pick(&dark, &["background", "surface"], "#111111"),
            pick(&dark, &["primary", "text"], "#f5f5f4")
        ));
    }
    let mark = match picture {
        Some(p) => format!("<img src=\"./{}\" alt=\"{}\">", escape_html(&p), escape_html(title)),
        None => format!("<div>{}</div>", escape_html(title)),
    };
    (style, format!("<div id=\"ely-launch\" aria-hidden=\"true\">{}</div>", mark))
}

/// The Content-Type of a file a page loads.
pub(crate) fn content_type(file: &Path) -> &'static str {
    match file.extension().and_then(|e| e.to_str()) {
        Some("html") => "text/html; charset=utf-8",
        Some("js") | Some("mjs") => "text/javascript; charset=utf-8",
        Some("wasm") => "application/wasm",
        Some("css") => "text/css; charset=utf-8",
        Some("json") | Some("map") => "application/json",
        Some("png") => "image/png",
        Some("jpg") | Some("jpeg") => "image/jpeg",
        Some("svg") => "image/svg+xml",
        Some("wav") => "audio/wav",
        Some("mp3") => "audio/mpeg",
        Some("mp4") => "video/mp4",
        _ => "application/octet-stream",
    }
}

/// Serve a built page on this computer until stopped (`elysium run --target web`).
/// Pages that load modules or `.wasm` can't be opened as files.
pub fn serve_dir(dir: &Path) -> error::Result<()> {
    use std::io::{BufRead, BufReader, Write};
    let listener = (8090..8190)
        .find_map(|port| std::net::TcpListener::bind(("127.0.0.1", port)).ok())
        .ok_or_else(|| error::CompileError::new("no free port between 8090 and 8189 to serve the page on"))?;
    let addr = listener.local_addr().map_err(|e| error::CompileError::new(e.to_string()))?;
    println!("Serving {} at http://{}/ (stop with Ctrl-C)", dir.display(), addr);
    let root = dir.canonicalize().map_err(|e| error::CompileError::new(e.to_string()))?;
    for stream in listener.incoming().flatten() {
        let mut stream = stream;
        let mut line = String::new();
        if BufReader::new(&stream).read_line(&mut line).is_err() {
            continue;
        }
        let path = line.split_whitespace().nth(1).unwrap_or("/").split('?').next().unwrap_or("/").to_string();
        let rel = if path.ends_with('/') { format!("{}index.html", path) } else { path };
        let file = root.join(rel.trim_start_matches('/'));
        let inside = file.canonicalize().map_or(false, |f| f.starts_with(&root));
        let (status, body, kind) = match (inside, fs::read(&file)) {
            (true, Ok(body)) => {
                let kind = content_type(&file);
                ("200 OK", body, kind)
            }
            _ => ("404 Not Found", b"not found".to_vec(), "text/plain"),
        };
        let head = format!("HTTP/1.1 {}\r\nContent-Type: {}\r\nContent-Length: {}\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n", status, kind, body.len());
        let _ = stream.write_all(head.as_bytes());
        let _ = stream.write_all(&body);
    }
    Ok(())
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
    build_js_mapped(file, Some(out.clone()), env, test, true)?;
    if !test {
        if let Some(warning) = Command::new("node").arg("--version").output().ok().and_then(|o| node_advisory(String::from_utf8_lossy(&o.stdout).trim())) {
            eprintln!("{}", warning);
        }
    }
    // Errors then name the .ely lines (through the source map).
    let status = Command::new("node")
        .arg("--enable-source-maps")
        .arg(&out)
        .env("ELYSIUM_APP", app_name(file))
        .status()
        .map_err(|e| error::CompileError::new(format!("couldn't start node (is Node.js installed?): {}", e)))?;
    let _ = fs::remove_file(&out);
    Ok(status.code().unwrap_or(1))
}

/// A warning for a Node.js with a known critical hole, from `node --version`:
/// Node 26 before 26.15.1 (and 27 alphas before 27.0.0-alpha.0.4.0) have
/// CVE-2026-143945, a use-after-free in `JSON.parse` that one request can
/// reach, so a server run on them can be crashed or taken over.
pub(crate) fn node_advisory(version: &str) -> Option<String> {
    let v = version.trim().trim_start_matches('v');
    let (main, pre) = v.split_once('-').map_or((v, None), |(m, p)| (m, Some(p)));
    let n: Vec<u64> = main.split('.').map(|x| x.parse().unwrap_or(0)).collect();
    let (major, minor, patch) = (n.first().copied()?, n.get(1).copied().unwrap_or(0), n.get(2).copied().unwrap_or(0));
    let affected = match (major, pre) {
        (26, _) => (minor, patch) < (15, 1),
        (27, Some(p)) if p.starts_with("alpha") => {
            let a: Vec<u64> = p.trim_start_matches("alpha").trim_start_matches('.').split('.').map(|x| x.parse().unwrap_or(0)).collect();
            a < vec![0, 4, 0]
        }
        _ => false,
    };
    affected.then(|| {
        format!(
            "warning: Node.js {} has CVE-2026-143945, a critical hole in JSON.parse that one request can reach. Update Node.js to 26.15.1 or later before running a server on it.",
            version.trim()
        )
    })
}

/// The path of a program on the PATH, if it's there.
/// Where `program` is on PATH (`program.exe` on Windows), if it is.
pub(crate) fn which(program: &str) -> Option<PathBuf> {
    let names = if cfg!(windows) { vec![format!("{program}.exe"), program.to_string()] } else { vec![program.to_string()] };
    std::env::var_os("PATH").and_then(|paths| std::env::split_paths(&paths).flat_map(|d| names.iter().map(move |n| d.join(n))).find(|p| p.is_file()))
}

#[cfg(test)]
mod node_tests {
    use super::node_advisory;

    #[test]
    fn a_node_with_the_json_parse_hole_is_named() {
        assert!(node_advisory("v26.12.1").is_some());
        assert!(node_advisory("v26.15.0").is_some());
        assert!(node_advisory("v27.0.0-alpha.0.3.0").is_some());
        assert!(node_advisory("v26.15.1").is_none());
        assert!(node_advisory("v26.16.0").is_none());
        assert!(node_advisory("v27.0.0-alpha.0.4.0").is_none());
        assert!(node_advisory("v22.23.1").is_none());
        assert!(node_advisory("v24.1.0").is_none());
        assert!(node_advisory("").is_none());
    }
}

/// `--target rust`: the program as a Cargo crate in `dir` that Rust code
/// depends on or runs. `src/lib.rs` is the program with a typed public
/// function for each public Elysium function; `src/main.rs`, when there's a
/// `main`, runs it; `elysium-rt/` is the runtime it needs, beside it, so the
/// crate builds on its own (`cargo build`, `cargo run`). Returns the crate's
/// package name.
pub fn build_rust(file: &PathBuf, dir: &Path, env: &str) -> error::Result<String> {
    use crate::backend::rust;
    let (program, type_checker) = load_checked(file, env, "native")?;
    let has_main = program.items.iter().any(|i| matches!(&i.value, ast::Item::Function(f) if f.name == "main"));
    let docs = fs::read_to_string(file).map(|text| doc_comments(&text)).unwrap_or_default();
    let code = rust::emit_rust_crate(&program, Some(&type_checker), has_main, &docs);
    let stem = file.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_else(|| "app".into());
    let mut name: String = stem.chars().map(|c| if c.is_ascii_alphanumeric() { c.to_ascii_lowercase() } else { '_' }).collect();
    if name.is_empty() || name.starts_with(|c: char| c.is_ascii_digit()) {
        name = format!("ely_{}", name);
    }
    // The runtime as its own crate beside the program's; its warnings are
    // the compiler's business, not the crate user's.
    let rt = dir.join("elysium-rt");
    write_runtime(&rt)?;
    let lib = rt.join("src/lib.rs");
    if let Ok(text) = fs::read_to_string(&lib) {
        if !text.starts_with("#![allow(warnings)]") {
            write_if_changed(&lib, &format!("#![allow(warnings)]\n{}", text))?;
        }
    }
    let mut wanted: Vec<&str> = Vec::new();
    if code.contains("call_mod(\"game\"") {
        wanted.push("\"game\"");
    }
    if code.contains("call_mod(\"server\"") || code.contains("call_mod(\"mqtt\"") {
        wanted.push("\"tls\"");
    }
    if code.contains("call_mod(\"sqlite\"") {
        wanted.push("\"sqlite\"");
    }
    let features = if wanted.is_empty() { String::new() } else { format!(", features = [{}]", wanted.join(", ")) };
    let bin = if has_main { format!("\n[[bin]]\nname = \"{name}\"\npath = \"src/main.rs\"\n") } else { String::new() };
    let manifest = format!(
        "# Written by `elysium build --target rust` from {source}: change the\n# Elysium source and build again rather than editing this crate.\n[package]\nname = \"{name}\"\nversion = \"0.1.0\"\nedition = \"2021\"\n\n[lib]\npath = \"src/lib.rs\"\n{bin}\n[dependencies]\nelysium-rt = {{ path = \"elysium-rt\"{features} }}\n\n[profile.release]\nopt-level = 3\nlto = true\ncodegen-units = 1\n\n[workspace]\n",
        source = file.file_name().map(|s| s.to_string_lossy().to_string()).unwrap_or_default()
    );
    write_if_changed(&dir.join("Cargo.toml"), &manifest)?;
    write_if_changed(&dir.join("src/lib.rs"), &code)?;
    let main_rs = dir.join("src/main.rs");
    if has_main {
        write_if_changed(&main_rs, &format!("// Runs the program: its top level, then `main`.\nfn main() {{\n    {name}::run()\n}}\n"))?;
    } else if main_rs.exists() {
        let _ = fs::remove_file(&main_rs);
    }
    // A game finds its pictures in `assets` beside where it runs.
    copy_assets(file, dir)?;
    Ok(name)
}

/// `elysium run --target rust`: the crate built (in the cache) and its
/// binary run, as `cargo run` in it would.
pub fn run_rust(file: &PathBuf, env: &str) -> error::Result<()> {
    let dir = native_root().with_file_name("rust").join(cache_name(file));
    let name = build_rust(file, &dir, env)?;
    if !dir.join("src/main.rs").exists() {
        return Err(error::CompileError::new("--target rust runs a program with a `main`; this one is a library (use `elysium build --target rust`)".to_string()));
    }
    let release = super::options::get().release;
    cargo_build(&dir, None, release, &[])?;
    let exe = native_target().join(if release { "release" } else { "debug" }).join(format!("{}{}", name, std::env::consts::EXE_SUFFIX));
    let status = Command::new(&exe)
        .status()
        .map_err(|e| error::CompileError::new(format!("couldn't run {}: {}", exe.display(), e)))?;
    std::process::exit(status.code().unwrap_or(1));
}

/// Each `///` comment in a source file, by the name of the function or enum
/// it stands above (the parser doesn't keep them).
fn doc_comments(text: &str) -> std::collections::HashMap<String, String> {
    let mut docs = std::collections::HashMap::new();
    let mut pending: Vec<&str> = Vec::new();
    for line in text.lines() {
        let t = line.trim();
        if let Some(doc) = t.strip_prefix("///") {
            pending.push(doc.trim());
            continue;
        }
        if !pending.is_empty() {
            let words: Vec<&str> = t.split(|c: char| c.is_whitespace() || c == '(' || c == '{' || c == '<').filter(|w| !w.is_empty()).collect();
            if let Some(i) = words.iter().position(|w| *w == "func" || *w == "enum") {
                if let Some(name) = words.get(i + 1) {
                    docs.insert(name.to_string(), pending.join("\n"));
                }
            }
        }
        pending.clear();
    }
    docs
}

#[cfg(test)]
mod cache_tests {
    use super::trim_cache;
    use std::fs;
    use std::time::{Duration, SystemTime};

    #[test]
    fn trimming_takes_compiled_crates_and_leaves_build_script_output() {
        let target = std::env::temp_dir().join(format!("ely-trim-{}", std::process::id()));
        let _ = fs::remove_dir_all(&target);
        let debug = target.join("debug");
        fs::create_dir_all(debug.join("deps")).unwrap();
        fs::create_dir_all(debug.join("build/libsqlite3-sys-1/out")).unwrap();
        fs::write(debug.join(".cargo-lock"), "").unwrap();
        let old = SystemTime::now() - Duration::from_secs(3600);
        let files = [debug.join("deps/libold.rlib"), debug.join("oldapp"), debug.join("build/libsqlite3-sys-1/out/bindgen.rs")];
        for f in &files {
            fs::write(f, vec![0u8; 1000]).unwrap();
            fs::File::options().write(true).open(f).unwrap().set_modified(old).unwrap();
        }
        let now = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).unwrap().as_secs();
        trim_cache(&target, 100, now, &mut std::collections::HashMap::new());
        assert!(!files[0].exists() && !files[1].exists(), "the old crate and program go");
        assert!(files[2].exists(), "a build script's output stays");
        let _ = fs::remove_dir_all(&target);
    }
}
