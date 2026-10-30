// React Arborist candidate. Arborist renders a supplied in-memory tree, so lazy
// loading is an adapter: unloaded directories are given an empty children array
// (internal node), and expanding one fetches its entries and rebuilds `data`.

import { useCallback, useEffect, useMemo, useRef, useState, useSyncExternalStore } from "react";
import { Tree, type NodeApi, type NodeRendererProps, type TreeApi } from "react-arborist";
import type { FsEntry } from "../env";
import { explorers, ancestorsOf, nextFrame, useElementSize } from "./explorerApi";
import { useMountCounter } from "../trial";

interface Row {
  id: string;
  name: string;
  isDir: boolean;
  children?: Row[];
}

// View state owned outside the component, so hiding/moving the panel keeps it.
const store = {
  children: new Map<string, FsEntry[]>(),
  open: new Set<string>(),
  loading: new Set<string>(),
  version: 0,
  listeners: new Set<() => void>(),
  bump() {
    this.version++;
    for (const l of this.listeners) l();
  },
};

async function load(dir: string, force = false) {
  if ((!force && store.children.has(dir)) || store.loading.has(dir)) return;
  store.loading.add(dir);
  try {
    store.children.set(dir, await window.scryne.fs.list(dir));
    void window.scryne.fs.watch(dir);
  } finally {
    store.loading.delete(dir);
    store.bump();
  }
}

window.scryne.fs.onChanged((dir) => {
  if (store.children.has(dir)) void load(dir, true);
});

function build(dir: string): Row[] {
  return (store.children.get(dir) ?? []).map((e) =>
    e.isDir ? { id: e.path, name: e.name, isDir: true, children: store.children.has(e.path) ? build(e.path) : [] } : { id: e.path, name: e.name, isDir: false },
  );
}

function RowView({ node, style, dragHandle }: NodeRendererProps<Row>) {
  return (
    <div style={style} ref={dragHandle} className={`tree-row${node.isSelected ? " selected" : ""}${node.isFocused ? " focused" : ""}`} data-row-id={node.id}>
      <span className="twisty">{node.data.isDir ? (node.isOpen ? "▾" : "▸") : ""}</span>
      {node.data.name}
      {store.loading.has(node.id) && <span className="muted"> loading…</span>}
    </div>
  );
}

export function ArboristExplorer({ root, onOpenFile, panelId }: { root: string; onOpenFile: (path: string) => void; panelId: string }) {
  useMountCounter(`panel:${panelId}`);
  const version = useSyncExternalStore(
    (l) => (store.listeners.add(l), () => store.listeners.delete(l)),
    () => store.version,
  );
  const [size, setSize] = useState({ w: 300, h: 400 });
  const [filter, setFilter] = useState("");
  const boxRef = useRef<HTMLDivElement>(null);
  const treeRef = useRef<TreeApi<Row> | null>(null);

  useEffect(() => useElementSize(boxRef.current, (w, h) => setSize({ w, h })), []);
  useEffect(() => void load(root), [root]);

  // eslint-disable-next-line react-hooks/exhaustive-deps
  const data = useMemo(() => build(root), [root, version]);
  const initialOpenState = useMemo(() => Object.fromEntries([...store.open].map((id) => [id, true])), []);

  const onToggle = useCallback((id: string) => {
    const open = treeRef.current?.isOpen(id) ?? false;
    if (open) {
      store.open.add(id);
      void load(id);
    } else store.open.delete(id);
  }, []);

  useEffect(() => {
    explorers.arborist = {
      async reveal(path) {
        // Arborist only knows nodes present in `data`, so wait for each React commit.
        const nodeFor = async (id: string) => {
          for (let i = 0; i < 120; i++) {
            const n = treeRef.current?.get(id);
            if (n) return n;
            await nextFrame();
          }
          return null;
        };
        for (const dir of ancestorsOf(path, root)) {
          await load(dir);
          store.open.add(dir);
          (await nodeFor(dir))?.open();
        }
        await nodeFor(path);
        treeRef.current?.select(path);
        treeRef.current?.scrollTo(path);
      },
      async expand(path) {
        await load(path);
        store.open.add(path);
        await nextFrame();
        treeRef.current?.open(path);
      },
      focusedId: () => treeRef.current?.focusedNode?.id ?? null,
      indexOf: (path) => treeRef.current?.visibleNodes.findIndex((n) => n.id === path) ?? -1,
      loadedDirCount: () => store.children.size,
      domRowCount: () => boxRef.current?.querySelectorAll("[role=treeitem]").length ?? 0,
      visibleItemCount: () => treeRef.current?.visibleNodes.length ?? 0,
    };
  }, [root]);

  return (
    <div className="explorer">
      <input className="tree-filter" placeholder="Filter loaded entries" value={filter} onChange={(e) => setFilter(e.target.value)} />
      <div className="tree-box" ref={boxRef} data-tree="arborist">
        <Tree<Row>
          ref={treeRef}
          data={data}
          width={size.w}
          height={Math.max(size.h, 50)}
          rowHeight={22}
          indent={14}
          openByDefault={false}
          initialOpenState={initialOpenState}
          onToggle={onToggle}
          onActivate={(n: NodeApi<Row>) => !n.data.isDir && onOpenFile(n.id)}
          searchTerm={filter}
          disableEdit
          disableDrop
        >
          {RowView}
        </Tree>
      </div>
    </div>
  );
}
