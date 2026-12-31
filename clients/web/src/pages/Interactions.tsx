import { useId, useRef, useState } from "react";
import { EuiBadge, EuiBasicTable, EuiButton, EuiButtonEmpty, EuiFieldText, EuiFormRow, EuiSelect, EuiTextArea } from "@elastic/eui";
import { type Api, segment } from "../api";
import { AnswerSummary, Fields, type Question, states } from "../components/Answer";
import { Confirm, Drawer, Failure, More, PageTitle, useDate } from "../components/Common";
import { usePluginRoutes } from "../components/PluginRoutes";
import { useT } from "../preferences";
import { useMutation, usePage } from "../resources";

type Sent = Question & { recipient: string; delivery_status?: string; route_message_id?: string };

function Composer({ api, source, close }: { api: Api; source?: Sent; close: (sent?: boolean) => void }) {
  const t = useT();
  const form = useId();
  const mutation = useMutation();
  const [recipient, to] = useState(source?.recipient ?? "");
  const [title, subject] = useState(source?.title ?? "");
  const [body, edit] = useState(source?.body ?? "");
  const [destination, route] = useState("");
  const routes = usePluginRoutes(api, true, destination);
  const [expires, expiry] = useState(3600);
  const [kind, select] = useState(source ? "form" : "mcd");
  const [examples, change] = useState<Record<string, string>>({
    mcd: `:::buttons\n- [${t("同意")}](yes)\n- [${t("拒绝")}](no)\n:::`,
    jsonforms: JSON.stringify({ schema: { type: "object", required: ["decision"], properties: {
      decision: { type: "string", title: t("选择操作"), enum: [t("同意"), t("拒绝")], format: "radio" },
      note: { type: "string", title: t("备注"), format: "textarea", showIf: { field: "decision", equals: t("拒绝") } },
    } } }, null, 2), form: JSON.stringify(source?.form, null, 2),
  });
  const attempt = useRef<{key:string; content:string}>(undefined);
  return <Drawer title={t("新建问询")} close={() => { if (!mutation.busy) close(); }} footer={<EuiButton fill type="submit" form={form} isLoading={mutation.busy} disabled={!recipient.trim() || !title.trim() || !examples[kind].trim()}>{t("发送问询")}</EuiButton>}>
    <form id={form} className="stack" onSubmit={event => {
      event.preventDefault();
      void mutation.run(async () => {
        let definition: unknown = examples[kind];
        if (kind !== "mcd") {
          try { definition = JSON.parse(examples[kind]); } catch { throw new Error(t("请检查表单 JSON 格式")); }
        }
        const payload = { recipient: recipient.trim(), title: title.trim(), body, expires_in_seconds: expires, route: routes.route, [kind]: definition };
        const content = JSON.stringify(payload);
        if (attempt.current?.content !== content) attempt.current = {content, key: Array.from(crypto.getRandomValues(new Uint32Array(4))).join("-")};
        await api.submit("/interactions", payload, attempt.current.key);
        close(true);
      });
    }}>
      <Failure message={mutation.error} />
      <EuiFormRow label={t("收件人用户名")} fullWidth><EuiFieldText required fullWidth value={recipient} onChange={e => to(e.target.value)} /></EuiFormRow>
      <EuiFormRow label={t("标题")} fullWidth><EuiFieldText required fullWidth value={title} onChange={e => subject(e.target.value)} /></EuiFormRow>
      <EuiFormRow label={t("正文")} fullWidth><EuiTextArea fullWidth rows={3} value={body} onChange={e => edit(e.target.value)} /></EuiFormRow>
      <div className="form-grid">
        <EuiFormRow label={t("交互方式")}><EuiSelect value={kind} options={[{value:"mcd",text:t("按钮或输入框（MCD）")},{value:"jsonforms",text:"JSON Forms"},...(source ? [{value:"form",text:t("原始表单")}] : [])]} onChange={e => select(e.target.value)} /></EuiFormRow>
        <EuiFormRow label={t("有效期")}><EuiSelect value={expires} options={[{value:600,text:t("10 分钟")},{value:3600,text:t("1 小时")},{value:86400,text:t("24 小时")}]} onChange={e => expiry(Number(e.target.value))} /></EuiFormRow>
      </div>
      <EuiFormRow label={t("表单定义")} fullWidth><EuiTextArea fullWidth required rows={kind === "mcd" ? 5 : 10} value={examples[kind]} onChange={e => change({...examples, [kind]:e.target.value})} /></EuiFormRow>
      <EuiFormRow label={t("额外提醒路由")} fullWidth helpText={destination && t("路由目标将收到标题、正文和登录链接。仅指定收件人可登录回复。需设置 ANSER_PUBLIC_URL。") || undefined}>
        <EuiSelect fullWidth value={destination} options={[{value:"",text:t("仅个人收件箱")},...routes.options]} onChange={e => route(e.target.value)} />
      </EuiFormRow>
      {routes.controls}
    </form>
  </Drawer>;
}

