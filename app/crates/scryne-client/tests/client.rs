//! The client core driven by a scripted daemon: bytes in, bytes and events
//! out, with the time passed in.

use std::time::Duration;

use scryne_client::{Client, ConnId, Event, Identity, SendError};
use scryne_protocol::{
    AttachMode, Checkpoint, ClientInfo, Controller, DaemonEvent, DaemonInfo, Decoder, Encode, ErrorBody, Frame,
    PREAMBLE, PROTOCOL, ProtocolVersion, Received, Refuse, Reply, Request, Role, SessionChanged, Size, Source, Status,
    StatusSnapshot, ToClient, ToDaemon, UNSUPPORTED, Update, Welcome, WorkspaceInfo, WorkspaceRef, envelope,
};
use serde_json::json;
use uuid::Uuid;

const SESSION: Uuid = Uuid::from_u128(0x51);
const WORKSPACE: Uuid = Uuid::from_u128(0x77);
const SIZE: Size = Size { cols: 80, rows: 24 };

fn secs(n: u64) -> Duration {
    Duration::from_secs(n)
}

fn identity() -> Identity {
    Identity::new(ClientInfo { name: "scryne".into(), version: "0.1.0".into() }, Uuid::from_u128(1), Role::Ui)
}

fn welcome_at(protocol: ProtocolVersion, workspace: Uuid) -> Welcome {
    Welcome {
        daemon: DaemonInfo { version: "0.1.7".into(), build: "b".into(), protocol },
        protocol,
        workspace: WorkspaceInfo {
            id: workspace,
            host: "ubuntu".into(),
            user: "me".into(),
            os: "linux".into(),
            arch: "x86_64".into(),
        },
        capabilities: vec![],
    }
}

/// The daemon's end of one connection.
struct Daemon {
    decoder: Decoder,
}

impl Daemon {
    fn new() -> Self {
        Self { decoder: Decoder::new() }
    }

    /// Everything the client has queued, decoded.
    fn read(&mut self, client: &mut Client, conn: ConnId) -> Vec<Frame> {
        let mut frames = Vec::new();
        while let Some(bytes) = client.poll_transmit(conn) {
            self.decoder.push(&bytes);
            while let Some(frame) = self.decoder.next_frame().unwrap() {
                frames.push(frame);
            }
        }
        frames
    }

    fn messages(&mut self, client: &mut Client, conn: ConnId) -> Vec<ToDaemon> {
        self.read(client, conn)
            .into_iter()
            .filter_map(|frame| match frame {
                Frame::Control(map) => match ToDaemon::decode(map).unwrap() {
                    Received::Message(message) => Some(message),
                    other => panic!("client sent {other:?}"),
                },
                Frame::Data { .. } => None,
            })
            .collect()
    }

    fn requests(&mut self, client: &mut Client, conn: ConnId) -> Vec<(u64, Request)> {
        self.messages(client, conn)
            .into_iter()
            .filter_map(|message| match message {
                ToDaemon::Request { id, request } => Some((id, request)),
                _ => None,
            })
            .collect()
    }
}

fn send(client: &mut Client, conn: ConnId, message: &ToClient, now: Duration) {
    client.receive(conn, &message.frame().unwrap(), now);
}

fn send_output(client: &mut Client, conn: ConnId, stream: u32, offset: u64, bytes: &[u8], now: Duration) {
    let mut payload = offset.to_be_bytes().to_vec();
    payload.extend_from_slice(bytes);
    client.receive(conn, &envelope::encode_data(stream, &payload).unwrap(), now);
}

/// Checkpoint bytes: raw, with no offset.
fn send_raw(client: &mut Client, conn: ConnId, stream: u32, bytes: &[u8], now: Duration) {
    client.receive(conn, &envelope::encode_data(stream, bytes).unwrap(), now);
}

fn reply(client: &mut Client, conn: ConnId, id: u64, reply: &Reply, now: Duration) {
    send(client, conn, &ToClient::Reply { id, result: Ok(reply.to_result()) }, now);
}

fn events(client: &mut Client) -> Vec<Event> {
    std::iter::from_fn(|| client.poll_event()).collect()
}

/// A client with one connection that has been welcomed.
fn connected() -> (Client, ConnId, Daemon) {
    let mut client = Client::new(identity());
    let conn = client.connect();
    let mut daemon = Daemon::new();
    daemon.messages(&mut client, conn);
    client.receive(conn, &PREAMBLE, Duration::ZERO);
    send(&mut client, conn, &ToClient::Welcome(welcome_at(PROTOCOL, WORKSPACE)), Duration::ZERO);
    events(&mut client);
    (client, conn, daemon)
}

fn snapshot() -> StatusSnapshot {
    StatusSnapshot {
        state: Status::Working,
        source: Source::Report,
        msg: None,
        app: None,
        agent: true,
        unread: false,
        title: None,
        age_ms: 0,
    }
}

fn changed(controller: Option<u32>) -> ToClient {
    ToClient::Event(DaemonEvent::SessionChanged(SessionChanged {
        session_id: SESSION,
        status: snapshot(),
        title: None,
        cwd: None,
        controller: controller.map(|stream| Controller {
            stream,
            client_id: Uuid::from_u128(2),
            client: ClientInfo { name: "scry".into(), version: "0.1.0".into() },
        }),
        exit: None,
    }))
}

