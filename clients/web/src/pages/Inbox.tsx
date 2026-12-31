import { useState } from "react";
import { EuiBasicTable, EuiBadge, EuiButton, EuiButtonEmpty, EuiFieldSearch, EuiSelect } from "@elastic/eui";
import { type Api, segment } from "../api";
import Answer, { states } from "../components/Answer";
import { Failure, More, PageTitle, useDate } from "../components/Common";
import { useT } from "../preferences";
import { useMutation, usePage } from "../resources";

type Item = {
  id: number; title: string; body: string; created_at: number; read_at: number | null;
  interaction_id?: string; interaction_status?: keyof typeof states;
  topic?: string; from_username?: string; pinned: boolean; starred: boolean; archived: boolean;
};
type Patch = Partial<Pick<Item, "starred" | "pinned" | "archived"> & { read: boolean }>;
const views = [
  ["全部", "archived=false"], ["未读", "archived=false&unread=true"],
  ["待回复", "pending=true"], ["收藏", "starred=true"], ["置顶", "pinned=true"], ["归档", "archived=true"],
];

export default function Inbox({ api }: { api: Api }) {
  const t = useT();
  const [view, setView] = useState(views[0][1]);
  const [draft, setDraft] = useState("");
  const [query, setQuery] = useState("");
  return <section className="stack">
    <PageTitle title={t("个人收件箱")} />
    <form className="row-actions" onSubmit={event => { event.preventDefault(); setQuery(draft.trim()); }}>
      <EuiSelect aria-label={t("消息筛选")} value={view} options={views.map(([name, value]) => ({ text: t(name), value }))}
        onChange={event => setView(event.target.value)} />
      <EuiFieldSearch aria-label={t("搜索消息")} placeholder={t("搜索消息")} value={draft} maxLength={128}
        onChange={event => { setDraft(event.target.value); if (!event.target.value) setQuery(""); }} />
      <EuiButton type="submit" size="s">{t("搜索")}</EuiButton>
    </form>
    <Results api={api} key={`${view}:${query}`} path={`/inbox/search?${view}&q=${segment(query)}`} />
  </section>;
}

function Results({ api, path }: { api: Api; path: string }) {
  const t = useT();
  const date = useDate();
  const page = usePage<Item>(api, path);
  const mutation = useMutation();
  const [expanded, expand] = useState<number[]>([]);
  const [selected, setSelected] = useState<Item[]>([]);
  const busy = mutation.busy || page.busy || page.fetching;
  const apply = (items: Item[], patch: Patch) => mutation.run(async () => {
    await api.write("/inbox/state", "POST", { ids: items.map(item => item.id), ...patch });
    setSelected([]);
    page.reload();
  });
  return <>
    <div className="row-actions">
      <EuiButtonEmpty iconType="refresh" disabled={busy} onClick={() => { setSelected([]); page.reload(); }}>{t("刷新")}</EuiButtonEmpty>
      {selected.length > 100 ? t("每次最多选择 100 条消息") : selected.length > 0 && <>
        <EuiButton size="s" disabled={busy} onClick={() => void apply(selected, { read: true })}>{t("标为已读")} ({selected.length})</EuiButton>
        <EuiButtonEmpty disabled={busy} onClick={() => void apply(selected, { starred: true })}>{t("收藏")}</EuiButtonEmpty>
        <EuiButtonEmpty disabled={busy} onClick={() => void apply(selected, { archived: true })}>{t("归档")}</EuiButtonEmpty>
      </>}
    </div>
    <Failure message={page.error ?? mutation.error} />
    <EuiBasicTable<Item> tableCaption={t("个人收件箱")} rowHeader="title" items={page.items} itemId="id" loading={busy}
      selection={{ selected, onSelectionChange: setSelected }} columns={[
        { field: "title", name: t("标题"), render: (title: string, item: Item) => <details onToggle={e => {const open=e.currentTarget.open;expand(ids => open ? [...ids,item.id] : ids.filter(id => id !== item.id));}}>
          <summary>{item.interaction_status && <EuiBadge>{t(states[item.interaction_status])}</EuiBadge>} {item.read_at == null && <EuiBadge color="primary">{t("未读")}</EuiBadge>} {item.pinned && <EuiBadge>{t("置顶")}</EuiBadge>} {item.starred && <EuiBadge>{t("收藏")}</EuiBadge>} {title || item.body.slice(0, 64)}</summary>
          <div style={{ whiteSpace: "pre-wrap", overflowWrap: "anywhere" }}>{item.body}</div>
          {item.interaction_id && expanded.includes(item.id) && <div className="question-detail"><Answer inline api={api} id={item.interaction_id} answered={page.reload} /></div>}
          <div className="row-actions">
            <EuiButtonEmpty disabled={busy} onClick={() => void apply([item], { read: item.read_at == null })}>{t(item.read_at == null ? "标为已读" : "标为未读")}</EuiButtonEmpty>
            <EuiButtonEmpty disabled={busy} onClick={() => void apply([item], { starred: !item.starred })}>{t(item.starred ? "取消收藏" : "收藏")}</EuiButtonEmpty>
            <EuiButtonEmpty disabled={busy} onClick={() => void apply([item], { pinned: !item.pinned })}>{t(item.pinned ? "取消置顶" : "置顶")}</EuiButtonEmpty>
            <EuiButtonEmpty disabled={busy} onClick={() => void apply([item], { archived: !item.archived })}>{t(item.archived ? "移回收件箱" : "归档")}</EuiButtonEmpty>
          </div>
        </details> },
        { name: t("消息来源"), render: (item: Item) => item.from_username || item.topic || "—" },
        { field: "created_at", name: t("收到时间"), render: date },
      ]} />
    <More next={page.next} busy={busy} load={() => void page.loadMore()} />
  </>;
}
