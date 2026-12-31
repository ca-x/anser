import { AgentTasks } from "./AgentTasks";
import { PublishExample } from "../components/PublishExample";
import { useLanguage, useT } from "../preferences";
import { useId, useState } from "react";
import {
  EuiAccordion, EuiBadge, EuiBasicTable, EuiButton, EuiButtonEmpty, EuiCallOut, EuiCheckboxGroup, EuiCopy, EuiFieldPassword,
  EuiFieldText, EuiFormRow, EuiIcon, EuiLink, EuiPanel, EuiSwitch, EuiTab, EuiTabs, EuiText, useIsWithinBreakpoints,
} from "@elastic/eui";
import { useDeviceTargets } from "../components/InboxUsers";
import { Api, segment, type Account, type ApiKey, type Channel, type IssuedKey, type MessageDetail, type Page, type Policy, type User } from "../api";
import { RowAction, Confirm, useDate, Drawer, Empty, Failure, More, PageTitle, Progress, Tags } from "../components/Common";
import { baselinePolicy, modes, PolicyFields } from "../components/PolicyFields";
import { useMutation, usePage, useResource } from "../resources";
import { historyPaths, MessageTable } from "./Delivery";

export function Dashboard({ api, navigate }: { api: Api; navigate: (path: string) => void }) {
  const t = useT();
  const language = useLanguage();
  const compact = useIsWithinBreakpoints(["xs", "s"]);
  const stats = useResource<Record<string, number>>(api, "/statistics");
  const latest = useResource<Page<MessageDetail>>(api, "/messages?limit=8");
  const numbers = [
    ["queue_depth", t("待完成路由"), "waiting", "clock"],
    ["delivery_success", t("已送达"), "success", "checkCircleFill"],
    ["delivery_dead", t("死信"), "danger", "warning"],
    ["retries", t("重试次数"), "neutral", "refresh"],
  ] as const;
  const formatter = new Intl.NumberFormat(language);
  const refresh = () => { stats.reload(); latest.reload(); };

  return <>
    <PageTitle title={t("投递总览")} action={<>
      <EuiButtonEmpty iconType="refresh" isLoading={stats.fetching || latest.fetching} onClick={refresh}>{t("刷新")}</EuiButtonEmpty>
      <EuiButton fill iconType="plusCircle" onClick={() => navigate("/admin/send")}>{t("发送通知")}</EuiButton>
    </>} />
    <Failure message={stats.error} retry={stats.reload} />
    <dl className="metrics" aria-label={t("队列与送达统计")}>{numbers.map(([key, label, kind, icon]) => {
      const value = stats.data?.[key] ?? 0;
      return <div key={key} className={`metric metric-${value > 0 ? kind : "neutral"}`}>
        <dt><EuiIcon type={icon} aria-hidden="true" />{label}</dt>
        <dd>{stats.data ? formatter.format(value) : "—"}</dd>
      </div>;
    })}</dl>
    <section className="stack">
      <div className="section-header recent-heading"><h2>{t("最近投递")}</h2><div className="row-actions">
        <EuiButtonEmpty size="s" onClick={() => navigate(historyPaths.pending)}>{t("处理中")}</EuiButtonEmpty>
        <EuiButtonEmpty size="s" aria-label={t("投递失败")} onClick={() => navigate(historyPaths.failed)}>{t(compact ? "失败" : "投递失败")}</EuiButtonEmpty>
        <EuiButtonEmpty size="s" aria-label={t("全部记录")} onClick={() => navigate(historyPaths.all)}>{t(compact ? "全部" : "全部记录")}</EuiButtonEmpty>
      </div></div>
      <Failure message={latest.error} retry={latest.reload} />
      {latest.loading ? <Progress /> : latest.data?.items.length ? <div className="data-surface"><MessageTable api={api} items={latest.data.items} navigate={navigate} /></div>
        : !latest.error && <Empty title={t("还没有投递记录")} description={t("发送消息后，会在这里显示当前状态。")} />}
    </section>
  </>;
}

interface Route { name: string; policy: Policy }

