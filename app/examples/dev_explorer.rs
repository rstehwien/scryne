//! Headless dev check for the explorer and the fixture.
//!
//! `cargo run --features trial --example dev_explorer` writes screenshots to
//! `trial-output/dev/explorer-*.png` and asserts laziness, virtualization,
//! reveal, watcher refreshes, Git status refreshes, keyboard navigation,
//! `OpenFile` dispatch, and non-UTF-8 names.

use std::{
    cell::RefCell,
    path::{Path, PathBuf},
    process::Command,
    rc::Rc,
    time::{Duration, Instant},
};

use anyhow::{Context as _, ensure};
use gpui_kit::{
    AnyWindowHandle, AppContext, Context, Entity, Focusable, InteractiveElement, IntoElement, Modifiers, MouseButton,
    MouseDownEvent, MouseMoveEvent, MouseUpEvent, ParentElement, PlatformInput, Render, Styled, Window, div, point, px,
    size,
};
use scryne::{
    actions::OpenFile,
    fixture::{self, make_fixture},
    headless::Headless,
    panels::ProjectsPanel,
    workspace::projects::Projects,
};

/// Wraps the explorer and records the `OpenFile` actions that bubble out of it.
struct Harness {
    explorer: Entity<ProjectsPanel>,
    opened: Rc<RefCell<Vec<PathBuf>>>,
}

impl Render for Harness {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let opened = self.opened.clone();
        div()
            .size_full()
            .on_action(move |action: &OpenFile, _, _| opened.borrow_mut().push(action.path.clone()))
            .child(self.explorer.clone())
    }
}

struct Dev {
    h: Headless,
    window: AnyWindowHandle,
    explorer: Entity<ProjectsPanel>,
    shots: usize,
}

impl Dev {
    fn read<R>(&mut self, f: impl FnOnce(&ProjectsPanel) -> R) -> R {
        let explorer = self.explorer.clone();
        self.h.update(self.window, |_, cx| f(explorer.read(cx))).expect("window")
    }

    fn with<R>(&mut self, f: impl FnOnce(&mut ProjectsPanel, &mut Window, &mut Context<ProjectsPanel>) -> R) -> R {
        let explorer = self.explorer.clone();
        self.h.update(self.window, |window, cx| explorer.update(cx, |e, cx| f(e, window, cx))).expect("window")
    }

    /// Settle until the explorer has no listing in flight (or `max` passes).
    fn idle(&mut self, max: Duration) {
        let deadline = Instant::now() + max;
        loop {
            self.h.settle(self.window, Duration::from_millis(30));
            if !self.read(|e| e.is_loading()) || Instant::now() > deadline {
                break;
            }
        }
    }

    /// Settle until `cond` holds, failing after `max`.
    fn until(&mut self, what: &str, max: Duration, cond: impl Fn(&ProjectsPanel) -> bool) -> anyhow::Result<()> {
        let deadline = Instant::now() + max;
        while !self.read(&cond) {
            ensure!(Instant::now() < deadline, "timed out waiting for {what}");
            self.h.settle(self.window, Duration::from_millis(30));
        }
        Ok(())
    }

    fn shot(&mut self, name: &str) -> anyhow::Result<()> {
        self.shots += 1;
        let path = format!("trial-output/dev/explorer-{}-{name}.png", self.shots);
        self.h.settle(self.window, Duration::from_millis(50));
        self.h.screenshot(self.window, &path)?;
        println!("  saved {path}");
        Ok(())
    }

    fn key(&mut self, keystroke: &'static str) -> anyhow::Result<()> {
        self.h.key(self.window, keystroke)?;
        self.h.settle(self.window, Duration::from_millis(20));
        Ok(())
    }

    fn selected(&mut self) -> Option<PathBuf> {
        self.read(|e| e.selected_path().map(Path::to_path_buf))
    }

