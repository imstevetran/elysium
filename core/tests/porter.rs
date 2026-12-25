//! Phase 13: a JavaScript package ported with `elysium port` passes its own
//! tests, with no edits by hand, on every target. `tests/porter/<name>` holds
//! the package as published (with its tests and license).

use std::path::Path;
use std::process::Command;

fn has(tool: &str) -> bool {
    Command::new(tool).arg("--version").output().is_ok_and(|o| o.status.success())
}

/// Port `tests/porter/<name>` and run its tests on each target that's
/// installed: each ported test file with how many tests it has.
fn port_and_test(name: &str, files: &[(&str, usize)]) {
    port_folder_and_test("tests/porter", name, files)
}

/// The same for a package in `tests/<folder>/<name>` (Python's are in `tests/porter_py`).
fn port_folder_and_test(folder: &str, name: &str, files: &[(&str, usize)]) {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let work = std::env::temp_dir().join(format!("ely-port-{}-{}", name, std::process::id()));
    let elysium = env!("CARGO_BIN_EXE_elysium");
    let out = Command::new(elysium).arg("port").arg(root.join(folder).join(name)).arg("-o").arg(&work).output().unwrap();
    assert!(out.status.success(), "the port failed:\n{}", String::from_utf8_lossy(&out.stderr));
    for (file, _) in files {
        assert!(work.join(file).is_file(), "{} was ported", file);
    }

    let mut targets = vec!["native"];
    if has("node") {
        targets.push("js");
    }
    if has("dart") {
        targets.push("dart");
    }
    for target in targets {
        for (file, tests) in files {
            let run = Command::new(elysium).args(["test", "--target", target]).arg(work.join(file)).output().unwrap();
            let text = String::from_utf8_lossy(&run.stdout).to_string() + &String::from_utf8_lossy(&run.stderr);
            assert!(run.status.success(), "{} failed on {}:\n{}", file, target, text);
            assert!(text.contains(&format!("{} passed, 0 failed", tests)), "{} on {}:\n{}", file, target, text);
        }
    }
    let _ = std::fs::remove_dir_all(&work);
}

/// A Python package (two modules, a class with a base and a property, its
/// own exception, `re`, comprehensions, f-strings, keyword arguments) and its
/// pytest tests, parametrized ones too.
#[test]
fn a_python_package_passes_its_own_tests() {
    port_folder_and_test("tests/porter_py", "textkit", &[("textkit_test.ely", 10)]);
}

#[test]
fn ms_passes_its_own_tests() {
    port_and_test("ms", &[("ms_test.ely", 49)]);
}

#[test]
fn bytes_passes_its_own_tests() {
    port_and_test("bytes", &[("bytes_byteFormat_test.ely", 14), ("bytes_byteParse_test.ely", 11), ("bytes_bytes_test.ely", 5)]);
}

#[test]
fn escape_html_passes_its_own_tests() {
    port_and_test("escape-html", &[("escapeHtml_test.ely", 30)]);
}

#[test]
fn negotiator_passes_its_own_tests() {
    port_and_test(
        "negotiator",
        &[
            ("negotiator_charset_test.ely", 48),
            ("negotiator_encoding_test.ely", 65),
            ("negotiator_language_test.ely", 61),
            ("negotiator_mediaType_test.ely", 71),
        ],
    );
}

#[test]
fn negotiator_1_passes_its_own_tests() {
    // 1.0.0 passes a function chosen at run time as a callback
    // (`.sort(comparator)`, `cond ? function ... : compareSpecs`).
    port_and_test(
        "negotiator-1",
        &[
            ("negotiator_charset_test.ely", 48),
            ("negotiator_encoding_test.ely", 69),
            ("negotiator_language_test.ely", 61),
            ("negotiator_mediaType_test.ely", 71),
        ],
    );
}