fn checkpoint(stream: u32, offset: u64, length: u64) -> ToClient {
    ToClient::Event(DaemonEvent::SessionCheckpoint(Checkpoint {
        session_id: SESSION,
        stream,
        offset,
        length,
        size: SIZE,
    }))
}

/// Attaches `SESSION` on `stream` with a checkpoint of `screen` at `offset`.
fn attach(
    client: &mut Client,
    conn: ConnId,
    daemon: &mut Daemon,
    mode: AttachMode,
    stream: u32,
    offset: u64,
    screen: &[u8],
) {
    let id = client.request(conn, Request::SessionAttach { session_id: SESSION, mode }).unwrap();
    daemon.read(client, conn);
    reply(client, conn, id, &Reply::Attached { stream }, secs(1));
    send(client, conn, &checkpoint(stream, offset, u64::try_from(screen.len()).unwrap()), secs(1));
    if !screen.is_empty() {
        send_raw(client, conn, stream, screen, secs(1));
    }
}

fn screen_bytes(events: &[Event]) -> Vec<u8> {
    events
        .iter()
        .filter_map(|event| match event {
            Event::Output { bytes, .. } => Some(bytes.clone()),
            _ => None,
        })
        .flatten()
        .collect()
}

#[test]
fn handshake_sends_preamble_then_hello_only() {
    let mut client = Client::new(identity());
    let conn = client.connect();
    let first = client.poll_transmit(conn).unwrap();
    assert_eq!(first, PREAMBLE);
    let mut daemon = Daemon::new();
    daemon.decoder.push(&first);
    let messages = daemon.messages(&mut client, conn);
    let [ToDaemon::Hello(hello)] = &messages[..] else { panic!("{messages:?}") };
    assert_eq!(hello.protocol, PROTOCOL);
    assert_eq!(hello.role, Role::Ui);
    assert_eq!(client.request(conn, Request::SessionList {}), Err(SendError::NotConnected), "nothing before welcome");
}

#[test]
fn welcome_connects_and_keys_by_workspace() {
    let (mut client, conn, _) = connected();
    assert_eq!(client.workspace(conn), Some(WORKSPACE));
    assert_eq!(client.connection(WORKSPACE), Some(conn));
    assert!(client.request(conn, Request::SessionList {}).is_ok());
}

#[test]
fn a_second_route_to_one_workspace_is_a_duplicate() {
    let (mut client, first, _) = connected();
    let second = client.connect();
    client.receive(second, &PREAMBLE, Duration::ZERO);
    send(&mut client, second, &ToClient::Welcome(welcome_at(PROTOCOL, WORKSPACE)), Duration::ZERO);
    assert_eq!(events(&mut client), [Event::Duplicate { conn: second, existing: first }]);
    assert_eq!(client.connection(WORKSPACE), Some(first));
    assert_eq!(client.request(second, Request::SessionList {}), Err(SendError::UnknownConnection));
}

#[test]
fn a_patch_difference_connects() {
    // The welcome's daemon is 0.1.7 to the client's 0.1.0; only the protocol counts.
    let (client, conn, _) = connected();
    assert_eq!(client.welcome(conn).unwrap().daemon.version, "0.1.7");
}

#[test]
fn a_welcome_with_the_wrong_agreed_protocol_is_a_protocol_error() {
    let mut client = Client::new(identity());
    let conn = client.connect();
    let mut daemon = Daemon::new();
    daemon.read(&mut client, conn);
    client.receive(conn, &PREAMBLE, Duration::ZERO);
    let mut welcome = welcome_at(ProtocolVersion::new(0, 2), WORKSPACE);
    welcome.protocol = ProtocolVersion::new(0, 1);
    send(&mut client, conn, &ToClient::Welcome(welcome), Duration::ZERO);
    assert!(matches!(events(&mut client)[..], [Event::Disconnected { .. }]));
    assert!(matches!(daemon.messages(&mut client, conn)[..], [ToDaemon::ProtocolError { .. }]));
}

#[test]
fn public_minors_agree_on_the_lower() {
    let mut client = Client::new(Identity { protocol: ProtocolVersion::new(1, 3), ..identity() });
    let conn = client.connect();
    client.receive(conn, &PREAMBLE, Duration::ZERO);
    let mut welcome = welcome_at(ProtocolVersion::new(1, 2), WORKSPACE);
    welcome.protocol = ProtocolVersion::new(1, 2);
    send(&mut client, conn, &ToClient::Welcome(welcome), Duration::ZERO);
    assert!(matches!(events(&mut client)[..], [Event::Connected { .. }]));
    assert_eq!(client.welcome(conn).map(|welcome| welcome.protocol), Some(ProtocolVersion::new(1, 2)));
}

fn refused(update: Update) -> (Client, ConnId, Daemon) {
    let mut client = Client::new(identity());
    let conn = client.connect();
    let mut daemon = Daemon::new();
    daemon.read(&mut client, conn);
    client.receive(conn, &PREAMBLE, Duration::ZERO);
    let refuse = Refuse {
        code: "version".into(),
        message: "levels differ".into(),
        daemon: DaemonInfo { version: "0.2.0".into(), build: "b".into(), protocol: ProtocolVersion::new(0, 2) },
        workspace: WorkspaceRef { id: WORKSPACE, host: "ubuntu".into() },
        update,
        sessions: vec![],
    };
    send(&mut client, conn, &ToClient::Refuse(refuse), Duration::ZERO);
    (client, conn, daemon)
}

