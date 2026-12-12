import { clearSessionCookie, getSessionToken, signOut } from "$lib/server/auth";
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
      } catch {
        clearSessionCookie(cookies, url, request);
        redirect(303, "/login");
      }
    }
    clearSessionCookie(cookies, url, request);
    redirect(303, "/login");
  },
};
