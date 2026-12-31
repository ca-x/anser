import { Speech } from "nsh-extra";
import type { Format } from "../contracts";
import { slot, ui } from "../addons/views";
import { Text, View } from "nsh";

const Body = slot("reader", p => p.MessageBody, props =>
  <View selectable><Text class="text-base leading-7 text-foreground">{props.body}</Text></View>);
const Share = slot("reader", p => p.ShareButton);
const Tools = slot("draft", p => p.DraftTools);

export function MessageBody(props: { body: string; format: Format }) {
  return <Body ui={ui} {...props} />;
}
export function ShareButton(props: { share: () => void }) {
  return <Share ui={ui} share={props.share} />;
}
export function DraftTools(props: { body: string; format: Format; disabled: boolean; onChange: (body: string) => void }) {
  return <Tools ui={ui} speech={Speech} MessageBody={MessageBody} {...props} />;
}