export default function Interactions({api}: {api:Api}) {
  const t = useT();
  const date = useDate();
  const [filter, choose] = useState("");
  const page = usePage<Sent>(api, `/interactions${filter ? `?status=${filter}` : ""}`);
  const [open, show] = useState<Sent>();
  const [compose, setCompose] = useState<Sent | true>();
  const [confirm, ask] = useState<"cancel" | "link">();
  const [link, setLink] = useState<{url:string; expires:number}>();
  const [copied, copy] = useState(false);
  const mutation = useMutation();
  const close = () => { show(undefined); setLink(undefined); copy(false); mutation.clear(); };
  return <section className="stack">
    <PageTitle title={t("交互问询")} description={t("从当前账号发出的问询。收到的问询请在个人收件箱处理。")}
      action={<EuiButton fill iconType="plusCircle" onClick={() => setCompose(true)}>{t("新建问询")}</EuiButton>} />
    <div className="task-toolbar">
      <EuiSelect aria-label={t("问询状态")} value={filter} onChange={e => choose(e.target.value)} options={[{value:"",text:t("全部")},...Object.entries(states).map(([value,name]) => ({value,text:t(name)}))]} />
      <EuiButtonEmpty iconType="refresh" onClick={page.reload}>{t("刷新")}</EuiButtonEmpty>
    </div>
    <Failure message={page.error} retry={page.reload} />
    <EuiBasicTable<Sent> rowHeader="title" tableCaption={t("交互问询")} items={page.items} itemId="id" loading={page.loading} columns={[
      {field:"title",name:t("标题"),render:(title:string,item:Sent) => <EuiButtonEmpty size="xs" onClick={() => show(item)}>{title}</EuiButtonEmpty>},
      {field:"recipient",name:t("收件人用户名")},
      {field:"status",name:t("状态"),render:(status:Sent["status"]) => <EuiBadge color={status === "pending" ? "primary" : status === "answered" ? "success" : "default"}>{t(states[status])}</EuiBadge>},
      {field:"created_at",name:t("创建时间"),render:date},{field:"expires_at",name:t("截止时间"),render:date},
    ]} />
    <More next={page.next} load={() => void page.loadMore()} busy={page.busy} />
    {compose && <Composer api={api} source={compose === true ? undefined : compose} close={sent => {setCompose(undefined); if (sent) {choose(""); page.reload();}}} />}
    {open && <Drawer title={open.title} close={close} footer={<div className="row-actions">
      <EuiButtonEmpty onClick={() => { close(); setCompose(open); }}>{t("复制为新问询")}</EuiButtonEmpty>
      {open.status === "pending" && <><EuiButtonEmpty color="danger" onClick={() => ask("cancel")}>{t("取消问询")}</EuiButtonEmpty>
        <EuiButton onClick={() => ask("link")}>{t("生成临时链接")}</EuiButton></>}
    </div>}><div className="stack">
      <div>{open.recipient} · {t(states[open.status])}</div>
      <p className="question-text">{open.body}</p>
      <AnswerSummary question={open} />
      <details><summary>{t("表单预览")}</summary><div className="question-detail"><Fields form={open.form} busy send={() => undefined} /></div></details>
      <p className="muted">{t("创建时间")} · {date(open.created_at)}<br />{t("截止时间")} · {date(open.expires_at)}
        {(open.replied_at || open.cancelled_at) && <><br />{t(states[open.status])} · {date((open.replied_at || open.cancelled_at)!)}</>}
        {open.route_message_id && <><br />{t("提醒投递")} · <a href={`/admin/messages/${segment(open.route_message_id)}`}>{open.delivery_status || open.route_message_id}</a></>}
      </p>
      {link && <><EuiFormRow fullWidth label={t("临时回复链接")} helpText={`${t("截止时间")} · ${date(link.expires)}`}><EuiFieldText fullWidth readOnly value={link.url} onFocus={e => e.target.select()} /></EuiFormRow>
        <EuiButton onClick={() => void mutation.run(async () => {await navigator.clipboard.writeText(link.url);copy(true);})}>{t(copied ? "已复制" : "复制链接")}</EuiButton></>}
      {!confirm && <Failure message={mutation.error} />}
    </div></Drawer>}
    {open && confirm && <Confirm title={open.title} busy={mutation.busy} label={t(confirm === "link" ? "生成临时链接" : "取消问询")} close={() => { ask(undefined); mutation.clear(); }} confirm={() => void mutation.run(async () => {
      const result = await api.write<{fragment:string; expires_at:number}>(`/interactions/${segment(open.id)}/${confirm}`, "POST");
      if (confirm === "link") { setLink({url:`${location.origin}/login${result.fragment}`, expires:result.expires_at}); copy(false); }
      else {close();page.reload();}
      ask(undefined);
    })}><p>{t(confirm === "link" ? "持有链接的人无需登录即可查看并回复一次，最长有效 15 分钟。新链接将使旧链接失效。" : "取消后将不再接受回复，已发出的提醒无法撤回。")}</p><Failure message={mutation.error} /></Confirm>}
  </section>;
}
