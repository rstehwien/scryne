//! `scryne-protocol` and `scryne-client` build for `wasm32-unknown-unknown`
//! (spec 011 R1.4), so a non-Rust UI can use them with its own I/O.

use std::path::Path;
use std::process::Command;

#[test]
fn protocol_and_client_build_for_wasm32() {
    let target_dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("wasm-check");
    let output = Command::new(env!("CARGO"))
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .args([
            "build",
            "--locked",
            "--target",
            "wasm32-unknown-unknown",
            "-p",
            "scryne-protocol",
            "-p",
            "scryne-client",
        ])
        .arg("--target-dir")
        .arg(&target_dir)
        .output()
        .expect("cargo runs");
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        output.status.success(),
        "the wasm32 build failed (install the target with `rustup target add wasm32-unknown-unknown`):\n{stderr}"
    );
}
