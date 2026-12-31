import { Application, isAvailable as desktopAvailable } from "nsh/desktop";
import { resource, signal, platform, View } from "nsh";
import { t } from "nsh/i18n";
import type { SystemNotifications } from "../inbox";
import type { Preferences } from "../preferences";
import { LocalBlink1 } from "./LocalBlink1";
import { Action, Choice, Hint, Panel, Problem, Toggle } from "./Controls";
import type { SpeechPlayback } from "./Speech";

function LaunchAtLogin() {
  const enabled = resource(true, () => Application.launchAtLogin());
  const saving = signal(false);
  const failed = signal(false);
  async function change(value: boolean) {
    saving.set(true);
    try {
      await Application.setLaunchAtLogin(value);
      failed.set(await Application.launchAtLogin() !== value);
    } catch { failed.set(true); }
    finally { enabled.refetch(); saving.set(false); }
  }
  return <View class="gap-2">
    <Toggle label={t("preferences.start")} checked={enabled() ?? false} disabled={saving() || enabled.loading() || enabled() == null} onChange={change} />
    <If when={enabled.error() || failed()}><Hint>{t("preferences.start_error")}</Hint></If>
  </View>;
}

export function PreferenceControls(props: { preferences: Preferences }) {
  const current = props.preferences;
  return (
    <Panel>
      <Choice
        label={t("preferences.language")}
        value={current.settings().language}
        items={[
          { value: "system", title: t("preferences.follow_system") },
          { value: "zh-CN", title: t("preferences.simplified_chinese") },
          { value: "en", title: t("preferences.english") },
        ]}
        onChange={current.changeLanguage}
      />
      <Choice
        label={t("preferences.appearance")}
        value={current.settings().appearance}
        items={[
          { value: "system", title: t("preferences.follow_system") },
          { value: "light", title: t("preferences.light") },
          { value: "dark", title: t("preferences.dark") },
          ...(current.omarchyAvailable
            ? [{ value: "omarchy", title: t("preferences.omarchy") }]
            : []),
        ]}
        onChange={current.changeAppearance}
      />
      <If when={desktopAvailable && platform.os !== "web"}>
        <LaunchAtLogin />
        <Choice
          label={t("preferences.close_behavior")}
          value={current.settings().closeBehavior ?? "quit"}
          items={[
            { value: "quit", title: t("preferences.quit") },
            { value: "tray", title: t("preferences.minimize_to_tray") },
          ]}
          onChange={current.changeCloseBehavior}
        />
      </If>
      <If when={!current.saved()}>
        <Hint>{t("preferences.session_only")}</Hint>
      </If>
    </Panel>
  );
}

export function NotificationControls(props: {
  preferences: Preferences;
  origin: string;
  notifications: SystemNotifications;
  speech: SpeechPlayback;
}) {
  const system = props.notifications;
  return (
    <>
    <Panel>
      <View class="gap-1">
        <Toggle
          label={t("inbox.show_system_notifications_for_this_session")}
          checked={system.enabled()}
          onChange={system.changeNative}
          disabled={system.checkingPermission()}
        />
        <Toggle label={t("inbox.mute_server")} checked={props.preferences.muted(props.origin)}
          onChange={(quiet) => {
            props.preferences.mute(props.origin, quiet);
            if (quiet) props.speech.forget(props.origin);
          }} />
        <Hint>{props.origin}</Hint>
        <Toggle
          label={t("speech.autoplay")}
          checked={props.speech.auto()}
          onChange={props.speech.changeAuto}
        />
      </View>
      <Hint>{t("inbox.messages_arrive_while_the_app_is")}</Hint>
      <If when={system.enabled()}>
        <Toggle label={t("inbox.show_preview")} checked={system.preview()} onChange={system.changePreview} />
        <Action
          label={t("inbox.test_system_notification")}
          class="self-start"
          disabled={system.testingNative() || system.checkingPermission()}
          onPress={() => void system.testNative()}
        />
      </If>
      <If when={system.testAccepted()}>
        <Hint>{t("inbox.system_notification_test_accepted")}</Hint>
      </If>
      <Problem message={system.nativeMessage()} />
    </Panel>
    <If when={system.light.supported}><LocalBlink1 light={system.light} /></If>
    </>
  );
}
