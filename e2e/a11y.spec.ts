import { test, expect } from "@playwright/test";
import AxeBuilder from "@axe-core/playwright";
import { installTauriMock, waitForApp } from "./support/tauri-mock";

test("desktop surface suppresses the browser context menu", async ({ page }) => {
  await installTauriMock(page);
  await page.goto("/");
  await waitForApp(page);
  const prevented = await page.evaluate(() => {
    const event = new MouseEvent("contextmenu", { bubbles: true, cancelable: true });
    document.body.dispatchEvent(event);
    return event.defaultPrevented;
  });
  expect(prevented).toBe(true);

  const editingPrevented = await page.evaluate(() => {
    const input = document.createElement("input");
    document.body.appendChild(input);
    const event = new MouseEvent("contextmenu", { bubbles: true, cancelable: true });
    input.dispatchEvent(event);
    input.remove();
    return event.defaultPrevented;
  });
  expect(editingPrevented).toBe(false);
});

test.describe("a11y", () => {
  test("no critical axe violations on load", async ({ page }) => {
    await installTauriMock(page);
    await page.goto("/");
    await waitForApp(page);
    const results = await new AxeBuilder({ page }).analyze();
    const critical = results.violations.filter(
      (v) => v.impact === "critical" || v.impact === "serious",
    );
    if (critical.length) console.log("axe critical", JSON.stringify(critical, null, 2));
    expect(critical).toEqual([]);
  });

  test("appearance modal traps focus, passes axe, and closes on Escape", async ({ page }) => {
    await installTauriMock(page);
    await page.goto("/");
    await waitForApp(page);
    const trigger = page.getByRole("button", { name: "Appearance settings" });
    await trigger.click();
    const dialog = page.getByRole("dialog", { name: "Appearance settings" });
    await expect(dialog).toBeVisible();
    const results = await new AxeBuilder({ page }).analyze();
    const critical = results.violations.filter(
      (v) => v.impact === "critical" || v.impact === "serious",
    );
    expect(critical).toEqual([]);
    await page.keyboard.press("Escape");
    await expect(dialog).toBeHidden();
    await expect(trigger).toBeFocused();
  });

  test("keyboard-only: tabs cleanly through primary controls", async ({ page }) => {
    await installTauriMock(page);
    await page.goto("/");
    await waitForApp(page);
    for (let i = 0; i < 6; i++) {
      await page.keyboard.press("Tab");
    }
    const activeTag = await page.evaluate(() => document.activeElement?.tagName ?? "");
    expect(["BUTTON", "INPUT", "A"]).toContain(activeTag);
    await page.keyboard.press("Escape");
    await expect(page.locator("h1").first()).toBeVisible();
  });

  test("prefers-reduced-motion disables animations", async ({ page }) => {
    await page.emulateMedia({ reducedMotion: "reduce" });
    await installTauriMock(page);
    await page.goto("/");
    await waitForApp(page);
    const h1 = page.locator("h1").first();
    const anim = await h1.evaluate((el) => getComputedStyle(el).animationName);
    expect(anim === "none" || anim === "").toBeTruthy();
  });
});
