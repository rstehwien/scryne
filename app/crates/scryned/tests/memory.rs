//! Memory a program's output may take. Alone in its file: it reads the
//! whole process's memory, which other tests would change.

#![cfg(target_os = "linux")]

use scryned::term::{Emulator, Size};

/// This process's resident memory, in kB.
fn resident() -> u64 {
    let status = std::fs::read_to_string("/proc/self/status").unwrap();
    let line = status.lines().find_map(|line| line.strip_prefix("VmRSS:")).unwrap();
    line.trim().trim_end_matches(" kB").parse().unwrap()
}

#[test]
fn an_unterminated_title_takes_bounded_memory() {
    let mut emulator = Emulator::with_history(Size { cols: 10, rows: 3 }, 10);
    emulator.feed(b"\x1b]0;");
    let before = resident();
    let chunk = vec![b'x'; 1 << 16];
    for _ in 0..1024 {
        emulator.feed(&chunk);
    }
    let grown = resident().saturating_sub(before);
    assert!(grown < 16 << 10, "64 MB of an unterminated title took {grown} kB");
    // The parser is still in step: the title ends and text shows again.
    emulator.feed(b"\x07after");
    emulator.update();
    assert!(serde_json::to_string(&emulator.screen(10)).unwrap().contains("after"));
}
