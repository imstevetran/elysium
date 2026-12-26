//! Phase 11 (decision 33): a UI app's components run in its native build,
//! and a host draws the tree they give. Here the app runs without a host
//! (`--target screen`), and the test does what a host does: read the tree,
//! send events, read the new tree.

use serde_json::Value;
use std::io::{BufRead, BufReader, Write};
use std::path::Path;
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};

struct Screen {
    child: Child,
    input: ChildStdin,
    output: BufReader<ChildStdout>,
    tree: Value,
    history: Value,
    theme: Value,
    // The section the last answer asked the host to scroll to.
    section: Option<String>,
    // What the last answer asked the host to do (share.file, clipboard).
    effects: Value,
    exe: std::path::PathBuf,
}

impl Screen {
    fn start(example: &str) -> Screen {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"));
        // One driver per test: tests run at once, and some share an app.
        static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        let name = example.replace(['/', '.'], "_");
        let exe = std::env::temp_dir().join(format!("ely-screen-{}-{}-{}", name, std::process::id(), n));
        let build = Command::new(env!("CARGO_BIN_EXE_elysium"))
            .args(["build", "--target", "screen"])
            .arg(root.join("examples").join(example))
            .arg("-o")
            .arg(&exe)
            .output()
            .unwrap();
        assert!(build.status.success(), "{}: build failed\n{}", example, String::from_utf8_lossy(&build.stderr));
        let mut child = Command::new(&exe).stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().unwrap();
        let input = child.stdin.take().unwrap();
        let output = BufReader::new(child.stdout.take().unwrap());
        let mut s = Screen { child, input, output, tree: Value::Null, history: Value::Null, theme: Value::Null, section: None, effects: Value::Null, exe };
        s.send("start");
        s
    }

    fn send(&mut self, line: &str) {
        writeln!(self.input, "{}", line).unwrap();
        let mut reply = String::new();
        self.output.read_line(&mut reply).unwrap();
        let v: Value = serde_json::from_str(&reply).unwrap_or_else(|e| panic!("not JSON ({}): {}", e, reply));
        assert!(v.get("error").is_none(), "`{}` failed: {}", line, v["error"]);
        self.tree = v["tree"].clone();
        self.history = v["history"].clone();
        self.section = v["section"].as_str().map(String::from);
        self.effects = v["effects"].clone();
        if !v["theme"].is_null() {
            self.theme = v["theme"].clone();
        }
    }

    /// A time travel step: `$back`, `$forward`, `$goto`.
    fn travel(&mut self, step: &str, value: &str) {
        self.send(&format!("event 0 {} {}", step, value));
    }

    /// Every view, depth first.
    fn views(&self) -> Vec<Value> {
        fn walk(v: &Value, out: &mut Vec<Value>) {
            out.push(v.clone());
            for c in v["children"].as_array().unwrap() {
                walk(c, out);
            }
        }
        let mut out = Vec::new();
        walk(&self.tree, &mut out);
        out
    }

    /// The first view of this type that shows `text` (a value or an argument).
    fn find(&self, ty: &str, text: &str) -> Value {
        self.views()
            .into_iter()
            .find(|v| {
                v["type"] == ty
                    && (text.is_empty()
                        || v["values"].as_array().unwrap().iter().any(|x| x == text)
                        || v["args"].as_object().unwrap().values().any(|x| x == text))
            })
            .unwrap_or_else(|| panic!("no {} showing {:?} in {}", ty, text, self.tree))
    }

    fn event(&mut self, ty: &str, text: &str, event: &str, value: &str) {
        let id = self.find(ty, text)["id"].clone();
        self.send(&format!("event {} {} {}", id, event, value));
    }

    /// What the texts and checkboxes say, in order.
    fn words(&self) -> Vec<String> {
        self.views()
            .iter()
            .filter_map(|v| match v["type"].as_str() {
                Some("Text") => Some(v["values"][0].as_str().unwrap().to_string()),
                Some("Checkbox") => Some(format!("[{}] {}", if v["args"]["checked"] == true { "x" } else { " " }, v["args"]["label"].as_str().unwrap())),
                _ => None,
            })
            .collect()
    }
}

impl Drop for Screen {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
        let _ = std::fs::remove_file(&self.exe);
    }
}

