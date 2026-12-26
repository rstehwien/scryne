//! The project's own documents, which agents and people wrote, for tests.

use std::path::{Path, PathBuf};

fn documents() -> Vec<PathBuf> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..");
    let mut found = Vec::new();
    for folder in ["docs", "specs"] {
        for entry in std::fs::read_dir(root.join(folder)).unwrap() {
            let path = entry.unwrap().path();
            if path.extension().is_some_and(|extension| extension == "md") {
                found.push(path);
            }
        }
    }
    found
}

/// Checks the text of every Markdown file in `docs/` and `specs/`, several
/// at a time.
pub fn each_document(check: impl Fn(&str) -> Result<(), String> + Sync) {
    let documents = documents();
    assert!(documents.len() > 50, "{} documents", documents.len());
    let threads = std::thread::available_parallelism().map_or(4, usize::from);
    let check = &check;
    std::thread::scope(|scope| {
        for share in documents.chunks(documents.len().div_ceil(threads)) {
            scope.spawn(move || {
                for path in share {
                    let text = std::fs::read_to_string(path).unwrap();
                    check(&text).unwrap_or_else(|said| panic!("{}: {said}", path.display()));
                }
            });
        }
    });
}
