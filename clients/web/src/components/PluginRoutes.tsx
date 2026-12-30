import { EuiButtonEmpty } from "@elastic/eui";
import type { Api } from "../api";
import { useT } from "../preferences";
import { usePage } from "../resources";
import { Failure } from "./Common";

export function usePluginRoutes(api: Api, enabled: boolean, destination: string) {
  const t = useT();
  const routes = usePage<string>(api, enabled ? "/route-names" : undefined);
  const route = destination.startsWith("route:") ? destination.slice(6) : undefined;
  // Keep a saved route selected even when it is beyond the first page.
  const names = route && !routes.items.includes(route) ? [route, ...routes.items] : routes.items;
  return {
    route,
    options: names.map((name) => ({ value: `route:${name}`, text: t("路由 · {name}", { name }) })),
    controls: enabled && <>
      <Failure message={routes.error} retry={routes.reload} />
      {routes.next && <EuiButtonEmpty size="xs" isLoading={routes.busy} onClick={() => void routes.loadMore()}>{t("加载更多路由")}</EuiButtonEmpty>}
    </>,
  };
}
