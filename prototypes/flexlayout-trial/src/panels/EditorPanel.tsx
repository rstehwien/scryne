import { useEffect, useRef, useState } from "react";
import type { TabNode } from "flexlayout-react";
import { documents, monaco, type DocumentState } from "../sessions/documents";
import { useMountCounter } from "../trial";

// Monaco defaults to the EditContext API on Chromium; "0" selects the textarea path.
const editContext = new URLSearchParams(location.search).get("editContext") !== "0";

export function EditorPanel({ node }: { node: TabNode }) {
  const path: string = node.getConfig()?.path;
  const panelId = node.getId();
  const ref = useRef<HTMLDivElement>(null);
  const [doc, setDoc] = useState<DocumentState | undefined>(() => documents.peek(path));
  const [dirty, setDirty] = useState(false);
  useMountCounter(`panel:${panelId}`);

  useEffect(() => {
    let live = true;
    documents.open(path).then((d) => live && setDoc(d));
    return () => {
      live = false;
    };
  }, [path]);

  useEffect(() => {
    if (!doc || !ref.current) return;
    const editor = monaco.editor.create(ref.current, { model: doc.model, automaticLayout: true, minimap: { enabled: false }, editContext });
    const vs = doc.viewStates.get(panelId);
    if (vs) editor.restoreViewState(vs);
    setDirty(doc.dirty);
    const sub = doc.model.onDidChangeContent(() => setDirty(doc.dirty));
    (ref.current as HTMLElement & { __editor?: unknown }).__editor = editor;
    return () => {
      doc.viewStates.set(panelId, editor.saveViewState());
      sub.dispose();
      editor.dispose(); // the model, and its undo stack, outlive the editor view
    };
  }, [doc, panelId]);

  return (
    <div className="editor-panel">
      <div className="editor-header">
        <span title={path}>{path}</span>
        {dirty && <span className="dirty">● unsaved</span>}
      </div>
      <div className="editor-body" ref={ref} data-path={path} />
    </div>
  );
}
