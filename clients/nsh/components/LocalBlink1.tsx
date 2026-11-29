import { Blink1Light } from "anser-native";
import { signal, View } from "nsh";
import { t } from "nsh/i18n";
import type { Blink1Notifications } from "../blink1";
import { messageFor } from "../api";
import { Action, Hint, Problem, Section, Toggle } from "./Controls";
import { channelConfigDraft } from "./ChannelConfig";
import { Blink1Fields } from "./Blink1Fields";

export function LocalBlink1(props: { light: Blink1Notifications }) {
  const light = props.light;
  const saved = light.settings();
  const enabled = signal(saved?.enabled === true);
  const plugin = { id: "blink1", config_schema: JSON.parse(Blink1Light.schema()) };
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
    <Blink1Fields draft={draft} scan={() => Blink1Light.devices()} refreshLabel={t("blink1.refresh_local")} />
    <View class="flex-row flex-wrap gap-2">
      <Action label={t("blink1.save")} kind="primary" onPress={() => void apply("save")} />
      <Action label={t("blink1.test")} disabled={light.busy()} onPress={() => void apply("test")} />
    </View>
    <Problem message={problem() || light.problem()} />
    <If when={feedback() && light.persisted()}><Hint>{feedback()}</Hint></If>
    <If when={!light.persisted()}><Hint>{t("preferences.session_only")}</Hint></If>
  </Section>;
}
