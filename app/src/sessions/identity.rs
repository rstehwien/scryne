//! How a session is told apart: its icon, its label, and the suffix that
//! separates two sessions with the same label.

use std::path::{Path, PathBuf};

use gpui_kit::{Hsla, SharedString, rgb};

use super::ShellSpec;
use crate::config::Profile;

/// A bundled glyph: its name in `icon` settings and its SVG. The
/// glyphs are Lucide's (ISC licence, `assets/icons/agents/LICENSE-LUCIDE`).
const GLYPHS: [(&str, &[u8]); 9] = [
    ("terminal", include_bytes!("../../assets/icons/agents/square-terminal.svg")),
    ("server", include_bytes!("../../assets/icons/agents/server.svg")),
    ("tunnel", include_bytes!("../../assets/icons/agents/cable.svg")),
    ("database", include_bytes!("../../assets/icons/agents/database.svg")),
    ("claude", include_bytes!("../../assets/icons/agents/sparkle.svg")),
    ("codex", include_bytes!("../../assets/icons/agents/code-xml.svg")),
    ("copilot", include_bytes!("../../assets/icons/agents/plane.svg")),
    ("pi", include_bytes!("../../assets/icons/agents/pi.svg")),
    ("antigravity", include_bytes!("../../assets/icons/agents/orbit.svg")),
];

/// Where a session's icon comes from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum IconSource {
    /// A bundled glyph, by its `icon` name.
    Glyph(&'static str),
    /// An SVG file.
    File(PathBuf),
}

impl IconSource {
    /// The SVG to draw. An unreadable file draws the terminal glyph.
    pub fn svg(&self) -> std::borrow::Cow<'static, [u8]> {
        match self {
            Self::Glyph(name) => glyph(name).unwrap_or(GLYPHS[0].1).into(),
            Self::File(path) => match std::fs::read(path) {
                Ok(bytes) => bytes.into(),
                Err(_) => GLYPHS[0].1.into(),
            },
        }
    }
}

fn glyph(name: &str) -> Option<&'static [u8]> {
    GLYPHS.iter().find(|(known, _)| *known == name).map(|(_, svg)| *svg)
}

/// The icon `value` names: a bundled glyph, or a path to an SVG file (`~`
/// is the home directory). An unknown name is the terminal glyph.
pub fn icon_source(value: &str) -> IconSource {
    if let Some((name, _)) = GLYPHS.iter().find(|(name, _)| *name == value) {
        return IconSource::Glyph(name);
    }
    if value.contains('/') || value.ends_with(".svg") {
        let path = match value.strip_prefix("~/") {
            Some(rest) => crate::paths::home().join(rest),
            None => PathBuf::from(value),
        };
        return IconSource::File(path);
    }
    IconSource::Glyph("terminal")
}

/// A session's icon: its own setting, else its profile's, else the
/// terminal glyph.
pub fn icon(spec: &ShellSpec) -> IconSource {
    icon_for(spec, None)
}

/// [`icon`], with the glyph of the agent that reported itself (OSC 7501
/// `app`) before the terminal glyph.
pub fn icon_for(spec: &ShellSpec, app: Option<&str>) -> IconSource {
    let profile = spec.profile.as_ref().and_then(|p| p.profile.icon.as_deref());
    match spec.icon.as_deref().or(profile) {
        Some(icon) => icon_source(icon),
        None => app.and_then(app_glyph).map_or(IconSource::Glyph("terminal"), IconSource::Glyph),
    }
}

/// The agent glyphs, by the names a report's `app` and an `icon` use.
const AGENT_GLYPHS: [&str; 5] = ["claude", "codex", "copilot", "pi", "antigravity"];

/// The bundled glyph of an agent that named itself `app`.
pub fn app_glyph(app: &str) -> Option<&'static str> {
    AGENT_GLYPHS.into_iter().find(|name| name.eq_ignore_ascii_case(app))
}

