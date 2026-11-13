//! The Browser Preview's rules, apart from any engine (spec 009 R3): which
//! addresses it opens, where a page may navigate, and when its native view
//! may be on screen.

use std::time::{Duration, Instant};

use gpui_kit::Anchor;
use url::Url;

/// Key contexts of the application overlays the native view must not
/// cover: menus, popovers, dialogs (the picker is one) and sheets.
pub const OVERLAY_CONTEXTS: [&str; 4] = ["PopupMenu", "Popover", "Dialog", "Sheet"];

/// The address `typed` in the address bar or the picker names, as an
/// absolute http or https URL. A bare `host:port` or host gets `http://`
/// when local and `https://` otherwise. Anything else is refused with the
/// reason: the browser opens web addresses only (R3.2).
pub fn normalize_url(typed: &str) -> Result<String, String> {
    let typed = typed.trim();
    if typed.is_empty() {
        return Err("Type a web address.".into());
    }
    if typed.contains(char::is_whitespace) {
        return Err(format!("{typed} is not a web address."));
    }
    let url = match Url::parse(typed) {
        Ok(url) if is_web(&url) => url,
        // `localhost:5173` parses as the scheme `localhost`.
        Ok(url) if !is_host_port(typed) => {
            return Err(format!("{}: addresses do not open in the browser, only http and https ones.", url.scheme()));
        }
        Err(err) if typed.contains("://") => return Err(format!("{typed} is not a web address: {err}.")),
        _ => {
            let scheme = if is_local(host_of(typed)) { "http" } else { "https" };
            Url::parse(&format!("{scheme}://{typed}")).map_err(|err| format!("{typed} is not a web address: {err}."))?
        }
    };
    match url.host_str() {
        Some(host) if !host.is_empty() => Ok(url.into()),
        _ => Err(format!("{typed} names no host.")),
    }
}

/// An http or https URL.
fn is_web(url: &Url) -> bool {
    matches!(url.scheme(), "http" | "https")
}

/// `host:port`, optionally with a path: what a URL parser takes for a
/// scheme and a path.
fn is_host_port(typed: &str) -> bool {
    let Some((host, rest)) = typed.split_once(':') else { return false };
    let port = rest.split('/').next().unwrap_or_default();
    !host.is_empty() && !port.is_empty() && port.bytes().all(|b| b.is_ascii_digit())
}

/// The host of a scheme-less address: before its port or path.
fn host_of(typed: &str) -> &str {
    if let Some(end) = typed.strip_prefix('[').and_then(|rest| rest.find(']')) {
        return &typed[..end + 2];
    }
    typed.split(['/', ':', '?', '#']).next().unwrap_or_default()
}

/// A loopback or unspecified host, as development servers use.
fn is_local(host: &str) -> bool {
    let host = host.to_ascii_lowercase();
    host == "localhost"
        || host.ends_with(".localhost")
        || host.starts_with("127.")
        || host == "0.0.0.0"
        || host == "[::1]"
}

/// What the picker offers to open as a web address: an explicit `http://`
/// or `https://` URL, or a local host with an optional port and path
/// (`localhost:5173`). A file name such as `index.html` is not one.
pub fn typed_url(query: &str) -> Option<String> {
    let query = query.trim();
    let lower = query.to_ascii_lowercase();
    let explicit = lower.starts_with("http://") || lower.starts_with("https://");
    if !explicit && !is_local(host_of(query)) {
        return None;
    }
    normalize_url(query).ok()
}

/// What a page's navigation request does (R3.5).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Navigation {
    /// A web page, or what a page builds itself from (`about:`, `data:`,
    /// `blob:`).
    Allow,
    /// Another application's link (`mailto:`, `vscode:`): not followed, and
    /// offered to open externally only on the owner's action.
    External,
    /// Not followed and not offered: local files and script URLs.
    Block,
}

/// The rule for a page navigating to `url`.
pub fn navigation(url: &str) -> Navigation {
    let Ok(url) = Url::parse(url) else { return Navigation::Block };
    match url.scheme() {
        // A local page too: only local pages reach it (see [`may_open_local`]).
        "http" | "https" | "about" | "data" | "blob" => Navigation::Allow,
        "file" | "javascript" => Navigation::Block,
        _ => Navigation::External,
    }
}

