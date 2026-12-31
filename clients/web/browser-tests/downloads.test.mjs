import assert from "node:assert/strict";
import { fileURLToPath } from "node:url";
import { test } from "node:test";
import { chromium } from "playwright-core";

test("public downloads work without a session and disclose release assets on demand", async (t) => {
  const browser = await chromium.launch({ executablePath: process.env.CHROME_BIN || undefined });
  t.after(() => browser.close());
  const page = await browser.newPage({ locale: "en", colorScheme: "dark", userAgent: "Mozilla/5.0 (Linux; Android 15)", viewport: { width: 320, height: 568 } });
  page.setDefaultTimeout(8000);
  const site = "https://anser.test";
  const dist = new URL("../dist/", import.meta.url);
  const api = [];
  await page.route(site + "/**", (route) => {
    const path = new URL(route.request().url()).pathname;
    if (path.startsWith("/v1/")) api.push(path);
    if (["/downloads", "/login"].includes(path)) return route.fulfill({ path: fileURLToPath(new URL("index.html", dist)) });
    if (path.startsWith("/assets/anser/")) return route.fulfill({ path: fileURLToPath(new URL(path.slice("/assets/anser/".length), dist)) });
    return route.fulfill({ status: 404 });
  });
  await page.goto(site + "/login");
  await page.getByRole("button", { name: "Client downloads" }).click();
  await page.getByRole("heading", { name: "Client downloads" }).waitFor();
  assert.deepEqual(await page.locator("details[open] > summary").allTextContents(), ["Android Your system"]);
  assert.equal(await page.locator("canvas").isVisible(), false);
  await page.getByText("Scan to download the APK").click();
  await page.locator("canvas").waitFor();
  for (const name of ["Windows", "macOS", "Linux", "Web", "Verify downloads"]) {
    await page.getByText(name, { exact: true }).click();
  }
  const links = await page.locator('a[href*="/download/"]:visible').evaluateAll(nodes => nodes.map(node => node.href));
  assert.deepEqual(links, ["anser-client-android-arm64.apk", "anser-client-windows-x86_64.zip", "anser-client-macos-arm64.zip",
    "anser-client-macos-x86_64.zip", "anser-client-linux-x86_64.tar.gz", "anser-client-web.tar.gz", "SHA256SUMS"]
    .map(file => `https://github.com/ca-x/anser/releases/latest/download/${file}`));
  assert.ok(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth));
  assert.deepEqual(api, []);
  await page.keyboard.press("Escape");
  await page.locator(".downloads").waitFor({ state: "hidden" });
  assert.equal(page.url(), site + "/login");
});
