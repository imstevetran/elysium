//! `--target`: what `build` and `run` make (decisions 5 and 7). Every target
//! either runs the program with the same meaning or refuses it clearly.

use std::path::PathBuf;
use std::process::Command;

use super::native_ui::Apple;
use crate::error::{CompileError, Result};

/// Every target, with what it makes.
pub const TARGETS: &[(&str, &str)] = &[
    ("native", "a native program for this computer, through Rust (also: macos); a UI app becomes a Flutter desktop app"),
    ("windows", "a Windows program (.exe), cross-built from any computer with MinGW; a UI app is built on Windows"),
    ("linux", "a Linux program, built on Linux"),
    ("rust", "a Cargo crate: the program as Rust with a typed public function for each public function, its runtime beside it; run builds and runs its binary"),
    ("lib", "a core module as a library for this computer, with Dart bindings"),
    ("js", "one JavaScript file for Node and browsers"),
    ("dart", "a Dart program for the command line"),
    ("flutter", "a Flutter app project (iOS and Android) from your components"),
    ("ios", "a Flutter app, built for the iOS Simulator (SwiftUI with \"ui.mobile.target\": \"native\")"),
    ("android", "a Flutter app, built as an Android debug APK (arm64) (Compose with \"ui.mobile.target\": \"native\")"),
    ("web", "a web page (index.html + app.js) from your components; run serves it"),
    ("webgpu", "a game as a web page drawn with WebGPU: the native game runtime in WebAssembly; run serves it"),
    ("wasm32", "a core module as WebAssembly, with a .js module to call it from a page"),
    ("swiftui", "a UI app with SwiftUI's own widgets, for the iOS Simulator (an .app); run installs and opens it"),
    ("swiftui-macos", "a UI app with SwiftUI's own widgets, for this Mac (an .app)"),
    ("xcode", "a UI app with SwiftUI's own widgets as an Xcode project, to sign and run on an iPhone or iPad (or publish)"),
    ("compose", "a UI app with Jetpack Compose's own widgets: an Android project and its debug APK (arm64); run installs and opens it"),
    ("arduino", "an Arduino sketch for an ESP32 (--board <fqbn> for another); run uploads it (--port); --board host runs it here with simulated pins"),
    ("screen", "a UI app's native core without a host: answers the host's calls on standard input (for tests)"),
];

fn unknown(target: &str) -> CompileError {
    let list: Vec<String> = TARGETS.iter().map(|(t, what)| format!("  {:<8} {}", t, what)).collect();
    CompileError::new(format!("unknown target `{}`. The targets are:\n{}", target, list.join("\n")))
}

/// The one rule on every target: a build is a debug build, with the dev
/// tools (the inspector, the step bar, `build.debug`), unless `--release`
/// asks for the one to ship. (Flutter follows it through its own debug mode.)
pub(crate) fn debug_build() -> bool {
    !super::options::get().release
}

/// How Flutter builds: `--debug`, or with `--release` an obfuscated
/// release build (class and function names scrambled); the symbols that
/// turn its crash reports back into names are kept in Elysium's cache, not
/// in the app (`flutter symbolize -i <report> -d <that folder>/app.*.symbols`).
fn flutter_mode(file: &PathBuf) -> Vec<String> {
    if !super::options::get().release {
        return vec!["--debug".into()];
    }
    let stem = file.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_else(|| "app".into());
    let symbols = super::compile::native_root().with_file_name("flutter-symbols").join(stem);
    println!("Obfuscated; the symbols for its crash reports are kept in {}", symbols.display());
    vec!["--release".into(), "--obfuscate".into(), format!("--split-debug-info={}", symbols.display())]
}

pub(super) fn flutter_dir(file: &PathBuf, output: Option<PathBuf>) -> PathBuf {
    output.unwrap_or_else(|| {
        let stem = file.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_else(|| "app".into());
        file.with_file_name(format!("{}_flutter", stem))
    })
}

fn flutter(dir: &PathBuf, args: &[&str]) -> Result<()> {
    let status = Command::new("flutter")
        .args(args)
        .current_dir(dir)
        .status()
        .map_err(|e| CompileError::new(format!("couldn't start flutter (is the Flutter SDK installed?): {}", e)))?;
    if status.success() {
        Ok(())
    } else {
        Err(CompileError::new(format!("`flutter {}` failed", args.join(" "))))
    }
}

