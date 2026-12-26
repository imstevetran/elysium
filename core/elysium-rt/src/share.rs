//! Giving the user a file, and the clipboard, on every target:
//! `share.file(name, bytes)` and `clipboard.copy` / `clipboard.copyPicture`.
//!
//! On a computer a saved file goes in the Downloads folder (its path is the
//! answer) and the clipboard is the system's own, through the command each
//! system has for it. Under a phone's native UI (SwiftUI, Compose) the host
//! does both: the runtime asks it in the screen's answer (`"effects"`), and
//! it shows the share sheet or fills the phone's clipboard. On a page
//! (WebGPU) the browser does: a download, and its clipboard.

use crate::value::*;
use std::cell::{Cell, RefCell};

thread_local! {
    /// Whether a native UI host (SwiftUI, Compose) runs this program.
    static HOST: Cell<bool> = const { Cell::new(false) };
    /// What the host is asked to do after this event, as JSON objects.
    static EFFECTS: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
}

/// A native UI host runs the program: files and the clipboard go to it.
pub(crate) fn set_host() {
    HOST.with(|h| h.set(true));
}

/// What the host is asked to do, for the screen's answer (none left after).
pub(crate) fn take_effects() -> Vec<String> {
    EFFECTS.with(|e| std::mem::take(&mut *e.borrow_mut()))
}

fn ask_host(effect: String) {
    EFFECTS.with(|e| e.borrow_mut().push(effect));
}

/// Numbers from 0 to 255 as bytes (a number past that keeps its lowest 8 bits).
pub(crate) fn bytes_of(v: &V) -> Vec<u8> {
    match v {
        V::List(l) => l
            .borrow()
            .iter()
            .map(|v| match v {
                V::Int(i) => *i as u8,
                V::Float(f) => *f as i64 as u8,
                _ => 0,
            })
            .collect(),
        _ => Vec::new(),
    }
}

fn base64(b: &[u8]) -> String {
    const A: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(b.len().div_ceil(3) * 4);
    for c in b.chunks(3) {
        let n = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
        for i in 0..4 {
            out.push(if i <= c.len() { A[(n >> (18 - 6 * i) & 63) as usize] as char } else { '=' });
        }
    }
    out
}

/// A file name with no folders in it (a name with none is "file").
fn plain_name(name: &str) -> String {
    let n = name.rsplit(['/', '\\']).next().unwrap_or("").trim().trim_start_matches('.');
    if n.is_empty() { "file".into() } else { n.to_string() }
}

/// `share.file(name, bytes)`: the path it was saved at on a computer; nil
/// where the browser or the phone takes it from there.
pub(crate) fn file(name: &str, a: &[V]) -> Option<R> {
    if name != "file" {
        return None;
    }
    Some(save_as(a))
}

fn save_as(a: &[V]) -> R {
    let name = plain_name(&a.first().map(show).unwrap_or_default());
    let bytes = bytes_of(a.get(1).unwrap_or(&V::Nil));
    if HOST.with(|h| h.get()) {
        ask_host(format!("{{\"share\":{},\"bytes\":\"{}\"}}", json_quote(&name), base64(&bytes)));
        return Ok(V::Nil);
    }
    #[cfg(all(target_arch = "wasm32", feature = "webgpu"))]
    {
        page("name, b64", "const bin = atob(b64), bytes = new Uint8Array(bin.length); for (let i = 0; i < bin.length; i++) bytes[i] = bin.charCodeAt(i); const a = document.createElement('a'); a.href = URL.createObjectURL(new Blob([bytes])); a.download = name; document.body.append(a); a.click(); a.remove(); setTimeout(() => URL.revokeObjectURL(a.href), 10000);", &[&name, &base64(&bytes)]);
        Ok(V::Nil)
    }
    #[cfg(not(all(target_arch = "wasm32", feature = "webgpu")))]
    {
        let home = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE")).map(std::path::PathBuf::from);
        let dir = home.map(|h| h.join("Downloads")).filter(|d| d.is_dir()).unwrap_or_else(|| ".".into());
        // A name that's taken gets a number: "house (2).png".
        let (stem, ext) = match name.rsplit_once('.') {
            Some((s, e)) if !s.is_empty() => (s.to_string(), format!(".{}", e)),
            _ => (name.clone(), String::new()),
        };
        let mut path = dir.join(&name);
        let mut n = 2;
        while path.exists() {
            path = dir.join(format!("{} ({}){}", stem, n, ext));
            n += 1;
        }
        Ok(match std::fs::write(&path, bytes) {
            Ok(()) => V::Str(path.to_string_lossy().into_owned().into()),
            Err(_) => V::Nil,
        })
    }
}

