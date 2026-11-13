//! New session: which project a session joins, which directory it offers
//! first, and where a session opens.

use std::path::{Path, PathBuf};

use gpui_kit::component::dock::DockPlacement;

use super::projects::ProjectId;
use crate::config::{Area, Profile, ProfileKind};

/// What a new session is started from (spec R4.1).
#[derive(Clone, Copy, Debug, Default)]
pub struct Origin<'a> {
    /// From a row's menu, or with the Projects panel focused.
    pub from_panel: bool,
    /// The selected row's project, and its path for a folder or file row.
    pub row: Option<(ProjectId, Option<&'a Path>)>,
    /// The focused session's project and start directory.
    pub session: Option<(ProjectId, Option<&'a Path>)>,
}

/// The project a new session joins and the directory it offers first.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Target {
    /// `None` when there is no project: the session then gets one named
    /// after its start directory.
    pub project: Option<ProjectId>,
    pub dir: PathBuf,
}

/// Spec R4.1's project and R4.2's directory: the selected row with the
/// panel focused, else the focused session, else the selected row, else the
/// `first` project. The row's folder (a file's folder) or the session's
/// start directory comes first; else, or when it is gone, the project's
/// first folder (a file item's folder) that exists; else `home`.
pub fn target(
    origin: Origin,
    first: Option<ProjectId>,
    items: impl Fn(ProjectId) -> Vec<PathBuf>,
    home: &Path,
) -> Target {
    let (project, offered) = match origin {
        Origin { from_panel: true, row: Some(row), .. } => (Some(row.0), row.1),
        Origin { session: Some(session), .. } => (Some(session.0), session.1),
        Origin { row: Some(row), .. } => (Some(row.0), row.1),
        _ => (first, None),
    };
    let folder =
        |path: &Path| if path.is_file() { path.parent().map(Path::to_path_buf) } else { Some(path.to_path_buf()) };
    let offered = offered.and_then(folder).filter(|dir| dir.is_dir());
    let first_folder = || project.map(&items)?.iter().filter_map(|item| folder(item)).find(|dir| dir.is_dir());
    let dir = offered.or_else(first_folder).unwrap_or_else(|| home.to_path_buf());
    Target { project, dir }
}

/// Spec 009 R5.2: the folder an agent starts in without the directory step,
/// when the project's only item is a folder that exists. Any other shape,
/// including a folder that has gone, asks.
pub fn single_folder(items: &[PathBuf]) -> Option<PathBuf> {
    match items {
        [only] if only.is_dir() => Some(only.clone()),
        _ => None,
    }
}

/// Where a session from `profile` opens: its `area`, else the center for an
/// agent and the bottom area for anything else.
pub fn placement(profile: Option<&Profile>) -> DockPlacement {
    match profile.and_then(|profile| profile.area) {
        Some(Area::Center) => DockPlacement::Center,
        Some(Area::Left) => DockPlacement::Left,
        Some(Area::Right) => DockPlacement::Right,
        Some(Area::Bottom) => DockPlacement::Bottom,
        None if profile.is_some_and(|profile| profile.kind() == ProfileKind::Agent) => DockPlacement::Center,
        None => DockPlacement::Bottom,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_project_and_directory_follow_the_panel_then_the_session_then_the_selection() {
        let root = std::env::temp_dir().join(format!("scryne-new-session-{}", std::process::id()));
        let (a_dir, b_dir, b_sub, home) = (root.join("a"), root.join("b"), root.join("b/sub"), root.join("home"));
        for dir in [&a_dir, &b_sub, &home] {
            std::fs::create_dir_all(dir).unwrap();
        }
        let b_file = b_dir.join("README.md");
        std::fs::write(&b_file, "").unwrap();
        let gone = root.join("gone");
        // A (1) holds a gone folder, then `a`; B (2) holds a file, then `b`.
        let items = |project: ProjectId| match project {
            1 => vec![gone.clone(), a_dir.clone()],
            2 => vec![b_file.clone(), b_dir.clone()],
            _ => Vec::new(),
        };
        let target = |origin: Origin, first: Option<ProjectId>| super::target(origin, first, items, &home);
        let row = Some((2, Some(b_sub.as_path())));
        let session = Some((1, Some(a_dir.as_path())));

        // A row decides with the panel focused (or from its menu).
        assert_eq!(
            target(Origin { from_panel: true, row, session }, Some(1)),
            Target { project: Some(2), dir: b_sub.clone() }
        );
        // Else the focused session, with its start directory.
        assert_eq!(
            target(Origin { from_panel: false, row, session }, Some(1)),
            Target { project: Some(1), dir: a_dir.clone() }
        );
        // Else the selected row; a selected file offers its folder.
        let file_row = Some((2, Some(b_file.as_path())));
        assert_eq!(
            target(Origin { row: file_row, ..Origin::default() }, Some(1)),
            Target { project: Some(2), dir: b_dir.clone() }
        );
        // A project or session row offers its project's first folder (a
        // file item's folder).
        assert_eq!(
            target(Origin { row: Some((2, None)), ..Origin::default() }, Some(1)),
            Target { project: Some(2), dir: b_dir.clone() }
        );
        // A gone directory falls back the same way, skipping gone items.
        let gone_session = Some((1, Some(gone.as_path())));
        assert_eq!(
            target(Origin { session: gone_session, ..Origin::default() }, Some(2)),
            Target { project: Some(1), dir: a_dir.clone() }
        );
        // Else the first project; with none, a new one, from home.
        assert_eq!(target(Origin::default(), Some(1)), Target { project: Some(1), dir: a_dir.clone() });
        assert_eq!(target(Origin::default(), None), Target { project: None, dir: home.clone() });
        assert_eq!(
            target(Origin { row: Some((3, None)), ..Origin::default() }, Some(1)),
            Target { project: Some(3), dir: home.clone() }
        );
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn only_a_project_of_one_existing_folder_skips_the_directory_step() {
        let root = std::env::temp_dir().join(format!("scryne-single-folder-{}", std::process::id()));
        let (one, two) = (root.join("one"), root.join("two"));
        std::fs::create_dir_all(&one).unwrap();
        std::fs::create_dir_all(&two).unwrap();
        let file = one.join("notes.md");
        std::fs::write(&file, "").unwrap();
        let gone = root.join("gone");
        assert_eq!(single_folder(std::slice::from_ref(&one)), Some(one.clone()));
        assert_eq!(single_folder(&[one.clone(), two.clone()]), None, "two folders");
        assert_eq!(single_folder(std::slice::from_ref(&file)), None, "a file only");
        assert_eq!(single_folder(&[one.clone(), file.clone()]), None, "a folder and a file");
        assert_eq!(single_folder(std::slice::from_ref(&gone)), None, "a folder that has gone");
        assert_eq!(single_folder(&[]), None, "no items");
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn a_session_opens_in_its_area_else_agents_center_else_bottom() {
        let profile = |area: Option<Area>, agent: bool| Profile {
            area,
            agent,
            command: agent.then(|| "claude".to_string()),
            ..Default::default()
        };
        assert_eq!(placement(Some(&profile(Some(Area::Right), false))), DockPlacement::Right);
        assert_eq!(placement(Some(&profile(Some(Area::Bottom), true))), DockPlacement::Bottom);
        assert_eq!(placement(Some(&profile(None, true))), DockPlacement::Center);
        assert_eq!(placement(Some(&profile(None, false))), DockPlacement::Bottom);
        assert_eq!(placement(None), DockPlacement::Bottom);
    }
}
