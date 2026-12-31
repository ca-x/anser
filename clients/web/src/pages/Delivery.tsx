import { InboxUsers } from "../components/InboxUsers";
import { useChannelName, useT } from "../preferences";
import { useEffect, useId, useRef, useState, useSyncExternalStore } from "react";
import {
  EuiAccordion, EuiBasicTable, EuiButton, EuiButtonEmpty, EuiButtonGroup, EuiButtonIcon, EuiCallOut, EuiFieldPassword, EuiFieldText, EuiFormRow,
  EuiLink, EuiSelect, EuiSwitch, EuiText, EuiTextArea, useIsWithinBreakpoints,
} from "@elastic/eui";
import { Api, ApiError, errorMessage, segment, type Account, type Attempt, type Channel, type Delivery as DeliveryRecord, type MessageDetail, type NotificationTemplate, type Page, type Policy, type Publish, type Receipt, type Topic, type User } from "../api";
import { Confirm, RowAction, useDate, Empty, Failure, JsonInput, More, object, PageTitle, Progress, split, Status, Tags } from "../components/Common";
import { ReplayNotification } from "../components/ReplayNotification";
import { Composer } from "../components/Composer";
import { AccountEditor, channelAvailable } from "./Accounts";
import type { SendSession } from "../send-draft";
import { useMutation, usePage, useResource } from "../resources";
import { useTemplateName } from "../template-name";

type Navigate = (path: string) => void;

export const historyPaths = {
  all: "/admin/messages",
  pending: "/admin/messages/outcome/pending",
  failed: "/admin/messages/outcome/failed",
};
type Outcome = keyof typeof historyPaths;

function destination(item: MessageDetail, t: ReturnType<typeof useT>) {
  return item.topic || (item.inbox_recipient ? t("{name} 的收件箱", { name: item.inbox_recipient }) : t("直接投递"));
}

function historyTitle(outcome: Outcome, t: ReturnType<typeof useT>) {
  return outcome === "pending" ? t("处理中的投递") : outcome === "failed" ? t("投递失败") : t("投递记录");
}

function MessageStatus({ value }: { value: string }) {
  return <Status value={value === "pending" ? "processing" : value} />;
}

export function MessageTable({ items, navigate, api, onDeleted, outcome = "all" }: {
  outcome?: Outcome; items: MessageDetail[]; navigate: Navigate; api: Api; onDeleted?: () => void;
}) {
  const t = useT();
  const date = useDate();
  const history = historyPaths[outcome];
  const [removing, setRemoving] = useState<MessageDetail>();
  const remove = useMutation();
  const compact = useIsWithinBreakpoints(["xs", "s"]);
  const canManage = onDeleted && outcome !== "pending";
  function subject(item: MessageDetail) {
    const path = `${history}/${segment(item.id)}`;
    return <EuiLink className="message-subject" href={path} onClick={(event) => {
      if (event.ctrlKey || event.metaKey || event.shiftKey || event.altKey) return;
      event.preventDefault();
      navigate(path);
    }}>
      {item.message?.title?.trim() || item.message?.body?.trim().slice(0, 120) || t("无标题通知")}
    </EuiLink>;
  }
  function actions(item: MessageDetail) {
    if (!["success", "failed", "dead", "cancelled"].includes(item.status)) return null;
    return <div className="row-actions">
      <ReplayNotification api={api} item={item} navigate={navigate} compact />
      <RowAction icon="trash" danger onClick={() => { remove.clear(); setRemoving(item); }}>{t("删除")}</RowAction>
    </div>;
  }
  return <>
    {compact ? <ul className="message-list" aria-label={t("消息投递记录")}>
      {items.map((item) => <li key={item.id}>
        <div className="message-summary">
          <div>{subject(item)}<MessageStatus value={item.status} /></div>
          <div><span>{destination(item, t)}</span><time>{date(item.created_at)}</time></div>
        </div>
        {canManage && actions(item)}
      </li>)}
    </ul> : <EuiBasicTable<MessageDetail> rowHeader="message.title" tableCaption={t("消息投递记录")} items={items} itemId="id" columns={[
      { field: "message.title", name: t("消息"), width: "30%", render: (_title: string, item: MessageDetail) => subject(item) },
      { field: "topic", name: t("目的地"), render: (_value: string | null, item: MessageDetail) => destination(item, t) },
      { field: "status", name: t("状态"), width: "16%", render: (value: string) => <MessageStatus value={value} /> },
      { field: "created_at", name: t("创建时间"), render: date },
      ...(canManage ? [{ name: t("操作"), width: "100px", render: actions }] : []),
    ]} />}
    {removing && <Confirm title={t("删除「{name}」的投递记录？", { name: removing.message.title || removing.message.body.slice(0,80) || t("无标题通知") })} label={t("删除记录")} busy={remove.busy}
      close={() => setRemoving(undefined)} confirm={() => void remove.run(async () => {
        try { await api.write(`/messages/${segment(removing.id)}/history`, "DELETE"); }
        catch (error) {
          if (error instanceof ApiError && error.code === "history_active") throw new Error(t("仍有投递或回调正在处理，请稍后再试。"));
          throw error;
        }
        setRemoving(undefined); onDeleted?.();
      })}>
      <p>{t("将永久删除渠道投递明细和尝试记录。收件箱中的通知和发送回执会保留。")}</p><Failure message={remove.error} />
    </Confirm>}
  </>;
}