/// Whether the page at `from` may follow a link to a local page: only a
/// local page may, so a web page never reaches local files (R3.5).
/// Scryne's own loads are not links and do not ask.
pub fn may_open_local(from: Option<&str>) -> bool {
    from.is_some_and(super::local::is_local)
}

/// How long Scryne's Back or Forward approves the local navigation it
/// starts, which follows at once: with no history to go to, nothing is
/// approved for whatever comes later.
pub const HISTORY_APPROVAL: Duration = Duration::from_secs(2);

/// Whether Back or Forward asked at `asked` approves a local navigation
/// happening at `now`.
pub fn history_approves(asked: Option<Instant>, now: Instant) -> bool {
    asked.is_some_and(|asked| now.saturating_duration_since(asked) <= HISTORY_APPROVAL)
}

/// What a page's request for a new window does (R3.5).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NewWindow {
    /// A web page: it opens in the default browser.
    OpenExternally,
    /// Another application's link: offered, opened only on the owner's action.
    Offer,
    Block,
}

pub fn new_window(url: &str) -> NewWindow {
    match Url::parse(url) {
        // A local page is not a web page to open elsewhere.
        Ok(_) if super::local::is_local(url) => NewWindow::Block,
        Ok(parsed) if is_web(&parsed) => NewWindow::OpenExternally,
        Ok(_) if navigation(url) == Navigation::External => NewWindow::Offer,
        _ => NewWindow::Block,
    }
}

/// Whether the browser of `owner` shows while focus mode is `focus_on` with
/// `current` the current project (R3.12): as a tab of that project would.
pub fn owner_shows(focus_on: bool, current: Option<u64>, owner: Option<u64>) -> bool {
    !focus_on || owner.is_none() || current.is_none() || owner == current
}

/// What decides whether the native page view is on screen (R3.7).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Visibility {
    /// The panel is drawn: the selected tab of its group, in an open dock,
    /// with no other group zoomed.
    pub drawn: bool,
    /// Its owning project shows (see [`owner_shows`]).
    pub owner_shows: bool,
    /// A menu, dialog, the picker, a drag or a notification that reaches
    /// it could overlap it.
    pub overlay: bool,
    /// It has a page to show.
    pub has_page: bool,
}

impl Visibility {
    /// Whether the native view may be shown.
    pub fn native(self) -> bool {
        self.drawn && self.owner_shows && !self.overlay && self.has_page
    }
}

/// Whether one of `contexts` (the focused element's key contexts) is an
/// overlay's.
pub fn overlay_context<'a>(contexts: impl IntoIterator<Item = &'a str>) -> bool {
    contexts.into_iter().any(|context| OVERLAY_CONTEXTS.contains(&context))
}

/// Where notifications stack while the browser has a page: top left, away
/// from the right dock it lives in (R3.7). Elsewhere they keep the Kit's
/// top right.
pub const PAGE_NOTIFICATIONS: Anchor = Anchor::TopLeft;

/// The horizontal span `(left, right)` of a stack of notifications `width`
/// wide placed at `anchor` in a window `window` wide, `margins` (left,
/// right) from its edges, as the Kit lays them out.
pub fn notification_column(anchor: Anchor, margins: (f32, f32), width: f32, window: f32) -> (f32, f32) {
    let (left, right) = margins;
    match anchor {
        Anchor::TopLeft | Anchor::BottomLeft | Anchor::LeftCenter => (left, left + width),
        Anchor::TopRight | Anchor::BottomRight | Anchor::RightCenter => (window - right - width, window - right),
        Anchor::TopCenter | Anchor::BottomCenter => (window / 2. - width / 2., window / 2. + width / 2.),
    }
}

/// Whether notifications in `column` could overlap a page spanning `page`
/// `(left, right)`: a stack can grow to the window's height, so only the
/// horizontal spans count. A page not laid out yet (empty) counts as
/// overlapped.
pub fn notifications_cover(column: (f32, f32), page: (f32, f32)) -> bool {
    page.0 >= page.1 || (column.0 < page.1 && page.0 < column.1)
}

