import assert from "node:assert/strict";
import { fileURLToPath } from "node:url";
import { test } from "node:test";
import { chromium } from "playwright-core";

const site = "https://anser.test:8443";
const dist = new URL("../dist/", import.meta.url);

test("API key guide builds direct, routed and topic commands without exposing credentials", async (t) => {
  const browser = await chromium.launch({ executablePath: process.env.CHROME_BIN || undefined });
  t.after(() => browser.close());
  const page = await browser.newPage({ locale: "zh-CN", reducedMotion: "reduce", viewport: { width: 390, height: 844 } });
  page.setDefaultTimeout(5000);
  const calls = [];
  await page.route(site + "/**", async (route) => {
    const url = new URL(route.request().url());
    const path = url.pathname;
    if (path === "/admin/api-keys") return route.fulfill({ path: fileURLToPath(new URL("index.html", dist)) });
    if (path.startsWith("/assets/anser/")) return route.fulfill({ path: fileURLToPath(new URL(path.slice("/assets/anser/".length), dist)) });
    calls.push(route.request().method());
    if (path === "/v1/auth/me") return route.fulfill({ json: { id: "user", username: "admin", admin: true, enabled: true } });
    if (path === "/v1/channels") return route.fulfill({ json: { items: [{ id: "bark", display_name: "Bark" }, { id: "ntfy", display_name: "ntfy" }] } });
    if (path === "/v1/accounts") return route.fulfill({ json: url.searchParams.has("cursor")
      ? { items: [{ id: "two", channel: "ntfy", name: "Home", enabled: true }] }
      : { items: [{ id: "one", channel: "bark", name: "Office", enabled: true }, { id: "off", channel: "bark", name: "Disabled", enabled: false }], next_cursor: "one" } });
    if (path === "/v1/route-names") return route.fulfill({ json: { items: ["夜班"] } });
    if (path === "/v1/topics") return route.fulfill({ json: { items: [{ name: "orders", enabled: true, protected: true }] } });
    return route.fulfill({ json: { items: [] } });
  });
  await page.addInitScript(() => sessionStorage.setItem("anser.auth.session", "secret-fixture"));
  await page.goto(site + "/admin/api-keys");
  await page.getByText("API 密钥使用指南", { exact: true }).click();
  const mode = page.getByLabel("发送方式", { exact: true });
  const code = page.locator(".api-example code");
  const body = async () => JSON.parse((await code.innerText()).split("--data '")[1].slice(0, -1));
  assert.equal(await mode.inputValue(), "direct");
  await page.getByText("Bark · Office").waitFor();
  assert.equal(await code.count(), 0);
  assert.equal(await page.getByText(/Disabled/).count(), 0);
  await page.getByText("Bark · Office").click();
  assert.deepEqual((await body()).channels, [{ account_id: "one" }]);
  await page.getByText("Bark · 全部账号").click();
  await page.getByRole("button", { name: "加载更多" }).click();
  await page.getByText("ntfy · Home").click();
  assert.deepEqual((await body()).channels, [{ channel: "bark" }, { account_id: "two" }]);
  assert.equal((await body()).strategy.mode, "broadcast");
  assert.ok((await code.innerText()).includes(`"${site}/v1/send"`));
  assert.doesNotMatch(await code.innerText(), /ANSER_URL/);
  assert.match(await code.innerText(), /Bearer \$ANSER_API_KEY/);
  assert.doesNotMatch(await code.innerText(), /secret-fixture/);
  assert.ok(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth));
  await mode.selectOption("default");
  assert.equal((await body()).channels, undefined);
  await mode.selectOption("route");
  await page.getByLabel("路由名称", { exact: true }).selectOption("夜班");
  assert.ok((await code.innerText()).includes(`/routes/${encodeURIComponent("夜班")}/send`));
  await mode.selectOption("topic");
  await page.getByLabel("主题", { exact: true }).selectOption("orders");
  assert.match(await code.innerText(), /\/topics\/orders\/publish/);
  assert.equal((await body()).topic_password, "<TOPIC_PASSWORD>");
  assert.ok(calls.every((method) => method === "GET"));
});
