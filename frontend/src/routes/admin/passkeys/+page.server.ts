import {
  base64UrlToBytes,
  buildPasswordStepUpProof,
  listPasskeys,
  parseSecondFactor,
  removePasskey,
  type PasskeySummary,
} from "$lib/server/auth";
import { describeGrpcError, grpcStatusToHttp } from "$lib/server/grpc";
import { fail, redirect } from "@sveltejs/kit";
import type { Actions, PageServerLoad } from "./$types";

export const load: PageServerLoad = async ({ locals }) => {
  if (!locals.admin || !locals.sessionToken) {
    redirect(303, "/login");
  }
  if (locals.admin.mustChangePassword) {
    redirect(303, "/admin/password");
  }

  try {
    const passkeys = await listPasskeys(locals.sessionToken);
    return {
      passkeys: { ok: true as const, items: passkeys },
    };
  } catch (caught) {
    const info = describeGrpcError(caught);
    return {
      passkeys: { ok: false as const, message: info.message, items: [] as PasskeySummary[] },
    };
  }
};

export const actions: Actions = {
  remove: async ({ request, locals }) => {
    if (!locals.admin || !locals.sessionToken) {
      redirect(303, "/login");
    }
    if (locals.admin.mustChangePassword) {
      redirect(303, "/admin/password");
    }

    const formData = await request.formData();
    const credentialId = String(formData.get("credentialId") ?? "").trim();
    const password = String(formData.get("password") ?? "");
    const secondFactor = parseSecondFactor(formData);

    if (!credentialId || !password) {
      return fail(400, {
        removeError: "Password is required to remove a passkey.",
        removeCredentialId: credentialId,
        removeSecondFactorKind: secondFactor.kind,
      });
    }

    if (secondFactor.kind !== "none" && !secondFactor.code) {
      const label = secondFactor.kind === "totp" ? "TOTP code" : "recovery code";
      return fail(400, {
        removeError: `Enter a ${label}, or select None.`,
        removeCredentialId: credentialId,
        removeSecondFactorKind: secondFactor.kind,
      });
    }

    try {
      const proof = buildPasswordStepUpProof(password, secondFactor);
      await removePasskey(locals.sessionToken, base64UrlToBytes(credentialId), proof);
      return { removed: true };
    } catch (caught) {
      const info = describeGrpcError(caught);
      return fail(grpcStatusToHttp(info.code), {
        removeError: info.message,
        removeCredentialId: credentialId,
        removeSecondFactorKind: secondFactor.kind,
      });
    }
  },
};
