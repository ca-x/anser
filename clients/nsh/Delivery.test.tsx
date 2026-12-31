import { expect, open, test, type OpenOptions } from "nsh/test";
import { catalog, createRegistry, addonId } from "./addons/registry";
import activate from "./addons/statistics/Statistics";

import { createAddons } from "./addons/manager";
import type { AnserExtensions } from "./addons/api";
import blink1 from "./addons/blink1/Blink1";
import lazycat from "./addons/lazycat/Lazycat";
import palette from "./addons/palette/Palette";
import reader from "./addons/reader/Reader";
import draft from "./addons/draft/Draft";
import questions from "./addons/questions/Questions";
import player from "./addons/player/Player";

const statisticsId = addonId("statistics");
const host = { version: "1.2.3", build: 50, nshVersion: "0.12.0", packages: true };
const pkg = { version: host.version, build: 52, notes: "Update preview" };
const url = "https://raw.githubusercontent.com/ca-x/anser/nsh-updates/host-50";

async function about(updater: NonNullable<OpenOptions["modules"]>[string], channel = "stable") {
  const app = await open("./App.tsx", {
    platform: "android", width: 390, height: 850,
    storage: { "anser.preferences": JSON.stringify({ language: "en", appearance: "light", channel }) },
    modules: { "nsh/updater": { shellInfo: host, runningPackage: { version: host.version, build: 51 },
      checkForUpdate: () => null, ...updater } },
  });
  await app.press("Preferences");
  await app.press("About");
  return app;
}

test("OTA displays separate versions, persists beta and stages without restarting", async () => {
  let feed = "", downloads = 0, restarts = 0;
  const app = await about({
    checkForPackage: (input: {url: string}) => { feed = input.url; return pkg; },
    downloadPackage: () => { downloads++; },
    restartToPackage: () => { restarts++; throw new Error("second window"); },
  });
  await app.waitFor("1.2.3 · 50");
  await app.waitFor("1.2.3 · 51");
  await app.waitFor("0.12.0");
  await app.press("label:App code channel");
  await app.press("Beta");
  await app.waitUntil(() => JSON.parse(app.storage()["anser.preferences"]).channel === "beta");
  await app.press("Check for updates");
  await app.waitFor("Update preview");
  expect(feed).toBe(`${url}/beta/latest.json`);
  await app.press("Download update");
  await app.waitFor("Restart now");
  expect(downloads).toBe(1);
  expect(restarts).toBe(0);
  expect(JSON.parse(app.storage()["anser.stagedBuild"])).toEqual({ host: 50, build: 52 });
  await app.press("Close");
  await app.press("Update downloaded");
  await app.press("Restart now");
  await app.waitFor("Quit and reopen the app to apply the update");
  expect(restarts).toBe(1);
});

test("OTA rejects other hosts, retries validation and scopes skip by channel and build", async () => {
  let calls = 0, feed = "";
  const app = await about({
    checkForPackage: (input: {url: string}) => {
      feed = input.url;
      calls++;
      if (calls === 1) return { ...pkg, version: "1.2.4" };
      if (calls === 2) throw new Error("bad signature");
      return pkg;
    },
  }, "https://untrusted.invalid");
  for (let i = 0; i < 2; i++) {
    await app.press("Check for updates");
    await app.waitFor("Update failed. Try again.");
    expect(app.shows("Download update")).toBe(false);
    await app.press("Close");
  }
  await app.press("Check for updates");
  await app.waitFor("Update preview");
  expect(feed).toBe(`${url}/stable/latest.json`);
  await app.press("Skip this version");
  await app.waitUntil(() => JSON.parse(app.storage()["anser.preferences"]).skippedVersion === "stable:52");
});

test("OTA prioritizes native releases and never replaces an available APK", async () => {
  let checked = false;
  const app = await about({
    checkForUpdate: () => ({ version: "2.0.0", shell: true, canInstall: true, url: "https://example.test" }),
    checkForPackage: () => { checked = true; return pkg; },
  }, "beta");
  await app.press("Check for updates");
  await app.waitFor("Full application");
  expect(checked).toBe(false);
});

test("OTA extension checks use a separate official feed and surface unavailable builds", async () => {
  const plugins = "https://raw.githubusercontent.com/ca-x/anser-plugins/nsh-updates/host-50";
  let requested = "";
  const app = await about({
    checkForExtension: (id: string, input: {url: string}) => { requested = `${id}:${input.url}`; return null; },
  });
  await app.press("Install extension");
  await app.waitFor("No compatible build is available to install.");
  expect(requested).toBe(`${statisticsId}:${plugins}/statistics/latest.json`);
  await app.press("label:Choose extension");
  await app.press("Server Blink(1) devices");
  await app.press("Install extension");
  await app.waitFor("No compatible build is available to install.");
  expect(requested).toBe(`${addonId("blink1")}:${plugins}/blink1/latest.json`);
});

