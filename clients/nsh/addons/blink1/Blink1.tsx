import type { AnserExtensions, UI } from "../api";
import { signal, View } from "nsh";
import { t } from "nsh/i18n";
import type { ChannelConfig, channelConfigDraft } from "../../components/ChannelConfig";
import type { operation } from "../../state";

type BlinkUI = UI & { ChannelConfig: typeof ChannelConfig; operation: typeof operation };
type Draft = ReturnType<typeof channelConfigDraft>;

export function Blink1Fields(props: {
  ui: BlinkUI;
  draft: Draft;
  scan: () => Promise<string[]>;
}) {
  const { Action, Problem, ChannelConfig, operation } = props.ui;
  const devices = signal<string[]>();
  const discovery = operation();
  const refresh = () => discovery.run(async () => {
    const serials = await props.scan();
    if (discovery.live()) devices.set(serials);
  });
  void refresh();
  return <View class="gap-2">
    <Action kind="quiet" class="self-start" label={discovery.busy() ? t("blink1.scanning") : t("blink1.refresh_server")}
      disabled={discovery.busy()} onPress={refresh} />
    <Problem message={discovery.problem()} />
    <ChannelConfig draft={props.draft} guided choices={{ serial: {
      items: devices()?.map((serial) => ({ label: serial, value: serial })),
      loading: discovery.busy(), failed: !!discovery.problem(),
    } }} />
  </View>;
}

export default function activate(api: AnserExtensions) {
  return api.register("blink1", { Blink1Fields });
}
