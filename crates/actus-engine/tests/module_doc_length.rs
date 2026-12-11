//! Guard for the module doc style rule (CONTRIBUTING.md, "Module docs"): a
//! module doc says what the module does, its techspec section, its
//! invariants and the `SI-xxx` entries it follows, in about 30 lines. Spec
//! reasoning belongs in `docs/spec-interpretations.md` and change history in
//! `CHANGELOG.md`.
//!
//! Scans every `src/**/*.rs` file of every workspace crate, except the
//! generated code, and fails when a leading `//!` block exceeds
//! [`MAX_MODULE_DOC_LINES`].

use std::fs;
use std::path::{Path, PathBuf};

/// The hard limit; the style target is about 30 lines.
const MAX_MODULE_DOC_LINES: usize = 40;

fn rust_files(dir: &Path, out: &mut Vec<PathBuf>) {
    for entry in fs::read_dir(dir).expect("readable source dir") {
        let path = entry.expect("dir entry").path();
        if path.is_dir() {
            // Generated code is checked by the codegen drift job instead.
            if path.file_name().is_some_and(|n| n == "generated") {
                continue;
            }
            rust_files(&path, out);
        } else if path.extension().is_some_and(|e| e == "rs") {
            out.push(path);
        }
    }
}

/// The number of lines of the leading `//!` block.
fn module_doc_lines(text: &str) -> usize {
    text.lines()
        .take_while(|line| line.trim_start().starts_with("//!"))
        .count()
}

#[test]
fn module_docs_stay_short() {
    let crates = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let mut files = Vec::new();
    for entry in fs::read_dir(&crates).expect("readable crates dir") {
        let src = entry.expect("dir entry").path().join("src");
        if src.is_dir() {
            rust_files(&src, &mut files);
        }
    }
    assert!(files.len() > 50, "scanned too few files: {}", files.len());

    let mut too_long: Vec<String> = files
        .iter()
        .filter_map(|file| {
            let text = fs::read_to_string(file).expect("readable source file");
            let lines = module_doc_lines(&text);
            (lines > MAX_MODULE_DOC_LINES).then(|| format!("{}: {lines} lines", file.display()))
        })
        .collect();
    too_long.sort();
    assert!(
        too_long.is_empty(),
        "module docs longer than {MAX_MODULE_DOC_LINES} lines (move spec readings to \
         docs/spec-interpretations.md and history to CHANGELOG.md):\n{}",
        too_long.join("\n")
    );
}

#[test]
fn counts_only_the_leading_module_doc() {
    assert_eq!(
        module_doc_lines("//! one\n//!\n//! three\n\nuse x;\n//! later"),
        3
    );
    assert_eq!(module_doc_lines("use x;\n"), 0);
}
