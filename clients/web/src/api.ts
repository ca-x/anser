export type JsonObject = Record<string, unknown>;
export type Format = "text" | "markdown" | "html";
export type Mode = "broadcast" | "failover" | "weighted" | "weighted_failover";
export type Criteria = "any" | "all";

export interface Page<T> { items: T[]; next_cursor?: string | null }
export interface User { id: string; username: string; enabled: boolean; admin: boolean; created_at?: number }
export interface SignIn { token: string; user: User }
export interface TotpStatus { enabled: boolean }
export interface TotpSetup { secret: string; uri: string; expires_at: number }
export interface TotpConfirmation { enabled: true; recovery_codes: string[] }
export interface PairedClient {
  id: string;
  name: string;
  username: string;
  user_id: string;
  created_at: number;
  last_used_at: number | null;
  expires_at: number;
  enabled: boolean;
}
export interface PairCode { url: string; expires_at: number }
export interface ApiKey {
  subscribed?: boolean;
  id: string;
  name: string;
  scopes: string[];
  topic_prefix?: string | null;
  expires_at?: number | null;
  last_used_at?: number | null;
  enabled: boolean;
}
export interface IssuedKey { token: string; key: ApiKey }
export type PluginFeature = "send" | "receive" | "proxy" | "devices" | "account_editor" |
  "run" | "task_input" | "transform" | "artifacts" | "persistent_settings" | "config_options";

export interface ChannelEndpoints {
  protocol_version?: number;
  features?: PluginFeature[];
  version?: string;
  ingress_enabled?: boolean;
  egress_enabled?: boolean;
  direction?: "ingress" | "egress" | "bidirectional";
  ingress_routes?: { method: string; path: string; description: string; example?: string | null }[];
}

export interface Channel extends ChannelEndpoints {
  id: string;
  display_name: string;
  enabled?: boolean;
  available?: boolean;
  can_manage?: boolean;
  config_schema: JsonObject;
  capabilities: { formats: Format[]; attachments: boolean; user_target: boolean };
}
export type PluginKind = "channel" | "task" | "content_transform";

export interface InstalledPlugin extends ChannelEndpoints {
  id: string;
  kind: PluginKind;
  display_name: string;
  config_schema: JsonObject;
  enabled: boolean;
  available: boolean;
}

export interface LazycatDevices {
  user_id: string;
  max_selection?: number;
  configured_device_ids?: string[];
  devices: { device_id: string; name: string; online: boolean }[];
}

export interface ChannelRuntime {
  ingress_enabled?: boolean;
  egress_enabled?: boolean;
  id: string;
  enabled?: boolean;
  available: boolean;
}
export interface Account {
  id: string;
  channel: string;
  name: string;
  tags: string[];
  weight: number;
  priority: number;
  enabled: boolean;
  rate_limit?: number | null;
  proxy_id?: string | null;
}
export interface OutboundProxy {
  id: string;
  name: string;
  url: string;
  authenticated: boolean;
}
export interface Target {
  inbox_clients?: string[];
  inbox_users?: string[];
  inbox_speech?: boolean;
  channel?: string;
  account_id?: string;
  tag_selector?: string[];
  weight?: number;
  priority?: number;
}
export interface Retry {
  max_attempts: number;
  backoff: "fixed" | "exponential";
  base_delay: number;
  max_delay: number;
  jitter: boolean;
  until_success: boolean;
  ttl: number;
}
export interface Policy {
  mode: Mode;
  targets: Target[];
  retry: Retry;
  success_criteria: Criteria;
}
export interface Topic {
  name: string;
  description: string;
  enabled: boolean;
  default_tags: string[];
  retention?: number | null;
  protected?: boolean;
  policy: Policy;
}
export interface Subscription {
  id: string;
  subscriber_ref: string;
  account_id?: string | null;
  filter: string[];
  created_at: number;
}
export interface Message {
  title: string;
  body: string;
  format: Format;
  tags?: string[];
  url?: string | null;
  level?: string | null;
  attachments?: { url: string; name?: string; content_type?: string }[];
  extras?: JsonObject;
}
export interface NotificationTemplate {
  id: string;
  name: string;
  title: string;
  body: string;
  format: Exclude<Format, "html">;
  variables: string[];
  shared: boolean;
  builtin: boolean;
  can_edit: boolean;
  created_at: number;
  updated_at: number;
}
export interface Publish extends Partial<Message> {
  speech?: boolean;
  template_id?: string;
  variables?: Record<string, string>;
  channels?: (string | Target)[];
  strategy?: Partial<Omit<Policy, "targets">>;
  expire_at?: number;
  callback_url?: string;
  topic_password?: string;
}
export interface Receipt { message_id: string; status: string }
export interface Attempt {
  n: number;
  started_at: number;
  finished_at?: number | null;
  error_code?: string | null;
  error_msg?: string | null;
  latency?: number | null;
}
export interface Delivery {
  id: string;
  channel: string;
  account_id: string;
  account_name?: string | null;
  subscription_id?: string | null;
  status: string;
  next_retry_at?: number | null;
  attempts: Attempt[];
}
export interface MessageDetail { history_deleted?: boolean; id: string; topic?: string | null; status: string; message: Message; created_at: number; inbox_deliveries?: number; inbox_recipient?: string | null; audio_path?: string; deliveries?: Delivery[] }

