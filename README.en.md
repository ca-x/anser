<img src="assets/logo.png" width="92" height="92" alt="Anser logo">

# Anser

Anser is a self-hosted notification hub. Use one API to send messages to topics, channel accounts, or the Anser client. The server embeds an Elastic UI console. The standalone NSH client uses native components for connecting, receiving, sending, and inspecting deliveries.

[简体中文](README.md) · [Website](https://ca-x.github.io/anser/?lang=en) · [Download](https://github.com/ca-x/anser/releases/latest) · [Screenshots](#screenshots) · [Configuration](#configuration)

The server binary, Docker images, and NSH client come in separate archives. Verify downloads against the `SHA256SUMS` file for the same release.

## Run the server

Docker Compose can build the server and its embedded console from source. Set both bootstrap variables to create the first administrator.

```sh
export ANSER_BOOTSTRAP_USERNAME=admin
read -rsp 'Anser administrator password: ' ANSER_BOOTSTRAP_PASSWORD
echo
export ANSER_BOOTSTRAP_PASSWORD
docker compose up --build -d
unset ANSER_BOOTSTRAP_PASSWORD
```

Sign in at `http://127.0.0.1:8080/login` to open the console at `/admin`. Starting the server again with the same SQLite database preserves the administrator. For a deployment behind an HTTPS reverse proxy, set `ANSER_PUBLIC_URL=https://anser.example.com` so pairing codes use that address. The Docker volume holds the database and its master key file.

Open **Client downloads** on the login or pairing screen. No console account is required. After installation, generate a sign-in code under **Pair a client** in the console.

To use a prebuilt image, download the archive for your architecture and import it with `docker load -i anser-docker-linux-amd64.tar.gz`. The imported image is tagged `anser:<version>`.

You can also download a standalone server binary or build it with Node.js 24 and Rust 1.94. Building the default blink(1) channel on Linux requires the libudev development package (`libudev-dev` on Debian and Ubuntu).

```sh
npm --prefix clients/web ci
npm --prefix clients/web run build
ANSER_REQUIRE_WEB=1 cargo build --locked --release -p anser-server
./target/release/anser serve
```

Set `ANSER_BOOTSTRAP_USERNAME` and `ANSER_BOOTSTRAP_PASSWORD` before running the binary for the first time. You can also set a high-entropy `ANSER_BOOTSTRAP_API_KEY` for the initial administrator API key. The server binary includes the console assets and needs a writable data directory.

## Use the client

Enter your server address and sign in on the client’s connection screen. You can also generate a single-use code under **Pair a client** in the console. Scan it with your phone’s camera and confirm the server address in Anser within two minutes. On the same device, copy the pairing link and choose **Import connection link** in the client.

Give the device a name when generating its pairing code. Under **Pair a client**, global administrators can see the user, last use and expiry for each paired session, rename it, or revoke access. Revoking a session requires that client to sign in again. Other sessions for the same user remain active. Earlier server versions did not record which sessions came from pairing. Scan a fresh pairing code once to add a previously paired client to this list.

**Send your first notification.** Open **Send notification** in the console, choose **Personal inbox**, and enter your own username and a short message. Open your inbox in the client to see it. When you send to another user, they can reply from the notification. Your delivery history shows the destination username for direct sends and the number of inboxes reached for topic sends. Read status stays in the recipient’s inbox.

**Ask a question.** Administrators can create buttons, text prompts or conditional forms under **Questions**. Recipients can reply in NSH or a browser. In NSH, open **Inbox → Message a user** to send a question, check sent questions or cancel one. Route reminders include a login link and require `ANSER_PUBLIC_URL`. Anyone with a temporary guest link can answer; do not use it for sensitive approvals.

**Let AI ask before continuing.** Assign a task under **MCP**. An external agent can claim it, call `ask_task_owner`, and use `get_task_answer` to read your response before proceeding within its permissions. No admin key is needed by the agent. See [HTTP, SSE, MCP and SDK examples](docs/interactions.md).

**Find a notification.** Search the client inbox by title, body, sender, or topic. Select **Unread** to narrow the results. Search only covers notifications already loaded for the current connection. The client never sends your search terms to the server.

While signed in, you can switch screens in the client or console and return to your draft. Reloading the app or signing out clears it.

Users can turn on two-factor authentication in their account security settings. After linking an authenticator, password sign-in also requires a one-time authenticator code or a recovery code. Save the recovery codes when you finish setup. They appear once.

- [Build and package the NSH client](clients/nsh/README.md)
- [Develop the server console](clients/web)
- [SQLite, consistency, and recovery](docs/storage.md)

- [Notification templates and API examples](docs/notification-templates.en.md)
- [Plugin authoring skill](.agents/skills/anser-plugin-authoring/SKILL.md)
- [Scheduled notifications and discovery](docs/scheduled-notifications.md)
- [User interactions and MCP](docs/interactions.md)
- [Agent inbox, MCP subscriptions and paired-device delivery (Chinese)](docs/agent-inbox.md)

## Screenshots

The delivery overview shows the queue, successful deliveries, dead letters, and retries. These screenshots use the English interface and sample data.

![Delivery overview](docs/screenshots/en/server-overview.png)

<details>
<summary>Delivery details, server plugins, proxies, and account security</summary>

![Direct notification inbox receipt](docs/screenshots/en/server-inbox-receipt.png)

![Delivery and attempt details](docs/screenshots/en/server-delivery.png)

![Text-to-speech model and voice selection with saved plugin settings](docs/screenshots/en/server-tts.png)

![Editing an SMTP account with a connection preset, sender display name, and email style](docs/screenshots/en/server-email.png)

![Choosing a LazyCat notification device. Green dots indicate online devices and gray dots indicate offline devices (sample devices).](docs/screenshots/en/server-account-device.png)

![Channel plugin runtime and account settings](docs/screenshots/en/server-plugin.png)

![Installed plugins grouped by capability](docs/screenshots/en/server-plugins-catalog.png)

![Scheduled tasks with interval, weekly, and one-time plans](docs/screenshots/en/server-schedules.png)

![Manage notification templates](docs/screenshots/en/server-templates.png)

![Outbound proxy settings](docs/screenshots/en/server-proxies.png)

![Account security settings](docs/screenshots/en/server-security.png)

![About Anser, with the running server version, release notes, and the story behind the logo](docs/screenshots/en/server-about.png)

![Personal settings dialog for editing a nickname and avatar](docs/screenshots/en/server-profile.png)

</details>

<details>
<summary>Mobile web console</summary>

![Mobile administrator sign-in](docs/screenshots/en/server-mobile-login.png)

![Mobile delivery overview](docs/screenshots/en/server-mobile-overview.png)

![Mobile navigation drawer](docs/screenshots/en/server-mobile-menu.png)

![Sending a notification on mobile](docs/screenshots/en/server-mobile-send.png)

![Compose a voice notification on mobile](docs/screenshots/en/server-mobile-speech.png)

![Channel plugins on mobile](docs/screenshots/en/server-mobile-channels.png)

![Outbound proxies on mobile](docs/screenshots/en/server-mobile-proxies.png)

</details>

<details>
<summary>Native Linux client</summary>

![Delivery receipt after a reply in the native client](docs/screenshots/en/nsh-receipt.png)

![Selecting multiple destinations in the NSH client](docs/screenshots/en/nsh-compose.png)

![Managing saved servers and default destinations in the NSH client](docs/screenshots/en/nsh-servers.png)

![Selecting a group of LazyCat devices in the native client (sample devices)](docs/screenshots/en/nsh-account-device.png)

![Channel plugin settings in the native client](docs/screenshots/en/nsh-plugin.png)

![Outbound proxy settings in the native client](docs/screenshots/en/nsh-proxies.png)

![About in the native client](docs/screenshots/en/nsh-about.png)

![Personal settings dialog in the native client](docs/screenshots/en/nsh-profile.png)

</details>

Choose English or Simplified Chinese and a light, dark, or system theme from the gear menu on the sign-in page or in the console. The NSH client has the same options in Preferences. Each browser or device remembers its own choices.

## Outbound proxies

Administrators can save named HTTP or HTTPS proxies with optional credentials. Each channel account that supports HTTP proxies can select a saved profile. Changes apply to the next delivery attempt for every account using that profile. Existing accounts can keep their current connection. Choosing **Direct** and saving detaches the shared profile and clears any legacy inline proxy on that account.

List both the proxy host and the notification destination host in `ANSER_OUTBOUND_ALLOW_HOSTS`. Enter hostnames or IP addresses separated by commas. Detach a profile from its accounts before deleting it. SMTP and LazyCat use their own transports. For terminal commands, run `anser api proxies --help`.

## Plugins and voice notifications

As of `v0.12.0`, all built-in plugins use [plugin protocol V2](docs/plugin-protocol-v2.md) (in Chinese). Run `anser plugin-manifests` to inspect the versions and capabilities in your build. Sign in and use `GET /v1/plugins` for runtime status. Upgrades preserve plugin IDs, accounts, and direction switches. Marketplace listings never install plugins automatically.

The plugin page groups installed plugins into channels, tasks, and content transforms. The certificate task checks multiple HTTPS sites with a configurable warning window. wttr.in provides current conditions, today, tomorrow, and custom forecasts of 1 to 3 days. The separate Open-Meteo task supports weekly and custom forecasts of 1 to 16 days. Under **Scheduled tasks**, choose a task and destination, then set an interval in minutes, hours, or days, a weekly schedule, or a one-time date and time. Choose a Topic, a named route, or the default route. Named routes are resolved at enqueue time and cannot be deleted while referenced by a schedule. Speech plugins also support named routes (`destination: {"kind":"route","name":"night"}` on `/v1/speech/send`); an empty default route delivers to no accounts. The marketplace searches public GitHub repositories tagged `anser-plugin`. Topic announcements are a separate view within the marketplace.

For local speech, open **Plugins → Content transforms → NeuTTS Mini 1 (local)** as an administrator. Select a voice, click **Download or repair model**, preview it, then enable it as the default and save. Docker includes the runtime and voices, not the models. Only the download button initiates a model download. Existing clients can play the MP3 without upgrading. See [binary setup and NeuTTS licensing](anser-plugins/neutts/README.md) (in Chinese).

Under **Content transforms → OpenAI TTS**, choose a model and voice and save the settings. Turn on **Send voice notification** when composing to use that model and voice. In the console, play stored audio from **Delivery details**. Connected Anser clients play new voice notifications in order. Recipients can turn off autoplay under Notification settings in the inbox. Other channels receive the text and an expiring audio link. Set `ANSER_PUBLIC_URL` to a reachable HTTPS origin for topic and default-route voice sends.

## API and channels

Open Personal settings from the avatar menu to update your nickname and avatar. Both interfaces display the same profile. Sign-in and direct notifications still use your username.

Open Anser through your signed-in LazyCat app and create a LazyCat channel account. Pick your device by name from the list, including offline devices. You can send a test notification from the accounts page.

- The server exposes OpenAPI at `/v1/openapi.json` and a health check at `/healthz`.
- Administrators can open a plugin's settings in the console or NSH client to enable it, disable it, reload it, or configure its accounts. Disabled plugins stay disabled after restart, and new deliveries skip their accounts.
- Since 0.15.0, admins can configure multiple named routes. With global send permission, list names using `GET /v1/route-names`, then post the usual `/v1/send` payload without a topic or `channels` to `POST /v1/routes/{name}/send`. Missing routes fail without falling back to the default. Editing or deleting a route does not change queued deliveries.
- `POST /v1/send` and `POST /v1/topics/{name}/publish` durably queue messages and accept `Idempotency-Key` and `?wait=true`. Send API keys in `Authorization: Bearer ...`.
- `POST /v1/inbox/send` sends directly to a username and accepts an `Idempotency-Key`. The receipt contains the recipient’s inbox item `id` and a sender-visible `message_id` for delivery history. Direct messages sent before the upgrade remain in their recipients’ inboxes.
- `GET /v1/messages?outcome=pending` lists messages still queued, sending or awaiting retry. A broadcast that has met its success criterion is excluded even if individual destinations are retrying. Keep `outcome` when paging.
- `GET /v1/messages?outcome=failed` lists only failed and dead-letter messages, excluding cancellations. Keep `outcome=failed` when paging with `cursor` and `limit`. Omit it to list all visible messages.
- `GET /v1/messages/{id}` shows deliveries and their attempts. The console supports broadcast, priority failover, weighted selection, weighted failover, rate limits, and retry backoff.
- Official SDKs support sending notifications, publishing templates, checking delivery status, and managing subscriptions. See [Rust on crates.io](https://crates.io/crates/anser-sdk), [Go](https://github.com/lib-x/anser-sdk-go), [TypeScript](https://github.com/lib-x/anser-sdk-ts), and the [SDK guide](https://ca-x.github.io/anser/?lang=en#sdk).
- Use `anser api --help` to find management commands and examples.
- Available channels include ntfy, ServerChan, Bark, SMTP email, LazyCat, WeChat Official Account, WeCom, Lark, Telegram, Gotify, QQ Bot, DingTalk, Slack, Discord, IFTTT, Chanify, and blink(1) USB lights. PushPlus and gorush served as design references. [blink(1) USB light setup](anser-plugins/blink1/README.md) · [Channel setup](anser-plugins) · [LazyCat setup](docs/lazycat.md)

### Publish using a channel protocol

Each channel in `GET /v1/channels` declares its direction. Ingress plugins translate incoming requests into Anser messages, egress plugins deliver messages through configured accounts, and bidirectional plugins do both. Read `direction` and `ingress_routes` to discover the methods and paths supported by this server. Route paths are relative to `/v1/receive/{plugin ID}`.

Enable ingress in the channel’s settings, or send `{"ingress_enabled":true}` to `PUT /v1/channels/{id}/runtime` as an administrator. Ingress starts disabled. Egress has its own switch.

| Ingress plugin | Method and path | Request body |
| --- | --- | --- |
| ntfy | `POST /v1/receive/ntfy`, or `PUT` or `POST /v1/receive/ntfy/{topic}` | JSON with `topic` and `message` at the root, or UTF-8 text at the Topic path |
| Chanify | `POST /v1/receive/chanify/v1/sender` | JSON with `title` and `text` |
| Bark | `POST /v1/receive/bark/push` | JSON with `title` and `body` |
| ServerChan | `POST /v1/receive/serverchan/send` or `POST /v1/receive/serverchan/{topic}.send` | JSON or a URL-encoded form with `title` and `desp` |

To connect a backup script to an existing `ops` Topic, configure its subscribers or delivery targets and issue an Anser API key with the `send` scope. The script can use the ntfy publish format while recipients use any outbound channels configured for that Topic.

```sh
curl --fail-with-body -X PUT "$ANSER_URL/v1/receive/ntfy/ops" \
  -H "Authorization: Bearer $ANSER_API_KEY" \
  -H "Idempotency-Key: backup-$BACKUP_ID" \
  -H 'Title: Backup' --data-binary 'Backup completed'
```

HTTP 200 confirms that Anser persisted the message. Use the ntfy response’s `id` to query `GET /v1/messages/{id}`. Reuse the same `BACKUP_ID` when retrying a backup. Chanify’s `/v1/sender`, Bark’s `/push` and ServerChan’s `/send` use the default route unless you set `X-Anser-Route` for a named route or `X-Anser-Topic` for a Topic. A route cannot be combined with a Topic. If the request already names a Topic, the Topic header must match it. Use `X-Anser-Topic-Password` when the destination requires its password. Authenticate incoming requests with Anser credentials and store outbound provider credentials on their channel accounts. The Chanify SDK can pass the Anser key in its native `token` header. Bark clients that require a device key can use `default`. The official ServerChan SDK fixes its public origin and requires a transport adapter for self-hosting. [SDK interoperability tests and examples](https://github.com/ca-x/anser/tree/main/tests/receive-sdk)

### Manage delivery history

In the console, choose **In progress** on the **Delivery overview** page to see messages still queued, sending, or waiting to retry. Open a message to review delivery attempts for each channel.

Open the replay dialog in **Delivery history** to review the original targets. For mixed results, failed deliveries are selected by default. Selecting a successful delivery sends another notification to that target. Global administrators can delete completed delivery history while preserving recipient inboxes and idempotency receipts.

```sh
anser api messages MESSAGE_ID
anser api replay MESSAGE_ID --delivery-id DELIVERY_ID_1 --delivery-id DELIVERY_ID_2
anser api delete-history MESSAGE_ID
```

## Configuration

| Environment variable | Default or purpose |
| --- | --- |
| `ANSER_BIND` | `127.0.0.1:8080`, or `0.0.0.0:8080` inside the container |
| `ANSER_DATABASE` | `anser.sqlite3` |
| `ANSER_BOOTSTRAP_USERNAME` / `ANSER_BOOTSTRAP_PASSWORD` | Initial administrator credentials. Passwords must be 8 to 256 UTF-8 bytes. |
| `ANSER_BOOTSTRAP_API_KEY` | Optional initial API key with at least 32 high-entropy characters |
| `ANSER_MASTER_KEY_FILE` / `ANSER_MASTER_KEY` | Optional 32-byte key encoded as URL-safe Base64. Anser creates a `.key` file alongside the database by default. |
| `ANSER_PUBLIC_URL` | HTTPS origin to advertise in mobile pairing codes |
| `ANSER_CORS_ORIGINS` | Comma-separated browser origins allowed to use the API |
| `ANSER_ALLOW_PRIVATE_NETWORK` / `ANSER_OUTBOUND_ALLOW_HOSTS` | Allow private network access as required by a self-hosted channel. It is restricted by default. |
| `ANSER_CALLBACK_ALLOW_HOSTS` / `ANSER_ATTACHMENT_ALLOW_HOSTS` | Comma-separated private hosts allowed for callbacks and attachments, respectively |
| `ANSER_WORKERS` / `ANSER_CONCURRENCY` | 4 queue workers and 32 concurrent sends |
| `ANSER_CHANNEL_CONCURRENCY` / `ANSER_ACCOUNT_CONCURRENCY` | 8 concurrent sends per channel and 1 per account |
| `ANSER_MAX_TTL_SECONDS` / `ANSER_RETENTION_DAYS` | 86,400-second TTL limit and 30-day record retention |
| `ANSER_QUEUE_LIMIT` / `ANSER_REQUESTS_PER_MINUTE` | 10,000 pending routes and 120,000 requests per credential per minute |

In **System settings**, change how many days to keep delivery history or turn automatic cleanup off. When cleanup is enabled, a Topic's own retention settings take precedence. Personal inboxes and voice attachments follow their existing retention rules.

In NeuTTS or OpenAI TTS, set **Delete after plays** (`audio_play_limit`) to 1–65535 or leave it at 0 (unlimited). Only new recordings are affected. Recipients share the count for each recording. Reaching the limit or expiry deletes the audio, not the text. Only playback completions reported by updated Web and NSH clients count. Downloads, preloads and external players that do not report completion do not count.

The server, Web console, and NSH client share one `x.y.z` version. Each plugin maintains its own version. A matching `vX.Y.Z` tag builds Linux amd64 and arm64 images for GHCR and publishes Docker archives, server binaries, NSH packages, and SHA-256 checksums to GitHub Releases.

Linux runners cross-compile and ad-hoc sign both ARM64 and Intel macOS packages with [apple-cross-action](https://github.com/ShintoKosei/apple-cross-action). Before publishing, [xcode-linux-arm-action](https://github.com/ShintoKosei/xcode-linux-arm-action) runs the packaged ARM64 server on Linux ARM and checks its version. Maintainers must review and accept the applicable Apple Xcode, SDK and macOS licenses before setting the Actions repository variable `ANSER_APPLE_LICENSE_ACCEPTED=true`. No Apple account or private Xcode archive is needed.
