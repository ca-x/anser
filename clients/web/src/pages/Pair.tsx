import { useEffect, useId, useMemo, useRef, useState } from "react";
import { InboxUsers, type DeviceGroup } from "../components/InboxUsers";
import { DownloadButton } from "./Downloads";
import { EuiBadge, EuiBasicTable, EuiButton, EuiButtonEmpty, EuiCallOut, EuiCopy, EuiFieldText, EuiFormRow, EuiText } from "@elastic/eui";
import { QRCodeCanvas } from "qrcode.react";
import { Api, errorMessage, segment, type PairCode, type PairedClient } from "../api";
import { Confirm, Drawer, Empty, Failure, More, PageTitle, Progress, RowAction, useDate } from "../components/Common";
import { readPairing, type PairingState } from "../pairing";
import { useMutation, usePage } from "../resources";
import { useLanguage, useT } from "../preferences";

function onPageActivity(listener: () => void) {
  window.addEventListener("focus", listener);
  window.addEventListener("pageshow", listener);
  document.addEventListener("visibilitychange", listener);
  return () => {
    window.removeEventListener("focus", listener);
    window.removeEventListener("pageshow", listener);
    document.removeEventListener("visibilitychange", listener);
  };
}

export default function Pair({ api, username }: { api: Api; username: string }) {
  const t = useT();
  const language = useLanguage();
  const time = useMemo(() => new Intl.DateTimeFormat(language, { timeStyle: "medium" }), [language]);
  const [name, setName] = useState("");
  const [server, setServer] = useState(window.location.origin);
  const [pair, setPair] = useState<PairingState>({ status: "idle" });
  const revision = useRef(0);
  const generateButton = useRef<HTMLButtonElement>(null);
  const codePanel = useRef<HTMLElement>(null);

  useEffect(() => {
    if (pair.status !== "ready") return;
    function expire() {
      if (pair.status !== "ready" || Date.now() < pair.expires) return;
      if (codePanel.current?.contains(document.activeElement)) generateButton.current?.focus();
      setPair((current) => current === pair ? { status: "expired" } : current);
    }
    const timer = window.setTimeout(expire, Math.max(0, pair.expires - Date.now()));
    const unsubscribe = onPageActivity(expire);
    return () => {
      clearTimeout(timer);
      unsubscribe();
    };
  }, [pair]);

  async function generate() {
    if (pair.status === "loading") return;
    const request = ++revision.current;
    setPair({ status: "loading" });
    try {
      const reply = await api.write<PairCode>("/auth/pair", "POST", { server: server.trim(), name: name.trim() || undefined });
      if (request === revision.current) setPair(readPairing(reply, Date.now()));
    } catch (error) {
      if (request === revision.current) setPair({ status: "error", message: errorMessage(error) });
    }
  }

  function withValidLink(action: (link: string) => void) {
    if (pair.status !== "ready") return;
    if (Date.now() < pair.expires) return action(pair.link);
    setPair({ status: "expired" });
    generateButton.current?.focus();
  }

  return <>
    <PageTitle title={t("配对客户端")} description={t("使用 {name} 登录本机或其他设备上的雁字客户端。", { name: username })}
      action={<DownloadButton />} />
    <div className="pair-layout">
      <form className="form-surface stack" onSubmit={(event) => { event.preventDefault(); void generate(); }}>
        <EuiFormRow label={t("客户端可访问的服务器地址")} helpText={t("服务器配置了 ANSER_PUBLIC_URL 时，以服务端配置为准。")} fullWidth>
          <EuiFieldText fullWidth type="url" required spellCheck={false} autoCapitalize="none" value={server} onChange={(event) => {
            revision.current++;
            setServer(event.target.value);
            setPair({ status: "idle" });
          }} />
        </EuiFormRow>
        <EuiFormRow label={t("设备备注（可选）")} helpText={t("留空时使用客户端填写的备注。")} fullWidth>
          <EuiFieldText fullWidth maxLength={80} value={name} placeholder={t("例如，办公室电脑")} onChange={(event) => {
            revision.current++;
            setName(event.target.value);
            setPair({ status: "idle" });
          }} />
        </EuiFormRow>
        {pair.status === "error" && <Failure message={pair.message} />}
        {pair.status === "expired" && <EuiCallOut announceOnMount size="s" iconType="clock" title={t("链接已过期。已配对的设备无需重新连接。")} />}
        <div className="form-actions"><EuiButton buttonRef={generateButton} type="submit" fill iconType="link" isLoading={pair.status === "loading"}>
          {t(pair.status === "expired" || pair.status === "ready" ? "重新生成客户端登录链接" : "生成客户端登录链接")}
        </EuiButton></div>
      </form>
      {pair.status === "ready" && <section ref={codePanel} className="pair-code stack" aria-label={t("配对二维码")}>
        <strong className="pair-origin" dir="ltr">{pair.origin}</strong>
        <EuiText size="s" color="subdued"><p>{t("有效期至 {time}，配对码仅可使用一次。", { time: time.format(pair.expires) })}</p></EuiText>
        <EuiButton fill iconType="external" onClick={() => withValidLink((link) => window.location.assign(link))}>
          {t("打开雁字客户端")}
        </EuiButton>
        <EuiText size="s"><p>{t("在客户端核对服务器地址，选择「使用配对码连接」并确认。")}</p></EuiText>
        <h2 role="status">{t("用雁字移动版扫码登录")}</h2>
        <QRCodeCanvas value={pair.link} size={228} marginSize={4} title={t("雁字客户端配对二维码")} />
        <div className="pair-import">
          <EuiCopy textToCopy={pair.link} afterMessage={t("已复制")}>
            {(copy: () => void) => <EuiButtonEmpty iconType="copy" onClick={() => withValidLink(copy)}>{t("复制配对链接")}</EuiButtonEmpty>}
          </EuiCopy>
          <EuiText size="xs" color="subdued"><p>{t("未能打开？复制链接后，在客户端选择「导入连接链接」。")}</p></EuiText>
        </div>
      </section>}
    </div>
    <PairedClients api={api} pairStatus={pair.status} />
  </>;
}

