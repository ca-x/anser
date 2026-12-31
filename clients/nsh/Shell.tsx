import { AddonContext } from "./addons/registry";
import { TabsTrigger } from "nsh-ui";
import { UpdateDialog } from "./components/Updates";
import { t } from "nsh/i18n";
import { DesktopTray, SessionVault } from "anser-native";
import {
  cleanup,
  effect,
  LayoutAnimation,
  platform,
  reduceMotion,
  resource,
  Scroll,
  signal,
  Text,
  UrlScheme,
  View,
  windowSize,
  type Signal,
} from "nsh";
import { Button, createNavStack, NavStack, Tooltip } from "nsh/base";
import { Application, currentWindow, isAvailable as desktopAvailable, Tray } from "nsh/desktop";
import { TabBar } from "nsh/mobile";
import { Head } from "nsh/web";
import { messageFor, AnserApi, ApiError, isSignIn } from "./api";
import appIcon from "./assets/logo.png";
import { Icon } from "nsh-icon";
import { Puzzle, ChevronLeft, ChevronRight, History as HistoryIcon, IdBadge, Inbox as InboxIcon, LogOut, Route as RouteIcon, Send, Server, Settings, Tag } from "nsh-icon-kubai";
import { SpeechPlayer, speechPlayback, type SpeechPlayback } from "./components/Speech";
import { Action, FilterGroup, Hint, Panel } from "./components/Controls";
import { AccountMenu } from "./components/AccountMenu";
import { Brand, WorkspacePage } from "./components/Workspace";
import { NotificationControls, PreferenceControls } from "./components/Preferences";
import { ServerProfiles } from "./components/ServerProfiles";
import { createPreferences, type Preferences } from "./preferences";
import type { Account, Channel, NamedRoute, ProxyProfile, Topic, User } from "./contracts";
import { decodeInboxNoticeId, inboxState, systemNotifications, type InboxState, type SystemNotifications } from "./inbox";
import { pairingHint, parsePairing, type Pairing, type PairingAttempt } from "./pairing";
import { AccountEditor, Accounts } from "./pages/Accounts";
import { AboutContent } from "./pages/About";
import { Compose, composeDraft } from "./pages/Compose";
import { Connection } from "./pages/Connection";
import { Routes, RouteEditor } from "./pages/Routes";
import { History, MessageDetail } from "./pages/History";
import { Inbox, inboxDraft, InboxDetail, InboxSend } from "./pages/Inbox";
import { PluginSettings, Plugins } from "./pages/Plugins";
import { Profile } from "./pages/Profile";
import { ProxyEditor, ProxyProfiles } from "./pages/Proxies";
import { Security } from "./pages/Security";
import { TopicDetail, TopicEditor, Topics } from "./pages/Topics";
import { createServers, type Servers } from "./servers";

type Session = {
  id: number;
  inbox: Signal<InboxState | undefined>;
  api: AnserApi;
  channels: Signal<Channel[]>;
  catalogUnavailable: Signal<boolean>;
  expired: Signal<boolean>;
  authMethod?: AuthMethod;
  user?: User;
  compose: ReturnType<typeof sessionDrafts<ReturnType<typeof composeDraft>>>;
  inboxDraft: ReturnType<typeof sessionDrafts<ReturnType<typeof inboxDraft>>>;
};

type AuthMethod = "password" | "key" | "pairing";
type Section = "compose" | "topics" | "routes" | "plugins" | "accounts" | "history" | "inbox" | "more";

type Route =
  | { name: "compose"; topic?: Topic }
  | { name: "topics" }
  | { name: "topic"; topic: Topic }
  | { name: "topic-editor"; topic?: Topic }
  | { name: "routes" }
  | { name: "route-editor"; item?: NamedRoute }
  | { name: "preferences"; pairing: () => string | undefined }
  | { name: "notifications" }
  | { name: "more" }
  | { name: "servers" }
  | { name: "connect-server"; origin: string; activate: boolean; attempt: Signal<PairingAttempt | undefined> }
  | { name: "security" }
  | { name: "accounts" }
  | { name: "account-editor"; account?: Account; presetChannel?: string }
  | { name: "plugins" }
  | { name: "proxy-editor"; profile?: ProxyProfile }
  | { name: "plugin"; channel: Channel }
  | { name: "history" }
  | { name: "message"; id: string }
  | { name: "remote-message"; id: string; origin: string }
  | { name: "inbox" }
  | { name: "inbox-detail"; id: number }
  | { name: "inbox-send"; recipient?: string; forward?: ReturnType<typeof inboxDraft> };

