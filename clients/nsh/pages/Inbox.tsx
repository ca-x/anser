import type { Addons } from "../addons/manager";
import { slot, ui } from "../addons/views";
import * as questions from "../addons/questions/Questions";
import { MessageBody, DraftTools, ShareButton } from "../components/MessageBody";
import { Play, Reply } from "nsh-icon-kubai";
import { t } from "nsh/i18n";
import { Share } from "nsh-extra";
import { effect, announce, cleanup, computed, List, signal, Text, View, windowSize } from "nsh";
import { Input, InputGroup, InputGroupAddon, InputGroupButton, TabsTrigger } from "nsh-ui";
import { ApiError, messageFor, type AnserApi } from "../api";
import type { Format, InboxInteraction, InboxItem, InteractionReply } from "../contracts";
import { canPlaySpeech, speechBody, type SpeechPlayback } from "../components/Speech";
import { filterInbox, type InboxState, type SystemNotifications } from "../inbox";
import {
  Action,
  Choice,
  Field,
  Hint,
  FilterGroup,
  RefreshAction,
  Panel,
  Problem,
  ReadState,
  Toggle,
} from "../components/Controls";
import { listTime, localTime } from "../components/DeliveryStatus";
import { Icon } from "nsh-icon";
import { Search, X } from "nsh-icon-kubai";
import {
  MessageRow,
  messagePreview,
  WorkspacePage,
} from "../components/Workspace";
import { InboxRecipients } from "../components/InboxRecipients";
import { operation, paged } from "../state";

const QuestionFields = slot("questions", p => p.QuestionFields, questions.QuestionFields);

function sender(item: InboxItem) {
  return item.from_username
    ? t("inbox.from_user", { username: item.from_username })
    : item.topic
      ? t("common.topic_name_value", { name: item.topic })
      : t("inbox.server_notification");
}

