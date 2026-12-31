import {
  batch,
  cleanup,
  platform,
  setColorScheme,
  setTheme,
  signal,
  Storage,
} from "nsh";
import { setLocale } from "nsh/i18n";
import type { JsonObject } from "./contracts";
import type { UpdateChannel } from "./delivery";
import { createAddons } from "./addons/manager";
import { createUpdates } from "./components/Updates";
import { SystemTheme } from "anser-native";

const storageKey = "anser.preferences";

type Language = "system" | "en" | "zh-CN";
type Appearance = "system" | "light" | "dark" | "omarchy";
type Settings = {
  language: Language;
  appearance: Appearance;
  autoUpdate?: boolean;
  channel?: UpdateChannel;
  skippedVersion?: string;
  sidebarCollapsed?: boolean;
  closeBehavior?: "tray";
  systemNotifications?: boolean;
  notificationPreview?: boolean;
  muted?: string[];
  speechAutoplay?: false;
  blink1?: { enabled: boolean; config: JsonObject };
};

function resolveAppearance(value: unknown, omarchyAvailable: boolean): Appearance {
  if (value === "light" || value === "dark") return value;
  if (value === "omarchy" && omarchyAvailable) return value;
  return "system";
}

function parseSettings(raw: string | null, omarchyAvailable: boolean): Settings | undefined {
  if (!raw) return undefined;
  try {
    const value: unknown = JSON.parse(raw);
    if (typeof value !== "object" || value === null) return undefined;
    const { language, appearance, autoUpdate, channel, skippedVersion, sidebarCollapsed, closeBehavior, systemNotifications, notificationPreview, muted, speechAutoplay, blink1 } = value as Partial<Settings>;
    return {
      language: language === "en" || language === "zh-CN" ? language : "system",
      appearance: resolveAppearance(appearance, omarchyAvailable),
      ...(channel === "beta" ? { channel } : {}),
      ...(autoUpdate === true ? { autoUpdate: true } : {}),
      ...(typeof skippedVersion === "string" ? { skippedVersion } : {}),
      ...(sidebarCollapsed === true ? { sidebarCollapsed: true } : {}),
      ...(closeBehavior === "tray" ? { closeBehavior } : {}),
      ...(notificationPreview === true ? { notificationPreview } : {}),
      ...(systemNotifications === true ? { systemNotifications } : {}),
      ...(blink1 && typeof blink1.enabled === "boolean" && blink1.config &&
        typeof blink1.config === "object" && !Array.isArray(blink1.config)
        ? { blink1: { enabled: blink1.enabled, config: blink1.config } } : {}),
      ...(Array.isArray(muted) ? { muted: muted.filter(origin => typeof origin === "string") } : {}),
      ...(speechAutoplay === false ? { speechAutoplay } : {}),
    };
  } catch {
    return undefined;
  }
}

export function createPreferences() {
  const omarchyAvailable = platform.os === "linux" && SystemTheme.omarchyAvailable();
  const settings = signal<Settings>({
    language: "system",
    appearance: "system",
  });
  const ready = signal(false);
  const saved = signal(true);
  let live = true;
  let pending = Promise.resolve();
  let revision = 0;
  let appliedAppearance: Appearance | undefined;
  cleanup(() => {
    live = false;
    if (appliedAppearance === "omarchy") SystemTheme.stopFollowingOmarchy();
  });

  function apply(next: Settings) {
    batch(() => {
      settings.set(next);
      setLocale(next.language === "system" ? null : next.language);
      if (next.appearance === appliedAppearance) return;

      if (appliedAppearance === "omarchy") {
        SystemTheme.stopFollowingOmarchy();
        setTheme(null);
      }
      appliedAppearance = next.appearance;
      if (next.appearance === "omarchy") SystemTheme.followOmarchy();
      else setColorScheme(next.appearance);
    });
  }

  void Storage.getItem(storageKey)
    .then((raw) => {
      const initial = parseSettings(raw, omarchyAvailable);
      if (initial && live && revision === 0) apply(initial);
    })
    .catch(() => undefined)
    .finally(() => {
      if (!live) return;
      if (appliedAppearance === undefined) apply(settings());
      ready.set(true);
    });

  function update(next: Settings) {
    const target = ++revision;
    apply(next);
    pending = Storage.setItem(storageKey, JSON.stringify(next)).then(
      () => {
        if (live && revision === target) saved.set(true);
      },
      () => {
        if (live && revision === target) saved.set(false);
      },
    );
  }

  const channel = () => settings().channel ?? "stable";
  const updates = createUpdates(channel);
  return {
    settings,
    ready,
    saved,
    omarchyAvailable,
    updates, channel,
    addons: createAddons(updates.supported ? updates.host : undefined),
    changeChannel(value: string | null) {
      if (updates.phase() !== "idle" || !updates.supported || (value !== "stable" && value !== "beta") || channel() === value) return;
      update({ ...settings(), channel: value, skippedVersion: undefined });
    },
    automatic(enabled: boolean) { update({ ...settings(), autoUpdate: enabled || undefined }); },
    skipVersion(version?: string) { update({ ...settings(), skippedVersion: version }); },
    muted: (origin: string) => settings().muted?.includes(origin) ?? false,
    mute(origin: string, quiet: boolean) {
      const muted = (settings().muted ?? []).filter(value => value !== origin);
      if (quiet) muted.push(origin);
      update({ ...settings(), muted });
    },
    changeLanguage(language: string | null) {
      update({
        ...settings(),
        language:
          language === "en" || language === "zh-CN" ? language : "system",
      });
    },
    changeAppearance(appearance: string | null) {
      update({
        ...settings(),
        appearance: resolveAppearance(appearance, omarchyAvailable),
      });
    },
    toggleSidebar() {
      const { sidebarCollapsed, ...rest } = settings();
      update(sidebarCollapsed ? rest : { ...rest, sidebarCollapsed: true });
    },
    changeCloseBehavior(value: string | null) {
      update({ ...settings(), closeBehavior: value === "tray" ? "tray" : undefined });
    },
    changeNotificationPreview(enabled: boolean) {
      update({ ...settings(), notificationPreview: enabled || undefined });
    },
    changeSystemNotifications(enabled: boolean) {
      update({ ...settings(), systemNotifications: enabled || undefined });
    },
    changeBlink1(enabled: boolean, config: JsonObject) {
      update({ ...settings(), blink1: { enabled, config } });
    },
    changeSpeechAutoplay(enabled: boolean) {
      update({ ...settings(), speechAutoplay: enabled ? undefined : false });
    },
    flush: () => pending,
  };
}

export type Preferences = ReturnType<typeof createPreferences>;
