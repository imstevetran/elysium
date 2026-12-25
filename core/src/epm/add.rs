//! `elysium add <package>`: get a library into the project, whatever it
//! takes, without stopping to ask. Made for coding agents in the middle of
//! a task: when Elysium has no package for something, this brings one.
//!
//! 1. Already in `elysium_modules/`? Nothing to do.
//! 2. In the Elysium registry? It's unpacked from there.
//! 3. Otherwise the npm package of that name is fetched, its license is
//!    read, and, when the license lets anyone change and share the code (any
//!    open-source license), it is ported to Elysium with `elysium port`,
//!    its license kept beside it, and its own tests run on the port.
//! 4. The port is shared for review: a pull request that adds only the
//!    ported package to the Elysium registry, so the next project gets it
//!    ready-made. `--private` or `"share": false` in elysium.json keeps it
//!    in the project. When sharing can't happen now (no GitHub sign-in, no
//!    network), the port still works and `elysium share <name>` sends it
//!    later.
//!
//! Only a package without a license, or with one that forbids changing it,
//! is refused: porting it isn't allowed, and the message says so.

use crate::error::{CompileError, Result};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

/// The registry the ports are shared with.
pub const REGISTRY_REPO: &str = "imstevetran/epm-registry";

/// What a license lets us do with the package.
#[derive(Debug, PartialEq)]
pub enum LicenseUse {
    /// Port it, keep the license and copyright notice with the port.
    Permissive,
    /// Port it; the port stays under this license, and so must what
    /// includes it (a note says what that means).
    Copyleft(&'static str),
    /// Porting it isn't allowed.
    Refused(String),
}

/// Read an npm `license` field (an SPDX expression).
pub fn license_use(license: &str) -> LicenseUse {
    let l = license.trim();
    if l.is_empty() || l.eq_ignore_ascii_case("UNLICENSED") || l.to_ascii_uppercase().starts_with("SEE LICENSE IN") {
        return LicenseUse::Refused(match l {
            "" => "it has no license, so nobody may change or share its code".to_string(),
            "UNLICENSED" | "unlicensed" => "its license is UNLICENSED: the author keeps all rights".to_string(),
            _ => format!("its license is its own ({}), not one that lets anyone port it", l),
        });
    }
    // `A OR B`: the most permissive choice we can take.
    let choices: Vec<&str> = l.trim_matches(|c| c == '(' || c == ')').split(" OR ").map(str::trim).collect();
    let mut best = None;
    for c in &choices {
        let u = one_license(c);
        best = match (best, u) {
            (None, u) => Some(u),
            (Some(LicenseUse::Permissive), _) | (_, LicenseUse::Permissive) => Some(LicenseUse::Permissive),
            (Some(LicenseUse::Copyleft(a)), _) => Some(LicenseUse::Copyleft(a)),
            (Some(LicenseUse::Refused(_)), u) => Some(u),
        };
    }
    best.unwrap_or_else(|| LicenseUse::Refused(format!("its license ({}) couldn't be read", l)))
}

fn one_license(id: &str) -> LicenseUse {
    // `X AND Y` keeps both: the stricter decides.
    if id.contains(" AND ") {
        let parts: Vec<LicenseUse> = id.split(" AND ").map(|p| one_license(p.trim().trim_matches(|c| c == '(' || c == ')'))).collect();
        if let Some(r) = parts.iter().find(|u| matches!(u, LicenseUse::Refused(_))) {
            return LicenseUse::Refused(match r {
                LicenseUse::Refused(s) => s.clone(),
                _ => unreachable!(),
            });
        }
        return parts.into_iter().find(|u| matches!(u, LicenseUse::Copyleft(_))).unwrap_or(LicenseUse::Permissive);
    }
    let id = id.split(" WITH ").next().unwrap_or(id).trim();
    let up = id.to_ascii_uppercase();
    const PERMISSIVE: &[&str] = &[
        "MIT", "MIT-0", "ISC", "0BSD", "BSD-2-CLAUSE", "BSD-3-CLAUSE", "BSD-3-CLAUSE-CLEAR", "APACHE-2.0", "UNLICENSE", "CC0-1.0",
        "ZLIB", "BSL-1.0", "PYTHON-2.0", "BLUEOAK-1.0.0", "WTFPL", "X11", "ARTISTIC-2.0", "CC-BY-3.0", "CC-BY-4.0", "PSF-2.0",
        "POSTGRESQL", "NCSA", "UPL-1.0", "AFL-3.0",
    ];
    if PERMISSIVE.contains(&up.as_str()) {
        return LicenseUse::Permissive;
    }
    let copyleft: &[(&str, &'static str)] = &[
        ("MPL-2.0", "MPL-2.0: the ported files stay under the MPL and their source must be offered; the rest of your app can use any license"),
        ("EPL-2.0", "EPL-2.0: the ported files stay under the EPL and their source must be offered"),
        ("LGPL", "LGPL: the port stays under the LGPL; an app that ships it must let users replace or rebuild that part"),
        ("AGPL", "AGPL: an app that includes it, even one used only over a network, must be shared under the AGPL"),
        ("GPL", "GPL: an app that includes it must be shared under the GPL too"),
        ("EUPL", "EUPL: an app that includes it must be shared under the EUPL or a compatible license"),
        ("CC-BY-SA", "CC-BY-SA: changes must be shared under the same license"),
    ];
    for (prefix, note) in copyleft {
        if up.starts_with(prefix) {
            return LicenseUse::Copyleft(note);
        }
    }
    LicenseUse::Refused(format!("its license ({}) isn't a known open-source license, so porting it may not be allowed", id))
}

/// `name`, `name@1.2.3`, `@scope/name@^1` → (name, version spec).
fn split_spec(spec: &str) -> (String, Option<String>) {
    let at = if let Some(rest) = spec.strip_prefix('@') { rest.find('@').map(|i| i + 1) } else { spec.find('@') };
    match at {
        Some(i) => (spec[..i].to_string(), Some(spec[i + 1..].to_string())),
        None => (spec.to_string(), None),
    }
}

/// The folder a package lives in under elysium_modules (and what `#/` names).
fn module_name(npm: &str) -> String {
    npm.rsplit('/').next().unwrap_or(npm).to_string()
}

fn project_root(from: &Path) -> PathBuf {
    let mut d = from.to_path_buf();
    loop {
        if d.join("elysium.json").exists() {
            return d;
        }
        if !d.pop() {
            return from.to_path_buf();
        }
    }
}

fn run(cmd: &mut Command) -> std::result::Result<String, String> {
    match cmd.output() {
        Ok(o) if o.status.success() => Ok(String::from_utf8_lossy(&o.stdout).to_string()),
        Ok(o) => Err(String::from_utf8_lossy(&o.stderr).trim().to_string()),
        Err(e) => Err(e.to_string()),
    }
}

/// Fetch the npm package into `dir` (its files at `dir/package`).
fn fetch_npm(name: &str, version: Option<&str>, dir: &Path) -> Result<PathBuf> {
    fs::create_dir_all(dir).map_err(|e| CompileError::new(format!("couldn't create {}: {}", dir.display(), e)))?;
    let spec = match version {
        Some(v) => format!("{}@{}", name, v),
        None => name.to_string(),
    };
    // npm when it's there; else the registry's JSON and the tarball, with curl.
    let tarball = match run(Command::new("npm").args(["pack", &spec, "--silent", "--pack-destination"]).arg(dir)) {
        Ok(out) => dir.join(out.lines().last().unwrap_or("").trim()),
        Err(_) => {
            let meta = run(Command::new("curl").args(["-fsSL", &format!("https://registry.npmjs.org/{}/{}", name.replace('/', "%2F"), version.unwrap_or("latest"))]))
                .map_err(|e| CompileError::new(format!("couldn't find `{}` on npm: {}", spec, e)))?;
            let json: serde_json::Value = serde_json::from_str(&meta).map_err(|_| CompileError::new(format!("npm has no `{}`", spec)))?;
            let url = json["dist"]["tarball"].as_str().ok_or_else(|| CompileError::new(format!("npm has no `{}`", spec)))?;
            let file = dir.join("package.tgz");
            run(Command::new("curl").args(["-fsSL", "-o"]).arg(&file).arg(url)).map_err(|e| CompileError::new(format!("couldn't download {}: {}", url, e)))?;
            file
        }
    };
    if !tarball.is_file() {
        return Err(CompileError::new(format!("npm has no `{}`", spec)));
    }
    run(Command::new("tar").arg("-xzf").arg(&tarball).arg("-C").arg(dir)).map_err(|e| CompileError::new(format!("couldn't unpack {}: {}", tarball.display(), e)))?;
    Ok(dir.join("package"))
}

/// A package's npm dependencies, fetched into its `node_modules` (and
/// theirs, a few levels down), so the porter finds what it `require`s and
/// ports it alongside. Each one's license is checked like the package's:
/// the dependencies it may port, with their names and licenses.
fn fetch_dependencies(pkg: &Path, work: &Path, depth: usize, fetched: &mut Vec<(String, String, PathBuf)>) -> Result<()> {
    if depth == 0 || fetched.len() >= 30 {
        return Ok(());
    }
    let manifest: serde_json::Value = fs::read_to_string(pkg.join("package.json")).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default();
    let Some(deps) = manifest["dependencies"].as_object() else { return Ok(()) };
    for (name, range) in deps {
        let target = pkg.join("node_modules").join(name);
        if target.join("package.json").is_file() || fetched.iter().any(|(n, _, _)| n == name) {
            continue;
        }
        let into = work.join(format!("dep-{}", fetched.len()));
        let range = range.as_str().unwrap_or("latest");
        // npm takes a range (`^6.0.1`); the registry's JSON only an exact version.
        let exact = range.chars().all(|c| c.is_ascii_digit() || c == '.');
        let got = match run(Command::new("npm").arg("--version")) {
            Ok(_) => fetch_npm(name, Some(range), &into),
            Err(_) => fetch_npm(name, if exact { Some(range) } else { None }, &into),
        };
        let Ok(dir) = got else { continue };
        let dep: serde_json::Value = fs::read_to_string(dir.join("package.json")).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default();
        let license = match &dep["license"] {
            serde_json::Value::String(s) => s.clone(),
            v => v["type"].as_str().unwrap_or("").to_string(),
        };
        if let LicenseUse::Refused(why) = license_use(&license) {
            return Err(CompileError::new(format!("`{}` needs `{}`, which can't be ported: {}", manifest["name"].as_str().unwrap_or("it"), name, why)));
        }
        if let Some(parent) = target.parent() {
            let _ = fs::create_dir_all(parent);
        }
        if fs::rename(&dir, &target).is_err() {
            continue;
        }
        fetched.push((name.clone(), license, target.clone()));
        fetch_dependencies(&target, work, depth - 1, fetched)?;
    }
    Ok(())
}

/// `owner/repo` of a GitHub repository URL as package.json gives it.
fn github_repo(manifest: &serde_json::Value) -> Option<(String, String, String)> {
    let (url, directory) = match &manifest["repository"] {
        serde_json::Value::String(s) => (s.clone(), String::new()),
        v => (v["url"].as_str()?.to_string(), v["directory"].as_str().unwrap_or("").to_string()),
    };
    let path = if let Some(rest) = url.strip_prefix("github:") {
        rest.to_string()
    } else if let Some(i) = url.find("github.com") {
        url[i + "github.com".len()..].trim_start_matches([':', '/']).to_string()
    } else if !url.contains(':') && url.matches('/').count() == 1 {
        url.clone()
    } else {
        return None;
    };
    let path = path.trim_end_matches('/').trim_end_matches(".git");
    let mut parts = path.split('/');
    let (owner, repo) = (parts.next()?, parts.next()?);
    let ok = |s: &str| !s.is_empty() && s.chars().all(|c| c.is_ascii_alphanumeric() || "-_.".contains(c));
    (ok(owner) && ok(repo)).then(|| (owner.to_string(), repo.to_string(), directory))
}

/// Copy the tests of the package's repository, at this version's tag, into
/// the unpacked package. Says where they came from, or None.
fn repo_tests(pkg: &Path, manifest: &serde_json::Value, work: &Path) -> Option<String> {
    let (owner, repo, directory) = github_repo(manifest)?;
    let version = manifest["version"].as_str()?;
    let name = manifest["name"].as_str().unwrap_or("");
    let file = work.join("repo.tgz");
    let tag = [format!("v{}", version), version.to_string(), format!("{}@{}", name, version)].into_iter().find(|tag| {
        let url = format!("https://codeload.github.com/{}/{}/tar.gz/refs/tags/{}", owner, repo, tag);
        run(Command::new("curl").args(["-fsSL", "--max-time", "60", "-o"]).arg(&file).arg(&url)).is_ok()
    })?;
    let unpacked = work.join("repo");
    fs::create_dir_all(&unpacked).ok()?;
    run(Command::new("tar").arg("-xzf").arg(&file).arg("-C").arg(&unpacked)).ok()?;
    let top = fs::read_dir(&unpacked).ok()?.flatten().find(|e| e.path().is_dir())?.path();
    let source = if directory.is_empty() { top } else { top.join(&directory) };
    let mut copied = false;
    for folder in ["test", "tests", "__tests__"] {
        let from = source.join(folder);
        if from.is_dir() && !pkg.join(folder).exists() {
            copied |= run(Command::new("cp").arg("-R").arg(&from).arg(pkg.join(folder))).is_ok();
        }
    }
    for e in fs::read_dir(&source).ok()?.flatten() {
        let n = e.file_name().to_string_lossy().to_string();
        let test = matches!(n.as_str(), "test.js" | "tests.js" | "test.mjs") || ((n.contains(".test.") || n.contains(".spec.")) && (n.ends_with(".js") || n.ends_with(".mjs")));
        if test && e.path().is_file() && !pkg.join(&n).exists() {
            copied |= fs::copy(e.path(), pkg.join(&n)).is_ok();
        }
    }
    copied.then(|| format!("github.com/{}/{} at {}", owner, repo, tag))
}

/// Options for `add`.
#[derive(Default)]
pub struct AddOptions {
    /// Keep the port in the project: don't share it.
    pub private: bool,
    /// Port again even if it's there.
    pub force: bool,
}

/// `elysium add <spec>` from the folder `from`.
pub fn add(spec: &str, from: &Path, opts: &AddOptions) -> Result<()> {
    // A Python package: `pypi:name`, or a folder with pyproject.toml or setup.py.
    if let Some(name) = spec.strip_prefix("pypi:") {
        return add_python(name, None, from, opts);
    }
    {
        let dir = Path::new(spec);
        let dir = if dir.is_relative() { from.join(dir) } else { dir.to_path_buf() };
        if !dir.join("package.json").is_file() && ["pyproject.toml", "setup.py", "setup.cfg"].iter().any(|f| dir.join(f).is_file()) {
            return add_python(spec, Some(dir), from, opts);
        }
    }
    // A package folder on this computer (vendored, or downloaded already).
    let local = Path::new(spec);
    let local = if local.is_relative() { from.join(local) } else { local.to_path_buf() };
    let local = local.join("package.json").is_file().then_some(local);
    let spec = match &local {
        Some(dir) => fs::read_to_string(dir.join("package.json"))
            .ok()
            .and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok())
            .and_then(|m| m["name"].as_str().map(str::to_string))
            .unwrap_or_else(|| spec.to_string()),
        None => spec.to_string(),
    };
    let (npm, version) = split_spec(&spec);
    let root = project_root(from);
    let module = module_name(&npm);
    let dest = root.join("elysium_modules").join(&module);
    if dest.join("elysium.json").exists() && !opts.force {
        println!("`{}` is already in the project: import \"#/{}\" as {}", module, module, ident(&module));
        return Ok(());
    }

    // The Elysium registry first: a package someone already made or ported.
    let registry = if local.is_none() { from_registry(&npm, &dest)? } else { None };
    if let Some(from_registry) = registry {
        record_dependency(&root, &module, &from_registry)?;
        println!("Added `{}` {} from the Elysium registry. Use it with:\n  import \"#/{}\" as {}", module, from_registry, module, ident(&module));
        return Ok(());
    }

    // Otherwise port the npm package.
    let work = std::env::temp_dir().join(format!("ely-add-{}-{}", module, std::process::id()));
    let _ = fs::remove_dir_all(&work);
    let pkg = match &local {
        Some(dir) => dir.clone(),
        None => fetch_npm(&npm, version.as_deref(), &work)?,
    };
    let manifest: serde_json::Value = fs::read_to_string(pkg.join("package.json"))
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok())
        .ok_or_else(|| CompileError::new(format!("`{}` has no readable package.json", npm)))?;
    // npm packages often leave their tests out: they come from the
    // package's repository, at the tag of this version, when it has one.
    let tests_from = match local.is_none() && crate::epm::port_exact::test_files(&pkg, &manifest).is_empty() {
        true => repo_tests(&pkg, &manifest, &work),
        false => None,
    };
    let license = match &manifest["license"] {
        serde_json::Value::String(s) => s.clone(),
        serde_json::Value::Object(o) => o.get("type").and_then(|t| t.as_str()).unwrap_or("").to_string(),
        _ => manifest["licenses"][0]["type"].as_str().unwrap_or("").to_string(),
    };
    let version = manifest["version"].as_str().unwrap_or("0.0.0").to_string();
    let note = match license_use(&license) {
        LicenseUse::Refused(why) => {
            let _ = fs::remove_dir_all(&work);
            return Err(CompileError::new(format!(
                "`{}` can't be ported: {}. Look for another package that does the same and has an open-source license (MIT, BSD, Apache, ISC…), and `elysium add` that one.",
                npm, why
            )));
        }
        LicenseUse::Copyleft(note) => Some(note),
        LicenseUse::Permissive => None,
    };