export function Inbox(props: {
  state: InboxState;
  addons: Addons;
  notifications: SystemNotifications;
  onNotificationSettings: () => void;
  sources: { id: number; label: string; state: InboxState }[];
  onOpen: (id: number, server?: number) => void;
  onSend: () => void;
}) {
  const state = props.state;
  const all = signal(false);
  const unified = () => props.sources.length > 1 && all();
  type Row = InboxItem & { source?: number; serverLabel?: string };
  const matches = computed<Row[]>(() => {
    if (!unified()) return state.matches();
    const rows = props.sources.flatMap(source => source.state.items().map(item => ({ ...item, source: source.id, serverLabel: source.label })));
    rows.sort((a, b) => b.created_at - a.created_at || b.id - a.id);
    return filterInbox(rows, state.folder(), state.search());
  });
  const questions = computed(() => (unified() ? props.sources.flatMap(s => s.state.items()) : state.items()).filter(row => row.interaction_status && !row.archived));
  const pendingCount = computed(() => questions().filter(item => item.interaction_status === "pending").length);
  const unreadRows = computed(() => matches().filter(row => row.read_at == null));
  const visible = computed(() => state.unreadOnly() ? unreadRows() : matches());
  const statistics = computed(() => props.addons.active("statistics") ? props.addons.summarize(visible()) : undefined);
  const batch = operation();
  const batchIds = computed(() => visible().filter(item => item.read_at == null).slice(0, 100).map(item => item.id));
  const notifications = props.notifications;
  const notificationLabel = () => {
    const serviceUnavailable = notifications.enabled() &&
      !notifications.native() && !notifications.checkingPermission();
    const lightEnabled = notifications.light.supported && notifications.light.settings()?.enabled;
    if (notifications.nativeMessage() || serviceUnavailable || (lightEnabled && notifications.light.problem()))
      return t("inbox.notification_settings_attention");
    return t(notifications.enabled() || lightEnabled ? "inbox.notification_settings" : "inbox.notification_settings_off");
  };
  return (
    <WorkspacePage title={t("common.inbox")} headerAction={
      <Action label={t("inbox.message_a_user")} kind="primary" onPress={props.onSend} />
    }>
      <View class="gap-3">
        <View class="flex-row flex-wrap items-center justify-between gap-1">
          <FilterGroup label={t("common.inbox")} value={state.folder()}
            onChange={(value) => state.folder.set(value)}>
            <TabsTrigger value="all" testID="filter-all">{t("common.all")}</TabsTrigger>
            <TabsTrigger value="unread" testID="filter-only" count={String(unreadRows().length)}>{t("inbox.unread")}</TabsTrigger>
            <If when={state.folder() === "pending" || pendingCount() > 0}>
              <TabsTrigger value="pending" testID="filter-pending" count={String(pendingCount())}>{t("inbox.pending")}</TabsTrigger>
            </If>
            <If when={state.folder() === "answered" || questions().some(row => row.interaction_status === "answered")}>
              <TabsTrigger value="answered" testID="filter-answered">{t("inbox.answered")}</TabsTrigger>
            </If>
            <If when={state.supportsState()}>
              <TabsTrigger value="starred" testID="filter-starred">{t("inbox.starred")}</TabsTrigger>
              <TabsTrigger value="archived" testID="filter-archived">{t("inbox.archive_folder")}</TabsTrigger>
            </If>
          </FilterGroup>
          <View class="flex-row items-center">
            <Action label={notificationLabel()} kind="quiet" onPress={props.onNotificationSettings} />
            <RefreshAction onPress={() => { if (unified()) props.sources.forEach(s => void s.state.reload()); else void state.reload(); }} loading={state.loading()} />
          </View>
        </View>
        <If when={props.sources.length > 1}>
          <Toggle label={t("inbox.all_servers")} checked={unified()} onChange={value => all.set(value)} />
        </If>
        <InputGroup size="lg" class="min-h-12 bg-card">
          <InputGroupAddon><Icon icon={Search} class="text-muted-foreground" /></InputGroupAddon>
          <Input testID="inbox-search" accessibilityLabel={t("inbox.search")} placeholder={t("inbox.search")}
            autoCapitalize="none" autoCorrect={false} value={state.search()} onChange={({ value }) => state.search.set(value)} />
          <If when={state.search()}>
            <InputGroupAddon align="inlineEnd">
              <InputGroupButton iconOnly accessibilityLabel={t("inbox.clear_search")} class="min-h-11 min-w-11"
                onPress={() => state.search.set("")}><Icon icon={X} class="text-muted-foreground" /></InputGroupButton>
            </InputGroupAddon>
          </If>
        </InputGroup>
        <If when={statistics()}>{counts =>
          <Hint>{t("addons.summary", { ...counts(), total: visible().length })}</Hint>
        }</If>
      </View>
      <Problem message={batch.problem()} />
      <If when={!unified() && state.supportsState() && state.unreadOnly() && batchIds().length > 0}>
        <Action kind="quiet" class="self-start" label={t("inbox.read_batch", { count: batchIds().length })}
          disabled={batch.busy()} onPress={() => void batch.run(() => state.patch(batchIds(), { read: true }))} />
      </If>
      <ReadState
        loading={state.loading()}
        problem={state.problem()}
        empty={!visible().length}
        emptyLabel={t(state.search().trim() ? "inbox.no_match" : state.unreadOnly() ? "inbox.no_unread" : state.folder() === "all" ? "inbox.no_incoming_notifications" : "inbox.empty_folder")}
        action={<If when={state.unreadOnly() && matches().length > 0}>
          <Action kind="quiet" label={t("inbox.show_all")} onPress={() => state.folder.set("all")} />
        </If>}
      />
      <If when={visible().length > 0}>
        <View class="rounded-(--radius) border border-border bg-card">
          <List viewport="parent" each={visible()} estimatedItemSize={72} keyExtractor={(item) => `${item.source ?? "local"}:${item.id}`}>
            {(item, index) => {
              const title = () => canPlaySpeech(item().audio_path)
                ? item().title.trim() || t("speech.notification")
                : messagePreview(item()) ?? t("history.notification");
              const unread = () => item().read_at == null;
              return (
                <MessageRow
                  title={title()}
                  subtitle={[item().serverLabel, item().interaction_status === "pending" ? t("inbox.pending") : "", item().pinned ? t("inbox.pin") : "", item().starred ? t("inbox.starred") : "", sender(item())].filter(Boolean).join(" · ")}
                  time={listTime(item().created_at)}
                  unread={unread()}
                  divider={index() < visible().length - 1}
                  testID={`inbox-item-${item().source ? `${item().source}-` : ""}${item().id}`}
                  accessibilityLabel={[
                    t("inbox.open_message", { title: title() }), unread() ? t("inbox.unread") : "",
                    item().serverLabel, sender(item()), localTime(item().created_at),
                  ].filter(Boolean).join(" · ")}
                  onPress={() => props.onOpen(item().id, item().source)}
                  status={<If when={unread()}>
                    <View class="rounded-full bg-accent px-2 py-0.5">
                      <Text class="text-xs font-semibold text-accent-foreground">{t("inbox.unread")}</Text>
                    </View>
                  </If>}
                />
              );
            }}
          </List>
        </View>
      </If>
    </WorkspacePage>
  );
}

