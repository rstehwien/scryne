//! scryned serving sessions over its local socket (spec 011 R4–R6), driven
//! through `scryne-client` and, for what a client never sends, by hand.

use std::time::{Duration, Instant};

use scryne_client::{Event, SendError};
use scryne_protocol::{
    AttachMode, DaemonEvent, Reply, Request, SessionChanged, Size, Source, Status, StatusAction, UNSUPPORTED,
    WatchRule, envelope,
};
use scryne_transport::{Link, LinkError};
use scryned_test_support::*;
use serde_json::json;
use uuid::Uuid;

fn attach(link: &mut Link, session_id: Uuid, mode: AttachMode) -> u32 {
    match link.request(Request::SessionAttach { session_id, mode }, WAIT).unwrap() {
        Reply::Attached { stream } => stream,
        other => panic!("attach replied {other:?}"),
    }
}

fn changed(link: &mut Link, session_id: Uuid, pick: impl Fn(&SessionChanged) -> bool) -> SessionChanged {
    wait_for(link, |event| match event {
        Event::Session { event: DaemonEvent::SessionChanged(changed), .. }
            if changed.session_id == session_id && pick(changed) =>
        {
            Some(changed.clone())
        }
        _ => None,
    })
}

fn list(link: &mut Link) -> Vec<scryne_protocol::SessionInfo> {
    match link.request(Request::SessionList {}, WAIT).unwrap() {
        Reply::Sessions(sessions) => sessions,
        other => panic!("list replied {other:?}"),
    }
}

#[test]
fn a_created_session_is_listed_and_announced_to_every_connection() {
    let daemon = TestDaemon::start("create");
    let mut a = daemon.link();
    let mut b = daemon.link_as(2);
    assert_eq!(a.welcome().workspace.id, daemon.daemon.workspace().id);
    let info = create(&mut a, &["cat"]);
    assert!(info.pid > 0);
    assert_eq!(info.size, SIZE);
    for link in [&mut a, &mut b] {
        let created = wait_for(link, |event| match event {
            Event::Session { event: DaemonEvent::SessionCreated(created), .. } => Some(created.clone()),
            _ => None,
        });
        assert_eq!(created.session_id, info.session_id);
    }
    let listed = list(&mut b);
    assert_eq!(listed.iter().map(|s| s.session_id).collect::<Vec<_>>(), [info.session_id]);
    assert_eq!(listed[0].argv, ["cat"]);

    // One ID makes one session.
    let mut again = create_request(&["cat"]);
    again.session_id = info.session_id;
    match a.request(Request::SessionCreate(again), WAIT) {
        Err(LinkError::Error(error)) => assert_eq!(error.code, "exists"),
        other => panic!("a second create replied {other:?}"),
    }

    // `daemon.stop` without `confirm` only lists.
    match a.request(Request::DaemonStop { confirm: false, sessions: None }, WAIT).unwrap() {
        Reply::Stopping(sessions) => assert_eq!(sessions[0].session_id, info.session_id),
        other => panic!("stop replied {other:?}"),
    }
    assert_eq!(list(&mut a).len(), 1);

    // `meta` is kept as given.
    let meta = json!({"label": "build", "icon": "hammer"}).as_object().unwrap().clone();
    a.request(Request::SessionMeta { session_id: info.session_id, meta: meta.clone() }, WAIT).unwrap();
    assert_eq!(list(&mut a)[0].meta, meta);
}

#[test]
fn the_session_id_and_terminal_reach_the_process() {
    let daemon = TestDaemon::start("env");
    let mut link = daemon.link();
    let mut request = create_request(&["sh", "-c", "echo id=$SCRYNE_SESSION_ID term=$TERM x=$X; exec cat"]);
    request.env.insert("X".into(), "y".into());
    request.env.insert("SCRYNE_SESSION_ID".into(), "spoofed".into());
    let info = create_with(&mut link, request);
    attach(&mut link, info.session_id, AttachMode::View);
    let mut screen = Screen::default();
    let expected = format!("id={} term=xterm-256color x=y", info.session_id);
    screen.until(&mut link, |text| text.contains(&expected));
}