    // What it `require`s from npm, ported along with it (not for a folder
    // on this computer: its own node_modules are what it has).
    let mut deps = Vec::new();
    if local.is_none() {
        fetch_dependencies(&pkg, &work, 3, &mut deps)?;
    }
    if dest.exists() {
        let _ = fs::remove_dir_all(&dest);
    }
    let files = crate::epm::port_exact::port_package(&pkg, &dest)?;
    // Each dependency's license goes with the port too.
    for (name, _, dir) in &deps {
        for e in fs::read_dir(dir).map(|d| d.flatten().collect::<Vec<_>>()).unwrap_or_default() {
            let n = e.file_name().to_string_lossy().to_ascii_uppercase();
            if n.starts_with("LICENSE") || n.starts_with("LICENCE") || n.starts_with("NOTICE") {
                let _ = fs::copy(e.path(), dest.join(format!("{}-{}", e.file_name().to_string_lossy(), name.replace('/', "-"))));
            }
        }
    }
    // The package's own file (`stripAnsi.ely`), not a dependency's beside it.
    let sources: Vec<String> = files
        .iter()
        .filter_map(|f| f.file_name().map(|n| n.to_string_lossy().to_string()))
        .filter(|n| !n.ends_with("_test.ely") && (n.ends_with(".ely") || n.ends_with(".elyx")))
        .collect();
    let own = ident(&module);
    let entry = sources
        .iter()
        .find(|n| n.trim_end_matches(".elyx").trim_end_matches(".ely") == own)
        .or_else(|| sources.first())
        .cloned()
        .unwrap_or_else(|| "main.ely".to_string());
    // The license and notices go with the port.
    for e in fs::read_dir(&pkg).map(|d| d.flatten().collect::<Vec<_>>()).unwrap_or_default() {
        let n = e.file_name().to_string_lossy().to_ascii_uppercase();
        if n.starts_with("LICENSE") || n.starts_with("LICENCE") || n.starts_with("COPYING") || n.starts_with("NOTICE") {
            let _ = fs::copy(e.path(), dest.join(e.file_name()));
        }
    }
    let repository = match &manifest["repository"] {
        serde_json::Value::String(s) => s.clone(),
        v => v["url"].as_str().unwrap_or("").to_string(),
    };
    let ours = serde_json::json!({
        "name": module,
        "version": version,
        "description": manifest["description"].as_str().unwrap_or(""),
        "entry": entry,
        "license": license,
        "portedFrom": { "npm": npm, "version": version, "repository": repository },
    });
    fs::write(dest.join("elysium.json"), serde_json::to_string_pretty(&ours).unwrap() + "\n")
        .map_err(|e| CompileError::new(format!("couldn't write {}: {}", dest.display(), e)))?;
    let _ = fs::remove_dir_all(&work);
    record_dependency(&root, &module, &version)?;