/// `clipboard.copy(text)` and `clipboard.copyPicture(png)`: whether it was
/// copied (a page or a phone is asked, and says yes).
pub(crate) fn clipboard(name: &str, a: &[V]) -> Option<R> {
    let picture = match name {
        "copy" => false,
        "copyPicture" => true,
        _ => return None,
    };
    let (text, png) = if picture { (String::new(), bytes_of(a.first().unwrap_or(&V::Nil))) } else { (a.first().map(show).unwrap_or_default(), Vec::new()) };
    if HOST.with(|h| h.get()) {
        ask_host(if picture { format!("{{\"copyPicture\":\"{}\"}}", base64(&png)) } else { format!("{{\"copy\":{}}}", json_quote(&text)) });
        return Some(Ok(V::Bool(true)));
    }
    #[cfg(all(target_arch = "wasm32", feature = "webgpu"))]
    {
        if picture {
            page("b64", "const bin = atob(b64), bytes = new Uint8Array(bin.length); for (let i = 0; i < bin.length; i++) bytes[i] = bin.charCodeAt(i); navigator.clipboard.write([new ClipboardItem({'image/png': new Blob([bytes], {type: 'image/png'})})]).catch((e) => console.warn('the picture could not be copied: ' + e));", &[&base64(&png)]);
        } else {
            page("text", "navigator.clipboard.writeText(text).catch((e) => console.warn('the text could not be copied: ' + e));", &[&text]);
        }
        Some(Ok(V::Bool(true)))
    }
    #[cfg(not(all(target_arch = "wasm32", feature = "webgpu")))]
    Some(Ok(V::Bool(if picture { copy_picture(&png) } else { copy_text(&text) })))
}

/// Run a little of the page's own code with these texts.
#[cfg(all(target_arch = "wasm32", feature = "webgpu"))]
fn page(params: &str, body: &str, args: &[&str]) {
    let f = js_sys::Function::new_with_args(params, body);
    let a = js_sys::Array::new();
    for x in args {
        a.push(&wasm_bindgen::JsValue::from_str(x));
    }
    let _ = f.apply(&wasm_bindgen::JsValue::NULL, &a);
}

/// The clipboard's text (for a paste into a game menu's TextField), from
/// the system's own tool; nil when there's none or no tool.
#[cfg(not(all(target_arch = "wasm32", feature = "webgpu")))]
pub(crate) fn paste_text() -> Option<String> {
    use std::process::{Command, Stdio};
    let run = |cmd: &str, args: &[&str]| Command::new(cmd).args(args).stdin(Stdio::null()).stderr(Stdio::null()).output().ok().filter(|o| o.status.success()).map(|o| String::from_utf8_lossy(&o.stdout).to_string());
    if cfg!(target_os = "macos") {
        run("pbpaste", &[])
    } else if cfg!(windows) {
        // (Get-Clipboard ends what it prints with a line break of its own.)
        run("powershell", &["-NoProfile", "-Command", "[Console]::OutputEncoding = [Text.Encoding]::UTF8; Get-Clipboard -Raw"]).map(|t| t.strip_suffix("\r\n").map(str::to_string).unwrap_or(t))
    } else {
        run("wl-paste", &["-n"]).or_else(|| run("xclip", &["-selection", "clipboard", "-o"])).or_else(|| run("xsel", &["--clipboard", "--output"]))
    }
}

