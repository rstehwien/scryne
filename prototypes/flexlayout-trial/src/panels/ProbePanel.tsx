import { useState } from "react";
import type { TabNode } from "flexlayout-react";
import { mountCounts, useMountCounter } from "../trial";

// Deliberately keeps state *inside* React. If FlexLayout remounts the panel on a
// move/hide/restore, this state is lost; the externally owned terminal/document
// state should not be.
export function ProbePanel({ node }: { node: TabNode }) {
  const key = `panel:${node.getId()}`;
  useMountCounter(key);
  const [clicks, setClicks] = useState(0);
  return (
    <div className="probe" data-probe-id={node.getId()}>
      <p>Component-local state probe for <code>{node.getId()}</code>.</p>
      <button onClick={() => setClicks((c) => c + 1)} data-probe-clicks={clicks}>
        clicked {clicks}
      </button>
      <input className="probe-input" placeholder="uncontrolled input" />
      <p className="muted">Mounts observed: {mountCounts[key]?.mounts ?? 1}</p>
    </div>
  );
}
