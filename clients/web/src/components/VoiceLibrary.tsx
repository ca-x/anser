import { useEffect, useId, useRef, useState } from "react";
import { EuiButton, EuiButtonEmpty, EuiCheckbox, EuiFieldText, EuiFormRow, EuiSelect, EuiTextArea } from "@elastic/eui";
import { Api, segment } from "../api";
import { pluginProperties, type ConfigSchema } from "../form-values";
import { useT } from "../preferences";
import { useMutation } from "../resources";
import { Confirm, Failure } from "./Common";
import "./voice-library.css";

export interface CustomVoice { id: string; name: string; language: string }
const languages = { zh: "中文", en: "English", "en-GB": "English (UK)", ja: "日本語", ko: "한국어", de: "Deutsch", es: "Español", it: "Italiano", fr: "Français", pt: "Português" };

export function withVoices(plugin: ConfigSchema, voices?: CustomVoice[]) {
  if (!voices) return plugin;
  const properties = pluginProperties(plugin);
  const field = properties.voice;
  const ui = field["x-anser-ui"];
  const labels = { ...ui?.option_labels };
  for (const { id, name, language } of voices) {
    labels[id] = { en: `Custom · ${name} · ${language}`, "zh-CN": `自定义 · ${name} · ${language}` };
  }
  return { ...plugin, config_schema: { ...plugin.config_schema, properties: { ...properties, voice: {
    ...field, enum: [...(field.enum ?? []).filter(id => !String(id).startsWith("clone-")), ...voices.map(v => v.id)], "x-anser-ui": { ...ui, option_labels: labels },
  } } } };
}

async function pcm16(blob: Blob) {
  const context = new OfflineAudioContext(1, 1, 24000);
  const audio = await context.decodeAudioData(await blob.arrayBuffer());
  if (audio.duration < 3 || audio.duration > 20) return;
  const samples = audio.getChannelData(0);
  const bytes = new Uint8Array(samples.length * 2);
  const view = new DataView(bytes.buffer);
  let peak = 0;
  samples.forEach((value, i) => {
    peak = Math.max(peak, Math.abs(value));
    view.setInt16(i * 2, Math.max(-1, Math.min(1, value)) * 32767, true);
  });
  if (peak < 0.002) return;
  let raw = "";
  for (let i = 0; i < bytes.length; i += 8192) raw += String.fromCharCode(...bytes.subarray(i, i + 8192));
  return btoa(raw);
}

function Recorder({ onChange }: { onChange: (pcm?: string) => void }) {
  const t = useT();
  const [preview, setPreview] = useState<string>();
  const [seconds, setSeconds] = useState(0);
  const stop = useRef<() => void>(() => {});
  const task = useMutation();
  const cancelled = useRef(false);
  useEffect(() => () => { cancelled.current = true; stop.current(); }, []);
  useEffect(() => () => { if (preview) URL.revokeObjectURL(preview); }, [preview]);

  async function record() {
    if (!navigator.mediaDevices?.getUserMedia || !window.MediaRecorder || !window.OfflineAudioContext) {
      throw new Error(t("请使用支持录音的浏览器，通过 HTTPS 或 localhost 访问。"));
    }
    setPreview(undefined);
    onChange();
    cancelled.current = false;
    const mic = await navigator.mediaDevices.getUserMedia({ audio: { channelCount: 1 } })
      .catch(() => { throw new Error(t("无法使用麦克风，请检查设备和浏览器权限。")); });
    const release = () => mic.getTracks().forEach(track => track.stop());
    let timer: number | undefined;
    const chunks: Blob[] = [];
    try {
      if (cancelled.current) return;
      const recorder = new MediaRecorder(mic);
      await new Promise<void>((resolve, reject) => {
        recorder.ondataavailable = event => chunks.push(event.data);
        recorder.onstop = () => resolve();
        recorder.onerror = () => reject(new Error(t("录音失败，请重试。")));
        stop.current = () => { if (recorder.state === "recording") recorder.stop(); release(); };
        recorder.start();
        let remaining = 8;
        setSeconds(remaining);
        timer = window.setInterval(() => {
          setSeconds(--remaining);
          if (!remaining) stop.current();
        }, 1000);
      });
    } finally {
      clearInterval(timer);
      release();
      setSeconds(0);
    }
    if (cancelled.current) return;
    const blob = new Blob(chunks, { type: chunks[0]?.type });
    const pcm = await pcm16(blob).catch(() => undefined);
    if (cancelled.current) return;
    if (!pcm) throw new Error(t("请录制至少 3 秒清晰的说话声。"));
    setPreview(URL.createObjectURL(blob));
    onChange(pcm);
  }
  return <>
    {seconds > 0 ? <EuiButton type="button" color="danger" onClick={() => stop.current()}>{t("停止录音")} · {seconds}s</EuiButton>
      : <EuiButton type="button" isLoading={task.busy} onClick={() => void task.run(record)}>{t(preview ? "重新录音" : "开始录音")}</EuiButton>}
    {preview && <audio src={preview} controls aria-label={t("回放录音")} />}
    <Failure message={task.error} />
  </>;
}

