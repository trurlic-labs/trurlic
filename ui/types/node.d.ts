// What the tests and the type generator use of Node, declared by hand:
// the one development package is `typescript`, so Node's own types are
// not installed.

declare module 'node:fs' {
  export function readFileSync(path: string, encoding: 'utf8'): string;
  export function writeFileSync(path: string, text: string): void;
}

declare module 'node:url' {
  export function pathToFileURL(path: string): URL;
}

declare module 'node:test' {
  export function test(name: string, body: () => void | Promise<void>): void;
}

declare module 'node:assert/strict' {
  export function equal(actual: unknown, expected: unknown, message?: string): void;
  export function deepEqual(actual: unknown, expected: unknown, message?: string): void;
  export function ok(value: unknown, message?: string): void;
  export function throws(body: () => unknown, expected?: RegExp): void;
}

declare var process: {
  argv: string[];
  exitCode: number | undefined;
  stderr: { write(text: string): void };
};