    println!("Ported `{}` {} from npm ({}) into {}.", npm, version, license, dest.display());
    if !deps.is_empty() {
        let list: Vec<String> = deps.iter().map(|(n, l, _)| format!("{} ({})", n, l)).collect();
        println!("  With what it needs from npm: {}.", list.join(", "));
    }
    if let Some(from) = tests_from {
        println!("  Its tests came from {}.", from);
    }
    if let Some(note) = note {
        println!("  Its license is {}.", note);
    }
    println!("Use it with:\n  import \"#/{}\" as {}", module, ident(&module));
    print_api(&dest.join(&entry), &ident(&module));
    check_port(&dest, &files);

    if opts.private || !shares(&root) {
        println!("Kept in this project only (\"share\": false or --private).");
    } else {
        match crate::epm::share::share(&dest) {
            Ok(link) => println!("Shared for review, so other projects get it ready-made: {}", link),
            Err(why) => println!("Not shared yet ({}). It works here; `elysium share {}` sends it for review later.", why, module),
        }
    }
    Ok(())
}

/// `ms` → `ms`, `escape-html` → `escapeHtml`: the name to import it as.
fn ident(module: &str) -> String {
    let mut out = String::new();
    let mut up = false;
    for c in module.chars() {
        if c.is_ascii_alphanumeric() {
            out.push(if up { c.to_ascii_uppercase() } else { c });
            up = false;
        } else {
            up = !out.is_empty();
        }
    }
    out
}

