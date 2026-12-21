//! Native widgets (Phase 11, decision 33): a UI app's core is built as a
//! library for the device, and a host written once per platform draws it.
//! SwiftUI on iOS and macOS: the host is compiled with `swiftc` and the
//! two are put in an `.app`.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use super::compile::{cargo_build, flutter_name, native_cache, screen_code, write_crate, CrateKind};
use crate::error::{CompileError, Result};

pub const SWIFT_HOST: &str = include_str!("../backend/swiftui/ElysiumScreen.swift");

/// Where a SwiftUI app runs.
#[derive(Clone, Copy, PartialEq)]
pub enum Apple {
    /// The iOS Simulator on this Mac.
    Simulator,
    Macos,
}

impl Apple {
    fn rust_triple(self) -> Option<&'static str> {
        match self {
            Apple::Simulator => Some("aarch64-apple-ios-sim"),
            // This Mac's own.
            Apple::Macos => None,
        }
    }
    fn swift_target(self) -> &'static str {
        match self {
            Apple::Simulator => "arm64-apple-ios17.0-simulator",
            Apple::Macos => "arm64-apple-macos14.0",
        }
    }
    fn sdk(self) -> &'static str {
        match self {
            Apple::Simulator => "iphonesimulator",
            Apple::Macos => "macosx",
        }
    }
}

fn fail(what: &str) -> impl Fn(std::io::Error) -> CompileError + '_ {
    move |e| CompileError::new(format!("couldn't {}: {}", what, e))
}

/// The app's name and bundle id: `ui.mobile` in elysium.json (as for Flutter).
fn identity(file: &PathBuf) -> (String, String) {
    let mobile = file
        .canonicalize()
        .ok()
        .and_then(|f| f.parent().map(|d| d.to_path_buf()))
        .and_then(|d| crate::epm::manifest::find_project_root(&d))
        .and_then(|root| crate::epm::manifest::load_manifest(&root).ok())
        .map(|m| m.ui.mobile)
        .unwrap_or_default();
    let name = mobile.name.as_deref().map(|n| flutter_name(&PathBuf::from(n))).unwrap_or_else(|| flutter_name(file));
    let org = mobile.org.unwrap_or_else(|| "dev.elysium".into());
    let id = format!("{}.{}", org, name.replace('_', "-"));
    (name, id)
}

/// The app's display name: `todo_app` → `Todo App`.
fn display(name: &str) -> String {
    name.split('_')
        .filter(|w| !w.is_empty())
        .map(|w| {
            let mut c = w.chars();
            c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
        })
        .collect::<Vec<_>>()
        .join(" ")
}

fn plist(entries: &[(&str, String)]) -> String {
    let body: String = entries.iter().map(|(k, v)| format!("    <key>{}</key>\n    {}\n", k, v)).collect();
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n<plist version=\"1.0\">\n<dict>\n{}</dict>\n</plist>\n",
        body
    )
}

fn s(v: &str) -> String {
    format!("<string>{}</string>", v)
}

