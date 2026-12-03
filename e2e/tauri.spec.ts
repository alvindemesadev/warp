import { test, expect, type Page } from "@playwright/test";
import {
  dropFolders,
  installTauriMock,
  mockCalls,
  waitForApp,
  type MockOptions,
} from "./support/tauri-mock";

// UI-level E2E scenarios. Tauri IPC is mocked (see support/tauri-mock.ts) so
// these run in plain Chromium via `npm run dev`. Real robocopy behaviour is
// covered by the Rust `real_robocopy` tests in src-tauri/src/lib.rs:520.

const SRC = "C:\\src";
const DST = "D:\\backup";

async function setup(page: Page, options: MockOptions = {}) {
  await installTauriMock(page, options);
  await page.goto("/");
  await waitForApp(page);
  await dropFolders(page, SRC, DST);
  await expect(page.getByRole("button", { name: "Copy Files" })).toBeEnabled();
}

async function warpArgs(page: Page) {
  return (await mockCalls(page)).filter((c) => c.cmd === "warp_file_op").map((c) => c.args);
}

test.describe("Warp E2E (mocked Tauri IPC)", () => {
  test("copy small tree 3 files → 100% and a 3-file summary", async ({ page }) => {
    await setup(page, { summary: { totalFiles: 3, transferred: 3 } });
    await page.getByRole("button", { name: "Copy Files" }).click();
    await expect(page.getByText("Transfer complete")).toBeVisible();
    await expect(page.locator(".stat-value").first()).toHaveText("3");
    const args = await warpArgs(page);
    expect(args).toHaveLength(1);
    expect(args[0]?.["mode"]).toBe("copy");
  });

  test("move with empty dirs passes move mode (source cleanup is covered by Rust)", async ({
    page,
  }) => {
    await setup(page);
    await page.getByRole("button", { name: "Move" }).click();
    await page.getByRole("button", { name: "Move Files" }).click();
    await expect(page.getByText("Transfer complete")).toBeVisible();
    expect((await warpArgs(page))[0]?.["mode"]).toBe("move");
  });

  test("sync with *EXTRA deletes runs after confirmation", async ({ page }) => {
    await setup(page, {
      summary: { mode: "sync", transferred: 5, totalFiles: 5 },
    });
    await page.getByRole("button", { name: "Sync", exact: true }).click();
    await page.getByRole("button", { name: "Sync Files" }).click();
    await expect(page.getByRole("dialog", { name: "Sync will delete files" })).toBeVisible();
    await page.getByRole("button", { name: "Sync & Delete" }).click();
    await expect(page.getByText("Transfer complete")).toBeVisible();
    expect((await warpArgs(page))[0]?.["mode"]).toBe("sync");
  });

  test("overlap is blocked in the UI", async ({ page }) => {
    await installTauriMock(page);
    await page.goto("/");
    await waitForApp(page);
    await dropFolders(page, SRC, SRC);
    await expect(page.getByText("Invalid paths:")).toBeVisible();
    await expect(page.getByRole("button", { name: "Copy Files" })).toBeDisabled();
  });

  test("cancel mid-transfer reports a cancelled summary", async ({ page }) => {
    await setup(page, { delayMs: 3000 });
    await page.getByRole("button", { name: "Copy Files" }).click();
    await expect(page.getByRole("button", { name: "CANCEL" })).toBeVisible();
    await page.getByRole("button", { name: "CANCEL" }).click();
    await expect(page.getByText("Transfer cancelled")).toBeVisible({ timeout: 6000 });
    const calls = await mockCalls(page);
    expect(calls.some((c) => c.cmd === "cancel_warp")).toBe(true);
  });

  test("pause and resume dispatch a cooperative pause gate", async ({ page }) => {
    await installTauriMock(page, { delayMs: 3000 });
    await page.goto("/");
    await waitForApp(page);
    await dropFolders(page, SRC, DST);
    await page.getByRole("button", { name: "Copy Files" }).click();
    await page.getByRole("button", { name: "PAUSE" }).click();
    await expect(page.getByText(/Paused/).first()).toBeVisible();
    await page.getByRole("button", { name: "RESUME" }).click();
    const calls = await mockCalls(page);
    const pauses = calls.filter((c) => c.cmd === "pause_warp").map((c) => c.args["paused"]);
    expect(pauses).toEqual([true, false]);
  });

  test("a custom 5 MB/s throttle reaches the backend", async ({ page }) => {
    await setup(page);
    await page.getByRole("button", { name: "Custom", exact: true }).click();
    await page
      .getByRole("spinbutton", { name: "Custom speed limit in megabytes per second" })
      .fill("5");
    await page.getByRole("button", { name: "Copy Files" }).click();
    await expect(page.getByText("Transfer complete")).toBeVisible();
    expect((await warpArgs(page))[0]?.["throttle"]).toBe(5);
  });

  test("structural verification mode is sent and reported", async ({ page }) => {
    await setup(page, {
      summary: { verified: true, verifyMismatches: 0, verifyMode: "structural" },
    });
    await page.getByRole("button", { name: "Quick", exact: true }).click();
    await page.getByRole("button", { name: "Copy Files" }).click();
    await expect(page.getByText(/Verified/).first()).toBeVisible();
    const args = await warpArgs(page);
    expect(args[0]?.["verify"]).toBe(true);
    expect(args[0]?.["verifyMode"]).toBe("structural");
  });

  test("queue runs three jobs sequentially with a combined summary", async ({ page }) => {
    await setup(page);
    for (const source of ["C:\\one", "C:\\two", "C:\\three"]) {
      // Clear the previous job so a new drop fills source then destination
      // (dropping onto two filled slots opens the slot-conflict modal).
      const clearSource = page.getByRole("button", { name: "Clear source" });
      const clearDest = page.getByRole("button", { name: "Clear destination" });
      if (await clearSource.count()) await clearSource.click();
      if (await clearDest.count()) await clearDest.click();
      await dropFolders(page, source, DST);
      await expect(page.getByRole("button", { name: "Copy Files" })).toBeEnabled();
      await page.getByRole("button", { name: "+ Add to queue" }).click();
    }
    await page.getByRole("button", { name: "Queue (3)" }).click();
    await page.getByRole("button", { name: "Run queue" }).click();
    await expect(page.getByText("Transfer complete")).toBeVisible({ timeout: 10000 });
    const args = await warpArgs(page);
    expect(args.map((a) => a["source"])).toEqual(["C:\\one", "C:\\two", "C:\\three"]);
  });

  test("compare dry run shows files, bytes and skips without starting a transfer", async ({
    page,
  }) => {
    await setup(page, {
      compareResult: { bytes: 1048576, files: 12, skipped: 3, extra: 2 },
    });
    await page.getByRole("button", { name: "Compare" }).click();
    await expect(page.getByRole("dialog", { name: "Compare before copy" })).toBeVisible();
    await expect(page.getByText(/12 files/)).toBeVisible();
    await expect(page.getByText(/3 files already match/)).toBeVisible();
    await expect(page.getByText(/2 files would be deleted/)).toBeVisible();
    expect(await warpArgs(page)).toHaveLength(0);
  });

  test("a non-English file name from robocopy appears in the live list", async ({ page }) => {
    await setup(page, { delayMs: 900 });
    await page.getByRole("button", { name: "Copy Files" }).click();
    await expect(page.getByText("Nouveau fichier.jpg").first()).toBeVisible();
  });
});
