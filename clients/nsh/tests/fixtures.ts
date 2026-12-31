import { expect, type App, type OpenOptions } from "nsh/test";

export const origin = "https://anser.example.test";
export const endpoints = `${origin}/v1`;
export const page = (items: unknown[] = [], next_cursor: string | null = null) => ({
  items,
  next_cursor,
});
export const user = { id: "u1", username: "alice", admin: true };
export const channel = {
  id: "ntfy",
  display_name: "ntfy",
  config_schema: {},
  capabilities: { formats: ["text"] },
};
export const pairingCode = "a".repeat(43);
export const topic = {
  name: "ops",
  protected: true,
  enabled: true,
  policy: { mode: "broadcast", targets: [] },
};
export const inboxItem = {
  id: 1,
  from_username: "bob",
  title: "Incoming test",
  body: "Hello Alice",
  created_at: 1780000000000,
  format: "text",
};

export function baseNetwork(): Exclude<
  OpenOptions["network"],
  "live" | null | undefined
> {
  return {
    [`POST ${endpoints}/auth/login`]: ({ body }) => {
      expect(JSON.parse(body ?? "{}")).toEqual({
        username: "alice",
        password: "fixture-password",
      });
      return { body: { token: "fixture-token", user } };
    },
    [`${endpoints}/channels`]: ({ headers }) => {
      expect(headers.authorization ?? headers.Authorization).toBe(
        "Bearer fixture-token",
      );
      return { body: page([channel]) };
    },
    [`${endpoints}/info`]: { body: { version: "0.9.1", features: { speech_publish: true } } },
    [`${endpoints}/accounts`]: { body: page() },
    [`${endpoints}/auth/profile`]: { body: { nickname: null, avatar: null } },
    [`${endpoints}/route-names`]: { body: page() },
    [`${endpoints}/routes`]: { body: page() },
    [`${endpoints}/users`]: { body: page([{ ...user, enabled: true }]) },
    [`${endpoints}/topics`]: { body: page([topic]) },
    [`${endpoints}/inbox`]: { body: page([], "0") },
    [`${endpoints}/inbox?*`]: { body: page([], "0") },
  };
}

export async function login(app: App, url = origin) {
  if (app.shows("id:server-address")) await app.type("id:server-address", url);
  await app.type("id:username", "alice");
  await app.type("id:password", "fixture-password");
  await app.press("role:button[连接]");
  if (url === origin) await app.waitFor("role:button[发送通知]");
}

export const chinesePreferences = {
  "anser.preferences": JSON.stringify({
    language: "zh-CN",
    appearance: "system",
  }),
};
