import { signal, View } from "nsh";
import { t } from "nsh/i18n";
import { operation } from "../state";
import { Action, Problem } from "./Controls";
import { ChannelConfig, type channelConfigDraft } from "./ChannelConfig";

export function Blink1Fields(props: {
  draft: ReturnType<typeof channelConfigDraft>;
  scan: () => Promise<string[]>;
  refreshLabel: string;
}) {
  const devices = signal<string[]>();
  const discovery = operation();
  const refresh = () => discovery.run(async () => {
    const serials = await props.scan();
    if (discovery.live()) devices.set(serials);
  });
  void refresh();
  return <View class="gap-2">
    <Action kind="quiet" class="self-start" label={discovery.busy() ? t("blink1.scanning") : props.refreshLabel}
      disabled={discovery.busy()} onPress={refresh} />
    <Problem message={discovery.problem()} />
    <ChannelConfig draft={props.draft} guided choices={{ serial: {
      items: devices()?.map((serial) => ({ label: serial, value: serial })),
      loading: discovery.busy(), failed: !!discovery.problem(),
    } }} />
  </View>;
}
