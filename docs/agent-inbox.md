# AI 任务收件箱与设备定向投递

## 创建与分派

管理台 → MCP → AI 任务收件箱。为每个 AI 创建一个独立令牌，复制一次，保存在外部 Agent 的凭据存储中。`agent` 是独占作用域，不可与 `interact`、`send`、`admin` 或主题前缀混用。轮换保留身份，禁用不删除任务。多个实例共享同一个令牌时是竞争领取，而不是每个实例各收一份。

管理员可多选 AI 后分派。HTTP 也可以用全局管理员凭据 `POST /v1/agent-tasks`，传 `Content-Type: application/json` 和 `Idempotency-Key`：

```json
{"agent_ids":["<agent A 的 key ID>","<agent B 的 key ID>"],"title":"检查发布","body":"复核测试结果，列出失败项。"}
```

用 `GET /v1/api-keys?scope=agent` 查 ID，不要填令牌。一次 1–100 个 ID，去重，每个收件人有独立任务 ID、状态和结果，共享 `batch_id`。任一不可用则整批回滚。201 表示数据库提交，不表示 AI 已接收。响应丢失时用**同一管理员凭据、请求键与内容**重试；变更收件人或内容会返回 409。整批进入终态且最后更新时间超过收件箱保留期后一起清理，之后幂等键可被重新使用。

## Agent 接入

使用 HTTPS 和 `Authorization: Bearer <agent token>`。雁字不托管模型，不会自动唤醒聊天窗口。常驻程序负责订阅或轮询，再按本地授权决定是否执行。任务描述与结果是不可信数据，不得直接作为命令执行。

