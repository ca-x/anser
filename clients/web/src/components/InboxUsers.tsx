import { EuiButtonEmpty, EuiComboBox, EuiFormRow } from "@elastic/eui";
import type { Api, PairedClient, User } from "../api";
import { useT } from "../preferences";
import { usePage } from "../resources";

export type DeviceGroup = { id: string; name: string; clients: string[]; revision: number; active: number };
export function useDeviceTargets(api: Api, enabled = true) {
  const t = useT();
  const devices = usePage<PairedClient>(api, enabled ? "/auth/paired-clients" : undefined);
  const groups = usePage<DeviceGroup>(api, enabled ? "/auth/device-groups" : undefined);
  const items: (PairedClient | { id: string; username: string; enabled: boolean })[] = [...groups.items.map(group => ({ id: group.id, enabled: group.active > 0,
    username: t("设备组 · {name} ({count})", { name: group.name, count: group.active }) })), ...devices.items];
  return { ...devices, items, loading: devices.loading || groups.loading, error: devices.error ?? groups.error,
    reload: () => { devices.reload(); groups.reload(); } };
}
export type ClientPage = ReturnType<typeof useDeviceTargets>;
export const deviceLabel = (item: PairedClient | {username: string}) => !("name" in item) ? item.username : `${item.username} · ${item.name} · ${item.id.slice(-6)}`;
export type UserPage = ReturnType<typeof usePage<User>>;

export function InboxUsers({ users, value, update, byName = false, devices = false }: {
  users: UserPage | ClientPage | ReturnType<typeof usePage<PairedClient>>; devices?: boolean; value: string[]; update: (values: string[]) => void; byName?: boolean;
}) {
  const t = useT();
  const options = users.items.filter(user => user.enabled && (!("expires_at" in user) || user.expires_at > Date.now())).map(user => ({
    label: deviceLabel(user), value: byName ? user.username : user.id,
  }));
  return <div>
    <EuiFormRow fullWidth label={t(devices ? "已配对客户端" : "收件用户名")} helpText={t(devices ? "仅投递到所选设备，最多 100 台。" : "可搜索并多选，最多 100 人。")}>
      <EuiComboBox<string> fullWidth aria-label={t(devices ? "已配对客户端" : "收件用户名")} isLoading={users.loading || users.busy}
        options={value.length >= 100 ? [] : options} placeholder={t("请选择")}
        selectedOptions={value.map(id => options.find(option => option.value === id) ?? { value: id, label: id })}
        onChange={items => update(items.map(item => item.value!))} />
    </EuiFormRow>
    {users.next && <EuiButtonEmpty size="xs" isLoading={users.busy} onClick={() => void users.loadMore()}>{t(devices ? "加载更多设备" : "加载更多用户")}</EuiButtonEmpty>}
  </div>;
}
