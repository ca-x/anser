import { EuiBadge, EuiButton, EuiButtonEmpty, EuiLink } from "@elastic/eui";
import { QRCodeCanvas } from "qrcode.react";
import { PageTitle } from "../components/Common";
import { PreferenceMenu, useT } from "../preferences";
import logo from "../assets/logo.png";
import "./downloads.css";

const release = "https://github.com/ca-x/anser/releases/latest";
const platforms = [
  { name: "Android", hint: "使用系统安装程序打开 APK，确认安装。", files: [
    ["ARM64 · APK", "android-arm64.apk"],
  ] },
  { name: "Windows", hint: "解压 ZIP 后运行目录中的可执行文件。", files: [
    ["x64 · ZIP", "windows-x86_64.zip"],
  ] },
  { name: "macOS", hint: "在「关于本机」查看芯片类型。解压后将应用拖入「应用程序」。", files: [
    ["Apple Silicon · ZIP", "macos-arm64.zip"], ["Intel · ZIP", "macos-x86_64.zip"],
  ] },
  { name: "Linux", hint: "解压归档，保留目录结构并运行客户端。", files: [
    ["x86_64 · tar.gz", "linux-x86_64.tar.gz"],
  ] },
  { name: "Web", hint: "这是自托管部署包。将解压后的文件部署到静态网站服务器。", files: [
    ["tar.gz", "web.tar.gz"],
  ] },
] as const;

function currentSystem() {
  const ua = navigator.userAgent;
  if (/Android/i.test(ua)) return "Android";
  if (/iPhone|iPad|iPod/.test(ua) || (/Macintosh/.test(ua) && navigator.maxTouchPoints > 1)) return;
  if (/Windows NT/.test(ua)) return "Windows";
  if (/Macintosh/.test(ua)) return "macOS";
  if (/Linux/.test(ua)) return "Linux";
}

export default function Downloads({ standalone = false }: { standalone?: boolean }) {
  const t = useT();
  const system = currentSystem();
  const content = <div className="downloads">
    <PageTitle title={t("客户端下载")} description={t("安装包来自 GitHub 最新正式版，请按设备架构选择。")}
      action={!standalone && <EuiButtonEmpty href="/admin/pair">{t("配对客户端")}</EuiButtonEmpty>} />
    <div className="download-list">
      {platforms.map(({ name, files, hint }) => <details key={name} open={system === name}>
        <summary>{name} {system === name && <EuiBadge color="hollow">{t("当前系统")}</EuiBadge>}</summary>
        <div className="download-body">
          <div className="download-actions">
            {files.map(([label, file]) => <EuiButton key={file} iconType="download" fill={system === name}
              aria-label={`${t("下载")} ${name} ${label}`} href={`${release}/download/anser-client-${file}`}>{label}</EuiButton>)}
          </div>
          {name === "Android" && <details>
            <summary>{t("手机扫码下载 APK")}</summary>
            <QRCodeCanvas value={`${release}/download/anser-client-${files[0][1]}`} size={192} marginSize={4} title={t("手机扫码下载 APK")} />
          </details>}
          <details><summary>{t("安装说明")}</summary><p>{t(hint)}</p></details>
        </div>
      </details>)}
    </div>
    <details className="download-check">
      <summary>{t("校验下载文件")}</summary>
      <p>{t("计算安装包的 SHA-256，与校验文件中同名文件的值比对。不一致时请勿安装。")}</p>
      <EuiLink href={`${release}/download/SHA256SUMS`}>SHA256SUMS</EuiLink>
    </details>
    <EuiLink href={release} target="_blank" rel="noopener noreferrer">{t("查看版本说明")}</EuiLink>
  </div>;
  if (!standalone) return content;
  return <main className="workspace downloads-public">
    <div className="downloads-bar">
      <img src={logo} alt="Anser" width="44" height="44" />
      <EuiButtonEmpty href="/login">{t("返回登录")}</EuiButtonEmpty>
      <PreferenceMenu />
    </div>
    {content}
  </main>;
}
