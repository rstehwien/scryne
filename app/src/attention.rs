//! Attention store: which panels need the person, and why.
//!
//! Keyed by a panel's stable key (see [`crate::panels::ScrynePanel::key`]),
//! not by a mounted view, so an event that arrives while a panel is hidden or
//! being moved is not lost.

use std::collections::BTreeMap;

use gpui_kit::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum AttentionKind {
    /// A watcher pattern matched (for example an agent asking for input).
    NeedsInput,
    /// Terminal bell.
    Bell,
    /// The process exited.
    Exited,
}

#[derive(Clone, Debug)]
pub struct AttentionEntry {
    pub kind: AttentionKind,
    pub detail: SharedString,
    /// Monotonic sequence number; lower raised earlier.
    pub seq: u64,
}

#[derive(Default)]
pub struct Attention {
    entries: BTreeMap<SharedString, AttentionEntry>,
    next_seq: u64,
}

struct GlobalAttention(Entity<Attention>);
impl Global for GlobalAttention {}

pub fn init(cx: &mut App) {
    let attention = cx.new(|_| Attention::default());
    cx.set_global(GlobalAttention(attention));
}

impl Attention {
    pub fn global(cx: &App) -> Entity<Attention> {
        cx.global::<GlobalAttention>().0.clone()
    }

    pub fn raise(&mut self, key: SharedString, kind: AttentionKind, detail: impl Into<SharedString>, cx: &mut Context<Self>) {
        self.next_seq += 1;
        self.entries.insert(key, AttentionEntry { kind, detail: detail.into(), seq: self.next_seq });
        cx.notify();
    }

    pub fn clear(&mut self, key: &str, cx: &mut Context<Self>) {
        if self.entries.remove(key).is_some() {
            cx.notify();
        }
    }

    pub fn get(&self, key: &str) -> Option<&AttentionEntry> {
        self.entries.get(key)
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// Oldest outstanding entry first.
    pub fn ordered(&self) -> Vec<(SharedString, AttentionEntry)> {
        let mut all: Vec<_> = self.entries.iter().map(|(k, v)| (k.clone(), v.clone())).collect();
        all.sort_by_key(|(_, e)| e.seq);
        all
    }
}