#[test]
fn attach_sends_a_checkpoint_then_output_and_the_controller_types() {
    let daemon = TestDaemon::start("attach");
    let mut link = daemon.link();
    let info = create(&mut link, &["sh", "-c", "printf 'first\\n\\033]0;my title\\007'; exec cat"]);
    let title = changed(&mut link, info.session_id, |changed| changed.title.is_some()).title;
    assert_eq!(title.as_deref(), Some("my title"));
    attach(&mut link, info.session_id, AttachMode::Control);
    let mut screen = Screen::default();
    screen.until(&mut link, |text| text.starts_with("first"));
    assert_eq!(screen.checkpoints, 1);
    let conn = link.conn();
    assert!(link.client().is_controller(conn, info.session_id));
    link.input(info.session_id, b"second\r").unwrap();
    // The terminal's echo, then cat's copy.
    screen.until(&mut link, |text| text == "first\nsecond\nsecond");
}

/// Numbered lines in `text`, which must run without a gap or a repeat.
fn numbered(text: &str) -> Vec<u32> {
    let numbers: Vec<u32> = text.lines().filter_map(|line| line.strip_prefix("line")?.parse().ok()).collect();
    for pair in numbers.windows(2) {
        assert_eq!(pair[1], pair[0] + 1, "lines run on without a gap or repeat");
    }
    numbers
}

#[test]
fn an_attach_while_output_flows_has_no_gap_or_duplicate() {
    let daemon = TestDaemon::start("reattach");
    let mut first = daemon.link();
    let script = "i=0; while [ $i -lt 3000 ]; do echo line$i; i=$((i+1)); done; exec cat";
    let info = create(&mut first, &["sh", "-c", script]);
    attach(&mut first, info.session_id, AttachMode::View);
    let mut whole = Screen::default();
    // Attach again partway through the output.
    whole.until(&mut first, |text| text.contains("line300"));
    let mut second = daemon.link_as(2);
    attach(&mut second, info.session_id, AttachMode::View);
    let mut joined = Screen::default();
    let done = |text: &str| text.ends_with("line2999");
    whole.until(&mut first, done);
    joined.until(&mut second, done);
    assert_eq!(numbered(&whole.text()), (0..3000).collect::<Vec<_>>());
    assert_eq!(joined.text(), whole.text());

    // Detached and attached again on a new connection: the same screen.
    drop(second);
    let mut third = daemon.link_as(3);
    attach(&mut third, info.session_id, AttachMode::View);
    let mut again = Screen::default();
    again.until(&mut third, done);
    assert_eq!(again.text(), whole.text());
}

#[test]
fn the_newest_control_attach_is_the_controller_and_viewers_cannot_type() {
    let daemon = TestDaemon::start("control");
    let mut a = daemon.link();
    let mut b = daemon.link_as(2);
    let info = create(&mut a, &["cat"]);
    let id = info.session_id;
    let a_stream = attach(&mut a, id, AttachMode::Control);
    let b_stream = attach(&mut b, id, AttachMode::Control);
    assert_ne!(a_stream, b_stream, "stream IDs are unique across connections");
    wait_for(&mut a, |event| matches!(event, Event::ControlLost { session_id, .. } if *session_id == id).then_some(()));
    let mut screen = Screen::default();
    let now = wait_for(&mut b, |event| {
        screen.apply(event);
        match event {
            Event::Session { event: DaemonEvent::SessionChanged(changed), .. } => {
                changed.controller.as_ref().filter(|c| c.stream == b_stream).cloned()
            }
            _ => None,
        }
    });
    assert_eq!(now.client_id, Uuid::from_u128(2));
    assert!(matches!(a.input(id, b"x"), Err(LinkError::Send(SendError::NotController))));

    // The demoted client's input, sent anyway, is dropped.
    a.write_raw(&envelope::encode_data(a_stream, b"zzz\r").unwrap()).unwrap();
    std::thread::sleep(Duration::from_millis(200));
    b.input(id, b"ok\r").unwrap();
    screen.until(&mut b, |text| text.contains("ok\nok"));
    assert!(!screen.text().contains("zzz"), "{}", screen.text());

    // A detached controller leaves the session with none.
    b.request(Request::SessionDetach { stream: b_stream }, WAIT).unwrap();
    let after = changed(&mut a, id, |changed| changed.controller.is_none());
    assert_eq!(after.controller, None);
}

