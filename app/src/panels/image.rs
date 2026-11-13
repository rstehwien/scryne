//! Image panel: an image file shown whole, scaled down to fit and never up.
//! It shares the `file:` key with [`super::FilePanel`], so the workspace,
//! picker and layout treat it as one more file tab. Read only.

use std::{
    path::{Path, PathBuf},
    sync::Arc,
    time::SystemTime,
};

use gpui_kit::component::{
    ActiveTheme as _,
    dock::{BasePanel, Panel, PanelEvent, PanelInfo, PanelState},
    h_flex,
    tooltip::Tooltip,
    v_flex,
};
use gpui_kit::{
    App, AppContext, Context, Entity, EventEmitter, FocusHandle, Focusable, Image, ImageFormat, ImageSource,
    InteractiveElement, IntoElement, ObjectFit, ParentElement, Render, Result, SharedString,
    StatefulInteractiveElement, Styled, StyledImage, Window, div, img,
};

use super::{
    IMAGE_PANEL, PanelKind, ScrynePanel,
    tab::{self, TabFlags},
};
use crate::workspace::{
    folders::{display_path, folder_of},
    projects::Projects,
};

/// The image format a file's extension names, if Scryne can show it.
pub fn image_format(path: &Path) -> Option<ImageFormat> {
    let extension = path.extension()?.to_str()?.to_ascii_lowercase();
    Some(match extension.as_str() {
        "png" => ImageFormat::Png,
        "jpg" | "jpeg" => ImageFormat::Jpeg,
        "webp" => ImageFormat::Webp,
        "gif" => ImageFormat::Gif,
        "svg" => ImageFormat::Svg,
        "bmp" => ImageFormat::Bmp,
        "tif" | "tiff" => ImageFormat::Tiff,
        "ico" => ImageFormat::Ico,
        "pbm" | "pgm" | "ppm" | "pnm" => ImageFormat::Pnm,
        _ => return None,
    })
}

pub struct ImagePanel {
    focus: FocusHandle,
    path: PathBuf,
    format: ImageFormat,
    /// The file as last read, or why it could not be.
    image: Result<Arc<Image>, SharedString>,
    modified: Option<SystemTime>,
    repo_relative: Option<SharedString>,
    flags: TabFlags,
}

impl ImagePanel {
    /// Open `path` (absolute), which [`image_format`] must accept.
    pub fn open(path: PathBuf, cx: &mut App) -> anyhow::Result<Entity<Self>> {
        let Some(format) = image_format(&path) else {
            anyhow::bail!("{} is not an image Scryne can show", path.display());
        };
        let path = path.canonicalize().unwrap_or(path);
        let repo_relative = super::file::repo_relative(&path);
        Ok(cx.new(|cx| {
            let mut this = Self {
                focus: cx.focus_handle(),
                path,
                format,
                image: Err(SharedString::default()),
                modified: None,
                repo_relative,
                flags: TabFlags::default(),
            };
            this.load();
            this
        }))
    }

    pub fn restore(info: &serde_json::Value, _window: &mut Window, cx: &mut App) -> Option<Entity<Self>> {
        let path = PathBuf::from(info.get("path")?.as_str()?);
        match Self::open(path, cx) {
            Ok(panel) => {
                let flags = TabFlags::from_layout(info);
                panel.update(cx, |panel, _| panel.flags = flags);
                Some(panel)
            }
            Err(err) => {
                eprintln!("image panel: cannot restore: {err:#}");
                None
            }
        }
    }

    pub fn path(&self) -> &PathBuf {
        &self.path
    }

    pub fn flags(&self) -> TabFlags {
        self.flags
    }

    /// Make the tab the preview, or an ordinary tab (spec 008 R1).
    pub fn set_preview(&mut self, preview: bool, cx: &mut Context<Self>) {
        if self.flags.preview != preview {
            self.flags.preview = preview;
            tab::flags_changed(cx);
            cx.notify();
        }
    }

    /// Pin the tab, or unpin it (spec 008 R4.4).
    pub fn set_pinned(&mut self, pinned: bool, cx: &mut Context<Self>) {
        if self.flags.pinned != pinned {
            self.flags.pinned = pinned;
            tab::flags_changed(cx);
            cx.notify();
        }
    }

    /// The image as last read, or why it could not be.
    pub fn image(&self) -> Result<&Arc<Image>, &SharedString> {
        self.image.as_ref()
    }

    /// Read the file again if it changed on disk since it was read.
    pub fn reload_if_changed(&mut self, cx: &mut Context<Self>) {
        if modified(&self.path) != self.modified {
            self.load();
            cx.notify();
        }
    }

    fn load(&mut self) {
        self.modified = modified(&self.path);
        self.image = std::fs::read(&self.path)
            .map(|bytes| Arc::new(Image::from_bytes(self.format, bytes)))
            .map_err(|err| SharedString::from(err.to_string()));
    }
}

fn modified(path: &Path) -> Option<SystemTime> {
    std::fs::metadata(path).and_then(|meta| meta.modified()).ok()
}

/// `1.2 MB`-style size.
pub(super) fn byte_size(bytes: usize) -> String {
    const UNITS: [&str; 3] = ["KB", "MB", "GB"];
    if bytes < 1024 {
        return format!("{bytes} B");
    }
    let mut size = bytes as f64 / 1024.;
    let mut unit = 0;
    while size >= 1024. && unit + 1 < UNITS.len() {
        size /= 1024.;
        unit += 1;
    }
    format!("{size:.1} {}", UNITS[unit])
}

