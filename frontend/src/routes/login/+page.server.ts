import {
  parseSecondFactor,
  readFormString,
  safeRedirectTarget,
  setSessionCookie,
  signIn,
} from "$lib/server/auth";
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
    const email = readFormString(formData, "email").trim();
    const password = readFormString(formData, "password");
    const next = readFormString(formData, "next");
    const secondFactor = parseSecondFactor(formData, { allowNone: true });

    if (!email || !password) {
      return fail(400, {
        error: "Email and password are required.",
        email,
        secondFactorKind: secondFactor.ok ? secondFactor.value.kind : secondFactor.kind,
      });
    }

    if (!secondFactor.ok) {
      return fail(400, {
        error: secondFactor.error,
        email,
        secondFactorKind: secondFactor.kind,
      });
    }

    let response;
    try {
      response = await signIn(email, password, secondFactor.value);
    } catch (caught) {
      const info = describeGrpcError(caught);
      return fail(grpcStatusToHttp(info.code), {
        error: info.message,
        email,
        secondFactorKind: secondFactor.value.kind,
      });
    }

    setSessionCookie(cookies, response.sessionToken, url, request);
    if (response.passwordMustChange) {
      redirect(303, "/admin/password");
    }
    redirect(303, safeRedirectTarget(next, "/admin"));
  },
};
