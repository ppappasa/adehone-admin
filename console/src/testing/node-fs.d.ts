// The console has no @types/node; tests that read a source file off disk use this one call.
declare module "node:fs" {
  export function readFileSync(path: string, encoding: "utf8"): string;
}
