//! Spec 023's previews end to end against a daemon in this process, with
//! the preview tools of this host. Phase 02: `file.preview` gives a PDF's
//! first page as a PNG with its page count (from `pdfinfo`, and from the
//! page tree when `pdfinfo` is hidden), a video's frame with its duration,
//! resolution and codec, and an audio file's duration, codec and tags; a
//! daemon started again with every tool hidden still serves them from its
//! cache. The video and audio are made here with `ffmpeg`. Each test skips
//! when a tool it needs is missing, unless `SCRYNE_TEST_REQUIRE` names it.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

use scry::native::{Endpoint, Session, describe};
use scryne_client::connection::Config;
use scryne_integration_tests::{World, find, fixtures, require, serve, settings};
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