export function Routes({ api }: { api: Api }) {
  const t = useT();
  const policy = useResource<Policy>(api, "/default-route");
  const routes = usePage<Route>(api, "/routes");
  const [editing, setEditing] = useState<Route | "new">();
  const [deleting, setDeleting] = useState<string>();
  const [notice, setNotice] = useState("");
  const remove = useMutation();
  const rows = policy.data ? [{ name: "", policy: policy.data }, ...routes.items] : routes.items;
  const edit = (row: Route | "new") => { setEditing(row); setNotice(""); };
  return <>
    <PageTitle title={t("路由列表")} description={t("直接发送时可指定一条路由。未选路由和渠道时使用默认路由。")}
      action={<EuiButton fill iconType="plusCircle" onClick={() => edit("new")}>{t("新增路由")}</EuiButton>} />
    <Failure message={policy.error ?? routes.error} retry={() => { policy.reload(); routes.reload(); }} />
    {notice && <EuiCallOut title={notice} color="success" iconType="check" announceOnMount size="s" />}
    {policy.loading || routes.loading ? <Progress /> : <div className="data-surface">
      <EuiBasicTable<Route> rowHeader="name" tableCaption={t("路由列表")} items={rows} itemId="name" columns={[
        { field: "name", name: t("路由名称"), render: (name: string, row) =>
          <EuiButtonEmpty size="xs" flush="left" onClick={() => edit(row)}>{name || t("默认路由")}</EuiButtonEmpty> },
        { name: t("路由模式"), render: (row: Route) => t(modes.find((m) => m.value === row.policy.mode)?.text ?? row.policy.mode) },
        { name: t("目标数"), render: (row: Route) => row.policy.targets.length },
        { name: t("操作"), render: (row: Route) => <div className="row-actions">
          <RowAction icon="pencil" onClick={() => edit(row)}>{t("编辑")}</RowAction>
          {row.name && <RowAction icon="trash" danger onClick={() => { remove.clear(); setDeleting(row.name); }}>{t("删除")}</RowAction>}
        </div> },
      ]} />
      <More next={routes.next} busy={routes.busy} load={() => void routes.loadMore()} />
    </div>}
    {editing && <RouteEditor api={api} route={editing} close={() => setEditing(undefined)} done={(name) => {
      setEditing(undefined); setNotice(name ? t("路由已保存") : t("默认路由已保存"));
      if (name) routes.reload(); else policy.reload();
    }} />}
    {deleting && <Confirm title={t("删除路由「{name}」？", { name: deleting })} label={t("删除路由")} busy={remove.busy}
      close={() => setDeleting(undefined)} confirm={() => void remove.run(async () => {
        await api.write(`/routes/${segment(deleting)}`, "DELETE"); setDeleting(undefined); setNotice(""); routes.reload();
      })}>
      <p>{t("请先解除定时任务对该路由的引用。删除后，已入队的通知继续投递，新的发送请求会失败。")}</p><Failure message={remove.error} />
    </Confirm>}
  </>;
}

function RouteEditor({ api, route, close, done }: { api: Api; route: Route | "new"; close: () => void; done: (name: string) => void }) {
  const t = useT();
  const form = useId();
  const channels = useResource<Page<Channel>>(api, "/channels");
  const accounts = usePage<Account>(api, "/accounts");
  const clients = useDeviceTargets(api);
  const users = usePage<User>(api, "/users");
  const [name, setName] = useState(route === "new" ? "" : route.name);
  const [value, setValue] = useState(route === "new" ? baselinePolicy : route.policy);
  const task = useMutation();
  return <Drawer title={route === "new" ? t("新增路由") : name || t("默认路由")} close={close} size="l"
    footer={<EuiButton fill form={form} type="submit" disabled={value.targets.some(item => item.channel === "inbox" && !item.inbox_users?.length && !item.inbox_clients?.length)} isLoading={task.busy}>{route !== "new" && !name ? t("保存默认路由") : t("保存路由")}</EuiButton>}>
    <form id={form} className="stack" onSubmit={(event) => {
      event.preventDefault();
      void task.run(async () => {
        if (route === "new") await api.write("/routes", "POST", { name: name.trim(), policy: value });
        else await api.write(name ? `/routes/${segment(name)}` : "/default-route", "PUT", value);
        done(name);
      });
    }}>
      <Failure message={task.error ?? channels.error ?? accounts.error ?? users.error ?? clients.error} />
      {route === "new" && <EuiFormRow label={t("路由名称")} fullWidth helpText={t("最多 64 个字符，可用中文、字母、数字、点、下划线和连字符。") }>
        <EuiFieldText required fullWidth maxLength={64} value={name} onChange={(event) => setName(event.target.value)} />
      </EuiFormRow>}
      <PolicyFields clients={clients} users={users} value={value} update={setValue} channels={channels.data?.items ?? []} accounts={accounts.items} />
      {accounts.next && <EuiButtonEmpty size="xs" onClick={() => void accounts.loadMore()}>{t("加载更多可选账号")}</EuiButtonEmpty>}
    </form>
  </Drawer>;
}