#[test]
fn viewers_neither_type_nor_resize_and_the_controller_resizes() {
    let daemon = TestDaemon::start("resize");
    let mut control = daemon.link();
    let info = create(&mut control, &["cat"]);
    let id = info.session_id;
    let mut viewer = Raw::connect(&daemon.socket);
    let attached = viewer.request(1, Request::SessionAttach { session_id: id, mode: AttachMode::View }).unwrap();
    let view_stream = u32::try_from(attached["stream"].as_u64().unwrap()).unwrap();
    viewer.write(&envelope::encode_data(view_stream, b"viewer\r").unwrap());
    let bigger = Size { cols: 100, rows: 30 };
    let refused = viewer.request(2, Request::SessionResize { session_id: id, size: bigger }).unwrap_err();
    assert_eq!(refused.code, "not-controller");

    attach(&mut control, id, AttachMode::Control);
    control.request(Request::SessionResize { session_id: id, size: bigger }, WAIT).unwrap();
    assert_eq!(list(&mut control)[0].size, bigger);
    // The viewer gets a fresh checkpoint of the new size.
    loop {
        match viewer.message() {
            Some(scryne_protocol::ToClient::Event(DaemonEvent::SessionCheckpoint(checkpoint)))
                if checkpoint.size == bigger =>
            {
                break;
            }
            Some(_) => {}
            None => panic!("closed"),
        }
    }
    control.input(id, b"typed\r").unwrap();
    let mut screen = Screen::default();
    screen.until(&mut control, |text| text.contains("typed\ntyped"));
    assert!(!screen.text().contains("viewer"), "{}", screen.text());
}

#[test]
fn end_hangs_up_and_an_exit_removes_the_session() {
    let daemon = TestDaemon::start("end");
    let mut link = daemon.link();
    let info = create(&mut link, &["cat"]);
    link.request(Request::SessionEnd { session_id: info.session_id }, WAIT).unwrap();
    let exited = changed(&mut link, info.session_id, |changed| changed.exit.is_some());
    assert_eq!(exited.exit.unwrap().signal, Some(libc::SIGHUP));
    wait_for(&mut link, |event| match event {
        Event::Session { event: DaemonEvent::SessionRemoved { session_id }, .. } if *session_id == info.session_id => {
            Some(())
        }
        _ => None,
    });
    assert_eq!(list(&mut link), [] as [scryne_protocol::SessionInfo; 0]);

    let info = create(&mut link, &["sh", "-c", "exit 3"]);
    let exited = changed(&mut link, info.session_id, |changed| changed.exit.is_some());
    assert_eq!(exited.exit.unwrap().code, Some(3));
    assert_eq!(exited.status.state, Status::Error);
    assert_eq!(exited.status.source, Source::Exit);
    let gone = Request::SessionAttach { session_id: info.session_id, mode: AttachMode::View };
    std::thread::sleep(Duration::from_millis(100));
    match link.request(gone, WAIT) {
        Err(LinkError::Error(error)) => assert_eq!(error.code, "not-found"),
        other => panic!("attaching an exited session replied {other:?}"),
    }
}

