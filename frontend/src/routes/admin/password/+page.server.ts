import {
  MAX_PASSWORD_BYTES,
  MIN_PASSWORD_LENGTH,
  changePassword,
  parseSecondFactor,
  readFormString,
  requireAnySession,
} from "$lib/server/auth";
import { describeGrpcError, grpcStatusToHttp } from "$lib/server/grpc";
import { fail, redirect } from "@sveltejs/kit";
import type { Actions, PageServerLoad } from "./$types";

export const load: PageServerLoad = async ({ locals }) => {
  const session = requireAnySession(locals);
  return {
    mustChangePassword: session.status === "must_change_password",
  };
};

export const actions: Actions = {
  default: async ({ request, locals }) => {
    const session = requireAnySession(locals);

    const formData = await request.formData();
    const currentPassword = readFormString(formData, "currentPassword");
    const newPassword = readFormString(formData, "newPassword");
    const confirmPassword = readFormString(formData, "confirmPassword");
    const secondFactor = parseSecondFactor(formData, { allowNone: true });
    const kind = secondFactor.ok ? secondFactor.value.kind : secondFactor.kind;

    if (!currentPassword || !newPassword || !confirmPassword) {
      return fail(400, {
        error: "All password fields are required.",
        secondFactorKind: kind,
      });
    }

    if (newPassword !== confirmPassword) {
      return fail(400, {
        error: "New password and confirmation do not match.",
        secondFactorKind: kind,
      });
    }

    if ([...newPassword].length < MIN_PASSWORD_LENGTH) {
      return fail(400, {
        error: `New password must be at least ${MIN_PASSWORD_LENGTH} characters long.`,
        secondFactorKind: kind,
      });
    }

    if (Buffer.byteLength(newPassword, "utf8") > MAX_PASSWORD_BYTES) {
      return fail(400, {
        error: `New password must be at most ${MAX_PASSWORD_BYTES} bytes.`,
        secondFactorKind: kind,
      });
    }

    if (!secondFactor.ok) {
      return fail(400, {
        error: secondFactor.error,
        secondFactorKind: secondFactor.kind,
      });
    }

    try {
      await changePassword(session.token, currentPassword, newPassword, secondFactor.value);
    } catch (caught) {
      const info = describeGrpcError(caught);
      return fail(grpcStatusToHttp(info.code), {
        error: info.message,
        secondFactorKind: secondFactor.value.kind,
      });
    }

    if (session.status === "must_change_password") {
      redirect(303, "/admin");
    }
    return { success: true };
  },
};
