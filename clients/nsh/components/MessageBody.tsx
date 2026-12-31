import { Speech } from "nsh-extra";
import type { Format } from "../contracts";
import { slot, ui } from "../addons/views";
import * as reader from "../addons/reader/Reader";
import * as draft from "../addons/draft/Draft";

const Body = slot("reader", p => p.MessageBody, reader.MessageBody);
const Share = slot("reader", p => p.ShareButton, reader.ShareButton);
const Tools = slot("draft", p => p.DraftTools, draft.DraftTools);

export function MessageBody(props: { body: string; format: Format }) {
  return <Body ui={ui} {...props} />;
}
export function ShareButton(props: { share: () => void }) {
  return <Share ui={ui} share={props.share} />;
}
export function DraftTools(props: { body: string; format: Format; disabled: boolean; onChange: (body: string) => void }) {
  return <Tools ui={ui} speech={Speech} MessageBody={MessageBody} {...props} />;
}
