# Ask a user and retrieve their answer

Anser delivers a question to **one account**. The recipient answers in the NSH inbox, the Web inbox, or a mobile browser. The first valid answer wins, even across devices. A reminder can go to many destinations; it does not turn the question into a vote.

In Anser 0.21+, administrators can compose and review questions in **Notifications → Questions** (`/admin/interactions`) or from **Inbox → Message a user** in NSH. Open a sent question to inspect its answer or cancel it. For an AI working on an assigned task, use the [agent flow](agent-inbox.md#ai-向分派人提问) instead of giving it a general sending key.

## REST API

Create a token under **Administration → MCP**, or create a key with **Interactions** scope in **API keys**. The key must have no Topic prefix. Submit a question to `POST /v1/interactions`:

```json
{
  "recipient": "alice",
  "title": "Approve deployment",
  "body": "The preview environment is ready.",
  "request_key": "deploy-preview-42",
  "expires_in_seconds": 3600,
  "mcd": ":::buttons\n- [Approve](approve)\n- [Defer](defer)\n:::\n\n:::input name=\"note\" label=\"Reason\" submit=\"Reply\" placeholder=\"Add context\" multiline=\"true\" max_length=\"500\"\n:::"
}
```

Use `Authorization: Bearer <key>` and `Content-Type: application/json`. The response contains `id` (question), `inbox_id` (recipient's inbox row), `status`, `expires_at` (Unix milliseconds) and `reply` (null until answered). Expiry is 1–86,400 seconds, default 3,600. A sender can have 50 pending questions.

Use a stable `request_key` (1–128 printable ASCII bytes without spaces) or `Idempotency-Key` header. If both are present they must match. Retry the **same content with the same key** after an ambiguous failure. New questions have a content fingerprint: changing the recipient, route, content, controls or expiry on a retry returns 409. Receipts last only as long as the inbox entry. Use the originating API key to read the result; new session-created questions belong to that user across logins, not to all administrators.

| Sender endpoint | Behaviour |
| --- | --- |
| `POST /v1/interactions` | 201, returns immediately, including on an idempotent retry. |
| `POST /v1/ask?wait_seconds=20` | Same payload. Wait 0–20 seconds (default 20). HTTP timeout of the wait returns 200 with `pending`, **not** an expired question. |
| `GET /v1/interactions/{id}?wait_seconds=0` | Read or long-poll (default 0). Repeat with the same ID while pending. |
| `GET /v1/interactions?status=pending` | Newest first, 50 per page. Pass `next_cursor` as `cursor` without changing the filter. `pending=true` is shorthand. |
| `POST /v1/interactions/{id}/cancel` | Cancel a pending question. Repeated cancellation succeeds. Already delivered reminders cannot be recalled. |

Terminal states are `answered`, `expired` and `cancelled`. Only `answered` supplies a decision. Never infer consent from a timeout, delivery receipt or missing response. Invalid controls/replies fail validation (400 or 422), missing or insufficient credentials return 401/403, inaccessible questions 404, and conflicting terminal writes 409. Back off on 429 and temporary server errors.

### SSE and recovery

`POST /v1/ask?stream=true` streams instead of waiting for JSON. To reconnect, prefer `GET /v1/interactions/{id}/events` with the original authorization header. For example, after processing revision 1:

```sh
curl -N --fail-with-body "$ANSER_URL/v1/interactions/$QUESTION_ID/events" \
  -H "Authorization: Bearer $ANSER_API_KEY" -H 'Last-Event-ID: 1'
```

Events carry `event: <status>`, `data: <JSON snapshot>` and `id: 1` for pending or `id: 2` for the terminal snapshot. Already finished questions can start directly at 2. Save the ID **after** processing the event. Revision 2 ends the stream; resuming at 2 returns 204. Reconnecting a streaming POST with `Last-Event-ID: 1` or `2` requires the original request key and payload. A missing receipt returns 404 instead of resending. Disable proxy buffering. Connection loss never cancels a question. Re-read on disconnect; an SSE connection is not a durable event log.

### Reply controls

Provide exactly one of `mcd`, `form` or `jsonforms`. An MCD button, input or dropdown submits a single `action`, `text` or `choice` reply, respectively. To collect a decision **and** a reason, use a structured form.

If you generate forms in code, pass `form` in place of `mcd`:

```json
{
  "select": {
    "name": "environment",
    "label": "Environment",
    "submit": "Choose environment",
    "options": [
      { "label": "Preview", "value": "preview" },
      { "label": "Production", "value": "production" }
    ]
  }
}
```

The equivalent MCD form is:

```text
:::select name="environment" label="Environment" submit="Choose environment"
- [Preview](preview)
- [Production](production)
:::
```

Use `:::buttons` for immediate responses and `:::input` for a text field. Text can be single-line or multiline. `max_length` counts Unicode characters. Labels and values are treated as plain text. A button or dropdown value is returned as data. The server retains the question and its reply with the recipient's inbox entry.

### Structured forms

Pass this as the value of `jsonforms` (also the JSON editor input in Web and NSH):

```json
{
  "schema": {
    "type": "object",
    "required": ["decision", "reason"],
    "properties": {
      "decision": {"type":"string", "title":"Deploy?", "enum":["yes","no"], "format":"radio"},
      "reason": {"type":"string", "format":"textarea", "maxLength":500, "showIf":{"field":"decision","equals":"no"}},
      "targets": {"type":"array", "items":{"type":"string", "enum":["web","worker"]}}
    }
  }
}
```

Example reply: `{"kind":"form","data":{"decision":"no","reason":"Tests still running"}}`. With `yes`, omit `reason` entirely. The server rejects hidden fields, unknown keys, invalid types, duplicate choices and missing visible required values.

This is a **subset**, not a general JSON Schema or UI engine. Use a flat object of 1–24 fields (normalized definition ≤24 KiB), ASCII letters/digits/underscores for field names, `title`, `description`, `group` and optional `showIf` referring to an unconditional scalar. Use string `enum`, `radio`, `textarea`, `date` (`YYYY-MM-DD`), `time` (`HH:MM`), `minLength`/`maxLength` (up to 4,096 characters), `integer` or `number` with `minimum`/`maximum`, `boolean`, or a string-enum array. Up to 24 options per enum. No scripts, remote references, nested forms or arbitrary HTML. Treat all answers as untrusted data.

## Reminders and answering

- Optional `route` names an existing route and additionally requires global `send` and `ANSER_PUBLIC_URL`. The inbox entry and reminder enqueue commit together. The channel receives the **title and body** plus `/login#answer/{id}`. Route only to trusted destinations. The login link grants no authority. `route_message_id` identifies separate delivery history, not the answer.
- With the **recipient's session**, read `GET /v1/answer/{id}` or `GET /v1/inbox/{inbox_id}/interaction` and POST the reply object to `/v1/inbox/{inbox_id}/interaction`. Use `GET /v1/inbox/search?pending=true` for open questions. A retry of the same signed-in reply is safe; on 409 re-read. The browser can open a matching connected NSH client without sending credentials or automatically answering.
- For **non-sensitive** questions only, the owning global administrator may `POST /v1/interactions/{id}/link` and append its `fragment` to the HTTPS origin plus `/login`. Anyone with the link can preview and answer once, for at most 15 minutes or until question expiry. Reissuing invalidates the previous link. `POST /v1/answer/{id}` takes `{"token":"…"}` to preview or `{"token":"…","reply":{...}}` to answer. `guest_reply: true` is **not proof of identity**. Never log fragments, request bodies or tokens. The browser removes the secret fragment and does not pass it to NSH. No guest links for AI task questions.

## MCP and SDKs

Use Streamable HTTP at `https://your-anser.example/mcp` and `Authorization: Bearer <key>`; configure `ANSER_PUBLIC_URL` to match the external origin. Use a global `interact` API key, not a login session or an `agent` token.

- `ask_user` accepts the create payload. `get_interaction` and `wait_interaction` take `{id, wait_seconds?}` (defaults 0 and 20). `list_interactions` takes `{status?, pending?, cursor?}`. `cancel_interaction` takes `{id}`.
- Read `anser://interactions/pending` or `anser://interactions/{id}` via `resources/read`. Clients supporting MCP `2026-07-28` can pass up to eight URIs in `subscriptions/listen` → `params.notifications.resourceSubscriptions`. `notifications/resources/updated` signals a URI, not an answer. Read it on start, reconnect and change. Otherwise use the tools to poll.
- [Rust SDK 0.5.0 example](https://github.com/lib-x/anser-sdk-rust/blob/v0.5.0/examples/ask.rs) and [TypeScript SDK 0.5.0 example](https://github.com/lib-x/anser-sdk-ts/blob/v0.5.0/examples/ask.mjs): set `ANSER_URL`, `ANSER_API_KEY`, `ANSER_RECIPIENT` and a unique `ANSER_IDEMPOTENCY_KEY`. Both support waiting, SSE (`interaction_events` / `interactionEvents`), cancellation, recipient replies and [task questions](agent-inbox.md).

## Implementation boundary

[Ask4Me](https://github.com/easychen/ask4me/tree/5ac1f62) inspired the ask → notify → human response → JSON/SSE workflow. Anser implements it independently in Rust with its own users, routes, request keys and SQLite lifecycle. It is not a drop-in Go API replacement and does not require a sidecar. Tests in `crates/anser-server/tests/e2e.rs` cover route rollback, token isolation, concurrent answers, guest revocation, restart/reconnect and task leases. See [storage](storage.md) before upgrading.
