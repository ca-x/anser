import { computed, ErrorBoundary, type Component } from "nsh";
import { Action, Choice, Field, Hint, Problem, Section, Toggle } from "../components/Controls";
import { ApiError, messageFor } from "../api";
import type { Addon, Providers, UI } from "./api";
import { AddonContext } from "./registry";

export const ui: UI = Object.freeze({ Action, Choice, Field, Hint, Problem, Section, Toggle, ApiError, messageFor });

// Use the exact same component source as the signed package for offline/dev
// fallback. Only a change to this slot should remount a form (never a poll,
// another extension or a change to a field). NSH spreads preserve getters.
export function slot<K extends Addon, P extends object>(
  name: K, select: (provider: Providers[K]) => Component<P>, BuiltIn: Component<P>,
): Component<P> {
  return props => {
    const registry = AddonContext();
    const provider = computed(() => registry?.get(name));
    return () => {
      const current = provider();
      if (!current) return <BuiltIn {...props} />;
      const Installed = select(current);
      return <ErrorBoundary fallback={() => <BuiltIn {...props} />}>
        <Installed {...props} />
      </ErrorBoundary>;
    };
  };
}