export function InboxDetail(props: {
  api: AnserApi;
  state: InboxState;
  speech: SpeechPlayback;
  id: number;
  onBack: () => void;
  onReply: (recipient: string) => void;
  onForward: (draft: ReturnType<typeof inboxDraft>) => void;
  onSelect: (id: number) => void;
}) {
  const item = () => props.state.items().find((entry) => entry.id === props.id);
  const action = operation();
  const canShare = signal(false);
  void Share.available().then(value => { if (action.live()) canShare.set(value); }).catch(() => {});
  if (item()?.read_at == null && item())
    void action.run(() => props.state.markRead(props.id));

  return (
    <WorkspacePage title={t("inbox.received_notification")} back={props.onBack} sidebar={windowSize().width >= 1100 ? (
      <View class="flex-1" testID="inbox-sidebar">
        <Text class="px-4 py-3 font-semibold text-foreground">{t("common.inbox")}</Text>
        <List each={props.state.visible()} estimatedItemSize={72} keyExtractor={row => String(row.id)}>
          {(row, index) => {
            const title = () => messagePreview(row()) ?? t("history.notification");
            return <View class={row().id === props.id ? "bg-accent" : "bg-card"}>
              <MessageRow title={title()} subtitle={sender(row())} time={listTime(row().created_at)}
                unread={row().read_at == null} divider={index() + 1 < props.state.visible().length}
                testID={`inbox-side-${row().id}`} accessibilityLabel={t("inbox.open_message", { title: title() })}
                onPress={() => { if (row().id !== props.id) props.onSelect(row().id); }} />
            </View>;
          }}
        </List>
      </View>
    ) : undefined}>
      <Problem message={action.problem()} />
      <If
        when={item()}
        else={<Hint>{t("inbox.this_notification_could_not_be_found")}</Hint>}
      >
        {(message) => (
          <Panel>
            <Text
              role="header"
              class="text-(length:--text-section) font-semibold text-foreground"
            >
              {message().title.trim() || t(canPlaySpeech(message().audio_path) ? "speech.notification" : "history.notification")}
            </Text>
            <View class="flex-row flex-wrap items-center justify-between gap-2 border-b border-border pb-3">
              <Text class="text-sm font-medium text-foreground">{sender(message())}</Text>
              <Hint>{localTime(message().created_at)}</Hint>
            </View>
            <If when={speechBody(message().body, message().audio_path)}>
              {(body) => (
                <MessageBody body={body()} format={message().format} />
              )}
            </If>
            <View class="flex-row flex-wrap items-center gap-2">
            <If when={canPlaySpeech(message().audio_path)}>
              <Action icon={Play} label={t("speech.play")} onPress={() => props.speech.replay(props.api.origin, message())} class="self-start" />
            </If>
            <Action kind="quiet" label={t("inbox.forward")} onPress={() => {
              const draft = inboxDraft();
              draft.title.set(message().title);
              draft.body.set(speechBody(message().body, message().audio_path));
              draft.format.set(message().format === "markdown" ? "markdown" : "text");
              props.onForward(draft);
            }} />
            <If when={message().from_username}>
              {(username) => (
                <Action
                  kind="quiet" icon={Reply} label={t("inbox.reply_to", { username: username() })}
                  onPress={() => props.onReply(username())}
                  class="self-start"
                />
              )}
            </If>
            </View>
            <If when={canShare()}>
              <ShareButton share={() => void action.run(async () => {
                await Share.show({ text: [message().title, speechBody(message().body, message().audio_path)].filter(Boolean).join("\n\n") });
              })} />
            </If>
            <If when={props.state.supportsState()}>
              <View class="flex-row flex-wrap gap-1 border-t border-border pt-2">
                <Action kind="quiet" testID="toggle-star" disabled={action.busy()} label={t(message().starred ? "inbox.unstar" : "inbox.star")}
                  onPress={() => void action.run(() => props.state.patch([props.id], { starred: !message().starred }))} />
                <Action kind="quiet" disabled={action.busy()} label={t(message().pinned ? "inbox.unpin" : "inbox.pin")}
                  onPress={() => void action.run(() => props.state.patch([props.id], { pinned: !message().pinned }))} />
                <Action kind="quiet" disabled={action.busy()} label={t(message().archived ? "inbox.restore" : "inbox.archive")}
                  onPress={() => void action.run(() => props.state.patch([props.id], { archived: !message().archived }))} />
                <Action kind="quiet" disabled={action.busy()} label={t(message().read_at == null ? "inbox.mark_as_read" : "inbox.mark_unread")}
                  onPress={() => void action.run(() => props.state.patch([props.id], { read: message().read_at == null }))} />
              </View>
            </If>
            <If when={message().interaction_id}>
              <InteractionControls api={props.api} id={props.id} status={message().interaction_status} answered={() => props.state.items.update(rows => rows.map(row => row.id === props.id ? {...row, interaction_status: "answered"} : row))} />
            </If>
            <If when={message().read_at == null && action.problem()}>
              <Action
                label={t("inbox.mark_as_read")}
                onPress={() =>
                  void action.run(() => props.state.markRead(props.id))
                }
              />
            </If>
          </Panel>
        )}
      </If>
    </WorkspacePage>
  );
}

