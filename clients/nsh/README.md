# 雁字 NSH 客户端

[官方扩展源码](https://github.com/ca-x/anser-plugins) · [签名更新和开发指南](../../docs/nsh-delivery.md)

客户端提供用户名和密码或 API Key 登录、通知发送、Topic 与订阅、渠道账号、路由管理和投递记录。以个人账号登录时，收件箱接收服务器通知，也能按用户名发送给另一位用户。主题可设置订阅与发布密码。客户端在会话内存中处理个人密码、API Key 和填写中的渠道凭据。

收件箱可在「全部」和当前连接已加载的「未读」通知间切换。连接支持 `message_outcome` 的服务端（0.11.0 起）时，投递记录可直接筛选失败和死信，翻页时保留筛选。从 0.13.0 起（`message_pending`）还可查看处理中（含等待重试）的消息。旧服务端仍可查看全部记录。收件箱可在已加载通知中查找标题、正文、发送者和主题，查找内容不会传给服务端。界面使用 nsh-ui 组件与 Kubai 图标。

「服务器」页可新增、编辑和移除已保存的服务器。列表与侧栏显示备注，地址可在编辑时查看。未填备注时显示主机名。客户端会记住已保存的服务器、默认发送列表、上次使用的服务器和桌面侧栏折叠状态。原生正式版账号登录和配对默认启用「在此设备保持登录」。按服务器分别保存会话令牌到系统凭据库（Linux 需要可用的 Secret Service），普通设置中仅保存随机标识。退出登录、移除服务器、变更地址或收到 401 时清除对应记录。启动时向原服务器验证会话，网络错误不删除凭据。密码、配对码、API Key 不持久化；Web 版和系统凭据库不可用时仅在内存中保持登录。

仅向当前服务器直接发送时，可以在「投递路由」选择已配置的命名路由（服务端 0.15.0 起支持）。在「路由」中管理默认路由和命名路由。全局管理员可将多个个人收件箱选为路由目标，并开启语音发送。

在 NeuTTS 或 OpenAI TTS 插件设置中，将「播放几次后删除」(`audio_play_limit`) 设为 1–65535，或保留默认值 0（不限次数）。仅对新生成的语音生效。同一份音频由所有收件人共享次数，达到次数或保留期到期时删除音频，保留文字。按新版 Web 和 NSH 客户端上报的播放结束事件计次，下载、预加载和不回报播放结束的外部播放器不计次。

直接发送通知时，可以用标签勾选多台服务器。没有配置默认发送列表时，会先选中当前服务器。为目标服务器分别登录后，客户端将通知提交给各服务器默认路由中明确配置的目标；默认路由未配置目标时不会自动匹配全部账号。若部分服务器失败，使用同一草稿重新发送只会重试失败项。主题、专属渠道和渠道账号仍按当前连接使用。

在发送或回复时切换页面，返回同一入口可继续编辑。普通发送、从主题发起的通知和给不同用户的回复各自保留草稿。草稿保存在各连接的内存中，断开对应连接即清除。单台服务器发送成功后可打开投递详情，查看渠道尝试和已送达的收件箱数。

添加懒猫通知账号或为主题订阅指定设备时，选择列表中的设备即可。列表包含当前懒猫登录用户已注册的在线和离线设备。设备发现需要服务端收到来自微服的登录身份；单独使用雁字账号登录时，可从懒猫应用入口打开雁字完成选择。已有账号只有在主动更换接收设备时才更新目标。

渠道账号使用「出站代理」选择已保存的代理配置。历史账号默认保留当前连接方式；选择「直连」并保存，将取消该账号的代理。代理地址与认证凭据在偏好设置的代理页维护。插件管理独立于渠道账号。

支持开机启动的桌面系统可在偏好设置中开启。进入「关于」查看宿主、业务代码和 NSH 版本，检查更新并按提示安装。升级弹窗跟随客户端语言。桌面端可自动下载更新，完整包退出时安装，业务包下次启动生效。Android ARM64 正式包由 GitHub Actions 签名，安装更新需系统授权。

内置签名公钥的原生客户端可在「关于」切换业务代码稳定版 / 测试版，按需安装、更新或卸载官方扩展。**服务器 Blink(1) 设备**扩展只用于配置服务端渠道。桌面端「通知设置」里的本机 USB 灯是内置功能，不需要安装任何扩展。官方完整包预装七个独立的签名扩展，收件箱统计按需安装。源码和集成测试只在 [anser-plugins](https://github.com/ca-x/anser-plugins) 维护。普通开发构建是纯宿主，Web 构建仅加载打包时验签的模块。详见[更新、扩展及发布规则](../../docs/nsh-delivery.md)。

## 语言和外观

连接页和工作区都可打开「偏好设置」。语言支持简体中文、English 和跟随系统，外观支持浅色、深色和跟随系统。改动即时生效，并通过 NSH Storage 保存在本机。桌面端还可设置关闭窗口时退出应用或留在系统托盘，托盘菜单可重新显示窗口或退出。

Linux 检测到有效的 Omarchy 配色时，外观菜单会额外显示「Omarchy 桌面主题」。选中后，客户端使用桌面主题的配色和方角控件，切换桌面主题时客户端会同步刷新。普通 Linux、Windows、macOS、移动端和 Web 使用雁字自带的主题。

## 开发与打包

客户端使用 [NSH 0.12.0](https://github.com/longbridge/nsh/releases/tag/v0.12.0)、[nsh-ui 0.3.0](https://github.com/native-shell/nsh-ui/tree/v0.3.0)、`nsh-icon / Kubai 0.2.6` 和 `nsh-omarchy 0.7.0`。CI 从固定标签对应的提交构建 CLI 和客户端宿主。Linux 开发需要 GTK、WebKitGTK 6.0、GStreamer、GStreamer Base、ALSA 和 libudev 的开发包。打包 Web 还需要 Clang、LLVM 和 Rust 的 `wasm32-unknown-unknown` 目标，以及与 Web 运行时匹配的 `wasm-bindgen-cli`（当前 `0.2.132`）。

从 Anser 仓库根目录执行以下命令。保留 NSH 源码和 `target` 目录，CLI 会从同一份源码构建宿主。

```sh
git init ../nsh-anser
git -C ../nsh-anser fetch --depth 1 https://github.com/longbridge/nsh.git 7b4d3a743925613d6b709ed111032741c7f49383
git -C ../nsh-anser checkout --detach FETCH_HEAD
rustup toolchain install 1.100.0 --profile minimal --target wasm32-unknown-unknown
export RUSTUP_TOOLCHAIN=1.100.0
(cd ../nsh-anser && cargo build --locked --target-dir target -p nsh-cli)
export PATH="$(cd ../nsh-anser && pwd)/target/debug:$PATH"
```

```sh
nsh check clients/nsh
nsh build clients/nsh --release --out clients/nsh/dist/bundle
nsh test clients/nsh
nsh run clients/nsh
nsh package clients/nsh --target linux --out clients/nsh/dist/linux
nsh package clients/nsh --target web --out clients/nsh/dist/web
```

Linux 运行需要 GTK 4.14+、WebKitGTK 6.0、GStreamer 和 ALSA 动态库。解压 Linux 包后，在解压目录运行 `./App`。Web 包可部署到静态站点，Anser 服务端的 `ANSER_CORS_ORIGINS` 需要包含该站点源，例如 `https://app.example.com`。连接地址应为 HTTPS 服务器源。开发环境允许使用本机回环地址的 HTTP。

使用 `nsh package clients/nsh --target ios` 或 `--target android` 生成移动端应用。iOS 真机分发需要签名和 Provisioning Profile。安卓正式发布需使用发行密钥。平台工具链及签名参数见 [NSH 打包指南](https://nsh.dev/docs/packaging.md)。

## 二维码配对与通知

1. 在 Anser 管理台的「配对客户端」页点击「生成客户端登录链接」。
2. 同一设备上点击「打开雁字客户端」。跨设备可用雁字移动版「扫码登录」，照片仅在本机识别。如果浏览器无法唤起应用，复制配对链接后在客户端选择「导入连接链接」。不要把链接转发给他人。
3. 核对应用显示的服务器地址，选择「使用配对码连接」并确认。管理台未填写设备备注时，服务端使用客户端填写的备注。

打开链接或保存服务器地址不会登记设备。偏好设置会显示「配对待确认」或「已通过配对码登录」。配对码过期或已使用时，请生成新链接。如果提示「无法确认配对结果」，请先在管理台的「已配对客户端」核对记录，撤销未能使用的会话后再配对。

原生客户端声明了 `anser://` scheme。桌面便携版请先运行一次，再从浏览器打开链接。

从收件箱进入「通知设置」，开启系统通知并发送一条测试通知。已登录的服务器均可接收新消息；点击系统通知可回到对应服务器。Omarchy 和其他 Linux 桌面通过 Freedesktop 通知服务接收提醒，与 `notify-send` 使用同一个服务。Windows 使用系统 Toast，macOS 和 iOS 使用 UserNotifications，Android 使用 NotificationManager。Web 提醒取决于 HTTPS、浏览器支持和站点授权。

客户端通过长轮询接收新消息，需要应用运行且系统允许请求继续执行。应用挂起或关闭时，新消息保留在服务端收件箱，重新打开可查看。通知正文始终在应用内查看。语音用原生播放器播放。Linux 的 GTK 媒体后端无法播放 MP3 时，客户端使用自带的 MP3 解码和 ALSA 音频输出。

NSH headless 测试使用本地请求 mock 覆盖远程 HTTP 凭据限制、登录、发送、投递尝试详情、配对、Topic 密码和收件箱。设备侧通知授权和相机的链接交接取决于系统平台。

Linux、macOS 和 Windows 桌面端支持在「收件箱 → 通知设置」选择本机 blink(1) USB 灯，配置并测试灯效。保存后，新收件箱通知会触发该灯。服务器上的灯在「渠道账号」中单独设置。[blink(1) 配置与 Linux USB 权限](../../anser-plugins/blink1/README.md)