/// Pasted text in a TextField: one line (line breaks and tabs become spaces).
pub(crate) fn one_line(t: &str) -> String {
    t.replace("\r\n", " ").chars().map(|c| if matches!(c, '\r' | '\n' | '\t') { ' ' } else { c }).filter(|c| !c.is_control()).collect()
}

/// Run a command with `input` on its standard input; whether it worked.
#[cfg(not(all(target_arch = "wasm32", feature = "webgpu")))]
fn pipe(cmd: &str, args: &[&str], input: &[u8]) -> bool {
    use std::io::Write;
    use std::process::{Command, Stdio};
    let Ok(mut child) = Command::new(cmd).args(args).stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::null()).spawn() else { return false };
    if let Some(mut stdin) = child.stdin.take() {
        if stdin.write_all(input).is_err() {
            return false;
        }
    }
    child.wait().map(|s| s.success()).unwrap_or(false)
}

#[cfg(not(all(target_arch = "wasm32", feature = "webgpu")))]
fn copy_text(text: &str) -> bool {
    if cfg!(target_os = "macos") {
        pipe("pbcopy", &[], text.as_bytes())
    } else if cfg!(windows) {
        // Set-Clipboard reads the text as Unicode (clip.exe takes the code page).
        pipe("powershell", &["-NoProfile", "-Command", "$input | Out-String -Stream | Set-Clipboard"], text.as_bytes())
    } else {
        pipe("wl-copy", &[], text.as_bytes()) || pipe("xclip", &["-selection", "clipboard"], text.as_bytes()) || pipe("xsel", &["--clipboard", "--input"], text.as_bytes())
    }
}

#[cfg(not(all(target_arch = "wasm32", feature = "webgpu")))]
fn copy_picture(png: &[u8]) -> bool {
    if png.len() < 8 || &png[..8] != b"\x89PNG\r\n\x1a\n" {
        return false;
    }
    if cfg!(target_os = "macos") || cfg!(windows) {
        // The picture goes through a file the system's tool reads.
        let path = std::env::temp_dir().join(format!("elysium-copy-{}.png", std::process::id()));
        if std::fs::write(&path, png).is_err() {
            return false;
        }
        let p = path.to_string_lossy().replace('\'', "''");
        let ok = if cfg!(target_os = "macos") {
            let script = format!("set the clipboard to (read (POSIX file \"{}\") as «class PNGf»)", p.replace('"', "\\\""));
            std::process::Command::new("osascript").args(["-e", &script]).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).status().map(|s| s.success()).unwrap_or(false)
        } else {
            let script = format!("Add-Type -AssemblyName System.Windows.Forms, System.Drawing; [System.Windows.Forms.Clipboard]::SetImage([System.Drawing.Image]::FromFile('{}'))", p);
            std::process::Command::new("powershell").args(["-NoProfile", "-STA", "-Command", &script]).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).status().map(|s| s.success()).unwrap_or(false)
        };
        let _ = std::fs::remove_file(&path);
        ok
    } else {
        pipe("wl-copy", &["--type", "image/png"], png) || pipe("xclip", &["-selection", "clipboard", "-t", "image/png"], png)
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn base64_pads_as_the_standard_does() {
        assert_eq!(super::base64(b"PNG"), "UE5H");
        assert_eq!(super::base64(b"PN"), "UE4=");
        assert_eq!(super::base64(b"P"), "UA==");
        assert_eq!(super::plain_name("../x/house.png"), "house.png");
        assert_eq!(super::plain_name(""), "file");
    }

    #[test]
    fn a_paste_is_one_line() {
        assert_eq!(super::one_line("Lee\r\nSmith\tJr\n"), "Lee Smith Jr ");
        assert_eq!(super::one_line("a\u{7}b\u{1b}"), "ab");
        assert_eq!(super::one_line("日本"), "日本");
    }
}
