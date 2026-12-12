import { beginAddPasskey, bytesToBase64Url } from "$lib/server/auth";
import { describeGrpcError, grpcStatusToHttp } from "$lib/server/grpc";
import { json } from "@sveltejs/kit";
import type { RequestHandler } from "./$types";

export const POST: RequestHandler = async ({ locals }) => {
  if (!locals.admin || !locals.sessionToken || locals.admin.mustChangePassword) {
    return json({ error: "Authentication required." }, { status: 401 });
  }

  try {
    const response = await beginAddPasskey(locals.sessionToken);
    return json({
      challenge: bytesToBase64Url(response.challenge),
      relyingPartyId: response.relyingPartyId,
      userHandle: bytesToBase64Url(response.userHandle),
      userName: response.userName,
      excludedCredentialIds: response.excludedCredentialIds.map(bytesToBase64Url),
      algorithms: response.algorithms,
      timeoutMilliseconds: response.timeoutMilliseconds,
      residentKeyRequired: response.residentKeyRequired,
    });
  } catch (caught) {
    const info = describeGrpcError(caught);
    return json({ error: info.message }, { status: grpcStatusToHttp(info.code) });
  }
};
