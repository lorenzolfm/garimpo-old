import type {
  BeginAddPasskeyResponse,
  BeginPasskeySignInResponse,
  BeginPasskeyStepUpResponse,
  Cron,
  FinishAddPasskeyRequest,
  FinishPasskeySignInResponse,
  PasskeyAssertion,
  PasswordProof,
  Permission,
  SignInResponse,
  StepUpProof,
} from "$lib/proto/garimpo/admin/v1/admin";
import type { Duration } from "$lib/proto/google/protobuf/duration";
import type { Timestamp } from "$lib/proto/google/protobuf/timestamp";
import { admin, authMetadata, describeGrpcError, invariant, unary } from "$lib/server/grpc";
import { redirect, type Cookies } from "@sveltejs/kit";

export const SESSION_COOKIE = "garimpo_session";
export const SESSION_MAX_AGE_SECONDS = 60 * 60 * 8;
export const ADMIN_TIMEOUT_MS = 30_000;
export const MUST_CHANGE_PASSWORD_MESSAGE =
  "the password is the one the admin was made with: change it first";
export const TOTP_ON_MESSAGE = "TOTP is on: remove it to enrol again";
export const SET_CRON_ENABLED_METHOD = "/garimpo.admin.v1.AdminService/SetCronEnabled";
export const LIST_CRONS_METHOD = "/garimpo.admin.v1.AdminService/ListCrons";
export const LIST_PERMISSIONS_METHOD = "/garimpo.admin.v1.AdminService/ListPermissions";

export const MIN_PASSWORD_LENGTH = 15;
export const MAX_PASSWORD_BYTES = 1024;
export const PASSKEY_NAME_MAX_CHARS = 64;

export const CHALLENGE_BYTES = 32;
export const CREDENTIAL_ID_BYTES_MAX = 1023;
export const CLIENT_DATA_BYTES_MAX = 2048;
export const AUTHENTICATOR_DATA_BYTES_MAX = 2048;
export const ATTESTATION_OBJECT_BYTES_MAX = 2048;
export const SIGNATURE_BYTES_MAX = 72;
export const USER_HANDLE_BYTES_MAX = 64;

const SESSION_TOKEN_PATTERN = /^[A-Za-z0-9_-]{1,256}$/;
const BASE64URL_PATTERN = /^[A-Za-z0-9_-]+$/;
const CONTROL_CHAR_PATTERN = /[\u0000-\u001f\u007f]/;
const REDIRECT_BASE_ORIGIN = "https://garimpo.invalid";
const PERMISSIONS_MAX_PAGES = 20;
const PERMISSIONS_PAGE_MAX = 100;

export type SecondFactorKind = "none" | "totp" | "recovery";

export type SecondFactorInput =
  { kind: "none" } | { kind: "totp"; code: string } | { kind: "recovery"; code: string };

export type SecondFactorParseResult =
  { ok: true; value: SecondFactorInput } | { ok: false; error: string; kind: SecondFactorKind };

export type SessionCookieState =
  { state: "absent" } | { state: "valid"; token: string } | { state: "malformed" };

export type WhoAmIResult =
  | { status: "authenticated"; publicId: string }
  | { status: "must_change_password" }
  | { status: "unauthenticated" };

export interface PasskeySummary {
  name: string;
  credentialId: string;
  addedAt: string | null;
}

export type PermissionStatus =
  { kind: "active" } | { kind: "revoked"; at: string | null; by: string } | { kind: "expired" };

export interface PermissionSummary {
  method: string;
  grantedAt: string | null;
  granter:
    | { kind: "at_creation" }
    | { kind: "admin"; by: string; expiresAt: string | null }
    | { kind: "unknown" };
  status: PermissionStatus;
}

export interface PermissionListResult {
  items: PermissionSummary[];
  truncated: boolean;
}

export type CronSwitchState =
  { kind: "never_changed" } | { kind: "changed"; enabled: boolean; at: string | null; by: string };

export interface CronSummary {
  key: string;
  intervalSeconds: number | null;
  timeoutSeconds: number | null;
  state: CronSwitchState;
}

export interface TotpEnrollment {
  otpauthUri: string;
  secret: string | null;
  issuer: string | null;
  account: string | null;
}