export function VoiceLibrary({ api, path, voices, saved, selected, refresh, select }: {
  api: Api; path: string; voices: CustomVoice[]; saved: unknown; selected: unknown; refresh: () => void; select: (id: string) => void;
}) {
  const t = useT();
  const consentId = useId();
  const [name, setName] = useState("");
  const [language, setLanguage] = useState("zh");
  const [transcript, setTranscript] = useState("");
  const [pcm, setPcm] = useState<string>();
  const [consent, setConsent] = useState(false);
  const [verified, setVerified] = useState("");
  const [editing, setEditing] = useState<CustomVoice>();
  const [removing, setRemoving] = useState<CustomVoice>();
  const [adding, setAdding] = useState(false);
  const task = useMutation();
  const run = (work: () => Promise<void>) => void task.run(work);
  function create() {
    run(async () => {
      const voice = await api.write<CustomVoice>(path, "POST", { name, language, transcript, pcm_base64: pcm, consent }, 120_000);
      setName(""); setTranscript(""); setConsent(false); setPcm(undefined); setAdding(false);
      refresh(); select(voice.id);
    });
  }
  return <details onToggle={e => { if (!e.currentTarget.open) { setAdding(false); setPcm(undefined); setConsent(false); } }} className="voice-library" onKeyDown={event => {
    if (event.key === "Enter" && event.target instanceof HTMLInputElement) event.preventDefault();
  }}>
    <summary>{t("音色克隆与管理")} · {voices.length}</summary>
    <fieldset disabled={task.busy} className="stack">
      {voices.map(voice => <div key={voice.id} className="voice-row">
        {editing?.id === voice.id ? <>
          <EuiFieldText aria-label={t("音色名称")} value={editing.name} maxLength={48} onChange={e => setEditing({ ...voice, name: e.target.value })} />
          <EuiButtonEmpty type="button" disabled={!editing.name.trim()} onClick={() => run(async () => {
            await api.write(`${path}/${segment(voice.id)}`, "PATCH", { name: editing.name });
            setEditing(undefined); refresh();
          })}>{t("保存")}</EuiButtonEmpty>
          <EuiButtonEmpty type="button" onClick={() => setEditing(undefined)}>{t("取消")}</EuiButtonEmpty>
        </> : <>
          <strong>{voice.name} · {voice.language}</strong>
          <EuiButtonEmpty type="button" disabled={selected === voice.id} onClick={() => select(voice.id)}>{t(selected === voice.id ? "已选用" : "选用")}</EuiButtonEmpty>
          <EuiButtonEmpty type="button" onClick={() => setEditing(voice)}>{t("重命名")}</EuiButtonEmpty>
          <EuiButtonEmpty type="button" color="danger" disabled={saved === voice.id} onClick={() => setRemoving(voice)}>{t("删除")}</EuiButtonEmpty>
          {saved === voice.id && <small>{t("已保存为插件音色，切换并保存后才能删除。")}</small>}
        </>}
      </div>)}
      <EuiButton type="button" iconType={adding ? "cross" : "plus"} onClick={() => { setAdding(!adding); setPcm(undefined); setConsent(false); }}>{t(adding ? "取消录音并收起" : "添加音色")}</EuiButton>
      {adding && <>
        <EuiFormRow fullWidth label={t("录音语言")}><EuiSelect fullWidth value={language} onChange={e => setLanguage(e.target.value)} options={Object.entries(languages).map(([value, text]) => ({ value, text }))} /></EuiFormRow>
        <EuiButton type="button" iconType="download" isLoading={task.busy && !pcm} onClick={() => run(async () => {
          await api.write(`${path}/encoder`, "POST", { language }, 600_000); setVerified(language);
        })}>{t(verified === language ? "克隆模型已校验" : "下载或修复克隆模型")}</EuiButton>
        <small>{t("首次使用需下载基础模型和约 49 MB 编码器。日语另需词典。")}</small>
        <EuiFormRow fullWidth label={t("音色名称")}><EuiFieldText fullWidth maxLength={48} value={name} onChange={e => setName(e.target.value)} /></EuiFormRow>
        <EuiFormRow fullWidth label={t("录音原文")} helpText={t("在安静环境中按原文朗读 5–8 秒，8 秒后自动停止。") }>
          <EuiTextArea rows={2} fullWidth maxLength={1000} value={transcript} onChange={e => setTranscript(e.target.value)} />
        </EuiFormRow>
        <Recorder onChange={setPcm} />
        <small>{t("点击克隆后才上传录音。服务器仅保存音色模型和原文，不保留原始录音。")}</small>
        <EuiCheckbox id={consentId} label={t("这是我的声音，或我已获得本人克隆授权。") } checked={consent} onChange={e => setConsent(e.target.checked)} />
        <EuiButton fill type="button" disabled={!pcm || !consent || !name.trim() || !transcript.trim()} onClick={create}>{t("克隆并选用")}</EuiButton>
      </>}
      <small>{t("选用后可在下方试听，保存插件配置后用于通知。")}</small>
    </fieldset>
    <Failure message={task.error} />
    {removing && <Confirm title={t("删除音色？")} label={t("删除")} close={() => setRemoving(undefined)} busy={task.busy} confirm={() => run(async () => {
      setRemoving(undefined);
      await api.write(`${path}/${segment(removing.id)}`, "DELETE");
      if (selected === removing.id) select(typeof saved === "string" ? saved : "mei");
      refresh();
    })}>{t("将永久删除「{name}」的模型和原文。", { name: removing.name })}</Confirm>}
  </details>;
}