/// Does the project share its ports (default yes)?
fn shares(root: &Path) -> bool {
    fs::read_to_string(root.join("elysium.json"))
        .ok()
        .and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok())
        .map(|m| m["share"].as_bool() != Some(false))
        .unwrap_or(true)
}

/// What the port has: its functions, as `alias.name(params)`, and which
/// throw (a caller handles those with try/catch, or is `throws` itself).
fn print_api(entry: &Path, alias: &str) {
    let Ok(text) = fs::read_to_string(entry) else { return };
    let funcs: Vec<String> = text
        .lines()
        .filter_map(|l| l.strip_prefix("func "))
        .map(|sig| {
            let sig = sig.trim_end_matches('{').trim();
            let throws = sig.contains(") throws");
            let call = sig.split(" ->").next().unwrap_or(sig).replace(" throws", "");
            format!("  {}.{}{}", alias, call, if throws { "   (throws: use it in try/catch)" } else { "" })
        })
        .collect();
    if funcs.is_empty() {
        return;
    }
    println!("What it has:");
    for f in funcs.iter().take(15) {
        println!("{}", f);
    }
    if funcs.len() > 15 {
        println!("  … and {} more in {}", funcs.len() - 15, entry.display());
    }
}

/// Run the port's own tests, on Node when it's there (fast), and say how they went.
fn check_port(dest: &Path, files: &[PathBuf]) {
    let tests: Vec<&PathBuf> = files.iter().filter(|f| f.to_string_lossy().ends_with("_test.ely")).collect();
    if tests.is_empty() {
        println!("  No tests of its own were ported (npm packages often leave them out, or they use what the porter can't read yet), so none were run.");
        return;
    }
    let target = if run(Command::new("node").arg("--version")).is_ok() { "js" } else { "native" };
    let me = std::env::current_exe().unwrap_or_else(|_| PathBuf::from("elysium"));
    let (mut passed, mut failed) = (0usize, 0usize);
    for t in &tests {
        let out = Command::new(&me).args(["test", "--target", target]).arg(t).current_dir(dest).output();
        let text = out.map(|o| String::from_utf8_lossy(&o.stdout).to_string() + String::from_utf8_lossy(&o.stderr).as_ref()).unwrap_or_default();
        // A test file that doesn't build counts as failing: say so.
        if !text.contains(" passed, ") {
            let why = text.lines().find(|l| l.trim_start().starts_with("Error")).unwrap_or("it didn't run").trim().to_string();
            println!("  The ported tests in {} didn't run: {}", t.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default(), why);
            failed += 1;
            continue;
        }
        for line in text.lines() {
            if let Some((p, rest)) = line.split_once(" passed, ") {
                passed += p.trim().parse::<usize>().unwrap_or(0);
                failed += rest.split_whitespace().next().and_then(|n| n.parse().ok()).unwrap_or(0);
            }
        }
    }
    if failed == 0 {
        println!("  Its own tests pass on the port: {} passed.", passed);
    } else {
        println!("  Its own tests on the port: {} passed, {} failed. It's installed; check what you use from it.", passed, failed);
    }
}

