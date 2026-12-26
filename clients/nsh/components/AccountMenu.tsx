import { Text, View } from "nsh";
import { Button, Menu, MenuItem } from "nsh/base";
import { t } from "nsh/i18n";
import { Icon } from "nsh-icon";
import { ChevronDown } from "nsh-icon-kubai";
import { ProfileAvatar } from "./ProfileAvatar";

export function AccountMenu(props: {
  name: string;
  avatar?: string | null;
  server?: string;
  iconOnly?: boolean;
  onProfile: () => void;
  onSecurity: () => void;
}) {
  const itemClass =
    "min-h-11 justify-center rounded-(--radius) px-3 py-2 hover:bg-muted focus:bg-muted active:bg-accent transition-colors duration-100 motion-reduce:transition-none";
  return (
    <Menu
      placement="top"
      align="start"
      offset={4}
      class={props.server || props.iconOnly ? "min-w-0" : "min-w-0 flex-1"}
      popupClass="min-w-44 rounded-(--radius) border border-border bg-popover p-1.5 shadow-md transition duration-150 ease-out motion-reduce:transition-none"
      popupStartingClass="opacity-0 scale-95"
      popupEndingClass="opacity-0 scale-95"
      backdropClass="bg-foreground/30"
      trigger={
        <Button
          accessibilityLabel={t("profile.menu")}
          class={`min-h-12 min-w-0 flex-row items-center gap-2 rounded-(--radius) px-2 py-1.5 hover:bg-muted active:bg-accent focus-visible:ring-2 focus-visible:ring-ring transition duration-150 ease-out motion-reduce:transition-none ${props.iconOnly ? "" : "flex-1"}`}
        >
          <ProfileAvatar name={props.name} avatar={props.avatar} />
          <If when={!props.iconOnly}>
          <View class="min-w-0 flex-1 gap-0.5">
            <Text class="line-clamp-1 text-sm font-semibold text-foreground">
              {props.name}
            </Text>
            <If when={props.server}>
              <Text class="line-clamp-1 text-xs text-muted-foreground">
                {props.server}
              </Text>
            </If>
          </View>
          <Icon icon={ChevronDown} class="text-muted-foreground" />
          </If>
        </Button>
      }
    >
      <MenuItem class={itemClass} onSelect={props.onProfile}>
        <Text class="text-sm text-popover-foreground">
          {t("profile.title")}
        </Text>
      </MenuItem>
      <MenuItem class={itemClass} onSelect={props.onSecurity}>
        <Text class="text-sm text-popover-foreground">
          {t("security.title")}
        </Text>
      </MenuItem>
    </Menu>
  );
}