const sections: {
  id: Section;
  title: () => string;
  icon: string;
  ios: string;
  android: string;
}[] = [
  {
    id: "compose",
    title: () => t("shell.send"),
    icon: Send,
    ios: "paperplane",
    android: "android:ic_menu_send",
  },
  {
    id: "topics",
    title: () => t("shell.topics"),
    icon: Tag,
    ios: "tag",
    android: "android:ic_menu_agenda",
  },
  {
    id: "routes",
    title: () => t("routes.tab"),
    icon: RouteIcon,
    ios: "arrow.triangle.branch",
    android: "android:ic_menu_directions",
  },
  {
    id: "accounts",
    title: () => t("accounts.channel_accounts"),
    icon: IdBadge,
    ios: "person.crop.circle",
    android: "android:ic_menu_manage",
  },
  {
    id: "plugins", title: () => t("plugins.title"), icon: Puzzle,
    ios: "puzzlepiece", android: "android:ic_menu_manage",
  },
  {
    id: "history",
    title: () => t("shell.deliveries"),
    icon: HistoryIcon,
    ios: "clock",
    android: "android:ic_menu_recent_history",
  },
  {
    id: "inbox",
    title: () => t("common.inbox"),
    icon: InboxIcon,
    ios: "tray",
    android: "android:ic_dialog_email",
  },
  {
    id: "more",
    title: () => t("shell.more"),
    icon: Settings,
    ios: "ellipsis.circle",
    android: "android:ic_menu_more",
  },
];

export function AnserApp() {
  return appWithPreferences(createPreferences());
}