/// `elysium build --target swiftui` (the iOS Simulator) or `swiftui-macos`:
/// `<dir>/<Name>.app`. Returns the app and its bundle id.
pub fn build_swiftui(file: &PathBuf, dir: &Path, env: &str, apple: Apple) -> Result<(PathBuf, String)> {
    // The core: the app's components and logic, as a static library.
    let code = screen_code(file, env)?;
    let (name, id) = identity(file);
    let crate_name = format!("ely_{}_ui", name);
    let krate = native_cache().join("apps").join(&crate_name);
    write_crate(&krate, &crate_name, &code, CrateKind::Lib)?;
    let deployment = [("IPHONEOS_DEPLOYMENT_TARGET".to_string(), "17.0".to_string()), ("MACOSX_DEPLOYMENT_TARGET".to_string(), "14.0".to_string())];
    cargo_build(&krate, apple.rust_triple(), false, &deployment)?;
    let mut lib = native_cache().join("target");
    if let Some(t) = apple.rust_triple() {
        lib = lib.join(t);
    }
    let lib = lib.join("debug").join(format!("lib{}.a", crate_name));

    // The host, compiled against it.
    let title = display(&name);
    let exe = title.replace(' ', "");
    let app = dir.join(format!("{}.app", exe));
    let _ = fs::remove_dir_all(&app);
    let (bin_dir, plist_path) = match apple {
        Apple::Simulator => (app.clone(), app.join("Info.plist")),
        Apple::Macos => (app.join("Contents").join("MacOS"), app.join("Contents").join("Info.plist")),
    };
    fs::create_dir_all(&bin_dir).map_err(fail("create the app folder"))?;
    let host = native_cache().join("apps").join(&crate_name).join("ElysiumScreen.swift");
    fs::write(&host, SWIFT_HOST).map_err(fail("write the SwiftUI host"))?;
    let out = Command::new("xcrun")
        .args(["--sdk", apple.sdk(), "swiftc", "-target", apple.swift_target(), "-parse-as-library", "-Onone"])
        .arg(&host)
        .arg(&lib)
        .arg("-o")
        .arg(bin_dir.join(&exe))
        .output()
        .map_err(|e| CompileError::new(format!("couldn't start swiftc (is Xcode installed?): {}", e)))?;
    if !out.status.success() {
        return Err(CompileError::new(format!("the SwiftUI host didn't compile:\n{}", String::from_utf8_lossy(&out.stderr))));
    }

    let mut entries = vec![
        ("CFBundleIdentifier", s(&id)),
        ("CFBundleExecutable", s(&exe)),
        ("CFBundleName", s(&title)),
        ("CFBundleDisplayName", s(&title)),
        ("CFBundlePackageType", s("APPL")),
        ("CFBundleVersion", s("1")),
        ("CFBundleShortVersionString", s("1.0")),
        ("CFBundleInfoDictionaryVersion", s("6.0")),
    ];
    match apple {
        Apple::Simulator => {
            entries.push(("MinimumOSVersion", s("17.0")));
            entries.push(("CFBundleSupportedPlatforms", "<array><string>iPhoneSimulator</string></array>".into()));
            entries.push(("UIDeviceFamily", "<array><integer>1</integer><integer>2</integer></array>".into()));
            entries.push(("LSRequiresIPhoneOS", "<true/>".into()));
            entries.push(("UILaunchScreen", "<dict/>".into()));
        }
        Apple::Macos => {
            entries.push(("LSMinimumSystemVersion", s("14.0")));
            entries.push(("NSHighResolutionCapable", "<true/>".into()));
        }
    }
    fs::write(&plist_path, plist(&entries)).map_err(fail("write Info.plist"))?;
    let sign = Command::new("codesign").args(["--force", "--sign", "-"]).arg(&app).output().map_err(fail("start codesign"))?;
    if !sign.status.success() {
        return Err(CompileError::new(format!("codesign failed:\n{}", String::from_utf8_lossy(&sign.stderr))));
    }
    Ok((app, id))
}

/// `elysium run --target swiftui`: install the app on the booted iOS
/// Simulator (booting one if none is) and open it.
pub fn run_on_simulator(app: &Path, id: &str) -> Result<()> {
    let booted = Command::new("xcrun").args(["simctl", "list", "devices", "booted"]).output().map_err(fail("start simctl"))?;
    if !String::from_utf8_lossy(&booted.stdout).contains("(Booted)") {
        return Err(CompileError::new(
            "no iOS Simulator is running: open one (`open -a Simulator`, or boot one with `xcrun simctl boot \"iPhone 17\"`), then run again",
        ));
    }
    let app = app.to_string_lossy().to_string();
    for all in [["simctl", "install", "booted", app.as_str()], ["simctl", "launch", "booted", id]] {
        let out = Command::new("xcrun").args(all).output().map_err(fail("start simctl"))?;
        if !out.status.success() {
            return Err(CompileError::new(format!("`xcrun {}` failed:\n{}", all.join(" "), String::from_utf8_lossy(&out.stderr))));
        }
    }
    println!("Opened {} on the iOS Simulator", id);
    Ok(())
}
