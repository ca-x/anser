/** Anser extension API 1.0. Type-only imports: no host implementation in an add-on. */
export type MessageFlags = Readonly<{
  unread: boolean;
  pending: boolean;
  starred: boolean;
  voice: boolean;
}>;
export type Counts = { [K in keyof MessageFlags]: number };
export type Summarize = (messages: readonly MessageFlags[]) => Counts;

// The host supplies its themed controls. Never pass an AnserApi, session,
// preferences object or native credential handle to an extension.
export type UI = Pick<typeof import("../components/Controls"),
  "Action" | "Choice" | "Field" | "Hint" | "Problem" | "Section" | "Toggle">
  & Pick<typeof import("../api"), "ApiError" | "messageFor">;

export type Providers = {
  statistics: { summarize: Summarize };
  blink1: Pick<typeof import("./blink1/Blink1"), "Blink1Fields">;
  lazycat: Pick<typeof import("./lazycat/Lazycat"), "LazycatDevicePicker">;
  palette: Pick<typeof import("./palette/Palette"), "ColorPaletteField">;
  reader: Pick<typeof import("./reader/Reader"), "MessageBody" | "ShareButton">;
  draft: Pick<typeof import("./draft/Draft"), "DraftTools">;
  questions: Pick<typeof import("./questions/Questions"), "QuestionFields">;
  player: Pick<typeof import("./player/Player"), "SpeechPlayer">;
};
export type Addon = keyof Providers;
export interface AnserExtensions {
  readonly version: "1.0";
  register<K extends Addon>(name: K, provider: Providers[K]): () => void;
}