#[test]
fn a_refusal_allows_only_retire_and_stop_and_never_reconnects() {
    let (mut client, conn, mut daemon) = refused(Update::Client);
    assert!(matches!(&events(&mut client)[..], [Event::Refused { refuse, .. }] if refuse.update == Update::Client));
    assert_eq!(client.request(conn, Request::SessionList {}), Err(SendError::Refused));
    let stop = client.request(conn, Request::DaemonStop { confirm: false, sessions: None }).unwrap();
    assert!(matches!(&daemon.requests(&mut client, conn)[..], [(id, Request::DaemonStop { .. })] if *id == stop));
    let id = client.request(conn, Request::DaemonRetire {}).unwrap();
    assert!(matches!(&daemon.requests(&mut client, conn)[..], [(_, Request::DaemonRetire {})]));
    reply(&mut client, conn, id, &Reply::Retired { sessions: 3 }, secs(1));
    assert_eq!(events(&mut client), [Event::Reply { conn, id, result: Ok(Reply::Retired { sessions: 3 }) }]);
    client.closed(conn, secs(1));
    client.tick(secs(100));
    assert_eq!(events(&mut client), []);
    assert_eq!(client.next_deadline(), None);
}

#[test]
fn replies_are_typed_by_their_request() {
    let (mut client, conn, mut daemon) = connected();
    let list = client.request(conn, Request::SessionList {}).unwrap();
    let end = client.request(conn, Request::SessionEnd { session_id: SESSION }).unwrap();
    assert_ne!(list, end);
    let sent = daemon.requests(&mut client, conn);
    assert_eq!(sent.iter().map(|(id, _)| *id).collect::<Vec<_>>(), [list, end]);
    reply(&mut client, conn, end, &Reply::Done, secs(1));
    send(&mut client, conn, &ToClient::Reply { id: list, result: Err(ErrorBody::new("x", "y")) }, secs(1));
    assert_eq!(
        events(&mut client),
        [
            Event::Reply { conn, id: end, result: Ok(Reply::Done) },
            Event::Reply { conn, id: list, result: Err(ErrorBody::new("x", "y")) },
        ]
    );
}

#[test]
fn an_unknown_request_from_the_daemon_is_unsupported_and_the_connection_stays() {
    let (mut client, conn, mut daemon) = connected();
    let mut message = serde_json::Map::new();
    message.insert("t".into(), json!("client.fly"));
    message.insert("id".into(), json!(40));
    client.receive(conn, &envelope::encode_control(&message).unwrap(), secs(1));
    message.remove("id");
    message.insert("t".into(), json!("session.moved"));
    client.receive(conn, &envelope::encode_control(&message).unwrap(), secs(1));
    assert_eq!(
        daemon.messages(&mut client, conn),
        [ToDaemon::Reply { id: 40, result: Err(ErrorBody::new("unsupported", "client.fly")) }]
    );
    assert_eq!(events(&mut client), []);
    assert!(client.request(conn, Request::Ping {}).is_ok());
}

#[test]
fn an_unknown_must_understand_frame_ends_the_connection() {
    let (mut client, conn, mut daemon) = connected();
    client.receive(conn, &[0, 0, 0, 5, 9, 0, 0, 0, 0], secs(1));
    assert!(matches!(events(&mut client)[..], [Event::Disconnected { retry_in: Some(_), .. }]));
    assert!(matches!(daemon.messages(&mut client, conn)[..], [ToDaemon::ProtocolError { .. }]));
}

#[test]
fn the_stream_is_known_once_the_daemon_names_it() {
    let (mut client, conn, mut daemon) = connected();
    let id = client.request(conn, Request::SessionAttach { session_id: SESSION, mode: AttachMode::Control }).unwrap();
    daemon.read(&mut client, conn);
    assert_eq!(client.stream(conn, SESSION), None, "not named before the reply");
    reply(&mut client, conn, id, &Reply::Attached { stream: 9 }, secs(1));
    assert_eq!(client.stream(conn, SESSION), Some(9));
}

#[test]
fn a_checkpoint_split_across_frames_reaches_the_screen_in_order_after_its_length() {
    let (mut client, conn, mut daemon) = connected();
    let id = client.request(conn, Request::SessionAttach { session_id: SESSION, mode: AttachMode::View }).unwrap();
    daemon.read(&mut client, conn);
    reply(&mut client, conn, id, &Reply::Attached { stream: 5 }, secs(1));
    send(&mut client, conn, &checkpoint(5, 100, 6), secs(1));
    send_raw(&mut client, conn, 5, b"SCR", secs(1));
    send_raw(&mut client, conn, 5, b"EEN", secs(1));
    send_output(&mut client, conn, 5, 100, b"!", secs(1));
    let got = events(&mut client);
    assert!(matches!(got[..], [Event::Reply { .. }, Event::Checkpoint { length: 6, offset: 100, .. }, ..]), "{got:?}");
    assert_eq!(screen_bytes(&got), b"SCREEN!");
}

