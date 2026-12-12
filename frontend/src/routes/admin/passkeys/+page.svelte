<script lang="ts">
  import { enhance } from "$app/forms";
  import { invalidateAll } from "$app/navigation";
  import { formatTimestamp, shortId } from "$lib/format";
  import {
    createPasskeyCredential,
    getPasskeyAssertion,
    isWebAuthnSupported,
    readJsonResponse,
    type PasskeyAssertOptions,
    type PasskeyCreateOptions,
  } from "$lib/webauthn";
  import { onMount } from "svelte";
  import type { ActionData, PageData } from "./$types";

  let { data, form }: { data: PageData; form: ActionData } = $props();

  let webauthnSupported = $state(false);
  let passkeyName = $state("");
  let stepUpKind = $state<"password" | "passkey">("password");
  let addPassword = $state("");
  let addSecondFactorKind = $state<"none" | "totp" | "recovery">("none");
  let addSecondFactorCode = $state("");
  let adding = $state(false);
  let addError = $state<string | null>(null);
  let addSuccess = $state<string | null>(null);

  let openRemoveId = $state<string | null>(null);
  let removeSecondFactorKind = $state<"none" | "totp" | "recovery">("none");
  let removing = $state(false);

  $effect(() => {
    if (!data.passkeys.ok || data.passkeys.items.length === 0) {
      stepUpKind = "password";
    }
    if (form?.removeCredentialId) {
      openRemoveId = form.removeCredentialId;
    }
    if (form?.removeSecondFactorKind) {
      removeSecondFactorKind = form.removeSecondFactorKind;
    }
    if (form?.removed) {
      openRemoveId = null;
    }
  });

  onMount(() => {
    webauthnSupported = isWebAuthnSupported();
  });

  async function handleAddPasskey(event: SubmitEvent) {
    event.preventDefault();
    addError = null;
    addSuccess = null;

    const trimmedName = passkeyName.trim();
    if (!trimmedName) {
      addError = "Enter a name for this passkey.";
      return;
    }
    if (stepUpKind === "password" && !addPassword) {
      addError = "Enter your current password to confirm adding a passkey.";
      return;
    }
    if (
      stepUpKind === "password" &&
      addSecondFactorKind !== "none" &&
      !addSecondFactorCode.trim()
    ) {
      addError = "Enter your second factor code, or select None.";
      return;
    }

    adding = true;
    try {
      const beginRes = await fetch("/admin/passkeys/begin", {
        method: "POST",
        headers: { accept: "application/json" },
      });
      const beginData = await readJsonResponse<PasskeyCreateOptions>(
        beginRes,
        "Could not start passkey registration.",
      );

      const registration = await createPasskeyCredential(beginData);

      let stepUp: Record<string, unknown>;
      if (stepUpKind === "passkey") {
        const stepRes = await fetch("/admin/passkeys/step-up", {
          method: "POST",
          headers: { accept: "application/json" },
        });
        const stepData = await readJsonResponse<PasskeyAssertOptions>(
          stepRes,
          "Could not start passkey verification.",
        );
        const assertion = await getPasskeyAssertion(stepData);
        stepUp = { kind: "passkey", assertion };
      } else {
        stepUp = {
          kind: "password",
          password: addPassword,
          secondFactorKind: addSecondFactorKind,
          secondFactorCode: addSecondFactorCode.trim(),
        };
      }

      const finishRes = await fetch("/admin/passkeys/finish", {
        method: "POST",
        headers: {
          "content-type": "application/json",
          accept: "application/json",
        },
        body: JSON.stringify({ name: trimmedName, registration, stepUp }),
      });
      await readJsonResponse<{ ok?: boolean }>(finishRes, "Failed to register passkey.");

      passkeyName = "";
      addPassword = "";
      addSecondFactorCode = "";
      addSuccess = `Passkey "${trimmedName}" registered.`;
      await invalidateAll();
    } catch (caught) {
      addError = caught instanceof Error ? caught.message : String(caught);
    } finally {
      adding = false;
    }
  }
</script>