export function Users({ api }: { api: Api }) {
  const t = useT();
  const date = useDate();
  const users = usePage<User>(api, "/users");
  const [editing, setEditing] = useState<User | "new">();
  return <>
    <PageTitle title={t("用户")} description={t("创建登录账号，管理启用状态和管理员权限。")}
      action={<EuiButton fill iconType="plusCircle" onClick={() => setEditing("new")}>{t("新增用户")}</EuiButton>} />
    <Failure message={users.error} retry={users.reload} />
    {users.loading ? <Progress /> : users.items.length ? <div className="data-surface">
      <EuiBasicTable<User> rowHeader="username" tableCaption={t("雁字用户")} items={users.items} itemId="id" columns={[
        { field: "username", name: t("用户名"),
          render: (name, item) => <EuiButtonEmpty size="xs" flush="left" onClick={() => setEditing(item)}>{name}</EuiButtonEmpty> },
        { field: "admin", name: t("权限"), render: (value: boolean) => value ? t("管理员") : t("普通用户") },
        { field: "enabled", name: t("状态"), render: (value: boolean) => <EuiBadge color={value ? "success" : "default"}>{value ? t("启用") : t("停用")}</EuiBadge> },
        { field: "created_at", name: t("创建时间"), render: date },
        { name: t("操作"), render: (user: User) =>
          <RowAction icon="pencil" onClick={() => setEditing(user)}>{t("编辑")}</RowAction> },
      ]} />
      <More next={users.next} busy={users.busy} load={() => void users.loadMore()} />
    </div> : !users.error && <Empty title={t("暂无用户")} description={t("新增用户后，可用密码登录与配对客户端。")} />}
    {editing && <UserEditor api={api} user={editing === "new" ? undefined : editing} close={() => setEditing(undefined)}
      done={() => { setEditing(undefined); users.reload(); }} />}
  </>;
}

function UserEditor({ api, user, close, done }: { api: Api; user?: User; close: () => void; done: () => void }) {
  const t = useT();
  const [username, setUsername] = useState(user?.username ?? "");
  const [password, setPassword] = useState("");
  const [enabled, setEnabled] = useState(user?.enabled ?? true);
  const [admin, setAdmin] = useState(user?.admin ?? false);
  const id = useId();
  const task = useMutation();
  return <Drawer title={user ? t("编辑用户") : t("新增用户")} close={close}
    footer={<EuiButton form={id} type="submit" fill isLoading={task.busy}>{t("保存用户")}</EuiButton>}>
    <form id={id} className="stack" onSubmit={(event) => {
      event.preventDefault();
      void task.run(async () => {
        const data = user ? { password: password || undefined, enabled: enabled !== user.enabled ? enabled : undefined, admin: admin !== user.admin ? admin : undefined }
          : { username: username.trim(), password, admin };
        await api.write(user ? `/users/${segment(user.id)}` : "/users", user ? "PUT" : "POST", data);
        done();
      });
    }}>
      <Failure message={task.error} />
      <EuiFormRow label={t("用户名")} fullWidth><EuiFieldText fullWidth required disabled={!!user} value={username} onChange={(event) => setUsername(event.target.value)} /></EuiFormRow>
      <EuiFormRow label={user ? t("新密码（留空则保留）") : t("密码")} fullWidth>
        <EuiFieldPassword fullWidth type="password" autoComplete="new-password" required={!user} minLength={8}
          value={password} onChange={(event) => setPassword(event.target.value)} />
      </EuiFormRow>
      <EuiSwitch label={t("拥有管理员权限")} checked={admin} onChange={(event) => setAdmin(event.target.checked)} />
      {user && <EuiSwitch label={t("启用账号")} checked={enabled} onChange={(event) => setEnabled(event.target.checked)} />}
    </form>
  </Drawer>;
}

