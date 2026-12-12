import type {
  BeginAddPasskeyResponse,
  BeginPasskeySignInResponse,
  BeginPasskeyStepUpResponse,
  ChangePasswordRequest,
  Cron,
  FinishAddPasskeyRequest,
  FinishPasskeySignInResponse,
  PasskeyAssertion,
  PasswordProof,
  Permission,
  SignInRequest,
  SignInResponse,
  StepUpProof,
} from "$lib/proto/garimpo/admin/v1/admin";
import type { Duration } from "$lib/proto/google/protobuf/duration";
import type { Timestamp } from "$lib/proto/google/protobuf/timestamp";
import { admin, authMetadata, describeGrpcError, unary } from "$lib/server/grpc";
import type { Cookies } from "@sveltejs/kit";

export const SESSION_COOKIE = "garimpo_session";
export const SESSION_MAX_AGE_SECONDS = 60 * 60 * 8;
export const ADMIN_TIMEOUT_MS = 30_000;
export const MUST_CHANGE_PASSWORD_MESSAGE =
  "the password is the one the admin was made with: change it first";
export const TOTP_ON_MESSAGE = "TOTP is on: remove it to enrol again";
export const TOTP_OFF_MESSAGE = "TOTP is off";
export const SET_CRON_ENABLED_METHOD = "/garimpo.admin.v1.AdminService/SetCronEnabled";
export const LIST_CRONS_METHOD = "/garimpo.admin.v1.AdminService/ListCrons";
export const LIST_PERMISSIONS_METHOD = "/garimpo.admin.v1.AdminService/ListPermissions";

const PERMISSIONS_MAX_PAGES = 20;

export type SecondFactorInput =
  { kind: "none" } | { kind: "totp"; code: string } | { kind: "recovery"; code: string };

export type WhoAmIResult =
  | { status: "authenticated"; publicId: string }
  | { status: "must_change_password" }
  | { status: "unauthenticated" };

export interface PasskeySummary {
  name: string;
  credentialId: string;
  addedAt: string | null;
}

export interface PermissionSummary {
  method: string;
  grantedAt: string | null;
  granter:
    | { kind: "at_creation" }
    | { kind: "admin"; by: string; expiresAt: string | null }
    | { kind: "unknown" };
  revocation: { at: string | null; by: string } | null;
  active: boolean;
}

export interface CronSummary {
  key: string;
  intervalSeconds: number | null;
  timeoutSeconds: number | null;
  enabled: boolean;
  neverChanged: boolean;
  changedAt: string | null;
  changedBy: string | null;
}

export interface TotpEnrollment {
  otpauthUri: string;
  secret: string | null;
  issuer: string | null;
  account: string | null;
}

export function isPlainLocalhostHttp(url: URL, request: Request): boolean {
  const forwardedProto = request.headers.get("x-forwarded-proto")?.split(",")[0]?.trim();
  if (forwardedProto === "https" || url.protocol === "https:") {
    return false;
  }
  const host = url.hostname.toLowerCase();
  return host === "localhost" || host === "127.0.0.1" || host === "::1" || host === "[::1]";
}

export function getSessionToken(cookies: Cookies): string | null {
  const value = cookies.get(SESSION_COOKIE);
  return value && value.length > 0 ? value : null;
}

