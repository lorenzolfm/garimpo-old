<script lang="ts">
  import { enhance } from "$app/forms";
  import { goto } from "$app/navigation";
  import {
    getPasskeyAssertion,
    isWebAuthnSupported,
    readJsonResponse,
    type PasskeyAssertOptions,
  } from "$lib/webauthn";
  import { onMount } from "svelte";
  import type { ActionData, PageData } from "./$types";

  let { data, form }: { data: PageData; form: ActionData } = $props();

  let secondFactorKind = $state<"none" | "totp" | "recovery">("none");
  let submitting = $state(false);
  let passkeySupported = $state(false);
  let passkeyBusy = $state(false);
  let passkeyError = $state<string | null>(null);

  $effect(() => {
    if (form?.secondFactorKind) {
      secondFactorKind = form.secondFactorKind;
    }
  });

  onMount(() => {
    passkeySupported = isWebAuthnSupported();
  });

  async function handlePasskeySignIn() {
    passkeyError = null;
    passkeyBusy = true;
    try {
      const beginRes = await fetch("/login/passkey/begin", {
        method: "POST",
        headers: { accept: "application/json" },
      });
      const beginData = await readJsonResponse<PasskeyAssertOptions>(
        beginRes,
        "Could not start passkey sign-in.",
      );

      const assertion = await getPasskeyAssertion(beginData);
      const finishRes = await fetch("/login/passkey/finish", {
        method: "POST",
        headers: {
          "content-type": "application/json",
          accept: "application/json",
        },
        body: JSON.stringify({ assertion, next: data.next }),
      });
      const finishData = await readJsonResponse<{ redirectTo?: string }>(
        finishRes,
        "Passkey sign-in failed.",
      );
      await goto(finishData.redirectTo || "/admin", { invalidateAll: true });
    } catch (caught) {
      passkeyError = caught instanceof Error ? caught.message : String(caught);
    } finally {
      passkeyBusy = false;
    }
  }
</script>

<section class="mx-auto max-w-md space-y-6 py-8">
  <div>
    <h1 class="text-2xl font-semibold tracking-tight">Admin Sign In</h1>
    <p class="mt-1 text-sm text-zinc-400">
      Sign in with an account created via
      <code class="rounded bg-zinc-900 px-1.5 py-0.5 font-mono text-xs text-zinc-200">
        garimpo admin create
      </code>.
    </p>
  </div>

  {#if form?.error}
    <div
      role="alert"
      class="rounded-lg border border-rose-500/40 bg-rose-950/50 px-4 py-3 text-sm text-rose-200"
    >
      {form.error}
    </div>
  {/if}

  {#if passkeyError}
    <div
      role="alert"
      class="rounded-lg border border-rose-500/40 bg-rose-950/50 px-4 py-3 text-sm text-rose-200"
    >
      {passkeyError}
    </div>
  {/if}

  <form
    method="POST"
    use:enhance={() => {
      submitting = true;
      return async ({ update }) => {
        submitting = false;
        await update();
      };
    }}
    class="space-y-4 rounded-lg border border-zinc-800 bg-zinc-900/50 p-6"
  >
    <input type="hidden" name="next" value={data.next} />

    <div class="space-y-1.5">
      <label for="email" class="block text-xs font-medium uppercase tracking-wider text-zinc-400">
        Email
      </label>
      <input
        id="email"
        name="email"
        type="email"
        required
        autocomplete="username"
        value={form?.email ?? ""}
        class="w-full rounded border border-zinc-700 bg-zinc-950 px-3 py-2 text-sm text-zinc-100
               placeholder-zinc-500 focus:border-amber-400 focus:outline-none"
        placeholder="admin@example.com"
      />
    </div>

    <div class="space-y-1.5">
      <label
        for="password"
        class="block text-xs font-medium uppercase tracking-wider text-zinc-400"
      >
        Password
      </label>
      <input
        id="password"
        name="password"
        type="password"
        required
        autocomplete="current-password"
        class="w-full rounded border border-zinc-700 bg-zinc-950 px-3 py-2 text-sm text-zinc-100
               placeholder-zinc-500 focus:border-amber-400 focus:outline-none"
      />
    </div>

    <div class="space-y-2 border-t border-zinc-800 pt-4">
      <label
        for="secondFactorKind"
        class="block text-xs font-medium uppercase tracking-wider text-zinc-400"
      >
        Second Factor (if TOTP is enabled)
      </label>
      <select
        id="secondFactorKind"
        name="secondFactorKind"
        bind:value={secondFactorKind}
        class="w-full rounded border border-zinc-700 bg-zinc-950 px-3 py-2 text-sm text-zinc-100
               focus:border-amber-400 focus:outline-none"
      >
        <option value="none">None</option>
        <option value="totp">Authenticator code (TOTP)</option>
        <option value="recovery">One-time recovery code</option>
      </select>

      {#if secondFactorKind !== "none"}
        <div class="space-y-1.5 pt-1">
          <label
            for="secondFactorCode"
            class="block text-xs font-medium uppercase tracking-wider text-zinc-400"
          >
            {secondFactorKind === "totp" ? "6-digit TOTP code" : "Recovery code"}
          </label>
          <input
            id="secondFactorCode"
            name="secondFactorCode"
            type="text"
            required
            autocomplete={secondFactorKind === "totp" ? "one-time-code" : "off"}
            inputmode={secondFactorKind === "totp" ? "numeric" : "text"}
            placeholder={secondFactorKind === "totp" ? "123456" : "XXXX-XXXX-XXXX-XXXX"}
            class="w-full rounded border border-zinc-700 bg-zinc-950 px-3 py-2 font-mono text-sm
                   text-zinc-100 placeholder-zinc-500 focus:border-amber-400 focus:outline-none"
          />
        </div>
      {/if}
    </div>

    <button
      type="submit"
      disabled={submitting || passkeyBusy}
      class="w-full rounded bg-amber-400 px-4 py-2 text-sm font-semibold text-zinc-950
             transition-colors hover:bg-amber-300 disabled:cursor-not-allowed disabled:opacity-60"
    >
      {submitting ? "Signing in..." : "Sign in"}
    </button>
  </form>

  {#if passkeySupported}
    <div class="rounded-lg border border-zinc-800 bg-zinc-900/30 p-5">
      <div class="flex items-center justify-between gap-4">
        <div>
          <h2 class="text-sm font-medium text-zinc-200">Passkey</h2>
          <p class="text-xs text-zinc-400">Authenticate directly with a registered security key.</p>
        </div>
        <button
          type="button"
          onclick={handlePasskeySignIn}
          disabled={passkeyBusy || submitting}
          class="shrink-0 rounded border border-zinc-700 bg-zinc-900 px-3.5 py-2 text-xs
                 font-medium text-zinc-200 transition-colors hover:border-amber-400/60
                 hover:text-amber-300 disabled:cursor-not-allowed disabled:opacity-60"
        >
          {passkeyBusy ? "Waiting..." : "Sign in with passkey"}
        </button>
      </div>
    </div>
  {/if}
</section>