function ApiKeyGuide({ api }: { api: Api }) {
  const [opened, setOpened] = useState(false);
  const t = useT();
  const language = useLanguage();
  const id = useId();
  return <EuiPanel paddingSize="m" hasShadow={false} hasBorder>
    <EuiAccordion id={id} onToggle={(open) => { if (open) setOpened(true); }} buttonContent={t("API 密钥使用指南")}>
      <div className="stack">
        <EuiText size="s">
          <p>{t("将具有 send 权限的密钥保存到环境变量 ANSER_API_KEY。渠道直发和路由发送需要不限制主题前缀的密钥。")}</p>
          <p>{t("subscribe 作用域用于管理订阅。带主题前缀的密钥只能操作匹配的主题。向受保护主题发布时，在请求体中提供 topic_password。")}</p>
        </EuiText>
        {opened && <PublishExample api={api} />}
        <EuiText size="s">
          <p>{t("收到 HTTP 202 表示消息已入队。使用同一密钥请求 GET /v1/messages/{id}，查询送达状态和各次投递尝试。")}</p>
          <ul>
            <li><EuiLink href="https://github.com/lib-x/anser-sdk-rust">Rust</EuiLink>{" · "}<EuiLink href="https://crates.io/crates/anser-sdk">crates.io</EuiLink></li>
            <li><EuiLink href="https://github.com/lib-x/anser-sdk-go">Go</EuiLink></li>
            <li><EuiLink href="https://github.com/lib-x/anser-sdk-ts">TypeScript</EuiLink></li>
          </ul>
          <p><EuiLink href={`https://ca-x.github.io/anser/?lang=${language}#sdk`}>{t("查看安装命令与 SDK 示例")}</EuiLink></p>
        </EuiText>
      </div>
    </EuiAccordion>
  </EuiPanel>;
}

