import {
  CREDENTIAL_ID_BYTES_MAX,
  buildPasswordStepUpProof,
  listPasskeys,
  parseBase64UrlField,
  parseSecondFactor,
  readFormString,
  removePasskey,
  requireAuthenticatedSession,
} from "$lib/server/auth";
import { describeGrpcError, grpcStatusToHttp } from "$lib/server/grpc";
import { fail } from "@sveltejs/kit";
import type { Actions, PageServerLoad } from "./$types";

export const load: PageServerLoad = async ({ locals }) => {
  const { token } = requireAuthenticatedSession(locals);

  try {
    const passkeys = await listPasskeys(token);
    return {
      passkeys: { ok: true as const, items: passkeys },
    };
  } catch (caught) {
    const info = describeGrpcError(caught);
    return {
      passkeys: { ok: false as const, message: info.message },
    };
  }
};

export const actions: Actions = {
  remove: async ({ request, locals }) => {
    const { token } = requireAuthenticatedSession(locals);

    const formData = await request.formData();
    const credentialId = readFormString(formData, "credentialId").trim();
    const password = readFormString(formData, "password");
    const secondFactor = parseSecondFactor(formData, { allowNone: true });
    const kind = secondFactor.ok ? secondFactor.value.kind : secondFactor.kind;

    const parsedCredentialId = parseBase64UrlField(
      credentialId,
      "credentialId",
      CREDENTIAL_ID_BYTES_MAX,
    );
    if (!parsedCredentialId.ok) {
      return fail(400, {
        removeError: parsedCredentialId.error,
        removeCredentialId: credentialId,
        removeSecondFactorKind: kind,
      });
    }

    if (!password) {
      return fail(400, {
        removeError: "Password is required to remove a passkey.",
        removeCredentialId: credentialId,
        removeSecondFactorKind: kind,
      });
    }

    if (!secondFactor.ok) {
      return fail(400, {
        removeError: secondFactor.error,
        removeCredentialId: credentialId,
        removeSecondFactorKind: secondFactor.kind,
      });
    }

    try {
      const proof = buildPasswordStepUpProof(password, secondFactor.value);
      await removePasskey(token, parsedCredentialId.bytes, proof);
      return { removed: true };
    } catch (caught) {
      const info = describeGrpcError(caught);
      return fail(grpcStatusToHttp(info.code), {
        removeError: info.message,
        removeCredentialId: credentialId,
        removeSecondFactorKind: secondFactor.value.kind,
      });
    }
  },
};