#[test]
fn media_typer_passes_its_own_tests() {
    // Named exports only, a constructor without methods, `lastIndexOf`,
    // `assert.throws(f.bind(null, x), /re/)` and `it`s made in a `forEach`.
    port_and_test("media-typer", &[("mediaTyper_test.ely", 39)]);
}

#[test]
fn content_type_passes_its_own_tests() {
    // A global regular expression driven by `lastIndex` (and `match.index`),
    // `res.getHeader(...)` on an object, and `deep-equal` in the tests.
    port_and_test("content-type", &[("contentType_contentTypeFormat_test.ely", 13), ("contentType_contentTypeParse_test.ely", 30)]);
}

#[test]
fn type_is_and_its_dependencies_pass_its_tests() {
    // type-is 2.0.1 requires content-type, media-typer and mime-types from
    // node_modules; mime-types requires mime-db, which is a JSON file. All
    // of it is ported, each file its own module.
    port_and_test("type-is", &[("typeIs_test.ely", 52)]);
}

#[test]
fn template_strings() {
    // A small package of our own: `${...}` in a library, nested, in an
    // error message, and how values read in text (null, undefined, lists).
    port_and_test("template-strings", &[("describeSize_test.ely", 5)]);
}

/// An ES module package (`import`, `export`, `export default`, arrows,
/// functions held in variables, an `exports` entry), tests written as an ES
/// module too.
#[test]
fn an_es_module_package_passes_its_own_tests() {
    port_and_test("esm-words", &[("esmWords_test.ely", 2)]);
}

/// How packages are shipped and written: a UMD wrapper with an object of
/// functions, `for ... of` and `for ... in`, an options object with
/// defaults, regular expressions kept in a list or built with `new RegExp`,
/// a replacement function, `in`, `**`, `~` and text's built-in methods.
#[test]
fn package_shapes_and_loops_pass_their_tests() {
    port_and_test("js-shapes", &[("jsShapes_test.ely", 13)]);
}

// Real npm packages with their own upstream tests (camelcase and decamelize from
// their GitHub tags, minimist's from its npm package): what the porter can't read
// yet is left out test by test; the rest must pass on every target.
#[test]
fn camelcase_passes_its_own_tests() {
    port_and_test("camelcase", &[("camelcase_test.ely", 23)]);
}

#[test]
fn decamelize_passes_its_own_tests() {
    port_and_test("decamelize", &[("decamelize_test.ely", 20)]);
}

#[test]
fn minimist_passes_its_own_tests() {
    port_and_test(
        "minimist",
        &[
            ("minimist_allBool_test.ely", 2),
            ("minimist_bool_test.ely", 10),
            ("minimist_dash_test.ely", 4),
            ("minimist_defaultBool_test.ely", 3),
            ("minimist_dotted_test.ely", 3),
            ("minimist_kvShort_test.ely", 4),
            ("minimist_long_test.ely", 1),
            ("minimist_num_test.ely", 2),
            ("minimist_parseModified_test.ely", 1),
            ("minimist_parse_test.ely", 13),
            ("minimist_proto_test.ely", 6),
            ("minimist_short_test.ely", 4),
            ("minimist_stopEarly_test.ely", 1),
            ("minimist_whitespace_test.ely", 1),
        ],
    );
}

#[test]
fn leven_passes_its_own_tests() {
    // A `new Set()`, `Array.from`, Number's constants and `a[i] = ++i`.
    port_and_test("leven", &[("leven_test.ely", 3)]);
}

#[test]
fn base64_js_passes_its_own_tests() {
    // Typed arrays (`new Uint8Array(n)`) and `String.fromCharCode`.
    port_and_test(
        "base64-js",
        &[("base64Js_bigData_test.ely", 1), ("base64Js_convert_test.ely", 3), ("base64Js_corrupt_test.ely", 1), ("base64Js_urlSafe_test.ely", 1)],
    );
}

#[test]
fn hex_rgb_passes_its_own_tests() {
    // `Number.parseInt`.
    port_and_test("hex-rgb", &[("hexRgb_test.ely", 3)]);
}