#[test]
fn end_kills_what_ignores_the_hangup_after_three_seconds() {
    let daemon = TestDaemon::start("kill");
    let mut link = daemon.link();
    let info = create(&mut link, &["sh", "-c", "trap '' HUP; echo ready; while :; do sleep 0.1; done"]);
    attach(&mut link, info.session_id, AttachMode::View);
    Screen::default().until(&mut link, |text| text.contains("ready"));
    let asked = Instant::now();
    link.request(Request::SessionEnd { session_id: info.session_id }, WAIT).unwrap();
    let exited = changed(&mut link, info.session_id, |changed| changed.exit.is_some());
    assert_eq!(exited.exit.unwrap().signal, Some(libc::SIGKILL));
    assert!(asked.elapsed() >= Duration::from_secs(3), "{:?}", asked.elapsed());
}

#[test]
fn status_follows_reports_patterns_and_requests() {
    let daemon = TestDaemon::start("status");
    let mut link = daemon.link();
    let report =
        create(&mut link, &["sh", "-c", "printf '\\033]7501;state=working:app=claude:title=Rml4\\033\\\\'; exec cat"]);
    let working = changed(&mut link, report.session_id, |changed| changed.status.state == Status::Working);
    assert_eq!(working.status.source, Source::Report);
    assert_eq!(working.status.app.as_deref(), Some("claude"));
    assert_eq!(working.status.title.as_deref(), Some("Fix"));
    assert!(working.status.agent);

    let mut request = create_request(&["sh", "-c", "printf 'Password: '; exec cat"]);
    request.watch = vec![WatchRule { pattern: "Password:".into(), state: None, until: None }];
    let watched = create_with(&mut link, request);
    let needs = changed(&mut link, watched.session_id, |changed| changed.status.state == Status::NeedsInput);
    assert_eq!(needs.status.source, Source::Pattern);
    assert!(needs.status.unread);
    let action = Request::SessionStatus { session_id: watched.session_id, action: StatusAction::Clear };
    link.request(action, WAIT).unwrap();
    let cleared = changed(&mut link, watched.session_id, |changed| changed.status.state == Status::Idle);
    assert_eq!(cleared.status.source, Source::Manual);
    assert!(!cleared.status.unread);
}

#[test]
fn the_emulator_answers_the_queries_it_models() {
    let daemon = TestDaemon::start("query");
    let mut link = daemon.link();
    let script = "stty -echo -icanon min 1; printf '\\033[6n'; dd bs=1 count=6 2>/dev/null | od -An -c; exec cat";
    let info = create(&mut link, &["sh", "-c", script]);
    attach(&mut link, info.session_id, AttachMode::View);
    Screen::default().until(&mut link, |text| text.contains("[   1   ;   1   R"));
}

#[test]
fn clear_sends_every_client_a_fresh_checkpoint() {
    let daemon = TestDaemon::start("clear");
    let mut link = daemon.link();
    let info = create(&mut link, &["sh", "-c", "echo old; echo older; exec cat"]);
    attach(&mut link, info.session_id, AttachMode::Control);
    let mut screen = Screen::default();
    screen.until(&mut link, |text| text.contains("older"));
    link.request(Request::SessionClear { session_id: info.session_id }, WAIT).unwrap();
    screen.until(&mut link, |text| !text.contains("old"));
    assert_eq!(screen.checkpoints, 2);
    link.input(info.session_id, b"new\r").unwrap();
    screen.until(&mut link, |text| text == "new\nnew");
}

#[test]
fn an_unknown_request_is_unsupported_and_the_connection_stays() {
    let daemon = TestDaemon::start("unsupported");
    let mut raw = Raw::connect(&daemon.socket);
    let unknown = json!({"t": "session.teleport", "id": 7});
    raw.write(&envelope::encode_control(unknown.as_object().unwrap()).unwrap());
    assert_eq!(raw.reply(7).unwrap_err().code, UNSUPPORTED);
    let bad = json!({"t": "session.attach", "id": 8, "session_id": "nope"});
    raw.write(&envelope::encode_control(bad.as_object().unwrap()).unwrap());
    assert_eq!(raw.reply(8).unwrap_err().code, scryne_protocol::INVALID);
    raw.request(9, Request::Ping {}).unwrap();
}

