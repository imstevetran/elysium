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

/// `"ui": {"mobile": {"target": "native"}}` in elysium.json: the phones'
/// own widgets for `--target ios` and `--target android`.
pub fn wants_native(file: &PathBuf) -> bool {
    file.canonicalize()
        .ok()
        .and_then(|f| f.parent().map(|d| d.to_path_buf()))
        .and_then(|d| crate::epm::manifest::find_project_root(&d))
        .and_then(|root| crate::epm::manifest::load_manifest(&root).ok())
        .is_some_and(|m| m.ui.mobile.target == "native")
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
/// `time_travel`: a development build (`elysium run`), with the bar that steps back.
pub fn build_swiftui(file: &PathBuf, dir: &Path, env: &str, apple: Apple, time_travel: bool) -> Result<(PathBuf, String)> {
    // The core: the app's components and logic, as a static library.
    let code = screen_code(file, env, time_travel)?;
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
    // Pictures for `Image(src: "assets/...")` go inside the app.
    let resources = match apple {
        Apple::Simulator => app.clone(),
        Apple::Macos => app.join("Contents").join("Resources"),
    };
    super::compile::copy_assets(file, &resources)?;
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

// ==================== Jetpack Compose ====================

pub const COMPOSE_HOST: &str = include_str!("../backend/compose/ElysiumScreen.kt");

fn android_sdk() -> Result<PathBuf> {
    let sdk = std::env::var_os("ANDROID_HOME")
        .or_else(|| std::env::var_os("ANDROID_SDK_ROOT"))
        .map(PathBuf::from)
        .or_else(|| dirs::home_dir().map(|h| h.join("Library/Android/sdk")))
        .filter(|p| p.is_dir());
    sdk.ok_or_else(|| CompileError::new("the Android SDK isn't installed (or set ANDROID_HOME to it)"))
}

/// The newest NDK installed: it links the core for Android.
fn android_ndk(sdk: &Path) -> Result<PathBuf> {
    let mut ndks: Vec<PathBuf> = fs::read_dir(sdk.join("ndk"))
        .map(|d| d.filter_map(|e| e.ok()).map(|e| e.path()).filter(|p| p.join("toolchains").is_dir()).collect())
        .unwrap_or_default();
    ndks.sort_by_key(|p| {
        p.file_name().map(|n| n.to_string_lossy().split('.').map(|x| x.parse::<u64>().unwrap_or(0)).collect::<Vec<_>>()).unwrap_or_default()
    });
    ndks.pop().ok_or_else(|| CompileError::new("the Android NDK isn't installed (Android Studio: SDK Manager, SDK Tools, NDK)"))
}

/// The app's core as `libelysium_app.so` for 64-bit ARM phones.
fn android_core(file: &PathBuf, env: &str, name: &str, sdk: &Path, time_travel: bool) -> Result<PathBuf> {
    let code = screen_code(file, env, time_travel)?;
    let crate_name = format!("ely_{}_ui", name);
    let krate = native_cache().join("apps").join(&crate_name);
    write_crate(&krate, &crate_name, &code, CrateKind::Lib)?;
    let ndk = android_ndk(sdk)?;
    let host = if cfg!(target_os = "macos") { "darwin-x86_64" } else if cfg!(windows) { "windows-x86_64" } else { "linux-x86_64" };
    let bin = ndk.join("toolchains/llvm/prebuilt").join(host).join("bin");
    let clang = bin.join("aarch64-linux-android26-clang").to_string_lossy().to_string();
    let envs = [
        ("CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER".to_string(), clang.clone()),
        ("CC_aarch64_linux_android".to_string(), clang),
        ("AR_aarch64_linux_android".to_string(), bin.join("llvm-ar").to_string_lossy().to_string()),
    ];
    let triple = "aarch64-linux-android";
    cargo_build(&krate, Some(triple), false, &envs)?;
    Ok(native_cache().join("target").join(triple).join("debug").join(format!("lib{}.so", crate_name)))
}

/// Gradle's wrapper (gradlew and its jar), made once with the `gradle`
/// that's installed and kept in the cache.
fn gradle_wrapper(into: &Path) -> Result<()> {
    if into.join("gradlew").exists() {
        return Ok(());
    }
    let cached = native_cache().with_file_name("gradle-wrapper");
    if !cached.join("gradlew").exists() {
        fs::create_dir_all(&cached).map_err(fail("create the Gradle wrapper folder"))?;
        fs::write(cached.join("settings.gradle.kts"), "rootProject.name = \"wrapper\"\n").map_err(fail("write settings.gradle.kts"))?;
        let out = Command::new("gradle")
            .args(["wrapper", "--gradle-version", "9.5.1", "--distribution-type", "bin", "-q"])
            .current_dir(&cached)
            .output()
            .map_err(|e| CompileError::new(format!("couldn't start gradle to make its wrapper (install Gradle, or open the project in Android Studio): {}", e)))?;
        if !out.status.success() {
            return Err(CompileError::new(format!("`gradle wrapper` failed:\n{}", String::from_utf8_lossy(&out.stderr))));
        }
    }
    for f in ["gradlew", "gradlew.bat", "gradle/wrapper/gradle-wrapper.jar", "gradle/wrapper/gradle-wrapper.properties"] {
        let to = into.join(f);
        fs::create_dir_all(to.parent().unwrap()).map_err(fail("create the gradle folder"))?;
        fs::copy(cached.join(f), &to).map_err(fail("copy the Gradle wrapper"))?;
    }
    Ok(())
}

/// The Android project files: written on every build (they are generated).
fn compose_project(dir: &Path, id: &str, title: &str, sdk: &Path) -> Result<()> {
    let files = [
        (
            "settings.gradle.kts",
            "pluginManagement {\n    repositories {\n        google()\n        mavenCentral()\n        gradlePluginPortal()\n    }\n}\n\ndependencyResolutionManagement {\n    repositories {\n        google()\n        mavenCentral()\n    }\n}\n\nrootProject.name = \"app\"\ninclude(\":app\")\n".to_string(),
        ),
        (
            "build.gradle.kts",
            "plugins {\n    id(\"com.android.application\") version \"9.3.1\" apply false\n    id(\"org.jetbrains.kotlin.plugin.compose\") version \"2.4.20\" apply false\n}\n".to_string(),
        ),
        ("gradle.properties", "org.gradle.jvmargs=-Xmx4G\nandroid.useAndroidX=true\n".to_string()),
        ("local.properties", format!("sdk.dir={}\n", sdk.display())),
        (
            "app/build.gradle.kts",
            format!(
                "plugins {{\n    id(\"com.android.application\")\n    id(\"org.jetbrains.kotlin.plugin.compose\")\n}}\n\nandroid {{\n    namespace = \"dev.elysium.screen\"\n    compileSdk = 36\n\n    defaultConfig {{\n        applicationId = \"{id}\"\n        minSdk = 26\n        targetSdk = 36\n        versionCode = 1\n        versionName = \"1.0\"\n        ndk {{\n            abiFilters += \"arm64-v8a\"\n        }}\n    }}\n\n    buildFeatures {{\n        compose = true\n    }}\n\n    compileOptions {{\n        sourceCompatibility = JavaVersion.VERSION_17\n        targetCompatibility = JavaVersion.VERSION_17\n    }}\n}}\n\ndependencies {{\n    implementation(platform(\"androidx.compose:compose-bom:2026.06.01\"))\n    implementation(\"androidx.compose.material3:material3\")\n    implementation(\"androidx.compose.foundation:foundation\")\n    implementation(\"androidx.activity:activity-compose:1.12.4\")\n}}\n"
            ),
        ),
        (
            "app/src/main/AndroidManifest.xml",
            format!(
                "<?xml version=\"1.0\" encoding=\"utf-8\"?>\n<manifest xmlns:android=\"http://schemas.android.com/apk/res/android\">\n    <uses-permission android:name=\"android.permission.INTERNET\" />\n    <application android:label=\"{title}\" android:theme=\"@android:style/Theme.Material.Light.NoActionBar\">\n        <activity\n            android:name=\"dev.elysium.screen.MainActivity\"\n            android:exported=\"true\"\n            android:windowSoftInputMode=\"adjustResize\">\n            <intent-filter>\n                <action android:name=\"android.intent.action.MAIN\" />\n                <category android:name=\"android.intent.category.LAUNCHER\" />\n            </intent-filter>\n        </activity>\n    </application>\n</manifest>\n"
            ),
        ),
        ("app/src/main/java/dev/elysium/screen/ElysiumScreen.kt", COMPOSE_HOST.to_string()),
    ];
    for (path, text) in files {
        let to = dir.join(path);
        fs::create_dir_all(to.parent().unwrap()).map_err(fail("create the Android project"))?;
        if fs::read_to_string(&to).map_or(true, |old| old != text) {
            fs::write(&to, text).map_err(fail("write the Android project"))?;
        }
    }
    Ok(())
}

/// `elysium build --target compose`: an Android project in `dir` with the
/// app's core, and (`apk`) its debug APK built. Returns the APK (or the
/// project) and the application id.
pub fn build_compose(file: &PathBuf, dir: &Path, env: &str, apk: bool, time_travel: bool) -> Result<(PathBuf, String)> {
    let sdk = android_sdk()?;
    let (name, _) = identity(file);
    let org = file
        .canonicalize()
        .ok()
        .and_then(|f| f.parent().map(|d| d.to_path_buf()))
        .and_then(|d| crate::epm::manifest::find_project_root(&d))
        .and_then(|root| crate::epm::manifest::load_manifest(&root).ok())
        .and_then(|m| m.ui.mobile.org)
        .unwrap_or_else(|| "dev.elysium".into());
    let id = format!("{}.{}", org, name);
    let core = android_core(file, env, &name, &sdk, time_travel)?;
    compose_project(dir, &id, &display(&name), &sdk)?;
    let libs = dir.join("app/src/main/jniLibs/arm64-v8a");
    fs::create_dir_all(&libs).map_err(fail("create jniLibs"))?;
    fs::copy(&core, libs.join("libelysium_app.so")).map_err(fail("copy the core into the project"))?;
    // Pictures for `Image(src: "assets/...")`: Android's assets folder.
    let _ = fs::remove_dir_all(dir.join("app/src/main/assets"));
    super::compile::copy_assets(file, &dir.join("app/src/main"))?;
    gradle_wrapper(dir)?;
    if !apk {
        return Ok((dir.to_path_buf(), id));
    }
    let dir = &dir.canonicalize().map_err(fail("find the Android project"))?;
    let gradlew = dir.join(if cfg!(windows) { "gradlew.bat" } else { "gradlew" });
    let out = Command::new(&gradlew)
        .args(["assembleDebug", "-q", "--console=plain"])
        .current_dir(dir)
        .output()
        .map_err(|e| CompileError::new(format!("couldn't start Gradle: {}", e)))?;
    if !out.status.success() {
        return Err(CompileError::new(format!(
            "the Android build failed:\n{}{}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        )));
    }
    Ok((dir.join("app/build/outputs/apk/debug/app-debug.apk"), id))
}

/// The device to run on: ANDROID_SERIAL, else the first 64-bit ARM phone
/// or emulator adb sees (the app's core is built for arm64).
fn android_device(adb: &Path) -> Result<String> {
    if let Ok(serial) = std::env::var("ANDROID_SERIAL") {
        return Ok(serial);
    }
    let out = Command::new(adb).arg("devices").output().map_err(fail("start adb"))?;
    let listed = String::from_utf8_lossy(&out.stdout).to_string();
    for line in listed.lines().skip(1) {
        let mut cols = line.split_whitespace();
        let (Some(serial), Some("device")) = (cols.next(), cols.next()) else { continue };
        let abi = Command::new(adb).args(["-s", serial, "shell", "getprop", "ro.product.cpu.abilist"]).output();
        if abi.is_ok_and(|o| String::from_utf8_lossy(&o.stdout).contains("arm64-v8a")) {
            return Ok(serial.to_string());
        }
    }
    Err(CompileError::new(
        "no 64-bit ARM phone or emulator is connected (`adb devices`); connect one, or set ANDROID_SERIAL",
    ))
}

/// `elysium run --target compose`: install the APK on a phone or emulator
/// and open it.
pub fn run_on_android(apk: &Path, id: &str) -> Result<()> {
    let adb = android_sdk()?.join("platform-tools/adb");
    let device = android_device(&adb)?;
    let apk = apk.to_string_lossy().to_string();
    let start = format!("{}/dev.elysium.screen.MainActivity", id);
    for args in [vec!["-s", device.as_str(), "install", "-r", apk.as_str()], vec!["-s", device.as_str(), "shell", "am", "start", "-n", start.as_str()]] {
        let out = Command::new(&adb).args(&args).output().map_err(fail("start adb"))?;
        if !out.status.success() {
            return Err(CompileError::new(format!(
                "`adb {}` failed (is a phone or emulator connected? `adb devices`):\n{}",
                args.join(" "),
                String::from_utf8_lossy(&out.stderr)
            )));
        }
    }
    println!("Opened {} on Android", id);
    Ok(())
}
