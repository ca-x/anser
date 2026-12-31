import assert from "node:assert/strict";
import { fileURLToPath } from "node:url";
import { test } from "node:test";
import { chromium } from "playwright-core";

async function pairingPage(t) {
  const browser = await chromium.launch({ executablePath: process.env.CHROME_BIN || undefined });
  t.after(() => browser.close());
  const page = await browser.newPage({ locale: "en-US" });
  page.setDefaultTimeout(8000);
  await page.clock.install();
  const origin = "https://anser.test";
  const assets = "/assets/anser/";
  const dist = new URL("../dist/", import.meta.url);
  const session = {
    id: "pair-1", username: "taylor", user_id: "user-1", name: "Office Mac", created_at: Date.now(),
    enabled: true, expires_at: Date.now() + 3600000, last_used_at: null,
  };
  const state = { revocations: 0, paired: false, listRequests: 0 };
  await page.addInitScript(() => sessionStorage.setItem("anser.auth.session", "test-session"));
  await page.route(origin + "/**", async (route) => {
    const request = route.request();
    const path = new URL(request.url()).pathname;
    if (path.startsWith("/admin")) return route.fulfill({ path: fileURLToPath(new URL("index.html", dist)) });
    if (path.startsWith(assets)) return route.fulfill({ path: fileURLToPath(new URL(path.slice(assets.length), dist)) });
    if (path === "/v1/auth/me") return route.fulfill({ json: { id: "admin", username: "admin", admin: true, enabled: true } });
    if (path === "/v1/auth/pair") {
      assert.deepEqual(request.postDataJSON(), { server: origin, name: "Tablet" });
      const link = new URL("anser://connect");
      link.searchParams.set("server", origin);
      link.searchParams.set("code", "p".repeat(43));
      return route.fulfill({ json: { url: link.toString(), expires_at: Date.now() + 60_000 } });
    }
    if (path === "/v1/auth/paired-clients") {
      state.listRequests++;
      return route.fulfill({ json: { items: state.paired ? [session] : [] } });
    }
    if (path === "/v1/auth/paired-clients/pair-1") {
      if (request.method() === "PATCH") {
        assert.deepEqual(request.postDataJSON(), { name: "Home Mac" });
        session.name = request.postDataJSON().name;
      } else {
        assert.equal(request.method(), "DELETE");
        session.enabled = false;
        state.revocations++;
      }
      return route.fulfill({ status: 204 });
    }
    return route.fulfill({ json: { items: [] } });
  });
  await page.goto(origin + "/admin/pair");
  await page.getByRole("button", { name: "Client downloads" }).click();
  await page.locator(".downloads").waitFor();
  assert.equal(new URL(page.url()).pathname, "/admin/pair");
  await page.keyboard.press("Escape");
  await page.locator(".downloads").waitFor({ state: "hidden" });
  await page.getByText("No paired clients yet").waitFor();
  return { page, origin, state };
}

async function generateLink(page) {
  await page.getByLabel("Device name (optional)").fill("Tablet");
  await page.getByRole("button", { name: "Generate app sign-in link" }).click();
  await page.locator("canvas").waitFor();
  return page.getByRole("button", { name: "Open Anser app" });
}

// A system protocol prompt can take focus away from Chrome. Keep it out of the device editing flow.
test("open the native app with the generated one-time sign-in link", async (t) => {
  const { page, origin } = await pairingPage(t);
  const openApp = await generateLink(page);
  const cdp = await page.context().newCDPSession(page);
  await cdp.send("Page.enable");
  const navigations = [];
  cdp.on("Page.frameRequestedNavigation", ({ url }) => navigations.push(url));
  await openApp.click();
  await cdp.send("Page.getFrameTree");
  assert.deepEqual(navigations, [`anser://connect?server=${encodeURIComponent(origin)}&code=${"p".repeat(43)}`]);
  await cdp.detach();
});

test("returning from the app refreshes paired clients without waiting for the next poll", async (t) => {
  const { page, state } = await pairingPage(t);
  await generateLink(page);
  await page.clock.pauseAt(new Date(await page.evaluate(() => Date.now() + 1000)));
  state.paired = true;
  // Switching desktop windows need not change document.visibilityState.
  await page.evaluate(() => window.dispatchEvent(new Event("focus")));
  await page.getByText("Office Mac").waitFor({ timeout: 2000 });
});

test("returning after the link expired still shows a device paired while the browser was hidden", async (t) => {
  const { page, state } = await pairingPage(t);
  await generateLink(page);
  await page.evaluate(() => {
    Object.defineProperty(document, "visibilityState", { configurable: true, value: "hidden" });
    document.dispatchEvent(new Event("visibilitychange"));
  });
  const before = state.listRequests;
  state.paired = true;
  await page.clock.fastForward(65_000);
  await page.locator("canvas").waitFor({ state: "detached" });
  assert.equal(state.listRequests, before);
  await page.evaluate(() => {
    delete document.visibilityState;
    document.dispatchEvent(new Event("visibilitychange"));
    window.dispatchEvent(new Event("pageshow"));
    window.dispatchEvent(new Event("focus"));
  });
  await page.getByText("Office Mac").waitFor({ timeout: 2000 });
  await page.clock.fastForward(11_000);
  assert.equal(state.listRequests, before + 1, "catch up once, without restarting the expired poll");
});

