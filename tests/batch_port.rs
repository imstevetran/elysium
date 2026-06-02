/// Batch port all React JS source files to Elysium.
/// Run from the workspace root.
use std::path::Path;
use std::fs;

fn main() {
    let src_dir = "/tmp/react-src-tmp/packages/react/src";
    let dst_dir = "packages/react/src";

    let entries = fs::read_dir(src_dir).unwrap();
    let mut count = 0;
    for entry in entries {
        let entry = entry.unwrap();
        let path = entry.path();
        if path.extension().and_then(|e| e.to_str()) != Some("js") {
            continue;
        }
        let stem = path.file_stem().unwrap().to_str().unwrap();
        let source = fs::read_to_string(&path).unwrap();
        let lang = "javascript";
        match elysium_lib::port_source(&source, lang) {
            Ok(result) => {
                let out_path = format!("{}/{}.ely", dst_dir, stem);
                fs::write(&out_path, &result).unwrap();
                count += 1;
                print!(".");
            }
            Err(e) => {
                eprintln!("\nError porting {}: {}", stem, e);
            }
        }
    }
    println!("\nPorted {} files to {}", count, dst_dir);
}
