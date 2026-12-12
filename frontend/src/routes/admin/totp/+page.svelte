<script lang="ts">
  import { enhance } from "$app/forms";
  import { onDestroy } from "svelte";
  import type { ActionData } from "./$types";

  type EnrollmentData = NonNullable<NonNullable<ActionData>["enrollment"]>;

  let { form }: { form: ActionData } = $props();

  let enrollment = $state<EnrollmentData | null>(null);
  let removeSecondFactorKind = $state<"totp" | "recovery">("totp");
  let enrolling = $state(false);
  let confirming = $state(false);
  let removing = $state(false);
  let copiedLabel = $state<string | null>(null);
  let copyTimer: ReturnType<typeof setTimeout> | null = null;

  $effect(() => {
    if (form?.enrollment) {
      enrollment = form.enrollment;
    } else if (form?.recoveryCodes || form?.removed || form?.alreadyEnabled) {
      enrollment = null;
    }
    if (form?.removeSecondFactorKind) {
      removeSecondFactorKind = form.removeSecondFactorKind;
    }
  });

  onDestroy(() => {
    if (copyTimer !== null) {
      clearTimeout(copyTimer);
    }
  });

  async function copyText(label: string, value: string) {
    try {
      await navigator.clipboard.writeText(value);
      copiedLabel = label;
      if (copyTimer !== null) {
        clearTimeout(copyTimer);
      }
      copyTimer = setTimeout(() => {
        if (copiedLabel === label) {
          copiedLabel = null;
        }
        copyTimer = null;
      }, 2_000);
    } catch {
      copiedLabel = null;
    }
  }
</script>

