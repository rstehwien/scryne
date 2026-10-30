export interface FsEntry {
  name: string;
  path: string;
  isDir: boolean;
}

export interface FsStats {
  listCalls: number;
  entriesReturned: number;
  byDir: Record<string, number>;
  watchers: number;
}

export interface PtyEnsureResult {
  id: string;
  pid: number;
  created: boolean;
  replay: string;
  exit: null | { exitCode: number; signal?: number };
}

declare global {
  interface Window {
    scryne: {
      pty: {
        ensure(opts: { id: string; cols?: number; rows?: number; cwd?: string; command?: string; args?: string[] }): Promise<PtyEnsureResult>;
        write(id: string, data: string): void;
        resize(id: string, cols: number, rows: number): void;
        list(): Promise<{ id: string; pid: number; exited: boolean; createdAt: number }[]>;
        onData(fn: (id: string, data: string) => void): () => void;
        onExit(fn: (id: string, ev: { exitCode: number; signal?: number }) => void): () => void;
      };
      fs: {
        root(): Promise<string>;
        list(dir: string): Promise<FsEntry[]>;
        read(file: string): Promise<string>;
        watch(dir: string): Promise<boolean>;
        stats(): Promise<FsStats>;
        resetStats(): Promise<void>;
        onChanged(fn: (dir: string) => void): () => void;
      };
      layout: {
        load(): Promise<unknown | null>;
        save(json: unknown): Promise<string>;
        clear(): Promise<void>;
      };
    };
    __trial: Record<string, unknown>;
  }
}
