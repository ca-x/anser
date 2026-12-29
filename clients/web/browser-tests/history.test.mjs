import assert from "node:assert/strict";
import { fileURLToPath } from "node:url";
import { test } from "node:test";
import { chromium } from "playwright-core";

test("triage pending and failed deliveries across pages, detail, refresh and browser history", async (t) => {
  const browser = await chromium.launch({ executablePath: process.env.CHROME_BIN || undefined });
  t.after(() => browser.close());
  const page = await browser.newPage({ locale: "en", viewport: { width: 360, height: 780 } });
  const site = "https://anser.test";
  const dist = new URL("../dist/", import.meta.url);
  const message = (id, status) => ({ id, status, message: { title: id, body: id }, created_at: 1780000000000 });
  const failed = message("backup", "failed");
  const pending = { ...message("billing", "pending"), inbox_recipient: "Robin" };
  let empty = false;
  let complete = false;
  let stats = 0;
  await page.route(site + "/**", (route) => {
    const { pathname: path, searchParams } = new URL(route.request().url());
    if (path.startsWith("/admin")) return route.fulfill({ path: fileURLToPath(new URL("index.html", dist)) });
    if (path.startsWith("/assets/anser/")) return route.fulfill({ path: fileURLToPath(new URL(path.slice(14), dist)) });
    if (path === "/v1/auth/me") return route.fulfill({ json: { id: "1", username: "editor", enabled: true, admin: true } });
    if (path === "/v1/statistics") return route.fulfill({ json: { queue_depth: ++stats } });
    if (path === "/v1/messages/billing") return route.fulfill({ json: { ...pending, deliveries: [] } });
    if (path === "/v1/messages/backup") return route.fulfill({ json: { ...failed, deliveries: [] } });
    if (path === "/v1/messages") {
      if (searchParams.get("outcome") === "pending") {
        if (complete) return route.fulfill({ json: { items: [] } });
        return route.fulfill({ json: searchParams.get("cursor") === "active+2"
          ? { items: [message("retry", "pending")] } : { items: [pending], next_cursor: "active+2" } });
      }
      if (searchParams.get("outcome") !== "failed") return route.fulfill({ json: { items: [message("delivered", "success")] } });
      if (empty) return route.fulfill({ json: { items: [] } });
      return route.fulfill({ json: searchParams.get("cursor") === "a+b"
        ? { items: [message("report", "dead")] } : { items: [failed], next_cursor: "a+b" } });
    }
    return route.fulfill({ json: { items: [] } });
  });
  await page.addInitScript(() => sessionStorage.setItem("anser.auth.session", "fixture"));
  const button = (name) => page.getByRole("button", { name, exact: true });
  const subject = (name) => page.getByRole("link", { name, exact: true });
  await page.goto(site + "/admin");
  await page.locator(".metrics").getByText("1", { exact: true }).waitFor();
  await button("Refresh").click();
  await page.locator(".metrics").getByText("2", { exact: true }).waitFor();
  assert.equal(await button("Delete").count(), 0);
  await button("In progress").click();
  await button("Load more").click();
  await subject("retry").waitFor();
  assert.equal(await subject("delivered").count(), 0);
  assert.ok(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth));
  const row = page.getByRole("listitem").filter({ has: subject("billing") });
  const box = await row.boundingBox();
  assert.ok(box.height >= 44 && box.height < 100);
  // Tapping the date instead of the title opens the same detail.
  await row.click({ position: { x: box.width - 30, y: box.height - 20 } });
  await page.waitForURL("**/admin/messages/outcome/pending/billing");
  await page.locator(".detail-meta").getByText(/Robin/).waitFor();
  await button("Deliveries in progress").click();
  await subject("billing").waitFor();
  complete = true;
  await button("Refresh").click();
  await page.getByText("No deliveries in progress", { exact: true }).waitFor();
  await page.goto(site + "/admin");
  await button("Failed deliveries").click();
  await button("Load more").click();
  await subject("report").waitFor();
  assert.equal(await subject("delivered").count(), 0);
  assert.ok(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth));
  await subject("backup").press("Enter");
  await button("Failed deliveries").click();
  await subject("backup").waitFor();
  empty = true;
  await button("Refresh").click();
  await page.getByText("No failed deliveries").waitFor();
  await button("All deliveries").click();
  await subject("delivered").waitFor();
  await page.getByRole("group", { name: "Filter delivery history" }).getByText("In progress").click();
  await page.getByText("No deliveries in progress", { exact: true }).waitFor();
  await page.goBack();
  await subject("delivered").waitFor();
  await page.goBack();
  await page.getByText("No failed deliveries").waitFor();
});
