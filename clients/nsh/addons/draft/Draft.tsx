import type { AnserExtensions, UI } from "../api";
import { cleanup, signal, View, type Component } from "nsh";
import { t } from "nsh/i18n";
import type { Speech, SpeechSession } from "nsh-extra";
import type { Format } from "../../contracts";

export function DraftTools(props: {
  ui: UI;
  speech: Pick<typeof Speech, "available" | "start">;
  MessageBody: Component<{ body: string; format: Format }>;
  body: string;
  format: Format;
  disabled: boolean;
  onChange: (body: string) => void;
}) {
  const { Action, Hint, Problem } = props.ui;
  const { MessageBody } = props;
  const available = signal(false);
  const preview = signal(false);
  const listening = signal(false);
  const transcript = signal("");
  const problem = signal("");
  let live = true;
  let current: SpeechSession | undefined;
  void props.speech.available().then(value => { if (live) available.set(value); }).catch(() => {});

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
      const session = props.speech.start();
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

export default function activate(api: AnserExtensions) {
  return api.register("draft", { DraftTools });
}