#[cfg(test)]
mod tests {
    use super::{
        HISTORY_APPROVAL, Navigation, NewWindow, PAGE_NOTIFICATIONS, Visibility, history_approves, may_open_local,
        navigation, new_window, normalize_url, notification_column, notifications_cover, overlay_context, owner_shows,
        typed_url,
    };
    use gpui_kit::Anchor;
    use std::time::{Duration, Instant};

    #[test]
    fn back_and_forward_approve_only_the_navigation_they_start() {
        let asked = Instant::now();
        assert!(history_approves(Some(asked), asked));
        assert!(history_approves(Some(asked), asked + Duration::from_millis(300)));
        assert!(
            !history_approves(Some(asked), asked + HISTORY_APPROVAL + Duration::from_millis(1)),
            "nothing to go back to: a later link is not approved"
        );
        assert!(!history_approves(None, asked));
    }

    #[test]
    fn web_addresses_normalize_and_bare_hosts_get_a_scheme() {
        let ok = |typed: &str| normalize_url(typed).unwrap_or_else(|err| panic!("{typed}: {err}"));
        assert_eq!(ok("https://example.com"), "https://example.com/");
        assert_eq!(ok("  http://example.com/a?b=1#c  "), "http://example.com/a?b=1#c");
        assert_eq!(ok("HTTPS://Example.com/Docs"), "https://example.com/Docs");
        assert_eq!(ok("localhost:5173"), "http://localhost:5173/");
        assert_eq!(ok("localhost"), "http://localhost/");
        assert_eq!(ok("127.0.0.1:8000/app/"), "http://127.0.0.1:8000/app/");
        assert_eq!(ok("[::1]:3000"), "http://[::1]:3000/");
        assert_eq!(ok("0.0.0.0:8080"), "http://0.0.0.0:8080/");
        assert_eq!(ok("example.com/docs"), "https://example.com/docs");
    }

    #[test]
    fn other_schemes_and_non_addresses_are_refused() {
        for typed in [
            "",
            "   ",
            "file:///etc/passwd",
            "javascript:alert(1)",
            "mailto:someone@example.com",
            "ftp://example.com/",
            "vscode://file/x",
            "http://",
            "not an address",
            "data:text/html,hi",
        ] {
            assert!(normalize_url(typed).is_err(), "{typed:?} was accepted");
        }
    }

    #[test]
    fn the_picker_offers_explicit_and_local_addresses_only() {
        assert_eq!(typed_url("https://example.com/x").as_deref(), Some("https://example.com/x"));
        assert_eq!(typed_url("http://localhost:3000").as_deref(), Some("http://localhost:3000/"));
        assert_eq!(typed_url("localhost:5173").as_deref(), Some("http://localhost:5173/"));
        assert_eq!(typed_url("127.0.0.1:8000/app").as_deref(), Some("http://127.0.0.1:8000/app"));
        for query in ["index.html", "src/main.rs", "example.com", "readme", "repo-033 readme", "file:///tmp/x", ""] {
            assert_eq!(typed_url(query), None, "{query:?}");
        }
    }

    #[test]
    fn pages_follow_web_links_and_never_launch_applications_or_read_files() {
        for url in [
            "https://example.com/",
            "http://localhost:3000/x",
            "about:blank",
            "data:text/html,hi",
            "blob:https://a.b/1",
        ] {
            assert_eq!(navigation(url), Navigation::Allow, "{url}");
        }
        for url in ["mailto:a@b.c", "tel:+15551234", "vscode://file/x", "slack://open", "zoommtg://x"] {
            assert_eq!(navigation(url), Navigation::External, "{url}");
        }
        for url in ["file:///etc/passwd", "javascript:alert(1)", "not a url"] {
            assert_eq!(navigation(url), Navigation::Block, "{url}");
        }
    }

