import {
  clearSessionCookie,
  readSessionCookie,
  safeRedirectTarget,
  whoAmI,
} from "$lib/server/auth";
import { describeGrpcError } from "$lib/server/grpc";
import { error, json, redirect, type Handle } from "@sveltejs/kit";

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

function isAdminApiPath(pathname: string): boolean {
  return (
    pathname === "/admin/passkeys/begin" ||
    pathname === "/admin/passkeys/finish" ||
    pathname === "/admin/passkeys/step-up"
  );
}

function isPasskeyApiPath(pathname: string): boolean {
  return (
    isAdminApiPath(pathname) ||
    pathname === "/login/passkey/begin" ||
    pathname === "/login/passkey/finish"
  );
}

function withNoStore(response: Response): Response {
  response.headers.set("cache-control", "no-store");
  return response;
}

function isCrossSiteRequest(request: Request, url: URL): boolean {
  const origin = request.headers.get("origin");
  if (origin !== null && origin !== url.origin) {
    return true;
  }
  const fetchSite = request.headers.get("sec-fetch-site");
  if (fetchSite !== null && fetchSite !== "same-origin" && fetchSite !== "none") {
    return true;
  }
  return false;
}

export const handle: Handle = async ({ event, resolve }) => {
  const { pathname } = event.url;
  event.locals.session = null;

  if (pathname === "/healthz") {
    return resolve(event);
  }

  if (
    event.request.method === "POST" &&
    isPasskeyApiPath(pathname) &&
    isCrossSiteRequest(event.request, event.url)
  ) {
    return withNoStore(json({ error: "Cross-site requests are forbidden." }, { status: 403 }));
  }

  if (pathname === "/logout" && event.request.method === "POST") {
    return withNoStore(await resolve(event));
  }

  const cookie = readSessionCookie(event.cookies);
  if (cookie.state === "malformed") {
    clearSessionCookie(event.cookies, event.url, event.request);
  } else if (cookie.state === "valid") {
    try {
      const identity = await whoAmI(cookie.token);
      if (identity.status === "authenticated") {
        event.locals.session = {
          status: "authenticated",
          publicId: identity.publicId,
          token: cookie.token,
        };
      } else if (identity.status === "must_change_password") {
        event.locals.session = {
          status: "must_change_password",
          token: cookie.token,
        };
      } else {
        clearSessionCookie(event.cookies, event.url, event.request);
      }
    } catch (caught) {
      const info = describeGrpcError(caught);
      const status = info.isUnavailable ? 503 : 500;
      const message = info.isUnavailable
        ? "Admin service is currently unreachable."
        : "Failed to verify admin session.";
      if (isAdminApiPath(pathname)) {
        return withNoStore(json({ error: message }, { status }));
      }
      if (!isPublicPath(pathname)) {
        error(status, message);
      }
    }
  }

  if (!event.locals.session) {
    if (isAdminApiPath(pathname)) {
      return withNoStore(json({ error: "Authentication required." }, { status: 401 }));
    }
    if (!isPublicPath(pathname)) {
      const target = pathname + event.url.search;
      const loginUrl =
        target && target !== "/" ? `/login?next=${encodeURIComponent(target)}` : "/login";
      redirect(303, loginUrl);
    }
    return withNoStore(await resolve(event));
  }

  if (event.locals.session.status === "must_change_password") {
    if (isAdminApiPath(pathname)) {
      return withNoStore(json({ error: "Password change required." }, { status: 403 }));
    }
    if (!isAllowedDuringPasswordChange(pathname)) {
      redirect(303, "/admin/password");
    }
    return withNoStore(await resolve(event));
  }

  if (pathname === "/login") {
    const next = safeRedirectTarget(event.url.searchParams.get("next"), "/admin");
    redirect(303, next);
  }

  return withNoStore(await resolve(event));
};