export function Messages({ api, navigate, outcome }: { api: Api; navigate: Navigate; outcome: Outcome }) {
  const t = useT();
  const compact = useIsWithinBreakpoints(["xs", "s"]);
  const list = usePage<MessageDetail>(api, outcome === "all" ? "/messages" : `/messages?outcome=${outcome}`);
  return <>
    <PageTitle title={t("投递记录")} browserTitle={historyTitle(outcome, t)} action={<>
      <EuiButtonGroup legend={t("筛选投递记录")} buttonSize="m"
        options={[{ id: "all", label: t("全部") }, { id: "pending", label: t("处理中") }, { id: "failed", label: t(compact ? "失败" : "仅失败") }]}
        idSelected={outcome}
        onChange={(id) => navigate(historyPaths[id === "pending" || id === "failed" ? id : "all"])} />
      {compact
        ? <EuiButtonIcon iconType="refresh" size="m" aria-label={t("刷新")} onClick={list.reload} isLoading={list.fetching} />
        : <EuiButton iconType="refresh" onClick={list.reload} isLoading={list.fetching}>{t("刷新")}</EuiButton>}
    </>} />
    <Failure message={list.error} retry={list.reload} />
    {list.loading ? <Progress /> : list.items.length ? <div className="data-surface">
      <MessageTable api={api} onDeleted={list.reload} items={list.items} navigate={navigate} outcome={outcome} />
      <More next={list.next} busy={list.busy || list.fetching} load={() => void list.loadMore()} />
    </div> : !list.error && (outcome !== "all"
      ? <Empty title={outcome === "pending" ? t("没有正在处理的消息") : t("没有失败记录")}
          description={outcome === "pending" ? t("排队、发送和等待重试的消息会显示在这里。") : t("已取消或仍在重试的投递不计入失败。")}
          action={<EuiButton onClick={() => navigate(historyPaths.all)}>{t("全部记录")}</EuiButton>} />
      : <Empty title={t("暂无投递记录")} description={t("发出的通知会在这里显示状态和发送尝试。")} action={<EuiButton onClick={() => navigate("/admin/send")}>{t("发送通知")}</EuiButton>} />)}
  </>;
}

function DeliveryAudio({ path }: { path: string }) {
  const t = useT();
  const [failed, setFailed] = useState(false);
  const audio = useRef<HTMLAudioElement>(null);
  return <div className="delivery-audio">
    <audio ref={audio} controls preload="none" src={path} aria-label={t("播放语音通知")}
      onEnded={(event) => {
        event.currentTarget.load();
        void fetch(`${path}/played`, { method: "POST", redirect: "error", keepalive: true }).catch(() => undefined);
      }}
      onError={() => setFailed(true)} onPlaying={() => setFailed(false)} />
    {failed && <EuiButtonEmpty size="s" iconType="refresh" onClick={() => {
      const player = audio.current;
      player?.load();
      void player?.play().catch(() => setFailed(true));
    }}>{t("语音播放失败，重试")}</EuiButtonEmpty>}
  </div>;
}