    /// Click visible row `row` (0 = first row below the header) `count` times
    /// in quick succession, as a real double-click would.
    fn click_row(&mut self, row: usize, count: usize) -> anyhow::Result<()> {
        // Header (30px) + list top padding (4px) + rows of 24px.
        let position = point(px(120.), px(30. + 4. + 24. * row as f32 + 12.));
        self.h.update(self.window, |window, cx| {
            window.dispatch_event(
                PlatformInput::MouseMove(MouseMoveEvent {
                    position,
                    pressed_button: None,
                    modifiers: Modifiers::default(),
                }),
                cx,
            );
        })?;
        for click_count in 1..=count {
            self.h.update(self.window, |window, cx| {
                let modifiers = Modifiers::default();
                let button = MouseButton::Left;
                window.dispatch_event(
                    PlatformInput::MouseDown(MouseDownEvent {
                        button,
                        position,
                        modifiers,
                        click_count,
                        first_mouse: false,
                    }),
                    cx,
                );
                window.dispatch_event(
                    PlatformInput::MouseUp(MouseUpEvent { button, position, modifiers, click_count }),
                    cx,
                );
            })?;
        }
        self.h.settle(self.window, Duration::from_millis(30));
        Ok(())
    }
}

fn main() -> anyhow::Result<()> {
    let started = Instant::now();
    let summary = make_fixture(Path::new("trial-output/dev/fixture"))?;
    let root = summary.root.clone();
    println!("fixture: {} files in {:.1?} (git repo: {})", summary.files, started.elapsed(), summary.git_repo);

    let mut h = Headless::new();
    let opened = Rc::new(RefCell::new(Vec::new()));
    let mut explorer = None;
    let window = h.open(size(px(340.), px(640.)), |window, cx| {
        let mut projects = Projects::new(None, Vec::new(), None);
        projects.open_path(&root);
        Projects::set_global(projects, cx);
        let e = ProjectsPanel::new(window, cx);
        explorer = Some(e.clone());
        cx.new(|_| Harness { explorer: e, opened: opened.clone() })
    })?;
    let explorer = explorer.context("explorer")?;
    let mut dev = Dev { h, window: window.into(), explorer, shots: 0 };

    // 1. First display lists only the folder.
    dev.idle(Duration::from_secs(2));
    let listings = dev.read(|e| e.listing_count());
    let rows = dev.read(|e| e.visible_row_count());
    println!("first display: {listings} listing(s), {rows} rows");
    ensure!(listings == 1, "expected exactly 1 listing at first display, got {listings}");
    // The project's row, the folder's own row, then 200 repos, docs/, and
    // the .scryne-fixture marker (only .git is hidden).
    ensure!(rows == fixture::REPO_COUNT + 4, "expected {} rows, got {rows}", fixture::REPO_COUNT + 4);
    let explorer = dev.explorer.clone();
    dev.h.update(dev.window, |window, cx| explorer.read(cx).focus_handle(cx).focus(window, cx))?;
    dev.key("down")?; // the project's row
    dev.key("down")?;
    ensure!(dev.selected().as_deref() == Some(root.as_path()), "down from the project selects the folder");
    dev.shot("root")?;

    // 2. Expand the Git repository and its source folders.
    let repo = root.join(fixture::GIT_REPO);
    for rel in ["", "src", "src/main", "src/main/java"] {
        let path = if rel.is_empty() { repo.clone() } else { repo.join(rel) };
        dev.with(|e, _, cx| e.expand_path(&path, cx));
        dev.idle(Duration::from_secs(2));
    }
    dev.with(|e, _, cx| e.select_path(&repo.join("src/main/java/App.java"), cx));
    ensure!(dev.read(|e| e.listing_count()) == 5, "expanding 4 folders should list 4 more");
    if summary.git_repo {
        git_status(&mut dev, &repo)?;
    }
    dev.shot("repo-001-git")?;

    // 3. The 5000-file directory, then scroll far down.
    let big = root.join(fixture::BIG_DIR);
    let before = dev.read(|e| e.listing_count());
    let t = Instant::now();
    dev.with(|e, _, cx| e.expand_path(big.parent().unwrap(), cx));
    dev.idle(Duration::from_secs(2));
    dev.with(|e, _, cx| e.expand_path(&big, cx));
    dev.idle(Duration::from_secs(5));
    let rows = dev.read(|e| e.visible_row_count());
    println!("big dir: {rows} visible rows after {:.1?}", t.elapsed());
    ensure!(dev.read(|e| e.listing_count()) == before + 2, "big dir should cost 2 listings");
    ensure!(rows > fixture::BIG_DIR_FILES, "big dir rows missing: {rows}");
    dev.with(|e, _, cx| e.select_path(&big.join("Generated00000.java"), cx));
    dev.shot("big-dir-expanded")?;
    // The 640 px window holds ~25 rows; only those are rendered.
    let rendered = dev.read(|e| e.last_rendered_rows());
    println!("virtualized: {rendered} of {rows} rows rendered");
    ensure!(rendered > 0 && rendered < 40, "expected about a viewport of rendered rows, got {rendered}");
    dev.with(|e, _, cx| e.scroll_by_rows(3000, cx));
    dev.shot("big-dir-scrolled")?;
    let top = dev.read(|e| e.scroll_top_row());
    let rendered = dev.read(|e| e.last_rendered_rows());
    println!("scrolled: top row {top}, {rendered} rows rendered");
    ensure!(top > 2500, "scroll did not move far: top row {top}");
    ensure!(rendered > 0 && rendered < 40, "scrolled: expected about a viewport of rendered rows, got {rendered}");

    // 4. Reveal a file under four unlisted ancestors.
    let target = root.join("repo-150/src/main/java/App.java");
    let before = dev.read(|e| e.listing_count());
    let t = Instant::now();
    dev.with(|e, window, cx| e.reveal(&target, window, cx));
    dev.until("reveal", Duration::from_secs(5), |e| e.selected_path() == Some(target.as_path()))?;
    let after = dev.read(|e| e.listing_count());
    println!("reveal: {} listing(s) in {:.1?}", after - before, t.elapsed());
    ensure!(after == before + 4, "reveal should list exactly 4 unlisted ancestors, listed {}", after - before);
    dev.shot("revealed")?;
    // Revealing again costs nothing.
    dev.with(|e, window, cx| e.reveal(&target, window, cx));
    ensure!(dev.read(|e| e.listing_count()) == after, "second reveal listed again");

    // 5. External changes: add, rename the selected file, delete; the
    //    selection follows the rename and expansion stays.
    let java = root.join("repo-150/src/main/java");
    let top_before = dev.read(|e| e.scroll_top_row());
    std::fs::write(java.join("Added.java"), "class Added {}\n")?;
    std::fs::write(root.join("repo-150/src/main/Zeta.txt"), "")?;
    std::fs::rename(&target, java.join("Main.java"))?;
    std::fs::remove_file(root.join("repo-150/pom.xml"))?;
    std::fs::create_dir(root.join("repo-150/src/main/java/util"))?;
    let renamed = java.join("Main.java");
    dev.until("watcher refresh", Duration::from_secs(5), |e| {
        let paths = e.visible_paths();
        paths.contains(&java.join("Added.java"))
            && paths.contains(&java.join("util"))
            && !paths.contains(&target)
            && !paths.iter().any(|p| p.ends_with("repo-150/pom.xml"))
    })?;
    let selected = dev.selected();
    println!("after external changes: selected {:?}, {} refresh(es)", selected, dev.read(|e| e.refresh_count()));
    ensure!(selected.as_deref() == Some(renamed.as_path()), "selection did not follow the rename: {selected:?}");
    ensure!(dev.read(|e| e.is_expanded(&java)), "expansion lost");
    ensure!(dev.read(|e| e.is_expanded(&big)), "big dir expansion lost");
    let top_after = dev.read(|e| e.scroll_top_row());
    println!("scroll top row {top_before} -> {top_after}");
    dev.shot("external-changes")?;

    // Delete the selected file: the selection moves to a neighbour.
    std::fs::remove_file(&renamed)?;
    dev.until("delete refresh", Duration::from_secs(5), |e| !e.visible_paths().contains(&renamed))?;
    let selected = dev.selected();
    println!("after deleting the selection: selected {selected:?}");
    ensure!(selected.as_ref().is_some_and(|p| p.starts_with(&java)), "selection lost: {selected:?}");

    // In one batch, delete the selected file and create one elsewhere: the
    // new entry may reuse the deleted node's id, but the selection must not
    // move to it (the deleted file had no siblings, so its folder is next).
    let docs150 = root.join("repo-150/docs");
    dev.with(|e, _, cx| e.expand_path(&docs150, cx));
    dev.idle(Duration::from_secs(2));
    ensure!(dev.with(|e, _, cx| e.select_path(&docs150.join("spec.md"), cx)), "select repo-150/docs/spec.md");
    std::fs::remove_file(docs150.join("spec.md"))?;
    std::fs::write(java.join("New.java"), "class New {}\n")?;
    dev.until("delete + create refresh", Duration::from_secs(5), |e| {
        let paths = e.visible_paths();
        paths.contains(&java.join("New.java")) && !paths.contains(&docs150.join("spec.md"))
    })?;
    let selected = dev.selected();
    println!("after deleting the selection and creating New.java: selected {selected:?}");
    ensure!(selected.as_deref() == Some(docs150.as_path()), "selection should move to the folder: {selected:?}");

    // 6. Keyboard navigation and Enter -> OpenFile.
    dev.with(|e, _, cx| e.select_path(&java.join("Added.java"), cx));
    dev.key("up")?;
    let up = dev.selected();
    dev.key("down")?;
    ensure!(dev.selected().as_deref() == Some(java.join("Added.java").as_path()), "up/down round trip");
    ensure!(up.as_deref() != Some(java.join("Added.java").as_path()), "up did not move");
    dev.key("enter")?;
    dev.h.settle(dev.window, Duration::from_millis(50));
    let got = opened.borrow().clone();
    println!("OpenFile dispatched: {got:?}");
    ensure!(got == vec![java.join("Added.java")], "Enter did not dispatch OpenFile");
    dev.key("left")?; // file -> parent folder
    ensure!(dev.selected().as_deref() == Some(java.as_path()), "left should move to the parent");
    dev.key("left")?; // collapse java/
    ensure!(!dev.read(|e| e.is_expanded(&java)), "left should collapse");
    dev.key("right")?; // expand again (already listed: no new listing)
    dev.key("right")?; // move to first child
    let child = dev.selected();
    ensure!(child.as_ref().is_some_and(|p| p.parent() == Some(java.as_path())), "right should descend: {child:?}");
    dev.key("home")?;
    ensure!(dev.selected().is_none() && dev.read(|e| e.selected_row()) == Some(0), "home selects the project's row");
    dev.key("pagedown")?;
    let pd = dev.read(|e| e.selected_row());
    println!("pagedown -> row {pd:?}");
    ensure!(pd.is_some_and(|r| r > 10), "pagedown");
    dev.key("end")?;
    let last = dev.read(|e| e.selected_row());
    ensure!(last == Some(dev.read(|e| e.visible_row_count()) - 1), "end");
    dev.shot("keyboard-end")?;
    dev.key("home")?;
    dev.shot("keyboard-home")?;

    // 7. Mouse: a click on a folder selects and expands it (one listing); a
    //    double-click on a file opens it.
    let docs = root.join("docs");
    let before = dev.read(|e| e.listing_count());
    dev.click_row(2, 1)?; // row 0 is the project, row 1 the folder itself
    dev.idle(Duration::from_secs(2));
    ensure!(dev.read(|e| e.is_expanded(&docs)), "click did not expand docs/");
    ensure!(dev.read(|e| e.listing_count()) == before + 1, "expanding docs/ should list once");
    dev.click_row(4, 1)?; // row 3 is docs/assets, row 4 docs/code.md
    let clicked = dev.selected();
    ensure!(clicked.as_deref() == Some(docs.join("code.md").as_path()), "single click selects: {clicked:?}");
    ensure!(opened.borrow().len() == 1, "single click must not open");
    dev.click_row(5, 2)?; // docs/crlf.md
    let got = opened.borrow().last().cloned();
    println!("double-click opened {got:?}");
    ensure!(got.as_deref() == Some(docs.join("crlf.md").as_path()), "double-click did not open crlf.md");
    dev.shot("mouse")?;

    // 8. Non-UTF-8 names (Linux): the row opens the real path, and a
    //    non-UTF-8 folder opens as a top-level node.
    #[cfg(unix)]
    {
        use std::{ffi::OsStr, os::unix::ffi::OsStrExt as _};
        let odd = docs.join(OsStr::from_bytes(b"caf\xe9.md"));
        std::fs::write(&odd, "# caf\u{e9}\n")?;
        dev.until("non-UTF-8 file listed", Duration::from_secs(5), |e| e.visible_paths().contains(&odd))?;
        ensure!(dev.with(|e, _, cx| e.select_path(&odd, cx)), "select the non-UTF-8 file");
        let explorer = dev.explorer.clone();
        dev.h.update(dev.window, |window, cx| explorer.read(cx).focus_handle(cx).focus(window, cx))?;
        dev.key("enter")?;
        dev.h.settle(dev.window, Duration::from_millis(50));
        let got = opened.borrow().last().cloned();
        println!("non-UTF-8 name opened {got:?}");
        ensure!(got.as_deref() == Some(odd.as_path()), "OpenFile should carry the real non-UTF-8 path");

        // Beside the fixture: a non-UTF-8 folder as a project item.
        let odd_root = root.parent().context("fixture parent")?.join(OsStr::from_bytes(b"folder-\xff"));
        std::fs::create_dir_all(&odd_root)?;
        dev.h.update(dev.window, |_, cx| {
            let projects = Projects::global(cx).context("projects")?;
            projects.update(cx, |projects, cx| {
                let first = projects.projects()[0].id;
                projects.add_items(first, [odd_root.clone()]);
                projects.changed(cx);
            });
            anyhow::Ok(())
        })??;
        dev.h.settle(dev.window, Duration::from_millis(50));
        let shown = dev.read(|e| e.folders());
        println!("non-UTF-8 folder listed: {}", shown.contains(&odd_root));
        ensure!(shown.contains(&odd_root), "a non-UTF-8 folder should open as a top-level node");
    }

    println!(
        "ok: {} listings, {} refreshes, {} watched dirs",
        dev.read(|e| e.listing_count()),
        dev.read(|e| e.refresh_count()),
        dev.read(|e| e.watched_count())
    );
    Ok(())
}

