import { Downloads } from "../components/Downloads";
import {
  appInfo,
  createMotion,
  Image,
  reduceMotion,
  resource,
  signal,
  Text,
  View,
} from "nsh";
import { t } from "nsh/i18n";
import type { AnserApi } from "../api";
import logo from "../assets/logo.png";
import type { Addon } from "../addons/api";
import { catalog } from "../addons/registry";
import type { Addons } from "../addons/manager";
import { Action, Choice, confirm, Hint, Panel, Problem, Toggle } from "../components/Controls";
import type { Preferences } from "../preferences";
import { isAvailable as desktop } from "nsh/desktop";
import { platform } from "nsh";

export function AboutContent(props: { api?: AnserApi; preferences: Preferences }) {
  const server = resource(
    () => props.api,
    (api, { signal }) => api.info(signal),
  );
  const motion = createMotion({
    enter: reduceMotion()
      ? undefined
      : {
          keyframes: {
            opacity: [0.65, 1],
            translateY: [5, 0],
            scale: [0.95, 1],
          },
          duration: 260,
          easing: [0.23, 1, 0.32, 1],
        },
  });
  const updates = props.preferences.updates;
  const clientVersion = updates.host.version ?? appInfo().version;
  const business = updates.running ?? updates.host;
  const addons = props.preferences.addons;

  return (
    <View class="w-full max-w-md gap-5 self-center">
      <View class="items-center gap-4 py-4">
        <Image
          src={logo}
          fadeDuration={0}
          accessibilityElementsHidden
          class="size-20"
          style={motion.style}
        />
        <Text class="text-2xl font-semibold text-foreground">
          {t("workspace.anser")}
        </Text>
      </View>
      <Panel>
        <Text role="header" class="text-base font-semibold text-foreground">{t("about.app_version")}</Text>
        <Version label={t("about.host_version")} value={updates.host.build ? `${clientVersion} · ${updates.host.build}` : clientVersion ?? t("about.unavailable")} />
        <Version label={t("about.business_version")} value={business.build ? `${business.version} · ${business.build}` : clientVersion ?? t("about.unavailable")} />
        <Version label={t("about.runtime_version")} value={updates.host.nshVersion} />
        <If when={props.api}>
          <View class="border-t border-border pt-3">
            <Version
              label={t("about.server_version")}
              value={
                server()?.version ||
                t(server.loading() ? "controls.loading" : "about.unavailable")
              }
            />
          </View>
        </If>
        <If when={platform.os !== "web"}>
          <If when={updates.supported}>
            <If when={updates.recovered()}>{build => <Hint>{t("update.recovered", { build: build() })}</Hint>}</If>
            <Choice label={t("update.channel")} value={props.preferences.channel()}
              disabled={updates.phase() !== "idle"} onChange={props.preferences.changeChannel}
              items={[{ value: "stable", title: t("update.stable") }, { value: "beta", title: t("update.beta") }]} />
            <Hint>{t("update.channel_hint")}</Hint>
          </If>
          <Action label={t(updates.phase() === "ready" ? "update.ready" : "about.check")} onPress={() => void updates.check()} />
          <If when={desktop}><Toggle label={t("update.auto")} checked={!!props.preferences.settings().autoUpdate} onChange={props.preferences.automatic} /></If>
        </If>
        <Downloads />
      </Panel>
      <If when={updates.supported}><ExtensionPanel addons={addons} /></If>
    </View>
  );
}

function Version(props: { label: string; value: string }) {
  return (
    <View class="flex-row flex-wrap items-center justify-between gap-x-4 gap-y-1">
      <Text class="text-sm font-semibold text-foreground">{props.label}</Text>
      <Text class="text-sm text-muted-foreground">{props.value}</Text>
    </View>
  );
}

function ExtensionPanel(props: { addons: Addons }) {
  const addons = props.addons;
  const selected = signal<Addon>("statistics");
  const info = () => addons.installed(selected());
  const status = () => addons.status(selected());
  const title = (key: Addon) => t(`addons.${key}` as const);
  const remove = async () => {
    const name = selected();
    if (await confirm(title(name), t(name === "statistics" ? "addons.confirm" : "addons.restore_hint"), t("addons.remove"))) {
      addons.remove(name);
    }
  };
  return <Panel>
    <Text role="header" class="text-base font-semibold text-foreground">{t("addons.title")}</Text>
    <Choice label={t("addons.choose")} value={selected()} disabled={addons.busy()}
      items={catalog.map(value => ({ value, title: title(value) }))}
      onChange={key => { const next = catalog.find(item => item === key); if (next) selected.set(next); }} />
    <Version label={t("addons.version")} value={info() ? `${info()!.version} · ${info()!.build}`
      : t(selected() === "statistics" ? "addons.absent" : "addons.bundled")} />
    <Hint>{t(selected() === "statistics" ? "addons.description" : "addons.fallback")}</Hint>
    <If when={info() && !addons.active(selected()) && !addons.busy()}><Hint>{t("addons.inactive")}</Hint></If>
    <Problem message={status() === "failed" ? t("addons.failed") : ""} />
    <If when={status() === "unavailable"}><Hint>{t("addons.unavailable")}</Hint></If>
    <If when={status() === "current"}><Hint>{t("addons.current")}</Hint></If>
    <Action label={t(addons.busy() ? "addons.working" : info() ? "addons.check" : "addons.install")}
      disabled={addons.busy()} onPress={() => addons.install(selected())} />
    <If when={info()}>
      <Action kind="quiet" label={t("addons.remove")} disabled={addons.busy()} onPress={() => void remove()} />
    </If>
  </Panel>;
}