export function MessageView({ api, id, navigate, outcome }: { outcome: Outcome; api: Api; id: string; navigate: Navigate }) {
  const t = useT();
  const date = useDate();
  const data = useResource<MessageDetail>(api, `/messages/${segment(id)}`);
  const pending = data.data && (!["success", "failed", "dead", "cancelled"].includes(data.data.status)
    || data.data.deliveries?.some((entry) => ["pending", "sending", "waiting"].includes(entry.status)));
  useEffect(() => {
    if (!pending || data.fetching) return;
    const timer = setTimeout(data.reload, 5000);
    return () => clearTimeout(timer);
  }, [pending, data.data, data.error, data.fetching, data.reload]);
  const detail = data.data;
  const path = detail?.audio_path;
  const audio = path && /^\/v1\/speech\/audio\/[A-Za-z0-9_-]{43}\.mp3$/.test(path) ? path : undefined;
  const text = detail?.message.body ?? "";
  const [firstLine] = text.split("\n\n", 1);
  const body = audio && firstLine.startsWith("https://") && firstLine.endsWith(audio)
    ? text.slice(firstLine.length + 2) : text;

  return <>
    <EuiButtonEmpty iconType="chevronSingleLeft" flush="left" size="s" onClick={() => navigate(historyPaths[outcome])}>{historyTitle(outcome, t)}</EuiButtonEmpty>
    <PageTitle title={detail?.message?.title || t("投递详情")} browserTitle={t("投递详情")} action={<>
      <EuiButton onClick={data.reload} isLoading={data.fetching} iconType="refresh">{t("刷新")}</EuiButton>
      {detail && <ReplayNotification api={api} item={detail} navigate={navigate} />}
    </>} />
    <Failure message={data.error} retry={data.error ? data.reload : undefined} />
    {data.loading && <Progress />}
    {detail && <>
      <section className="detail-intro">
        <div className="detail-meta"><MessageStatus value={detail.status} /><span>{destination(detail, t)}</span><time dateTime={new Date(detail.created_at).toISOString()}>{date(detail.created_at)}</time>{!!detail.message.tags?.length && <Tags values={detail.message.tags} />}</div>
        {body && <pre className="message-body">{body}</pre>}
        {audio && <DeliveryAudio key={audio} path={audio} />}
        <code className="message-id">{detail.id}</code>
      </section>
      <section className="stack">
        <div className="section-header"><h2>{t("投递结果")}</h2></div>
        {!!detail.inbox_deliveries && <EuiCallOut size="s" color="success" iconType="checkCircleFill"
          title={detail.inbox_recipient ? t("已存入 {name} 的个人收件箱", { name: detail.inbox_recipient })
            : detail.inbox_deliveries === 1 ? t("已存入 1 个个人收件箱") : t("已存入 {count} 个个人收件箱", { count: detail.inbox_deliveries })} />}
        {detail.deliveries?.length ? detail.deliveries.map((delivery) => <Delivery key={delivery.id} delivery={delivery} />)
          : !detail.inbox_deliveries && <Empty title={t("暂无渠道尝试")} description={pending ? t("任务进入发送阶段后，会显示具体账号和尝试结果。") : undefined} />}
      </section>
    </>}
  </>;
}

function Delivery({ delivery }: { delivery: DeliveryRecord }) {
  const channelName = useChannelName();
  const t = useT();
  const date = useDate();
  const id = useId();
  return <article className="delivery">
    <EuiAccordion id={id} initialIsOpen={delivery.status !== "success"} buttonContent={<span className="delivery-label">
      <strong>{delivery.account_name || channelName(delivery.channel)}</strong>
      {delivery.account_name ? <span>{channelName(delivery.channel)}</span> : <code>{delivery.account_id}</code>}
    </span>} extraAction={<Status value={delivery.status === "pending" && delivery.next_retry_at != null ? "waiting" : delivery.status} />}>
      <div className="stack inset">
        {delivery.account_name && <EuiText size="s" color="subdued"><p>{t("账号 ID")} <code>{delivery.account_id}</code></p></EuiText>}
        {delivery.next_retry_at && <EuiText size="s" color="subdued"><p>{t("下次重试 {time}", { time: date(delivery.next_retry_at) })}</p></EuiText>}
        {delivery.attempts?.length ? <EuiBasicTable tableCaption={t("{channel} 发送尝试", { channel: channelName(delivery.channel) })} items={delivery.attempts} columns={[
          { field: "n", name: t("次数"), width: "60px" }, { field: "started_at", name: t("开始"), render: date },
          { field: "latency", name: t("耗时"), render: (value: number | null) => value == null ? "—" : `${value} ms` },
          { name: t("结果"), render: (attempt: Attempt) => attempt.error_code || attempt.error_msg ? <span className="attempt-error"><code>{attempt.error_code}</code> {attempt.error_msg}</span>
            : attempt.finished_at ? t("成功") : t("处理中") },
        ]} /> : <EuiText size="s" color="subdued"><p>{t("暂无尝试。")}</p></EuiText>}
      </div>
    </EuiAccordion>
  </article>;
}

