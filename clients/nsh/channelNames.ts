import { t, type TranslationKey } from "nsh/i18n";

const builtIn: Record<string, TranslationKey> = {
  bark: "channel.bark",
  blink1: "channel.blink1",
  chanify: "channel.chanify",
  dingtalk: "channel.dingtalk",
  discord: "channel.discord",
  email: "channel.email",
  feishu: "channel.feishu",
  gotify: "channel.gotify",
  ifttt: "channel.ifttt",
  lazycat: "channel.lazycat",
  ntfy: "channel.ntfy",
  qqbot: "channel.qqbot",
  serverchan: "channel.serverchan",
  slack: "channel.slack",
  telegram: "channel.telegram",
  "wechat-mp": "channel.wechat-mp",
  wecom: "channel.wecom",
};

export function builtInChannel(id: string): boolean {
  return Object.hasOwn(builtIn, id);
}

export function channelName(id: string, displayName?: string): string {
  return builtInChannel(id) ? t(builtIn[id]) : (displayName ?? id);
}
