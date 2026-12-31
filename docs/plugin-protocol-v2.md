# 雁字插件协议 V2

从 `v0.12.0` 起，渠道、任务和内容转换共用 [`PluginManifest`](../crates/anser-plugin-api/src/manifest.rs)。清单描述插件能做什么，服务 trait 实现具体行为。**插件是随服务端编译的可信 Rust 代码，不是沙箱脚本。** 插件市场和 Topic 公告只用于发现项目，不会安装、下载执行或启用代码。

客户端的 [NSH 官方扩展](nsh-delivery.md) 只分发 JS/TSX，可通过宿主调用已有的服务端 API。它们不分发 Rust 插件，也不能直接调用 Rutis。桌面客户端的本机 USB 灯不属于渠道插件。

## 查看当前构建

```sh
# 不打开数据库，也不读取账号配置
anser plugin-manifests
anser plugin-manifests | jq '.[] | [.service.kind, .id, .version]'
# 查看旧客户端可读的配置 Schema
anser channel-schema gotify
```

完整版包含 17 个渠道、3 个任务、1 个内容转换。实际清单由构建特性和平台决定，例如 Windows 不包含懒猫渠道。静态清单不含运行状态；登录后用 `GET /v1/plugins` 查看已安装插件，用 `GET /v1/channels` 查看渠道。

- `protocol_version: 2` 表示清单协议，不是 `/v1` 的 HTTP 版本，也不是服务端版本。`version` 来自插件自身的 `Cargo.toml`，采用独立的 `X.Y.Z`。
- `(kind, id)` 是稳定标识，服务名为 `anser.<kind>.<id>`。ID 限 96 字节，使用小写 ASCII 字母和数字，可用单个 `-`、`_` 或 `.` 分隔非空片段。不要用显示名、目录名或版本重新生成 ID。
- `anser-host` 根据静态注册表挂载服务，每个服务在启动时读取一次 `manifest`。协议不支持、重复注册、身份不匹配或[清单校验](../crates/anser-plugin-api/src/validation.rs)失败会阻止启动，即使该渠道已暂停。重载恢复的是同一构建中的服务，更换插件代码需要重新构建并重启。

## 声明一个插件

下面是只支持文本发送的精简声明。`manifest()` 不访问网络、文件、硬件或账号。实际渠道还要实现 `ChannelService::validate_config` 和 `send`，可参考 [Gotify](../anser-plugins/gotify/src/lib.rs)。插件依赖 `anser-plugin-api`；Rutis 适配只放在 `anser-host`。

```rust
use anser_core::MessageFormat;
use anser_plugin_api::{Capabilities, ChannelSpec, ConfigEditor, Plugin, PluginManifest, PluginService};
use serde_json::json;

struct Example;

impl Plugin for Example {
    fn manifest(&self) -> PluginManifest {
        PluginManifest::new(
            "example", "Example", env!("CARGO_PKG_VERSION"),
            PluginService::Channel(ChannelSpec {
                delivery: Some(Capabilities {
                    formats: vec![MessageFormat::Text],
                    ..Default::default()
                }),
                ..Default::default()
            }),
            json!({
                "type":"object", "additionalProperties":false,
                "properties":{
                    "endpoint":{"type":"string", "format":"uri"},
                    "token":{"type":"string", "writeOnly":true}
                },
                "required":["endpoint", "token"]
            }),
        ).with_editor(ConfigEditor::new(&["endpoint"]).credential("token", &["endpoint"]))
    }
}
```

| `service.kind` | 行为接口 | 清单声明与 HTTP `features` |
| --- | --- | --- |
| `channel` | `ChannelService` | `delivery` → `send`，`receive` → `receive`，至少声明一项。可选 `proxy`、`devices`；`editor` → `account_editor`。 |
| `task` | `TaskService` | `run` 返回消息草稿。`TaskInput::Json` 增加 `task_input`，`None` 表示不需要额外输入。任务不声明编辑器。 |
| `content_transform` | `ContentTransformService` | `transform` 返回消息；按需声明 `artifacts`。`editor` → `persistent_settings`，非空 `options` → `config_options`。 |

`features` 由宿主推导，不由插件手写，也不代表当前用户有权调用。渠道的 `direction` 从收发能力推导。`enabled`、`available`、`ingress_enabled`、`egress_enabled` 是不同的运行状态，新增入口默认关闭。

### 凭据与表单

- `config_schema` 描述顶层对象及其 `properties`。`x-anser-ui` 只描述展示：中英文 `label`、`help`、`form_fields`、`presets`，字段上的 `description`、`option_labels`、`visible_when`、`required_when`、`links` 和颜色控件。链接使用无用户名和密码的 HTTPS URL；不要嵌入脚本、真实凭据或动态代码。宿主检查其解释的字段，插件仍须校验实际配置。
- `ConfigEditor::new` 只列可读字段。凭据必须 `writeOnly: true`，不能有默认值、示例或出现在预设里。`credential` 列出影响凭据使用位置和身份的全部绑定。上例中，如果 `endpoint` 变化，用户必须重新提供 `token`。`reset_on_change` 可在替换凭据时清除失效设置。代理由宿主管理，不能作为可读字段或凭据。
- 内容转换的 `options` 映射“可读目标字段 → 查询选项所需的设置名”。宿主只转发声明的依赖，不发送整份配置。参考 [OpenAI TTS](../anser-plugins/openai-tts/src/lib.rs)。保存和合并设置仍校验 `config_revision`，客户端只看见已保存凭据名。

### 入口与设备

- 用 `ReceiveProtocol::new(ROUTES, headers, token_header)` 声明入口。`POST`、`PUT` 路径相对于 `/v1/receive/{id}`，例如 `/`、`/{topic}.send`。每段最多一个非空占位符，不允许 `..`、查询串或重复的同方法路径。
- `headers` 只列小写消息头。上游 SDK 的认证头单独填入 `token_header`，由宿主消费，不能同时列作消息头。`Authorization`、Cookie、`X-Anser-*`、代理头等不转发给插件。鉴权、Topic 权限、幂等和入队仍由宿主处理。见 [ntfy](../anser-plugins/ntfy/src/lib.rs)。
- `DeviceDiscovery` 只允许宿主已实现的设备选择器，并校验渠道身份。声明 UI 控件不能获得硬件访问接口。

## 从旧协议升级

**部署者**：沿用原数据库和加密密钥。内置插件 ID、账号、收发开关和任务配置不变，无需重新录入。升级前按常规备份数据库和密钥。

**客户端**：`/v1/plugins` 与 `/v1/channels` 提供 `protocol_version`、`version`、`features` 和兼容 Schema，保留原来的 `direction`、`capabilities`、`ingress_routes` 等字段。旧版 `x-anser-version`、编辑器、任务输入、设备及动态选项提示由 `client_schema()` 单向生成。只在服务器没有 `protocol_version` 时回退到旧提示；遇到未知协议不要据此开启功能。

**自维护 Rust 插件**：旧 trait 与元数据 RPC 不再受支持。保留 ID 和行为，将元数据方法移入 `Plugin::manifest`，移除 Schema 中的版本、编辑器和能力提示。按插件变更单独递增版本，更新[渠道注册](../crates/anser-host/src/builtins.rs)或[动作注册](../crates/anser-host/src/actions.rs)及对应 Cargo features。重新编译后用 `anser plugin-manifests` 校验，并测试正常调用、失败分类、凭据变更与协议兼容。详见[插件开发指南](../.agents/skills/anser-plugin-authoring/SKILL.md)。
