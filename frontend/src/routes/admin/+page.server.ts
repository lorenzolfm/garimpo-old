import {
  LIST_CRONS_METHOD,
  LIST_PERMISSIONS_METHOD,
  SET_CRON_ENABLED_METHOD,
  listCrons,
  listPasskeys,
  listPermissions,
  setCronEnabled,
  type CronSummary,
  type PasskeySummary,
  type PermissionSummary,
} from "$lib/server/auth";
import { describeGrpcError, grpcStatusToHttp } from "$lib/server/grpc";
import { fail, redirect } from "@sveltejs/kit";
import type { Actions, PageServerLoad } from "./$types";

type LoadResult<T> =
  | { ok: true; items: T[] }
  | { ok: false; forbidden: boolean; requiredPermission?: string; message: string };

async function loadSection<T>(
  loader: () => Promise<T[]>,
  requiredPermission?: string,
): Promise<LoadResult<T>> {
  try {
    const items = await loader();
    return { ok: true, items };
  } catch (caught) {
    const info = describeGrpcError(caught);
    return {
      ok: false,
      forbidden: info.isPermissionDenied,
      requiredPermission: info.isPermissionDenied ? requiredPermission : undefined,
      message: info.message,
    };
  }
}

export const load: PageServerLoad = async ({ locals }) => {
  if (!locals.admin || !locals.sessionToken) {
    redirect(303, "/login");
  }
  if (locals.admin.mustChangePassword) {
    redirect(303, "/admin/password");
  }

  const token = locals.sessionToken;
  const publicId = locals.admin.publicId;

  const [passkeys, permissions, crons] = await Promise.all([
    loadSection<PasskeySummary>(() => listPasskeys(token)),
    loadSection<PermissionSummary>(() => listPermissions(token, publicId), LIST_PERMISSIONS_METHOD),
    loadSection<CronSummary>(() => listCrons(token), LIST_CRONS_METHOD),
  ]);

  return {
    publicId,
    passkeys,
    permissions,
    crons,
  };
};

export const actions: Actions = {
  toggleCron: async ({ request, locals }) => {
    if (!locals.admin || !locals.sessionToken) {
      redirect(303, "/login");
    }
    if (locals.admin.mustChangePassword) {
      redirect(303, "/admin/password");
    }

    const formData = await request.formData();
    const key = String(formData.get("key") ?? "").trim();
    const enabledRaw = String(formData.get("enabled") ?? "").trim();
    if (!key || (enabledRaw !== "true" && enabledRaw !== "false")) {
      return fail(400, {
        cronError: "Invalid cron toggle request.",
        cronKey: key,
        cronPermissionDenied: false,
        requiredPermission: undefined,
      });
    }

    const enabled = enabledRaw === "true";
    try {
      await setCronEnabled(locals.sessionToken, key, enabled);
      return {
        cronSuccess: true,
        cronKey: key,
        cronEnabled: enabled,
      };
    } catch (caught) {
      const info = describeGrpcError(caught);
      return fail(grpcStatusToHttp(info.code), {
        cronError: info.message,
        cronKey: key,
        cronPermissionDenied: info.isPermissionDenied,
        requiredPermission: info.isPermissionDenied ? SET_CRON_ENABLED_METHOD : undefined,
      });
    }
  },
};