#[test]
fn checkpoint_then_output_reaches_the_screen() {
    let (mut client, conn, mut daemon) = connected();
    attach(&mut client, conn, &mut daemon, AttachMode::View, 5, 100, b"SCREEN");
    send_output(&mut client, conn, 5, 100, b"abc", secs(1));
    let got = events(&mut client);
    assert!(got.contains(&Event::Checkpoint { conn, session_id: SESSION, offset: 100, length: 6, size: SIZE }));
    assert_eq!(screen_bytes(&got), b"SCREENabc");
    assert_eq!(client.offset(conn, SESSION), Some(103));
}

#[test]
fn output_below_the_held_offset_is_dropped() {
    let (mut client, conn, mut daemon) = connected();
    attach(&mut client, conn, &mut daemon, AttachMode::View, 5, 100, b"");
    send_output(&mut client, conn, 5, 100, b"abcd", secs(1));
    send_output(&mut client, conn, 5, 98, b"xyabcd", secs(1)); // all below
    send_output(&mut client, conn, 5, 102, b"cdef", secs(1)); // overlaps by two
    assert_eq!(screen_bytes(&events(&mut client)), b"abcdef");
    assert_eq!(client.offset(conn, SESSION), Some(106));
}

#[test]
fn a_fresh_checkpoint_restarts_the_screen() {
    let (mut client, conn, mut daemon) = connected();
    attach(&mut client, conn, &mut daemon, AttachMode::View, 5, 0, b"");
    send_output(&mut client, conn, 5, 0, b"one", secs(1));
    // session.clear: a checkpoint at offset 10, in two frames.
    send(&mut client, conn, &checkpoint(5, 10, 2), secs(1));
    send_raw(&mut client, conn, 5, b"C", secs(1));
    send_raw(&mut client, conn, 5, b"P", secs(1));
    send_output(&mut client, conn, 5, 8, b"xxnew", secs(1));
    let got = events(&mut client);
    let reset = got.iter().position(|event| matches!(event, Event::Checkpoint { offset: 10, .. })).unwrap();
    assert_eq!(screen_bytes(&got[..reset]), b"one");
    assert_eq!(screen_bytes(&got[reset..]), b"CPnew");
}

#[test]
fn a_checkpoint_before_the_attach_reply_is_kept() {
    let (mut client, conn, mut daemon) = connected();
    let id = client.request(conn, Request::SessionAttach { session_id: SESSION, mode: AttachMode::View }).unwrap();
    daemon.read(&mut client, conn);
    send(&mut client, conn, &checkpoint(8, 0, 2), secs(1));
    send_raw(&mut client, conn, 8, b"hi", secs(1));
    reply(&mut client, conn, id, &Reply::Attached { stream: 8 }, secs(1));
    assert_eq!(screen_bytes(&events(&mut client)), b"hi");
}

#[test]
fn input_goes_on_the_controller_stream_and_viewers_cannot_send() {
    let (mut client, conn, mut daemon) = connected();
    assert_eq!(client.input(conn, SESSION, b"x"), Err(SendError::NotAttached));
    attach(&mut client, conn, &mut daemon, AttachMode::View, 5, 0, b"");
    assert_eq!(client.input(conn, SESSION, b"x"), Err(SendError::NotController));
    let resize = Request::SessionResize { session_id: SESSION, size: Size { cols: 10, rows: 5 } };
    assert_eq!(client.request(conn, resize.clone()), Err(SendError::NotController));
    client.request(conn, Request::SessionDetach { stream: 5 }).unwrap();
    attach(&mut client, conn, &mut daemon, AttachMode::Control, 6, 0, b"");
    events(&mut client);
    client.input(conn, SESSION, b"ls\r").unwrap();
    assert!(client.request(conn, resize).is_ok());
    let data: Vec<_> = daemon
        .read(&mut client, conn)
        .into_iter()
        .filter_map(|frame| match frame {
            Frame::Data { stream, payload } => Some((stream, payload)),
            Frame::Control(_) => None,
        })
        .collect();
    assert_eq!(data, [(6, b"ls\r".to_vec())]);
}

#[test]
fn control_handed_to_a_newer_attach_makes_this_one_a_viewer() {
    let (mut client, conn, mut daemon) = connected();
    attach(&mut client, conn, &mut daemon, AttachMode::Control, 6, 0, b"");
    send(&mut client, conn, &changed(Some(6)), secs(1));
    events(&mut client);
    assert!(client.is_controller(conn, SESSION));
    send(&mut client, conn, &changed(Some(9)), secs(2));
    let got = events(&mut client);
    assert!(got.contains(&Event::ControlLost { conn, session_id: SESSION }), "{got:?}");
    assert!(got.iter().any(|event| matches!(event, Event::Session { event: DaemonEvent::SessionChanged(_), .. })));
    assert_eq!(client.input(conn, SESSION, b"x"), Err(SendError::NotController));
}

