//! `elysium share <package>`: send a ported package to the Elysium registry
//! for review, as a pull request (`elysium publish` sends one's own the same
//! way). Only the package goes: its Elysium files,
//! its license, and where it was ported from. Nothing else of the project.
//!
//! It uses the GitHub CLI's sign-in (`gh`). Without one, or offline, it says
//! why and nothing else changes. With `ELYSIUM_SHARE_DRY_RUN=1` it prepares
//! nothing: it says what it would send.

use super::add::REGISTRY_REPO;
use std::fs;
use std::path::Path;
use std::process::Command;

fn run(cmd: &mut Command) -> Result<String, String> {
    match cmd.output() {
        Ok(o) if o.status.success() => Ok(String::from_utf8_lossy(&o.stdout).trim().to_string()),
        Ok(o) => Err(String::from_utf8_lossy(&o.stderr).trim().lines().last().unwrap_or("failed").to_string()),
        Err(e) => Err(e.to_string()),
    }
}

/// The registry entry for a package of one's own (`@org/name` in its
/// elysium.json): `"@org/name": {...}`, as the registry's others are.
pub fn own_entry(manifest: &serde_json::Value, owner: &str) -> Result<(String, String), String> {
    let key = manifest["name"].as_str().unwrap_or("");
    let org = key.strip_prefix('@').and_then(|k| k.split_once('/')).map(|(o, _)| o).ok_or_else(|| format!("its name ({}) isn't @org/name", key))?;
    let entry = serde_json::json!({
        "name": key,
        "org": org,
        "owner": owner,
        "collaborators": {},
        "description": manifest["description"],
        "author": manifest["author"],
        "license": manifest["license"],
        "repository": manifest["repository"],
        "versions": [manifest["version"]],
    });
    Ok((key.to_string(), serde_json::to_string_pretty(&entry).unwrap().replace('\n', "\n    ")))
}

/// The registry entry for a port: `"@npm/<name>": {...}`.
pub fn registry_entry(manifest: &serde_json::Value, owner: &str) -> (String, String) {
    let name = manifest["name"].as_str().unwrap_or("");
    let key = format!("@npm/{}", name);
    let from = &manifest["portedFrom"];
    let entry = serde_json::json!({
        "name": key,
        "org": "npm",
        "owner": owner,
        "description": manifest["description"],
        "license": manifest["license"],
        "repository": from["repository"],
        "portedFrom": from,
        "versions": [manifest["version"]],
    });
    (key, serde_json::to_string_pretty(&entry).unwrap().replace('\n', "\n    "))
}

/// Put the entry into registry.json's text (keeping the rest as it is).
pub fn insert_entry(index: &str, key: &str, entry: &str, version: &str) -> Result<String, String> {
    let quoted = format!("\"{}\": {{", key);
    if let Some(at) = index.find(&quoted) {
        // Already there: add the version.
        let rest = &index[at..];
        let v = rest.find("\"versions\": [").ok_or("the registry entry has no versions")?;
        let start = at + v + "\"versions\": [".len();
        let end = start + index[start..].find(']').ok_or("the registry entry's versions don't close")?;
        if index[start..end].contains(&format!("\"{}\"", version)) {
            return Err(format!("{} {} is already in the registry", key, version));
        }
        let sep = if index[start..end].trim().is_empty() { "" } else { ", " };
        return Ok(format!("{}{}{}\"{}\"{}", &index[..end].trim_end(), "", sep, version, &index[end..]));
    }
    let open = index.find("\"packages\": {").ok_or("registry.json has no packages")? + "\"packages\": {".len();
    Ok(format!("{}\n    \"{}\": {},{}", &index[..open], key, entry, &index[open..]))
}

/// Share the port in `dir`; the pull request's link.
pub fn share(dir: &Path) -> Result<String, String> {
    let manifest = manifest(dir)?;
    if manifest["portedFrom"].is_null() {
        return Err("only ported packages are shared this way; publish your own with `elysium publish`".into());
    }
    send(dir, &manifest, false)
}

/// Publish a package of one's own (`@org/name`) in `dir`: a pull request to
/// the registry adding only it. The pull request's link.
pub fn publish(dir: &Path) -> Result<String, String> {
    let manifest = manifest(dir)?;
    if !manifest["portedFrom"].is_null() {
        return Err("it's a port: send it with `elysium share`".into());
    }
    own_entry(&manifest, "")?;
    let entry = manifest["entry"].as_str().ok_or("its elysium.json has no entry")?;
    if !dir.join(entry).is_file() {
        return Err(format!("its entry file ({}) isn't there", entry));
    }
    if manifest["license"].as_str().unwrap_or("").is_empty() {
        return Err("its elysium.json names no license".into());
    }
    send(dir, &manifest, true)
}

fn manifest(dir: &Path) -> Result<serde_json::Value, String> {
    fs::read_to_string(dir.join("elysium.json")).ok().and_then(|t| serde_json::from_str(&t).ok()).ok_or_else(|| "it has no elysium.json".to_string())
}

