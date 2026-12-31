import type { Component } from "nsh";
import type { Speech } from "nsh-extra";
import type { ChannelConfig, channelConfigDraft } from "../components/ChannelConfig";
import type { Format, LazycatDevices, LazycatTarget, QuestionSchema } from "../contracts";
import type { operation } from "../state";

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

type Body = { body: string; format: Format };
type Control<P> = Component<P & { ui: UI }>;

export type Providers = {
  statistics: { summarize: Summarize };
  blink1: { Blink1Fields: Component<{
    ui: UI & { ChannelConfig: typeof ChannelConfig; operation: typeof operation };
    draft: ReturnType<typeof channelConfigDraft>;
    scan: () => Promise<string[]>;
  }> };
  lazycat: { LazycatDevicePicker: Control<{
    Checkmark: Component;
    Status: Component<{ online: boolean }>;
    load: (signal: AbortSignal) => Promise<LazycatDevices>;
    editing?: boolean;
    selected?: LazycatTarget;
    useAccountDevice?: boolean;
    onChange: (target?: LazycatTarget) => void;
    onAvailable: (available: boolean) => void;
  }> };
  palette: { ColorPaletteField: Control<{
    label: string; value: string; examples?: unknown[]; hint?: string;
    onChange: (color: string) => void;
  }> };
  reader: {
    MessageBody: Control<Body>;
    ShareButton: Control<{ share: () => void }>;
  };
  draft: { DraftTools: Control<Body & {
    speech: Pick<typeof Speech, "available" | "start">;
    MessageBody: Component<Body>;
    disabled: boolean;
    onChange: (body: string) => void;
  }> };
  questions: { QuestionFields: Control<{
    schema: QuestionSchema;
    busy: boolean;
    submit: (data: Record<string, unknown>) => void;
  }> };
  player: { SpeechPlayer: Control<{ state: PlayerControls }> };
};
export type Addon = keyof Providers;
export interface AnserExtensions {
  readonly version: "1.0";
  register<K extends Addon>(name: K, provider: Providers[K]): () => void;
}