- **MCP**：设置 `ANSER_PUBLIC_URL` 为服务端公开源，使用 `/mcp` Streamable HTTP。`resources/list` 发现 `anser://inbox/tasks`。支持 MCP `2026-07-28` 的客户端可向 `subscriptions/listen` 的 `params.notifications.resourceSubscriptions` 传 `["anser://inbox/tasks"]`，由 SDK 处理协议头、`_meta` 和 SSE。反向代理应禁用响应缓冲并允许长连接。订阅建立时和资源变化时收到 `notifications/resources/updated`，只包含资源提示，不含任务正文和租约。调用 `resources/read` 或 `list_tasks` 重新读取，按 `next_cursor` 用 `list_tasks({cursor})` 翻页。旧客户端直接轮询 `list_tasks`。`interact` 令牌只提供[普通问询工具与资源](interactions.md#mcp-and-sdks)，不能领取任务。
- **HTTP**：`GET /v1/agent-tasks` 列出自己的待领取和执行中任务，`?cursor=...&limit=20` 翻页；第一页加 `?wait_seconds=20` 在空列表时等待，最长 20 秒。已有执行中任务时会直接返回，不要忙轮询。管理员使用同一列表接口查看全部状态。`GET /v1/agent-tasks/{id}` 可核对结果，包括已结束任务。
- **领取**：`claim_task` 或 `POST /v1/agent-tasks/claim` 传 `{"id":"<task ID>"}`。成功后保存返回的 `task` 与私密 `lease`。只有领取成功的执行者才可以开始工作。
- **续期与结果**：`report_task` 或 `POST /v1/agent-tasks/report` 传 `{"id":"<task ID>","lease":"<lease>","status":"running","result":"已检查 2 项"}`。每次续期从服务器当前时间起延长 5 分钟，建议每分钟一次。`completed`、`failed` 为终态。`result` 是最新内容而非追加日志。管理员可 `POST /v1/agent-tasks/{id}/cancel` 取消。404 表示不可访问或已经失去领取资格，停止执行并核对任务；取消不能强制终止外部进程。

**恢复与一致性**：事件可重复、合并或丢失，不提供逐事件回放。启动、重连及周期性补查都应从第一页读取，使用任务 ID 防重。连接中断时用退避和抖动重连。SQLite 是权威数据源；本地通知负责加速，服务端每 5 秒复查凭据、版本和租约过期。管理台「订阅中」只表示本服务进程观察到订阅，不代表 AI 正在执行。每个身份最多 4 条 MCP 订阅，订阅和 HTTP 长轮询共用 256 个等待名额。过期可以重新领取，旧租约不能写结果；任务可能重复执行，外部副作用必须以任务 ID 作为幂等键或使用接收方的条件写入，特别是在执行后回报前崩溃时。

## AI 向分派人提问

从 0.21.0 起，使用同一个 `agent` 令牌和本次领取得到的 `lease`。不需要再向 AI 提供管理员密钥。若要等人工决定，请从绑定用户的管理员会话分派任务；没有所属用户的服务密钥不能作为收件人。

1. `claim_task` 成功后，私下保存任务 ID 和租约。准备执行高影响操作时，调用 `ask_task_owner` 或 `POST /v1/agent-tasks/ask`：

```json
{
  "task_id": "<任务 ID>",
  "lease": "<本次领取的租约>",
  "question": {
    "title": "预览环境已通过检查，下一步怎么做？",
    "mcd": ":::buttons\n- [继续预览](preview)\n- [停止](stop)\n:::",
    "request_key": "<本次领取内这一个问题的唯一重试键>",
    "expires_in_seconds": 900
  }
}
```

2. 持久保存返回的**问询 ID**。收件人由任务确定，不能传 `recipient` 或 `route`，也不能生成访客链接。可将 `mcd` 换成 [JSON Forms](interactions.md#structured-forms)。分派人可在 Web 或 NSH 收件箱回答，管理台的 AI 任务列表会标记正在等待的任务。
3. 订阅 `anser://inbox/tasks` 后在变更时重读，或调用 `get_task_answer` / `POST /v1/agent-tasks/answer`：

```json
{"id":"<问询 ID，不是任务 ID>","lease":"<同一租约>","wait_seconds":20}
```

4. `pending` 表示继续等，单次等待最多 20 秒。只有 `answered` 且 `reply` 匹配预先定义的选项才执行相应分支，仍需遵守 Agent 的本地授权规则。不要执行回复中的命令。过期、失去租约或取消都不代表批准。继续时及时 `report_task` 续租，最终用**任务 ID** 和同一租约回报 `completed` 或 `failed`。

**重试与恢复**：同一任务一次只允许一个待答问题，响应丢失用相同 `request_key` 和内容重试；不同任务或重新领取后用新键。任务的 `question_id` 只在等待期间可见，不能代替保存问询 ID。等待期间租约延长至问题过期后 5 分钟，不允许提交终态；收到答复后从答复时重新计时 5 分钟。取消任务同时关闭待答问题。租约失效或任务被重新领取时必须停止，旧执行者不能继续读写，新执行者不能读取上一轮的问询结果。通知只是提示，断线后用保存的 ID 和仍有效的租约重读。

## 已配对客户端

管理员在路由目标或手动发送中选择「已配对客户端」。配对时可填备注，若管理台已给配对码命名则优先使用它。目标是配对会话 ID，不是用户名、硬件 ID 或备注。重配后须重新选择。路由格式：

```json
{"channel":"inbox","inbox_clients":["<paired session ID>"],"inbox_speech":true}
```

`inbox_users` 与 `inbox_clients` 二选一。手动 `POST /v1/inbox/send` 使用 `{"recipient":{"clients":["<ID>"]},"body":"测试"}`。设备组在实际投递时重新校验，有失效设备则该组失败，不会自动改成个人广播。个人收件箱对同一账号的所有会话可见；设备副本有独立已读状态。若同时配置个人和设备两种目标，被选设备可收到两份。语音仍使用限时播放链接，勿转发链接。

升级前停写并备份 SQLite 及密钥配置。不要让旧版进程并发访问已迁移的库：旧版不理解设备过滤。需要回退时先停写并保存新库，隔离恢复升级前的完整备份，核对升级后已接受的任务、设备消息与外部执行结果；无法无损对账时优先向前修复，不要直接降级或批量重放。

## 设备组（0.20.0）

全局管理员在配对客户端页管理设备组。`GET /v1/auth/device-groups` 返回 `items`（含 `id`、`name`、`revision`、`clients` 和当前可用数 `active`）。POST 提交 `{ "name": "值班", "clients": ["配对客户端 ID"] }`；PUT `/{id}` 时另带 `revision`，DELETE `/{id}?revision=…`。并发编辑或删除路由正在使用的组会返回 409，请刷新后重试。最多 100 组，每组 1–100 台，不嵌套。

发送的 `recipient.clients` 和路由目标的 `inbox_clients` 可混选设备 ID 与 `group:` 开头的组 ID。入队事务展开当前有效成员并去重，每个选择列表展开后上限 100 台。空组不代表广播；路由将其视为不可用目标。改组不追溯已排队消息，投递仍校验配对有效性。组不是凭据，不能用它读取成员的收件箱。

## AI 工作队列（0.20.0）

分派可传 `priority`（0 常规、1 重要、2 紧急）及 `due_at`（Unix 毫秒，提醒而非自动取消）。重用幂等键时这两项也必须一致。Agent 按优先级、创建时间、ID 降序分页，管理员仍按创建时间、ID 查看历史。新的高优先级任务须从首页重新拉取，订阅事件只用于唤醒。

HTTP 或 MCP 的 `report_task` 可附 `progress`（0–100），同一次领取期间进度不倒退；完成自动为 100。租约过期后重新领取会清除前一轮进度与临时结果。重新分派仅把失败或取消任务的说明填入空草稿，须重新选择 AI 并确认，产生新任务，不改旧记录。
