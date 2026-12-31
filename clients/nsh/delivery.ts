import type { Addon } from "./addons/api";
import type { PackageUpdate, ShellInfo } from "nsh/updater";

export type UpdateChannel = "stable" | "beta";

// The paired server and its plugins never choose a code source. Each native
// build has its own feeds, including the first (bundled) release.
export function feed(host: ShellInfo, name: UpdateChannel | Addon) {
  if (!host.packages || !host.build || !Number.isSafeInteger(host.build) || host.build < 1 || !host.version) return;
  const repository = name === "stable" || name === "beta" ? "anser" : "anser-plugins";
  return `https://raw.githubusercontent.com/ca-x/${repository}/nsh-updates/host-${host.build}/${name}/latest.json`;
}

export async function findPackage(
  host: ShellInfo, channel: UpdateChannel,
  check: (url: string) => Promise<PackageUpdate | null>,
) {
  const url = feed(host, channel);
  if (!url) return null;
  const item = await check(url);
  // NSH verifies the signed manifest, runtime, native modules and build floor.
  // Additionally, never cross an Anser host release via a code-only package.
  if (item && (item.version !== host.version || !Number.isSafeInteger(item.build) || item.build <= host.build!)) {
    throw new Error("Incompatible Anser package");
  }
  return item;
}
