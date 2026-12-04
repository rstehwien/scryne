// Minimal declarations for the few Node APIs this client uses
// (@types/node is not installed). WebSocket, TextEncoder/Decoder and timers come from lib.dom.

declare module "node:crypto" {
  interface Hash {
    update(data: Uint8Array | string): Hash;
    digest(encoding: "hex"): string;
  }
  export function createHash(algorithm: "sha256"): Hash;
  export function randomBytes(size: number): { toString(encoding: "base64url" | "hex"): string };
}

declare module "node:fs" {
  export function readFileSync(path: string, encoding: "utf8"): string;
  export function writeFileSync(path: string, data: string): void;
  export function appendFileSync(path: string, data: string): void;
  export function mkdirSync(path: string, options: { recursive: boolean }): void;
  export function readdirSync(path: string): string[];
  export function unlinkSync(path: string): void;
  export function existsSync(path: string): boolean;
}

declare const process: {
  env: Record<string, string | undefined>;
  stdout: { write(s: string): boolean };
  stderr: { write(s: string): boolean };
  exit(code?: number): never;
  exitCode: number | undefined;
};