function replyText(item: InboxInteraction, reply: InteractionReply) {
  if (reply.kind === "text") return reply.text;
  if (reply.kind === "form") {
    const fields = item.form.jsonforms?.schema.properties;
    return Object.entries(reply.data).map(([key, raw]) => {
      const value = typeof raw === "boolean" ? t(raw ? "inbox.yes" : "inbox.no") : Array.isArray(raw) ? raw.join(", ") : String(raw);
      return `${fields?.[key]?.title || key} · ${value}`;
    }).join("\n");
  }
  const options = reply.kind === "action" ? item.form.buttons : item.form.select?.options;
  return options?.find(option => option.value === reply.value)?.label ?? reply.value;
}

function InteractionControls(props: { api: AnserApi; id: number; status?: string; answered: () => void }) {
  const action = operation();
  const form = signal<InboxInteraction | undefined>(undefined);
  const note = signal("");
  const choice = signal<string | null>(null);
  const abort = new AbortController();
  cleanup(() => abort.abort());

  const load = () => void action.run(async () => {
    form.set(await props.api.inboxInteraction(props.id, abort.signal));
  });
  const submit = (reply: InteractionReply) => void action.run(async () => {
    const result = await props.api.replyToInteraction(props.id, reply).catch(async error => {
      if (error instanceof ApiError && error.status === 409) {
        const latest = await props.api.inboxInteraction(props.id, abort.signal);
        if (action.live()) form.set(latest);
        return;
      }
      throw error;
    });
    if (!result) return;
    const current = form();
    if (current && action.live()) {
      form.set({ ...current, ...result });
      props.answered();
      announce(t("inbox.interaction_answered"));
    }
  });
  load();
  effect(() => {
    const current = form();
    if (current?.status !== "pending") return;
    if (props.status && props.status !== "pending") { load(); return; }
    const timer = setTimeout(load, Math.max(1000, current.expires_at - Date.now() + 100));
    cleanup(() => clearTimeout(timer));
  });


  return <View class="gap-3 border-t border-border pt-4">
    <Problem message={action.problem()} />
    <If when={form()} else={
      <If when={action.busy()} else={<Action label={t("inbox.interaction_retry")} onPress={load} />}>
        <Hint>{t("inbox.interaction_loading")}</Hint>
      </If>
    }>
      {(value) => <If when={value().status === "pending"} else={
        <View class="gap-1"><Hint>{t(value().status === "answered" ? "inbox.interaction_answered" : value().status === "cancelled" ? "inbox.cancelled" : "inbox.interaction_expired")}</Hint>
          <If when={value().guest_reply}><Hint>{t("inbox.guest_reply")}</Hint></If>
          <If when={value().reply}>{reply => <Text class="text-sm text-foreground">{replyText(value(), reply())}</Text>}</If></View>
      }>
        <If when={value().task_id}><Hint>{t("inbox.ai_task")} · {value().task_id?.slice(-8)}</Hint></If>
        <Hint>{t("inbox.interaction_expires", { time: localTime(value().expires_at) })}</Hint>
        <If when={value().form.jsonforms}>{fields => <QuestionFields ui={ui} schema={fields().schema} busy={action.busy()} submit={data => submit({ kind: "form", data })} />}</If>
        <Each of={value().form.buttons} key={(button) => button.value}>
          {(button) => <Action label={button().label} disabled={action.busy()}
            onPress={() => submit({ kind: "action", value: button().value })} />}
        </Each>
        <If when={value().form.select}>
          {(field) => <View class="gap-2">
            <Choice label={field().label} value={choice()} disabled={action.busy()}
              items={field().options.map((option) => ({ value: option.value, title: option.label }))} onChange={choice.set} />
            <Action kind="primary" label={field().submit} disabled={action.busy() || choice() == null}
              onPress={() => { const selected = choice(); if (selected != null) submit({ kind: "choice", value: selected }); }} />
          </View>}
        </If>
        <If when={value().form.input}>
          {(field) => <View class="gap-2">
            <Field label={field().label} value={note()} onChange={note.set} disabled={action.busy()}
              multiline={field().multiline} placeholder={field().placeholder ?? undefined} />
            <If when={Array.from(note()).length > field().max_length}>
              <Hint>{t("inbox.interaction_text_limit", { count: field().max_length })}</Hint>
            </If>
            <Action kind="primary" label={field().submit}
              disabled={action.busy() || !note().trim() || Array.from(note()).length > field().max_length}
              onPress={() => submit({ kind: "text", text: note() })} />
          </View>}
        </If>
      </If>}
    </If>
  </View>;
}

