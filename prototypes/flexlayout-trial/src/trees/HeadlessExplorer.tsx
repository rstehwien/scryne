// Headless Tree candidate. The library's async data loader fetches and caches
// children; the application supplies row rendering and virtualization
// (@tanstack/react-virtual here, following the documented recipe).

import { useEffect, useRef, useState } from "react";
import { asyncDataLoaderFeature, hotkeysCoreFeature, searchFeature, selectionFeature, type TreeState } from "@headless-tree/core";
import { useTree } from "@headless-tree/react";
import { useVirtualizer } from "@tanstack/react-virtual";
import type { FsEntry } from "../env";
import { explorers, ancestorsOf } from "./explorerApi";
import { useMountCounter } from "../trial";

// Tree view state kept outside the component so a remount restores it.
let savedState: Partial<TreeState<FsEntry>> = { expandedItems: [], selectedItems: [], focusedItem: null };
const loadedDirs = new Set<string>();

export function HeadlessExplorer({ root, onOpenFile, panelId }: { root: string; onOpenFile: (path: string) => void; panelId: string }) {
  useMountCounter(`panel:${panelId}`);
  const [state, setState] = useState<Partial<TreeState<FsEntry>>>(savedState);
  const scrollRef = useRef<HTMLDivElement>(null);
  savedState = state;

  const tree = useTree<FsEntry>({
    rootItemId: root,
    state,
    setState,
    indent: 14,
    getItemName: (item) => item.getItemData()?.name ?? "…",
    isItemFolder: (item) => item.getItemData()?.isDir ?? false,
    createLoadingItemData: () => ({ name: "loading…", path: "", isDir: false }),
    dataLoader: {
      getItem: (id) => ({ name: id === root ? "fixture" : id.slice(id.lastIndexOf("/") + 1), path: id, isDir: true }),
      getChildrenWithData: async (id) => {
        const entries = await window.scryne.fs.list(id);
        loadedDirs.add(id);
        void window.scryne.fs.watch(id);
        return entries.map((e) => ({ id: e.path, data: e }));
      },
    },
    onPrimaryAction: (item) => !item.isFolder() && onOpenFile(item.getId()),
    scrollToItem: (item) => virtualizer.scrollToIndex(item.getItemMeta().index, { align: "auto" }),
    features: [asyncDataLoaderFeature, selectionFeature, hotkeysCoreFeature, searchFeature],
  });

  const items = tree.getItems();
  const virtualizer = useVirtualizer({
    count: items.length,
    getScrollElement: () => scrollRef.current,
    estimateSize: () => 22,
    overscan: 12,
  });

  useEffect(
    () =>
      window.scryne.fs.onChanged((dir) => {
        if (loadedDirs.has(dir)) void tree.getItemInstance(dir).invalidateChildrenIds(true);
      }),
    [tree],
  );

  useEffect(() => {
    explorers.headless = {
      async reveal(path) {
        for (const dir of ancestorsOf(path, root)) {
          await tree.loadChildrenIds(dir);
          tree.getItemInstance(dir).expand();
        }
        await new Promise((r) => requestAnimationFrame(() => r(null)));
        const item = tree.getItemInstance(path);
        item.setFocused();
        tree.setSelectedItems([path]);
        const idx = tree.getItems().findIndex((i) => i.getId() === path);
        if (idx >= 0) virtualizer.scrollToIndex(idx, { align: "center" });
      },
      async expand(path) {
        await tree.loadChildrenIds(path);
        tree.getItemInstance(path).expand();
      },
      focusedId: () => tree.getState().focusedItem ?? null,
      indexOf: (path) => tree.getItems().findIndex((i) => i.getId() === path),
      loadedDirCount: () => loadedDirs.size,
      debug: () => ({
        offset: virtualizer.scrollOffset,
        range: virtualizer.range,
        sameElement: virtualizer.scrollElement === scrollRef.current,
        scrollTop: scrollRef.current?.scrollTop,
        clientHeight: scrollRef.current?.clientHeight,
      }),
      domRowCount: () => scrollRef.current?.querySelectorAll("[role=treeitem]").length ?? 0,
      visibleItemCount: () => tree.getItems().length,
    };
  });

  return (
    <div className="explorer">
      {tree.isSearchOpen() ? (
        <input className="tree-filter" {...tree.getSearchInputElementProps()} placeholder="Search loaded entries" />
      ) : (
        <div className="tree-hint muted">Type in the tree to search loaded entries</div>
      )}
      <div className="tree-box" data-tree="headless" {...tree.getContainerProps("Headless Tree explorer")} ref={(el) => {
        scrollRef.current = el;
        tree.registerElement(el);
      }} style={{ overflow: "auto" }}>
        <div style={{ height: virtualizer.getTotalSize(), position: "relative" }}>
          {virtualizer.getVirtualItems().map((v) => {
            const item = items[v.index];
            if (!item) return null;
            const meta = item.getItemMeta();
            return (
              <div
                key={item.getKey()}
                {...item.getProps()}
                // Fixed-height rows: no measureElement. Measuring while FlexLayout hides the
                // tab recorded 0px heights and corrupted the virtualizer's offsets (trial finding).
                ref={(el) => item.registerElement(el)}
                data-index={v.index}
                data-row-id={item.getId()}
                className={`tree-row${item.isSelected() ? " selected" : ""}${item.isFocused() ? " focused" : ""}`}
                style={{ position: "absolute", top: 0, left: 0, right: 0, height: 22, transform: `translateY(${v.start}px)`, paddingLeft: meta.level * 14 }}
              >
                <span className="twisty">{item.isFolder() ? (item.isExpanded() ? "▾" : "▸") : ""}</span>
                {item.getItemName()}
                {item.isLoading() && <span className="muted"> loading…</span>}
              </div>
            );
          })}
        </div>
      </div>
    </div>
  );
}
