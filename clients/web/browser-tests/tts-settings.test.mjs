import assert from "node:assert/strict";
import { fileURLToPath } from "node:url";
import { test } from "node:test";
import { chromium } from "playwright-core";

test("saved TTS settings load provider voices and can be edited without re-entering the key", async (t) => {
  const browser = await chromium.launch({ executablePath: process.env.CHROME_BIN || undefined });
  t.after(() => browser.close());
  const page = await browser.newPage({ locale: "en", viewport: { width: 1280, height: 900 } });
  page.setDefaultTimeout(6000);
  const site = "https://anser.test";
  const dist = new URL("../dist/", import.meta.url);
  const base = "/v1/plugins/content_transform/openai-tts";
  let saved = {
    config: { server_url: "https://provider.example", model: "tts-1", voice: "alloy", response_format: "mp3", audio_retention_days: 7 },
    saved_credentials: ["api_key"],
    revision: "first",
  };
  let submitted;
  let ran;
  const plugin = {
    id: "openai-tts", kind: "content_transform", display_name: "OpenAI TTS", available: true, enabled: true,
    protocol_version: 2, features: ["transform", "persistent_settings", "config_options", "artifacts"],
    config_schema: {
      "x-anser-ui": { account_editor: { credentials: { api_key: ["server_url"] } } },
      properties: {
        api_key: { type: "string", writeOnly: true, "x-anser-ui": { label: { en: "API key" } } },
        server_url: { type: "string" }, model: { type: "string" }, response_format: { type: "string" },
        audio_retention_days: { type: "integer", minimum: 1, maximum: 365, "x-anser-ui": { label: { en: "Audio retention (days)" } } },
        voice: { type: "string", "x-anser-ui": {
          label: { en: "Voice" }, dynamic_options: { fields: ["server_url", "api_key", "model"] },
        } },
      },
      required: ["api_key", "server_url", "model", "voice"],
    },
  };
  await page.route(site + "/**", (route) => {
    const path = new URL(route.request().url()).pathname;
    if (path.startsWith("/admin")) return route.fulfill({ path: fileURLToPath(new URL("index.html", dist)) });
    const asset = "/assets/anser/";
    if (path.startsWith(asset)) return route.fulfill({ path: fileURLToPath(new URL(path.slice(asset.length), dist)) });
    if (path === "/v1/auth/me") return route.fulfill({ json: { id: "1", username: "editor", admin: true, enabled: true } });
    if (path === "/v1/plugins") return route.fulfill({ json: { items: [plugin] } });
    if (path === base + "/config") {
      if (route.request().method() === "PUT") {
        submitted = route.request().postDataJSON();
        saved = { ...saved, config: submitted.config, revision: "second" };
      }
      return route.fulfill({ json: saved });
    }
    if (path === base + "/options/voice") {
      assert.deepEqual(route.request().postDataJSON(), {
        config: { server_url: "https://provider.example", model: "tts-1" }, config_revision: saved.revision,
      });
      return route.fulfill({ json: { items: [{ label: "Alloy", value: "alloy" }, { label: "Cedar", value: "cedar" }] } });
    }
    if (path === base + "/run") {
      ran = route.request().postDataJSON();
      return route.fulfill({ json: { message: { body: "Test" } } });
    }
    return route.fulfill({ json: { items: [] } });
  });
  await page.addInitScript(() => sessionStorage.setItem("anser.auth.session", "test-session"));
  await page.goto(site + "/admin/channels");
  const open = () => page.getByRole("button", { name: "Configure OpenAI TTS" }).click();
  const dialog = page.getByRole("dialog");
  await open();
  assert.equal(await dialog.getByLabel("API key", { exact: true }).inputValue(), "");
  const voice = dialog.getByRole("combobox", { name: "Voice", exact: true });
  await voice.click();
  await dialog.getByRole("option", { name: "Cedar", exact: true }).click();
  await dialog.getByLabel("Audio retention (days)", { exact: true }).fill("14");
  await dialog.getByRole("button", { name: "Save plugin settings" }).click();
  await dialog.getByText("Plugin settings saved.", { exact: true }).waitFor();
  assert.equal(submitted.config.voice, "cedar");
  assert.equal(submitted.config.audio_retention_days, 14);
  assert.equal(submitted.config_revision, "first");
  assert.ok(!Object.hasOwn(submitted.config, "api_key"));
  await page.keyboard.press("Escape");
  await dialog.waitFor({ state: "hidden" });
  const optionsReady = page.waitForResponse((response) => response.url().endsWith("/options/voice") && response.ok());
  await open();
  await optionsReady;
  const selected = await voice.inputValue();
  assert.equal(selected.toLowerCase(), "cedar");
  await dialog.getByLabel("Content to transform").fill("Test");
  await dialog.getByRole("button", { name: "Run plugin", exact: true }).click();
  await dialog.getByRole("region", { name: "Run result" }).getByText("Test", { exact: true }).waitFor();
  assert.equal(ran.config.voice, "cedar");
  assert.equal(ran.config_revision, "second");
  assert.ok(!Object.hasOwn(ran.config, "api_key"));
});

