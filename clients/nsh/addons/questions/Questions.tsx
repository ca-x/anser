import type { AnserExtensions, UI } from "../api";
import { signal, Text, View } from "nsh";
import { t } from "nsh/i18n";
import type { QuestionSchema } from "../../contracts";

export function QuestionFields(props: {
  ui: UI;
  schema: QuestionSchema;
  busy: boolean;
  submit: (data: Record<string, unknown>) => void;
}) {
  const { Action, Choice, Field, Hint, Toggle } = props.ui;
  const schema = props.schema;
  const keys = Object.keys(schema.properties);
  const state = signal<Record<string, unknown>>({});
  const set = (key: string, value: unknown) => state.update(prev => ({ ...prev, [key]: value }));
  const value = (name: string) => {
    const f = schema.properties[name];
    const raw = Object.prototype.hasOwnProperty.call(state(), name) ? state()[name] : undefined;
    if (f.type === "boolean") return raw ?? false;
    if (raw == null || raw === "" || (Array.isArray(raw) && !raw.length)) return undefined;
    return f.type === "number" || f.type === "integer" ? Number(raw) : raw;
  };
  const visible = (key: string) => {
    const when = schema.properties[key].showIf;
    return !when || value(when.field) === when.equals;
  };
  const data = () => Object.fromEntries(keys.filter(key => visible(key) && value(key) !== undefined).map(key => [key, value(key)]));
  const valid = () => keys.every(key => {
    if (!visible(key)) return true;
    const f = schema.properties[key];
    const v = value(key);
    if (v == null) return !schema.required.includes(key);
    if (typeof v === "string" && !v.trim() && schema.required.includes(key)) return false;
    if (typeof v === "number") return Number.isFinite(v) && (f.type !== "integer" || Number.isSafeInteger(v)) && v >= (f.minimum ?? -Infinity) && v <= (f.maximum ?? Infinity);
    return typeof v !== "string" || (Array.from(v).length >= (f.minLength ?? 0) && Array.from(v).length <= (f.maxLength ?? 4096));
  });
  return <View class="gap-3">
    <Each of={keys} key={key => key}>{name => {
      const key = name();
      const field = schema.properties[key];
      const label = (field.title || key) + (schema.required.includes(key) ? " *" : "");
      const selected = () => (value(key) ?? []) as string[];
      const input = () => {
        if (field.type === "boolean") return <Toggle label={label} checked={Boolean(value(key))} disabled={props.busy} onChange={next => set(key, next)} />;
        if (field.items) return <View class="gap-1"><Text class="text-sm font-semibold text-foreground">{label}</Text>
          <Each of={field.items.enum} key={v => v}>{option => <Toggle label={option()} checked={selected().includes(option())} disabled={props.busy}
            onChange={yes => set(key, yes ? [...selected(), option()] : selected().filter(v => v !== option()))} />}</Each></View>;
        if (field.enum) return <Choice label={label} value={(value(key) ?? null) as string | null} disabled={props.busy}
          items={field.enum.map(v => ({ title: v, value: v }))} onChange={next => set(key, next)} />;
        return <Field label={label} value={String(state()[key] ?? "")} disabled={props.busy} multiline={field.format === "textarea"}
          placeholder={field.format === "date" ? "YYYY-MM-DD" : field.format === "time" ? "HH:MM" : undefined}
          hint={field.minimum != null || field.maximum != null ? `${field.minimum ?? "…"} – ${field.maximum ?? "…"}` : undefined}
          testID={`question-${key}`} onChange={next => set(key, next)} />;
      };
      return <If when={visible(key)}>{() => <View class="gap-1">
        <If when={field.group && field.group !== schema.properties[keys[keys.indexOf(key)-1]]?.group}><Hint>{field.group}</Hint></If>
        {input()}
        <If when={field.description}><Hint>{field.description}</Hint></If>
      </View>}</If>;
    }}</Each>
    <Action kind="primary" label={t("inbox.submit_form")} disabled={props.busy || !valid()} onPress={() => props.submit(data())} />
  </View>;
}

export default function activate(api: AnserExtensions) {
  return api.register("questions", { QuestionFields });
}
