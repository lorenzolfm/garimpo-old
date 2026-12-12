import {
  base64UrlToBytes,
  finishPasskeySignIn,
  safeRedirectTarget,
  setSessionCookie,
} from "$lib/server/auth";
import { describeGrpcError, grpcStatusToHttp } from "$lib/server/grpc";
import { json } from "@sveltejs/kit";
import type { RequestHandler } from "./$types";

interface PasskeyFinishBody {
  next?: string;
  assertion?: {
    challenge?: string;
    credentialId?: string;
    clientDataJson?: string;
    authenticatorData?: string;
    signature?: string;
    userHandle?: string;
  };
}

export const POST: RequestHandler = async ({ request, cookies, url }) => {
  let body: PasskeyFinishBody;
  try {
    body = (await request.json()) as PasskeyFinishBody;
  } catch {
    return json({ error: "Invalid request payload." }, { status: 400 });
  }

  const assertion = body.assertion;
  if (
    !assertion?.challenge ||
    !assertion.credentialId ||
    !assertion.clientDataJson ||
    !assertion.authenticatorData ||
    !assertion.signature
  ) {
    return json({ error: "Incomplete passkey assertion." }, { status: 400 });
  }

  try {
    const response = await finishPasskeySignIn({
      challenge: base64UrlToBytes(assertion.challenge),
      credentialId: base64UrlToBytes(assertion.credentialId),
      clientDataJson: base64UrlToBytes(assertion.clientDataJson),
      authenticatorData: base64UrlToBytes(assertion.authenticatorData),
      signature: base64UrlToBytes(assertion.signature),
      userHandle: assertion.userHandle ? base64UrlToBytes(assertion.userHandle) : undefined,
    });
    setSessionCookie(cookies, response.sessionToken, url, request);
    const redirectTo = response.passwordMustChange
      ? "/admin/password"
      : safeRedirectTarget(body.next, "/admin");
    return json({ redirectTo });
  } catch (caught) {
    const info = describeGrpcError(caught);
    return json({ error: info.message }, { status: grpcStatusToHttp(info.code) });
  }
};
