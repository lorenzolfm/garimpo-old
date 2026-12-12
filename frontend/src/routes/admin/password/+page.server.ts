import { changePassword, parseSecondFactor } from "$lib/server/auth";
import { describeGrpcError, grpcStatusToHttp } from "$lib/server/grpc";
import { fail, redirect } from "@sveltejs/kit";
import type { Actions, PageServerLoad } from "./$types";

const MIN_PASSWORD_LENGTH = 15;

export const load: PageServerLoad = async ({ locals }) => {
  if (!locals.admin) {
    redirect(303, "/login");
  }
  return {
    mustChangePassword: locals.admin.mustChangePassword,
  };
};

export const actions: Actions = {
  default: async ({ request, locals }) => {
    if (!locals.admin || !locals.sessionToken) {
      redirect(303, "/login");
    }

    const formData = await request.formData();
    const currentPassword = String(formData.get("currentPassword") ?? "");
    const newPassword = String(formData.get("newPassword") ?? "");
    const confirmPassword = String(formData.get("confirmPassword") ?? "");
    const secondFactor = parseSecondFactor(formData);

    if (!currentPassword || !newPassword || !confirmPassword) {
      return fail(400, {
        error: "All password fields are required.",
        secondFactorKind: secondFactor.kind,
      });
    }

    if (newPassword !== confirmPassword) {
      return fail(400, {
        error: "New password and confirmation do not match.",
        secondFactorKind: secondFactor.kind,
      });
    }

    if (newPassword.length < MIN_PASSWORD_LENGTH) {
      return fail(400, {
        error: `New password must be at least ${MIN_PASSWORD_LENGTH} characters long.`,
        secondFactorKind: secondFactor.kind,
      });
    }

    if (secondFactor.kind !== "none" && !secondFactor.code) {
      const label = secondFactor.kind === "totp" ? "TOTP code" : "recovery code";
      return fail(400, {
        error: `Enter a ${label}, or select None.`,
        secondFactorKind: secondFactor.kind,
      });
    }

    try {
      await changePassword(locals.sessionToken, currentPassword, newPassword, secondFactor);
      if (locals.admin.mustChangePassword) {
        redirect(303, "/admin");
      }
      return { success: true };
    } catch (caught) {
      if (caught && typeof caught === "object" && "status" in caught && "location" in caught) {
        throw caught;
      }
      const info = describeGrpcError(caught);
      return fail(grpcStatusToHttp(info.code), {
        error: info.message,
        secondFactorKind: secondFactor.kind,
      });
    }
  },
};
