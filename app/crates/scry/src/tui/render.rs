//! Render jobs: Markdown layout, data files formatted, CSV and TSV tables,
//! archive trees, highlighting, images, SVG and Mermaid diagrams, run off the input path
//! with bounded work.
//!
//! The model asks for a job as an effect; [`Runner`] runs it on Tokio's
//! blocking threads, at most [`Limits::concurrency`] at once and
//! [`Limits::diagrams`] diagrams at once, each within its timeout, and
//! sends a [`Done`] back. A job carries a [`Cancel`] flag the model sets
//! when the document changes or closes; a cancelled or timed-out job stops
//! at its next check, keeps its permit until it does, and its result, if
//! any, is dropped by stamp. Every failure is a reason the view shows
//! beside the text that stands in for the picture. Inputs and outputs are
//! bounded: document and image bytes, decoded size, diagram source, graph
//! size and SVG size. SVG never loads anything it links to.

use std::collections::BTreeSet;
use std::io::Cursor;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use image::DynamicImage;
use ratatui::layout::Size;
use ratatui::text::Line;
use ratatui_image::Resize;
use ratatui_image::picker::Picker;
use ratatui_image::sliced::SlicedProtocol;
use resvg::{tiny_skia, usvg};
use tokio::sync::Semaphore;
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};

use super::data;
use super::highlight::{self, Stop};
use super::markdown::{self, Rendered};
use super::pixels;
use super::style::{self, Styles};
use super::table;

/// Render budgets, from the client-editing defaults.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Limits {
    /// Jobs running at once.
    pub concurrency: usize,
    /// Diagram renders running at once.
    pub diagrams: usize,
    /// The largest document rendered or highlighted.
    pub text_bytes: usize,
    /// The largest encoded image or SVG.
    pub image_bytes: usize,
    /// The most a decoded image may take.
    pub decoded_bytes: u64,
    /// The largest Mermaid source.
    pub diagram_bytes: usize,
    pub diagram_nodes: usize,
    pub diagram_edges: usize,
    /// The largest SVG a diagram may produce.
    pub diagram_output: usize,
    pub timeout: Duration,
    pub diagram_timeout: Duration,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            concurrency: 4,
            diagrams: 2,
            text_bytes: 16 * 1024 * 1024,
            image_bytes: 16 * 1024 * 1024,
            decoded_bytes: 64 * 1024 * 1024,
            diagram_bytes: 64 * 1024,
            diagram_nodes: 500,
            diagram_edges: 1000,
            diagram_output: 4 * 1024 * 1024,
            timeout: Duration::from_secs(5),
            diagram_timeout: Duration::from_secs(2),
        }
    }
}

/// A job's cancellation flag, shared with the model.
#[derive(Clone, Debug, Default)]
pub struct Cancel(Arc<AtomicBool>);

impl Cancel {
    pub fn cancel(&self) {
        self.0.store(true, Ordering::Relaxed);
    }

    pub fn cancelled(&self) -> bool {
        self.0.load(Ordering::Relaxed)
    }

    fn stop(&self) -> Stop<'_> {
        Stop::on(&self.0)
    }
}

/// What a job renders for, within its document.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum For {
    Preview,
    Source,
    Diff,
    /// A picture, by its visual key.
    Visual(String),
}

/// The work itself.
#[derive(Clone, Debug)]
pub enum Work {
    Markdown {
        text: Arc<str>,
        width: u16,
        styles: Styles,
    },
    Highlight {
        text: Arc<str>,
        hint: String,
        styles: Styles,
    },
    Diff {
        patch: Arc<str>,
        hint: String,
        styles: Styles,
    },
    /// An image's bytes, fitted into `cols`×`rows` cells.
    Image {
        bytes: Arc<Vec<u8>>,
        svg: bool,
        cols: u16,
        rows: u16,
        picker: Box<Picker>,
    },
    Mermaid {
        source: String,
        cols: u16,
        rows: u16,
        picker: Box<Picker>,
    },
    /// A CSV or TSV file laid out as a table for Preview.
    Table {
        text: Arc<str>,
        delimiter: table::Delimiter,
        ascii: bool,
        width: u16,
        styles: Styles,
    },
    /// An archive's entries laid out as a tree for Preview, the folders in
    /// `folded` closed.
    Archive {
        listing: Arc<scryne_client::files::Listing>,
        folded: BTreeSet<String>,
        glyphs: super::glyphs::Glyphs,
        width: u16,
        styles: Styles,
    },
    /// A data file formatted for Preview, with its folds closed.
    Data {
        text: Arc<str>,
        syntax: data::Syntax,
        folded: BTreeSet<String>,
        ascii: bool,
        width: u16,
        styles: Styles,
    },
}

