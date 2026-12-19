//! Spec 023's previews end to end against a daemon in this process, with
//! the preview tools of this host. Phase 02: `file.preview` gives a PDF's
//! first page as a PNG with its page count (from `pdfinfo`, and from the
//! page tree when `pdfinfo` is hidden), a video's frame with its duration,
//! resolution and codec, and an audio file's duration, codec and tags; a
//! daemon started again with every tool hidden still serves them from its
//! cache. The video and audio are made here with `ffmpeg`. Phase 07: `scry
//! tui` on the sandbox opens each of notes' `samples` in Preview (JSON,
//! YAML and TOML formatted, CSV and TSV tables, the cut-short table's
//! notice, zip and tar.gz trees, a PDF, a video, audio and an unknown
//! binary's fallback), and lists beta's remote `release.zip` while beta's
//! record of `file.read`s (`SCRYNED_TEST_READS`) names no read of it. Each
//! test skips when a tool it needs is missing, unless `SCRYNE_TEST_REQUIRE`
//! names it.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

use scry::native::{Endpoint, Session, describe};
use scryne_client::connection::Config;
use scryne_integration_tests::{Key, Sandbox, Shot, Tty, World, find, fixtures, require, serve, settings};
use scryne_protocol::frame::Frame;
use scryne_protocol::methods::{ClientInfo, ClientKind, ClientProfile, Preview};
use scryne_protocol::types::{Digest, Location, U64};
use serde_json::{Value, json};
use tokio::sync::mpsc;

/// The tools a test needs, or `None` after saying why it skips.
fn tools(test: &str, needed: &[&str]) -> Option<()> {
    for tool in needed {
        if find(tool, &[]).is_none() {
            require::skip(test, tool, &format!("no {tool} on this host"));
            return None;
        }
    }
    Some(())
}

/// A connection to `world`'s daemon.
async fn session(world: &World) -> Session {
    let descriptor = world.descriptor();
    let endpoint = Endpoint::pinned(&descriptor.url, descriptor.spki_sha256);
    let config = Config {
        workspace_id: descriptor.workspace_id,
        client: ClientInfo {
            installation_id: scryned::server::new_id(),
            instance_id: scryned::server::new_id(),
            name: "scryne integration tests".into(),
            version: "0".into(),
            kind: ClientKind::Cli,
            profile: ClientProfile::Light,
        },
        secret: world.mint(),
    };
    Session::open(&endpoint, config).await.unwrap_or_else(|error| panic!("connecting: {error}"))
}

/// A call's result, or its error.
async fn call(session: &mut Session, method: &str, params: Value) -> Result<Value, Value> {
    match session.call(method, params).await {
        Ok(Ok(value)) => Ok(value),
        Ok(Err(error)) => Err(serde_json::to_value(error).unwrap()),
        Err(lost) => panic!("{method}: {}", describe(&lost)),
    }
}