export function appWithPreferences(preferences: Preferences) {
  const servers = createServers();
  let restoreWindow = () => {};
  if (desktopAvailable && platform.os !== "web") {
    const appWindow = currentWindow();
    const restore = () => {
      appWindow.show();
      appWindow.focus();
    };
    restoreWindow = restore;
    const flush = () => Promise.all([servers.flush(), preferences.flush()]).then(() => {});
    let quitting = false;
    const quit = () => {
      if (quitting) return;
      quitting = true;
      void flush().finally(() => Application.quit());
    };
    appWindow.set({ closeOnPress: false });
    let checkingTray = false;
    appWindow.on("closePress", () => {
      if (preferences.settings().closeBehavior !== "tray") {
        quit();
        return;
      }
      if (platform.os !== "linux") {
        appWindow.hide();
        return;
      }
      if (checkingTray) return;
      checkingTray = true;
      void DesktopTray.hostAvailable().then((available) => {
        if (quitting || preferences.settings().closeBehavior !== "tray") return;
        if (available) appWindow.hide();
        else appWindow.minimize();
      }, () => appWindow.minimize()).finally(() => { checkingTray = false; });
    });
    // Some packaged NSH hosts only expose secondInstance. The tray can
    // restore the window on every host, including those without reopen.
    try {
      cleanup(Application.on("reopen", restore));
    } catch {
      if (platform.os === "linux" || platform.os === "windows")
        cleanup(Application.on("secondInstance", restore));
    }
    cleanup(Application.on("quit", flush));
    cleanup(Application.on("quitRequest", quit));
    effect(() => {
      const title = t("workspace.anser");
      appWindow.set({ title });
      Tray.set(preferences.settings().closeBehavior === "tray" ? {
        icon: appIcon,
        tooltip: title,
        onClick: restore,
        menu: [
          { label: t("preferences.show_window"), onSelect: restore },
          { label: t("preferences.quit"), onSelect: quit },
        ],
      } : null);
    });
    cleanup(() => Tray.set(null));
  }
  const session = signal<Session | undefined>(undefined);
  const sessions = signal<Session[]>([]);
  let sessionId = 0;
  const speech = speechPlayback(preferences);
  const inboxRoute = signal<{ server: number; id?: number }>();
  function switchServer(origin: string) {
    const next = sessions().find((item) => item.api.origin === origin);
    if (!next) return;
    servers.remember(origin, true);
    session.set(next);
  }
  const notifications = systemNotifications(preferences, (notice, action) => {
    const target = decodeInboxNoticeId(notice);
    if (!target) return;
    const connection = sessions().find((item) => item.id === target.sessionId && !item.expired());
    if (!connection) return;
    const inbox = connection.inbox();
    const item = inbox?.items().find(entry => entry.id === target.id);
    if (target.id !== undefined && !item) return;
    if (inbox && item && action === "read") {
      void inbox.markRead(item.id).catch(error => inbox.problem.set(messageFor(error)));
      return;
    }
    if (item && action === "play") speech.replay(connection.api.origin, item);
    // Opening a question never submits an answer without confirmation.
    switchServer(connection.api.origin);
    inboxRoute.set({ server: connection.id, id: target.id });
    restoreWindow();
  }, () => sessions().reduce((sum, connection) => sum + (connection.inbox()?.unread() ?? 0), 0));
  const pairing = signal<Pairing | undefined>(undefined);
  const linkError = signal("");
  const disconnecting = signal(false);
  const questionLink = signal<{origin:string;id:string}>();
  effect(() => {
    const link = questionLink();
    if (!link) return;
    const connection = sessions().find(item => item.api.origin === link.origin && item.user && !item.expired());
    const inbox = connection?.inbox();
    if (!connection || !inbox) return;
    questionLink.set(undefined);
    void connection.api.receivedQuestion(link.id).then(question => {
      if (!sessions().includes(connection) || connection.expired()) return;
      const id = question.inbox_id;
      inbox.items.update(rows => rows.some(row => row.id === id) ? rows : [{ id, interaction_id: link.id, interaction_status: question.status,
        title: question.title, body: question.body, format: "text", created_at: question.created_at, interaction_expires_at: question.expires_at, read_at: null, starred: false, archived: false, pinned: false }, ...rows]);
      switchServer(link.origin);
      inboxRoute.set({server:connection.id,id});
    }).catch(error => linkError.set(messageFor(error)));
  });
  const listener = UrlScheme.on("open", ({ url }) => {
    try {
      const match = /^anser:\/\/answer\?server=([^&]+)&id=([a-f0-9]{32})$/.exec(url);
      if (match) {
        questionLink.set({origin:decodeURIComponent(match[1]), id:match[2]});
        restoreWindow();
        return;
      }
      pairing.set(parsePairing(url));
      restoreWindow();
      linkError.set("");
    } catch (error) {
      linkError.set(messageFor(error));
    }
  });
  cleanup(() => {
    listener();
    for (const connection of sessions()) connection.api.close();
  });

  function handlePairing(invite: Pairing) {
    if (pairing() === invite) pairing.set(undefined);
  }

  function connected(
    api: AnserApi,
    channels: Channel[],
    user?: User,
    activate = true,
    catalogUnavailable = false,
    authMethod?: AuthMethod,
  ) {
    linkError.set("");
    const previous = sessions().find((item) => item.api.origin === api.origin);
    const reauth = previous && previous.expired() && previous.user && previous.user.id === user?.id ? previous : undefined;
    if (previous) {
      speech.forget(previous.api.origin);
      if (previous.authMethod && previous.authMethod !== "key" && !previous.expired()) {
        void previous.api.logout().catch(() => undefined).finally(() => previous.api.close());
      } else previous.api.close();
    }
    const expired = signal(false);
    api.onUnauthorized = () => {
      if (!sessions().some(entry => entry.api === api)) return;
      expired.set(true);
      servers.forget(api.origin);
    };
    const connection = {
      id: ++sessionId,
      inbox: signal<InboxState | undefined>(),
      api,
      channels: signal(channels),
      catalogUnavailable: signal(catalogUnavailable),
      expired,
      authMethod,
      user,
      compose: reauth?.compose ?? sessionDrafts(composeDraft),
      inboxDraft: reauth?.inboxDraft ?? sessionDrafts(inboxDraft),
    };
    sessions.update((items) => [...items.filter((item) => item !== previous), connection]);
    servers.remember(api.origin, activate);
    if (activate || (previous && session() === previous)) session.set(connection);
  }

  let started = false;
  let live = true;
  const restoring = new Set<AnserApi>();
  cleanup(() => {
    live = false;
    for (const api of restoring) api.close();
  });
  effect(() => {
    if (started || platform.os === "web" || !servers.ready() || !preferences.ready()) return;
    started = true;
    const last = servers.last();
    const saved = servers.items().filter(item => item.slot);
    // Prefer the last server but don't strand other restored sessions behind
    // the login screen when it has expired or was a memory-only API key.
    void Promise.all(saved.map(({ origin, slot }) => restore(origin, slot!, origin === last))).then(() => {
      if (!live || session()) return;
      const fallback = sessions().find(item => !item.expired());
      if (fallback) switchServer(fallback.api.origin);
    });
  });

  async function restore(origin: string, slot: string, preferred: boolean) {
    const current = () => live && servers.slotFor(origin) === slot && !sessions().some(entry => entry.api.origin === origin);
    let api: AnserApi | undefined;
    try {
      const raw = await SessionVault.load(slot);
      if (!current()) return;
      const saved = raw && JSON.parse(raw);
      if (!saved || saved.origin !== origin || typeof saved.token !== "string" || !saved.token ||
          (saved.method !== "password" && saved.method !== "pairing")) {
        servers.forget(origin);
        return;
      }
      api = new AnserApi(origin, saved.token);
      restoring.add(api);
      const user = await api.me();
      if (!current()) return;
      if (!isSignIn({ token: saved.token, user })) {
        servers.vaultError.set(true);
        return;
      }
      let unavailable = false;
      const channels = await api.channels().catch(error => {
        if (error instanceof ApiError && error.status === 401) throw error;
        unavailable = true;
        return [];
      });
      if (!current()) return;
      restoring.delete(api);
      connected(api, channels, user, preferred && !session(), unavailable, saved.method);
    } catch (error) {
      if (!current()) return;
      if (error instanceof ApiError && error.status === 401) servers.forget(origin);
      else servers.vaultError.set(true);
    } finally {
      if (api && restoring.delete(api)) api.close();
    }
  }

  async function signOut() {
    const current = session();
    if (!current || disconnecting()) return;
    disconnecting.set(true);
    servers.forget(current.api.origin);
    // Remove local session, screens, and notification previews immediately.
    const remaining = sessions().filter((item) => item !== current);
    sessions.set(remaining);
    speech.forget(current.api.origin);
    const next = remaining.find((item) => !item.expired()) ?? remaining[0];
    session.set(next);
    if (next) servers.remember(next.api.origin, true);
    if (current.authMethod !== "key" && current.user)
      void current.api
        .logout()
        .catch(() => undefined)
        .finally(() => current.api.close());
    else current.api.close();
    disconnecting.set(false);
  }

  return (
    <AddonContext.Provider value={preferences.addons.registry}>
    <View class="flex-1 bg-background" testID="app-background">
      {platform.os === "web" && <Head title={t("workspace.anser")} />}
      <Each of={sessions()} key={(connection) => connection.id}>
        {(connection) => <If when={!connection().expired()}>
          <InboxConnection preferences={preferences} session={connection()} speech={speech} notifications={notifications} />
        </If>}
      </Each>
      <UpdateDialog preferences={preferences} />
      <SpeechPlayer state={speech} />
      <If when={servers.vaultError()}><Hint>{t("connection.vault_error")}</Hint></If>
      <If when={preferences.ready() && servers.ready()}>
        <If
          when={session()}
          else={
            <Connection
              preferences={preferences}
              servers={servers}
              incomingLink={pairing()}
              linkError={linkError()}
              onPairingHandled={handlePairing}
              onConnect={(api, channels, user, missingCatalog, method) => connected(api, channels, user, true, missingCatalog, method)}
            />
          }
        >
          {(active) => (
            <Each of={[active()]} key={(current) => current.id}>
              {(current) => (
                <Workspace
                  preferences={preferences}
                  servers={servers}
                  session={current()}
                  sessions={sessions()}
                  onSwitch={switchServer}
                  speech={speech}
                  notifications={notifications}
                  inboxRoute={inboxRoute}
                  onConnect={connected}
                  onDisconnect={signOut}
                  pendingPairing={pairing()}
                  onDismissPairing={handlePairing}
                />
              )}
            </Each>
          )}
        </If>
      </If>
    </View>
    </AddonContext.Provider>
  );
}

