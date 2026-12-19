import { Blink1Light } from "anser-native";
import { cleanup, platform, signal } from "nsh";
import { t } from "nsh/i18n";
import { ApiError } from "./api";
import type { JsonObject } from "./contracts";
import type { Preferences } from "./preferences";

function lightError(error: unknown) {
  const message = String(error);
  const codes = ["blink1_device_unavailable", "blink1_device_busy", "blink1_device_disconnected", "blink1_worker"] as const;
  for (const code of codes) {
    if (message.includes(code)) return t(`blink1.${code}`);
  }
  const detail = message.split("blink1_invalid_config: ")[1]?.split("\n")[0];
  return detail || t("blink1.invalid_config");
}

export function blink1Notifications(preferences: Preferences) {
  const supported = ["linux", "macos", "windows"].includes(platform.os) && Blink1Light.supported();
  const busy = signal(false);
  const problem = signal("");
  const settings = () => preferences.settings().blink1;
  let pending = false;
  let live = true;
  cleanup(() => { live = false; pending = false; });

  async function play(config: JsonObject): Promise<boolean> {
    if (!live || !supported || busy()) return false;
    busy.set(true);
    problem.set("");
    try {
      await Blink1Light.play(JSON.stringify(config));
      return true;
    } catch (error) {
      if (live) problem.set(lightError(error));
      return false;
    } finally {
      if (live) {
        busy.set(false);
        if (pending) {
          pending = false;
          received();
        }
      }
    }
  }

  function received() {
    const saved = settings();
    if (!live || !supported || !preferences.ready() || !saved?.enabled) return;
    if (busy()) pending = true;
    else void play(saved.config);
  }

  return {
    supported, settings, busy, problem, received, play,
    async devices() {
      try {
        return await Blink1Light.devices();
      } catch (error) {
        throw new ApiError("blink1_discovery", lightError(error));
      }
    },
    save(enabled: boolean, config: JsonObject) {
      const error = Blink1Light.validationError(JSON.stringify(config));
      if (error) throw new ApiError("blink1_invalid_config", lightError(error));
      preferences.changeBlink1(enabled, config);
      if (!enabled) pending = false;
      problem.set("");
    },
    persisted: preferences.saved,
  };
}

export type Blink1Notifications = ReturnType<typeof blink1Notifications>;
