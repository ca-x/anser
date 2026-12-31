import { openUrl, reduceMotion, Scroll, signal, Text, View, windowSize } from "nsh";
import { Dialog } from "nsh/base";
import { t } from "nsh/i18n";
import { Action, Problem } from "./Controls";

const packages = [
  ["Android · ARM64", "android-arm64.apk"],
  ["Windows · x64", "windows-x86_64.zip"],
  ["macOS · Apple Silicon", "macos-arm64.zip"],
  ["macOS · Intel", "macos-x86_64.zip"],
  ["Linux · x86_64", "linux-x86_64.tar.gz"],
  ["Web · tar.gz", "web.tar.gz"],
] as const;

export function Downloads() {
  const open = signal(false);
  const error = signal("");
  return <View>
    <Action kind="quiet" label={t("downloads.title")} onPress={() => { error.set(""); open.set(true); }} />
    <If when={open()}>
      <Dialog accessibilityLabel={t("downloads.title")} presentation="formSheet"
        animation={reduceMotion() ? "none" : "fade"} backdropClass="bg-foreground/30"
        class="m-auto w-11/12 max-w-md rounded-(--radius) border border-border bg-popover"
        closeOnSwipe closeOnEscape closeOnBackdropPress onOpenChange={event => open.set(event.open)}>
        <Scroll style={{ maxHeight: Math.floor(windowSize().height * 0.8) }}>
          <View class="gap-3 p-5">
            <Text role="header" class="text-xl font-semibold text-foreground">{t("downloads.title")}</Text>
            <Problem message={error()} />
            <Each of={packages}>{item => <Action label={item()[0]} onPress={() => {
              void openUrl(`https://github.com/ca-x/anser/releases/latest/download/anser-client-${item()[1]}`)
                .catch(() => error.set(t("channel_config.open_link_error")));
            }} />}</Each>
            <Action kind="quiet" label={t("downloads.close")} onPress={() => open.set(false)} />
          </View>
        </Scroll>
      </Dialog>
    </If>
  </View>;
}
