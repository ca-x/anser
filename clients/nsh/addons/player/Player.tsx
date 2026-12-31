import type { AnserExtensions, UI } from "../api";
import { Text, View } from "nsh";
import { t } from "nsh/i18n";

export type PlayerControls = {
  active(): { title: string; sequence: number; phase: "playing" | "loading" | "paused" } | undefined;
  controls(): boolean;
  queuedCount(): number;
  rate(): number;
  elapsed(): string;
  failure(): boolean;
  toggle(): void;
  cycleRate(): void;
  next(): void;
  stop(): void;
  retry(): void;
  dismiss(): void;
};

export function SpeechPlayer(props: { ui: UI; state: PlayerControls }) {
  const { Action, Problem } = props.ui;
  const state = props.state;
  const active = () => {
    const playback = state.active();
    return playback ? [playback] : [];
  };
  return <>
    <Each of={active()} key={(playback) => playback.sequence}>
      {(playback) => (
        <View class="gap-1 border-b border-border bg-card px-4 py-1.5 md:flex-row md:items-center" testID={`speech-${playback().phase}`}>
          <View class="min-w-0 md:flex-1">
            <Text class="text-xs text-muted-foreground">{t(playback().phase === "paused" ? "speech.paused" : playback().phase === "playing" ? "speech.playing" : "speech.loading")} {state.elapsed()}</Text>
            <Text class="line-clamp-1 text-sm font-semibold text-foreground">{playback().title || t("speech.notification")}</Text>
          </View>
          <View class="flex-row flex-wrap items-center gap-1">
            <If when={state.controls()}>
              <Action label={t(playback().phase === "paused" ? "speech.resume" : "speech.pause")} kind="quiet" disabled={playback().phase === "loading"} onPress={state.toggle} />
              <Action label={`${state.rate()}×`} kind="quiet" onPress={state.cycleRate} />
            </If>
            <If when={state.queuedCount() > 0}>
              <Action label={t("speech.next", { count: state.queuedCount() })} kind="quiet" onPress={state.next} />
            </If>
            <Action label={t("speech.stop")} kind="quiet" onPress={state.stop} />
          </View>
        </View>
      )}
    </Each>
    <If when={state.failure()}>
      <View class="gap-2 border-b border-border bg-card px-4 py-1.5 md:flex-row md:items-center">
        <View class="min-w-0 flex-1"><Problem message={t("speech.playback_failed")} /></View>
        <View class="flex-row flex-wrap justify-end gap-2">
          <Action label={t("speech.retry")} onPress={state.retry} />
          <Action label={t("speech.dismiss")} kind="quiet" onPress={state.dismiss} />
        </View>
      </View>
    </If>
  </>;
}

export default function activate(api: AnserExtensions) {
  return api.register("player", { SpeechPlayer });
}