function assertNever(value: never): never {
  throw new Error(`Unexpected variant: ${String(value)}`);
}

export function isPlainObject(value: unknown): value is Record<string, unknown> {
  return typeof value === "object" && value !== null && !Array.isArray(value);
}

export function readFormString(formData: FormData, key: string): string {
  const entry = formData.get(key);
  return typeof entry === "string" ? entry : "";
}

export function requireAnySession(locals: App.Locals): App.AdminSession {
  if (!locals.session) {
    redirect(303, "/login");
  }
  return locals.session;
}

export function requireAuthenticatedSession(
  locals: App.Locals,
): Extract<App.AdminSession, { status: "authenticated" }> {
  const session = requireAnySession(locals);
  if (session.status === "must_change_password") {
    redirect(303, "/admin/password");
  }
  return session;
}

export function isPlainLocalhostHttp(url: URL, request: Request): boolean {
  const forwardedProto = request.headers
    .get("x-forwarded-proto")
    ?.split(",")[0]
    ?.trim()
    .toLowerCase();
  if (forwardedProto === "https" || url.protocol === "https:") {
    return false;
  }
  const host = url.hostname.toLowerCase();
  return host === "localhost" || host === "127.0.0.1" || host === "::1" || host === "[::1]";
}

export function readSessionCookie(cookies: Cookies): SessionCookieState {
  const value = cookies.get(SESSION_COOKIE);
  if (value === undefined || value.length === 0) {
    return { state: "absent" };
  }
  if (!SESSION_TOKEN_PATTERN.test(value)) {
    return { state: "malformed" };
  }
  return { state: "valid", token: value };
}

export function getSessionToken(cookies: Cookies): string | null {
  const cookie = readSessionCookie(cookies);
  return cookie.state === "valid" ? cookie.token : null;
}

export function setSessionCookie(
  cookies: Cookies,
  token: string,
  url: URL,
  request: Request,
): void {
  invariant(
    SESSION_TOKEN_PATTERN.test(token),
    "session token set in cookie must match base64url token format",
  );
  cookies.set(SESSION_COOKIE, token, {
    httpOnly: true,
    sameSite: "lax",
    path: "/",
    secure: !isPlainLocalhostHttp(url, request),
    maxAge: SESSION_MAX_AGE_SECONDS,
  });
}

export function clearSessionCookie(cookies: Cookies, url: URL, request: Request): void {
  cookies.delete(SESSION_COOKIE, {
    httpOnly: true,
    sameSite: "lax",
    path: "/",
    secure: !isPlainLocalhostHttp(url, request),
  });
}

export function safeRedirectTarget(next: unknown, fallback = "/admin"): string {
  invariant(
    fallback.startsWith("/") && !fallback.startsWith("//"),
    "redirect fallback must be a relative path",
  );
  if (typeof next !== "string" || next.length === 0) {
    return fallback;
  }
  if (CONTROL_CHAR_PATTERN.test(next) || next.includes("\\")) {
    return fallback;
  }
  const trimmed = next.trim();
  if (!trimmed.startsWith("/") || trimmed.startsWith("//")) {
    return fallback;
  }
  let parsed: URL;
  try {
    parsed = new URL(trimmed, REDIRECT_BASE_ORIGIN);
  } catch {
    return fallback;
  }
  if (parsed.origin !== REDIRECT_BASE_ORIGIN) {
    return fallback;
  }
  if (
    parsed.pathname === "/login" ||
    parsed.pathname.startsWith("/login/") ||
    parsed.pathname === "/logout" ||
    parsed.pathname.startsWith("/logout/")
  ) {
    return fallback;
  }
  return `${parsed.pathname}${parsed.search}${parsed.hash}`;
}

