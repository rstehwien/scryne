// Searchable list of every open panel, including those in closed borders and
// hidden areas. Attention items sort first; selection reveals without relaunching.

import { useEffect, useMemo, useRef, useState } from "react";
import type { Model, TabNode } from "flexlayout-react";
import { allTabs, locationOf, reveal } from "../layout/model";
import { attention } from "../sessions/attention";

export function PanelPicker({ model, onClose, attentionKeyOf }: { model: Model; root: string; onClose: () => void; attentionKeyOf: (t: TabNode) => string | undefined }) {
  const [q, setQ] = useState("");
  const [idx, setIdx] = useState(0);
  const input = useRef<HTMLInputElement>(null);
  useEffect(() => input.current?.focus(), []);

  const rows = useMemo(() => {
    const tokens = q.toLowerCase().split(/\s+/).filter(Boolean);
    return allTabs(model)
      .map((t) => {
        const k = attentionKeyOf(t);
        const label = [t.getName(), t.getConfig()?.repo ?? "", locationOf(model, t)].join("  ");
        return { t, label, attn: !!(k && attention.get(k)) };
      })
      .filter((r) => tokens.every((tok) => r.label.toLowerCase().includes(tok)))
      .sort((a, b) => Number(b.attn) - Number(a.attn));
  }, [q, model, attentionKeyOf]);

  const choose = (t: TabNode | undefined) => {
    if (t) reveal(model, t.getId());
    onClose();
  };

  return (
    <div className="picker-backdrop" onMouseDown={onClose}>
      <div className="picker" onMouseDown={(e) => e.stopPropagation()} role="dialog" aria-label="Open panels">
        <input
          ref={input}
          value={q}
          placeholder="Find a panel by name, repository, or location"
          onChange={(e) => {
            setQ(e.target.value);
            setIdx(0);
          }}
          onKeyDown={(e) => {
            if (e.key === "Escape") onClose();
            else if (e.key === "ArrowDown") setIdx((i) => Math.min(i + 1, rows.length - 1));
            else if (e.key === "ArrowUp") setIdx((i) => Math.max(i - 1, 0));
            else if (e.key === "Enter") choose(rows[idx]?.t);
          }}
        />
        <ul role="listbox">
          {rows.map((r, i) => (
            <li key={r.t.getId()} role="option" aria-selected={i === idx} className={i === idx ? "active" : ""} onMouseDown={() => choose(r.t)}>
              {r.attn && <span className="attn-badge">!</span>}
              <span>{r.t.getName()}</span>
              {r.t.getConfig()?.repo && <span className="tab-repo"> · {r.t.getConfig().repo}</span>}
              <span className="muted picker-loc">{locationOf(model, r.t)}</span>
            </li>
          ))}
        </ul>
      </div>
    </div>
  );
}
