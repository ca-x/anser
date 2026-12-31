import { cleanup, computed, signal, Text, View } from "nsh";
import { TextView } from "nsh/base";
import { t } from "nsh/i18n";
import { Speech, type SpeechSession } from "nsh-extra";
import type { Format } from "../contracts";
import { Action, Hint, Problem } from "./Controls";

export function MessageBody(props: { body: string; format: Format }) {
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

export function DraftTools(props: {
  body: string;
  format: Format;
  disabled: boolean;
  onChange: (body: string) => void;
}) {
  const available = signal(false);
  const preview = signal(false);
  const listening = signal(false);
  const transcript = signal("");
  const problem = signal("");
  let live = true;
  let current: SpeechSession | undefined;
  void Speech.available().then(value => { if (live) available.set(value); }).catch(() => {});

  function cancel() {
    const session = current;
    current = undefined;
    session?.abort();
    session?.dispose();
    if (live) {
      listening.set(false);
      transcript.set("");
    }
  }
  cleanup(() => { live = false; cancel(); });

  function dictate() {
    problem.set("");
    try {
      if (current) { current.stop(); return; }
      const session = Speech.start();
      current = session;
      listening.set(true);
      session.on("result", result => {
        if (current === session) transcript.set(result.text);
      });
      session.on("end", result => {
        if (current !== session) return;
        current = undefined;
        session.dispose();
        listening.set(false);
        transcript.set(result.error ? "" : result.text.trim());
        if (!transcript()) problem.set(t("draft.failed"));
      });
    } catch {
      cancel();
      problem.set(t("draft.failed"));
    }
  }
  return <View class="gap-2">
    <View class="flex-row flex-wrap gap-1">
      <If when={props.body}>
        <Action kind="quiet" label={t(preview() ? "draft.hide" : "draft.preview")} onPress={() => preview.set(!preview())} />
      </If>
      <If when={available() && (!transcript() || listening())}>
        <Action kind="quiet" disabled={props.disabled} label={t(listening() ? "draft.stop" : "draft.start")} onPress={dictate} />
      </If>
    </View>
    <Problem message={problem()} />
    <If when={listening() || transcript()}>
      <Hint>{transcript() || t("draft.listening")}</Hint>
      <View class="flex-row flex-wrap gap-1">
        <If when={!listening() && transcript()}>
          <Action disabled={props.disabled} label={t("draft.insert")} onPress={() => {
            props.onChange([props.body, transcript()].filter(Boolean).join("\n"));
            transcript.set("");
          }} />
        </If>
        <Action kind="quiet" label={t("common.cancel")} onPress={cancel} />
      </View>
    </If>
    <If when={preview() && props.body}>
      <MessageBody body={props.body} format={props.format} />
    </If>
  </View>;
}
