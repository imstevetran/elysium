//! Minifying a page's script (swc's minifier): shorter names, no spaces or
//! comments, code that can't run taken out. It also says, for each place in
//! the result, which line of the code it was given that place came from, so
//! the page's source map can still point at the `.ely` lines.

use swc_core::common::{sync::Lrc, FileName, Globals, Mark, SourceMap, GLOBALS};
use swc_core::ecma::ast::{EsVersion, Program};
use swc_core::ecma::codegen::{text_writer::JsWriter, Config, Emitter};
use swc_core::ecma::minifier::option::{CompressOptions, ExtraOptions, MangleOptions, MinifyOptions};
use swc_core::ecma::minifier::optimize;
use swc_core::ecma::parser::{parse_file_as_module, EsSyntax, Syntax};
use swc_core::ecma::transforms::base::{fixer::fixer, resolver};
use swc_core::ecma::visit::VisitMutWith;

/// A place in the minified code: (line, column in UTF-16 units, line of the
/// code it came from), all counted from 0.
pub type Point = (u32, u32, usize);

pub struct Minified {
    pub code: String,
    pub points: Vec<Point>,
}

/// Minifies `code`, an ES module (a page's `app.js`).
pub fn minify(code: &str) -> Result<Minified, String> {
    let cm: Lrc<SourceMap> = Default::default();
    let fm = cm.new_source_file(Lrc::new(FileName::Anon), code.to_string());
    let mut errors = Vec::new();
    let module = parse_file_as_module(&fm, Syntax::Es(EsSyntax::default()), EsVersion::latest(), None, &mut errors)
        .map_err(|e| format!("couldn't read the generated JavaScript to minify it: {:?}", e.kind()))?;
    GLOBALS.set(&Globals::new(), || {
        let unresolved_mark = Mark::new();
        let top_level_mark = Mark::new();
        let mut program = Program::Module(module);
        program.visit_mut_with(&mut resolver(unresolved_mark, top_level_mark, false));
        let options = MinifyOptions {
            compress: Some(CompressOptions { module: true, ..Default::default() }),
            mangle: Some(MangleOptions { top_level: Some(true), ..Default::default() }),
            ..Default::default()
        };
        let extra = ExtraOptions { unresolved_mark, top_level_mark, mangle_name_cache: None };
        let mut program = optimize(program, cm.clone(), None, None, &options, &extra);
        program.visit_mut_with(&mut fixer(None));

        let mut out = Vec::new();
        let mut map = Vec::new();
        {
            let mut emitter = Emitter {
                cfg: Config::default().with_minify(true),
                cm: cm.clone(),
                comments: None,
                wr: JsWriter::new(cm.clone(), "\n", &mut out, Some(&mut map)),
            };
            emitter.emit_program(&program).map_err(|e| format!("couldn't write the minified JavaScript: {}", e))?;
        }
        let code = String::from_utf8(out).map_err(|e| e.to_string())?;
        let mut points: Vec<Point> = map
            .iter()
            .filter(|(pos, _)| !pos.is_dummy())
            .map(|(pos, at)| (at.line, at.col, cm.lookup_char_pos(*pos).line.saturating_sub(1)))
            .collect();
        points.sort();
        points.dedup_by_key(|p| (p.0, p.1));
        Ok(Minified { code, points })
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_gets_shorter_and_still_says_where_code_came_from() {
        let code = "// a comment\nfunction addNumbers(first, second) {\n  const total = first + second;\n  return total;\n}\nconsole.log(addNumbers(1, 2));\n";
        let m = minify(code).unwrap();
        assert!(m.code.len() < code.len() / 2, "{}", m.code);
        assert!(!m.code.contains("addNumbers") && !m.code.contains("comment"), "{}", m.code);
        // Every point comes from one of the lines given.
        assert!(!m.points.is_empty() && m.points.iter().all(|p| p.2 < 6), "{:?}", m.points);
    }
}