function withSelection(value: string, label: string, options: { value: string; text: string }[]) {
  if (!value || options.some((option) => option.value === value)) return options;
  return [...options, { value, text: label, disabled: true }];
}

export function Send({ api, session, navigate }: { api: Api; session: SendSession; navigate: Navigate }) {
  const channelName = useChannelName();
  const t = useT();
  const routes = usePage<string>(api, "/route-names");
  const topics = usePage<Topic>(api, "/topics");
  const channels = useResource<Page<Channel>>(api, "/channels");
  const accounts = usePage<Account>(api, "/accounts");
  const { draft, busy, receipt, error } = useSyncExternalStore(session.subscribe, session.snapshot);
  const { inbox, devices, speech, recipient, topic, route, channel, account, message, tags, url, attachment, callback, extra,
    templateEnabled, templateId, templateVariables } = draft;
  const templateName = useTemplateName();
  const sourceControl = useId();
  const useTemplate = !inbox && templateEnabled;
  const templates = usePage<NotificationTemplate>(api, useTemplate ? "/templates" : undefined);
  const listedTemplate = templates.items.find((item) => item.id === templateId);
  const templatePath = useTemplate && templateId && !templates.loading && !listedTemplate ? `/templates/${segment(templateId)}` : undefined;
  const templateLookup = useResource<NotificationTemplate>(api, templatePath);
  const selectedTemplate = listedTemplate ?? (templateLookup.path === templatePath && !templateLookup.error ? templateLookup.data : undefined);
  const reloadTemplates = () => { templates.reload(); templateLookup.reload(); };
  const refreshTemplate = useTemplate && error instanceof ApiError
    && ["template_not_found", "invalid_template_variables"].includes(error.code ?? "");
  const visibleTemplates = selectedTemplate && !listedTemplate ? [...templates.items, selectedTemplate] : templates.items;
  const templateError = templates.error ?? (templatePath && templateLookup.path === templatePath ? templateLookup.error : undefined);
  const sourceManual = `${sourceControl}-manual`;
  const sourceTemplate = `${sourceControl}-template`;
  const clients = usePage<import("../api").PairedClient>(api, devices ? "/auth/paired-clients" : undefined);
  const users = usePage<User>(api, inbox && !devices ? "/users" : undefined);

  const [password, setPassword] = useState("");
  const [adding, setAdding] = useState(false);
  const task = useMutation();
  const advanced = useId();
  const mounted = useRef(false);
  useEffect(() => {
    mounted.current = true;
    return () => { mounted.current = false; };
  }, []);

  const listedTopic = topics.items.find((item) => item.name === topic);
  const topicPath = topic && !topics.loading && !listedTopic ? `/topics/${segment(topic)}` : undefined;
  const topicLookup = useResource<Topic>(api, topicPath);
  const selectedTopic = listedTopic ?? (topicLookup.path === topicPath ? topicLookup.data : undefined);
  const listedAccount = accounts.items.find((item) => item.id === account);
  const accountPath = account && !accounts.loading && !listedAccount ? `/accounts/${segment(account)}` : undefined;
  const accountLookup = useResource<Account>(api, accountPath);
  const selectedAccount = listedAccount ?? (accountLookup.path === accountPath ? accountLookup.data : undefined);

  const catalog = (channels.data?.items ?? []).filter(channelAvailable);
  const channelIds = new Set(catalog.map((item) => item.id));
  const knownAccounts = selectedAccount && !listedAccount ? [...accounts.items, selectedAccount] : accounts.items;
  const availableAccounts = knownAccounts.filter((item) => item.enabled && channelIds.has(item.channel));
  const accountsComplete = !!channels.data && !channels.error && !accounts.loading && !accounts.error && !accounts.next;
  const availableChannels = catalog.filter((item) => availableAccounts.some((entry) => entry.channel === item.id));
  const choices = availableAccounts.filter((item) => !channel || item.channel === channel);
  const availableTopics = topics.items.filter((item) => item.enabled);
  if (selectedTopic?.enabled && !listedTopic) availableTopics.push(selectedTopic);
  const resolvingAccount = !!accountPath && (accountLookup.path !== accountPath || accountLookup.loading);
  const resolvingTopic = !!topicPath && (topicLookup.path !== topicPath || topicLookup.loading);
  const noAccounts = accountsComplete && !availableAccounts.length && !resolvingAccount;
  const fallback = useResource<Policy>(api, noAccounts && !inbox && !topic && !route ? "/default-route" : undefined);
  const noExternalTarget = noAccounts && !fallback.data?.targets?.some(item => item.channel === "inbox");
  const invalidTarget = (!!account && !choices.some((item) => item.id === account)) ||
    (!!channel && !availableChannels.some((item) => item.id === channel)) || (!!topic && !selectedTopic?.enabled);
  const blocked = inbox ? !recipient.length : (!route && (invalidTarget || (!topic && noExternalTarget))) || (useTemplate && !selectedTemplate);
  const resourceError = devices ? clients.error : inbox ? users.error : routes.error ?? topics.error ?? channels.error ?? accounts.error
    ?? (accountPath && accountLookup.path === accountPath ? accountLookup.error : undefined)
    ?? (topicPath && topicLookup.path === topicPath ? topicLookup.error : undefined);
  const destination = devices ? "devices" : inbox ? "inbox" : route ? `route:${route}` : topic ? `topic:${topic}` : "channels";

  return <>
    <PageTitle title={t("发送通知")} />
    <form className="compose-form form-surface stack" onSubmit={(event) => {
      event.preventDefault();
      if (blocked || busy) return;
      void task.run(async () => {
        const manual = { title: message.title.trim(), body: message.body, format: message.format };
        let result: Receipt | undefined;
        if (inbox) {
          const username = devices ? { clients: recipient } : recipient.length === 1 ? recipient[0] : recipient;
          result = await session.submit(JSON.stringify({ recipient: username, payload: manual, speech }), (key) => speech
            ? api.sendSpeech({ destination: { kind: "inbox", username }, message: manual }, key)
            : api.sendInbox(username, manual, key));
        } else {
          const payload: Publish = useTemplate && selectedTemplate ? {
            template_id: selectedTemplate.id,
            variables: Object.fromEntries(selectedTemplate.variables.map((name) => [
              name, Object.hasOwn(templateVariables, name) ? templateVariables[name] : "",
            ])),
          } : manual;
          if (speech) payload.speech = true;
          payload.tags = split(tags);
          payload.url = url || undefined;
          payload.attachments = attachment ? [{ url: attachment }] : undefined;
          if (!route) payload.channels = account ? [{ account_id: account }] : channel ? [{ channel }] : undefined;
          payload.callback_url = callback || undefined;
          payload.extras = extra.trim() ? object(extra) : undefined;
          result = await session.submit(JSON.stringify({ topic, route, payload }), (key) => api.send(topic || undefined,
            { ...payload, topic_password: topic && password ? password : undefined }, key, route));
        }
        if (result && mounted.current) {
          session.acknowledgeReceipt();
          navigate(`/admin/messages/${segment(result.message_id)}`);
        }
      });
    }}>
      <Failure message={task.error ?? (error ? errorMessage(error) : undefined)} retry={refreshTemplate ? reloadTemplates : undefined} />
      <Failure message={resourceError} retry={() => {
        if (inbox) (devices ? clients : users).reload();
        else { routes.reload(); accounts.reload(); topics.reload(); channels.reload(); accountLookup.reload(); topicLookup.reload(); }
      }} />
      {receipt && <EuiCallOut size="s" color="success" title={t("上次通知已提交")}>
        <EuiButtonEmpty size="xs" flush="left" onClick={() => { session.acknowledgeReceipt(); navigate(`/admin/messages/${segment(receipt.message_id)}`); }}>{t("查看投递结果")}</EuiButtonEmpty>
      </EuiCallOut>}
      <EuiFormRow label={t("发送到")} fullWidth>
        <EuiSelect fullWidth value={destination} onChange={(event) => {
          const value = event.target.value;
          session.edit({ inbox: value === "inbox" || value === "devices", devices: value === "devices", recipient: [], route: value.startsWith("route:") ? value.slice(6) : "", topic: value.startsWith("topic:") ? value.slice(6) : "" });
          setPassword("");
          task.clear();
        }} options={withSelection(destination, route || topic, [
          { value: "channels", text: t("渠道账号") }, { value: "inbox", text: t("个人收件箱") }, { value: "devices", text: t("已配对客户端") },
          ...routes.items.map((name) => ({ value: `route:${name}`, text: t("路由 · {name}", { name }) })),
          ...availableTopics.map(({ name }) => ({ value: `topic:${name}`, text: t("主题 · {name}", { name }) })),
        ])} />
      </EuiFormRow>
      {inbox && <InboxUsers devices={devices} users={devices ? clients : users} value={recipient} byName={!devices} update={recipient => session.edit({ recipient })} />}
      {!inbox && <>
        {routes.next && <EuiButtonEmpty size="xs" onClick={() => void routes.loadMore()}>{t("加载更多路由")}</EuiButtonEmpty>}
        {topics.next && <EuiButtonEmpty size="xs" onClick={() => void topics.loadMore()}>{t("加载更多主题")}</EuiButtonEmpty>}
      </>}
      {!inbox && !route && <>
        {selectedTopic?.protected && <EuiFormRow label={t("主题密码（如需要）")} fullWidth>
          <EuiFieldPassword type="password" fullWidth value={password} onChange={(event) => setPassword(event.target.value)} />
        </EuiFormRow>}
        <div className="form-grid">
          <EuiFormRow label={t("渠道")} fullWidth><EuiSelect fullWidth value={channel} onChange={(event) => session.edit({ channel: event.target.value, account: "" })}
            options={withSelection(channel, channelName(channel), [{ value: "", text: t("跟随策略") }, ...availableChannels.map(({ id, display_name }) => ({ value: id, text: channelName(id, display_name) }))])} /></EuiFormRow>
          <EuiFormRow label={t("账号")} fullWidth><EuiSelect fullWidth value={account} onChange={(event) => session.edit({ account: event.target.value })}
            options={withSelection(account, selectedAccount?.name ?? account, [{ value: "", text: t("跟随策略") }, ...choices.map(({ id, name }) => ({ value: id, text: name }))])} /></EuiFormRow>
        </div>
        {accounts.next && <EuiButtonEmpty size="xs" onClick={() => void accounts.loadMore()}>{t("加载更多账号")}</EuiButtonEmpty>}
        {!topic && noExternalTarget && <EuiCallOut size="s" iconType="iInCircle" title={t(knownAccounts.length ? "渠道账号当前不可用" : "添加第一个接收账号")}>
          <p>{t("添加账号即可通过渠道发送，也可以直接发到个人收件箱。")}</p>
          <div className="row-actions">
            <EuiButtonEmpty flush="left" size="s" onClick={() => { session.edit({ inbox: true, topic: "" }); setPassword(""); task.clear(); }}>{t("发到个人收件箱")}</EuiButtonEmpty>
            {!!catalog.length && <EuiButtonEmpty flush="left" size="s" onClick={() => setAdding(true)}>{t("新增渠道账号")}</EuiButtonEmpty>}
            {!!knownAccounts.length && <EuiButtonEmpty size="s" onClick={() => navigate("/admin/accounts")}>{t("管理账号")}</EuiButtonEmpty>}
            {!catalog.length && <EuiButtonEmpty flush="left" size="s" onClick={() => navigate("/admin/channels")}>{t("管理渠道插件")}</EuiButtonEmpty>}
          </div>
        </EuiCallOut>}
        {invalidTarget && !topics.loading && !accounts.loading && !channels.loading && !resolvingAccount && !resolvingTopic &&
          <EuiCallOut size="s" color="warning" title={t("所选目标已不可用，请重新选择。")} />}
      </>}
      {!inbox && <EuiFormRow label={t("消息来源")} fullWidth>
        <EuiButtonGroup legend={t("消息来源")} buttonSize="s" isFullWidth
          options={[{ id: sourceManual, label: t("手写内容") }, { id: sourceTemplate, label: t("套用模板") }]}
          idSelected={useTemplate ? sourceTemplate : sourceManual}
          onChange={(id) => { session.edit({ templateEnabled: id === sourceTemplate }); task.clear(); }} />
      </EuiFormRow>}
      {useTemplate ? <>
        <EuiFormRow label={t("选择模板")} fullWidth>
          <EuiSelect fullWidth value={templateId} isLoading={templates.loading}
            options={withSelection(templateId, templateId, [{ value: "", text: t("请选择") },
              ...visibleTemplates.map((item) => ({
                value: item.id,
                text: item.builtin ? templateName(item) : t("{name}（{visibility}）", {
                  name: templateName(item), visibility: t(item.shared ? "共享" : "仅自己"),
                }),
              })),
            ])}
            onChange={(event) => {
              session.edit({ templateId: event.target.value, templateVariables: {} });
              task.clear();
            }} />
        </EuiFormRow>
        <div className="row-actions">
          <EuiButtonEmpty size="xs" flush="left" onClick={() => navigate("/admin/templates")}>{t("管理模板")}</EuiButtonEmpty>
          {templates.next && <EuiButtonEmpty size="xs" isLoading={templates.busy}
            onClick={() => void templates.loadMore()}>{t("加载更多模板")}</EuiButtonEmpty>}
        </div>
        <Failure message={templateError} retry={reloadTemplates} />
        {!!selectedTemplate?.variables.length && <fieldset className="target-row stack">
          <legend>{t("模板变量")}</legend>
          {selectedTemplate.variables.map((name) => <EuiFormRow key={name} label={name} fullWidth>
            <EuiTextArea fullWidth rows={2} value={Object.hasOwn(templateVariables, name) ? templateVariables[name] : ""}
              onChange={(event) => session.edit({ templateVariables: { ...templateVariables, [name]: event.target.value } })} />
          </EuiFormRow>)}
        </fieldset>}
      </> : <Composer message={message} update={(message) => session.edit({ message })} />}
      <EuiFormRow fullWidth helpText={speech ? t("使用服务器保存的模型和音色。") : undefined}>
        <EuiSwitch label={t("发送语音通知")} checked={speech}
          disabled={busy} onChange={(event) => session.edit({ speech: event.target.checked })} />
      </EuiFormRow>
      {!inbox && <EuiAccordion id={advanced} initialIsOpen={!!(tags || url || attachment || callback || extra)} buttonContent={t("链接、标签与投递回调")}>
        <div className="stack inset">
          <EuiFormRow label={t("消息标签")} fullWidth><EuiFieldText fullWidth value={tags} onChange={(event) => session.edit({ tags: event.target.value })} /></EuiFormRow>
          <EuiFormRow label={t("跳转链接")} fullWidth><EuiFieldText fullWidth type="url" value={url} onChange={(event) => session.edit({ url: event.target.value })} /></EuiFormRow>
          <EuiFormRow label={t("附件地址")} fullWidth><EuiFieldText fullWidth type="url" value={attachment} onChange={(event) => session.edit({ attachment: event.target.value })} /></EuiFormRow>
          <EuiFormRow label={t("回调地址")} fullWidth><EuiFieldText fullWidth type="url" value={callback} onChange={(event) => session.edit({ callback: event.target.value })} /></EuiFormRow>
          <JsonInput label={t("渠道专属参数")} value={extra} set={(extra) => session.edit({ extra })} help={t("填写 JSON 对象，例如企业微信图片或飞书卡片。")} />
        </div>
      </EuiAccordion>}
      {!inbox && topic && (channel || account) && <EuiCallOut size="s" color="warning" title={t("显式目标将覆盖主题默认目标。")} />}
      <div className="form-actions"><EuiButton type="submit" fill iconType="play" disabled={blocked} isLoading={busy}>{t("发送通知")}</EuiButton></div>
    </form>
    {adding && <AccountEditor api={api} channels={catalog} close={() => setAdding(false)} onDone={(created) => {
      if (created.enabled) session.edit({ channel: created.channel, account: created.id });
      setAdding(false);
      accounts.reload();
    }} />}
  </>;
}
