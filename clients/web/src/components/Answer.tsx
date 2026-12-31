import { useEffect, useId, useState } from "react";
import { EuiBadge, EuiButton, EuiCheckbox, EuiFieldText, EuiFormRow, EuiRadio, EuiSelect, EuiTextArea } from "@elastic/eui";
import { type Api, ApiError, errorMessage, segment } from "../api";
import { useT } from "../preferences";
import { useMutation } from "../resources";
import { Failure, Progress, useDate } from "./Common";

export const states = { pending: "待回复", answered: "已回答", cancelled: "已取消", expired: "已过期" };
type FieldValue = string | number | boolean | string[];
type Field = { type: "string" | "integer" | "number" | "array" | "boolean"; title?: string; description?: string;
  group?: string; enum?: string[]; items?: { enum: string[] }; format?: "radio" | "textarea" | "date" | "time";
  minimum?: number; maximum?: number; minLength?: number; maxLength?: number; showIf?: { field: string; equals: FieldValue } };
type Schema = { properties: Record<string, Field>; required?: string[] };
type Option = { label: string; value: string };
type Form = { buttons?: Option[]; select?: { label: string; options: Option[]; submit: string };
  input?: { label: string; multiline: boolean; max_length: number; placeholder?: string; submit: string }; jsonforms?: { schema: Schema } };
type Reply = { kind: "form"; data: Record<string, FieldValue> } | { kind: "action" | "choice"; value: string } | { kind: "text"; text: string };
export type Question = { id: string; inbox_id: number; title: string; body: string; form: Form; status: keyof typeof states; task_id?: string;
  reply?: Reply; guest_reply?: boolean; created_at: number; expires_at: number; replied_at?: number; cancelled_at?: number };

export function AnswerSummary({ question: { form, reply, guest_reply } }: { question: Question }) {
  const t = useT();
  if (!reply) return null;
  const options = reply.kind === "action" ? form.buttons : form.select?.options;
  return <div className="question-text" role="status">
    <strong>{guest_reply ? t("访客回复") : t("回复内容")}</strong>
    {reply.kind === "form" ? Object.entries(reply.data).map(([key, value]) => <div key={key}>
      {form.jsonforms?.schema.properties[key]?.title || key} · {Array.isArray(value) ? value.join(", ") : typeof value === "boolean" ? t(value ? "是" : "否") : String(value)}
    </div>) : <div>{reply.kind === "text" ? reply.text : options?.find(o => o.value === reply.value)?.label ?? reply.value}</div>}
  </div>;
}

type Submit = { busy: boolean; send: (reply: Reply) => void };
function Structured({ schema, busy, send }: Submit & { schema: Schema }) {
  const t = useT();
  const uid = useId();
  const [draft, update] = useState<Record<string, FieldValue>>({});
  const set = (key: string, value: FieldValue) => update(prev => ({ ...prev, [key]: value }));
  const value = (key: string) => {
    const field = schema.properties[key];
    const raw = Object.hasOwn(draft, key) ? draft[key] : undefined;
    if (field.type === "boolean") return Boolean(raw);
    if (raw == null || raw === "" || (Array.isArray(raw) && !raw.length)) return;
    return field.type === "integer" || field.type === "number" ? Number(raw) : raw;
  };
  const fields = Object.entries(schema.properties).filter(([, { showIf }]) => !showIf || JSON.stringify(value(showIf.field)) === JSON.stringify(showIf.equals));
  const data = Object.fromEntries(fields.flatMap(([key]) => { const v = value(key); return v == null ? [] : [[key, v]]; }));
  const required = (key: string) => schema.required?.includes(key) ?? false;
  const valid = fields.every(([key, field]) => {
    const v = value(key);
    if (v == null) return !required(key);
    if (typeof v === "number") return Number.isFinite(v) && (field.type !== "integer" || Number.isSafeInteger(v)) && v >= (field.minimum ?? -Infinity) && v <= (field.maximum ?? Infinity);
    if (typeof v === "string") return (!required(key) || !!v.trim()) && Array.from(v).length >= (field.minLength ?? 0) && Array.from(v).length <= (field.maxLength ?? 4096);
    return true;
  });
  return <form className="stack" onSubmit={event => { event.preventDefault(); if (valid) send({ kind: "form", data }); }}>
    {fields.map(([key, field], i) => {
      const label = (field.title || key) + (required(key) ? " *" : "");
      const id = `${uid}-${key}`;
      const text = { fullWidth: true, value: String(Object.hasOwn(draft, key) ? draft[key] : ""), required: required(key), disabled: busy,
        onChange: (e: { target: { value: string } }) => set(key, e.target.value) };
      const selected = (value(key) ?? []) as string[];
      const numeric = field.type === "integer" || field.type === "number";
      const range = field.minimum != null || field.maximum != null ? `${field.minimum ?? "…"} – ${field.maximum ?? "…"}` : undefined;
      return <div key={key} className="stack">
        {field.group && fields[i-1]?.[1].group !== field.group && <h3>{field.group}</h3>}
        {field.type === "boolean" ? <EuiCheckbox id={id} label={label} disabled={busy} checked={Boolean(value(key))} onChange={e => set(key, e.target.checked)} /> :
          field.items || field.format === "radio" ? <fieldset className="stack"><legend>{label}</legend>
            {field.items ? field.items.enum.map((option, index) => <EuiCheckbox key={option} id={`${id}-${index}`} label={option} disabled={busy} checked={selected.includes(option)}
              onChange={e => set(key, e.target.checked ? [...selected, option] : selected.filter(o => o !== option))} />) :
              field.enum?.map((option, index) => <EuiRadio key={option} id={`${id}-${index}`} name={id} label={option} checked={value(key) === option} disabled={busy} onChange={() => set(key, option)} />)}
          </fieldset> : <EuiFormRow fullWidth label={label} helpText={range}>
            {field.enum ? <EuiSelect {...text} hasNoInitialSelection options={field.enum.map(v => ({ value: v, text: v }))} /> :
              field.format === "textarea" ? <EuiTextArea {...text} rows={3} /> :
              <EuiFieldText {...text} type={numeric ? "number" : field.format || "text"} min={field.minimum ?? undefined} max={field.maximum ?? undefined} step={numeric ? field.type === "integer" ? 1 : "any" : undefined} />}
          </EuiFormRow>}
        {field.description && <p className="muted question-text">{field.description}</p>}
      </div>;
    })}
    <EuiButton fill type="submit" disabled={!valid} isLoading={busy}>{t("提交回复")}</EuiButton>
  </form>;
}

