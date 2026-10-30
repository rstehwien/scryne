// Default layout, Scryne "area" helpers, and reveal/open-or-focus navigation on
// top of FlexLayout. Areas are an application concept: here an area is a border
// tab whose content is a FlexLayout sublayout containing several tabsets.

import { Actions, BorderNode, DockLocation, Model, TabNode, type IJsonModel, type IJsonTabNode } from "flexlayout-react";

export const WORK_TABSET = "ts-work";
export const AGENTS_TABSET = "ts-agents";

export const AREAS: Record<string, { hostTabId: string; label: string }> = {
  utilities: { hostTabId: "area-utilities", label: "Utilities" },
};

export function editorTab(path: string, root: string): IJsonTabNode {
  return { type: "tab", name: basename(path), component: "editor", config: { path, repo: repoOf(path, root) } };
}

export function terminalTab(id: string, name: string): IJsonTabNode {
  return { type: "tab", id: `tab-${id}`, name, component: "terminal", config: { sessionId: id } };
}

export function defaultLayout(root: string): IJsonModel {
  return {
    global: {
      tabEnableClose: true,
      tabEnableRename: false,
      tabSetEnableMaximize: true,
      borderEnableAutoHide: false,
    },
    borders: [
      {
        type: "border",
        location: "left",
        size: 340,
        selected: 0,
        children: [
          { type: "tab", id: "tree-arborist", name: "Explorer: Arborist", component: "arborist", enableClose: false },
          { type: "tab", id: "tree-headless", name: "Explorer: Headless Tree", component: "headless", enableClose: false },
        ],
      },
      {
        type: "border",
        location: "bottom",
        size: 280,
        selected: -1,
        children: [
          { type: "tab", id: AREAS.utilities.hostTabId, name: "Utilities area", subLayoutId: "utilities", enableClose: false },
        ],
      },
    ],
    layout: {
      type: "row",
      children: [
        {
          type: "tabset",
          id: WORK_TABSET,
          weight: 60,
          children: [
            { ...editorTab(`${root}/repo-000/docs/service-spec.md`, root), id: "doc-spec" },
            { ...editorTab(`${root}/repo-001/src/main/java/App.java`, root), id: "doc-app" },
            { type: "tab", id: "probe-1", name: "Probe (React state)", component: "probe" },
          ],
        },
        {
          type: "tabset",
          id: AGENTS_TABSET,
          weight: 40,
          children: [terminalTab("agent-1", "agent-1 (bash)"), terminalTab("agent-2", "agent-2 (bash)")],
        },
      ],
    },
    subLayouts: {
      utilities: {
        type: "tab",
        name: "Utilities",
        layout: {
          type: "row",
          children: [
            { type: "tabset", id: "ts-util-a", weight: 50, children: [terminalTab("host-shell", "host shell")] },
            {
              type: "tabset",
              id: "ts-util-b",
              weight: 50,
              children: [terminalTab("tunnel", "tunnel (bash)"), { type: "tab", id: "probe-2", name: "Probe 2", component: "probe" }],
            },
          ],
        },
      },
    },
  };
}

export function basename(p: string) {
  return p.slice(p.lastIndexOf("/") + 1);
}

export function repoOf(p: string, root: string) {
  const rest = p.startsWith(root + "/") ? p.slice(root.length + 1) : p;
  return rest.split("/")[0];
}

export function allTabs(model: Model): TabNode[] {
  const tabs: TabNode[] = [];
  model.visitNodes((n) => {
    if (n instanceof TabNode) tabs.push(n);
  });
  return tabs;
}

/** The tab hosting a sublayout, if `node` lives in one. */
export function hostTabOf(model: Model, node: TabNode): TabNode | undefined {
  const layoutId = node.getLayoutId();
  if (!layoutId || layoutId === model.getRootRow()?.getLayoutId()) return undefined;
  return allTabs(model).find((t) => t.getSubLayoutId() === layoutId);
}

/** Location breadcrumb for picker labels, e.g. "Utilities area > ts-util-b". */
export function locationOf(model: Model, node: TabNode): string {
  const parts: string[] = [];
  const host = hostTabOf(model, node);
  if (host) parts.push(host.getName());
  const parent = node.getParent();
  if (parent instanceof BorderNode) parts.push(`border:${parent.getLocation().getName()}`);
  else if (parent) parts.push(parent.getId());
  return parts.join(" > ");
}

/**
 * Make a tab visible: reveal its hosting area first (recursively), then select it.
 * selectTab on an already-selected border tab closes the border, so check first.
 */
export function reveal(model: Model, tabId: string): boolean {
  const node = model.getNodeById(tabId);
  if (!(node instanceof TabNode)) return false;
  const host = hostTabOf(model, node);
  if (host) reveal(model, host.getId());
  if (!node.isSelected()) model.doAction(Actions.selectTab(tabId));
  return true;
}

export function setAreaOpen(model: Model, area: keyof typeof AREAS, open: boolean) {
  const host = model.getNodeById(AREAS[area].hostTabId);
  if (!(host instanceof TabNode)) return;
  if (host.isSelected() !== open) model.doAction(Actions.selectTab(host.getId()));
}

/** One panel per file by default: focus an existing document panel or add one. */
export function openOrFocusDocument(model: Model, path: string, root: string): string {
  const existing = allTabs(model).find((t) => t.getComponent() === "editor" && t.getConfig()?.path === path);
  if (existing) {
    reveal(model, existing.getId());
    return existing.getId();
  }
  const target = model.getNodeById(WORK_TABSET) ? WORK_TABSET : model.getActiveTabset()?.getId() ?? model.getFirstTabSet()!.getId();
  const added = model.doAction(Actions.addTab(editorTab(path, root), target, DockLocation.CENTER, -1, true)) as TabNode | undefined;
  return added?.getId() ?? "";
}
