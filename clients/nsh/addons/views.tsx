import { computed, ErrorBoundary, type Component } from "nsh";
import { Action, Choice, Field, Hint, Problem, Section, Toggle } from "../components/Controls";
import { ApiError, messageFor } from "../api";
import type { Addon, Providers, UI } from "./api";
import { AddonContext } from "./registry";

export const ui: UI = Object.freeze({ Action, Choice, Field, Hint, Problem, Section, Toggle, ApiError, messageFor });

// Only switching this provider should remount a form. The host never imports
// an extension entry. Missing providers can expose a basic host control.
export function slot<K extends Addon, P extends object>(
  name: K, select: (provider: Providers[K]) => Component<P>, Missing: Component<P> = () => null,
): Component<P> {
  return props => {
    const registry = AddonContext();
    const provider = computed(() => registry?.get(name));
    return () => {
      const current = provider();
      if (!current) return <Missing {...props} />;
      const Installed = select(current);
      return <ErrorBoundary fallback={() => <Missing {...props} />}>
        <Installed {...props} />
      </ErrorBoundary>;
    };
  };
}