/// `elysium build --target <target>`. Returns false for llvm, which the caller builds.
pub fn build_for(target: &str, file: &PathBuf, output: Option<PathBuf>, env: &str) -> Result<bool> {
    // A project that asks for the phones' own widgets (decision 33).
    let target = match target {
        "ios" if super::native_ui::wants_native(file) => "swiftui",
        "android" if super::native_ui::wants_native(file) => "compose",
        t => t,
    };
    match target {
        "llvm" => Err(CompileError::new("the LLVM backend is gone: `--target native` builds the program through Rust".to_string())),
        // A UI app on the desktop is a Flutter desktop app (decision 27).
        "native" | "macos" | "windows" | "linux" if super::compile::has_components(file) => {
            let dir = flutter_dir(file, output);
            let platform = desktop(target)?;
            super::build_flutter(file, &dir, env)?;
            super::compile::flutter_platform(&dir, platform)?;
            let mut args = vec!["build".to_string(), platform.to_string()];
            args.extend(flutter_mode(file));
            flutter(&dir, &args.iter().map(String::as_str).collect::<Vec<_>>())?;
            println!("Wrote the {} app in {}", platform, dir.join("build").join(platform).display());
            Ok(true)
        }
        "native" | "macos" => super::build_native(file, output, env, false).map(|p| {
            println!("Wrote {}", p.display());
            true
        }),
        // A Windows program from any computer: cross-built with MinGW (a
        // game too: its window, GPU drawing, sound and video are all Rust).
        "windows" | "linux" => {
            let p = if desktop(target).is_ok() {
                super::build_native(file, output, env, false)?
            } else if target == "windows" {
                super::compile::build_native_for(file, output, env, "x86_64-pc-windows-gnu")?
            } else {
                return Err(CompileError::new("a Linux program is built on Linux (`elysium build` there)".to_string()));
            };
            println!("Wrote {}", p.display());
            Ok(true)
        }
        "lib" => super::compile::build_lib(file, output, env).map(|p| {
            println!("Wrote {} and its Dart bindings", p.display());
            true
        }),
        "swiftui" | "swiftui-macos" => {
            let apple = if target == "swiftui" { Apple::Simulator } else { Apple::Macos };
            let dir = native_dir(file, output, target);
            let (app, _) = super::native_ui::build_swiftui(file, &dir, env, apple, debug_build())?;
            println!("Wrote {}", app.display());
            Ok(true)
        }
        "compose" => {
            let dir = native_dir(file, output, target);
            let (apk, _) = super::native_ui::build_compose(file, &dir, env, true, debug_build())?;
            println!("Wrote the Android project in {} and {}", dir.display(), apk.display());
            Ok(true)
        }
        "arduino" | "esp32" => super::arduino::build(file, output, env).map(|_| true),
        "screen" => super::compile::build_screen_driver(file, output, env).map(|p| {
            println!("Wrote {} (send it `start` on standard input)", p.display());
            true
        }),
        "wasm32" | "wasm" => super::compile::build_wasm(file, output, env).map(|p| {
            println!("Wrote {} and its .js module", p.display());
            true
        }),
        "js" => super::build_js(file, output, env, false).map(|p| {
            println!("Wrote {}", p.display());
            true
        }),
        "dart" => {
            let dir = output.unwrap_or_else(|| file.with_extension("dart_out"));
            let main = super::build_dart(file, &dir, env, false)?;
            println!("Wrote {} (run it with `dart run {}`)", main.display(), main.display());
            Ok(true)
        }
        "flutter" | "ios" | "android" => {
            let dir = flutter_dir(file, output);
            super::build_flutter(file, &dir, env)?;
            let mode = flutter_mode(file);
            let release = super::options::get().release;
            let mut args: Vec<String> = match target {
                // A release build is for devices (signed in Xcode or with `flutter build ipa`).
                "ios" if release => vec!["build".into(), "ios".into(), "--no-codesign".into()],
                "ios" => vec!["build".into(), "ios".into(), "--simulator".into()],
                "android" => vec!["build".into(), "apk".into(), "--target-platform".into(), "android-arm64".into()],
                _ => Vec::new(),
            };
            if args.is_empty() {
                println!("Wrote the Flutter app to {} (run it with `flutter run` there)", dir.display());
                if release {
                    println!("For a release build there: flutter build <platform> {}", mode.join(" "));
                }
            } else {
                args.extend(mode);
                flutter(&dir, &args.iter().map(String::as_str).collect::<Vec<_>>())?;
            }
            Ok(true)
        }
        "xcode" => {
            let dir = output.unwrap_or_else(|| {
                let stem = file.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_else(|| "app".into());
                file.with_file_name(format!("{}_xcode", stem))
            });
            let project = super::native_ui::build_xcode(file, &dir, env)?;
            println!("Wrote {} (open it in Xcode, choose your team under Signing, and run it on a device)", project.display());
            Ok(true)
        }
        "webgpu" => {
            let dir = output.unwrap_or_else(|| {
                let stem = file.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_else(|| "game".into());
                file.with_file_name(format!("{}_webgpu", stem))
            });
            let index = super::compile::build_webgpu(file, &dir, env)?;
            println!("Wrote {} (serve the folder to play it: `elysium run --target webgpu`)", index.display());
            Ok(true)
        }
        "rust" => {
            let dir = output.unwrap_or_else(|| {
                let stem = file.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_else(|| "app".into());
                file.with_file_name(format!("{}_rust", stem))
            });
            let name = super::compile::build_rust(file, &dir, env)?;
            let how = if dir.join("src/main.rs").exists() { "`cargo run` there runs it" } else { "add it to a Rust project's [dependencies] with a path" };
            println!("Wrote the crate {} to {} ({}; its public functions are typed Rust, see src/lib.rs)", name, dir.display(), how);
            Ok(true)
        }
        "web" => {
            let dir = web_dir(file, output);
            let index = super::compile::build_web(file, &dir, env, debug_build())?;
            println!("Wrote {} (serve the folder to open it: `elysium run --target web`)", index.display());
            Ok(true)
        }
        other => Err(unknown(other)),
    }
}