#[test]
fn a_broken_frame_ends_the_connection_with_a_protocol_error() {
    let daemon = TestDaemon::start("broken");
    let mut raw = Raw::connect(&daemon.socket);
    // Frame type 2 must be understood, and is not.
    raw.write(&[0, 0, 0, 5, 2, 0, 0, 0, 0]);
    assert!(matches!(raw.message(), Some(scryne_protocol::ToClient::ProtocolError { .. })));
    assert_eq!(raw.message(), None);

    // Before `hello` too: the daemon answers, then closes.
    let mut raw = Raw::open(&daemon.socket);
    raw.write(b"HELLO?\0\0");
    assert!(matches!(raw.message(), Some(scryne_protocol::ToClient::ProtocolError { .. })));
    assert_eq!(raw.message(), None);
}

#[test]
fn a_peer_running_as_another_user_is_refused() {
    let daemon = TestDaemon::start_as("uid", own_uid() + 1);
    let mut raw = Raw::open(&daemon.socket);
    raw.write(&scryne_protocol::PREAMBLE);
    assert_eq!(raw.message(), None, "closed with nothing sent");
    assert!(Link::connect(&daemon.socket, identity(1), WAIT).is_err());
}

#[test]
fn the_socket_is_private() {
    use std::os::unix::fs::PermissionsExt;
    let daemon = TestDaemon::start("modes");
    let mode = |path: &std::path::Path| std::fs::metadata(path).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode(daemon.socket.parent().unwrap()), 0o700);
    assert_eq!(mode(&daemon.socket), 0o600);
    assert_eq!(daemon.socket.file_name().unwrap(), "scryned-p0.1.sock");
    // The workspace ID is kept in the state directory.
    let kept = std::fs::read_to_string(daemon.dir.join("state/workspace-id")).unwrap();
    assert_eq!(kept.trim(), daemon.daemon.workspace().id.to_string());
}

#[test]
fn an_attach_mid_sequence_gets_the_rest_of_the_sequence_as_output() {
    let daemon = TestDaemon::start("midsequence");
    let mut link = daemon.link();
    // The output pauses inside `ESC [ 3 1 m`.
    let info = create(&mut link, &["sh", "-c", "printf 'a\\033[3'; sleep 1; printf '1mred\\033[0m\\n'; exec cat"]);
    std::thread::sleep(Duration::from_millis(400));
    attach(&mut link, info.session_id, AttachMode::View);
    let mut screen = Screen::default();
    screen.until(&mut link, |text| text.contains("red"));
    assert_eq!(screen.text(), "ared");
}

#[test]
fn meta_over_4_kib_is_refused() {
    let daemon = TestDaemon::start("meta-limit");
    let mut link = daemon.link();
    let big = json!({"label": "x".repeat(scryne_protocol::MAX_META)}).as_object().unwrap().clone();
    let mut request = create_request(&["cat"]);
    request.meta = big.clone();
    match link.request(Request::SessionCreate(request), WAIT) {
        Err(LinkError::Error(error)) => assert_eq!(error.code, scryne_protocol::INVALID),
        other => panic!("an oversized meta replied {other:?}"),
    }
    assert_eq!(daemon.daemon.session_count(), 0);
    let info = create(&mut link, &["cat"]);
    match link.request(Request::SessionMeta { session_id: info.session_id, meta: big }, WAIT) {
        Err(LinkError::Error(error)) => assert_eq!(error.code, scryne_protocol::INVALID),
        other => panic!("an oversized meta replied {other:?}"),
    }
}

#[test]
fn a_refusal_quotes_a_huge_client_name_briefly() {
    let daemon = TestDaemon::start("huge-hello");
    let mut raw = Raw::open(&daemon.socket);
    raw.write(&scryne_protocol::PREAMBLE);
    let other_level = scryne_protocol::ProtocolVersion::new(0, scryne_protocol::PROTOCOL.minor + 1);
    // A refusal quoting the name whole would not fit in a frame.
    raw.send(&longest_hello(other_level));
    match raw.message() {
        Some(scryne_protocol::ToClient::Refuse(refuse)) => {
            assert!(refuse.message.len() < 1000, "{}", refuse.message.len());
        }
        other => panic!("a refusal was expected, got {other:?}"),
    }
}