export function parseSecondFactorFields(
  kindRaw: unknown,
  codeRaw: unknown,
  options: { allowNone: boolean },
): SecondFactorParseResult {
  const kind = typeof kindRaw === "string" ? kindRaw.trim() : "";
  const code = typeof codeRaw === "string" ? codeRaw.trim() : "";

  if (kind === "" || kind === "none") {
    if (!options.allowNone) {
      return {
        ok: false,
        error: "Select a TOTP code or recovery code to confirm.",
        kind: "totp",
      };
    }
    return { ok: true, value: { kind: "none" } };
  }

  if (kind === "totp") {
    if (!code) {
      const hint = options.allowNone ? ", or select None" : "";
      return { ok: false, error: `Enter a TOTP code${hint}.`, kind: "totp" };
    }
    return { ok: true, value: { kind: "totp", code } };
  }

  if (kind === "recovery") {
    if (!code) {
      const hint = options.allowNone ? ", or select None" : "";
      return { ok: false, error: `Enter a recovery code${hint}.`, kind: "recovery" };
    }
    return { ok: true, value: { kind: "recovery", code } };
  }

  return {
    ok: false,
    error: "Invalid second factor method.",
    kind: options.allowNone ? "none" : "totp",
  };
}

export function parseSecondFactor(
  formData: FormData,
  options: { allowNone: boolean } = { allowNone: true },
): SecondFactorParseResult {
  const kindEntry = formData.get("secondFactorKind");
  const codeEntry = formData.get("secondFactorCode");
  if (kindEntry !== null && typeof kindEntry !== "string") {
    return {
      ok: false,
      error: "Invalid second factor method.",
      kind: options.allowNone ? "none" : "totp",
    };
  }
  if (codeEntry !== null && typeof codeEntry !== "string") {
    return {
      ok: false,
      error: "Invalid second factor code.",
      kind: options.allowNone ? "none" : "totp",
    };
  }
  return parseSecondFactorFields(kindEntry ?? (options.allowNone ? "none" : ""), codeEntry ?? "", {
    allowNone: options.allowNone,
  });
}

function toProtoSecondFactor(input: SecondFactorInput): PasswordProof["secondFactor"] {
  switch (input.kind) {
    case "totp":
      invariant(input.code.length > 0, "totp second factor requires non-empty code");
      return { oneofKind: "totpCode", totpCode: input.code };
    case "recovery":
      invariant(input.code.length > 0, "recovery second factor requires non-empty code");
      return { oneofKind: "recoveryCode", recoveryCode: input.code };
    case "none":
      return { oneofKind: "none", none: {} };
    default:
      return assertNever(input);
  }
}

export function buildPasswordStepUpProof(
  password: string,
  secondFactor: SecondFactorInput,
): StepUpProof {
  invariant(password.length > 0, "password step-up proof requires non-empty password");
  return {
    by: {
      oneofKind: "password",
      password: {
        password,
        secondFactor: toProtoSecondFactor(secondFactor),
      },
    },
  };
}

export function buildPasskeyStepUpProof(assertion: PasskeyAssertion): StepUpProof {
  return {
    by: {
      oneofKind: "passkey",
      passkey: assertion,
    },
  };
}

export function timestampToIso(timestamp?: Timestamp): string | null {
  if (!timestamp) {
    return null;
  }
  const ms = timestamp.seconds * 1000 + Math.floor(timestamp.nanos / 1_000_000);
  if (!Number.isFinite(ms)) {
    return null;
  }
  const date = new Date(ms);
  if (Number.isNaN(date.getTime())) {
    return null;
  }
  return date.toISOString();
}

export function durationToSeconds(duration?: Duration): number | null {
  if (!duration) {
    return null;
  }
  const seconds = duration.seconds + duration.nanos / 1_000_000_000;
  if (!Number.isFinite(seconds) || seconds < 0) {
    return null;
  }
  return seconds;
}

export function bytesToBase64Url(bytes: Uint8Array): string {
  return Buffer.from(bytes).toString("base64url");
}

export function parseBase64UrlField(
  value: unknown,
  fieldName: string,
  maxBytes: number,
  exactBytes?: number,
): { ok: true; bytes: Uint8Array } | { ok: false; error: string } {
  invariant(maxBytes > 0, "maxBytes must be positive");
  if (typeof value !== "string" || value.length === 0) {
    return { ok: false, error: `Missing ${fieldName}.` };
  }
  const maxEncodedLen = Math.ceil((maxBytes * 4) / 3);
  if (value.length > maxEncodedLen || !BASE64URL_PATTERN.test(value)) {
    return { ok: false, error: `Invalid ${fieldName}.` };
  }
  const decoded = Buffer.from(value, "base64url");
  if (decoded.byteLength === 0 || decoded.byteLength > maxBytes) {
    return { ok: false, error: `Invalid ${fieldName} length.` };
  }
  if (exactBytes !== undefined && decoded.byteLength !== exactBytes) {
    return { ok: false, error: `Invalid ${fieldName} length.` };
  }
  return { ok: true, bytes: new Uint8Array(decoded) };
}

