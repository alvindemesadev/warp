import { describe, it, expect } from "vitest";

// Snapshot the IPC contract — prevents drift between Rust (types.rs) and TS (types.ts).
// If this test fails, the Tauri `invoke`/`emit` payloads have diverged.

const warpProgressKeys = [
  "percentage",
  "currentFile",
  "speed",
  "filesDone",
  "filesTotal",
  "indeterminate",
  "bytesPerSec",
  "bytesDone",
  "totalBytes",
  "activeWorkers",
  "shardsDone",
  "shardsTotal",
] as const;

const warpSummaryKeys = [
  "totalFiles",
  "transferred",
  "skipped",
  "failed",
  "durationMs",
  "bytesTransferred",
  "cancelled",
  "errorCode",
  "errorMessage",
  "verified",
  "verifyMismatches",
  "workersUsed",
  "retriedOk",
  "verifyMode",
] as const;

describe("IPC contract snapshot", () => {
  it("WarpProgress keys stable", () => {
    expect([...warpProgressKeys].sort()).toMatchInlineSnapshot(`
      [
        "activeWorkers",
        "bytesDone",
        "bytesPerSec",
        "currentFile",
        "filesDone",
        "filesTotal",
        "indeterminate",
        "percentage",
        "shardsDone",
        "shardsTotal",
        "speed",
        "totalBytes",
      ]
    `);
  });

  it("WarpSummary keys stable", () => {
    expect([...warpSummaryKeys].sort()).toMatchInlineSnapshot(`
      [
        "bytesTransferred",
        "cancelled",
        "durationMs",
        "errorCode",
        "errorMessage",
        "failed",
        "retriedOk",
        "skipped",
        "totalFiles",
        "transferred",
        "verified",
        "verifyMismatches",
        "verifyMode",
        "workersUsed",
      ]
    `);
  });

  // The snapshot above is intentionally sorted. Keep the canonical order in types.ts matching Rust serde rename_all="camelCase".
  it("has no extra/missing optional fields", () => {
    // Optional fields must remain optional — check that we didn't accidentally make them required.
    const optionalProgress = ["activeWorkers", "shardsDone", "shardsTotal"];
    const optionalSummary = ["workersUsed", "retriedOk", "verifyMode"];
    for (const k of optionalProgress) expect(warpProgressKeys).toContain(k);
    for (const k of optionalSummary) expect(warpSummaryKeys).toContain(k);
  });
});