export function Keys({ api, mcp = false }: { api: Api; mcp?: boolean }) {
  const t = useT();
  const date = useDate();
  const [mode, setAgent] = useState(false);
  const agent = mcp && mode;
  const kind = agent ? "agent" : mcp ? "mcp" : "api";
  const list = usePage<ApiKey>(api, `/api-keys?kind=${kind}`);
  const [creating, setCreating] = useState(false);
  const [issued, setIssued] = useState<IssuedKey>();
  const [confirming, setConfirming] = useState<{ key: ApiKey; operation: "rotate" | "disable" }>();
  const task = useMutation();
  return <>
    <PageTitle title={t(mcp ? "MCP" : "API 密钥")} description={t(agent ? "AI 任务收件箱" : mcp ? "连接 MCP 客户端，向雁字用户发起问询并获取回复。" : "为发送、订阅和自动化任务分配凭据。")}
      action={!agent && <EuiButton fill iconType="plusCircle" onClick={() => setCreating(true)}>{t(mcp ? "创建 MCP 令牌" : "创建密钥")}</EuiButton>} />
    {mcp && <EuiTabs aria-label="MCP">
      <EuiTab id="mcp-tab" aria-controls="mcp-content" isSelected={!agent} onClick={() => setAgent(false)}>{t("问询交互")}</EuiTab>
      <EuiTab id="agent-tab" aria-controls="mcp-content" isSelected={agent} onClick={() => setAgent(true)}>{t("AI 任务收件箱")}</EuiTab>
    </EuiTabs>}
    <div className={mcp ? "stack tab-content" : "stack"} {...(mcp ? { id: "mcp-content", role: "tabpanel", "aria-labelledby": `${kind}-tab` } : {})}>
      {mcp ? <McpConnection api={api} agent={agent} /> : <ApiKeyGuide api={api} />}
      <Failure message={list.error} retry={list.reload} />
      {agent && <AgentTasks api={api} agents={list} />}
      {mcp && <div className="section-header"><h2>{t(agent ? "AI 令牌" : "MCP 专用令牌")}</h2>{agent && <EuiButton size="s" iconType="plusCircle" onClick={() => setCreating(true)}>{t("创建 AI 令牌")}</EuiButton>}</div>}
      {list.loading ? <Progress /> : list.items.length ? <div className="data-surface">
        <EuiBasicTable<ApiKey> rowHeader="name" tableCaption={t(agent ? "AI 令牌" : mcp ? "MCP 专用令牌" : "API 凭据")} items={list.items} itemId="id" columns={[
          { field: "name", name: t("名称") },
          ...(agent ? [{ field: "subscribed", name: "MCP", render: (active: boolean) => active ? t("订阅中") : "—" }] : mcp ? [] : [{ field: "scopes", name: t("作用域"), render: (values: string[]) => <Tags values={values} /> },
          { field: "topic_prefix", name: t("主题前缀"), render: (value: string | null) => value || t("全部") }]),
          { field: "expires_at", name: t("到期时间"), render: (value: number | null) => value ? date(value) : t("无期限") },
          { field: "last_used_at", name: t("最近使用"), render: date },
          { field: "enabled", name: t("状态"), render: (value: boolean) => <EuiBadge color={value ? "success" : "default"}>{value ? t("启用") : t("停用")}</EuiBadge> },
          { name: t("操作"), render: (key: ApiKey) => key.enabled && <div className="row-actions">
            <RowAction icon="refresh" onClick={() => { task.clear(); setConfirming({ key, operation: "rotate" }); }}>{t("轮换")}</RowAction>
            <RowAction icon="stop" danger onClick={() => { task.clear(); setConfirming({ key, operation: "disable" }); }}>{t("停用密钥")}</RowAction>
          </div> },
        ]} />
        <More next={list.next} busy={list.busy} load={() => void list.loadMore()} />
      </div> : !list.error && <Empty title={t(agent ? "暂无 AI 令牌" : mcp ? "暂无 MCP 令牌" : "暂无 API 密钥")} description={mcp ? undefined : t("创建一个具有所需作用域的密钥。")} />}
    </div>
    {creating && <KeyEditor agent={agent} api={api} mcp={mcp} close={() => setCreating(false)} done={(key) => { setCreating(false); setIssued(key); list.reload(); }} />}
    {confirming && <Confirm title={confirming.operation === "rotate" ? t("轮换 API 密钥？") : t("停用 API 密钥？")}
      label={confirming.operation === "rotate" ? t("确认轮换") : t("确认停用")} busy={task.busy}
      close={() => setConfirming(undefined)} confirm={() => void task.run(async () => {
        const path = `/api-keys/${segment(confirming.key.id)}`;
        if (confirming.operation === "rotate") setIssued(await api.write<IssuedKey>(`${path}/rotate`, "POST"));
        else await api.write(path, "DELETE");
        setConfirming(undefined); list.reload();
      })}>
      <p>{t("「{name}」的旧凭据会立即失效。", { name: confirming.key.name })}</p><Failure message={task.error} />
    </Confirm>}
    {issued && <Drawer title={t("保存新的 API 密钥")} close={() => setIssued(undefined)} size="s"
      footer={<EuiButton onClick={() => setIssued(undefined)}>{t("完成")}</EuiButton>}>
      <div className="stack">
        <EuiCallOut color="warning" iconType="warning" title={t("完整密钥只显示这一次，请复制到安全的凭据存储位置。")} />
        <code className="new-token">{issued.token}</code>
        <EuiCopy textToCopy={issued.token} afterMessage={t("已复制")}>
          {(copy: () => void) => <EuiButtonEmpty iconType="copy" onClick={copy}>{t("复制密钥")}</EuiButtonEmpty>}
        </EuiCopy>
      </div>
    </Drawer>}
  </>;
}