#[test]
fn reconnect_waits_1_2_5_10_then_30_seconds() {
    let (mut client, conn, _) = connected();
    let mut now = secs(100);
    client.closed(conn, now);
    let mut waits = Vec::new();
    for _ in 0..6 {
        let due = client.next_deadline().unwrap();
        waits.push(due.checked_sub(now).unwrap().as_secs());
        client.tick(due.checked_sub(Duration::from_millis(1)).unwrap());
        assert!(!events(&mut client).iter().any(|event| matches!(event, Event::ReconnectDue { .. })));
        client.tick(due);
        assert!(events(&mut client).contains(&Event::ReconnectDue { conn }));
        now = due;
        client.reconnect(conn).unwrap();
        // The transport fails to open again.
        client.closed(conn, now);
    }
    assert_eq!(waits, [1, 2, 5, 10, 30, 30]);
}

#[test]
fn a_welcome_resets_the_reconnect_schedule() {
    let (mut client, conn, _) = connected();
    for now in [10, 20] {
        client.closed(conn, secs(now));
        client.reconnect(conn).unwrap();
    }
    client.receive(conn, &PREAMBLE, secs(30));
    send(&mut client, conn, &ToClient::Welcome(welcome_at(PROTOCOL, WORKSPACE)), secs(30));
    events(&mut client);
    client.closed(conn, secs(40));
    assert!(events(&mut client).contains(&Event::Disconnected {
        conn,
        reason: "connection closed".into(),
        retry_in: Some(secs(1)),
    }));
}

#[test]
fn losing_the_connection_fails_pending_requests_and_drops_input() {
    let (mut client, conn, mut daemon) = connected();
    attach(&mut client, conn, &mut daemon, AttachMode::Control, 6, 0, b"");
    let id = client.request(conn, Request::SessionList {}).unwrap();
    events(&mut client);
    client.closed(conn, secs(5));
    let got = events(&mut client);
    assert!(got.contains(&Event::Reply { conn, id, result: Err(ErrorBody::new("disconnected", "connection closed")) }));
    assert_eq!(client.input(conn, SESSION, b"x"), Err(SendError::NotConnected));
    assert_eq!(client.request(conn, Request::Ping {}), Err(SendError::NotConnected));
}

#[test]
fn reconnecting_reattaches_and_continues_with_no_gap_or_duplicate() {
    let (mut client, conn, mut daemon) = connected();
    attach(&mut client, conn, &mut daemon, AttachMode::Control, 6, 0, b"A");
    send_output(&mut client, conn, 6, 0, b"bc", secs(1));
    events(&mut client);
    client.closed(conn, secs(2));
    client.reconnect(conn).unwrap();
    let mut daemon = Daemon::new();
    daemon.read(&mut client, conn);
    client.receive(conn, &PREAMBLE, secs(3));
    send(&mut client, conn, &ToClient::Welcome(welcome_at(PROTOCOL, WORKSPACE)), secs(3));
    let sent = daemon.requests(&mut client, conn);
    let [(list, Request::SessionList {})] = sent[..] else { panic!("{sent:?}") };
    reply(&mut client, conn, list, &Reply::Sessions(vec![listed(None)]), secs(3));
    let sent = daemon.requests(&mut client, conn);
    let [(id, Request::SessionAttach { session_id: SESSION, mode: AttachMode::Control })] = sent[..] else {
        panic!("{sent:?}")
    };
    reply(&mut client, conn, id, &Reply::Attached { stream: 11 }, secs(3));
    send(&mut client, conn, &checkpoint(11, 2, 3), secs(3));
    send_raw(&mut client, conn, 11, b"Abc", secs(3));
    send_output(&mut client, conn, 11, 1, b"cde", secs(3));
    let got = events(&mut client);
    assert!(got.iter().all(|event| !matches!(event, Event::Reply { .. })), "reattach replies are internal: {got:?}");
    assert!(got.contains(&Event::Checkpoint { conn, session_id: SESSION, offset: 2, length: 3, size: SIZE }));
    assert_eq!(screen_bytes(&got), b"Abcde");
    assert_eq!(client.offset(conn, SESSION), Some(4));
    client.input(conn, SESSION, b"x").unwrap();
}

#[test]
fn a_demoted_attach_reattaches_as_a_viewer() {
    let (mut client, conn, mut daemon) = connected();
    attach(&mut client, conn, &mut daemon, AttachMode::Control, 6, 0, b"");
    send(&mut client, conn, &changed(Some(9)), secs(1));
    client.closed(conn, secs(2));
    client.reconnect(conn).unwrap();
    let mut daemon = Daemon::new();
    daemon.read(&mut client, conn);
    client.receive(conn, &PREAMBLE, secs(3));
    send(&mut client, conn, &ToClient::Welcome(welcome_at(PROTOCOL, WORKSPACE)), secs(3));
    assert!(matches!(
        daemon.requests(&mut client, conn)[..],
        [(_, Request::SessionAttach { mode: AttachMode::View, .. })]
    ));
}

#[test]
fn a_failed_reattach_reports_the_session_detached() {
    let (mut client, conn, mut daemon) = connected();
    attach(&mut client, conn, &mut daemon, AttachMode::View, 6, 0, b"");
    client.closed(conn, secs(2));
    client.reconnect(conn).unwrap();
    let mut daemon = Daemon::new();
    daemon.read(&mut client, conn);
    client.receive(conn, &PREAMBLE, secs(3));
    send(&mut client, conn, &ToClient::Welcome(welcome_at(PROTOCOL, WORKSPACE)), secs(3));
    let [(id, _)] = daemon.requests(&mut client, conn)[..] else { panic!() };
    events(&mut client);
    let error = ErrorBody::new("not-found", "no such session");
    send(&mut client, conn, &ToClient::Reply { id, result: Err(error.clone()) }, secs(3));
    assert_eq!(events(&mut client), [Event::Detached { conn, session_id: SESSION, error }]);
    assert_eq!(client.offset(conn, SESSION), None);
}

