//! The WebAssembly interface of the [`LightClient`], for JavaScript hosts
//! such as Node and Electron. It uses plain exports over linear memory, so
//! a host needs only the standard `WebAssembly` API.
//!
//! The host writes a message into the input buffer (`scryne_input` returns
//! where), then calls `scryne_start` with a JSON configuration, `scryne_event`
//! with a JSON [`crate::light::Event`], or `scryne_binary` with a binary
//! WebSocket message. Each returns the length of its output at
//! `scryne_output`: a 4-byte little-endian length, that many bytes of a JSON
//! array of [`crate::light::Effect`]s, then the bytes of every `binary`
//! effect, which reads `{"type": "binary", "at": <offset after the JSON>,
//! "length": <bytes>}`. A pointer stays valid until the next call. The
//! exports keep their names only in the wasm32 build.

use std::cell::RefCell;

use scryne_protocol::methods::{ClientInfo, ClientKind, ClientProfile};
use scryne_protocol::types::Id;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::connection::Config;
use crate::light::{Effect, Event, LightClient};

/// What `scryne_start` takes.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Start {
    workspace_id: Id,
    secret: String,
    installation_id: Id,
    instance_id: Id,
    name: String,
    version: String,
}

thread_local! {
    static CLIENT: RefCell<Option<LightClient>> = const { RefCell::new(None) };
    static INPUT: RefCell<Vec<u8>> = const { RefCell::new(Vec::new()) };
    static OUTPUT: RefCell<Vec<u8>> = const { RefCell::new(Vec::new()) };
}

/// Encodes effects as the output layout above.
pub fn encode(effects: Vec<Effect>) -> Vec<u8> {
    let mut blob = Vec::new();
    let json: Vec<Value> = effects
        .into_iter()
        .map(|effect| match effect {
            Effect::Binary(bytes) => {
                let at = blob.len();
                blob.extend_from_slice(&bytes);
                json!({"type": "binary", "at": at, "length": bytes.len()})
            }
            other => serde_json::to_value(other).expect("effects serialize"),
        })
        .collect();
    let text = serde_json::to_vec(&json).expect("effects serialize");
    let length = u32::try_from(text.len()).expect("effects fit 4 GiB");
    let mut out = Vec::with_capacity(4 + text.len() + blob.len());
    out.extend_from_slice(&length.to_le_bytes());
    out.extend_from_slice(&text);
    out.extend_from_slice(&blob);
    out
}

fn failed(message: String) -> Vec<Effect> {
    vec![Effect::Failed { what: "host".into(), message }]
}

/// Puts `effects` in the output buffer; its length.
fn emit(effects: Vec<Effect>) -> u32 {
    let out = encode(effects);
    let length = u32::try_from(out.len()).expect("output fits 4 GiB");
    OUTPUT.with_borrow_mut(|output| *output = out);
    length
}

/// The first `len` input bytes.
fn input(len: u32) -> Vec<u8> {
    INPUT.with_borrow(|input| input[..usize::try_from(len).expect("u32 fits usize").min(input.len())].to_vec())
}

fn with_client(run: impl FnOnce(&mut LightClient) -> Vec<Effect>) -> u32 {
    let effects = CLIENT.with_borrow_mut(|client| match client {
        Some(client) => run(client),
        None => failed("scryne_start has not been called".into()),
    });
    emit(effects)
}

/// Room for `len` input bytes: where the host writes them.
#[cfg_attr(target_arch = "wasm32", unsafe(no_mangle))]
pub extern "C" fn scryne_input(len: u32) -> *mut u8 {
    INPUT.with_borrow_mut(|input| {
        input.clear();
        input.resize(usize::try_from(len).expect("u32 fits usize"), 0);
        input.as_mut_ptr()
    })
}

/// The output of the last call.
#[cfg_attr(target_arch = "wasm32", unsafe(no_mangle))]
pub extern "C" fn scryne_output() -> *const u8 {
    OUTPUT.with_borrow(|output| output.as_ptr())
}

/// Starts a client from the JSON configuration in the input buffer.
#[cfg_attr(target_arch = "wasm32", unsafe(no_mangle))]
pub extern "C" fn scryne_start(len: u32) -> u32 {
    let effects = match serde_json::from_slice::<Start>(&input(len)) {
        Ok(start) => {
            let config = Config {
                workspace_id: start.workspace_id,
                client: ClientInfo {
                    installation_id: start.installation_id,
                    instance_id: start.instance_id,
                    name: start.name,
                    version: start.version,
                    kind: ClientKind::Native,
                    profile: ClientProfile::Light,
                },
                secret: start.secret,
                required_capabilities: Vec::new(),
                optional_capabilities: Vec::new(),
            };
            CLIENT.with_borrow_mut(|client| *client = Some(LightClient::new(config)));
            Vec::new()
        }
        Err(error) => failed(format!("a bad configuration: {error}")),
    };
    emit(effects)
}

/// Handles the JSON event in the input buffer.
#[cfg_attr(target_arch = "wasm32", unsafe(no_mangle))]
pub extern "C" fn scryne_event(len: u32) -> u32 {
    match serde_json::from_slice::<Event>(&input(len)) {
        Ok(event) => with_client(|client| client.handle(event)),
        Err(error) => emit(failed(format!("a bad event: {error}"))),
    }
}

/// Handles the binary WebSocket message in the input buffer.
#[cfg_attr(target_arch = "wasm32", unsafe(no_mangle))]
pub extern "C" fn scryne_binary(len: u32) -> u32 {
    let bytes = input(len);
    with_client(|client| client.binary(&bytes))
}
