import { env } from "$env/dynamic/private";
import { AdminServiceClient } from "$lib/proto/garimpo/admin/v1/admin.grpc-client";
import { GarimpoServiceClient } from "$lib/proto/garimpo/v1/garimpo.grpc-client";
import {
  type CallOptions,
  type ClientUnaryCall,
  Metadata,
  type ServiceError,
  credentials,
} from "@grpc/grpc-js";

const CHANNEL_OPTIONS = {
  "grpc.keepalive_time_ms": 60_000,
  "grpc.keepalive_timeout_ms": 20_000,
  "grpc.keepalive_permit_without_calls": 1,
};

let garimpoClient: GarimpoServiceClient | undefined;
let adminClient: AdminServiceClient | undefined;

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