impl ScrynePanel for ImagePanel {
    fn key(&self) -> SharedString {
        format!("file:{}", self.path.display()).into()
    }
    fn kind(&self) -> PanelKind {
        PanelKind::File
    }
    fn label(&self, _cx: &App) -> SharedString {
        self.path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default().into()
    }
    fn detail(&self, cx: &App) -> SharedString {
        let folders = Projects::paths(cx);
        if folder_of(&self.path, &folders).is_some() {
            return display_path(&self.path, &folders).into();
        }
        self.repo_relative.clone().unwrap_or_else(|| self.path.display().to_string().into())
    }
}

impl EventEmitter<PanelEvent> for ImagePanel {}

impl Focusable for ImagePanel {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl BasePanel for ImagePanel {
    fn panel_name(&self) -> &'static str {
        IMAGE_PANEL
    }

    /// Scryne closes it (see [`super::tab`]).
    fn closable(&self, _: &App) -> bool {
        false
    }

    /// Focus mode may hide it (see [`super::tab::TabFilter`]).
    fn visible(&self, cx: &App) -> bool {
        tab::TabFilter::visible(&self.key(), cx)
    }

    fn set_active(&mut self, active: bool, _: &mut Window, cx: &mut Context<Self>) {
        if active {
            // A regenerated image shows when its tab is shown again.
            self.reload_if_changed(cx);
        }
    }

    fn dump(&self, _cx: &App) -> PanelState {
        let mut state = PanelState::new(self.panel_name());
        let mut info = serde_json::json!({ "path": self.path });
        self.flags.to_layout(&mut info);
        state.info = PanelInfo::panel(info);
        state
    }
}

impl Panel for ImagePanel {
    fn title(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let tooltip: SharedString = self.path.display().to_string().into();
        let title = h_flex()
            .id(SharedString::from(format!("tab-{}", self.key())))
            .gap_1p5()
            .items_center()
            .child(self.label(cx))
            .tooltip(move |window, cx| Tooltip::new(tooltip.clone()).build(window, cx));
        let path = self.path.clone();
        let items = move |menu: gpui_kit::component::menu::PopupMenu, _: &mut Window, _: &mut App| {
            menu.item(super::asset::open_externally_item(path.clone()))
        };
        tab::chrome(self.key(), title, self.flags, true, items, cx)
    }

    fn inner_padding(&self, _: &App) -> bool {
        false
    }
}

impl Render for ImagePanel {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let muted = theme.muted_foreground;
        let message = move |text: SharedString| {
            div().size_full().flex().items_center().justify_center().text_sm().text_color(muted).child(text)
        };
        let format = self.format.mime_type().rsplit('/').next().unwrap_or_default().to_uppercase();
        let (body, footer) = match &self.image {
            Ok(image) => {
                let name = self.label(cx);
                // No size of its own: `img` takes the image's aspect ratio,
                // so a full width and height would make a square image as
                // tall as the area is wide. Capped at the area, it keeps
                // its own size or scales down to fit.
                let body = img(ImageSource::Image(image.clone()))
                    .max_w_full()
                    .max_h_full()
                    .object_fit(ObjectFit::ScaleDown)
                    .with_fallback(move || message(format!("{name} could not be decoded.").into()).into_any_element())
                    .into_any_element();
                (body, format!("{format} · {}", byte_size(image.bytes().len())))
            }
            Err(err) => (message(format!("Cannot read the file: {err}").into()).into_any_element(), format),
        };
        v_flex()
            .id("image-panel")
            .track_focus(&self.focus)
            .size_full()
            .bg(theme.background)
            // Inset absolutely, so the area the image is capped at has a
            // definite size.
            .child(
                div().flex_1().min_h_0().relative().overflow_hidden().child(
                    div()
                        .absolute()
                        .top_4()
                        .bottom_4()
                        .left_4()
                        .right_4()
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(body),
                ),
            )
            .child(
                h_flex()
                    .flex_none()
                    .px_3()
                    .py_1()
                    .text_xs()
                    .text_color(muted)
                    .border_t_1()
                    .border_color(theme.border)
                    .child(footer),
            )
    }
}

#[cfg(test)]
mod tests {
    // Not `super::*`: GPUI's own `test` attribute would come with it.
    use super::{byte_size, image_format};
    use gpui_kit::ImageFormat;
    use std::path::Path;

    #[test]
    fn image_formats_come_from_the_extension_in_any_case() {
        let cases = [
            ("a.png", Some(ImageFormat::Png)),
            ("b.JPG", Some(ImageFormat::Jpeg)),
            ("c.jpeg", Some(ImageFormat::Jpeg)),
            ("d.webp", Some(ImageFormat::Webp)),
            ("e.gif", Some(ImageFormat::Gif)),
            ("f.svg", Some(ImageFormat::Svg)),
            ("g.bmp", Some(ImageFormat::Bmp)),
            ("h.tif", Some(ImageFormat::Tiff)),
            ("i.ico", Some(ImageFormat::Ico)),
            ("j.ppm", Some(ImageFormat::Pnm)),
            ("README.md", None),
            ("png", None),
            ("Makefile", None),
        ];
        for (name, format) in cases {
            assert_eq!(image_format(Path::new(name)), format, "{name}");
        }
    }

    #[test]
    fn sizes_read_in_the_largest_whole_unit() {
        assert_eq!(byte_size(512), "512 B");
        assert_eq!(byte_size(2048), "2.0 KB");
        assert_eq!(byte_size(1_258_291), "1.2 MB");
    }
}
