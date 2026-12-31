import { View } from "nsh";
import { Icon } from "nsh-icon";
import { Check } from "nsh-icon-kubai";
import type { AnserApi } from "../api";
import type { LazycatTarget } from "../contracts";
import { slot, ui } from "../addons/views";
import { t } from "nsh/i18n";
import { Hint } from "./Controls";

export function serializeDeviceTarget({ user_id, device_ids }: LazycatTarget) {
  return device_ids.length === 1 ? { user_id, device_id: device_ids[0] } : { user_id, device_ids };
}

function Checkmark() {
  return <Icon icon={Check} size={12} class="text-primary-foreground" />;
}
function Status(props: { online: boolean }) {
  return <View class={props.online ? "size-2 rounded-full bg-success" : "size-2 rounded-full bg-muted-foreground"} />;
}

const Picker = slot("lazycat", p => p.LazycatDevicePicker, () =>
  <Hint>{t("addons.required", { name: t("addons.lazycat") })}</Hint>);
export function LazycatDevicePicker(props: {
  api: AnserApi;
  accountId?: string;
  selected?: LazycatTarget;
  useAccountDevice?: boolean;
  onChange: (target?: LazycatTarget) => void;
  onAvailable: (available: boolean) => void;
}) {
  return <Picker ui={ui} Checkmark={Checkmark} Status={Status}
    load={signal => props.api.lazycatDevices(signal, props.accountId)} editing={!!props.accountId}
    selected={props.selected} useAccountDevice={props.useAccountDevice} onChange={props.onChange} onAvailable={props.onAvailable} />;
}