export function inboxDraft(fixedRecipient = "") {
  const recipient = signal(fixedRecipient);
  const devices = signal(false);
  const multiple = signal(false);
  const selected = signal<string[]>([]);
  const title = signal("");
  const body = signal("");
  const ask = signal(false);
  const route = signal("");
  const mcd = signal(`:::buttons\n- [${t("inbox.approve")}](approve)\n- [${t("inbox.decline")}](decline)\n:::`);
  const format = signal<Format>("text");
  const speech = signal(false);
  const busy = signal(false);
  const problem = signal("");
  const sent = signal<{ recipient: string; messageId?: string } | undefined>(
    undefined,
  );
  let pending: { content: string; key: string } | undefined;

  const canSubmit = () =>
    !busy() &&
    (multiple() ? selected().length > 0 : Boolean(recipient().trim())) &&
    (!ask() || Boolean(mcd().trim() && title().trim())) && Boolean(title().trim() || body().trim());

  async function submit(api: AnserApi) {
    const target = multiple() ? selected() : fixedRecipient || recipient().trim();
    if (!canSubmit()) return;
    busy.set(true);
    problem.set("");
    sent.set(undefined);
    try {
      const message = { title: title().trim(), body: body(), format: format() };
      const content = JSON.stringify([devices(), target, message, speech(), ask() && mcd(), ask() && route()]);
      if (!pending || pending.content !== content)
        pending = { content, key: crypto.randomUUID() };
      let messageId: string | undefined;
      if (ask() && typeof target === "string") {
        await api.ask(target, message.title, message.body, mcd(), pending.key, route());
      } else {
        const receipt = await api.sendInbox(devices() ? { clients: selected() } : target, message, pending.key, speech());
        messageId = receipt.message_id;
      }
      pending = undefined;
      title.set("");
      body.set("");
      sent.set({ recipient: Array.isArray(target) ? target.join(", ") : target, messageId });
    } catch (error) {
      problem.set(messageFor(error));
    } finally {
      busy.set(false);
    }
  }
  return {
    ask, route, mcd, recipient, devices, multiple, selected,
    fixedRecipient,
    title,
    body,
    format,
    speech,
    busy,
    problem,
    sent,
    canSubmit,
    submit,
  };
}

