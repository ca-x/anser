# blink(1) 灯控

雁字通过 blink1rs 控制插在服务器或桌面电脑上的 ThingM blink(1) USB 指示灯。插件版本为 0.1.0。设备按八位十六进制序列号标识。[blink1rs](https://github.com/todbot/blink1rs)

## 灯插在服务器上

1. 在 Web 管理台或 NSH 的「渠道账号」中新增账号，选择「blink(1) 灯控」。
2. 刷新服务器 USB 设备，选择序列号、灯效和灯珠。也可以手动输入暂时离线的设备序列号。留空时，每次投递使用序列号最小的在线设备。
3. 保存账号，测试投递，再把账号添加到 Topic 或默认路由。消息投递到该账号时会自动播放灯效。

管理员可通过 `anser api blink1-devices` 或 `GET /v1/channels/blink1/devices` 列出服务器上的灯。设备固定后，即使拔掉该灯，也只会重试原设备。一次投递在灯效命令全部执行成功后计为成功。投递使用雁字已有的至少一次语义，重试可能重复提醒。

## 灯插在客户端电脑上

以用户身份登录桌面客户端，进入「收件箱 → 通知设置 → 本机 blink(1) 指示灯」。刷新本机 USB 设备，选择灯和灯效，点击「测试指示灯」。勾选「收到新收件箱通知时启用灯效」并保存。设置保存在这台电脑上，适用于所有已登录服务器的新收件箱消息。首次同步的历史消息保持静默，短时间内的多条到达可合并提醒。使用托盘时客户端可以继续接收通知。

Linux、macOS 和 Windows 原生进程通过系统 HID 接口控制本机设备。浏览器中的账号编辑器配置的是服务器 USB 灯。发送到个人收件箱或已订阅的 Topic 可触发桌面灯，发送到服务器灯控账号可触发服务器灯。

## 灯效设置

| 字段 | 可选值或范围 | 默认值 |
| --- | --- | --- |
| `serial` | 8 位十六进制序列号，大小写均可 | 第一只在线灯 |
| `effect` | `blink` 闪烁、`breathe` 呼吸、`solid` 常亮、`off` 熄灭 | `blink` |
| `color` | 在色板中点选预设色或自由调色，API 使用 `#RRGGBB` | `#3399FF` |
| `brightness` | 1–100% | 60 |
| `duration_ms` | 灯效总时长 100–10000 毫秒，到时熄灯 | 留空 |
| `step_ms` | 每次亮、灭或渐变各占 100–1000 毫秒 | 400 |
| `repeats` | 闪烁或呼吸循环 1–5 次，完成后熄灭 | 2 |
| `led` | `all`、`1`、`2`。mk1 使用 `all`，独立灯珠需要支持的双灯型号和固件 2.4 或以上 | `all` |

例如，要让灯呼吸 2.4 秒，选择「呼吸」，在色板中选色，将「持续时长」设为 2400。「每段时长」控制渐亮和渐暗的速度。填写持续时长后，闪烁和呼吸都按该时长播放。留空时使用循环次数，常亮则保持到下次控制。[配置示例](example.json)

## Linux USB 权限

用 `lsusb -d 27b8:01ed` 查看设备。blink1rs 的 Linux 后端通过 hidraw 打开设备，运行雁字的普通用户需要对应 `/dev/hidrawN` 的读写权限。无法读取序列号的设备可能从列表中消失。[上游 Linux 说明](https://github.com/todbot/blink1rs#linux) · [厂商规则](https://github.com/todbot/blink1/blob/main/linux/51-blink1.rules)

在运行 udev 的 Linux 宿主机上，可将下列规则写入 `/etc/udev/rules.d/70-anser-blink1.rules`。将 `anser` 换成服务账号或本地用户实际所属的组。管理员执行 `udevadm control --reload-rules` 后重新插拔灯，应用可以继续以普通用户运行。

```udev
SUBSYSTEM=="hidraw", ATTRS{idVendor}=="27b8", ATTRS{idProduct}=="01ed", GROUP:="anser", MODE:="0660"
```

Docker 部署时，在宿主机设置上述权限。把对应设备和设备组加入 Anser 容器，例如 `docker run --device=/dev/hidraw0 --group-add "$(stat -c '%g' /dev/hidraw0)" …`。重新插拔后，设备节点编号可能改变。同一只灯交给一个部署实例管理。

## 投递错误

| 错误码 | 含义 | 自动重试 |
| --- | --- | --- |
| `blink1_invalid_config` | 参数超出范围、格式错误或设备不支持指定灯珠 | 否 |
| `blink1_device_unavailable` | 未找到目标灯，或当前进程缺少 HID 访问权限 | 是 |
| `blink1_device_busy` | 该灯已有正在执行的灯效 | 是 |
| `blink1_device_disconnected` | 播放中设备断开或停止响应 | 是 |
| `blink1_worker` | USB 工作线程中断 | 是 |