#[test]
fn strip_ansi_passes_its_own_tests_with_its_dependency() {
    // ansi-regex, which it requires, from node_modules: ported beside it.
    // String.raw and a regular expression as a value.
    port_and_test("strip-ansi", &[("stripAnsi_test.ely", 11)]);
}

#[test]
fn classnames_passes_its_own_tests() {
    // A function reading `arguments` called with `apply`, `o.toString !==
    // Object.prototype.toString`, an object's own toString. Its other entries
    // (bind.js, dedupe.js) don't port yet, so their tests are left out, not
    // run against index.js.
    port_and_test("classnames", &[("classnames_index_test.ely", 16)]);
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let work = std::env::temp_dir().join(format!("ely-port-classnames-entries-{}", std::process::id()));
    let out = Command::new(env!("CARGO_BIN_EXE_elysium")).arg("port").arg(root.join("tests/porter/classnames")).arg("-o").arg(&work).output().unwrap();
    let said = String::from_utf8_lossy(&out.stderr);
    assert!(said.contains("they test bind.js, which doesn't port yet"), "{}", said);
    assert!(!work.join("classnames_dedupe_test.ely").exists(), "dedupe's tests weren't run against index.js");
    let _ = std::fs::remove_dir_all(&work);
}

#[test]
fn built_in_classes_and_object_assign_port() {
    // `instanceof Array` (and RegExp, Error, Map, Set), `Object.assign`.
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let work = std::env::temp_dir().join(format!("ely-port-kinds-{}", std::process::id()));
    let pkg = work.join("kinds");
    std::fs::create_dir_all(&pkg).unwrap();
    std::fs::write(pkg.join("package.json"), r#"{"name":"kinds","version":"1.0.0","main":"index.js","license":"MIT"}"#).unwrap();
    std::fs::write(
        pkg.join("index.js"),
        "function kind(v) {\n  if (v instanceof Array) return 'array';\n  if (v instanceof RegExp) return 'regexp';\n  if (v instanceof Error) return 'error';\n  if (v instanceof Map) return 'map';\n  if (v instanceof Set) return 'set';\n  return typeof v;\n}\nfunction merge(a, b) { return Object.assign({}, a, b); }\nmodule.exports = { kind: kind, merge: merge };\n",
    )
    .unwrap();
    let elysium = env!("CARGO_BIN_EXE_elysium");
    let out = Command::new(elysium).arg("port").arg(&pkg).arg("-o").arg(work.join("out")).output().unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    std::fs::write(
        work.join("main.ely"),
        "import \"out/kinds\" as kinds\n\nfunc main() {\n    print(kinds.kind([1]) + \" \" + kinds.kind(js.regex(\"a\", \"\")) + \" \" + kinds.kind(exception.create(\"x\")) + \" \" + kinds.kind(js.collection(\"map\", nil)) + \" \" + kinds.kind(js.collection(\"set\", nil)) + \" \" + kinds.kind(\"s\") + \" \" + kinds.kind({\"a\": 1}))\n    print(kinds.merge({\"a\": 1, \"b\": 2}, {\"b\": 3, \"c\": 4}))\n}\n",
    )
    .unwrap();
    let mut targets = vec!["native"];
    if has("node") {
        targets.push("js");
    }
    if has("dart") {
        targets.push("dart");
    }
    for target in targets {
        let run = Command::new(elysium).args(["run", "--target", target]).arg(work.join("main.ely")).output().unwrap();
        let text = String::from_utf8_lossy(&run.stdout).to_string();
        assert_eq!(text.trim(), "array regexp error map set string object\n{\"a\": 1, \"b\": 3, \"c\": 4}", "{}: {}", target, String::from_utf8_lossy(&run.stderr));
    }
    let _ = std::fs::remove_dir_all(&work);
    let _ = root;
}