export function InboxSend(props: {
  api: AnserApi;
  draft: ReturnType<typeof inboxDraft>;
  canSendSpeech: boolean;
  canAsk: boolean;
  onBack: () => void;
  onDelivery: (id: string) => void;
}) {
  const {
    ask, route, mcd, recipient, devices, multiple, selected,
    fixedRecipient,
    title,
    body,
    format,
    speech,
    busy,
    problem,
    sent,
    canSubmit,
    submit,
  } = props.draft;
  const history = signal(false);
  let mounted = true;
  cleanup(() => {
    mounted = false;
  });
  async function send() {
    await submit(props.api);
    if (mounted && problem()) announce(problem());
  }

  return (
    <If when={history()} else={
    <WorkspacePage
      title={t("inbox.message_a_user")}
      back={props.onBack}
      headerAction={<If when={props.canAsk}><Action kind="quiet" label={t("inbox.sent_questions")} disabled={busy()} onPress={() => history.set(true)} /></If>}
      footer={
        <View class="gap-2">
          <Problem message={problem()} />
          <If when={title() || body() ? undefined : sent()}>
            {(result) => (
              <View class="flex-row flex-wrap items-center justify-between gap-2">
                <Text class="text-sm text-success">
                  {t("inbox.sent_to", { recipient: result().recipient })}
                </Text>
                <If when={result().messageId}>
                  {(id) => (
                    <Action
                      label={t("history.delivery_details")}
                      kind="quiet"
                      onPress={() => props.onDelivery(id())}
                    />
                  )}
                </If>
              </View>
            )}
          </If>
          <Action
            label={busy() ? t("inbox.sending") : t("inbox.send_message")}
            onPress={() => void send()}
            kind="primary"
            disabled={!canSubmit()}
          />
        </View>
      }
    >
      <Panel>
        <If
          when={fixedRecipient}
          else={
            <View class="gap-3">
              <If when={props.canSendSpeech}><Toggle label={t("inbox.pick")} checked={multiple()} disabled={busy()} onChange={value => { ask.set(false); multiple.set(value); selected.set([]); devices.set(false); }} /></If>
              <If when={multiple()}><Toggle label={t("routes.devices")} checked={devices()} disabled={busy()} onChange={value => { devices.set(value); selected.set([]); }} /></If>
              <If when={multiple()} else={<Field
              label={t("inbox.recipient_username")}
              value={recipient()}
              onChange={recipient.set}
              disabled={busy()}
            />}>
                {() => {
                  const people = paged(props.api.recipients.bind(props.api));
                  const clients = paged(props.api.clients.bind(props.api));
                  const users = () => devices() ? clients : people;
                  return <View class="gap-2">
                    <Problem message={users().problem()} />
                    <InboxRecipients users={users()} devices={devices()} selected={selected()} byName={!devices()} onChange={selected.set} disabled={busy()} />
                  </View>;
                }}
              </If>
            </View>
          }
        >
          {(username) => (
            <Text class="text-base font-medium text-foreground">
              {t("history.to_user", { username: username() })}
            </Text>
          )}
        </If>
        <Field
          label={t("common.title")}
          value={title()}
          onChange={title.set}
          disabled={busy()}
        />
        <Field
          label={t("common.body")}
          value={body()}
          onChange={body.set}
          multiline
          disabled={busy()}
        />
        <If when={props.canAsk && !multiple()}><Toggle label={t("inbox.ask")} checked={ask()} disabled={busy()} onChange={ask.set} /></If>
        <If when={ask()} else={<View class="gap-3">
        <DraftTools body={body()} format={format()} disabled={busy()} onChange={body.set} />
        <Choice
          label={t("common.body_format")}
          value={format()}
          disabled={busy()}
          items={[
            { value: "text", title: t("common.plain_text") },
            { value: "markdown", title: "Markdown" },
            { value: "html", title: "HTML" },
          ]}
          onChange={(value) => format.set((value ?? "text") as Format)}
        />
        <If when={props.canSendSpeech}>
          <Toggle label={t("speech.send_as_voice")} checked={speech()} onChange={speech.set} />
          <If when={speech()}><Hint>{t("speech.uses_server_settings")}</Hint></If>
        </If>
        </View>}>
          <View class="gap-3">
            <Field label={t("inbox.controls")} multiline value={mcd()} disabled={busy()} onChange={mcd.set} />
            <QuestionRoute api={props.api} busy={busy()} name={route()} onChange={route.set} />
          </View>
        </If>
      </Panel>
    </WorkspacePage>
    }>{() => <SentQuestions api={props.api} back={() => history.set(false)} />}</If>
  );
}