#[test]
fn a_layout_follows_the_screen() {
    let mut s = Screen::start("responsive.elyx");
    // No size yet: the host sends it once it knows the window.
    assert_eq!(s.words(), ["Showing the none layout", "Open: Inbox"]);
    s.send("event 0 $size {\"w\":390,\"h\":844}");
    assert_eq!(s.words(), ["Showing the phone layout", "Open: Inbox"]);
    s.event("Button", "Sent", "onClick", "null");
    // The phone turns: wider than 600, the tablet layout, and the choice stays.
    s.send("event 0 $size {\"w\":844,\"h\":390}");
    assert_eq!(s.words(), ["Showing the tablet layout", "Open: Sent"]);
    s.send("event 0 $size {\"w\":1280,\"h\":800}");
    assert_eq!(s.words(), ["Showing the desktop layout", "Open: Sent"]);
}

#[test]
fn a_layout_follows_the_fold_the_turn_and_the_keyboard() {
    let mut s = Screen::start("foldable.elyx");
    // A phone held upright, with a notch and a home bar.
    s.send(r#"event 0 $size {"w":390,"h":844,"safe":{"top":47,"bottom":34,"left":0,"right":0},"keyboard":0,"fold":{"state":"none"}}"#);
    assert_eq!(s.words(), ["Turned portrait, not folding", "Safe area: top 47.0, bottom 34.0", "Note: Groceries"]);
    s.event("Button", "Ideas", "onClick", "null");
    // A foldable opened flat: two panels, the hinge down the middle.
    s.send(r#"event 0 $size {"w":884,"h":1104,"safe":{"top":30},"fold":{"state":"flat","angle":180,"panels":2,"hinges":[{"x":442,"y":0,"w":0,"h":1104}]}}"#);
    assert_eq!(s.words(), ["Turned portrait, open flat in 2 panels at 180.0°", "Safe area: top 30.0, bottom 0.0", "Note: Ideas"]);
    // Folded halfway like a laptop, turned, typing: the keyboard is up.
    s.send(r#"event 0 $size {"w":1104,"h":884,"keyboard":300,"fold":{"state":"half","angle":95,"hinges":[{"x":0,"y":442,"w":1104,"h":0}]}}"#);
    assert_eq!(s.words(), ["Turned landscape, half open at 95.0°", "Safe area: top 0.0, bottom 0.0", "Keyboard up: 300.0 points", "Note: Ideas"]);
}

#[test]
fn counter_counts() {
    let mut s = Screen::start("counter.elyx");
    assert_eq!(s.words(), ["Count: 0"]);
    s.event("Button", "Increment", "onClick", "null");
    s.event("Button", "Increment", "onClick", "null");
    assert_eq!(s.words(), ["Count: 2"]);
}

#[test]
fn todo_app_adds_ticks_and_removes() {
    let mut s = Screen::start("todo_app.elyx");
    assert_eq!(s.words(), ["1 left", "[x] Try Elysium", "[ ] Build an app"]);
    // Typing sets the draft (`value <- draft`); Add adds it and clears it.
    s.event("TextField", "", "onChange", "\"Ship it\"");
    assert_eq!(s.find("TextField", "")["args"]["value"], "Ship it");
    s.event("Button", "Add", "onClick", "null");
    assert_eq!(s.words(), ["2 left", "[x] Try Elysium", "[ ] Build an app", "[ ] Ship it"]);
    assert_eq!(s.find("TextField", "")["args"]["value"], "");
    // A row's checkbox calls back into the app, which changes the todo.
    s.event("Checkbox", "Build an app", "onChange", "true");
    assert_eq!(s.words(), ["1 left", "[x] Try Elysium", "[x] Build an app", "[ ] Ship it"]);
    // The first row's Remove.
    s.event("Button", "Remove", "onClick", "null");
    assert_eq!(s.words(), ["1 left", "[x] Build an app", "[ ] Ship it"]);
}

#[test]
fn shop_uses_its_core_module() {
    let mut s = Screen::start("shop/app.elyx");
    assert_eq!(s.words()[0], "2 items, 16.47");
    s.event("Button", "Add 2.50", "onClick", "null");
    assert_eq!(s.words()[0], "3 items, 19.22");
}

/// The SwiftUI host compiles against an app's core and drives it (on this
/// Mac; the iOS Simulator build is the same host for another SDK).
/// `theme { ... }` and `theme dark { ... }` come with the first tree, for
/// the host to style its views; a colour that names a role stays the
/// role's name, and the host looks it up.
#[test]
fn a_theme_comes_with_the_first_tree() {
    let mut s = Screen::start("theme.elyx");
    assert_eq!(s.theme["light"]["primary"], "#1f3a5f");
    assert_eq!(s.theme["light"]["radius"], 6.0);
    assert_eq!(s.theme["dark"]["primary"], "#93c5fd");
    assert_eq!(s.find("Button", "Delete")["args"]["variant"], "danger");
    s.event("Button", "Save", "onClick", "null");
    assert!(s.words().contains(&"Saved 1 times".to_string()), "{:?}", s.words());
}

#[test]
fn swiftui_host_draws_and_answers() {
    if !cfg!(target_os = "macos") || Command::new("xcrun").args(["--find", "swiftc"]).output().map_or(true, |o| !o.status.success()) {
        eprintln!("no Xcode here: skipped");
        return;
    }
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let dir = std::env::temp_dir().join(format!("ely-swiftui-{}", std::process::id()));
    let build = Command::new(env!("CARGO_BIN_EXE_elysium"))
        .args(["build", "--target", "swiftui-macos"])
        .arg(root.join("examples/counter.elyx"))
        .arg("-o")
        .arg(&dir)
        .output()
        .unwrap();
    assert!(build.status.success(), "build failed\n{}", String::from_utf8_lossy(&build.stderr));
    let run = Command::new(dir.join("Counter.app/Contents/MacOS/Counter")).env("ELYSIUM_SCREEN_CHECK", "1").output().unwrap();
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!(String::from_utf8_lossy(&run.stdout), "Count: 0 | [Increment]\nCount: 1 | [Increment]\n");
}

/// `--target xcode` writes an Xcode project that builds for the Simulator
/// and for devices (signing is left to Xcode and your team).
#[test]
fn xcode_project_builds_for_simulator_and_device() {
    let targets = Command::new("rustup").args(["target", "list", "--installed"]).output();
    let have = targets.map(|o| String::from_utf8_lossy(&o.stdout).to_string()).unwrap_or_default();
    if !cfg!(target_os = "macos")
        || Command::new("xcodebuild").arg("-version").output().map_or(true, |o| !o.status.success())
        || !have.lines().any(|l| l == "aarch64-apple-ios")
        || !have.lines().any(|l| l == "aarch64-apple-ios-sim")
    {
        eprintln!("no Xcode or Rust's iOS targets here: skipped");
        return;
    }
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let dir = std::env::temp_dir().join(format!("ely-xcode-{}", std::process::id()));
    let build = Command::new(env!("CARGO_BIN_EXE_elysium"))
        .args(["build", "--target", "xcode"])
        .arg(root.join("examples/gallery/gallery.elyx"))
        .arg("-o")
        .arg(&dir)
        .output()
        .unwrap();
    assert!(build.status.success(), "build failed\n{}", String::from_utf8_lossy(&build.stderr));
    for sdk in ["iphonesimulator", "iphoneos"] {
        let out = Command::new("xcodebuild")
            .args(["-project", "Gallery.xcodeproj", "-target", "Gallery", "-sdk", sdk, "-configuration", "Debug", "CODE_SIGNING_ALLOWED=NO"])
            .current_dir(&dir)
            .output()
            .unwrap();
        let text = String::from_utf8_lossy(&out.stdout).to_string();
        assert!(out.status.success() && text.contains("** BUILD SUCCEEDED **"), "{sdk}:\n{}", text.lines().filter(|l| l.contains("error")).collect::<Vec<_>>().join("\n"));
        let app = dir.join(format!("build/Debug-{sdk}/Gallery.app"));
        assert!(app.join("Gallery").exists() && app.join("assets/rocket.png").exists(), "{sdk}: the app or its picture is missing");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// The Compose host compiles (Kotlin, Gradle) into an APK with the app's
/// core inside, when the Android SDK, its NDK and Gradle are here.
#[test]
fn compose_host_builds_an_apk() {
    let sdk = std::env::var_os("ANDROID_HOME")
        .map(std::path::PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| Path::new(&h).join("Library/Android/sdk")))
        .filter(|p| p.join("ndk").is_dir());
    if sdk.is_none() || Command::new("gradle").arg("--version").output().map_or(true, |o| !o.status.success()) {
        eprintln!("no Android SDK, NDK or Gradle here: skipped");
        return;
    }
    // Rust's Android target too (CI machines have the SDK but not this).
    let targets = Command::new("rustup").args(["target", "list", "--installed"]).output();
    if targets.map_or(false, |o| !String::from_utf8_lossy(&o.stdout).contains("aarch64-linux-android")) {
        eprintln!("Rust's aarch64-linux-android target isn't installed: skipped");
        return;
    }
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let dir = std::env::temp_dir().join(format!("ely-compose-{}", std::process::id()));
    let build = Command::new(env!("CARGO_BIN_EXE_elysium"))
        .args(["build", "--target", "compose"])
        .arg(root.join("examples/counter.elyx"))
        .arg("-o")
        .arg(&dir)
        .output()
        .unwrap();
    assert!(build.status.success(), "build failed\n{}", String::from_utf8_lossy(&build.stderr));
    let apk = dir.join("app/build/outputs/apk/debug/app-debug.apk");
    let listing = Command::new("unzip").arg("-l").arg(&apk).output().unwrap();
    let _ = std::fs::remove_dir_all(&dir);
    let listing = String::from_utf8_lossy(&listing.stdout);
    assert!(listing.contains("lib/arm64-v8a/libelysium_app.so"), "{}", listing);
    assert!(listing.contains("classes.dex"), "{}", listing);
}

#[test]
fn gallery_inputs_change_state() {
    let mut s = Screen::start("gallery/gallery.elyx");
    assert_eq!(s.words(), ["Hello!", "Wi-Fi is on", "Volume 3", "[ ] I agree", "A card", "Tapped 0 times", "A picture from the app's assets folder", "On top of each other", "Sent 0 times"]);
    assert_eq!(s.find("Button", "Send")["args"]["enabled"], false);
    s.event("TextField", "", "onChange", "\"Ana\"");
    s.event("Switch", "Wi-Fi", "onChange", "false");
    s.event("Slider", "", "onChange", "7.6");
    s.event("Checkbox", "I agree", "onChange", "true");
    assert_eq!(s.find("Button", "Send")["args"]["enabled"], true);
    s.event("Button", "Send", "onClick", "null");
    s.event("Card", "", "onClick", "null");
    assert_eq!(s.words(), ["Hello, Ana!", "Wi-Fi is off", "Volume 8", "[x] I agree", "A card", "Tapped 2 times", "A picture from the app's assets folder", "On top of each other", "Sent 2 times"]);
    s.event("Button", "Reset", "onClick", "null");
    assert_eq!(s.words()[0], "Hello!");
    assert_eq!(s.words()[8], "Sent 0 times");
}

#[test]
fn keyed_rows_keep_their_state() {
    let mut s = Screen::start("../tests/screens/keyed.elyx");
    s.event("Button", "Like Bo", "onClick", "null");
    s.event("Button", "Like Bo", "onClick", "null");
    s.event("Button", "Like Cy", "onClick", "null");
    assert_eq!(s.words(), ["Ana 0", "Bo 2", "Cy 1"]);
    // Without keys, Bo would now show Ana's 0 likes and Cy Bo's 2.
    s.event("Button", "Drop first", "onClick", "null");
    assert_eq!(s.words(), ["Bo 2", "Cy 1"]);
}

/// A component's views from between its tags (`children: Views`) are
/// drawn inside it, and their handlers change the state of the component
/// that wrote them.
#[test]
fn a_component_holds_the_views_it_is_given() {
    let mut s = Screen::start("../tests/screens/children.elyx");
    assert_eq!(s.words(), ["Counter", "Count: 0", "Empty"]);
    s.event("Button", "Add", "onClick", "null");
    assert_eq!(s.words(), ["Counter", "Count: 1", "Empty"]);
}

#[test]
fn a_button_holds_views() {
    let mut s = Screen::start("buttons.elyx");
    let button = &s.tree["children"][0];
    assert_eq!(button["type"], "Button");
    assert_eq!(button["children"][0]["children"][1]["values"][0], "Save");
    s.event("Button", "Save again", "onClick", "null");
    assert!(s.words().iter().any(|w| w == "Saved 1 times"), "{:?}", s.words());
}

#[test]
fn props_left_out_take_their_defaults() {
    let s = Screen::start("props.elyx");
    let chips = &s.tree["children"];
    assert_eq!(chips[0]["children"][0]["args"]["size"], 14);
    assert_eq!(chips[1]["children"][0]["args"]["size"], 20);
    assert_eq!(chips[0]["args"]["background"], "#1f3a5f");
    assert!(chips[0]["args"]["pressed"].is_null());
    assert!(s.words().iter().any(|w| w == "(tap)"), "{:?}", s.words());
}

#[test]
fn an_svg_draws_several_paths() {
    let s = Screen::start("vector.elyx");
    let svgs: Vec<&Value> = s.tree["children"].as_array().unwrap().iter().filter(|v| v["type"] == "Svg").collect();
    // The roof, the star and the route (the ring's two are in a Stack).
    let paths = &svgs[2]["args"]["paths"];
    assert_eq!(paths.as_array().map(|p| p.len()), Some(3));
    assert_eq!(paths[0]["dash"], "6 4");
    assert_eq!(paths[1]["fill"], "#e9a23b");
}

#[test]
fn a_sheet_tells_the_app_it_opened() {
    let mut s = Screen::start("sheet.elyx");
    let sheet = s.find("Sheet", "");
    assert_eq!(sheet["args"]["peek"], 120);
    assert_eq!(sheet["args"]["open"], false);
    s.event("Sheet", "", "onChange", "true");
    assert_eq!(s.find("Sheet", "")["args"]["open"], true);
    assert_eq!(s.find("Button", "")["args"]["label"], "Close the inspector");
}

#[test]
fn a_screen_title_can_only_name_the_app() {
    let s = Screen::start("titled.elyx");
    let screen = s.find("Screen", "");
    assert_eq!(screen["args"]["title"], "Pricing · Acme");
    assert_eq!(screen["args"]["showTitle"], false);
    assert_eq!(screen["args"]["padding"], 0);
}

#[test]
fn a_link_holds_views_and_takes_type() {
    let mut s = Screen::start("links.elyx");
    let how = s.find("Link", "How it works");
    assert_eq!((how["args"]["weight"].clone(), how["args"]["underline"].clone()), (500.into(), false.into()));
    s.event("Link", "/start", "onClick", "null");
    assert_eq!(s.words().last().map(String::as_str), Some("At /start"));
}

#[test]
fn a_link_to_a_section_asks_the_screen_to_scroll() {
    let mut s = Screen::start("sections.elyx");
    s.event("Link", "Pricing", "onClick", "null");
    assert_eq!(s.section.as_deref(), Some("pricing"));
    assert_eq!(s.words().last().map(String::as_str), Some("At /"));
}

/// share.file and clipboard.copy under a phone's UI: the host is asked to
/// show the share sheet with the file and to fill the clipboard.
#[test]
fn sharing_and_copying_ask_the_host() {
    let mut s = Screen::start("share_notes.elyx");
    s.event("TextField", "", "onChange", "\"hi\"");
    s.event("Button", "Share notes", "onClick", "null");
    assert_eq!(s.effects, serde_json::json!([{"share": "notes.txt", "bytes": "aGk="}]));
    assert_eq!(s.words().last().map(String::as_str), Some("Shared"));
    s.event("Button", "Copy link", "onClick", "null");
    assert_eq!(s.effects, serde_json::json!([{"copy": "https://example.com/house/3"}]));
    assert_eq!(s.words().last().map(String::as_str), Some("Link copied"));
}

#[test]
fn time_travel_steps_through_changes() {
    let mut s = Screen::start("../tests/screens/keyed.elyx");
    s.event("Button", "Like Bo", "onClick", "null");
    s.event("Button", "Like Cy", "onClick", "null");
    s.event("Button", "Drop first", "onClick", "null");
    assert_eq!(s.words(), ["Bo 1", "Cy 1"]);
    assert_eq!(s.history["at"], 3);
    assert_eq!(s.history["label"], "App: Button onClick");
    // Back past the drop: Ana's row comes back, with Bo's and Cy's likes kept.
    s.travel("$back", "null");
    assert_eq!(s.words(), ["Ana 0", "Bo 1", "Cy 1"]);
    assert_eq!(s.history["label"], "Row1: Button onClick");
    s.travel("$goto", "0");
    assert_eq!(s.words(), ["Ana 0", "Bo 0", "Cy 0"]);
    s.travel("$forward", "null");
    assert_eq!(s.words(), ["Ana 0", "Bo 1", "Cy 0"]);
    // A new change from the past drops the future.
    s.event("Button", "Like Ana", "onClick", "null");
    assert_eq!((s.history["at"].clone(), s.history["of"].clone()), (2.into(), 2.into()));
    assert_eq!(s.words(), ["Ana 1", "Bo 1", "Cy 0"]);
}

#[test]
fn typing_is_one_change() {
    let mut s = Screen::start("todo_app.elyx");
    for text in ["\"M\"", "\"Mi\"", "\"Milk\""] {
        s.event("TextField", "", "onChange", text);
    }
    assert_eq!(s.history["of"], 1);
    s.event("Button", "Add", "onClick", "null");
    assert_eq!(s.history["of"], 2);
    s.travel("$back", "null");
    s.travel("$back", "null");
    assert_eq!(s.find("TextField", "")["args"]["value"], "");
}

/// A Form natively: the submit button checks the fields with the form
/// module and shows a message under each one that breaks its rules.
#[test]
fn a_form_checks_its_fields() {
    let mut s = Screen::start("signup.elyx");
    s.event("Button", "Sign up", "onClick", "null");
    let words = s.words();
    assert_eq!(words.iter().filter(|w| *w == "Fill this in.").count(), 5, "{:?}", words);
}