/// One job: its document, what it is for, the stamp its result must still
/// match, its cancellation flag and its work.
#[derive(Clone, Debug)]
pub struct Job {
    pub doc: (String, String),
    pub what: For,
    pub stamp: String,
    pub cancel: Cancel,
    pub work: Work,
}

impl PartialEq for Job {
    fn eq(&self, other: &Self) -> bool {
        (&self.doc, &self.what, &self.stamp) == (&other.doc, &other.what, &other.stamp)
    }
}

impl Eq for Job {}

/// A picture ready to draw, sliced so it can be partly scrolled out.
pub struct Picture {
    pub protocol: SlicedProtocol,
    pub cols: u16,
    pub rows: u16,
}

impl std::fmt::Debug for Picture {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Picture({}×{})", self.cols, self.rows)
    }
}

#[derive(Debug)]
pub enum Output {
    Preview(Rendered),
    Lines(Vec<Line<'static>>),
    Picture(Picture),
}

/// A finished job.
#[derive(Debug)]
pub struct Done {
    pub doc: (String, String),
    pub what: For,
    pub stamp: String,
    pub outcome: Result<Output, String>,
}

/// Runs jobs within the limits and sends what they make.
#[derive(Clone)]
pub struct Runner {
    done: UnboundedSender<Done>,
    general: Arc<Semaphore>,
    diagrams: Arc<Semaphore>,
    limits: Limits,
}

impl Runner {
    pub fn new(limits: Limits) -> (Self, UnboundedReceiver<Done>) {
        let (done, received) = unbounded_channel();
        let general = Arc::new(Semaphore::new(limits.concurrency.max(1)));
        let diagrams = Arc::new(Semaphore::new(limits.diagrams.max(1)));
        (Self { done, general, diagrams, limits }, received)
    }

