import { t } from "nsh/i18n";
import { Text, View, type JSX } from "nsh";
import { AlertDialog, Select, Tooltip } from "nsh/base";
import { Button, Field as UiField, FieldDescription, FieldLabel, Input, Switch, Tabs, TabsList, Textarea, type ButtonVariant } from "nsh-ui";
import { Icon } from "nsh-icon";
import { ChevronDown, RotateCw } from "nsh-icon-kubai";

type ButtonKind = "primary" | "secondary" | "quiet" | "danger";

const variants: Record<ButtonKind, ButtonVariant> = {
  primary: "default",
  secondary: "outline",
  quiet: "ghost",
  danger: "destructive",
};

export function Action(props: {
  label: string;
  onPress: () => void;
  kind?: ButtonKind;
  disabled?: boolean;
  class?: string;
  testID?: string;
  accessibilityLabel?: string;
  icon?: string;
  iconOnly?: boolean;
  tooltip?: JSX.Element;
}) {
  return (
    <Button
      onPress={props.onPress}
      disabled={props.disabled}
      testID={props.testID}
      tooltip={props.tooltip}
      accessibilityLabel={props.accessibilityLabel ?? (props.iconOnly ? props.label : undefined)}
      variant={variants[props.kind ?? "secondary"]}
      size="lg"
      iconOnly={props.iconOnly}
      class={`min-h-11 ${props.iconOnly ? "min-w-11" : ""} ${props.class ?? ""}`}
    >
      <If when={props.icon}>{(icon) => <Icon icon={icon()} size={19} class={props.kind === "primary" ? "text-primary-foreground" : "text-foreground"} />}</If>
      <If when={!props.iconOnly}>{props.label}</If>
    </Button>
  );
}

export function RefreshAction(props: { onPress: () => void; loading: boolean }) {
  return <Action label={t("common.refresh")} onPress={props.onPress} disabled={props.loading}
    iconOnly icon={RotateCw} kind="quiet" tooltip={
      <Tooltip class="rounded-(--radius) border border-border bg-popover px-2 py-1 shadow-sm">
        <Text class="text-sm text-popover-foreground">{t("common.refresh")}</Text>
      </Tooltip>
    } />;
}

export function FilterGroup(props: {
  label: string;
  value: string;
  onChange: (value: string) => void;
  children?: JSX.Element;
}) {
  return (
    <Tabs value={props.value} onChange={({ value }) => props.onChange(value)}>
      <TabsList role="radiogroup" size="lg" accessibilityLabel={props.label}>
        {props.children}
      </TabsList>
    </Tabs>
  );
}

export function Field(props: {
  label: string;
  value: string;
  onChange: (value: string) => void;
  hint?: string;
  placeholder?: string;
  multiline?: boolean;
  masked?: boolean;
  keyboard?: "default" | "url" | "numeric";
  autoCapitalize?: "none" | "sentences";
  onSubmit?: () => void;
  disabled?: boolean;
  testID?: string;
}) {
  return (
    <UiField disabled={props.disabled} class="gap-1.5">
      <FieldLabel><Text class="text-sm font-semibold text-foreground">{props.label}</Text></FieldLabel>
      <If when={props.multiline} else={
        <Input
          accessibilityLabel={props.label}
          value={props.value}
          onChange={({ value }) => props.onChange(value)}
          placeholder={props.placeholder}
          masked={props.masked}
          autoCorrect={!props.masked && props.autoCapitalize === "sentences"}
          keyboardType={props.keyboard ?? "default"}
          autoCapitalize={props.autoCapitalize ?? "none"}
          disabled={props.disabled}
          onSubmit={props.onSubmit}
          testID={props.testID}
          size="lg"
          class="min-h-12 bg-card text-base"
        />
      }>
        <Textarea
          accessibilityLabel={props.label}
          value={props.value}
          onChange={({ value }) => props.onChange(value)}
          placeholder={props.placeholder}
          autoCorrect={props.autoCapitalize === "sentences"}
          autoCapitalize={props.autoCapitalize ?? "none"}
          disabled={props.disabled}
          onSubmit={props.onSubmit}
          testID={props.testID}
          size="lg"
          class="min-h-28 max-h-64 bg-card text-base"
        />
      </If>
      <If when={props.hint}>
        <FieldDescription class="text-(length:--text-aux) leading-5">{props.hint}</FieldDescription>
      </If>
    </UiField>
  );
}

export type ChoiceItem = { value: string; title: string; disabled?: boolean };