function usePairingRefresh(status: PairingState["status"], paused: boolean, reload: () => void) {
  const [pending, setPending] = useState(false);
  const [visible, setVisible] = useState(() => document.visibilityState === "visible");
  const watching = status === "ready" || pending;

  // A client may have exchanged the code after the last poll, even if the link has now expired.
  useEffect(() => {
    if (status === "expired") setPending(true);
  }, [status]);

  useEffect(() => {
    if (!watching) return;
    setVisible(document.visibilityState === "visible");
    return onPageActivity(() => {
      const foreground = document.visibilityState === "visible";
      setVisible(foreground);
      if (foreground) setPending(true);
    });
  }, [watching]);

  useEffect(() => {
    if (!watching || !visible || paused) return;
    if (pending) {
      setPending(false);
      reload();
      return;
    }
    const timer = window.setTimeout(() => setPending(true), 5000);
    return () => window.clearTimeout(timer);
  }, [watching, visible, paused, pending, reload]);

  return () => setPending(true);
}

function PairedClients({ api, pairStatus }: { api: Api; pairStatus: PairingState["status"] }) {
  const t = useT();
  const date = useDate();
  const clients = usePage<PairedClient>(api, "/auth/paired-clients");
  const groups = usePage<DeviceGroup>(api, "/auth/device-groups");
  const [group, setGroup] = useState<DeviceGroup>();
  const [deleting, setDeleting] = useState<DeviceGroup>();
  const remove = useMutation();
  const [editing, setEditing] = useState<PairedClient>();
  const [revoking, setRevoking] = useState<PairedClient>();
  const revoke = useMutation();
  const paused = Boolean(clients.fetching || clients.busy || editing || revoking || group || deleting);
  const refreshClients = usePairingRefresh(pairStatus, paused, clients.reload);
  const heading = useId();
  return <section className="stack paired-clients" aria-labelledby={heading}>
    <div className="section-header"><h2 id={heading}>{t("已配对客户端")}</h2>
      <EuiButtonEmpty size="s" iconType="refresh" onClick={refreshClients}>{t("刷新")}</EuiButtonEmpty>
    </div>
    <Failure message={clients.error} retry={refreshClients} />
    {clients.loading ? <Progress /> : clients.items.length > 0 ? <div className="data-surface">
      <EuiBasicTable<PairedClient> items={clients.items} itemId="id" rowHeader="name" tableCaption={t("已配对客户端")} columns={[
        { field: "name", name: t("设备备注"), render: (name: string) => name || t("未命名设备") },
        { field: "username", name: t("所属用户") },
        { name: t("状态"), render: (item: PairedClient) => {
          const active = item.enabled && item.expires_at > Date.now();
          return <EuiBadge color={active ? "success" : "default"}>{t(!item.enabled ? "已撤销" : active ? "已配对" : "已过期")}</EuiBadge>;
        } },
        { field: "created_at", name: t("配对时间"), render: date },
        { field: "last_used_at", name: t("最近使用"), render: date },
        { field: "expires_at", name: t("到期时间"), render: date },
        { name: t("操作"), render: (item: PairedClient) => <div className="row-actions">
          <RowAction icon="pencil" onClick={() => setEditing(item)}>{t("修改备注")}</RowAction>
          {item.enabled && <RowAction danger icon="linkSlash" onClick={() => { revoke.clear(); setRevoking(item); }}>{t("撤销配对")}</RowAction>}
        </div> },
      ]} />
      <More next={clients.next} busy={clients.busy} load={() => void clients.loadMore()} />
    </div> : !clients.error && <Empty title={t("暂无已配对客户端")} description={t("使用配对码登录后，设备才会出现在这里。仅保存服务器地址不会配对。")} />}
    <div className="section-header"><h2>{t("设备组")}</h2>
      <EuiButtonEmpty size="s" iconType="plusCircle" onClick={() => setGroup({ id: "", name: "", clients: [], revision: 0, active: 0 })}>{t("创建设备组")}</EuiButtonEmpty>
    </div>
    <Failure message={groups.error} retry={groups.reload} />
    {groups.items.length > 0 && <EuiBasicTable<DeviceGroup> items={groups.items} itemId="id" rowHeader="name" tableCaption={t("设备组")} columns={[
      { field: "name", name: t("组名") },
      { name: t("可用 / 全部"), render: (item: DeviceGroup) => `${item.active} / ${item.clients.length}` },
      { name: t("操作"), render: (item: DeviceGroup) => <div className="row-actions">
        <RowAction icon="pencil" onClick={() => setGroup(item)}>{t("编辑")}</RowAction>
        <RowAction danger icon="trash" onClick={() => { remove.clear(); setDeleting(item); }}>{t("删除")}</RowAction>
      </div> },
    ]} />}
    {group && <GroupEditor api={api} item={group} clients={clients} close={() => { setGroup(undefined); groups.reload(); }} />}
    {deleting && <Confirm title={deleting.name} label={t("删除")} busy={remove.busy} close={() => { if (!remove.busy) { setDeleting(undefined); groups.reload(); } }} confirm={() => void remove.run(async () => {
      await api.write(`/auth/device-groups/${segment(deleting.id)}?revision=${deleting.revision}`, "DELETE");
      setDeleting(undefined);
      groups.reload();
    })}><p>{t("删除设备组不会撤销配对。请先解除路由引用。")}</p><Failure message={remove.error} /></Confirm>}
    {editing && <RenameClient api={api} item={editing} close={() => setEditing(undefined)} done={refreshClients} />}
    {revoking && <Confirm title={t("撤销与「{name}」的配对？", { name: revoking.name || t("未命名设备") })} label={t("撤销配对")}
      busy={revoke.busy} close={() => { if (!revoke.busy) setRevoking(undefined); }} confirm={() => void revoke.run(async () => {
        await api.write(`/auth/paired-clients/${segment(revoking.id)}`, "DELETE");
        setRevoking(undefined);
        refreshClients();
        groups.reload();
      })}>
      <p>{t("该设备需要重新登录才能访问此服务器。")}</p><Failure message={revoke.error} />
    </Confirm>}
  </section>;
}

