import { useId, useRef, useState } from "react";
import { EuiBasicTable, EuiBadge, EuiButton, EuiButtonEmpty, EuiComboBox, EuiFieldText, EuiFormRow, EuiSelect, EuiTextArea } from "@elastic/eui";
import { segment, type Api, type ApiKey } from "../api";
import { Confirm, Drawer, Failure, More, useDate } from "../components/Common";
import { useT } from "../preferences";
import { useMutation, usePage } from "../resources";

const states = { pending: "待领取", running: "执行中", completed: "已完成", failed: "失败", cancelled: "已取消" };
const priorities = ["常规", "重要", "紧急"] as const;
type Task = { question_id?:string; priority?: number; due_at?: number; progress?: number; id: string; agent_id: string; title: string; body: string; status: keyof typeof states; result?: string; updated_at: number };

export function AgentTasks({ api, agents }: { api: Api; agents: ReturnType<typeof usePage<ApiKey>> }) {
  const t = useT();
  const date = useDate();
  const tasks = usePage<Task>(api, "/agent-tasks");
  const mutation = useMutation();
  const [cancel, setCancel] = useState<Task>();
  const [ids, select] = useState<string[]>([]);
  const [title, setTitle] = useState("");
  const [body, setBody] = useState("");
  const [priority, setPriority] = useState(0);
  const [due, setDue] = useState("");
  const [filter, setFilter] = useState("");
  const form = useId();
  const [assigning, setAssigning] = useState(false);
  function closeAssignment() {
    if (mutation.busy) return;
    setAssigning(false);
    setTitle(""); setBody(""); select([]); setDue(""); setPriority(0);
  }
  const attempt = useRef<{ content: string; key: string } | undefined>(undefined);
  const label = (id: string) => `${agents.items.find(item => item.id === id)?.name ?? "AI"} · ${id.slice(-8)}`;
  const options = agents.items.filter(item => item.enabled && (!item.expires_at || item.expires_at > Date.now()))
    .map(item => ({ label: label(item.id), value: item.id }));
  return <section className="stack">
    <div className="task-toolbar">
      <EuiFormRow label={t("筛选已加载的任务")}><EuiSelect value={filter} onChange={e => setFilter(e.target.value)} options={[
        { value: "", text: t("全部") }, ...Object.entries(states).map(([value, text]) => ({ value, text: `${t(text)} (${tasks.items.filter(item => item.status === value).length})` })),
      ]} /></EuiFormRow>
      <div className="row-actions">
        <EuiButtonEmpty iconType="refresh" onClick={() => { tasks.reload(); agents.reload(); }}>{t("刷新")}</EuiButtonEmpty>
        <EuiButton fill iconType="plusCircle" disabled={!agents.next && !options.length} onClick={() => { mutation.clear(); setAssigning(true); }}>{t("分派任务")}</EuiButton>
      </div>
    </div>
    {assigning && <Drawer title={t("分派任务")} close={closeAssignment}
      footer={<EuiButton type="submit" form={form} fill isLoading={mutation.busy} disabled={!title.trim() || !ids.length || ids.some(id => !options.some(o => o.value === id))}>{t("分派任务")}</EuiButton>}>
      <form id={form} className="stack" onSubmit={event => {
        event.preventDefault();
        void mutation.run(async () => {
          const data = { agent_ids: ids, title: title.trim(), body, priority, due_at: due ? Date.parse(due) : undefined };
          const content = JSON.stringify(data);
          if (attempt.current?.content !== content) attempt.current = { content, key: Array.from(crypto.getRandomValues(new Uint32Array(4))).join("-") };
          await api.submit("/agent-tasks", data, attempt.current.key);
          attempt.current = undefined;
          setTitle(""); setBody(""); select([]); setDue(""); setPriority(0); setFilter(""); setAssigning(false); tasks.reload();
        });
      }}>
        <Failure message={mutation.error ?? agents.error} />
        <p className="muted">{t("每个 AI 独立领取和回报。外部程序需订阅或轮询，雁字不会自动运行模型。")}</p>
        <div className="form-grid">
          <EuiFormRow label={t("分派给 AI")} fullWidth>
            <EuiComboBox<string> aria-label={t("分派给 AI")} fullWidth options={ids.length >= 100 ? [] : options}
              selectedOptions={ids.map(value => ({ value, label: label(value) }))} onChange={items => select(items.map(item => item.value!))} />
          </EuiFormRow>
          <EuiFormRow label={t("任务标题")} fullWidth><EuiFieldText fullWidth required value={title} onChange={event => setTitle(event.target.value)} /></EuiFormRow>
          <EuiFormRow label={t("优先级")} fullWidth><EuiSelect fullWidth value={priority} options={priorities.map((name, value) => ({ value, text: t(name) }))} onChange={e => setPriority(Number(e.target.value))} /></EuiFormRow>
          <EuiFormRow label={t("截止时间（提醒，不自动取消）")} fullWidth><EuiFieldText type="datetime-local" fullWidth value={due} onChange={e => setDue(e.target.value)} /></EuiFormRow>
        </div>
        <More next={agents.next} busy={agents.busy} load={() => void agents.loadMore()} />
        <EuiFormRow label={t("任务说明")} fullWidth><EuiTextArea fullWidth rows={3} value={body} onChange={event => setBody(event.target.value)} /></EuiFormRow>
      </form>
    </Drawer>}
    <Failure message={tasks.error} retry={tasks.reload} />
    <div className="data-surface">
      <EuiBasicTable<Task> rowHeader="title" tableCaption={t("AI 任务收件箱")} items={tasks.items.filter(item => !filter || item.status === filter)} itemId="id" loading={tasks.loading} columns={[
        { field: "title", name: t("任务标题"), render: (title: string, task: Task) => <details><summary>{title}</summary>
          <div style={{ whiteSpace: "pre-wrap", overflowWrap: "anywhere" }}>{task.body}<hr />{task.result}<br />{task.id}</div></details> },
        { name: t("优先级"), render: (task: Task) => <>{t(priorities[task.priority ?? 0])}
          {task.due_at && <div><EuiBadge color={task.due_at < Date.now() && ["pending", "running"].includes(task.status) ? "danger" : "default"}>{date(task.due_at)}</EuiBadge></div>}</> },
        { field: "agent_id", name: "AI", render: label },
        { field: "status", name: t("状态"), render: (status: Task["status"], task: Task) => task.question_id ? <EuiButtonEmpty size="xs" href={`/login#answer/${segment(task.question_id)}`}>{t("等待人工回复")}</EuiButtonEmpty> : <EuiBadge color={status === "failed" ? "danger" : status === "completed" ? "success" : "default"}>{t(states[status])}{status === "running" && task.progress !== undefined ? ` · ${task.progress}%` : ""}</EuiBadge> },
        { field: "updated_at", name: t("更新时间"), render: date },
        { name: t("操作"), render: (task: Task) => ["failed", "cancelled"].includes(task.status) ? <EuiButtonEmpty size="xs" disabled={mutation.busy} onClick={() => {
          setTitle(task.title); setBody(task.body); setPriority(task.priority ?? 0); select([]);
          mutation.clear(); setAssigning(true);
        }}>{t("重新分派")}</EuiButtonEmpty> : ["pending", "running"].includes(task.status) && <EuiButtonEmpty size="xs" color="danger" onClick={() => { mutation.clear(); setCancel(task); }}>{t("取消")}</EuiButtonEmpty> },
      ]} />
    </div>
    <More next={tasks.next} busy={tasks.busy} load={() => void tasks.loadMore()} />
    {cancel && <Confirm title={cancel.title} label={t("取消任务")} close={() => setCancel(undefined)} busy={mutation.busy} confirm={() => void mutation.run(async () => {
      await api.write(`/agent-tasks/${segment(cancel.id)}/cancel`, "POST"); setCancel(undefined); tasks.reload();
    })}><p>{t("取消会拒绝后续回报，无法停止外部程序。")}</p><Failure message={mutation.error} /></Confirm>}
  </section>;
}