export function Choice(props: {
  label: string;
  value: string | null;
  items: ChoiceItem[];
  onChange: (value: string | null) => void;
  placeholder?: string;
  disabled?: boolean;
  renderLabel?: (value: string, title: string) => JSX.Element;
}) {
  const selectedItem = () => props.items.find((item) => item.value === props.value);
  return (
    <View class="gap-1.5">
      <Text class="text-sm font-semibold text-foreground">{props.label}</Text>
      <Select
        items={props.items}
        value={props.value}
        disabled={props.disabled}
        onChange={({ value }) =>
          props.onChange(typeof value === "string" ? value : null)
        }
        accessibilityLabel={props.label}
        offset={4}
        class="rounded-(--radius) focus-visible:ring-2 focus-visible:ring-ring disabled:opacity-50"
        popupClass="rounded-(--radius) border border-border bg-popover p-1.5 shadow-sm transition duration-150 ease-out motion-reduce:transition-none"
        popupStartingClass="opacity-0 scale-95"
        popupEndingClass="opacity-0 scale-95"
        backdropClass="bg-foreground/30"
        itemClass="min-h-12 rounded-(--radius) px-3 py-2 text-sm text-popover-foreground focus:bg-muted selected:bg-accent disabled:opacity-50"
        renderItem={props.renderLabel ? (entry) => props.renderLabel!(entry.value, entry.title) : undefined}
        trigger={
          <View class="min-h-12 flex-row items-center justify-between gap-2 rounded-(--radius) border border-input bg-card px-3 py-2.5 hover:bg-muted active:bg-accent focus-visible:ring-2 focus-visible:ring-ring disabled:opacity-50 transition duration-150 ease-out motion-reduce:transition-none">
            <If when={props.renderLabel && selectedItem()} else={<Text
              class={
                props.value == null
                  ? "flex-1 text-sm text-muted-foreground"
                  : "flex-1 text-sm text-foreground"
              }
            >
              {selectedItem()?.title ??
                props.placeholder ??
                t("controls.select_an_option")}
            </Text>}>
              {(item) => props.renderLabel?.(item().value, item().title)}
            </If>
            <Icon icon={ChevronDown} class="text-muted-foreground" />
          </View>
        }
      />
    </View>
  );
}

export function Toggle(props: {
  label: string;
  checked: boolean;
  onChange: (value: boolean) => void;
  disabled?: boolean;
}) {
  return (
    <Switch
      checked={props.checked}
      onChange={({ checked }) => props.onChange(checked)}
      disabled={props.disabled}
      accessibilityLabel={props.label}
      class="min-h-12 self-start"
    >
      {props.label}
    </Switch>
  );
}

export function Hint(props: { children?: JSX.Element }) {
  return (
    <Text class="text-(length:--text-aux) leading-5 text-muted-foreground">
      {props.children}
    </Text>
  );
}

export function Problem(props: { message: string }) {
  return (
    <If when={props.message}>
      <View
        role="alert"
        class="rounded-(--radius) border border-destructive px-3 py-2.5"
      >
        <Text class="text-sm leading-5 text-destructive">{props.message}</Text>
      </View>
    </If>
  );
}

export function ReadState(props: {
  loading: boolean;
  problem: string;
  empty: boolean;
  emptyLabel: string;
  action?: JSX.Element;
}) {
  return (
    <If when={props.empty || props.problem}>
      <View class="gap-2">
        <Problem message={props.problem} />
        <If when={props.loading && props.empty}>
          <Hint>{t("controls.loading")}</Hint>
        </If>
        <If when={!props.loading && !props.problem && props.empty}>
          <View class="items-start gap-2 rounded-(--radius) border border-border bg-card p-4">
            <Hint>{props.emptyLabel}</Hint>
            {props.action}
          </View>
        </If>
      </View>
    </If>
  );
}

export function Section(props: { title: string; children?: JSX.Element }) {
  return (
    <View class="gap-3">
      <Text role="header" class="text-(length:--text-section) font-semibold text-foreground">
        {props.title}
      </Text>
      {props.children}
    </View>
  );
}

export function Panel(props: { children?: JSX.Element; class?: string }) {
  return (
    <View
      class={`gap-4 rounded-(--radius) border border-border bg-card p-4 md:p-5 ${props.class ?? ""}`}
    >
      {props.children}
    </View>
  );
}

export async function confirm(
  title: string,
  message: string,
  label: string,
  destructive = true,
) {
  const result = await AlertDialog.show({
    title,
    description: message,
    actions: [
      { id: "cancel", label: t("common.cancel"), role: "cancel" },
      { id: "confirm", label, role: destructive ? "destructive" : "default" },
    ],
  });
  return result.action === "confirm";
}