export function parsePasskeyAssertion(
  raw: unknown,
): { ok: true; assertion: PasskeyAssertion } | { ok: false; error: string } {
  if (!isPlainObject(raw)) {
    return { ok: false, error: "Incomplete passkey assertion." };
  }
  const challenge = parseBase64UrlField(
    raw.challenge,
    "challenge",
    CHALLENGE_BYTES,
    CHALLENGE_BYTES,
  );
  if (!challenge.ok) {
    return challenge;
  }
  const credentialId = parseBase64UrlField(
    raw.credentialId,
    "credentialId",
    CREDENTIAL_ID_BYTES_MAX,
  );
  if (!credentialId.ok) {
    return credentialId;
  }
  const clientDataJson = parseBase64UrlField(
    raw.clientDataJson,
    "clientDataJson",
    CLIENT_DATA_BYTES_MAX,
  );
  if (!clientDataJson.ok) {
    return clientDataJson;
  }
  const authenticatorData = parseBase64UrlField(
    raw.authenticatorData,
    "authenticatorData",
    AUTHENTICATOR_DATA_BYTES_MAX,
  );
  if (!authenticatorData.ok) {
    return authenticatorData;
  }
  const signature = parseBase64UrlField(raw.signature, "signature", SIGNATURE_BYTES_MAX);
  if (!signature.ok) {
    return signature;
  }

  let userHandle: Uint8Array | undefined;
  if (raw.userHandle !== undefined && raw.userHandle !== null && raw.userHandle !== "") {
    const parsedHandle = parseBase64UrlField(raw.userHandle, "userHandle", USER_HANDLE_BYTES_MAX);
    if (!parsedHandle.ok) {
      return parsedHandle;
    }
    userHandle = parsedHandle.bytes;
  }

  return {
    ok: true,
    assertion: {
      challenge: challenge.bytes,
      credentialId: credentialId.bytes,
      clientDataJson: clientDataJson.bytes,
      authenticatorData: authenticatorData.bytes,
      signature: signature.bytes,
      userHandle,
    },
  };
}

export function parseOtpauthUri(uri: string): TotpEnrollment {
  try {
    const parsed = new URL(uri);
    if (parsed.protocol !== "otpauth:" || parsed.host.toLowerCase() !== "totp") {
      return { otpauthUri: uri, secret: null, issuer: null, account: null };
    }
    const secret = parsed.searchParams.get("secret");
    const issuer = parsed.searchParams.get("issuer");
    let account: string | null = null;
    try {
      const rawLabel = decodeURIComponent(parsed.pathname.replace(/^\/+/, ""));
      const colon = rawLabel.indexOf(":");
      account = colon >= 0 ? rawLabel.slice(colon + 1) : rawLabel || null;
    } catch {
      account = null;
    }
    return {
      otpauthUri: uri,
      secret,
      issuer,
      account,
    };
  } catch {
    return {
      otpauthUri: uri,
      secret: null,
      issuer: null,
      account: null,
    };
  }
}

export async function whoAmI(token: string): Promise<WhoAmIResult> {
  const client = admin();
  try {
    const response = await unary(
      client,
      client.whoAmI,
      {},
      { metadata: authMetadata(token), timeoutMs: ADMIN_TIMEOUT_MS },
    );
    invariant(response.publicId.length > 0, "WhoAmI returned an empty public_id");
    return { status: "authenticated", publicId: response.publicId };
  } catch (error) {
    const info = describeGrpcError(error);
    if (info.isUnauthenticated) {
      return { status: "unauthenticated" };
    }
    if (info.isPermissionDenied && info.message === MUST_CHANGE_PASSWORD_MESSAGE) {
      return { status: "must_change_password" };
    }
    throw error;
  }
}

