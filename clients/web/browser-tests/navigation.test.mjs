import assert from "node:assert/strict";
import { fileURLToPath } from "node:url";
import { test } from "node:test";
import { chromium } from "playwright-core";

test("keeps keyboard navigation reachable on a narrow screen and names each page", async (t) => {
  const browser = await chromium.launch({ executablePath: process.env.CHROME_BIN || undefined });
  t.after(() => browser.close());
  const page = await browser.newPage({ locale: "en", viewport: { width: 320, height: 568 } });
  const site = "https://anser.test";
  const dist = new URL("../dist/", import.meta.url);
  await page.route(site + "/**", (route) => {
    const path = new URL(route.request().url()).pathname;
    const prefix = "/assets/anser/";
    if (path.startsWith("/admin")) return route.fulfill({ path: fileURLToPath(new URL("index.html", dist)) });
    if (path.startsWith(prefix)) return route.fulfill({ path: fileURLToPath(new URL(path.slice(prefix.length), dist)) });
    if (path === "/v1/auth/me") return route.fulfill({ json: { id: "1", username: "editor", enabled: true, admin: true } });
    if (path === "/v1/info") return route.fulfill({ json: { version: "0.9.0" } });
    return route.fulfill({ json: { items: [] } });
  });
  await page.addInitScript(() => sessionStorage.setItem("anser.auth.session", "navigation-fixture"));
  await page.goto(site + "/admin");
  await page.waitForFunction(() => document.title === "Delivery overview | Anser Console");

  await page.keyboard.press("Tab");
  const skip = page.getByRole("link", { name: "Skip to main content" });
  assert.equal(await skip.evaluate((link) => link === document.activeElement), true);
  await page.keyboard.press("Tab");
  const menu = page.getByRole("button", { name: "Menu", exact: true });
  assert.equal(await menu.evaluate((button) => button === document.activeElement), true);
  const bounds = await menu.boundingBox();
  assert.ok(bounds.width >= 44 && bounds.height >= 44);

  await page.keyboard.press("Enter");
  const navigation = page.getByRole("navigation", { name: "Console", exact: true });
  const group = navigation.getByRole("button", { name: "Administration" });
  const about = navigation.getByRole("link", { name: "About", exact: true });
  const icons = navigation.locator("img.nav-icon");
  assert.ok(await icons.count() > 0);
  await icons.evaluateAll(images => Promise.all(images.map(image => image.decode())));
  await group.focus();
  await page.keyboard.press("Space");
  assert.equal(await group.getAttribute("aria-expanded"), "false");
  assert.equal(await about.count(), 0);
  await page.keyboard.press("Space");
  await about.waitFor();
  await page.keyboard.press("Escape");
  await page.waitForFunction(() => document.activeElement?.classList.contains("nav-trigger"));

  await page.keyboard.press("Enter");
  await about.focus();
  await page.keyboard.press("Enter");
  await page.waitForFunction(() => document.title === "About Anser | Anser Console" && document.activeElement?.id === "main");
  assert.equal(await navigation.count(), 0);
  assert.ok(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth));
  await menu.click();
  assert.equal(await navigation.getByRole("link", { name: "Client downloads" }).count(), 0);
});
