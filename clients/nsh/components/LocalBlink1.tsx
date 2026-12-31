import { Blink1Light } from "anser-native";
import { resource, signal, View } from "nsh";
import { t } from "nsh/i18n";
import { ColorSwatch } from "nsh/base";
import type { Blink1Notifications } from "../blink1";
import { messageFor } from "../api";
import { Action, Hint, Problem, Section, Toggle } from "./Controls";
import { ChannelConfig, channelConfigDraft } from "./ChannelConfig";

export function LocalBlink1(props: { light: Blink1Notifications }) {
  const light = props.light;
  // Local USB discovery and settings stay in the client, even with server extensions installed.
  const devices = resource(true, () => light.devices());
  const saved = light.settings();
  const enabled = signal(saved?.enabled === true);
  const plugin = { id: "blink1", config_schema: JSON.parse(Blink1Light.schema()) };
  const colors: string[] = plugin.config_schema.properties.color.examples ?? [];
  const draft = channelConfigDraft(() => plugin);
  draft.values.set(Object.fromEntries(Object.entries(saved?.config ?? {}).map(([key, value]) => [key, String(value)])));
  const problem = signal("");
  const feedback = signal("");
  async function apply(operation: "save" | "test") {
    problem.set("");
    feedback.set("");
    try {
      const config = draft.value();
      if (operation === "save") {
        light.save(enabled(), config);
        feedback.set(t("blink1.saved"));
      } else if (await light.play(config)) {
        feedback.set(t("blink1.test_done"));
      }
    } catch (error) {
      problem.set(messageFor(error));
    }
  }

  return <Section title={t("blink1.local_light")}>
    <Toggle label={t("blink1.on_new_message")} checked={enabled()} onChange={enabled.set} />
    <Action kind="quiet" class="self-start" label={t(devices.loading() ? "blink1.scanning" : "blink1.refresh_local")}
      disabled={devices.loading()} onPress={() => devices.refetch()} />
    <Problem message={devices.error() ? messageFor(devices.error()) : ""} />
    <If when={draft.values().effect !== "off"}>
      <View class="flex-row flex-wrap gap-2">
        <Each of={colors} key={color => color}>
          {color => <ColorSwatch color={color()} accessibilityLabel={color()}
            class="size-8 rounded-(--radius) border border-input focus-visible:ring-2 focus-visible:ring-ring"
            onPress={() => draft.values.update(values => ({ ...values, color: color() }))} />}
        </Each>
      </View>
    </If>
    <ChannelConfig draft={draft} guided builtInOnly choices={{ serial: {
      items: devices()?.map(serial => ({ label: serial, value: serial })),
      loading: devices.loading(), failed: !!devices.error(),
    } }} />
    <View class="flex-row flex-wrap gap-2">
      <Action label={t("blink1.save")} kind="primary" onPress={() => void apply("save")} />
      <Action label={t("blink1.test")} disabled={light.busy()} onPress={() => void apply("test")} />
    </View>
    <Problem message={problem() || light.problem()} />
    <If when={feedback() && light.persisted()}><Hint>{feedback()}</Hint></If>
    <If when={!light.persisted()}><Hint>{t("preferences.session_only")}</Hint></If>
  </Section>;
}
