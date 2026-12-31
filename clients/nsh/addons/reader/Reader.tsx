import type { AnserExtensions, UI } from "../api";
import { computed, signal, Text, View } from "nsh";
import { TextView } from "nsh/base";
import { t } from "nsh/i18n";
import type { Format } from "../../contracts";

export function MessageBody(props: { ui: UI; body: string; format: Format }) {
  const { Action } = props.ui;
  const expanded = signal(false);
  const formatted = computed(() => {
    const raw = props.body;
    if (props.format === "text" && raw.length < 65536 && /^[\s]*[\[{]/.test(raw)) {
      try { return JSON.stringify(JSON.parse(raw), null, 2); } catch { /* Plain text. */ }
    }
    return raw;
  });
  const text = () => !expanded() && formatted().length > 2400 ? formatted().slice(0, 2400) + "…" : formatted();
  return <View class="gap-2">
    <If when={props.format === "markdown"} else={<View selectable><Text class="text-base leading-7 text-foreground">{text()}</Text></View>}>
      <TextView markdown={text()} options={{ html: false, images: false }} selectable
        codeBlockActions={[{ id: "copy" }]} classes={{ root: "text-base text-foreground" }} />
    </If>
    <If when={formatted().length > 2400}>
      <Action kind="quiet" class="self-start" label={t(expanded() ? "inbox.less_text" : "inbox.more_text")}
        onPress={() => expanded.set(!expanded())} />
    </If>
  </View>;
}


export function ShareButton(props: { ui: UI; share: () => void }) {
  const { Action } = props.ui;
  return <Action kind="quiet" class="self-start" label={t("inbox.share")} onPress={props.share} />;
}

export default function activate(api: AnserExtensions) {
  return api.register("reader", { MessageBody, ShareButton });
}