export async function signIn(
  email: string,
  password: string,
  secondFactor: SecondFactorInput,
): Promise<SignInResponse> {
  const client = admin();
  const response = await unary(
    client,
    client.signIn,
    {
      email,
      password,
      secondFactor: toProtoSecondFactor(secondFactor),
    },
    { timeoutMs: ADMIN_TIMEOUT_MS },
  );
  invariant(response.sessionToken.length > 0, "SignIn returned an empty session_token");
  return response;
}

export async function signOut(token: string): Promise<void> {
  const client = admin();
  await unary(
    client,
    client.signOut,
    {},
    { metadata: authMetadata(token), timeoutMs: ADMIN_TIMEOUT_MS },
  );
}

export async function changePassword(
  token: string,
  currentPassword: string,
  newPassword: string,
  secondFactor: SecondFactorInput,
): Promise<void> {
  const client = admin();
  await unary(
    client,
    client.changePassword,
    {
      currentPassword,
      newPassword,
      secondFactor: toProtoSecondFactor(secondFactor),
    },
    { metadata: authMetadata(token), timeoutMs: ADMIN_TIMEOUT_MS },
  );
}

export async function enrolTotp(token: string): Promise<TotpEnrollment> {
  const client = admin();
  const response = await unary(
    client,
    client.enrolTotp,
    {},
    { metadata: authMetadata(token), timeoutMs: ADMIN_TIMEOUT_MS },
  );
  invariant(response.otpauthUri.length > 0, "EnrolTotp returned an empty otpauth_uri");
  return parseOtpauthUri(response.otpauthUri);
}

export async function confirmTotp(
  token: string,
  password: string,
  totpCode: string,
): Promise<string[]> {
  const client = admin();
  const response = await unary(
    client,
    client.confirmTotp,
    { password, totpCode },
    { metadata: authMetadata(token), timeoutMs: ADMIN_TIMEOUT_MS },
  );
  return response.recoveryCodes;
}

export async function removeTotp(token: string, proof: StepUpProof): Promise<void> {
  const client = admin();
  await unary(
    client,
    client.removeTotp,
    { proof },
    { metadata: authMetadata(token), timeoutMs: ADMIN_TIMEOUT_MS },
  );
}

export async function listPasskeys(token: string): Promise<PasskeySummary[]> {
  const client = admin();
  const response = await unary(
    client,
    client.listPasskeys,
    {},
    { metadata: authMetadata(token), timeoutMs: ADMIN_TIMEOUT_MS },
  );
  return response.passkeys.map((passkey) => ({
    name: passkey.name,
    credentialId: bytesToBase64Url(passkey.credentialId),
    addedAt: timestampToIso(passkey.addedAt),
  }));
}

export async function beginAddPasskey(token: string): Promise<BeginAddPasskeyResponse> {
  const client = admin();
  return unary(
    client,
    client.beginAddPasskey,
    {},
    { metadata: authMetadata(token), timeoutMs: ADMIN_TIMEOUT_MS },
  );
}

export async function finishAddPasskey(
  token: string,
  request: FinishAddPasskeyRequest,
): Promise<void> {
  const client = admin();
  await unary(client, client.finishAddPasskey, request, {
    metadata: authMetadata(token),
    timeoutMs: ADMIN_TIMEOUT_MS,
  });
}

export async function removePasskey(
  token: string,
  credentialId: Uint8Array,
  proof: StepUpProof,
): Promise<void> {
  const client = admin();
  await unary(
    client,
    client.removePasskey,
    { credentialId, proof },
    { metadata: authMetadata(token), timeoutMs: ADMIN_TIMEOUT_MS },
  );
}

export async function beginPasskeySignIn(): Promise<BeginPasskeySignInResponse> {
  const client = admin();
  return unary(client, client.beginPasskeySignIn, {}, { timeoutMs: ADMIN_TIMEOUT_MS });
}

export async function finishPasskeySignIn(
  assertion: PasskeyAssertion,
): Promise<FinishPasskeySignInResponse> {
  const client = admin();
  const response = await unary(
    client,
    client.finishPasskeySignIn,
    { assertion },
    { timeoutMs: ADMIN_TIMEOUT_MS },
  );
  invariant(response.sessionToken.length > 0, "FinishPasskeySignIn returned an empty token");
  return response;
}