<section class="mx-auto max-w-2xl space-y-8">
  <div class="flex flex-wrap items-start justify-between gap-4">
    <div>
      <h1 class="text-2xl font-semibold tracking-tight">Two-Factor Authentication (TOTP)</h1>
      <p class="mt-1 text-sm text-zinc-400">
        Protect password sign-ins and sensitive actions with an authenticator app.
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
        aria-current="page"
        class="rounded border border-amber-400/50 bg-amber-400/10 px-3 py-1.5 font-medium
               text-amber-300"
      >
        TOTP 2FA
      </a>
      <a
        href="/admin/passkeys"
        class="rounded border border-zinc-800 bg-zinc-900 px-3 py-1.5 font-medium text-zinc-300
               transition-colors hover:border-zinc-700 hover:text-zinc-100"
      >
        Passkeys
      </a>
    </nav>
  </div>

  {#if form?.recoveryCodes}
    <div class="space-y-4 rounded-lg border border-emerald-500/40 bg-emerald-950/30 p-6">
      <div class="flex flex-wrap items-center justify-between gap-3">
        <div>
          <h2 class="text-base font-semibold text-emerald-200">TOTP Enabled — Recovery Codes</h2>
          <p class="mt-1 text-xs text-emerald-300/80">
            Save these one-time recovery codes now. They will not be displayed again.
          </p>
        </div>
        <button
          type="button"
          onclick={() => copyText("recovery", form.recoveryCodes.join("\n"))}
          class="rounded border border-emerald-500/40 bg-emerald-900/40 px-3 py-1.5 text-xs
                 font-medium text-emerald-200 hover:bg-emerald-900/70"
        >
          {copiedLabel === "recovery" ? "Copied" : "Copy all"}
        </button>
      </div>

      <ul class="grid grid-cols-1 gap-2 sm:grid-cols-2">
        {#each form.recoveryCodes as code (code)}
          <li
            class="rounded border border-emerald-500/20 bg-zinc-950/80 px-3 py-2 text-center
                   font-mono text-xs tracking-wider text-zinc-100"
          >
            {code}
          </li>
        {/each}
      </ul>
    </div>
  {/if}

  <div class="space-y-5 rounded-lg border border-zinc-800 bg-zinc-900/50 p-6">
    <div>
      <h2 class="text-base font-semibold tracking-tight">Enroll Authenticator App</h2>
      <p class="mt-1 text-xs text-zinc-400">
        Generate a TOTP secret and confirm with your password and first 6-digit code.
      </p>
    </div>

    {#if form?.enrolError}
      <div
        role="alert"
        class={form.alreadyEnabled
          ? "rounded-lg border border-amber-500/40 bg-amber-950/40 px-4 py-3 text-sm text-amber-200"
          : "rounded-lg border border-rose-500/40 bg-rose-950/50 px-4 py-3 text-sm text-rose-200"}
      >
        {form.enrolError}
      </div>
    {/if}

    <form
      method="POST"
      action="?/enrol"
      use:enhance={() => {
        enrolling = true;
        return async ({ update }) => {
          enrolling = false;
          await update();
        };
      }}
    >
      <button
        type="submit"
        disabled={enrolling}
        class="rounded bg-amber-400 px-4 py-2 text-sm font-semibold text-zinc-950
               transition-colors hover:bg-amber-300 disabled:opacity-60"
      >
        {enrolling
          ? "Starting enrollment..."
          : enrollment
            ? "Generate a new secret"
            : "Start TOTP enrollment"}
      </button>
    </form>

    {#if enrollment}
      <div class="space-y-4 border-t border-zinc-800 pt-5">
        <div class="space-y-3">
          {#if enrollment.secret}
            <div class="space-y-1">
              <div class="flex items-center justify-between gap-2">
                <span class="text-xs font-medium uppercase tracking-wider text-zinc-400">
                  Secret Key (Base32)
                </span>
                <button
                  type="button"
                  onclick={() => copyText("secret", enrollment?.secret ?? "")}
                  class="text-xs text-amber-400 hover:text-amber-300"
                >
                  {copiedLabel === "secret" ? "Copied" : "Copy secret"}
                </button>
              </div>
              <div
                class="break-all rounded border border-zinc-800 bg-zinc-950 px-3 py-2 font-mono
                       text-sm tracking-widest text-amber-300"
              >
                {enrollment.secret}
              </div>
            </div>
          {/if}

          <div class="space-y-1">
            <div class="flex items-center justify-between gap-2">
              <span class="text-xs font-medium uppercase tracking-wider text-zinc-400">
                otpauth URI
              </span>
              <button
                type="button"
                onclick={() => copyText("uri", enrollment?.otpauthUri ?? "")}
                class="text-xs text-amber-400 hover:text-amber-300"
              >
                {copiedLabel === "uri" ? "Copied" : "Copy URI"}
              </button>
            </div>
            <div
              class="break-all rounded border border-zinc-800 bg-zinc-950 px-3 py-2 font-mono
                     text-xs text-zinc-300"
            >
              {enrollment.otpauthUri}
            </div>
          </div>
        </div>

        {#if form?.confirmError}
          <div
            role="alert"
            class="rounded-lg border border-rose-500/40 bg-rose-950/50 px-4 py-3 text-sm
                   text-rose-200"
          >
            {form.confirmError}
          </div>
        {/if}

        <form
          method="POST"
          action="?/confirm"
          use:enhance={() => {
            confirming = true;
            return async ({ update }) => {
              confirming = false;
              await update();
            };
          }}
          class="space-y-4 border-t border-zinc-800 pt-4"
        >
          <div class="space-y-1.5">
            <label
              for="confirmPassword"
              class="block text-xs font-medium uppercase tracking-wider text-zinc-400"
            >
              Current Password
            </label>
            <input
              id="confirmPassword"
              name="password"
              type="password"
              required
              autocomplete="current-password"
              class="w-full rounded border border-zinc-700 bg-zinc-950 px-3 py-2 text-sm
                     text-zinc-100 focus:border-amber-400 focus:outline-none"
            />
          </div>

          <div class="space-y-1.5">
            <label
              for="totpCode"
              class="block text-xs font-medium uppercase tracking-wider text-zinc-400"
            >
              6-Digit Authenticator Code
            </label>
            <input
              id="totpCode"
              name="totpCode"
              type="text"
              required
              inputmode="numeric"
              autocomplete="one-time-code"
              placeholder="123456"
              class="w-full rounded border border-zinc-700 bg-zinc-950 px-3 py-2 font-mono text-sm
                     text-zinc-100 placeholder-zinc-500 focus:border-amber-400 focus:outline-none"
            />
          </div>

          <button
            type="submit"
            disabled={confirming}
            class="rounded bg-emerald-500 px-4 py-2 text-sm font-semibold text-zinc-950
                   transition-colors hover:bg-emerald-400 disabled:opacity-60"
          >
            {confirming ? "Confirming..." : "Confirm & Enable TOTP"}
          </button>
        </form>
      </div>
    {/if}
  </div>

  <div class="space-y-4 rounded-lg border border-zinc-800 bg-zinc-900/40 p-6">
    <div>
      <h2 class="text-base font-semibold tracking-tight">Remove TOTP</h2>
      <p class="mt-1 text-xs text-zinc-400">
        Disable two-factor authentication using your password and a valid TOTP or recovery code.
      </p>
    </div>

    {#if form?.removeError}
      <div
        role="alert"
        class="rounded-lg border border-rose-500/40 bg-rose-950/50 px-4 py-3 text-sm text-rose-200"
      >
        {form.removeError}
      </div>
    {/if}

    {#if form?.removed}
      <div
        role="status"
        class="rounded-lg border border-emerald-500/40 bg-emerald-950/40 px-4 py-3 text-sm
               text-emerald-200"
      >
        TOTP has been removed from your account.
      </div>
    {/if}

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
      class="space-y-4"
    >
      <div class="space-y-1.5">
        <label
          for="removePassword"
          class="block text-xs font-medium uppercase tracking-wider text-zinc-400"
        >
          Current Password
        </label>
        <input
          id="removePassword"
          name="password"
          type="password"
          required
          autocomplete="current-password"
          class="w-full rounded border border-zinc-700 bg-zinc-950 px-3 py-2 text-sm text-zinc-100
                 focus:border-amber-400 focus:outline-none"
        />
      </div>

      <div class="grid gap-4 sm:grid-cols-2">
        <div class="space-y-1.5">
          <label
            for="removeSecondFactorKind"
            class="block text-xs font-medium uppercase tracking-wider text-zinc-400"
          >
            Verification Method
          </label>
          <select
            id="removeSecondFactorKind"
            name="secondFactorKind"
            bind:value={removeSecondFactorKind}
            class="w-full rounded border border-zinc-700 bg-zinc-950 px-3 py-2 text-sm
                   text-zinc-100 focus:border-amber-400 focus:outline-none"
          >
            <option value="totp">Authenticator code (TOTP)</option>
            <option value="recovery">One-time recovery code</option>
          </select>
        </div>

        <div class="space-y-1.5">
          <label
            for="removeSecondFactorCode"
            class="block text-xs font-medium uppercase tracking-wider text-zinc-400"
          >
            {removeSecondFactorKind === "totp" ? "6-digit TOTP code" : "Recovery code"}
          </label>
          <input
            id="removeSecondFactorCode"
            name="secondFactorCode"
            type="text"
            required
            autocomplete={removeSecondFactorKind === "totp" ? "one-time-code" : "off"}
            placeholder={removeSecondFactorKind === "totp" ? "123456" : "XXXX-XXXX-XXXX-XXXX"}
            class="w-full rounded border border-zinc-700 bg-zinc-950 px-3 py-2 font-mono text-sm
                   text-zinc-100 placeholder-zinc-500 focus:border-amber-400 focus:outline-none"
          />
        </div>
      </div>

      <button
        type="submit"
        disabled={removing}
        class="rounded border border-rose-500/40 bg-rose-500/10 px-4 py-2 text-sm font-medium
               text-rose-300 transition-colors hover:bg-rose-500/20 disabled:opacity-60"
      >
        {removing ? "Removing TOTP..." : "Remove TOTP"}
      </button>
    </form>
  </div>
</section>