    #[test]
    fn only_local_pages_follow_links_to_local_pages() {
        let origin = crate::panels::browser::stream::origin().unwrap();
        let linked = format!("{origin}/0123456789abcdef0123456789abcdef/site/linked.html");
        assert_eq!(navigation(&linked), Navigation::Allow);
        assert!(may_open_local(Some(&format!("{origin}/0123456789abcdef0123456789abcdef/site/index.html"))));
        for from in [
            None,
            Some("about:blank"),
            Some("https://example.com/"),
            Some("http://localhost:5173/"),
            Some("http://127.0.0.1:5173/"),
            Some("data:text/html,x"),
        ] {
            assert!(!may_open_local(from), "{from:?}");
        }
        // A new window on a local page is not a web page to open elsewhere.
        assert_eq!(new_window(&linked), NewWindow::Block);
    }

    #[test]
    fn new_windows_open_web_pages_externally_and_offer_other_links() {
        assert_eq!(new_window("https://example.com/"), NewWindow::OpenExternally);
        assert_eq!(new_window("http://localhost:3000/"), NewWindow::OpenExternally);
        assert_eq!(new_window("mailto:a@b.c"), NewWindow::Offer);
        assert_eq!(new_window("file:///etc/passwd"), NewWindow::Block);
        assert_eq!(new_window("about:blank"), NewWindow::Block);
        assert_eq!(new_window("javascript:alert(1)"), NewWindow::Block);
    }

    #[test]
    fn the_browser_follows_its_project_in_focus_mode() {
        assert!(owner_shows(false, Some(1), Some(2)), "focus mode off");
        assert!(owner_shows(true, Some(1), Some(1)));
        assert!(!owner_shows(true, Some(2), Some(1)));
        assert!(owner_shows(true, None, Some(1)), "no project current");
        assert!(owner_shows(true, Some(2), None), "of no project");
    }

    #[test]
    fn the_native_view_shows_only_when_drawn_owned_unobstructed_and_loaded() {
        let shown = Visibility { drawn: true, owner_shows: true, overlay: false, has_page: true };
        assert!(shown.native());
        assert!(!Visibility { drawn: false, ..shown }.native());
        assert!(!Visibility { owner_shows: false, ..shown }.native());
        assert!(!Visibility { overlay: true, ..shown }.native());
        assert!(!Visibility { has_page: false, ..shown }.native());
        assert!(!Visibility::default().native());
    }

    #[test]
    fn menus_popovers_dialogs_and_sheets_are_overlays() {
        assert!(overlay_context(["Root", "Workspace", "PopupMenu"]));
        assert!(overlay_context(["Root", "Dialog", "Command"]));
        assert!(overlay_context(["Popover"]));
        assert!(overlay_context(["Sheet"]));
        assert!(!overlay_context(["Root", "Workspace", "ScryneTerminal"]));
        assert!(!overlay_context(["Root", "Workspace", "Input"]));
        assert!(!overlay_context([]));
    }

    #[test]
    fn notifications_hide_the_page_only_where_they_can_overlap_it() {
        // A 1400-wide window, the default 382-wide notifications 16 from its edges.
        let column = |anchor| notification_column(anchor, (16., 16.), 382., 1400.);
        assert_eq!(column(Anchor::TopLeft), (16., 398.));
        assert_eq!(column(Anchor::BottomLeft), (16., 398.));
        assert_eq!(column(Anchor::TopRight), (1002., 1384.));
        assert_eq!(column(Anchor::TopCenter), (509., 891.));
        // A right dock page from x=812: the Kit's default top right and the
        // center overlap it; while a page shows they go top left, which does not.
        let page = (812., 1400.);
        assert!(notifications_cover(column(Anchor::TopRight), page));
        assert!(notifications_cover(column(Anchor::TopCenter), page));
        assert!(!notifications_cover(column(PAGE_NOTIFICATIONS), page));
        // A page reaching that far left (a narrow window, a wide dock) is overlapped.
        assert!(notifications_cover(column(PAGE_NOTIFICATIONS), (300., 1400.)));
        assert!(!notifications_cover(column(PAGE_NOTIFICATIONS), (398., 1400.)), "edges touching");
        // Not laid out yet: assumed overlapped.
        assert!(notifications_cover(column(PAGE_NOTIFICATIONS), (0., 0.)));
    }
}
