// The UI project has no @types/node; ipc.test.ts reads the capability files with this one function.
declare module "node:fs" {
  export function readFileSync(path: URL, encoding: "utf8"): string;
}
