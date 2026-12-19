import { Image, type ImageAsset } from "nsh";
import checkIcon from "../assets/icons/check.svg";
import chevronDownIcon from "../assets/icons/chevron-down.svg";
import chevronLeftIcon from "../assets/icons/chevron-left.svg";
import chevronRightIcon from "../assets/icons/chevron-right.svg";
import logOutIcon from "../assets/icons/log-out.svg";

export type IconName =
  | "check"
  | "chevron-down"
  | "chevron-left"
  | "chevron-right"
  | "log-out";

const icons: Record<IconName, ImageAsset> = {
  check: checkIcon,
  "chevron-down": chevronDownIcon,
  "chevron-left": chevronLeftIcon,
  "chevron-right": chevronRightIcon,
  "log-out": logOutIcon,
};

export function Icon(props: { name: IconName; class?: string }) {
  return (
    <Image
      src={icons[props.name]}
      fadeDuration={0}
      accessibilityElementsHidden
      class={`size-4 shrink-0 tint-muted-foreground ${props.class ?? ""}`}
    />
  );
}