/// The desktop a UI app is built for: this computer's, or the one named
/// (Flutter builds a desktop app only on that desktop).
pub(super) fn desktop(target: &str) -> Result<&'static str> {
    let here = if cfg!(target_os = "macos") {
        "macos"
    } else if cfg!(target_os = "windows") {
        "windows"
    } else {
        "linux"
    };
    match target {
        "native" => Ok(here),
        t if t == here => Ok(here),
        t => Err(CompileError::new(format!("a {} app is built on {}: this computer builds {} apps", t, t, here))),
    }
}

/// Where a native-widget app is written: `<stem>_swiftui` beside the source.
fn native_dir(file: &PathBuf, output: Option<PathBuf>, target: &str) -> PathBuf {
    output.unwrap_or_else(|| {
        let stem = file.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_else(|| "app".into());
        file.with_file_name(format!("{}_{}", stem, target.replace('-', "_")))
    })
}

fn web_dir(file: &PathBuf, output: Option<PathBuf>) -> PathBuf {
    output.unwrap_or_else(|| {
        let stem = file.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_else(|| "app".into());
        file.with_file_name(format!("{}_web", stem))
    })
}

/// `elysium run --target <target>`. Returns false for llvm, which the caller runs.
pub fn run_for(target: &str, file: &PathBuf, env: &str, record: Option<&PathBuf>) -> Result<bool> {
    let target = match target {
        "ios" if super::native_ui::wants_native(file) => "swiftui",
        "android" if super::native_ui::wants_native(file) => "compose",
        t => t,
    };
    // A debug Flutter run; with --record, its changes are kept in a file.
    let run = |dir: &PathBuf, args: &[&str]| match record {
        Some(f) => super::record::run_recording(dir, args, f),
        None => flutter(dir, args),
    };
    let flutter_app = matches!(target, "flutter" | "ios" | "android")
        || (matches!(target, "native" | "macos" | "windows" | "linux") && super::compile::has_components(file));
    if record.is_some() && !flutter_app {
        return Err(CompileError::new(
            "--record saves the changes of an app with components run on Flutter: `--target flutter`, `ios`, `android`, or a desktop app (`native`)".to_string(),
        ));
    }
    match target {
        "llvm" => Err(CompileError::new("the LLVM backend is gone: `--target native` builds the program through Rust".to_string())),
        "native" | "macos" | "windows" | "linux" if super::compile::has_components(file) => {
            let dir = flutter_dir(file, None);
            let platform = desktop(target)?;
            super::build_flutter(file, &dir, env)?;
            super::compile::flutter_platform(&dir, platform)?;
            run(&dir, &["run", "-d", platform])?;
            Ok(true)
        }
        // Without Rust (an `npm install` on a fresh computer), a program
        // still runs: on Node, which printed the same on every target.
        "native" if super::compile::which("cargo").is_none() => {
            let source = super::source::read_source(file).unwrap_or_default();
            if source.contains("game.") {
                return Err(CompileError::new(
                    "a game's window is drawn through Rust, which isn't installed: install it from https://rustup.rs, or play it in the browser with `elysium dev`".to_string(),
                ));
            }
            eprintln!("(Rust isn't installed, so this runs on Node. Install Rust from https://rustup.rs to build native programs.)");
            super::run_js(file, env, false).map(|_| true)
        }
        "native" | "macos" => super::run_native(file, env, false).map(|_| true),
        "windows" | "linux" => match desktop(target) {
            Ok(_) => super::run_native(file, env, false).map(|_| true),
            Err(_) => {
                let (name, how) = if target == "windows" {
                    ("Windows", "build it here with `elysium build --target windows`, then copy it (and its assets folder) there")
                } else {
                    ("Linux", "build it there with `elysium build`")
                };
                Err(CompileError::new(format!("a {name} program runs on {name}: {how}")))
            }
        },
        "js" => super::run_js(file, env, false).map(|_| true),
        "dart" => super::run_dart(file, env, false).map(|_| true),
        "arduino" | "esp32" => super::arduino::run(file, env).map(|_| true),
        "flutter" | "ios" | "android" => {
            let dir = flutter_dir(file, None);
            super::build_flutter(file, &dir, env)?;
            let device = match target {
                "ios" => vec!["run", "-d", "iPhone"],
                "android" => vec!["run", "-d", "android"],
                _ => vec!["run"],
            };
            run(&dir, &device)?;
            Ok(true)
        }
        "web" => {
            // In the cache (not next to the source); a debug build unless `--release`.
            let stem = file.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_else(|| "app".into());
            let dir = super::compile::native_root().with_file_name("web").join(stem);
            super::compile::build_web(file, &dir, env, debug_build())?;
            super::compile::serve_dir(&dir)?;
            Ok(true)
        }
        "rust" => super::compile::run_rust(file, env).map(|_| true),
        "webgpu" => {
            let stem = file.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_else(|| "game".into());
            let dir = super::compile::native_root().with_file_name("webgpu").join(stem);
            super::compile::build_webgpu(file, &dir, env)?;
            super::compile::serve_dir(&dir)?;
            Ok(true)
        }
        "swiftui" | "swiftui-macos" => {
            let apple = if target == "swiftui" { Apple::Simulator } else { Apple::Macos };
            let dir = native_dir(file, None, target);
            let (app, id) = super::native_ui::build_swiftui(file, &dir, env, apple, debug_build())?;
            if apple == Apple::Simulator {
                super::native_ui::run_on_simulator(&app, &id)?;
            } else {
                let status = Command::new("open").arg(&app).status().map_err(|e| CompileError::new(format!("couldn't open the app: {}", e)))?;
                if !status.success() {
                    return Err(CompileError::new(format!("couldn't open {}", app.display())));
                }
            }
            Ok(true)
        }
        "compose" => {
            let dir = native_dir(file, None, target);
            let (apk, id) = super::native_ui::build_compose(file, &dir, env, true, debug_build())?;
            super::native_ui::run_on_android(&apk, &id)?;
            Ok(true)
        }
        "wasm32" | "wasm" | "lib" => Err(CompileError::new(format!(
            "--target {} builds a core module for other code to call; use `elysium build --target {}`",
            target, target
        ))),
        other => Err(unknown(other)),
    }
}
