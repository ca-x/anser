import { signal } from "nsh";
import { Extensions, type ExtensionInfo } from "nsh/extensions";
import { checkForExtension, downloadExtension, type ShellInfo } from "nsh/updater";
import { feed } from "../delivery";
import type { Addon } from "./api";
import { addonId, catalog, createRegistry } from "./registry";

type Status = "working" | "failed" | "current" | "unavailable";

// NSH owns installation, the trial and rollback. One manager per VM, never
// one per connection. A server cannot choose an id, URL or signing key.
export function createAddons(host?: ShellInfo, runtime = { Extensions, checkForExtension, downloadExtension }) {
  const registry = createRegistry();
  const list = signal<readonly ExtensionInfo[]>([]);
  const installed = (name: Addon) => list().find(item => item.id === addonId(name));
  const active = (name: Addon) => !!registry.get(name);
  const busy = signal(false);
  const status = signal<Partial<Record<Addon, Status>>>({});
  const report = (name: Addon, result?: Status) => status.update(all => ({ ...all, [name]: result }));

  async function run(action: "activate" | "install" | "remove", name?: Addon) {
    if (busy() || (name && (!host || !catalog.includes(name)))) return;
    busy.set(true);
    if (name) report(name, "working");
    try {
      if (!name) {
        const results = await runtime.Extensions.activate(registry.api);
        for (const key of catalog) {
          if (results.some(item => item.id === addonId(key) && !item.ok)) report(key, "failed");
        }
        return;
      }
      // Web can activate packaged modules but cannot modify the installation.
      const id = addonId(name);
      if (action === "remove") {
        await runtime.Extensions.uninstall(id);
      } else {
        const url = host && feed(host, name);
        if (!url) throw new Error("No official feed");
        const item = await runtime.checkForExtension(id, { url });
        if (!item) return report(name, active(name) ? "current" : "unavailable");
        if (item.id !== id || !Number.isSafeInteger(item.build) || item.build <= (installed(name)?.build ?? 0)) {
          throw new Error("Incompatible extension");
        }
        await runtime.downloadExtension(item);
        const result = await runtime.Extensions.install(id);
        if (!result.ok || result.id !== id || !active(name)) throw new Error("Installation failed");
      }
      report(name);
    } catch {
      if (name) report(name, "failed");
      else for (const key of catalog) report(key, "failed");
    } finally {
      try { list.set(runtime.Extensions.list()); }
      catch { if (name) report(name, "failed"); }
      busy.set(false);
    }
  }
  const ready = run("activate");
  return {
    registry, ready, busy, installed, active, summarize: registry.summarize,
    status: (name: Addon) => status()[name],
    install: (name: Addon) => run("install", name),
    remove: (name: Addon) => run("remove", name),
  };
}
export type Addons = ReturnType<typeof createAddons>;