    /// Starts a job; its result arrives on the receiver unless it was
    /// cancelled before it ran.
    pub fn submit(&self, job: Job) {
        let (general, diagrams, done, limits) =
            (self.general.clone(), self.diagrams.clone(), self.done.clone(), self.limits.clone());
        tokio::spawn(async move {
            let diagram = matches!(job.work, Work::Mermaid { .. });
            let Ok(first) = general.acquire_owned().await else { return };
            let second = if diagram {
                match diagrams.acquire_owned().await {
                    Ok(permit) => Some(permit),
                    Err(_) => return,
                }
            } else {
                None
            };
            if job.cancel.cancelled() {
                return;
            }
            let timeout = if diagram { limits.diagram_timeout } else { limits.timeout };
            let Job { doc, what, stamp, cancel, work } = job;
            let flag = cancel.clone();
            let handle = tokio::task::spawn_blocking(move || {
                // Held until the work returns, even after a timeout.
                let _permits = (first, second);
                run(work, &flag, &limits)
            });
            let outcome = match tokio::time::timeout(timeout, handle).await {
                Ok(Ok(outcome)) => outcome,
                Ok(Err(failed)) => Err(format!("the renderer failed ({failed})")),
                Err(_) => {
                    cancel.cancel();
                    Err(format!("rendering took longer than {} s and was stopped", timeout.as_secs_f32()))
                }
            };
            let _ = done.send(Done { doc, what, stamp, outcome });
        });
    }
}

/// Does one job's work, here and now.
pub fn run(work: Work, cancel: &Cancel, limits: &Limits) -> Result<Output, String> {
    match work {
        Work::Markdown { text, width, styles } => {
            if text.len() > limits.text_bytes {
                return Err(too_large("the document", limits.text_bytes));
            }
            Ok(Output::Preview(markdown::render(&text, width, &styles)))
        }
        Work::Data { text, syntax, folded, ascii, width, styles } => {
            if text.len() > data::FORMAT_LIMIT.min(limits.text_bytes) {
                return Err(too_large("the data file", data::FORMAT_LIMIT.min(limits.text_bytes)));
            }
            Ok(Output::Preview(data::render(&text, syntax, &folded, ascii, width, &styles)))
        }
        Work::Table { text, delimiter, ascii, width, styles } => {
            if text.len() > data::FORMAT_LIMIT.min(limits.text_bytes) {
                return Err(too_large("the table", data::FORMAT_LIMIT.min(limits.text_bytes)));
            }
            Ok(Output::Preview(table::render(&text, delimiter, ascii, width, &styles)))
        }
        Work::Archive { listing, folded, glyphs, width, styles } => {
            Ok(Output::Preview(super::archive::render(&listing, &folded, &glyphs, width, &styles)))
        }
        Work::Highlight { text, hint, styles } => {
            if text.len() > limits.text_bytes {
                return Err(too_large("the document", limits.text_bytes));
            }
            Ok(Output::Lines(highlight::lines(&text, &hint, &styles, &cancel.stop())))
        }
        Work::Diff { patch, hint, styles } => {
            if patch.len() > limits.text_bytes {
                return Err(too_large("the diff", limits.text_bytes));
            }
            Ok(Output::Lines(highlight::diff(&patch, &hint, &styles, &cancel.stop())))
        }
        Work::Image { bytes, svg, cols, rows, picker } => {
            if bytes.len() > limits.image_bytes {
                return Err(too_large("the image", limits.image_bytes));
            }
            let image = if svg { rasterize(&bytes, cols, rows, &picker, 2.0)? } else { decode(&bytes, limits)? };
            picture(image, cols, rows, &picker, cancel)
        }
        Work::Mermaid { source, cols, rows, picker } => {
            let svg = diagram(&source, limits, cancel)?;
            let image = rasterize(svg.as_bytes(), cols, rows, &picker, 2.0)?;
            picture(image, cols, rows, &picker, cancel)
        }
    }
}

fn too_large(what: &str, limit: usize) -> String {
    format!("{what} is larger than the {} KiB render limit", limit / 1024)
}

/// A raster image decoded within the decoded-size limit.
fn decode(bytes: &[u8], limits: &Limits) -> Result<DynamicImage, String> {
    let mut reader = image::ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .map_err(|error| format!("the image could not be read: {error}"))?;
    let mut bounds = image::Limits::default();
    bounds.max_alloc = Some(limits.decoded_bytes);
    bounds.max_image_width = Some(16_384);
    bounds.max_image_height = Some(16_384);
    reader.limits(bounds);
    if reader.format().is_none() {
        return Err("not an image format Scry decodes (PNG, JPEG, GIF, WebP or SVG)".into());
    }
    reader.decode().map_err(|error| match error {
        image::ImageError::Limits(_) => "the image is too large to decode within the render limit".to_string(),
        error => format!("the image could not be decoded: {error}"),
    })
}

/// Cells for a `width`×`height` pixel image: its natural size in the
/// terminal's cells, shrunk to fit `cols`×`rows` with its aspect ratio.
pub fn fit(width: u32, height: u32, cols: u16, rows: u16, picker: &Picker) -> (u16, u16) {
    let font = picker.font_size();
    let (fw, fh) = (u64::from(font.width.max(1)), u64::from(font.height.max(1)));
    let (w, h) = (u64::from(width.max(1)), u64::from(height.max(1)));
    let natural = w.div_ceil(fw);
    let mut c = natural.min(u64::from(cols.max(1))).max(1);
    let mut r = (c * fw * h).div_ceil(w * fh).max(1);
    if r > u64::from(rows.max(1)) {
        r = u64::from(rows.max(1));
        c = (r * fh * w).div_ceil(h * fw).clamp(1, u64::from(cols.max(1)));
    }
    // Bounded by `cols` and `rows`, both u16.
    (u16::try_from(c).unwrap_or(cols), u16::try_from(r).unwrap_or(rows))
}

fn fonts() -> Arc<usvg::fontdb::Database> {
    static FONTS: OnceLock<Arc<usvg::fontdb::Database>> = OnceLock::new();
    FONTS
        .get_or_init(|| {
            let mut db = usvg::fontdb::Database::new();
            db.load_system_fonts();
            // Generic families point at a face this machine has.
            let families: Vec<String> =
                db.faces().flat_map(|face| face.families.iter().map(|(name, _)| name.clone())).collect();
            let pick = |wanted: &[&str]| {
                wanted
                    .iter()
                    .find_map(|want| families.iter().find(|name| name.contains(want)))
                    .or_else(|| families.first())
                    .cloned()
            };
            if let Some(sans) = pick(&["DejaVu Sans", "Noto Sans", "Liberation Sans", "Arial", "Helvetica", "Sans"]) {
                db.set_sans_serif_family(sans.clone());
                db.set_serif_family(pick(&["DejaVu Serif", "Noto Serif", "Times", "Serif"]).unwrap_or(sans));
            }
            if let Some(mono) = pick(&["DejaVu Sans Mono", "Noto Sans Mono", "Liberation Mono", "Consolas", "Menlo"]) {
                db.set_monospace_family(mono);
            }
            Arc::new(db)
        })
        .clone()
}

/// An SVG rasterized onto white to fit `cols`×`rows` cells, enlarged at
/// most `enlarge` times. Nothing it links to is loaded.
fn rasterize(svg: &[u8], cols: u16, rows: u16, picker: &Picker, enlarge: f32) -> Result<DynamicImage, String> {
    let options = usvg::Options {
        fontdb: fonts(),
        font_family: "sans-serif".into(),
        image_href_resolver: usvg::ImageHrefResolver {
            resolve_data: Box::new(|_, _, _| None),
            resolve_string: Box::new(|_, _| None),
        },
        ..usvg::Options::default()
    };
    let tree = usvg::Tree::from_data(svg, &options).map_err(|error| format!("the SVG could not be read: {error}"))?;
    let font = picker.font_size();
    let max_width = u32::from(cols.max(1)) * u32::from(font.width.max(1));
    let max_height = u32::from(rows.max(1)) * u32::from(font.height.max(1));
    let size = tree.size();
    let (scale, width, height) = pixels::fit_svg(size.width(), size.height(), max_width, max_height, enlarge)
        .ok_or("the SVG has no size to draw at")?;
    let mut pixmap = tiny_skia::Pixmap::new(width, height).ok_or("the SVG has no size to draw at")?;
    pixmap.fill(style::diagram_background());
    resvg::render(&tree, tiny_skia::Transform::from_scale(scale, scale), &mut pixmap.as_mut());
    // Opaque after the opaque background fill, so premultiplied and straight alpha agree.
    let rgba = image::RgbaImage::from_raw(width, height, pixmap.take()).ok_or("the SVG raster has no pixels")?;
    Ok(DynamicImage::ImageRgba8(rgba))
}

/// A Mermaid diagram's SVG, within the diagram limits.
fn diagram(source: &str, limits: &Limits, cancel: &Cancel) -> Result<String, String> {
    if source.len() > limits.diagram_bytes {
        return Err(format!("the diagram is larger than the {} KiB diagram limit", limits.diagram_bytes / 1024));
    }
    let parsed = mermaid_rs_renderer::parse_mermaid_strict(source)
        .map_err(|error| format!("not a diagram this renderer reads: {error}"))?;
    let graph = &parsed.graph;
    if graph.nodes.len() > limits.diagram_nodes || graph.edges.len() > limits.diagram_edges {
        return Err(format!(
            "the diagram has {} nodes and {} edges, past the {} / {} limit",
            graph.nodes.len(),
            graph.edges.len(),
            limits.diagram_nodes,
            limits.diagram_edges
        ));
    }
    if cancel.cancelled() {
        return Err("cancelled".into());
    }
    let options = mermaid_rs_renderer::RenderOptions::default();
    let layout = mermaid_rs_renderer::compute_layout(graph, &options.theme, &options.layout);
    if cancel.cancelled() {
        return Err("cancelled".into());
    }
    let svg = mermaid_rs_renderer::render_svg(&layout, &options.theme, &options.layout);
    if svg.len() > limits.diagram_output {
        return Err(format!("the diagram's SVG is larger than the {} KiB limit", limits.diagram_output / 1024));
    }
    Ok(svg)
}

/// The image encoded for the terminal's graphics, sliced into rows.
fn picture(image: DynamicImage, cols: u16, rows: u16, picker: &Picker, cancel: &Cancel) -> Result<Output, String> {
    if cancel.cancelled() {
        return Err("cancelled".into());
    }
    let (cols, rows) = fit(image.width(), image.height(), cols, rows, picker);
    let size = Size { width: cols, height: rows };
    let protocol = SlicedProtocol::new_with_resize(picker, image, size, Resize::Fit(None))
        .map_err(|error| format!("the terminal's graphics could not encode it: {error}"))?;
    let shown = protocol.size();
    Ok(Output::Picture(Picture { protocol, cols: shown.width.max(1), rows: shown.height.max(1) }))
}

/// The image check's picture's size in cells: columns, rows.
pub const SAMPLE: (u16, u16) = (10, 3);

/// The image check's picture (spec 022, Terminal checks 5), made here
/// rather than read from a file, in [`style::sample_pixel`]'s colours and
/// sized to fill [`SAMPLE`]'s cells in the terminal's font, encoded for its
/// graphics as Preview's pictures are.
pub fn sample(picker: &Picker) -> Result<Picture, String> {
    let font = picker.font_size();
    let (cols, rows) = SAMPLE;
    let width = u32::from(cols) * u32::from(font.width.max(1));
    let height = u32::from(rows) * u32::from(font.height.max(1));
    let image = image::RgbImage::from_fn(width, height, |x, y| style::sample_pixel((x, y), (width, height)));
    match picture(DynamicImage::ImageRgb8(image), cols, rows, picker, &Cancel::default())? {
        Output::Picture(picture) => Ok(picture),
        Output::Preview(_) | Output::Lines(_) => Err("not a picture".into()),
    }
}

#[cfg(test)]
mod tests {
    use std::fmt::Write as _;

