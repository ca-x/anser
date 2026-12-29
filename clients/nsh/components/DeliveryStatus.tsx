import { t, type TranslationKey } from "nsh/i18n";
import { locale, Text } from "nsh";

const statuses: Record<
  string,
  { label: TranslationKey; style: string; live?: boolean }
> = {
  processing: { label: "history.pending", style: "text-warning", live: true },
  pending: {
    label: "delivery_status.queued",
    style: "text-warning",
    live: true,
  },
  waiting: {
    label: "delivery_status.waiting",
    style: "text-warning",
    live: true,
  },
  sending: {
    label: "delivery_status.sending",
    style: "text-warning",
    live: true,
  },
  success: { label: "delivery_status.succeeded", style: "text-success" },
  failed: { label: "delivery_status.failed", style: "text-destructive" },
  dead: { label: "delivery_status.dead_letter", style: "text-destructive" },
  cancelled: {
    label: "delivery_status.canceled",
    style: "text-muted-foreground",
  },
  skipped: { label: "delivery_status.skipped", style: "text-muted-foreground" },
};

export function activeStatus(value: string) {
  return statuses[value]?.live === true;
}

export function statusLabel(value: string) {
  const status = statuses[value];
  return status ? t(status.label) : value;
}

export function DeliveryStatus(props: { value: string }) {
  const status = () => statuses[props.value];
  return (
    <Text class={`text-sm font-semibold ${status()?.style ?? "text-muted-foreground"}`}>
      {statusLabel(props.value)}
    </Text>
  );
}

export function localTime(value?: number | null) {
  if (value == null) return "—";
  const date = new Date(value);
  return Number.isFinite(date.getTime())
    ? date.toLocaleString(locale(), {
        dateStyle: "medium",
        timeStyle: "medium",
      })
    : "—";
}

export function listTime(value: number) {
  const date = new Date(value);
  if (!Number.isFinite(date.getTime())) return "—";
  const today = new Date();
  return date.toLocaleString(locale(), {
    year: date.getFullYear() === today.getFullYear() ? undefined : "numeric",
    month: "short", day: "numeric", hour: "numeric", minute: "2-digit",
  });
}
