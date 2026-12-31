import { slot, ui } from "../addons/views";
import { Blink1Fields } from "../addons/blink1/Blink1";
import type { AnserApi } from "../api";
import { operation } from "../state";
import { ChannelConfig, type channelConfigDraft } from "./ChannelConfig";

const blinkUI = Object.freeze({ ...ui, ChannelConfig, operation });
const Fields = slot("blink1", p => p.Blink1Fields, Blink1Fields);

export function ServerBlink1Fields(props: { draft: ReturnType<typeof channelConfigDraft>; api: AnserApi }) {
  return <Fields ui={blinkUI} draft={props.draft} scan={() => props.api.blink1Devices()} />;
}
