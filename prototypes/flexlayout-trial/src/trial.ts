// Instrumentation for the automated trial. Records how often each panel's React
// component mounts and unmounts, independent of the session/document it shows.

import { useEffect } from "react";

export const mountCounts: Record<string, { mounts: number; unmounts: number }> = {};

export function useMountCounter(key: string) {
  useEffect(() => {
    const c = (mountCounts[key] ??= { mounts: 0, unmounts: 0 });
    c.mounts++;
    return () => {
      c.unmounts++;
    };
  }, [key]);
}

// Longest gap between animation frames since the last reset: a coarse renderer-jank signal.
let lastFrame = performance.now();
let maxFrameGap = 0;
function frame(t: number) {
  maxFrameGap = Math.max(maxFrameGap, t - lastFrame);
  lastFrame = t;
  requestAnimationFrame(frame);
}
requestAnimationFrame(frame);

export const frameStats = {
  reset() {
    maxFrameGap = 0;
    lastFrame = performance.now();
  },
  get maxGapMs() {
    return Math.round(maxFrameGap);
  },
};
