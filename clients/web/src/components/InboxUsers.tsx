import { EuiButtonEmpty, EuiComboBox, EuiFormRow } from "@elastic/eui";
import type { User } from "../api";
import { useT } from "../preferences";
import type { usePage } from "../resources";

export type UserPage = ReturnType<typeof usePage<User>>;

export function InboxUsers({ users, value, update, byName = false }: {
  users: UserPage; value: string[]; update: (values: string[]) => void; byName?: boolean;
}) {
  const t = useT();
  const options = users.items.filter(user => user.enabled).map(user => ({
    label: user.username, value: byName ? user.username : user.id,
  }));
  return <div>
    <EuiFormRow fullWidth label={t("收件用户名")} helpText={t("可搜索并多选，最多 100 人。")}>
      <EuiComboBox<string> fullWidth aria-label={t("收件用户名")} isLoading={users.loading || users.busy}
        options={value.length >= 100 ? [] : options} placeholder={t("请选择")}
        selectedOptions={value.map(id => options.find(option => option.value === id) ?? { value: id, label: id })}
        onChange={items => update(items.map(item => item.value!))} />
    </EuiFormRow>
    {users.next && <EuiButtonEmpty size="xs" isLoading={users.busy} onClick={() => void users.loadMore()}>{t("加载更多用户")}</EuiButtonEmpty>}
  </div>;
}