    use ratatui::buffer::Buffer;
    use ratatui::layout::Rect;
    use ratatui::widgets::Widget;
    use ratatui_image::sliced::{SignedPosition, SlicedImage};

    use super::*;

    const CHECKER: &[u8] = include_bytes!("../../../../integration-tests/fixtures/repo/images/checker.png");
    const ROUTES: &[u8] = include_bytes!("../../../../integration-tests/fixtures/repo/images/routes.svg");

    fn picker() -> Picker {
        Picker::halfblocks()
    }

    fn drawn(picture: &Picture, top: i16, height: u16) -> Buffer {
        let area = Rect::new(0, 0, picture.cols, height);
        let mut buf = Buffer::empty(area);
        SlicedImage::new(&picture.protocol, SignedPosition { x: 0, y: top }).render(area, &mut buf);
        buf
    }

    fn halfblocks(buf: &Buffer) -> usize {
        buf.content().iter().filter(|cell| matches!(cell.symbol(), "▀" | "▄" | "█")).count()
    }

    fn picture(work: Work) -> Picture {
        match run(work, &Cancel::default(), &Limits::default()) {
            Ok(Output::Picture(picture)) => picture,
            other => panic!("no picture: {other:?}"),
        }
    }

    #[test]
    fn a_png_draws_through_halfblocks_and_clips_when_scrolled() {
        let image = Work::Image {
            bytes: Arc::new(CHECKER.to_vec()),
            svg: false,
            cols: 40,
            rows: 10,
            picker: Box::new(picker()),
        };
        let picture = picture(image);
        // 32×32 pixels at the half-block picker's 10×20 cells.
        assert_eq!((picture.cols, picture.rows), (4, 2));
        let whole = drawn(&picture, 0, 2);
        assert_eq!(halfblocks(&whole), 8, "{whole:?}");
        let scrolled = drawn(&picture, -1, 2);
        assert_eq!(halfblocks(&scrolled), 4, "one row scrolled out above: {scrolled:?}");
        assert!(scrolled.content()[4..].iter().all(|cell| cell.symbol() == " "), "nothing past the image");
    }

