# 雁字客户端：更新与官方扩展

## 哪一层需要发版？

| 改动 | 交付方式 |
| --- | --- |
| 桌面本机 Blink(1) 灯的设置、扫描、测试和提醒 | 客户端内置，不注册扩展。只改 TSX 可随业务代码更新；改 USB 驱动或 Rust 要发完整客户端。 |
| 服务端 Blink(1) 或懒猫设备的选择界面 | 对应官方扩展 `.nshpkg`，不改变服务端的设备发现逻辑。 |
| 设备发现、渠道投递、任务或语音引擎的 Rust 实现 | 随服务端编译发布，按插件独立递增版本。HTTP 契约兼容时无需更新客户端。 |
| 客户端通用 TS/TSX、语言包、主题 | 当前宿主的业务代码 `.nshpkg`（OTA）。 |
| NSH、Rust、nshm、原生权限、原生依赖锁文件、扩展 API 或宿主配置 | 完整客户端。Web 为静态产物，修改后重新部署。 |

`.nshpkg` 不是原生动态库。**本机灯**由 [`LocalBlink1`](../clients/nsh/components/LocalBlink1.tsx) 直接使用客户端的 [`Blink1Light`](../clients/nsh/blink1.ts)，使用内置颜色控件；不向扩展传递本机扫描、保存或播放函数，客户端不引入 Rutis。系统凭据库、配对二维码、托盘、系统主题和音频后端同样编入宿主。

**服务端渠道**走既有的[插件协议](plugin-protocol-v2.md)。客户端向扩展提供限定用途的 `scan()` 或 `load(signal)`，由宿主的 [`AnserApi`](../clients/nsh/api.ts) 向当前服务器发起已认证请求：

```text
服务器 Blink(1) 设备 → GET /v1/channels/blink1/devices  ┐
懒猫设备            → GET /v1/channels/lazycat/devices ┴→ anser-server → anser-host → Rutis 渠道服务
```

服务端校验身份和权限，[anser-host](../crates/anser-host/src/lib.rs) 管理插件生命周期并调用已注册服务。扩展不接收登录令牌、完整 API 客户端或通用 RPC 入口。服务器也不能指定客户端的扩展源、包地址或信任根。

## 使用与开发

带信任配置的原生客户端在「偏好设置 → 关于」显示宿主版本、业务代码版本、NSH 版本和官方扩展。选择一项后再安装、检查更新或确认卸载。开发构建、未嵌入信任根的旧客户端和 Web 不显示运行时安装入口。

| 扩展 ID 后缀 | 功能与边界 |
| --- | --- |
| `statistics` | 可选收件箱统计，只接收当前筛选下已加载记录的未读、待处理、收藏、语音标记。 |
| `blink1` | 服务器 Blink(1) 设备选择和渠道配置，不含本机 USB 设置。 |
| `lazycat` | 服务器懒猫设备列表、多选和状态。 |
| `palette` | 服务端渠道配置的颜色选择器。 |
| `reader` | 正文、Markdown、JSON 展示和分享按钮。 |
| `draft` | 草稿预览和听写交互，复用宿主已有的语音能力。 |
| `questions` | AI 问题表单和字段交互，提交由宿主负责。 |
| `player` | 语音播放控件，音频地址、下载、播放和计次保留在宿主。 |

完整客户端预装七个独立签名扩展，统计按需安装。原生端可独立更新、卸载。卸载后不再提供对应扩展功能，宿主仍能显示纯文本、编辑通用字段、停止播放。Web 在打包时验签并生成独立模块，更新需重新部署。普通开发构建不含扩展，也无需检出插件仓库即可编译和运行宿主测试。

