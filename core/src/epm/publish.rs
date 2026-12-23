use std::fs;
use std::path::Path;

use crate::error;

/// Run `elysium publish`.
/// Reads the package's elysium.json, checks it, and sends it to the EPM
/// registry for review: a pull request that adds only this package. It uses
/// the GitHub CLI's sign-in; `ELYSIUM_SHARE_DRY_RUN=1` says what it would send.
pub fn cmd_publish(path_opt: Option<&Path>) -> error::Result<()> {
    let cwd = std::env::current_dir()
        .map_err(|e| error::CompileError::new(format!("Cannot get current directory: {}", e)))?;

    // Determine the package directory
    let pkg_dir = match path_opt {
        Some(p) => {
            if p.is_absolute() {
                p.to_path_buf()
            } else {
                cwd.join(p)
            }
        }
        None => cwd.clone(),
    };

    if !pkg_dir.exists() {
        return Err(error::CompileError::new(format!(
            "Package directory `{}` does not exist",
            pkg_dir.display()
        )));
    }

    // Read the package manifest
    let manifest_path = pkg_dir.join("elysium.json");
    if !manifest_path.exists() {
        return Err(error::CompileError::new(format!(
            "No elysium.json found in `{}`. Are you in a package directory?",
            pkg_dir.display()
        )));
    }

    let content = fs::read_to_string(&manifest_path)
        .map_err(|e| error::CompileError::new(format!("Cannot read {}: {}", manifest_path.display(), e)))?;
    let manifest: serde_json::Value = serde_json::from_str(&content)
        .map_err(|e| error::CompileError::new(format!("Cannot parse {}: {}", manifest_path.display(), e)))?;

    // Validate required fields
    let name = manifest.get("name")
        .and_then(|v| v.as_str())
        .ok_or_else(|| error::CompileError::new("Package manifest is missing 'name' field"))?;
    let version = manifest.get("version")
        .and_then(|v| v.as_str())
        .ok_or_else(|| error::CompileError::new("Package manifest is missing 'version' field"))?;
    let entry = manifest.get("entry")
        .and_then(|v| v.as_str())
        .ok_or_else(|| error::CompileError::new("Package manifest is missing 'entry' field"))?;

    // Validate entry file exists
    let entry_path = pkg_dir.join(entry);
    if !entry_path.exists() {
        return Err(error::CompileError::new(format!(
            "Entry file `{}` (from 'entry' field) not found in `{}`",
            entry,
            pkg_dir.display()
        )));
    }

    let _ = (version, entry_path);
    // A pull request to the registry with only this package (share.rs).
    match super::share::publish(&pkg_dir) {
        Ok(link) => {
            println!("{}: {}", name, link);
            Ok(())
        }
        Err(why) => Err(error::CompileError::new(format!("couldn't publish {}: {}", name, why))),
    }
}
