//! Guard for the error policy: library code does not panic on input that
//! type-checks. Every remaining `unwrap`, `expect`, `panic!` or
//! `unreachable!` outside test modules must be an invariant, and must say
//! why on an `// INVARIANT:` comment just above it.
//!
//! Scans the library crates `actus-engine`, `actus-model` and `actus-wasm`
//! (each file up to its `#[cfg(test)]` module). Build-time binaries under
//! `src/bin` are scanned too: a broken vendored dictionary should fail
//! loudly, but the reason must still be written down.

use std::fs;
use std::path::{Path, PathBuf};

/// How many lines above a panic site the `// INVARIANT:` comment may start,
/// so a comment can cover a multi-line builder chain.
const LOOKBACK: usize = 8;

const PANIC_SITES: &[&str] = &[".unwrap()", ".expect(", "panic!(", "unreachable!("];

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

#[test]
fn every_non_test_panic_site_documents_its_invariant() {
    let crates = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let mut files = Vec::new();
    for krate in ["actus-engine", "actus-model", "actus-wasm"] {
        rust_files(&crates.join(krate).join("src"), &mut files);
    }
    assert!(files.len() > 20, "scanned too few files: {}", files.len());

    let mut undocumented = Vec::new();
    for file in files {
        let text = fs::read_to_string(&file).expect("readable source file");
        let lines: Vec<&str> = text
            .lines()
            .take_while(|l| !l.trim_start().starts_with("#[cfg(test)]"))
            .collect();
        for (i, line) in lines.iter().enumerate() {
            let code = line.trim_start();
            if code.starts_with("//") {
                continue;
            }
            if !PANIC_SITES.iter().any(|site| code.contains(site)) {
                continue;
            }
            let documented = lines[i.saturating_sub(LOOKBACK)..i]
                .iter()
                .any(|l| l.trim_start().starts_with("// INVARIANT:"));
            if !documented {
                undocumented.push(format!("{}:{}: {}", file.display(), i + 1, code));
            }
        }
    }
    assert!(
        undocumented.is_empty(),
        "panic sites without an `// INVARIANT:` comment within {LOOKBACK} lines:\n{}",
        undocumented.join("\n")
    );
}
