// Documents are owned here, keyed by file path. A Monaco model holds content and
// undo history; editor panels are disposable views over it. Per-panel view state
// (cursor, selection, scroll) is saved when a panel's editor is disposed.

import * as monaco from "monaco-editor";
import EditorWorker from "monaco-editor/editor/editor.worker.js?worker";

(self as unknown as { MonacoEnvironment: monaco.Environment }).MonacoEnvironment = {
  getWorker: () => new EditorWorker(),
};

export class DocumentState {
  readonly viewStates = new Map<string, monaco.editor.ICodeEditorViewState | null>();
  savedVersion: number;
  constructor(readonly path: string, readonly model: monaco.editor.ITextModel) {
    this.savedVersion = model.getAlternativeVersionId();
  }
  get dirty() {
    return this.model.getAlternativeVersionId() !== this.savedVersion;
  }
}

const docs = new Map<string, DocumentState>();
const pending = new Map<string, Promise<DocumentState>>();

function languageFor(p: string) {
  if (p.endsWith(".md")) return "markdown";
  if (p.endsWith(".java")) return "java";
  if (p.endsWith(".xml")) return "xml";
  return "plaintext";
}

export const documents = {
  open(path: string): Promise<DocumentState> {
    const existing = docs.get(path);
    if (existing) return Promise.resolve(existing);
    let p = pending.get(path);
    if (!p) {
      p = window.scryne.fs
        .read(path)
        .catch(() => `(could not read ${path})\n`)
        .then((text) => {
          const model = monaco.editor.createModel(text, languageFor(path), monaco.Uri.file(path));
          const d = new DocumentState(path, model);
          docs.set(path, d);
          pending.delete(path);
          return d;
        });
      pending.set(path, p);
    }
    return p;
  },
  peek: (path: string) => docs.get(path),
  all: () => [...docs.values()],
};

export { monaco };
