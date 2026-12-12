import { ping } from "$lib/server/grpc";
import type { PageServerLoad } from "./$types";

export const load: PageServerLoad = async () => {
  try {
    const message = await ping();
    return {
      backend: { ok: true as const, message },
    };
  } catch (error) {
    const detail = error instanceof Error ? error.message : String(error);
    return {
      backend: { ok: false as const, detail },
    };
  }
};
