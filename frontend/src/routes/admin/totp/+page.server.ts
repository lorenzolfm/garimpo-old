import {
  TOTP_ON_MESSAGE,
  buildPasswordStepUpProof,
  confirmTotp,
  enrolTotp,
  parseSecondFactor,
  readFormString,
  removeTotp,
  requireAuthenticatedSession,
} from "$lib/server/auth";
import { describeGrpcError, grpcStatusToHttp } from "$lib/server/grpc";
import { fail } from "@sveltejs/kit";
import type { Actions, PageServerLoad } from "./$types";

export const load: PageServerLoad = async ({ locals }) => {
  requireAuthenticatedSession(locals);
  return {};
};

export const actions: Actions = {
  enrol: async ({ locals }) => {
    const { token } = requireAuthenticatedSession(locals);
    try {
      const enrollment = await enrolTotp(token);
      return { enrollment };
    } catch (caught) {
      const info = describeGrpcError(caught);
      return fail(grpcStatusToHttp(info.code), {
        enrolError: info.message,
        alreadyEnabled: info.isFailedPrecondition && info.message === TOTP_ON_MESSAGE,
      });
    }
  },

  confirm: async ({ request, locals }) => {
    const { token } = requireAuthenticatedSession(locals);
    const formData = await request.formData();
    const password = readFormString(formData, "password");
    const totpCode = readFormString(formData, "totpCode").trim();

    if (!password || !totpCode) {
      return fail(400, {
        confirmError: "Current password and 6-digit TOTP code are required.",
      });
    }

    try {
      const recoveryCodes = await confirmTotp(token, password, totpCode);
      return { recoveryCodes };
    } catch (caught) {
      const info = describeGrpcError(caught);
      return fail(grpcStatusToHttp(info.code), {
        confirmError: info.message,
      });
    }
  },

  remove: async ({ request, locals }) => {
    const { token } = requireAuthenticatedSession(locals);
    const formData = await request.formData();
    const password = readFormString(formData, "password");
    const secondFactor = parseSecondFactor(formData, { allowNone: false });
    const removeKind: "totp" | "recovery" =
      secondFactor.ok && secondFactor.value.kind === "recovery"
        ? "recovery"
        : !secondFactor.ok && secondFactor.kind === "recovery"
          ? "recovery"
          : "totp";

    if (!password) {
      return fail(400, {
        removeError: "Current password is required to remove TOTP.",
        removeSecondFactorKind: removeKind,
      });
    }

    if (!secondFactor.ok) {
      return fail(400, {
        removeError: secondFactor.error,
        removeSecondFactorKind: removeKind,
      });
    }

    try {
      const proof = buildPasswordStepUpProof(password, secondFactor.value);
      await removeTotp(token, proof);
      return { removed: true };
    } catch (caught) {
      const info = describeGrpcError(caught);
      return fail(grpcStatusToHttp(info.code), {
        removeError: info.message,
        removeSecondFactorKind: removeKind,
      });
    }
  },
};
