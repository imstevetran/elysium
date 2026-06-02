use elysium_lib::port_source;
use std::fs;
use std::path::Path;
use std::process::Command;

/// Port a single JS file to .ely, write it, and ely-check it.
/// Returns (pass: bool, error: Option<String>).
fn port_and_check(src: &str, dst: &str, lang: &str) -> (bool, Option<String>) {
    let source = match fs::read_to_string(src) {
        Ok(s) => s,
        Err(e) => return (false, Some(format!("read error: {}", e))),
    };
    let result = match port_source(&source, lang) {
        Ok(r) => r,
        Err(e) => return (false, Some(format!("port error: {}", e))),
    };
    if let Some(parent) = Path::new(dst).parent() {
        let _ = fs::create_dir_all(parent);
    }
    fs::write(dst, &result).unwrap();

    let ch = Command::new("target/debug/elysium")
        .arg("check")
        .arg(dst)
        .output()
        .unwrap();
    if ch.status.success() {
        (true, None)
    } else {
        let stderr = String::from_utf8_lossy(&ch.stderr);
        let first_err = stderr.lines()
            .find(|l| l.contains("Error:"))
            .unwrap_or("(no Error line)");
        (false, Some(first_err.trim().chars().take(100).collect()))
    }
}

fn main() {
    let workspace = std::env::current_dir().expect("cannot get cwd");
    println!("Workspace: {:?}", workspace);

    let src_root = "/tmp/react-src-tmp";

    // Collect all JS source files (non-test, non-node_modules)
    let entries = [
        ("packages/react/src", format!("{}/packages/react/src", src_root)),
        ("packages/react/src/jsx", format!("{}/packages/react/src/jsx", src_root)),
        ("packages/react/shared", format!("{}/packages/shared", src_root)),
        ("packages/react", format!("{}/packages/react", src_root)),
    ];

    let mut pass = Vec::new();
    let mut fail = Vec::new();

    for (rel_dst, abs_src) in &entries {
        let src_dir = Path::new(abs_src);
        if !src_dir.is_dir() {
            continue;
        }
        let dst_dir = workspace.join(rel_dst);
        for entry in fs::read_dir(src_dir).unwrap() {
            let entry = entry.unwrap();
            let path = entry.path();
            if path.extension().and_then(|e| e.to_str()) != Some("js") {
                continue;
            }
            // Skip test files and config files
            let fname = path.file_name().unwrap().to_str().unwrap();
            if fname.starts_with('.') || path.to_string_lossy().contains("__tests__") || path.to_string_lossy().contains("node_modules") {
                continue;
            }
            // Skip top-level package files that are not simple stdout targets
            let stem = path.file_stem().unwrap().to_str().unwrap().to_string();
            let dst_path = dst_dir.join(format!("{}.ely", stem));
            let src_str = path.to_string_lossy().to_string();
            let dst_str = dst_path.to_string_lossy().to_string();

            let lang = if src_str.ends_with(".ts") || src_str.ends_with(".tsx") {
                "typescript"
            } else {
                "javascript"
            };

            let (ok, err) = port_and_check(&src_str, &dst_str, lang);
            if ok {
                pass.push(format!("{}/{}", rel_dst, stem));
            } else {
                fail.push((format!("{}/{}", rel_dst, stem), err.unwrap_or_default()));
            }
        }
    }

    println!("\nResults: {}/{} passing, {} failing", pass.len(), pass.len() + fail.len(), fail.len());
    if !fail.is_empty() {
        println!("\nFAILURES:");
        for (name, err) in &fail {
            println!("  {}: {}", name, err);
        }
    }
    if !pass.is_empty() {
        println!("\nPASSES ({}):", pass.len());
        for f in &pass {
            println!("  {}", f);
        }
    }
}
