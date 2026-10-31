//! New session: which directory it offers first, and where a session opens.

use std::path::{Path, PathBuf};

use gpui_kit::component::dock::DockPlacement;

use crate::config::{Area, Profile, ProfileKind};

/// The directory New session offers first: the folder selected in the
/// Explorer (a selected file's folder), else the focused session's start
/// directory, else the first workspace folder, else `home`. Directories that
/// no longer exist are skipped.
pub fn default_dir(selected: Option<&Path>, focused_cwd: Option<&Path>, folders: &[PathBuf], home: &Path) -> PathBuf {
    let selected = selected.and_then(|path| if path.is_file() { path.parent() } else { Some(path) });
    [selected, focused_cwd]
        .into_iter()
        .flatten()
        .chain(folders.iter().map(PathBuf::as_path))
        .find(|dir| dir.is_dir())
        .unwrap_or(home)
        .to_path_buf()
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
    fn the_default_dir_is_the_selection_then_the_session_then_the_first_folder_then_home() {
        let root = std::env::temp_dir().join(format!("scryne-new-session-{}", std::process::id()));
        let (repo, other, home) = (root.join("repo"), root.join("other"), root.join("home"));
        for dir in [&repo, &other, &home] {
            std::fs::create_dir_all(dir).unwrap();
        }
        let file = repo.join("README.md");
        std::fs::write(&file, "").unwrap();
        let gone = root.join("gone");
        let folders = [gone.clone(), other.clone()];

        assert_eq!(default_dir(Some(&repo), Some(&home), &folders, &home), repo);
        assert_eq!(default_dir(Some(&file), Some(&home), &folders, &home), repo);
        assert_eq!(default_dir(None, Some(&repo), &folders, &home), repo);
        assert_eq!(default_dir(Some(&gone), Some(&gone), &folders, &home), other);
        assert_eq!(default_dir(None, None, &[], &home), home);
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
