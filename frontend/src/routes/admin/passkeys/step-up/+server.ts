import { beginPasskeyStepUp, bytesToBase64Url } from "$lib/server/auth";
import { describeGrpcError, grpcStatusToHttp } from "$lib/server/grpc";
import { json } from "@sveltejs/kit";
import type { RequestHandler } from "./$types";

export const POST: RequestHandler = async ({ locals }) => {
  if (!locals.admin || !locals.sessionToken || locals.admin.mustChangePassword) {
    return json({ error: "Authentication required." }, { status: 401 });
  }

  try {
    const response = await beginPasskeyStepUp(locals.sessionToken);
    return json({
      challenge: bytesToBase64Url(response.challenge),
      relyingPartyId: response.relyingPartyId,
      allowedCredentialIds: response.allowedCredentialIds.map(bytesToBase64Url),
      timeoutMilliseconds: response.timeoutMilliseconds,
    });
  } catch (caught) {
    const info = describeGrpcError(caught);
    return json({ error: info.message }, { status: grpcStatusToHttp(info.code) });
  }
};
