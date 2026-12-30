# NeuTTS 本地语音

1. 全局管理员打开「插件 → 内容转换 → NeuTTS 本地语音」，从 22 个预置音色中选择一个。中文可选 `mei`（默认女声）、`wei`、`hao`（男声）。
2. 点击「下载或修复模型」。服务端从 ModelScope 获取固定版本的基础模型和解码器（共约 79 MB），日语 `haruka`、`kenji` 还需约 107 MB 词典。仅下载缺失或损坏的文件，按大小和 SHA-256 校验。切换到日语时需再次点击下载。
3. 输入与音色语言一致的短文（最多 256 个字符）试听。需要用于普通语音通知时，勾选「替代 OpenAI TTS，作为默认语音通知引擎」并保存。默认不开启，见[配置示例](example.json)。

构建、启动、保存、试听和发送都不会下载模型。本地合成失败不会改用云端。输出 MP3，旧版雁字客户端无需升级。`audio_retention_days` 控制生成音频的保留时间，不清除模型。

在 NeuTTS 或 OpenAI TTS 插件设置中，将「播放几次后删除」(`audio_play_limit`) 设为 1–65535，或保留默认值 0（不限次数）。仅对新生成的语音生效。同一份音频由所有收件人共享次数，达到次数或保留期到期时删除音频，保留文字。按新版 Web 和 NSH 客户端上报的播放结束事件计次，下载、预加载和不回报播放结束的外部播放器不计次。

## 自定义音色

全局管理员通过 HTTPS 或 localhost 打开「插件管理 → NeuTTS 本地语音 → 音色克隆与管理 → 添加音色」。选择录音语言，点击「下载或修复克隆模型」，会补齐基础模型、约 49 MB 的编码器以及日语所需词典。已有音色合成无需编码器。

填写名称和逐字原文，在安静环境朗读 5–8 秒。回放确认后，仅对自己的声音或已获得本人授权的声音点击「克隆并选用」。可在下方输入短文试听，保存插件配置后用于通知。重命名不改变音色 ID；删除已保存的音色前，先切换音色并保存。删除音色不会删除历史消息中的音频。

原始录音只在点击克隆时上传，在内存中处理。最多 128 个音色，模型和原文以文件形式保存在 `NEUTTS_CACHE_DIR/anser-voices`（Docker：`/data/neutts/models/anser-voices`）。请限制目录和备份访问权限；清空缓存前务必单独备份此目录。

## 部署

Docker 已在 `/opt/neutts` 内置官方运行时、语言资源和音色，不含模型。请持久化 `/data`，模型保存在 `/data/neutts/models`。下载和合成互斥，提示忙时请稍后重试。

使用独立二进制时，仅本插件需要另装官方运行时。以下为 Linux 示例，从发布包根目录执行，环境变量需传给 Anser 服务进程：

```sh
python3 -m pip install --only-binary=:all: --no-deps --require-hashes \
  --target /opt/anser-runtime -r anser-plugins/neutts/runtime-requirements.txt
export ANSER_NEUTTS_RUNTIME=/opt/anser-runtime/neutts
export NEUTTS_CACHE_DIR=/var/lib/anser/neutts/models
```

运行时目录必须是可信的只读绝对路径；模型缓存仅供本实例读写。推理无需 Python。官方 2.0.1 提供 Linux x86_64、Linux ARM64、Windows x64 和 macOS Apple Silicon 运行时，不支持 Intel Mac。请确认 CPU 支持对应指令集（x86_64：AVX2/FMA/F16C；ARM64：dotprod/FP16）。

运行时及模型适用 [NeuTTS Open License v1.1](https://github.com/neuphonic/neutts/blob/v2.0.1/LICENSE)，不适用 Anser 的 Apache-2.0。商用前请核对年收入 100 万美元门槛及输出使用限制。Docker 中的许可和第三方声明在 `/opt/neutts/licenses`。