test("a stale poll in flight at expiry cannot hide a last-minute pairing", async (t) => {
  const { page, origin, state } = await pairingPage(t);
  await generateLink(page);
  const endpoint = origin + "/v1/auth/paired-clients";
  const release = Promise.withResolvers();
  await page.route(endpoint, async (route) => {
    await release.promise;
    await route.fulfill({ json: { items: [] } });
  }, { times: 1 });
  const poll = page.waitForRequest(endpoint);
  await page.clock.fastForward(5100);
  await poll;
  state.paired = true;
  await page.clock.fastForward(60_000);
  await page.locator("canvas").waitFor({ state: "detached" });
  release.resolve();
  await page.getByText("Office Mac").waitFor({ timeout: 2000 });
  await page.getByRole("paragraph").filter({ hasText: "This link has expired. Paired devices don’t need to reconnect." }).waitFor();
});

test("a final refresh waits for the open device editor, including on cancel", async (t) => {
  const { page, state } = await pairingPage(t);
  await generateLink(page);
  state.paired = true;
  await page.clock.fastForward(5100);
  await page.getByRole("button", { name: "Rename device" }).click();
  const editor = page.getByRole("dialog");
  await editor.getByLabel("Device name").fill("Unsaved");
  const before = state.listRequests;
  await page.clock.fastForward(60_000);
  await page.locator("canvas").waitFor({ state: "detached" });
  assert.equal(state.listRequests, before);
  assert.equal(await editor.getByLabel("Device name").inputValue(), "Unsaved");
  const refreshed = page.waitForResponse(response => response.url().endsWith("/auth/paired-clients"));
  await editor.getByRole("button", { name: "Cancel" }).click();
  await refreshed;
  await page.getByText("Office Mac").waitFor();
  assert.equal(state.listRequests, before + 1);
});

test("name a pairing code and manage the paired session from desktop and mobile", async (t) => {
  const { page, state } = await pairingPage(t);
  for (const width of [375, 1280]) {
    await page.setViewportSize({ width, height: 800 });
    // Resizing can move both elements by the sidebar width between two boundingBox calls.
    await page.locator(".sidebar").waitFor({ state: width === 375 ? "detached" : "visible" });
    const offsets = await page.evaluate(() => {
      const left = (selector) => document.querySelector(selector).getBoundingClientRect().left;
      return {
        empty: left(".paired-clients .data-empty") - left(".pair-layout form"),
        icon: left(".euiEmptyPrompt__icon") - left(".euiEmptyPrompt__content"),
        submit: left(".pair-layout button[type=submit]") - left(".pair-layout input[type=url]"),
      };
    });
    for (const [name, offset] of Object.entries(offsets)) {
      assert.ok(Math.abs(offset) < 1, `${name} offset at ${width}px: ${offset}px`);
    }
  }
  const openApp = await generateLink(page);
  state.paired = true; // A remote device exchanges the code while this page stays open.
  await page.clock.fastForward(5100);
  const table = page.getByRole("table", { name: "Paired clients" });
  await table.getByText("taylor").waitFor();
  const rename = table.getByRole("button", { name: "Rename device" });
  await rename.evaluate((button) => button.scrollIntoView({ block: "center", behavior: "instant" }));
  await rename.click();
  const editor = page.getByRole("dialog");
  await editor.waitFor();
  const requestsBeforeEdit = state.listRequests;
  await page.evaluate(() => window.dispatchEvent(new Event("focus")));
  await page.clock.fastForward(5100);
  assert.equal(state.listRequests, requestsBeforeEdit, "leave the list in place while editing a client");
  await editor.getByLabel("Device name").fill(" Home Mac ");
  await editor.getByRole("button", { name: "Save", exact: true }).click();
  await table.getByText("Home Mac").waitFor();
  assert.equal(state.listRequests, requestsBeforeEdit + 1, "saving also satisfies the pending refresh");
  await page.setViewportSize({ width: 375, height: 800 });
  const revoke = table.getByRole("button", { name: "Revoke pairing" });
  await revoke.click();
  const confirm = page.getByRole("alertdialog");
  await confirm.getByText("Revoke pairing for “Home Mac”?").waitFor();
  await confirm.getByRole("button", { name: "Cancel" }).click();
  assert.equal(state.revocations, 0);
  await revoke.click();
  await confirm.getByRole("button", { name: "Revoke pairing", exact: true }).click();
  await table.getByText("Revoked", { exact: true }).waitFor();
  assert.equal(state.revocations, 1);
  assert.equal(await revoke.count(), 0);
  await page.clock.fastForward(65_000);
  await page.locator("canvas").waitFor({ state: "detached" });
  await page.waitForLoadState("networkidle");
  assert.equal(await openApp.count(), 0);
  const requestsAtExpiry = state.listRequests;
  await page.clock.fastForward(11_000);
  assert.equal(state.listRequests, requestsAtExpiry, "stop polling after code expiry");
  assert.ok(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth));
});
