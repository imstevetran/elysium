//! `storage`: a few texts an app keeps between runs (decision 33).
//!
//! Each app has its own: on a computer a JSON file in the app's data folder
//! (`ELYSIUM_DATA_DIR` names another, as phone hosts and tests do), in a
//! WebGPU page the browser's localStorage. Values are texts; an app keeps a
//! record as `json.stringify` of it.

use crate::value::*;
use std::cell::RefCell;
use std::collections::BTreeMap;

thread_local! {
    /// What's stored, read once from the place it's kept.
    static KEPT: RefCell<Option<BTreeMap<String, String>>> = const { RefCell::new(None) };
}

#[cfg(all(target_arch = "wasm32", feature = "webgpu"))]
mod place {
    use std::collections::BTreeMap;
    const PREFIX: &str = "elysium:";

    fn local() -> Option<web_sys::Storage> {
        web_sys::window()?.local_storage().ok()?
    }

    pub fn load() -> BTreeMap<String, String> {
        let mut out = BTreeMap::new();
        if let Some(s) = local() {
            for i in 0..s.length().unwrap_or(0) {
                if let Ok(Some(k)) = s.key(i) {
                    if let Some(name) = k.strip_prefix(PREFIX) {
                        if let Ok(Some(v)) = s.get_item(&k) {
                            out.insert(name.to_string(), v);
                        }
                    }
                }
            }
        }
        out
    }

    pub fn put(key: &str, value: Option<&str>, _all: &BTreeMap<String, String>) {
        if let Some(s) = local() {
            let k = format!("{}{}", PREFIX, key);
            let _ = match value {
                Some(v) => s.set_item(&k, v),
                None => s.remove_item(&k),
            };
        }
    }
}

#[cfg(all(target_arch = "wasm32", not(feature = "webgpu")))]
mod place {
    use std::collections::BTreeMap;
    // No page and no files: kept while the program runs.
    pub fn load() -> BTreeMap<String, String> {
        BTreeMap::new()
    }
    pub fn put(_key: &str, _value: Option<&str>, _all: &BTreeMap<String, String>) {}
}

#[cfg(not(target_arch = "wasm32"))]
mod place {
    use crate::value::*;
    use std::collections::BTreeMap;
    use std::path::PathBuf;

    /// The app's data folder: `ELYSIUM_DATA_DIR`, or the computer's place
    /// for app data, in a folder named after the program.
    fn folder() -> PathBuf {
        if let Some(d) = std::env::var_os("ELYSIUM_DATA_DIR").filter(|d| !d.is_empty()) {
            return PathBuf::from(d);
        }
        // `elysium run` names it after the source file; a built program
        // goes by its own file's name.
        let app = std::env::var("ELYSIUM_APP").ok().filter(|a| !a.is_empty()).unwrap_or_else(|| {
            std::env::current_exe()
                .ok()
                .and_then(|p| p.file_stem().map(|s| s.to_string_lossy().to_string()))
                .unwrap_or_else(|| "app".into())
        });
        let home = || std::env::var_os("HOME").map(PathBuf::from).unwrap_or_else(|| ".".into());
        let base = if cfg!(windows) {
            std::env::var_os("APPDATA").map(PathBuf::from).unwrap_or_else(home)
        } else if cfg!(any(target_os = "macos", target_os = "ios")) {
            home().join("Library").join("Application Support")
        } else {
            std::env::var_os("XDG_DATA_HOME").map(PathBuf::from).filter(|p| p.is_absolute()).unwrap_or_else(|| home().join(".local").join("share"))
        };
        base.join("Elysium").join(app)
    }

    fn file() -> PathBuf {
        folder().join("storage.json")
    }

    pub fn load() -> BTreeMap<String, String> {
        let text = std::fs::read_to_string(file()).unwrap_or_default();
        match crate::modules::json_parse(&text) {
            V::Rec(r) => r.borrow().iter().filter_map(|(k, v)| match v {
                V::Str(t) => Some((k.to_string(), t.to_string())),
                _ => None,
            }).collect(),
            _ => BTreeMap::new(),
        }
    }

    /// Writes all of it to a new file, then puts that in place, so a crash
    /// mid-write leaves the old values rather than half a file.
    pub fn put(_key: &str, _value: Option<&str>, all: &BTreeMap<String, String>) {
        let path = file();
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let fields: Vec<(&str, V)> = all.iter().map(|(k, v)| (k.as_str(), string(v.clone()))).collect();
        let text = crate::modules::json_stringify(&rec(fields));
        let fresh = path.with_extension("json.new");
        if std::fs::write(&fresh, text).is_ok() {
            let _ = std::fs::rename(&fresh, &path);
        }
    }
}

fn with<T>(f: impl FnOnce(&mut BTreeMap<String, String>) -> T) -> T {
    KEPT.with(|k| {
        let mut k = k.borrow_mut();
        f(k.get_or_insert_with(place::load))
    })
}

fn key_of(a: &[V]) -> String {
    a.first().map(show).unwrap_or_default()
}

pub fn call(name: &str, a: &[V]) -> Option<R> {
    let key = key_of(a);
    Some(match name {
        "get" => Ok(with(|m| m.get(&key).cloned()).map(string).unwrap_or(V::Nil)),
        "set" => {
            let value = show(a.get(1).unwrap_or(&V::Nil));
            with(|m| {
                m.insert(key.clone(), value.clone());
                place::put(&key, Some(&value), m);
            });
            Ok(V::Nil)
        }
        "remove" => {
            with(|m| {
                if m.remove(&key).is_some() {
                    place::put(&key, None, m);
                }
            });
            Ok(V::Nil)
        }
        "has" => Ok(V::Bool(with(|m| m.contains_key(&key)))),
        "keys" => Ok(list(with(|m| m.keys().map(|k| s(k)).collect()))),
        "clear" => {
            with(|m| {
                let keys: Vec<String> = m.keys().cloned().collect();
                m.clear();
                for k in keys {
                    place::put(&k, None, m);
                }
            });
            Ok(V::Nil)
        }
        _ => return None,
    })
}
