import type { LayoutServerLoad } from "./$types";

export const load: LayoutServerLoad = async ({ locals }) => {
  if (!locals.session) {
    return { admin: null as App.AdminView | null };
  }
  if (locals.session.status === "must_change_password") {
    return { admin: { status: "must_change_password" } as App.AdminView };
  }
  return {
    admin: {
      status: "authenticated",
      publicId: locals.session.publicId,
    } as App.AdminView,
  };
};