export function setSessionCookie(
  cookies: Cookies,
  token: string,
  url: URL,
  request: Request,
): void {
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

export function safeRedirectTarget(next: string | null | undefined, fallback = "/admin"): string {
  if (!next) {
    return fallback;
  }
  const trimmed = next.trim();
  if (!trimmed.startsWith("/") || trimmed.startsWith("//") || trimmed.startsWith("/\\")) {
    return fallback;
  }
  if (trimmed === "/login" || trimmed.startsWith("/login/") || trimmed.startsWith("/logout")) {
    return fallback;
  }
  return trimmed;
}

export function parseSecondFactor(formData: FormData): SecondFactorInput {
  const kindRaw = String(formData.get("secondFactorKind") ?? "none").trim();
  const codeRaw = String(formData.get("secondFactorCode") ?? "").trim();
  if (kindRaw === "totp") {
    return { kind: "totp", code: codeRaw };
  }
  if (kindRaw === "recovery") {
    return { kind: "recovery", code: codeRaw };
  }
  return { kind: "none" };
}

function toSignInSecondFactor(input: SecondFactorInput): SignInRequest["secondFactor"] {
  switch (input.kind) {
    case "totp":
      return { oneofKind: "totpCode", totpCode: input.code };
    case "recovery":
      return { oneofKind: "recoveryCode", recoveryCode: input.code };
    case "none":
      return { oneofKind: "none", none: {} };
  }
}

function toChangePasswordSecondFactor(
  input: SecondFactorInput,
): ChangePasswordRequest["secondFactor"] {
  switch (input.kind) {
    case "totp":
      return { oneofKind: "totpCode", totpCode: input.code };
    case "recovery":
      return { oneofKind: "recoveryCode", recoveryCode: input.code };
    case "none":
      return { oneofKind: "none", none: {} };
  }
}

function toPasswordProofSecondFactor(input: SecondFactorInput): PasswordProof["secondFactor"] {
  switch (input.kind) {
    case "totp":
      return { oneofKind: "totpCode", totpCode: input.code };
    case "recovery":
      return { oneofKind: "recoveryCode", recoveryCode: input.code };
    case "none":
      return { oneofKind: "none", none: {} };
  }
}

export function buildPasswordStepUpProof(
  password: string,
  secondFactor: SecondFactorInput,
): StepUpProof {
  return {
    by: {
      oneofKind: "password",
      password: {
        password,
        secondFactor: toPasswordProofSecondFactor(secondFactor),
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
  return new Date(ms).toISOString();
}

export function durationToSeconds(duration?: Duration): number | null {
  if (!duration) {
    return null;
  }
  return duration.seconds + duration.nanos / 1_000_000_000;
}

export function bytesToBase64Url(bytes: Uint8Array): string {
  return Buffer.from(bytes).toString("base64url");
}

export function base64UrlToBytes(encoded: string): Uint8Array {
  return new Uint8Array(Buffer.from(encoded, "base64url"));
}

export function parseOtpauthUri(uri: string): TotpEnrollment {
  try {
    const parsed = new URL(uri);
    const secret = parsed.searchParams.get("secret");
    const issuer = parsed.searchParams.get("issuer");
    const rawLabel = decodeURIComponent(parsed.pathname.replace(/^\/+/, ""));
    const colon = rawLabel.indexOf(":");
    const account = colon >= 0 ? rawLabel.slice(colon + 1) : rawLabel || null;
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
  return unary(
    client,
    client.signIn,
    {
      email,
      password,
      secondFactor: toSignInSecondFactor(secondFactor),
    },
    { timeoutMs: ADMIN_TIMEOUT_MS },
  );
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
      secondFactor: toChangePasswordSecondFactor(secondFactor),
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
  return unary(client, client.finishPasskeySignIn, { assertion }, { timeoutMs: ADMIN_TIMEOUT_MS });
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
  const revocation = permission.revocation
    ? {
        at: timestampToIso(permission.revocation.at),
        by: permission.revocation.by,
      }
    : null;
  return {
    method: permission.method,
    grantedAt: timestampToIso(permission.grantedAt),
    granter,
    revocation,
    active: revocation === null && !expired,
  };
}

export async function listPermissions(
  token: string,
  publicId: string,
): Promise<PermissionSummary[]> {
  const client = admin();
  const metadata = authMetadata(token);
  const nowMs = Date.now();
  const collected: PermissionSummary[] = [];
  let after: number | undefined;
  for (let page = 0; page < PERMISSIONS_MAX_PAGES; page++) {
    const response = await unary(
      client,
      client.listPermissions,
      { publicId, after },
      { metadata, timeoutMs: ADMIN_TIMEOUT_MS },
    );
    for (const permission of response.permissions) {
      collected.push(summarizePermission(permission, nowMs));
    }
    if (response.nextAfter === undefined) {
      break;
    }
    after = response.nextAfter;
  }
  return collected;
}

function summarizeCron(cron: Cron): CronSummary {
  if (cron.switch.oneofKind === "changed") {
    const changed = cron.switch.changed;
    return {
      key: cron.key,
      intervalSeconds: durationToSeconds(cron.interval),
      timeoutSeconds: durationToSeconds(cron.timeout),
      enabled: changed.enabled,
      neverChanged: false,
      changedAt: timestampToIso(changed.at),
      changedBy: changed.by,
    };
  }
  return {
    key: cron.key,
    intervalSeconds: durationToSeconds(cron.interval),
    timeoutSeconds: durationToSeconds(cron.timeout),
    enabled: false,
    neverChanged: true,
    changedAt: null,
    changedBy: null,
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
