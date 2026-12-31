import assert from "node:assert/strict";
import { fileURLToPath } from "node:url";
import { test } from "node:test";
import { chromium } from "playwright-core";

const site = "https://anser.test";
const id = "a".repeat(32);
const dist = new URL("../dist/", import.meta.url);
const question = {
  id, inbox_id: 7, title: "Release decision", body: "<script>doNotRun()</script>", status: "pending",
  created_at: Date.now(), expires_at: Date.now() + 3600000,
  form: { jsonforms: { schema: { type: "object", required: ["note"], properties: {
    explain: { type: "boolean", title: "Explain" },
    note: { type: "string", title: "Reason", showIf: { field: "explain", equals: true } },
  } } } },
};

async function setup(t, handler) {
  const browser = await chromium.launch({ executablePath: process.env.CHROME_BIN || undefined });
  t.after(() => browser.close());
  const page = await browser.newPage({ locale: "en", viewport: { width: 375, height: 740 } });
  page.setDefaultTimeout(6000);
  await page.route(site + "/**", route => {
    const url = new URL(route.request().url());
    const path = url.pathname;
    if (path.startsWith("/admin") || path === "/login") return route.fulfill({ path: fileURLToPath(new URL("index.html", dist)) });
    const prefix = "/assets/anser/";
    if (path.startsWith(prefix)) return route.fulfill({ path: fileURLToPath(new URL(path.slice(prefix.length), dist)) });
    if (path === "/v1/auth/me") return route.fulfill({ json: { id: "1", username: "editor", admin: true, enabled: true } });
    return handler(route, url) ?? route.fulfill({ json: { items: [] } });
  });
  return page;
}

test("mobile visitor removes capability, posts only visible values and sees the reply", async t => {
  const token = "b".repeat(43);
  const calls = [];
  const page = await setup(t, (route, url) => {
    if (url.pathname !== `/v1/answer/${id}`) return;
    const req = route.request();
    const body = req.postDataJSON();
    calls.push([req.method(), url.search, req.headers().authorization, body]);
    return route.fulfill({ json: body.reply ? {...question, status:"answered", reply:body.reply, guest_reply:true} : question });
  });
  await page.goto(`${site}/login#answer/${id}/${token}`);
  await page.getByText(question.body, {exact:true}).waitFor();
  assert.equal(page.url(), `${site}/login`);
  assert.equal(await page.evaluate(() => JSON.stringify([localStorage, sessionStorage]).includes("b".repeat(43))), false);
  const submit = page.getByRole("button", {name:"Submit reply"});
  await page.getByText("Explain", {exact:true}).click();
  assert.ok(await submit.isDisabled());
  await page.getByLabel(/Reason/).fill("not for submission");
  await page.getByText("Explain", {exact:true}).click();
  await submit.click();
  await page.getByText("Guest reply", {exact:true}).waitFor();
  assert.deepEqual(calls, [["POST", "", undefined, {token}], ["POST", "", undefined, {token, reply:{kind:"form", data:{explain:false}}}]]);
  assert.ok(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth));
});

test("administrators compose an idempotent question, open details and filter history", async t => {
  const sent = [], filters = [];
  const page = await setup(t, (route, url) => {
    if (url.pathname !== "/v1/interactions") return;
    const req = route.request();
    if (req.method() === "POST") {
      sent.push([req.headers()["idempotency-key"], req.postDataJSON()]);
      return route.fulfill({ status:201, json:question });
    }
    filters.push(url.searchParams.get("status"));
    return route.fulfill({ json:{items:sent.length ? [{...question, recipient:"editor"}] : [], next_cursor:null} });
  });
  await page.addInitScript(() => sessionStorage.setItem("anser.auth.session", "test-session"));
  await page.setViewportSize({width:1280,height:840});
  await page.goto(`${site}/admin/interactions`);
  await page.getByRole("button", {name:"New question"}).click();
  await page.getByLabel("Recipient username").fill("editor");
  await page.getByLabel("Title", {exact:true}).fill(question.title);
  await page.getByLabel("Interaction type").selectOption("jsonforms");
  await page.getByRole("button", {name:"Send question"}).click();
  await page.getByRole("button", {name:question.title}).click();
  assert.ok(sent[0][0]);
  assert.equal(sent[0][1].recipient, "editor");
  assert.equal(sent[0][1].jsonforms.schema.type, "object");
  assert.equal(sent[0][1].route, undefined);
  await page.getByText("Form preview", {exact:true}).click();
  await page.getByText("Explain", {exact:true}).waitFor();
  await page.keyboard.press("Escape");
  const filtered = page.waitForResponse(r => r.url().includes("?status=pending"));
  await page.getByLabel("Question status").selectOption("pending");
  await filtered;
  assert.equal(filters.at(-1), "pending");
  await page.setViewportSize({width:375,height:710});
  assert.ok(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth));
});

test("a competing device's answer replaces a stale form instead of prompting a retry", async t => {
  let replied = false;
  const page = await setup(t, (route, url) => {
    const item = {...question, form:{buttons:[{label:"Approve",value:"yes"}, {label:"Defer",value:"no"}]}};
    if (url.pathname === `/v1/answer/${id}`) return route.fulfill({json:replied ? {...item,status:"answered",reply:{kind:"action",value:"no"}} : item});
    if (url.pathname === "/v1/inbox/7/interaction") {
      replied = true;
      return route.fulfill({status:409,json:{code:"conflict"}});
    }
  });
  await page.addInitScript(() => sessionStorage.setItem("anser.auth.session", "test-session"));
  await page.goto(`${site}/login#answer/${id}`);
  await page.getByRole("button",{name:"Approve"}).click();
  await page.getByText("Answered",{exact:true}).waitFor();
  await page.getByText("Defer",{exact:true}).waitFor();
  assert.equal(await page.getByRole("button", {name:"Approve"}).count(),0);
});