fn send(dir: &Path, manifest: &serde_json::Value, own: bool) -> Result<String, String> {
    let full = manifest["name"].as_str().ok_or("it has no name")?.to_string();
    // A port is filed under @npm; one's own under its @org.
    let (org, name) = if own { full.trim_start_matches('@').split_once('/').map(|(o, n)| (o.to_string(), n.to_string())).unwrap() } else { ("npm".to_string(), full.clone()) };
    let version = manifest["version"].as_str().ok_or("it has no version")?.to_string();
    let dry = std::env::var("ELYSIUM_SHARE_DRY_RUN").is_ok_and(|v| v == "1");
    let login = if dry {
        String::new()
    } else {
        run(Command::new("gh").args(["api", "user", "--jq", ".login"])).map_err(|_| "no GitHub sign-in: `gh auth login` first".to_string())?
    };
    let (owner, _) = REGISTRY_REPO.split_once('/').unwrap();
    if dry {
        return Ok(format!("(dry run) a pull request to {} would add @{}/{} {}", REGISTRY_REPO, org, name, version));
    }

    let work = std::env::temp_dir().join(format!("ely-share-{}-{}", name, std::process::id()));
    let _ = fs::remove_dir_all(&work);
    run(Command::new("git").args(["clone", "--quiet", "--depth", "1", &format!("https://github.com/{}.git", REGISTRY_REPO)]).arg(&work))
        .map_err(|e| format!("couldn't reach the registry: {}", e))?;
    let branch = format!("{}-{}-{}", if own { org.as_str() } else { "port" }, name, version);
    let git = |args: &[&str]| run(Command::new("git").arg("-C").arg(&work).args(["-c", &format!("user.name={}", login), "-c", &format!("user.email={}@users.noreply.github.com", login)]).args(args));
    git(&["checkout", "--quiet", "-b", &branch])?;

    // The package, as a tarball like the registry's others.
    let packages = work.join("packages").join(format!("@{}", org));
    fs::create_dir_all(&packages).map_err(|e| e.to_string())?;
    let tarball = packages.join(format!("{}-{}.tar.gz", name, version));
    run(Command::new("tar").arg("-czf").arg(&tarball).arg("-C").arg(dir).arg(".")).map_err(|e| format!("couldn't pack it: {}", e))?;
    let index_path = work.join("registry.json");
    let index = fs::read_to_string(&index_path).map_err(|e| e.to_string())?;
    let (key, entry) = if own { own_entry(manifest, &login)? } else { registry_entry(manifest, &login) };
    fs::write(&index_path, insert_entry(&index, &key, &entry, &version)?).map_err(|e| e.to_string())?;
    let from = &manifest["portedFrom"];
    let license = manifest["license"].as_str().unwrap_or("?");
    let title = if own { format!("{} {} ({})", full, version, license) } else { format!("Port of {} {} ({})", from["npm"].as_str().unwrap_or(&name), version, license) };
    git(&["add", "-A"])?;
    git(&["commit", "--quiet", "-m", &title])?;

    // Push the branch: to the registry itself for its owner, else to a fork.
    let target = if login == owner {
        REGISTRY_REPO.to_string()
    } else {
        let _ = run(Command::new("gh").args(["repo", "fork", REGISTRY_REPO, "--clone=false"]));
        format!("{}/{}", login, REGISTRY_REPO.split('/').nth(1).unwrap())
    };
    run(Command::new("git")
        .arg("-C")
        .arg(&work)
        .args(["-c", "credential.helper=", "-c", "credential.helper=!gh auth git-credential", "push", "--quiet"])
        .arg(format!("https://github.com/{}.git", target))
        .arg(&branch))
    .map_err(|e| format!("couldn't push: {}", e))?;
    let body = if own {
        format!(
            "`{}` {}, published with `elysium publish`: {}\n\nOnly the package is here: its Elysium files and its license.",
            full,
            version,
            manifest["description"].as_str().unwrap_or("")
        )
    } else {
        format!(
            "A port made by `elysium add`, from the npm package `{}` {} ({}).\n\nOnly the ported package is here: its Elysium files, its license, and where it came from. Its own tests were ported with it.",
            from["npm"].as_str().unwrap_or(&name),
            version,
            from["repository"].as_str().unwrap_or("")
        )
    };
    let link = run(Command::new("gh").args(["pr", "create", "--repo", REGISTRY_REPO, "--base", "main", "--head", &format!("{}:{}", login, branch), "--title", &title, "--body", &body]))
        .map_err(|e| format!("couldn't open the pull request: {}", e))?;
    let _ = fs::remove_dir_all(&work);
    Ok(link)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn entries_go_into_the_index() {
        let index = "{\n  \"orgs\": {},\n  \"packages\": {\n    \"@elysium/ble\": {\n      \"versions\": [\n        \"0.1.0\"\n      ]\n    }\n  }\n}\n";
        let m = serde_json::json!({"name": "ms", "version": "2.1.3", "license": "MIT", "description": "", "portedFrom": {"npm": "ms", "version": "2.1.3", "repository": ""}});
        let (key, entry) = registry_entry(&m, "someone");
        let once = insert_entry(index, &key, &entry, "2.1.3").unwrap();
        let json: serde_json::Value = serde_json::from_str(&once).unwrap();
        assert_eq!(json["packages"]["@npm/ms"]["versions"][0], "2.1.3");
        assert_eq!(json["packages"]["@elysium/ble"]["versions"][0], "0.1.0");
        assert!(insert_entry(&once, &key, &entry, "2.1.3").is_err());
        let twice = insert_entry(&once, &key, &entry, "3.0.0").unwrap();
        let json: serde_json::Value = serde_json::from_str(&twice).unwrap();
        assert_eq!(json["packages"]["@npm/ms"]["versions"][1], "3.0.0");
        // A package of one's own goes under its @org.
        let own = serde_json::json!({"name": "@elysium/bme280", "version": "0.1.0", "license": "MIT", "description": "a sensor", "author": "Elysium Team", "repository": ""});
        let (key, entry) = own_entry(&own, "someone").unwrap();
        let json: serde_json::Value = serde_json::from_str(&insert_entry(index, &key, &entry, "0.1.0").unwrap()).unwrap();
        assert_eq!(json["packages"]["@elysium/bme280"]["org"], "elysium");
        assert!(own_entry(&serde_json::json!({"name": "plain"}), "x").is_err());
    }
}