/// Whether `profile`'s icon is the glyph of the agent `app`.
pub fn icon_matches_app(profile: &Profile, app: &str) -> bool {
    let (Some(icon), Some(glyph)) = (profile.icon.as_deref(), app_glyph(app)) else { return false };
    icon_source(icon) == IconSource::Glyph(glyph)
}

/// A profile's icon, else the terminal glyph.
pub fn profile_icon(profile: &Profile) -> IconSource {
    profile.icon.as_deref().map_or(IconSource::Glyph("terminal"), icon_source)
}

/// The profile's `color` as a tint (see [`color`]).
pub fn tint(spec: &ShellSpec) -> Option<Hsla> {
    color(spec.profile.as_ref()?.profile.color.as_deref()?)
}

/// A `color` setting: `#rgb`, `#rrggbb` or a colour name.
pub fn color(value: &str) -> Option<Hsla> {
    let color = value.trim().to_ascii_lowercase();
    let hex = match color.as_str() {
        "red" => 0xef4444,
        "orange" => 0xf97316,
        "amber" => 0xf59e0b,
        "yellow" => 0xeab308,
        "green" => 0x22c55e,
        "teal" => 0x14b8a6,
        "cyan" => 0x06b6d4,
        "blue" => 0x3b82f6,
        "indigo" => 0x6366f1,
        "purple" => 0xa855f7,
        "pink" => 0xec4899,
        "gray" | "grey" => 0x6b7280,
        hex => {
            let digits = hex.strip_prefix('#')?;
            let digits = match digits.len() {
                3 => digits.chars().flat_map(|c| [c, c]).collect(),
                6 => digits.to_string(),
                _ => return None,
            };
            u32::from_str_radix(&digits, 16).ok()?
        }
    };
    Some(rgb(hex).into())
}

/// A session's label: the name the owner typed, else the title the program
/// set (OSC 0/2), else the `title` an agent reported (OSC 7501), else the
/// profile's `label`, else the program the session runs (the first word of
/// its `command`, or its shell).
pub fn label(spec: &ShellSpec, program_title: Option<&str>, report_title: Option<&str>) -> SharedString {
    if !spec.title.is_empty() {
        return spec.title.clone();
    }
    for title in [program_title, report_title].into_iter().flatten() {
        if !title.trim().is_empty() {
            return title.to_string().into();
        }
    }
    let profile = spec.profile.as_ref().map(|p| &p.profile);
    if let Some(label) = profile.and_then(|p| p.label.as_deref()).filter(|label| !label.is_empty()) {
        return label.to_string().into();
    }
    let command = profile.and_then(|p| p.command.as_deref()).and_then(|command| command.split_whitespace().next());
    let program = command.map_or_else(|| spec.resolved_program(), str::to_string);
    file_name(&program).into()
}

/// The file name of a program path (either separator, so Windows paths work).
fn file_name(program: &str) -> String {
    program.rsplit(['/', '\\']).next().unwrap_or(program).to_string()
}

/// The tab's tooltip: the session's status and where it came from (see
/// [`super::status::describe`]), the profile, the directory, and the
/// session's `project` (its name).
pub fn tooltip(spec: &ShellSpec, project: Option<&str>, status: Option<&str>) -> String {
    let profile = spec.profile.as_ref().map_or("no profile", |p| p.name.as_str());
    let cwd = spec.cwd.as_ref().map(|cwd| cwd.display().to_string());
    [status.map(str::to_string), Some(profile.to_string()), cwd, project.map(str::to_string)]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join(" · ")
}

/// The repository holding `dir`: the nearest directory with a `.git`, else
/// `dir` itself.
pub fn repo_name(dir: &Path) -> Option<String> {
    let repo = dir.ancestors().find(|dir| dir.join(".git").exists()).unwrap_or(dir);
    repo.file_name().map(|name| name.to_string_lossy().into_owned())
}

