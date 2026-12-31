import { EuiButtonEmpty, EuiComboBox, EuiFormRow } from "@elastic/eui";
import type { PairedClient, User } from "../api";
import { useT } from "../preferences";
import type { usePage } from "../resources";

export type ClientPage = ReturnType<typeof usePage<PairedClient>>;
export const deviceLabel = (item: PairedClient) => `${item.username} · ${item.name} · ${item.id.slice(-6)}`;
export type UserPage = ReturnType<typeof usePage<User>>;

export function InboxUsers({ users, value, update, byName = false, devices = false }: {
  users: UserPage | ClientPage; devices?: boolean; value: string[]; update: (values: string[]) => void; byName?: boolean;
}) {
  const t = useT();
  const options = users.items.filter(user => user.enabled && (!("expires_at" in user) || user.expires_at > Date.now())).map(user => ({
    label: "user_id" in user ? deviceLabel(user) : user.username, value: byName ? user.username : user.id,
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
