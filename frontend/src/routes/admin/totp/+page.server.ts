import {
  TOTP_ON_MESSAGE,
  buildPasswordStepUpProof,
  confirmTotp,
  enrolTotp,
  parseOtpauthUri,
  parseSecondFactor,
  removeTotp,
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
  return {};
};

export const actions: Actions = {
  enrol: async ({ locals }) => {
    if (!locals.admin || !locals.sessionToken) {
      redirect(303, "/login");
    }
    try {
      const enrollment = await enrolTotp(locals.sessionToken);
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
    if (!locals.admin || !locals.sessionToken) {
      redirect(303, "/login");
    }
    const formData = await request.formData();
    const password = String(formData.get("password") ?? "");
    const totpCode = String(formData.get("totpCode") ?? "").trim();
    const otpauthUri = String(formData.get("otpauthUri") ?? "").trim();
    const enrollment = otpauthUri ? parseOtpauthUri(otpauthUri) : null;

    if (!password || !totpCode) {
      return fail(400, {
        confirmError: "Current password and 6-digit TOTP code are required.",
        enrollment,
      });
    }

    try {
      const recoveryCodes = await confirmTotp(locals.sessionToken, password, totpCode);
      return { recoveryCodes };
    } catch (caught) {
      const info = describeGrpcError(caught);
      return fail(grpcStatusToHttp(info.code), {
        confirmError: info.message,
        enrollment,
      });
    }
  },

  remove: async ({ request, locals }) => {
    if (!locals.admin || !locals.sessionToken) {
      redirect(303, "/login");
    }
    const formData = await request.formData();
    const password = String(formData.get("password") ?? "");
    const secondFactor = parseSecondFactor(formData);

    if (!password) {
      return fail(400, {
        removeError: "Current password is required to remove TOTP.",
        removeSecondFactorKind: secondFactor.kind,
      });
    }

    if (secondFactor.kind !== "none" && !secondFactor.code) {
      const label = secondFactor.kind === "totp" ? "TOTP code" : "recovery code";
      return fail(400, {
        removeError: `Enter a ${label} to confirm removal.`,
        removeSecondFactorKind: secondFactor.kind,
      });
    }

    try {
      const proof = buildPasswordStepUpProof(password, secondFactor);
      await removeTotp(locals.sessionToken, proof);
      return { removed: true };
    } catch (caught) {
      const info = describeGrpcError(caught);
      return fail(grpcStatusToHttp(info.code), {
        removeError: info.message,
        removeSecondFactorKind: secondFactor.kind,
      });
    }
  },
};
