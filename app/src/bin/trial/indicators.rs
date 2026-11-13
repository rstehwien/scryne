//! Project indicators (spec 010 R6): fake agents in a project whose folder
//! is a Git repository. Each rank of R6.2 is made the project's strongest
//! in turn, weakest first, so most steps also show it beating the ones
//! before; each is read on the header expanded and collapsed.

use std::{path::Path, time::Duration};

use gpui_kit::{AppContext as _, Entity};
use scryne::{
    panels::ProjectsPanel,
    sessions::status::Status,
    workspace::{badges::Badge, projects::ProjectId},
};
use serde_json::{Value, json};

use crate::harness::{Trial, last_id};
use crate::inbox::{Agent, away, drawn, fake_agent, new_project, report};
use crate::repos::{explorer, git};

const AREA: &str = "indicators";
/// Long enough to be cut short: the name gives way, not the indicator.
const NAME: &str = "indicator-gamma-with-a-project-name-long-enough-to-be-cut-short-in-the-panel";

pub fn indicators(t: &mut Trial) -> anyhow::Result<()> {
    if t.shared.agent_key.is_empty()
        && let Some(panel) = t.panel_by_label("agent")
    {
        t.shared.agent_key = panel.key.to_string();
    }
    let base = t.out.join("indicators");
    let _ = std::fs::remove_dir_all(&base);
    let dir = base.join("gamma");
    std::fs::create_dir_all(&dir)?;
    let dir = dir.canonicalize()?;
    let made = git(&dir, &["init", "--quiet", "-b", "main"])
        && std::fs::write(dir.join("a.txt"), "one\n").is_ok()
        && git(&dir, &["add", "a.txt"])
        && git(&dir, &["commit", "--quiet", "--no-verify", "-m", "one"]);
    let e = explorer(t)?;
    let project = new_project(t, NAME, &dir);
    let agent = t.shared.agent_key.clone();
    t.app(|window, _| window.activate_window());
    t.focus_key(&agent);
    let c1 = fake_agent(t, "gamma-one", &dir, project)?;
    let c2 = fake_agent(t, "gamma-two", &dir, project)?;
    let c3 = fake_agent(t, "gamma-three", &dir, project)?;
    t.focus_key(&agent);
    away(t);
    // Only this project open, so its header stays on screen as the Inbox grows.
    let others: Vec<ProjectId> = t.app(|_, cx| {
        let e = e.read(cx);
        e.project_rows().into_iter().filter(|&other| other != project && e.is_project_expanded(other)).collect()
    });
    expand(t, &e, &others, false);
    let read = {
        let e = e.clone();
        let dir = dir.clone();
        t.wait_until(Duration::from_secs(10), move |t| t.h.cx.read_entity(&e, |e, _| e.repo_summary(&dir).is_some()))
            .is_some()
    };

    let result = (|| -> anyhow::Result<()> {
        ranks(t, &e, project, &dir, made && read, [&c1, &c2, &c3])?;
        Ok(())
    })();

    // Put things back.
    let _ = git(&dir, &["merge", "--abort"]);
    t.focus_key(&agent);
    for fake in [&c1, &c2, &c3] {
        crate::workspace::close_terminal(t, &fake.key)?;
    }
    expand(t, &e, &others, true);
    let projects = t.read(|ws, _| ws.projects().clone());
    t.app(|_, cx| {
        projects.update(cx, |p, cx| {
            p.remove(project);
            p.changed(cx);
        });
    });
    t.settle(200);
    result
}

fn expand(t: &mut Trial, e: &Entity<ProjectsPanel>, projects: &[ProjectId], expanded: bool) {
    t.app(|_, cx| {
        e.update(cx, |e, cx| {
            for &project in projects {
                e.set_project_expanded(project, expanded, cx);
            }
        });
    });
    t.settle(60);
}

/// What the project's indicator is now: the indicator, its tooltip, and
/// the name its drawn element must have.
fn wanted(t: &mut Trial, e: &Entity<ProjectsPanel>, project: ProjectId) -> Option<(String, String, String)> {
    let shown = t.app(|_, cx| e.read(cx).project_indicator(project, cx))?;
    let name = match shown.0 {
        scryne::panels::projects::indicator::Indicator::Badge(badge) => badge.name().to_string(),
        scryne::panels::projects::indicator::Indicator::Dot(_) => "dot".into(),
    };
    Some((format!("{:?}", shown.0), shown.1, name))
}

