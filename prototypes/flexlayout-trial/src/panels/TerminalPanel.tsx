import { useEffect, useRef } from "react";
import type { TabNode } from "flexlayout-react";
import { terminals } from "../sessions/terminals";
import { useMountCounter } from "../trial";

export function TerminalPanel({ node }: { node: TabNode }) {
  const sessionId: string = node.getConfig()?.sessionId;
  const ref = useRef<HTMLDivElement>(null);
  useMountCounter(`panel:${node.getId()}`);

  useEffect(() => {
    const container = ref.current!;
    const session = terminals.get(sessionId);
    session.attach(container);
    const ro = new ResizeObserver(() => session.refit());
    ro.observe(container);
    return () => {
      ro.disconnect();
      session.detach(container);
    };
  }, [sessionId]);

  return <div className="terminal-panel" ref={ref} data-session={sessionId} />;
}