/// A `hello` at `protocol` whose client name is the longest one that fits
/// in a frame.
fn longest_hello(protocol: scryne_protocol::ProtocolVersion) -> scryne_protocol::ToDaemon {
    let hello = |length: usize| {
        scryne_protocol::ToDaemon::Hello(scryne_protocol::Hello {
            protocol,
            client: scryne_protocol::ClientInfo { name: "n".repeat(length), version: "0".into() },
            client_id: Uuid::from_u128(98),
            role: scryne_protocol::Role::Cli,
            capabilities: Vec::new(),
        })
    };
    let empty = scryne_protocol::Encode::frame(&hello(0)).unwrap().len() - 9;
    let longest = envelope::MAX_PAYLOAD - empty;
    assert!(scryne_protocol::Encode::frame(&hello(longest + 1)).is_err());
    hello(longest)
}

#[test]
fn a_welcomed_client_with_a_huge_name_leaves_listings_whole() {
    let daemon = TestDaemon::start("huge-name");
    let mut link = daemon.link();
    let info = create(&mut link, &["cat"]);
    let mut raw = Raw::open(&daemon.socket);
    raw.write(&scryne_protocol::PREAMBLE);
    raw.send(&longest_hello(scryne_protocol::PROTOCOL));
    assert!(matches!(raw.message(), Some(scryne_protocol::ToClient::Welcome(_))));
    raw.keep_data = false;
    raw.request(1, Request::SessionAttach { session_id: info.session_id, mode: AttachMode::Control }).unwrap();
    // As controller, the client is named in every listing of the session,
    // which a name quoted whole would make too large for a frame.
    let listed = list(&mut link);
    let name = listed[0].controller.as_ref().map(|controller| controller.client.name.len());
    assert!(name.is_some_and(|name| name < 1000), "{name:?}");
}

#[test]
fn a_create_whose_reply_is_too_large_leaves_no_session() {
    use scryne_protocol::{Encode as _, ToDaemon};
    let daemon = TestDaemon::start("create-too-large");
    let mut link = daemon.link();
    // The request just fits in a frame; the reply, which adds the PID and
    // status, does not. `sh -c` ignores the arguments after its command.
    // About 1 MiB of argv needs `ARG_MAX` of that much (`ulimit -s` of
    // 4 MiB or more); under less the create fails `spawn` instead.
    let mut request = create_request(&["sh", "-c", "exec cat"]);
    let payload = |request: &scryne_protocol::SessionCreate| {
        ToDaemon::Request { id: 1_000_000, request: Request::SessionCreate(request.clone()) }.frame().unwrap().len() - 9
    };
    let target = envelope::MAX_PAYLOAD - 64;
    while payload(&request) + 100_003 < target {
        request.argv.push("x".repeat(100_000));
    }
    request.argv.push("x".repeat(target - payload(&request) - 3));
    match link.request(Request::SessionCreate(request), WAIT) {
        Err(LinkError::Error(error)) => assert_eq!(error.code, scryne_protocol::TOO_LARGE),
        other => panic!("the create replied {other:?}"),
    }
    let deadline = Instant::now() + WAIT;
    while daemon.daemon.session_count() > 0 && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(20));
    }
    assert_eq!(daemon.daemon.session_count(), 0, "the session the client never heard of is ended");
}