export async function beginPasskeyStepUp(token: string): Promise<BeginPasskeyStepUpResponse> {
  const client = admin();
  return unary(
    client,
    client.beginPasskeyStepUp,
    {},
    { metadata: authMetadata(token), timeoutMs: ADMIN_TIMEOUT_MS },
  );
}

function summarizePermission(permission: Permission, nowMs: number): PermissionSummary {
  let granter: PermissionSummary["granter"] = { kind: "unknown" };
  let expired = false;
  if (permission.granter.oneofKind === "atCreation") {
    granter = { kind: "at_creation" };
  } else if (permission.granter.oneofKind === "grantedBy") {
    const grantedBy = permission.granter.grantedBy;
    const expiresAt =
      grantedBy.expiry.oneofKind === "expiresAt"
        ? timestampToIso(grantedBy.expiry.expiresAt)
        : null;
    if (expiresAt && Date.parse(expiresAt) <= nowMs) {
      expired = true;
    }
    granter = { kind: "admin", by: grantedBy.by, expiresAt };
  }

  let status: PermissionStatus;
  if (permission.revocation) {
    status = {
      kind: "revoked",
      at: timestampToIso(permission.revocation.at),
      by: permission.revocation.by,
    };
  } else if (expired) {
    status = { kind: "expired" };
  } else {
    status = { kind: "active" };
  }

  return {
    method: permission.method,
    grantedAt: timestampToIso(permission.grantedAt),
    granter,
    status,
  };
}

export async function listPermissions(
  token: string,
  publicId: string,
): Promise<PermissionListResult> {
  invariant(publicId.length > 0, "listPermissions requires non-empty publicId");
  const client = admin();
  const metadata = authMetadata(token);
  const nowMs = Date.now();
  const collected: PermissionSummary[] = [];
  let after: number | undefined;
  let truncated = false;

  for (let page = 0; page < PERMISSIONS_MAX_PAGES; page++) {
    const response = await unary(
      client,
      client.listPermissions,
      { publicId, after },
      { metadata, timeoutMs: ADMIN_TIMEOUT_MS },
    );
    invariant(
      response.permissions.length <= PERMISSIONS_PAGE_MAX,
      "ListPermissions page exceeded backend page bound",
    );
    for (const permission of response.permissions) {
      collected.push(summarizePermission(permission, nowMs));
    }
    if (response.nextAfter === undefined) {
      break;
    }
    invariant(
      after === undefined || response.nextAfter > after,
      "ListPermissions cursor must strictly advance",
    );
    after = response.nextAfter;
    if (page === PERMISSIONS_MAX_PAGES - 1) {
      truncated = true;
    }
  }

  return { items: collected, truncated };
}

function summarizeCron(cron: Cron): CronSummary {
  const state: CronSwitchState =
    cron.switch.oneofKind === "changed"
      ? {
          kind: "changed",
          enabled: cron.switch.changed.enabled,
          at: timestampToIso(cron.switch.changed.at),
          by: cron.switch.changed.by,
        }
      : { kind: "never_changed" };

  return {
    key: cron.key,
    intervalSeconds: durationToSeconds(cron.interval),
    timeoutSeconds: durationToSeconds(cron.timeout),
    state,
  };
}

export async function listCrons(token: string): Promise<CronSummary[]> {
  const client = admin();
  const response = await unary(
    client,
    client.listCrons,
    {},
    { metadata: authMetadata(token), timeoutMs: ADMIN_TIMEOUT_MS },
  );
  return response.crons.map(summarizeCron);
}

export async function setCronEnabled(token: string, key: string, enabled: boolean): Promise<void> {
  invariant(key.length > 0, "setCronEnabled requires non-empty cron key");
  const client = admin();
  await unary(
    client,
    client.setCronEnabled,
    {
      key,
      switch: enabled ? { oneofKind: "on", on: {} } : { oneofKind: "off", off: {} },
    },
    { metadata: authMetadata(token), timeoutMs: ADMIN_TIMEOUT_MS },
  );
}