#[test]
fn ping_after_15_seconds_idle() {
    let (mut client, conn, mut daemon) = connected();
    assert_eq!(client.next_deadline(), Some(secs(15)));
    client.tick(secs(14));
    assert_eq!(daemon.requests(&mut client, conn), [] as [(u64, scryne_protocol::Request); 0]);
    send(&mut client, conn, &changed(None), secs(10)); // traffic resets idle
    client.tick(secs(24));
    assert_eq!(daemon.requests(&mut client, conn), [] as [(u64, scryne_protocol::Request); 0]);
    client.tick(secs(25));
    let sent = daemon.requests(&mut client, conn);
    let [(id, Request::Ping {})] = sent[..] else { panic!("{sent:?}") };
    client.tick(secs(26));
    assert!(daemon.requests(&mut client, conn).is_empty(), "one ping per idle period");
    reply(&mut client, conn, id, &Reply::Done, secs(26));
    assert!(events(&mut client).iter().all(|event| !matches!(event, Event::Reply { .. })), "pings are internal");
    assert_eq!(client.next_deadline(), Some(secs(41)));
}

#[test]
fn a_request_newer_than_the_agreed_minor_is_not_sent() {
    // Every 0.1 request is minor 1; a client agreed at 1.0 cannot send them.
    let mut client = Client::new(Identity { protocol: ProtocolVersion::new(1, 0), ..identity() });
    let conn = client.connect();
    client.receive(conn, &PREAMBLE, Duration::ZERO);
    send(&mut client, conn, &ToClient::Welcome(welcome_at(ProtocolVersion::new(1, 0), WORKSPACE)), Duration::ZERO);
    assert_eq!(client.request(conn, Request::SessionList {}), Err(SendError::Unsupported { minor: 1 }));
}

#[test]
fn capabilities_outside_the_offer_are_a_protocol_error() {
    let mut client = Client::new(Identity { capabilities: vec!["a".into()], ..identity() });
    let conn = client.connect();
    client.receive(conn, &PREAMBLE, Duration::ZERO);
    let mut welcome = welcome_at(PROTOCOL, WORKSPACE);
    welcome.capabilities = vec!["b".into()];
    send(&mut client, conn, &ToClient::Welcome(welcome), Duration::ZERO);
    assert!(matches!(events(&mut client)[..], [Event::Disconnected { .. }]));
}

#[test]
fn session_events_pass_through() {
    let (mut client, conn, _) = connected();
    let removed = DaemonEvent::SessionRemoved { session_id: SESSION };
    send(&mut client, conn, &ToClient::Event(removed.clone()), secs(1));
    assert_eq!(events(&mut client), [Event::Session { conn, event: removed }]);
}

#[test]
fn a_frame_crossing_the_checkpoint_end_is_a_protocol_error() {
    let (mut client, conn, mut daemon) = connected();
    attach(&mut client, conn, &mut daemon, AttachMode::View, 5, 0, b"");
    send(&mut client, conn, &checkpoint(5, 0, 2), secs(1));
    send_raw(&mut client, conn, 5, b"abc", secs(1));
    assert!(events(&mut client).iter().any(|event| matches!(event, Event::Disconnected { .. })));
}

/// Loses the connection at 2 s and is welcomed again at 3 s by `workspace`.
fn reconnect_to(client: &mut Client, conn: ConnId, workspace: Uuid) -> Daemon {
    client.closed(conn, secs(2));
    client.reconnect(conn).unwrap();
    let mut daemon = Daemon::new();
    daemon.read(client, conn);
    client.receive(conn, &PREAMBLE, secs(3));
    send(client, conn, &ToClient::Welcome(welcome_at(PROTOCOL, workspace)), secs(3));
    daemon
}

/// `SESSION` as `session.list` reports it, controlled by `client_id`.
fn listed(client_id: Option<u128>) -> scryne_protocol::SessionInfo {
    scryne_protocol::SessionInfo {
        session_id: SESSION,
        argv: vec!["sh".into()],
        cwd: None,
        pid: 7,
        size: SIZE,
        status: snapshot(),
        exit: None,
        meta: scryne_protocol::Meta::new(),
        controller: client_id.map(|n| Controller {
            stream: 30,
            client_id: Uuid::from_u128(n),
            client: ClientInfo { name: "other".into(), version: "0".into() },
        }),
    }
}

/// After a reconnect, the controller asks who controls each session before
/// it reattaches; returns the attach it then sends.
fn reattach_after_listing(controller: Option<u128>) -> (Client, ConnId, AttachMode, Vec<Event>) {
    let (mut client, conn, mut daemon) = connected();
    attach(&mut client, conn, &mut daemon, AttachMode::Control, 6, 0, b"");
    let mut daemon = reconnect_to(&mut client, conn, WORKSPACE);
    events(&mut client);
    let sent = daemon.requests(&mut client, conn);
    let [(list, Request::SessionList {})] = sent[..] else { panic!("{sent:?}") };
    reply(&mut client, conn, list, &Reply::Sessions(vec![listed(controller)]), secs(3));
    let sent = daemon.requests(&mut client, conn);
    let [(_, Request::SessionAttach { session_id: SESSION, mode })] = sent[..] else { panic!("{sent:?}") };
    let got = events(&mut client);
    (client, conn, mode, got)
}