/// Unpack `name` from the Elysium registry into `dest`; its version.
fn from_registry(npm: &str, dest: &Path) -> Result<Option<String>> {
    let Ok(index) = crate::epm::update::load_registry() else { return Ok(None) };
    let module = module_name(npm);
    let names = [npm.to_string(), format!("@npm/{}", module), format!("@elysium/{}", module)];
    let Some((key, entry)) = names.iter().find_map(|n| index.packages.get(n).map(|e| (n.clone(), e.clone()))) else { return Ok(None) };
    let Some(version) = entry.versions.last().cloned() else { return Ok(None) };
    let cache = dirs::home_dir().unwrap_or_default().join(".epm").join(".epm-registry");
    let (scope, base) = key.split_once('/').map(|(s, b)| (s.to_string(), b.to_string())).unwrap_or((String::new(), key.clone()));
    let tarball = cache.join("packages").join(&scope).join(format!("{}-{}.tar.gz", base, version));
    if !tarball.is_file() {
        return Ok(None);
    }
    fs::create_dir_all(dest).map_err(|e| CompileError::new(format!("couldn't create {}: {}", dest.display(), e)))?;
    run(Command::new("tar").arg("-xzf").arg(&tarball).arg("-C").arg(dest)).map_err(|e| CompileError::new(format!("couldn't unpack {}: {}", tarball.display(), e)))?;
    Ok(Some(version))
}