<section class="mx-auto max-w-2xl space-y-8">
  <div class="flex flex-wrap items-start justify-between gap-4">
    <div>
      <h1 class="text-2xl font-semibold tracking-tight">Passkeys</h1>
      <p class="mt-1 text-sm text-zinc-400">
        Register WebAuthn passkeys for passwordless sign-in and step-up verification.
      </p>
    </div>

    <nav class="flex flex-wrap items-center gap-2 text-xs" aria-label="Admin sections">
      <a
        href="/admin"
        class="rounded border border-zinc-800 bg-zinc-900 px-3 py-1.5 font-medium text-zinc-300
               transition-colors hover:border-zinc-700 hover:text-zinc-100"
      >
        Overview
      </a>
      <a
        href="/admin/password"
        class="rounded border border-zinc-800 bg-zinc-900 px-3 py-1.5 font-medium text-zinc-300
               transition-colors hover:border-zinc-700 hover:text-zinc-100"
      >
        Password
      </a>
      <a
        href="/admin/totp"
        class="rounded border border-zinc-800 bg-zinc-900 px-3 py-1.5 font-medium text-zinc-300
               transition-colors hover:border-zinc-700 hover:text-zinc-100"
      >
        TOTP 2FA
      </a>
      <a
        href="/admin/passkeys"
        aria-current="page"
        class="rounded border border-amber-400/50 bg-amber-400/10 px-3 py-1.5 font-medium
               text-amber-300"
      >
        Passkeys
      </a>
    </nav>
  </div>

  <div class="space-y-4">
    <h2 class="text-base font-semibold tracking-tight">Registered Passkeys</h2>

    {#if form?.removed}
      <div
        role="status"
        class="rounded-lg border border-emerald-500/40 bg-emerald-950/40 px-4 py-3 text-sm
               text-emerald-200"
      >
        Passkey removed.
      </div>
    {/if}

    {#if form?.removeError}
      <div
        role="alert"
        class="rounded-lg border border-rose-500/40 bg-rose-950/50 px-4 py-3 text-sm text-rose-200"
      >
        {form.removeError}
      </div>
    {/if}

    {#if !data.passkeys.ok}
      <div class="rounded-lg border border-rose-500/40 bg-rose-950/40 p-4 text-sm text-rose-200">
        {data.passkeys.message}
      </div>
    {:else if data.passkeys.items.length === 0}
      <div class="rounded-lg border border-zinc-800 bg-zinc-900/50 p-5 text-sm text-zinc-400">
        No passkeys registered yet.
      </div>
    {:else}
      <ul class="divide-y divide-zinc-800 rounded-lg border border-zinc-800 bg-zinc-900/40">
        {#each data.passkeys.items as passkey (passkey.credentialId)}
          <li class="space-y-3 p-4">
            <div class="flex flex-wrap items-center justify-between gap-3">
              <div>
                <p class="text-sm font-medium text-zinc-100">{passkey.name}</p>
                <p class="mt-0.5 font-mono text-xs text-zinc-500">
                  ID: {shortId(passkey.credentialId)} &middot; added
                  {formatTimestamp(passkey.addedAt)}
                </p>
              </div>
              <button
                type="button"
                onclick={() => {
                  openRemoveId =
                    openRemoveId === passkey.credentialId ? null : passkey.credentialId;
                }}
                class="rounded border border-rose-500/40 bg-rose-500/10 px-3 py-1 text-xs
                       font-medium text-rose-300 transition-colors hover:bg-rose-500/20"
              >
                {openRemoveId === passkey.credentialId ? "Cancel" : "Remove"}
              </button>
            </div>

            {#if openRemoveId === passkey.credentialId}
              <form
                method="POST"
                action="?/remove"
                use:enhance={() => {
                  removing = true;
                  return async ({ update }) => {
                    removing = false;
                    await update();
                  };
                }}
                class="space-y-3 rounded border border-zinc-800 bg-zinc-950/70 p-4"
              >
                <input type="hidden" name="credentialId" value={passkey.credentialId} />

                <div class="space-y-1">
                  <label
                    for={`rm-pwd-${passkey.credentialId}`}
                    class="block text-xs font-medium uppercase tracking-wider text-zinc-400"
                  >
                    Current Password
                  </label>
                  <input
                    id={`rm-pwd-${passkey.credentialId}`}
                    name="password"
                    type="password"
                    required
                    autocomplete="current-password"
                    class="w-full rounded border border-zinc-700 bg-zinc-950 px-3 py-1.5 text-sm
                           text-zinc-100 focus:border-amber-400 focus:outline-none"
                  />
                </div>

                <div class="grid gap-3 sm:grid-cols-2">
                  <div class="space-y-1">
                    <label
                      for={`rm-sf-kind-${passkey.credentialId}`}
                      class="block text-xs font-medium uppercase tracking-wider text-zinc-400"
                    >
                      Second Factor
                    </label>
                    <select
                      id={`rm-sf-kind-${passkey.credentialId}`}
                      name="secondFactorKind"
                      bind:value={removeSecondFactorKind}
                      class="w-full rounded border border-zinc-700 bg-zinc-950 px-3 py-1.5 text-sm
                             text-zinc-100 focus:border-amber-400 focus:outline-none"
                    >
                      <option value="none">None</option>
                      <option value="totp">Authenticator code (TOTP)</option>
                      <option value="recovery">One-time recovery code</option>
                    </select>
                  </div>

                  {#if removeSecondFactorKind !== "none"}
                    <div class="space-y-1">
                      <label
                        for={`rm-sf-code-${passkey.credentialId}`}
                        class="block text-xs font-medium uppercase tracking-wider text-zinc-400"
                      >
                        {removeSecondFactorKind === "totp" ? "TOTP code" : "Recovery code"}
                      </label>
                      <input
                        id={`rm-sf-code-${passkey.credentialId}`}
                        name="secondFactorCode"
                        type="text"
                        required
                        class="w-full rounded border border-zinc-700 bg-zinc-950 px-3 py-1.5
                               font-mono text-sm text-zinc-100 focus:border-amber-400
                               focus:outline-none"
                      />
                    </div>
                  {/if}
                </div>

                <button
                  type="submit"
                  disabled={removing}
                  class="rounded bg-rose-500 px-3.5 py-1.5 text-xs font-semibold text-zinc-950
                         hover:bg-rose-400 disabled:opacity-60"
                >
                  {removing ? "Removing..." : "Confirm removal"}
                </button>
              </form>
            {/if}
          </li>
        {/each}
      </ul>
    {/if}
  </div>

  <div class="space-y-4 rounded-lg border border-zinc-800 bg-zinc-900/50 p-6">
    <div>
      <h2 class="text-base font-semibold tracking-tight">Add Passkey</h2>
      <p class="mt-1 text-xs text-zinc-400">
        Requires fresh verification with your password (and TOTP if enabled) or an existing passkey.
      </p>
    </div>

    {#if !webauthnSupported}
      <p class="text-sm text-zinc-400">
        WebAuthn passkeys are not supported in this browser context.
      </p>
    {:else}
      {#if addError}
        <div
          role="alert"
          class="rounded-lg border border-rose-500/40 bg-rose-950/50 px-4 py-3 text-sm
                 text-rose-200"
        >
          {addError}
        </div>
      {/if}

      {#if addSuccess}
        <div
          role="status"
          class="rounded-lg border border-emerald-500/40 bg-emerald-950/40 px-4 py-3 text-sm
                 text-emerald-200"
        >
          {addSuccess}
        </div>
      {/if}

      <form onsubmit={handleAddPasskey} class="space-y-4">
        <div class="space-y-1.5">
          <label
            for="passkeyName"
            class="block text-xs font-medium uppercase tracking-wider text-zinc-400"
          >
            Passkey Name
          </label>
          <input
            id="passkeyName"
            type="text"
            required
            maxlength="64"
            bind:value={passkeyName}
            placeholder="YubiKey 5C / Laptop"
            class="w-full rounded border border-zinc-700 bg-zinc-950 px-3 py-2 text-sm
                   text-zinc-100 placeholder-zinc-500 focus:border-amber-400 focus:outline-none"
          />
        </div>

        {#if data.passkeys.ok && data.passkeys.items.length > 0}
          <div class="space-y-1.5">
            <label
              for="stepUpKind"
              class="block text-xs font-medium uppercase tracking-wider text-zinc-400"
            >
              Confirm With
            </label>
            <select
              id="stepUpKind"
              bind:value={stepUpKind}
              class="w-full rounded border border-zinc-700 bg-zinc-950 px-3 py-2 text-sm
                     text-zinc-100 focus:border-amber-400 focus:outline-none"
            >
              <option value="password">Password (and TOTP if enabled)</option>
              <option value="passkey">Existing passkey</option>
            </select>
          </div>
        {/if}

        {#if stepUpKind === "password"}
          <div class="space-y-1.5">
            <label
              for="addPassword"
              class="block text-xs font-medium uppercase tracking-wider text-zinc-400"
            >
              Current Password
            </label>
            <input
              id="addPassword"
              type="password"
              required
              autocomplete="current-password"
              bind:value={addPassword}
              class="w-full rounded border border-zinc-700 bg-zinc-950 px-3 py-2 text-sm
                     text-zinc-100 focus:border-amber-400 focus:outline-none"
            />
          </div>

          <div class="grid gap-4 sm:grid-cols-2">
            <div class="space-y-1.5">
              <label
                for="addSecondFactorKind"
                class="block text-xs font-medium uppercase tracking-wider text-zinc-400"
              >
                Second Factor
              </label>
              <select
                id="addSecondFactorKind"
                bind:value={addSecondFactorKind}
                class="w-full rounded border border-zinc-700 bg-zinc-950 px-3 py-2 text-sm
                       text-zinc-100 focus:border-amber-400 focus:outline-none"
              >
                <option value="none">None</option>
                <option value="totp">Authenticator code (TOTP)</option>
                <option value="recovery">One-time recovery code</option>
              </select>
            </div>

            {#if addSecondFactorKind !== "none"}
              <div class="space-y-1.5">
                <label
                  for="addSecondFactorCode"
                  class="block text-xs font-medium uppercase tracking-wider text-zinc-400"
                >
                  {addSecondFactorKind === "totp" ? "6-digit TOTP code" : "Recovery code"}
                </label>
                <input
                  id="addSecondFactorCode"
                  type="text"
                  required
                  bind:value={addSecondFactorCode}
                  placeholder={addSecondFactorKind === "totp" ? "123456" : "XXXX-XXXX-XXXX-XXXX"}
                  class="w-full rounded border border-zinc-700 bg-zinc-950 px-3 py-2 font-mono
                         text-sm text-zinc-100 placeholder-zinc-500 focus:border-amber-400
                         focus:outline-none"
                />
              </div>
            {/if}
          </div>
        {/if}

        <button
          type="submit"
          disabled={adding}
          class="rounded bg-amber-400 px-4 py-2 text-sm font-semibold text-zinc-950
                 transition-colors hover:bg-amber-300 disabled:opacity-60"
        >
          {adding ? "Registering passkey..." : "Register passkey"}
        </button>
      </form>
    {/if}
  </div>
</section>