function RenameClient({ api, item, close, done }: { api: Api; item: PairedClient; close: () => void; done: () => void }) {
  const t = useT();
  const [name, setName] = useState(item.name);
  const task = useMutation();
  const form = useId();
  return <Drawer size="s" title={t("修改备注")} close={() => { if (!task.busy) close(); }} footer={<>
    <EuiButtonEmpty disabled={task.busy} onClick={close}>{t("取消")}</EuiButtonEmpty>
    <EuiButton fill isLoading={task.busy} form={form} type="submit" disabled={!name.trim() || name.trim() === item.name}>{t("保存")}</EuiButton>
  </>}>
    <form id={form} className="stack" onSubmit={(event) => {
      event.preventDefault();
      if (!name.trim() || name.trim() === item.name) return;
      void task.run(async () => {
        await api.write(`/auth/paired-clients/${segment(item.id)}`, "PATCH", { name: name.trim() });
        done();
        close();
      });
    }}>
      <Failure message={task.error} />
      <EuiFormRow label={t("设备备注")} fullWidth>
        <EuiFieldText required fullWidth maxLength={80} readOnly={task.busy} value={name} onChange={(event) => setName(event.target.value)} />
      </EuiFormRow>
    </form>
  </Drawer>;
}

function GroupEditor({ api, item, clients, close }: { api: Api; item: DeviceGroup; clients: ReturnType<typeof usePage<PairedClient>>; close: () => void }) {
  const t = useT();
  const [name, setName] = useState(item.name);
  const [members, select] = useState(item.clients);
  const task = useMutation();
  const form = useId();
  const valid = name.trim() && members.length > 0;
  return <Drawer size="s" title={t(item.id ? "设备组" : "创建设备组")} close={() => { if (!task.busy) close(); }} footer={<>
    <EuiButtonEmpty disabled={task.busy} onClick={close}>{t("取消")}</EuiButtonEmpty>
    <EuiButton fill isLoading={task.busy} form={form} type="submit" disabled={!valid}>{t("保存")}</EuiButton>
  </>}>
    <form id={form} className="stack" onSubmit={event => {
      event.preventDefault();
      if (!valid) return;
      void task.run(async () => {
        const payload = { name: name.trim(), clients: members };
        if (item.id) await api.write(`/auth/device-groups/${segment(item.id)}`, "PUT", { ...payload, revision: item.revision });
        else await api.write("/auth/device-groups", "POST", payload);
        close();
      });
    }}>
      <Failure message={task.error} />
      <EuiFormRow label={t("组名")} fullWidth><EuiFieldText required fullWidth maxLength={80} value={name} onChange={event => setName(event.target.value)} /></EuiFormRow>
      <InboxUsers devices users={clients} value={members} update={select} />
    </form>
  </Drawer>;
}