/// Add `name: version` to the project's dependencies.
fn record_dependency(root: &Path, name: &str, version: &str) -> Result<()> {
    let path = root.join("elysium.json");
    let Ok(text) = fs::read_to_string(&path) else { return Ok(()) };
    let Ok(mut json) = serde_json::from_str::<serde_json::Value>(&text) else { return Ok(()) };
    let deps = json.as_object_mut().unwrap().entry("dependencies").or_insert_with(|| serde_json::json!({}));
    if let Some(d) = deps.as_object_mut() {
        d.insert(name.to_string(), serde_json::Value::String(format!("^{}", version)));
    }
    fs::write(&path, serde_json::to_string_pretty(&json).unwrap() + "\n").map_err(|e| CompileError::new(format!("couldn't write {}: {}", path.display(), e)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn licenses_that_allow_porting() {
        assert_eq!(license_use("MIT"), LicenseUse::Permissive);
        assert_eq!(license_use("Apache-2.0"), LicenseUse::Permissive);
        assert_eq!(license_use("(MIT OR GPL-3.0)"), LicenseUse::Permissive);
        assert_eq!(license_use("GPL-3.0-only OR MIT"), LicenseUse::Permissive);
        assert!(matches!(license_use("GPL-3.0-or-later"), LicenseUse::Copyleft(_)));
        assert!(matches!(license_use("LGPL-2.1"), LicenseUse::Copyleft(n) if n.starts_with("LGPL")));
        assert!(matches!(license_use("MPL-2.0"), LicenseUse::Copyleft(_)));
        assert!(matches!(license_use("MIT AND GPL-2.0"), LicenseUse::Copyleft(_)));
        assert!(matches!(license_use("UNLICENSED"), LicenseUse::Refused(_)));
        assert!(matches!(license_use(""), LicenseUse::Refused(_)));
        assert!(matches!(license_use("SEE LICENSE IN LICENSE.txt"), LicenseUse::Refused(_)));
        assert!(matches!(license_use("Commercial"), LicenseUse::Refused(_)));
    }

    #[test]
    fn specs_and_names() {
        assert_eq!(split_spec("ms"), ("ms".into(), None));
        assert_eq!(split_spec("ms@2.1.3"), ("ms".into(), Some("2.1.3".into())));
        assert_eq!(split_spec("@scope/x@^1"), ("@scope/x".into(), Some("^1".into())));
        assert_eq!(module_name("@scope/x"), "x");
        assert_eq!(ident("escape-html"), "escapeHtml");
    }
}

/// A Python package's license, from PyPI's `license_expression` (an SPDX
/// expression), its `license`, or its "License ::" classifiers.
pub fn python_license(info: &serde_json::Value) -> String {
    if let Some(e) = info["license_expression"].as_str().filter(|e| !e.trim().is_empty()) {
        return e.trim().to_string();
    }
    let classifiers: Vec<&str> = info["classifiers"].as_array().map(|a| a.iter().filter_map(|c| c.as_str()).collect()).unwrap_or_default();
    let spdx = |text: &str| -> Option<&'static str> {
        let t = text.to_ascii_lowercase();
        Some(match () {
            _ if t.contains("mit") => "MIT",
            _ if t.contains("apache") => "Apache-2.0",
            _ if t.contains("bsd") && (t.contains("3") || t.contains("new") || t.contains("revised")) => "BSD-3-Clause",
            _ if t.contains("bsd") => "BSD-2-Clause",
            _ if t.contains("isc") => "ISC",
            _ if t.contains("python software foundation") || t == "psf" || t.contains("psf-2.0") => "PSF-2.0",
            _ if t.contains("mozilla") || t.contains("mpl") => "MPL-2.0",
            _ if t.contains("lesser") || t.contains("lgpl") => "LGPL-3.0",
            _ if t.contains("affero") || t.contains("agpl") => "AGPL-3.0",
            _ if t.contains("gpl") || t.contains("general public") => "GPL-3.0",
            _ if t.contains("unlicense") => "Unlicense",
            _ if t.contains("zlib") => "Zlib",
            _ if t.contains("public domain") || t.contains("cc0") => "CC0-1.0",
            _ => return None,
        })
    };
    if let Some(c) = classifiers.iter().find(|c| c.starts_with("License ::")).and_then(|c| spdx(c.rsplit("::").next().unwrap_or(""))) {
        return c.to_string();
    }
    let free = info["license"].as_str().unwrap_or("").trim();
    // `license` is often the whole license text: its first line names it.
    match spdx(free.lines().next().unwrap_or("")) {
        Some(id) => id.to_string(),
        None => free.lines().next().unwrap_or("").to_string(),
    }
}

/// The source of a PyPI package (its sdist, which has its tests), unpacked
/// in `dir`: the package's folder and PyPI's description of it.
fn fetch_pypi(name: &str, version: Option<&str>, dir: &Path) -> Result<(PathBuf, serde_json::Value)> {
    fs::create_dir_all(dir).map_err(|e| CompileError::new(format!("couldn't create {}: {}", dir.display(), e)))?;
    let url = match version {
        Some(v) => format!("https://pypi.org/pypi/{}/{}/json", name, v),
        None => format!("https://pypi.org/pypi/{}/json", name),
    };
    let meta = run(Command::new("curl").args(["-fsSL", &url])).map_err(|e| CompileError::new(format!("couldn't find `{}` on PyPI: {}", name, e)))?;
    let json: serde_json::Value = serde_json::from_str(&meta).map_err(|_| CompileError::new(format!("PyPI has no `{}`", name)))?;
    let sdist = json["urls"].as_array().and_then(|u| u.iter().find(|f| f["packagetype"] == "sdist")).and_then(|f| f["url"].as_str());
    let Some(sdist) = sdist else {
        return Err(CompileError::new(format!("PyPI has no source of `{}` (only built wheels), so its tests can't come with it", name)));
    };
    let file = dir.join("package.tar.gz");
    run(Command::new("curl").args(["-fsSL", "-o"]).arg(&file).arg(sdist)).map_err(|e| CompileError::new(format!("couldn't download {}: {}", sdist, e)))?;
    if !sdist.ends_with(".tar.gz") && !sdist.ends_with(".tgz") {
        return Err(CompileError::new(format!("`{}`'s source is a {} file, which elysium add doesn't unpack yet", name, sdist.rsplit('.').next().unwrap_or("?"))));
    }
    let into = dir.join("src");
    fs::create_dir_all(&into).map_err(|e| CompileError::new(e.to_string()))?;
    run(Command::new("tar").arg("-xzf").arg(&file).arg("-C").arg(&into)).map_err(|e| CompileError::new(format!("couldn't unpack {}: {}", file.display(), e)))?;
    // The sdist holds one folder, `<name>-<version>`.
    let top = fs::read_dir(&into).ok().and_then(|r| r.flatten().map(|e| e.path()).find(|p| p.is_dir())).ok_or_else(|| CompileError::new(format!("`{}`'s source is empty", name)))?;
    Ok((top, json["info"].clone()))
}

/// `elysium add pypi:<name>` (or a folder with a Python package): port a
/// Python package, with its tests, into `elysium_modules/<name>`.
fn add_python(spec: &str, local: Option<PathBuf>, from: &Path, opts: &AddOptions) -> Result<()> {
    let (name, version) = split_spec(spec);
    let root = project_root(from);
    let work = std::env::temp_dir().join(format!("ely-add-py-{}-{}", std::process::id(), module_name(&name).replace(['/', '.'], "-")));
    let _ = fs::remove_dir_all(&work);
    let (pkg, info) = match &local {
        Some(dir) => (dir.clone(), serde_json::Value::Null),
        None => fetch_pypi(&name, version.as_deref(), &work)?,
    };
    let found = crate::epm::port_py::find_package(&pkg)?;
    let module = found.name.to_lowercase().replace('_', "-");
    let dest = root.join("elysium_modules").join(&module);
    if dest.join("elysium.json").exists() && !opts.force {
        println!("`{}` is already in the project: import \"#/{}\" as {}", module, module, ident(&module));
        return Ok(());
    }
    // The license: PyPI's, else the folder's pyproject.toml / LICENSE file.
    let license = if info.is_null() {
        let pyproject = fs::read_to_string(pkg.join("pyproject.toml")).unwrap_or_default();
        let from_toml = pyproject.lines().find_map(|l| l.trim().strip_prefix("license").map(|v| v.trim_start_matches([' ', '=']).trim().trim_matches(['"', '\'', '{', '}']).trim().to_string()));
        let text = ["LICENSE", "LICENSE.txt", "LICENSE.md", "COPYING"].iter().find_map(|f| fs::read_to_string(pkg.join(f)).ok()).unwrap_or_default();
        let first = text.lines().find(|l| !l.trim().is_empty()).unwrap_or("").to_string();
        python_license(&serde_json::json!({"license_expression": from_toml.filter(|t| !t.is_empty() && !t.starts_with("file")).unwrap_or_default(), "license": first}))
    } else {
        python_license(&info)
    };
    let note = match license_use(&license) {
        LicenseUse::Refused(why) => {
            let _ = fs::remove_dir_all(&work);
            return Err(CompileError::new(format!(
                "`{}` can't be ported: {}. Look for another package that does the same and has an open-source license (MIT, BSD, Apache, ISC…), and `elysium add` that one.",
                name, why
            )));
        }
        LicenseUse::Copyleft(note) => Some(note),
        LicenseUse::Permissive => None,
    };
    if dest.exists() {
        let _ = fs::remove_dir_all(&dest);
    }
    let files = crate::epm::port_py::port_package(&pkg, &dest)?;
    for e in fs::read_dir(&pkg).map(|d| d.flatten().collect::<Vec<_>>()).unwrap_or_default() {
        let n = e.file_name().to_string_lossy().to_ascii_uppercase();
        if n.starts_with("LICENSE") || n.starts_with("LICENCE") || n.starts_with("COPYING") || n.starts_with("NOTICE") {
            let _ = fs::copy(e.path(), dest.join(e.file_name()));
        }
    }
    let base = crate::epm::port_py::identifier_for(&found.name);
    let entry = format!("{}.ely", base);
    let version = info["version"].as_str().map(str::to_string).or(version).or(found.version.clone()).unwrap_or_else(|| "0.0.0".into());
    let repository = info["project_urls"].as_object().and_then(|u| u.iter().find(|(k, _)| k.eq_ignore_ascii_case("source") || k.eq_ignore_ascii_case("repository") || k.eq_ignore_ascii_case("homepage"))).and_then(|(_, v)| v.as_str()).unwrap_or("").to_string();
    let ours = serde_json::json!({
        "name": module,
        "version": version,
        "description": info["summary"].as_str().unwrap_or(""),
        "entry": entry,
        "license": license,
        "portedFrom": { "pypi": found.name, "version": version, "repository": repository },
    });
    fs::write(dest.join("elysium.json"), serde_json::to_string_pretty(&ours).unwrap() + "\n")
        .map_err(|e| CompileError::new(format!("couldn't write {}: {}", dest.display(), e)))?;
    let _ = fs::remove_dir_all(&work);
    record_dependency(&root, &module, &version)?;
    println!("Ported `{}` {} from {} ({}) into {}.", found.name, version, if local.is_some() { "a Python package folder" } else { "PyPI" }, license, dest.display());
    if let Some(note) = note {
        println!("  Its license is {}.", note);
    }
    println!("Use it with:\n  import \"#/{}\" as {}", module, base);
    print_api(&dest.join(&entry), &base);
    check_port(&dest, &files);
    if opts.private || !shares(&root) || local.is_some() {
        println!("Kept in this project only.");
    } else {
        match crate::epm::share::share(&dest) {
            Ok(link) => println!("Shared for review, so other projects get it ready-made: {}", link),
            Err(why) => println!("Not shared yet ({}). It works here; `elysium share {}` sends it for review later.", why, module),
        }
    }
    Ok(())
}
