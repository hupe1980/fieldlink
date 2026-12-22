// The gallery shows every house component in every state: axe reads it in light,
// dark and more contrast, and no request on it is refused. The palette reaches an
// area by keyboard alone.
import { expect, test } from "@playwright/test";
import { violations, watch } from "./support";

test("the gallery passes axe in light, dark and more contrast, with nothing refused", async ({ page }) => {
  const guard = watch(page);
  await page.goto("/dev/gallery");
  await expect(page.getByRole("heading", { level: 1, name: "Galerie" })).toBeVisible();
  // The skeleton on show is busy for good, so the page is not waited on to settle.
  await expect(page.locator(".gallery-icons li").first()).toBeVisible();
  for (const [colorScheme, contrast] of [
    ["light", "no-preference"],
    ["dark", "no-preference"],
    ["light", "more"],
    ["dark", "more"],
  ] as const) {
    await page.emulateMedia({ colorScheme, contrast });
    await page.waitForTimeout(250);
    expect(await violations(page), `gallery (${colorScheme}, contrast ${contrast})`).toEqual([]);
  }
  await page.emulateMedia({ colorScheme: "light", contrast: "no-preference" });

  // The scheme lives in the URL: a reload keeps it, and the page follows it.
  await page.goto("/dev/gallery?theme=dark");
  await expect(page.locator("html")).toHaveAttribute("data-theme", "dark");
  expect(await violations(page), "gallery (?theme=dark)").toEqual([]);
  guard.assertClean();
});

test("⌘K or Ctrl K opens the palette, a name and ↵ go to the area", async ({ page }) => {
  await page.goto("/desk");
  await expect(page.getByRole("heading", { level: 1, name: "Eingang" })).toBeVisible();
  await page.keyboard.press("ControlOrMeta+k");
  const palette = page.getByRole("dialog", { name: "Befehle" });
  await expect(palette).toBeVisible();
  await page.keyboard.type("abo");
  await page.keyboard.press("Enter");
  await expect(page.getByRole("heading", { level: 1, name: "Abos" })).toBeVisible();
  await expect(palette).toBeHidden();
});
