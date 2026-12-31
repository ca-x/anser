import { cleanup, effect, locale, openUrl, platform, reduceMotion, Scroll, signal, Storage, Text, untracked, View, windowSize } from "nsh";
import { Dialog } from "nsh/base";
import { isAvailable as desktop } from "nsh/desktop";
import { t } from "nsh/i18n";
import {
  checkForPackage, checkForUpdate, downloadPackage, downloadUpdate, installAndRestart, installOnQuit,
  restartToPackage, runningPackage, shellInfo, type AppUpdate, type PackageUpdate, type UpdateProgress,
} from "nsh/updater";
import { feed, findPackage, type UpdateChannel } from "../delivery";
import { Action, Hint } from "./Controls";
import type { Preferences } from "../preferences";

type Phase = "idle" | "checking" | "current" | "available" | "downloading" | "ready" | "installing" | "scheduled" | "failed" | "permission";

// A download uses the last native check's result. Keep a single owner across
// navigation and sign-ins so a manual check cannot replace a pending download.
export function createUpdates(channel: () => UpdateChannel) {
  const host = shellInfo();
  const running = runningPackage();
  const supported = platform.os !== "web" && !!feed(host, "stable");
  const recovered = signal<number>();
  const stagedKey = "anser.stagedBuild";
  const phase = signal<Phase>("idle");
  const update = signal<(AppUpdate & { kind: "host" }) | (PackageUpdate & { kind: "package" })>();
  const isPackage = () => update()?.kind === "package";
  const canInstall = () => {
    const item = update();
    return item?.kind === "package" || item?.canInstall;
  };
  const skipKey = () => {
    const item = update();
    return item?.kind === "package" ? `${channel()}:${item.build}` : item?.version;
  };
  const progress = signal("");
  const visible = signal(false);
  let abort: AbortController | undefined;
  let live = true;
  cleanup(() => { live = false; abort?.abort(); });

  // NSH owns the trial and restores the last healthy build. Keep a breadcrumb
  // across that trial so a failed build isn't silently downloaded on every boot.
  const restored = supported ? Storage.getItem(stagedKey).then(raw => {
    if (!live || !raw) return;
    const last = JSON.parse(raw);
    if (last?.host === host.build && Number.isSafeInteger(last.build) && last.build > (running?.build ?? host.build!)) {
      recovered.set(last.build);
    }
  }).catch(() => undefined) : Promise.resolve();

  async function check(quiet = false, skipped?: string, automatic = false) {
    if (phase() !== "idle") {
      if (!quiet) visible.set(true);
      return;
    }
    phase.set("checking");
    visible.set(!quiet);
    try {
      // A new shell takes precedence. A runtime-incompatible OTA is never
      // retried via an unsigned source or sideloaded by the application.
      const full = await checkForUpdate({ locale: locale() });
      if (!live) return;
      const pkg = !full && supported
        ? await findPackage(host, channel(), url => checkForPackage({ url, locale: locale() }))
        : null;
      if (pkg) await restored;
      if (!live) return;
      if (pkg && !visible() && pkg.build === recovered()) {
        phase.set("idle");
        return;
      }
      if (full) update.set({ ...full, kind: "host" });
      else if (pkg) update.set({ ...pkg, kind: "package" });
      if (!update() || (!visible() && skipKey() === skipped)) {
        update.set(undefined);
        phase.set(visible() ? "current" : "idle");
        return;
      }
      phase.set("available");
      if (!visible() && automatic && canInstall() && desktop) await download(true);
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
      if (item.kind === "host" && !item.canInstall) {
        await openUrl(item.url);
        reset();
        return;
      }
      const report = ({ received, total }: UpdateProgress) => {
        if (live && total && abort === controller) progress.set(`${Math.min(100, Math.floor(received * 100 / total))}%`);
      };
      if (item.kind === "package") {
        await downloadPackage(report);
        await Storage.setItem(stagedKey, JSON.stringify({ host: host.build, build: item.build })).catch(() => undefined);
      } else await downloadUpdate(report, { signal: controller.signal });
      if (!live || controller.signal.aborted) return reset();
      phase.set("ready");
      if (background && item.kind === "host") await install(true);
    } catch {
      if (controller.signal.aborted || !visible()) reset();
      else phase.set("failed");
    } finally { abort = undefined; }
  }

  async function install(onQuit: boolean) {
    if (phase() !== "ready" && phase() !== "permission") return;
    phase.set("installing");
    try {
      if (isPackage()) {
        await restartToPackage();
      } else if (onQuit) {
        await installOnQuit();
        phase.set("scheduled");
      } else {
        await installAndRestart();
        reset();
      }
    } catch (error) {
      if (isPackage()) phase.set("scheduled"); // next cold start if restart is unavailable
      else if (!visible()) reset();
      else phase.set((error as {code?:string})?.code === "ERR_NSH_UPDATE_PERMISSION_REQUIRED" ? "permission" : "failed");
    }
  }
  function reset() {
    visible.set(false);
    update.set(undefined);
    phase.set("idle");
  }
  function close() {
    if (phase() === "downloading") {
      if (isPackage()) visible.set(false); // NSH package transfers are resumable, not cancellable
      else abort?.abort();
    } else if (phase() === "scheduled" || (phase() === "ready" && isPackage())) visible.set(false);
    else if (phase() !== "checking" && phase() !== "installing") reset();
  }
  return { phase, update, visible, progress, check, download, install, close, host, running, recovered, supported, isPackage, canInstall, skipKey };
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
  const title = () => u.isPackage() && u.phase() === "scheduled" ? t("update.cold_start") : t(`update.${u.phase()}` as const);
  const description = () => {
    const item = u.update();
    return item?.kind === "package" ? t("update.package", { build: item.build }) : t("update.host");
  };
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
          <If when={u.update()}><Hint>{description()}</Hint></If>
          <If when={u.phase() === "available"}>
            <Text class="text-base font-semibold text-foreground">{u.update()?.version}</Text>
            <If when={!!notes()}><Hint>{notes()}</Hint></If>
            <Action kind="primary" label={t(u.canInstall() ? "update.download" : "update.open")} onPress={() => void u.download()} />
            <Action kind="quiet" label={t("update.skip")} onPress={() => { prefs.skipVersion(u.skipKey()); u.close(); }} />
          </If>
          <If when={u.phase() === "downloading"}><Hint>{u.progress()}</Hint></If>
          <If when={u.phase() === "ready" || u.phase() === "permission"}>
            <If when={u.isPackage()}><Hint>{t("update.restart_hint")}</Hint></If>
            <Action kind="primary" label={t(u.isPackage() ? "update.restart_now" : desktop ? "update.restart" : "update.install")} onPress={() => void u.install(false)} />
            <If when={desktop && !u.isPackage()}><Action label={t("update.quit")} onPress={() => void u.install(true)} /></If>
          </If>
          <If when={u.phase() === "failed"}>
            <Hint>{t("update.failure_hint")}</Hint>
            <Action label={t("about.check")} onPress={() => { u.close(); void u.check(); }} /></If>
          <If when={!busy()}><Action kind="quiet" label={t(u.phase() === "downloading" && !u.isPackage() ? "common.cancel" : u.phase() === "available" ? "update.later" : "downloads.close")} onPress={u.close} /></If>
        </View>
      </Scroll>
    </Dialog>
  </If>;
}
