import type { AnserExtensions, UI } from "../api";
import { Text, View } from "nsh";
import { ColorArea, ColorPicker, ColorSlider, ColorSwatch } from "nsh/base";
import { t } from "nsh/i18n";

export function ColorPaletteField(props: {
  ui: UI;
  label: string;
  value: string;
  examples?: unknown[];
  hint?: string;
  onChange: (color: string) => void;
}) {
  const { Hint } = props.ui;
  const colors = () => Array.isArray(props.examples) ? props.examples.filter((value): value is string =>
    typeof value === "string" && /^#[\da-f]{6}$/i.test(value)) : [];
  const thumb = "size-4 rounded-full border-2 border-background ring-1 ring-foreground/30";
  return <View class="gap-1.5">
    <Text class="text-sm font-semibold text-foreground">{props.label}</Text>
    <ColorPicker value={props.value} format="hex" class="w-full max-w-80 gap-2"
      onChange={({ value }) => props.onChange(value.slice(0, 7).toUpperCase())}>
      <View class="flex-row flex-wrap gap-2">
        <Each of={colors()} key={(color) => color}>
          {(color) => <ColorSwatch color={color()} accessibilityLabel={color()}
            class="size-7 rounded-(--radius) border border-input selected:ring-2 selected:ring-foreground focus-visible:ring-2 focus-visible:ring-ring" />}
        </Each>
      </View>
      <ColorArea class="h-24" panelClass="rounded-(--radius)" fillThumb thumbClass={thumb}
        accessibilityLabel={t("channel_config.color_area", { name: props.label })} />
      <ColorSlider channel="hue" class="h-6 justify-center px-2" trackClass="h-3 rounded-full" fillThumb thumbClass={thumb}
        accessibilityLabel={t("channel_config.color_hue", { name: props.label })} />
    </ColorPicker>
    <If when={props.hint}><Hint>{props.hint}</Hint></If>
  </View>;
}

export default function activate(api: AnserExtensions) {
  return api.register("palette", { ColorPaletteField });
}