test("Blink(1) extension exposes server fields only, never the local USB controls", () => {
  const registry = createRegistry();
  const remove = blink1(registry.api);
  const fields = registry.get("blink1")!;
  expect(Object.keys(fields)).toEqual(["Blink1Fields"]);
  remove();
  const withLocal = { ...fields, LocalBlink1: () => null };
  expect(() => registry.api.register("blink1", withLocal)).toThrow();
  expect(!!registry.get("blink1")).toBe(false);
});

test("OTA statistics registers once, only sees flags and unregisters cleanly", () => {
  const registry = createRegistry();
  const message = { id: 1, created_at: 1, title: "private", body: "private", format: "text" as const,
    audio_path: "private", interaction_status: "pending" as const };
  const remove = activate(registry.api);
  expect(!!registry.get("statistics")).toBe(true);
  let duplicate = false;
  try { activate(registry.api); } catch { duplicate = true; }
  expect(duplicate).toBe(true);
  expect(registry.summarize([message, { ...message, read_at: 1, starred: true }])).toEqual({
    unread: 1, pending: 2, starred: 1, voice: 2,
  });
  remove();
  expect(!!registry.get("statistics")).toBe(false);
  let seen = "";
  registry.api.register("statistics", { summarize(flags) { seen = Object.keys(flags[0]).sort().join(); throw new Error("broken"); } });
  remove();
  expect(registry.summarize([message]) == null).toBe(true);
  expect(seen).toBe("pending,starred,unread,voice");
});

test("OTA all official extension entries register independently and release only their own slot", () => {
  const registry = createRegistry();
  const entries = { statistics: activate, blink1, lazycat, palette, reader, draft, questions, player };
  expect(Object.keys(entries).sort()).toEqual([...catalog].sort());
  const disposers = catalog.map(key => entries[key](registry.api));
  expect(catalog.every(key => !!registry.get(key))).toBe(true);
  let rejected = 0;
  for (const name of ["unknown", "__proto__", "toString"]) {
    try { registry.api.register(name as "statistics", { summarize: () => { throw new Error(); } }); }
    catch { rejected++; }
  }
  expect(rejected).toBe(3);
  for (const [i, dispose] of disposers.entries()) {
    dispose();
    expect(catalog.filter(key => !!registry.get(key))).toEqual(catalog.slice(i + 1));
  }
});

test("OTA extension manager checks the requested id and build, serializes installs and releases on uninstall", async () => {
  const id = addonId("reader");
  let next = { id: statisticsId, version: "1.0.0", build: 1 };
  let api: AnserExtensions, close: (() => void) | undefined;
  let downloads = 0;
  const service = createAddons(host, {
    Extensions: {
      async activate(value) { api = value as AnserExtensions; return []; },
      async install() { close = reader(api); return { ok: true, id }; },
      async uninstall() { close?.(); close = undefined; },
      list: () => close ? [{ ...next, api: "1.0", state: "running" }] : [],
    },
    async checkForExtension() { return next; },
    async downloadExtension() { downloads++; },
  });
  await service.ready;
  await service.install("reader");
  expect(service.status("reader")).toBe("failed");
  expect(downloads).toBe(0);
  next = { ...next, id };
  await Promise.all([service.install("reader"), service.install("reader")]);
  expect(service.active("reader")).toBe(true);
  expect(service.installed("reader")?.build).toBe(1);
  await service.install("reader");
  expect(service.status("reader")).toBe("failed");
  expect(downloads).toBe(1);
  await service.remove("reader");
  expect(service.active("reader")).toBe(false);
  expect(!!service.installed("reader")).toBe(false);
});

test("OTA recovery avoids automatically downloading the failed build but allows a manual retry", async () => {
  let checks = 0, downloads = 0;
  const app = await open("./App.tsx", {
    platform: "linux", width: 1120, height: 860, locale: "en",
    storage: {
      "anser.preferences": JSON.stringify({ language: "en", appearance: "light", autoUpdate: true }),
      "anser.stagedBuild": JSON.stringify({ host: 50, build: 52 }),
    },
    modules: { "nsh/updater": { shellInfo: host, runningPackage: null, checkForUpdate: () => null,
      checkForPackage: () => { checks++; return pkg; }, downloadPackage: () => { downloads++; } } },
  });
  await app.waitUntil(() => checks === 1);
  await app.press("Preferences");
  await app.press("About");
  await app.waitFor("Build 52 did not start. The working version was kept. This build will not be retried automatically.");
  expect(downloads).toBe(0);
  await app.press("Check for updates");
  await app.waitFor("Update preview");
  await app.press("Download update");
  await app.waitFor("Restart now");
  expect(downloads).toBe(1);
  expect(checks).toBe(2);
});

test("OTA hosts without embedded trust keep the full updater but do not expose a feed", async () => {
  let checked = false;
  const app = await about({ shellInfo: { ...host, packages: false }, runningPackage: null,
    checkForPackage: () => { checked = true; return pkg; } });
  await app.waitFor("Check for updates");
  expect(app.shows("Official extensions")).toBe(false);
  expect(app.shows("App code channel")).toBe(false);
  await app.press("Check for updates");
  await app.waitFor("You’re up to date");
  expect(checked).toBe(false);
});