/// What to append to each of these labels so that equal labels differ: the
/// repository name, then a number when that is not enough. `None` for a
/// label nobody else has.
pub fn suffixes(entries: &[(SharedString, Option<String>)]) -> Vec<Option<String>> {
    entries
        .iter()
        .enumerate()
        .map(|(ix, (label, repo))| {
            let same_label = |other: &(SharedString, Option<String>)| other.0 == *label;
            if entries.iter().filter(|other| same_label(other)).count() < 2 {
                return None;
            }
            let same = |other: &(SharedString, Option<String>)| same_label(other) && other.1 == *repo;
            let twins = entries.iter().filter(|other| same(other)).count();
            let nth = entries[..ix].iter().filter(|other| same(other)).count() + 1;
            match (repo, twins) {
                (Some(repo), 1) => Some(repo.clone()),
                (Some(repo), _) => Some(format!("{repo} {nth}")),
                (None, _) => Some(nth.to_string()),
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;
    use crate::sessions::launch::SessionProfile;

    fn spec(title: &str, profile: Option<Profile>) -> ShellSpec {
        ShellSpec {
            title: title.to_string().into(),
            program: Some("/usr/bin/zsh".into()),
            profile: profile.map(|profile| SessionProfile { name: "p".into(), profile }),
            ..Default::default()
        }
    }

    #[test]
    fn the_label_is_the_typed_name_then_the_title_then_the_profile_then_the_program() {
        let profile = Profile { label: Some("Claude".into()), command: Some("claude --resume x".into()), ..Default::default() };
        assert_eq!(label(&spec("mine", Some(profile.clone())), Some("osc"), None), "mine");
        assert_eq!(label(&spec("", Some(profile.clone())), Some("osc"), None), "osc");
        assert_eq!(label(&spec("", Some(profile.clone())), Some("  "), None), "Claude");
        let unlabelled = Profile { label: None, ..profile };
        assert_eq!(label(&spec("", Some(unlabelled)), None, None), "claude");
        assert_eq!(label(&spec("", None), None, None), "zsh");
    }

    #[test]
    fn a_reported_title_comes_after_the_programs_and_before_the_profiles() {
        let profile = Profile { label: Some("Claude".into()), ..Default::default() };
        let with = |name: &str| spec(name, Some(profile.clone()));
        assert_eq!(label(&with("mine"), Some("osc"), Some("reported")), "mine");
        assert_eq!(label(&with(""), Some("osc"), Some("reported")), "osc");
        assert_eq!(label(&with(""), None, Some("reported")), "reported");
        assert_eq!(label(&with(""), Some(" "), Some("reported")), "reported");
        assert_eq!(label(&with(""), None, Some(" ")), "Claude");
    }

    #[test]
    fn a_reported_agent_has_its_glyph_unless_the_session_or_profile_has_an_icon() {
        let none = spec("", None);
        assert_eq!(icon_for(&none, Some("claude")), IconSource::Glyph("claude"));
        assert_eq!(icon_for(&none, Some("Codex")), IconSource::Glyph("codex"));
        assert_eq!(icon_for(&none, Some("pi")), IconSource::Glyph("pi"));
        assert_eq!(icon_for(&none, Some("unheard-of")), IconSource::Glyph("terminal"));
        assert_eq!(icon_for(&none, Some("server")), IconSource::Glyph("terminal"), "only the agents' glyphs");
        assert_eq!(icon_for(&none, None), IconSource::Glyph("terminal"));
        let profile = Profile { icon: Some("server".into()), ..Default::default() };
        assert_eq!(icon_for(&spec("", Some(profile)), Some("claude")), IconSource::Glyph("server"));
        let own = ShellSpec { icon: Some("codex".into()), ..none };
        assert_eq!(icon_for(&own, Some("claude")), IconSource::Glyph("codex"));
        let claude = Profile { icon: Some("claude".into()), ..Default::default() };
        assert!(icon_matches_app(&claude, "claude"));
        assert!(icon_matches_app(&claude, "CLAUDE"));
        assert!(!icon_matches_app(&claude, "codex"));
        assert!(!icon_matches_app(&Profile::default(), "claude"));
        assert!(!icon_matches_app(&Profile { icon: Some("terminal".into()), ..Default::default() }, "terminal"));
    }

    #[test]
    fn the_icon_is_the_sessions_then_the_profiles_then_the_terminal() {
        let profile = Profile { icon: Some("claude".into()), ..Default::default() };
        assert_eq!(icon(&spec("", Some(profile.clone()))), IconSource::Glyph("claude"));
        let own = ShellSpec { icon: Some("codex".into()), ..spec("", Some(profile)) };
        assert_eq!(icon(&own), IconSource::Glyph("codex"));
        assert_eq!(icon(&spec("", None)), IconSource::Glyph("terminal"));
        assert_eq!(profile_icon(&Profile { icon: Some("server".into()), ..Default::default() }), IconSource::Glyph("server"));
        assert_eq!(profile_icon(&Profile::default()), IconSource::Glyph("terminal"));
        assert_eq!(icon_source("nonsense"), IconSource::Glyph("terminal"));
        assert_eq!(icon_source("/icons/devbox.svg"), IconSource::File(PathBuf::from("/icons/devbox.svg")));
        assert_eq!(icon_source("~/devbox.svg"), IconSource::File(crate::paths::home().join("devbox.svg")));
        // Every bundled name has its glyph.
        for (name, svg) in GLYPHS {
            assert_eq!(icon_source(name).svg().as_ref(), svg);
            assert!(std::str::from_utf8(svg).unwrap().contains("<svg"));
        }
        assert_eq!(IconSource::File("/missing.svg".into()).svg().as_ref(), GLYPHS[0].1);
    }

    #[test]
    fn the_tooltip_is_the_profile_the_directory_and_the_project() {
        let mut spec = spec("", Some(Profile::default()));
        spec.cwd = Some("/w/api".into());
        assert_eq!(tooltip(&spec, Some("B"), None), "p · /w/api · B");
        assert_eq!(tooltip(&spec, None, None), "p · /w/api");
        assert_eq!(tooltip(&spec, None, Some("Done (inferred)")), "Done (inferred) · p · /w/api");
        spec.profile = None;
        assert_eq!(tooltip(&spec, Some("B"), None), "no profile · /w/api · B");
        spec.cwd = None;
        assert_eq!(tooltip(&spec, Some("B"), None), "no profile · B");
    }

    #[test]
    fn the_repository_is_the_nearest_folder_with_git() {
        let root = std::env::temp_dir().join(format!("scryne-identity-{}", std::process::id()));
        let repo = root.join("api");
        std::fs::create_dir_all(repo.join(".git")).unwrap();
        std::fs::create_dir_all(repo.join("src/deep")).unwrap();
        assert_eq!(repo_name(&repo.join("src/deep")).as_deref(), Some("api"));
        let plain = root.join("plain");
        std::fs::create_dir_all(&plain).unwrap();
        assert_eq!(repo_name(&plain).as_deref(), Some("plain"));
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn colours_are_hex_or_named() {
        let tinted = |color: &str| tint(&spec("", Some(Profile { color: Some(color.into()), ..Default::default() })));
        let red: Hsla = rgb(0xff0000).into();
        assert_eq!(tinted("#ff0000"), Some(red));
        assert_eq!(tinted("#F00"), Some(red));
        assert_eq!(tinted("Orange"), Some(rgb(0xf97316).into()));
        assert_eq!(tinted("#12345"), None);
        assert_eq!(tinted("nope"), None);
        assert_eq!(tint(&spec("", None)), None);
    }

    #[test]
    fn equal_labels_get_the_repository_then_a_number() {
        let entry = |label: &str, repo: Option<&str>| (SharedString::from(label.to_string()), repo.map(str::to_string));
        let got = suffixes(&[
            entry("claude", Some("api")),
            entry("claude", Some("web")),
            entry("shell", Some("api")),
            entry("codex", Some("api")),
            entry("codex", Some("api")),
            entry("logs", None),
            entry("logs", None),
        ]);
        let want: Vec<Option<String>> = [
            Some("api"),
            Some("web"),
            None,
            Some("api 1"),
            Some("api 2"),
            Some("1"),
            Some("2"),
        ]
        .into_iter()
        .map(|s| s.map(str::to_string))
        .collect();
        assert_eq!(got, want);
    }
}
