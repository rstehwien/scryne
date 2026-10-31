//! Generate the synthetic workspace fixture.
//!
//! Usage: `cargo run --bin make-fixture -- [dir]` (default `.fixture`).

use std::path::PathBuf;

fn main() -> anyhow::Result<()> {
    let dir = std::env::args().nth(1).map(PathBuf::from).unwrap_or_else(|| PathBuf::from(".fixture"));
    let started = std::time::Instant::now();
    let summary = scryne::fixture::make_fixture(&dir)?;
    println!(
        "fixture: {} ({} repos, {} files, big dir {}, git repo {}) in {:.1?}",
        summary.root.display(),
        summary.repos,
        summary.files,
        scryne::fixture::BIG_DIR,
        if summary.git_repo { scryne::fixture::GIT_REPO } else { "none" },
        started.elapsed()
    );
    Ok(())
}