export const segment = encodeURIComponent;

export class ApiError extends Error {
  readonly status: number;
  readonly code?: string;

  constructor(status: number, message: string, code?: string) {
    super(message);
    this.status = status;
    this.code = code;
  }
}

export class Api {
  #token: string | undefined;
  readonly unauthorized?: () => void;

  constructor(token?: string, unauthorized?: () => void) {
    this.#token = token;
    this.unauthorized = unauthorized;
  }

  read<T>(path: string, signal?: AbortSignal) { return this.request<T>(path, { signal }); }
  write<T>(path: string, method: "POST" | "PUT" | "PATCH" | "DELETE", value?: unknown, timeoutMs?: number, signal?: AbortSignal) {
    return this.request<T>(path, {
      method,
      body: value === undefined ? undefined : JSON.stringify(value),
      signal,
    }, timeoutMs);
  }
  send(topic: string | undefined, message: Publish, key: string, route?: string) {
    return this.submit<Receipt>(route ? `/routes/${segment(route)}/send` : topic ? `/topics/${segment(topic)}/publish` : "/send", message, key, message.speech ? 65_000 : undefined);
  }
  sendSpeech(value: JsonObject, key: string) {
    return this.request<Receipt>("/speech/send", {
      method: "POST",
      headers: { "Idempotency-Key": key },
      body: JSON.stringify(value),
    }, 65_000);
  }

  async sendInbox(recipient: string | string[] | { clients: string[] }, { title, body, format }: Pick<Message, "title" | "body" | "format">, key: string): Promise<Receipt> {
    try {
      const response = await this.submit<{ message_id: string }>("/inbox/send", { title, body, format, recipient }, key);
      return { message_id: response.message_id, status: "success" };
    } catch (error) {
      if (error instanceof ApiError && error.status === 404) throw new ApiError(404, "未找到可接收通知的用户，请检查用户名。", error.code);
      throw error;
    }
  }

  submit<T>(path: string, value: unknown, key: string, timeoutMs?: number) {
    return this.request<T>(path, {
      method: "POST",
      headers: { "Idempotency-Key": key },
      body: JSON.stringify(value),
    }, timeoutMs);
  }

  private async request<T>(path: string, init: RequestInit, timeoutMs = 30_000): Promise<T> {
    const headers = new Headers(init.headers);
    headers.set("Accept", "application/json");
    if (init.body !== undefined) headers.set("Content-Type", "application/json");
    if (this.#token) headers.set("Authorization", `Bearer ${this.#token}`);
    const timer = AbortSignal.timeout(timeoutMs);
    const signal = init.signal ? AbortSignal.any([init.signal, timer]) : timer;
    let response: Response;
    try {
      response = await fetch(`/v1${path}`, { ...init, headers, signal, redirect: "error", cache: "no-store" });
    } catch (error) {
      if (init.signal?.aborted) throw error;
      throw new ApiError(0, timer.aborted ? "请求超时，请稍后重试。" : "无法连接雁字服务，请检查网络。");
    }
    if (response.status === 204) return undefined as T;
    const payload: unknown = await response.json().catch(() => undefined);
    if (!response.ok) {
      const error = payload && typeof payload === "object" ? payload as Record<string, unknown> : undefined;
      const code = typeof error?.code === "string" ? error.code : undefined;
      if (response.status === 401 && code !== "invalid_totp" && code !== "totp_required") this.unauthorized?.();
      const details = error?.details as Record<string, unknown> | undefined;
      if (code === "plugin_error" && typeof details?.provider_code === "string" && details.provider_code.startsWith("neutts_") && typeof details.message === "string") {
        throw new ApiError(response.status, details.message, details.provider_code);
      }
      const reason = typeof error?.message === "string" ? error.message : `HTTP ${response.status}`;
      throw new ApiError(response.status, reason, code);
    }
    if (payload === undefined) throw new ApiError(response.status, "服务器未返回雁字 JSON 数据。");
    return payload as T;
  }
}

export function errorMessage(error: unknown) {
  if (error instanceof ApiError && error.code === "lazycat_identity_unavailable") return "此服务器未接入懒猫设备服务。";
  if (error instanceof ApiError && error.code === "lazycat_identity_required") return "请通过懒猫微服登录后刷新设备。";
  if (error instanceof ApiError && error.code === "invalid_totp") return "验证码无效或已使用，请输入新代码。";
  if (error instanceof ApiError && error.code === "invalid_password") return "当前密码不正确。";
  if (error instanceof ApiError && error.code === "totp_setup_expired") return "设置已过期，请输入当前密码重新开始。";
  if (error instanceof ApiError && error.code === "totp_already_enabled") return "双重验证已启用。";
  if (error instanceof ApiError && error.code === "totp_not_enabled") return "双重验证已停用。";
  if (error instanceof ApiError && error.code === "template_not_found") return "找不到所选模板，请刷新后重选。";
  if (error instanceof ApiError && error.code === "invalid_template") return "检查模板名称、内容长度和变量写法。";
  if (error instanceof ApiError && error.code === "invalid_template_variables") return "模板变量已变化，请刷新后重新填写。";
  if (error instanceof ApiError && error.code === "invalid_rendered_notification") return "填写变量以生成有效的标题或正文，或缩短内容。";
  return error instanceof Error ? error.message : "请求未完成。";
}
