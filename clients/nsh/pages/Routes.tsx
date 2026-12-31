import { t } from "nsh/i18n";
import { effect, List, resource, signal, View } from "nsh";
import { Plus } from "nsh-icon-kubai";
import { messageFor, type AnserApi } from "../api";
import type { Channel, NamedRoute, Policy } from "../contracts";
import { Action, confirm, Field, Panel, Problem, ReadState, RefreshAction, Section } from "../components/Controls";
import { modeTitle, strategyDraft, StrategyEditor, Targets } from "../components/Routing";
import { MessageRow, WorkspacePage } from "../components/Workspace";
import { operation, paged } from "../state";

function summary(policy: Policy) {
  return t("routes.summary", { mode: modeTitle(policy.mode), count: policy.targets.length });
}

export function Routes(props: { api: AnserApi; revision: number; onEdit: (item?: NamedRoute) => void }) {
  const list = paged(props.api.routes.bind(props.api));
  const fallback = resource(true, (_, { signal }) => props.api.defaultRoute(signal));
  function reload() { fallback.refetch(); void list.reload(); }
  let previous = props.revision;
  effect(() => {
    if (previous === props.revision) return;
    previous = props.revision;
    reload();
  });
  return <WorkspacePage title={t("routes.manage")} headerAction={
    <View class="flex-row items-center gap-1">
      <RefreshAction onPress={reload} loading={list.loading()} />
      <Action label={t("routes.new")} icon={Plus} kind="primary" onPress={() => props.onEdit()} />
    </View>
  }>
    <View class="gap-2">
      <Problem message={fallback.error() ? messageFor(fallback.error()) : ""} />
      <View class="overflow-hidden rounded-(--radius) border border-border bg-card">
        <If when={fallback()}>{(policy) => <MessageRow testID="default-route" title={t("common.default_routing")}
          subtitle={summary(policy())} time="" divider={list.items().length > 0}
          accessibilityLabel={t("common.default_routing")} onPress={() => props.onEdit({ name: "", policy: policy() })} />}</If>
        <List viewport="parent" each={list.items()} estimatedItemSize={72} keyExtractor={item => item.name}>
          {(item, index) => <MessageRow testID={`route-${item().name}`} title={item().name}
            subtitle={summary(item().policy)} time="" divider={index() < list.items().length - 1}
            accessibilityLabel={item().name} onPress={() => props.onEdit(item())} />}
        </List>
      </View>
      <ReadState problem={list.problem()} loading={list.loading()} empty={!list.items().length} emptyLabel={t("routes.empty")} />
      <If when={list.next()}><Action label={t("compose.more_routes")} disabled={list.loading()} onPress={list.more} /></If>
    </View>
  </WorkspacePage>;
}

export function RouteEditor(props: {
  api: AnserApi; item?: NamedRoute; channels: Channel[]; onBack: () => void; onSaved: () => void;
}) {
  const original = props.item;
  const fallback = original?.name === "";
  const name = signal(original?.name ?? "");
  const strategy = strategyDraft(original?.policy ?? { mode: "broadcast" });
  const targets = signal(original?.policy.targets ?? []);
  const accounts = paged(props.api.accounts.bind(props.api));
  const clients = paged(props.api.clients.bind(props.api));
  const users = paged(props.api.recipients.bind(props.api));
  const action = operation();
  const editing = signal(false);
  function save() {
    void action.run(async () => {
      const settings = strategy.value();
      const policy = { ...settings, mode: settings.mode ?? "broadcast", targets: targets() };
      if (fallback) await props.api.saveDefaultRoute(policy);
      else await props.api.saveRoute(name().trim(), policy, !original);
      if (action.live()) props.onSaved();
    });
  }
  function remove() {
    void action.run(async () => {
      if (!original?.name || !await confirm(t("routes.delete"), t("routes.confirm", { name: original.name }), t("routes.delete"))) return;
      await props.api.deleteRoute(original.name);
      if (action.live()) props.onSaved();
    });
  }
  return <WorkspacePage title={fallback ? t("common.default_routing") : original?.name ?? t("routes.new")} back={props.onBack}
    footer={<View class="flex-row flex-wrap justify-end gap-2">
      <If when={original?.name}><Action kind="danger" label={t("routes.delete")} disabled={action.busy()} onPress={remove} /></If>
      <Action kind="primary" label={t(action.busy() ? "common.saving" : fallback ? "default_route.save_default_routing" : "routes.save")}
        disabled={action.busy() || editing() || (!fallback && !name().trim())} onPress={save} />
    </View>}>
    <Problem message={action.problem() || accounts.problem() || users.problem() || clients.problem()} />
    <If when={!original}><Field label={t("routes.name")} value={name()} onChange={name.set} hint={t("routes.name_hint")} /></If>
    <Targets targets={targets()} onChange={targets.set} channels={props.channels} accounts={accounts.items()}
      users={users} clients={clients} onEditing={editing.set} emptyLabel={t("default_route.no_targets_no_delivery")} allowOverrides />
    <If when={accounts.next()}><Action label={t("common.load_more_accounts")} disabled={accounts.loading()} onPress={accounts.more} /></If>
    <Section title={t("common.routing_policy")}><Panel><StrategyEditor draft={strategy} /></Panel></Section>
  </WorkspacePage>;
}
