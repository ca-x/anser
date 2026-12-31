import { cleanup, effect, locale, openUrl, platform, reduceMotion, Scroll, signal, Text, untracked, View, windowSize } from "nsh";
import { Dialog } from "nsh/base";
import { isAvailable as desktop } from "nsh/desktop";
import { t } from "nsh/i18n";
import { checkForUpdate, downloadUpdate, installAndRestart, installOnQuit, type AppUpdate } from "nsh/updater";
import { Action, Hint } from "./Controls";
import type { Preferences } from "../preferences";

type Phase = "idle" | "checking" | "current" | "available" | "downloading" | "ready" | "installing" | "scheduled" | "failed" | "permission";

// A download uses the last native check's result. Keep a single owner across
// navigation and sign-ins so a manual check cannot replace a pending download.
export function createUpdates() {
  const phase = signal<Phase>("idle");
  const update = signal<AppUpdate>();
  const progress = signal("");
  const visible = signal(false);
  let abort: AbortController | undefined;
  let live = true;
  cleanup(() => { live = false; abort?.abort(); });

  async function check(quiet = false, skipped?: string, automatic = false) {
    if (phase() !== "idle") {
      if (!quiet) visible.set(true);
      return;
    }
    phase.set("checking");
    visible.set(!quiet);
    try {
      const result = await checkForUpdate({ locale: locale() });
      if (!live) return;
      if (!result || (!visible() && result.version === skipped)) {
        phase.set(visible() ? "current" : "idle");
        return;
      }
      update.set(result);
      phase.set("available");
      if (!visible() && automatic && result.canInstall && desktop) await download(true);
      else visible.set(true);
    } catch { phase.set(visible() ? "failed" : "idle"); }
  }

  async function download(background = false) {
    const item = update();
    if (!item || phase() !== "available") return;
    const controller = new AbortController();
    abort = controller;
    progress.set("");
    phase.set("downloading");
    try {
      if (!item.canInstall) {
        await openUrl(item.url);
        reset();
        return;
      }
      await downloadUpdate(({ received, total }) => {
        if (live && total && abort === controller) progress.set(`${Math.min(100, Math.floor(received * 100 / total))}%`);
      }, { signal: controller.signal });
      if (!live || controller.signal.aborted) return reset();
      phase.set("ready");
      if (background) await install(true);
    } catch {
      if (controller.signal.aborted || !visible()) reset();
      else phase.set("failed");
    } finally { abort = undefined; }
  }

  async function install(onQuit: boolean) {
    if (phase() !== "ready" && phase() !== "permission") return;
    phase.set("installing");
    try {
      if (onQuit) {
        await installOnQuit();
        phase.set("scheduled");
      } else {
        await installAndRestart();
        reset();
      }
    } catch (error) {
      if (!visible()) reset();
      else phase.set((error as {code?:string})?.code === "ERR_NSH_UPDATE_PERMISSION_REQUIRED" ? "permission" : "failed");
    }
  }
  function reset() {
    visible.set(false);
    update.set(undefined);
    phase.set("idle");
  }
  function close() {
    if (phase() === "downloading") abort?.abort();
    else if (phase() === "scheduled") visible.set(false);
    else if (phase() !== "checking" && phase() !== "installing") reset();
  }
  return { phase, update, visible, progress, check, download, install, close };
}

export function UpdateDialog(props: { preferences: Preferences }) {
  const prefs = props.preferences;
  const u = prefs.updates;
  let started = false;
  effect(() => {
    if (started || !desktop || platform.os === "web" || !prefs.ready()) return;
    started = true;
    untracked(() => void u.check(true, prefs.settings().skippedVersion, prefs.settings().autoUpdate));
  });
  const busy = () => u.phase() === "installing" || u.phase() === "checking";
  const title = () => t(`update.${u.phase()}` as const);
  const notes = () => {
    const text = u.update()?.notes?.trim() ?? "";
    // Older releases ship a Chinese paragraph followed by an English one.
    const parts = text.split(/\r?\n\s*\r?\n/);
    return parts.length === 2 && /[\u4e00-\u9fff]/.test(parts[0]) && /^Anser /.test(parts[1])
      ? parts[locale().toLowerCase().startsWith("zh") ? 0 : 1] : text;
  };
  return <If when={u.visible()}>
    <Dialog accessibilityLabel={title()} presentation="formSheet" animation={reduceMotion() ? "none" : "fade"}
      backdropClass="bg-foreground/30" class="m-auto w-11/12 max-w-md rounded-(--radius) border border-border bg-popover"
      closeOnEscape={!busy()} onOpenChange={event => { if (!event.open) u.close(); }}>
      <Scroll style={{ maxHeight: Math.floor(windowSize().height * 0.8) }}>
        <View class="gap-3 p-5">
          <Text role="header" class="text-xl font-semibold text-foreground">{title()}</Text>
          <If when={u.phase() === "available"}>
            <Text class="text-base font-semibold text-foreground">{u.update()?.version}</Text>
            <If when={!!notes()}><Hint>{notes()}</Hint></If>
            <Action kind="primary" label={t(u.update()?.canInstall ? "update.download" : "update.open")} onPress={() => void u.download()} />
            <Action kind="quiet" label={t("update.skip")} onPress={() => { prefs.skipVersion(u.update()?.version); u.close(); }} />
          </If>
          <If when={u.phase() === "downloading"}><Hint>{u.progress()}</Hint></If>
          <If when={u.phase() === "ready" || u.phase() === "permission"}>
            <Action kind="primary" label={t(desktop ? "update.restart" : "update.install")} onPress={() => void u.install(false)} />
            <If when={desktop}><Action label={t("update.quit")} onPress={() => void u.install(true)} /></If>
          </If>
          <If when={u.phase() === "failed"}><Action label={t("about.check")} onPress={() => { u.close(); void u.check(); }} /></If>
          <If when={!busy()}><Action kind="quiet" label={t(u.phase() === "downloading" ? "common.cancel" : u.phase() === "available" ? "update.later" : "downloads.close")} onPress={u.close} /></If>
        </View>
      </Scroll>
    </Dialog>
  </If>;
}
