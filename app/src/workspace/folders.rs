//! Paths as the workspace shows them: relative to the project item (a
//! folder or file) holding them. Fed by every project's items (see
//! [`super::projects::Projects::paths`]).

use std::path::{Path, PathBuf};

/// The item holding `path`: the deepest, when items nest.
pub fn folder_of<'a>(path: &Path, folders: &'a [PathBuf]) -> Option<&'a PathBuf> {
    folders.iter().filter(|folder| path.starts_with(folder)).max_by_key(|folder| folder.components().count())
}

/// `path` as the workspace shows it: relative to its item, after the
/// item's name when there are several items. A path outside every item is
/// shown whole.
pub fn display_path(path: &Path, folders: &[PathBuf]) -> String {
    let Some(folder) = folder_of(path, folders) else {
        return path.display().to_string();
    };
    let rest = path.strip_prefix(folder).unwrap_or(path);
    let name = folder.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default();
    match (folders.len(), rest.as_os_str().is_empty()) {
        (1, true) => path.display().to_string(),
        (1, false) => rest.display().to_string(),
        (_, true) => name,
        (_, false) => format!("{name}/{}", rest.display()),
    }
}

#[cfg(test)]
mod tests {
    use std::path::{Path, PathBuf};

    use super::{display_path, folder_of};

    fn paths(names: &[&str]) -> Vec<PathBuf> {
        names.iter().map(PathBuf::from).collect()
    }

    #[test]
    fn folder_of_picks_the_deepest() {
        let folders = paths(&["/w", "/w/inner", "/x"]);
        assert_eq!(folder_of(Path::new("/w/inner/f"), &folders), Some(&folders[1]));
        assert_eq!(folder_of(Path::new("/w/f"), &folders), Some(&folders[0]));
        assert_eq!(folder_of(Path::new("/wx/f"), &folders), None);
    }

    #[test]
    fn paths_show_relative_to_their_folder() {
        let one = paths(&["/w/repo"]);
        assert_eq!(display_path(Path::new("/w/repo/src/a.rs"), &one), "src/a.rs");
        assert_eq!(display_path(Path::new("/elsewhere/a.rs"), &one), "/elsewhere/a.rs");
        let two = paths(&["/w/repo", "/w/other"]);
        assert_eq!(display_path(Path::new("/w/other/README.md"), &two), "other/README.md");
        assert_eq!(display_path(Path::new("/w/other"), &two), "other");
    }
}
