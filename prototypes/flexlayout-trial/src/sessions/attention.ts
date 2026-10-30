// Minimal attention store for the trial. An item is keyed by the session or
// document it concerns, never by the panel currently showing it.

export interface AttentionItem {
  key: string;
  reason: string;
  at: number;
}

const items = new Map<string, AttentionItem>();
const listeners = new Set<() => void>();
let version = 0;

function emit() {
  version++;
  for (const l of listeners) l();
}

export const attention = {
  raise(key: string, reason: string) {
    if (items.has(key)) return; // no alert storms for repeated matches
    items.set(key, { key, reason, at: Date.now() });
    emit();
  },
  clear(key: string) {
    if (items.delete(key)) emit();
  },
  get(key: string) {
    return items.get(key);
  },
  all() {
    return [...items.values()];
  },
  subscribe(fn: () => void) {
    listeners.add(fn);
    return () => listeners.delete(fn);
  },
  version: () => version,
};