#[test]
fn a_reconnect_takes_control_back_only_when_no_other_client_holds_it() {
    let (_, _, mode, got) = reattach_after_listing(None);
    assert_eq!(mode, AttachMode::Control);
    assert_eq!(got, [], "the listing reply is internal");
    // This install's client ID: a controller the daemon has not yet dropped.
    let (_, _, mode, _) = reattach_after_listing(Some(1));
    assert_eq!(mode, AttachMode::Control);
    let (client, conn, mode, got) = reattach_after_listing(Some(2));
    assert_eq!(mode, AttachMode::View);
    assert_eq!(got, [Event::ControlLost { conn, session_id: SESSION }]);
    assert!(!client.is_controller(conn, SESSION));
}

#[test]
fn an_attach_made_while_the_reconnect_lists_is_not_sent_again() {
    const NEW: Uuid = Uuid::from_u128(0x52);
    let (mut client, conn, mut daemon) = connected();
    attach(&mut client, conn, &mut daemon, AttachMode::Control, 6, 0, b"");
    let mut daemon = reconnect_to(&mut client, conn, WORKSPACE);
    events(&mut client);
    let sent = daemon.requests(&mut client, conn);
    let [(list, Request::SessionList {})] = sent[..] else { panic!("{sent:?}") };
    // A session created after the daemon took the listing, attached
    // before its reply arrives.
    let new = client.request(conn, Request::SessionAttach { session_id: NEW, mode: AttachMode::Control }).unwrap();
    reply(&mut client, conn, list, &Reply::Sessions(vec![listed(None)]), secs(3));
    let sent = daemon.requests(&mut client, conn);
    assert!(
        matches!(
            sent[..],
            [(n, Request::SessionAttach { session_id: NEW, mode: AttachMode::Control }),
             (_, Request::SessionAttach { session_id: SESSION, mode: AttachMode::Control })] if n == new
        ),
        "{sent:?}"
    );
    assert_eq!(events(&mut client), [], "nothing lost control");
}

#[test]
fn a_session_forgotten_and_attached_again_while_the_reconnect_lists_attaches_once() {
    let (mut client, conn, mut daemon) = connected();
    attach(&mut client, conn, &mut daemon, AttachMode::Control, 6, 0, b"");
    let mut daemon = reconnect_to(&mut client, conn, WORKSPACE);
    events(&mut client);
    let sent = daemon.requests(&mut client, conn);
    let [(list, Request::SessionList {})] = sent[..] else { panic!("{sent:?}") };
    // Its tab closed and opened again before the listing's reply.
    client.forget(conn, SESSION);
    let again =
        client.request(conn, Request::SessionAttach { session_id: SESSION, mode: AttachMode::Control }).unwrap();
    reply(&mut client, conn, list, &Reply::Sessions(vec![listed(None)]), secs(3));
    let sent = daemon.requests(&mut client, conn);
    assert!(
        matches!(sent[..], [(n, Request::SessionAttach { session_id: SESSION, mode: AttachMode::Control })] if n == again),
        "{sent:?}"
    );
}

#[test]
fn a_viewer_reattaches_without_listing() {
    let (mut client, conn, mut daemon) = connected();
    attach(&mut client, conn, &mut daemon, AttachMode::View, 6, 0, b"");
    let mut daemon = reconnect_to(&mut client, conn, WORKSPACE);
    let sent = daemon.requests(&mut client, conn);
    assert!(matches!(sent[..], [(_, Request::SessionAttach { mode: AttachMode::View, .. })]), "{sent:?}");
}

#[test]
fn an_output_offset_that_overflows_is_a_protocol_error() {
    let (mut client, conn, mut daemon) = connected();
    attach(&mut client, conn, &mut daemon, AttachMode::View, 5, 0, b"");
    events(&mut client);
    send_output(&mut client, conn, 5, u64::MAX - 1, b"abcd", secs(1));
    let got = events(&mut client);
    assert!(matches!(&got[..], [Event::Disconnected { reason, .. }] if reason.contains("offset")), "{got:?}");
    assert!(matches!(daemon.messages(&mut client, conn)[..], [ToDaemon::ProtocolError { .. }]));
}

#[test]
fn a_refused_connection_that_breaks_the_protocol_is_never_retried() {
    let (mut client, conn, _) = refused(Update::Daemon);
    events(&mut client);
    // Frame type 2 must be understood, and is not.
    client.receive(conn, &[0, 0, 0, 5, 2, 0, 0, 0, 0], secs(1));
    let got = events(&mut client);
    assert!(matches!(got[..], [Event::Disconnected { retry_in: None, .. }]), "{got:?}");
    assert_eq!(client.next_deadline(), None);
    client.tick(secs(100));
    assert_eq!(events(&mut client), []);
}

