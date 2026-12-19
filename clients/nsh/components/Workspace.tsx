import { t } from "nsh/i18n";
import { Image, Scroll, Text, View, type JSX } from "nsh";
import { NavPage } from "nsh/base";
import { Action } from "./Controls";
import logo from "../assets/logo.png";
import chevronLeftIcon from "../assets/icons/chevron-left.svg";

export function Brand(props: { compact?: boolean; iconOnly?: boolean }) {
  return (
    <View
      class={
        props.compact
          ? "flex-row items-center gap-2.5"
          : "flex-row items-center gap-3.5"
      }
    >
      <Image
        src={logo}
        fadeDuration={0}
        class={props.compact ? "size-10" : "size-16"}
      />
      <If when={!props.iconOnly}><Text
        class={
          props.compact
            ? "text-lg font-semibold text-foreground"
            : "text-(length:--text-page) font-semibold text-foreground"
        }
      >
        {t("workspace.anser")}
      </Text>
      </If>
    </View>
  );
}

export function WorkspacePage(props: {
  title: string;
  back?: () => void;
  children?: JSX.Element;
  footer?: JSX.Element;
  headerAction?: JSX.Element;
}) {
  return (
    <NavPage
      title={props.title}
      header={
        <View class="border-b border-border bg-card">
          <View class="min-h-16 w-full max-w-4xl flex-row items-center gap-2 self-center px-4 md:px-8">
            <If when={props.back}>
              <Action
                label={t("workspace.back")}
                accessibilityLabel={t("workspace.back")}
                icon={chevronLeftIcon}
                onPress={() => props.back?.()}
                kind="quiet"
              />
            </If>
            <Text
              role="header"
              class="min-w-0 flex-1 text-xl font-semibold text-foreground md:text-2xl"
            >
              {props.title}
            </Text>
            {props.headerAction}
          </View>
        </View>
      }
    >
      <View class="flex-1 bg-background">
        <Scroll class="flex-1" keyboardDismissMode="on-drag">
          <View class="w-full max-w-4xl self-center gap-5 px-4 pt-5 pb-8 md:gap-6 md:px-8 md:pt-7">
            {props.children}
          </View>
        </Scroll>
        <If when={props.footer}>
          <View class="border-t border-border bg-card px-4 py-2.5 md:px-8">
            <View class="w-full max-w-4xl self-center">{props.footer}</View>
          </View>
        </If>
      </View>
    </NavPage>
  );
}

export function messagePreview(message?: { title: string; body: string }) {
  return (
    message?.title?.trim() ||
    message?.body?.trim().split(/\r?\n/, 1)[0] ||
    undefined
  );
}

export function RecordRow(props: {
  title: string;
  subtitle?: string;
  status?: JSX.Element;
  onPress?: () => void;
  action?: { label: string; accessibilityLabel: string };
  class?: string;
}) {
  return (
    <View
      class={`min-h-16 flex-row flex-wrap items-center gap-x-3 gap-y-1 border-b border-border px-3 py-2.5 ${props.class ?? ""}`}
    >
      <View class="min-w-24 flex-1 gap-1">
        <Text class="line-clamp-2 text-base font-medium text-foreground">
          {props.title}
        </Text>
        <If when={props.subtitle}>
          <Text class="text-(length:--text-aux) text-muted-foreground">
            {props.subtitle}
          </Text>
        </If>
      </View>
      {props.status}
      <If when={props.onPress}>
        <Action
          label={props.action?.label ?? t("workspace.view")}
          accessibilityLabel={props.action?.accessibilityLabel}
          onPress={() => props.onPress?.()}
          kind="quiet"
        />
      </If>
    </View>
  );
}
