import { clearSessionCookie, getSessionToken, safeRedirectTarget, whoAmI } from "$lib/server/auth";
import { describeGrpcError } from "$lib/server/grpc";
import { error, redirect, type Handle } from "@sveltejs/kit";

function isPublicPath(pathname: string): boolean {
  return (
    pathname === "/healthz" ||
    pathname === "/login" ||
    pathname.startsWith("/login/") ||
    pathname === "/logout" ||
    pathname.startsWith("/logout/")
  );
}

function isAllowedDuringPasswordChange(pathname: string): boolean {
  return (
    pathname === "/healthz" ||
    pathname === "/admin/password" ||
    pathname === "/logout" ||
    pathname.startsWith("/logout/")
  );
}

export const handle: Handle = async ({ event, resolve }) => {
  const { pathname } = event.url;

  if (pathname === "/healthz") {
    event.locals.admin = null;
    event.locals.sessionToken = null;
    return resolve(event);
  }

  const token = getSessionToken(event.cookies);
  event.locals.admin = null;
  event.locals.sessionToken = null;

  if (token) {
    try {
      const identity = await whoAmI(token);
      if (identity.status === "authenticated") {
        event.locals.admin = { mustChangePassword: false, publicId: identity.publicId };
        event.locals.sessionToken = token;
      } else if (identity.status === "must_change_password") {
        event.locals.admin = { mustChangePassword: true, publicId: null };
        event.locals.sessionToken = token;
      } else {
        clearSessionCookie(event.cookies, event.url, event.request);
      }
    } catch (caught) {
      const info = describeGrpcError(caught);
      if (!isPublicPath(pathname)) {
        const message = info.isUnavailable
          ? "Admin service is currently unreachable."
          : "Failed to verify admin session.";
        error(info.isUnavailable ? 503 : 500, message);
      }
    }
  }

  if (!event.locals.admin) {
    if (!isPublicPath(pathname)) {
      const target = pathname + event.url.search;
      const loginUrl =
        target && target !== "/" ? `/login?next=${encodeURIComponent(target)}` : "/login";
      redirect(303, loginUrl);
    }
    return resolve(event);
  }

  if (event.locals.admin.mustChangePassword) {
    if (!isAllowedDuringPasswordChange(pathname)) {
      redirect(303, "/admin/password");
    }
    return resolve(event);
  }

  if (pathname === "/login") {
    const next = safeRedirectTarget(event.url.searchParams.get("next"), "/admin");
    redirect(303, next);
  }

  return resolve(event);
};
