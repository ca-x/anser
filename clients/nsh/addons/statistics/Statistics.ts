import type { AnserExtensions } from "../api";

export default function activate(api: AnserExtensions) {
  return api.register("statistics", { summarize(messages) {
    let unread = 0, pending = 0, starred = 0, voice = 0;
    for (const message of messages) {
      if (message.unread) unread++;
      if (message.pending) pending++;
      if (message.starred) starred++;
      if (message.voice) voice++;
    }
    return { unread, pending, starred, voice };
  } });
}
