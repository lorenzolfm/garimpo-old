import {
  finishPasskeySignIn,
  isPlainObject,
  parsePasskeyAssertion,
  safeRedirectTarget,
  setSessionCookie,
} from "$lib/server/auth";
import { describeGrpcError, grpcStatusToHttp } from "$lib/server/grpc";
import { json } from "@sveltejs/kit";
import type { RequestHandler } from "./$types";

export const POST: RequestHandler = async ({ request, cookies, url }) => {
  let body: unknown;
  try {
    body = await request.json();
  } catch {
    return json({ error: "Invalid request payload." }, { status: 400 });
  }

  if (!isPlainObject(body)) {
    return json({ error: "Invalid request payload." }, { status: 400 });
  }

  const parsedAssertion = parsePasskeyAssertion(body.assertion);
  if (!parsedAssertion.ok) {
    return json({ error: parsedAssertion.error }, { status: 400 });
  }

  const next = typeof body.next === "string" ? body.next : undefined;

  try {
    const response = await finishPasskeySignIn(parsedAssertion.assertion);
    setSessionCookie(cookies, response.sessionToken, url, request);
    const redirectTo = response.passwordMustChange
      ? "/admin/password"
      : safeRedirectTarget(next, "/admin");
    return json({ redirectTo });
  } catch (caught) {
    const info = describeGrpcError(caught);
    return json({ error: info.message }, { status: grpcStatusToHttp(info.code) });
  }
};