function QuestionRoute(props: { api: AnserApi; busy: boolean; name: string; onChange: (name:string) => void }) {
  const routes = paged(props.api.routeNames.bind(props.api));
  return <View class="gap-2">
    <Choice label={t("inbox.reminder_route")} disabled={props.busy} value={props.name}
      items={[{value:"", title:t("inbox.no_route")}, ...routes.items().map(name => ({title:name,value:name}))]}
      onChange={value => props.onChange(value ?? "")} />
    <If when={props.name}><Hint>{t("inbox.route_notice")}</Hint></If>
    <Problem message={routes.problem()} />
    <If when={routes.next() || routes.problem()}>
      <Action kind="quiet" label={routes.problem() ? t("common.refresh") : t("compose.more_routes")} disabled={routes.loading()}
        onPress={() => void (routes.problem() ? routes.reload() : routes.more())} />
    </If>
  </View>;
}


function SentQuestions(props: { api: AnserApi; back: () => void }) {
  const questions = paged(props.api.sentQuestions.bind(props.api));
  const selected = signal("");
  const confirm = signal("");
  const action = operation();
  const labels = { pending: "inbox.pending", answered: "inbox.answered", expired: "inbox.interaction_expired", cancelled: "inbox.cancelled" } as const;
  const reload = () => { confirm.set(""); void questions.reload(); };
  return <WorkspacePage title={t("inbox.sent_questions")} back={props.back}
    headerAction={<RefreshAction loading={questions.loading()} onPress={reload} />}>
    <ReadState loading={questions.loading()} problem={questions.problem()} empty={!questions.items().length} emptyLabel={t("inbox.empty_folder")} />
    <Problem message={action.problem()} />
    <Each of={questions.items()} key={row => row.id}>{item => <Panel>
      <Action kind="quiet" class="self-start" label={item().title} onPress={() => {
        confirm.set("");
        selected.set(selected() === item().id ? "" : item().id);
      }} />
      <View testID={`sent-${item().id}-${item().status}`}>
        <Hint>{item().recipient} · {t(labels[item().status])} · {listTime(item().created_at)}</Hint>
      </View>
      <If when={selected() === item().id}>
        <Text class="text-sm text-foreground">{item().body}</Text>
        <If when={item().reply}>{reply => <Text class="text-sm text-foreground">{replyText(item(), reply())}</Text>}</If>
        <If when={item().guest_reply}><Hint>{t("inbox.guest_reply")}</Hint></If>
        <If when={item().status === "pending"}>
          <Hint>{t("inbox.interaction_expires", {time: localTime(item().expires_at)})}</Hint>
          <If when={confirm() === item().id} else={<Action label={t("inbox.stop_question")} kind="quiet" onPress={() => confirm.set(item().id)} />}>
            <Hint>{t("inbox.stop_hint")}</Hint>
            <View class="flex-row flex-wrap gap-2">
              <Action label={t("common.cancel")} kind="quiet" disabled={action.busy()} onPress={() => confirm.set("")} />
              <Action label={t("inbox.confirm_stop")} kind="danger" disabled={action.busy()} onPress={() => void action.run(async () => {
                await props.api.cancelQuestion(item().id);
                if (action.live()) reload();
              })} />
            </View>
          </If>
        </If>
      </If>
    </Panel>}</Each>
    <If when={questions.next()}><Action label={t("common.load_more")} disabled={questions.loading()} onPress={() => void questions.more()} /></If>
  </WorkspacePage>;
}
