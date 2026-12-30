import { useId, useState } from "react";
import { EuiButtonEmpty, EuiCheckbox, EuiCopy, EuiFormRow, EuiSelect, EuiText } from "@elastic/eui";
import { type Account, type Api, type Channel, type Page, type Topic, segment } from "../api";
import { useT } from "../preferences";
import { usePage, useResource } from "../resources";
import { channelAvailable } from "../pages/Accounts";
import { Failure, More, Progress } from "./Common";

type Target = { channel: string } | { account_id: string };

function Command({ path, targets, protectedTopic }: { path: string; targets?: Target[]; protectedTopic?: boolean }) {
  const t = useT();
  // Single-quoted shell argument: escape apostrophes as JSON Unicode escapes.
  const body = JSON.stringify({
    title: "Build complete", body: "The release is ready.",
    channels: targets, strategy: targets ? { mode: "broadcast" } : undefined,
    topic_password: protectedTopic ? "<TOPIC_PASSWORD>" : undefined,
  }).replaceAll("'", "\\u0027");
  const command = [
    `curl --fail-with-body "${window.location.origin}/v1${path}" \\`,
    '  -H "Authorization: Bearer $ANSER_API_KEY" \\',
    "  -H 'Content-Type: application/json' \\",
    `  --data '${body}'`,
  ].join("\n");
  return <div className="api-example"><pre><code>{command}</code></pre>
    <EuiCopy textToCopy={command} afterMessage={t("已复制")}>
      {(copy) => <EuiButtonEmpty size="xs" iconType="copy" onClick={copy}>{t("复制命令")}</EuiButtonEmpty>}
    </EuiCopy>
  </div>;
}

function DirectExample({ api }: { api: Api }) {
  const t = useT();
  const id = useId();
  const channels = useResource<Page<Channel>>(api, "/channels");
  const accounts = usePage<Account>(api, "/accounts");
  const [selected, setSelected] = useState<string[]>([]);
  const options = (channels.data?.items ?? []).filter(channelAvailable).flatMap((channel) => {
    const active = accounts.items.filter((item) => item.enabled && item.channel === channel.id);
    if (!active.length) return [];
    const group = `channel:${channel.id}`;
    return [
      { key: group, group, label: `${channel.display_name} · ${t("全部账号")}`, target: { channel: channel.id } },
      ...active.map((item) => ({ key: `account:${item.id}`, group, label: `${channel.display_name} · ${item.name}`, target: { account_id: item.id } })),
    ];
  });
  const targets = options.filter(({ key }) => selected.includes(key)).map(({ target }) => target);
  if (channels.error || accounts.error) return <Failure message={channels.error ?? accounts.error} retry={() => { channels.reload(); accounts.reload(); }} />;
  if (channels.loading || accounts.loading) return <Progress />;
  return <>
    {options.length ? <fieldset className="device-field">
      <legend>{t("勾选渠道或账号，广播到所有选中目标。")}</legend>
      <div className="device-checklist">{options.map(({ key, group, label }, index) => {
        const checked = selected.includes(key);
        return <EuiCheckbox key={key} id={`${id}-${index}`} className="device-checkbox" label={label} checked={checked}
          disabled={(key !== group && selected.includes(group)) || (!checked && targets.length >= 100)}
          onChange={() => {
            const keep = selected.filter((entry) => entry !== key && !(key === group && options.some((opt) => opt.group === group && opt.key === entry)));
            setSelected(checked ? keep : [...keep, key]);
          }} />;
      })}</div>
    </fieldset> : <EuiText size="s">{t("暂无可用渠道账号")}</EuiText>}
    <More next={accounts.next} busy={accounts.busy} load={() => void accounts.loadMore()} />
    {!!targets.length && <Command path="/send" targets={targets} />}
  </>;
}

function NamedExample({ api, topic }: { api: Api; topic: boolean }) {
  const t = useT();
  const [name, setName] = useState("");
  const page = usePage<Topic | string>(api, topic ? "/topics" : "/route-names");
  const entries = page.items.flatMap<Pick<Topic, "name" | "protected">>((item) => typeof item === "string" ? [{ name: item, protected: false }] : item.enabled ? [item] : []);
  const choice = entries.find((entry) => entry.name === name);
  if (page.error) return <Failure message={page.error} retry={page.reload} />;
  if (page.loading) return <Progress />;
  return <>
    <EuiFormRow label={topic ? t("主题") : t("路由名称")} fullWidth>
      <EuiSelect fullWidth value={name} onChange={(event) => setName(event.target.value)}
        options={[{ value: "", text: t("请选择") }, ...entries.map((entry) => ({ value: entry.name, text: entry.name }))]} />
    </EuiFormRow>
    <More next={page.next} busy={page.busy} load={() => void page.loadMore()} />
    {choice && <Command path={topic ? `/topics/${segment(name)}/publish` : `/routes/${segment(name)}/send`} protectedTopic={choice.protected} />}
  </>;
}

export function PublishExample({ api }: { api: Api }) {
  const t = useT();
  const [mode, setMode] = useState("direct");
  return <>
    <EuiFormRow label={t("发送方式")} fullWidth>
      <EuiSelect fullWidth value={mode} onChange={(event) => setMode(event.target.value)} options={[
        { value: "direct", text: t("渠道直发") }, { value: "default", text: t("默认路由") },
        { value: "route", text: t("指定路由") }, { value: "topic", text: t("主题发布") },
      ]} />
    </EuiFormRow>
    {mode === "direct" ? <DirectExample api={api} /> : mode === "default" ? <Command path="/send" />
      : <NamedExample key={mode} api={api} topic={mode === "topic"} />}
  </>;
}
