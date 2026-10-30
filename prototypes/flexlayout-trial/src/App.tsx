import { useCallback, useEffect, useMemo, useRef, useState, useSyncExternalStore } from "react";
import { Actions, DockLocation, Layout, Model, TabNode, type ITabRenderValues } from "flexlayout-react";
import { TerminalPanel } from "./panels/TerminalPanel";
import { EditorPanel } from "./panels/EditorPanel";
import { ProbePanel } from "./panels/ProbePanel";
import { PanelPicker } from "./panels/PanelPicker";
import { ArboristExplorer } from "./trees/ArboristExplorer";
import { HeadlessExplorer } from "./trees/HeadlessExplorer";
import { explorers } from "./trees/explorerApi";
import { AREAS, WORK_TABSET, allTabs, defaultLayout, editorTab, hostTabOf, openOrFocusDocument, reveal, setAreaOpen } from "./layout/model";
import { terminals } from "./sessions/terminals";
import { documents } from "./sessions/documents";
import { attention } from "./sessions/attention";
import { frameStats, mountCounts } from "./trial";

function attentionKeyOf(tab: TabNode): string | undefined {
  const c = tab.getConfig();
  if (tab.getComponent() === "terminal") return `terminal:${c?.sessionId}`;
  if (tab.getComponent() === "editor") return `document:${c?.path}`;
  return undefined;
}

