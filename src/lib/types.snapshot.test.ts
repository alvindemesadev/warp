import { describe, it, expect } from "vitest";
import fs from "node:fs";
import path from "node:path";

// Real IPC contract check — parses Rust `src-tauri/src/types.rs` and TypeScript
// `src/lib/types.ts` directly so any added, removed, or renamed field fails CI.

function snakeToCamel(s: string): string {
  return s.replace(/_([a-z0-9])/g, (_, ch: string) => ch.toUpperCase());
}

function parseRustStructFields(src: string, structName: string): string[] {
  const re = new RegExp(`pub struct ${structName}\\s*\\{([\\s\\S]*?)\\n\\}`);
  const match = re.exec(src);
  if (!match) throw new Error(`Rust struct ${structName} not found`);
  const body = match[1]!;
  const fields: string[] = [];
  for (const rawLine of body.split("\n")) {
    const line = rawLine.trim();
    if (!line || line.startsWith("//") || line.startsWith("#[")) continue;
    const f = /^pub\s+([a-zA-Z0-9_]+)\s*:/.exec(line);
    if (f) fields.push(snakeToCamel(f[1]!));
  }
  return fields.sort();
}

function parseTsTypeFields(src: string, typeName: string): string[] {
  const re = new RegExp(`export type ${typeName}\\s*=\\s*\\{([\\s\\S]*?)\\n\\};`);
  const match = re.exec(src);
  if (!match) throw new Error(`TS type ${typeName} not found`);
  const body = match[1]!;
  const fields: string[] = [];
  for (const rawLine of body.split("\n")) {
    const line = rawLine.trim();
    if (!line || line.startsWith("//") || line.startsWith("/*") || line.startsWith("*")) continue;
    const f = /^([a-zA-Z0-9_]+)\??\s*:/.exec(line);
    if (f) fields.push(f[1]!);
  }
  return fields.sort();
}

const rustSrc = fs.readFileSync(path.resolve("src-tauri/src/types.rs"), "utf8");
const tsSrc = fs.readFileSync(path.resolve("src/lib/types.ts"), "utf8");

describe("IPC contract parity (types.rs <-> types.ts)", () => {
  it("WarpProgress matches Rust camelCase fields exactly", () => {
    expect(parseTsTypeFields(tsSrc, "WarpProgress")).toEqual(
      parseRustStructFields(rustSrc, "WarpProgress"),
    );
  });

  it("WarpSummary matches Rust camelCase fields exactly", () => {
    expect(parseTsTypeFields(tsSrc, "WarpSummary")).toEqual(
      parseRustStructFields(rustSrc, "WarpSummary"),
    );
  });

  it("CompareSummary matches Rust camelCase fields exactly", () => {
    expect(parseTsTypeFields(tsSrc, "CompareSummary")).toEqual(
      parseRustStructFields(rustSrc, "CompareSummary"),
    );
  });

  it("PathInfo matches Rust PathMeta camelCase fields exactly", () => {
    expect(parseTsTypeFields(tsSrc, "PathInfo")).toEqual(
      parseRustStructFields(rustSrc, "PathMeta"),
    );
  });
});
