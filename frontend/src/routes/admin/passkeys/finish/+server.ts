import {
  base64UrlToBytes,
  buildPasskeyStepUpProof,
  buildPasswordStepUpProof,
  finishAddPasskey,
  type SecondFactorInput,
} from "$lib/server/auth";
import { describeGrpcError, grpcStatusToHttp } from "$lib/server/grpc";
import { json } from "@sveltejs/kit";
import type { RequestHandler } from "./$types";

interface FinishAddBody {
  name?: string;
  registration?: {
    challenge?: string;
    clientDataJson?: string;
    attestationObject?: string;
  };
  stepUp?:
    | {
        kind: "password";
        password?: string;
        secondFactorKind?: "none" | "totp" | "recovery";
        secondFactorCode?: string;
      }
    | {
        kind: "passkey";
        assertion?: {
          challenge?: string;
          credentialId?: string;
          clientDataJson?: string;
          authenticatorData?: string;
          signature?: string;
          userHandle?: string;
        };
      };
}

function parseStepUp(stepUp: FinishAddBody["stepUp"]) {
  if (!stepUp) {
    return { error: "Step-up verification is required." as const };
  }
  if (stepUp.kind === "password") {
    if (!stepUp.password) {
      return { error: "Current password is required." as const };
    }
    const kind = stepUp.secondFactorKind ?? "none";
    const code = (stepUp.secondFactorCode ?? "").trim();
    let secondFactor: SecondFactorInput = { kind: "none" };
    if (kind === "totp") {
      if (!code) {
        return { error: "Enter a 6-digit TOTP code, or select None." as const };
      }
      secondFactor = { kind: "totp", code };
    } else if (kind === "recovery") {
      if (!code) {
        return { error: "Enter a recovery code, or select None." as const };
      }
      secondFactor = { kind: "recovery", code };
    }
    return { proof: buildPasswordStepUpProof(stepUp.password, secondFactor) };
  }

  const assertion = stepUp.assertion;
  if (
    !assertion?.challenge ||
    !assertion.credentialId ||
    !assertion.clientDataJson ||
    !assertion.authenticatorData ||
    !assertion.signature
  ) {
    return { error: "Incomplete passkey verification." as const };
  }
  return {
    proof: buildPasskeyStepUpProof({
      challenge: base64UrlToBytes(assertion.challenge),
      credentialId: base64UrlToBytes(assertion.credentialId),
      clientDataJson: base64UrlToBytes(assertion.clientDataJson),
      authenticatorData: base64UrlToBytes(assertion.authenticatorData),
      signature: base64UrlToBytes(assertion.signature),
      userHandle: assertion.userHandle ? base64UrlToBytes(assertion.userHandle) : undefined,
    }),
  };
}

export const POST: RequestHandler = async ({ request, locals }) => {
  if (!locals.admin || !locals.sessionToken || locals.admin.mustChangePassword) {
    return json({ error: "Authentication required." }, { status: 401 });
  }

  let body: FinishAddBody;
  try {
    body = (await request.json()) as FinishAddBody;
  } catch {
    return json({ error: "Invalid request payload." }, { status: 400 });
  }

  const name = (body.name ?? "").trim();
  const reg = body.registration;
  if (!name) {
    return json({ error: "Passkey name is required." }, { status: 400 });
  }
  if (!reg?.challenge || !reg.clientDataJson || !reg.attestationObject) {
    return json({ error: "Incomplete passkey registration data." }, { status: 400 });
  }

  const parsedProof = parseStepUp(body.stepUp);
  if ("error" in parsedProof) {
    return json({ error: parsedProof.error }, { status: 400 });
  }

  try {
    await finishAddPasskey(locals.sessionToken, {
      name,
      challenge: base64UrlToBytes(reg.challenge),
      clientDataJson: base64UrlToBytes(reg.clientDataJson),
      attestationObject: base64UrlToBytes(reg.attestationObject),
      proof: parsedProof.proof,
    });
    return json({ ok: true });
  } catch (caught) {
    const info = describeGrpcError(caught);
    return json({ error: info.message }, { status: grpcStatusToHttp(info.code) });
  }
};