/// What the project's header drew: the badge's name or `dot`.
fn drawn_name(t: &mut Trial, project: ProjectId) -> Option<String> {
    let (badge, dot) = (format!("Name(\"badge-project:{project}:"), format!("Name(\"dot-project:{project}\")"));
    t.elements().into_iter().map(|e| last_id(&e)).find_map(|id| {
        if id == dot {
            return Some("dot".to_string());
        }
        id.strip_prefix(&badge).map(|name| name.trim_end_matches("\")").to_string())
    })
}

/// The header shows `want` (one of, by `Debug`) in the render after the
/// change, at its right edge, and the same once collapsed.
fn shows(t: &mut Trial, e: &Entity<ProjectsPanel>, project: ProjectId, want: &[&str]) -> (bool, Value) {
    let matches = |t: &mut Trial| -> (Option<(String, String, String)>, Option<String>) {
        (wanted(t, e, project), drawn_name(t, project))
    };
    let ok = |(model, drawn): &(Option<(String, String, String)>, Option<String>)| match model {
        Some((indicator, _, name)) => want.contains(&indicator.as_str()) && drawn.as_deref() == Some(name.as_str()),
        None => want.is_empty() && drawn.is_none(),
    };
    // R6.5: one render after the change that causes it.
    t.settle(0);
    let first = matches(t);
    let one_render = ok(&first);
    let expanded = one_render || t.wait_until(Duration::from_secs(5), |t| ok(&matches(t))).is_some();
    let now = matches(t);
    // R6.1: at the right edge, where the header buttons end; the name is cut short first.
    let edge = drawn(t, "explorer-refresh").map(|bounds| bounds.right());
    let at = drawn(t, &format!("project-indicator:{project}")).map(|bounds| bounds.right());
    let gap = edge.zip(at).map(|(edge, at)| f32::from(edge - at));
    let at_right = want.is_empty() || gap.is_some_and(|gap| (0. ..=48.).contains(&gap));
    expand(t, e, &[project], false);
    let collapsed = t.wait_until(Duration::from_secs(2), |t| ok(&matches(t))).is_some();
    let folded = matches(t);
    expand(t, e, &[project], true);
    let show = |(model, drawn): &(Option<(String, String, String)>, Option<String>)| json!({"indicator": model.as_ref().map(|m| &m.0), "tooltip": model.as_ref().map(|m| &m.1), "drawn": drawn});
    (
        one_render && expanded && at_right && collapsed,
        json!({"one_render": one_render, "first": show(&first), "expanded": show(&now), "gap_to_edge_px": gap, "at_right_edge": at_right,
               "collapsed": show(&folded), "collapsed_ok": collapsed}),
    )
}

fn check(t: &mut Trial, id: &str, description: &str, caused: bool, (pass, evidence): (bool, Value)) {
    t.check(id, AREA, description, Some(caused && pass), json!({"caused": caused, "header": evidence}));
}

/// Waits until the repository's summary satisfies `pred`.
fn wait_git(
    t: &mut Trial,
    e: &Entity<ProjectsPanel>,
    dir: &Path,
    pred: impl Fn(&scryne::panels::projects::RepoSummary) -> bool,
) -> bool {
    let (e, dir) = (e.clone(), dir.to_path_buf());
    t.wait_until(Duration::from_secs(10), move |t| {
        t.h.cx.read_entity(&e, |e, _| e.repo_summary(&dir).is_some_and(&pred))
    })
    .is_some()
}

/// Focus reads `fake`, then focus goes back to the agent.
fn read(t: &mut Trial, fake: &Agent) -> bool {
    t.focus_key(&fake.key);
    t.settle(1300);
    let agent = t.shared.agent_key.clone();
    t.focus_key(&agent);
    !t.h.cx.read_entity(&fake.s, |s, _| s.status().unread())
}