[ca-x/anser-plugins](https://github.com/ca-x/anser-plugins) 是八项扩展源码及集成测试的唯一来源。主仓库 [`clients/nsh/addons`](../clients/nsh/addons) 只维护接口、注册和加载逻辑，以及本地开发基线 [`plugins.lock`](../clients/nsh/addons/plugins.lock)。ID 为 `io.github.cax.anser.<后缀>`。每项自带 `nsh.json` 和 TS/TSX 入口，默认导出 `activate(api)`，调用 [`api.register`](../clients/nsh/addons/api.ts) 并返回清理函数。宿主每个 VM 只激活一次，注册表校验名称和接口，拒绝重复注册。扩展通过 `import type` 使用类型，运行时由宿主传入主题控件、当前数据和回调。扩展和应用共用运行环境，**不是隔离沙箱**，必须保护插件仓库的 `main` 并在合并前审查代码。

### 锁定与签发扩展

1. 在 `ca-x/anser-plugins` 修改对应 `addons/<名称>/` 及该项的 `version`、`build`，完成审查后合入 `main`。**无需在主仓库手动更新锁文件。** 可以在 [NSH client](https://github.com/ca-x/anser/actions/workflows/client.yml) 勾选 `plugins_only`，只验证、不签发。
2. 每次新运行只解析一次插件 `main` 最新提交。它必须包含主仓库基线和各项已发布源码的历史。同一次 Actions 运行的重试复用 `nsh-plugin-candidate`，找不到原记录、校验失败或集成测试不通过时停止，不回退到旧插件。修复插件后需发起**新运行**才能选到新提交。
3. CI 先测试纯宿主，再临时提取候选源码，检查类型、扩展配置、权限、清单公钥、各项 build 和源码摘要，显式运行 `nsh test clients/nsh/Extensions.test.tsx`。测试任务不接触签名私钥。通过后，独立签名任务在干净检出中按同一 SHA 重新提取、核对并签发。每个平台只接收本次签发产物，核对宿主和插件提交后预装七个 `.nshpkg`，由 NSH 验签。
4. 在主仓库签发后，从 [插件仓库工作流](https://github.com/ca-x/anser-plugins/actions/workflows/publish.yml) 立即分发，或者等定时同步。主仓库的 `nsh-updates` 是签发记录和业务包源，插件仓库同名分支只发布验签通过的扩展。两边都不需要对方仓库的写令牌。插件仓库验签公钥 `keys/manifest.pub` 和 `ANSER_NSH_TRUST.manifest` 保持一致。

**复现完整包**：查看 Actions 摘要，或读取主仓库 `nsh-updates` 分支的 `host-<宿主 build>/preinstall/plugins.lock`（从下一次完整发布开始，v0.22.2 使用标签内的基线）。后续单项更新只改变 `state.json` 中对应的 `addons.<名称>.source`，不改写初始预装锁。开发时可在一次性检出中用 `python3 .github/scripts/nsh_plugins.py ../anser-plugins --materialize` 提取本地基线；`--pin` 仅用于主动调整基线。

## 首次启用签名

`v0.21.1`（build 41）没有业务包和扩展信任根。必须先发布并安装一次带公钥的完整客户端；不能用 OTA 给旧宿主补上信任根。仓库里的源配置不包含生产密钥。CI 只在临时检出中执行 `prepare`，缺少配置时拒绝签发，不降级到未签名更新。

使用[客户端锁定版本的 NSH CLI](../clients/nsh/README.md#开发与打包)，在受控离线环境、仓库外准备两套独立的根及发布子钥，另设一把清单签名钥。以下为维护者首次配置示意，不要在 CI 生成根密钥：

```sh
umask 077
mkdir keys
nsh keygen keys/manifest
nsh keygen keys/ota-root
nsh keygen keys/ota
nsh keygen keys/extension-root
nsh keygen keys/extension
nsh certify --root keys/ota-root.secret --key keys/ota.pub \
  --apps io.github.cax.anser -o keys/ota.cert
nsh certify --root keys/extension-root.secret --key keys/extension.pub \
  --apps 'io.github.cax.anser.*' -o keys/extension.cert
```

扩展证书也可以重复 `--apps` 列出八个精确 ID。证书默认有效期 365 天，到期前用原根签发新证书并轮换 CI 子钥。两份 `*-root.secret` 必须离线保管，不上传 GitHub。保护 `main`、版本标签及 `nsh-updates` 分支，限制工作流修改与发布权限。

GitHub Actions **Variable** `ANSER_NSH_TRUST` 是一个 JSON 对象，三个值均为对应 `.pub` 文件的一行 Base64 内容，互不相同：

```json
{"manifest":"<manifest.pub>","otaRoot":"<ota-root.pub>","extensionRoot":"<extension-root.pub>"}
```

| Actions Secret | 文件内容 |
| --- | --- |
| `NSH_MANIFEST_KEY` | `manifest.secret`，签完整安装包、业务包和扩展的更新清单 |
| `NSH_OTA_KEY`、`NSH_OTA_CERT` | `ota.secret` 和 `ota.cert`（完整 JSON） |
| `NSH_EXTENSION_KEY`、`NSH_EXTENSION_CERT` | `extension.secret` 和 `extension.cert`（完整 JSON） |

证书以 `jq -c .` 生成的紧凑单行 JSON 存入 Secret，避免多行内容触发 GitHub Actions 的输出屏蔽。这些配置不替代 Android 应用签名。CI 固定首发公钥集合的摘要，禁止直接替换变量换根。需要更换根或清单公钥时，先设计旧宿主迁移并审查发布策略，再发布完整客户端。

## 发布与恢复

- **完整包**：三端 SemVer 一致，使用 `vX.Y.Z` 标签。推送指向 `main` 历史内提交的版本标签触发 [release.yml](../.github/workflows/release.yml)。先按仓库要求完成格式、Clippy、测试和 cargo-deny。CI 构建各平台，签名 GitHub Release 的 `latest.json`，初始化本宿主的稳定版、测试版和八个扩展源。
- **业务包**：在 `main` 手动运行 [Deliver NSH code or extension](../.github/workflows/nsh-ota.yml)，选 `beta` 或 `stable`。不改变宿主 SemVer，只提高 `clients/nsh/nsh.json` 的 `build`。稳定版同步到测试通道，反向不同步。两通道和完整宿主共用递增序列，例如完整包 44 → beta 45 → stable 46 → 下一完整包 47。切回稳定版不降级。
- **扩展**：按项维护三段式版本与独立递增 `build`。同一工作流选单项，或选 `extensions` 发布所有更高 build 的扩展。不会替换 GitHub Latest。改动已有扩展源码时必须提高它的 build，即使这次准备发布完整包。
- **检查**：[发布策略](../.github/scripts/nsh_delivery.py) 从上次完整宿主提交开始比较，非允许列表中的变更按完整包处理。业务包来自 `ca-x/anser` 的 `nsh-updates` 分支 `host-<宿主 build>/<stable|beta>/latest.json`，扩展来自 `ca-x/anser-plugins` 的 `nsh-updates` 分支 `host-<宿主 build>/<扩展后缀>/latest.json`。CI 验包后以单次非强制推送更新清单、签名、包及 `state.json`，保留旧包。若分支已前进，重新规划；若只是推送后创建 Release 失败，重跑失败任务，复用相同产物。
- **客户端**：先检查完整包，再检查同一宿主的业务包。下载后用户可主动重启，或下次冷启动生效。NSH 检查签名、ID、build、运行时和 API 兼容性。新业务包首帧后正常响应约 10 秒或正常退出即通过试运行；试运行中崩溃等情况在下次启动恢复旧版。客户端提示上次未启动的 build 并暂停对它的自动下载，可手动重试。试运行通过后的业务错误不会自动回滚，修复要发布更高 build。扩展独立试运行，卸载后仍有防降级记录，重新安装可能需要更高 build。

上游说明：[OTA](https://github.com/longbridge/nsh/blob/7b4d3a743925613d6b709ed111032741c7f49383/website/docs/ota-updates.md) · [扩展](https://github.com/longbridge/nsh/blob/7b4d3a743925613d6b709ed111032741c7f49383/website/docs/extensions.md) · [签名包](https://github.com/longbridge/nsh/blob/7b4d3a743925613d6b709ed111032741c7f49383/website/docs/signed-packages.md)