export function App({ root, initialJson }: { root: string; initialJson: unknown }) {
  const [model, setModel] = useState(() => {
    try {
      if (initialJson) return Model.fromJson(initialJson as never);
    } catch (e) {
      console.warn("saved layout rejected; using default", e);
    }
    return Model.fromJson(defaultLayout(root));
  });
  const [pickerOpen, setPickerOpen] = useState(false);
  const [savedAt, setSavedAt] = useState<string>("");
  const [layoutVersion, setLayoutVersion] = useState(0);
  const attnVersion = useSyncExternalStore(attention.subscribe, attention.version);
  const saveTimer = useRef<number>(0);

  const openFile = useCallback((path: string) => openOrFocusDocument(model, path, root), [model, root]);

  const factory = useCallback(
    (node: TabNode) => {
      switch (node.getComponent()) {
        case "terminal":
          return <TerminalPanel node={node} />;
        case "editor":
          return <EditorPanel node={node} />;
        case "probe":
          return <ProbePanel node={node} />;
        case "arborist":
          return <ArboristExplorer root={root} onOpenFile={openFile} panelId={node.getId()} />;
        case "headless":
          return <HeadlessExplorer root={root} onOpenFile={openFile} panelId={node.getId()} />;
        default:
          return <div className="muted">Unknown component {node.getComponent()}</div>;
      }
    },
    [root, openFile],
  );

  // Name collisions get a repository label; attention gets a badge, rolled up to area hosts.
  const { dupNames, areaCounts } = useMemo(() => {
    const tabs = allTabs(model);
    const counts = new Map<string, number>();
    for (const t of tabs) counts.set(t.getName(), (counts.get(t.getName()) ?? 0) + 1);
    const area = new Map<string, number>();
    for (const t of tabs) {
      const k = attentionKeyOf(t);
      const host = hostTabOf(model, t);
      if (k && host && attention.get(k)) area.set(host.getId(), (area.get(host.getId()) ?? 0) + 1);
    }
    return { dupNames: new Set([...counts].filter(([, n]) => n > 1).map(([name]) => name)), areaCounts: area };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [model, attnVersion, layoutVersion]);

  const onRenderTab = useCallback(
    (node: TabNode, rv: ITabRenderValues) => {
      const key = attentionKeyOf(node);
      const repo = node.getConfig()?.repo;
      const count = areaCounts.get(node.getId()) ?? (key && attention.get(key) ? 1 : 0);
      rv.content = (
        <span className="tab-label">
          {node.getName()}
          {repo && dupNames.has(node.getName()) && <span className="tab-repo"> · {repo}</span>}
          {count > 0 && (
            <span className="attn-badge" title="Needs attention (click to acknowledge)" onClick={(e) => {
              if (key) {
                e.stopPropagation();
                attention.clear(key);
              }
            }}>
              {count}
            </span>
          )}
        </span>
      );
    },
    [areaCounts, dupNames],
  );

  const onModelChange = useCallback(() => {
    setLayoutVersion((v) => v + 1);
    window.clearTimeout(saveTimer.current);
    saveTimer.current = window.setTimeout(async () => {
      await window.scryne.layout.save(model.toJson());
      setSavedAt(new Date().toLocaleTimeString());
    }, 250);
  }, [model]);

  const nextAttention = useCallback(() => {
    const first = attention.all().sort((a, b) => a.at - b.at)[0];
    if (!first) return;
    const tab = allTabs(model).find((t) => attentionKeyOf(t) === first.key);
    if (tab) reveal(model, tab.getId());
  }, [model]);

  const addCrowdedTabs = useCallback(() => {
    for (let i = 0; i < 40; i++) {
      const path = `${root}/repo-${String(i).padStart(3, "0")}/README.md`;
      if (!allTabs(model).some((t) => t.getConfig()?.path === path)) {
        model.doAction(Actions.addTab(editorTab(path, root), model.getNodeById(WORK_TABSET) ? WORK_TABSET : model.getFirstTabSet()!.getId(), DockLocation.CENTER, -1, false));
      }
    }
  }, [model, root]);

  const rebuild = useCallback(() => setModel(Model.fromJson(model.toJson())), [model]);
  const reset = useCallback(() => setModel(Model.fromJson(defaultLayout(root))), [root]);

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === "k") {
        e.preventDefault();
        setPickerOpen(true);
      }
    };
    window.addEventListener("keydown", onKey, true);
    return () => window.removeEventListener("keydown", onKey, true);
  }, []);

  // Hooks for the automated trial (scripts/run-trial.mjs) and manual console use.
  useEffect(() => {
    window.__trial = {
      ready: true,
      root,
      model: () => model,
      json: () => model.toJson(),
      Actions,
      DockLocation,
      reveal: (id: string) => reveal(model, id),
      setAreaOpen: (open: boolean) => setAreaOpen(model, "utilities", open),
      openFile,
      addCrowdedTabs,
      rebuild,
      nextAttention,
      openPicker: () => setPickerOpen(true),
      tabs: () =>
        allTabs(model).map((t) => ({ id: t.getId(), name: t.getName(), parent: t.getParent()?.getId(), layoutId: t.getLayoutId(), selected: t.isSelected(), visible: t.isVisible() })),
      mountCounts: () => JSON.parse(JSON.stringify(mountCounts)),
      terminals: () => terminals.all().map((s) => ({ id: s.id, pid: s.pid, createdPty: s.createdPty, exited: s.exited, connected: s.host.isConnected })),
      terminalText: (id: string) => terminals.peek(id)?.text() ?? null,
      terminalFocus: (id: string) => terminals.peek(id)?.term.focus(),
      documents: () => documents.all().map((d) => ({ path: d.path, dirty: d.dirty, canUndo: d.model.canUndo(), length: d.model.getValueLength() })),
      documentText: (p: string) => documents.peek(p)?.model.getValue() ?? null,
      documentViewState: (p: string) => {
        const d = documents.peek(p);
        return d ? Object.fromEntries([...d.viewStates].map(([k, v]) => [k, v?.cursorState?.[0] ?? null])) : null;
      },
      editorCursor: (p: string) => {
        const el = [...document.querySelectorAll<HTMLElement & { __editor?: { getPosition(): unknown } }>(".editor-body")].find((e) => e.dataset.path === p);
        return el?.__editor?.getPosition() ?? null;
      },
      probe: (id: string) => {
        const el = document.querySelector<HTMLElement>(`[data-probe-id="${id}"]`);
        if (!el) return null;
        return { clicks: Number(el.querySelector("button")?.dataset.probeClicks), input: el.querySelector("input")?.value };
      },
      attention: () => attention.all(),
      frameStats,
      explorers,
      fsStats: () => window.scryne.fs.stats(),
      fsResetStats: () => window.scryne.fs.resetStats(),
    };
  }, [model, root, openFile, addCrowdedTabs, rebuild, nextAttention]);

  return (
    <div className="app">
      <div className="toolbar">
        <strong>Scryne · FlexLayout trial</strong>
        <button onClick={() => setPickerOpen(true)} title="Ctrl/Cmd+K">Panels…</button>
        <button onClick={() => setAreaOpen(model, "utilities", !(model.getNodeById(AREAS.utilities.hostTabId) as TabNode | undefined)?.isSelected())}>Toggle Utilities area</button>
        <button onClick={nextAttention} disabled={attention.all().length === 0}>Next attention ({attention.all().length})</button>
        <button onClick={addCrowdedTabs}>Add 40 README tabs</button>
        <button onClick={rebuild} title="Recreate the model from its own JSON (forces panel remounts)">Rebuild from JSON</button>
        <button onClick={reset}>Reset layout</button>
        <span className="muted">{savedAt ? `layout saved ${savedAt}` : ""}</span>
      </div>
      <div className="layout-host">
        <Layout key={modelKey(model)} model={model} factory={factory} onRenderTab={onRenderTab} onModelChange={onModelChange} />
      </div>
      {pickerOpen && <PanelPicker model={model} root={root} onClose={() => setPickerOpen(false)} attentionKeyOf={attentionKeyOf} />}
    </div>
  );
}

// A fresh <Layout> per model instance, so "Rebuild from JSON" really exercises restore.
const keys = new WeakMap<Model, number>();
let nextKey = 0;
function modelKey(m: Model) {
  if (!keys.has(m)) keys.set(m, nextKey++);
  return keys.get(m)!;
}