export function Fields({ form, busy, send }: Submit & { form: Form }) {
  const [choice, choose] = useState("");
  const [text, edit] = useState("");
  const input = { fullWidth: true, disabled: busy, value: text, placeholder: form.input?.placeholder ?? undefined, onChange: (e: { target: { value: string } }) => edit(e.target.value) };
  if (form.jsonforms) return <Structured schema={form.jsonforms.schema} busy={busy} send={send} />;
  return <div className="stack">
    {form.buttons?.length ? <div className="answer-actions">{form.buttons.map(({ value, label }) => <EuiButton key={value} disabled={busy} onClick={() => send({kind:"action", value})}>{label}</EuiButton>)}</div> : null}
    {form.select && <><EuiFormRow fullWidth label={form.select.label}><EuiSelect fullWidth hasNoInitialSelection disabled={busy} options={form.select.options.map(o => ({text:o.label,value:o.value}))} value={choice} onChange={e => choose(e.target.value)} /></EuiFormRow>
      <EuiButton fill disabled={busy || !choice} onClick={() => send({kind:"choice", value:choice})}>{form.select.submit}</EuiButton></>}
    {form.input && <><EuiFormRow fullWidth label={form.input.label} helpText={`${Array.from(text).length} / ${form.input.max_length}`}>{form.input.multiline ? <EuiTextArea {...input} /> : <EuiFieldText {...input} />}</EuiFormRow>
      <EuiButton fill disabled={busy || !text.trim() || Array.from(text).length > form.input.max_length} onClick={() => send({kind:"text",text})}>{form.input.submit}</EuiButton></>}
  </div>;
}

export default function Answer({ api, id, token, inline, answered }: { api: Api; id: string; token?: string; inline?: boolean; answered?: () => void }) {
  const t = useT();
  const date = useDate();
  const [item, set] = useState<Question>();
  const [failure, fail] = useState<string>();
  const mutation = useMutation();
  const path = `/answer/${segment(id)}`;
  useEffect(() => {
    const controller = new AbortController();
    const { signal } = controller;
    const request = token ? api.write<Question>(path, "POST", {token}, undefined, signal) : api.read<Question>(path, signal);
    void request.then(data => { if (!signal.aborted) set(data); }, e => { if (!signal.aborted) fail(token && e instanceof ApiError && e.status === 404 ? t("链接已失效或问询已结束。") : errorMessage(e)); });
    return () => controller.abort();
  }, [api, path, token]);
  useEffect(() => {
    if (item?.status !== "pending") return;
    const controller = new AbortController();
    const update = () => {
      if (token || document.hidden || controller.signal.aborted) return;
      void api.read<Question>(path, controller.signal).then(latest => {
        if (!controller.signal.aborted && latest.status !== "pending") {
          set(latest);
          answered?.();
        }
      }).catch(() => undefined);
    };
    document.addEventListener("visibilitychange", update);
    const timer = setTimeout(() => set({...item, status: "expired"}), Math.max(0, item.expires_at - Date.now()));
    return () => {
      clearTimeout(timer);
      controller.abort();
      document.removeEventListener("visibilitychange", update);
    };
  }, [api, item, path, token, answered]);
  if (failure) return <Failure message={failure} />;
  if (!item) return <Progress />;
  return <div className="stack">
    <div className="row-actions"><EuiBadge color={item.status === "pending" ? "primary" : "default"}>{t(states[item.status])}</EuiBadge>
      {item.task_id && <EuiBadge>{t("AI 任务问询")} · {item.task_id.slice(-8)}</EuiBadge>}
      {item.status === "pending" && <span className="muted">{t("截止时间")} · {date(item.expires_at)}</span>}</div>
    {!inline && <><h1>{item.title}</h1>{item.body && <p className="question-text">{item.body}</p>}</>}
    <AnswerSummary question={item} />
    <Failure message={mutation.error} />
    {item.status === "pending" && <Fields form={item.form} busy={mutation.busy} send={reply => void mutation.run(async () => {
      try {
        const result = token ? await api.write<Question>(path, "POST", {token,reply}) : await api.write<Question>(`/inbox/${item.inbox_id}/interaction`, "POST", reply);
        set({...item, ...result});
      } catch (error) {
        if (token && error instanceof ApiError && error.status === 404) {
          fail(t("链接已失效或问询已结束。"));
          return;
        }
        if (token || !(error instanceof ApiError) || error.status !== 409) throw error;
        set(await api.read<Question>(path));
      }
      answered?.();
    })} />}
  </div>;
}
