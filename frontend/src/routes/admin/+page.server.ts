import {
  LIST_CRONS_METHOD,
  LIST_PERMISSIONS_METHOD,
  SET_CRON_ENABLED_METHOD,
  listCrons,
  listPasskeys,
  listPermissions,
  readFormString,
  requireAuthenticatedSession,
  setCronEnabled,
  type CronSummary,
  type PasskeySummary,
  type PermissionSummary,
} from "$lib/server/auth";
import { describeGrpcError, grpcStatusToHttp } from "$lib/server/grpc";
import { fail } from "@sveltejs/kit";
import type { Actions, PageServerLoad } from "./$types";

type LoadResult<T> =
  | { status: "ok"; items: T[]; truncated: boolean }
  | { status: "forbidden"; requiredPermission: string | null; message: string }
  | { status: "error"; message: string };

async function loadSection<T>(
  loader: () => Promise<{ items: T[]; truncated: boolean }>,
  requiredPermission: string | null = null,
): Promise<LoadResult<T>> {
  try {
    const result = await loader();
    return { status: "ok", items: result.items, truncated: result.truncated };
  } catch (caught) {
    const info = describeGrpcError(caught);
    if (info.isPermissionDenied) {
      return {
        status: "forbidden",
        requiredPermission,
        message: info.message,
      };
    }
    return {
      status: "error",
      message: info.message,
    };
  }
}

export const load: PageServerLoad = async ({ locals }) => {
  const { token, publicId } = requireAuthenticatedSession(locals);

  const [passkeys, permissions, crons] = await Promise.all([
    loadSection<PasskeySummary>(async () => ({
      items: await listPasskeys(token),
      truncated: false,
    })),
    loadSection<PermissionSummary>(() => listPermissions(token, publicId), LIST_PERMISSIONS_METHOD),
    loadSection<CronSummary>(
      async () => ({ items: await listCrons(token), truncated: false }),
      LIST_CRONS_METHOD,
    ),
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
    const { token } = requireAuthenticatedSession(locals);

    const formData = await request.formData();
    const key = readFormString(formData, "key").trim();
    const enabledRaw = readFormString(formData, "enabled").trim();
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
      await setCronEnabled(token, key, enabled);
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
