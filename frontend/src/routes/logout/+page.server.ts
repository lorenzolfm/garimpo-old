import { clearSessionCookie, getSessionToken, signOut } from "$lib/server/auth";
import { describeGrpcError } from "$lib/server/grpc";
import { redirect } from "@sveltejs/kit";
import type { Actions, PageServerLoad } from "./$types";

export const load: PageServerLoad = async () => {
  redirect(303, "/");
};

export const actions: Actions = {
  default: async ({ cookies, url, request }) => {
    const token = getSessionToken(cookies);
    if (token) {
      try {
        await signOut(token);
      } catch (caught) {
        const info = describeGrpcError(caught);
        if (!info.isUnauthenticated) {
          console.error(`SignOut RPC failed (${info.code}): ${info.message}`);
        }
      }
    }
    clearSessionCookie(cookies, url, request);
    redirect(303, "/login");
  },
};