#[test]
fn any_message_before_welcome_ends_the_handshake() {
    for message in [json!({"t": "session.future", "id": 3}), json!({"t": "session.future"})] {
        let mut client = Client::new(identity());
        let conn = client.connect();
        let mut daemon = Daemon::new();
        daemon.read(&mut client, conn);
        client.receive(conn, &PREAMBLE, Duration::ZERO);
        client.receive(conn, &envelope::encode_control(message.as_object().unwrap()).unwrap(), Duration::ZERO);
        assert!(matches!(events(&mut client)[..], [Event::Disconnected { .. }]), "{message}");
        assert!(matches!(daemon.messages(&mut client, conn)[..], [ToDaemon::ProtocolError { .. }]), "{message}");
    }
}

#[test]
fn a_reconnect_to_another_workspace_forgets_the_old_one() {
    let (mut client, conn, _) = connected();
    let other = Uuid::from_u128(0x78);
    reconnect_to(&mut client, conn, other);
    assert_eq!(client.connection(WORKSPACE), None);
    assert_eq!(client.connection(other), Some(conn));
    assert_eq!(client.workspace(conn), Some(other));
}

#[test]
fn a_duplicate_connection_is_removed() {
    let (mut client, _, _) = connected();
    let second = client.connect();
    client.receive(second, &PREAMBLE, Duration::ZERO);
    send(&mut client, second, &ToClient::Welcome(welcome_at(PROTOCOL, WORKSPACE)), Duration::ZERO);
    assert_eq!(client.reconnect(second), Err(SendError::UnknownConnection));
    assert_eq!(client.poll_transmit(second), None);
}

#[test]
fn a_request_too_large_for_a_frame_is_not_sent() {
    let (mut client, conn, mut daemon) = connected();
    let meta = json!({"label": "x".repeat(envelope::MAX_PAYLOAD)}).as_object().unwrap().clone();
    let request = Request::SessionMeta { session_id: SESSION, meta };
    assert!(matches!(client.request(conn, request), Err(SendError::TooLarge { .. })));
    assert_eq!(daemon.messages(&mut client, conn), []);
}

#[test]
fn an_unknown_request_named_at_great_length_is_answered_briefly() {
    let (mut client, conn, mut daemon) = connected();
    let unknown = json!({"t": "x".repeat(envelope::MAX_PAYLOAD - 20), "id": 4});
    client.receive(conn, &envelope::encode_control(unknown.as_object().unwrap()).unwrap(), secs(1));
    let sent = daemon.messages(&mut client, conn);
    assert!(matches!(&sent[..], [ToDaemon::Reply { id: 4, result: Err(error) }] if error.code == UNSUPPORTED));
}

#[test]
fn forgetting_an_attached_session_detaches_it() {
    let (mut client, conn, mut daemon) = connected();
    attach(&mut client, conn, &mut daemon, AttachMode::Control, 6, 0, b"");
    client.forget(conn, SESSION);
    assert!(matches!(daemon.requests(&mut client, conn)[..], [(_, Request::SessionDetach { stream: 6 })]));
    assert_eq!(client.stream(conn, SESSION), None);
    assert_eq!(client.input(conn, SESSION, b"x"), Err(SendError::NotAttached));
}

#[test]
fn a_session_forgotten_while_disconnected_is_not_reattached() {
    let (mut client, conn, mut daemon) = connected();
    attach(&mut client, conn, &mut daemon, AttachMode::Control, 6, 0, b"");
    client.closed(conn, secs(2));
    client.forget(conn, SESSION);
    let mut daemon = reconnect_to(&mut client, conn, WORKSPACE);
    assert_eq!(daemon.requests(&mut client, conn), []);
    assert_eq!(client.offset(conn, SESSION), None);
}

#[test]
fn a_session_forgotten_before_its_attach_reply_is_detached_once_the_reply_names_the_stream() {
    let (mut client, conn, mut daemon) = connected();
    let id = client.request(conn, Request::SessionAttach { session_id: SESSION, mode: AttachMode::Control }).unwrap();
    daemon.read(&mut client, conn);
    client.forget(conn, SESSION);
    assert_eq!(daemon.requests(&mut client, conn), [], "no stream to detach yet");
    reply(&mut client, conn, id, &Reply::Attached { stream: 9 }, secs(1));
    send(&mut client, conn, &checkpoint(9, 0, 1), secs(1));
    send_raw(&mut client, conn, 9, b"A", secs(1));
    assert!(matches!(daemon.requests(&mut client, conn)[..], [(_, Request::SessionDetach { stream: 9 })]));
    assert!(screen_bytes(&events(&mut client)).is_empty(), "a forgotten session has no screen");
    assert!(!client.is_controller(conn, SESSION));
}

#[test]
fn a_removed_session_is_no_longer_attached_or_reattached() {
    let (mut client, conn, mut daemon) = connected();
    attach(&mut client, conn, &mut daemon, AttachMode::Control, 6, 0, b"");
    let removed = DaemonEvent::SessionRemoved { session_id: SESSION };
    send(&mut client, conn, &ToClient::Event(removed), secs(1));
    assert_eq!(client.stream(conn, SESSION), None);
    let mut daemon = reconnect_to(&mut client, conn, WORKSPACE);
    assert_eq!(daemon.requests(&mut client, conn), []);
}