    /// The image check's picture fills its cells: in half blocks, every
    /// cell a block.
    #[test]
    fn the_image_checks_picture_fills_its_cells() {
        let picture = sample(&picker()).unwrap();
        assert_eq!((picture.cols, picture.rows), SAMPLE);
        let drawn = drawn(&picture, 0, picture.rows);
        assert_eq!(halfblocks(&drawn), usize::from(SAMPLE.0 * SAMPLE.1), "{drawn:?}");
    }

    #[test]
    fn an_svg_and_a_mermaid_diagram_rasterize_and_draw() {
        let svg = picture(Work::Image {
            bytes: Arc::new(ROUTES.to_vec()),
            svg: true,
            cols: 60,
            rows: 12,
            picker: Box::new(picker()),
        });
        assert!(svg.cols <= 60 && svg.rows <= 12 && svg.cols >= 24, "{svg:?}");
        assert!(halfblocks(&drawn(&svg, 0, svg.rows)) > 0);
        let flow = "flowchart LR\n    Navigator --> Documents\n    Navigator --> Agents\n";
        let diagram = picture(Work::Mermaid { source: flow.into(), cols: 50, rows: 10, picker: Box::new(picker()) });
        assert!(diagram.cols <= 50 && diagram.rows <= 10, "{diagram:?}");
        assert!(halfblocks(&drawn(&diagram, 0, diagram.rows)) > 0);
    }