/// The location of `path`, its folder registered as a root.
async fn locate(session: &mut Session, path: &Path) -> Location {
    let native = path.to_string_lossy().trim_start_matches(r"\\?\").to_string();
    let located = call(session, "file.locate", json!({"nativePath": native})).await.unwrap();
    serde_json::from_value(located["file"].clone()).unwrap()
}

/// `file.preview` of `file` at `width` by `height`, with its image's bytes
/// read from its stream and checked against its digest.
async fn preview(session: &mut Session, file: &Location, width: u32, height: u32) -> (Preview, Option<Vec<u8>>) {
    let window = session.initialized().limits.stream_window_bytes;
    let max = usize::try_from(session.initialized().limits.binary_payload_bytes).unwrap();
    let params = json!({"file": file, "width": width, "height": height, "credit": U64(u64::from(window))});
    let result = call(session, "file.preview", params).await.unwrap_or_else(|error| panic!("file.preview: {error}"));
    let preview: Preview = serde_json::from_value(result).unwrap();
    let Some(image) = &preview.image else { return (preview, None) };
    let (mut bytes, mut done) = (Vec::new(), false);
    while !done {
        while let Some(raw) = session.frames.pop_front() {
            let frame = Frame::decode(&raw, max).unwrap();
            if frame.stream == image.stream {
                bytes.extend_from_slice(frame.payload);
                done = frame.last;
            }
        }
        if !done {
            let (_keep, mut never) = mpsc::unbounded_channel::<()>();
            session.wait(&mut never, Duration::from_secs(30)).await.unwrap();
        }
    }
    assert_eq!(Some(Digest::of(&bytes)), image.sha256, "the image matches its digest");
    let finish = json!({"stream": image.stream, "sha256": Digest::of(&bytes)});
    call(session, "stream.finish", finish).await.unwrap();
    (preview, Some(bytes))
}

/// A PNG's width and height, from its header.
fn png_size(png: &[u8]) -> (u32, u32) {
    assert!(png.starts_with(b"\x89PNG\r\n\x1a\n"), "a PNG");
    let number = |at: usize| u32::from_be_bytes(png[at..at + 4].try_into().unwrap());
    (number(16), number(20))
}

/// Runs a test's async body on a runtime of its own.
fn run<T>(body: impl Future<Output = T>) -> T {
    tokio::runtime::Builder::new_multi_thread().enable_all().build().unwrap().block_on(body)
}

/// The PDF fixture, two pages of 200 by 100 points, copied into `world`.
fn pdf(world: &World) -> PathBuf {
    let path = world.work.join("two-pages.pdf");
    std::fs::copy(fixtures().join("previews").join("two-pages.pdf"), &path).unwrap();
    path
}

/// `ffmpeg` making `name` in `world` from a lavfi source.
fn made(world: &World, name: &str, args: &[&str]) -> PathBuf {
    let path = world.work.join(name);
    let ffmpeg = find("ffmpeg", &[]).unwrap();
    let output = Command::new(ffmpeg).args(["-nostdin", "-v", "error"]).args(args).arg("-y").arg(&path).output();
    let output = output.unwrap();
    assert!(output.status.success(), "ffmpeg: {}", String::from_utf8_lossy(&output.stderr));
    path
}

/// A two-second 64 by 48 video.
fn video(world: &World) -> PathBuf {
    made(world, "clip.mp4", &["-f", "lavfi", "-i", "testsrc=size=64x48:rate=10:duration=2", "-c:v", "mpeg4"])
}

/// A second and a half of tone, with a title and an artist.
fn audio(world: &World) -> PathBuf {
    let args = ["-f", "lavfi", "-i", "sine=frequency=440:duration=1.5", "-c:a", "flac"];
    let tags = ["-metadata", "title=A tone", "-metadata", "artist=Scryne"];
    made(world, "tone.flac", &[&args[..], &tags[..]].concat())
}

#[test]
fn a_pdf_gives_its_first_page_and_its_page_count() {
    let test = "a_pdf_gives_its_first_page_and_its_page_count";
    if tools(test, &["pdftoppm", "pdfinfo"]).is_none() {
        return;
    }
    let world = World::new();
    let path = pdf(&world);
    let daemon = serve(&world, settings());
    run(async {
        let mut session = session(&world).await;
        let file = locate(&mut session, &path).await;
        let (wide, png) = preview(&mut session, &file, 640, 480).await;
        assert_eq!(wide.details.pages, Some(2), "{wide:?}");
        assert_eq!(png_size(&png.unwrap()), (640, 320), "the page's width fills the box, in proportion");
        assert_eq!((wide.details.duration_ms, wide.details.codec), (None, None));
        let (tall, png) = preview(&mut session, &file, 100, 480).await;
        assert_eq!((tall.details.pages, png_size(&png.unwrap())), (Some(2), (100, 50)));
        session.close().await;
    });
    drop(daemon);
    // Without pdfinfo the count comes from the page tree.
    let mut world = world;
    world.paths.test_hide_tools = vec!["pdfinfo".into()];
    let daemon = serve(&world, settings());
    run(async {
        let mut session = session(&world).await;
        let file = locate(&mut session, &path).await;
        let (counted, png) = preview(&mut session, &file, 300, 200).await;
        assert_eq!(counted.details.pages, Some(2), "{counted:?}");
        assert_eq!(png_size(&png.unwrap()), (200, 100), "the box's shorter side, the page's size unknown");
        session.close().await;
    });
    drop(daemon);
}

#[test]
fn a_video_gives_a_frame_and_its_details_and_audio_its_details() {
    let test = "a_video_gives_a_frame_and_its_details_and_audio_its_details";
    if tools(test, &["ffmpeg", "ffprobe"]).is_none() {
        return;
    }
    let world = World::new();
    let (clip, tone) = (video(&world), audio(&world));
    let daemon = serve(&world, settings());
    run(async {
        let mut session = session(&world).await;
        let clip = locate(&mut session, &clip).await;
        let (frame, png) = preview(&mut session, &clip, 640, 480).await;
        let details = &frame.details;
        assert_eq!(details.duration_ms, Some(U64(2000)), "{frame:?}");
        assert_eq!((details.width, details.height, details.codec.as_deref()), (Some(64), Some(48), Some("mpeg4")));
        assert_eq!(png_size(&png.unwrap()), (64, 48), "a frame is never scaled up");
        let (_, small) = preview(&mut session, &clip, 32, 32).await;
        assert_eq!(png_size(&small.unwrap()), (32, 24), "scaled down to fit, in proportion");
        let tone = locate(&mut session, &tone).await;
        let (sound, none) = preview(&mut session, &tone, 640, 480).await;
        assert_eq!(none, None, "audio has no image");
        let details = &sound.details;
        assert_eq!((details.duration_ms, details.codec.as_deref()), (Some(U64(1500)), Some("flac")), "{sound:?}");
        let tags = details.tags.clone().unwrap();
        assert_eq!((tags["title"].as_str(), tags["artist"].as_str()), ("A tone", "Scryne"));
        assert_eq!((details.width, details.pages), (None, None));
        session.close().await;
    });
    drop(daemon);
}

#[test]
fn a_second_request_is_served_from_the_cache() {
    let test = "a_second_request_is_served_from_the_cache";
    if tools(test, &["pdftoppm", "ffmpeg", "ffprobe"]).is_none() {
        return;
    }
    let world = World::new();
    let (path, clip) = (pdf(&world), video(&world));
    let daemon = serve(&world, settings());
    let first = run(async {
        let mut session = session(&world).await;
        let (paper, clip) = (locate(&mut session, &path).await, locate(&mut session, &clip).await);
        let first = (preview(&mut session, &paper, 320, 240).await, preview(&mut session, &clip, 320, 240).await);
        let again = (preview(&mut session, &paper, 320, 240).await, preview(&mut session, &clip, 320, 240).await);
        assert_eq!(first.0.1, again.0.1, "the same page");
        assert_eq!(first.1.1, again.1.1, "the same frame");
        session.close().await;
        first
    });
    drop(daemon);
    // A daemon that finds no tool at all still has what the first made.
    let mut world = world;
    world.paths.test_hide_tools = ["pdftoppm", "pdfinfo", "ffmpeg", "ffprobe"].map(String::from).to_vec();
    let daemon = serve(&world, settings());
    run(async {
        let mut session = session(&world).await;
        let (paper, clip) = (locate(&mut session, &path).await, locate(&mut session, &clip).await);
        let (page, png) = preview(&mut session, &paper, 320, 240).await;
        assert_eq!((page.details, png), (first.0.0.details, first.0.1), "the page, from the cache");
        let (frame, png) = preview(&mut session, &clip, 320, 240).await;
        assert_eq!((frame.details, png), (first.1.0.details, first.1.1), "the frame, from the cache");
        let other = json!({"file": paper, "width": 100, "height": 100});
        let error = call(&mut session, "file.preview", other).await.unwrap_err();
        assert_eq!(error["data"]["details"]["tool"], "pdftoppm", "another size is made again: {error}");
        session.close().await;
    });
    drop(daemon);
}

/// `scry tui` on a new sandbox at 140 by 36, with truecolor claimed so
/// pictures draw in half blocks, notes expanded, and Documents maximized
/// once `settings.json` of notes' samples is open in it.
fn samples(sandbox: &Sandbox) -> Tty {
    let tty = sandbox.started_with(140, 36, "unicode", &[("COLORTERM", "truecolor")]);
    tty.click(tty.shot().locate("▸ ◇ notes"));
    tty.key(Key::Right);
    tty.wait_for("▸ samples");
    open(&tty, "settings.json");
    tty.click(tty.shot().locate("⊞ Layout"));
    tty.click(tty.wait_for("Maximize").locate("Maximize"));
    tty.wait_for("Documents ⊟");
    tty
}

/// Opens `name` of notes' samples folder with Find file, once its tab
/// shows.
fn open(tty: &Tty, name: &str) {
    tty.key(Key::Ctrl('p'));
    tty.key(Key::Backspace);
    tty.type_text(name);
    tty.wait_for(&format!("samples/{name}"));
    tty.key(Key::Enter);
    tty.wait_for(&format!("· {name} ×"));
}

/// Show Preview on the focused document.
fn preview_shown(tty: &Tty) {
    tty.keys(&[Key::Ctrl('k'), Key::Char('e'), Key::Char('p')]);
    tty.wait_for("formatted, read only");
}

/// The row of `shot` where `text` first shows.
fn row(shot: &Shot, text: &str) -> u16 {
    shot.find(text).unwrap_or_else(|| panic!("{text:?} is shown:\n{}", shot.text())).1
}

/// Spec 023 acceptance 5, the files Preview shows without a tool: JSON,
/// YAML and TOML formatted in their own key order with fold markers, a
/// CSV of 1001 rows as a table that ends, past its 1000th row, with the
/// notice, a TSV table with none, zip and tar.gz trees with sizes and
/// dates, folders first, and an unknown binary's fallback with Open in
/// default app and no Source.
#[test]
fn data_tables_archives_and_an_unknown_binary_open_in_preview_on_a_temporary_daemon() {
    let sandbox = Sandbox::new();
    let tty = samples(&sandbox);

    preview_shown(&tty);
    let shot = tty.wait_for("▾ {");
    let order: Vec<u16> = ["\"name\": \"notes\"", "\"version\": \"1.2.0\"", "\"private\": true", "▾   \"scripts\": {"]
        .iter()
        .map(|text| row(&shot, text))
        .collect();
    assert!(order.is_sorted() && order[0] < order[3], "the file's own key order:\n{}", shot.text());
    assert!(shot.contains("\"email\": \"ada@example.invalid\""), "{}", shot.text());
    open(&tty, "compose.yaml");
    preview_shown(&tty);
    let shot = tty.wait_for("▾ services:");
    assert!(row(&shot, "▾   web:") < row(&shot, "▾   api:"), "web, then api, as written:\n{}", shot.text());
    assert!(shot.contains("- \"8080:80\""), "a flow sequence over lines:\n{}", shot.text());
    open(&tty, "config.toml");
    preview_shown(&tty);
    let shot = tty.wait_for("▾ [server]");
    assert!(row(&shot, "title = \"Notes\"") < row(&shot, "▾ [server]"), "{}", shot.text());
    assert!(shot.contains("port = 8080") && shot.contains("[[mirrors]]"), "{}", shot.text());

    open(&tty, "rows.csv");
    preview_shown(&tty);
    let shot = tty.wait_for("1   │City 0001│South");
    assert!(shot.contains("id  │city     │region"), "the first row is the header:\n{}", shot.text());
    assert!(!shot.contains("Showing 1,000"), "the notice ends the table:\n{}", shot.text());
    // Go to line past the table lands on the notice, under row 1000.
    tty.keys(&[Key::Ctrl('k'), Key::Char('s'), Key::Char('l')]);
    tty.type_text("1003");
    tty.key(Key::Enter);
    let shot = tty.wait_for("Showing 1,000 of 1,001 rows · Source shows all");
    assert_eq!(row(&shot, "1000│City 1000") + 1, row(&shot, "Showing 1,000"), "{}", shot.text());
    open(&tty, "columns.tsv");
    preview_shown(&tty);
    let shot = tty.wait_for("beacon│project│7");
    assert!(shot.contains("name  │kind") && !shot.contains("Showing"), "a whole table has no notice:\n{}", shot.text());

    // Archives open in Preview, as their tree.
    open(&tty, "bundle.zip");
    let shot = tty.wait_for("· guide.md");
    assert!(row(&shot, "▾ docs") < row(&shot, "· CHANGES.txt"), "folders first:\n{}", shot.text());
    let guide = shot.line(row(&shot, "· guide.md"));
    assert!(guide.contains("689 B") && guide.contains("2026-03-14"), "size and date columns: {guide}");
    open(&tty, "backup.tar.gz");
    let shot = tty.wait_for("· february.md");
    assert!(row(&shot, "▾ backup") < row(&shot, "▾ 2026"), "{}", shot.text());
    assert!(row(&shot, "▾ 2026") < row(&shot, "· notes.md"), "a folder before its files:\n{}", shot.text());
    assert!(shot.line(row(&shot, "· february.md")).contains("2026-02-01"), "{}", shot.text());

    open(&tty, "blob.bin");
    let shot = tty.wait_for("A binary file of a type Preview does not show");
    assert!(shot.contains("[ Open in default app ]") && !shot.contains("[ Source ]"), "{}", shot.text());
}

/// Spec 023 acceptance 5, the files Preview shows with the daemon's tools:
/// a PDF's first page, in half blocks, with its page count; a video's
/// frame with its duration, resolution and codec; audio's duration, codec
/// and tags.
#[test]
fn a_pdf_a_video_and_audio_open_in_preview_on_a_temporary_daemon() {
    let test = "a_pdf_a_video_and_audio_open_in_preview_on_a_temporary_daemon";
    if tools(test, &["pdftoppm", "pdfinfo", "ffmpeg", "ffprobe"]).is_none() {
        return;
    }
    let sandbox = Sandbox::new();
    let tty = samples(&sandbox);
    let pictured = |details: &str| {
        tty.wait_for(details);
        let shot = tty.wait_gone("Rendering…");
        assert!(shot.contains("shown in half blocks"), "{}", shot.text());
        let blocks = shot.lines().iter().filter(|line| line.contains(['▀', '▄'])).count();
        assert!(blocks > 1, "the picture above the details:\n{}", shot.text());
        assert!(shot.lines().iter().rposition(|line| line.contains(['▀', '▄'])) < Some(row(&shot, details).into()));
    };
    open(&tty, "two-pages.pdf");
    pictured("2 pages · 650 B");
    open(&tty, "clip.mp4");
    pictured("0:02 · 320×180 · mpeg4 · 7 KiB");
    open(&tty, "tone.mp3");
    let shot = tty.wait_for("0:02 · mp3 · 4 KiB");
    assert!(shot.contains("artist: Scryne") && shot.contains("title: A tone"), "{}", shot.text());
    assert!(!shot.lines().iter().any(|line| line.contains(['▀', '▄'])), "audio has no picture:\n{}", shot.text());
}

/// Spec 023 acceptance 5's remote archive: beta's `release.zip` in beacon
/// lists in Preview, while beta's record of `file.read`s, which names
/// beacon's README.md once it is open, names no read of the archive.
#[test]
fn a_remote_archive_is_listed_without_being_read_whole() {
    let mut sandbox = Sandbox::new();
    let record = sandbox.beta.root.join("reads.jsonl");
    let at = record.to_string_lossy().into_owned();
    sandbox.restart_with("beta", &[("SCRYNED_TEST_READS", &at)]);
    let reads = || -> Vec<String> {
        let text = std::fs::read_to_string(&record).unwrap_or_default();
        text.lines()
            .map(|line| {
                serde_json::from_str::<Value>(line).expect("a recorded read is JSON")["path"]
                    .as_str()
                    .unwrap_or_default()
                    .to_string()
            })
            .collect()
    };
    let tty = sandbox.started(140, 36);
    tty.click(tty.shot().locate("▸ ◇ beacon"));
    tty.key(Key::Right);
    tty.click(tty.wait_for("· README.md").locate("README.md"));
    tty.key(Key::Enter);
    tty.wait_for("A fixture repository for the Scry TUI");
    assert!(reads().iter().any(|path| path.contains("README.md")), "the record holds reads: {:?}", reads());
    tty.click(tty.wait_for("· release.zip").locate("release.zip"));
    tty.key(Key::Enter);
    let shot = tty.wait_for("· LICENSE");
    assert!(row(&shot, "▾ beacon-1.0") < row(&shot, "▾ bin"), "{}", shot.text());
    assert!(shot.line(row(&shot, "· LICENSE")).contains("630 B"), "{}", shot.text());
    let read = reads();
    assert!(!read.iter().any(|path| path.contains("release.zip")), "the archive was never read: {read:?}");
}