function McpConnection({ api, agent }: { api: Api; agent: boolean }) {
  const t = useT();
  const settings = useResource<{ endpoint: string | null }>(api, "/settings/mcp");
  const local = ["localhost", "127.0.0.1", "[::1]"].includes(location.hostname);
  const address = settings.data?.endpoint ?? (local ? `${location.origin}/mcp` : undefined);
  return <EuiPanel paddingSize="m" hasShadow={false} hasBorder>
    <EuiAccordion key={String(agent)} id="mcp-connection" initialIsOpen={!agent} buttonContent={t("MCP 服务器地址")}>
      <div className="stack tab-content">
      {settings.loading && <Progress />}
      <Failure message={settings.error} retry={settings.reload} />
      {address && <div className="row-actions">
        <code className="new-token">{address}</code>
        <EuiCopy textToCopy={address} afterMessage={t("已复制")}>
          {(copy: () => void) => <EuiButtonEmpty iconType="copy" onClick={copy}>{t("复制 MCP 地址")}</EuiButtonEmpty>}
        </EuiCopy>
      </div>}
      {settings.data && !address && <p className="muted">{t("远程连接 MCP 需要将 ANSER_PUBLIC_URL 设为雁字的外部地址。")}</p>}
      <p className="muted">{t("传输方式为 Streamable HTTP。使用 MCP 令牌作为 Bearer 凭据。")}</p>
      <code className="new-token">{agent ? "anser://inbox/tasks · GET /v1/agent-tasks?wait_seconds=20" : "anser://interactions/pending · GET /v1/interactions?pending=true"}</code>
      <p className="muted">{t(agent ? "领取任务后，用 ask_task_owner 向分派人提问，用 get_task_answer 等待回复。两者都需要当前租约。" : "用 ask_user 发起问询，用 wait_interaction 等待回复。也可订阅问询资源，或使用 list_interactions、get_interaction 和 cancel_interaction。")}</p>
      </div></EuiAccordion>
  </EuiPanel>;
}

function KeyEditor({ api, mcp, agent, close, done }: { agent: boolean; api: Api; mcp: boolean; close: () => void; done: (key: IssuedKey) => void }) {
  const t = useT();
  const [name, setName] = useState("");
  const [scopes, setScopes] = useState<Record<string, boolean>>(agent ? { agent: true } : mcp ? { interact: true } : { send: true });
  const [prefix, setPrefix] = useState("");
  const [expiry, setExpiry] = useState("");
  const id = useId();
  const task = useMutation();
  return <Drawer title={t(agent ? "创建 AI 令牌" : mcp ? "创建 MCP 令牌" : "创建 API 密钥")} close={close} size="s"
    footer={<EuiButton type="submit" form={id} fill isLoading={task.busy}>{t("生成密钥")}</EuiButton>}>
    <form className="stack" id={id} onSubmit={(event) => {
      event.preventDefault();
      void task.run(async () => {
        const selected = Object.keys(scopes).filter((scope) => scopes[scope]);
        if (!selected.length) throw new Error("请选择至少一个作用域。");
        const expires = expiry ? new Date(expiry).getTime() : undefined;
        if (expires !== undefined && (!Number.isFinite(expires) || expires <= Date.now())) throw new Error("到期时间必须晚于现在。");
        done(await api.write<IssuedKey>("/api-keys", "POST", {
          kind: agent ? "agent" : mcp ? "mcp" : "api", name: name.trim(), scopes: selected, topic_prefix: prefix.trim() || undefined, expires_at: expires,
        }));
      });
    }}>
      <Failure message={task.error} />
      <EuiFormRow label={t("密钥名称")} fullWidth><EuiFieldText fullWidth required value={name} onChange={(event) => setName(event.target.value)} /></EuiFormRow>
      {!mcp && <EuiFormRow label={t("作用域")} fullWidth><EuiCheckboxGroup
        options={[{ id: "send", label: t("发送") }, { id: "subscribe", label: t("订阅") }, { id: "interact", label: t("问询交互") }, { id: "admin", label: t("管理") }]} idToSelectedMap={scopes}
        onChange={(scope) => setScopes((value) => ({ ...value, [scope]: !value[scope] }))} /></EuiFormRow>}
      {!mcp && <EuiFormRow label={t("主题前缀（可选）")} fullWidth><EuiFieldText fullWidth value={prefix} onChange={(event) => setPrefix(event.target.value)} /></EuiFormRow>}
      <EuiFormRow label={t("到期时间（可选）")} fullWidth><EuiFieldText fullWidth type="datetime-local" value={expiry} onChange={(event) => setExpiry(event.target.value)} /></EuiFormRow>
    </form>
  </Drawer>;
}
