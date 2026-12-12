import { parseSecondFactor, safeRedirectTarget, setSessionCookie, signIn } from "$lib/server/auth";
import { describeGrpcError, grpcStatusToHttp } from "$lib/server/grpc";
import { fail, redirect } from "@sveltejs/kit";
import type { Actions, PageServerLoad } from "./$types";

export const load: PageServerLoad = async ({ url }) => {
  return {
    next: safeRedirectTarget(url.searchParams.get("next"), "/admin"),
  };
};

export const actions: Actions = {
  default: async ({ request, cookies, url }) => {
    const formData = await request.formData();
    const email = String(formData.get("email") ?? "").trim();
    const password = String(formData.get("password") ?? "");
    const next = String(formData.get("next") ?? "");
    const secondFactor = parseSecondFactor(formData);

    if (!email || !password) {
      return fail(400, {
        error: "Email and password are required.",
        email,
        secondFactorKind: secondFactor.kind,
      });
    }

    if (secondFactor.kind !== "none" && !secondFactor.code) {
      const label = secondFactor.kind === "totp" ? "TOTP code" : "recovery code";
      return fail(400, {
        error: `Enter a ${label}, or select None.`,
        email,
        secondFactorKind: secondFactor.kind,
      });
    }

    try {
      const response = await signIn(email, password, secondFactor);
      setSessionCookie(cookies, response.sessionToken, url, request);
      if (response.passwordMustChange) {
        redirect(303, "/admin/password");
      }
      redirect(303, safeRedirectTarget(next, "/admin"));
    } catch (caught) {
      if (caught && typeof caught === "object" && "status" in caught && "location" in caught) {
        throw caught;
      }
      const info = describeGrpcError(caught);
      return fail(grpcStatusToHttp(info.code), {
        error: info.message,
        email,
        secondFactorKind: secondFactor.kind,
      });
    }
  },
};
