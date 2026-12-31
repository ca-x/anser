import { context, signal } from "nsh";
import type { InboxItem } from "../contracts";
import type { Addon, AnserExtensions, Providers } from "./api";

const slots = {
  statistics: ["summarize"],
  blink1: ["Blink1Fields"],
  lazycat: ["LazycatDevicePicker"],
  palette: ["ColorPaletteField"],
  reader: ["MessageBody", "ShareButton"],
  draft: ["DraftTools"],
  questions: ["QuestionFields"],
  player: ["SpeechPlayer"],
} satisfies { [K in Addon]: (keyof Providers[K])[] };
export const catalog = Object.freeze(Object.keys(slots) as Addon[]);
export const addonId = (name: Addon) => `io.github.cax.anser.${name}`;

export function createRegistry() {
  const providers = signal<Partial<Providers>>({});
  const get = <K extends Addon>(name: K) => providers()[name];
  const api: AnserExtensions = {
    version: "1.0",
    register(name, provider) {
      if (!Object.hasOwn(slots, name) || get(name) || !provider ||
          Object.keys(provider).length !== slots[name].length ||
          !slots[name].every(key => Object.hasOwn(provider, key) && typeof Reflect.get(provider, key) === "function")) {
        throw new Error("Invalid or duplicate Anser extension");
      }
      const valid = Object.freeze({ ...provider });
      providers.update(all => ({ ...all, [name]: valid }));
      return () => {
        if (get(name) === valid) providers.update(all => ({ ...all, [name]: undefined }));
      };
    },
  };
  function summarize(rows: readonly InboxItem[]) {
    const provider = get("statistics");
    if (!provider) return;
    try {
      const counts = provider.summarize(rows.map(row => ({
        unread: row.read_at == null, pending: row.interaction_status === "pending",
        starred: !!row.starred, voice: !!row.audio_path,
      })));
      const { unread, pending, starred, voice } = counts;
      if ([unread, pending, starred, voice].every(n => Number.isSafeInteger(n) && n >= 0 && n <= rows.length)) {
        return { unread, pending, starred, voice };
      }
    } catch { /* A failed optional extension must not interrupt inbox rendering. */ }
  }
  return { api: Object.freeze(api), get, summarize };
}
export const AddonContext = context<ReturnType<typeof createRegistry> | undefined>(undefined);
