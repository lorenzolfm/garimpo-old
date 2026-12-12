import { env } from "$env/dynamic/private";
import { AdminServiceClient } from "$lib/proto/garimpo/admin/v1/admin.grpc-client";
import { GarimpoServiceClient } from "$lib/proto/garimpo/v1/garimpo.grpc-client";
import {
  type CallOptions,
  type ClientUnaryCall,
  Metadata,
  type ServiceError,
  credentials,
  status as grpcStatus,
} from "@grpc/grpc-js";

export { grpcStatus as GrpcStatus };

const CHANNEL_OPTIONS = {
  "grpc.keepalive_time_ms": 60_000,
  "grpc.keepalive_timeout_ms": 20_000,
  "grpc.keepalive_permit_without_calls": 1,
};

const HEADER_SAFE_TOKEN_PATTERN = /^[A-Za-z0-9_-]+$/;

const SAFE_UNAVAILABLE_MESSAGES = new Set([
  "the database is unavailable, try again",
  "every password check is in use: try again",
]);

const CLIENT_SAFE_STATUS_CODES = new Set<grpcStatus>([
  grpcStatus.INVALID_ARGUMENT,
  grpcStatus.UNAUTHENTICATED,
  grpcStatus.PERMISSION_DENIED,
  grpcStatus.NOT_FOUND,
  grpcStatus.ALREADY_EXISTS,
  grpcStatus.FAILED_PRECONDITION,
  grpcStatus.ABORTED,
  grpcStatus.RESOURCE_EXHAUSTED,
]);

let garimpoClient: GarimpoServiceClient | undefined;
let adminClient: AdminServiceClient | undefined;

export function invariant(condition: unknown, message: string): asserts condition {
  if (!condition) {
    throw new Error(`Invariant violation: ${message}`);
  }
}

export function garimpo(): GarimpoServiceClient {
  if (!garimpoClient) {
    garimpoClient = new GarimpoServiceClient(
      env.GARIMPO_GRPC_URL || "127.0.0.1:50051",
      credentials.createInsecure(),
      CHANNEL_OPTIONS,
    );
  }
  return garimpoClient;
}

export function admin(): AdminServiceClient {
  if (!adminClient) {
    adminClient = new AdminServiceClient(
      env.GARIMPO_ADMIN_GRPC_URL || "127.0.0.1:50052",
      credentials.createInsecure(),
      CHANNEL_OPTIONS,
    );
  }
  return adminClient;
}

export function authMetadata(token: string): Metadata {
  invariant(
    token.length > 0 && HEADER_SAFE_TOKEN_PATTERN.test(token),
    "session token must be non-empty header-safe base64url",
  );
  const metadata = new Metadata();
  metadata.set("authorization", `Bearer ${token}`);
  return metadata;
}

export function isServiceError(error: unknown): error is ServiceError {
  return (
    error instanceof Error && "code" in error && typeof (error as ServiceError).code === "number"
  );
}

export interface GrpcErrorInfo {
  code: grpcStatus;
  message: string;
  isUnauthenticated: boolean;
  isPermissionDenied: boolean;
  isUnavailable: boolean;
  isFailedPrecondition: boolean;
  isInvalidArgument: boolean;
  isAlreadyExists: boolean;
  isNotFound: boolean;
}

function sanitizeGrpcMessage(code: grpcStatus, rawMessage: string): string {
  if (CLIENT_SAFE_STATUS_CODES.has(code) && rawMessage.length > 0) {
    return rawMessage;
  }
  if (code === grpcStatus.UNAVAILABLE) {
    if (SAFE_UNAVAILABLE_MESSAGES.has(rawMessage)) {
      return rawMessage;
    }
    return "Admin service is temporarily unavailable. Please try again.";
  }
  if (code === grpcStatus.DEADLINE_EXCEEDED) {
    return "Admin service request timed out. Please try again.";
  }
  return "An unexpected error occurred. Please try again.";
}

export function describeGrpcError(error: unknown): GrpcErrorInfo {
  if (isServiceError(error)) {
    const code = error.code;
    const rawMessage = error.details || error.message || "";
    const message = sanitizeGrpcMessage(code, rawMessage);
    if (!CLIENT_SAFE_STATUS_CODES.has(code) && !SAFE_UNAVAILABLE_MESSAGES.has(rawMessage)) {
      console.error(`gRPC error [${grpcStatus[code] ?? code}]: ${rawMessage}`);
    }
    return {
      code,
      message,
      isUnauthenticated: code === grpcStatus.UNAUTHENTICATED,
      isPermissionDenied: code === grpcStatus.PERMISSION_DENIED,
      isUnavailable: code === grpcStatus.UNAVAILABLE || code === grpcStatus.DEADLINE_EXCEEDED,
      isFailedPrecondition: code === grpcStatus.FAILED_PRECONDITION,
      isInvalidArgument: code === grpcStatus.INVALID_ARGUMENT,
      isAlreadyExists: code === grpcStatus.ALREADY_EXISTS,
      isNotFound: code === grpcStatus.NOT_FOUND,
    };
  }
  console.error("Unexpected non-gRPC error:", error);
  return {
    code: grpcStatus.UNKNOWN,
    message: "An unexpected error occurred. Please try again.",
    isUnauthenticated: false,
    isPermissionDenied: false,
    isUnavailable: false,
    isFailedPrecondition: false,
    isInvalidArgument: false,
    isAlreadyExists: false,
    isNotFound: false,
  };
}

export function grpcStatusToHttp(code: grpcStatus): number {
  switch (code) {
    case grpcStatus.INVALID_ARGUMENT:
      return 400;
    case grpcStatus.UNAUTHENTICATED:
      return 401;
    case grpcStatus.PERMISSION_DENIED:
      return 403;
    case grpcStatus.NOT_FOUND:
      return 404;
    case grpcStatus.ALREADY_EXISTS:
    case grpcStatus.ABORTED:
      return 409;
    case grpcStatus.FAILED_PRECONDITION:
      return 412;
    case grpcStatus.RESOURCE_EXHAUSTED:
      return 429;
    case grpcStatus.UNAVAILABLE:
    case grpcStatus.DEADLINE_EXCEEDED:
      return 503;
    default:
      return 500;
  }
}

type UnaryMethod<Req, Res> = (
  req: Req,
  metadata: Metadata,
  options: CallOptions,
  callback: (err: ServiceError | null, res?: Res) => void,
) => ClientUnaryCall;

export function unary<Client, Req, Res>(
  client: Client,
  method: UnaryMethod<Req, Res>,
  request: Req,
  options: { metadata?: Metadata; timeoutMs?: number } = {},
): Promise<Res> {
  const metadata = options.metadata ?? new Metadata();
  const timeoutMs = options.timeoutMs ?? 5_000;
  invariant(
    Number.isFinite(timeoutMs) && timeoutMs > 0,
    "gRPC timeoutMs must be a positive finite number",
  );
  const callOptions: CallOptions = { deadline: Date.now() + timeoutMs };
  return new Promise((resolve, reject) => {
    method.call(client, request, metadata, callOptions, (err, res) => {
      if (err) {
        reject(err);
      } else if (res === undefined) {
        reject(new Error("gRPC call returned no response"));
      } else {
        resolve(res);
      }
    });
  });
}

export async function ping(): Promise<string> {
  const client = garimpo();
  const response = await unary(client, client.ping, {});
  return response.message;
}