    #[test]
    fn failures_and_limits_come_back_as_reasons() {
        let limits = Limits::default();
        let reason = |work| match run(work, &Cancel::default(), &limits) {
            Err(reason) => reason,
            Ok(output) => panic!("rendered: {output:?}"),
        };
        let garbage = Work::Image {
            bytes: Arc::new(b"not an image".to_vec()),
            svg: false,
            cols: 9,
            rows: 9,
            picker: Box::new(picker()),
        };
        assert!(reason(garbage).contains("not an image format"));
        let broken =
            Work::Mermaid { source: "flowchart LR\n  A -->".into(), cols: 9, rows: 9, picker: Box::new(picker()) };
        let why = reason(broken);
        assert_ne!(why, "");
        let unknown =
            Work::Mermaid { source: "nonsenseDiagram\n  x".into(), cols: 9, rows: 9, picker: Box::new(picker()) };
        assert!(reason(unknown).contains("not a diagram this renderer reads"));
        let huge = Work::Mermaid { source: "a".repeat(65 * 1024), cols: 9, rows: 9, picker: Box::new(picker()) };
        assert!(reason(huge).contains("64 KiB diagram limit"));
        let mut nodes = String::from("flowchart LR\n");
        for n in 0..501 {
            let _ = writeln!(nodes, "  n{n} --> n{}", n + 1);
        }
        let crowded = Work::Mermaid { source: nodes, cols: 9, rows: 9, picker: Box::new(picker()) };
        assert!(reason(crowded).contains("past the 500 / 1000 limit"));
        let cancel = Cancel::default();
        cancel.cancel();
        let flow =
            Work::Mermaid { source: "flowchart LR\n  A --> B\n".into(), cols: 9, rows: 9, picker: Box::new(picker()) };
        assert_eq!(run(flow, &cancel, &limits).unwrap_err(), "cancelled");
        let text =
            Work::Markdown { text: "x".repeat(17 * 1024 * 1024).into(), width: 40, styles: Styles::terminal(false) };
        assert!(reason(text).contains("render limit"));
    }

    #[test]
    fn images_fit_their_cells_with_their_aspect_ratio() {
        let picker = Picker::halfblocks();
        assert_eq!(fit(32, 32, 40, 10, &picker), (4, 2), "never enlarged");
        assert_eq!(fit(1000, 500, 40, 30, &picker), (40, 10));
        assert_eq!(fit(1000, 2000, 40, 10, &picker), (10, 10), "too tall: narrowed");
    }

    #[test]
    fn the_runner_bounds_concurrency_times_out_and_skips_cancelled_jobs() {
        let runtime = tokio::runtime::Runtime::new().unwrap();
        runtime.block_on(async {
            let limits = Limits { diagram_timeout: Duration::from_millis(1), ..Limits::default() };
            let (runner, mut done) = Runner::new(limits);
            let job = |what: &str, work: Work, cancel: Cancel| Job {
                doc: ("alpha".into(), "/s/a.md".into()),
                what: For::Visual(what.into()),
                stamp: what.into(),
                cancel,
                work,
            };
            let cancelled = Cancel::default();
            cancelled.cancel();
            let text = Work::Markdown { text: "# hi".into(), width: 20, styles: Styles::terminal(false) };
            runner.submit(job("skipped", text.clone(), cancelled));
            runner.submit(job("text", text, Cancel::default()));
            // A big diagram cannot finish in a millisecond. It stays inside the
            // node and edge limits (481 / 480), so only the timeout can stop it.
            let mut big = String::from("flowchart TD\n");
            for n in 0..240 {
                let _ = writeln!(big, "  n{n} --> n{}\n  n{n} --> m{n}", n + 1);
            }
            let slow = Cancel::default();
            runner.submit(job(
                "slow",
                Work::Mermaid { source: big, cols: 80, rows: 40, picker: Box::new(picker()) },
                slow.clone(),
            ));
            let mut seen = Vec::new();
            for _ in 0..2 {
                let finished = tokio::time::timeout(Duration::from_secs(30), done.recv()).await.unwrap().unwrap();
                seen.push((finished.stamp.clone(), finished.outcome.map(|_| ())));
            }
            seen.sort_by(|a, b| a.0.cmp(&b.0));
            assert_eq!(seen[0].0, "slow");
            assert!(seen[0].1.as_ref().unwrap_err().contains("took longer than"), "{seen:?}");
            assert!(slow.cancelled(), "a timed-out job is told to stop");
            assert_eq!(seen[1], ("text".to_string(), Ok(())));
            assert!(
                tokio::time::timeout(Duration::from_millis(200), done.recv()).await.is_err(),
                "nothing for the cancelled job"
            );
        });
    }
}
