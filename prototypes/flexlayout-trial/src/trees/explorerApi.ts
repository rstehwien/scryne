// Common surface both tree candidates expose to the app and the automated trial.

export interface ExplorerApi {
  /** Load only the ancestry of `path`, expand it, select it, and scroll to it. */
  reveal(path: string): Promise<void>;
  /** Directories whose children this explorer has loaded. */
  loadedDirCount(): number;
  /** Rendered row elements currently in the DOM (virtualization check). */
  domRowCount(): number;
  /** Rows the tree considers visible (expanded), rendered or not. */
  visibleItemCount(): number;
  expand(path: string): Promise<void>;
  /** Index of `path` among visible rows, or -1. */
  indexOf(path: string): number;
  /** Id of the keyboard-focused item according to the library's own state. */
  focusedId(): string | null;
  debug?(): unknown;
}

export const explorers: Record<string, ExplorerApi> = {};

export function ancestorsOf(path: string, root: string): string[] {
  const rel = path.slice(root.length + 1).split("/");
  const out: string[] = [];
  let cur = root;
  for (const part of rel.slice(0, -1)) {
    cur = `${cur}/${part}`;
    out.push(cur);
  }
  return out;
}

export const nextFrame = () => new Promise((r) => requestAnimationFrame(() => r(null)));

export function useElementSize(el: HTMLElement | null, cb: (w: number, h: number) => void) {
  if (!el) return () => {};
  const ro = new ResizeObserver(() => cb(el.clientWidth, el.clientHeight));
  ro.observe(el);
  cb(el.clientWidth, el.clientHeight);
  return () => ro.disconnect();
}
