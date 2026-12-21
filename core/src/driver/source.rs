//! Source file I/O and quick scans.

use std::fs;
use std::path::PathBuf;

use crate::error;

pub fn is_elyx_file(file: &PathBuf) -> bool {
    file.extension().map(|ext| ext == "elyx").unwrap_or(false)
}

pub fn read_source(file: &PathBuf) -> error::Result<String> {
    fs::read_to_string(file)
        .map_err(|e| error::CompileError::new(format!("couldn't read {}: {}", file.display(), e)))
}

/// Quick check whether a file contains any `import` statements.
pub fn has_imports(file: &PathBuf) -> error::Result<bool> {
    let source = read_source(file)?;
    Ok(source.contains("import \""))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    #[test]
    fn test_is_elyx_file_returns_true_for_elyx() {
        let p = PathBuf::from("foo.elyx");
        assert!(is_elyx_file(&p));
    }

    #[test]
    fn test_is_elyx_file_returns_false_for_ely() {
        let p = PathBuf::from("foo.ely");
        assert!(!is_elyx_file(&p));
    }

    #[test]
    fn test_is_elyx_file_returns_false_for_other() {
        let p = PathBuf::from("foo.js");
        assert!(!is_elyx_file(&p));
    }

    #[test]
    fn test_read_source_returns_error_for_missing_file() {
        let p = PathBuf::from("/nonexistent/file.ely");
        let result = read_source(&p);
        assert!(result.is_err());
    }

    #[test]
    fn test_read_source_reads_existing_file() {
        let mut tmp = std::env::temp_dir();
        tmp.push("_ely_test_read.ely");
        let mut f = std::fs::File::create(&tmp).unwrap();
        writeln!(f, "let x = 1").unwrap();
        let result = read_source(&tmp);
        assert!(result.is_ok());
        assert!(result.unwrap().contains("let x = 1"));
        let _ = std::fs::remove_file(&tmp);
    }

    #[test]
    fn test_has_imports_returns_true_when_import_found() {
        let mut tmp = std::env::temp_dir();
        tmp.push("_ely_test_has_imports.ely");
        let mut f = std::fs::File::create(&tmp).unwrap();
        writeln!(f, r#"import "./foo.ely" as foo"#).unwrap();
        let result = has_imports(&tmp);
        assert!(result.unwrap());
        let _ = std::fs::remove_file(&tmp);
    }

    #[test]
    fn test_has_imports_returns_false_when_no_import() {
        let mut tmp = std::env::temp_dir();
        tmp.push("_ely_test_no_imports.ely");
        let mut f = std::fs::File::create(&tmp).unwrap();
        writeln!(f, "let x = 1").unwrap();
        let result = has_imports(&tmp);
        assert!(!result.unwrap());
        let _ = std::fs::remove_file(&tmp);
    }
}
