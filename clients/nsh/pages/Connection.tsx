import { Downloads } from "../components/Downloads";
import { t } from "nsh/i18n";
import { AboutContent } from "./About";
import { Camera } from "nsh-extra";
import { PairingQr } from "anser-native";
import { appInfo, cleanup, effect, platform, Scroll, signal, type Signal, Text, untracked, View } from "nsh";
import { Tabs, TabsList, TabsTrigger } from "nsh-ui";
import { AnserApi, ApiError, validateOrigin } from "../api";
import type { Channel, User } from "../contracts";
import { pairingHint, parsePairing, type Pairing, type PairingAttempt } from "../pairing";
import {
  Action,
  Toggle,
  Choice,
  confirm,
  Field,
  Hint,
  Panel,
  Problem,
} from "../components/Controls";
import { Brand } from "../components/Workspace";
import { operation } from "../state";
import { PreferenceControls } from "../components/Preferences";
import { ServerProfiles } from "../components/ServerProfiles";
import type { Preferences } from "../preferences";
import { serverLabel, type Servers } from "../servers";

type AuthMethod = "password" | "key" | "pairing";

function canonicalOrigin(value: string) {
  try {
    return validateOrigin(value);
  } catch {
    return undefined;
  }
}

export function Connection(props: {
  preferences: Preferences;
  servers: Servers;
  initialOrigin?: string;
  embedded?: boolean;
  incomingLink?: Pairing;
  attempt?: Signal<PairingAttempt | undefined>;
  isConnected?: (origin: string) => boolean;
  linkError?: string;
  onPairingHandled?: (invitation: Pairing) => void;
  onConnect: (api: AnserApi, channels: Channel[], user?: User, catalogUnavailable?: boolean, authMethod?: AuthMethod) => void;
}) {
  const initialOrigin = props.initialOrigin ?? props.servers.last() ?? props.servers.items()[0]?.origin ?? "";
  const address = signal(initialOrigin);
  const chosenOrigin = signal<string | undefined>(initialOrigin);
  const screen = signal<"login" | "servers" | "import" | "preferences">("login");
  const showSavedServers = () => !props.embedded && props.servers.items().length > 0 && !pair()?.code;
  const saved = () => props.servers.items().some((item) => item.origin === chosenOrigin());
  const remember = signal(!appInfo().development && platform.os !== "web");
  const method = signal<"password" | "key">("password");
  const username = signal("");
  const key = signal("");
  const password = signal("");
  const verificationCode = signal("");
  const challenge = signal(false);
  const link = signal("");
  const deviceName = signal("");
  const attempt = props.attempt ?? signal<PairingAttempt | undefined>(undefined);
  const pair = () => attempt()?.invitation;
  const exchangeUnconfirmed = () => attempt()?.unconfirmed === true;
  const showAbout = signal(false);
  const connect = operation();
  const canSubmit = () => Boolean(address().trim() && (
    method() === "key" ? key().trim() : username().trim() && password() &&
      (!challenge() || verificationCode().trim())
  ));
  let pending: AnserApi | undefined;
  let seenPairing: Pairing | undefined;
  cleanup(() => pending?.close());
  effect(() => {
    const imported = props.incomingLink;
    if (imported === seenPairing || connect.busy()) return;
    seenPairing = imported;
    if (!imported) return;
    untracked(() => usePairing(imported));
    if (!imported.code) props.onPairingHandled?.(imported);
  });

  function usePairing(imported: Pairing) {
    const previous = pair();
    const sameLink = previous?.origin === imported.origin && previous.code === imported.code;
    if (!sameLink) {
      deviceName.set("");
      connect.problem.set("");
    }
    changeAddress(imported.origin);
    chosenOrigin.set(imported.origin);
    if (imported.code) resetCredentials();
    attempt.set(imported.code ? { invitation: imported, unconfirmed: sameLink && exchangeUnconfirmed() } : undefined);
    link.set("");
    screen.set("login");
  }

  function choose(origin: string) {
    if (connect.busy()) return;
    changeAddress(origin);
    chosenOrigin.set(origin);
    screen.set("login");
  }

  function changeAddress(value: string) {
    const previous = address();
    if (value === previous) return;
    const nextOrigin = canonicalOrigin(value);
    if (!nextOrigin || nextOrigin !== canonicalOrigin(previous)) resetCredentials();
    address.set(value);
    connect.problem.set("");
  }

  function resetCredentials() {
    username.set("");
    password.set("");
    key.set("");
    resetChallenge();
  }

  function resetChallenge() {
    challenge.set(false);
    verificationCode.set("");
  }

  function credentialChanged(set: (value: string) => void, value: string) {
    if (connect.busy()) return;
    set(value);
    resetChallenge();
    connect.problem.set("");
  }

  async function scanPairing() {
    const photo = await Camera.takePhoto({ maxDimension: 1600 }).catch(() => {
      throw new ApiError("camera_failed", t("connection.camera_failed"));
    });
    if (!photo || !connect.live()) return;
    const raw = await PairingQr.decode(new Uint8Array(await photo.file.arrayBuffer()));
    if (!raw) throw new ApiError("unreadable_qr", t("connection.scan_again"));
    const invitation = parsePairing(raw);
    if (!invitation.code) throw new ApiError("missing_code", t("connection.scan_again"));
    return invitation;
  }

  function submit(source: "credentials" | "link" | "camera" = "credentials") {
    if (source === "link" && exchangeUnconfirmed()) return;
    void connect.run(async () => {
      const withCode = source !== "credentials";
      const invitation = source === "camera" ? await scanPairing() : withCode ? pair() : undefined;
      if (!connect.live()) return;
      if (source === "camera" && invitation) { usePairing(invitation); return; }
      if (withCode ? !invitation?.code : !canSubmit()) return;
      const loginMethod = invitation ? "pairing" : method();
      const origin = validateOrigin(invitation?.origin ?? address());
      const loginName = username().trim();
      const loginPassword = password();
      const loginKey = key().trim();
      const loginCode = challenge() ? verificationCode().trim() : undefined;
      const pairingCode = invitation?.code;
      const replacing = Boolean(invitation && props.isConnected?.(origin));

      if (pairingCode || replacing) {
        const accepted = await confirm(
          t(replacing ? "connection.replace_existing_sign_in" : "connection.connect_using_a_pairing_code"),
          origin,
          t(replacing ? "connection.replace_sign_in" : "connection.connect_to_this_server"),
          Boolean(replacing),
        );
        if (!accepted || !connect.live()) return;
      }

      let sessionToken: string | undefined;
      let user: User | undefined;
      let api: AnserApi;
      if (loginMethod !== "key") {
        const publicApi = new AnserApi(origin, undefined);
        pending = publicApi;
        const signed = await (
          pairingCode
            ? publicApi.exchange(pairingCode, deviceName())
            : publicApi.login(loginName, loginPassword, loginCode)
        )
          .catch((error: unknown) => {
            if (!connect.live()) throw error;
            if (invitation && error instanceof ApiError && error.status === 401) {
              dismissPairing();
              throw new ApiError("pairing_rejected", t("pairing.rejected"), 401);
            }
            // A lost or malformed reply can follow a committed one-time exchange.
            if (invitation && (!(error instanceof ApiError) ||
              (error.status === undefined ? error.code !== "network_denied" : error.status >= 500))) {
              attempt.set({ invitation, unconfirmed: true });
              throw new ApiError("pairing_unconfirmed", t("pairing.unconfirmed"));
            }
            if (
              !withCode &&
              error instanceof ApiError &&
              error.code === "totp_required"
            ) {
              challenge.set(true);
            }
            verificationCode.set("");
            throw error;
          })
          .finally(() => {
            publicApi.close();
            if (pending === publicApi) pending = undefined;
          });
        if (!connect.live()) return;
        resetChallenge();
        user = signed.user;
        sessionToken = signed.token;
        api = new AnserApi(publicApi.origin, signed.token);
      } else {
        api = new AnserApi(origin, loginKey);
      }
      pending = api;
      try {
        let catalogUnavailable = false;
        const channels = await api.channels().catch((error: unknown) => {
          if (error instanceof ApiError && error.status === 401) {
            if (invitation && connect.live()) dismissPairing();
            throw error;
          }
          if (loginMethod === "key") throw error;
          // The successful exchange consumed a one-time code. Keep the session
          // and retry the catalog independently when it could not load.
          catalogUnavailable = true;
          return [];
        });
        if (!connect.live()) return;
        if (!user) user = await api.me().catch(() => undefined);
        if (!connect.live()) return;
        pending = undefined;
        resetCredentials();
        attempt.set(undefined);
        if (invitation) props.onPairingHandled?.(invitation);
        const keep = remember();
        props.onConnect(api, channels, user, catalogUnavailable, loginMethod);
        if (keep && sessionToken && loginMethod !== "key") props.servers.keep(api.origin, sessionToken, loginMethod);
        else props.servers.forget(api.origin);
      } finally {
        if (pending === api) {
          pending = undefined;
          api.close();
        }
      }
    });
  }

  function importLink() {
    void connect.run(async () => usePairing(parsePairing(link())));
  }

  function dismissPairing() {
    const invitation = pair();
    if (invitation) props.onPairingHandled?.(invitation);
    attempt.set(undefined);
    connect.problem.set("");
  }

  function back() {
    link.set("");
    connect.problem.set("");
    showAbout.set(false);
    screen.set("login");
  }

  const content = () => (
    <View class={props.embedded ? "w-full max-w-lg self-center gap-4" : "w-full max-w-lg self-center gap-4 px-4 pt-4 pb-8 md:px-6 md:pt-7"}>
      <If when={!props.embedded}>
        <View class="flex-row items-center justify-between gap-2">
          <Brand compact />
          <If when={screen() === "login"} else={
            <Action label={t("workspace.back")} kind="quiet" onPress={back} disabled={connect.busy()} />
          }>
            <Action label={t("preferences.title")} kind="quiet" onPress={() => screen.set("preferences")} disabled={connect.busy()} />
          </If>
        </View>
      </If>
      <If when={screen() === "preferences"}>
        <If when={pairingHint(attempt())}>{(message) => <Hint>{message()}</Hint>}</If>
        <PreferenceControls preferences={props.preferences} />
        <Action label={t("about.title")} kind="quiet" class="self-start" onPress={() => showAbout.update((value) => !value)} />
        <If when={showAbout()}><AboutContent preferences={props.preferences} /></If>
      </If>
      <If when={screen() === "servers"}>
        <ServerProfiles
          servers={props.servers}
          selected={address()}
          onChoose={choose}
          onChange={(previous, next) => { if (address() === previous) choose(next); }}
        />
        <Action label={t("servers.connect_another")} onPress={() => choose("")} />
      </If>
      <If when={screen() === "import"}>
        <Panel>
          <Text role="header" class="text-xl font-semibold text-foreground">{t("connection.import_connection_link")}</Text>
          <Hint>{t("connection.scan_the_pairing_qr_code_with")}</Hint>
          <Field
            label={t("connection.connection_link")}
            value={link()}
            onChange={(value) => { link.set(value); connect.problem.set(""); }}
            onSubmit={importLink}
            placeholder="anser://connect?server=…"
            disabled={connect.busy()}
            masked
          />
          <Problem message={connect.problem()} />
          <Action label={t("connection.preview_server")} kind="primary" onPress={importLink} disabled={connect.busy() || !link().trim()} />
        </Panel>
      </If>
      <If when={screen() === "login"}>
        <Panel>
          <Text role="header" class="text-xl font-semibold text-foreground">
            {t("connection.connect_to_an_anser_server")}
          </Text>
          <Problem message={exchangeUnconfirmed() ? t("pairing.unconfirmed") : connect.problem() || props.linkError || ""} />
          <If when={(platform.os === "android" || platform.os === "ios") && !pair()?.code}>
            <Action label={t("connection.scan_login")} disabled={connect.busy()} onPress={() => submit("camera")} />
            <Hint>{t("connection.scan_hint")}</Hint>
          </If>
          <If when={showSavedServers()}>
            <Choice
              label={t("servers.title")}
              value={saved() ? address() : ""}
              items={[
                ...props.servers.items().map(({ origin }) => ({ value: origin, title: props.servers.label(origin) })),
                { value: "", title: t("servers.connect_another") },
              ]}
              disabled={connect.busy()}
              onChange={(value) => choose(value ?? "")}
            />
          </If>
          <If when={!saved() && !pair()?.code}>
            <Field
              label={t("connection.server_address")}
              keyboard="url"
              value={address()}
              onChange={(value) => {
                if (connect.busy()) return;
                chosenOrigin.set(undefined);
                changeAddress(value);
              }}
              placeholder="https://anser.example.com"
              testID="server-address"
              disabled={connect.busy()}
            />
          </If>
          <If when={saved() && !showSavedServers() && !pair()?.code}>
            <Text class="text-base font-semibold text-foreground">{props.servers.label(address())}</Text>
          </If>
          <If
            when={pair()?.code}
            else={
              <View class="gap-3">
                <Tabs value={method()} class="self-start" onChange={({ value }) => {
                  if (connect.busy() || value === method()) return;
                  method.set(value === "key" ? "key" : "password");
                  key.set("");
                  password.set("");
                  resetChallenge();
                  connect.problem.set("");
                }}>
                  <TabsList size="lg" accessibilityLabel={t("connection.sign_in_method")}>
                    <TabsTrigger value="password" disabled={connect.busy()}>{t("connection.account")}</TabsTrigger>
                    <TabsTrigger value="key" disabled={connect.busy()}>{t("common.api_key")}</TabsTrigger>
                  </TabsList>
                </Tabs>
                <If
                  when={method() === "password"}
                  else={
                    <Field
                      label={t("common.api_key")}
                      value={key()}
                      onChange={(value) => credentialChanged(key.set, value)}
                      onSubmit={() => submit()}
                      masked
                      placeholder={t("connection.enter_an_api_key_issued_by")}
                      testID="api-key"
                      disabled={connect.busy()}
                    />
                  }
                >
                  <View class="gap-3">
                    <Field
                      label={t("connection.username")}
                      value={username()}
                      onChange={(value) =>
                        credentialChanged(username.set, value)
                      }
                      testID="username"
                      disabled={connect.busy()}
                    />
                    <Field
                      label={t("connection.password")}
                      value={password()}
                      onChange={(value) =>
                        credentialChanged(password.set, value)
                      }
                      onSubmit={() => {
                        if (!challenge()) submit();
                      }}
                      masked
                      testID="password"
                      disabled={connect.busy()}
                    />
                    <If when={challenge()}>
                      <Field
                        label={t("security.verification_or_recovery_code")}
                        value={verificationCode()}
                        onChange={verificationCode.set}
                        onSubmit={() => {
                          if (verificationCode().trim()) submit();
                        }}
                        masked
                        testID="verification-code"
                        disabled={connect.busy()}
                      />
                    </If>
                  </View>
                </If>
                <If when={platform.os !== "web" && method() === "password"} else={<Hint>{t("connection.your_credentials_are_kept_for_this")}</Hint>}>
                  <Toggle label={t("connection.remember")} checked={remember()} onChange={remember.set} disabled={connect.busy()} />
                </If>
                <Action
                  label={
                    connect.busy()
                      ? t("connection.connecting")
                      : t("connection.connect")
                  }
                  kind="primary"
                  onPress={() => submit()}
                  disabled={connect.busy() || !canSubmit()}
                />
              </View>
            }
          >
            <View class="gap-3">
              <View selectable class="min-w-0 gap-1">
                <Text class="text-base font-semibold text-foreground">{pair()?.origin}</Text>
                <If when={pair()?.origin && props.servers.label(pair()!.origin) !== serverLabel(pair()!.origin)}>
                  <Hint>{props.servers.label(pair()!.origin)}</Hint>
                </If>
              </View>
              <Field label={t("connection.device_name")} value={deviceName()} onChange={deviceName.set} disabled={connect.busy() || exchangeUnconfirmed()} />
              <If when={platform.os !== "web" && !exchangeUnconfirmed()}>
                <Toggle label={t("connection.remember")} checked={remember()} onChange={remember.set} disabled={connect.busy()} />
              </If>
              <If when={!exchangeUnconfirmed()}><Hint>{t("connection.confirm_that_you_trust_this_server")}</Hint></If>
              <Action
                label={t("connection.connect_using_pairing_code")}
                kind="primary"
                onPress={() => submit("link")}
                disabled={connect.busy() || exchangeUnconfirmed()}
              />
              <Action
                label={t("connection.use_another_sign_in_method")}
                kind="quiet"
                onPress={dismissPairing}
                disabled={connect.busy()}
              />
            </View>
          </If>
        </Panel>
        <If when={!props.embedded && !pair()?.code}>
          <View class="flex-row flex-wrap items-center justify-center gap-x-2">
            <Action label={t("connection.import_connection_link")} kind="quiet" disabled={connect.busy()}
              onPress={() => { connect.problem.set(""); screen.set("import"); }} />
            <Downloads />
            <Action label={t("servers.manage")} accessibilityLabel={t("servers.title")} kind="quiet" disabled={connect.busy()}
              onPress={() => screen.set("servers")} />
          </View>
        </If>
      </If>
    </View>
  );
  return props.embedded
    ? content()
    : <Scroll class="flex-1 bg-background" keyboardDismissMode="on-drag">{content()}</Scroll>;
}
