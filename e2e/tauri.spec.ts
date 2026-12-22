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
  test("Explorer startup shows the transfer card without the main form", async ({ page }) => {
    await installTauriMock(page, {
      startupPayload: {
        sources: ["C:\\test.txt"],
        target: "D:\\out",
        mode: "copy",
        autoStart: true,
        compact: true,
      },
      delayMs: 1000,
    });
    await page.goto("/");
    await expect(page.getByRole("region", { name: "File Explorer transfer" })).toBeVisible();
    await expect(page.getByRole("button", { name: "Copy Files" })).toHaveCount(0);
  });

  test("Install Update starts the updater download", async ({ page }) => {
    await installTauriMock(page, { updateAvailable: true });
    await page.goto("/");
    await waitForApp(page);
    await page.getByRole("button", { name: "Check for updates" }).click();
    await page.getByRole("button", { name: "Install Update" }).click();
    await expect(page.getByText("Downloading update...")).toBeVisible();
    expect(
      (await mockCalls(page)).some((c) => c.cmd === "plugin:updater|download_and_install"),
    ).toBe(true);
  });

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

  test("always transfers at unlimited max speed (throttle 0)", async ({ page }) => {
    await setup(page);
    await page.getByRole("button", { name: "Copy Files" }).click();
    await expect(page.getByText("Transfer complete")).toBeVisible();
    expect((await warpArgs(page))[0]?.["throttle"]).toBe(0);
  });

  test("SHA-256 hash verification mode is sent and reported", async ({ page }) => {
    await setup(page, {
      summary: { verified: true, verifyMismatches: 0, verifyMode: "hash" },
    });
    await page
      .getByRole("group", { name: "Verify after transfer" })
      .getByRole("button", { name: "On", exact: true })
      .click();
    await page.getByRole("button", { name: "Copy Files" }).click();
    await expect(page.getByText(/Verified/).first()).toBeVisible();
    const args = await warpArgs(page);
    expect(args[0]?.["verify"]).toBe(true);
    expect(args[0]?.["verifyMode"]).toBe("hash");
  });

  test("Explorer multi-item batch opens compact card and runs immediately with no Queue UI", async ({
    page,
  }) => {
    await setup(page);
    await page.evaluate((dest) => {
      const bridge = (window as unknown as Record<string, unknown>)["__warpTest"] as {
        emit: (event: string, payload: unknown) => void;
      };
      bridge.emit("warp-cli-load", {
        sources: ["C:\\one", "C:\\two", "C:\\three"],
        target: dest,
        mode: "copy",
        autoStart: true,
        compact: true,
      });
    }, DST);
    await expect(page.getByRole("region", { name: "File Explorer transfer" })).toBeVisible();
    await expect(page.getByRole("dialog", { name: "Transfer queue" })).toHaveCount(0);
    await expect(page.getByText("Copied 3 items")).toBeVisible({ timeout: 10000 });
    await expect
      .poll(async () => (await mockCalls(page)).filter((c) => c.cmd === "notification").length)
      .toBe(1);
    await expect(
      page
        .getByRole("region", { name: "File Explorer transfer" })
        .getByRole("button", { name: "Done" }),
    ).toBeVisible();
    const args = await warpArgs(page);
    expect(args.map((a) => a["source"])).toEqual(["C:\\one", "C:\\two", "C:\\three"]);
  });

  test("a non-English file name from robocopy appears in the live list", async ({ page }) => {
    await setup(page, { delayMs: 900 });
    await page.getByRole("button", { name: "Copy Files" }).click();
    await expect(page.getByText("Nouveau fichier.jpg").first()).toBeVisible();
  });
});