#[test]
fn a_size_without_cells_or_over_the_largest_is_invalid() {
    let daemon = TestDaemon::start("size-limit");
    let mut link = daemon.link();
    let wide = Size { cols: Size::MAX.cols + 1, rows: 24 };
    let tall = Size { cols: 80, rows: Size::MAX.rows + 1 };
    for size in [wide, tall, Size { cols: 0, rows: 24 }] {
        let mut request = create_request(&["cat"]);
        request.size = size;
        match link.request(Request::SessionCreate(request), WAIT) {
            Err(LinkError::Error(error)) => assert_eq!(error.code, scryne_protocol::INVALID, "{size:?}"),
            other => panic!("{size:?} replied {other:?}"),
        }
    }
    assert_eq!(daemon.daemon.session_count(), 0);
    let info = create(&mut link, &["cat"]);
    attach(&mut link, info.session_id, AttachMode::Control);
    for size in [wide, tall] {
        match link.request(Request::SessionResize { session_id: info.session_id, size }, WAIT) {
            Err(LinkError::Error(error)) => assert_eq!(error.code, scryne_protocol::INVALID, "{size:?}"),
            other => panic!("{size:?} replied {other:?}"),
        }
    }
    link.request(Request::SessionResize { session_id: info.session_id, size: Size::MAX }, WAIT).unwrap();
}

#[test]
fn a_reply_too_large_for_a_frame_is_an_error_and_the_connection_stays() {
    let daemon = TestDaemon::start("too-large");
    let mut link = daemon.link();
    // Each argument under Linux's 128 KiB limit; each session's argv about 600 KB.
    let long = "x".repeat(100_000);
    let mut argv = vec!["sh", "-c", "exec cat"];
    argv.extend(std::iter::repeat_n(long.as_str(), 6));
    create(&mut link, &argv);
    create(&mut link, &argv);
    match link.request(Request::SessionList {}, WAIT) {
        Err(LinkError::Error(error)) => assert_eq!(error.code, "too-large"),
        other => panic!("an oversized listing replied {other:?}"),
    }
    link.request(Request::Ping {}, WAIT).unwrap();
}

#[test]
fn end_kills_a_group_member_that_outlives_the_leader() {
    let daemon = TestDaemon::start("orphan");
    let mut link = daemon.link();
    let pid_file = daemon.dir.join("child.pid");
    let argv = outliving_child(&pid_file);
    let info = create(&mut link, &argv.iter().map(String::as_str).collect::<Vec<_>>());
    let pid = read_pid(&pid_file);
    link.request(Request::SessionEnd { session_id: info.session_id }, WAIT).unwrap();
    changed(&mut link, info.session_id, |changed| changed.exit.is_some());
    assert!(alive(pid), "the child ignores the hang-up");
    std::thread::sleep(Duration::from_millis(3500));
    assert!(!alive(pid), "the child outlived session.end's kill");
}

#[test]
fn session_removed_follows_the_sessions_queued_output() {
    let daemon = TestDaemon::start("removed-last");
    let mut raw = Raw::connect(&daemon.socket);
    // About 2 MB, under the 4 MiB cap, printed while this client reads nothing.
    let script = "sleep 0.5; head -c 2000000 /dev/zero | tr '\\0' x; exit 0";
    let created = raw.request(1, Request::SessionCreate(create_request(&["sh", "-c", script]))).unwrap();
    let session_id: Uuid = serde_json::from_value(created["session_id"].clone()).unwrap();
    let attached = raw.request(2, Request::SessionAttach { session_id, mode: AttachMode::View }).unwrap();
    let stream = u32::try_from(attached["stream"].as_u64().unwrap()).unwrap();
    std::thread::sleep(Duration::from_secs(3));
    loop {
        match raw.message() {
            Some(scryne_protocol::ToClient::Event(DaemonEvent::SessionRemoved { session_id: gone }))
                if gone == session_id =>
            {
                break;
            }
            Some(_) => {}
            None => panic!("closed before session.removed"),
        }
    }
    let output: usize =
        raw.data.iter().filter(|(s, _)| *s == stream).map(|(_, payload)| payload.len().saturating_sub(8)).sum();
    assert!(output >= 2_000_000, "only {output} bytes of output came before session.removed");
}