function InboxConnection(props: {
  preferences: Preferences;
  session: Session;
  speech: SpeechPlayback;
  notifications: SystemNotifications;
}) {
  const { session, speech, notifications } = props;
  if (!session.user) return null;
  const { origin } = session.api;
  const inbox = inboxState(session.api, (items) => {
    if (!props.preferences.ready() || props.preferences.muted(origin)) return;
    const queued = speech.received(origin, items);
    notifications.received(session.id, items, queued);
  }, notifications, session.id);
  session.inbox.set(inbox);
  cleanup(() => session.inbox.set(undefined));
  return null;
}

// Scope unsent work and pending request keys to the current server session.
function sessionDrafts<T>(create: (destination: string) => T) {
  const drafts = new Map<string, T>();
  return (destination = "") => {
    const existing = drafts.get(destination);
    if (existing !== undefined) return existing;
    const draft = create(destination);
    drafts.set(destination, draft);
    return draft;
  };
}

function Workspace(props: {
  session: Session;
  sessions: Session[];
  preferences: Preferences;
  servers: Servers;
  onSwitch: (origin: string) => void;
  speech: SpeechPlayback;
  notifications: SystemNotifications;
  inboxRoute: Signal<{ server: number; id?: number } | undefined>;
  onConnect: (api: AnserApi, channels: Channel[], user?: User, activate?: boolean,
    catalogUnavailable?: boolean, authMethod?: AuthMethod) => void;
  onDisconnect: () => void;
  pendingPairing?: Pairing;
  onDismissPairing: (invite: Pairing) => void;
}) {
  const { api, user } = props.session;
  const profile = resource(Boolean(user), (_, { signal }) =>
    api.profile(signal),
  );
  const showProfile = signal(false);
  const displayName = () => profile()?.nickname || user?.username || "";
  const serverName = () => props.servers.label(api.origin);
  const isConnected = (origin: string) => props.sessions.some((item) => item.api.origin === origin && !item.expired());
  const channels = props.session.channels;
  const outboundChannels = () => channels().filter((channel) => channel.direction !== "ingress");
  const accountsRevision = signal(0);
  const routesRevision = signal(0);
  const proxyRevision = signal(0);
  const nav = createNavStack<Route>([{ name: "compose" }]);
  const draftFor = props.session.compose;
  const inboxDraftFor = props.session.inboxDraft;
  const selection = signal<Section>("compose");
  const systemTabs = platform.os === "ios" || platform.os === "android";
  const wide = () => !systemTabs && windowSize().width >= 780;
  const collapsed = () => wide() && props.preferences.settings().sidebarCollapsed === true;

  const globalAdmin = () => {
    const permissions = channels().filter(
      (channel) => channel.can_manage !== undefined,
    );
    return permissions.length
      ? permissions.some((channel) => channel.can_manage)
      : user?.admin === true;
  };
  const accountAdmin = globalAdmin;
  const open = (page: Route) => nav.push(page);
  const openConnection = (origin: string, activate: boolean, invitation?: Pairing) => open({
    name: "connect-server", origin, activate,
    attempt: signal<PairingAttempt | undefined>(invitation?.code ? { invitation } : undefined),
  });
  const back = () => nav.pop();
  const preferenceTab = signal("general");
  const openPreferences = () => {
    const current = nav.routes().at(-1);
    if (current?.name === "preferences") return;
    const attempt = current?.name === "connect-server" ? current.attempt : undefined;
    open({
      name: "preferences",
      pairing: () => pairingHint(attempt?.(),
        props.session.authMethod === "pairing" && !props.session.expired() ? api.origin : undefined),
    });
  };
  const finishAccountEdit = () => {
    accountsRevision.update((revision) => revision + 1);
    back();
  };
  const openServers = () => {
    if (nav.routes().at(-1)?.name !== "servers") open({ name: "servers" });
  };
  const showingServers = () => nav.routes().at(-1)?.name === "servers";
  function selectServer(origin: string) {
    if (origin === api.origin && !props.session.expired()) return;
    if (isConnected(origin)) props.onSwitch(origin);
    else openConnection(origin, true);
  }
  const go = (tab: Section) => {
    if (selection() !== tab || nav.routes().length !== 1) {
      selection.set(tab);
      nav.setRoutes([{ name: tab }]);
    }
  };
  const speech = props.speech;
  const inbox = () => props.session.inbox();
  effect(() => {
    const target = props.inboxRoute();
    if (target?.server !== props.session.id || !inbox()) return;
    selection.set("inbox");
    nav.setRoutes(target.id === undefined
      ? [{ name: "inbox" }]
      : [{ name: "inbox" }, { name: "inbox-detail", id: target.id }]);
    props.inboxRoute.set(undefined);
  });
  // Keep the native tab bar within five destinations for signed-in admins.
  const topicsInMore = () => systemTabs && globalAdmin() && Boolean(user);
  const activeSection = () => (!wide() && (selection() === "accounts" || selection() === "plugins")) || (topicsInMore() && selection() === "topics") ? "more" : selection();
  const enabledSections = () => sections.filter((tab) =>
    (tab.id !== "plugins" || (globalAdmin() && wide())) &&
    (tab.id !== "routes" || globalAdmin()) &&
    (tab.id !== "topics" || !topicsInMore()) &&
    (tab.id !== "inbox" || Boolean(user)) &&
    (tab.id !== "accounts" || (accountAdmin() && wide())) &&
    (tab.id !== "more" || !wide()),
  );

  const loadingCatalog = signal(false);
  async function retryCatalog() {
    if (loadingCatalog() || props.session.expired()) return;
    loadingCatalog.set(true);
    try {
      channels.set(await api.channels());
      props.session.catalogUnavailable.set(false);
    } catch {
      props.session.catalogUnavailable.set(true);
    } finally {
      loadingCatalog.set(false);
    }
  }

  let attemptedCatalog = false;
  effect(() => {
    if (props.session.catalogUnavailable() && !attemptedCatalog) {
      attemptedCatalog = true;
      void retryCatalog();
    }
  });

  const badge = (tab: Section) => {
    const count = tab === "inbox" ? (inbox()?.unread() ?? 0) : 0;
    return count ? (count > 99 ? "99+" : String(count)) : undefined;
  };

  const links = () => (
    <Each of={enabledSections()} key={(tab) => tab.id}>
      {(tab) => {
        const selected = () => !showingServers() && activeSection() === tab().id;
        return (
          <Button
            onPress={() => go(tab().id)}
            accessibilityLabel={collapsed() ? (badge(tab().id) ? `${tab().title()} (${badge(tab().id)})` : tab().title()) : undefined}
            selected={selected()}
            tooltip={collapsed() ? navigationTip(tab().title()) : undefined}
            class={`min-h-11 rounded-(--radius) items-center hover:bg-muted active:bg-accent focus-visible:ring-2 focus-visible:ring-ring transition-colors duration-100 motion-reduce:transition-none ${collapsed() ? "justify-center" : wide() ? "flex-row gap-2.5 px-3 py-2" : "min-w-0 flex-1 justify-center gap-0.5 px-1 py-1"} ${selected() ? "bg-accent" : ""}`}
          >
            <Icon icon={tab().icon} size={22} class={selected() ? "text-accent-foreground" : "text-muted-foreground"} />
            <If when={!collapsed()}><Text
              class={`${wide() ? "text-sm" : "text-center text-xs"} ${selected() ? "font-semibold text-accent-foreground" : "text-foreground"}`}
            >
              {tab().title()}
              {badge(tab().id) ? ` (${badge(tab().id)})` : ""}
            </Text>
            </If>
          </Button>
        );
      }}
    </Each>
  );

  return (
    <View class="flex-1">
      <If when={props.pendingPairing}>
        {(invite) => (
          <View class="flex-row flex-wrap items-center gap-2 border-b border-border bg-card px-4 pt-[env(safe-area-inset-top)]">
            <Text class="flex-1 text-sm text-foreground">
              {t("shell.invitation_from_server", { origin: invite().origin })}
            </Text>
            <Action
              label={t("shell.review_invitation")}
              onPress={() => {
                const invitation = invite();
                openConnection(invitation.origin, true, invitation);
                props.onDismissPairing(invitation);
              }}
            />
            <Action
              label={t("shell.ignore")}
              kind="quiet"
              onPress={() => props.onDismissPairing(invite())}
            />
          </View>
        )}
      </If>
      <If when={props.session.expired() || props.session.catalogUnavailable()}>
        <View class="flex-row flex-wrap items-center justify-between gap-2 border-b border-border bg-card px-4 py-1">
          <Hint>{t(props.session.expired() ? "shell.session_expired" : "shell.catalog_unavailable")}</Hint>
          <Action label={t(props.session.expired() ? "servers.sign_in" : "common.refresh")} kind="quiet"
            disabled={loadingCatalog()} onPress={() => props.session.expired() ? selectServer(api.origin) : void retryCatalog()} />
        </View>
      </If>
      <View class={wide() ? "flex-1 flex-row" : "flex-1"}>
        <If when={wide()}>
          <View
            role="navigation"
            testID="desktop-sidebar"
            class={`shrink-0 gap-3 border-r border-border bg-sidebar pt-4 pb-3 ${collapsed() ? "w-16 px-2" : "w-52 px-3"}`}
          >
            <View class={`min-w-0 items-center ${collapsed() ? "gap-2" : "flex-row justify-between gap-2 pl-1"}`}>
              <Brand compact iconOnly={collapsed()} />
              <Button
                accessibilityLabel={t(collapsed() ? "shell.expand_sidebar" : "shell.collapse_sidebar")}
                tooltip={navigationTip(t(collapsed() ? "shell.expand_sidebar" : "shell.collapse_sidebar"))}
                class="min-h-11 min-w-11 items-center justify-center rounded-(--radius) hover:bg-muted active:bg-accent focus-visible:ring-2 focus-visible:ring-ring transition duration-150 ease-out active:scale-95 motion-reduce:transition-none motion-reduce:active:scale-100"
                onPress={() => {
                  if (!reduceMotion()) LayoutAnimation.configureNext(
                    LayoutAnimation.create(180, "easeInEaseOut", "opacity"),
                  );
                  props.preferences.toggleSidebar();
                }}
              >
                <Icon
                  icon={collapsed() ? ChevronRight : ChevronLeft}
                  class="text-foreground"
                />
              </Button>
            </View>
            <Scroll class="min-h-0 flex-1">
            <View class="gap-0.5">
              {links()}
              <Button
                accessibilityLabel={t("servers.title")}
                selected={showingServers()}
                tooltip={collapsed() ? navigationTip(t("servers.title")) : undefined}
                class={`min-h-11 items-center rounded-(--radius) hover:bg-muted active:bg-accent focus-visible:ring-2 focus-visible:ring-ring transition-colors duration-100 motion-reduce:transition-none ${collapsed() ? "justify-center" : "flex-row gap-2.5 px-3 py-2"} ${showingServers() ? "bg-accent" : ""}`}
                onPress={openServers}
              >
                <Icon icon={Server} size={22} class="text-muted-foreground" />
                <If when={!collapsed()}>
                  <Text class={showingServers() ? "text-sm font-semibold text-accent-foreground" : "text-sm text-foreground"}>{t("servers.title")}</Text>
                </If>
              </Button>
            </View>
            </Scroll>
            <View class="shrink-0 gap-0.5 border-t border-border pt-2">
              <If
                when={user}
                else={
                  <If when={!collapsed()}><View class="gap-1 px-3 pb-2">
                    <Hint>{t("shell.api_key_session")}</Hint>
                    <Text
                      class="line-clamp-1 text-sm text-muted-foreground"
                    >
                      {serverName()}
                    </Text>
                  </View></If>
                }
              >
                <AccountMenu
                  name={displayName()}
                  avatar={profile()?.avatar}
                  server={serverName()}
                  iconOnly={collapsed()}
                  onProfile={() => showProfile.set(true)}
                  onSecurity={() => open({ name: "security" })}
                />
              </If>
              <Action
                label={t("preferences.title")}
                icon={Settings}
                iconOnly={collapsed()}
                tooltip={collapsed() ? navigationTip(t("preferences.title")) : undefined}
                onPress={openPreferences}
                kind="quiet"
                class="self-start"
              />
              <Action
                label={t("shell.disconnect")}
                accessibilityLabel={t("shell.disconnect")}
                icon={LogOut}
                iconOnly={collapsed()}
                tooltip={collapsed() ? navigationTip(t("shell.disconnect")) : undefined}
                onPress={() => props.onDisconnect()}
                kind="quiet"
                class="self-start"
              />
            </View>
          </View>
        </If>
        <NavStack state={nav} class="min-w-0 flex-1">
          {(route) => {
            switch (route.name) {
              case "compose":
                return (
                  <Compose
                    api={api}
                    channels={outboundChannels()}
                    canManageTargets={globalAdmin()}
                    onManageChannels={() => wide() ? go("accounts") : open({ name: "accounts" })}
                    draft={draftFor(route.topic?.name)}
                    servers={props.servers}
                    connections={props.sessions.filter((item) => !item.expired()).map((item) => item.api)}
                    onConnectServer={(origin) => openConnection(origin, false)}
                    onServerDelivery={(origin, id) => {
                      if (origin === api.origin) open({ name: "message", id });
                      else open({ name: "remote-message", origin, id });
                    }}
                    fixedTopic={route.topic}
                    onBack={route.topic ? back : undefined}
                    onAccepted={(id) => {
                      const top = nav.routes().at(-1);
                      if (
                        top?.name === "compose" &&
                        top.topic?.name === route.topic?.name
                      )
                        open({ name: "message", id });
                    }}
                  />
                );
              case "accounts":
                return (
                  <Accounts
                    api={api}
                    channels={outboundChannels()}
                    revision={accountsRevision()}
                    onOpen={(account) =>
                      open({ name: "account-editor", account })
                    }
                    onCreate={() => open({ name: "account-editor" })}
                  />
                );
              case "account-editor":
                return (
                  <AccountEditor
                    api={api}
                    channels={outboundChannels()}
                    account={route.account}
                    presetChannel={route.presetChannel}
                    canManageProxies={globalAdmin()}
                    onBack={back}
                    onSaved={finishAccountEdit}
                    onDeleted={finishAccountEdit}
                  />
                );
              case "plugins":
                return (
                  <Plugins
                    api={api}
                    channels={channels()}
                    onOpen={(channel) => open({ name: "plugin", channel })}
                    onRefresh={channels.set}
                  />
                );
              case "proxy-editor":
                return (
                  globalAdmin() && (
                    <ProxyEditor
                      api={api}
                      profile={route.profile}
                      onBack={back}
                      onSaved={() => {
                        proxyRevision.update((revision) => revision + 1);
                        back();
                      }}
                    />
                  )
                );
              case "plugin":
                return (
                  <PluginSettings
                    api={api}
                    channel={
                      channels().find(
                        (channel) => channel.id === route.channel.id,
                      ) ?? route.channel
                    }
                    admin={globalAdmin()}
                    revision={accountsRevision()}
                    onBack={back}
                    onOpenAccount={(account) =>
                      open({ name: "account-editor", account })
                    }
                    onCreateAccount={() =>
                      open({
                        name: "account-editor",
                        presetChannel: route.channel.id,
                      })
                    }
                    onChange={(updated) =>
                      channels.update((items) =>
                        items.map((channel) =>
                          channel.id === updated.id ? updated : channel,
                        ),
                      )
                    }
                  />
                );
              case "topics":
                return (
                  <Topics
                    api={api}
                    admin={accountAdmin()}
                    onOpen={(topic) => open({ name: "topic", topic })}
                    onCreate={() => open({ name: "topic-editor" })}
                  />
                );
              case "topic":
                return (
                  <TopicDetail
                    api={api}
                    topic={route.topic}
                    username={user?.username}
                    admin={accountAdmin()}
                    onBack={back}
                    onEdit={() =>
                      open({ name: "topic-editor", topic: route.topic })
                    }
                    onPublish={() =>
                      open({ name: "compose", topic: route.topic })
                    }
                  />
                );
              case "topic-editor":
                return (
                  <TopicEditor
                    api={api}
                    channels={outboundChannels()}
                    topic={route.topic}
                    onBack={back}
                    onSaved={(topic) =>
                      nav.setRoutes([
                        { name: "topics" },
                        { name: "topic", topic },
                      ])
                    }
                    onDeleted={() => nav.setRoutes([{ name: "topics" }])}
                  />
                );
              case "preferences":
                return (
                  <WorkspacePage title={t("preferences.title")} back={back}>
                    <If when={route.pairing()}>{(message) => <Hint>{message()}</Hint>}</If>
                    <Scroll horizontal>
                      <FilterGroup label={t("preferences.title")} value={preferenceTab()} onChange={preferenceTab.set}>
                        <TabsTrigger value="general">{t("preferences.general")}</TabsTrigger>
                        <TabsTrigger value="notifications">{t("preferences.notifications")}</TabsTrigger>
                        <TabsTrigger value="servers">{t("servers.title")}</TabsTrigger>
                        <If when={globalAdmin()}><TabsTrigger value="proxy">{t("preferences.proxy")}</TabsTrigger></If>
                        <TabsTrigger value="about">{t("about.title")}</TabsTrigger>
                      </FilterGroup>
                    </Scroll>
                    <If when={preferenceTab() === "general"}><PreferenceControls preferences={props.preferences} /></If>
                    <If when={preferenceTab() === "notifications"}><NotificationControls preferences={props.preferences} origin={api.origin} notifications={props.notifications} speech={speech} /></If>
                    <If when={preferenceTab() === "servers"}><ServerProfiles servers={props.servers} active={props.session.expired() ? undefined : api.origin} isConnected={isConnected} onChoose={selectServer} onConnect={selectServer} /></If>
                    <If when={globalAdmin() && preferenceTab() === "proxy"}>
                      <ProxyProfiles api={api} revision={proxyRevision()} onOpen={(profile) => open({ name: "proxy-editor", profile })} onCreate={() => open({ name: "proxy-editor" })} />
                    </If>
                    <If when={preferenceTab() === "about"}><AboutContent preferences={props.preferences} api={api} /></If>
                  </WorkspacePage>
                );
              case "notifications":
                return <WorkspacePage title={t("inbox.notification_settings")} back={back}>
                  <NotificationControls preferences={props.preferences} origin={api.origin} notifications={props.notifications} speech={speech} />
                </WorkspacePage>;
              case "more":
                return <WorkspacePage title={t("shell.more")}>
                  <Panel>
                    <If when={user}>
                      <AccountMenu name={displayName()} avatar={profile()?.avatar} server={serverName()}
                        onProfile={() => showProfile.set(true)} onSecurity={() => open({ name: "security" })} />
                    </If>
                    <If when={topicsInMore()}><Action label={t("shell.topics")} onPress={() => go("topics")} /></If>
                    <Action label={t("servers.title")} onPress={openServers} />
                    <If when={accountAdmin()}>
                      <Action label={t("accounts.channel_accounts")} onPress={() => open({ name: "accounts" })} />
                    </If>
                    <If when={globalAdmin()}><Action label={t("plugins.title")} onPress={() => open({ name: "plugins" })} /></If>
                    <Action label={t("preferences.title")} onPress={openPreferences} />
                    <Action label={t("shell.disconnect_2")} kind="quiet" onPress={props.onDisconnect} />
                  </Panel>
                </WorkspacePage>;
              case "servers":
                return (
                  <WorkspacePage title={t("servers.title")} back={back}>
                    <ServerProfiles servers={props.servers} active={props.session.expired() ? undefined : api.origin} isConnected={isConnected} onChoose={selectServer} onConnect={selectServer} />
                  </WorkspacePage>
                );
              case "connect-server":
                return (
                  <WorkspacePage title={t("servers.sign_in")} back={back}>
                    <Connection
                      preferences={props.preferences}
                      servers={props.servers}
                      initialOrigin={route.origin}
                      attempt={route.attempt}
                      isConnected={isConnected}
                      embedded
                      onConnect={(next, nextChannels, nextUser, missingCatalog, method) => {
                        props.onConnect(next, nextChannels, nextUser, route.activate, missingCatalog, method);
                        if (!route.activate || next.origin === api.origin) back();
                      }}
                    />
                  </WorkspacePage>
                );
              case "security":
                return user && <Security api={api} onBack={back} />;
              case "routes":
                return <Routes api={api} revision={routesRevision()}
                  onEdit={(item) => open({ name: "route-editor", item })} />;
              case "route-editor":
                return <RouteEditor api={api} item={route.item} channels={outboundChannels()} onBack={back}
                  onSaved={() => { routesRevision.update(n => n + 1); back(); }} />;
              case "history":
                return (
                  <History
                    api={api}
                    onOpen={(id) => open({ name: "message", id })}
                  />
                );
              case "message":
                return (
                  <MessageDetail
                    api={api}
                    speech={speech}
                    channels={channels()}
                    id={route.id}
                    onBack={back}
                    onReplay={
                      accountAdmin()
                        ? (id) => open({ name: "message", id })
                        : undefined
                    }
                  />
                );
              case "remote-message": {
                const remote = props.sessions.find((item) => item.api.origin === route.origin && !item.expired());
                return remote
                  ? <MessageDetail api={remote.api} channels={remote.channels()} speech={speech} id={route.id} onBack={back} />
                  : <WorkspacePage title={t("history.delivery_details")} back={back}>
                      <Action label={t("servers.sign_in")} onPress={() => selectServer(route.origin)} />
                    </WorkspacePage>;
              }
              case "inbox":
                return <If when={inbox()}>{(state) =>
                  <Inbox state={state()} notifications={props.notifications} addons={props.preferences.addons}
                    onNotificationSettings={() => open({ name: "notifications" })}
                    sources={props.sessions.flatMap(connection => {
                      const current = connection.inbox();
                      return !connection.expired() && current ? [{ id: connection.id, label: props.servers.label(connection.api.origin), state: current }] : [];
                    })}
                    onOpen={(id, server) => {
                      if (server === undefined || server === props.session.id) return open({ name: "inbox-detail", id });
                      const connection = props.sessions.find(s => s.id === server && !s.expired());
                      if (!connection?.inbox()?.items().some(item => item.id === id)) return;
                      props.inboxRoute.set({ server, id });
                      props.onSwitch(connection.api.origin);
                    }}
                    onSend={() => open({ name: "inbox-send" })} />
                }</If>;
              case "inbox-detail":
                return <If when={inbox()}>{(state) =>
                  <InboxDetail api={api} state={state()} speech={speech} id={route.id} onBack={back}
                    onSelect={id => nav.setRoutes([{ name: "inbox" }, { name: "inbox-detail", id }])}
                    onForward={forward => open({ name: "inbox-send", forward })}
                    onReply={(recipient) => open({ name: "inbox-send", recipient })} />
                }</If>;
              case "inbox-send":
                return (
                  <InboxSend
                    api={api}
                    draft={route.forward ?? inboxDraftFor(route.recipient)}
                    canAsk={globalAdmin()}
                    canSendSpeech={globalAdmin()}
                    onBack={back}
                    onDelivery={(id) => open({ name: "message", id })}
                  />
                );
            }
          }}
        </NavStack>
        <If when={!wide()}>
          <View
            role="navigation"
            class="gap-0.5 border-t border-border bg-sidebar px-1 pb-[env(safe-area-inset-bottom)]"
          >
            <If
              when={systemTabs}
              else={<View class="flex-row gap-0.5">{links()}</View>}
            >
              <TabBar
                items={enabledSections().map((tab) => ({
                  title: tab.title(),
                  icon: platform.os === "ios" ? tab.ios : tab.android,
                  badge: badge(tab.id),
                }))}
                selectedIndex={enabledSections().findIndex(
                  (tab) => tab.id === activeSection(),
                )}
                onChange={({ index }) => {
                  const tab = enabledSections()[index];
                  if (tab) go(tab.id);
                }}
              />
            </If>

          </View>
        </If>
      </View>
      <If when={user && showProfile()}>
        <Profile
          api={api}
          username={user!.username}
          profile={profile}
          onBack={() => showProfile.set(false)}
        />
      </If>
    </View>
  );
}

function navigationTip(label: string) {
  return (
    <Tooltip
      placement="right"
      startingClass="opacity-0"
      endingClass="opacity-0"
      class="rounded-(--radius) border border-border bg-popover px-2 py-1 shadow-sm transition-opacity duration-100 motion-reduce:transition-none"
    >
      <Text class="text-sm text-popover-foreground">{label}</Text>
    </Tooltip>
  );
}
