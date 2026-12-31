import assert from "node:assert/strict";
import { fileURLToPath } from "node:url";
import { test } from "node:test";
import { chromium } from "playwright-core";

test("inbox searches on submit, renders untrusted text and changes state", async t => {
  const browser = await chromium.launch({ executablePath: process.env.CHROME_BIN || undefined });
  t.after(() => browser.close());
  const page = await browser.newPage({ locale: "en", viewport: { width: 1240, height: 820 } });
  page.setDefaultTimeout(5000);
  const site = "https://anser.test";
  const dist = new URL("../dist/", import.meta.url);
  const queries = [], writes = [];
  await page.route(site + "/**", route => {
    const url = new URL(route.request().url());
    const path = url.pathname;
    if (path.startsWith("/admin")) return route.fulfill({ path: fileURLToPath(new URL("index.html", dist)) });
    const prefix = "/assets/anser/";
    if (path.startsWith(prefix)) return route.fulfill({ path: fileURLToPath(new URL(path.slice(prefix.length), dist)) });
    if (path === "/v1/auth/me") return route.fulfill({ json: { id: "1", username: "editor", admin: true, enabled: true } });
    if (path === "/v1/inbox/search") {
      queries.push(url.searchParams.get("q"));
      return route.fulfill({ json: { next_cursor: null, items: [{ id: 17, title: "部署完成", body: "<img src=x>", created_at: 1700000000000, starred: writes.length > 0 }] } });
    }
    if (path === "/v1/inbox/state") {
      writes.push(route.request().postDataJSON());
      return route.fulfill({ status: 204 });
    }
    return route.fulfill({ json: { items: [] } });
  });
  await page.addInitScript(() => sessionStorage.setItem("anser.auth.session", "test-session"));
  await page.goto(site + "/admin/inbox");
  const row = page.locator("summary").filter({ hasText: "部署完成" });
  await row.waitFor();
  const search = page.getByLabel("Search messages", { exact: true });
  await search.fill("部署");
  assert.deepEqual(queries, [""]);
  const response = page.waitForResponse(r => new URL(r.url()).searchParams.get("q") === "部署");
  await search.press("Enter");
  await response;
  await row.click();
  await page.getByText("<img src=x>", { exact: true }).waitFor();
  await page.getByRole("button", { name: "Star", exact: true }).click();
  await row.getByText("Star").waitFor();
  assert.deepEqual(writes, [{ ids: [17], starred: true }]);
  await page.setViewportSize({ width: 375, height: 710 });
  assert.ok(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth));
});
