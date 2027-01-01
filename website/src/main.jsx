import React, { useEffect, useRef, useState } from "react";
import { createRoot } from "react-dom/client";
import { LinkButton } from "@cloudflare/kumo/components/button";
import { LayerCard } from "@cloudflare/kumo/components/layer-card";
import { ArrowDown, ArrowDownRight, ArrowSquareOut, Code, DesktopTower, EnvelopeSimple, FlowArrow, GithubLogo, Globe, ChatText, Robot, Package, List, SunDim } from "@phosphor-icons/react";
import "@cloudflare/kumo/styles/kumo-standalone";
import "./style.css";
import { copy } from "./copy";
import { SdkGuide } from "./SdkGuide";
import logo from "../../clients/web/src/assets/logo.png";
import consoleZh from "../../docs/screenshots/zh-CN/server-mcp.png";
import consoleEn from "../../docs/screenshots/en/server-mcp.png";

const repo = "https://github.com/ca-x/anser";
const latest = repo + "/releases/latest/download/";
const serverAssets = [
  "anser-x86_64-unknown-linux-gnu.tar.gz", "anser-aarch64-unknown-linux-gnu.tar.gz",
  "anser-aarch64-apple-darwin.tar.gz", "anser-x86_64-apple-darwin.tar.gz",
  "anser-x86_64-pc-windows-msvc.zip",
];
const systemDark = window.matchMedia("(prefers-color-scheme: dark)");
const compactNavigation = window.matchMedia("(max-width: 56rem)");
const supportsPopover = "popover" in HTMLElement.prototype;
const sections = ["features", "screenshots", "usage", "downloads", "sdk"];
const galleryImages = import.meta.glob(
  "../../docs/screenshots/{en,zh-CN}/{server-schedules,server-plugins-catalog,server-tts,server-routing,server-interactions,nsh-compose}.png",
  { eager: true, query: "?url", import: "default" },
);

const galleryScreens = [
  ["server-routing", 1320, 830],
  ["server-interactions", 1320, 830],
  ["server-schedules", 1320, 830],
  ["server-plugins-catalog", 1440, 900],
  ["server-tts", 1320, 1020],
  ["nsh-compose", 1120, 760],
];

function ScreenshotGallery({ language, t }) {
  return <section className="gallery-band" id="screenshots" tabIndex={-1} aria-labelledby="gallery-title">
    <div className="wrap section">
      <h2 id="gallery-title">{t.galleryTitle}</h2>
      <div className="screenshot-grid">
        {galleryScreens.map(([file, width, height]) => {
          const src = galleryImages[`../../docs/screenshots/${language}/${file}.png`];
          const [title, description] = t.galleryScreens[file];
          return <figure className="screenshot" key={file}>
            <a href={src} aria-label={t.openScreenshot(title)}>
              <img src={src} alt={description} width={width} height={height} loading="lazy" decoding="async" />
              <span className="screenshot-name">{title}<ArrowSquareOut size={16} aria-hidden="true" /></span>
            </a>
            <figcaption>{description}</figcaption>
          </figure>;
        })}
      </div>
    </div>
  </section>;
}

function saved(key) {
  try { return localStorage.getItem(key); } catch { return null; }
}

function retain(key, value) {
  try { localStorage.setItem(key, value); } catch { /* Preferences remain valid for this page. */ }
}

function Asset({ href, children, external = false }) {
  const Icon = external ? ArrowSquareOut : ArrowDown;
  return <li><a className="asset" href={href}><span>{children}</span><Icon size={16} aria-hidden="true" /></a></li>;
}

function DownloadCard({ icon: Icon, title, description, children }) {
  return <LayerCard className="download-card">
    <Icon className="section-icon" size={24} aria-hidden="true" />
    <div className="download-heading"><h3>{title}</h3><p>{description}</p></div>
    <ul className="asset-list">{children}</ul>
  </LayerCard>;
}