/// Git status marks in `repo` (repository root, listed and expanded) follow
/// an in-place write, staging, and a commit, without re-listing anything.
fn git_status(dev: &mut Dev, repo: &Path) -> anyhow::Result<()> {
    let letter = |dev: &mut Dev, rel: &str| dev.read(|e| e.git_status_letter(&repo.join(rel)));
    let marks =
        |e: &ProjectsPanel| ["README.md", "NOTES.md", "pom.xml"].map(|rel| e.git_status_letter(&repo.join(rel)));
    dev.until("initial git status", Duration::from_secs(5), |e| marks(e) == [Some("M"), Some("U"), None])?;
    let (listings, refreshes) = dev.read(|e| (e.listing_count(), e.refresh_count()));

    let t = Instant::now();
    std::fs::write(repo.join("pom.xml"), "<project><artifactId>edited</artifactId></project>\n")?;
    dev.until("git status after an in-place write", Duration::from_secs(5), |e| marks(e)[2] == Some("M"))?;
    println!("git: in-place write marked pom.xml M after {:.1?}", t.elapsed());

    let t = Instant::now();
    git(repo, &["add", "--all"])?;
    dev.until("git status after staging", Duration::from_secs(5), |e| marks(e)[1] == Some("A"))?;
    println!("git: staging marked NOTES.md A after {:.1?}", t.elapsed());

    let t = Instant::now();
    git(repo, &["commit", "--quiet", "--no-verify", "-m", "Commit from dev_explorer"])?;
    dev.until("git status after a commit", Duration::from_secs(5), |e| marks(e) == [None, None, None])?;
    println!("git: commit cleared the marks after {:.1?}", t.elapsed());
    ensure!(letter(dev, "src/main/java/App.java").is_none(), "App.java still marked after the commit");

    let after = dev.read(|e| (e.listing_count(), e.refresh_count()));
    ensure!(
        after == (listings, refreshes),
        "content and index changes re-listed: {:?} -> {after:?}",
        (listings, refreshes)
    );
    Ok(())
}

fn git(repo: &Path, args: &[&str]) -> anyhow::Result<()> {
    let out = Command::new("git").arg("-C").arg(repo).args(args).env("GIT_CONFIG_NOSYSTEM", "1").output()?;
    ensure!(out.status.success(), "git {}: {}", args.join(" "), String::from_utf8_lossy(&out.stderr).trim());
    Ok(())
}