/// R6.1–R6.5: nothing, then each rank of R6.2 from 9 up to 1.
fn ranks(
    t: &mut Trial,
    e: &Entity<ProjectsPanel>,
    project: ProjectId,
    dir: &Path,
    ready: bool,
    [c1, c2, c3]: [&Agent; 3],
) -> anyhow::Result<()> {
    let header = "on its project's header, at its right edge before the focus-mode icon, in the render after the change, and the same once the project is collapsed";
    let none = shows(t, e, project, &[]);
    check(
        t,
        "indicator.none",
        "A project whose sessions show no badge and whose repository is clean has no indicator, expanded or collapsed (R6.3)",
        ready,
        none,
    );

    let caused = report(t, c1, "state=working", Status::Working);
    let shown = shows(t, e, project, &["Badge(Working)"]);
    check(t, "indicator.rank-9", &format!("A working agent's grey ring shows {header}"), caused, shown);

    let caused = report(t, c2, "state=done", Status::Done) && read(t, c2);
    let shown = shows(t, e, project, &["Badge(DoneRead)"]);
    check(
        t,
        "indicator.rank-8",
        &format!("A read `done` agent's green outline beats a working agent, {header}"),
        caused,
        shown,
    );

    let caused = std::fs::write(dir.join("a.txt"), "two\n").is_ok() && wait_git(t, e, dir, |s| s.unstaged > 0);
    let shown = shows(t, e, project, &["Dot(File(Modified))"]);
    check(t, "indicator.rank-7", &format!("A modified file's Git dot beats a read `done`, {header}"), caused, shown);

    // `done` is left only by typing, working or blocked (spec 006 R2.1).
    let caused =
        report(t, c2, "state=working", Status::Working) && report(t, c2, "state=error", Status::Error) && read(t, c2);
    let shown = shows(t, e, project, &["Badge(ErrorRead)"]);
    check(
        t,
        "indicator.rank-6",
        &format!("A read `error`'s red outline beats a changed folder, {header}"),
        caused,
        shown,
    );

    t.write(&c1.s, "printf '\\a'\n");
    let caused = {
        let s = c1.s.clone();
        t.wait_until(Duration::from_secs(5), move |t| t.h.cx.read_entity(&s, |s, _| s.status().unread())).is_some()
    };
    let shown = shows(t, e, project, &["Badge(Unread)"]);
    check(
        t,
        "indicator.rank-5",
        &format!("A working agent's bell, unread, gives the blue dot, which beats a read `error`, {header}"),
        caused,
        shown,
    );

    let caused = report(t, c3, "state=done", Status::Done);
    let shown = shows(t, e, project, &["Badge(DoneUnread)"]);
    check(
        t,
        "indicator.rank-4",
        &format!("An unread `done`'s green check beats the blue dot, {header}"),
        caused,
        shown,
    );

    let branch = "trial-indicator";
    let write = |text: &str| std::fs::write(dir.join("b.txt"), text).is_ok();
    let made = git(dir, &["checkout", "--quiet", "-b", branch])
        && write("theirs\n")
        && git(dir, &["add", "b.txt"])
        && git(dir, &["commit", "--quiet", "--no-verify", "-m", "theirs"])
        && git(dir, &["checkout", "--quiet", "-"])
        && write("ours\n")
        && git(dir, &["add", "b.txt"])
        && git(dir, &["commit", "--quiet", "--no-verify", "-m", "ours"]);
    // The merge fails: that is the conflict.
    let merged = git(dir, &["merge", "--quiet", "--no-edit", branch]);
    let caused = made && !merged && wait_git(t, e, dir, |s| s.operation.is_some());
    let shown = shows(t, e, project, &["Dot(Operation)", "Dot(File(Conflict))"]);
    check(
        t,
        "indicator.rank-3",
        &format!("A merge conflict's red dot beats an unread `done`, {header}"),
        caused,
        shown,
    );

    let caused = report(t, c1, "state=error", Status::Error);
    let shown = shows(t, e, project, &["Badge(ErrorUnread)"]);
    check(
        t,
        "indicator.rank-2",
        &format!("An unread `error`'s red circle beats a merge conflict, {header}"),
        caused,
        shown,
    );

    let caused = report(t, c3, "state=blocked:kind=permission", Status::NeedsPermission);
    let shown = shows(t, e, project, &["Badge(NeedsPermission)"]);
    let drawn_badge = drawn(t, &format!("badge-project:{project}:{}", Badge::NeedsPermission.name())).is_some();
    let tooltip = wanted(t, e, project).map(|(_, tooltip, _)| tooltip);
    check(
        t,
        "indicator.rank-1",
        &format!("A blocked agent's amber badge beats an unread `error`, {header}"),
        caused,
        shown,
    );

    // The folder is still conflicted and modified: the blocked agent wins.
    let changed = t.h.cx.read_entity(e, |e, _| e.repo_summary(dir).map(|s| (s.operation.is_some(), s.unstaged > 0)));
    let want = "3 need you, 1 repository changed";
    t.check(
        "indicator.blocked-beats-git",
        AREA,
        "With its folder's repository mid-merge with a conflict and a modified file, a project with a blocked agent shows the amber badge, and its tooltip words the counts",
        Some(caused && changed == Some((true, true)) && drawn_badge && tooltip.as_deref() == Some(want)),
        json!({"repository": format!("{changed:?}"), "amber_drawn": drawn_badge, "tooltip": tooltip, "want_tooltip": want}),
    );
    let shot = t.shot("indicator-blocked");
    t.check_shot(
        "indicator.shot",
        AREA,
        "A screenshot of the project header's amber indicator, its long name cut short, for the owner's eye",
        Some(drawn_badge),
        json!({}),
        shot,
    );
    Ok(())
}