function Website() {
  const [language, setLanguage] = useState(() => {
    const requested = new URLSearchParams(location.search).get("lang");
    if (requested === "en" || requested === "zh-CN") return requested;
    const preference = saved("anser.website.lang");
    return preference === "en" || preference === "zh-CN" ? preference : navigator.language.startsWith("zh") ? "zh-CN" : "en";
  });
  const [theme, setTheme] = useState(() => {
    const preference = saved("anser.website.theme");
    return preference === "light" || preference === "dark" ? preference : "system";
  });
  const [compact, setCompact] = useState(() => supportsPopover && compactNavigation.matches);
  const menu = useRef(null);
  const t = copy[language];
  const consoleImage = language === "zh-CN" ? consoleZh : consoleEn;
  useEffect(() => {
    if (!supportsPopover) return;
    const update = ({ matches }) => setCompact(matches);
    compactNavigation.addEventListener("change", update);
    return () => compactNavigation.removeEventListener("change", update);
  }, []);
  useEffect(() => {
    document.documentElement.lang = language;
    document.title = t.title;
    document.querySelector('meta[name="description"]').content = t.description;
  }, [language, t]);
  useEffect(() => {
    const apply = () => {
      const mode = theme === "system" ? systemDark.matches ? "dark" : "light" : theme;
      document.documentElement.dataset.mode = mode;
      document.documentElement.style.colorScheme = mode;
    };
    apply();
    systemDark.addEventListener("change", apply);
    return () => systemDark.removeEventListener("change", apply);
  }, [theme]);

  return <>
    <a className="skip" href="#main">{t.skip}</a>
    <header className="top">
      <nav className="wrap top-inner" aria-label={t.name}>
        <a className="brand" href="#"><img src={logo} width="38" height="38" alt="" />{t.name}</a>
        {compact && <button className="site-menu-button" type="button" popoverTarget="site-sections" aria-controls="site-sections" aria-label={t.menu}>
          <List size={22} aria-hidden="true" />
        </button>}
        <ul className="nav-links" id="site-sections" ref={menu} popover={compact ? "auto" : undefined}>
          {sections.map((section) => <li key={section}><a href={`#${section}`} onClick={(event) => {
            if (compact && !event.altKey && !event.ctrlKey && !event.metaKey && !event.shiftKey) menu.current.hidePopover();
          }}>{t[section]}</a></li>)}
          <li className="compact-source"><a href={repo}>{t.source}<ArrowSquareOut size={15} aria-hidden="true" /></a></li>
        </ul>
        <div className="prefs">
          <label className="preference"><Globe size={17} aria-hidden="true" />
            <select aria-label={t.language} value={language} onChange={(e) => {
              const next = e.currentTarget.value;
              setLanguage(next);
              retain("anser.website.lang", next);
              const url = new URL(location.href);
              url.searchParams.set("lang", next);
              history.replaceState(null, "", url);
            }}><option value="zh-CN">简体中文</option><option value="en">English</option></select>
          </label>
          <label className="preference"><SunDim size={18} aria-hidden="true" />
            <select aria-label={t.theme} value={theme} onChange={(e) => {
              setTheme(e.currentTarget.value); retain("anser.website.theme", e.currentTarget.value);
            }}><option value="system">{t.system}</option><option value="light">{t.light}</option><option value="dark">{t.dark}</option></select>
          </label>
          <LinkButton className="repo-link" aria-label={t.source} href={repo} variant="ghost" shape="square" icon={GithubLogo} />
        </div>
      </nav>
    </header>
    <main id="main" tabIndex={-1}>
      <section className="wrap hero">
        <div className="hero-copy">
          <h1>{t.headline}</h1>
          <p>{t.description}</p>
          <div className="hero-actions">
            <LinkButton href="#downloads" variant="primary" size="lg" icon={ArrowDown}>{t.primary}</LinkButton>
            <a className="hero-preview" href="#screenshots">{t.preview}<ArrowDownRight size={16} aria-hidden="true" /></a>
          </div>
        </div>
        <figure className="console">
          <a href={consoleImage} aria-label={t.openScreenshot(t.console)}>
            <img src={consoleImage} alt={t.imageAlt} fetchPriority="high" width="1320" height="830" />
          </a>
          <figcaption><DesktopTower size={16} aria-hidden="true" />{t.console}</figcaption>
        </figure>
      </section>
      <section className="feature-band" id="features" tabIndex={-1}>
        <div className="wrap section">
          <h2>{t.featuresTitle}</h2>
          <div className="feature-grid">
            {t.featuresList.map(([title, body], i) => {
              const Icon = [FlowArrow, ChatText, Robot][i];
              return <article className="feature" key={title}>
                <Icon size={24} className="section-icon" aria-hidden="true" /><h3>{title}</h3><p>{body}</p>
              </article>;
            })}
          </div>
          <div className="channels">
            <h3><EnvelopeSimple size={19} aria-hidden="true" />{t.channelsTitle}</h3>
            <ul>{t.channels.map((channel) => <li key={channel}>{channel}</li>)}</ul>
          </div>
        </div>
      </section>
      <ScreenshotGallery language={language} t={t} />
      <section className="wrap section" id="usage" tabIndex={-1}>
        <h2>{t.usageTitle}</h2>
        <div className="usage-grid">
          {t.usageGroups.map(([group, entries]) =>
            <section key={group}>
              <h3>{group}</h3>
              {entries.map(([title, detail, label, path]) =>
                <details className="usage-card" key={title}>
                  <summary>{title}</summary>
                  <p>{detail}</p>
                  {path && <a href={path.startsWith("https://") ? path : `${repo}/blob/main/${path}`}>{label}<ArrowSquareOut size={15} aria-hidden="true" /></a>}
                </details>
              )}
            </section>
          )}
        </div>
      </section>
      <section className="wrap section" id="downloads" tabIndex={-1}>
        <div className="section-heading">
          <h2>{t.downloadTitle}</h2>
          <a href={repo + "/releases"}>{t.releases} <ArrowSquareOut size={15} aria-hidden="true" /></a>
        </div>
        <div className="download-grid">
          <DownloadCard icon={DesktopTower} title={t.server} description={t.serverDescription}>
            {serverAssets.map((name, index) => <Asset key={name} href={latest + name}>{t.platforms[index]}</Asset>)}
            <Asset href="https://github.com/lazycat-contrib/anser-lzcapp/releases/latest" external>{t.lazycat}</Asset>
          </DownloadCard>
          <DownloadCard icon={Package} title={t.client} description={t.clientDescription}>
            <Asset href={latest + "anser-client-android-arm64.apk"}>Android · ARM64 APK</Asset>
            <Asset href={latest + "anser-client-linux-x86_64.tar.gz"}>{t.platforms[0]}</Asset>
            <Asset href={latest + "anser-client-macos-arm64.zip"}>{t.platforms[2]}</Asset>
            <Asset href={latest + "anser-client-macos-x86_64.zip"}>{t.platforms[3]}</Asset>
            <Asset href={latest + "anser-client-windows-x86_64.zip"}>{t.platforms[4]}</Asset>
            <Asset href={latest + "anser-client-web.tar.gz"}>{t.clientWeb}</Asset>
          </DownloadCard>
          <DownloadCard icon={Code} title={t.docker} description={t.dockerDescription}>
            <Asset href="https://github.com/ca-x/anser/pkgs/container/anser" external>{t.image}</Asset>
            <Asset href={latest + "anser-docker-linux-amd64.tar.gz"}>{t.platforms[0]}</Asset>
            <Asset href={latest + "anser-docker-linux-arm64.tar.gz"}>{t.platforms[1]}</Asset>
          </DownloadCard>
        </div>
        <a className="checksum" href={latest + "SHA256SUMS"}>{t.checksums} <ArrowDown size={15} aria-hidden="true" /></a>
      </section>
      <SdkGuide t={t} />
    </main>
    <footer className="footer">
      <div className="wrap footer-inner">
        <a className="brand" href="#"><img src={logo} width="32" height="32" alt="" />{t.name}</a>
        <div><a href="#sdk">{t.sdk}</a><a href={repo + (language === "en" ? "/blob/main/README.en.md" : "/blob/main/README.md")}>{t.docs}</a>
          <a href={repo + "/blob/main/LICENSE"}>Apache 2.0</a><a href={repo}>GitHub</a></div>
      </div>
    </footer>
  </>;
}

createRoot(document.getElementById("root")).render(<Website />);
