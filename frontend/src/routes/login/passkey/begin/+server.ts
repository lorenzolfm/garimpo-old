import { beginPasskeySignIn, bytesToBase64Url } from "$lib/server/auth";
import { describeGrpcError, grpcStatusToHttp } from "$lib/server/grpc";
import { json } from "@sveltejs/kit";
import type { RequestHandler } from "./$types";

export const POST: RequestHandler = async () => {
  try {
    const response = await beginPasskeySignIn();
    return json({
      challenge: bytesToBase64Url(response.challenge),
      relyingPartyId: response.relyingPartyId,
      timeoutMilliseconds: response.timeoutMilliseconds,
    });
  } catch (caught) {
    const info = describeGrpcError(caught);
    return json({ error: info.message }, { status: grpcStatusToHttp(info.code) });
  }
};
