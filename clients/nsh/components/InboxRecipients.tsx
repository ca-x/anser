import { signal, View } from "nsh";
import { t } from "nsh/i18n";
import type { paged } from "../state";
import type { User } from "../contracts";
import { Action, Field, Hint } from "./Controls";
import { SelectionTags } from "./ServerProfiles";

export function InboxRecipients(props: {
  users: ReturnType<typeof paged<User & { enabled: boolean }>>;
  selected: string[];
  onChange: (ids: string[]) => void;
  devices?: boolean;
  byName?: boolean;
  disabled?: boolean;
}) {
  const search = signal("");
  function options() {
    const available = new Map(props.users.items().filter(user => user.enabled)
      .map(user => [props.byName ? user.username : user.id, user.username] as const));
    const result = new Map(props.selected.map(id => [id, available.get(id) ?? id] as const));
    if (props.selected.length < 100) {
      const query = search().trim().toLowerCase();
      for (const [id, label] of available) if (label.toLowerCase().includes(query)) result.set(id, label);
    }
    return Array.from(result, ([id, label]) => ({ id, label }));
  }
  return <View class="gap-2">
    <Field label={t(props.devices ? "routes.devices" : "routes.users")} value={search()} onChange={search.set} disabled={props.disabled} />
    <SelectionTags items={options()} selected={props.selected} disabled={props.disabled}
      onToggle={id => props.onChange(props.selected.includes(id) ? props.selected.filter(v => v !== id) : [...props.selected, id])} />
    <If when={!options().length && !props.users.loading()}><Hint>{t(props.devices ? "routes.no_devices" : "routes.no_users")}</Hint></If>
    <If when={props.users.next()}><Action label={t(props.devices ? "routes.more_devices" : "routes.more_users")} disabled={props.users.loading()} onPress={props.users.more} /></If>
  </View>;
}