test("NeuTTS downloads only on request and uses the selected voice for speech", async (t) => {
  const browser = await chromium.launch({ args: ["--use-fake-device-for-media-stream", "--use-fake-ui-for-media-stream"], executablePath: process.env.CHROME_BIN || undefined });
  t.after(() => browser.close());
  const page = await browser.newPage({ locale: "en", viewport: { width: 390, height: 844 } });
  page.setDefaultTimeout(6000);
  const site = "https://anser.test";
  const dist = new URL("../dist/", import.meta.url);
  const base = "/v1/plugins/content_transform/neutts";
  const plugin = {
    id: "neutts", kind: "content_transform", display_name: "NeuTTS Mini 1", available: true, enabled: true,
    protocol_version: 2, features: ["transform", "persistent_settings", "artifacts"],
    config_schema: { properties: {
      voice: { type: "string", default: "mei", enum: ["mei", "kenji"], "x-anser-ui": { label: { en: "Voice" } } },
    } },
  };
  const downloads = [];
  let sent;
  let voices = [];
  let recording;
  const id = "clone-0123456789abcdef0123456789abcdef";
  await page.route(site + "/**", (route) => {
    const path = new URL(route.request().url()).pathname;
    if (path.startsWith("/admin")) return route.fulfill({ path: fileURLToPath(new URL("index.html", dist)) });
    const asset = "/assets/anser/";
    if (path.startsWith(asset)) return route.fulfill({ path: fileURLToPath(new URL(path.slice(asset.length), dist)) });
    if (path === "/v1/auth/me") return route.fulfill({ json: { id: "1", username: "editor", admin: true, enabled: true } });
    if (path === "/v1/plugins") return route.fulfill({ json: { items: [plugin] } });
    if (path === base + "/config") return route.fulfill({ json: { config: {}, saved_credentials: [], revision: null } });
    if (path === base + "/voices") {
      if (route.request().method() === "GET") return route.fulfill({ json: { items: voices } });
      recording = route.request().postDataJSON();
      voices = [{ id, language: recording.language, name: recording.name }];
      return route.fulfill({ json: voices[0] });
    }
    if (path === base + "/voices/encoder") return route.fulfill({ json: { verified: true } });
    if (path === `${base}/voices/${id}`) {
      if (route.request().method() === "PATCH") voices[0].name = route.request().postDataJSON().name;
      if (route.request().method() === "DELETE") voices = [];
      return route.fulfill({ json: {} });
    }
    if (path === base + "/download") {
      downloads.push(route.request().postDataJSON());
      return route.fulfill({ json: { verified: true } });
    }
    if (path === "/v1/route-names") return route.fulfill({ json: { items: ["night"] } });
    if (path === "/v1/speech/send") {
      sent = route.request().postDataJSON();
      return route.fulfill({ json: { message_id: "test", status: "success" } });
    }
    return route.fulfill({ json: { items: [] } });
  });
  await page.addInitScript(() => sessionStorage.setItem("anser.auth.session", "test-session"));
  await page.goto(site + "/admin/channels");
  await page.getByRole("button", { name: "Configure NeuTTS Mini 1" }).click();
  const dialog = page.getByRole("dialog");
  await dialog.getByLabel("Voice", { exact: true }).selectOption("kenji");
  await dialog.getByText(/107 MB Japanese dictionary/).waitFor();
  assert.deepEqual(downloads, []);
  await dialog.getByRole("button", { name: "Download or repair model" }).click();
  await dialog.getByText(/Model verified/).waitFor();
  await dialog.locator('select:has(option[value="channels"])').selectOption("route:night");
  await dialog.getByLabel("Content to transform").fill("こんにちは");
  const response = page.waitForResponse((r) => r.url().endsWith("/speech/send"));
  await dialog.locator('button[type="submit"]').click();
  await response;
  assert.deepEqual(downloads, [{ voice: "kenji" }]);
  assert.deepEqual(sent.destination, { kind: "route", name: "night" });
  assert.equal(sent.provider, "neutts");
  assert.equal(sent.config.voice, "kenji");
  const library = dialog.locator(".voice-library");
  await library.locator("summary").click();
  await library.getByText("Add voice").click();
  await library.getByText("Download or repair cloning model").click();
  await library.getByText("Cloning model verified").waitFor();
  await library.getByLabel("Voice name").fill("My voice");
  await library.getByLabel("Exact transcript").fill("你好，语音测试。");
  await library.getByText("Start recording").click();
  await library.getByText(/Stop recording/).waitFor();
  await page.waitForTimeout(3800);
  await library.getByText(/Stop recording/).click();
  await library.locator("audio").waitFor();
  assert.equal(recording, undefined);
  assert.equal(await library.getByRole("button", { name: "Clone and select" }).isDisabled(), true);
  await library.getByText(/This is my voice/).click();
  await library.getByText("Clone and select").click();
  await library.getByText("My voice · zh").waitFor();
  assert.ok(Buffer.from(recording.pcm_base64, "base64").length >= 144000);
  assert.equal(recording.consent, true);
  assert.equal(await dialog.getByLabel("Voice", { exact: true }).inputValue(), id);
  await library.getByText("Rename").click();
  await library.getByLabel("Voice name").fill("New voice");
  await library.getByRole("button", { name: "Save", exact: true }).click();
  await library.getByText("New voice · zh").waitFor();
  await library.getByText("Delete").click();
  await page.getByRole("alertdialog").getByRole("button", { name: "Delete" }).click();
  await library.getByText("New voice · zh").waitFor({ state: "hidden" });
  assert.deepEqual(voices, []);
  assert.equal(await dialog.getByLabel("Voice", { exact: true }).inputValue(), "mei");
});
